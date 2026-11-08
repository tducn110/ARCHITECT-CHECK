require('dotenv').config();
const express = require('express');
const mongoose = require('mongoose');
const cors = require('cors');
const { favoritesRouter, historyRouter, preferencesRouter } = require('./routes/activityRoutes');

const app = express();
const PORT = process.env.PORT || 5003;
const MONGODB_URI = process.env.MONGODB_URI || 'mongodb://activity_user:activity_secure_password@mongodb:27017/cineverse_activity?authSource=cineverse_activity';

app.use(cors());
app.use(express.json());
app.use(express.urlencoded({ extended: true }));

// Healthcheck
app.get('/health', (req, res) => {
    const dbState = mongoose.connection.readyState === 1 ? 'connected' : 'disconnected';
    res.json({
        service: 'user-activity-service',
        status: dbState === 'connected' ? 'healthy' : 'degraded',
        database: dbState
    });
});

app.use('/favorites', favoritesRouter);
app.use('/api/favorites', favoritesRouter);

app.use('/history', historyRouter);
app.use('/api/history', historyRouter);

app.use('/preferences', preferencesRouter);
app.use('/api/preferences', preferencesRouter);

async function startServer() {
    try {
        await mongoose.connect(MONGODB_URI);
        console.log('[User Activity Service] Kết nối MongoDB (cineverse_activity) thành công.');

        app.listen(PORT, '0.0.0.0', () => {
            console.log(`[User Activity Service] Đang chạy tại cổng ${PORT}`);
        });
    } catch (err) {
        console.error('[User Activity Service] Lỗi khởi động:', err.message);
        process.exit(1);
    }
}

if (process.env.NODE_ENV !== 'test') {
    startServer();
}

module.exports = app;
