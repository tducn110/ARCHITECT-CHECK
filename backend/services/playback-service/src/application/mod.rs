//! # Playback Application Layer
//!
//! Use cases, DTOs, and Port interfaces for CineVerse Playback Microservice.
//! Implements PLAY-01 (CreatePlaybackSession), INT-05 (SignManifest), and Legacy Authorize flows.

use crate::domain::{MovieSourceInfo, PlaybackEntitlement, PlaybackError, PlaybackSession};
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

// ==========================================
// Ports (Repository Interface)
// ==========================================

#[async_trait]
pub trait PlaybackRepository: Send + Sync {
    async fn find_session_by_id(&self, session_id: Uuid) -> Result<Option<PlaybackSession>, PlaybackError>;
    async fn find_session_by_idempotency_key(&self, key: &str) -> Result<Option<PlaybackSession>, PlaybackError>;
    async fn save_session(&self, session: PlaybackSession) -> Result<PlaybackSession, PlaybackError>;
    async fn update_session_lease(&self, session_id: Uuid, new_lease_exp: DateTime<Utc>) -> Result<PlaybackSession, PlaybackError>;
    async fn revoke_session(&self, session_id: Uuid) -> Result<(), PlaybackError>;
    async fn get_user_entitlement(&self, user_id: &str) -> Result<Option<PlaybackEntitlement>, PlaybackError>;
    async fn save_user_entitlement(&self, entitlement: PlaybackEntitlement) -> Result<PlaybackEntitlement, PlaybackError>;
    async fn save_outbox_event(&self, event_id: &str, event_type: &str, aggregate_id: &str, payload: serde_json::Value) -> Result<(), PlaybackError>;
    async fn get_movie_source(&self, movie_id: &str) -> Result<Option<MovieSourceInfo>, PlaybackError>;
}

