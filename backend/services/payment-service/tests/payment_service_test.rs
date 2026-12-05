//! # Payment Service Integration Tests
//!
//! Tests BILL-01 (List Plans), BILL-02 (Create Payment & Idempotency Key),
//! BILL-03 (SePay Webhook HMAC Verification, Anti-Replay, Idempotent Deduplication),
//! INT-03 (Check Entitlement), Anti-Fraud Rate Limiting, and SEC-01 Banned Endpoint Protection.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use chrono::Utc;
use hmac::{Hmac, Mac};
use http_body_util::BodyExt;
use payment_service::application::{PaymentRepository, PaymentServiceState};
use payment_service::domain::Order;
use payment_service::infrastructure::InMemoryPaymentRepository;
use payment_service::interfaces::router;
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

fn calculate_hmac(body: &[u8], secret: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

#[tokio::test]
async fn test_bill_01_list_plans() {
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo);
    let app = router(state);

    let req = Request::builder()
        .uri("/api/v1/billing/plans")
        .body(Body::empty())
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let val: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(val["currency"], "VND");
    let plans = val["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 3);
    assert_eq!(plans[0]["name"], "Gói VIP 1 Tháng");
    assert_eq!(plans[0]["amountMinor"], 49000);
    assert_eq!(plans[0]["durationDays"], 30);
    assert!(plans[0]["planId"].is_string());
}

#[tokio::test]
async fn test_bill_02_create_payment_with_idempotency() {
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo);
    let app = router(state);

    let user_id = "user-billing-01";
    let idempotency_key = "idemp-key-order-999";

    // 1. Lấy danh sách gói cước để có planId UUID
    let plans_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/billing/plans")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let plans_bytes = plans_res.into_body().collect().await.unwrap().to_bytes();
    let plans_val: Value = serde_json::from_slice(&plans_bytes).unwrap();
    let plan_id_1 = plans_val["plans"][0]["planId"].as_str().unwrap();
    let plan_id_2 = plans_val["plans"][1]["planId"].as_str().unwrap();

    // 2. Tạo đơn hàng với Idempotency-Key
    let body_1 = json!({
        "planId": plan_id_1,
        "paymentMethod": "vietqr",
        "platform": "web"
    });

    let req_1 = Request::builder()
        .method("POST")
        .uri("/api/v1/billing/orders")
        .header("content-type", "application/json")
        .header("idempotency-key", idempotency_key)
        .header("x-user-id", user_id)
        .body(Body::from(body_1.to_string()))
        .unwrap();

    let res_1 = app.clone().oneshot(req_1).await.unwrap();
    assert_eq!(res_1.status(), StatusCode::CREATED);
    let bytes_1 = res_1.into_body().collect().await.unwrap().to_bytes();
    let json_1: Value = serde_json::from_slice(&bytes_1).unwrap();
    assert_eq!(json_1["status"], "pending");
    let order_id_1 = json_1["orderId"].as_str().unwrap();

    // 3. Replay y hệt Idempotency-Key -> Nhận lại đúng đơn hàng cũ (Idempotent 201/200)
    let req_replay = Request::builder()
        .method("POST")
        .uri("/api/v1/billing/orders")
        .header("content-type", "application/json")
        .header("idempotency-key", idempotency_key)
        .header("x-user-id", user_id)
        .body(Body::from(body_1.to_string()))
        .unwrap();

    let res_replay = app.clone().oneshot(req_replay).await.unwrap();
    assert_eq!(res_replay.status(), StatusCode::CREATED);
    let bytes_replay = res_replay.into_body().collect().await.unwrap().to_bytes();
    let json_replay: Value = serde_json::from_slice(&bytes_replay).unwrap();
    assert_eq!(json_replay["orderId"], order_id_1);

    // 4. Cùng Idempotency-Key nhưng đổi planId -> 409 Conflict
    let body_conflicting = json!({
        "planId": plan_id_2,
        "paymentMethod": "vietqr",
        "platform": "web"
    });

    let req_conflict = Request::builder()
        .method("POST")
        .uri("/api/v1/billing/orders")
        .header("content-type", "application/json")
        .header("idempotency-key", idempotency_key)
        .header("x-user-id", user_id)
        .body(Body::from(body_conflicting.to_string()))
        .unwrap();

    let res_conflict = app.clone().oneshot(req_conflict).await.unwrap();
    assert_eq!(res_conflict.status(), StatusCode::CONFLICT);
    let bytes_conflict = res_conflict.into_body().collect().await.unwrap().to_bytes();
    let json_conflict: Value = serde_json::from_slice(&bytes_conflict).unwrap();
    assert_eq!(json_conflict["code"], "IDEMPOTENCY_CONFLICT");
}

