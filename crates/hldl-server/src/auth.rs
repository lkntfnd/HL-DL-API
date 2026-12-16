//! API key authentication.
//!
//! Only SHA-256 digests of keys are configured. A presented key is hashed
//! and compared in constant time against every configured digest. The
//! digest, never the plaintext, identifies the caller for rate limiting.

use std::{fmt, net::IpAddr};

use axum::{
    extract::{Query, Request, State},
    http::{HeaderMap, Uri, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rand::{TryRngCore, rngs::OsRng};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::{app::AppState, error::ApiError};

/// Longest key accepted; longer keys are rejected without hashing.
pub const MAX_KEY_LEN: usize = 256;
/// Prefix of keys produced by `keygen`.
pub const KEY_PREFIX: &str = "hldl_";

pub const X_API_KEY: header::HeaderName = header::HeaderName::from_static("x-api-key");

/// SHA-256 digest of an API key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyHash(pub [u8; 32]);

impl fmt::Debug for KeyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyHash({}..)", hex::encode(&self.0[..4]))
    }
}

/// Who a request is accounted to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Identity {
    Key(KeyHash),
    /// Only when authentication is disabled: the client IP (IPv6 by /64).
    Anonymous(IpAddr),
}

/// The configured set of key digests.
#[derive(Clone, Default)]
pub struct KeySet {
    hashes: Vec<[u8; 32]>,
}

impl fmt::Debug for KeySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeySet")
            .field("len", &self.hashes.len())
            .finish()
    }
}

impl KeySet {
    #[must_use]
    pub fn new(hashes: Vec<[u8; 32]>) -> Self {
        Self { hashes }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }

    /// Returns the digest of `presented` if it is a configured key.
    #[must_use]
    pub fn verify(&self, presented: &[u8]) -> Option<KeyHash> {
        if presented.is_empty() || presented.len() > MAX_KEY_LEN {
            return None;
        }
        let digest: [u8; 32] = Sha256::digest(presented).into();
        // Compare against every entry so timing does not reveal the position.
        let mut matched = subtle::Choice::from(0u8);
        for h in &self.hashes {
            matched |= h.ct_eq(&digest);
        }
        bool::from(matched).then_some(KeyHash(digest))
    }
}

/// SHA-256 hex digest of a key.
#[must_use]
pub fn hash_key_hex(key: &[u8]) -> String {
    hex::encode(Sha256::digest(key))
}

/// Parses a 64-character hex digest (either case).
#[must_use]
pub fn parse_hash_hex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    hex::decode_to_slice(s, &mut out).ok()?;
    Some(out)
}

/// A new random key: `hldl_` followed by 64 hex characters (32 bytes from the OS RNG).
pub fn generate_key() -> Result<String, rand::rand_core::OsError> {
    let mut bytes = [0u8; 32];
    OsRng.try_fill_bytes(&mut bytes)?;
    Ok(format!("{KEY_PREFIX}{}", hex::encode(bytes)))
}

/// Where the request carried its key, if anywhere.
#[derive(Debug, PartialEq, Eq)]
pub enum Presented {
    Missing,
    /// A key was only in the query string and query keys are disabled.
    QueryDisabled,
    Key(Vec<u8>),
}

#[derive(Deserialize)]
struct KeyQuery {
    api_key: Option<String>,
}

/// Extracts the key: `X-API-Key`, then `Authorization: Bearer`, then (if
/// enabled) the `api_key` query parameter.
#[must_use]
pub fn presented_key(headers: &HeaderMap, uri: &Uri, allow_query: bool) -> Presented {
    if let Some(v) = headers.get(&X_API_KEY) {
        return Presented::Key(v.as_bytes().to_vec());
    }
    if let Some(v) = headers.get(header::AUTHORIZATION) {
        let raw = v.as_bytes();
        let token = raw
            .get(..7)
            .filter(|p| p.eq_ignore_ascii_case(b"bearer "))
            .and_then(|_| raw.get(7..))
            .unwrap_or_default();
        // A non-Bearer Authorization header is a wrong credential, not a missing one.
        return Presented::Key(token.trim_ascii().to_vec());
    }
    if uri.query().is_some_and(|q| q.contains("api_key")) {
        let key = Query::<KeyQuery>::try_from_uri(uri)
            .ok()
            .and_then(|Query(q)| q.api_key);
        if let Some(k) = key {
            return if allow_query {
                Presented::Key(k.into_bytes())
            } else {
                Presented::QueryDisabled
            };
        }
    }
    Presented::Missing
}

