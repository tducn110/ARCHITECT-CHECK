use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub subtitle_id: Uuid,
    pub episode_id: Uuid,
    pub language_code: String,
    pub label: String,
    pub format: String,
    pub content: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleListResponse {
    pub success: bool,
    pub subtitles: Vec<SubtitleTrack>,
}
