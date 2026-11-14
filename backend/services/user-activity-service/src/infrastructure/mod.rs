//! # User Activity Infrastructure Layer
//!
//! PostgreSQL SQLx Repository and In-Memory Test Repository implementing `ActivityRepository`.

use crate::application::ActivityRepository;
use crate::domain::{ActivityError, Favorite, UserPreference, WatchProgress};
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::sync::RwLock;
use uuid::Uuid;

// ==========================================
// PostgreSQL Implementation
// ==========================================

pub struct PostgresActivityRepository {
    pool: PgPool,
}

impl PostgresActivityRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait::async_trait]
impl ActivityRepository for PostgresActivityRepository {
    async fn add_favorite(&self, favorite: Favorite) -> Result<Favorite, ActivityError> {
        let row = sqlx::query(
            r#"
            INSERT INTO user_favorites (id, user_id, movie_id, title, poster_path, vote_average, release_date, overview, tmdb_id, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            ON CONFLICT (user_id, movie_id) DO UPDATE SET
                title = COALESCE(EXCLUDED.title, user_favorites.title),
                poster_path = COALESCE(EXCLUDED.poster_path, user_favorites.poster_path),
                vote_average = CASE WHEN EXCLUDED.vote_average > 0.0 THEN EXCLUDED.vote_average ELSE user_favorites.vote_average END,
                release_date = COALESCE(EXCLUDED.release_date, user_favorites.release_date),
                overview = COALESCE(EXCLUDED.overview, user_favorites.overview),
                tmdb_id = COALESCE(EXCLUDED.tmdb_id, user_favorites.tmdb_id)
            RETURNING id, user_id, movie_id, title, poster_path, vote_average, release_date, overview, tmdb_id, created_at
            "#,
        )
        .bind(favorite.id)
        .bind(&favorite.user_id)
        .bind(&favorite.movie_id)
        .bind(&favorite.title)
        .bind(&favorite.poster_path)
        .bind(favorite.vote_average)
        .bind(&favorite.release_date)
        .bind(&favorite.overview)
        .bind(favorite.tmdb_id)
        .bind(favorite.created_at)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(Favorite {
            id: row.get("id"),
            user_id: row.get("user_id"),
            movie_id: row.get("movie_id"),
            title: row.get("title"),
            poster_path: row.get("poster_path"),
            vote_average: row.try_get("vote_average").unwrap_or(0.0),
            release_date: row.get("release_date"),
            overview: row.get("overview"),
            tmdb_id: row.get("tmdb_id"),
            created_at: row.get("created_at"),
        })
    }

    async fn remove_favorite(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError> {
        let res = sqlx::query("DELETE FROM user_favorites WHERE user_id = $1 AND movie_id = $2")
            .bind(user_id)
            .bind(movie_id)
            .execute(&self.pool)
            .await
            .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(res.rows_affected() > 0)
    }

    async fn get_favorites(&self, user_id: &str) -> Result<Vec<Favorite>, ActivityError> {
        let rows = sqlx::query(
            r#"
            SELECT id, user_id, movie_id, title, poster_path, vote_average, release_date, overview, tmdb_id, created_at
            FROM user_favorites
            WHERE user_id = $1
            ORDER BY created_at DESC
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|r| Favorite {
                id: r.get("id"),
                user_id: r.get("user_id"),
                movie_id: r.get("movie_id"),
                title: r.get("title"),
                poster_path: r.get("poster_path"),
                vote_average: r.try_get("vote_average").unwrap_or(0.0),
                release_date: r.get("release_date"),
                overview: r.get("overview"),
                tmdb_id: r.get("tmdb_id"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn find_progress(&self, user_id: &str, episode_id: Uuid) -> Result<Option<WatchProgress>, ActivityError> {
        let row = sqlx::query(
            r#"
            SELECT id, user_id, movie_id, episode_id, session_id, position_seconds, duration_seconds,
                   version, last_client_event_id, movie_title, poster_url, episode_name, tmdb_id, created_at, updated_at
            FROM watch_history
            WHERE user_id = $1 AND episode_id = $2
            "#,
        )
        .bind(user_id)
        .bind(episode_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(row.map(|r| WatchProgress {
            id: r.get("id"),
            user_id: r.get("user_id"),
            movie_id: r.get("movie_id"),
            episode_id: r.get("episode_id"),
            session_id: r.get("session_id"),
            position_seconds: r.try_get("position_seconds").unwrap_or(0.0),
            duration_seconds: r.try_get("duration_seconds").unwrap_or(0),
            version: r.try_get("version").unwrap_or(1),
            last_client_event_id: r.get("last_client_event_id"),
            movie_title: r.get("movie_title"),
            poster_url: r.get("poster_url"),
            episode_name: r.get("episode_name"),
            tmdb_id: r.get("tmdb_id"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        }))
    }

    async fn save_progress(&self, progress: WatchProgress) -> Result<WatchProgress, ActivityError> {
        let row = sqlx::query(
            r#"
            INSERT INTO watch_history (id, user_id, movie_id, episode_id, session_id, position_seconds, duration_seconds, version, last_client_event_id, movie_title, poster_url, episode_name, tmdb_id, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            RETURNING id, user_id, movie_id, episode_id, session_id, position_seconds, duration_seconds, version, last_client_event_id, movie_title, poster_url, episode_name, tmdb_id, created_at, updated_at
            "#,
        )
        .bind(progress.id)
        .bind(&progress.user_id)
        .bind(&progress.movie_id)
        .bind(progress.episode_id)
        .bind(progress.session_id)
        .bind(progress.position_seconds)
        .bind(progress.duration_seconds)
        .bind(progress.version)
        .bind(progress.last_client_event_id)
        .bind(&progress.movie_title)
        .bind(&progress.poster_url)
        .bind(&progress.episode_name)
        .bind(progress.tmdb_id)
        .bind(progress.created_at)
        .bind(progress.updated_at)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(WatchProgress {
            id: row.get("id"),
            user_id: row.get("user_id"),
            movie_id: row.get("movie_id"),
            episode_id: row.get("episode_id"),
            session_id: row.get("session_id"),
            position_seconds: row.try_get("position_seconds").unwrap_or(0.0),
            duration_seconds: row.try_get("duration_seconds").unwrap_or(0),
            version: row.try_get("version").unwrap_or(1),
            last_client_event_id: row.get("last_client_event_id"),
            movie_title: row.get("movie_title"),
            poster_url: row.get("poster_url"),
            episode_name: row.get("episode_name"),
            tmdb_id: row.get("tmdb_id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }

    async fn update_progress(&self, progress: WatchProgress) -> Result<WatchProgress, ActivityError> {
        let row = sqlx::query(
            r#"
            UPDATE watch_history
            SET position_seconds = $3,
                duration_seconds = $4,
                version = $5,
                last_client_event_id = $6,
                session_id = $7,
                movie_id = COALESCE($8, movie_id),
                movie_title = COALESCE($9, movie_title),
                poster_url = COALESCE($10, poster_url),
                episode_name = COALESCE($11, episode_name),
                tmdb_id = COALESCE($12, tmdb_id),
                updated_at = $13
            WHERE user_id = $1 AND episode_id = $2
            RETURNING id, user_id, movie_id, episode_id, session_id, position_seconds, duration_seconds, version, last_client_event_id, movie_title, poster_url, episode_name, tmdb_id, created_at, updated_at
            "#,
        )
        .bind(&progress.user_id)
        .bind(progress.episode_id)
        .bind(progress.position_seconds)
        .bind(progress.duration_seconds)
        .bind(progress.version)
        .bind(progress.last_client_event_id)
        .bind(progress.session_id)
        .bind(&progress.movie_id)
        .bind(&progress.movie_title)
        .bind(&progress.poster_url)
        .bind(&progress.episode_name)
        .bind(progress.tmdb_id)
        .bind(progress.updated_at)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(WatchProgress {
            id: row.get("id"),
            user_id: row.get("user_id"),
            movie_id: row.get("movie_id"),
            episode_id: row.get("episode_id"),
            session_id: row.get("session_id"),
            position_seconds: row.try_get("position_seconds").unwrap_or(0.0),
            duration_seconds: row.try_get("duration_seconds").unwrap_or(0),
            version: row.try_get("version").unwrap_or(1),
            last_client_event_id: row.get("last_client_event_id"),
            movie_title: row.get("movie_title"),
            poster_url: row.get("poster_url"),
            episode_name: row.get("episode_name"),
            tmdb_id: row.get("tmdb_id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }

    async fn list_progress(
        &self,
        user_id: &str,
        limit: i64,
        cursor: Option<DateTime<Utc>>,
    ) -> Result<Vec<WatchProgress>, ActivityError> {
        let rows = sqlx::query(
            r#"
            SELECT id, user_id, movie_id, episode_id, session_id, position_seconds, duration_seconds,
                   version, last_client_event_id, movie_title, poster_url, episode_name, tmdb_id, created_at, updated_at
            FROM watch_history
            WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at < $2)
            ORDER BY updated_at DESC
            LIMIT $3
            "#,
        )
        .bind(user_id)
        .bind(cursor)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|r| WatchProgress {
                id: r.get("id"),
                user_id: r.get("user_id"),
                movie_id: r.get("movie_id"),
                episode_id: r.get("episode_id"),
                session_id: r.get("session_id"),
                position_seconds: r.try_get("position_seconds").unwrap_or(0.0),
                duration_seconds: r.try_get("duration_seconds").unwrap_or(0),
                version: r.try_get("version").unwrap_or(1),
                last_client_event_id: r.get("last_client_event_id"),
                movie_title: r.get("movie_title"),
                poster_url: r.get("poster_url"),
                episode_name: r.get("episode_name"),
                tmdb_id: r.get("tmdb_id"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    async fn delete_progress_by_movie(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError> {
        let res = sqlx::query(
            r#"
            DELETE FROM watch_history
            WHERE user_id = $1 AND (movie_id = $2 OR episode_id::text = $2)
            "#,
        )
        .bind(user_id)
        .bind(movie_id)
        .execute(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(res.rows_affected() > 0)
    }

    async fn get_all_watch_history(&self, user_id: &str) -> Result<Vec<WatchProgress>, ActivityError> {
        let rows = sqlx::query(
            r#"
            SELECT id, user_id, movie_id, episode_id, session_id, position_seconds, duration_seconds,
                   version, last_client_event_id, movie_title, poster_url, episode_name, tmdb_id, created_at, updated_at
            FROM watch_history
            WHERE user_id = $1
            ORDER BY updated_at DESC
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|r| WatchProgress {
                id: r.get("id"),
                user_id: r.get("user_id"),
                movie_id: r.get("movie_id"),
                episode_id: r.get("episode_id"),
                session_id: r.get("session_id"),
                position_seconds: r.try_get("position_seconds").unwrap_or(0.0),
                duration_seconds: r.try_get("duration_seconds").unwrap_or(0),
                version: r.try_get("version").unwrap_or(1),
                last_client_event_id: r.get("last_client_event_id"),
                movie_title: r.get("movie_title"),
                poster_url: r.get("poster_url"),
                episode_name: r.get("episode_name"),
                tmdb_id: r.get("tmdb_id"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    async fn save_preferences(&self, pref: UserPreference) -> Result<UserPreference, ActivityError> {
        let row = sqlx::query(
            r#"
            INSERT INTO user_preferences (user_id, genres, age, updated_at, created_at)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (user_id) DO UPDATE SET
                genres = EXCLUDED.genres,
                age = EXCLUDED.age,
                updated_at = EXCLUDED.updated_at
            RETURNING user_id, genres, age, updated_at, created_at
            "#,
        )
        .bind(&pref.user_id)
        .bind(&pref.genres)
        .bind(pref.age)
        .bind(pref.updated_at)
        .bind(pref.created_at)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(UserPreference {
            user_id: row.get("user_id"),
            genres: row.get("genres"),
            age: row.get("age"),
            updated_at: row.get("updated_at"),
            created_at: row.get("created_at"),
        })
    }

    async fn get_preferences(&self, user_id: &str) -> Result<Option<UserPreference>, ActivityError> {
        let row = sqlx::query(
            r#"
            SELECT user_id, genres, age, updated_at, created_at
            FROM user_preferences
            WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ActivityError::Database(e.to_string()))?;

        Ok(row.map(|r| UserPreference {
            user_id: r.get("user_id"),
            genres: r.get("genres"),
            age: r.get("age"),
            updated_at: r.get("updated_at"),
            created_at: r.get("created_at"),
        }))
    }
}

// ==========================================
// In-Memory Implementation (For Testing / Fast Isolation)
// ==========================================

#[derive(Default)]
pub struct InMemoryActivityRepository {
    favorites: RwLock<HashMap<(String, String), Favorite>>,
    progress: RwLock<HashMap<(String, Uuid), WatchProgress>>,
    preferences: RwLock<HashMap<String, UserPreference>>,
}

impl InMemoryActivityRepository {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait::async_trait]
impl ActivityRepository for InMemoryActivityRepository {
    async fn add_favorite(&self, favorite: Favorite) -> Result<Favorite, ActivityError> {
        let mut map = self.favorites.write().unwrap();
        let key = (favorite.user_id.clone(), favorite.movie_id.clone());
        map.insert(key, favorite.clone());
        Ok(favorite)
    }

    async fn remove_favorite(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError> {
        let mut map = self.favorites.write().unwrap();
        let key = (user_id.to_string(), movie_id.to_string());
        Ok(map.remove(&key).is_some())
    }

    async fn get_favorites(&self, user_id: &str) -> Result<Vec<Favorite>, ActivityError> {
        let map = self.favorites.read().unwrap();
        let mut list: Vec<Favorite> = map
            .values()
            .filter(|f| f.user_id == user_id)
            .cloned()
            .collect();
        list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(list)
    }

    async fn find_progress(&self, user_id: &str, episode_id: Uuid) -> Result<Option<WatchProgress>, ActivityError> {
        let map = self.progress.read().unwrap();
        let key = (user_id.to_string(), episode_id);
        Ok(map.get(&key).cloned())
    }

    async fn save_progress(&self, progress: WatchProgress) -> Result<WatchProgress, ActivityError> {
        let mut map = self.progress.write().unwrap();
        let key = (progress.user_id.clone(), progress.episode_id);
        map.insert(key, progress.clone());
        Ok(progress)
    }

    async fn update_progress(&self, progress: WatchProgress) -> Result<WatchProgress, ActivityError> {
        let mut map = self.progress.write().unwrap();
        let key = (progress.user_id.clone(), progress.episode_id);
        map.insert(key, progress.clone());
        Ok(progress)
    }

    async fn list_progress(
        &self,
        user_id: &str,
        limit: i64,
        cursor: Option<DateTime<Utc>>,
    ) -> Result<Vec<WatchProgress>, ActivityError> {
        let map = self.progress.read().unwrap();
        let mut list: Vec<WatchProgress> = map
            .values()
            .filter(|p| {
                if p.user_id != user_id {
                    return false;
                }
                if let Some(c) = cursor {
                    p.updated_at < c
                } else {
                    true
                }
            })
            .cloned()
            .collect();

        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        list.truncate(limit as usize);
        Ok(list)
    }

    async fn delete_progress_by_movie(&self, user_id: &str, movie_id: &str) -> Result<bool, ActivityError> {
        let mut map = self.progress.write().unwrap();
        let keys_to_remove: Vec<(String, Uuid)> = map
            .iter()
            .filter(|((u, _), p)| u == user_id && (p.movie_id.as_deref() == Some(movie_id) || p.episode_id.to_string() == movie_id))
            .map(|(k, _)| k.clone())
            .collect();

        let count = keys_to_remove.len();
        for k in keys_to_remove {
            map.remove(&k);
        }
        Ok(count > 0)
    }

    async fn get_all_watch_history(&self, user_id: &str) -> Result<Vec<WatchProgress>, ActivityError> {
        let map = self.progress.read().unwrap();
        let mut list: Vec<WatchProgress> = map
            .values()
            .filter(|p| p.user_id == user_id)
            .cloned()
            .collect();
        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(list)
    }

    async fn save_preferences(&self, pref: UserPreference) -> Result<UserPreference, ActivityError> {
        let mut map = self.preferences.write().unwrap();
        map.insert(pref.user_id.clone(), pref.clone());
        Ok(pref)
    }

    async fn get_preferences(&self, user_id: &str) -> Result<Option<UserPreference>, ActivityError> {
        let map = self.preferences.read().unwrap();
        Ok(map.get(user_id).cloned())
    }
}