/// Middleware for authenticated routes. Inserts [`Identity`] on success.
pub async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let ip = state.client_ip(&req);
    if state.cfg.no_auth() {
        req.extensions_mut()
            .insert(Identity::Anonymous(crate::net::limiter_ip(ip)));
        return next.run(req).await;
    }
    let presented = presented_key(req.headers(), req.uri(), state.cfg.allow_query_key);
    let key = match presented {
        Presented::Key(k) => k,
        // Keyless requests count against the strict per-IP public limit.
        missing => {
            if let Err(wait) = state.limits.check_public(ip) {
                return crate::limits::rate_limited(wait);
            }
            let err = if missing == Presented::QueryDisabled {
                ApiError::unauthorized(
                    "query_key_disabled",
                    "API keys in the query string are disabled: use the X-API-Key header",
                )
            } else {
                ApiError::unauthorized(
                    "missing_api_key",
                    "missing API key: send it in the X-API-Key header or as Authorization: Bearer <key>",
                )
            };
            return err.into_response();
        }
    };
    // Verify first: a valid key always passes, even from an IP that is
    // over its failed-attempt budget.
    match state.keys.verify(&key) {
        Some(hash) => {
            req.extensions_mut().insert(Identity::Key(hash));
            next.run(req).await
        }
        None => match state.limits.record_auth_failure(ip) {
            Ok(()) => ApiError::unauthorized("invalid_api_key", "invalid API key").into_response(),
            Err(wait) => auth_limited(wait),
        },
    }
}

fn auth_limited(wait: std::time::Duration) -> Response {
    ApiError::too_many(
        "auth_rate_limited",
        "too many failed authentication attempts; retry later",
        wait,
    )
    .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn verify_matches_only_configured_keys() {
        let set = KeySet::new(vec![parse_hash_hex(&hash_key_hex(b"hldl_good")).unwrap()]);
        assert!(set.verify(b"hldl_good").is_some());
        assert!(set.verify(b"hldl_bad").is_none());
        assert!(set.verify(b"").is_none());
        assert!(set.verify(&[b'a'; MAX_KEY_LEN + 1]).is_none());
        assert!(KeySet::default().verify(b"hldl_good").is_none());
    }

    #[test]
    fn generated_keys_are_unique_and_well_formed() {
        let a = generate_key().unwrap();
        let b = generate_key().unwrap();
        assert_ne!(a, b);
        assert!(a.starts_with(KEY_PREFIX));
        assert_eq!(a.len(), KEY_PREFIX.len() + 64);
        assert_eq!(hash_key_hex(a.as_bytes()).len(), 64);
    }

    #[test]
    fn parse_hash_hex_rejects_bad_input() {
        assert!(parse_hash_hex(&"a".repeat(64)).is_some());
        assert!(parse_hash_hex(&"A".repeat(64)).is_some());
        assert!(parse_hash_hex(&"a".repeat(63)).is_none());
        assert!(parse_hash_hex(&"g".repeat(64)).is_none());
    }

    #[test]
    fn presented_key_sources() {
        let uri: Uri = "/x?api_key=k1".parse().unwrap();
        let plain: Uri = "/x".parse().unwrap();
        let mut h = HeaderMap::new();
        assert_eq!(presented_key(&h, &plain, false), Presented::Missing);
        assert_eq!(presented_key(&h, &uri, false), Presented::QueryDisabled);
        assert_eq!(
            presented_key(&h, &uri, true),
            Presented::Key(b"k1".to_vec())
        );
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("bearer  k2"),
        );
        assert_eq!(
            presented_key(&h, &uri, true),
            Presented::Key(b"k2".to_vec())
        );
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(presented_key(&h, &plain, false), Presented::Key(Vec::new()));
        h.insert(X_API_KEY, HeaderValue::from_static("k3"));
        assert_eq!(
            presented_key(&h, &plain, false),
            Presented::Key(b"k3".to_vec())
        );
    }
}
