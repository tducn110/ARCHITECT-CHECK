const crypto = require('node:crypto');
const fs = require('node:fs/promises');
const path = require('node:path');
const bffService = require('../services/bffService');
const { text, choice, movieInput } = require('../utils/adminValidation');

// Trang /admin chỉ hiển thị; dữ liệu nằm ở identity (user, nhật ký), catalog (phim), payment (gói, đơn, VIP),
// user-activity (yêu thích). Mọi lời gọi qua gateway /api/admin/* (bffService.admin) với cookie của admin.

function httpError(message, status = 400) {
    return Object.assign(new Error(message), { status });
}

// id phim là UUID của catalog; id gói là mã gói; id user do identity cấp
function id(value, pattern = /^[\w-]{1,64}$/) {
    if (typeof value !== 'string' || !pattern.test(value)) throw httpError('Không tìm thấy dữ liệu.', 404);
    return value;
}

function pageQuery(req) {
    const q = text(req.query.q, 100);
    const page = req.query.page === undefined ? '1' : req.query.page;
    if (typeof page !== 'string' || !/^[1-9]\d{0,4}$/.test(page)) throw httpError('Trang không hợp lệ.');
    return { q, page: Number(page) };
}

const api = (req, method, apiPath, options) => bffService.admin(method, apiPath, req, options);

/** Ghi nhật ký admin (identity security_audit_logs) cho mọi thao tác ghi, kể cả khi thất bại */
async function audited(req, action, target, summary, work) {
    try {
        const result = await work();
        await api(req, 'post', '/logs', { data: { action, target: String(target), summary, status: 'success' } }).catch(() => {});
        return result;
    } catch (error) {
        await api(req, 'post', '/logs', { data: { action, target: String(target), summary, status: 'failed' } }).catch(() => {});
        throw error;
    }
}

function render(res, view, data = {}) {
    return res.render(`admin/${view}`, { layout: 'layouts/admin', title: 'CineVerse Admin', ...data });
}

/** Ghép VIP (payment) vào danh sách user (identity) */
async function withEntitlements(req, users) {
    if (!users.length) return users;
    const { entitlements } = await api(req, 'get', '/entitlements', { params: { userIds: users.map(u => u.id).join(',') } });
    const byUser = new Map(entitlements.map(e => [e.userId, e]));
    return users.map(u => {
        const e = byUser.get(u.id);
        return { ...u, isVip: Boolean(e && e.isVip), vipExpiresAt: e ? e.vipExpiresAt : null, vipPlan: e ? e.vipPlan : null };
    });
}

exports.dashboard = async (req, res) => {
    const [users, movies, payment, activity] = await Promise.all([
        api(req, 'get', '/users/stats'), api(req, 'get', '/movies/stats'),
        api(req, 'get', '/payment-stats'), api(req, 'get', '/activity-stats')
    ]);
    render(res, 'dashboard', {
        section: 'dashboard',
        stats: {
            users: users.total, admins: users.admins, blocked: users.blocked, vip: payment.vipActive,
            movies: movies.total, published: movies.published, favorites: activity.favorites
        },
        recentUsers: users.recent, recentMovies: movies.recent
    });
};

exports.users = async (req, res) => {
    const query = pageQuery(req);
    const role = choice(req.query.role || '', ['', 'user', 'admin']);
    const state = choice(req.query.state || '', ['', 'active', 'blocked', 'vip']);
    const params = { q: query.q || undefined, role: role || undefined, page: query.page, limit: 20 };
    if (state === 'active' || state === 'blocked') params.status = state;
    if (state === 'vip') {
        const { entitlements } = await api(req, 'get', '/entitlements', { params: { active: true } });
        params.ids = entitlements.map(e => e.userId).join(',') || '-';
    }
    const [list, plans] = await Promise.all([api(req, 'get', '/users', { params }), api(req, 'get', '/plans')]);
    const items = await withEntitlements(req, list.users);
    render(res, 'users', { section: 'users', ...query, role, state, items, total: list.total, pages: Math.ceil(list.total / 20), vipPlans: plans.plans });
};

