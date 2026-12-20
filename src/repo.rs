//! Git working copy, driven through the `git` binary.
//!
//! Every command runs with a timeout and a non-interactive environment.
//! Write operations require a [`WriteGuard`], obtained from [`Repo::lock`]:
//! a single mutex serialises every write to the working copy.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use tokio::process::Command;
use tokio::sync::{Mutex, MutexGuard};

use crate::config::{Config, GitAuth, KnownHosts};

/// Maximum duration of a single Git command.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Errors raised by Git operations. Messages are in French and never contain
/// credentials.
#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    #[error("impossible de lancer git : {0}")]
    Spawn(#[source] std::io::Error),
    #[error("la commande « git {command} » n'a pas répondu en {secs} secondes")]
    Timeout { command: String, secs: u64 },
    #[error("la commande « git {command} » a échoué : {summary}")]
    Failed {
        command: String,
        /// Last meaningful lines of the error output (shown).
        summary: String,
        /// Whole error output, without secrets (used to classify errors).
        detail: String,
    },
    #[error(
        "le dépôt local et le dépôt distant ont divergé (des modifications ont été faites des deux côtés) ; rien n'a été perdu, mais une intervention technique est nécessaire"
    )]
    Diverged,
    #[error("le dépôt distant a été modifié entre-temps ; l'envoi a été refusé")]
    Rejected,
    #[error("{0} n'est pas un dépôt Git")]
    NotARepo(PathBuf),
    #[error("le dépôt est sur la branche « {actual} » au lieu de « {expected} »")]
    WrongBranch { expected: String, actual: String },
    #[error("le dossier {0} existe déjà et n'est pas un clone du dépôt")]
    DirNotEmpty(PathBuf),
}

/// Commit author.
#[derive(Debug, Clone)]
pub struct Author {
    pub name: String,
    pub email: String,
}

/// Proof that the write lock is held.
pub struct WriteGuard<'a> {
    _guard: MutexGuard<'a, ()>,
}

/// How to reach the remote.
#[derive(Debug, Clone)]
pub struct Remote {
    pub url: String,
    pub auth: GitAuth,
}

/// A Git working copy.
pub struct Repo {
    dir: PathBuf,
    branch: String,
    /// Whether a remote named `origin` exists (false for a purely local `SITE_DIR`).
    has_remote: bool,
    /// Extra environment for commands that talk to the remote.
    env: Vec<(String, String)>,
    /// Values to scrub from any message.
    secrets: Vec<String>,
    timeout: Duration,
    write_lock: Mutex<()>,
}

impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repo")
            .field("dir", &self.dir)
            .field("branch", &self.branch)
            .field("has_remote", &self.has_remote)
            .finish_non_exhaustive()
    }
}

impl Repo {
    /// Opens the working copy described by the configuration: `SITE_DIR` as
    /// is, or a clone of `GIT_REPO` in `DATA_DIR/repo` (cloned if missing,
    /// fast-forwarded otherwise).
    pub async fn from_config(config: &Config) -> Result<Repo, RepoError> {
        let auth = match &config.git_auth {
            GitAuth::SshKey(key, _) => GitAuth::SshKey(
                key.clone(),
                known_hosts_file(config).map_err(RepoError::Spawn)?,
            ),
            other => other.clone(),
        };
        let remote = config.git_repo.as_ref().map(|url| Remote {
            url: url.clone(),
            auth,
        });
        match &config.site_dir {
            Some(dir) => Repo::open(dir, &config.git_branch, remote.map(|r| r.auth)).await,
            None => {
                // Invariant: the configuration requires GIT_REPO when SITE_DIR is absent.
                let Some(remote) = remote else {
                    return Err(RepoError::NotARepo(config.repo_dir()));
                };
                Repo::clone_or_open(&config.repo_dir(), &config.git_branch, &remote).await
            }
        }
    }

