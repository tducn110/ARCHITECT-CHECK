//! # Catalog Application Layer
//!
//! Driven Ports (Traits) and Use Cases. Implements Dependency Inversion Principle.

use crate::domain::{
    CatalogError, EpisodeEntity, MovieEntity, MovieStatus, StreamSourceEntity, SubtitleEntity,
};
use async_trait::async_trait;
use cineverse_contracts_api::subtitle::{SubtitleListResponse, SubtitleTrack};
use cineverse_contracts_api::{
    EpisodeSummaryDto, InternalEpisodeSourceDto, MovieDetailDto, MovieSummaryDto, StreamSourceDto,
};
use cineverse_core::PaginatedResponse;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

#[async_trait]
pub trait MovieRepository: Send + Sync {
    async fn find_by_id(&self, id: Uuid) -> Result<Option<MovieEntity>, CatalogError>;
    async fn find_by_slug_or_legacy(&self, identifier: &str) -> Result<Option<MovieEntity>, CatalogError>;
    async fn list_published(&self, limit: u32, offset: u32) -> Result<(Vec<MovieEntity>, i64), CatalogError>;
    async fn list_filtered(
        &self,
        limit: u32,
        offset: u32,
        genre: Option<&str>,
        year: Option<i32>,
    ) -> Result<(Vec<MovieEntity>, i64), CatalogError>;
    async fn search(&self, query: &str, limit: u32, offset: u32) -> Result<(Vec<MovieEntity>, i64), CatalogError>;
    async fn find_episodes_by_movie_id(&self, movie_id: Uuid) -> Result<Vec<EpisodeEntity>, CatalogError>;
    async fn find_episode_by_id(&self, episode_id: Uuid) -> Result<Option<EpisodeEntity>, CatalogError>;
    async fn find_sources_by_episode_id(&self, episode_id: Uuid) -> Result<Vec<StreamSourceEntity>, CatalogError>;
    async fn find_subtitles_by_episode_id(&self, episode_id: Uuid) -> Result<Vec<SubtitleEntity>, CatalogError>;
}

#[derive(Clone)]
pub struct CatalogServiceState {
    pub repo: Arc<dyn MovieRepository>,
    pub gateway_public_key: Option<[u8; 32]>,
}

impl CatalogServiceState {
    pub fn new(repo: Arc<dyn MovieRepository>) -> Self {
        Self {
            repo,
            gateway_public_key: None,
        }
    }

    pub fn with_gateway_public_key(mut self, key: Option<[u8; 32]>) -> Self {
        self.gateway_public_key = key;
        self
    }

    // ==========================================
    // 1. Standard OpenAPI 3.1.1 Use Cases
    // ==========================================

    pub async fn list_movies(
        &self,
        page: u32,
        limit: u32,
    ) -> Result<PaginatedResponse<MovieSummaryDto>, CatalogError> {
        let offset = (page.max(1) - 1) * limit;
        let (movies, total) = self.repo.list_published(limit, offset).await?;

        let items = movies
            .into_iter()
            .map(|m| MovieSummaryDto {
                id: m.id,
                title: m.title,
                slug: m.slug,
                origin_name: m.origin_name,
                poster_url: m.poster_url,
                backdrop_url: m.backdrop_url,
                release_year: m.release_year,
                movie_type: m.movie_type,
                is_vip: m.is_vip,
                created_at: m.created_at,
            })
            .collect();

        Ok(PaginatedResponse::new(items, total, page, limit))
    }

