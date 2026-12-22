//! Command line interface.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};

use crate::auth;
use crate::config::Config;
use crate::contract;
use crate::repo::Repo;

/// Esquisse : outil d'édition web pour un site Hugo.
#[derive(Debug, Parser)]
#[command(name = "esquisse", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Démarre le serveur web.
    Serve,
    /// Lit un mot de passe et affiche son hash Argon2id (pour CMS_USERS).
    HashPassword,
    /// Affiche une clé aléatoire de 32 octets (pour CMS_SECRET).
    Secret,
    /// Remplit le champ « photos » des entrées existantes à partir des images de leur dossier
    /// (migration du thème vers « photos »). Ne commite rien : vérifiez, puis commitez.
    MigratePhotos {
        /// Dossier du site (racine du dépôt Hugo).
        #[arg(value_name = "DOSSIER")]
        site: PathBuf,
        /// Afficher ce qui serait fait, sans rien écrire.
        #[arg(long)]
        dry_run: bool,
    },
    /// Vérifie que le serveur lancé répond (pour le HEALTHCHECK de Docker) :
    /// code de sortie 0 s'il répond, 1 sinon. Lit CMS_LISTEN et CMS_PUBLIC_URL.
    Health,
    /// Valide la configuration et le contrat de thème, et affiche toutes les erreurs.
    Check {
        /// Ne valider que le contrat du site situé dans ce dossier (sans configuration).
        #[arg(long, value_name = "DOSSIER")]
        site: Option<PathBuf>,
    },
}

/// Runs the parsed command.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Serve => serve(),
        Command::HashPassword => hash_password(),
        Command::Secret => {
            println!("{}", auth::generate_secret()?);
            Ok(())
        }
        Command::Check { site } => check(site),
        Command::Health => health(),
        Command::MigratePhotos { site, dry_run } => migrate_photos(&site, dry_run),
    }
}

