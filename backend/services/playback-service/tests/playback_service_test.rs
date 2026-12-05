//! # Playback Service Integration & Contract Tests
//!
//! Validates:
//! 1. PLAY-01: CreatePlaybackSession contract, quality fallback & idempotency replay / conflict (409).
//! 2. INT-05: SignManifest HMAC URL generation.
//! 3. Legacy compatibility: /api/playback/authorize, /token/verify/:token, and /entitlement.
//! 4. Health and liveness probes.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use playback_service::application::PlaybackServiceState;
use playback_service::domain::{MovieEpisodeInfo, MovieServerInfo, MovieSourceInfo, PlaybackEntitlement};
use playback_service::infrastructure::InMemoryPlaybackRepository;
use playback_service::interfaces;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

fn setup_test_app() -> (axum::Router, Arc<InMemoryPlaybackRepository>) {
    let vip_movie = MovieSourceInfo {
        id: "mov_vip_001".to_string(),
        title: "Inception 4K VIP".to_string(),
        is_published: true,
        is_vip: true,
        servers: vec![MovieServerInfo {
            server_name: "VIP Server 1".to_string(),
            server_data: vec![MovieEpisodeInfo {
                name: "Full".to_string(),
                slug: "full".to_string(),
                filename: None,
                link_embed: None,
                link_m3u8: Some("https://stream.cineverse.invalid/hls/mov_vip_001.m3u8".to_string()),
            }],
        }],
    };

    let free_movie = MovieSourceInfo {
        id: "mov_free_001".to_string(),
        title: "The Social Network (Free)".to_string(),
        is_published: true,
        is_vip: false,
        servers: vec![MovieServerInfo {
            server_name: "Free Server".to_string(),
            server_data: vec![MovieEpisodeInfo {
                name: "Full".to_string(),
                slug: "full".to_string(),
                filename: None,
                link_embed: None,
                link_m3u8: Some("https://stream.cineverse.invalid/hls/mov_free_001.m3u8".to_string()),
            }],
        }],
    };

    let vip_ent = PlaybackEntitlement {
        user_id: "user_vip_123".to_string(),
        is_vip: true,
        vip_expires_at: Some(Utc::now() + Duration::days(30)),
        vip_plan: Some("VIP_1_MONTH".to_string()),
    };

    let repo = Arc::new(
        InMemoryPlaybackRepository::new()
            .with_movie(vip_movie)
            .with_movie(free_movie)
            .with_entitlement(vip_ent),
    );

    let state = PlaybackServiceState::new(repo.clone());
    let router = interfaces::router(state);

    (router, repo)
}

#[tokio::test]
async fn test_play_01_create_playback_session_success() {
    let (app, _) = setup_test_app();
    let episode_id = Uuid::new_v4();

    let payload = json!({
        "episodeId": episode_id,
        "deviceId": "web-chrome-desktop-01",
        "preferredQuality": "1080p"
    });

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/playback/sessions")
        .header("content-type", "application/json")
        .header("idempotency-key", "IDEM_PLAY_001")
        .header("x-user-id", "user_vip_123")
        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert!(json.get("sessionId").is_some());
    let manifest_url = json["manifestUrl"].as_str().unwrap();
    assert!(manifest_url.starts_with("https://stream.cineverse.invalid/hls/"));
    assert!(json.get("expiresAt").is_some());
    let qualities = json["availableQualities"].as_array().unwrap();
    assert!(qualities.iter().any(|q| q == "1080p"));
}

