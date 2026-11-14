//! # Playback Domain Layer
//!
//! Core entities, business invariants, and error definitions for CineVerse Playback Microservice.
//! Conforms to `contracts/http/playback.openapi.yaml` (PLAY-01, INT-05).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackSession {
    pub session_id: Uuid,
    pub user_id: String,
    pub episode_id: Uuid,
    pub device_id: String,
    pub quality: String,
    pub manifest_url: String,
    pub status: String,
    pub lease_expires_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub idempotency_key: Option<String>,
    pub payload_hash: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackEntitlement {
    pub user_id: String,
    pub is_vip: bool,
    pub vip_expires_at: Option<DateTime<Utc>>,
    pub vip_plan: Option<String>,
}

impl PlaybackEntitlement {
    pub fn is_active_vip(&self) -> bool {
        if !self.is_vip {
            return false;
        }
        match self.vip_expires_at {
            Some(exp) => exp > Utc::now(),
            None => true, // Permanent VIP
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieSourceInfo {
    pub id: String,
    pub title: String,
    pub is_published: bool,
    pub is_vip: bool,
    pub servers: Vec<MovieServerInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieServerInfo {
    pub server_name: String,
    pub server_data: Vec<MovieEpisodeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieEpisodeInfo {
    pub name: String,
    pub slug: String,
    pub filename: Option<String>,
    pub link_embed: Option<String>,
    pub link_m3u8: Option<String>,
}

#[derive(Debug, Error)]
pub enum PlaybackError {
    #[error("Không tìm thấy: {0}")]
    NotFound(String),

    #[error("Chưa xác thực: {0}")]
    Unauthorized(String),

    #[error("Không có quyền truy cập: {0}")]
    Forbidden(String),

    #[error("Xung đột dữ liệu: {0}")]
    Conflict(String),

    #[error("Dữ liệu yêu cầu không hợp lệ: {0}")]
    BadRequest(String),

    #[error("Nội dung không khả dụng: {0}")]
    ContentUnavailable(String),

    #[error("Lỗi hệ thống: {0}")]
    Internal(String),
}
