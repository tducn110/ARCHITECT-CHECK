//! # Catalog Interfaces Layer
//!
//! Axum HTTP Handlers and Routing.
//! Exposes both OpenAPI 3.1.1 standard endpoints and legacy backward-compatible routes.

use crate::application::CatalogServiceState;
use crate::domain::CatalogError;
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use cineverse_contracts_api::ProblemDetails;
use cineverse_core::PageQuery;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

pub fn router(state: CatalogServiceState) -> Router {
    Router::new()
        // ==========================================
        // 1. Standard OpenAPI 3.1.1 Public Endpoints
        // ==========================================
        .route("/api/v1/movies", get(list_movies_handler))
        .route("/api/v1/movies/{identifier}", get(get_movie_detail_handler))
        .route(
            "/internal/v1/episodes/{episode_id}/source",
            get(get_internal_episode_source_handler),
        )

        // ==========================================
        // 2. Legacy Compatibility Routes (BFF / Gateway / Web-App)
        // ==========================================
        .route("/movies", get(legacy_list_movies_handler))
        .route("/api/movies", get(legacy_list_movies_handler))
        .route("/movies/search", get(legacy_search_movies_handler))
        .route("/api/movies/search", get(legacy_search_movies_handler))
        .route("/movies/genres", get(legacy_get_genres_handler))
        .route("/api/movies/genres", get(legacy_get_genres_handler))
        .route("/movies/{identifier}", get(legacy_get_movie_detail_handler))
        .route("/api/movies/{identifier}", get(legacy_get_movie_detail_handler))
        .route(
            "/movies/{identifier}/episodes/{episode_slug}/subtitles",
            get(legacy_list_episode_subtitles_handler),
        )
        .route(
            "/api/movies/{identifier}/episodes/{episode_slug}/subtitles",
            get(legacy_list_episode_subtitles_handler),
        )
        .route(
            "/internal/movies/{identifier}/source",
            get(legacy_get_internal_source_handler),
        )

        // ==========================================
        // 3. Health & Liveness Probes
        // ==========================================
        .route("/health", get(healthz_handler))
        .route("/healthz", get(healthz_handler))
        .with_state(state)
}

// ==========================================
// Standard Handlers
// ==========================================

async fn healthz_handler() -> &'static str {
    "OK"
}

async fn list_movies_handler(
    State(state): State<CatalogServiceState>,
    Query(query): Query<PageQuery>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let page = query.page_or_default();
    let limit = query.limit_or_default(48);

    let res = state
        .list_movies(page, limit)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

// Helper trích xuất quyền từ header do Gateway chuyển tiếp (ADR-003, SEC-02, SEC-07)
fn is_admin_request(state: &CatalogServiceState, headers: &HeaderMap) -> bool {
    // 1. Ưu tiên xác minh chữ ký số Ed25519 từ header x-cineverse-context
    if let Some(token) = headers.get(cineverse_context::HEADER_NAME).and_then(|h| h.to_str().ok()) {
        if let Some(public_key) = &state.gateway_public_key {
            match cineverse_context::verify_context_token(token, public_key, "catalog-service") {
                Ok(ctx) => return ctx.is_admin(),
                Err(err) => {
                    tracing::warn!(error = %err, "Từ chối token x-cineverse-context không hợp lệ");
                    return false;
                }
            }
        }
    }

    // 2. Chế độ chuyển đổi (transitional fallback) nếu ALLOW_LEGACY_HEADERS=true
    let allow_legacy = std::env::var("ALLOW_LEGACY_HEADERS")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false);

    if allow_legacy {
        return headers
            .get("x-user-role")
            .and_then(|h| h.to_str().ok())
            .map(|r| r.eq_ignore_ascii_case("admin"))
            .unwrap_or(false);
    }

    false
}