    pub async fn get_movie_detail(&self, identifier: &str, is_admin: bool) -> Result<MovieDetailDto, CatalogError> {
        let movie = if let Ok(uuid) = Uuid::parse_str(identifier) {
            self.repo.find_by_id(uuid).await?
        } else {
            self.repo.find_by_slug_or_legacy(identifier).await?
        };

        let movie = movie.ok_or_else(|| CatalogError::MovieNotFound(identifier.to_string()))?;

        // SEC-07: Phim chưa công bố (draft/archived) chỉ được xem bởi Admin
        if movie.status != MovieStatus::Published && !is_admin {
            return Err(CatalogError::MovieNotFound(identifier.to_string()));
        }

        let episodes = self.repo.find_episodes_by_movie_id(movie.id).await?;

        let episode_dtos = episodes
            .into_iter()
            .map(|e| EpisodeSummaryDto {
                id: e.id,
                episode_number: e.episode_number,
                slug: e.slug,
                title: e.title,
                is_vip: e.is_vip,
                duration_seconds: e.duration_seconds,
            })
            .collect();

        Ok(MovieDetailDto {
            id: movie.id,
            title: movie.title,
            slug: movie.slug,
            origin_name: movie.origin_name,
            overview: movie.overview,
            poster_url: movie.poster_url,
            backdrop_url: movie.backdrop_url,
            release_year: movie.release_year,
            movie_type: movie.movie_type,
            is_vip: movie.is_vip,
            episodes: episode_dtos,
            created_at: movie.created_at,
            updated_at: movie.updated_at,
        })
    }

    pub async fn get_internal_episode_source(
        &self,
        episode_id: Uuid,
    ) -> Result<InternalEpisodeSourceDto, CatalogError> {
        let episode = self
            .repo
            .find_episode_by_id(episode_id)
            .await?
            .ok_or_else(|| CatalogError::EpisodeNotFound(episode_id))?;

        let sources = self.repo.find_sources_by_episode_id(episode_id).await?;

        let source_dtos = sources
            .into_iter()
            .map(|s| StreamSourceDto {
                source_id: s.id,
                provider: s.provider,
                server_name: s.server_name,
                stream_type: s.stream_type,
                stream_url: s.stream_url,
                quality: s.quality,
            })
            .collect();

        Ok(InternalEpisodeSourceDto {
            episode_id: episode.id,
            movie_id: episode.movie_id,
            is_vip: episode.is_vip,
            sources: source_dtos,
        })
    }

    // ==========================================
    // 2. Legacy Compatibility Use Cases
    // ==========================================

    pub async fn list_movies_legacy(
        &self,
        page: u32,
        limit: u32,
        genre: Option<String>,
        year: Option<i32>,
    ) -> Result<serde_json::Value, CatalogError> {
        let p = page.max(1);
        let l = limit.clamp(1, 100);
        let offset = (p - 1) * l;

        let (movies, total) = self
            .repo
            .list_filtered(l, offset, genre.as_deref(), year)
            .await?;

        let total_pages = ((total as f64) / (l as f64)).ceil() as u32;

        let formatted_movies: Vec<serde_json::Value> = movies
            .into_iter()
            .map(|m| format_legacy_movie(m, None))
            .collect();

        Ok(json!({
            "success": true,
            "total": total,
            "page": p,
            "totalPages": total_pages.max(1),
            "movies": formatted_movies
        }))
    }

    pub async fn search_movies_legacy(
        &self,
        query: &str,
        page: u32,
        limit: u32,
    ) -> Result<serde_json::Value, CatalogError> {
        if query.trim().is_empty() {
            return Ok(json!({ "success": true, "total": 0, "movies": [] }));
        }

        let p = page.max(1);
        let l = limit.clamp(1, 100);
        let offset = (p - 1) * l;

        let (movies, total) = self.repo.search(query, l, offset).await?;

        let formatted_movies: Vec<serde_json::Value> = movies
            .into_iter()
            .map(|m| format_legacy_movie(m, None))
            .collect();

        Ok(json!({
            "success": true,
            "total": total,
            "page": p,
            "totalPages": ((total as f64) / (l as f64)).ceil().max(1.0) as u32,
            "movies": formatted_movies
        }))
    }