#[tokio::test]
async fn test_bill_03_sepay_webhook_hmac_and_deduplication() {
    let secret = "sepay_super_secret_key_123456";
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo.clone()).with_webhook_secret(secret);
    let app = router(state);

    let user_id = "user-sepay-test";

    // 1. Tạo đơn hàng trước
    let order = repo
        .create_order(Order {
            id: 0,
            order_code: "CVTESTORDER01".to_string(),
            user_id: user_id.to_string(),
            plan_code: "vip_1month".to_string(),
            plan_name: "Gói VIP 1 Tháng".to_string(),
            duration_days: 30,
            amount: 49000,
            payment_method: "vietqr".to_string(),
            status: "pending".to_string(),
            transfer_content: Some("CVTESTORDER01".to_string()),
            qr_code_url: None,
            transaction_id: None,
            paid_at: None,
            expires_at: None,
            idempotency_key: None,
            created_at: Utc::now(),
            ip_address: Some("127.0.0.1".to_string()),
            user_agent: Some("test-agent".to_string()),
        })
        .await
        .unwrap();

    assert_eq!(order.order_code, "CVTESTORDER01");

    // 2. Tạo payload SePay Webhook
    let transaction_id = "TRANS_SEPAY_999888";
    let webhook_body = json!({
        "id": transaction_id,
        "content": "Thanh toan CVTESTORDER01",
        "transferAmount": 49000,
        "gateway": "MBBank"
    });
    let raw_bytes = webhook_body.to_string().into_bytes();

    let now_ts = Utc::now().timestamp();
    let valid_sig = calculate_hmac(&raw_bytes, secret);

    // 3. Gửi Webhook hợp lệ -> 200 OK
    let req_webhook = Request::builder()
        .method("POST")
        .uri("/webhooks/v1/payments/sepay")
        .header("content-type", "application/json")
        .header("x-sepay-signature", &valid_sig)
        .header("x-sepay-timestamp", now_ts.to_string())
        .body(Body::from(raw_bytes.clone()))
        .unwrap();

    let res_webhook = app.clone().oneshot(req_webhook).await.unwrap();
    assert_eq!(res_webhook.status(), StatusCode::OK);

    // Kiểm tra đơn hàng đã đổi status thành completed
    let updated_order = repo.find_order_by_code("CVTESTORDER01").await.unwrap().unwrap();
    assert_eq!(updated_order.status, "completed");
    assert_eq!(updated_order.transaction_id.as_deref(), Some(transaction_id));

    // Kiểm tra user đã được cấp VIP entitlement
    let ent = repo.get_user_entitlement(user_id).await.unwrap().unwrap();
    assert!(ent.is_vip);
    assert!(ent.vip_expires_at.unwrap() > Utc::now());

    // 4. Replay lại đúng Webhook (cùng transaction_id) -> Idempotent 200 OK
    let req_replay = Request::builder()
        .method("POST")
        .uri("/webhooks/v1/payments/sepay")
        .header("content-type", "application/json")
        .header("x-sepay-signature", &valid_sig)
        .header("x-sepay-timestamp", now_ts.to_string())
        .body(Body::from(raw_bytes.clone()))
        .unwrap();

    let res_replay = app.clone().oneshot(req_replay).await.unwrap();
    assert_eq!(res_replay.status(), StatusCode::OK);

    // 5. Chữ ký HMAC sai -> 401 Unauthorized
    let req_bad_sig = Request::builder()
        .method("POST")
        .uri("/webhooks/v1/payments/sepay")
        .header("content-type", "application/json")
        .header("x-sepay-signature", "wrong_signature_hex_1234")
        .header("x-sepay-timestamp", now_ts.to_string())
        .body(Body::from(raw_bytes.clone()))
        .unwrap();

    let res_bad_sig = app.clone().oneshot(req_bad_sig).await.unwrap();
    assert_eq!(res_bad_sig.status(), StatusCode::UNAUTHORIZED);

    // 6. Timestamp quá cũ (lệch > 300s) -> 400 Bad Request
    let req_expired_ts = Request::builder()
        .method("POST")
        .uri("/webhooks/v1/payments/sepay")
        .header("content-type", "application/json")
        .header("x-sepay-signature", &valid_sig)
        .header("x-sepay-timestamp", (now_ts - 500).to_string())
        .body(Body::from(raw_bytes.clone()))
        .unwrap();

    let res_expired_ts = app.clone().oneshot(req_expired_ts).await.unwrap();
    assert_eq!(res_expired_ts.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_int_03_check_entitlement() {
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo.clone());
    let app = router(state);

    let user_vip_uuid = Uuid::new_v5(&Uuid::NAMESPACE_OID, b"user-vip-active");
    let user_free_uuid = Uuid::new_v5(&Uuid::NAMESPACE_OID, b"user-free-tier");

    // 1. Cấp VIP cho user_vip
    let order = repo
        .create_order(Order {
            id: 0,
            order_code: "CVORDERVIP".to_string(),
            user_id: user_vip_uuid.to_string(),
            plan_code: "vip_1month".to_string(),
            plan_name: "Gói VIP 1 Tháng".to_string(),
            duration_days: 30,
            amount: 49000,
            payment_method: "vietqr".to_string(),
            status: "pending".to_string(),
            transfer_content: Some("CVORDERVIP".to_string()),
            qr_code_url: None,
            transaction_id: None,
            paid_at: None,
            expires_at: None,
            idempotency_key: None,
            created_at: Utc::now(),
            ip_address: None,
            user_agent: None,
        })
        .await
        .unwrap();

    repo.complete_order_and_grant_entitlement(&order, "TX_123", &json!({}), "127.0.0.1")
        .await
        .unwrap();

    // 2. Check VIP user qua INT-03 -> allowed = true
    let body_vip = json!({
        "userId": user_vip_uuid,
        "contentScope": "catalog:vip"
    });

    let req_vip = Request::builder()
        .method("POST")
        .uri("/internal/v1/billing/entitlement-decisions")
        .header("content-type", "application/json")
        .body(Body::from(body_vip.to_string()))
        .unwrap();

    let res_vip = app.clone().oneshot(req_vip).await.unwrap();
    assert_eq!(res_vip.status(), StatusCode::OK);
    let bytes_vip = res_vip.into_body().collect().await.unwrap().to_bytes();
    let json_vip: Value = serde_json::from_slice(&bytes_vip).unwrap();
    assert_eq!(json_vip["allowed"], true);
    assert_eq!(json_vip["reasonCode"], "VIP_SUBSCRIPTION_ACTIVE");

    // 3. User free qua INT-03 -> allowed = false
    let body_free = json!({
        "userId": user_free_uuid,
        "contentScope": "catalog:vip"
    });

    let req_free = Request::builder()
        .method("POST")
        .uri("/internal/v1/billing/entitlement-decisions")
        .header("content-type", "application/json")
        .body(Body::from(body_free.to_string()))
        .unwrap();

    let res_free = app.clone().oneshot(req_free).await.unwrap();
    assert_eq!(res_free.status(), StatusCode::OK);
    let bytes_free = res_free.into_body().collect().await.unwrap().to_bytes();
    let json_free: Value = serde_json::from_slice(&bytes_free).unwrap();
    assert_eq!(json_free["allowed"], false);
    assert_eq!(json_free["reasonCode"], "NO_ACTIVE_SUBSCRIPTION");
}

