//! # User Activity Application Layer
//!
//! Hexagonal use-cases, business logic (ACT-01 Optimistic Lock + Idempotency), and repository port.

use crate::domain::{ActivityError, Favorite, UserPreference, WatchProgress};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

// ==========================================
// Contract DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveProgressResponse {
    #[serde(rename = "positionSeconds")]
    pub position_seconds: f64,
    #[serde(rename = "updatedAt")]
    pub updated_at: DateTime<Utc>,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressItemDto {
    #[serde(rename = "episodeId")]
    pub episode_id: Uuid,
    #[serde(rename = "positionSeconds")]
    pub position_seconds: f64,
    #[serde(rename = "updatedAt")]
    pub updated_at: DateTime<Utc>,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListProgressResponse {
    pub items: Vec<ProgressItemDto>,
    #[serde(rename = "nextCursor")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddFavoriteResponse {
    #[serde(rename = "movieId")]
    pub movie_id: String,
    #[serde(rename = "createdAt")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoveFavoriteResponse {
    pub removed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavePreferencesResponse {
    pub genres: Vec<String>,
    pub age: i32,
    #[serde(rename = "updatedAt")]
    pub updated_at: DateTime<Utc>,
}

// ==========================================
// Ports (Repository Trait)
// ==========================================

#[async_trait::async_trait]
pub trait ActivityRepository: Send + Sync {
    // Favorites
    async fn add_favorite(&self, favorite: Favorite) -> Result<Favorite, ActivityError>;
    async fn remove_favorite(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError>;
    async fn get_favorites(&self, user_id: &str) -> Result<Vec<Favorite>, ActivityError>;

    // Watch Progress & History
    async fn find_progress(&self, user_id: &str, episode_id: Uuid) -> Result<Option<WatchProgress>, ActivityError>;
    async fn save_progress(&self, progress: WatchProgress) -> Result<WatchProgress, ActivityError>;
    async fn update_progress(&self, progress: WatchProgress) -> Result<WatchProgress, ActivityError>;
    async fn list_progress(&self, user_id: &str, limit: i64, cursor: Option<DateTime<Utc>>) -> Result<Vec<WatchProgress>, ActivityError>;
    async fn delete_progress_by_movie(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError>;
    async fn get_all_watch_history(&self, user_id: &str) -> Result<Vec<WatchProgress>, ActivityError>;

    // Preferences
    async fn save_preferences(&self, pref: UserPreference) -> Result<UserPreference, ActivityError>;
    async fn get_preferences(&self, user_id: &str) -> Result<Option<UserPreference>, ActivityError>;
}

// ==========================================
// Application Service State & Use Cases
// ==========================================

#[derive(Clone)]
pub struct ActivityServiceState {
    pub repo: Arc<dyn ActivityRepository>,
    pub gateway_public_key: Option<[u8; 32]>,
}

impl ActivityServiceState {
    pub fn new(repo: Arc<dyn ActivityRepository>) -> Self {
        Self {
            repo,
            gateway_public_key: None,
        }
    }

    pub fn with_gateway_public_key(mut self, public_key: Option<[u8; 32]>) -> Self {
        self.gateway_public_key = public_key;
        self
    }

    /// ACT-01: SaveProgress (Optimistic locking + Idempotency Replay)
    pub async fn save_progress(
        &self,
        user_id: &str,
        session_id: Uuid,
        episode_id: Uuid,
        position_seconds: f64,
        client_event_id: Uuid,
        expected_version: i32,
    ) -> Result<SaveProgressResponse, ActivityError> {
        if position_seconds < 0.0 {
            return Err(ActivityError::InvalidInput("positionSeconds không được nhỏ hơn 0".into()));
        }
        if expected_version < 0 {
            return Err(ActivityError::InvalidInput("expectedVersion không được nhỏ hơn 0".into()));
        }

        let existing = self.repo.find_progress(user_id, episode_id).await?;

        match existing {
            Some(curr) => {
                // 1. Idempotency Check: nếu trùng clientEventId
                if curr.last_client_event_id == Some(client_event_id) {
                    // ponytail: Trùng clientEventId và cùng payload positionSeconds -> Replay kết quả trước đó mà không mutate
                    if (curr.position_seconds - position_seconds).abs() < 0.001 {
                        return Ok(SaveProgressResponse {
                            position_seconds: curr.position_seconds,
                            updated_at: curr.updated_at,
                            version: curr.version,
                        });
                    } else {
                        // Trùng clientEventId nhưng payload khác -> 409 Conflict
                        return Err(ActivityError::IdempotencyConflict(format!(
                            "clientEventId {} đã được sử dụng với payload positionSeconds khác",
                            client_event_id
                        )));
                    }
                }

                // 2. Optimistic Lock Check: expectedVersion phải khớp với version hiện tại
                if curr.version != expected_version {
                    return Err(ActivityError::VersionConflict {
                        expected: expected_version,
                        actual: curr.version,
                    });
                }

                // 3. Hợp lệ -> Tăng version và ghi nhận
                let now = Utc::now();
                let updated = WatchProgress {
                    id: curr.id,
                    user_id: user_id.to_string(),
                    movie_id: curr.movie_id,
                    episode_id,
                    session_id: Some(session_id),
                    position_seconds,
                    duration_seconds: curr.duration_seconds,
                    version: curr.version + 1,
                    last_client_event_id: Some(client_event_id),
                    movie_title: curr.movie_title,
                    poster_url: curr.poster_url,
                    episode_name: curr.episode_name,
                    tmdb_id: curr.tmdb_id,
                    created_at: curr.created_at,
                    updated_at: now,
                };

                let saved = self.repo.update_progress(updated).await?;
                Ok(SaveProgressResponse {
                    position_seconds: saved.position_seconds,
                    updated_at: saved.updated_at,
                    version: saved.version,
                })
            }
            None => {
                // Record chưa tồn tại: expectedVersion phải bằng 0
                if expected_version != 0 {
                    return Err(ActivityError::VersionConflict {
                        expected: expected_version,
                        actual: 0,
                    });
                }

                let now = Utc::now();
                let new_progress = WatchProgress {
                    id: Uuid::new_v4(),
                    user_id: user_id.to_string(),
                    movie_id: None,
                    episode_id,
                    session_id: Some(session_id),
                    position_seconds,
                    duration_seconds: 0,
                    version: 1,
                    last_client_event_id: Some(client_event_id),
                    movie_title: None,
                    poster_url: None,
                    episode_name: Some("Tập 1".to_string()),
                    tmdb_id: None,
                    created_at: now,
                    updated_at: now,
                };

                let saved = self.repo.save_progress(new_progress).await?;
                Ok(SaveProgressResponse {
                    position_seconds: saved.position_seconds,
                    updated_at: saved.updated_at,
                    version: saved.version,
                })
            }
        }
    }

    /// ACT-03: ListProgress
    pub async fn list_progress(
        &self,
        user_id: &str,
        limit: Option<u32>,
        cursor: Option<String>,
    ) -> Result<ListProgressResponse, ActivityError> {
        let page_limit = limit.unwrap_or(20).clamp(1, 50) as i64;
        let cursor_time = match cursor {
            Some(ref c) => DateTime::parse_from_rfc3339(c)
                .map(|dt| dt.with_timezone(&Utc))
                .ok(),
            None => None,
        };

        // Query limit + 1 items để phát hiện trang tiếp theo
        let mut results = self.repo.list_progress(user_id, page_limit + 1, cursor_time).await?;
        let next_cursor = if results.len() > page_limit as usize {
            let next_item = &results[page_limit as usize - 1];
            let next_c = next_item.updated_at.to_rfc3339();
            results.truncate(page_limit as usize);
            Some(next_c)
        } else {
            None
        };

        let items = results
            .into_iter()
            .map(|r| ProgressItemDto {
                episode_id: r.episode_id,
                position_seconds: r.position_seconds,
                updated_at: r.updated_at,
                version: r.version,
            })
            .collect();

        Ok(ListProgressResponse { items, next_cursor })
    }

    /// ACT-02: AddFavorite (Idempotent PUT)
    pub async fn add_favorite(
        &self,
        user_id: &str,
        movie_id: &str,
        title: Option<String>,
        poster_path: Option<String>,
        vote_average: Option<f64>,
        release_date: Option<String>,
        overview: Option<String>,
        tmdb_id: Option<i32>,
    ) -> Result<AddFavoriteResponse, ActivityError> {
        let clean_movie_id = movie_id.trim();
        if clean_movie_id.is_empty() || clean_movie_id.len() > 128 {
            return Err(ActivityError::InvalidInput("movieId không hợp lệ (1-128 ký tự)".into()));
        }

        let favorite = Favorite {
            id: Uuid::new_v4(),
            user_id: user_id.to_string(),
            movie_id: clean_movie_id.to_string(),
            title,
            poster_path,
            vote_average: vote_average.unwrap_or(0.0),
            release_date,
            overview,
            tmdb_id,
            created_at: Utc::now(),
        };

        let saved = self.repo.add_favorite(favorite).await?;
        Ok(AddFavoriteResponse {
            movie_id: saved.movie_id,
            created_at: saved.created_at,
        })
    }

    /// ACT-04: RemoveFavorite
    pub async fn remove_favorite(&self, user_id: &str, movie_id: &str) -> Result<RemoveFavoriteResponse, ActivityError> {
        let clean_movie_id = movie_id.trim();
        self.repo.remove_favorite(user_id, clean_movie_id).await?;
        // ponytail: Repeated DELETE always returns removed=true per contract
        Ok(RemoveFavoriteResponse { removed: true })
    }

    /// ID-05: SavePreferences
    pub async fn save_preferences(
        &self,
        user_id: &str,
        genres: Vec<String>,
        age: i32,
    ) -> Result<SavePreferencesResponse, ActivityError> {
        // Contract validation: minItems 3, maxItems 5, uniqueItems, strings 1..128
        if genres.len() < 3 || genres.len() > 5 {
            return Err(ActivityError::InvalidInput("genres phải chứa từ 3 đến 5 thể loại".into()));
        }

        let mut seen = HashSet::new();
        for g in &genres {
            let trimmed = g.trim();
            if trimmed.is_empty() || trimmed.len() > 128 {
                return Err(ActivityError::InvalidInput("Mỗi thể loại phải có độ dài từ 1 đến 128 ký tự".into()));
            }
            if !seen.insert(trimmed.to_lowercase()) {
                return Err(ActivityError::InvalidInput("Danh sách thể loại không được trùng lặp".into()));
            }
        }

        // Age validation: 6..=120
        if !(6..=120).contains(&age) {
            return Err(ActivityError::InvalidInput("Độ tuổi (age) phải nằm trong khoảng từ 6 đến 120".into()));
        }

        let pref = UserPreference {
            user_id: user_id.to_string(),
            genres,
            age: Some(age),
            updated_at: Utc::now(),
            created_at: Utc::now(),
        };

        let saved = self.repo.save_preferences(pref).await?;
        Ok(SavePreferencesResponse {
            genres: saved.genres,
            age: saved.age.unwrap_or(age),
            updated_at: saved.updated_at,
        })
    }

    // ==========================================
    // Legacy Service Compatibility Methods
    // ==========================================

    pub async fn get_favorites(&self, user_id: &str) -> Result<Vec<Favorite>, ActivityError> {
        self.repo.get_favorites(user_id).await
    }

    pub async fn get_all_watch_history(&self, user_id: &str) -> Result<Vec<WatchProgress>, ActivityError> {
        self.repo.get_all_watch_history(user_id).await
    }

    pub async fn delete_progress_by_movie(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError> {
        self.repo.delete_progress_by_movie(user_id, movie_id).await
    }

    pub async fn get_preferences(&self, user_id: &str) -> Result<Option<UserPreference>, ActivityError> {
        self.repo.get_preferences(user_id).await
    }
}