    pub async fn get_movie_detail_legacy(&self, identifier: &str, is_admin: bool) -> Result<serde_json::Value, CatalogError> {
        let movie = if let Ok(uuid) = Uuid::parse_str(identifier) {
            self.repo.find_by_id(uuid).await?
        } else {
            self.repo.find_by_slug_or_legacy(identifier).await?
        };

        let movie = movie.ok_or_else(|| CatalogError::MovieNotFound(identifier.to_string()))?;

        // SEC-07: Phim chưa công bố (draft/archived) chỉ được xem bởi Admin
        if movie.status != MovieStatus::Published && !is_admin {
            return Err(CatalogError::MovieNotFound(identifier.to_string()));
        }

        let episodes = self.repo.find_episodes_by_movie_id(movie.id).await?;

        // Synthesize public danh_sach_server (without direct stream URLs)
        let danh_sach_server = synthesize_servers(&episodes, &[], false);

        let formatted = format_legacy_movie(movie, Some(danh_sach_server));
        Ok(json!({
            "success": true,
            "movie": formatted
        }))
    }

    pub async fn get_internal_movie_source_legacy(&self, identifier: &str) -> Result<serde_json::Value, CatalogError> {
        let movie = if let Ok(uuid) = Uuid::parse_str(identifier) {
            self.repo.find_by_id(uuid).await?
        } else {
            self.repo.find_by_slug_or_legacy(identifier).await?
        };

        let movie = movie.ok_or_else(|| CatalogError::MovieNotFound(identifier.to_string()))?;
        let episodes = self.repo.find_episodes_by_movie_id(movie.id).await?;

        let mut all_sources = Vec::new();
        for ep in &episodes {
            let sources = self.repo.find_sources_by_episode_id(ep.id).await?;
            all_sources.extend(sources);
        }

        let danh_sach_server = synthesize_servers(&episodes, &all_sources, true);

        Ok(json!({
            "success": true,
            "id": movie.id.to_string(),
            "title": movie.title,
            "isVip": movie.is_vip,
            "isPublished": movie.status == crate::domain::MovieStatus::Published,
            "danh_sach_server": danh_sach_server
        }))
    }

    pub async fn list_episode_subtitles_legacy(
        &self,
        identifier: &str,
        episode_slug: &str,
        is_admin: bool,
    ) -> Result<SubtitleListResponse, CatalogError> {
        let movie = if let Ok(uuid) = Uuid::parse_str(identifier) {
            self.repo.find_by_id(uuid).await?
        } else {
            self.repo.find_by_slug_or_legacy(identifier).await?
        };

        let movie = movie.ok_or_else(|| CatalogError::MovieNotFound(identifier.to_string()))?;

        // SEC-07: phụ đề đi theo trạng thái công bố của phim
        if movie.status != MovieStatus::Published && !is_admin {
            return Err(CatalogError::MovieNotFound(identifier.to_string()));
        }

        let episodes = self.repo.find_episodes_by_movie_id(movie.id).await?;
        let episode = episodes
            .iter()
            .find(|e| e.slug == episode_slug)
            .ok_or_else(|| CatalogError::EpisodeNotFoundSlug(episode_slug.to_string()))?;

        let subtitles = self.repo.find_subtitles_by_episode_id(episode.id).await?;

        Ok(SubtitleListResponse {
            success: true,
            subtitles: subtitles
                .into_iter()
                .map(|s| SubtitleTrack {
                    subtitle_id: s.id,
                    episode_id: s.episode_id,
                    language_code: s.language_code,
                    label: s.label,
                    format: s.format,
                    content: s.content,
                    is_default: s.is_default,
                })
                .collect(),
        })
    }
}

