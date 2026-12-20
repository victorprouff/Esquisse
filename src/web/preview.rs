//! Preview routes: building the preview of the form being edited, and
//! serving the compiled pages.
//!
//! The compiled site comes from the theme and may run scripts. It is served
//! with a `sandbox` policy: the pages get an opaque origin, so their scripts
//! work but can reach neither Esquisse's pages nor its cookies. Their address
//! carries a secret token instead of requiring the session cookie, which a
//! sandboxed frame would not send with the page's images and style sheets
//! (`SameSite=Strict`).

use axum::Extension;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};

use super::edit::{Submission, write_submission};
use super::photos::{json, json_str};
use super::target::Target;
use super::{AppState, Session, error_page};
use crate::preview::PreviewError;
use crate::repo::TxError;

pub async fn request_entry(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug)): Path<(String, String)>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let target = super::edit::entry_target(&state, &session, &type_id, &slug);
    request(&state, &session, target, &headers, pairs).await
}

pub async fn request_single(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let target = super::edit::single_target(&state, &session, &id);
    request(&state, &session, target, &headers, pairs).await
}

/// Answer of a preview request: JSON for the script, a redirection to the
/// page (or an error page) for the plain form.
struct Answer<'a> {
    state: &'a AppState,
    session: &'a Session,
    json: bool,
}

impl Answer<'_> {
    fn error(&self, status: StatusCode, message: &str) -> Response {
        if self.json {
            json(
                status,
                format!(r#"{{"ok":false,"error":{}}}"#, json_str(message)),
            )
        } else {
            error_page(
                self.state,
                Some(self.session),
                status,
                "Aperçu impossible",
                message,
            )
        }
    }
}

async fn request(
    state: &AppState,
    session: &Session,
    target: Result<Target, Box<Response>>,
    headers: &HeaderMap,
    pairs: Vec<(String, String)>,
) -> Response {
    let answer = Answer {
        state,
        session,
        json: headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json")),
    };
    let target = match target {
        Ok(t) => t,
        Err(_) if answer.json => {
            return answer.error(StatusCode::NOT_FOUND, "Cette page n'existe pas (ou plus).");
        }
        Err(page) => return *page,
    };
    let user = &session.user;
    if let Err(holder) = state.locks().check_write(&target.lock_key(), &user.id) {
        return answer.error(
            StatusCode::CONFLICT,
            &format!(
                "{} modifie cette page en ce moment : l'aperçu est réservé à la personne qui la modifie.",
                holder.user_name
            ),
        );
    }
    let Some(token) = state.preview_token(&user.id) else {
        return answer.error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Impossible de préparer l'adresse de l'aperçu. Réessayez.",
        );
    };
    let base = pairs
        .iter()
        .find(|(k, _)| k == "base")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let sub = Submission::new(state, session, &target, &pairs, base, false);
    let site_url = format!("{}/apercu/{token}/", state.config().public_url.url);
    let result = state
        .previewer()
        .build(state.repo(), &user.id, &site_url, move |dir| {
            overlay(dir, &sub)
        })
        .await;
    let build = match result {
        Ok(b) => b,
        Err(PreviewError::Superseded) if answer.json => {
            return json(
                StatusCode::CONFLICT,
                r#"{"ok":false,"superseded":true}"#.to_string(),
            );
        }
        Err(e) => {
            let status = match e {
                PreviewError::Superseded | PreviewError::Prepare(_) => StatusCode::CONFLICT,
                _ => StatusCode::BAD_GATEWAY,
            };
            return answer.error(status, &e.to_string());
        }
    };
    let Some(page) = build.page_of(&target.rel_path()) else {
        return answer.error(
            StatusCode::NOT_FOUND,
            "Ce contenu n'a pas de page à lui sur le site : il n'y a rien à montrer en aperçu.",
        );
    };
    let url = state.url(&format!("/apercu/{token}/{page}"));
    tracing::info!(user = %user.id, target = %target.path(), "aperçu prêt");
    if answer.json {
        let warnings: Vec<String> = build.warnings.iter().map(|w| json_str(w)).collect();
        json(
            StatusCode::OK,
            format!(
                r#"{{"ok":true,"url":{},"warnings":[{}]}}"#,
                json_str(&url),
                warnings.join(",")
            ),
        )
    } else {
        Redirect::to(&url).into_response()
    }
}

