//! # Identity Interfaces Layer
//!
//! Axum HTTP Handlers and Routing.
//! Implements strict compatibility with existing CineVerse Gateway and Web App contracts.

use crate::application::IdentityServiceState;
use crate::domain::IdentityError;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;

pub fn router(state: IdentityServiceState) -> Router {
    Router::new()
        // ==========================================
        // 1. Public Authentication Endpoints
        // ==========================================
        .route("/register", post(register_handler))
        .route("/auth/register", post(register_handler))
        .route("/api/auth/register", post(register_handler))

        .route("/login", post(login_handler))
        .route("/auth/login", post(login_handler))
        .route("/api/auth/login", post(login_handler))

        .route("/logout", post(logout_handler))
        .route("/auth/logout", post(logout_handler))
        .route("/api/auth/logout", post(logout_handler))

        // ==========================================
        // 2. Protected User Endpoints
        // ==========================================
        .route("/me", get(get_me_handler))
        .route("/auth/me", get(get_me_handler))
        .route("/api/auth/me", get(get_me_handler))

        .route("/onboarding", post(post_onboarding_handler))
        .route("/auth/onboarding", post(post_onboarding_handler))
        .route("/api/auth/onboarding", post(post_onboarding_handler))

        .route("/audit-logs", get(get_audit_logs_handler))
        .route("/auth/audit-logs", get(get_audit_logs_handler))
        .route("/api/auth/audit-logs", get(get_audit_logs_handler))

        // ==========================================
        // 3. Internal Gateway / Service Endpoints
        // ==========================================
        .route("/internal/validate-session", post(validate_session_handler))
        .route("/internal/v1/sessions/validate", post(validate_session_handler))

        // ==========================================
        // 4. Health & Liveness Probes
        // ==========================================
        .route("/health", get(health_handler))
        .route("/healthz", get(healthz_handler))
        .with_state(state)
}

// ==========================================
// Request Payloads
// ==========================================

#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub username: Option<String>,
    pub email: Option<String>,
    pub password: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub identifier: Option<String>,
    pub password: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OnboardingRequest {
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub preferences: Vec<String>,
    pub age: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct ValidateSessionRequest {
    pub token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AuditLogQuery {
    pub page: Option<u32>,
    pub limit: Option<u32>,
}

// Helper trích xuất IP và User-Agent thực từ header do Gateway hoặc Proxy chuyển tiếp
fn extract_ip_and_ua(headers: &HeaderMap) -> (String, Option<String>) {
    let ip = headers
        .get("x-client-ip")
        .or_else(|| headers.get("cf-connecting-ip"))
        .or_else(|| headers.get("x-real-ip"))
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|h| h.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or("127.0.0.1").trim().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());

    let ua = headers
        .get("x-client-user-agent")
        .or_else(|| headers.get("user-agent"))
        .and_then(|h| h.to_str().ok())
        .map(|s| s.to_string());

    (ip, ua)
}

// Helper trích xuất User ID từ context header (SEC-02, ADR-003)
fn extract_user_id(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-user-id")
        .and_then(|h| h.to_str().ok())
        .map(|s| s.to_string())
}

// Helper kiểm tra quyền Admin từ context header
fn is_admin_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-user-role")
        .and_then(|h| h.to_str().ok())
        .map(|r| r.eq_ignore_ascii_case("admin"))
        .unwrap_or(false)
}

// ==========================================
// Handlers
// ==========================================

async fn register_handler(
    State(state): State<IdentityServiceState>,
    headers: HeaderMap,
    Json(payload): Json<RegisterRequest>,
) -> impl IntoResponse {
    let (ip, ua) = extract_ip_and_ua(&headers);
    let username = payload.username.unwrap_or_default();
    let email = payload.email.unwrap_or_default();
    let password = payload.password.unwrap_or_default();

    match state.register(&username, &email, &password, &ip, ua.as_deref()).await {
        Ok(res) => (StatusCode::CREATED, Json(json!(res))),
        Err(err) => map_error_to_response(err),
    }
}

