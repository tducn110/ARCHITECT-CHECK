-- PROPOSED; Billing database only. Money is integer VND, exponent 0.
CREATE TABLE plans (
  plan_id uuid PRIMARY KEY,
  name text NOT NULL,
  amount_minor bigint NOT NULL CHECK (amount_minor >= 0),
  currency char(3) NOT NULL CHECK (currency = 'VND'),
  duration_days integer NOT NULL CHECK (duration_days > 0),
  active boolean NOT NULL DEFAULT true
);
CREATE TABLE orders (
  order_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  plan_id uuid NOT NULL REFERENCES plans(plan_id),
  amount_minor bigint NOT NULL CHECK (amount_minor >= 0),
  currency char(3) NOT NULL CHECK (currency = 'VND'),
  payment_method text NOT NULL CHECK (payment_method IN ('sandbox','vietqr')),
  platform text NOT NULL CHECK (platform IN ('web','native')),
  status text NOT NULL CHECK (status IN ('pending','completed','failed','expired')),
  checkout_url text,
  expires_at timestamptz NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE payments (
  payment_id uuid PRIMARY KEY,
  order_id uuid NOT NULL REFERENCES orders(order_id),
  provider text NOT NULL,
  provider_ref text NOT NULL,
  amount_minor bigint NOT NULL CHECK (amount_minor >= 0),
  currency char(3) NOT NULL CHECK (currency = 'VND'),
  paid_at timestamptz NOT NULL,
  UNIQUE(provider, provider_ref)
);
CREATE TABLE subscriptions (
  subscription_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  plan_id uuid NOT NULL REFERENCES plans(plan_id),
  status text NOT NULL CHECK (status IN ('active','expired','cancelled')),
  period_end timestamptz NOT NULL
);
CREATE TABLE entitlements (
  entitlement_id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  scope text NOT NULL,
  valid_from timestamptz NOT NULL,
  valid_to timestamptz,
  status text NOT NULL CHECK (status IN ('active','expired','revoked')),
  version bigint NOT NULL CHECK (version > 0),
  UNIQUE(user_id, scope),
  CHECK (valid_to IS NULL OR valid_to > valid_from)
);
CREATE TABLE webhook_receipts (
  provider text NOT NULL,
  provider_event_id text NOT NULL,
  payload_hash text NOT NULL,
  order_id uuid NOT NULL REFERENCES orders(order_id),
  received_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY(provider, provider_event_id)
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
CREATE TABLE outbox_events (
  event_id uuid PRIMARY KEY,
  event_type text NOT NULL,
  correlation_id uuid NOT NULL,
  payload jsonb NOT NULL,
  occurred_at timestamptz NOT NULL,
  published_at timestamptz,
  attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0)
);
-- Webhook receipt + order transition + payment + entitlement + outbox are one transaction.
-- Same provider event with a changed payload is a conflict and audit event, not a silent replay.
