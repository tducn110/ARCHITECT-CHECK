//! # CineVerse Signed Internal Trusted Context SDK (Rust)
//!
//! Thực thi ranh giới Zero-Trust nội bộ theo chuẩn ADR-003:
//! Xác minh chữ ký số Ed25519 (EdDSA) trên header `x-cineverse-context` do API Gateway ký.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const HEADER_NAME: &str = "x-cineverse-context";

#[derive(Debug, Error)]
pub enum ContextError {
    #[error("Header context thiếu hoặc rỗng")]
    MissingHeader,
    #[error("Context token không đúng định dạng Compact JWS (kỳ vọng 3 phần ngăn cách bởi dấu chấm)")]
    InvalidTokenFormat,
    #[error("Lỗi giải mã Base64URL: {0}")]
    Base64DecodeError(String),
    #[error("Lỗi phân tích JSON payload: {0}")]
    JsonError(#[from] serde_json::Error),
    #[error("Chữ ký số Ed25519 không hợp lệ")]
    InvalidSignature,
    #[error("Khóa công khai Ed25519 không hợp lệ")]
    InvalidPublicKey,
    #[error("Context Token đã hết hạn (exp: {exp}, now: {now})")]
    TokenExpired { exp: i64, now: i64 },
    #[error("Context Token chưa có hiệu lực (nbf: {nbf}, now: {now})")]
    TokenNotYetValid { nbf: i64, now: i64 },
    #[error("Audience không khớp (kỳ vọng: {expected}, nhận được: {actual})")]
    AudienceMismatch { expected: String, actual: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedContext {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub role: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub sid: Option<String>,
    #[serde(rename = "requestId", default)]
    pub request_id: Option<String>,
    pub iat: i64,
    #[serde(default)]
    pub nbf: Option<i64>,
    pub exp: i64,
    #[serde(default)]
    pub jti: Option<String>,
}

impl VerifiedContext {
    /// Kiểm tra người dùng có quyền quản trị viên (admin)
    pub fn is_admin(&self) -> bool {
        self.role.eq_ignore_ascii_case("admin")
    }

    /// Kiểm tra người dùng có scope cụ thể
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }
}

/// Xác minh Verified Context Token bằng khóa công khai Ed25519 32-byte
pub fn verify_context_token(
    token: &str,
    public_key_bytes: &[u8; 32],
    expected_audience: &str,
) -> Result<VerifiedContext, ContextError> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(ContextError::InvalidTokenFormat);
    }

    let encoded_header = parts[0];
    let encoded_payload = parts[1];
    let encoded_signature = parts[2];

    // 1. Giải mã chữ ký Ed25519
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(encoded_signature)
        .map_err(|e| ContextError::Base64DecodeError(e.to_string()))?;

    if signature_bytes.len() != 64 {
        return Err(ContextError::InvalidSignature);
    }

    let signature = Signature::from_slice(&signature_bytes)
        .map_err(|_| ContextError::InvalidSignature)?;

    // 2. Chuẩn bị signing input: header.payload
    let signing_input = format!("{}.{}", encoded_header, encoded_payload);

    // 3. Xác minh chữ ký Ed25519
    let verifying_key = VerifyingKey::from_bytes(public_key_bytes)
        .map_err(|_| ContextError::InvalidPublicKey)?;

    verifying_key
        .verify(signing_input.as_bytes(), &signature)
        .map_err(|_| ContextError::InvalidSignature)?;

    // 4. Giải mã payload JSON
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(encoded_payload)
        .map_err(|e| ContextError::Base64DecodeError(e.to_string()))?;

    let context: VerifiedContext = serde_json::from_slice(&payload_bytes)?;

    // 5. Kiểm tra thời gian hiệu lực
    let now = Utc::now().timestamp();
    if now > context.exp {
        return Err(ContextError::TokenExpired {
            exp: context.exp,
            now,
        });
    }

    if let Some(nbf) = context.nbf {
        if now < nbf {
            return Err(ContextError::TokenNotYetValid { nbf, now });
        }
    }

    // 6. Kiểm tra Audience binding
    if context.aud != expected_audience {
        return Err(ContextError::AudienceMismatch {
            expected: expected_audience.to_string(),
            actual: context.aud,
        });
    }

    Ok(context)
}

