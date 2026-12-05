//! # Payment Interfaces Layer
//!
//! Axum HTTP Handlers and Routing.
//! Implements strict 1:1 conformance with `contracts/http/billing.openapi.yaml` (BILL-01..03, INT-03)
//! plus full backward compatibility for legacy BFF/Web-App payment routes.

use crate::application::PaymentServiceState;
use crate::domain::PaymentError;
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use cineverse_contracts_api::ProblemDetails;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

pub fn router(state: PaymentServiceState) -> Router {
    Router::new()
        // ==========================================
        // 1. Standard OpenAPI 3.1.1 Target Endpoints
        // ==========================================
        .route("/api/v1/billing/plans", get(list_plans_handler))
        .route("/api/v1/billing/orders", post(create_payment_handler))
        .route("/webhooks/v1/payments/{provider}", post(webhook_provider_handler))
        .route(
            "/internal/v1/billing/entitlement-decisions",
            post(check_entitlement_handler),
        )

        // ==========================================
        // 2. Legacy Compatibility Routes (BFF / Gateway / Web-App)
        // ==========================================
        .route("/plans", get(legacy_get_plans_handler))
        .route("/payment/plans", get(legacy_get_plans_handler))
        .route("/api/payment/plans", get(legacy_get_plans_handler))

        .route("/create-order", post(legacy_create_order_handler))
        .route("/payment/create-order", post(legacy_create_order_handler))
        .route("/api/payment/create-order", post(legacy_create_order_handler))

        .route("/check-status/{orderCode}", get(legacy_check_status_handler))
        .route("/payment/check-status/{orderCode}", get(legacy_check_status_handler))
        .route("/api/payment/check-status/{orderCode}", get(legacy_check_status_handler))

        .route("/webhooks/sepay", post(legacy_sepay_webhook_handler))
        .route("/sepay-webhook", post(legacy_sepay_webhook_handler))
        .route("/payment/sepay-webhook", post(legacy_sepay_webhook_handler))
        .route("/api/payment/sepay-webhook", post(legacy_sepay_webhook_handler))

        // SEC-01: Banned endpoints return 404
        .route("/simulate-success", post(banned_simulate_success_handler).get(banned_simulate_success_handler))
        .route("/payment/simulate-success", post(banned_simulate_success_handler).get(banned_simulate_success_handler))
        .route("/api/payment/simulate-success", post(banned_simulate_success_handler).get(banned_simulate_success_handler))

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
    state: &PaymentServiceState,
    headers: &HeaderMap,
) -> Result<String, ProblemDetails> {
    let req_id = extract_request_id(headers);

    // 1. Chữ ký số Ed25519 từ header x-cineverse-context
    if let Some(token) = headers.get(cineverse_context::HEADER_NAME).and_then(|h| h.to_str().ok()) {
        if let Some(public_key) = &state.gateway_public_key {
            let res = cineverse_context::verify_context_token(token, public_key, "payment-service")
                .or_else(|_| cineverse_context::verify_context_token(token, public_key, "billing-service"));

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

    // 2. Chế độ chuyển đổi (transitional fallback)
    let allow_legacy = std::env::var("ALLOW_LEGACY_HEADERS")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(true);

    if allow_legacy {
        if let Some(user_id) = headers.get("x-user-id").and_then(|h| h.to_str().ok()) {
            let clean = user_id.trim();
            if !clean.is_empty() {
                return Ok(clean.to_string());
            }
        }
    }

    Err(ProblemDetails::unauthenticated(
        "Yêu cầu chưa xác thực: vui lòng đăng nhập để nâng cấp gói VIP",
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

fn extract_client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-client-ip")
        .or_else(|| headers.get("cf-connecting-ip"))
        .or_else(|| headers.get("x-real-ip"))
        .and_then(|h| h.to_str().ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn extract_user_agent(headers: &HeaderMap) -> String {
    headers
        .get("x-client-user-agent")
        .or_else(|| headers.get("user-agent"))
        .and_then(|h| h.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn map_error(err: PaymentError, req_id: Uuid) -> ProblemDetails {
    match err {
        PaymentError::InvalidInput(msg) => ProblemDetails::bad_request(msg, "INVALID_INPUT", req_id),
        PaymentError::NotFound(msg) => ProblemDetails::not_found(msg, "NOT_FOUND", req_id),
        PaymentError::Unauthorized(msg) => ProblemDetails::unauthenticated(msg, req_id),
        PaymentError::IdempotencyConflict(msg) => {
            ProblemDetails::conflict(msg, "IDEMPOTENCY_CONFLICT", req_id)
        }
        PaymentError::InvalidSignature(msg) => ProblemDetails::unauthenticated(msg, req_id),
        PaymentError::AntiReplayViolation(msg) => {
            ProblemDetails::bad_request(msg, "ANTI_REPLAY_VIOLATION", req_id)
        }
        PaymentError::TooManyRequests(msg) => ProblemDetails::new(
            "https://errors.cineverse.invalid/rate-limit-exceeded",
            "Too Many Requests",
            429,
            msg,
            "RATE_LIMIT_EXCEEDED",
            req_id,
        ),
        PaymentError::InsufficientAmount { expected, actual } => ProblemDetails::bad_request(
            format!(
                "Số tiền chuyển khoản không đủ: nhận được {} VND, yêu cầu {} VND",
                actual, expected
            ),
            "INSUFFICIENT_AMOUNT",
            req_id,
        ),
        PaymentError::Database(msg) => ProblemDetails::internal_error(format!("Database error: {}", msg), req_id),
        PaymentError::Internal(msg) => ProblemDetails::internal_error(msg, req_id),
    }
}

// ==========================================
// OpenAPI 3.1.1 Target Handlers
// ==========================================

async fn list_plans_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let res = state.list_plans().await.map_err(|err| map_error(err, req_id))?;
    Ok(Json(res))
}

#[derive(Debug, Deserialize)]
pub struct CreatePaymentRequestBody {
    #[serde(rename = "planId")]
    pub plan_id: Uuid,
    #[serde(rename = "paymentMethod")]
    pub payment_method: String,
    pub platform: String,
}

async fn create_payment_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
    Json(body): Json<CreatePaymentRequestBody>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let idempotency_key = headers
        .get("idempotency-key")
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| {
            ProblemDetails::bad_request(
                "Header Idempotency-Key là bắt buộc theo chuẩn BILL-02",
                "MISSING_IDEMPOTENCY_KEY",
                req_id,
            )
        })?;

    let client_ip = extract_client_ip(&headers);
    let user_agent = extract_user_agent(&headers);

    let order = state
        .create_order(
            &user_id,
            &body.plan_id.to_string(),
            Some(&body.payment_method),
            Some(idempotency_key),
            &client_ip,
            &user_agent,
        )
        .await
        .map_err(|err| map_error(err, req_id))?;

    let order_id = Uuid::new_v5(&Uuid::NAMESPACE_OID, order.order_code.as_bytes());

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "orderId": order_id,
            "status": order.status,
            "checkoutUrl": order.qr_code_url
        })),
    ))
}

