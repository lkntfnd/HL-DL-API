//! API key authentication.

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
pub const KEY_PREFIX: &str = "hldl_";

pub const X_API_KEY: header::HeaderName = header::HeaderName::from_static("x-api-key");

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyHash(pub [u8; 32]);

impl fmt::Debug for KeyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyHash({}..)", hex::encode(&self.0[..4]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Identity {
    Key(KeyHash),
    Anonymous(IpAddr),
}

/// What an authenticated request may do; inserted next to [`Identity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    /// A key listed in `HLDL_ADMIN_KEY_HASHES`: may change notification settings.
    Admin,
}

#[derive(Clone, Default)]
pub struct KeySet {
    hashes: Vec<[u8; 32]>,
    admin: Vec<[u8; 32]>,
}

impl fmt::Debug for KeySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeySet")
            .field("len", &self.hashes.len())
            .field("admin", &self.admin.len())
            .finish()
    }
}

impl KeySet {
    #[must_use]
    pub fn new(hashes: Vec<[u8; 32]>) -> Self {
        Self {
            hashes,
            admin: Vec::new(),
        }
    }

    /// Admin keys are normal keys too.
    #[must_use]
    pub fn with_admin(mut self, admin: Vec<[u8; 32]>) -> Self {
        for h in &admin {
            if !self.hashes.contains(h) {
                self.hashes.push(*h);
            }
        }
        self.admin = admin;
        self
    }

    /// Like [`Self::verify`], and also whether the key is an admin key. Both lists are scanned in full.
    #[must_use]
    pub fn verify_role(&self, presented: &[u8]) -> Option<(KeyHash, Role)> {
        let hash = self.verify(presented)?;
        let mut admin = subtle::Choice::from(0u8);
        for h in &self.admin {
            admin |= h.ct_eq(&hash.0);
        }
        let role = if bool::from(admin) {
            Role::Admin
        } else {
            Role::User
        };
        Some((hash, role))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }

    #[must_use]
    pub fn verify(&self, presented: &[u8]) -> Option<KeyHash> {
        if presented.is_empty() || presented.len() > MAX_KEY_LEN {
            return None;
        }
        let digest: [u8; 32] = Sha256::digest(presented).into();
        // Compares against every entry so timing does not reveal the position.
        let mut matched = subtle::Choice::from(0u8);
        for h in &self.hashes {
            matched |= h.ct_eq(&digest);
        }
        bool::from(matched).then_some(KeyHash(digest))
    }
}

#[must_use]
pub fn hash_key_hex(key: &[u8]) -> String {
    hex::encode(Sha256::digest(key))
}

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

#[derive(Debug, PartialEq, Eq)]
pub enum Presented {
    Missing,
    QueryDisabled,
    Key(Vec<u8>),
}

#[derive(Deserialize)]
struct KeyQuery {
    api_key: Option<String>,
}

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

pub async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let ip = state.client_ip(&req);
    if state.cfg.no_auth() {
        req.extensions_mut()
            .insert(Identity::Anonymous(crate::net::limiter_ip(ip)));
        req.extensions_mut().insert(Role::User);
        return next.run(req).await;
    }
    let presented = presented_key(req.headers(), req.uri(), state.cfg.allow_query_key);
    let key = match presented {
        Presented::Key(k) => k,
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
    match state.keys.verify_role(&key) {
        Some((hash, role)) => {
            req.extensions_mut().insert(Identity::Key(hash));
            req.extensions_mut().insert(role);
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
    fn admin_keys_are_normal_keys_with_the_admin_role() {
        let h = |k: &[u8]| parse_hash_hex(&hash_key_hex(k)).unwrap();
        let set = KeySet::new(vec![h(b"hldl_user")]).with_admin(vec![h(b"hldl_admin")]);
        assert_eq!(set.verify_role(b"hldl_user").unwrap().1, Role::User);
        assert_eq!(set.verify_role(b"hldl_admin").unwrap().1, Role::Admin);
        assert!(set.verify(b"hldl_admin").is_some());
        assert!(set.verify_role(b"hldl_other").is_none());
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