/// Giải mã khóa công khai Ed25519 từ chuỗi Hex 64 ký tự (32 byte)
pub fn decode_hex_public_key(hex_str: &str) -> Result<[u8; 32], ContextError> {
    let clean = hex_str.trim();
    let mut bytes = [0u8; 32];
    hex::decode_to_slice(clean, &mut bytes).map_err(|_| ContextError::InvalidPublicKey)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use rand::RngCore;

    fn generate_test_key() -> SigningKey {
        let mut rng = rand::rngs::OsRng;
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        SigningKey::from_bytes(&seed)
    }

    #[test]
    fn test_verify_context_roundtrip() {
        let signing_key = generate_test_key();
        let public_key_bytes = signing_key.verifying_key().to_bytes();

        let header = r#"{"alg":"EdDSA","typ":"JWT"}"#;
        let now = Utc::now().timestamp();
        let payload = serde_json::json!({
            "iss": "cineverse-api-gateway",
            "aud": "catalog-service",
            "sub": "user-uuid-1234",
            "role": "admin",
            "scopes": ["catalog:read", "catalog:write"],
            "sid": "session-uuid-5678",
            "iat": now,
            "exp": now + 60
        });

        let enc_h = URL_SAFE_NO_PAD.encode(header);
        let enc_p = URL_SAFE_NO_PAD.encode(payload.to_string());
        let signing_input = format!("{}.{}", enc_h, enc_p);

        let sig = signing_key.sign(signing_input.as_bytes());
        let enc_s = URL_SAFE_NO_PAD.encode(sig.to_bytes());

        let token = format!("{}.{}.{}", enc_h, enc_p, enc_s);

        let verified = verify_context_token(&token, &public_key_bytes, "catalog-service").unwrap();
        assert_eq!(verified.sub, "user-uuid-1234");
        assert!(verified.is_admin());
        assert!(verified.has_scope("catalog:read"));
    }

    #[test]
    fn test_reject_tampered_token() {
        let signing_key = generate_test_key();
        let public_key_bytes = signing_key.verifying_key().to_bytes();

        let header = r#"{"alg":"EdDSA","typ":"JWT"}"#;
        let now = Utc::now().timestamp();
        let payload = serde_json::json!({
            "iss": "cineverse-api-gateway",
            "aud": "catalog-service",
            "sub": "user-uuid-1234",
            "role": "user",
            "exp": now + 60
        });

        let enc_h = URL_SAFE_NO_PAD.encode(header);
        let enc_p = URL_SAFE_NO_PAD.encode(payload.to_string());
        let signing_input = format!("{}.{}", enc_h, enc_p);
        let sig = signing_key.sign(signing_input.as_bytes());
        let enc_s = URL_SAFE_NO_PAD.encode(sig.to_bytes());

        // Tamper payload
        let tampered_p = URL_SAFE_NO_PAD.encode(r#"{"sub":"hacked","role":"admin"}"#);
        let tampered_token = format!("{}.{}.{}", enc_h, tampered_p, enc_s);

        assert!(verify_context_token(&tampered_token, &public_key_bytes, "catalog-service").is_err());
    }

    #[test]
    fn test_reject_wrong_audience() {
        let signing_key = generate_test_key();
        let public_key_bytes = signing_key.verifying_key().to_bytes();

        let header = r#"{"alg":"EdDSA","typ":"JWT"}"#;
        let now = Utc::now().timestamp();
        let payload = serde_json::json!({
            "iss": "cineverse-api-gateway",
            "aud": "playback-service", // Ký cho playback-service
            "sub": "user-uuid-1234",
            "role": "admin",
            "iat": now,
            "exp": now + 60
        });

        let enc_h = URL_SAFE_NO_PAD.encode(header);
        let enc_p = URL_SAFE_NO_PAD.encode(payload.to_string());
        let signing_input = format!("{}.{}", enc_h, enc_p);
        let sig = signing_key.sign(signing_input.as_bytes());
        let enc_s = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        let token = format!("{}.{}.{}", enc_h, enc_p, enc_s);

        // Catalog-service verify -> fail!
        let err = verify_context_token(&token, &public_key_bytes, "catalog-service").unwrap_err();
        match err {
            ContextError::AudienceMismatch { .. } => (),
            other => panic!("Kỳ vọng AudienceMismatch, nhận: {:?}", other),
        }
    }
}
