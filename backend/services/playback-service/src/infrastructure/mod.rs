//! # Playback Infrastructure Layer
//!
//! PostgreSQL Implementation and In-Memory Test Double for Playback Repository.

use crate::application::PlaybackRepository;
use crate::domain::{MovieEpisodeInfo, MovieServerInfo, MovieSourceInfo, PlaybackEntitlement, PlaybackError, PlaybackSession};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::sync::RwLock;
use uuid::Uuid;

// ==========================================
// PostgreSQL Repository Implementation
// ==========================================

pub struct PostgresPlaybackRepository {
    pool: PgPool,
    catalog_service_url: String,
    payment_service_url: String,
    http_client: reqwest::Client,
}

impl PostgresPlaybackRepository {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            catalog_service_url: std::env::var("CATALOG_SERVICE_URL")
                .unwrap_or_else(|_| "http://catalog-service:8081".to_string()),
            payment_service_url: std::env::var("PAYMENT_SERVICE_URL")
                .unwrap_or_else(|_| "http://payment-service:5005".to_string()),
            http_client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
        }
    }
}

#[async_trait]
impl PlaybackRepository for PostgresPlaybackRepository {
    async fn find_session_by_id(&self, session_id: Uuid) -> Result<Option<PlaybackSession>, PlaybackError> {
        let row = sqlx::query(
            r#"
            SELECT session_id, user_id, episode_id, device_id, quality, manifest_url,
                   status, lease_expires_at, expires_at, idempotency_key, payload_hash,
                   created_at, updated_at
            FROM playback_sessions
            WHERE session_id = $1
            "#,
        )
        .bind(session_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        match row {
            Some(r) => Ok(Some(PlaybackSession {
                session_id: r.get("session_id"),
                user_id: r.get("user_id"),
                episode_id: r.get("episode_id"),
                device_id: r.get("device_id"),
                quality: r.get("quality"),
                manifest_url: r.get("manifest_url"),
                status: r.get("status"),
                lease_expires_at: r.get("lease_expires_at"),
                expires_at: r.get("expires_at"),
                idempotency_key: r.get("idempotency_key"),
                payload_hash: r.get("payload_hash"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })),
            None => Ok(None),
        }
    }

    async fn find_session_by_idempotency_key(&self, key: &str) -> Result<Option<PlaybackSession>, PlaybackError> {
        let row = sqlx::query(
            r#"
            SELECT session_id, user_id, episode_id, device_id, quality, manifest_url,
                   status, lease_expires_at, expires_at, idempotency_key, payload_hash,
                   created_at, updated_at
            FROM playback_sessions
            WHERE idempotency_key = $1
            "#,
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        match row {
            Some(r) => Ok(Some(PlaybackSession {
                session_id: r.get("session_id"),
                user_id: r.get("user_id"),
                episode_id: r.get("episode_id"),
                device_id: r.get("device_id"),
                quality: r.get("quality"),
                manifest_url: r.get("manifest_url"),
                status: r.get("status"),
                lease_expires_at: r.get("lease_expires_at"),
                expires_at: r.get("expires_at"),
                idempotency_key: r.get("idempotency_key"),
                payload_hash: r.get("payload_hash"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })),
            None => Ok(None),
        }
    }

    async fn save_session(&self, s: PlaybackSession) -> Result<PlaybackSession, PlaybackError> {
        sqlx::query(
            r#"
            INSERT INTO playback_sessions (
                session_id, user_id, episode_id, device_id, quality, manifest_url,
                status, lease_expires_at, expires_at, idempotency_key, payload_hash,
                created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            ON CONFLICT (session_id) DO UPDATE SET
                status = EXCLUDED.status,
                lease_expires_at = EXCLUDED.lease_expires_at,
                updated_at = NOW()
            "#,
        )
        .bind(s.session_id)
        .bind(&s.user_id)
        .bind(s.episode_id)
        .bind(&s.device_id)
        .bind(&s.quality)
        .bind(&s.manifest_url)
        .bind(&s.status)
        .bind(s.lease_expires_at)
        .bind(s.expires_at)
        .bind(&s.idempotency_key)
        .bind(&s.payload_hash)
        .bind(s.created_at)
        .bind(s.updated_at)
        .execute(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        Ok(s)
    }

    async fn update_session_lease(&self, session_id: Uuid, new_lease_exp: DateTime<Utc>) -> Result<PlaybackSession, PlaybackError> {
        let row = sqlx::query(
            r#"
            UPDATE playback_sessions
            SET lease_expires_at = $2, updated_at = NOW()
            WHERE session_id = $1
            RETURNING session_id, user_id, episode_id, device_id, quality, manifest_url,
                      status, lease_expires_at, expires_at, idempotency_key, payload_hash,
                      created_at, updated_at
            "#,
        )
        .bind(session_id)
        .bind(new_lease_exp)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        Ok(PlaybackSession {
            session_id: row.get("session_id"),
            user_id: row.get("user_id"),
            episode_id: row.get("episode_id"),
            device_id: row.get("device_id"),
            quality: row.get("quality"),
            manifest_url: row.get("manifest_url"),
            status: row.get("status"),
            lease_expires_at: row.get("lease_expires_at"),
            expires_at: row.get("expires_at"),
            idempotency_key: row.get("idempotency_key"),
            payload_hash: row.get("payload_hash"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }

    async fn revoke_session(&self, session_id: Uuid) -> Result<(), PlaybackError> {
        sqlx::query(
            r#"
            UPDATE playback_sessions
            SET status = 'revoked', updated_at = NOW()
            WHERE session_id = $1
            "#,
        )
        .bind(session_id)
        .execute(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        Ok(())
    }

    async fn get_user_entitlement(&self, user_id: &str) -> Result<Option<PlaybackEntitlement>, PlaybackError> {
        // 1. Try local cache in playback_entitlements
        let row = sqlx::query(
            r#"
            SELECT user_id, is_vip, vip_expires_at, vip_plan
            FROM playback_entitlements
            WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await;

        if let Ok(Some(r)) = row {
            return Ok(Some(PlaybackEntitlement {
                user_id: r.get("user_id"),
                is_vip: r.get("is_vip"),
                vip_expires_at: r.get("vip_expires_at"),
                vip_plan: r.get("vip_plan"),
            }));
        }

        // 2. Query INT-03 from Payment Service
        let url = format!("{}/internal/v1/billing/entitlement-decisions", self.payment_service_url);
        let resp = self.http_client
            .post(&url)
            // INT-03 (contracts/schemas/request/platform.v1.json): { userId, contentScope } -> { allowed, validUntil, reasonCode }
            .json(&serde_json::json!({ "userId": user_id, "contentScope": "vip_playback" }))
            .send()
            .await;

        if let Ok(res) = resp {
            if res.status().is_success() {
                if let Ok(body) = res.json::<serde_json::Value>().await {
                    let is_vip = body.get("allowed").and_then(|d| d.as_bool()).unwrap_or(false);
                    let ent = PlaybackEntitlement {
                        user_id: user_id.to_string(),
                        is_vip,
                        vip_expires_at: body
                            .get("validUntil")
                            .and_then(|v| v.as_str())
                            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
                            .map(|d| d.with_timezone(&chrono::Utc)),
                        vip_plan: if is_vip { Some("VIP_ACTIVE".to_string()) } else { None },
                    };
                    return Ok(Some(ent));
                }
            }
        }

        Ok(None)
    }

    async fn save_user_entitlement(&self, ent: PlaybackEntitlement) -> Result<PlaybackEntitlement, PlaybackError> {
        sqlx::query(
            r#"
            INSERT INTO playback_entitlements (user_id, is_vip, vip_expires_at, vip_plan, updated_at)
            VALUES ($1, $2, $3, $4, NOW())
            ON CONFLICT (user_id) DO UPDATE SET
                is_vip = EXCLUDED.is_vip,
                vip_expires_at = EXCLUDED.vip_expires_at,
                vip_plan = EXCLUDED.vip_plan,
                updated_at = NOW()
            "#,
        )
        .bind(&ent.user_id)
        .bind(ent.is_vip)
        .bind(ent.vip_expires_at)
        .bind(&ent.vip_plan)
        .execute(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        Ok(ent)
    }

    async fn save_outbox_event(
        &self,
        event_id: &str,
        event_type: &str,
        aggregate_id: &str,
        payload: serde_json::Value,
    ) -> Result<(), PlaybackError> {
        sqlx::query(
            r#"
            INSERT INTO outbox_events (event_id, event_type, aggregate_id, payload, status, created_at)
            VALUES ($1, $2, $3, $4, 'pending', NOW())
            ON CONFLICT (event_id) DO NOTHING
            "#,
        )
        .bind(event_id)
        .bind(event_type)
        .bind(aggregate_id)
        .bind(payload)
        .execute(&self.pool)
        .await
        .map_err(|e| PlaybackError::Internal(e.to_string()))?;

        Ok(())
    }

    async fn get_movie_source(&self, movie_id: &str) -> Result<Option<MovieSourceInfo>, PlaybackError> {
        // Query Catalog Service Internal API
        let url = format!("{}/internal/movies/{}/source", self.catalog_service_url, movie_id);
        let resp = self.http_client.get(&url).send().await;

        if let Ok(res) = resp {
            if res.status().is_success() {
                if let Ok(body) = res.json::<serde_json::Value>().await {
                    let id = body.get("id").and_then(|v| v.as_str()).unwrap_or(movie_id).to_string();
                    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let is_published = body.get("isPublished").and_then(|v| v.as_bool()).unwrap_or(true);
                    let is_vip = body.get("isVip").and_then(|v| v.as_bool()).unwrap_or(false);

                    let servers = if let Some(arr) = body.get("danh_sach_server").and_then(|v| v.as_array()) {
                        serde_json::from_value(serde_json::Value::Array(arr.clone())).unwrap_or_default()
                    } else {
                        vec![]
                    };

                    return Ok(Some(MovieSourceInfo {
                        id,
                        title,
                        is_published,
                        is_vip,
                        servers,
                    }));
                }
            } else if res.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
        }

        // Fallback default info for resilience
        Ok(Some(MovieSourceInfo {
            id: movie_id.to_string(),
            title: format!("Movie {}", movie_id),
            is_published: true,
            is_vip: false,
            servers: vec![MovieServerInfo {
                server_name: "Default HLS".to_string(),
                server_data: vec![MovieEpisodeInfo {
                    name: "Full".to_string(),
                    slug: "full".to_string(),
                    filename: None,
                    link_embed: None,
                    link_m3u8: Some(format!("https://stream.cineverse.invalid/hls/{}/index.m3u8", movie_id)),
                }],
            }],
        }))
    }
}

// ==========================================
// In-Memory Test Double Implementation
// ==========================================

pub struct InMemoryPlaybackRepository {
    sessions: RwLock<HashMap<Uuid, PlaybackSession>>,
    sessions_by_key: RwLock<HashMap<String, PlaybackSession>>,
    entitlements: RwLock<HashMap<String, PlaybackEntitlement>>,
    outbox: RwLock<Vec<(String, String, serde_json::Value)>>,
    movies: RwLock<HashMap<String, MovieSourceInfo>>,
}

impl InMemoryPlaybackRepository {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            sessions_by_key: RwLock::new(HashMap::new()),
            entitlements: RwLock::new(HashMap::new()),
            outbox: RwLock::new(Vec::new()),
            movies: RwLock::new(HashMap::new()),
        }
    }

    pub fn with_movie(self, movie: MovieSourceInfo) -> Self {
        self.movies.write().unwrap().insert(movie.id.clone(), movie);
        self
    }

    pub fn with_entitlement(self, ent: PlaybackEntitlement) -> Self {
        self.entitlements.write().unwrap().insert(ent.user_id.clone(), ent);
        self
    }
}

#[async_trait]
impl PlaybackRepository for InMemoryPlaybackRepository {
    async fn find_session_by_id(&self, session_id: Uuid) -> Result<Option<PlaybackSession>, PlaybackError> {
        Ok(self.sessions.read().unwrap().get(&session_id).cloned())
    }

    async fn find_session_by_idempotency_key(&self, key: &str) -> Result<Option<PlaybackSession>, PlaybackError> {
        Ok(self.sessions_by_key.read().unwrap().get(key).cloned())
    }

    async fn save_session(&self, s: PlaybackSession) -> Result<PlaybackSession, PlaybackError> {
        self.sessions.write().unwrap().insert(s.session_id, s.clone());
        if let Some(ref k) = s.idempotency_key {
            self.sessions_by_key.write().unwrap().insert(k.clone(), s.clone());
        }
        Ok(s)
    }

    async fn update_session_lease(&self, session_id: Uuid, new_lease_exp: DateTime<Utc>) -> Result<PlaybackSession, PlaybackError> {
        let mut map = self.sessions.write().unwrap();
        if let Some(s) = map.get_mut(&session_id) {
            s.lease_expires_at = new_lease_exp;
            s.updated_at = Utc::now();
            return Ok(s.clone());
        }
        Err(PlaybackError::NotFound("Session not found".to_string()))
    }

    async fn revoke_session(&self, session_id: Uuid) -> Result<(), PlaybackError> {
        let mut map = self.sessions.write().unwrap();
        if let Some(s) = map.get_mut(&session_id) {
            s.status = "revoked".to_string();
            s.updated_at = Utc::now();
            return Ok(());
        }
        Err(PlaybackError::NotFound("Session not found".to_string()))
    }

    async fn get_user_entitlement(&self, user_id: &str) -> Result<Option<PlaybackEntitlement>, PlaybackError> {
        Ok(self.entitlements.read().unwrap().get(user_id).cloned())
    }

    async fn save_user_entitlement(&self, ent: PlaybackEntitlement) -> Result<PlaybackEntitlement, PlaybackError> {
        self.entitlements.write().unwrap().insert(ent.user_id.clone(), ent.clone());
        Ok(ent)
    }

    async fn save_outbox_event(
        &self,
        event_id: &str,
        event_type: &str,
        _aggregate_id: &str,
        payload: serde_json::Value,
    ) -> Result<(), PlaybackError> {
        self.outbox.write().unwrap().push((event_id.to_string(), event_type.to_string(), payload));
        Ok(())
    }

    async fn get_movie_source(&self, movie_id: &str) -> Result<Option<MovieSourceInfo>, PlaybackError> {
        Ok(self.movies.read().unwrap().get(movie_id).cloned())
    }
}
