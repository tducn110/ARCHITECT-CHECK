-- PROPOSED; ClickHouse Analytics database. Physical duplicate rows remain possible.
CREATE TABLE events (
  event_id UUID,
  event_type LowCardinality(String),
  subject_ref String,
  occurred_at DateTime64(3, 'UTC'),
  ingested_at DateTime64(3, 'UTC'),
  schema_version UInt16,
  consent_version String,
  properties_json String,
  correlation_id UUID
) ENGINE = ReplacingMergeTree(ingested_at)
PARTITION BY toYYYYMM(occurred_at)
ORDER BY (event_id);
-- Enforce payload timestamp/identity consistency for repeated event_id at ingestion.
-- ReplacingMergeTree deduplication is eventual, not a UNIQUE constraint.
-- Use FINAL or explicit event_id grouping for correct dashboard aggregates before merges.
-- Consent/retention/deletion policy and production TTL require a separate product decision.