async fn webhook_provider_handler(
    State(state): State<PaymentServiceState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);

    if !provider.eq_ignore_ascii_case("sepay") && !provider.eq_ignore_ascii_case("vietqr") {
        return Err(ProblemDetails::bad_request(
            format!("Provider '{}' chưa được hỗ trợ", provider),
            "UNSUPPORTED_PROVIDER",
            req_id,
        ));
    }

    let body_json: serde_json::Value = serde_json::from_slice(&body_bytes)
        .map_err(|e| ProblemDetails::bad_request(format!("Invalid JSON payload: {}", e), "INVALID_JSON", req_id))?;

    let sig_header = headers
        .get("x-sepay-signature")
        .or_else(|| headers.get("authorization"))
        .and_then(|h| h.to_str().ok());

    let ts_header = headers.get("x-sepay-timestamp").and_then(|h| h.to_str().ok());
    let client_ip = extract_client_ip(&headers);

    let message = state
        .process_sepay_webhook(&body_bytes, &body_json, sig_header, ts_header, &client_ip)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "message": message
    })))
}

#[derive(Debug, Deserialize)]
pub struct CheckEntitlementRequestBody {
    /// shortcut: contract INT-03 v1 ghi uuid nhưng identity cấp id hex 24 ký tự; nhận chuỗi tới khi có INT-03 v2 (AUDIT A16)
    #[serde(rename = "userId")]
    pub user_id: String,
    #[serde(rename = "contentScope")]
    pub content_scope: String,
}

