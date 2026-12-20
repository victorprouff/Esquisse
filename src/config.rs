//! Configuration read from environment variables.
//!
//! Every problem is collected and reported at once, in French, so that the
//! person installing the tool can fix everything in one go.

use std::collections::HashSet;
use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use url::Url;

use crate::auth;

/// Minimum length of `CMS_SECRET`, in bytes.
pub const MIN_SECRET_LEN: usize = 32;

/// A value that must never appear in logs or debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret<T>(pub T);

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl<T> Secret<T> {
    pub fn expose(&self) -> &T {
        &self.0
    }
}

/// An account declared in `CMS_USERS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// Login identifier.
    pub id: String,
    /// Argon2id PHC string.
    pub hash: Secret<String>,
    /// Name shown in the interface and used as commit author.
    pub name: String,
    /// E-mail used as commit author.
    pub email: String,
}

impl User {
    /// First word of the display name, used in commit messages
    /// (« Michel : modification de … »).
    pub fn short_name(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or(&self.id)
    }
}

/// Public address of the tool, split into origin and base path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl {
    /// Full URL as configured (without trailing slash).
    pub url: String,
    /// Path prefix of every route, without trailing slash (`""` or `/edition`).
    pub base_path: String,
    /// Whether cookies get the `Secure` attribute (false only on http://localhost).
    pub secure_cookies: bool,
}

/// How Esquisse authenticates against the Git remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitAuth {
    /// No credentials (local path, `file://`, or credentials handled elsewhere).
    None,
    /// Deploy key used through `GIT_SSH_COMMAND`, and the file of trusted
    /// host keys (`GIT_SSH_KNOWN_HOSTS`), if any: host keys are then checked
    /// strictly instead of being trusted on first contact.
    SshKey(PathBuf, Option<PathBuf>),
    /// HTTPS token sent in an HTTP header, never written in the URL.
    Token(Secret<String>),
}

/// `GIT_SSH_KNOWN_HOSTS`: a `known_hosts` file, or its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownHosts {
    File(PathBuf),
    Content(String),
}

/// Complete configuration.
#[derive(Debug, Clone)]
pub struct Config {
    pub users: Vec<User>,
    pub secret: Secret<String>,
    pub public_url: PublicUrl,
    /// Remote repository; `None` only when `SITE_DIR` is set.
    pub git_repo: Option<String>,
    pub git_branch: String,
    pub git_auth: GitAuth,
    /// Trusted SSH host keys of the Git server (`GIT_SSH_KNOWN_HOSTS`).
    pub ssh_known_hosts: Option<KnownHosts>,
    /// Local working copy used directly instead of a clone (development, tests).
    pub site_dir: Option<PathBuf>,
    pub site_public_url: String,
    pub hugo_bin: PathBuf,
    pub image_max_edge: u32,
    pub image_quality: u8,
    pub data_dir: PathBuf,
    pub log: String,
    pub listen: SocketAddr,
}

impl Config {
    /// Directory of the site working copy: `SITE_DIR`, or `DATA_DIR/repo`.
    pub fn repo_dir(&self) -> PathBuf {
        match &self.site_dir {
            Some(dir) => dir.clone(),
            None => self.data_dir.join("repo"),
        }
    }

    /// Finds a user by login identifier.
    pub fn user(&self, id: &str) -> Option<&User> {
        self.users.iter().find(|u| u.id == id)
    }
}

/// All configuration problems found.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct ConfigError {
    pub errors: Vec<String>,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "configuration invalide :")?;
        for e in &self.errors {
            writeln!(f, "  - {e}")?;
        }
        Ok(())
    }
}

/// Collects errors while reading variables.
struct Reader<'a> {
    lookup: &'a dyn Fn(&str) -> Option<String>,
    errors: Vec<String>,
}

