require('dotenv').config();
const express = require('express');
const cors = require('cors');
const { initDatabase } = require('./config/db');
const { startOutboxWorker } = require('./events/outboxPublisher');
const routes = require('./routes/paymentRoutes');

const app = express();
const PORT = process.env.PORT || 5005;

app.use(cors());

// Capture rawBody để tính HMAC chuẩn xác
app.use(express.json({
    verify: (req, _res, buf) => {
        req.rawBody = buf.toString('utf8');
    }
}));
app.use(express.urlencoded({ extended: true }));

// Liveness probe
app.get('/health', (req, res) => {
    res.json({
        service: 'payment-service',
        status: 'healthy',
        timestamp: new Date().toISOString()
    });
});

app.use('/', routes);

async function startServer() {
    try {
        await initDatabase();
        startOutboxWorker();

        app.listen(PORT, '0.0.0.0', () => {
            console.log(`[Payment Service] Đang lắng nghe tại cổng ${PORT}`);
        });
    } catch (err) {
        console.error('[Payment Service] Lỗi khởi động:', err.message);
        process.exit(1);
    }
}

startServer();

module.exports = app;
