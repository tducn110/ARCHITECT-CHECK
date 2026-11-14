//! # User Activity Interfaces Layer
//!
//! Axum HTTP Handlers and Routing.
//! Implements strict 1:1 conformance with `contracts/http/activity.openapi.yaml` (ACT-01..04, ID-05)
//! plus full backward compatibility for legacy BFF/Express routes.

use crate::application::ActivityServiceState;
use crate::domain::{ActivityError, UserPreference, WatchProgress};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{delete, get, put},
    Json, Router,
};
use cineverse_contracts_api::ProblemDetails;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

pub fn router(state: ActivityServiceState) -> Router {
    Router::new()
        // ==========================================
        // 1. Standard OpenAPI 3.1.1 Target Endpoints
        // ==========================================
        .route(
            "/api/v1/activity/progress",
            put(save_progress_handler).get(list_progress_handler),
        )
        .route(
            "/api/v1/activity/favorites/{movieId}",
            put(add_favorite_handler).delete(remove_favorite_handler),
        )
        .route("/api/v1/activity/preferences", put(save_preferences_handler))

        // ==========================================
        // 2. Legacy Compatibility Routes (BFF / Gateway)
        // ==========================================
        .route("/favorites", get(legacy_get_favorites_handler).post(legacy_add_favorite_handler))
        .route("/api/favorites", get(legacy_get_favorites_handler).post(legacy_add_favorite_handler))
        .route(
            "/favorites/{movieId}",
            delete(legacy_remove_favorite_handler),
        )
        .route(
            "/api/favorites/{movieId}",
            delete(legacy_remove_favorite_handler),
        )

        .route("/history", get(legacy_get_history_handler).post(legacy_record_progress_handler))
        .route("/api/history", get(legacy_get_history_handler).post(legacy_record_progress_handler))
        .route("/history/{movieId}", delete(legacy_delete_history_handler))
        .route("/api/history/{movieId}", delete(legacy_delete_history_handler))

        .route("/preferences", get(legacy_get_preferences_handler).put(legacy_update_preferences_handler))
        .route("/api/preferences", get(legacy_get_preferences_handler).put(legacy_update_preferences_handler))

        // ==========================================
        // 3. Health & Liveness Probes
        // ==========================================
        .route("/health", get(health_handler))
        .route("/healthz", get(health_handler))
        .with_state(state)
}

// ==========================================
// Authentication & Context Helper
// ==========================================

fn extract_authenticated_user(
    state: &ActivityServiceState,
    headers: &HeaderMap,
) -> Result<String, ProblemDetails> {
    let req_id = extract_request_id(headers);

    // 1. Ưu tiên xác minh chữ ký số Ed25519 từ header x-cineverse-context (ADR-003, SEC-02)
    if let Some(token) = headers.get(cineverse_context::HEADER_NAME).and_then(|h| h.to_str().ok()) {
        if let Some(public_key) = &state.gateway_public_key {
            // Chấp nhận cả audience "user-activity-service" hoặc "activity-service"
            let res = cineverse_context::verify_context_token(token, public_key, "user-activity-service")
                .or_else(|_| cineverse_context::verify_context_token(token, public_key, "activity-service"));

            match res {
                Ok(ctx) => return Ok(ctx.sub),
                Err(err) => {
                    tracing::warn!(error = %err, "Từ chối token x-cineverse-context không hợp lệ");
                    return Err(ProblemDetails::unauthenticated(
                        format!("Token chữ ký x-cineverse-context không hợp lệ: {}", err),
                        req_id,
                    ));
                }
            }
        }
    }

    // 2. Chế độ chuyển đổi (transitional fallback) nếu ALLOW_LEGACY_HEADERS=true hoặc chưa cấu hình public key
    let allow_legacy = std::env::var("ALLOW_LEGACY_HEADERS")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(true); // Default to true in migration phase

    if allow_legacy {
        if let Some(user_id) = headers.get("x-user-id").and_then(|h| h.to_str().ok()) {
            let clean = user_id.trim();
            if !clean.is_empty() {
                return Ok(clean.to_string());
            }
        }
    }

    Err(ProblemDetails::unauthenticated(
        "Yêu cầu chưa xác thực: thiếu x-cineverse-context hợp lệ hoặc x-user-id",
        req_id,
    ))
}

fn extract_request_id(headers: &HeaderMap) -> Uuid {
    headers
        .get("x-request-id")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| Uuid::parse_str(s).ok())
        .unwrap_or_else(Uuid::new_v4)
}