#[tokio::test]
async fn test_sec_01_banned_endpoints() {
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo);
    let app = router(state);

    // SEC-01: simulate-success phải bị từ chối 404
    let req_sim = Request::builder()
        .method("POST")
        .uri("/api/payment/simulate-success")
        .body(Body::empty())
        .unwrap();

    let res_sim = app.oneshot(req_sim).await.unwrap();
    assert_eq!(res_sim.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_legacy_backward_compatibility() {
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo);
    let app = router(state);

    let user_id = "user-legacy-pay";

    // 1. Health check
    let res_health = app
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res_health.status(), StatusCode::OK);

    // 2. GET /plans
    let res_plans = app
        .clone()
        .oneshot(Request::builder().uri("/plans").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res_plans.status(), StatusCode::OK);
    let bytes_plans = res_plans.into_body().collect().await.unwrap().to_bytes();
    let json_plans: Value = serde_json::from_slice(&bytes_plans).unwrap();
    assert_eq!(json_plans["success"], true);

    // 3. POST /create-order
    let body_order = json!({
        "planCode": "vip_1month",
        "paymentMethod": "vietqr"
    });
    let res_order = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/create-order")
                .header("content-type", "application/json")
                .header("x-user-id", user_id)
                .body(Body::from(body_order.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res_order.status(), StatusCode::OK);
    let bytes_order = res_order.into_body().collect().await.unwrap().to_bytes();
    let json_order: Value = serde_json::from_slice(&bytes_order).unwrap();
    assert_eq!(json_order["success"], true);
    let order_code = json_order["order"]["orderCode"].as_str().unwrap();

    // 4. GET /check-status/{orderCode}
    let res_status = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/check-status/{}", order_code))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_status.status(), StatusCode::OK);
    let bytes_status = res_status.into_body().collect().await.unwrap().to_bytes();
    let json_status: Value = serde_json::from_slice(&bytes_status).unwrap();
    assert_eq!(json_status["status"], "pending");
    assert_eq!(json_status["isCompleted"], false);
}

#[tokio::test]
async fn test_bill_03_webhook_rejected_when_secret_missing() {
    // Fail-closed: thiếu SEPAY_WEBHOOK_SECRET thì webhook không chữ ký không được cấp VIP.
    let repo = Arc::new(InMemoryPaymentRepository::new());
    let state = PaymentServiceState::new(repo).with_webhook_secret("");
    let res = state
        .process_sepay_webhook(b"{}", &json!({"content": "CVX", "transferAmount": 49000}), None, None, "127.0.0.1")
        .await;
    assert!(res.is_err());
}

#[tokio::test]
async fn test_int_03_accepts_identity_hex_user_id() {
    // identity cấp id hex 24 ký tự; trước đây body yêu cầu UUID nên playback luôn nhận 422 và VIP không bao giờ được xem full
    let app = router(PaymentServiceState::new(Arc::new(InMemoryPaymentRepository::new())));
    let req = Request::builder()
        .method("POST")
        .uri("/internal/v1/billing/entitlement-decisions")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "userId": "e5a937c39d9e4c28b459249e", "contentScope": "vip_playback" }).to_string()))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["allowed"], false);
    assert_eq!(body["reasonCode"], "NO_ACTIVE_SUBSCRIPTION");
}
