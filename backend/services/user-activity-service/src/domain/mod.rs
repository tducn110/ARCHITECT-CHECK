//! # User Activity Domain Layer
//!
//! Domain entities, value objects, and business invariant errors.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Favorite {
    pub id: Uuid,
    pub user_id: String,
    pub movie_id: String,
    pub title: Option<String>,
    pub poster_path: Option<String>,
    pub vote_average: f64,
    pub release_date: Option<String>,
    pub overview: Option<String>,
    pub tmdb_id: Option<i32>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchProgress {
    pub id: Uuid,
    pub user_id: String,
    pub movie_id: Option<String>,
    pub episode_id: Uuid,
    pub session_id: Option<Uuid>,
    pub position_seconds: f64,
    pub duration_seconds: i32,
    pub version: i32,
    pub last_client_event_id: Option<Uuid>,
    pub movie_title: Option<String>,
    pub poster_url: Option<String>,
    pub episode_name: Option<String>,
    pub tmdb_id: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreference {
    pub user_id: String,
    pub genres: Vec<String>,
    pub age: Option<i32>,
    pub updated_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Error)]
pub enum ActivityError {
    #[error("Yêu cầu không hợp lệ: {0}")]
    InvalidInput(String),

    #[error("Không tìm thấy dữ liệu: {0}")]
    NotFound(String),

    #[error("Chưa xác thực danh tính: {0}")]
    Unauthorized(String),

    #[error("Xung đột phiên bản (Optimistic Lock): kỳ vọng {expected}, hiện tại {actual}")]
    VersionConflict { expected: i32, actual: i32 },

    #[error("Xung đột Idempotency (clientEventId trùng nhưng payload khác biệt): {0}")]
    IdempotencyConflict(String),

    #[error("Lỗi cơ sở dữ liệu: {0}")]
    Database(String),

    #[error("Lỗi nội bộ hệ thống: {0}")]
    Internal(String),
}