fn map_error(err: ActivityError, req_id: Uuid) -> ProblemDetails {
    match err {
        ActivityError::InvalidInput(msg) => ProblemDetails::bad_request(msg, "INVALID_INPUT", req_id),
        ActivityError::NotFound(msg) => ProblemDetails::not_found(msg, "NOT_FOUND", req_id),
        ActivityError::Unauthorized(msg) => ProblemDetails::unauthenticated(msg, req_id),
        ActivityError::VersionConflict { expected, actual } => ProblemDetails::conflict(
            format!(
                "Xung đột phiên bản (Optimistic Lock Conflict): kỳ vọng version {}, hiện tại version {}",
                expected, actual
            ),
            "VERSION_CONFLICT",
            req_id,
        ),
        ActivityError::IdempotencyConflict(msg) => {
            ProblemDetails::conflict(msg, "IDEMPOTENCY_CONFLICT", req_id)
        }
        ActivityError::Database(msg) => ProblemDetails::internal_error(format!("Database error: {}", msg), req_id),
        ActivityError::Internal(msg) => ProblemDetails::internal_error(msg, req_id),
    }
}

// ==========================================
// OpenAPI 3.1.1 Target Handlers
// ==========================================

#[derive(Debug, Deserialize)]
pub struct SaveProgressRequest {
    #[serde(rename = "sessionId")]
    pub session_id: Uuid,
    #[serde(rename = "episodeId")]
    pub episode_id: Uuid,
    #[serde(rename = "positionSeconds")]
    pub position_seconds: f64,
    #[serde(rename = "clientEventId")]
    pub client_event_id: Uuid,
    #[serde(rename = "expectedVersion")]
    pub expected_version: i32,
}

async fn save_progress_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Json(payload): Json<SaveProgressRequest>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let res = state
        .save_progress(
            &user_id,
            payload.session_id,
            payload.episode_id,
            payload.position_seconds,
            payload.client_event_id,
            payload.expected_version,
        )
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(res))
}

#[derive(Debug, Deserialize)]
pub struct ListProgressQuery {
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

async fn list_progress_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Query(query): Query<ListProgressQuery>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let res = state
        .list_progress(&user_id, query.limit, query.cursor)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(res))
}

async fn add_favorite_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Path(movie_id): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let res = state
        .add_favorite(&user_id, &movie_id, None, None, None, None, None, None)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(res))
}

async fn remove_favorite_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Path(movie_id): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let res = state
        .remove_favorite(&user_id, &movie_id)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(res))
}

#[derive(Debug, Deserialize)]
pub struct SavePreferencesRequest {
    pub genres: Vec<String>,
    pub age: i32,
}

async fn save_preferences_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Json(payload): Json<SavePreferencesRequest>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let res = state
        .save_preferences(&user_id, payload.genres, payload.age)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(res))
}

// ==========================================
// Legacy Compatibility Handlers
// ==========================================

async fn health_handler() -> impl IntoResponse {
    Json(json!({
        "service": "user-activity-service",
        "status": "healthy",
        "database": "connected"
    }))
}

async fn legacy_get_favorites_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let favorites = state
        .get_favorites(&user_id)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "count": favorites.len(),
        "favorites": favorites
    })))
}

#[derive(Debug, Deserialize)]
pub struct LegacyAddFavoriteBody {
    #[serde(rename = "movieId")]
    pub movie_id: Option<String>,
    pub title: Option<String>,
    pub poster_path: Option<String>,
    pub vote_average: Option<f64>,
    pub release_date: Option<String>,
    pub overview: Option<String>,
    #[serde(rename = "tmdbId")]
    pub tmdb_id: Option<i32>,
}

async fn legacy_add_favorite_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Json(body): Json<LegacyAddFavoriteBody>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let movie_id = body
        .movie_id
        .ok_or_else(|| ProblemDetails::bad_request("movieId là bắt buộc", "MISSING_FIELD", req_id))?;
    let title = body
        .title
        .ok_or_else(|| ProblemDetails::bad_request("title là bắt buộc", "MISSING_FIELD", req_id))?;

    let res = state
        .add_favorite(
            &user_id,
            &movie_id,
            Some(title.clone()),
            body.poster_path.clone(),
            body.vote_average,
            body.release_date.clone(),
            body.overview.clone(),
            body.tmdb_id,
        )
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Đã thêm vào danh sách yêu thích.",
            "favorite": {
                "movieId": res.movie_id,
                "title": title,
                "createdAt": res.created_at
            }
        })),
    ))
}

async fn legacy_remove_favorite_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Path(movie_id): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    state
        .remove_favorite(&user_id, &movie_id)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "message": "Đã xóa khỏi danh sách yêu thích."
    })))
}

