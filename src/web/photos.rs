//! Photo uploads (kept pending until saved) and interface thumbnails.

use std::path::PathBuf;

use axum::Extension;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};

use super::edit::{self, Notices};
use super::pages::load_contract;
use super::target::Target;
use super::{AppState, Session, error_page};
use crate::content::index::{ENTRY_FILE, entry_dir};
use crate::content::photos;
use crate::images;
use crate::images::pending::PendingKey;

/// Widths of interface thumbnails (a small fixed set keeps the cache small).
pub const THUMB_WIDTHS: [u32; 3] = [160, 320, 640];

/// Pending photos of `session` for an entry.
pub fn pending_key(target: &Target, session: &Session) -> Option<PendingKey> {
    match target {
        Target::Entry { ct, slug } if ct.photos => Some(PendingKey {
            type_id: ct.id.clone(),
            slug: slug.clone(),
            user: session.user.id.clone(),
        }),
        _ => None,
    }
}

/// Image files of an entry folder, by name.
pub fn folder_images(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_image_name(n) && photos::is_safe_src(n))
        .collect();
    names.sort();
    names
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".jpg", ".jpeg", ".png", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn photo_target(
    state: &AppState,
    session: &Session,
    type_id: &str,
    slug: &str,
) -> Result<(Target, PathBuf), Box<Response>> {
    let contract = load_contract(state, session)?;
    let not_found = || {
        Box::new(error_page(
            state,
            Some(session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "Ce contenu n'existe pas (ou plus), ou n'a pas de photos.",
        ))
    };
    let ct = contract
        .content_type(type_id)
        .filter(|ct| ct.photos)
        .ok_or_else(not_found)?;
    let dir = entry_dir(state.repo().dir(), ct, slug).ok_or_else(not_found)?;
    Ok((
        Target::Entry {
            ct: ct.clone(),
            slug: slug.to_string(),
        },
        dir,
    ))
}

/// Minimal JSON string escaping (the interface script reads these answers).
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003c"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json(status: StatusCode, body: String) -> Response {
    let mut resp = (status, body).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp
}

/// Result of one uploaded file.
struct Uploaded {
    original: String,
    /// Final name and shooting date, or the error.
    result: Result<(String, Option<String>), String>,
}

/// Reads a file field, refusing anything above the size limit without
/// keeping it in memory.
async fn read_limited(
    field: &mut axum::extract::multipart::Field<'_>,
    max: u64,
) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) => {
                if (data.len() + chunk.len()) as u64 > max {
                    // Drain the rest without storing it.
                    while let Ok(Some(_)) = field.chunk().await {}
                    return Err(format!(
                        "Photo trop volumineuse (plus de {} Mo).",
                        max / (1024 * 1024)
                    ));
                }
                data.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(data),
            Err(_) => {
                return Err(
                    "L'envoi a été interrompu avant la fin. Réessayez cette photo.".to_string(),
                );
            }
        }
    }
}

pub async fn upload(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug)): Path<(String, String)>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let wants_json = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"));
    let (target, dir) = match photo_target(&state, &session, &type_id, &slug) {
        Ok(x) => x,
        Err(resp) => {
            return if wants_json {
                json(
                    StatusCode::NOT_FOUND,
                    r#"{"ok":false,"error":"Contenu introuvable."}"#.to_string(),
                )
            } else {
                *resp
            };
        }
    };
    if let Err(holder) = state
        .locks()
        .check_write(&target.lock_key(), &session.user.id)
    {
        let msg = format!(
            "{} modifie ce contenu : les photos n'ont pas été ajoutées.",
            holder.user_name
        );
        return if wants_json {
            json(
                StatusCode::CONFLICT,
                format!(r#"{{"ok":false,"error":{}}}"#, json_str(&msg)),
            )
        } else {
            error_page(
                &state,
                Some(&session),
                StatusCode::CONFLICT,
                "Envoi impossible",
                &msg,
            )
        };
    }
    let Some(key) = pending_key(&target, &session) else {
        return error_page(
            &state,
            Some(&session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "",
        );
    };
    let settings = state.image_settings();

    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut uploaded: Vec<Uploaded> = Vec::new();
    loop {
        let mut field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                tracing::warn!(error = %e, "envoi de photos interrompu");
                uploaded.push(Uploaded {
                    original: String::new(),
                    result: Err("L'envoi a été interrompu avant la fin. Réessayez.".to_string()),
                });
                break;
            }
        };
        let name = field.name().unwrap_or("").to_string();
        match field.file_name().map(str::to_string) {
            Some(original) if name == "photo" => {
                if original.is_empty() {
                    // Empty file input of a plain form.
                    while let Ok(Some(_)) = field.chunk().await {}
                    continue;
                }
                let result = match read_limited(&mut field, settings.max_bytes).await {
                    Err(e) => Err(e),
                    Ok(bytes) => {
                        process_and_store(&state, &key, &dir, &original, bytes, settings).await
                    }
                };
                uploaded.push(Uploaded { original, result });
            }
            _ => {
                let value = field.text().await.unwrap_or_default();
                pairs.push((name, value));
            }
        }
    }

    for u in &uploaded {
        match &u.result {
            Ok((n, _)) => {
                tracing::info!(user = %session.user.id, target = %target.path(), photo = %n, "photo en attente")
            }
            Err(e) => {
                tracing::warn!(user = %session.user.id, target = %target.path(), original = ?u.original, error = %e, "photo refusée")
            }
        }
    }

    if wants_json {
        return match uploaded.first() {
            Some(Uploaded {
                result: Ok((name, taken)),
                ..
            }) => json(
                StatusCode::OK,
                format!(
                    r#"{{"ok":true,"name":{},"thumb":{},"taken":{}}}"#,
                    json_str(name),
                    json_str(&thumb_url(&state, &target, name, true, 320)),
                    taken
                        .as_deref()
                        .map(json_str)
                        .unwrap_or_else(|| "null".to_string())
                ),
            ),
            Some(Uploaded { result: Err(e), .. }) => json(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!(r#"{{"ok":false,"error":{}}}"#, json_str(e)),
            ),
            None => json(
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"ok":false,"error":"Aucune photo reçue."}"#.to_string(),
            ),
        };
    }

    // Plain form: show the form again, with what was typed and the result.
    let ok = uploaded.iter().filter(|u| u.result.is_ok()).count();
    let errors: Vec<String> = uploaded
        .iter()
        .filter_map(|u| {
            u.result.as_ref().err().map(|e| {
                if u.original.is_empty() {
                    e.clone()
                } else {
                    format!("« {} » : {e}", u.original)
                }
            })
        })
        .collect();
    let notice = match ok {
        0 if errors.is_empty() => Some("Aucune photo choisie.".to_string()),
        0 => None,
        1 => Some("1 photo ajoutée. Elle sera publiée à l'enregistrement.".to_string()),
        n => Some(format!(
            "{n} photos ajoutées. Elles seront publiées à l'enregistrement."
        )),
    };
    let error = (!errors.is_empty()).then(|| errors.join(" "));
    edit::redisplay_with(
        &state,
        &session,
        &target,
        &pairs,
        if errors.is_empty() {
            StatusCode::OK
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        },
        Notices { notice, error },
    )
}