impl Reader<'_> {
    /// Plain variable; empty values count as absent.
    fn var(&self, name: &str) -> Option<String> {
        (self.lookup)(name).filter(|v| !v.trim().is_empty())
    }

    /// Variable that may also be read from a file (`NAME_FILE`, which wins).
    fn secret_var(&mut self, name: &str) -> Option<String> {
        let file_var = format!("{name}_FILE");
        if let Some(path) = self.var(&file_var) {
            return match std::fs::read_to_string(path.trim()) {
                Ok(content) => {
                    let content = content.trim().to_string();
                    if content.is_empty() {
                        self.errors
                            .push(format!("{file_var} : le fichier {path} est vide"));
                        None
                    } else {
                        Some(content)
                    }
                }
                Err(e) => {
                    self.errors.push(format!(
                        "{file_var} : lecture du fichier {path} impossible ({e})"
                    ));
                    None
                }
            };
        }
        self.var(name)
    }

    fn required(&mut self, name: &str, value: Option<String>) -> Option<String> {
        if value.is_none() {
            self.errors
                .push(format!("{name} est obligatoire mais n'est pas définie"));
        }
        value
    }

    fn number<T: std::str::FromStr>(&mut self, name: &str, default: T, valid: fn(&T) -> bool) -> T {
        match self.var(name) {
            None => default,
            Some(raw) => match raw.trim().parse::<T>() {
                Ok(v) if valid(&v) => v,
                _ => {
                    self.errors
                        .push(format!("{name} : valeur « {raw} » invalide"));
                    default
                }
            },
        }
    }
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Config, ConfigError> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    /// Reads the configuration through an arbitrary variable lookup (tests).
    pub fn from_lookup(lookup: &dyn Fn(&str) -> Option<String>) -> Result<Config, ConfigError> {
        let mut r = Reader {
            lookup,
            errors: Vec::new(),
        };

        let users_raw = r.secret_var("CMS_USERS");
        let users = match r.required("CMS_USERS", users_raw) {
            Some(raw) => parse_users(&raw, &mut r.errors),
            None => Vec::new(),
        };

        let secret_raw = r.secret_var("CMS_SECRET");
        let secret = r.required("CMS_SECRET", secret_raw).unwrap_or_default();
        if !secret.is_empty() && secret.len() < MIN_SECRET_LEN {
            r.errors.push(format!(
                "CMS_SECRET est trop courte ({} caractères, {MIN_SECRET_LEN} au minimum) : générez-en une avec « esquisse secret »",
                secret.len()
            ));
        }

        let public_raw = r.var("CMS_PUBLIC_URL");
        let public_url =
            r.required("CMS_PUBLIC_URL", public_raw)
                .and_then(|raw| match parse_public_url(&raw) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        r.errors.push(e);
                        None
                    }
                });

        let site_dir = r.var("SITE_DIR").map(PathBuf::from);
        if let Some(dir) = &site_dir {
            if !dir.is_dir() {
                r.errors.push(format!(
                    "SITE_DIR : le dossier {} n'existe pas",
                    dir.display()
                ));
            }
        }

        let git_repo = r.var("GIT_REPO");
        if git_repo.is_none() && site_dir.is_none() {
            r.errors.push(
                "GIT_REPO est obligatoire mais n'est pas définie (sauf si SITE_DIR est utilisée)"
                    .to_string(),
            );
        }
        let git_branch = r.var("GIT_BRANCH").unwrap_or_else(|| "main".to_string());
        if !is_safe_ref(&git_branch) {
            r.errors.push(format!(
                "GIT_BRANCH : nom de branche « {git_branch} » invalide"
            ));
        }

        let ssh_key = r.var("GIT_SSH_KEY_FILE").map(PathBuf::from);
        let token = r.secret_var("GIT_TOKEN");
        let git_auth = match (ssh_key, token) {
            (Some(_), Some(_)) => {
                r.errors.push(
                    "GIT_SSH_KEY_FILE et GIT_TOKEN_FILE sont toutes deux définies : n'en gardez qu'une"
                        .to_string(),
                );
                GitAuth::None
            }
            // With SITE_DIR (local development), a key that does not exist is
            // ignored: pushes, if any, use the developer's own Git setup.
            (Some(key), None) if site_dir.is_some() && !key.is_file() => GitAuth::None,
            (Some(key), None) => {
                if !key.is_file() {
                    r.errors.push(format!(
                        "GIT_SSH_KEY_FILE : le fichier {} n'existe pas (clé de déploiement qui permet de pousser sur le dépôt du site en SSH ; inutile en local avec SITE_DIR)",
                        key.display()
                    ));
                }
                GitAuth::SshKey(key, None)
            }
            (None, Some(token)) => GitAuth::Token(Secret(token)),
            (None, None) => GitAuth::None,
        };
        if let Some(repo) = &git_repo {
            if site_dir.is_none() && is_ssh_url(repo) && !matches!(git_auth, GitAuth::SshKey(..)) {
                r.errors.push(
                    "GIT_SSH_KEY_FILE est obligatoire pour un dépôt en SSH (clé de déploiement)"
                        .to_string(),
                );
            }
        }

        // A value with a space is the content of a known_hosts file
        // (« github.com ssh-ed25519 AAAA… »), otherwise a path.
        let ssh_known_hosts = r.var("GIT_SSH_KNOWN_HOSTS").map(|raw| {
            if raw.trim().contains(char::is_whitespace) {
                KnownHosts::Content(raw)
            } else {
                let path = PathBuf::from(raw.trim());
                if !path.is_file() {
                    r.errors.push(format!(
                        "GIT_SSH_KNOWN_HOSTS : le fichier {} n'existe pas (clés publiques du serveur Git, au format known_hosts, ou ce contenu directement)",
                        path.display()
                    ));
                }
                KnownHosts::File(path)
            }
        });

        let site_public_raw = r.var("SITE_PUBLIC_URL");
        let site_public_url = r
            .required("SITE_PUBLIC_URL", site_public_raw)
            .map(|raw| {
                let trimmed = raw.trim().trim_end_matches('/').to_string();
                if Url::parse(&trimmed).is_err() {
                    r.errors
                        .push(format!("SITE_PUBLIC_URL : adresse « {raw} » invalide"));
                }
                trimmed
            })
            .unwrap_or_default();

        let hugo_bin = PathBuf::from(r.var("HUGO_BIN").unwrap_or_else(|| "hugo".to_string()));
        let image_max_edge = r.number("IMAGE_MAX_EDGE", 3000u32, |v| *v >= 100);
        let image_quality = r.number("IMAGE_QUALITY", 85u8, |v| (1..=100).contains(v));
        // Default: `/data` (the container volume). With SITE_DIR (local
        // development), a folder in the system temporary directory instead,
        // so that trying the tool needs no extra setting.
        let data_dir = match (r.var("DATA_DIR"), &site_dir) {
            (Some(d), _) => PathBuf::from(d),
            (None, Some(_)) => std::env::temp_dir().join("esquisse-data"),
            (None, None) => PathBuf::from("/data"),
        };
        let log = r.var("CMS_LOG").unwrap_or_else(|| "info".to_string());
        let listen = match r.var("CMS_LISTEN") {
            None => SocketAddr::from(([0, 0, 0, 0], 8080)),
            Some(raw) => raw.trim().parse().unwrap_or_else(|_| {
                r.errors.push(format!(
                    "CMS_LISTEN : adresse « {raw} » invalide (exemple : 0.0.0.0:8080)"
                ));
                SocketAddr::from(([0, 0, 0, 0], 8080))
            }),
        };

        match (r.errors.is_empty(), public_url) {
            (true, Some(public_url)) => Ok(Config {
                users,
                secret: Secret(secret),
                public_url,
                git_repo,
                git_branch,
                git_auth,
                ssh_known_hosts,
                site_dir,
                site_public_url,
                hugo_bin,
                image_max_edge,
                image_quality,
                data_dir,
                log,
                listen,
            }),
            _ => Err(ConfigError { errors: r.errors }),
        }
    }
}

