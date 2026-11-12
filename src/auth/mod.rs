//! Authentication: password hashing (Argon2id), signed sessions, CSRF
//! tokens and login throttling.

pub mod session;
pub mod throttle;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};

/// Errors raised by the authentication module.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("impossible de calculer le hash du mot de passe : {0}")]
    Hash(String),
    #[error("le mot de passe est vide")]
    EmptyPassword,
}

/// Hashes a password with Argon2id (default parameters, random salt) and
/// returns the PHC string (`$argon2id$v=19$…`).
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    if password.is_empty() {
        return Err(AuthError::EmptyPassword);
    }
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| AuthError::Hash(e.to_string()))
}

/// Returns `true` when `hash` is a well-formed Argon2id PHC string.
pub fn is_valid_hash(hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| h.algorithm.as_str() == "argon2id")
}

/// Verifies a password against an Argon2id PHC string. The comparison is
/// performed in constant time by the `argon2` crate. A malformed hash never
/// verifies.
pub fn verify_password(hash: &str, password: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// Returns `len` cryptographically secure random bytes.
pub fn random_bytes(len: usize) -> Result<Vec<u8>, AuthError> {
    let mut buf = vec![0u8; len];
    getrandom::fill(&mut buf).map_err(|e| AuthError::Hash(e.to_string()))?;
    Ok(buf)
}

/// Generates a new session secret: 32 random bytes, base64url without padding
/// (43 characters).
pub fn generate_secret() -> Result<String, AuthError> {
    use base64::Engine;
    let bytes = random_bytes(32)?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_then_verify() {
        let hash = hash_password("correct horse").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(is_valid_hash(&hash));
        assert!(verify_password(&hash, "correct horse"));
        assert!(!verify_password(&hash, "wrong horse"));
    }

    #[test]
    fn malformed_hash_never_verifies() {
        assert!(!verify_password("not-a-hash", ""));
        assert!(!is_valid_hash("$argon2i$nope"));
    }

    #[test]
    fn empty_password_is_rejected() {
        assert!(matches!(hash_password(""), Err(AuthError::EmptyPassword)));
    }

    #[test]
    fn secret_is_long_enough() {
        let s = generate_secret().unwrap();
        assert_eq!(s.len(), 43);
        assert_ne!(s, generate_secret().unwrap());
    }
}
