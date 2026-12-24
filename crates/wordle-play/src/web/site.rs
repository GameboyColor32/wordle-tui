use anyhow::{Result, ensure};
use axum::http::{HeaderMap, HeaderValue, Uri, header};

pub(super) struct Site {
    origin: String,
    host: String,
    secure: bool,
}

impl Site {
    pub fn parse(origin: &str) -> Result<Self> {
        let origin = origin.trim_end_matches('/');
        let uri = origin.parse::<Uri>()?;
        let secure = uri.scheme_str() == Some("https");
        let host = uri
            .authority()
            .ok_or_else(|| anyhow::anyhow!("missing web host"))?
            .as_str();
        let local = matches!(uri.host(), Some("localhost" | "127.0.0.1" | "[::1]"));
        ensure!(
            secure || (uri.scheme_str() == Some("http") && local),
            "WORDLE_ORIGIN requires HTTPS outside localhost"
        );
        ensure!(
            !host.contains('@') && uri.path() == "/" && uri.query().is_none(),
            "WORDLE_ORIGIN must be an origin without credentials or path"
        );
        Ok(Self {
            origin: origin.to_owned(),
            host: host.to_owned(),
            secure,
        })
    }

    pub fn secure(&self) -> bool {
        self.secure
    }

    fn name(&self) -> &'static str {
        if self.secure {
            "__Host-quackword"
        } else {
            "quackword_local"
        }
    }

    pub fn host_ok(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::HOST)
            .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(self.host.as_bytes()))
    }

    pub fn request_ok(&self, headers: &HeaderMap, write: bool) -> bool {
        // The custom header requires a preflight cross-origin. We never allow CORS.
        if !headers.get("x-quackword").is_some_and(|v| v == "1") {
            return false;
        }
        if headers
            .get("sec-fetch-site")
            .is_some_and(|v| v != "same-origin")
        {
            return false;
        }
        match headers.get(header::ORIGIN) {
            Some(value) => value == self.origin.as_str(),
            None => !write,
        }
    }

    pub fn token(&self, headers: &HeaderMap) -> Option<[u8; 32]> {
        let mut cookies = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|line| line.split(';'))
            .filter_map(|kv| kv.trim().split_once('='))
            .filter(|(k, _)| *k == self.name());
        let (_, value) = cookies.next()?;
        if cookies.next().is_some() || value.len() != 64 {
            return None;
        }
        let mut token = [0; 32];
        hex::decode_to_slice(value, &mut token).ok()?;
        Some(token)
    }

    pub fn cookie(&self, token: &[u8; 32]) -> HeaderValue {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000{secure}",
            self.name(),
            hex::encode(token)
        )
        .parse()
        .expect("hex cookie")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_may_use_plain_http() {
        assert!(Site::parse("http://localhost:8080").is_ok());
        assert!(Site::parse("http://localhost.example.com").is_err());
        assert!(Site::parse("http://example.com").is_err());
        assert!(Site::parse("https://example.com/game").is_err());
        assert!(Site::parse("https://me@example.com").is_err());
    }

    #[test]
    fn only_one_well_formed_host_cookie_is_accepted() {
        let site = Site::parse("https://game.example").unwrap();
        let value = site.cookie(&[15; 32]);
        let text = value.to_str().unwrap();
        assert!(text.starts_with("__Host-quackword="));
        for expected in ["; Secure", "; HttpOnly", "; SameSite=Strict", "; Path=/"] {
            assert!(text.contains(expected));
        }
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, value.clone());
        assert_eq!(site.token(&headers), Some([15; 32]));
        headers.append(header::COOKIE, value);
        assert_eq!(site.token(&headers), None);
    }
}
