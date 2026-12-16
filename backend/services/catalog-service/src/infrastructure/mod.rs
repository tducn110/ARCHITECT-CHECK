//! # Catalog Infrastructure Layer
//!
//! Sqlx PostgreSQL Repository Adapter.

use crate::application::MovieRepository;
use crate::domain::{
    CatalogError, EpisodeEntity, MovieEntity, MovieStatus, StreamSourceEntity, SubtitleEntity,
};
use async_trait::async_trait;
use sqlx::{PgPool, Row};
use uuid::Uuid;

pub struct PostgresMovieRepository {
    pool: PgPool,
}

impl PostgresMovieRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl MovieRepository for PostgresMovieRepository {
    async fn find_by_id(&self, id: Uuid) -> Result<Option<MovieEntity>, CatalogError> {
        let row = sqlx::query(
            r#"
            SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                   origin_name, overview, poster_url, backdrop_url, release_year, 
                   movie_type, status, is_vip, metadata, created_at, updated_at
            FROM movies
            WHERE movie_id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        row.map(map_movie_row).transpose()
    }

    async fn find_by_slug_or_legacy(&self, identifier: &str) -> Result<Option<MovieEntity>, CatalogError> {
        let row = sqlx::query(
            r#"
            SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                   origin_name, overview, poster_url, backdrop_url, release_year, 
                   movie_type, status, is_vip, metadata, created_at, updated_at
            FROM movies
            WHERE slug = $1 OR legacy_mongo_id = $1 OR movie_id::text = $1
            LIMIT 1
            "#,
        )
        .bind(identifier)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        row.map(map_movie_row).transpose()
    }

    async fn list_published(&self, limit: u32, offset: u32) -> Result<(Vec<MovieEntity>, i64), CatalogError> {
        let count_row = sqlx::query("SELECT COUNT(*) FROM movies WHERE status = 'published'")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let total: i64 = count_row.get(0);

        let rows = sqlx::query(
            r#"
            SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                   origin_name, overview, poster_url, backdrop_url, release_year, 
                   movie_type, status, is_vip, metadata, created_at, updated_at
            FROM movies
            WHERE status = 'published'
            ORDER BY created_at DESC
            LIMIT $1 OFFSET $2
            "#,
        )
        .bind(limit as i64)
        .bind(offset as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let mut movies = Vec::with_capacity(rows.len());
        for row in rows {
            movies.push(map_movie_row(row)?);
        }

        Ok((movies, total))
    }

    async fn list_filtered(
        &self,
        limit: u32,
        offset: u32,
        genre: Option<&str>,
        year: Option<i32>,
    ) -> Result<(Vec<MovieEntity>, i64), CatalogError> {
        match (genre, year) {
            (Some(g), Some(y)) => {
                let pattern = like_contains(g);
                let count_row = sqlx::query(
                    r#"
                    SELECT COUNT(*) FROM movies 
                    WHERE status = 'published' 
                      AND release_year = $1 
                      AND EXISTS (SELECT 1 FROM jsonb_array_elements(metadata->'genres') elem WHERE elem->>'name' ILIKE $2 OR elem->>'slug' ILIKE $2)
                    "#,
                )
                .bind(y)
                .bind(&pattern)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;
                let total: i64 = count_row.get(0);

                let rows = sqlx::query(
                    r#"
                    SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                           origin_name, overview, poster_url, backdrop_url, release_year, 
                           movie_type, status, is_vip, metadata, created_at, updated_at
                    FROM movies
                    WHERE status = 'published' 
                      AND release_year = $1 
                      AND EXISTS (SELECT 1 FROM jsonb_array_elements(metadata->'genres') elem WHERE elem->>'name' ILIKE $2 OR elem->>'slug' ILIKE $2)
                    ORDER BY created_at DESC
                    LIMIT $3 OFFSET $4
                    "#,
                )
                .bind(y)
                .bind(&pattern)
                .bind(limit as i64)
                .bind(offset as i64)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

                let mut movies = Vec::with_capacity(rows.len());
                for row in rows {
                    movies.push(map_movie_row(row)?);
                }
                Ok((movies, total))
            }
            (Some(g), None) => {
                let pattern = like_contains(g);
                let count_row = sqlx::query(
                    r#"
                    SELECT COUNT(*) FROM movies 
                    WHERE status = 'published' 
                      AND EXISTS (SELECT 1 FROM jsonb_array_elements(metadata->'genres') elem WHERE elem->>'name' ILIKE $1 OR elem->>'slug' ILIKE $1)
                    "#,
                )
                .bind(&pattern)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;
                let total: i64 = count_row.get(0);

                let rows = sqlx::query(
                    r#"
                    SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                           origin_name, overview, poster_url, backdrop_url, release_year, 
                           movie_type, status, is_vip, metadata, created_at, updated_at
                    FROM movies
                    WHERE status = 'published' 
                      AND EXISTS (SELECT 1 FROM jsonb_array_elements(metadata->'genres') elem WHERE elem->>'name' ILIKE $1 OR elem->>'slug' ILIKE $1)
                    ORDER BY created_at DESC
                    LIMIT $2 OFFSET $3
                    "#,
                )
                .bind(&pattern)
                .bind(limit as i64)
                .bind(offset as i64)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

                let mut movies = Vec::with_capacity(rows.len());
                for row in rows {
                    movies.push(map_movie_row(row)?);
                }
                Ok((movies, total))
            }
            (None, Some(y)) => {
                let count_row = sqlx::query("SELECT COUNT(*) FROM movies WHERE status = 'published' AND release_year = $1")
                    .bind(y)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;
                let total: i64 = count_row.get(0);

                let rows = sqlx::query(
                    r#"
                    SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                           origin_name, overview, poster_url, backdrop_url, release_year, 
                           movie_type, status, is_vip, metadata, created_at, updated_at
                    FROM movies
                    WHERE status = 'published' AND release_year = $1
                    ORDER BY created_at DESC
                    LIMIT $2 OFFSET $3
                    "#,
                )
                .bind(y)
                .bind(limit as i64)
                .bind(offset as i64)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

                let mut movies = Vec::with_capacity(rows.len());
                for row in rows {
                    movies.push(map_movie_row(row)?);
                }
                Ok((movies, total))
            }
            (None, None) => self.list_published(limit, offset).await,
        }
    }

    async fn search(&self, query: &str, limit: u32, offset: u32) -> Result<(Vec<MovieEntity>, i64), CatalogError> {
        let pattern = like_contains(query);
        let count_row = sqlx::query(
            "SELECT COUNT(*) FROM movies WHERE status = 'published' AND (title ILIKE $1 OR origin_name ILIKE $1 OR slug ILIKE $1)",
        )
        .bind(&pattern)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let total: i64 = count_row.get(0);

        let rows = sqlx::query(
            r#"
            SELECT movie_id, legacy_mongo_id, tmdb_id, imdb_id, slug, title, 
                   origin_name, overview, poster_url, backdrop_url, release_year, 
                   movie_type, status, is_vip, metadata, created_at, updated_at
            FROM movies
            WHERE status = 'published' AND (title ILIKE $1 OR origin_name ILIKE $1 OR slug ILIKE $1)
            ORDER BY created_at DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(&pattern)
        .bind(limit as i64)
        .bind(offset as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let mut movies = Vec::with_capacity(rows.len());
        for row in rows {
            movies.push(map_movie_row(row)?);
        }

        Ok((movies, total))
    }

    async fn find_episodes_by_movie_id(&self, movie_id: Uuid) -> Result<Vec<EpisodeEntity>, CatalogError> {
        let rows = sqlx::query(
            r#"
            SELECT episode_id, movie_id, episode_number, slug, title, duration_seconds, is_vip, created_at
            FROM episodes
            WHERE movie_id = $1
            ORDER BY episode_number ASC
            "#,
        )
        .bind(movie_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let mut episodes = Vec::with_capacity(rows.len());
        for row in rows {
            episodes.push(EpisodeEntity {
                id: row.get("episode_id"),
                movie_id: row.get("movie_id"),
                episode_number: row.get("episode_number"),
                slug: row.get("slug"),
                title: row.get("title"),
                duration_seconds: row.get("duration_seconds"),
                is_vip: row.get("is_vip"),
                created_at: row.get("created_at"),
            });
        }

        Ok(episodes)
    }

    async fn find_episode_by_id(&self, episode_id: Uuid) -> Result<Option<EpisodeEntity>, CatalogError> {
        let row = sqlx::query(
            r#"
            SELECT episode_id, movie_id, episode_number, slug, title, duration_seconds, is_vip, created_at
            FROM episodes
            WHERE episode_id = $1
            "#,
        )
        .bind(episode_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        Ok(row.map(|r| EpisodeEntity {
            id: r.get("episode_id"),
            movie_id: r.get("movie_id"),
            episode_number: r.get("episode_number"),
            slug: r.get("slug"),
            title: r.get("title"),
            duration_seconds: r.get("duration_seconds"),
            is_vip: r.get("is_vip"),
            created_at: r.get("created_at"),
        }))
    }

    async fn find_sources_by_episode_id(&self, episode_id: Uuid) -> Result<Vec<StreamSourceEntity>, CatalogError> {
        let rows = sqlx::query(
            r#"
            SELECT source_id, episode_id, provider, server_name, stream_type, stream_url, quality, is_active, last_checked_at
            FROM episode_stream_sources
            WHERE episode_id = $1 AND is_active = TRUE
            ORDER BY server_name ASC
            "#,
        )
        .bind(episode_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let mut sources = Vec::with_capacity(rows.len());
        for row in rows {
            sources.push(StreamSourceEntity {
                id: row.get("source_id"),
                episode_id: row.get("episode_id"),
                provider: row.get("provider"),
                server_name: row.get("server_name"),
                stream_type: row.get("stream_type"),
                stream_url: row.get("stream_url"),
                quality: row.get("quality"),
                is_active: row.get("is_active"),
                last_checked_at: row.get("last_checked_at"),
            });
        }

        Ok(sources)
    }

    async fn find_subtitles_by_episode_id(&self, episode_id: Uuid) -> Result<Vec<SubtitleEntity>, CatalogError> {
        let rows = sqlx::query(
            r#"
            SELECT subtitle_id, episode_id, language_code, label, format, content, is_default, created_at
            FROM episode_subtitles
            WHERE episode_id = $1
            ORDER BY is_default DESC, language_code ASC, label ASC
            "#,
        )
        .bind(episode_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| CatalogError::DatabaseError(e.to_string()))?;

        let mut subtitles = Vec::with_capacity(rows.len());
        for row in rows {
            subtitles.push(SubtitleEntity {
                id: row.get("subtitle_id"),
                episode_id: row.get("episode_id"),
                language_code: row.get("language_code"),
                label: row.get("label"),
                format: row.get("format"),
                content: row.get("content"),
                is_default: row.get("is_default"),
                created_at: row.get("created_at"),
            });
        }

        Ok(subtitles)
    }
}

fn map_movie_row(row: sqlx::postgres::PgRow) -> Result<MovieEntity, CatalogError> {
    let status_str: String = row.get("status");
    let status = MovieStatus::from_str(&status_str)?;

    Ok(MovieEntity {
        id: row.get("movie_id"),
        legacy_mongo_id: row.get("legacy_mongo_id"),
        tmdb_id: row.get("tmdb_id"),
        imdb_id: row.get("imdb_id"),
        slug: row.get("slug"),
        title: row.get("title"),
        origin_name: row.get("origin_name"),
        overview: row.get("overview"),
        poster_url: row.get("poster_url"),
        backdrop_url: row.get("backdrop_url"),
        release_year: row.get("release_year"),
        movie_type: row.get("movie_type"),
        status,
        is_vip: row.get("is_vip"),
        metadata: row.try_get("metadata").ok(),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

/// Mẫu ILIKE "chứa chuỗi" với `%`, `_`, `\\` được escape để input của user luôn là literal (cùng ý PR #4)
fn like_contains(input: &str) -> String {
    format!("%{}%", input.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

#[cfg(test)]
mod like_tests {
    #[test]
    fn escapes_wildcards() {
        assert_eq!(super::like_contains(" 50%_off\\ "), "%50\\%\\_off\\\\%");
    }
}