#[tokio::test]
async fn test_play_01_idempotency_replay_and_conflict() {
    let (app, _) = setup_test_app();
    let episode_id = Uuid::new_v4();

    let payload_1 = json!({
        "episodeId": episode_id,
        "deviceId": "device-mobile-ios",
        "preferredQuality": "720p"
    });

    // Request 1: Original Create
    let req1 = Request::builder()
        .method("POST")
        .uri("/api/v1/playback/sessions")
        .header("content-type", "application/json")
        .header("idempotency-key", "IDEM_SHARED_KEY")
        .body(Body::from(serde_json::to_vec(&payload_1).unwrap()))
        .unwrap();

    let res1 = app.clone().oneshot(req1).await.unwrap();
    assert_eq!(res1.status(), StatusCode::CREATED);
    let body1 = res1.into_body().collect().await.unwrap().to_bytes();
    let json1: Value = serde_json::from_slice(&body1).unwrap();
    let session_id_1 = json1["sessionId"].as_str().unwrap();

    // Request 2: Exact Replay with Same Idempotency-Key
    let req2 = Request::builder()
        .method("POST")
        .uri("/api/v1/playback/sessions")
        .header("content-type", "application/json")
        .header("idempotency-key", "IDEM_SHARED_KEY")
        .body(Body::from(serde_json::to_vec(&payload_1).unwrap()))
        .unwrap();

    let res2 = app.clone().oneshot(req2).await.unwrap();
    assert_eq!(res2.status(), StatusCode::CREATED);
    let body2 = res2.into_body().collect().await.unwrap().to_bytes();
    let json2: Value = serde_json::from_slice(&body2).unwrap();
    assert_eq!(json2["sessionId"].as_str().unwrap(), session_id_1);

    // Request 3: Conflict with Same Idempotency-Key but Different Payload
    let payload_conflict = json!({
        "episodeId": Uuid::new_v4(), // Different episode
        "deviceId": "device-other",
        "preferredQuality": "480p"
    });

    let req3 = Request::builder()
        .method("POST")
        .uri("/api/v1/playback/sessions")
        .header("content-type", "application/json")
        .header("idempotency-key", "IDEM_SHARED_KEY")
        .body(Body::from(serde_json::to_vec(&payload_conflict).unwrap()))
        .unwrap();

    let res3 = app.oneshot(req3).await.unwrap();
    assert_eq!(res3.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_play_01_quality_fallback_for_non_vip() {
    let (app, _) = setup_test_app();
    let episode_id = Uuid::new_v4();

    // Guest / Non-VIP requests 2160p
    let payload = json!({
        "episodeId": episode_id,
        "deviceId": "free-user-tv",
        "preferredQuality": "2160p"
    });

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/playback/sessions")
        .header("content-type", "application/json")
        .header("idempotency-key", "IDEM_FREE_USER_01")
        .header("x-user-id", "user_free_999")
        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();

    let manifest_url = json["manifestUrl"].as_str().unwrap();
    // Quality should fallback to 720p in manifest URL
    assert!(manifest_url.contains("quality=720p"));
    let qualities = json["availableQualities"].as_array().unwrap();
    assert_eq!(qualities.len(), 2);
    assert!(!qualities.iter().any(|q| q == "1080p" || q == "2160p"));
}

#[tokio::test]
async fn test_int_05_sign_manifest() {
    let (app, _) = setup_test_app();
    let session_id = Uuid::new_v4();
    let max_exp = Utc::now() + Duration::hours(2);

    let payload = json!({
        "sessionId": session_id,
        "sourceRef": "hls/asset-episode-99.m3u8",
        "maxExpiresAt": max_exp.to_rfc3339()
    });

    let req = Request::builder()
        .method("POST")
        .uri("/internal/v1/storage/manifests")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();

    let manifest_url = json["manifestUrl"].as_str().unwrap();
    assert!(manifest_url.starts_with("https://stream.cineverse.invalid/assets/hls/asset-episode-99.m3u8"));
    assert!(manifest_url.contains("sig="));
}

#[tokio::test]
async fn test_legacy_authorize_and_token_verification() {
    let (app, _) = setup_test_app();

    // 1. Authorize playback for Free movie
    let auth_payload = json!({
        "movieId": "mov_free_001",
        "episodeSlug": "full",
        "serverIndex": 0
    });

    let req = Request::builder()
        .method("POST")
        .uri("/api/playback/authorize")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&auth_payload).unwrap()))
        .unwrap();

    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["success"], true);
    assert_eq!(json["movieId"], "mov_free_001");
    let token = json["playbackToken"].as_str().unwrap();
    assert!(!token.is_empty());

    // 2. Verify issued token
    let req_verify = Request::builder()
        .method("GET")
        .uri(format!("/api/playback/token/verify/{}", token))
        .body(Body::empty())
        .unwrap();

    let res_verify = app.oneshot(req_verify).await.unwrap();
    assert_eq!(res_verify.status(), StatusCode::OK);

    let verify_body = res_verify.into_body().collect().await.unwrap().to_bytes();
    let verify_json: Value = serde_json::from_slice(&verify_body).unwrap();
    assert_eq!(verify_json["valid"], true);
    assert_eq!(verify_json["payload"]["movieId"], "mov_free_001");
}

#[tokio::test]
async fn test_legacy_entitlement_lookup() {
    let (app, _) = setup_test_app();

    // IDOR: ?userId= của client không được dùng để tra entitlement người khác
    let req_idor = Request::builder()
        .method("GET")
        .uri("/api/playback/entitlement?userId=user_vip_123")
        .body(Body::empty())
        .unwrap();
    let res_idor = app.clone().oneshot(req_idor).await.unwrap();
    let body_idor = res_idor.into_body().collect().await.unwrap().to_bytes();
    let json_idor: Value = serde_json::from_slice(&body_idor).unwrap();
    assert_ne!(json_idor["isVip"], true);

    // VIP user lookup (user đã xác thực qua gateway)
    let req_vip = Request::builder()
        .method("GET")
        .uri("/api/playback/entitlement")
        .header("x-user-id", "user_vip_123")
        .body(Body::empty())
        .unwrap();

    let res_vip = app.clone().oneshot(req_vip).await.unwrap();
    assert_eq!(res_vip.status(), StatusCode::OK);

    let body = res_vip.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["isVip"], true);
    assert_eq!(json["vipPlan"], "VIP_1_MONTH");

    // Anonymous guest lookup
    let req_guest = Request::builder()
        .method("GET")
        .uri("/api/playback/entitlement")
        .body(Body::empty())
        .unwrap();

    let res_guest = app.oneshot(req_guest).await.unwrap();
    assert_eq!(res_guest.status(), StatusCode::OK);

    let body_guest = res_guest.into_body().collect().await.unwrap().to_bytes();
    let json_guest: Value = serde_json::from_slice(&body_guest).unwrap();
    assert_eq!(json_guest["isVip"], false);
}

#[tokio::test]
async fn test_health_check() {
    let (app, _) = setup_test_app();

    let req = Request::builder()
        .method("GET")
        .uri("/healthz")
        .body(Body::empty())
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "healthy");
    assert_eq!(json["service"], "playback-service");
}
