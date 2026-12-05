//! # User Activity Admin API
//!
//! Thống kê cho dashboard `/admin` (thay cho `Favorite.countDocuments()` trên Mongo).

use axum::{extract::State, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}, routing::get, Json, Router};
use serde_json::json;
use sqlx::PgPool;

pub fn router(pool: PgPool) -> Router {
    Router::new().route("/admin/activity-stats", get(stats)).with_state(pool)
}

async fn stats(State(pool): State<PgPool>, headers: HeaderMap) -> Response {
    if headers.get("x-user-role").and_then(|h| h.to_str().ok()) != Some("admin") {
        return (StatusCode::FORBIDDEN, Json(json!({ "success": false, "message": "Yêu cầu quyền quản trị viên." }))).into_response();
    }
    match sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_favorites").fetch_one(&pool).await {
        Ok(favorites) => Json(json!({ "success": true, "favorites": favorites })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "activity admin stats failed");
            (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "success": false, "message": "Lỗi cơ sở dữ liệu." }))).into_response()
        }
    }
}