/// Writes the submission into the preview copy, then deletes the files a
/// save would remove.
fn overlay(dir: &std::path::Path, sub: &Submission) -> Result<(), PreviewError> {
    let written = write_submission(dir, sub).map_err(|e| match e {
        TxError::Conflict(m) | TxError::Invalid(m) => PreviewError::Prepare(m),
        TxError::Repo(e) => PreviewError::Prepare(e.to_string()),
    })?;
    if let Some(w) = written {
        for rel in &w.prepared.remove {
            let path = dir.join(rel);
            let res = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(e) = res {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(PreviewError::Io(e.to_string()));
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- serving

/// `/apercu/<token>`: the trailing slash keeps relative links right.
pub async fn serve_bare(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    Redirect::to(&state.url(&format!("/apercu/{token}/"))).into_response()
}

pub async fn serve_root(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Response {
    serve(&state, &token, "", &headers, None).await
}

pub async fn serve_file(
    State(state): State<AppState>,
    Path((token, path)): Path<(String, String)>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    serve(&state, &token, &path, &headers, Some(&uri)).await
}

async fn serve(
    state: &AppState,
    token: &str,
    path: &str,
    headers: &HeaderMap,
    uri: Option<&Uri>,
) -> Response {
    let expired = || {
        preview_response(
            StatusCode::NOT_FOUND,
            "text/html; charset=utf-8",
            EXPIRED.as_bytes().to_vec(),
            None,
        )
    };
    let Some(user) = state.preview_user(token) else {
        return expired();
    };
    let Some(public) = state.previewer().workspace(&user).map(|w| w.join("public")) else {
        return expired();
    };
    let Ok(root) = tokio::fs::canonicalize(&public).await else {
        return expired();
    };
    let Some(rel) = safe_relative(path) else {
        return not_found(&root).await;
    };
    let mut file = root.join(&rel);
    if tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_dir()) {
        if !path.is_empty() && !path.ends_with('/') {
            let to = uri.map(|u| u.path().to_string()).unwrap_or_default() + "/";
            return Redirect::to(&to).into_response();
        }
        file = file.join("index.html");
    }
    // A link leading out of the compiled site is refused.
    let Ok(real) = tokio::fs::canonicalize(&file).await else {
        return not_found(&root).await;
    };
    if !real.starts_with(&root) {
        return not_found(&root).await;
    }
    let Ok(meta) = tokio::fs::metadata(&real).await else {
        return not_found(&root).await;
    };
    let mime = mime_of(&real);
    let etag = etag_of(&meta);
    let html = mime.starts_with("text/html");
    if !html
        && headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v == etag)
    {
        return preview_response(StatusCode::NOT_MODIFIED, mime, Vec::new(), Some(&etag));
    }
    let Ok(bytes) = tokio::fs::read(&real).await else {
        return not_found(&root).await;
    };
    if html {
        let bytes = with_frame_script(
            bytes,
            &state.url(&format!(
                "/static/preview-frame.js?v={}",
                super::assets::version()
            )),
        );
        return preview_response(StatusCode::OK, mime, bytes, None);
    }
    preview_response(StatusCode::OK, mime, bytes, Some(&etag))
}

const EXPIRED: &str = "<!DOCTYPE html><meta charset=\"utf-8\"><title>Aperçu expiré</title>\
<p style=\"font:17px system-ui,sans-serif;margin:2rem\">Cet aperçu n'existe plus : \
relancez l'aperçu depuis la page de modification.</p>";

/// The theme's own `404.html`, if it has one.
async fn not_found(root: &std::path::Path) -> Response {
    let body = tokio::fs::read(root.join("404.html"))
        .await
        .unwrap_or_else(|_| b"Page introuvable dans l'aper\xc3\xa7u.".to_vec());
    preview_response(
        StatusCode::NOT_FOUND,
        "text/html; charset=utf-8",
        body,
        None,
    )
}

/// A request path made of plain names only (no `..`, no absolute path).
fn safe_relative(path: &str) -> Option<std::path::PathBuf> {
    let mut out = std::path::PathBuf::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p if p.contains('\\') || p.contains('\0') || p.contains(':') => return None,
            p => out.push(p),
        }
    }
    Some(out)
}

fn preview_response(
    status: StatusCode,
    mime: &'static str,
    body: Vec<u8>,
    etag: Option<&str>,
) -> Response {
    let mut resp = (status, body).into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox; frame-ancestors 'self'",
        ),
    );
    h.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    // The page's origin is opaque (`null`): fonts, always fetched in CORS
    // mode, need this. Reading the files still requires the secret address.
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    match etag.and_then(|e| HeaderValue::from_str(e).ok()) {
        // Images and style sheets: kept by the browser, checked each time
        // (a refresh of the panel then costs almost nothing).
        Some(e) => {
            h.insert(header::ETAG, e);
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-cache"),
            );
        }
        None => {
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        }
    }
    resp
}

