//! # Identity Admin API
//!
//! Quản trị user và nhật ký thao tác admin cho trang `/admin` của web (thay cho Mongo `users`, `adminlogs`).
//! Gateway chỉ chuyển tiếp `/api/admin/users|logs` khi JWT có role admin (đọc từ DB); service kiểm lại `x-user-role`.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/admin/users", get(list_users))
        .route("/admin/users/stats", get(user_stats))
        .route("/admin/users/{id}", patch(update_user))
        .route("/admin/logs", get(list_logs).post(create_log))
        .with_state(pool)
}

fn forbidden_unless_admin(headers: &HeaderMap) -> Option<Response> {
    let role = headers.get("x-user-role").and_then(|h| h.to_str().ok()).unwrap_or("");
    (role != "admin").then(|| {
        (StatusCode::FORBIDDEN, Json(json!({ "success": false, "message": "Yêu cầu quyền quản trị viên." }))).into_response()
    })
}

fn db_error(e: sqlx::Error) -> Response {
    tracing::error!(error = %e, "identity admin query failed");
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "success": false, "message": "Lỗi cơ sở dữ liệu." }))).into_response()
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    role: Option<String>,
    status: Option<String>,
    /// Lọc theo danh sách id (phân tách dấu phẩy), dùng để ghép với dữ liệu service khác (VIP, đơn hàng)
    ids: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

fn paging(q: &ListQuery) -> (i64, i64) {
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let page = q.page.unwrap_or(1).max(1);
    (page, limit)
}

/// Escape ký tự wildcard của LIKE để chuỗi tìm kiếm luôn là literal
fn like_pattern(q: &Option<String>) -> Option<String> {
    q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
    })
}

fn user_json(r: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": r.get::<String, _>("id"),
        "_id": r.get::<String, _>("id"),
        "username": r.get::<String, _>("username"),
        "email": r.get::<String, _>("email"),
        "role": r.get::<String, _>("role"),
        "isBlocked": r.get::<bool, _>("is_blocked"),
        "createdAt": r.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
        "revision": r.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
    })
}

async fn list_users(State(pool): State<PgPool>, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let (page, limit) = paging(&q);
    let pattern = like_pattern(&q.q);
    let role = q.role.as_deref().filter(|r| *r == "user" || *r == "admin");
    let blocked = match q.status.as_deref() {
        Some("blocked") => Some(true),
        Some("active") => Some(false),
        _ => None,
    };
    let ids: Option<Vec<String>> = q.ids.as_deref().map(|s| {
        s.split(',').map(str::trim).filter(|v| !v.is_empty()).take(1000).map(str::to_string).collect()
    });
    let filter = "($1::text IS NULL OR username ILIKE $1 OR email ILIKE $1)
                  AND ($2::text IS NULL OR role = $2) AND ($3::bool IS NULL OR is_blocked = $3)
                  AND ($4::text[] IS NULL OR id = ANY($4))";
    let rows = sqlx::query(&format!(
        "SELECT id, username, email, role, is_blocked, created_at, updated_at FROM users WHERE {filter}
         ORDER BY created_at DESC, id DESC LIMIT $5 OFFSET $6"
    ))
    .bind(&pattern).bind(role).bind(blocked).bind(&ids).bind(limit).bind((page - 1) * limit)
    .fetch_all(&pool)
    .await;
    let total = sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM users WHERE {filter}"))
        .bind(&pattern).bind(role).bind(blocked).bind(&ids)
        .fetch_one(&pool)
        .await;
    match (rows, total) {
        (Ok(rows), Ok(total)) => Json(json!({
            "success": true,
            "users": rows.iter().map(user_json).collect::<Vec<_>>(),
            "total": total, "page": page, "limit": limit
        })).into_response(),
        (Err(e), _) | (_, Err(e)) => db_error(e),
    }
}