// ==========================================
// DTOs for PLAY-01 (CreatePlaybackSession)
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePlaybackSessionRequest {
    pub episode_id: Uuid,
    pub device_id: String,
    pub preferred_quality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePlaybackSessionResponse {
    pub session_id: Uuid,
    pub manifest_url: String,
    pub expires_at: DateTime<Utc>,
    pub available_qualities: Vec<String>,
}

// ==========================================
// DTOs for INT-05 (SignManifest)
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignManifestRequest {
    pub session_id: Uuid,
    pub source_ref: String,
    pub max_expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignManifestResponse {
    pub manifest_url: String,
    pub expires_at: DateTime<Utc>,
}

// ==========================================
// Legacy DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyAuthorizeRequest {
    pub movie_id: String,
    pub episode_slug: Option<String>,
    #[serde(default)]
    pub server_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyAuthorizeResponse {
    pub success: bool,
    pub movie_id: String,
    pub title: String,
    pub is_vip_required: bool,
    pub is_vip_active: bool,
    pub can_watch_full: bool,
    pub preview_limit_seconds: Option<i32>,
    pub playback_token: String,
    pub servers: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyTokenClaims {
    #[serde(rename = "userId")]
    pub user_id: String,
    #[serde(rename = "movieId")]
    pub movie_id: String,
    #[serde(rename = "episodeSlug")]
    pub episode_slug: String,
    #[serde(rename = "canWatchFull")]
    pub can_watch_full: bool,
    #[serde(rename = "isVipActive")]
    pub is_vip_active: bool,
    #[serde(rename = "previewLimitSeconds")]
    pub preview_limit_seconds: Option<i32>,
    #[serde(rename = "issuedAt")]
    pub issued_at: i64,
    pub exp: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserEntitlementResponse {
    pub success: bool,
    pub user_id: String,
    pub is_vip: bool,
    pub vip_expires_at: Option<DateTime<Utc>>,
    pub vip_plan: Option<String>,
}

// ==========================================
// Application Service State & Handlers
// ==========================================

#[derive(Clone)]
pub struct PlaybackServiceState {
    pub repo: Arc<dyn PlaybackRepository>,
    pub jwt_secret: String,
    pub cdn_signing_key: String,
    pub payment_service_url: String,
    pub catalog_service_url: String,
    pub gateway_public_key: Option<[u8; 32]>,
}

impl PlaybackServiceState {
    pub fn new(repo: Arc<dyn PlaybackRepository>) -> Self {
        Self {
            repo,
            jwt_secret: std::env::var("JWT_SECRET").unwrap_or_else(|_| "cineverse-v2-dev-secret-key-change-in-prod".to_string()),
            cdn_signing_key: std::env::var("CDN_SIGNING_KEY").unwrap_or_else(|_| "cineverse-cdn-secret-signing-key".to_string()),
            payment_service_url: std::env::var("PAYMENT_SERVICE_URL").unwrap_or_else(|_| "http://payment-service:5005".to_string()),
            catalog_service_url: std::env::var("CATALOG_SERVICE_URL").unwrap_or_else(|_| "http://catalog-service:8081".to_string()),
            gateway_public_key: None,
        }
    }

    pub fn with_gateway_public_key(mut self, key: Option<[u8; 32]>) -> Self {
        self.gateway_public_key = key;
        self
    }

    pub fn with_jwt_secret(mut self, secret: impl Into<String>) -> Self {
        self.jwt_secret = secret.into();
        self
    }

    // ==========================================
    // Use Case: PLAY-01 CreatePlaybackSession
    // ==========================================
    pub async fn create_playback_session(
        &self,
        idempotency_key: &str,
        user_id: &str,
        user_role: &str,
        req: CreatePlaybackSessionRequest,
    ) -> Result<CreatePlaybackSessionResponse, PlaybackError> {
        if req.device_id.trim().is_empty() {
            return Err(PlaybackError::BadRequest("deviceId không được để trống".to_string()));
        }

        // 1. Calculate Payload Hash for Idempotency
        let mut hasher = Sha256::new();
        hasher.update(req.episode_id.as_bytes());
        hasher.update(req.device_id.as_bytes());
        hasher.update(req.preferred_quality.as_bytes());
        let payload_hash = hex::encode(hasher.finalize());

        // 2. Check Idempotency Replay
        if let Some(existing) = self.repo.find_session_by_idempotency_key(idempotency_key).await? {
            if existing.payload_hash.as_deref() == Some(&payload_hash) {
                tracing::info!(session_id = %existing.session_id, "Idempotency replay: returning existing playback session");
                let available_qualities = if user_role == "admin" || existing.quality == "2160p" || existing.quality == "1080p" {
                    vec!["480p".to_string(), "720p".to_string(), "1080p".to_string()]
                } else {
                    vec!["480p".to_string(), "720p".to_string()]
                };
                return Ok(CreatePlaybackSessionResponse {
                    session_id: existing.session_id,
                    manifest_url: existing.manifest_url,
                    expires_at: existing.expires_at,
                    available_qualities,
                });
            } else {
                return Err(PlaybackError::Conflict(
                    "Idempotency-Key đã được sử dụng với payload khác".to_string(),
                ));
            }
        }

        // 3. Check Entitlement (Local Cache or INT-03 from Payment Service)
        let is_vip = if user_role == "admin" {
            true
        } else if let Ok(Some(ent)) = self.repo.get_user_entitlement(user_id).await {
            ent.is_active_vip()
        } else {
            false
        };

        // 4. Quality Negotiation & Fallback

        let selected_quality = match req.preferred_quality.as_str() {
            "2160p" if is_vip || user_role == "admin" => "2160p",
            "1080p" if is_vip || user_role == "admin" => "1080p",
            "720p" => "720p",
            "480p" => "480p",
            _ => {
                // "auto" or requested quality above entitlement: fallback
                if is_vip || user_role == "admin" {
                    "1080p"
                } else {
                    "720p"
                }
            }
        };

        // 5. Generate Signed Manifest URL
        let session_id = Uuid::new_v4();
        let now = Utc::now();
        let expires_at = now + Duration::hours(6);
        let lease_expires_at = now + Duration::seconds(90);

        let mut mac = HmacSha256::new_from_slice(self.cdn_signing_key.as_bytes())
            .map_err(|e| PlaybackError::Internal(e.to_string()))?;
        mac.update(session_id.as_bytes());
        mac.update(req.episode_id.as_bytes());
        mac.update(expires_at.timestamp().to_string().as_bytes());
        let sig = hex::encode(mac.finalize().into_bytes());

        let manifest_url = format!(
            "https://stream.cineverse.invalid/hls/{}/master.m3u8?session={}&quality={}&expires={}&sig={}",
            req.episode_id, session_id, selected_quality, expires_at.timestamp(), sig
        );

        // 6. Persist Session
        let session = PlaybackSession {
            session_id,
            user_id: user_id.to_string(),
            episode_id: req.episode_id,
            device_id: req.device_id,
            quality: selected_quality.to_string(),
            manifest_url: manifest_url.clone(),
            status: "active".to_string(),
            lease_expires_at,
            expires_at,
            idempotency_key: Some(idempotency_key.to_string()),
            payload_hash: Some(payload_hash),
            created_at: now,
            updated_at: now,
        };

        self.repo.save_session(session).await?;

        // 7. Publish Outbox Event
        let event_payload = serde_json::json!({
            "sessionId": session_id,
            "userId": user_id,
            "episodeId": req.episode_id,
            "quality": selected_quality,
            "expiresAt": expires_at.to_rfc3339()
        });
        self.repo
            .save_outbox_event(
                &format!("evt_{}", session_id),
                "PlaybackSessionStarted",
                &session_id.to_string(),
                event_payload,
            )
            .await?;

        // Format filtered available qualities for response
        let res_qualities = if is_vip || user_role == "admin" {
            vec!["480p".to_string(), "720p".to_string(), "1080p".to_string()]
        } else {
            vec!["480p".to_string(), "720p".to_string()]
        };

        Ok(CreatePlaybackSessionResponse {
            session_id,
            manifest_url,
            expires_at,
            available_qualities: res_qualities,
        })
    }

    // ==========================================
    // Use Case: INT-05 SignManifest
    // ==========================================
    pub async fn sign_manifest(
        &self,
        req: SignManifestRequest,
    ) -> Result<SignManifestResponse, PlaybackError> {
        if req.source_ref.trim().is_empty() {
            return Err(PlaybackError::BadRequest("sourceRef không được để trống".to_string()));
        }

        // Verify session is valid if provided
        let now = Utc::now();
        let max_exp = if req.max_expires_at < now {
            return Err(PlaybackError::BadRequest("maxExpiresAt không thể ở quá khứ".to_string()));
        } else {
            req.max_expires_at.min(now + Duration::hours(6))
        };

        let mut mac = HmacSha256::new_from_slice(self.cdn_signing_key.as_bytes())
            .map_err(|e| PlaybackError::Internal(e.to_string()))?;
        mac.update(req.session_id.as_bytes());
        mac.update(req.source_ref.as_bytes());
        mac.update(max_exp.timestamp().to_string().as_bytes());
        let sig = hex::encode(mac.finalize().into_bytes());

        let manifest_url = format!(
            "https://stream.cineverse.invalid/assets/{}?session={}&expires={}&sig={}",
            req.source_ref, req.session_id, max_exp.timestamp(), sig
        );

        Ok(SignManifestResponse {
            manifest_url,
            expires_at: max_exp,
        })
    }

    // ==========================================
    // Use Case: Legacy Authorize Playback
    // ==========================================
    pub async fn legacy_authorize_playback(
        &self,
        user_id: Option<String>,
        user_role: &str,
        req: LegacyAuthorizeRequest,
    ) -> Result<LegacyAuthorizeResponse, PlaybackError> {
        let movie = self.repo.get_movie_source(&req.movie_id).await?;
        let movie = match movie {
            Some(m) => m,
            None => {
                return Err(PlaybackError::NotFound("Không tìm thấy thông tin phim".to_string()));
            }
        };

        // SEC-TC-07: Phim ẩn/chưa xuất bản chỉ cho phép Admin xem
        if !movie.is_published && user_role != "admin" {
            return Err(PlaybackError::NotFound(
                "Phim hiện chưa được xuất bản hoặc đã ngừng chiếu".to_string(),
            ));
        }

        let is_vip_required = movie.is_vip;
        let mut can_watch_full = true;
        let mut is_vip_active = false;

        if is_vip_required {
            if user_role == "admin" {
                can_watch_full = true;
                is_vip_active = true;
            } else if let Some(ref uid) = user_id {
                if let Ok(Some(ent)) = self.repo.get_user_entitlement(uid).await {
                    if ent.is_active_vip() {
                        can_watch_full = true;
                        is_vip_active = true;
                    } else {
                        can_watch_full = false;
                        is_vip_active = false;
                    }
                } else {
                    can_watch_full = false;
                    is_vip_active = false;
                }
            } else {
                can_watch_full = false;
                is_vip_active = false;
            }
        }

        let preview_limit_seconds = if can_watch_full { None } else { Some(300) };

        // Generate Legacy Playback JWT Token
        let now_sec = Utc::now().timestamp();
        let exp = (Utc::now() + Duration::hours(6)).timestamp() as usize;

        let claims = LegacyTokenClaims {
            user_id: user_id.unwrap_or_else(|| "anonymous".to_string()),
            movie_id: movie.id.clone(),
            episode_slug: req.episode_slug.unwrap_or_else(|| "full".to_string()),
            can_watch_full,
            is_vip_active,
            preview_limit_seconds,
            issued_at: now_sec,
            exp,
        };

        let playback_token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(self.jwt_secret.as_bytes()),
        )
        .map_err(|e| PlaybackError::Internal(format!("Lỗi ký playback token: {}", e)))?;

        let servers_json = serde_json::to_value(&movie.servers).unwrap_or(serde_json::json!([]));

        Ok(LegacyAuthorizeResponse {
            success: true,
            movie_id: movie.id,
            title: movie.title,
            is_vip_required,
            is_vip_active,
            can_watch_full,
            preview_limit_seconds,
            playback_token,
            servers: servers_json,
        })
    }

    // ==========================================
    // Use Case: Verify Playback Token
    // ==========================================
    pub fn verify_playback_token(&self, token: &str) -> Result<LegacyTokenClaims, PlaybackError> {
        let mut validation = Validation::default();
        validation.validate_exp = true;

        let token_data = decode::<LegacyTokenClaims>(
            token,
            &DecodingKey::from_secret(self.jwt_secret.as_bytes()),
            &validation,
        )
        .map_err(|_| PlaybackError::Unauthorized("Playback token không hợp lệ hoặc đã hết hạn".to_string()))?;

        Ok(token_data.claims)
    }

    // ==========================================
    // Use Case: Get User Entitlement
    // ==========================================
    pub async fn get_user_entitlement(
        &self,
        user_id: Option<&str>,
        user_role: &str,
    ) -> Result<UserEntitlementResponse, PlaybackError> {
        let user_id = match user_id {
            Some(id) if !id.trim().is_empty() => id,
            _ => {
                return Ok(UserEntitlementResponse {
                    success: true,
                    user_id: "anonymous".to_string(),
                    is_vip: false,
                    vip_expires_at: None,
                    vip_plan: None,
                });
            }
        };

        if user_role == "admin" {
            return Ok(UserEntitlementResponse {
                success: true,
                user_id: user_id.to_string(),
                is_vip: true,
                vip_expires_at: None,
                vip_plan: Some("ADMIN_PERMANENT".to_string()),
            });
        }

        let ent = self.repo.get_user_entitlement(user_id).await?;
        let (is_vip, expires_at, plan) = match ent {
            Some(e) => (e.is_active_vip(), e.vip_expires_at, e.vip_plan),
            None => (false, None, None),
        };

        Ok(UserEntitlementResponse {
            success: true,
            user_id: user_id.to_string(),
            is_vip,
            vip_expires_at: expires_at,
            vip_plan: plan,
        })
    }
}
