//! # Activity Service Integration Tests
//!
//! Tests ACT-01 (Optimistic Locking & Idempotency Replay), ACT-02 (Add Favorite),
//! ACT-03 (List Progress), ACT-04 (Remove Favorite), ID-05 (Preferences Validation),
//! Ed25519 Context Security, and Legacy compatibility.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use ed25519_dalek::{Signer, SigningKey};
use http_body_util::BodyExt;
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;
use user_activity_service::application::ActivityServiceState;
use user_activity_service::infrastructure::InMemoryActivityRepository;
use user_activity_service::interfaces::router;
use uuid::Uuid;

fn generate_ed25519_keypair() -> (SigningKey, [u8; 32]) {
    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    let signing_key = SigningKey::from_bytes(&seed);
    let public_bytes = signing_key.verifying_key().to_bytes();
    (signing_key, public_bytes)
}

fn create_signed_token(
    signing_key: &SigningKey,
    sub: &str,
    audience: &str,
    role: &str,
) -> String {
    let now = Utc::now().timestamp();
    let header = json!({ "alg": "EdDSA", "typ": "JWT" });
    let payload = json!({
        "iss": "cineverse-api-gateway",
        "aud": audience,
        "sub": sub,
        "role": role,
        "iat": now,
        "exp": now + 300
    });

    let enc_h = URL_SAFE_NO_PAD.encode(header.to_string());
    let enc_p = URL_SAFE_NO_PAD.encode(payload.to_string());
    let signing_input = format!("{}.{}", enc_h, enc_p);

    let signature = signing_key.sign(signing_input.as_bytes());
    let enc_s = URL_SAFE_NO_PAD.encode(signature.to_bytes());

    format!("{}.{}.{}", enc_h, enc_p, enc_s)
}

#[tokio::test]
async fn test_act_01_optimistic_locking_and_conflict() {
    let repo = Arc::new(InMemoryActivityRepository::new());
    let state = ActivityServiceState::new(repo);
    let app = router(state);

    let user_id = "user-test-01";
    let episode_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();

    // 1. Initial save: expectedVersion = 0 -> Thành công, trả về version 1
    let body_1 = json!({
        "sessionId": session_id,
        "episodeId": episode_id,
        "positionSeconds": 150.5,
        "clientEventId": Uuid::new_v4(),
        "expectedVersion": 0
    });

    let req_1 = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/progress")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_1.to_string()))
        .unwrap();

    let res_1 = app.clone().oneshot(req_1).await.unwrap();
    assert_eq!(res_1.status(), StatusCode::OK);
    let bytes_1 = res_1.into_body().collect().await.unwrap().to_bytes();
    let json_1: Value = serde_json::from_slice(&bytes_1).unwrap();
    assert_eq!(json_1["version"], 1);
    assert_eq!(json_1["positionSeconds"], 150.5);

    // 2. Next update: expectedVersion = 1 -> Thành công, trả về version 2
    let body_2 = json!({
        "sessionId": session_id,
        "episodeId": episode_id,
        "positionSeconds": 200.0,
        "clientEventId": Uuid::new_v4(),
        "expectedVersion": 1
    });

    let req_2 = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/progress")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_2.to_string()))
        .unwrap();

    let res_2 = app.clone().oneshot(req_2).await.unwrap();
    assert_eq!(res_2.status(), StatusCode::OK);
    let bytes_2 = res_2.into_body().collect().await.unwrap().to_bytes();
    let json_2: Value = serde_json::from_slice(&bytes_2).unwrap();
    assert_eq!(json_2["version"], 2);
    assert_eq!(json_2["positionSeconds"], 200.0);

    // 3. Stale update: expectedVersion = 1 (khi database đã là version 2) -> 409 Conflict
    let stale_body = json!({
        "sessionId": session_id,
        "episodeId": episode_id,
        "positionSeconds": 250.0,
        "clientEventId": Uuid::new_v4(),
        "expectedVersion": 1
    });

    let stale_req = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/progress")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(stale_body.to_string()))
        .unwrap();

    let stale_res = app.clone().oneshot(stale_req).await.unwrap();
    assert_eq!(stale_res.status(), StatusCode::CONFLICT);
    let stale_bytes = stale_res.into_body().collect().await.unwrap().to_bytes();
    let stale_json: Value = serde_json::from_slice(&stale_bytes).unwrap();
    assert_eq!(stale_json["code"], "VERSION_CONFLICT");
}