exports.updateUser = async (req, res) => {
    const target = id(req.params.id);
    const role = choice(req.body.role, ['user', 'admin']);
    const isBlocked = choice(req.body.isBlocked, ['true', 'false']) === 'true';
    if (role === 'admin' && isBlocked) throw httpError('Hãy mở khóa trước khi cấp quyền admin.');
    const revision = text(req.body.revision, 64, true);
    const vipPlanAction = typeof req.body.vipPlanAction === 'string' ? req.body.vipPlanAction.trim() : 'keep';
    if (!/^[\w-]{1,50}$/.test(vipPlanAction)) throw httpError('Lựa chọn VIP không hợp lệ.');

    await audited(req, 'user.update', target, `Quyền: ${role}; VIP: ${vipPlanAction}; khóa: ${isBlocked}`, async () => {
        try {
            await api(req, 'patch', `/users/${encodeURIComponent(target)}`, { data: { role, isBlocked, revision } });
        } catch (error) {
            if (error.status === 409) throw httpError('Tài khoản admin được bảo vệ hoặc dữ liệu vừa thay đổi. Hãy tải lại danh sách.', 409);
            throw error;
        }
        if (vipPlanAction === 'remove') {
            await api(req, 'delete', `/entitlements/${encodeURIComponent(target)}`);
        } else if (vipPlanAction === 'lifetime') {
            await api(req, 'put', `/entitlements/${encodeURIComponent(target)}`, { data: { lifetime: true } });
        } else if (vipPlanAction !== 'keep') {
            await api(req, 'put', `/entitlements/${encodeURIComponent(target)}`, { data: { planCode: vipPlanAction } });
        }
    });
    res.redirect('/admin/users?saved=1');
};

exports.movies = async (req, res) => {
    const query = pageQuery(req);
    const type = choice(req.query.type || '', ['', 'single', 'series', 'hoathinh', 'tvshows']);
    const state = choice(req.query.state || '', ['', 'published', 'hidden', 'vip']);
    const list = await api(req, 'get', '/movies', {
        params: { q: query.q || undefined, type: type || undefined, state: state || undefined, page: query.page, limit: 20 }
    });
    render(res, 'movies', { section: 'movies', ...query, type, state, items: list.items, total: list.total, pages: Math.ceil(list.total / 20) });
};

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

exports.movieForm = async (req, res) => {
    const movie = req.params.id
        ? (await api(req, 'get', `/movies/${id(req.params.id, UUID)}`)).movie
        : { type: 'single', status: 'completed', isPublished: false, isVip: false, quality: 'HD', lang: 'Vietsub', danh_sach_server: [] };
    render(res, 'movieForm', { section: 'movies', movie, error: '' });
};

exports.saveMovie = async (req, res) => {
    const target = req.params.id ? id(req.params.id, UUID) : null;
    let data;
    try {
        data = movieInput(req.body);
        const revision = text(req.body.revision, 64);
        if (target && !revision) throw httpError('Phiên bản dữ liệu không hợp lệ.');
        const saved = await audited(req, target ? 'movie.update' : 'movie.create', target || data.slug,
            `${data.title} · ${data.isPublished ? 'Hiển thị' : 'Ẩn'} · ${data.isVip ? 'VIP' : 'Miễn phí'}`, async () => {
                const result = target
                    ? await api(req, 'put', `/movies/${target}`, { data: { ...data, revision } })
                    : await api(req, 'post', '/movies', { data });
                return result.movie;
            });
        res.redirect(`/admin/movies/${saved._id}/edit?saved=1`);
    } catch (error) {
        if (error.status === 409 && error.code !== 'SLUG_TAKEN') throw error;
        const isValidation = error.code === 'SLUG_TAKEN' || error.status === 400 || !data;
        if (!isValidation) throw error;
        const body = req.body;
        const fields = ['title', 'slug', 'origin_name', 'overview', 'year', 'type', 'status', 'poster_url', 'backdrop_url', 'trailer_url',
            'time', 'quality', 'lang', 'episode_current', 'episode_total', 'actor', 'director', 'genres', 'countries'];
        const movie = { _id: target, revision: typeof body.revision === 'string' ? body.revision : '',
            isVip: body.isVip === 'true', isPublished: body.isPublished === 'true', danh_sach_server: [] };
        for (const key of fields) movie[key] = typeof body[key] === 'string' ? body[key] : '';
        const submittedEpisodes = Array.isArray(body.episodes) ? body.episodes.filter(item => item && typeof item === 'object').slice(0, 200) : [];
        res.status(400);
        render(res, 'movieForm', { section: 'movies', movie, submittedEpisodes, error: error.message });
    }
};

