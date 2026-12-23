//! Static files embedded in the binary.

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::extract::{Path, Query};
use axum::http::HeaderMap;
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
        name: "fields.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../static/fields.js"),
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
        name: "editor.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../static/editor.js"),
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

/// Serves an embedded file. With the current `?v=` the file never changes
/// (cached for a year); without it, for a day. Text files are sent gzipped
/// when the browser accepts it (compressed once, on first request).
pub async fn serve(
    Path(file): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let Some(index) = ASSETS.iter().position(|a| a.name == file) else {
        return (StatusCode::NOT_FOUND, "introuvable").into_response();
    };
    let a = &ASSETS[index];
    let compressible = is_text(a.mime);
    let gzip = compressible && accepts_gzip(&headers);
    let mut resp = if gzip {
        gzipped(index).to_vec().into_response()
    } else {
        a.bytes.into_response()
    };
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(a.mime));
    let cache = if query.get("v").map(String::as_str) == Some(version()) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=86400"
    };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    if compressible {
        h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    }
    if gzip {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    resp
}

fn is_text(mime: &str) -> bool {
    mime.starts_with("text/") || mime.contains("json") || mime.contains("svg")
}

/// Whether `Accept-Encoding` allows gzip (`gzip;q=0` refuses it).
fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|item| {
            let mut parts = item.split(';').map(str::trim);
            let name = parts.next().unwrap_or("");
            let refused = parts.any(|p| {
                p.strip_prefix("q=")
                    .and_then(|q| q.parse::<f32>().ok())
                    .is_some_and(|q| q <= 0.0)
            });
            (name.eq_ignore_ascii_case("gzip") || name == "*") && !refused
        })
}

/// Gzipped copy of an asset, made once.
fn gzipped(index: usize) -> &'static [u8] {
    static CACHE: OnceLock<Vec<OnceLock<Vec<u8>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| ASSETS.iter().map(|_| OnceLock::new()).collect());
    cache[index].get_or_init(|| {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        // Writing to a Vec cannot fail.
        let _ = enc.write_all(ASSETS[index].bytes);
        enc.finish().unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gzip_negotiation() {
        let h = |v: &str| {
            let mut m = HeaderMap::new();
            m.insert(header::ACCEPT_ENCODING, HeaderValue::from_str(v).unwrap());
            m
        };
        assert!(accepts_gzip(&h("gzip, deflate, br")));
        assert!(accepts_gzip(&h("br;q=1.0, gzip;q=0.8")));
        assert!(accepts_gzip(&h("*")));
        assert!(!accepts_gzip(&h("gzip;q=0")));
        assert!(!accepts_gzip(&h("br, identity")));
        assert!(!accepts_gzip(&HeaderMap::new()));
    }

    #[test]
    fn gzipped_copy_is_the_file() {
        use std::io::Read;
        let i = ASSETS.iter().position(|a| a.name == "editor.js").unwrap();
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(gzipped(i))
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(out, ASSETS[i].bytes);
        assert!(gzipped(i).len() < ASSETS[i].bytes.len() / 2);
    }
}
