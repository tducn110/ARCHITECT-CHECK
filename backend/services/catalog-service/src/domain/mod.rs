//! # Catalog Domain Layer
//!
//! Pure business invariants and entities. Zero external framework dependencies.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("Phim không tồn tại: {0}")]
    MovieNotFound(String),
    #[error("Tập phim không tồn tại: {0}")]
    EpisodeNotFound(Uuid),
    #[error("Tập phim không tồn tại: {0}")]
    EpisodeNotFoundSlug(String),
    #[error("Trạng thái phim không hợp lệ: {0}")]
    InvalidStatus(String),
    #[error("Lỗi cơ sở dữ liệu: {0}")]
    DatabaseError(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovieStatus {
    Published,
    Draft,
    Archived,
}

#[allow(dead_code)]
impl MovieStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Published => "published",
            Self::Draft => "draft",
            Self::Archived => "archived",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, CatalogError> {
        match s.to_lowercase().as_str() {
            "published" => Ok(Self::Published),
            "draft" => Ok(Self::Draft),
            "archived" => Ok(Self::Archived),
            _ => Err(CatalogError::InvalidStatus(s.to_string())),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieEntity {
    pub id: Uuid,
    pub legacy_mongo_id: Option<String>,
    pub tmdb_id: Option<i64>,
    pub imdb_id: Option<String>,
    pub slug: String,
    pub title: String,
    pub origin_name: Option<String>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub release_year: Option<i32>,
    pub movie_type: String,
    pub status: MovieStatus,
    pub is_vip: bool,
    pub metadata: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeEntity {
    pub id: Uuid,
    pub movie_id: Uuid,
    pub episode_number: i32,
    pub slug: String,
    pub title: String,
    pub duration_seconds: Option<i32>,
    pub is_vip: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSourceEntity {
    pub id: Uuid,
    pub episode_id: Uuid,
    pub provider: String,
    pub server_name: String,
    pub stream_type: String,
    pub stream_url: String,
    pub quality: String,
    pub is_active: bool,
    pub last_checked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleEntity {
    pub id: Uuid,
    pub episode_id: Uuid,
    pub language_code: String,
    pub label: String,
    pub format: String,
    pub content: String,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
}