/// Splits `CMS_USERS` into entries. Entries are separated by newlines or
/// commas, but an Argon2id hash itself contains commas (`m=19456,t=2,p=1`):
/// a comma only separates entries once the fourth part (e-mail) has started,
/// i.e. after the third `:` of the current entry.
fn split_user_entries(raw: &str) -> Vec<String> {
    let mut entries = Vec::new();
    for line in raw.lines() {
        let mut current = String::new();
        let mut colons = 0;
        for c in line.chars() {
            match c {
                ',' if colons >= 3 => {
                    entries.push(std::mem::take(&mut current));
                    colons = 0;
                }
                ':' => {
                    colons += 1;
                    current.push(c);
                }
                _ => current.push(c),
            }
        }
        entries.push(current);
    }
    entries
        .into_iter()
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty())
        .collect()
}

/// Parses `CMS_USERS`: each entry is made of exactly four `:`-separated parts
/// (an Argon2id hash contains `$` and `,` but no `:`).
fn parse_users(raw: &str, errors: &mut Vec<String>) -> Vec<User> {
    let mut users = Vec::new();
    let mut seen = HashSet::new();
    for (index, entry) in split_user_entries(raw).iter().enumerate() {
        let n = index + 1;
        let parts: Vec<&str> = entry.split(':').map(str::trim).collect();
        if parts.len() != 4 {
            errors.push(format!(
                "CMS_USERS, compte n° {n} : format attendu « identifiant:hash:Nom affiché:email » ({} parties trouvées au lieu de 4)",
                parts.len()
            ));
            continue;
        }
        let (id, hash, name, email) = (parts[0], parts[1], parts[2], parts[3]);
        let mut ok = true;
        if !is_valid_user_id(id) {
            errors.push(format!(
                "CMS_USERS, compte n° {n} : identifiant « {id} » invalide (lettres, chiffres, « . », « _ » et « - » uniquement)"
            ));
            ok = false;
        }
        if !auth::is_valid_hash(hash) {
            errors.push(format!(
                "CMS_USERS, compte « {id} » : le hash n'est pas un hash Argon2id valide (générez-le avec « esquisse hash-password »)"
            ));
            ok = false;
        }
        if name.is_empty() {
            errors.push(format!("CMS_USERS, compte « {id} » : nom affiché vide"));
            ok = false;
        } else if name
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>'))
        {
            // Git refuses these in an author name.
            errors.push(format!(
                "CMS_USERS, compte « {id} » : le nom affiché ne doit contenir ni « < » ni « > »"
            ));
            ok = false;
        }
        if !is_plausible_email(email) {
            errors.push(format!(
                "CMS_USERS, compte « {id} » : adresse e-mail « {email} » invalide"
            ));
            ok = false;
        }
        if !seen.insert(id.to_string()) {
            errors.push(format!(
                "CMS_USERS : identifiant « {id} » déclaré deux fois"
            ));
            ok = false;
        }
        if ok {
            users.push(User {
                id: id.to_string(),
                hash: Secret(hash.to_string()),
                name: name.to_string(),
                email: email.to_string(),
            });
        }
    }
    if users.is_empty() && errors.is_empty() {
        errors.push("CMS_USERS ne déclare aucun compte".to_string());
    }
    users
}

