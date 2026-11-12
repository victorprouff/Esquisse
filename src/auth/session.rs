//! Signed session cookies and CSRF tokens.
//!
//! A session cookie holds `v1|user|issued|expires|nonce`, base64url-encoded,
//! followed by `.` and an HMAC-SHA256 of that payload keyed with
//! `CMS_SECRET`. Changing the secret invalidates every session. There is no
//! server-side session store.

use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::clock::unix_secs;

type HmacSha256 = Hmac<Sha256>;

/// Session lifetime, renewed while the user is active.
pub const SESSION_TTL: Duration = Duration::from_secs(14 * 24 * 3600);
/// A session cookie is re-issued (sliding expiry) when older than this.
pub const SESSION_REFRESH: Duration = Duration::from_secs(3600);

/// Name of the session cookie.
pub const SESSION_COOKIE: &str = "esquisse_session";
/// Name of the pre-login cookie carrying the login form's CSRF nonce.
pub const LOGIN_COOKIE: &str = "esquisse_login";

/// A verified session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionData {
    pub user: String,
    pub issued: u64,
    pub expires: u64,
    /// Random value identifying the session; the CSRF token derives from it.
    pub nonce: String,
}

/// Signing keys derived from `CMS_SECRET`.
#[derive(Clone)]
pub struct SessionKeys {
    key: Vec<u8>,
}

impl std::fmt::Debug for SessionKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionKeys(***)")
    }
}

/// Constant-time byte comparison.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A new random nonce (16 bytes, base64url).
pub fn new_nonce() -> Option<String> {
    super::random_bytes(16)
        .ok()
        .map(|b| URL_SAFE_NO_PAD.encode(b))
}

impl SessionKeys {
    pub fn new(secret: &str) -> SessionKeys {
        SessionKeys {
            key: secret.as_bytes().to_vec(),
        }
    }

    fn mac(&self, domain: &str, data: &[u8]) -> Vec<u8> {
        // Invariant: HMAC accepts keys of any length, so this cannot fail.
        let mut mac = match HmacSha256::new_from_slice(&self.key) {
            Ok(m) => m,
            Err(_) => return Vec::new(),
        };
        mac.update(domain.as_bytes());
        mac.update(b"\0");
        mac.update(data);
        mac.finalize().into_bytes().to_vec()
    }

    /// Creates the cookie value of a new session.
    pub fn issue(&self, user: &str, nonce: &str, now: SystemTime) -> String {
        let issued = unix_secs(now);
        let expires = issued + SESSION_TTL.as_secs();
        self.encode(&SessionData {
            user: user.to_string(),
            issued,
            expires,
            nonce: nonce.to_string(),
        })
    }

    /// Re-issues a session with a renewed expiry, keeping its nonce (and so
    /// its CSRF token).
    pub fn refresh(&self, data: &SessionData, now: SystemTime) -> String {
        self.issue(&data.user, &data.nonce, now)
    }

    fn encode(&self, data: &SessionData) -> String {
        let payload = format!(
            "v1|{}|{}|{}|{}",
            data.user, data.issued, data.expires, data.nonce
        );
        let sig = self.mac("session", payload.as_bytes());
        format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(payload),
            URL_SAFE_NO_PAD.encode(sig)
        )
    }

    /// Verifies a cookie value: signature, format and expiry.
    pub fn verify(&self, cookie: &str, now: SystemTime) -> Option<SessionData> {
        let (payload_b64, sig_b64) = cookie.split_once('.')?;
        let payload = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
        let sig = URL_SAFE_NO_PAD.decode(sig_b64).ok()?;
        if !ct_eq(&self.mac("session", &payload), &sig) {
            return None;
        }
        let payload = String::from_utf8(payload).ok()?;
        let parts: Vec<&str> = payload.split('|').collect();
        let ["v1", user, issued, expires, nonce] = parts.as_slice() else {
            return None;
        };
        let data = SessionData {
            user: (*user).to_string(),
            issued: issued.parse().ok()?,
            expires: expires.parse().ok()?,
            nonce: (*nonce).to_string(),
        };
        if unix_secs(now) >= data.expires {
            return None;
        }
        Some(data)
    }

    /// Whether a valid session should be re-issued (sliding expiry).
    pub fn needs_refresh(&self, data: &SessionData, now: SystemTime) -> bool {
        unix_secs(now).saturating_sub(data.issued) >= SESSION_REFRESH.as_secs()
    }

    /// CSRF token bound to a session or pre-login nonce.
    pub fn csrf_token(&self, nonce: &str) -> String {
        URL_SAFE_NO_PAD.encode(self.mac("csrf", nonce.as_bytes()))
    }

    /// Checks a submitted CSRF token, in constant time.
    pub fn check_csrf(&self, nonce: &str, token: &str) -> bool {
        ct_eq(self.csrf_token(nonce).as_bytes(), token.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn issue_and_verify() {
        let keys = SessionKeys::new(&"k".repeat(32));
        let cookie = keys.issue("michel", "abc", now());
        let data = keys.verify(&cookie, now()).unwrap();
        assert_eq!(data.user, "michel");
        assert_eq!(data.nonce, "abc");
        assert!(!keys.needs_refresh(&data, now()));
        assert!(keys.needs_refresh(&data, now() + SESSION_REFRESH));
    }

    #[test]
    fn expired_tampered_or_foreign_cookies_are_rejected() {
        let keys = SessionKeys::new(&"k".repeat(32));
        let cookie = keys.issue("michel", "abc", now());
        assert!(keys.verify(&cookie, now() + SESSION_TTL).is_none());
        let other = SessionKeys::new(&"z".repeat(32));
        assert!(other.verify(&cookie, now()).is_none());
        let (_, sig) = cookie.split_once('.').unwrap();
        let forged = format!(
            "{}.{sig}",
            URL_SAFE_NO_PAD.encode("v1|victor|1800000000|1900000000|abc")
        );
        assert!(keys.verify(&forged, now()).is_none());
        assert!(keys.verify("n'importe quoi", now()).is_none());
    }

    #[test]
    fn csrf_tokens() {
        let keys = SessionKeys::new(&"k".repeat(32));
        let t = keys.csrf_token("nonce");
        assert!(keys.check_csrf("nonce", &t));
        assert!(!keys.check_csrf("autre", &t));
        assert!(!keys.check_csrf("nonce", ""));
    }
}