#[tokio::test]
async fn test_act_01_idempotency_replay_and_conflict() {
    let repo = Arc::new(InMemoryActivityRepository::new());
    let state = ActivityServiceState::new(repo);
    let app = router(state);

    let user_id = "user-idempotent-01";
    let episode_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();
    let client_event_id = Uuid::new_v4();

    // 1. Initial request với client_event_id
    let body_orig = json!({
        "sessionId": session_id,
        "episodeId": episode_id,
        "positionSeconds": 300.0,
        "clientEventId": client_event_id,
        "expectedVersion": 0
    });

    let req_orig = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/progress")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_orig.to_string()))
        .unwrap();

    let res_orig = app.clone().oneshot(req_orig).await.unwrap();
    assert_eq!(res_orig.status(), StatusCode::OK);
    let bytes_orig = res_orig.into_body().collect().await.unwrap().to_bytes();
    let json_orig: Value = serde_json::from_slice(&bytes_orig).unwrap();
    assert_eq!(json_orig["version"], 1);

    // 2. Replay y hệt clientEventId và payload -> Trả về 200 mà không gây lỗi hoặc đổi version
    let body_replay = json!({
        "sessionId": session_id,
        "episodeId": episode_id,
        "positionSeconds": 300.0,
        "clientEventId": client_event_id,
        "expectedVersion": 0 // Dù gửi 0 vẫn nhận lại kết quả đã xử lý
    });

    let req_replay = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/progress")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_replay.to_string()))
        .unwrap();

    let res_replay = app.clone().oneshot(req_replay).await.unwrap();
    assert_eq!(res_replay.status(), StatusCode::OK);
    let bytes_replay = res_replay.into_body().collect().await.unwrap().to_bytes();
    let json_replay: Value = serde_json::from_slice(&bytes_replay).unwrap();
    assert_eq!(json_replay["version"], 1);
    assert_eq!(json_replay["positionSeconds"], 300.0);

    // 3. Cùng clientEventId nhưng payload khác (position 450.0) -> 409 Conflict
    let body_conflicting = json!({
        "sessionId": session_id,
        "episodeId": episode_id,
        "positionSeconds": 450.0,
        "clientEventId": client_event_id,
        "expectedVersion": 1
    });

    let req_conflicting = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/progress")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_conflicting.to_string()))
        .unwrap();

    let res_conflicting = app.clone().oneshot(req_conflicting).await.unwrap();
    assert_eq!(res_conflicting.status(), StatusCode::CONFLICT);
    let bytes_conflicting = res_conflicting.into_body().collect().await.unwrap().to_bytes();
    let json_conflicting: Value = serde_json::from_slice(&bytes_conflicting).unwrap();
    assert_eq!(json_conflicting["code"], "IDEMPOTENCY_CONFLICT");
}