fn format_legacy_movie(movie: MovieEntity, danh_sach_server: Option<serde_json::Value>) -> serde_json::Value {
    let id_str = movie.id.to_string();
    let mongo_id = movie.legacy_mongo_id.clone().unwrap_or_else(|| id_str.clone());

    // Trường hiển thị v1 lưu trong metadata (scripts/catalog-import-sql.cjs); thiếu thì dùng giá trị mặc định cũ
    let meta = |key: &str, default: serde_json::Value| {
        movie
            .metadata
            .as_ref()
            .and_then(|m| m.get(key))
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(default)
    };
    let genres = meta("genres", json!([]));
    let countries = meta("countries", json!([]));
    let actor = meta("actor", json!([]));
    let director = meta("director", json!([]));
    let trailer_url = meta("trailer_url", json!(""));
    let time = meta("time", json!(""));
    let episode_current = meta("episode_current", json!("Full"));
    let episode_total = meta("episode_total", json!("1"));
    let quality = meta("quality", json!("HD"));
    let lang = meta("lang", json!("Vietsub"));
    let legacy_status = meta("legacy_status", json!("completed"));
    let legacy_type = meta("legacy_type", json!(movie.movie_type));
    let view_count = meta("view_count", json!(0));
    let rating = meta("rating", json!(8.0));
    let vote_count = meta("vote_count", json!(0));
    let is_featured = meta("is_featured", json!(false));
    let top10_rank = meta("top10_rank", json!(null));

    json!({
        "_id": mongo_id,
        "id": id_str,
        "movieId": id_str,
        "tmdbId": movie.tmdb_id,
        "title": movie.title,
        "origin_name": movie.origin_name.unwrap_or_default(),
        "slug": movie.slug,
        "overview": movie.overview.unwrap_or_default(),
        "poster_url": movie.poster_url.clone().unwrap_or_default(),
        "backdrop_url": movie.backdrop_url.clone().unwrap_or_default(),
        "trailer_url": trailer_url,
        "time": time,
        "episode_current": episode_current,
        "episode_total": episode_total,
        "quality": quality,
        "lang": lang,
        "year": movie.release_year.unwrap_or(2024),
        "type": legacy_type,
        "status": legacy_status,
        "genres": genres,
        "countries": countries,
        "actor": actor,
        "director": director,
        "view_count": view_count,
        "rating": rating,
        "vote_count": vote_count,
        "isVip": movie.is_vip,
        "isFeatured": is_featured,
        "top10Rank": top10_rank,
        "isPublished": movie.status == crate::domain::MovieStatus::Published,
        "isDeleted": false,
        "danh_sach_server": danh_sach_server.unwrap_or_else(|| json!([])),
        "createdAt": movie.created_at.to_rfc3339(),
        "updatedAt": movie.updated_at.to_rfc3339()
    })
}

fn synthesize_servers(
    episodes: &[EpisodeEntity],
    sources: &[StreamSourceEntity],
    include_stream_urls: bool,
) -> serde_json::Value {
    if sources.is_empty() {
        // Public summary: list server groups with episodes
        let server_data: Vec<serde_json::Value> = episodes
            .iter()
            .map(|ep| {
                json!({
                    "name": ep.title,
                    "slug": ep.slug,
                    "filename": ""
                })
            })
            .collect();

        return json!([
            {
                "server_name": "Vietsub",
                "server_type": "m3u8",
                "server_data": server_data
            }
        ]);
    }

    // Group stream sources by server_name
    let mut server_map: HashMap<String, Vec<serde_json::Value>> = HashMap::new();

    for ep in episodes {
        let ep_sources: Vec<&StreamSourceEntity> = sources
            .iter()
            .filter(|s| s.episode_id == ep.id)
            .collect();

        if ep_sources.is_empty() {
            server_map
                .entry("Vietsub".to_string())
                .or_default()
                .push(json!({
                    "name": ep.title,
                    "slug": ep.slug,
                    "filename": ""
                }));
        } else {
            for s in ep_sources {
                let mut data_obj = json!({
                    "name": ep.title,
                    "slug": ep.slug,
                    "filename": ""
                });

                if include_stream_urls {
                    if s.stream_type == "m3u8" {
                        data_obj["link_m3u8"] = json!(s.stream_url);
                    } else {
                        data_obj["link_embed"] = json!(s.stream_url);
                    }
                }

                server_map
                    .entry(s.server_name.clone())
                    .or_default()
                    .push(data_obj);
            }
        }
    }

    let mut result = Vec::new();
    for (name, data) in server_map {
        result.push(json!({
            "server_name": name,
            "server_type": "m3u8",
            "server_data": data
        }));
    }

    json!(result)
}
