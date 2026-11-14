-- Migration: 20261114000001_create_catalog_schema.sql
-- CineVerse Catalog Service Database Schema (PostgreSQL-First)

CREATE TABLE IF NOT EXISTS movies (
    movie_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    legacy_mongo_id VARCHAR(24) UNIQUE NULL,
    tmdb_id BIGINT UNIQUE NULL,
    imdb_id VARCHAR(32) NULL,
    slug VARCHAR(255) NOT NULL UNIQUE,
    title VARCHAR(255) NOT NULL,
    origin_name VARCHAR(255) NULL,
    overview TEXT NULL,
    poster_url TEXT NULL,
    backdrop_url TEXT NULL,
    release_year INT NULL,
    movie_type VARCHAR(32) NOT NULL CHECK (movie_type IN ('single', 'series')),
    status VARCHAR(32) NOT NULL CHECK (status IN ('published', 'draft', 'archived')),
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    metadata JSONB NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_movies_status_year ON movies(status, release_year DESC);
CREATE INDEX IF NOT EXISTS idx_movies_legacy_mongo ON movies(legacy_mongo_id) WHERE legacy_mongo_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_movies_tmdb ON movies(tmdb_id) WHERE tmdb_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS episodes (
    episode_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    movie_id UUID NOT NULL REFERENCES movies(movie_id) ON DELETE CASCADE,
    episode_number INT NOT NULL,
    slug VARCHAR(128) NOT NULL,
    title VARCHAR(255) NOT NULL,
    duration_seconds INT NULL,
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_movie_episode UNIQUE (movie_id, episode_number)
);

CREATE INDEX IF NOT EXISTS idx_episodes_movie ON episodes(movie_id, episode_number ASC);

CREATE TABLE IF NOT EXISTS episode_stream_sources (
    source_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    episode_id UUID NOT NULL REFERENCES episodes(episode_id) ON DELETE CASCADE,
    provider VARCHAR(32) NOT NULL,
    server_name VARCHAR(64) NOT NULL,
    stream_type VARCHAR(16) NOT NULL CHECK (stream_type IN ('m3u8', 'iframe', 'mp4')),
    stream_url TEXT NOT NULL,
    quality VARCHAR(16) NOT NULL DEFAULT 'auto',
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    last_checked_at TIMESTAMPTZ NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_episode_provider_server UNIQUE (episode_id, provider, server_name)
);

CREATE TABLE IF NOT EXISTS outbox_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    aggregate_type VARCHAR(64) NOT NULL,
    aggregate_id UUID NOT NULL,
    aggregate_version BIGINT NOT NULL,
    event_type VARCHAR(128) NOT NULL,
    event_idempotency_key VARCHAR(256) NOT NULL UNIQUE,
    payload JSONB NOT NULL,
    trace_context JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    published_at TIMESTAMPTZ NULL,
    attempts INT NOT NULL DEFAULT 0,
    last_error TEXT NULL
);

CREATE INDEX IF NOT EXISTS idx_catalog_outbox_unprocessed 
ON outbox_events (aggregate_id, aggregate_version ASC) 
WHERE published_at IS NULL;
