//! Preview: the real site, compiled by Hugo, with the entry being edited as
//! it would be published.
//!
//! Each user has a workspace `DATA_DIR/preview/<user>/`:
//!
//! - `site/`: a copy of the working copy, brought up to date before each
//!   build ([`mirror`]); the caller then writes the unsaved entry into it
//!   (the *overlay*), with the same code as a real save. The working copy
//!   itself is never touched.
//! - `public/`: the compiled site, served by the web layer.
//!
//! Hugo's processed images live in a cache shared by every user
//! (`DATA_DIR/cache/hugo-resources`), kept between builds: only the first
//! build of a site is slow. One build runs at a time on the whole instance
//! (several Hugo processes writing the same image cache could corrupt it,
//! and a cached build takes a fraction of a second); for one user, only the
//! most recent request is built, older waiting ones are dropped.

mod hugo;
pub mod mirror;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::Config;
use crate::repo::Repo;

/// Errors of a preview build. Messages are shown to the user, in French.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    /// A more recent request of the same user replaced this one.
    #[error("Un aperçu plus récent a été demandé entre-temps.")]
    Superseded,
    /// Hugo ran but could not build the site (its error lines).
    #[error("Hugo n'a pas pu construire l'aperçu. Votre saisie n'est pas touchée. Détail technique :\n{}", .0.join("\n"))]
    Build(Vec<String>),
    #[error(
        "L'aperçu a pris trop de temps (plus de {0} secondes) et a été abandonné. Votre saisie n'est pas touchée : réessayez, ou publiez sans aperçu."
    )]
    Timeout(u64),
    #[error(
        "L'aperçu est indisponible : Hugo n'est pas installé sur le serveur (« {0} »). Votre saisie n'est pas touchée et vous pouvez publier sans aperçu. Prévenez la personne qui a installé Esquisse (HUGO_BIN)."
    )]
    HugoMissing(String),
    /// The overlay could not be written (message given by the caller).
    #[error("{0}")]
    Prepare(String),
    #[error(
        "L'aperçu n'a pas pu être préparé sur le serveur (disque plein ?). Votre saisie n'est pas touchée : réessayez, ou publiez sans aperçu. Détail technique : {0}."
    )]
    Io(String),
}

/// Settings of the preview service.
#[derive(Debug, Clone)]
pub struct PreviewSettings {
    pub hugo_bin: PathBuf,
    /// Parent of the users' workspaces.
    pub root: PathBuf,
    /// Hugo's cache directory (`HUGO_CACHEDIR`).
    pub cache_dir: PathBuf,
    /// Hugo's resource directory (processed images), shared.
    pub resources_dir: PathBuf,
    /// Longest a build may take.
    pub timeout: Duration,
}

impl PreviewSettings {
    pub fn from_config(config: &Config) -> PreviewSettings {
        PreviewSettings {
            hugo_bin: config.hugo_bin.clone(),
            root: config.data_dir.join("preview"),
            cache_dir: config.data_dir.join("cache/hugo"),
            resources_dir: config.data_dir.join("cache/hugo-resources"),
            timeout: Duration::from_secs(60),
        }
    }
}

/// A successful build.
#[derive(Debug, Clone)]
pub struct Build {
    /// Compiled site.
    pub public_dir: PathBuf,
    /// Content file (relative, `/`-separated) → page address relative to
    /// the preview root (`series/foret-de-brume/`, `""` for the home page).
    pub pages: HashMap<String, String>,
    /// Hugo's warnings (`WARN` lines), shown above the preview.
    pub warnings: Vec<String>,
}

impl Build {
    /// Address of the page of a content file, relative to the preview root.
    pub fn page_of(&self, rel: &Path) -> Option<&str> {
        let key = rel.to_string_lossy().replace('\\', "/");
        self.pages.get(&key).map(String::as_str)
    }
}

#[derive(Default)]
struct Slot {
    /// Held while this user's build runs.
    running: tokio::sync::Mutex<()>,
    /// Number of the most recent request.
    latest: AtomicU64,
}

/// The preview service, shared by all requests.
pub struct Previewer {
    settings: PreviewSettings,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    /// One Hugo build at a time on the instance.
    hugo: tokio::sync::Semaphore,
}

/// Name of the file whose date tells when a workspace was last used.
const STAMP: &str = "last-build";

impl Previewer {
    pub fn new(settings: PreviewSettings) -> Previewer {
        Previewer {
            settings,
            slots: Mutex::new(HashMap::new()),
            hugo: tokio::sync::Semaphore::new(1),
        }
    }

    pub fn settings(&self) -> &PreviewSettings {
        &self.settings
    }

    /// Workspace of a user (`None` for an identifier unfit for a path).
    pub fn workspace(&self, user: &str) -> Option<PathBuf> {
        let safe = !user.is_empty()
            && user != "."
            && user != ".."
            && user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        safe.then(|| self.settings.root.join(user))
    }

    fn slot(&self, user: &str) -> Arc<Slot> {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.entry(user.to_string()).or_default().clone()
    }