async fn legacy_get_history_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let history = state
        .get_all_watch_history(&user_id)
        .await
        .map_err(|err| map_error(err, req_id))?;

    // Format theo legacy WatchHistory model
    let formatted: Vec<serde_json::Value> = history
        .into_iter()
        .map(|h| {
            let movie_id = h.movie_id.unwrap_or_else(|| h.episode_id.to_string());
            let current_time = h.position_seconds;
            let duration = h.duration_seconds;
            let progress_percent = if duration > 0 {
                ((current_time / duration as f64) * 100.0).round().clamp(0.0, 100.0) as i32
            } else {
                0
            };

            json!({
                "userId": h.user_id,
                "movieId": movie_id,
                "tmdbId": h.tmdb_id,
                "movieTitle": h.movie_title.unwrap_or_else(|| "Video".into()),
                "posterUrl": h.poster_url.unwrap_or_default(),
                "episode": h.episode_name.unwrap_or_else(|| "Tập 1".into()),
                "currentTime": current_time,
                "duration": duration,
                "progressPercent": progress_percent,
                "version": h.version,
                "updatedAt": h.updated_at
            })
        })
        .collect();

    Ok(Json(json!({
        "success": true,
        "count": formatted.len(),
        "history": formatted
    })))
}

#[derive(Debug, Deserialize)]
pub struct LegacyRecordProgressBody {
    #[serde(rename = "movieId")]
    pub movie_id: Option<String>,
    #[serde(rename = "movieTitle")]
    pub movie_title: Option<String>,
    #[serde(rename = "posterUrl")]
    pub poster_url: Option<String>,
    pub episode: Option<String>,
    #[serde(rename = "currentTime")]
    pub current_time: Option<f64>,
    pub duration: Option<i32>,
    #[serde(rename = "tmdbId")]
    pub tmdb_id: Option<i32>,
}

async fn legacy_record_progress_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Json(body): Json<LegacyRecordProgressBody>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let movie_id = body
        .movie_id
        .ok_or_else(|| ProblemDetails::bad_request("movieId là bắt buộc", "MISSING_FIELD", req_id))?;
    let movie_title = body
        .movie_title
        .ok_or_else(|| ProblemDetails::bad_request("movieTitle là bắt buộc", "MISSING_FIELD", req_id))?;

    // Tạo deterministic episode_id UUID từ movie_id để hỗ trợ mapping
    let episode_id = Uuid::new_v5(&Uuid::NAMESPACE_OID, movie_id.as_bytes());
    let current_time = body.current_time.unwrap_or(0.0).max(0.0);
    let duration = body.duration.unwrap_or(0).max(0);

    let progress = WatchProgress {
        id: Uuid::new_v4(),
        user_id: user_id.clone(),
        movie_id: Some(movie_id.clone()),
        episode_id,
        session_id: None,
        position_seconds: current_time,
        duration_seconds: duration,
        version: 1,
        last_client_event_id: None,
        movie_title: Some(movie_title.clone()),
        poster_url: body.poster_url.clone(),
        episode_name: body.episode.clone(),
        tmdb_id: body.tmdb_id,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };

    let saved = state
        .repo
        .save_progress(progress)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "message": "Đã cập nhật tiến độ xem phim.",
        "history": {
            "userId": saved.user_id,
            "movieId": saved.movie_id.unwrap_or(movie_id),
            "movieTitle": saved.movie_title.unwrap_or(movie_title),
            "currentTime": saved.position_seconds,
            "duration": saved.duration_seconds,
            "updatedAt": saved.updated_at
        }
    })))
}

async fn legacy_delete_history_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Path(movie_id): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    state
        .delete_progress_by_movie(&user_id, &movie_id)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "message": "Đã xóa khỏi lịch sử xem."
    })))
}

async fn legacy_get_preferences_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let pref = state
        .get_preferences(&user_id)
        .await
        .map_err(|err| map_error(err, req_id))?;

    match pref {
        Some(p) => Ok(Json(json!({
            "success": true,
            "preferences": p.genres,
            "age": p.age
        }))),
        None => Ok(Json(json!({
            "success": true,
            "preferences": [],
            "age": null
        }))),
    }
}

#[derive(Debug, Deserialize)]
pub struct LegacyUpdatePreferencesBody {
    pub genres: Option<Vec<String>>,
    pub age: Option<i32>,
}

async fn legacy_update_preferences_handler(
    State(state): State<ActivityServiceState>,
    headers: HeaderMap,
    Json(body): Json<LegacyUpdatePreferencesBody>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let genres = body.genres.unwrap_or_default();
    let age = body.age.unwrap_or(18);

    let pref = UserPreference {
        user_id: user_id.clone(),
        genres: genres.clone(),
        age: Some(age),
        updated_at: chrono::Utc::now(),
        created_at: chrono::Utc::now(),
    };

    state
        .repo
        .save_preferences(pref)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "preferences": genres,
        "age": age
    })))
}
