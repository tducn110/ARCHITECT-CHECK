-- CineVerse Activity Logical Database Schema
-- Conforms to ADR-002 (PostgreSQL-First) and contracts/http/activity.openapi.yaml

CREATE TABLE IF NOT EXISTS user_favorites (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id VARCHAR(64) NOT NULL,
    movie_id VARCHAR(128) NOT NULL,
    title VARCHAR(255),
    poster_path VARCHAR(255),
    vote_average DOUBLE PRECISION DEFAULT 0.0,
    release_date VARCHAR(64),
    overview TEXT,
    tmdb_id INT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_user_favorites UNIQUE (user_id, movie_id)
);

CREATE INDEX IF NOT EXISTS idx_user_favorites_user ON user_favorites (user_id, created_at DESC);

CREATE TABLE IF NOT EXISTS watch_history (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id VARCHAR(64) NOT NULL,
    movie_id VARCHAR(128),
    episode_id UUID NOT NULL,
    session_id UUID,
    position_seconds DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    duration_seconds INT NOT NULL DEFAULT 0,
    version INT NOT NULL DEFAULT 1,
    last_client_event_id UUID,
    movie_title VARCHAR(255),
    poster_url VARCHAR(255),
    episode_name VARCHAR(64) DEFAULT 'Tập 1',
    tmdb_id INT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_watch_history_user_episode UNIQUE (user_id, episode_id)
);

CREATE INDEX IF NOT EXISTS idx_watch_history_user_updated ON watch_history (user_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_watch_history_user_movie ON watch_history (user_id, movie_id);

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id VARCHAR(64) PRIMARY KEY,
    genres TEXT[] NOT NULL DEFAULT '{}',
    age INT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS outbox_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    aggregate_type VARCHAR(64) NOT NULL,
    aggregate_id VARCHAR(128) NOT NULL,
    event_type VARCHAR(128) NOT NULL,
    payload JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    published_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_outbox_events_unpublished ON outbox_events (created_at) WHERE published_at IS NULL;