    /// Clones `remote` into `dir` if needed, otherwise opens it and pulls.
    pub async fn clone_or_open(
        dir: &Path,
        branch: &str,
        remote: &Remote,
    ) -> Result<Repo, RepoError> {
        if dir.join(".git").exists() {
            let repo = Repo::open(dir, branch, Some(remote.auth.clone())).await?;
            if repo.has_remote {
                let guard = repo.lock().await;
                repo.pull(&guard).await?;
            }
            return Ok(repo);
        }
        if dir.exists()
            && std::fs::read_dir(dir)
                .map(|mut d| d.next().is_some())
                .unwrap_or(true)
        {
            return Err(RepoError::DirNotEmpty(dir.to_path_buf()));
        }
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(RepoError::Spawn)?;
        }
        let (env, secrets) = auth_env(&remote.auth);
        let runner = Runner {
            env: &env,
            secrets: &secrets,
            timeout: GIT_TIMEOUT,
        };
        let dir_str = dir.to_string_lossy().to_string();
        runner
            .run(
                None,
                &[
                    "clone",
                    "--quiet",
                    "--branch",
                    branch,
                    "--",
                    &remote.url,
                    &dir_str,
                ],
            )
            .await?;
        tracing::info!(dir = %dir.display(), "dépôt cloné");
        Repo::open(dir, branch, Some(remote.auth.clone())).await
    }

    /// Opens an existing working copy without touching it.
    pub async fn open(dir: &Path, branch: &str, auth: Option<GitAuth>) -> Result<Repo, RepoError> {
        let (env, secrets) = auth_env(&auth.unwrap_or(GitAuth::None));
        let mut repo = Repo {
            dir: dir.to_path_buf(),
            branch: branch.to_string(),
            has_remote: false,
            env,
            secrets,
            timeout: GIT_TIMEOUT,
            write_lock: Mutex::new(()),
        };
        // The directory must be the root of a repository, not merely inside one.
        match repo.git(&["rev-parse", "--show-toplevel"]).await {
            Ok(top) => {
                let same = match (
                    std::fs::canonicalize(top.trim()),
                    std::fs::canonicalize(dir),
                ) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                };
                if !same {
                    return Err(RepoError::NotARepo(dir.to_path_buf()));
                }
            }
            Err(RepoError::Failed { .. }) => return Err(RepoError::NotARepo(dir.to_path_buf())),
            Err(e) => return Err(e),
        }
        let current = repo.git(&["symbolic-ref", "--short", "HEAD"]).await?;
        let current = current.trim();
        if current != branch {
            return Err(RepoError::WrongBranch {
                expected: branch.to_string(),
                actual: current.to_string(),
            });
        }
        repo.has_remote = repo
            .git(&["config", "--get", "remote.origin.url"])
            .await
            .is_ok();
        Ok(repo)
    }

    /// Root of the working copy.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Published branch.
    pub fn branch(&self) -> &str {
        &self.branch
    }

    /// Whether the working copy has a remote to pull from and push to.
    pub fn has_remote(&self) -> bool {
        self.has_remote
    }

    /// Changes the timeout of every subsequent command (tests).
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Takes the write lock. Every write operation needs the returned guard.
    pub async fn lock(&self) -> WriteGuard<'_> {
        WriteGuard {
            _guard: self.write_lock.lock().await,
        }
    }

    /// Takes the write lock if nobody holds it.
    pub fn try_lock(&self) -> Option<WriteGuard<'_>> {
        self.write_lock
            .try_lock()
            .ok()
            .map(|g| WriteGuard { _guard: g })
    }

    /// Runs a Git command in the working copy and returns its standard output.
    pub async fn git(&self, args: &[&str]) -> Result<String, RepoError> {
        Runner {
            env: &self.env,
            secrets: &self.secrets,
            timeout: self.timeout,
        }
        .run(Some(&self.dir), args)
        .await
    }

    /// Fetches the remote branch and fast-forwards the local branch.
    /// A local branch ahead of the remote is left untouched; a divergence is
    /// reported as [`RepoError::Diverged`] without modifying anything.
    pub async fn pull(&self, _guard: &WriteGuard<'_>) -> Result<(), RepoError> {
        if !self.has_remote {
            return Ok(());
        }
        let tracking = self.tracking_ref();
        let refspec = format!("+refs/heads/{}:{tracking}", self.branch);
        self.git(&["fetch", "--quiet", "origin", &refspec]).await?;
        if self.is_ancestor(&tracking, "HEAD").await? {
            // Up to date, or local commits not yet pushed.
            return Ok(());
        }
        if !self.is_ancestor("HEAD", &tracking).await? {
            return Err(RepoError::Diverged);
        }
        self.git(&["merge", "--quiet", "--ff-only", &tracking])
            .await?;
        Ok(())
    }

    /// `git status --porcelain` lines.
    pub async fn status(&self) -> Result<Vec<String>, RepoError> {
        let out = self
            .git(&["status", "--porcelain", "--untracked-files=all"])
            .await?;
        Ok(out.lines().map(str::to_string).collect())
    }

    /// Stages paths (relative to the working copy).
    pub async fn add(&self, _guard: &WriteGuard<'_>, paths: &[&Path]) -> Result<(), RepoError> {
        let mut args = vec!["add".to_string(), "--".to_string()];
        args.extend(paths.iter().map(|p| p.to_string_lossy().to_string()));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.git(&refs).await?;
        Ok(())
    }

    /// Removes a path (recursively) from the index and the working copy.
    pub async fn rm(&self, _guard: &WriteGuard<'_>, path: &Path) -> Result<(), RepoError> {
        let p = path.to_string_lossy().to_string();
        self.git(&["rm", "-r", "--quiet", "--ignore-unmatch", "--", &p])
            .await?;
        Ok(())
    }

    /// Commits the staged changes. Returns `false` (and commits nothing) when
    /// nothing is staged. The committer is the author: the clone has no Git
    /// identity of its own.
    pub async fn commit(
        &self,
        _guard: &WriteGuard<'_>,
        author: &Author,
        message: &str,
    ) -> Result<bool, RepoError> {
        match self.git(&["diff", "--cached", "--quiet"]).await {
            Ok(_) => return Ok(false),
            Err(RepoError::Failed { .. }) => {}
            Err(e) => return Err(e),
        }
        let author_arg = format!("{} <{}>", author.name, author.email);
        let mut env = self.env.clone();
        env.push(("GIT_COMMITTER_NAME".into(), author.name.clone()));
        env.push(("GIT_COMMITTER_EMAIL".into(), author.email.clone()));
        Runner {
            env: &env,
            secrets: &self.secrets,
            timeout: self.timeout,
        }
        .run(
            Some(&self.dir),
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "--no-verify",
                "--author",
                &author_arg,
                "-m",
                message,
            ],
        )
        .await?;
        Ok(true)
    }

    /// Pushes the local branch. A non fast-forward refusal is reported as
    /// [`RepoError::Rejected`]. Never forces.
    pub async fn push(&self, _guard: &WriteGuard<'_>) -> Result<(), RepoError> {
        if !self.has_remote {
            return Ok(());
        }
        let refspec = format!("HEAD:refs/heads/{}", self.branch);
        match self
            .git(&["push", "--quiet", "--no-verify", "origin", &refspec])
            .await
        {
            Ok(_) => {
                // Keep the remote-tracking ref in sync without another fetch.
                let tracking = self.tracking_ref();
                self.git(&["update-ref", &tracking, "HEAD"]).await?;
                Ok(())
            }
            Err(RepoError::Failed { detail, .. })
                if detail.contains("[rejected]")
                    || detail.contains("non-fast-forward")
                    || detail.contains("fetch first") =>
            {
                Err(RepoError::Rejected)
            }
            Err(e) => Err(e),
        }
    }

    /// Current commit id.
    pub async fn head(&self) -> Result<String, RepoError> {
        Ok(self.git(&["rev-parse", "HEAD"]).await?.trim().to_string())
    }

    /// Moves the branch back to `rev`, keeping uncommitted changes
    /// (`git reset --keep`). Only used to drop a local commit that could not
    /// be pushed, so that the working copy matches the published history.
    pub async fn reset_keep(&self, _guard: &WriteGuard<'_>, rev: &str) -> Result<(), RepoError> {
        self.git(&["reset", "--quiet", "--keep", rev]).await?;
        Ok(())
    }

    /// Number of local commits not yet on the remote-tracking branch
    /// (left by a crash between commit and push).
    pub async fn unpushed_count(&self) -> Result<usize, RepoError> {
        if !self.has_remote {
            return Ok(0);
        }
        let range = format!("{}..HEAD", self.tracking_ref());
        let out = self.git(&["rev-list", "--count", &range]).await?;
        Ok(out.trim().parse().unwrap_or(0))
    }

    /// Ids of the local commits not yet on the remote-tracking branch.
    pub async fn unpushed_ids(&self) -> Result<Vec<String>, RepoError> {
        if !self.has_remote {
            return Ok(Vec::new());
        }
        let range = format!("{}..HEAD", self.tracking_ref());
        let out = self.git(&["rev-list", &range]).await?;
        Ok(out.lines().map(|l| l.trim().to_string()).collect())
    }

    /// Problems worth reporting at startup: uncommitted files, unpushed
    /// commits. Nothing is modified.
    pub async fn health_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        match self.status().await {
            Ok(lines) if !lines.is_empty() => {
                let shown: Vec<&str> = lines.iter().take(10).map(String::as_str).collect();
                warnings.push(format!(
                    "le dépôt {} contient {} fichier(s) modifié(s) non enregistré(s) (reste d'un arrêt brutal ?) : {}",
                    self.dir.display(),
                    lines.len(),
                    shown.join(", ")
                ));
            }
            Ok(_) => {}
            Err(e) => warnings.push(format!("état du dépôt illisible : {e}")),
        }
        match self.unpushed_count().await {
            Ok(0) => {}
            Ok(n) => warnings.push(format!(
                "{n} commit(s) local(aux) non encore publié(s) : ils partiront avec le prochain enregistrement"
            )),
            Err(e) => warnings.push(format!("comparaison avec le dépôt distant impossible : {e}")),
        }
        warnings
    }

    fn tracking_ref(&self) -> String {
        format!("refs/remotes/origin/{}", self.branch)
    }

    async fn is_ancestor(&self, a: &str, b: &str) -> Result<bool, RepoError> {
        match self.git(&["merge-base", "--is-ancestor", a, b]).await {
            Ok(_) => Ok(true),
            Err(RepoError::Failed { .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// File of trusted SSH host keys: `GIT_SSH_KNOWN_HOSTS` as given, or its
/// content written to `DATA_DIR/ssh_known_hosts`.
fn known_hosts_file(config: &Config) -> std::io::Result<Option<PathBuf>> {
    match &config.ssh_known_hosts {
        Some(KnownHosts::File(path)) => Ok(Some(path.clone())),
        Some(KnownHosts::Content(text)) => {
            std::fs::create_dir_all(&config.data_dir)?;
            let path = config.data_dir.join("ssh_known_hosts");
            let mut text = text.trim().to_string();
            text.push('\n');
            std::fs::write(&path, text)?;
            Ok(Some(path))
        }
        None => {
            tracing::warn!(
                "GIT_SSH_KNOWN_HOSTS absente : la clé d'un serveur Git inconnu sera acceptée au premier contact (GitHub est déjà connu de l'image Docker)"
            );
            Ok(None)
        }
    }
}

/// Environment variables carrying the remote credentials, and the secret
/// values to scrub from messages.
fn auth_env(auth: &GitAuth) -> (Vec<(String, String)>, Vec<String>) {
    match auth {
        GitAuth::None => (Vec::new(), Vec::new()),
        GitAuth::SshKey(key, known_hosts) => {
            let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
            // Known host keys: checked strictly. Otherwise the system file
            // (GitHub's keys in the Docker image) is still checked, and an
            // unknown server is trusted on first contact.
            let hosts = match known_hosts {
                Some(file) => format!(
                    "-o StrictHostKeyChecking=yes -o UserKnownHostsFile={}",
                    quote(file)
                ),
                None => "-o StrictHostKeyChecking=accept-new".to_string(),
            };
            (
                vec![(
                    "GIT_SSH_COMMAND".into(),
                    format!(
                        "ssh -i {} -o IdentitiesOnly=yes {hosts} -o BatchMode=yes",
                        quote(key)
                    ),
                )],
                Vec::new(),
            )
        }
        GitAuth::Token(token) => {
            // The token travels in an HTTP header passed through the
            // environment: it is never written in the URL, in .git/config,
            // nor visible in the process arguments.
            let basic = base64::engine::general_purpose::STANDARD
                .encode(format!("x-access-token:{}", token.expose()));
            (
                vec![
                    ("GIT_CONFIG_COUNT".into(), "1".into()),
                    ("GIT_CONFIG_KEY_0".into(), "http.extraHeader".into()),
                    (
                        "GIT_CONFIG_VALUE_0".into(),
                        format!("Authorization: Basic {basic}"),
                    ),
                ],
                vec![token.expose().clone(), basic],
            )
        }
    }
}

struct Runner<'a> {
    env: &'a [(String, String)],
    secrets: &'a [String],
    timeout: Duration,
}

impl Runner<'_> {
    async fn run(&self, dir: Option<&Path>, args: &[&str]) -> Result<String, RepoError> {
        let mut cmd = Command::new("git");
        if let Some(dir) = dir {
            cmd.arg("-C").arg(dir);
        }
        cmd.args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for (k, v) in self.env {
            cmd.env(k, v);
        }
        let label = self.label(args);
        let child = cmd.spawn().map_err(RepoError::Spawn)?;
        let output = match tokio::time::timeout(self.timeout, child.wait_with_output()).await {
            Ok(result) => result.map_err(RepoError::Spawn)?,
            Err(_) => {
                return Err(RepoError::Timeout {
                    command: label,
                    secs: self.timeout.as_secs(),
                });
            }
        };
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let summary = self.summarize(&output.stderr, &output.stdout);
            let detail = self.scrub(&String::from_utf8_lossy(&output.stderr));
            tracing::debug!(command = %label, %summary, "échec d'une commande git");
            Err(RepoError::Failed {
                command: label,
                summary,
                detail,
            })
        }
    }

    /// Command name for messages: the subcommand only (arguments may contain
    /// commit messages or URLs).
    fn label(&self, args: &[&str]) -> String {
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if *a == "-c" {
                it.next();
                continue;
            }
            return (*a).to_string();
        }
        String::new()
    }

    /// Replaces every secret value by `***`.
    fn scrub(&self, text: &str) -> String {
        let mut out = text.to_string();
        for secret in self.secrets {
            if !secret.is_empty() {
                out = out.replace(secret.as_str(), "***");
            }
        }
        out
    }

    /// Last meaningful lines of the error output, without secrets.
    fn summarize(&self, stderr: &[u8], stdout: &[u8]) -> String {
        let text = if stderr.iter().any(|b| !b.is_ascii_whitespace()) {
            String::from_utf8_lossy(stderr)
        } else {
            String::from_utf8_lossy(stdout)
        };
        // `hint:` lines are advice for humans at a terminal, not the error.
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("hint:"))
            .collect();
        let start = lines.len().saturating_sub(4);
        let mut summary = self.scrub(&lines[start..].join(" / "));
        if summary.chars().count() > 500 {
            summary = summary.chars().take(500).collect::<String>() + "…";
        }
        if summary.is_empty() {
            summary = "aucun message".to_string();
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Secret;

    #[test]
    fn token_is_scrubbed_from_messages() {
        let (env, secrets) = auth_env(&GitAuth::Token(Secret("tok123".into())));
        assert!(env.iter().all(|(_, v)| !v.contains("tok123")));
        let runner = Runner {
            env: &env,
            secrets: &secrets,
            timeout: GIT_TIMEOUT,
        };
        let s = runner.summarize(b"fatal: https://tok123@host/ failed", b"");
        assert!(!s.contains("tok123"), "{s}");
    }

    #[test]
    fn ssh_host_keys_are_strict_when_known() {
        let key = PathBuf::from("/run/secrets/cle");
        let (env, _) = auth_env(&GitAuth::SshKey(key.clone(), None));
        assert!(
            env[0].1.contains("StrictHostKeyChecking=accept-new"),
            "{}",
            env[0].1
        );
        let hosts = PathBuf::from("/data/ssh_known_hosts");
        let (env, _) = auth_env(&GitAuth::SshKey(key, Some(hosts)));
        assert!(
            env[0].1.contains(
                "-o StrictHostKeyChecking=yes -o UserKnownHostsFile='/data/ssh_known_hosts'"
            ),
            "{}",
            env[0].1
        );
    }

    #[test]
    fn label_skips_config_options() {
        let runner = Runner {
            env: &[],
            secrets: &[],
            timeout: GIT_TIMEOUT,
        };
        assert_eq!(runner.label(&["-c", "a=b", "commit", "-m", "x"]), "commit");
    }

    #[tokio::test]
    async fn timeout_is_enforced() {
        let runner = Runner {
            env: &[],
            secrets: &[],
            timeout: Duration::from_millis(1),
        };
        // `git help` with a pager-free environment is fast but not 1 ms fast;
        // use a command that waits on stdin-less input to be safe.
        let res = runner
            .run(None, &["-c", "alias.slow=!sleep 2", "slow"])
            .await;
        assert!(matches!(res, Err(RepoError::Timeout { .. })), "{res:?}");
    }
}

/// What a transaction step prepared: files to stage and the commit message.
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    /// Paths (relative to the working copy) written by the step.
    pub add: Vec<PathBuf>,
    /// Paths (relative) to remove with `git rm -r`.
    pub remove: Vec<PathBuf>,
    pub message: String,
}

