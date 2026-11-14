//! # CineVerse Event Contracts
//!
//! CloudEvents 1.0 Envelopes, Domain Event Payloads, and NATS JetStream Subjects.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ==========================================
// NATS JETSTREAM SUBJECT CONSTANTS
// ==========================================
pub const STREAM_NAME: &str = "CINEVERSE_EVENTS";
pub const SUBJECT_USER_CREATED: &str = "movie.identity.user.created.v1";
pub const SUBJECT_ENTITLEMENT_CHANGED: &str = "movie.billing.entitlement.changed.v1";
pub const SUBJECT_PLAYBACK_SESSION_STARTED: &str = "movie.playback.session.started.v1";
pub const SUBJECT_DLQ_PREFIX: &str = "dlq.movie.";

/// CloudEvents 1.0 Specification Generic Envelope
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudEvent<T> {
    pub specversion: String,
    pub id: Uuid,
    pub source: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub time: DateTime<Utc>,
    #[serde(rename = "datacontenttype")]
    pub data_content_type: String,
    pub data: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<Uuid>,
}

impl<T> CloudEvent<T> {
    pub fn new(source: impl Into<String>, event_type: impl Into<String>, data: T) -> Self {
        Self {
            specversion: "1.0".to_string(),
            id: Uuid::new_v4(),
            source: source.into(),
            event_type: event_type.into(),
            time: Utc::now(),
            data_content_type: "application/json".to_string(),
            data,
            correlation_id: None,
        }
    }

    pub fn with_correlation_id(mut self, correlation_id: Uuid) -> Self {
        self.correlation_id = Some(correlation_id);
        self
    }
}

// ==========================================
// DOMAIN EVENT PAYLOADS
// ==========================================

/// Event emitted by Identity Service when a user registers
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserCreatedPayload {
    pub user_id: Uuid,
    pub email: String,
    pub created_at: DateTime<Utc>,
}

/// Event emitted by Payment Service when user VIP entitlement status changes
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntitlementChangedPayload {
    pub entitlement_id: Uuid,
    pub user_id: Uuid,
    pub scope: String,
    pub valid_from: DateTime<Utc>,
    pub valid_to: DateTime<Utc>,
    pub status: String,
    pub version: i64,
}

/// Event emitted by Playback Service when a playback session starts
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackSessionStartedPayload {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub episode_id: Uuid,
    pub device_id: String,
    pub started_at: DateTime<Utc>,
}
