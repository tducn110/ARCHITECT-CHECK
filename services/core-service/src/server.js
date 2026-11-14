require('dotenv').config();
const express = require('express');
const cors = require('cors');
const { pool } = require('./config/db');
const catalogController = require('./controllers/catalogController');
const activityController = require('./controllers/activityController');
const playbackController = require('./controllers/playbackController');
const { startSubscriptionConsumer } = require('./events/subscriptionConsumer');

const app = express();
const PORT = process.env.PORT || 5002;

app.use(cors());
app.use(express.json());
app.use(express.urlencoded({ extended: true }));

// Liveness probe
app.get('/health', async (req, res) => {
    try {
        await pool.query('SELECT 1');
        res.json({
            service: 'core-service',
            status: 'healthy',
            database: 'postgresql_connected'
        });
    } catch (err) {
        res.status(500).json({
            service: 'core-service',
            status: 'degraded',
            database: 'disconnected',
            error: err.message
        });
    }
});

// ==========================================
// 1. CATALOG ROUTES
// ==========================================
// Public movies
app.get(['/movies', '/api/movies'], catalogController.getMovies);
app.get(['/movies/search', '/api/movies/search'], catalogController.searchMovies);
app.get(['/movies/genres', '/api/movies/genres'], catalogController.getGenres);
app.get(['/movies/:id', '/api/movies/:id'], catalogController.getMovieDetail);
app.post(['/movies/:id/view', '/api/movies/:id/view'], catalogController.incrementViewCount);

// Admin movies
app.get(['/admin/movies', '/api/admin/movies'], catalogController.getAdminMovies);
app.post(['/admin/movies', '/api/admin/movies'], catalogController.createMovie);
app.patch(['/admin/movies/:id/toggle-publish', '/api/admin/movies/:id/toggle-publish'], catalogController.togglePublish);

// Internal source
app.get('/internal/movies/:id/source', catalogController.getInternalMovieSource);

// ==========================================
// 2. USER ACTIVITY ROUTES
// ==========================================
// Favorites
app.get(['/favorites', '/api/favorites'], activityController.getFavorites);
app.post(['/favorites', '/api/favorites'], activityController.addFavorite);
app.delete(['/favorites/:movieId', '/api/favorites/:movieId'], activityController.removeFavorite);

// History
app.get(['/history', '/api/history'], activityController.getWatchHistory);
app.post(['/history', '/api/history'], activityController.recordProgress);
app.delete(['/history/:movieId', '/api/history/:movieId'], activityController.deleteHistoryItem);

// Preferences
app.get(['/preferences', '/api/preferences'], activityController.getPreferences);
app.post(['/preferences', '/api/preferences'], activityController.updatePreferences);

// ==========================================
// 3. PLAYBACK ROUTES
// ==========================================
app.post(['/playback/authorize', '/api/playback/authorize', '/authorize'], playbackController.authorizePlayback);
app.get(['/playback/token/verify/:token', '/api/playback/token/verify/:token', '/token/verify/:token'], playbackController.verifyPlaybackToken);
app.get(['/playback/entitlement', '/api/playback/entitlement', '/entitlement'], playbackController.getUserEntitlement);

async function startServer() {
    try {
        const client = await pool.connect();
        client.release();
        console.log('[Core Service] Kết nối PostgreSQL (cineverse_core) thành công.');

        startSubscriptionConsumer();

        app.listen(PORT, '0.0.0.0', () => {
            console.log(`[Core Service] Đang chạy tại cổng ${PORT}`);
        });
    } catch (err) {
        console.error('[Core Service] Lỗi khởi động:', err.message);
        process.exit(1);
    }
}

if (process.env.NODE_ENV !== 'test') {
    startServer();
}

module.exports = app;