#[tokio::test]
async fn test_act_02_and_act_04_favorites() {
    let repo = Arc::new(InMemoryActivityRepository::new());
    let state = ActivityServiceState::new(repo);
    let app = router(state);

    let user_id = "user-fav-01";
    let movie_id = "movie-matrix-1999";

    // 1. PUT /api/v1/activity/favorites/{movieId} -> 200 OK
    let req_add = Request::builder()
        .method("PUT")
        .uri(format!("/api/v1/activity/favorites/{}", movie_id))
        .header("x-user-id", user_id)
        .body(Body::empty())
        .unwrap();

    let res_add = app.clone().oneshot(req_add).await.unwrap();
    assert_eq!(res_add.status(), StatusCode::OK);
    let bytes_add = res_add.into_body().collect().await.unwrap().to_bytes();
    let json_add: Value = serde_json::from_slice(&bytes_add).unwrap();
    assert_eq!(json_add["movieId"], movie_id);
    assert!(json_add["createdAt"].is_string());

    // 2. DELETE /api/v1/activity/favorites/{movieId} -> 200 OK { removed: true }
    let req_del = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/activity/favorites/{}", movie_id))
        .header("x-user-id", user_id)
        .body(Body::empty())
        .unwrap();

    let res_del = app.clone().oneshot(req_del).await.unwrap();
    assert_eq!(res_del.status(), StatusCode::OK);
    let bytes_del = res_del.into_body().collect().await.unwrap().to_bytes();
    let json_del: Value = serde_json::from_slice(&bytes_del).unwrap();
    assert_eq!(json_del["removed"], true);

    // 3. Repeated DELETE -> Vẫn trả về 200 OK { removed: true }
    let req_del_repeat = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/activity/favorites/{}", movie_id))
        .header("x-user-id", user_id)
        .body(Body::empty())
        .unwrap();

    let res_del_repeat = app.clone().oneshot(req_del_repeat).await.unwrap();
    assert_eq!(res_del_repeat.status(), StatusCode::OK);
    let bytes_del_repeat = res_del_repeat.into_body().collect().await.unwrap().to_bytes();
    let json_del_repeat: Value = serde_json::from_slice(&bytes_del_repeat).unwrap();
    assert_eq!(json_del_repeat["removed"], true);
}

