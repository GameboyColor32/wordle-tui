mod assets;
mod site;

use std::{
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use tokio::{net::TcpListener, sync::Semaphore, time::timeout};
use wordle_core::Submission;

use crate::{
    limit::Budget,
    listener,
    service::{Player, Service},
};
use assets::Assets;
use site::Site;

struct Web {
    service: Arc<Service>,
    site: Site,
    assets: Assets,
    ssh_port: HeaderValue,
    reads: Mutex<Budget>,
    writes: Mutex<Budget>,
}

impl Web {
    fn new(service: Arc<Service>, site: Site, assets: Assets, ssh_port: u16) -> Arc<Self> {
        Arc::new(Self {
            service,
            site,
            assets,
            ssh_port: ssh_port.into(),
            reads: Mutex::new(Budget::new(100, 40.0)),
            writes: Mutex::new(Budget::new(48, 16.0)),
        })
    }

    fn allow(&self, headers: &HeaderMap, write: bool) -> Result<(), StatusCode> {
        if !self.site.request_ok(headers, write) {
            return Err(StatusCode::FORBIDDEN);
        }
        let limiter = if write { &self.writes } else { &self.reads };
        if !limiter.lock().is_ok_and(|mut budget| budget.take(1)) {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        Ok(())
    }

    async fn update(
        &self,
        token: &[u8; 32],
        input: Option<Submission>,
    ) -> Result<Response, StatusCode> {
        let update = self
            .service
            .update(Player::browser(token), input)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(Json(update).into_response())
    }
}

async fn today(State(web): State<Arc<Web>>, headers: HeaderMap) -> Result<Response, StatusCode> {
    web.allow(&headers, false)?;
    let token = if let Some(value) = web.site.token(&headers) {
        value
    } else {
        let mut token = [0; 32];
        getrandom::fill(&mut token).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        token
    };
    let mut response = web.update(&token, None).await?;
    response
        .headers_mut()
        .insert(header::SET_COOKIE, web.site.cookie(&token));
    response
        .headers_mut()
        .insert("x-ssh-port", web.ssh_port.clone());
    Ok(response)
}

async fn submit(
    State(web): State<Arc<Web>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, StatusCode> {
    web.allow(&headers, true)?;
    let token = web.site.token(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    if !headers
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v == "application/json")
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let input = serde_json::from_slice::<Submission>(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    web.update(&token, Some(input)).await
}

async fn static_file(State(web): State<Arc<Web>>, uri: Uri, headers: HeaderMap) -> Response {
    web.assets.response(uri.path(), &headers)
}

async fn secure(State(web): State<Arc<Web>>, request: Request, next: Next) -> Response {
    let mut res = if request.uri().path() != "/healthz" && !web.site.host_ok(request.headers()) {
        StatusCode::MISDIRECTED_REQUEST.into_response()
    } else {
        next.run(request).await
    };
    let h = res.headers_mut();
    h.entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    h.insert("content-security-policy", HeaderValue::from_static(
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"),
    );
    h.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    h.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    if web.site.secure() {
        h.insert(
            "strict-transport-security",
            HeaderValue::from_static("max-age=31536000"),
        );
    }
    res
}

fn router(web: Arc<Web>) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/today", get(today))
        .route("/api/guess", post(submit))
        .fallback_service(get(static_file).with_state(web.clone()))
        .layer(DefaultBodyLimit::max(256))
        .layer(middleware::from_fn_with_state(web.clone(), secure))
        .with_state(web)
}

pub async fn serve(
    service: Arc<Service>,
    address: SocketAddr,
    root: &Path,
    origin: &str,
    ssh_port: u16,
) -> Result<()> {
    let site = Site::parse(origin)?;
    let assets =
        Assets::load(root).context("run scripts/build-web.sh before starting the web server")?;
    let app = router(Web::new(service, site, assets, ssh_port));
    let listener = TcpListener::bind(address).await?;
    let slots = Arc::new(Semaphore::new(64));
    eprintln!("Web listening on {} for {origin}", listener.local_addr()?);
    listener::run(listener, move |socket, _, mut shutdown| {
        let permit = slots.clone().try_acquire_owned().ok()?;
        let backend = TowerToHyperService::new(app.clone());
        Some(async move {
            let _slot = permit;
            let connection = http1::Builder::new()
                .timer(TokioTimer::new())
                .max_headers(40)
                .max_buf_size(16384)
                .header_read_timeout(Duration::from_secs(8))
                .serve_connection(TokioIo::new(socket), backend);
            tokio::pin!(connection);
            tokio::select! {
                _ = timeout(Duration::from_secs(45), &mut connection) => (),
                _ = shutdown.changed() => {
                    connection.as_mut().graceful_shutdown();
                    let _ = timeout(Duration::from_secs(4), &mut connection).await;
                }
            }
        })
    })
    .await
}

#[cfg(test)]
mod tests;