/// Result of a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxOutcome {
    /// A commit was made and pushed.
    Committed,
    /// Nothing to commit.
    Unchanged,
}

/// Errors of a transaction.
#[derive(Debug, thiserror::Error)]
pub enum TxError {
    /// The content changed elsewhere in a way that prevents applying the
    /// change (message shown to the user).
    #[error("{0}")]
    Conflict(String),
    /// The change itself is invalid (message shown to the user).
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Repo(#[from] RepoError),
}

/// Message shown when the publication to undo is no longer the last one.
pub const MOVED_MESSAGE: &str = "Quelqu'un a publié entre-temps : la publication à annuler n'est plus la dernière. Voici l'historique à jour.";

/// Message shown when the remote moved and the change cannot be re-applied.
pub const CONFLICT_MESSAGE: &str = "Le site a été modifié ailleurs entre-temps : rechargez la page. Votre saisie est conservée ci-dessous.";

impl Repo {
    /// Runs a write transaction under the write lock:
    /// pull, apply the change (`step` writes files and returns what to
    /// commit, or `None` if there is nothing to do), stage, commit, push.
    ///
    /// If the push is refused because the remote moved, the local commit is
    /// dropped, the working copy fast-forwarded, and `step` is run once more
    /// on the new state ("re-apply if possible"). On any failure the working
    /// copy is put back to the published state: nothing half-done remains.
    pub async fn transaction<F>(&self, author: &Author, mut step: F) -> Result<TxOutcome, TxError>
    where
        F: FnMut(&Path) -> Result<Option<Prepared>, TxError>,
    {
        let guard = self.lock().await;
        self.pull(&guard).await?;
        for attempt in 0..2 {
            let before = self.head().await?;
            let Some(prepared) = step(&self.dir)? else {
                return Ok(TxOutcome::Unchanged);
            };
            match self.commit_prepared(&guard, author, &prepared).await {
                Ok(false) => {
                    self.restore(&guard, &before, &prepared).await;
                    return Ok(TxOutcome::Unchanged);
                }
                Ok(true) => {}
                Err(e) => {
                    self.restore(&guard, &before, &prepared).await;
                    return Err(e.into());
                }
            }
            match self.push(&guard).await {
                Ok(()) => return Ok(TxOutcome::Committed),
                Err(RepoError::Rejected) => {
                    tracing::warn!(attempt, "envoi refusé : le dépôt distant a avancé");
                    self.restore(&guard, &before, &prepared).await;
                    if attempt == 0 {
                        self.pull(&guard).await?;
                        continue;
                    }
                    return Err(TxError::Conflict(CONFLICT_MESSAGE.to_string()));
                }
                Err(e) => {
                    self.restore(&guard, &before, &prepared).await;
                    return Err(e.into());
                }
            }
        }
        Err(TxError::Conflict(CONFLICT_MESSAGE.to_string()))
    }

