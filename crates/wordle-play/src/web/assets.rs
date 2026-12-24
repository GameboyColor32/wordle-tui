use std::{collections::HashMap, fs, path::Path};

use anyhow::{Context, Result};
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};

// Every path is known at startup. Request paths never reach filesystem APIs.
const FILES: &[(&str, &str, &str)] = &[
    ("/", "index.html", "text/html; charset=utf-8"),
    ("/app.css", "app.css", "text/css; charset=utf-8"),
    ("/app.js", "app.js", "text/javascript; charset=utf-8"),
    ("/duck.svg", "duck.svg", "image/svg+xml"),
    ("/pond.svg", "pond.svg", "image/svg+xml"),
    (
        "/pkg/wordle_web.js",
        "pkg/wordle_web.js",
        "text/javascript; charset=utf-8",
    ),
    (
        "/pkg/wordle_web_bg.wasm",
        "pkg/wordle_web_bg.wasm",
        "application/wasm",
    ),
];

struct Version {
    bytes: Bytes,
    tag: String,
}

impl Version {
    fn read(path: &Path) -> Result<Self> {
        let bytes =
            Bytes::from(fs::read(path).with_context(|| format!("read asset {}", path.display()))?);
        let tag = format!("\"{}\"", hex::encode(Sha256::digest(&bytes)));
        Ok(Self { bytes, tag })
    }
}

struct Asset {
    mime: &'static str,
    plain: Version,
    gzip: Option<Version>,
}

#[derive(Default)]
pub(super) struct Assets(HashMap<&'static str, Asset>);

impl Assets {
    pub fn load(root: &Path) -> Result<Self> {
        let mut files = HashMap::new();
        for &(url, file, mime) in FILES {
            let plain = Version::read(&root.join(file))?;
            let gzip = if file.starts_with("pkg/") {
                Some(Version::read(&root.join(format!("{file}.gz")))?)
            } else {
                None
            };
            files.insert(url, Asset { mime, plain, gzip });
        }
        Ok(Self(files))
    }

    pub fn response(&self, path: &str, headers: &HeaderMap) -> Response {
        let Some(asset) = self.0.get(path) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let accepts = headers
            .get(header::ACCEPT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(',')
                    .any(|coding| coding.trim().eq_ignore_ascii_case("gzip"))
            });
        let compressed = asset.gzip.as_ref().filter(|_| accepts);
        let version = compressed.unwrap_or(&asset.plain);
        let mut answer = if headers
            .get(header::IF_NONE_MATCH)
            .is_some_and(|v| v == version.tag.as_str())
        {
            StatusCode::NOT_MODIFIED.into_response()
        } else {
            version.bytes.clone().into_response()
        };
        let h = answer.headers_mut();
        h.insert(
            header::CONTENT_TYPE,
            asset.mime.parse().expect("static content-type"),
        );
        h.insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-cache"),
        );
        h.insert(header::ETAG, version.tag.parse().expect("hex etag"));
        h.insert(
            header::VARY,
            header::HeaderValue::from_static("Accept-Encoding"),
        );
        if compressed.is_some() {
            h.insert(
                header::CONTENT_ENCODING,
                header::HeaderValue::from_static("gzip"),
            );
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_listed_files_and_explicit_gzip_are_served() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("pkg")).unwrap();
        for &(_, file, _) in FILES {
            fs::write(dir.path().join(file), "plain").unwrap();
            fs::write(dir.path().join(format!("{file}.gz")), "gzip").unwrap();
        }
        let assets = Assets::load(dir.path()).unwrap();
        let mut headers = HeaderMap::new();
        let url = "/pkg/wordle_web_bg.wasm";
        assert_eq!(
            assets.response("/../data", &headers).status(),
            StatusCode::NOT_FOUND
        );
        headers.insert(header::ACCEPT_ENCODING, "gzip;q=0".parse().unwrap());
        let plain = assets.response(url, &headers);
        assert!(plain.headers().get(header::CONTENT_ENCODING).is_none());
        headers.insert(header::ACCEPT_ENCODING, "gzip, br".parse().unwrap());
        let zipped = assets.response(url, &headers);
        assert_eq!(zipped.headers()[header::CONTENT_ENCODING], "gzip");
        assert_ne!(
            zipped.headers()[header::ETAG],
            plain.headers()[header::ETAG]
        );
        headers.insert(
            header::IF_NONE_MATCH,
            zipped.headers()[header::ETAG].clone(),
        );
        assert_eq!(
            assets.response(url, &headers).status(),
            StatusCode::NOT_MODIFIED
        );
    }
}