exports.logs = async (req, res) => {
    const query = pageQuery(req);
    const list = await api(req, 'get', '/logs', { params: { q: query.q || undefined, page: query.page, limit: 20 } });
    render(res, 'logs', { section: 'logs', ...query, items: list.logs, total: list.total, pages: Math.ceil(list.total / 20) });
};

exports.upload = async (req, res) => {
    const buffer = req.body;
    if (!Buffer.isBuffer(buffer) || buffer.length < 12 || buffer.length > 5 * 1024 * 1024) throw httpError('Ảnh tối đa 5 MB.');
    let ext;
    if (buffer.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]))) ext = 'png';
    else if (buffer[0] === 255 && buffer[1] === 216 && buffer[2] === 255) ext = 'jpg';
    else if (buffer.toString('ascii', 0, 4) === 'RIFF' && buffer.toString('ascii', 8, 12) === 'WEBP') ext = 'webp';
    else throw httpError('Chỉ hỗ trợ ảnh PNG, JPEG hoặc WebP.');
    const name = `${crypto.randomUUID()}.${ext}`;
    const directory = path.join(__dirname, '../public/uploads/admin');
    await audited(req, 'image.upload', name, 'Tải ảnh lên thư viện phim', async () => {
        await fs.mkdir(directory, { recursive: true });
        await fs.writeFile(path.join(directory, name), buffer, { flag: 'wx' });
    });
    res.json({ url: `/uploads/admin/${name}` });
};

// ==========================================
// QUẢN TRỊ GÓI CƯỚC VIP (payment-service)
// ==========================================

const PLAN_CODE = /^[a-z0-9_-]{1,50}$/;

exports.plans = async (req, res) => {
    const { plans } = await api(req, 'get', '/plans');
    render(res, 'plans', { section: 'plans', plans: plans.map(p => ({ ...p, _id: p.code })), title: 'Quản lý Gói cước VIP' });
};

exports.planForm = async (req, res) => {
    let plan = {
        code: '', name: '', durationDays: 30, price: 49000, originalPrice: 69000,
        badge: '', description: '', features: [], isPopular: false, isActive: true, order: 0
    };
    if (req.params.id) {
        const code = id(req.params.id, PLAN_CODE);
        plan = (await api(req, 'get', '/plans')).plans.find(p => p.code === code);
        if (!plan) throw httpError('Không tìm thấy gói cước.', 404);
        plan._id = plan.code;
    }
    render(res, 'planForm', { section: 'plans', plan, editing: Boolean(plan._id), error: '' });
};