    /// Undoes the last commit of the branch with a new commit (`git revert`),
    /// never by rewriting history. `expected` is the commit the user saw and
    /// confirmed: if the branch moved since (after the pull), nothing is done
    /// and [`TxError::Conflict`] says so. On any failure the working copy is
    /// put back to the published state.
    pub async fn revert_last(
        &self,
        author: &Author,
        expected: &str,
        message: &str,
    ) -> Result<TxOutcome, TxError> {
        let guard = self.lock().await;
        self.pull(&guard).await?;
        let before = self.head().await?;
        if before != expected {
            return Err(TxError::Conflict(MOVED_MESSAGE.to_string()));
        }
        let result = async {
            self.git(&["revert", "--no-commit", "--no-edit", &before])
                .await?;
            self.commit(&guard, author, message).await
        }
        .await;
        match result {
            Ok(false) => {
                self.reset_merge(&guard, &before).await;
                return Ok(TxOutcome::Unchanged);
            }
            Ok(true) => {}
            Err(e) => {
                self.reset_merge(&guard, &before).await;
                return Err(e.into());
            }
        }
        match self.push(&guard).await {
            Ok(()) => Ok(TxOutcome::Committed),
            Err(RepoError::Rejected) => {
                // Someone published meanwhile: the confirmed publication is
                // no longer the last one.
                self.reset_merge(&guard, &before).await;
                if let Err(e) = self.pull(&guard).await {
                    tracing::error!(error = %e, "mise à jour après un envoi refusé impossible");
                }
                Err(TxError::Conflict(MOVED_MESSAGE.to_string()))
            }
            Err(e) => {
                self.reset_merge(&guard, &before).await;
                Err(e.into())
            }
        }
    }

