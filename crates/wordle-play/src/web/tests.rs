use super::*;
use axum::body::{Body, to_bytes};
use time::OffsetDateTime;
use tower::ServiceExt;
use wordle_core::{Outcome, Update};

fn app() -> (tempfile::TempDir, Router) {
    let dir = tempfile::tempdir().unwrap();
    let day = OffsetDateTime::now_utc().date().to_string();
    std::fs::write(
        dir.path().join(format!("{day}.json")),
        serde_json::json!({"date":day,"solution":"apple","offline":false}).to_string(),
    )
    .unwrap();
    let service = Arc::new(Service::open(dir.path(), dir.path(), true).unwrap());
    let site = Site::parse("https://game.example").unwrap();
    let app = router(Web::new(service, site, Assets::default(), 2222));
    (dir, app)
}

fn get_today() -> Request {
    Request::get("/api/today")
        .header("host", "game.example")
        .header("x-quackword", "1")
        .body(Body::empty())
        .unwrap()
}

fn guess(cookie: &str, body: String) -> Request {
    Request::post("/api/guess")
        .header(header::HOST, "game.example")
        .header(header::ORIGIN, "https://game.example")
        .header("x-quackword", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, cookie)
        .body(Body::from(body))
        .unwrap()
}

async fn read(res: Response) -> Update {
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = to_bytes(res.into_body(), 4096).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn hosts_origins_body_sizes_and_credentials_are_checked() {
    let (_dir, router) = app();
    let mut req = get_today();
    req.headers_mut()
        .insert(header::HOST, "other.example".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(req).await.unwrap().status(),
        StatusCode::MISDIRECTED_REQUEST
    );
    let mut req = get_today();
    req.headers_mut()
        .insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let mut req = guess("", "{}".into());
    req.headers_mut()
        .insert(header::ORIGIN, "https://elsewhere.example".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let mut req = guess("", "{}".into());
    req.headers_mut().remove(header::ORIGIN);
    assert_eq!(
        router.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let req = guess("", "{}".into());
    assert_eq!(
        router.clone().oneshot(req).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let req = guess("", "a".repeat(257));
    assert_eq!(
        router.oneshot(req).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[tokio::test]
async fn malformed_requests_leave_the_board_untouched() {
    let (_dir, router) = app();
    let first = router.clone().oneshot(get_today()).await.unwrap();
    let cookie = first.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let view = read(first).await.view;
    let valid = serde_json::json!({"word":"apple", "row":0, "date":view.date});
    let mut missing_header = guess(&cookie, valid.to_string());
    missing_header.headers_mut().remove("x-quackword");
    let mut wrong_type = guess(&cookie, valid.to_string());
    wrong_type
        .headers_mut()
        .insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
    let mut extra = valid.clone();
    extra["stats"] = serde_json::json!({"played":999});
    for (req, expected) in [
        (missing_header, StatusCode::FORBIDDEN),
        (wrong_type, StatusCode::UNSUPPORTED_MEDIA_TYPE),
        (guess(&cookie, extra.to_string()), StatusCode::BAD_REQUEST),
        (guess(&cookie, "{".into()), StatusCode::BAD_REQUEST),
        (
            guess("invalid=abc", valid.to_string()),
            StatusCode::UNAUTHORIZED,
        ),
    ] {
        let response = router.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), expected);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    let mut req = get_today();
    req.headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    assert_eq!(read(router.oneshot(req).await.unwrap()).await.view, view);
}

#[test]
fn read_and_write_budgets_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::open(dir.path(), dir.path(), true).unwrap());
    let site = Site::parse("https://game.example").unwrap();
    let web = Web::new(service, site, Assets::default(), 2222);
    *web.writes.lock().unwrap() = Budget::new(1, 0.0);
    let request = guess("", String::new());
    let headers = request.headers();
    assert!(web.allow(headers, true).is_ok());
    assert_eq!(web.allow(headers, true), Err(StatusCode::TOO_MANY_REQUESTS));
    assert!(web.allow(headers, false).is_ok());
}

#[tokio::test]
async fn private_until_lost_persistent_and_isolated_between_sessions() {
    let (_dir, router) = app();
    let res = router.clone().oneshot(get_today()).await.unwrap();
    let h = res.headers();
    assert_eq!(h[header::CACHE_CONTROL], "no-store");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["x-frame-options"], "DENY");
    assert!(
        h["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert!(h.get("access-control-allow-origin").is_none());
    let cookie = h[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let first = read(res).await;
    assert!(first.view.answer.is_none());
    for row in 0..6 {
        let turn = serde_json::json!({"date":first.view.date, "row":row,"word":"crane"});
        let req = guess(&cookie, turn.to_string());
        let reply = read(router.clone().oneshot(req).await.unwrap()).await;
        assert!(reply.error.is_none());
        if row != 5 {
            assert_eq!(reply.view.outcome, Outcome::Playing);
            assert!(!serde_json::to_string(&reply).unwrap().contains("APPLE"));
        } else {
            assert_eq!(reply.view.outcome, Outcome::Lost);
            assert_eq!(reply.view.answer.unwrap().as_str(), "APPLE");
            assert_eq!(reply.view.stats.played, 1);
        }
    }
    let mut req = get_today();
    req.headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    let saved = read(router.clone().oneshot(req).await.unwrap()).await;
    assert_eq!(saved.view.rows.len(), 6);
    let other = read(router.oneshot(get_today()).await.unwrap()).await;
    assert!(other.view.rows.is_empty());
    assert_eq!(other.view.stats.played, 0);
}
