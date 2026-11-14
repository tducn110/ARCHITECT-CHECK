const { Pool } = require('pg');

const DATABASE_URL = process.env.DATABASE_URL || 'postgres://payment_admin:payment_secure_password@payment-postgres:5432/cineverse_payment';

const pool = new Pool({
    connectionString: DATABASE_URL,
    max: 10,
    idleTimeoutMillis: 30000
});

async function initDatabase() {
    const client = await pool.connect();
    try {
        console.log('[Payment Service] Bắt đầu khởi tạo cấu trúc bảng PostgreSQL...');

        // 1. Bảng vip_plans
        await client.query(`
            CREATE TABLE IF NOT EXISTS vip_plans (
                id SERIAL PRIMARY KEY,
                code VARCHAR(50) UNIQUE NOT NULL,
                name VARCHAR(100) NOT NULL,
                price INTEGER NOT NULL,
                duration_days INTEGER NOT NULL,
                is_active BOOLEAN DEFAULT TRUE,
                sort_order INTEGER DEFAULT 0,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );
        `);

        // 2. Bảng orders
        await client.query(`
            CREATE TABLE IF NOT EXISTS orders (
                id SERIAL PRIMARY KEY,
                order_code VARCHAR(50) UNIQUE NOT NULL,
                user_id VARCHAR(50) NOT NULL,
                plan_code VARCHAR(50) NOT NULL,
                plan_name VARCHAR(100) NOT NULL,
                duration_days INTEGER NOT NULL,
                amount INTEGER NOT NULL,
                payment_method VARCHAR(50) DEFAULT 'vietqr',
                status VARCHAR(30) DEFAULT 'pending',
                transfer_content VARCHAR(100),
                qr_code_url TEXT,
                transaction_id VARCHAR(100),
                paid_at TIMESTAMP,
                expires_at TIMESTAMP,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );
            CREATE INDEX IF NOT EXISTS idx_orders_order_code ON orders(order_code);
            CREATE INDEX IF NOT EXISTS idx_orders_user_id ON orders(user_id);
        `);

        // 3. Bảng webhook_logs (SEC-05: Idempotency với UNIQUE transaction_id)
        await client.query(`
            CREATE TABLE IF NOT EXISTS webhook_logs (
                id SERIAL PRIMARY KEY,
                transaction_id VARCHAR(100) UNIQUE NOT NULL,
                payload JSONB NOT NULL,
                status VARCHAR(30) NOT NULL,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );
        `);

        // 4. Bảng outbox_events (Transactional Outbox Pattern)
        await client.query(`
            CREATE TABLE IF NOT EXISTS outbox_events (
                id SERIAL PRIMARY KEY,
                event_id VARCHAR(100) UNIQUE NOT NULL,
                event_type VARCHAR(100) NOT NULL,
                aggregate_id VARCHAR(100) NOT NULL,
                payload JSONB NOT NULL,
                status VARCHAR(30) DEFAULT 'pending',
                retry_count INTEGER DEFAULT 0,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                published_at TIMESTAMP
            );
            CREATE INDEX IF NOT EXISTS idx_outbox_status ON outbox_events(status);
        `);

        // Seed các gói VIP mặc định nếu bảng trống
        const existingPlans = await client.query('SELECT COUNT(*) FROM vip_plans');
        if (parseInt(existingPlans.rows[0].count, 10) === 0) {
            await client.query(`
                INSERT INTO vip_plans (code, name, price, duration_days, sort_order) VALUES
                ('vip_1month', 'Gói VIP 1 Tháng', 49000, 30, 1),
                ('vip_3month', 'Gói VIP 3 Tháng', 129000, 90, 2),
                ('vip_1year', 'Gói VIP 1 Năm', 459000, 365, 3);
            `);
            console.log('[Payment Service] Đã seed 3 gói VIP mặc định vào PostgreSQL.');
        }

        console.log('[Payment Service] Khởi tạo cơ sở dữ liệu PostgreSQL hoàn tất.');
    } catch (err) {
        console.error('[Payment Service] Lỗi khởi tạo database PostgreSQL:', err.message);
        throw err;
    } finally {
        client.release();
    }
}

module.exports = { pool, initDatabase };
