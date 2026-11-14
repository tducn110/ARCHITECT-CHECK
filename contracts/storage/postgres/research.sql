-- PROPOSED; Research and Rewards share one bounded context/database for the first demo.
CREATE TABLE studies (
  study_id uuid PRIMARY KEY,
  title text NOT NULL,
  status text NOT NULL CHECK (status IN ('draft','active','closed'))
);
CREATE TABLE surveys (
  survey_id uuid PRIMARY KEY,
  study_id uuid NOT NULL REFERENCES studies(study_id),
  version integer NOT NULL CHECK (version > 0),
  status text NOT NULL CHECK (status IN ('draft','active','closed'))
);
CREATE TABLE questions (
  survey_id uuid NOT NULL REFERENCES surveys(survey_id),
  question_id text NOT NULL,
  answer_schema jsonb NOT NULL,
  required boolean NOT NULL,
  PRIMARY KEY(survey_id, question_id)
);
CREATE TABLE survey_responses (
  response_id uuid PRIMARY KEY,
  survey_id uuid NOT NULL REFERENCES surveys(survey_id),
  user_id uuid NOT NULL,
  consent_version text NOT NULL,
  status text NOT NULL CHECK (status IN ('submitted','pending_review')),
  submitted_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE response_answers (
  response_id uuid NOT NULL REFERENCES survey_responses(response_id),
  question_id text NOT NULL,
  value jsonb NOT NULL,
  PRIMARY KEY(response_id, question_id)
);
CREATE TABLE interviews (
  interview_id uuid PRIMARY KEY,
  participant_id uuid NOT NULL,
  study_id uuid NOT NULL REFERENCES studies(study_id),
  consent_version text NOT NULL,
  notes text NOT NULL,
  completed_at timestamptz NOT NULL,
  status text NOT NULL CHECK (status = 'completed')
);
CREATE TABLE reward_rules (
  rule_id uuid PRIMARY KEY,
  reward_type text NOT NULL CHECK (reward_type IN ('registration','interview','contribution','bug_report','beta_testing')),
  amount bigint NOT NULL CHECK (amount >= 0),
  active boolean NOT NULL DEFAULT true,
  eligibility_rule jsonb NOT NULL
);
CREATE TABLE reward_causes (
  cause_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  cause_type text NOT NULL,
  source_ref text NOT NULL,
  evidence_ref text NOT NULL,
  UNIQUE(cause_type, source_ref)
);
CREATE TABLE reward_ledger (
  entry_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  rule_id uuid NOT NULL REFERENCES reward_rules(rule_id),
  cause_id uuid NOT NULL REFERENCES reward_causes(cause_id),
  reward_type text NOT NULL,
  amount bigint NOT NULL CHECK (amount >= 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE(user_id, rule_id, cause_id)
);
CREATE TABLE coupons (
  coupon_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  entry_id uuid NOT NULL UNIQUE REFERENCES reward_ledger(entry_id),
  status text NOT NULL CHECK (status IN ('issued','redeemed','expired')),
  expires_at timestamptz NOT NULL
);
CREATE TABLE coupon_redemptions (
  redemption_id uuid PRIMARY KEY,
  coupon_id uuid NOT NULL UNIQUE REFERENCES coupons(coupon_id),
  redeemed_at timestamptz NOT NULL DEFAULT now()
);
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
  subject_scope text NOT NULL,
  operation text NOT NULL,
  key text NOT NULL,
  payload_hash text NOT NULL,
  result jsonb NOT NULL,
  expires_at timestamptz NOT NULL,
  PRIMARY KEY(subject_scope, operation, key)
);
-- RES-02 resolves submissionId to an accepted response and creates/loads its reward_cause.
-- Other reward types use an evidence-backed cause (interview, registration, bug, beta, contribution).
-- Never use rating positivity as an eligibility condition. Coupon and ledger insertion are atomic.