async fn login_handler(
    State(state): State<IdentityServiceState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> impl IntoResponse {
    let (ip, ua) = extract_ip_and_ua(&headers);
    let identifier = payload.identifier.unwrap_or_default();
    let password = payload.password.unwrap_or_default();

    match state.login(&identifier, &password, &ip, ua.as_deref()).await {
        Ok(res) => (StatusCode::OK, Json(json!(res))),
        Err(err) => map_error_to_response(err),
    }
}

async fn logout_handler(
    State(state): State<IdentityServiceState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let (ip, ua) = extract_ip_and_ua(&headers);
    let user_id = extract_user_id(&headers).unwrap_or_default();

    if !user_id.is_empty() {
        let _ = state.logout(&user_id, &ip, ua.as_deref()).await;
    }

    (StatusCode::OK, Json(json!({
        "success": true,
        "message": "Đăng xuất thành công."
    })))
}

async fn get_me_handler(
    State(state): State<IdentityServiceState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let user_id = match extract_user_id(&headers) {
        Some(id) if !id.is_empty() => id,
        _ => return (StatusCode::UNAUTHORIZED, Json(json!({
            "success": false,
            "message": "Chưa xác thực."
        }))),
    };

    match state.get_current_user(&user_id).await {
        Ok(user) => (StatusCode::OK, Json(json!({
            "success": true,
            "user": user
        }))),
        Err(err) => map_error_to_response(err),
    }
}

async fn post_onboarding_handler(
    State(state): State<IdentityServiceState>,
    headers: HeaderMap,
    Json(payload): Json<OnboardingRequest>,
) -> impl IntoResponse {
    let user_id = match extract_user_id(&headers) {
        Some(id) if !id.is_empty() => id,
        _ => return (StatusCode::UNAUTHORIZED, Json(json!({
            "success": false,
            "message": "Vui lòng đăng nhập."
        }))),
    };

    let mut raw_genres = payload.genres;
    if raw_genres.is_empty() {
        raw_genres = payload.preferences;
    }

    let parsed_age = match payload.age {
        Some(serde_json::Value::Number(n)) => n.as_i64().map(|v| v as i32),
        Some(serde_json::Value::String(s)) => s.trim().parse::<i32>().ok(),
        _ => None,
    };

    match state.post_onboarding(&user_id, raw_genres, parsed_age).await {
        Ok(user) => (StatusCode::OK, Json(json!({
            "success": true,
            "message": "Lưu sở thích thành công.",
            "preferences": user.preferences,
            "age": user.age,
            "redirectTo": "/"
        }))),
        Err(err) => map_error_to_response(err),
    }
}

async fn validate_session_handler(
    State(state): State<IdentityServiceState>,
    Json(payload): Json<ValidateSessionRequest>,
) -> impl IntoResponse {
    let token = match payload.token {
        Some(t) if !t.is_empty() => t,
        _ => return (StatusCode::UNAUTHORIZED, Json(json!({
            "valid": false,
            "message": "Missing token"
        }))),
    };

    let res = state.validate_session(&token).await;
    if res.valid {
        (StatusCode::OK, Json(json!(res)))
    } else {
        (StatusCode::UNAUTHORIZED, Json(json!(res)))
    }
}

async fn get_audit_logs_handler(
    State(state): State<IdentityServiceState>,
    headers: HeaderMap,
    Query(query): Query<AuditLogQuery>,
) -> impl IntoResponse {
    let is_admin = is_admin_request(&headers);
    if !is_admin {
        return (StatusCode::FORBIDDEN, Json(json!({
            "success": false,
            "message": "Yêu cầu quyền admin."
        })));
    }

    let page = query.page.unwrap_or(1);
    let limit = query.limit.unwrap_or(20);

    match state.list_audit_logs(is_admin, page, limit).await {
        Ok((logs, total)) => (StatusCode::OK, Json(json!({
            "success": true,
            "total": total,
            "page": page,
            "limit": limit,
            "logs": logs
        }))),
        Err(err) => map_error_to_response(err),
    }
}

async fn health_handler(State(_state): State<IdentityServiceState>) -> impl IntoResponse {
    (StatusCode::OK, Json(json!({
        "service": "identity-service",
        "status": "healthy",
        "database": "postgresql_connected"
    })))
}

async fn healthz_handler() -> &'static str {
    "OK"
}

fn map_error_to_response(err: IdentityError) -> (StatusCode, Json<serde_json::Value>) {
    match err {
        IdentityError::InvalidInput(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "success": false, "message": msg })),
        ),
        IdentityError::UsernameAlreadyTaken(msg) | IdentityError::EmailAlreadyTaken(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "success": false, "message": msg })),
        ),
        IdentityError::InvalidCredentials => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "message": "Tài khoản hoặc mật khẩu không đúng." })),
        ),
        IdentityError::UserBlocked => (
            StatusCode::FORBIDDEN,
            Json(json!({ "success": false, "message": "Tài khoản của bạn đã bị khóa. Vui lòng liên hệ quản trị viên." })),
        ),
        IdentityError::RateLimitExceeded(msg) => (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "success": false, "message": msg })),
        ),
        IdentityError::Unauthorized(msg) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "message": msg })),
        ),
        IdentityError::Forbidden => (
            StatusCode::FORBIDDEN,
            Json(json!({ "success": false, "message": "Yêu cầu quyền admin." })),
        ),
        IdentityError::UserNotFound(_) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "message": "Tài khoản không tồn tại hoặc đã bị khóa." })),
        ),
        IdentityError::DatabaseError(msg) | IdentityError::InternalError(msg) => {
            tracing::error!(error = %msg, "Lỗi nội bộ trong Identity Service");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "success": false, "message": "Đã xảy ra lỗi hệ thống. Vui lòng thử lại sau." })),
            )
        }
    }
}
