-- CineVerse Playback Microservice Schema
-- Conforms to contracts/http/playback.openapi.yaml (PLAY-01, INT-05) and ADR-002

CREATE TABLE IF NOT EXISTS playback_sessions (
    session_id UUID PRIMARY KEY,
    user_id VARCHAR(64) NOT NULL,
    episode_id UUID NOT NULL,
    device_id VARCHAR(128) NOT NULL,
    quality VARCHAR(16) NOT NULL,
    manifest_url TEXT NOT NULL,
    status VARCHAR(32) NOT NULL DEFAULT 'active',
    lease_expires_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    idempotency_key VARCHAR(128) UNIQUE,
    payload_hash VARCHAR(64),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_playback_user ON playback_sessions (user_id);
CREATE INDEX IF NOT EXISTS idx_playback_episode ON playback_sessions (episode_id);
CREATE INDEX IF NOT EXISTS idx_playback_idempotency ON playback_sessions (idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_playback_status_lease ON playback_sessions (status, lease_expires_at);

CREATE TABLE IF NOT EXISTS playback_entitlements (
    user_id VARCHAR(64) PRIMARY KEY,
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    vip_expires_at TIMESTAMPTZ,
    vip_plan VARCHAR(100),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_playback_entitlements_vip ON playback_entitlements (user_id, vip_expires_at);

CREATE TABLE IF NOT EXISTS outbox_events (
    id SERIAL PRIMARY KEY,
    event_id VARCHAR(100) UNIQUE NOT NULL,
    event_type VARCHAR(100) NOT NULL,
    aggregate_id VARCHAR(100) NOT NULL,
    payload JSONB NOT NULL,
    status VARCHAR(30) DEFAULT 'pending',
    retry_count INT DEFAULT 0,
    created_at TIMESTAMPTZ DEFAULT NOW(),
    published_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_playback_outbox_status ON outbox_events (status, created_at);
