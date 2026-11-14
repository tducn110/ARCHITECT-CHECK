-- PROPOSED; Playback database only. user_id and episode_id are logical external references.
CREATE TABLE playback_sessions (
  session_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  episode_id uuid NOT NULL,
  device_id text NOT NULL,
  preferred_quality text NOT NULL CHECK (preferred_quality IN ('auto','480p','720p','1080p','2160p')),
  status text NOT NULL CHECK (status IN ('active','ended','expired','revoked')),
  created_at timestamptz NOT NULL DEFAULT now(),
  expires_at timestamptz NOT NULL,
  CHECK (expires_at > created_at)
);
CREATE INDEX playback_by_user ON playback_sessions(user_id, created_at DESC);
CREATE TABLE outbox_events (
  event_id uuid PRIMARY KEY,
  event_type text NOT NULL,
  correlation_id uuid NOT NULL,
  payload jsonb NOT NULL,
  occurred_at timestamptz NOT NULL,
  published_at timestamptz,
  attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0)
);
CREATE TABLE idempotency_keys (
  user_id uuid NOT NULL,
  operation text NOT NULL,
  key text NOT NULL,
  payload_hash text NOT NULL,
  result jsonb NOT NULL,
  expires_at timestamptz NOT NULL,
  PRIMARY KEY(user_id, operation, key)
);
-- Response validation must happen before committing a success/outbox result.
-- Session + outbox + stored idempotency result are one transaction.
