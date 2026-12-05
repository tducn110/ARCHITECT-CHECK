require('dotenv').config();
const express = require('express');
const cors = require('cors');
const cookieParser = require('cookie-parser');
const { createProxyMiddleware, fixRequestBody } = require('http-proxy-middleware');
const { authenticate, requireAdmin, extractToken, invalidateSessionCache } = require('./middleware/authMiddleware');

const app = express();
const PORT = process.env.PORT || 8090;

const IDENTITY_SERVICE_URL = process.env.IDENTITY_SERVICE_URL || 'http://identity-service:5001';
const CATALOG_SERVICE_URL = process.env.CATALOG_SERVICE_URL || 'http://catalog-service:5002';
const ACTIVITY_SERVICE_URL = process.env.ACTIVITY_SERVICE_URL || 'http://user-activity-service:5003';
const PLAYBACK_SERVICE_URL = process.env.PLAYBACK_SERVICE_URL || 'http://playback-service:5004';
const PAYMENT_SERVICE_URL = process.env.PAYMENT_SERVICE_URL || 'http://payment-service:5005';

app.use(cors({ origin: true, credentials: true }));
app.use(cookieParser());

// Liveness check
app.get('/health', (req, res) => {
    res.json({
        service: 'api-gateway',
        status: 'healthy',
        timestamp: new Date().toISOString()
    });
});

// Chặn path traversal (`..`, `%2e%2e`) và mọi route nội bộ (/internal/*) từ phía client
function decodePathFully(rawPath) {
    let current = rawPath;
    for (let i = 0; i < 5; i++) {
        const next = decodeURIComponent(current);
        if (next === current) return current;
        current = next;
    }
    return null;
}

app.use((req, res, next) => {
    const rawPath = req.originalUrl.split('?')[0];
    let decoded;
    try {
        decoded = decodePathFully(rawPath);
    } catch (_err) {
        decoded = null;
    }
    if (decoded === null || decoded.includes('\\')) {
        return res.status(400).json({ success: false, message: 'Đường dẫn không hợp lệ.' });
    }
    const segments = decoded.split('/');
    if (segments.some((seg) => seg === '.' || seg === '..')) {
        return res.status(400).json({ success: false, message: 'Đường dẫn không hợp lệ.' });
    }
    if (segments.some((seg) => seg.toLowerCase() === 'internal')) {
        return res.status(404).json({ success: false, message: 'API route not found on Gateway' });
    }
    return next();
});

// SEC-01 Gate: Chặn hoàn toàn các bypass endpoint cũ ở cấp Gateway
app.all(['/api/auth/upgrade-vip', '/api/payment/simulate-success'], (req, res) => {
    return res.status(404).json({
        success: false,
        message: 'Endpoint không tồn tại hoặc đã bị gỡ bỏ theo chính sách bảo mật v2.'
    });
});

// Helper trích xuất Real Client IP (hỗ trợ Cloudflare, Nginx Reverse Proxy, direct IP)
function extractClientIp(req) {
    const cfIp = req.headers['cf-connecting-ip'];
    const xForwardedFor = req.headers['x-forwarded-for'];
    const xRealIp = req.headers['x-real-ip'];

    if (cfIp) return cfIp.trim();
    if (xForwardedFor) {
        return xForwardedFor.split(',')[0].trim();
    }
    if (xRealIp) return xRealIp.trim();
    return req.ip || req.socket?.remoteAddress || '127.0.0.1';
}

// Helper forward headers cho proxy - SEC-02 & IP Tracking:
// Chỉ đính kèm identity header khi Gateway đã xác thực, luôn forward real IP và User-Agent
function attachContextHeaders(proxyReq, req) {
    proxyReq.removeHeader('x-user-id');
    proxyReq.removeHeader('x-user-role');
    proxyReq.removeHeader('x-session-id');

    const clientIp = extractClientIp(req);
    const userAgent = req.headers['user-agent'] || 'unknown';

    proxyReq.setHeader('x-client-ip', clientIp);
    proxyReq.setHeader('x-client-user-agent', userAgent);

    if (req.user && req.user.id) {
        proxyReq.setHeader('x-user-id', String(req.user.id));
        proxyReq.setHeader('x-user-role', req.user.role || 'user');
        if (req.user.sessionId) {
            proxyReq.setHeader('x-session-id', req.user.sessionId);
        }
    }
    fixRequestBody(proxyReq, req);
}

// 1. Identity Service Routes
app.post('/api/auth/logout', (req, res, next) => {
    invalidateSessionCache(extractToken(req));
    res.on('finish', () => invalidateSessionCache(extractToken(req)));
    next();
});

app.use('/api/auth', authenticate(false), createProxyMiddleware({
    target: IDENTITY_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

// 2. Admin API: chỉ role admin (role đọc từ DB qua validate-session); mỗi nhóm thuộc đúng service sở hữu dữ liệu
const ADMIN_ROUTES = {
    '/api/admin/users': IDENTITY_SERVICE_URL,
    '/api/admin/logs': IDENTITY_SERVICE_URL,
    '/api/admin/movies': CATALOG_SERVICE_URL,
    '/api/admin/plans': PAYMENT_SERVICE_URL,
    '/api/admin/orders': PAYMENT_SERVICE_URL,
    '/api/admin/entitlements': PAYMENT_SERVICE_URL,
    '/api/admin/payment-stats': PAYMENT_SERVICE_URL,
    '/api/admin/activity-stats': ACTIVITY_SERVICE_URL
};
for (const [prefix, target] of Object.entries(ADMIN_ROUTES)) {
    app.use(prefix, authenticate(true), requireAdmin, createProxyMiddleware({
        target,
        pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
        changeOrigin: true,
        on: { proxyReq: attachContextHeaders }
    }));
}

// 3. Catalog Service Routes (G3)

app.use('/api/movies', authenticate(false), createProxyMiddleware({
    target: CATALOG_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

// 3. User Activity Service Routes (G3)
app.use('/api/favorites', authenticate(true), createProxyMiddleware({
    target: ACTIVITY_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

app.use('/api/history', authenticate(true), createProxyMiddleware({
    target: ACTIVITY_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

app.use('/api/preferences', authenticate(true), createProxyMiddleware({
    target: ACTIVITY_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

// 4. Playback Service Routes (G4)
app.use('/api/playback', authenticate(false), createProxyMiddleware({
    target: PLAYBACK_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

// 5. Payment Service Routes (G5)
app.use('/api/payment', authenticate(false), createProxyMiddleware({
    target: PAYMENT_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl.replace(/^\/api/, ''),
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

// 6. Webhook Ingress (SePay)
app.use('/webhooks/sepay', createProxyMiddleware({
    target: PAYMENT_SERVICE_URL,
    pathRewrite: (path, req) => req.originalUrl,
    changeOrigin: true,
    on: { proxyReq: attachContextHeaders }
}));

// Fallback 404 cho API chưa route
app.use('/api', (req, res) => {
    res.status(404).json({ success: false, message: 'API route not found on Gateway' });
});

app.listen(PORT, '0.0.0.0', () => {
    console.log(`[API Gateway / BFF] Đang lắng nghe tại cổng ${PORT}`);
});

module.exports = app;
