//! Optional constant-time API key authentication for SwarAI.
//!
//! When `SWARAI_API_KEYS` is unset or empty, authentication is disabled so local
//! loopback development and smoke checks keep working without setup. When set to
//! a comma-separated list of keys, protected routes accept either ElevenLabs'
//! `xi-api-key` header, `Authorization: Bearer <key>`, or `?xi_api_key=<key>` /
//! `?api_key=<key>` for WebSocket upgrades.

use axum::{
    Json,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use subtle::ConstantTimeEq;

#[derive(Clone)]
pub struct ApiKeyAuth {
    keys: Vec<Vec<u8>>,
}

impl ApiKeyAuth {
    pub fn from_env() -> Self {
        let raw = std::env::var("SWARAI_API_KEYS").unwrap_or_default();
        Self::from_csv(&raw)
    }

    pub fn from_csv(raw: &str) -> Self {
        let keys = raw
            .split(',')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(|k| k.as_bytes().to_vec())
            .collect();
        Self { keys }
    }

    pub fn is_enabled(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Constant-time match against all configured keys.
    pub fn verify(&self, candidate: &str) -> bool {
        if self.keys.is_empty() {
            return true;
        }
        let candidate_bytes = candidate.as_bytes();
        let mut matched = 0u8;
        for key in &self.keys {
            if key.len() == candidate_bytes.len() {
                matched |= key.as_slice().ct_eq(candidate_bytes).unwrap_u8();
            }
        }
        matched == 1
    }
}

#[derive(Serialize)]
struct AuthError {
    error: &'static str,
    message: &'static str,
}

fn extract_key_from_request(req: &Request) -> Option<String> {
    if let Some(val) = req
        .headers()
        .get("xi-api-key")
        .and_then(|v| v.to_str().ok())
    {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    if let Some(auth) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(token) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    // Allow query-string API key for browser WebSocket upgrades that cannot set headers.
    if let Some(query) = req.uri().query() {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if (k == "xi_api_key" || k == "api_key") && !v.is_empty() {
                    return Some(v.to_owned());
                }
            }
        }
    }
    None
}

pub async fn require_api_key(State(auth): State<ApiKeyAuth>, req: Request, next: Next) -> Response {
    if !auth.is_enabled() {
        return next.run(req).await;
    }

    let path = req.uri().path();
    if path == "/" || path == "/health" {
        return next.run(req).await;
    }

    match extract_key_from_request(&req) {
        Some(key) if auth.verify(&key) => next.run(req).await,
        _ => (
            StatusCode::UNAUTHORIZED,
            Json(AuthError {
                error: "unauthorized",
                message: "Provide a valid API key in the xi-api-key or Authorization: Bearer header.",
            }),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_when_empty() {
        let auth = ApiKeyAuth::from_csv("  , ");
        assert!(!auth.is_enabled());
        assert!(auth.verify("anything"));
    }

    #[test]
    fn verifies_configured_keys_in_constant_time() {
        let auth = ApiKeyAuth::from_csv("swar_alpha, swar_beta");
        assert!(auth.is_enabled());
        assert!(auth.verify("swar_alpha"));
        assert!(auth.verify("swar_beta"));
        assert!(!auth.verify("swar_wrong"));
        assert!(!auth.verify("swar_alph"));
    }
}