exports.savePlan = async (req, res) => {
    const target = req.params.id ? id(req.params.id, PLAN_CODE) : null;
    const { code, name, durationDays, price, originalPrice, badge, description, features, isPopular, isActive, order } = req.body;

    let parsedFeatures = [];
    if (Array.isArray(features)) {
        parsedFeatures = features.map(f => String(f).trim()).filter(Boolean);
    } else if (typeof features === 'string') {
        parsedFeatures = features.split('\n').map(f => f.trim()).filter(Boolean);
    }

    const planData = {
        code: String(code || '').trim().toLowerCase(),
        name: String(name || '').trim(),
        durationDays: Math.max(1, parseInt(durationDays, 10) || 30),
        price: Math.max(0, parseInt(price, 10) || 0),
        originalPrice: Math.max(0, parseInt(originalPrice, 10) || 0),
        badge: String(badge || '').trim(),
        description: String(description || '').trim(),
        features: parsedFeatures.length > 0 ? parsedFeatures : [
            'Xem toàn bộ kho phim VIP không giới hạn 5 phút',
            'Trải nghiệm 2 máy chủ phát Full HD / 4K',
            'Không quảng cáo ngắt quãng'
        ],
        isPopular: isPopular === 'true' || isPopular === true || isPopular === 'on',
        isActive: isActive === 'true' || isActive === true || isActive === 'on',
        order: parseInt(order, 10) || 0
    };

    if (!planData.code || !planData.name) {
        throw httpError('Vui lòng nhập đầy đủ mã gói và tên gói cước.');
    }

    await audited(req, target ? 'plan.update' : 'plan.create', planData.code,
        `${planData.name} · Giá: ${planData.price.toLocaleString('vi-VN')}đ · ${planData.durationDays} ngày`, () =>
            target ? api(req, 'put', `/plans/${target}`, { data: planData }) : api(req, 'post', '/plans', { data: planData }));

    res.redirect('/admin/plans?saved=1');
};

exports.togglePlan = async (req, res) => {
    const target = id(req.params.id, PLAN_CODE);
    const plan = (await api(req, 'get', '/plans')).plans.find(p => p.code === target);
    if (!plan) throw httpError('Không tìm thấy gói cước.', 404);

    const newStatus = !plan.isActive;
    await audited(req, 'plan.toggle', target, `Đổi trạng thái gói ${plan.name} -> ${newStatus ? 'Bật' : 'Tắt'}`, () =>
        api(req, 'put', `/plans/${target}`, { data: { ...plan, isActive: newStatus } }));

    if (req.xhr || (req.headers.accept && req.headers.accept.includes('application/json'))) {
        return res.json({ success: true, isActive: newStatus });
    }
    res.redirect('/admin/plans?saved=1');
};

exports.deletePlan = async (req, res) => {
    const target = id(req.params.id, PLAN_CODE);
    await audited(req, 'plan.delete', target, 'Xóa gói cước VIP', () => api(req, 'delete', `/plans/${target}`));
    res.redirect('/admin/plans?saved=1');
};

// ==========================================
// QUẢN TRỊ ĐƠN HÀNG THANH TOÁN (payment-service + identity)
// ==========================================

exports.orders = async (req, res) => {
    const query = pageQuery(req);
    const state = choice(req.query.state || '', ['', 'pending', 'completed', 'expired', 'failed']);
    const list = await api(req, 'get', '/orders', { params: { q: query.q || undefined, state: state || undefined, page: query.page, limit: 20 } });
    const userIds = [...new Set(list.items.map(o => o.userId))];
    const owners = userIds.length
        ? (await api(req, 'get', '/users', { params: { ids: userIds.join(','), limit: 100 } })).users
        : [];
    const byId = new Map(owners.map(u => [u.id, u]));
    const items = list.items.map(o => ({ ...o, transferContent: o.orderCode, user: byId.get(o.userId) || null }));
    render(res, 'orders', { section: 'orders', ...query, state, items, total: list.total, totalRevenue: list.totalRevenue, pages: Math.ceil(list.total / 20) });
};

exports.error = (error, req, res, _next) => {
    console.error('Admin:', error.message);
    const status = error.status || 500;
    const message = status < 500 ? error.message : 'Không thể hoàn tất yêu cầu. Vui lòng thử lại; kiểm tra nhật ký nếu bạn vừa lưu dữ liệu.';
    if (req.path === '/upload') return res.status(status).json({ error: message });
    res.status(status);
    render(res, 'error', { message, status });
};