async fn process_and_store(
    state: &AppState,
    key: &PendingKey,
    dir: &std::path::Path,
    original: &str,
    bytes: Vec<u8>,
    settings: images::Settings,
) -> Result<(String, Option<String>), String> {
    let Ok(_permit) = state.image_slots().acquire().await else {
        return Err("Traitement des photos indisponible.".to_string());
    };
    let processed = tokio::task::spawn_blocking(move || images::process(&bytes, &settings))
        .await
        .map_err(|_| "Traitement de la photo interrompu.".to_string())?
        .map_err(|e| e.to_string())?;
    let wanted = images::clean_name(original);
    let dir = dir.to_path_buf();
    let taken = processed.taken.map(|d| d.format("%Y-%m-%d").to_string());
    state
        .pending()
        .add(key, &wanted, &processed.jpeg, |n| {
            n == ENTRY_FILE || dir.join(n).exists()
        })
        .map(|name| (name, taken))
        .map_err(|e| {
            tracing::error!(error = %e, "écriture d'une photo en attente impossible");
            "Enregistrement temporaire de la photo impossible (espace disque ?).".to_string()
        })
}

/// URL of an interface thumbnail.
pub fn thumb_url(
    state: &AppState,
    target: &Target,
    name: &str,
    pending: bool,
    width: u32,
) -> String {
    let Target::Entry { ct, slug } = target else {
        return String::new();
    };
    let p = if pending { "&pending=1" } else { "" };
    state.url(&format!("/thumb/{}/{slug}/{name}?w={width}{p}", ct.id))
}

#[derive(serde::Deserialize)]
pub struct ThumbQuery {
    w: Option<u32>,
    pending: Option<String>,
}

pub async fn thumb(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug, name)): Path<(String, String, String)>,
    Query(q): Query<ThumbQuery>,
) -> Response {
    let not_found = || (StatusCode::NOT_FOUND, "introuvable").into_response();
    let Ok((target, dir)) = photo_target(&state, &session, &type_id, &slug) else {
        return not_found();
    };
    if !photos::is_safe_src(&name) || !is_image_name(&name) {
        return not_found();
    }
    let source = if q.pending.is_some() {
        match pending_key(&target, &session).and_then(|k| state.pending().path(&k, &name)) {
            Some(p) => p,
            None => return not_found(),
        }
    } else {
        let p = dir.join(&name);
        if !p.is_file() {
            return not_found();
        }
        p
    };
    let width = q.w.filter(|w| THUMB_WIDTHS.contains(w)).unwrap_or(320);
    match cached_thumb(&state, &source, width).await {
        Ok(bytes) => {
            let mut resp = bytes.into_response();
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=86400"),
            );
            resp
        }
        Err(e) => {
            tracing::warn!(path = %source.display(), error = %e, "vignette impossible");
            not_found()
        }
    }
}

/// Thumbnail from the cache, generated on the first request. The cache key
/// depends on the file's path, size and modification time.
async fn cached_thumb(
    state: &AppState,
    source: &std::path::Path,
    width: u32,
) -> Result<Vec<u8>, String> {
    use sha2::{Digest, Sha256};
    let meta = std::fs::metadata(source).map_err(|e| e.to_string())?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let key = format!("{}|{}|{mtime}|{width}", source.display(), meta.len());
    let hash: String = Sha256::digest(key.as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect();
    let cache_dir = state.thumbs_dir();
    let cached = cache_dir.join(format!("{hash}.jpg"));
    if let Ok(bytes) = std::fs::read(&cached) {
        return Ok(bytes);
    }
    let bytes = std::fs::read(source).map_err(|e| e.to_string())?;
    let settings = state.image_settings();
    let _permit = state
        .image_slots()
        .acquire()
        .await
        .map_err(|e| e.to_string())?;
    let thumb = tokio::task::spawn_blocking(move || images::thumbnail(&bytes, width, &settings))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if std::fs::create_dir_all(&cache_dir).is_ok() {
        let _ = crate::content::write::write_bytes_atomic(&cached, &thumb);
    }
    Ok(thumb)
}