/// Probes the running server. Reads only the two variables it needs, so a
/// configuration problem elsewhere does not mark a running server unhealthy.
fn health() -> anyhow::Result<()> {
    let listen = std::env::var("CMS_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let listen = listen
        .trim()
        .parse()
        .with_context(|| format!("CMS_LISTEN : adresse « {listen} » invalide"))?;
    let base = crate::health::base_path(&std::env::var("CMS_PUBLIC_URL").unwrap_or_default());
    crate::health::probe(listen, &base, std::time::Duration::from_secs(3))?;
    println!("ok");
    Ok(())
}

/// Reads a password (twice, without echo, on a terminal; one line from stdin
/// otherwise) and prints its Argon2id hash.
fn hash_password() -> anyhow::Result<()> {
    let password = if std::io::stdin().is_terminal() {
        let first = rpassword::prompt_password("Mot de passe : ")
            .context("lecture du mot de passe impossible")?;
        let second = rpassword::prompt_password("Confirmez le mot de passe : ")
            .context("lecture du mot de passe impossible")?;
        if first != second {
            bail!("les deux mots de passe ne correspondent pas");
        }
        first
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .context("lecture du mot de passe sur l'entrée standard impossible")?;
        line.trim_end_matches(['\r', '\n']).to_string()
    };
    if password.is_empty() {
        bail!("le mot de passe est vide");
    }
    let hash = auth::hash_password(&password)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{hash}")?;
    Ok(())
}

/// Validates the configuration (unless `site` is given), opens or clones the
/// repository, and validates the theme contract.
fn check(site: Option<PathBuf>) -> anyhow::Result<()> {
    let site_dir = match site {
        Some(dir) => dir,
        None => {
            let config = Config::from_env().map_err(|e| anyhow::anyhow!("{e}"))?;
            println!("Configuration valide ({} compte(s)).", config.users.len());
            let runtime = tokio::runtime::Runtime::new()?;
            let repo = runtime
                .block_on(Repo::from_config(&config))
                .context("dépôt du site inaccessible")?;
            println!("Dépôt du site : {}", repo.dir().display());
            for w in runtime.block_on(repo.health_warnings()) {
                println!("Avertissement : {w}");
            }
            repo.dir().to_path_buf()
        }
    };
    check_contract(&site_dir)
}

fn check_contract(site: &Path) -> anyhow::Result<()> {
    let loaded = contract::load(site)?;
    for w in &loaded.warnings {
        println!("Avertissement : {w}");
    }
    let c = &loaded.contract;
    println!(
        "Contrat valide ({}) : {} type(s) de contenu, {} page(s) unique(s), {} bloc(s) pour l'éditeur ({}).",
        c.source.display(),
        c.types.len(),
        c.singles.len(),
        c.shortcodes.len(),
        if c.shortcodes.is_empty() {
            "aucun shortcode déclaré".to_string()
        } else {
            c.shortcodes
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    Ok(())
}

/// Loads the configuration, prepares the working copy and serves the web
/// interface until stopped.
fn serve() -> anyhow::Result<()> {
    let config = Config::from_env().map_err(|e| anyhow::anyhow!("{e}"))?;
    init_logging(&config.log);
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let repo = Repo::from_config(&config)
            .await
            .context("dépôt du site inaccessible")?;
        tracing::info!(dir = %repo.dir().display(), branch = repo.branch(), "dépôt prêt");
        for w in repo.health_warnings().await {
            tracing::warn!("{w}");
        }
        // An invalid contract does not prevent starting: it can be fixed by a
        // push to the site repository, and the interface explains the problem.
        match contract::load(repo.dir()) {
            Ok(loaded) => {
                for w in &loaded.warnings {
                    tracing::warn!("contrat : {w}");
                }
            }
            Err(e) => tracing::error!("contrat de thème inutilisable : {e}"),
        }
        prepare_data_dir(&config.data_dir)?;
        let state = crate::web::AppState::new(config, repo);
        let removed = state
            .pending()
            .cleanup(std::time::Duration::from_secs(24 * 3600));
        if removed > 0 {
            tracing::info!(removed, "photos en attente abandonnées supprimées");
        }
        let removed = state
            .previewer()
            .cleanup(std::time::Duration::from_secs(24 * 3600));
        if removed > 0 {
            tracing::info!(removed, "aperçus inutilisés supprimés");
        }
        crate::web::serve(state)
            .await
            .context("le serveur web s'est arrêté sur une erreur")
    })
}

fn init_logging(level: &str) {
    let filter = tracing_subscriber::EnvFilter::try_new(level)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

/// Creates the folders Esquisse writes in `DATA_DIR` (pending photos,
/// thumbnail cache), with a clear message if it is not writable.
fn prepare_data_dir(data_dir: &Path) -> anyhow::Result<()> {
    for sub in ["pending", "cache/thumbs"] {
        let dir = data_dir.join(sub);
        std::fs::create_dir_all(&dir).with_context(|| {
            format!(
                "DATA_DIR ({}) n'est pas accessible en écriture : créez ce dossier avec les bons droits, ou définissez DATA_DIR vers un dossier où Esquisse peut écrire (photos en attente, vignettes)",
                data_dir.display()
            )
        })?;
    }
    Ok(())
}

fn migrate_photos(site: &Path, dry_run: bool) -> anyhow::Result<()> {
    let loaded = contract::load(site)?;
    let report = crate::content::migrate::migrate_photos(site, &loaded.contract, dry_run)?;
    for line in &report.lines {
        println!("{line}");
    }
    let n = report.changed.len();
    if dry_run {
        println!("Simulation : {n} entrée(s) seraient migrées. Rien n'a été écrit.");
    } else if n == 0 {
        println!("Rien à migrer.");
    } else {
        println!(
            "{n} entrée(s) migrée(s). Vérifiez le site (hugo server), puis commitez ces fichiers avec les gabarits du thème."
        );
    }
    Ok(())
}
