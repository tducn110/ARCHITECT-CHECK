//! # CineVerse API Contracts
//!
//! DTOs, Verified Trusted Context, and RFC 9457 Problem Details.
//! Conforming 1:1 with OpenAPI 3.1.1 specifications.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// RFC 9457 Problem Details for HTTP APIs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProblemDetails {
    #[serde(rename = "type")]
    pub problem_type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    pub code: String,
    #[serde(rename = "requestId")]
    pub request_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
}

impl ProblemDetails {
    pub fn new(
        problem_type: impl Into<String>,
        title: impl Into<String>,
        status: u16,
        detail: impl Into<String>,
        code: impl Into<String>,
        request_id: Uuid,
    ) -> Self {
        Self {
            problem_type: problem_type.into(),
            title: title.into(),
            status,
            detail: detail.into(),
            code: code.into(),
            request_id,
            instance: None,
        }
    }

    pub fn bad_request(detail: impl Into<String>, code: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/bad-request",
            "Bad Request",
            400,
            detail,
            code,
            request_id,
        )
    }

    pub fn unauthenticated(detail: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/unauthenticated",
            "Unauthenticated",
            401,
            detail,
            "UNAUTHENTICATED",
            request_id,
        )
    }

    pub fn access_denied(detail: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/access-denied",
            "Access Denied",
            403,
            detail,
            "ACCESS_DENIED",
            request_id,
        )
    }

    pub fn not_found(detail: impl Into<String>, code: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/not-found",
            "Not Found",
            404,
            detail,
            code,
            request_id,
        )
    }

    pub fn conflict(detail: impl Into<String>, code: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/conflict",
            "Conflict",
            409,
            detail,
            code,
            request_id,
        )
    }

    pub fn internal_error(detail: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/internal-error",
            "Internal Server Error",
            500,
            detail,
            "INTERNAL_ERROR",
            request_id,
        )
    }

    pub fn service_unavailable(detail: impl Into<String>, request_id: Uuid) -> Self {
        Self::new(
            "https://errors.cineverse.invalid/service-unavailable",
            "Service Unavailable",
            503,
            detail,
            "SERVICE_UNAVAILABLE",
            request_id,
        )
    }
}

#[cfg(feature = "axum-support")]
impl axum::response::IntoResponse for ProblemDetails {
    fn into_response(self) -> axum::response::Response {
        let status = axum::http::StatusCode::from_u16(self.status)
            .unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = axum::Json(self).into_response();
        *response.status_mut() = status;
        response.headers_mut().insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/problem+json"),
        );
        response
    }
}

/// Verified Trusted Context minted by API Gateway (matching verified.v1.json)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedContext {
    #[serde(rename = "subjectId")]
    pub subject_id: Uuid,
    #[serde(rename = "sessionId")]
    pub session_id: Uuid,
    pub scopes: Vec<String>,
    #[serde(rename = "requestId")]
    pub request_id: Uuid,
}

impl VerifiedContext {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }
}

// ==========================================
// CATALOG SERVICE DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieSummaryDto {
    pub id: Uuid,
    pub title: String,
    pub slug: String,
    pub origin_name: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub release_year: Option<i32>,
    pub movie_type: String,
    pub is_vip: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeSummaryDto {
    pub id: Uuid,
    pub episode_number: i32,
    pub slug: String,
    pub title: String,
    pub is_vip: bool,
    pub duration_seconds: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieDetailDto {
    pub id: Uuid,
    pub title: String,
    pub slug: String,
    pub origin_name: Option<String>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub release_year: Option<i32>,
    pub movie_type: String,
    pub is_vip: bool,
    pub episodes: Vec<EpisodeSummaryDto>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSourceDto {
    pub source_id: Uuid,
    pub provider: String,
    pub server_name: String,
    pub stream_type: String,
    pub stream_url: String,
    pub quality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalEpisodeSourceDto {
    pub episode_id: Uuid,
    pub movie_id: Uuid,
    pub is_vip: bool,
    pub sources: Vec<StreamSourceDto>,
}
pub mod subtitle;
