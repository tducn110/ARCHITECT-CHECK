use async_trait::async_trait;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use catalog_service::application::{CatalogServiceState, MovieRepository};
use catalog_service::domain::{
    CatalogError, EpisodeEntity, MovieEntity, MovieStatus, StreamSourceEntity, SubtitleEntity,
};
use catalog_service::interfaces::router;
use chrono::Utc;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

struct MockSubtitleRepo {
    movie: MovieEntity,
    episodes: Vec<EpisodeEntity>,
    subtitles: Vec<SubtitleEntity>,
}

#[async_trait]
impl MovieRepository for MockSubtitleRepo {
    async fn find_by_id(&self, id: Uuid) -> Result<Option<MovieEntity>, CatalogError> {
        Ok((self.movie.id == id).then(|| self.movie.clone()))
    }

    async fn find_by_slug_or_legacy(&self, identifier: &str) -> Result<Option<MovieEntity>, CatalogError> {
        Ok((self.movie.slug == identifier || self.movie.legacy_mongo_id.as_deref() == Some(identifier))
            .then(|| self.movie.clone()))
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

    async fn find_episodes_by_movie_id(&self, movie_id: Uuid) -> Result<Vec<EpisodeEntity>, CatalogError> {
        Ok(self.episodes.iter().filter(|e| e.movie_id == movie_id).cloned().collect())
    }

    async fn find_episode_by_id(&self, episode_id: Uuid) -> Result<Option<EpisodeEntity>, CatalogError> {
        Ok(self.episodes.iter().find(|e| e.id == episode_id).cloned())
    }

    async fn find_sources_by_episode_id(&self, _episode_id: Uuid) -> Result<Vec<StreamSourceEntity>, CatalogError> {
        Ok(vec![])
    }

    async fn find_subtitles_by_episode_id(&self, episode_id: Uuid) -> Result<Vec<SubtitleEntity>, CatalogError> {
        Ok(self.subtitles.iter().filter(|s| s.episode_id == episode_id).cloned().collect())
    }
}

fn sample_movie(status: MovieStatus) -> MovieEntity {
    MovieEntity {
        id: Uuid::new_v4(),
        legacy_mongo_id: Some("507f1f77bcf86cd799439011".to_string()),
        tmdb_id: None,
        imdb_id: None,
        slug: "test-movie".to_string(),
        title: "Test Movie".to_string(),
        origin_name: None,
        overview: None,
        poster_url: None,
        backdrop_url: None,
        release_year: Some(2026),
        movie_type: "series".to_string(),
        status,
        is_vip: false,
        metadata: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

fn sample_episode(movie_id: Uuid) -> EpisodeEntity {
    EpisodeEntity {
        id: Uuid::new_v4(),
        movie_id,
        episode_number: 1,
        slug: "tap-1".to_string(),
        title: "Tập 1".to_string(),
        duration_seconds: Some(2700),
        is_vip: false,
        created_at: Utc::now(),
    }
}

fn sample_subtitle(episode_id: Uuid, is_default: bool) -> SubtitleEntity {
    SubtitleEntity {
        id: Uuid::new_v4(),
        episode_id,
        language_code: "vi".to_string(),
        label: "Tiếng Việt".to_string(),
        format: "vtt".to_string(),
        content: "WEBVTT\n\n00:00:01.000 --> 00:00:04.000\nXin chào\n".to_string(),
        is_default,
        created_at: Utc::now(),
    }
}

fn build_app(movie_status: MovieStatus) -> axum::Router {
    let movie = sample_movie(movie_status);
    let episode = sample_episode(movie.id);
    let subtitles = vec![sample_subtitle(episode.id, true), {
        let mut s = sample_subtitle(episode.id, false);
        s.label = "English".to_string();
        s.language_code = "en".to_string();
        s
    }];
    let repo = Arc::new(MockSubtitleRepo {
        movie,
        episodes: vec![episode],
        subtitles,
    });
    let state = CatalogServiceState::new(repo);
    router(state)
}

async fn get_json(app: axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let res = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!({}));
    (status, json)
}

#[tokio::test]
async fn lists_subtitles_for_episode_by_slug() {
    let app = build_app(MovieStatus::Published);

    let (status, body) = get_json(app, "/movies/test-movie/episodes/tap-1/subtitles").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], true);
    let subs = body["subtitles"].as_array().unwrap();
    assert_eq!(subs.len(), 2);
    assert_eq!(subs[0]["label"], "Tiếng Việt");
    assert_eq!(subs[0]["is_default"], true);
    assert!(subs[0]["content"].as_str().unwrap().starts_with("WEBVTT"));
}

#[tokio::test]
async fn lists_subtitles_via_api_prefix_too() {
    let app = build_app(MovieStatus::Published);

    let (status, body) = get_json(app, "/api/movies/test-movie/episodes/tap-1/subtitles").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], true);
    assert_eq!(body["subtitles"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn unknown_episode_slug_returns_404() {
    let app = build_app(MovieStatus::Published);

    let (status, body) = get_json(app, "/movies/test-movie/episodes/tap-99/subtitles").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "EPISODE_NOT_FOUND");
}

#[tokio::test]
async fn unknown_movie_returns_404() {
    let app = build_app(MovieStatus::Published);

    let (status, body) = get_json(app, "/movies/no-such-movie/episodes/tap-1/subtitles").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "MOVIE_NOT_FOUND");
}

#[tokio::test]
async fn draft_movie_subtitles_hidden_from_public() {
    let app = build_app(MovieStatus::Draft);

    let (status, _body) = get_json(app, "/movies/test-movie/episodes/tap-1/subtitles").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
