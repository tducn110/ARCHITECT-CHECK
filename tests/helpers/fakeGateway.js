// Gateway giả trong tiến trình cho test web (BFF). Giữ state trong bộ nhớ và mô phỏng hợp đồng HTTP mà
// services/bffService.js gọi tới: identity, catalog, activity, payment, playback và /api/admin/*.
// Quy tắc nghiệp vụ thật (HMAC webhook, giá, Argon2...) được test trong các crate Rust; ở đây chỉ cần đúng hình dạng dữ liệu.
const http = require('node:http');
const crypto = require('node:crypto');
const express = require('express');
const jwt = require('jsonwebtoken');

function createFakeGateway() {
    const state = {
        users: new Map(),          // id -> { id, username, email, password, role, isBlocked, activeSessionId, preferences, age, updatedAt }
        entitlements: new Map(),   // userId -> { isVip, vipExpiresAt, vipPlan }
        movies: new Map(),         // id -> document v1 (có danh_sach_server kèm link) + revision
        plans: [],
        orders: [],
        favorites: [],             // { userId, movie_id, title, ... }
        history: [],               // { userId, movieId, ... }
        subtitles: {},             // `${movieId}:${episodeSlug}` -> [SubtitleTrack]
        logs: [],
        webhooks: [],
        calls: []
    };
    const app = express();
    app.use(express.json());
    app.use((req, _res, next) => { state.calls.push(`${req.method} ${req.path}`); next(); });

    const now = () => new Date().toISOString();
    // isVip ở identity luôn false: web phải lấy VIP từ payment (/api/payment/entitlement) như service thật
    const publicUser = (u) => ({ id: u.id, _id: u.id, username: u.username, email: u.email, role: u.role, isVip: false,
        preferences: u.preferences || [], age: u.age ?? null, activeSessionId: u.activeSessionId });
    const token = (u) => jwt.sign({ id: u.id, sessionId: u.activeSessionId, role: u.role }, process.env.JWT_SECRET, { expiresIn: '1h' });
    // Mô phỏng gateway: verify JWT + validate-session (role và session đọc từ "DB")
    const currentUser = (req) => {
        const raw = (req.headers.cookie || '').split(';').map(s => s.trim()).find(s => s.startsWith('cineverse_token='));
        if (!raw) return null;
        try {
            const decoded = jwt.verify(raw.slice('cineverse_token='.length), process.env.JWT_SECRET, { algorithms: ['HS256'] });
            const u = state.users.get(decoded.id);
            if (!u || u.isBlocked || !u.activeSessionId || u.activeSessionId !== decoded.sessionId) return null;
            return u;
        } catch {
            return null;
        }
    };
    const auth = (req, res, next) => {
        req.user = currentUser(req);
        if (!req.user) return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        next();
    };
    const admin = (req, res, next) => auth(req, res, () => (req.user.role === 'admin'
        ? next() : res.status(403).json({ success: false, message: 'Yêu cầu quyền quản trị viên.' })));

    const helpers = {
        state,
        addUser({ username, email, password = 'Password-2026!', role = 'user', isBlocked = false, session = crypto.randomUUID() }) {
            const u = { id: crypto.randomBytes(12).toString('hex'), username, email, password, role, isBlocked,
                activeSessionId: session, preferences: [], age: null, updatedAt: now(), createdAt: now() };
            state.users.set(u.id, u);
            return u;
        },
        cookie: (u) => `cineverse_token=${token(u)}`,
        addMovie(doc) {
            const id = doc.id || crypto.randomUUID();
            const m = { isPublished: true, isVip: false, danh_sach_server: [], genres: [], ...doc, id, _id: id, revision: now(), createdAt: now() };
            state.movies.set(id, m);
            return m;
        },
        addSubtitles(movieIdOrSlug, episodeSlug, subs) {
            const m = state.movies.get(movieIdOrSlug) || [...state.movies.values()].find(x => x.slug === movieIdOrSlug);
            if (!m) throw new Error('addSubtitles: không tìm thấy phim ' + movieIdOrSlug);
            state.subtitles[`${m.id}:${episodeSlug}`] = subs;
        },
        addPlan(plan) {
            const p = { originalPrice: 0, badge: '', description: '', features: [], isPopular: false, isActive: true, order: 0, ...plan };
            p.id = p.code;
            state.plans.push(p);
            return p;
        }
    };

    // ---------- identity ----------
    app.post('/api/auth/register', (req, res) => {
        const { username, email, password } = req.body;
        if ([...state.users.values()].some(u => u.username === username || u.email === email)) {
            return res.status(409).json({ success: false, message: 'Tên người dùng hoặc email đã tồn tại.' });
        }
        const u = helpers.addUser({ username, email, password });
        res.status(201).json({ success: true, token: token(u), user: publicUser(u), message: 'Đăng ký tài khoản thành công.' });
    });
    app.post('/api/auth/login', (req, res) => {
        const { identifier, password } = req.body;
        const u = [...state.users.values()].find(x => x.username === identifier || x.email === identifier);
        if (!u || u.password !== password || u.isBlocked) {
            return res.status(401).json({ success: false, message: 'Tên đăng nhập hoặc mật khẩu không chính xác.' });
        }
        u.activeSessionId = crypto.randomUUID();
        res.json({ success: true, token: token(u), user: publicUser(u), redirectTo: '' });
    });
    app.post('/api/auth/logout', (req, res) => {
        const u = currentUser(req);
        if (u) u.activeSessionId = null;
        res.json({ success: true });
    });
    app.get('/api/auth/me', auth, (req, res) => res.json({ success: true, user: publicUser(req.user) }));
    app.post('/api/auth/onboarding', auth, (req, res) => {
        req.user.preferences = req.body.preferences;
        if (req.body.age !== undefined) req.user.age = req.body.age;
        res.json({ success: true, preferences: req.user.preferences, age: req.user.age });
    });

    // ---------- payment ----------
    const entitlementOf = (userId) => {
        const e = state.entitlements.get(userId);
        const active = Boolean(e && e.isVip && (!e.vipExpiresAt || new Date(e.vipExpiresAt) > new Date()));
        return { userId, isVip: active, vipExpiresAt: e ? e.vipExpiresAt : null, vipPlan: active ? e.vipPlan : null };
    };
    app.get('/api/payment/entitlement', auth, (req, res) => res.json({ success: true, entitlement: entitlementOf(req.user.id) }));
    app.get('/api/payment/plan-catalog', (_req, res) => res.json({ success: true, plans: state.plans.filter(p => p.isActive) }));
    app.post('/api/payment/create-order', auth, (req, res) => {
        const plan = state.plans.find(p => p.code === req.body.planCode && p.isActive);
        if (!plan) return res.status(404).json({ success: false, status: 404, message: 'Gói cước không tồn tại hoặc đã tạm dừng.' });
        const order = { orderCode: `CV${crypto.randomBytes(4).toString('hex').toUpperCase()}`, userId: req.user.id, planCode: plan.code,
            planName: plan.name, durationDays: plan.durationDays, amount: plan.price, paymentMethod: 'vietqr', status: 'pending', createdAt: now(),
            qrCodeUrl: `https://img.vietqr.io/image/MBBank-0987654321-compact2.png?amount=${plan.price}` };
        state.orders.push(order);
        res.status(201).json({ success: true, order });
    });
    app.get('/api/payment/check-status/:code', (req, res) => {
        const o = state.orders.find(x => x.orderCode === req.params.code);
        if (!o) return res.status(404).json({ success: false, message: 'Đơn hàng không tồn tại.' });
        res.json({ success: true, orderCode: o.orderCode, status: o.status, isCompleted: o.status === 'completed', isExpired: o.status === 'expired' });
    });
    app.post('/webhooks/sepay', (req, res) => {
        state.webhooks.push({ body: req.body, headers: req.headers });
        if (req.headers.authorization !== 'Apikey test-sepay-key') return res.status(401).json({ success: false, message: 'Chữ ký Webhook SePay không hợp lệ' });
        res.json({ success: true, message: 'Đã xử lý webhook.' });
    });

    // ---------- catalog ----------
    const legacyMovie = (m, withLinks = false) => ({
        ...m,
        danh_sach_server: m.danh_sach_server.map(s => ({ ...s, server_data: s.server_data.map(e => withLinks ? e : { name: e.name, slug: e.slug, filename: '' }) }))
    });
    const published = () => [...state.movies.values()].filter(m => m.isPublished);
    app.get('/api/movies', (req, res) => {
        const list = published();
        res.json({ success: true, total: list.length, page: 1, totalPages: 1, movies: list.map(m => legacyMovie(m)) });
    });
    app.get('/api/movies/search', (req, res) => {
        const q = String(req.query.q || '').toLowerCase();
        const list = published().filter(m => m.title.toLowerCase().includes(q));
        res.json({ success: true, total: list.length, page: 1, totalPages: 1, movies: list.map(m => legacyMovie(m)) });
    });
    app.get('/api/movies/:id', (req, res) => {
        const m = [...state.movies.values()].find(x => x.id === req.params.id || x.slug === req.params.id);
        if (!m || !m.isPublished) return res.status(404).json({ success: false });
        res.json({ success: true, movie: legacyMovie(m) });
    });
    app.get('/api/movies/:id/episodes/:episodeSlug/subtitles', (req, res) => {
        const m = [...state.movies.values()].find(x => x.id === req.params.id || x.slug === req.params.id);
        if (!m || !m.isPublished) return res.status(404).json({ success: false });
        const eps = (m.danh_sach_server || []).flatMap(s => s.server_data || []);
        if (!eps.some(e => e.slug === req.params.episodeSlug)) {
            return res.status(404).json({ success: false, code: 'EPISODE_NOT_FOUND' });
        }
        res.json({ success: true, subtitles: state.subtitles[`${m.id}:${req.params.episodeSlug}`] || [] });
    });

    // ---------- playback ----------
    app.post('/api/playback/authorize', (req, res) => {
        const m = state.movies.get(req.body.movieId) || [...state.movies.values()].find(x => x.slug === req.body.movieId);
        if (!m) return res.status(404).json({ success: false });
        const u = currentUser(req);
        const canWatchFull = !m.isVip || Boolean(u && (u.role === 'admin' || entitlementOf(u.id).isVip));
        res.json({ success: true, movieId: m.id, canWatchFull, servers: m.danh_sach_server.map(s => ({ server_name: s.server_name, server_type: s.server_type, server_data: s.server_data })) });
    });

    // ---------- activity ----------
    app.get('/api/favorites', auth, (req, res) => res.json({ success: true, favorites: state.favorites.filter(f => f.userId === req.user.id) }));
    app.post('/api/favorites', auth, (req, res) => {
        if (typeof req.body.movieId !== 'string') return res.status(422).json({ success: false });
        state.favorites = state.favorites.filter(f => !(f.userId === req.user.id && f.movie_id === req.body.movieId));
        const f = { userId: req.user.id, movie_id: req.body.movieId, title: req.body.title, poster_path: req.body.poster_path };
        state.favorites.push(f);
        res.json({ success: true, favorite: { movieId: f.movie_id, title: f.title } });
    });
    app.delete('/api/favorites/:movieId', auth, (req, res) => {
        state.favorites = state.favorites.filter(f => !(f.userId === req.user.id && f.movie_id === req.params.movieId));
        res.json({ success: true });
    });
    app.get('/api/history', auth, (req, res) => res.json({ success: true, history: state.history.filter(h => h.userId === req.user.id) }));
    app.post('/api/history', auth, (req, res) => {
        state.history = state.history.filter(h => !(h.userId === req.user.id && h.movieId === req.body.movieId));
        const h = { userId: req.user.id, ...req.body, updatedAt: now() };
        state.history.unshift(h);
        res.json({ success: true, history: h });
    });
    app.delete('/api/history/:movieId', auth, (req, res) => {
        state.history = state.history.filter(h => !(h.userId === req.user.id && h.movieId === req.params.movieId));
        res.json({ success: true });
    });

    // ---------- admin ----------
    const adminUser = (u) => ({ id: u.id, _id: u.id, username: u.username, email: u.email, role: u.role, isBlocked: u.isBlocked, createdAt: u.createdAt, revision: u.updatedAt });
    app.get('/api/admin/users/stats', admin, (_req, res) => {
        const users = [...state.users.values()];
        res.json({ success: true, total: users.length, admins: users.filter(u => u.role === 'admin').length,
            blocked: users.filter(u => u.isBlocked).length, recent: users.slice(-5).reverse().map(adminUser) });
    });
    app.get('/api/admin/users', admin, (req, res) => {
        let users = [...state.users.values()];
        if (req.query.ids) { const ids = new Set(String(req.query.ids).split(',')); users = users.filter(u => ids.has(u.id)); }
        if (req.query.role) users = users.filter(u => u.role === req.query.role);
        if (req.query.status) users = users.filter(u => u.isBlocked === (req.query.status === 'blocked'));
        res.json({ success: true, users: users.map(adminUser), total: users.length });
    });
    app.patch('/api/admin/users/:id', admin, (req, res) => {
        const u = state.users.get(req.params.id);
        if (!u || u.role === 'admin' || (req.body.revision && req.body.revision !== u.updatedAt)) {
            return res.status(409).json({ success: false, message: 'Không cập nhật được.' });
        }
        Object.assign(u, { isBlocked: req.body.isBlocked, role: req.body.role || 'user', activeSessionId: null, updatedAt: `${now()}#${Math.random()}` });
        res.json({ success: true, user: adminUser(u) });
    });
    app.get('/api/admin/logs', admin, (_req, res) => res.json({ success: true, logs: state.logs, total: state.logs.length }));
    app.post('/api/admin/logs', admin, (req, res) => {
        state.logs.unshift({ ...req.body, actorName: req.user.username, createdAt: now() });
        res.status(201).json({ success: true });
    });
    app.get('/api/admin/movies/stats', admin, (_req, res) => {
        const list = [...state.movies.values()];
        res.json({ success: true, total: list.length, published: list.filter(m => m.isPublished).length, recent: list.slice(-5) });
    });
    app.get('/api/admin/movies', admin, (_req, res) => {
        const list = [...state.movies.values()];
        res.json({ success: true, items: list, total: list.length });
    });
    app.get('/api/admin/movies/:id', admin, (req, res) => {
        const m = state.movies.get(req.params.id);
        if (!m) return res.status(404).json({ success: false, message: 'Không tìm thấy phim.' });
        res.json({ success: true, movie: m });
    });
    app.post('/api/admin/movies', admin, (req, res) => {
        if ([...state.movies.values()].some(m => m.slug === req.body.slug)) {
            return res.status(409).json({ success: false, code: 'SLUG_TAKEN', message: 'Slug này đã tồn tại. Hãy chọn slug khác.' });
        }
        res.status(201).json({ success: true, movie: helpers.addMovie(req.body) });
    });
    app.put('/api/admin/movies/:id', admin, (req, res) => {
        const m = state.movies.get(req.params.id);
        if (!m || req.body.revision !== m.revision) {
            return res.status(409).json({ success: false, code: 'REVISION_CONFLICT', message: 'Phim vừa bị thay đổi. Hãy mở lại trang để tránh ghi đè.' });
        }
        Object.assign(m, req.body, { revision: `${now()}#${Math.random()}` });
        res.json({ success: true, movie: m });
    });
    app.get('/api/admin/plans', admin, (_req, res) => res.json({ success: true, plans: state.plans }));
    app.post('/api/admin/plans', admin, (req, res) => res.status(201).json({ success: true, plan: helpers.addPlan(req.body) }));
    app.put('/api/admin/plans/:code', admin, (req, res) => {
        const p = state.plans.find(x => x.code === req.params.code);
        if (!p) return res.status(404).json({ success: false, message: 'Không tìm thấy gói cước.' });
        Object.assign(p, req.body, { id: req.body.code });
        res.json({ success: true, plan: p });
    });
    app.delete('/api/admin/plans/:code', admin, (req, res) => {
        state.plans = state.plans.filter(p => p.code !== req.params.code);
        res.json({ success: true });
    });
    app.get('/api/admin/orders', admin, (_req, res) => res.json({ success: true, items: state.orders, total: state.orders.length,
        totalRevenue: state.orders.filter(o => o.status === 'completed').reduce((n, o) => n + o.amount, 0) }));
    app.get('/api/admin/entitlements', admin, (req, res) => {
        const ids = req.query.userIds ? String(req.query.userIds).split(',') : [...state.entitlements.keys()];
        res.json({ success: true, entitlements: ids.map(entitlementOf).filter(e => req.query.userIds || e.isVip) });
    });
    app.put('/api/admin/entitlements/:userId', admin, (req, res) => {
        if (req.body.lifetime) {
            state.entitlements.set(req.params.userId, { isVip: true, vipExpiresAt: null, vipPlan: 'Vĩnh viễn' });
        } else {
            const plan = state.plans.find(p => p.code === req.body.planCode);
            if (!plan) return res.status(404).json({ success: false, message: 'Không tìm thấy gói cước.' });
            const current = entitlementOf(req.params.userId);
            const base = current.isVip && current.vipExpiresAt ? new Date(current.vipExpiresAt) : new Date();
            state.entitlements.set(req.params.userId, { isVip: true, vipPlan: plan.name,
                vipExpiresAt: new Date(base.getTime() + plan.durationDays * 86400000).toISOString() });
        }
        res.json({ success: true, entitlement: entitlementOf(req.params.userId) });
    });
    app.delete('/api/admin/entitlements/:userId', admin, (req, res) => {
        state.entitlements.set(req.params.userId, { isVip: false, vipExpiresAt: null, vipPlan: null });
        res.json({ success: true });
    });
    app.get('/api/admin/payment-stats', admin, (_req, res) => res.json({ success: true,
        vipActive: [...state.entitlements.keys()].filter(id => entitlementOf(id).isVip).length }));
    app.get('/api/admin/activity-stats', admin, (_req, res) => res.json({ success: true, favorites: state.favorites.length }));

    app.use((req, res) => res.status(404).json({ success: false, message: `fake gateway: ${req.method} ${req.path} chưa mô phỏng` }));

    const server = http.createServer(app);
    return {
        ...helpers,
        async start() {
            await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
            return `http://127.0.0.1:${server.address().port}`;
        },
        stop: () => new Promise(resolve => server.close(resolve))
    };
}

/**
 * Dựng gateway giả rồi mới nạp app (bffService đọc GATEWAY_URL lúc require). Trả { gateway, base, close }.
 */
async function startAppWithFakeGateway() {
    process.env.JWT_SECRET = process.env.JWT_SECRET_TEST || 'isolated-web-test-secret-never-use-in-production';
    const gateway = createFakeGateway();
    process.env.GATEWAY_URL = await gateway.start();
    const app = require('../../app');
    const server = await new Promise(resolve => { const s = app.listen(0, '127.0.0.1', () => resolve(s)); });
    return {
        gateway,
        base: `http://127.0.0.1:${server.address().port}`,
        close: async () => { await new Promise(resolve => server.close(resolve)); await gateway.stop(); }
    };
}

module.exports = { createFakeGateway, startAppWithFakeGateway };
