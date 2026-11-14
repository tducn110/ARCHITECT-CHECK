-- PROPOSED; Activity database only. No foreign key into Identity/Catalog/Playback databases.
CREATE TABLE watch_progress (
  user_id uuid NOT NULL,
  episode_id uuid NOT NULL,
  playback_session_id uuid NOT NULL,
  position_seconds double precision NOT NULL CHECK (position_seconds >= 0 AND position_seconds < 'Infinity'::float8),
  version bigint NOT NULL CHECK (version > 0),
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY(user_id, episode_id)
);
CREATE TABLE favorites (
  user_id uuid NOT NULL,
  movie_id text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY(user_id, movie_id)
);
CREATE TABLE preferences (
  user_id uuid PRIMARY KEY,
  genres text[] NOT NULL CHECK (cardinality(genres) BETWEEN 3 AND 5),
  age integer NOT NULL CHECK (age BETWEEN 6 AND 120),
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE processed_events (
  user_id uuid NOT NULL,
  event_id uuid NOT NULL,
  payload_hash text NOT NULL,
  result jsonb NOT NULL,
  processed_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY(user_id, event_id)
);
-- Business layer additionally validates unique/known genres and playback session ownership.
-- Compare expectedVersion in UPDATE predicate; atomically increment version and save processed_events result.