fn is_valid_user_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !email
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '<' | '>'))
}

/// Accepts the branch names Git accepts, minus anything that could be read as
/// an option or a revision expression.
fn is_safe_ref(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.contains("..")
        && !name.contains("@{")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
}

/// `git@host:path` or `ssh://…`.
pub fn is_ssh_url(repo: &str) -> bool {
    repo.starts_with("ssh://")
        || (!repo.contains("://") && repo.contains('@') && repo.contains(':'))
}

fn parse_public_url(raw: &str) -> Result<PublicUrl, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url =
        Url::parse(trimmed).map_err(|_| format!("CMS_PUBLIC_URL : adresse « {raw} » invalide"))?;
    let host = url.host_str().unwrap_or_default();
    let is_local = matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    let secure_cookies = match url.scheme() {
        "https" => true,
        "http" if is_local => false,
        "http" => {
            return Err(format!(
                "CMS_PUBLIC_URL doit commencer par https:// (http:// n'est accepté que pour localhost) : « {raw} »"
            ));
        }
        _ => return Err(format!("CMS_PUBLIC_URL : adresse « {raw} » invalide")),
    };
    if url.query().is_some() || url.fragment().is_some() {
        return Err(format!(
            "CMS_PUBLIC_URL ne doit contenir ni « ? » ni « # » : « {raw} »"
        ));
    }
    let base_path = url.path().trim_end_matches('/').to_string();
    Ok(PublicUrl {
        url: trimmed.to_string(),
        base_path,
        secure_cookies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    // Hash of "secret" (Argon2id, default parameters).
    const HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$B77qoqySgjPj/HzRu+G20g$VUXCSRz3TmBNaMcgPutoLxUL2cTH8oWFIHj4antUdec";

    fn base_env() -> HashMap<String, String> {
        let mut env = HashMap::new();
        env.insert(
            "CMS_USERS".into(),
            format!("michel:{HASH}:Michel Prouff:michel@example.fr"),
        );
        env.insert("CMS_SECRET".into(), "x".repeat(40));
        env.insert(
            "CMS_PUBLIC_URL".into(),
            "https://photo.example.fr/edition/".into(),
        );
        env.insert("GIT_REPO".into(), "https://example.fr/site.git".into());
        env.insert("SITE_PUBLIC_URL".into(), "https://photo.example.fr".into());
        env
    }

    fn load(env: &HashMap<String, String>) -> Result<Config, ConfigError> {
        Config::from_lookup(&|name| env.get(name).cloned())
    }

    #[test]
    fn valid_configuration() {
        let config = load(&base_env()).unwrap();
        assert_eq!(config.users.len(), 1);
        assert_eq!(config.users[0].name, "Michel Prouff");
        assert_eq!(config.users[0].short_name(), "Michel");
        assert_eq!(config.public_url.base_path, "/edition");
        assert!(config.public_url.secure_cookies);
        assert_eq!(config.git_branch, "main");
        assert_eq!(config.git_auth, GitAuth::None);
        assert_eq!(config.data_dir, PathBuf::from("/data"));
        assert_eq!(config.repo_dir(), PathBuf::from("/data/repo"));
        assert_eq!(config.image_max_edge, 3000);
        assert_eq!(config.image_quality, 85);
        assert_eq!(config.listen.port(), 8080);
    }

    #[test]
    fn debug_output_never_shows_secrets() {
        let config = load(&base_env()).unwrap();
        let dbg = format!("{config:?}");
        assert!(!dbg.contains(&"x".repeat(40)));
        assert!(!dbg.contains("argon2id"));
    }

    #[test]
    fn missing_variables_are_all_reported() {
        let err = load(&HashMap::new()).unwrap_err();
        let all = err.errors.join("\n");
        for name in [
            "CMS_USERS",
            "CMS_SECRET",
            "CMS_PUBLIC_URL",
            "GIT_REPO",
            "SITE_PUBLIC_URL",
        ] {
            assert!(all.contains(name), "{name} absent de : {all}");
        }
        assert_eq!(err.errors.len(), 5, "{all}");
    }

    #[test]
    fn file_variant_wins() {
        let dir = tempfile::tempdir().unwrap();
        let secret_file = dir.path().join("secret");
        std::fs::write(&secret_file, format!("{}\n", "f".repeat(48))).unwrap();
        let users_file = dir.path().join("users");
        std::fs::write(
            &users_file,
            format!("victor:{HASH}:Victor:v@example.fr\nmichel:{HASH}:Michel:m@example.fr\n"),
        )
        .unwrap();
        let mut env = base_env();
        env.insert("CMS_SECRET_FILE".into(), secret_file.display().to_string());
        env.insert("CMS_USERS_FILE".into(), users_file.display().to_string());
        let config = load(&env).unwrap();
        assert_eq!(config.secret.expose(), &"f".repeat(48));
        assert_eq!(config.users.len(), 2);
        assert_eq!(config.users[0].id, "victor");
    }

    #[test]
    fn unreadable_file_is_reported() {
        let mut env = base_env();
        env.insert("CMS_SECRET_FILE".into(), "/nonexistent/secret".into());
        let err = load(&env).unwrap_err();
        assert!(err.errors[0].contains("CMS_SECRET_FILE"), "{err}");
    }

    #[test]
    fn malformed_users() {
        let mut env = base_env();
        env.insert(
            "CMS_USERS".into(),
            format!(
                "michel:{HASH}:Michel\nvictor:pas-un-hash:Victor:v@example.fr,bad id:{HASH}:X:x@example.fr,michel:{HASH}:M:m@example.fr,michel:{HASH}:Doublon:d@example.fr"
            ),
        );
        let err = load(&env).unwrap_err();
        let all = err.errors.join("\n");
        assert!(
            all.contains("compte n° 1") && all.contains("3 parties"),
            "{all}"
        );
        assert!(
            all.contains("« victor »") && all.contains("Argon2id"),
            "{all}"
        );
        assert!(all.contains("« bad id » invalide"), "{all}");
        assert!(all.contains("déclaré deux fois"), "{all}");
        assert!(
            !all.contains("pas-un-hash"),
            "le hash ne doit pas être affiché"
        );
    }

    #[test]
    fn users_separated_by_commas_despite_commas_in_hashes() {
        let mut env = base_env();
        env.insert(
            "CMS_USERS".into(),
            format!("michel:{HASH}:Michel Prouff:m@example.fr, victor:{HASH}:Victor:v@example.fr\n\nanne:{HASH}:Anne:a@example.fr"),
        );
        let config = load(&env).unwrap();
        let ids: Vec<_> = config.users.iter().map(|u| u.id.as_str()).collect();
        assert_eq!(ids, ["michel", "victor", "anne"]);
        assert_eq!(config.users[0].hash.expose(), HASH);
    }

    #[test]
    fn display_names_git_would_refuse() {
        let mut env = base_env();
        env.insert(
            "CMS_USERS".into(),
            format!("michel:{HASH}:Michel <Prouff>:m@example.fr"),
        );
        let err = load(&env).unwrap_err();
        assert!(err.errors[0].contains("ni « < » ni « > »"), "{err}");
    }

    #[test]
    fn short_secret_is_rejected() {
        let mut env = base_env();
        env.insert("CMS_SECRET".into(), "court".into());
        let err = load(&env).unwrap_err();
        assert!(err.errors[0].contains("trop courte"), "{err}");
    }

    #[test]
    fn http_is_only_allowed_on_localhost() {
        let mut env = base_env();
        env.insert("CMS_PUBLIC_URL".into(), "http://localhost:8080".into());
        let config = load(&env).unwrap();
        assert!(!config.public_url.secure_cookies);
        assert_eq!(config.public_url.base_path, "");

        env.insert(
            "CMS_PUBLIC_URL".into(),
            "http://photo.example.fr/edition".into(),
        );
        let err = load(&env).unwrap_err();
        assert!(err.errors[0].contains("https://"), "{err}");
    }

    #[test]
    fn site_dir_makes_git_repo_optional() {
        let dir = tempfile::tempdir().unwrap();
        let mut env = base_env();
        env.remove("GIT_REPO");
        env.insert("SITE_DIR".into(), dir.path().display().to_string());
        let config = load(&env).unwrap();
        assert_eq!(config.repo_dir(), dir.path());
        assert!(config.git_repo.is_none());
        assert_eq!(config.data_dir, std::env::temp_dir().join("esquisse-data"));
        env.insert("DATA_DIR".into(), "/ailleurs".into());
        assert_eq!(load(&env).unwrap().data_dir, PathBuf::from("/ailleurs"));
    }

    #[test]
    fn ssh_repo_requires_a_key() {
        let mut env = base_env();
        env.insert("GIT_REPO".into(), "git@github.com:victor/site.git".into());
        let err = load(&env).unwrap_err();
        assert!(err.errors[0].contains("GIT_SSH_KEY_FILE"), "{err}");

        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("key");
        std::fs::write(&key, "fake").unwrap();
        env.insert("GIT_SSH_KEY_FILE".into(), key.display().to_string());
        assert_eq!(load(&env).unwrap().git_auth, GitAuth::SshKey(key, None));
    }

    #[test]
    fn ssh_known_hosts_is_a_file_or_its_content() {
        let mut env = base_env();
        env.insert(
            "GIT_SSH_KNOWN_HOSTS".into(),
            "forge.example.fr ssh-ed25519 AAAAC3Nza".into(),
        );
        assert_eq!(
            load(&env).unwrap().ssh_known_hosts,
            Some(KnownHosts::Content(
                "forge.example.fr ssh-ed25519 AAAAC3Nza".into()
            ))
        );
        env.insert(
            "GIT_SSH_KNOWN_HOSTS".into(),
            "/nulle/part/known_hosts".into(),
        );
        let err = load(&env).unwrap_err();
        assert!(err.errors[0].contains("GIT_SSH_KNOWN_HOSTS"), "{err}");
        let file = tempfile::NamedTempFile::new().unwrap();
        env.insert(
            "GIT_SSH_KNOWN_HOSTS".into(),
            file.path().display().to_string(),
        );
        assert_eq!(
            load(&env).unwrap().ssh_known_hosts,
            Some(KnownHosts::File(file.path().to_path_buf()))
        );
    }

    #[test]
    fn missing_ssh_key_is_ignored_with_site_dir() {
        let dir = tempfile::tempdir().unwrap();
        let mut env = base_env();
        env.insert("SITE_DIR".into(), dir.path().display().to_string());
        env.insert("GIT_SSH_KEY_FILE".into(), "/run/secrets/deploy_key".into());
        assert_eq!(load(&env).unwrap().git_auth, GitAuth::None);
        env.remove("SITE_DIR");
        let err = load(&env).unwrap_err();
        assert!(
            err.errors[0].contains("inutile en local avec SITE_DIR"),
            "{err}"
        );
    }

    #[test]
    fn token_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let token = dir.path().join("token");
        std::fs::write(&token, "ghp_secret\n").unwrap();
        let mut env = base_env();
        env.insert("GIT_TOKEN_FILE".into(), token.display().to_string());
        let config = load(&env).unwrap();
        assert_eq!(config.git_auth, GitAuth::Token(Secret("ghp_secret".into())));
        assert!(!format!("{config:?}").contains("ghp_secret"));
    }

    #[test]
    fn invalid_numbers_and_branch() {
        let mut env = base_env();
        env.insert("IMAGE_QUALITY".into(), "150".into());
        env.insert("IMAGE_MAX_EDGE".into(), "grand".into());
        env.insert("GIT_BRANCH".into(), "--force".into());
        env.insert("CMS_LISTEN".into(), "partout".into());
        let err = load(&env).unwrap_err();
        assert_eq!(err.errors.len(), 4, "{err}");
    }
}