    /// Builds the preview of `user`: copies the working copy of `repo` into
    /// the workspace (under the repository's write lock, so no half-written
    /// save is copied), lets `overlay` write the unsaved changes into the
    /// copy, then compiles it with Hugo for `base_url`.
    ///
    /// If the same user asks again while this request waits, this one ends
    /// with [`PreviewError::Superseded`] without building.
    pub async fn build<F>(
        &self,
        repo: &Repo,
        user: &str,
        base_url: &str,
        overlay: F,
    ) -> Result<Build, PreviewError>
    where
        F: FnOnce(&Path) -> Result<(), PreviewError> + Send + 'static,
    {
        let ws = self
            .workspace(user)
            .ok_or_else(|| PreviewError::Io("identifiant d'utilisateur invalide".to_string()))?;
        let slot = self.slot(user);
        let me = slot.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let _running = slot.running.lock().await;
        if slot.latest.load(Ordering::SeqCst) != me {
            return Err(PreviewError::Superseded);
        }
        let _hugo = self
            .hugo
            .acquire()
            .await
            .map_err(|_| PreviewError::Io("service d'aperçu arrêté".to_string()))?;
        if slot.latest.load(Ordering::SeqCst) != me {
            return Err(PreviewError::Superseded);
        }

        let site = ws.join("site");
        let public = ws.join("public");
        {
            let _guard = repo.lock().await;
            let (src, dst) = (repo.dir().to_path_buf(), site.clone());
            let stats = blocking(move || mirror::mirror(&src, &dst).map_err(io_error)).await?;
            tracing::debug!(
                user,
                copied = stats.copied,
                removed = stats.removed,
                "copie d'aperçu à jour"
            );
        }
        let dir = site.clone();
        blocking(move || overlay(&dir)).await?;
        let stamp = ws.join(STAMP);
        blocking(move || std::fs::write(&stamp, b"").map_err(io_error)).await?;

        let base_url = if base_url.ends_with('/') {
            base_url.to_string()
        } else {
            format!("{base_url}/")
        };
        let s = &self.settings;
        let build_args: Vec<&OsStr> = vec![
            OsStr::new("--source"),
            site.as_os_str(),
            OsStr::new("--destination"),
            public.as_os_str(),
            OsStr::new("--baseURL"),
            OsStr::new(&base_url),
            OsStr::new("--buildDrafts"),
            OsStr::new("--buildFuture"),
            OsStr::new("--cleanDestinationDir"),
            OsStr::new("--noBuildLock"),
            OsStr::new("--logLevel"),
            OsStr::new("warn"),
        ];
        let list_args: Vec<&OsStr> = vec![
            OsStr::new("list"),
            OsStr::new("all"),
            OsStr::new("--source"),
            site.as_os_str(),
            OsStr::new("--noBuildLock"),
        ];
        // Through the environment: `hugo list` refuses `--cacheDir`.
        let envs = [
            ("HUGO_RESOURCEDIR", s.resources_dir.as_path()),
            ("HUGO_CACHEDIR", s.cache_dir.as_path()),
        ];
        let started = std::time::Instant::now();
        let (built, listed) = tokio::join!(
            hugo::run(&s.hugo_bin, &build_args, &envs, s.timeout),
            hugo::run(&s.hugo_bin, &list_args, &envs, s.timeout),
        );
        let built = built?;
        let lines = hugo::lines(&built, &site);
        if !built.status.success() {
            let mut errors = hugo::errors(&lines);
            if ws.starts_with("/tmp") {
                errors.push(
                    "(Un Hugo installé en snap ne peut pas lire /tmp : placez DATA_DIR dans votre dossier personnel.)"
                        .to_string(),
                );
            }
            tracing::warn!(user, errors = ?errors, "échec de la compilation d'aperçu");
            return Err(PreviewError::Build(errors));
        }
        let pages = match listed {
            Ok(out) if out.status.success() => hugo::pages(&String::from_utf8_lossy(&out.stdout)),
            Ok(out) => {
                tracing::warn!(stderr = %String::from_utf8_lossy(&out.stderr), "hugo list all a échoué");
                HashMap::new()
            }
            Err(e) => {
                tracing::warn!(error = %e, "hugo list all a échoué");
                HashMap::new()
            }
        };
        tracing::info!(
            user,
            ms = started.elapsed().as_millis() as u64,
            "aperçu compilé"
        );
        Ok(Build {
            public_dir: public,
            pages,
            warnings: hugo::warnings(&lines),
        })
    }

    /// Deletes a user's workspace (at logout).
    pub fn forget(&self, user: &str) {
        if let Some(ws) = self.workspace(user) {
            if let Err(e) = std::fs::remove_dir_all(&ws) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(user, error = %e, "suppression de l'espace d'aperçu impossible");
                }
            }
        }
    }

    /// Deletes workspaces unused for longer than `max_age` (at start-up).
    /// Returns how many were deleted.
    pub fn cleanup(&self, max_age: Duration) -> usize {
        let Ok(dirs) = std::fs::read_dir(&self.settings.root) else {
            return 0;
        };
        let now = std::time::SystemTime::now();
        let mut n = 0;
        for dir in dirs.flatten() {
            let path = dir.path();
            let used = std::fs::metadata(path.join(STAMP))
                .or_else(|_| dir.metadata())
                .and_then(|m| m.modified());
            let old = used.is_ok_and(|t| now.duration_since(t).unwrap_or_default() > max_age);
            if old && std::fs::remove_dir_all(&path).is_ok() {
                n += 1;
            }
        }
        n
    }
}

fn io_error(e: std::io::Error) -> PreviewError {
    PreviewError::Io(e.to_string())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, PreviewError> + Send + 'static,
) -> Result<T, PreviewError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| PreviewError::Io(format!("tâche interrompue ({e})")))?
}
