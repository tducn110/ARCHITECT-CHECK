require('dotenv').config();
const express = require('express');
const cors = require('cors');
const identityRoutes = require('./routes/identityRoutes');
const { pool } = require('./config/db');
const { startPaymentConsumer } = require('./events/paymentConsumer');

const app = express();
const PORT = process.env.PORT || 5001;

app.use(cors());
app.use(express.json());
app.use(express.urlencoded({ extended: true }));

// Liveness & Readiness probe
app.get('/health', async (req, res) => {
    try {
        await pool.query('SELECT 1');
        res.json({
            service: 'identity-service',
            status: 'healthy',
            database: 'postgresql_connected'
        });
    } catch (err) {
        res.status(500).json({
            service: 'identity-service',
            status: 'degraded',
            database: 'disconnected',
            error: err.message
        });
    }
});

app.use('/', identityRoutes);
app.use('/auth', identityRoutes);
app.use('/api/auth', identityRoutes);

async function startServer() {
    try {
        // Test PostgreSQL connection
        const client = await pool.connect();
        client.release();
        console.log('[Identity Service] Kết nối PostgreSQL (cineverse_identity) thành công.');

        startPaymentConsumer();

        app.listen(PORT, '0.0.0.0', () => {
            console.log(`[Identity Service] Đang chạy tại cổng ${PORT}`);
        });
    } catch (err) {
        console.error('[Identity Service] Lỗi khởi động:', err.message);
        process.exit(1);
    }
}

if (process.env.NODE_ENV !== 'test') {
    startServer();
}

module.exports = app;