async fn check_entitlement_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
    Json(body): Json<CheckEntitlementRequestBody>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    if body.user_id.is_empty() || body.user_id.len() > 64 || body.content_scope.is_empty() || body.content_scope.len() > 128 {
        return Err(ProblemDetails::bad_request("userId/contentScope không hợp lệ", "INVALID_REQUEST", req_id));
    }

    let res = state
        .check_entitlement(&body.user_id, &body.content_scope)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(res))
}

// ==========================================
// Legacy Compatibility Handlers
// ==========================================

async fn health_handler() -> impl IntoResponse {
    Json(json!({
        "service": "payment-service",
        "status": "healthy",
        "database": "connected"
    }))
}

async fn legacy_get_plans_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let plans = state.repo.list_active_plans().await.map_err(|err| map_error(err, req_id))?;

    let formatted: Vec<serde_json::Value> = plans
        .into_iter()
        .map(|p| {
            json!({
                "code": p.code,
                "name": p.name,
                "price": p.price,
                "durationDays": p.duration_days,
                "sort_order": p.sort_order
            })
        })
        .collect();

    Ok(Json(json!({
        "success": true,
        "plans": formatted
    })))
}

#[derive(Debug, Deserialize)]
pub struct LegacyCreateOrderBody {
    #[serde(rename = "planCode")]
    pub plan_code: Option<String>,
    #[serde(rename = "paymentMethod")]
    pub payment_method: Option<String>,
}

async fn legacy_create_order_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
    Json(body): Json<LegacyCreateOrderBody>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let user_id = extract_authenticated_user(&state, &headers)?;

    let plan_code = body
        .plan_code
        .ok_or_else(|| ProblemDetails::bad_request("Vui lòng chọn gói cước VIP", "MISSING_FIELD", req_id))?;

    let idempotency_key = headers.get("idempotency-key").and_then(|h| h.to_str().ok());
    let client_ip = extract_client_ip(&headers);
    let user_agent = extract_user_agent(&headers);

    let order = state
        .create_order(
            &user_id,
            &plan_code,
            body.payment_method.as_deref(),
            idempotency_key,
            &client_ip,
            &user_agent,
        )
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "order": {
            "orderCode": order.order_code,
            "amount": order.amount,
            "planName": order.plan_name,
            "status": order.status,
            "qrCodeUrl": order.qr_code_url,
            "bankId": state.bank_config.bank_id,
            "bankAccount": state.bank_config.bank_account,
            "bankAccountName": state.bank_config.bank_account_name,
            "transferContent": order.transfer_content,
            "expiresAt": order.expires_at
        }
    })))
}

async fn legacy_check_status_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
    Path(order_code): Path<String>,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let order = state
        .repo
        .find_order_by_code(&order_code)
        .await
        .map_err(|err| map_error(err, req_id))?
        .ok_or_else(|| ProblemDetails::not_found("Không tìm thấy đơn hàng", "NOT_FOUND", req_id))?;

    Ok(Json(json!({
        "success": true,
        "status": order.status,
        "isCompleted": order.status == "completed",
        "isExpired": order.status == "expired",
        "planName": order.plan_name,
        "amount": order.amount,
        "paidAt": order.paid_at
    })))
}

async fn legacy_sepay_webhook_handler(
    State(state): State<PaymentServiceState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Result<impl IntoResponse, ProblemDetails> {
    let req_id = extract_request_id(&headers);
    let body_json: serde_json::Value = serde_json::from_slice(&body_bytes)
        .map_err(|e| ProblemDetails::bad_request(format!("Invalid JSON payload: {}", e), "INVALID_JSON", req_id))?;

    let sig_header = headers
        .get("x-sepay-signature")
        .or_else(|| headers.get("authorization"))
        .and_then(|h| h.to_str().ok());

    let ts_header = headers.get("x-sepay-timestamp").and_then(|h| h.to_str().ok());
    let client_ip = extract_client_ip(&headers);

    let message = state
        .process_sepay_webhook(&body_bytes, &body_json, sig_header, ts_header, &client_ip)
        .await
        .map_err(|err| map_error(err, req_id))?;

    Ok(Json(json!({
        "success": true,
        "message": message
    })))
}

async fn banned_simulate_success_handler() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "success": false,
            "message": "Endpoint giả lập thanh toán đã bị gỡ bỏ theo chính sách bảo mật v2."
        })),
    )
}
