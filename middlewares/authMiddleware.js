const jwt = require('jsonwebtoken');
const User = require('../models/userModel');
const bffService = require('../services/bffService');

const COOKIE_NAME = 'cineverse_token';
const LEGACY_DEFAULT_SECRET = 'cineverse-v2-dev-secret-key-change-in-prod';

const COOKIE_OPTIONS = {
    httpOnly: true,
    sameSite: 'lax',
    secure: process.env.NODE_ENV === 'production',
    maxAge: 7 * 24 * 60 * 60 * 1000 // 7 ngày
};

const getJwtSecret = () => {
    const secret = process.env.JWT_SECRET;
    if (!secret) {
        throw new Error('JWT_SECRET chưa được cấu hình trong biến môi trường (.env).');
    }
    if (secret === LEGACY_DEFAULT_SECRET) {
        throw new Error('JWT_SECRET đang dùng giá trị mặc định công khai. Hãy đặt một secret ngẫu nhiên mới.');
    }
    return secret;
};

/**
 * Middleware kiểm tra trạng thái đăng nhập của người dùng cho mọi request (không bắt buộc đăng nhập)
 * Gán req.user và res.locals.user để các view EJS (header, footer...) tự động render đúng trạng thái
 */
const checkUser = async (req, res, next) => {
    const token = req.cookies ? req.cookies[COOKIE_NAME] : null;

    if (!token) {
        req.user = null;
        res.locals.user = null;
        return next();
    }

    try {
        const decoded = jwt.verify(token, getJwtSecret(), { algorithms: ['HS256'] });
        let user = null;

        // 1. Kiểm tra qua Identity Service thông qua Gateway
        try {
            const bffRes = await bffService.getCurrentUser(req);
            if (bffRes && bffRes.success && bffRes.user) {
                user = bffRes.user;
                user._id = user.id;
            }
        } catch (_) {}

        // Fallback kiểm tra local model (cho test v1)
        if (!user) {
            try {
                user = await User.findById(decoded.id).select('-password');
            } catch (_) {}
        }

        if (!user || user.isBlocked) {
            res.clearCookie(COOKIE_NAME, {
                httpOnly: true,
                sameSite: 'lax',
                secure: process.env.NODE_ENV === 'production'
            });
            req.user = null;
            res.locals.user = null;
            return next();
        }

        const currentSessionId = user.activeSessionId;
        const tokenSessionId = decoded.sessionId;

        const isTokenSessionValid = typeof tokenSessionId === 'string' && tokenSessionId.length > 0;
        const isDbSessionActive = typeof currentSessionId === 'string' && currentSessionId.length > 0;
        const isSessionValid = isDbSessionActive && isTokenSessionValid && tokenSessionId === currentSessionId;

        if (!isSessionValid) {
            res.clearCookie(COOKIE_NAME, {
                httpOnly: true,
                sameSite: 'lax',
                secure: process.env.NODE_ENV === 'production'
            });
            req.user = null;
            res.locals.user = null;

            if (isTokenSessionValid && isDbSessionActive && tokenSessionId !== currentSessionId) {
                req.sessionReplaced = true;
            }

            return next();
        }

        if (user.isVip && user.vipExpiresAt && new Date() > user.vipExpiresAt) {
            user.isVip = false;
            await User.findByIdAndUpdate(user._id, { isVip: false });
        }

        req.sessionId = tokenSessionId;
        req.user = user;
        res.locals.user = user;
    } catch (_err) {
        // Token hết hạn hoặc không hợp lệ -> xóa cookie
        res.clearCookie(COOKIE_NAME, {
            httpOnly: true,
            sameSite: 'lax',
            secure: process.env.NODE_ENV === 'production'
        });
        req.user = null;
        res.locals.user = null;
    }

    next();
};

/**
 * Helper kiểm tra an toàn URL redirect để ngăn chặn lỗi Open-Redirect
 */
const sanitizeRedirectUrl = (url) => {
    if (!url || typeof url !== 'string') {
        return '/';
    }
    const trimmed = url.trim();
    // Phải bắt đầu bằng / và không được bắt đầu bằng // hoặc chứa giao thức khác
    if (trimmed.startsWith('/') && !trimmed.startsWith('//') && !trimmed.startsWith('/\\')) {
        return trimmed;
    }
    return '/';
};

/**
 * Middleware bắt buộc đăng nhập (chỉ áp dụng cho các route cần bảo vệ như Favorites)
 */
const requireAuth = (req, res, next) => {
    if (req.user) {
        return next();
    }

    // Nếu là request dạng API hoặc AJAX (như /api/favorites/*)
    const isApiRequest = req.originalUrl.startsWith('/api/') ||
                         req.xhr ||
                         (req.headers.accept && req.headers.accept.includes('application/json'));

    if (req.sessionReplaced) {
        if (isApiRequest) {
            return res.status(401).json({
                success: false,
                code: 'SESSION_REPLACED',
                message: 'Tài khoản của bạn đã được đăng nhập trên một thiết bị khác.'
            });
        }
        return res.redirect('/login?reason=session_replaced');
    }

    if (isApiRequest) {
        return res.status(401).json({
            success: false,
            requireAuth: true,
            message: 'Vui lòng đăng nhập để thực hiện tính năng này.'
        });
    }

    // Nếu là truy cập trang giao diện web thông thường -> chuyển hướng đến trang /login
    const redirectUrl = sanitizeRedirectUrl(req.originalUrl);
    return res.redirect(`/login?redirect=${encodeURIComponent(redirectUrl)}`);
};

/**
 * Middleware phan quyen Admin (su dung sau requireAuth hoac doc lap)
 * - Chua dang nhap: giu hanh vi cua requireAuth (chuyen huong /login hoac tra 401 JSON)
 * - Da dang nhap nhung role !== 'admin': tra ve 403 (JSON cho API, plain-text cho web page)
 * - Nguoi dung la admin: tiep tuc next()
 */
const requireAdmin = (req, res, next) => {
    if (!req.user) {
        const isApiRequest = req.originalUrl.startsWith('/api/') ||
                             req.xhr ||
                             (req.headers.accept && req.headers.accept.includes('application/json'));

        if (isApiRequest) {
            return res.status(401).json({
                success: false,
                requireAuth: true,
                message: 'Vui lòng đăng nhập để thực hiện tính năng này.'
            });
        }

        const redirectUrl = sanitizeRedirectUrl(req.originalUrl);
        return res.redirect(`/login?redirect=${encodeURIComponent(redirectUrl)}`);
    }

    if (req.user.role !== 'admin') {
        const isApiRequest = req.originalUrl.startsWith('/api/') ||
                             req.xhr ||
                             (req.headers.accept && req.headers.accept.includes('application/json'));

        if (isApiRequest) {
            return res.status(403).json({
                success: false,
                code: 'FORBIDDEN',
                message: 'Bạn không có quyền truy cập tài nguyên này.'
            });
        }

        return res.status(403).type('text/plain').send('403 Forbidden: Yêu cầu quyền quản trị viên.');
    }

    next();
};

module.exports = {
    COOKIE_NAME,
    COOKIE_OPTIONS,
    getJwtSecret,
    checkUser,
    requireAuth,
    requireAdmin,
    sanitizeRedirectUrl
};
