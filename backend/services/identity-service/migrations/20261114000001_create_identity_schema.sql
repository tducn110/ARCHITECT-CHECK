-- CineVerse Identity Logical Database Schema
-- Suy ra từ các câu SQL trong src/infrastructure/mod.rs (PostgresUserRepository); trước đây schema này chỉ tồn tại trên DB homeserver.

CREATE TABLE IF NOT EXISTS users (
    id VARCHAR(64) PRIMARY KEY,
    username VARCHAR(64) NOT NULL UNIQUE,
    email VARCHAR(255) NOT NULL UNIQUE,
    password TEXT NOT NULL,
    role VARCHAR(16) NOT NULL DEFAULT 'user',
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    vip_expires_at TIMESTAMPTZ,
    vip_plan VARCHAR(64),
    active_session_id VARCHAR(128),
    is_blocked BOOLEAN NOT NULL DEFAULT FALSE,
    preferences JSONB NOT NULL DEFAULT '{}'::jsonb,
    age INT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS security_audit_logs (
    id SERIAL PRIMARY KEY,
    user_id VARCHAR(64),
    event_type VARCHAR(64) NOT NULL,
    ip_address VARCHAR(64) NOT NULL,
    user_agent TEXT,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    is_suspicious BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_ip_event_time ON security_audit_logs (ip_address, event_type, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_created ON security_audit_logs (created_at DESC);
