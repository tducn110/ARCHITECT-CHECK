use async_trait::async_trait;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use catalog_service::application::{CatalogServiceState, MovieRepository};
use catalog_service::domain::{
    CatalogError, EpisodeEntity, MovieEntity, MovieStatus, StreamSourceEntity, SubtitleEntity,
};
use catalog_service::interfaces::router;
use chrono::Utc;
use ed25519_dalek::{Signer, SigningKey};
use rand::rngs::OsRng;
use rand::RngCore;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

struct MockMovieRepo {
    draft_movie: MovieEntity,
}

#[async_trait]
impl MovieRepository for MockMovieRepo {
    async fn find_by_id(&self, _id: Uuid) -> Result<Option<MovieEntity>, CatalogError> {
        Ok(Some(self.draft_movie.clone()))
    }

    async fn find_by_slug_or_legacy(&self, identifier: &str) -> Result<Option<MovieEntity>, CatalogError> {
        if identifier == self.draft_movie.slug {
            Ok(Some(self.draft_movie.clone()))
        } else {
            Ok(None)
        }
    }

    async fn list_published(&self, _limit: u32, _offset: u32) -> Result<(Vec<MovieEntity>, i64), CatalogError> {
        Ok((vec![], 0))
    }

    async fn list_filtered(
        &self,
        _limit: u32,
        _offset: u32,
        _genre: Option<&str>,
        _year: Option<i32>,
    ) -> Result<(Vec<MovieEntity>, i64), CatalogError> {
        Ok((vec![], 0))
    }

    async fn search(&self, _query: &str, _limit: u32, _offset: u32) -> Result<(Vec<MovieEntity>, i64), CatalogError> {
        Ok((vec![], 0))
    }

    async fn find_episodes_by_movie_id(&self, _movie_id: Uuid) -> Result<Vec<EpisodeEntity>, CatalogError> {
        Ok(vec![])
    }

    async fn find_episode_by_id(&self, _episode_id: Uuid) -> Result<Option<EpisodeEntity>, CatalogError> {
        Ok(None)
    }

    async fn find_sources_by_episode_id(&self, _episode_id: Uuid) -> Result<Vec<StreamSourceEntity>, CatalogError> {
        Ok(vec![])
    }

    async fn find_subtitles_by_episode_id(&self, _episode_id: Uuid) -> Result<Vec<SubtitleEntity>, CatalogError> {
        Ok(vec![])
    }
}

fn create_test_signed_token(signing_key: &SigningKey, role: &str) -> String {
    let header = r#"{"alg":"EdDSA","typ":"JWT"}"#;
    let now = Utc::now().timestamp();
    let payload = serde_json::json!({
        "iss": "cineverse-api-gateway",
        "aud": "catalog-service",
        "sub": "test-user-id",
        "role": role,
        "scopes": ["catalog:read"],
        "iat": now,
        "exp": now + 60
    });

    let enc_h = URL_SAFE_NO_PAD.encode(header);
    let enc_p = URL_SAFE_NO_PAD.encode(payload.to_string());
    let signing_input = format!("{}.{}", enc_h, enc_p);

    let sig = signing_key.sign(signing_input.as_bytes());
    let enc_s = URL_SAFE_NO_PAD.encode(sig.to_bytes());

    format!("{}.{}.{}", enc_h, enc_p, enc_s)
}

#[tokio::test]
async fn test_sec_07_draft_access_gated_by_ed25519_signed_context() {
    let mut csprng = OsRng;
    let mut seed = [0u8; 32];
    csprng.fill_bytes(&mut seed);
    let signing_key = SigningKey::from_bytes(&seed);
    let public_key_bytes = signing_key.verifying_key().to_bytes();

    let draft_movie = MovieEntity {
        id: Uuid::new_v4(),
        legacy_mongo_id: None,
        tmdb_id: None,
        imdb_id: None,
        slug: "test-draft-movie".to_string(),
        title: "Test Draft Movie".to_string(),
        origin_name: None,
        overview: Some("Draft movie overview".to_string()),
        poster_url: None,
        backdrop_url: None,
        release_year: Some(2026),
        movie_type: "single".to_string(),
        status: MovieStatus::Draft,
        is_vip: false,
        metadata: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };

    let repo = Arc::new(MockMovieRepo { draft_movie });
    let state = CatalogServiceState::new(repo).with_gateway_public_key(Some(public_key_bytes));
    let app = router(state);

    // Case 1: Unauthenticated request -> 404 (SEC-07: Draft hidden from public)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/movies/test-draft-movie")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Case 2: Spoofed x-user-role: admin header without signed context -> 404
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/movies/test-draft-movie")
                .header("x-user-role", "admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Case 3: Signed context token with role: user -> 404
    let user_token = create_test_signed_token(&signing_key, "user");
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/movies/test-draft-movie")
                .header("x-cineverse-context", user_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Case 4: Signed context token with role: admin -> 200 OK!
    let admin_token = create_test_signed_token(&signing_key, "admin");
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/movies/test-draft-movie")
                .header("x-cineverse-context", admin_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}
