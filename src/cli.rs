//! Command line interface.

use std::io::{BufRead, IsTerminal, Write};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};

use crate::auth;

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
    /// Valide la configuration et le contrat de thème, et affiche toutes les erreurs.
    Check,
}

/// Runs the parsed command.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Serve => bail!("la commande « serve » n'est pas encore disponible"),
        Command::HashPassword => hash_password(),
        Command::Secret => {
            println!("{}", auth::generate_secret()?);
            Ok(())
        }
        Command::Check => bail!("la commande « check » n'est pas encore disponible"),
    }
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