async fn get_movie_detail_handler(
    State(state): State<CatalogServiceState>,
    headers: HeaderMap,
    Path(identifier): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let is_admin = is_admin_request(&state, &headers);
    let res = state
        .get_movie_detail(&identifier, is_admin)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

async fn get_internal_episode_source_handler(
    State(state): State<CatalogServiceState>,
    Path(episode_id): Path<Uuid>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let res = state
        .get_internal_episode_source(episode_id)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

// ==========================================
// Legacy Handlers
// ==========================================

#[derive(Debug, Deserialize)]
pub struct LegacyMovieQuery {
    pub page: Option<u32>,
    pub limit: Option<u32>,
    pub genre: Option<String>,
    pub year: Option<i32>,
}

async fn legacy_list_movies_handler(
    State(state): State<CatalogServiceState>,
    Query(query): Query<LegacyMovieQuery>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let page = query.page.unwrap_or(1);
    let limit = query.limit.unwrap_or(24);

    let res = state
        .list_movies_legacy(page, limit, query.genre, query.year)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

#[derive(Debug, Deserialize)]
pub struct LegacySearchQuery {
    pub q: Option<String>,
    pub query: Option<String>,
    pub page: Option<u32>,
    pub limit: Option<u32>,
}

async fn legacy_search_movies_handler(
    State(state): State<CatalogServiceState>,
    Query(query): Query<LegacySearchQuery>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let search_term = query.q.or(query.query).unwrap_or_default();
    let page = query.page.unwrap_or(1);
    let limit = query.limit.unwrap_or(20);

    let res = state
        .search_movies_legacy(&search_term, page, limit)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

async fn legacy_get_genres_handler() -> impl IntoResponse {
    let genres = json!([
        { "id": "28", "name": "Hành động", "slug": "hanh-dong" },
        { "id": "12", "name": "Phiêu lưu", "slug": "phieu-luu" },
        { "id": "878", "name": "Viễn tưởng", "slug": "vien-tuong" },
        { "id": "35", "name": "Hài", "slug": "hai" },
        { "id": "27", "name": "Kinh dị", "slug": "kinh-di" },
        { "id": "16", "name": "Hoạt hình", "slug": "hoat-hinh" },
        { "id": "10749", "name": "Lãng mạn", "slug": "lang-man" }
    ]);

    Json(json!({
        "success": true,
        "genres": genres
    }))
}

async fn legacy_get_movie_detail_handler(
    State(state): State<CatalogServiceState>,
    headers: HeaderMap,
    Path(identifier): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let is_admin = is_admin_request(&state, &headers);
    let res = state
        .get_movie_detail_legacy(&identifier, is_admin)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

async fn legacy_get_internal_source_handler(
    State(state): State<CatalogServiceState>,
    Path(identifier): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let res = state
        .get_internal_movie_source_legacy(&identifier)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

async fn legacy_list_episode_subtitles_handler(
    State(state): State<CatalogServiceState>,
    headers: HeaderMap,
    Path((identifier, episode_slug)): Path<(String, String)>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let is_admin = is_admin_request(&state, &headers);
    let res = state
        .list_episode_subtitles_legacy(&identifier, &episode_slug, is_admin)
        .await
        .map_err(|err| map_error(err, Uuid::new_v4()))?;

    Ok(Json(res))
}

fn map_error(err: CatalogError, request_id: Uuid) -> ProblemDetails {
    match err {
        CatalogError::MovieNotFound(id) => ProblemDetails::not_found(
            format!("Không tìm thấy phim với mã định danh: {}", id),
            "MOVIE_NOT_FOUND",
            request_id,
        ),
        CatalogError::EpisodeNotFound(id) => ProblemDetails::not_found(
            format!("Không tìm thấy tập phim: {}", id),
            "EPISODE_NOT_FOUND",
            request_id,
        ),
        CatalogError::EpisodeNotFoundSlug(slug) => ProblemDetails::not_found(
            format!("Không tìm thấy tập phim: {}", slug),
            "EPISODE_NOT_FOUND",
            request_id,
        ),
        CatalogError::InvalidStatus(s) => ProblemDetails::bad_request(
            format!("Trạng thái phim không hợp lệ: {}", s),
            "INVALID_STATUS",
            request_id,
        ),
        CatalogError::DatabaseError(msg) => {
            tracing::error!(request_id = %request_id, error = %msg, "Database error in Catalog Service");
            ProblemDetails::internal_error("Đã xảy ra lỗi khi truy vấn cơ sở dữ liệu", request_id)
        }
    }
}
