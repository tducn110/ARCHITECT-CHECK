-- Migration: 20261216000001_create_episode_subtitles.sql
-- Phụ đề softsub theo tập phim; nội dung WebVTT lưu trực tiếp trong catalog.

CREATE TABLE IF NOT EXISTS episode_subtitles (
    subtitle_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    episode_id UUID NOT NULL REFERENCES episodes(episode_id) ON DELETE CASCADE,
    language_code VARCHAR(10) NOT NULL,
    label VARCHAR(120) NOT NULL,
    format VARCHAR(8) NOT NULL DEFAULT 'vtt' CHECK (format IN ('vtt')),
    content TEXT NOT NULL,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_episode_subtitle_lang_label UNIQUE (episode_id, language_code, label)
);

CREATE INDEX IF NOT EXISTS idx_episode_subtitles_episode ON episode_subtitles(episode_id);
