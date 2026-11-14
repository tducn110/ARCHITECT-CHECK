require('dotenv').config();
const express = require('express');
const cors = require('cors');
const mongoose = require('mongoose');
const routes = require('./routes/playbackRoutes');
const { startSubscriptionConsumer } = require('./events/subscriptionConsumer');

const app = express();
const PORT = process.env.PORT || 5004;
const MONGODB_URI = process.env.MONGODB_URI || 'mongodb://playback_user:playback_secure_password@mongodb:27017/cineverse_playback?authSource=cineverse_playback';

app.use(cors());
app.use(express.json());

// Liveness check
app.get('/health', (req, res) => {
    res.json({
        service: 'playback-service',
        status: 'healthy',
        timestamp: new Date().toISOString()
    });
});

// Gắn routes
app.use('/', routes);

// Khởi chạy server và kết nối dữ liệu
async function startServer() {
    try {
        await mongoose.connect(MONGODB_URI);
        console.log(`[Playback Service] Đã kết nối MongoDB thành công: ${mongoose.connection.host}`);

        // Khởi động consumer RabbitMQ nhận sự kiện thanh toán
        startSubscriptionConsumer();

        app.listen(PORT, '0.0.0.0', () => {
            console.log(`[Playback Service] Đang lắng nghe tại cổng ${PORT}`);
        });
    } catch (err) {
        console.error('[Playback Service] Lỗi khởi động:', err.message);
        process.exit(1);
    }
}

startServer();

module.exports = app;