async fn user_stats(State(pool): State<PgPool>, headers: HeaderMap) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let counts = sqlx::query(
        "SELECT COUNT(*) AS total, COUNT(*) FILTER (WHERE role = 'admin') AS admins,
                COUNT(*) FILTER (WHERE is_blocked) AS blocked FROM users",
    )
    .fetch_one(&pool)
    .await;
    let recent = sqlx::query(
        "SELECT id, username, email, role, is_blocked, created_at, updated_at FROM users ORDER BY created_at DESC LIMIT 5",
    )
    .fetch_all(&pool)
    .await;
    match (counts, recent) {
        (Ok(c), Ok(recent)) => Json(json!({
            "success": true,
            "total": c.get::<i64, _>("total"),
            "admins": c.get::<i64, _>("admins"),
            "blocked": c.get::<i64, _>("blocked"),
            "recent": recent.iter().map(user_json).collect::<Vec<_>>()
        })).into_response(),
        (Err(e), _) | (_, Err(e)) => db_error(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateUserBody {
    is_blocked: Option<bool>,
    role: Option<String>,
    /// Optimistic concurrency: giá trị `revision` lấy từ danh sách; lệch thì trả 409
    revision: Option<String>,
}

async fn update_user(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UpdateUserBody>,
) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let Some(is_blocked) = body.is_blocked else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "message": "Không có thay đổi hợp lệ." }))).into_response();
    };
    let role = body.role.as_deref().unwrap_or("user");
    if role != "user" && role != "admin" {
        return (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "message": "Quyền không hợp lệ." }))).into_response();
    }
    if role == "admin" && is_blocked {
        return (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "message": "Hãy mở khóa trước khi cấp quyền admin." }))).into_response();
    }
    // Không sửa tài khoản admin; mọi thay đổi quyền/khóa đều thu hồi phiên để token cũ hết hiệu lực
    let row = sqlx::query(
        "UPDATE users SET is_blocked = $2, role = $4, active_session_id = NULL, updated_at = NOW()
         WHERE id = $1 AND role <> 'admin'
           AND ($3::timestamptz IS NULL OR updated_at = $3::timestamptz)
         RETURNING id, username, email, role, is_blocked, created_at, updated_at",
    )
    .bind(&id).bind(is_blocked).bind(body.revision.as_deref().filter(|r| !r.is_empty())).bind(role)
    .fetch_optional(&pool)
    .await;
    match row {
        Ok(Some(r)) => Json(json!({ "success": true, "user": user_json(&r) })).into_response(),
        Ok(None) => (StatusCode::CONFLICT, Json(json!({
            "success": false,
            "message": "Không cập nhật được: user không tồn tại, là admin, hoặc đã bị người khác sửa."
        }))).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
struct CreateLogBody {
    action: String,
    target: Option<String>,
    summary: Option<String>,
    status: Option<String>,
}

async fn create_log(State(pool): State<PgPool>, headers: HeaderMap, Json(body): Json<CreateLogBody>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let actor = headers.get("x-user-id").and_then(|h| h.to_str().ok()).map(str::to_string);
    let ip = headers.get("x-client-ip").and_then(|h| h.to_str().ok()).unwrap_or("unknown");
    let ua = headers.get("x-client-user-agent").and_then(|h| h.to_str().ok());
    let action: String = body.action.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_').take(48).collect();
    let res = sqlx::query(
        "INSERT INTO security_audit_logs (user_id, event_type, ip_address, user_agent, metadata, is_suspicious, created_at)
         VALUES ($1, $2, $3, $4, $5, FALSE, NOW())",
    )
    .bind(actor)
    .bind(format!("admin.{action}"))
    .bind(ip)
    .bind(ua)
    .bind(json!({ "target": body.target, "summary": body.summary, "status": body.status.unwrap_or_else(|| "success".into()) }))
    .execute(&pool)
    .await;
    match res {
        Ok(_) => (StatusCode::CREATED, Json(json!({ "success": true }))).into_response(),
        Err(e) => db_error(e),
    }
}

async fn list_logs(State(pool): State<PgPool>, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let (page, limit) = paging(&q);
    let pattern = like_pattern(&q.q);
    let filter = "l.event_type LIKE 'admin.%' AND ($1::text IS NULL OR l.event_type ILIKE $1 OR u.username ILIKE $1
                  OR l.metadata->>'target' ILIKE $1 OR l.metadata->>'summary' ILIKE $1)";
    let rows = sqlx::query(&format!(
        "SELECT l.id, l.user_id, u.username, l.event_type, l.metadata, l.created_at
         FROM security_audit_logs l LEFT JOIN users u ON u.id = l.user_id WHERE {filter}
         ORDER BY l.created_at DESC, l.id DESC LIMIT $2 OFFSET $3"
    ))
    .bind(&pattern).bind(limit).bind((page - 1) * limit)
    .fetch_all(&pool)
    .await;
    let total = sqlx::query_scalar::<_, i64>(&format!(
        "SELECT COUNT(*) FROM security_audit_logs l LEFT JOIN users u ON u.id = l.user_id WHERE {filter}"
    ))
    .bind(&pattern)
    .fetch_one(&pool)
    .await;
    match (rows, total) {
        (Ok(rows), Ok(total)) => {
            let logs: Vec<Value> = rows
                .iter()
                .map(|r| {
                    let meta: Value = r.get("metadata");
                    json!({
                        "id": r.get::<i32, _>("id"),
                        "actorId": r.get::<Option<String>, _>("user_id"),
                        "actorName": r.get::<Option<String>, _>("username"),
                        "action": r.get::<String, _>("event_type").trim_start_matches("admin.").to_string(),
                        "target": meta.get("target").cloned().unwrap_or(Value::Null),
                        "summary": meta.get("summary").cloned().unwrap_or(Value::Null),
                        "status": meta.get("status").cloned().unwrap_or(json!("success")),
                        "createdAt": r.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
                    })
                })
                .collect();
            Json(json!({ "success": true, "logs": logs, "total": total, "page": page, "limit": limit })).into_response()
        }
        (Err(e), _) | (_, Err(e)) => db_error(e),
    }
}
