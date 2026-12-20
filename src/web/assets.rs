//! Static files embedded in the binary.

use axum::extract::Path;
use axum::http::StatusCode;
use axum::http::header::{self, HeaderValue};
use axum::response::{IntoResponse, Response};

struct Asset {
    name: &'static str,
    mime: &'static str,
    bytes: &'static [u8],
}

const ASSETS: &[Asset] = &[
    Asset {
        name: "style.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../static/style.css"),
    },
    Asset {
        name: "manifest.webmanifest",
        mime: "application/manifest+json",
        bytes: include_bytes!("../../static/manifest.webmanifest"),
    },
    Asset {
        name: "photos.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../static/photos.js"),
    },
    Asset {
        name: "preview.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../static/preview.js"),
    },
    Asset {
        name: "preview-frame.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../static/preview-frame.js"),
    },
    Asset {
        name: "icon.svg",
        mime: "image/svg+xml",
        bytes: include_bytes!("../../static/icon.svg"),
    },
    Asset {
        name: "icon-192.png",
        mime: "image/png",
        bytes: include_bytes!("../../static/icon-192.png"),
    },
    Asset {
        name: "icon-512.png",
        mime: "image/png",
        bytes: include_bytes!("../../static/icon-512.png"),
    },
];

/// Short fingerprint of the embedded assets, used as `?v=` in links so that
/// browsers fetch new files after an upgrade (they are cached for a day).
pub fn version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for a in ASSETS {
            h.update(a.bytes);
        }
        h.finalize()
            .iter()
            .take(6)
            .map(|b| format!("{b:02x}"))
            .collect()
    })
}

pub async fn serve(Path(file): Path<String>) -> Response {
    match ASSETS.iter().find(|a| a.name == file) {
        Some(a) => {
            let mut resp = a.bytes.into_response();
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static(a.mime));
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            );
            resp
        }
        None => (StatusCode::NOT_FOUND, "introuvable").into_response(),
    }
}
