const crypto = require('crypto');
const jwt = require('jsonwebtoken');

const LEGACY_DEFAULT_SECRET = 'cineverse-v2-dev-secret-key-change-in-prod';
const JWT_SECRET = process.env.JWT_SECRET;
if (!JWT_SECRET || JWT_SECRET === LEGACY_DEFAULT_SECRET) {
    throw new Error('[API Gateway] JWT_SECRET chưa được cấu hình hoặc đang dùng giá trị mặc định công khai. Từ chối khởi động.');
}

const IDENTITY_SERVICE_URL = process.env.IDENTITY_SERVICE_URL || 'http://identity-service:5001';
const SESSION_CACHE_TTL_MS = Number(process.env.SESSION_CACHE_TTL_MS || 5000);
const SESSION_CACHE_MAX = 10000;
const sessionCache = new Map();

const tokenKey = (token) => crypto.createHash('sha256').update(token).digest('hex');

// Hỏi Identity Service xem token còn gắn với phiên đang hoạt động (activeSessionId) hay không
async function validateSession(token) {
    const key = tokenKey(token);
    const cached = sessionCache.get(key);
    if (cached && cached.expiresAt > Date.now()) {
        return cached.user;
    }

    let user = null;
    try {
        const resp = await fetch(`${IDENTITY_SERVICE_URL}/internal/validate-session`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ token }),
            signal: AbortSignal.timeout(5000)
        });
        const data = await resp.json().catch(() => null);
        if (resp.ok && data && data.valid && data.user) {
            user = data.user;
        }
    } catch (err) {
        console.error('[API Gateway] Lỗi xác thực phiên với Identity Service:', err.message);
        return null;
    }

    if (sessionCache.size >= SESSION_CACHE_MAX) {
        sessionCache.clear();
    }
    sessionCache.set(key, { user, expiresAt: Date.now() + SESSION_CACHE_TTL_MS });
    return user;
}

exports.invalidateSessionCache = (token) => {
    if (token) sessionCache.delete(tokenKey(token));
};

exports.extractToken = (req) => {
    if (req.cookies && req.cookies.cineverse_token) {
        return req.cookies.cineverse_token;
    }
    if (req.headers.authorization && req.headers.authorization.startsWith('Bearer ')) {
        return req.headers.authorization.split(' ')[1];
    }
    return null;
};

exports.authenticate = (required = true) => {
    return async (req, res, next) => {
        // SEC-02: Luôn tẩy sạch các header định danh do client gửi lên nhằm chống header spoofing / giả mạo quyền
        delete req.headers['x-user-id'];
        delete req.headers['x-user-role'];
        delete req.headers['x-session-id'];
        req.user = null;

        const token = exports.extractToken(req);
        const reject = (message) => {
            if (required) {
                return res.status(401).json({ success: false, message });
            }
            return next();
        };

        if (!token) {
            return reject('Vui lòng đăng nhập.');
        }

        let decoded;
        try {
            decoded = jwt.verify(token, JWT_SECRET, { algorithms: ['HS256'] });
        } catch (_err) {
            return reject('Phiên đăng nhập không hợp lệ hoặc đã hết hạn.');
        }

        if (!decoded || !decoded.id || typeof decoded.sessionId !== 'string' || !decoded.sessionId) {
            return reject('Phiên đăng nhập không hợp lệ hoặc đã hết hạn.');
        }

        // Thu hồi phiên: token phải khớp activeSessionId hiện tại và tài khoản chưa bị khóa
        const sessionUser = await validateSession(token);
        if (!sessionUser || String(sessionUser.id) !== String(decoded.id)) {
            return reject('Phiên đăng nhập đã bị thu hồi hoặc đã hết hạn.');
        }

        // Vai trò lấy từ cơ sở dữ liệu Identity, không tin vào claim trong token
        req.user = {
            id: String(sessionUser.id),
            role: sessionUser.role || 'user',
            sessionId: decoded.sessionId
        };

        req.headers['x-user-id'] = req.user.id;
        req.headers['x-user-role'] = req.user.role;
        req.headers['x-session-id'] = req.user.sessionId;

        return next();
    };
};

exports.requireAdmin = (req, res, next) => {
    if (!req.user || req.user.role !== 'admin') {
        return res.status(403).json({ success: false, message: 'Truy cập bị từ chối. Yêu cầu quyền quản trị viên.' });
    }
    return next();
};