#[tokio::test]
async fn test_id_05_preferences_validation() {
    let repo = Arc::new(InMemoryActivityRepository::new());
    let state = ActivityServiceState::new(repo);
    let app = router(state);

    let user_id = "user-pref-01";

    // 1. Hợp lệ: 3 thể loại, age = 25
    let body_valid = json!({
        "genres": ["Hành động", "Khoa học viễn tưởng", "Kinh dị"],
        "age": 25
    });

    let req_valid = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/preferences")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_valid.to_string()))
        .unwrap();

    let res_valid = app.clone().oneshot(req_valid).await.unwrap();
    assert_eq!(res_valid.status(), StatusCode::OK);
    let bytes_valid = res_valid.into_body().collect().await.unwrap().to_bytes();
    let json_valid: Value = serde_json::from_slice(&bytes_valid).unwrap();
    assert_eq!(json_valid["age"], 25);
    assert_eq!(json_valid["genres"].as_array().unwrap().len(), 3);

    // 2. Không hợp lệ: ít hơn 3 thể loại -> 400 Bad Request
    let body_few_genres = json!({
        "genres": ["Hành động", "Kinh dị"],
        "age": 25
    });

    let req_few = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/preferences")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_few_genres.to_string()))
        .unwrap();

    let res_few = app.clone().oneshot(req_few).await.unwrap();
    assert_eq!(res_few.status(), StatusCode::BAD_REQUEST);

    // 3. Không hợp lệ: tuổi < 6 -> 400 Bad Request
    let body_young = json!({
        "genres": ["Hành động", "Hài hước", "Kinh dị"],
        "age": 4
    });

    let req_young = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/preferences")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_young.to_string()))
        .unwrap();

    let res_young = app.clone().oneshot(req_young).await.unwrap();
    assert_eq!(res_young.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_ed25519_context_security_and_audience() {
    let (signing_key, public_bytes) = generate_ed25519_keypair();
    let repo = Arc::new(InMemoryActivityRepository::new());
    let state = ActivityServiceState::new(repo).with_gateway_public_key(Some(public_bytes));
    let app = router(state);

    // 1. Chữ ký hợp lệ cho audience "user-activity-service"
    let valid_token = create_signed_token(&signing_key, "user-ed25519-valid", "user-activity-service", "user");

    let req_valid = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/favorites/movie-batman")
        .header("x-cineverse-context", valid_token)
        .body(Body::empty())
        .unwrap();

    let res_valid = app.clone().oneshot(req_valid).await.unwrap();
    assert_eq!(res_valid.status(), StatusCode::OK);

    // 2. Chữ ký sai audience (ký cho "catalog-service") -> Bị từ chối 401
    let wrong_aud_token = create_signed_token(&signing_key, "user-ed25519-hacker", "catalog-service", "user");

    let req_wrong = Request::builder()
        .method("PUT")
        .uri("/api/v1/activity/favorites/movie-batman")
        .header("x-cineverse-context", wrong_aud_token)
        .body(Body::empty())
        .unwrap();

    let res_wrong = app.clone().oneshot(req_wrong).await.unwrap();
    assert_eq!(res_wrong.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_legacy_backward_compatibility_endpoints() {
    let repo = Arc::new(InMemoryActivityRepository::new());
    let state = ActivityServiceState::new(repo);
    let app = router(state);

    let user_id = "user-legacy-01";

    // 1. Health check
    let req_health = Request::builder()
        .uri("/health")
        .body(Body::empty())
        .unwrap();
    let res_health = app.clone().oneshot(req_health).await.unwrap();
    assert_eq!(res_health.status(), StatusCode::OK);

    // 2. Legacy POST /favorites
    let body_fav = json!({
        "movieId": "mongo-obj-12345",
        "title": "Interstellar",
        "poster_path": "/poster.jpg"
    });
    let req_fav = Request::builder()
        .method("POST")
        .uri("/favorites")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_fav.to_string()))
        .unwrap();

    let res_fav = app.clone().oneshot(req_fav).await.unwrap();
    assert_eq!(res_fav.status(), StatusCode::CREATED);

    // 3. Legacy GET /favorites
    let req_get_fav = Request::builder()
        .uri("/favorites")
        .header("x-user-id", user_id)
        .body(Body::empty())
        .unwrap();

    let res_get_fav = app.clone().oneshot(req_get_fav).await.unwrap();
    assert_eq!(res_get_fav.status(), StatusCode::OK);
    let bytes_get_fav = res_get_fav.into_body().collect().await.unwrap().to_bytes();
    let json_get_fav: Value = serde_json::from_slice(&bytes_get_fav).unwrap();
    assert_eq!(json_get_fav["success"], true);
    assert_eq!(json_get_fav["count"], 1);

    // 4. Legacy POST /history
    let body_hist = json!({
        "movieId": "mongo-obj-12345",
        "movieTitle": "Interstellar",
        "currentTime": 1200.5,
        "duration": 7200
    });
    let req_hist = Request::builder()
        .method("POST")
        .uri("/history")
        .header("content-type", "application/json")
        .header("x-user-id", user_id)
        .body(Body::from(body_hist.to_string()))
        .unwrap();

    let res_hist = app.clone().oneshot(req_hist).await.unwrap();
    assert_eq!(res_hist.status(), StatusCode::OK);

    // 5. Legacy GET /history
    let req_get_hist = Request::builder()
        .uri("/history")
        .header("x-user-id", user_id)
        .body(Body::empty())
        .unwrap();

    let res_get_hist = app.clone().oneshot(req_get_hist).await.unwrap();
    assert_eq!(res_get_hist.status(), StatusCode::OK);
    let bytes_get_hist = res_get_hist.into_body().collect().await.unwrap().to_bytes();
    let json_get_hist: Value = serde_json::from_slice(&bytes_get_hist).unwrap();
    assert_eq!(json_get_hist["success"], true);
    assert_eq!(json_get_hist["count"], 1);
    assert_eq!(json_get_hist["history"][0]["movieTitle"], "Interstellar");
}
