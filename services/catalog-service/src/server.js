require('dotenv').config();
const express = require('express');
const mongoose = require('mongoose');
const cors = require('cors');
const catalogRoutes = require('./routes/catalogRoutes');

const app = express();
const PORT = process.env.PORT || 5002;
const MONGODB_URI = process.env.MONGODB_URI || 'mongodb://catalog_user:catalog_secure_password@mongodb:27017/cineverse_catalog?authSource=cineverse_catalog';

app.use(cors());
app.use(express.json());
app.use(express.urlencoded({ extended: true }));

// Healthcheck
app.get('/health', (req, res) => {
    const dbState = mongoose.connection.readyState === 1 ? 'connected' : 'disconnected';
    res.json({
        service: 'catalog-service',
        status: dbState === 'connected' ? 'healthy' : 'degraded',
        database: dbState
    });
});

// Mount catalog routes flexibly
app.use('/movies', catalogRoutes);
app.use('/admin/movies', catalogRoutes);
app.use('/api/movies', catalogRoutes);
app.use('/api/admin/movies', catalogRoutes);
app.use('/', catalogRoutes);

async function startServer() {
    try {
        await mongoose.connect(MONGODB_URI);
        console.log('[Catalog Service] Kết nối MongoDB (cineverse_catalog) thành công.');

        app.listen(PORT, '0.0.0.0', () => {
            console.log(`[Catalog Service] Đang chạy tại cổng ${PORT}`);
        });
    } catch (err) {
        console.error('[Catalog Service] Lỗi khởi động:', err.message);
        process.exit(1);
    }
}

if (process.env.NODE_ENV !== 'test') {
    startServer();
}

module.exports = app;
