require('dotenv').config();
const express = require('express');
const mongoose = require('mongoose');
const cors = require('cors');
const identityRoutes = require('./routes/identityRoutes');
const { startPaymentConsumer } = require('./events/paymentConsumer');

const app = express();
const PORT = process.env.PORT || 5001;
const MONGODB_URI = process.env.MONGODB_URI || 'mongodb://identity_user:identity_secure_password@mongodb:27017/cineverse_identity?authSource=cineverse_identity';

app.use(cors());
app.use(express.json());
app.use(express.urlencoded({ extended: true }));

// Liveness & Readiness probe
app.get('/health', (req, res) => {
    const dbState = mongoose.connection.readyState === 1 ? 'connected' : 'disconnected';
    res.json({
        service: 'identity-service',
        status: dbState === 'connected' ? 'healthy' : 'degraded',
        database: dbState
    });
});

app.use('/', identityRoutes);
app.use('/auth', identityRoutes);
app.use('/api/auth', identityRoutes);

async function startServer() {
    try {
        await mongoose.connect(MONGODB_URI);
        console.log('[Identity Service] Kết nối MongoDB (cineverse_identity) thành công.');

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
