-- CineVerse Payment / Billing Schema
-- Conforms to ADR-002, contracts/http/billing.openapi.yaml, and SEC-01..05

CREATE TABLE IF NOT EXISTS vip_plans (
    id SERIAL PRIMARY KEY,
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    price INT NOT NULL,
    duration_days INT NOT NULL,
    is_active BOOLEAN DEFAULT TRUE,
    sort_order INT DEFAULT 0,
    created_at TIMESTAMPTZ DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS orders (
    id SERIAL PRIMARY KEY,
    order_code VARCHAR(50) UNIQUE NOT NULL,
    user_id VARCHAR(64) NOT NULL,
    plan_code VARCHAR(50) NOT NULL,
    plan_name VARCHAR(100) NOT NULL,
    duration_days INT NOT NULL,
    amount INT NOT NULL,
    payment_method VARCHAR(50) DEFAULT 'vietqr',
    status VARCHAR(30) DEFAULT 'pending',
    transfer_content VARCHAR(100),
    qr_code_url TEXT,
    transaction_id VARCHAR(100),
    paid_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ,
    idempotency_key VARCHAR(128),
    created_at TIMESTAMPTZ DEFAULT NOW(),
    ip_address VARCHAR(45),
    user_agent TEXT
);

CREATE INDEX IF NOT EXISTS idx_orders_order_code ON orders (order_code);
CREATE INDEX IF NOT EXISTS idx_orders_user_id ON orders (user_id);
CREATE INDEX IF NOT EXISTS idx_orders_ip ON orders (ip_address);
CREATE INDEX IF NOT EXISTS idx_orders_idempotency ON orders (idempotency_key) WHERE idempotency_key IS NOT NULL;

CREATE TABLE IF NOT EXISTS webhook_logs (
    id SERIAL PRIMARY KEY,
    transaction_id VARCHAR(100) UNIQUE NOT NULL,
    payload JSONB NOT NULL,
    status VARCHAR(30) NOT NULL,
    ip_address VARCHAR(45),
    created_at TIMESTAMPTZ DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS user_entitlements (
    user_id VARCHAR(64) PRIMARY KEY,
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    vip_expires_at TIMESTAMPTZ,
    vip_plan VARCHAR(100),
    updated_at TIMESTAMPTZ DEFAULT NOW(),
    created_at TIMESTAMPTZ DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_user_entitlements_vip ON user_entitlements (user_id, vip_expires_at);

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

CREATE INDEX IF NOT EXISTS idx_outbox_status ON outbox_events (status);

-- Seed initial plans
INSERT INTO vip_plans (code, name, price, duration_days, is_active, sort_order)
VALUES
    ('vip_1month', 'Gói VIP 1 Tháng', 49000, 30, TRUE, 1),
    ('vip_3month', 'Gói VIP 3 Tháng', 129000, 90, TRUE, 2),
    ('vip_1year', 'Gói VIP 1 Năm', 459000, 365, TRUE, 3)
ON CONFLICT (code) DO NOTHING;