fn etag_of(meta: &std::fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("\"{:x}-{modified:x}\"", meta.len())
}

/// Adapts a compiled page for the sandboxed preview:
///
/// - `integrity` attributes are removed: a sandboxed page has an opaque
///   origin, so the browser cannot check them and refuses the style sheet
///   or script (they guard against a tampered CDN; Esquisse serves the files
///   itself);
/// - the small script that keeps the scroll position when the preview
///   panel is refreshed is added before `</body>`.
fn with_frame_script(html: Vec<u8>, src: &str) -> Vec<u8> {
    let tag = format!("<script src=\"{src}\"></script>");
    let text = match String::from_utf8(html) {
        Ok(t) => without_integrity(&t),
        Err(e) => return e.into_bytes(),
    };
    let lower = text.to_ascii_lowercase();
    match lower.rfind("</body>") {
        Some(i) => format!("{}{tag}{}", &text[..i], &text[i..]).into_bytes(),
        None => format!("{text}{tag}").into_bytes(),
    }
}

/// Removes ` integrity="…"` (or `'…'`) attributes.
fn without_integrity(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find(" integrity=") {
        let after = &rest[i + " integrity=".len()..];
        let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            out.push_str(&rest[..i + 1]);
            rest = &rest[i + 1..];
            continue;
        };
        match after[1..].find(quote) {
            Some(end) => {
                out.push_str(&rest[..i]);
                rest = &after[1 + end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

fn mime_of(path: &std::path::Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(
            safe_relative("series/a/index.html"),
            Some("series/a/index.html".into())
        );
        assert_eq!(safe_relative(""), Some("".into()));
        assert_eq!(safe_relative("a/../b"), None);
        assert_eq!(safe_relative("a\\b"), None);
        assert_eq!(safe_relative("/etc//passwd"), Some("etc/passwd".into()));
    }

    #[test]
    fn integrity_attributes_removed() {
        assert_eq!(
            without_integrity(
                r#"<link rel="stylesheet" href="/a.css" integrity="sha256-x+y=="><script src='/b.js' integrity='sha384-z' defer>"#
            ),
            r#"<link rel="stylesheet" href="/a.css"><script src='/b.js' defer>"#
        );
        assert_eq!(
            without_integrity("<p> integrity=sans guillemets"),
            "<p> integrity=sans guillemets"
        );
        assert_eq!(without_integrity("rien"), "rien");
    }

    #[test]
    fn frame_script_before_body_end() {
        let out = with_frame_script(b"<html><BODY>x</BODY></html>".to_vec(), "/s.js");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "<html><BODY>x<script src=\"/s.js\"></script></BODY></html>"
        );
        let out = with_frame_script(b"<p>sans corps".to_vec(), "/s.js");
        assert!(String::from_utf8(out).unwrap().ends_with("</script>"));
    }
}
