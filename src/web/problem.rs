//! User-facing messages for failures (step 6.3). Each one says what happened,
//! whether the user's work is safe, and what to do. Raw Git or system output
//! never reaches the page: it goes to the log, with a short incident number
//! that the page shows, so that the person who installed Esquisse finds it.

use std::fmt::Display;

use crate::content::ContentError;
use crate::repo::RepoError;

/// What kind of failure it is, as far as the user is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The Git server cannot be reached (network, outage, remote gone).
    Unreachable,
    /// The Git server refuses Esquisse's credentials.
    Refused,
    /// The server's disk is full or cannot be written to.
    Disk,
    Other,
}

/// Short incident number (6 characters, no ambiguous ones), shown to the
/// user and logged with the cause.
pub fn incident_id() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut buf = [0u8; 6];
    if getrandom::fill(&mut buf).is_err() {
        // No randomness: the time still tells incidents apart.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or_default();
        buf = nanos.to_le_bytes().repeat(2)[..6]
            .try_into()
            .unwrap_or([0; 6]);
    }
    buf.iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect()
}

/// Kind of a Git failure, from its error output.
pub fn classify_repo(err: &RepoError) -> Problem {
    match err {
        RepoError::Timeout { .. } => Problem::Unreachable,
        RepoError::Spawn(e) => classify_io(e),
        RepoError::Failed { detail, .. } => classify_text(detail),
        _ => Problem::Other,
    }
}

/// Kind of a failure from an error message (Git's or the system's).
pub fn classify_text(text: &str) -> Problem {
    let t = text.to_lowercase();
    let any = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    // Refusals first: « Permission denied (publickey) » is not a disk issue.
    if any(&[
        "permission denied (publickey",
        "authentication failed",
        "could not read username",
        "invalid username or password",
        "host key verification failed",
        "returned error: 401",
        "returned error: 403",
        "repository not found",
        "write access to repository not granted",
    ]) {
        Problem::Refused
    } else if any(&[
        "no space left",
        "disk quota exceeded",
        "read-only file system",
        "permission denied",
    ]) {
        Problem::Disk
    } else if any(&[
        "could not resolve host",
        "temporary failure in name resolution",
        "connection refused",
        "connection timed out",
        "operation timed out",
        "connection reset",
        "network is unreachable",
        "no route to host",
        "unable to access",
        "does not appear to be a git repository",
        "could not read from remote repository",
        "the remote end hung up",
        "returned error: 5",
    ]) {
        Problem::Unreachable
    } else {
        Problem::Other
    }
}

/// Kind of a file system failure.
pub fn classify_io(e: &std::io::Error) -> Problem {
    use std::io::ErrorKind::*;
    match e.kind() {
        StorageFull | ReadOnlyFilesystem | PermissionDenied | QuotaExceeded | FileTooLarge => {
            Problem::Disk
        }
        _ => classify_text(&e.to_string()),
    }
}

/// Kind of a failure to read or write an entry.
pub fn classify_content(e: &ContentError) -> Problem {
    match e {
        ContentError::Read { source, .. } | ContentError::Write { source, .. } => {
            classify_io(source)
        }
        ContentError::Invalid(_) => Problem::Other,
    }
}

/// The message for a failure: what happened, `safe` (« Rien n'a été
/// publié. », « Votre saisie est conservée ci-dessous. »), what to do, and an
/// incident number. Logs the cause with the same number.
pub fn failure(problem: Problem, cause: &dyn Display, safe: &str) -> String {
    let incident = incident_id();
    tracing::error!(%incident, ?problem, cause = %cause, "échec signalé à l'utilisateur");
    let (what, todo) = match problem {
        Problem::Unreachable => (
            "Le dépôt du site est injoignable pour le moment (coupure du réseau, ou service en panne).",
            "Réessayez dans quelques minutes.",
        ),
        Problem::Refused => (
            "Esquisse n'a plus le droit d'écrire dans le dépôt du site (clé de déploiement ou jeton refusé).",
            "Prévenez la personne qui a installé Esquisse.",
        ),
        Problem::Disk => (
            "Le serveur ne peut plus écrire sur son disque (plein, ou en lecture seule).",
            "Prévenez la personne qui a installé Esquisse.",
        ),
        Problem::Other => (
            "Une erreur inattendue s'est produite.",
            "Réessayez dans un instant ; si cela recommence, prévenez la personne qui a installé Esquisse.",
        ),
    };
    format!("{what} {safe} {todo} Numéro d'incident : {incident}.")
}

/// [`failure`] for a Git error.
pub fn repo_failure(err: &RepoError, safe: &str) -> String {
    failure(classify_repo(err), err, safe)
}

/// [`failure`] for an entry that could not be read or written; a validation
/// message ([`ContentError::Invalid`]) is shown after `action`
/// (« Enregistrement impossible »).
pub fn content_failure(e: &ContentError, action: &str, safe: &str) -> String {
    match e {
        ContentError::Invalid(m) => format!("{action} : {m}. {safe}"),
        other => failure(classify_content(other), other, safe),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_outputs_are_classified() {
        let cases = [
            (
                "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
                Problem::Refused,
            ),
            (
                "remote: Write access to repository not granted.\nfatal: unable to access 'https://github.com/x/y.git/': The requested URL returned error: 403",
                Problem::Refused,
            ),
            (
                "fatal: unable to access 'https://github.com/x/y.git/': Could not resolve host: github.com",
                Problem::Unreachable,
            ),
            (
                "fatal: '/distant/site.git' does not appear to be a git repository\nfatal: Could not read from remote repository.",
                Problem::Unreachable,
            ),
            (
                "error: unable to write file content/x.md: No space left on device",
                Problem::Disk,
            ),
            (
                "fatal: Unable to create '/data/repo/.git/index.lock': Read-only file system",
                Problem::Disk,
            ),
            ("error: some other thing", Problem::Other),
        ];
        for (text, want) in cases {
            assert_eq!(classify_text(text), want, "{text}");
        }
    }

    #[test]
    fn messages_carry_an_incident_and_no_cause() {
        let msg = failure(
            Problem::Unreachable,
            &"fatal: /data/repo secret",
            "Rien n'a été publié.",
        );
        assert!(msg.starts_with("Le dépôt du site est injoignable"), "{msg}");
        assert!(msg.contains("Rien n'a été publié. Réessayez dans quelques minutes."));
        assert!(!msg.contains("/data") && !msg.contains("fatal"));
        let id = msg
            .rsplit("Numéro d'incident : ")
            .next()
            .unwrap()
            .trim_end_matches('.');
        assert_eq!(id.len(), 6, "{msg}");
        assert_ne!(incident_id(), incident_id());
    }
}