    /// Puts branch, index and working tree back to `rev` after a revert that
    /// did not go through (`git revert --quit`, then `git reset --merge`:
    /// drops the staged revert and the local commit, if any; neither was
    /// pushed).
    async fn reset_merge(&self, _guard: &WriteGuard<'_>, rev: &str) {
        let _ = self.git(&["revert", "--quit"]).await;
        if let Err(e) = self.git(&["reset", "--quiet", "--merge", rev]).await {
            tracing::error!(error = %e, "impossible de revenir à l'état publié après une annulation");
        }
    }

    async fn commit_prepared(
        &self,
        guard: &WriteGuard<'_>,
        author: &Author,
        prepared: &Prepared,
    ) -> Result<bool, RepoError> {
        for path in &prepared.remove {
            self.rm(guard, path).await?;
        }
        if !prepared.add.is_empty() {
            let paths: Vec<&Path> = prepared.add.iter().map(PathBuf::as_path).collect();
            self.add(guard, &paths).await?;
        }
        self.commit(guard, author, &prepared.message).await
    }

    /// Puts the working copy back to `before` for the paths a step touched:
    /// drops a local commit, restores tracked files, deletes new ones.
    async fn restore(&self, guard: &WriteGuard<'_>, before: &str, prepared: &Prepared) {
        if let Ok(head) = self.head().await {
            if head != before {
                if let Err(e) = self.reset_keep(guard, before).await {
                    tracing::error!(error = %e, "impossible d'annuler le commit local");
                }
            }
        }
        for path in prepared.add.iter().chain(&prepared.remove) {
            let p = path.to_string_lossy().to_string();
            let tracked = self
                .git(&["ls-files", "--error-unmatch", "--", &p])
                .await
                .is_ok()
                || self
                    .git(&["cat-file", "-e", &format!("HEAD:{p}")])
                    .await
                    .is_ok();
            if tracked {
                if let Err(e) = self
                    .git(&[
                        "restore",
                        "--source=HEAD",
                        "--staged",
                        "--worktree",
                        "--",
                        &p,
                    ])
                    .await
                {
                    tracing::error!(path = %p, error = %e, "restauration impossible");
                }
            } else {
                let _ = self
                    .git(&[
                        "rm",
                        "-r",
                        "--cached",
                        "--quiet",
                        "--ignore-unmatch",
                        "--",
                        &p,
                    ])
                    .await;
                let full = self.dir.join(path);
                let _ = if full.is_dir() {
                    std::fs::remove_dir_all(&full)
                } else {
                    std::fs::remove_file(&full)
                };
                // Remove the entry folder if it is now empty.
                if let Some(parent) = full.parent() {
                    let _ = std::fs::remove_dir(parent);
                }
            }
        }
    }
}
