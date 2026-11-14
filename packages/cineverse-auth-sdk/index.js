const jwt = require('jsonwebtoken');

const COOKIE_NAME = 'cineverse_token';
const DEFAULT_MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000; // 7 ngày

/**
 * Xác định Cookie Options tuân thủ RFC 6265bis và CineVerse Security Contract.
 * - HTTPS / Reverse Proxy có TLS: bắt buộc secure: true
 * - Localhost / dev: cho phép secure: false
 */
function getCookieOptions(req, overrides = {}) {
    const isHttps = req ? (req.secure || req.headers?.['x-forwarded-proto'] === 'https') : false;
    const isProduction = process.env.NODE_ENV === 'production';

    let secure = isHttps;
    if (process.env.COOKIE_SECURE !== undefined) {
        secure = process.env.COOKIE_SECURE === 'true';
    } else if (isProduction && isHttps) {
        secure = true;
    }

    return {
        httpOnly: true,
        sameSite: 'lax',
        secure,
        maxAge: DEFAULT_MAX_AGE_MS,
        path: '/',
        ...overrides
    };
}

/**
 * Gán cookie phiên đăng nhập cho response
 */
function attachSession(res, token, req, overrides = {}) {
    if (!res || typeof res.cookie !== 'function') {
        throw new Error('attachSession yêu cầu Express Response hợp lệ.');
    }
    const options = getCookieOptions(req, overrides);
    res.cookie(COOKIE_NAME, token, options);
}

/**
 * Thu hồi cookie phiên đăng nhập
 */
function revokeSession(res, req) {
    if (!res || typeof res.clearCookie !== 'function') {
        throw new Error('revokeSession yêu cầu Express Response hợp lệ.');
    }
    const options = getCookieOptions(req);
    res.clearCookie(COOKIE_NAME, options);
}

/**
 * Xác minh phiên đăng nhập và thực thi bất biến Single Active Session (SEC-02).
 * Trả về { valid: boolean, decoded?: object, user?: object, reason?: string }
 */
async function verifySessionToken({ token, jwtSecret, getCurrentUser }) {
    if (!token) {
        return { valid: false, reason: 'NO_TOKEN' };
    }

    let decoded;
    try {
        decoded = jwt.verify(token, jwtSecret);
    } catch (err) {
        return { valid: false, reason: 'INVALID_TOKEN', error: err.message };
    }

    const tokenSessionId = decoded.sessionId;
    if (!tokenSessionId || typeof tokenSessionId !== 'string') {
        return { valid: false, reason: 'TOKEN_MISSING_SESSION_ID' };
    }

    if (typeof getCurrentUser !== 'function') {
        return { valid: true, decoded };
    }

    let user;
    try {
        user = await getCurrentUser(decoded);
    } catch (err) {
        return { valid: false, reason: 'USER_LOOKUP_FAILED', error: err.message };
    }

    if (!user || user.isBlocked) {
        return { valid: false, reason: 'USER_INVALID_OR_BLOCKED' };
    }

    const dbSessionId = user.activeSessionId || user.active_session_id;
    const isDbSessionActive = typeof dbSessionId === 'string' && dbSessionId.length > 0;

    // SEC-02 Invariant: Session ID trong token bắt buộc phải trùng khớp với session ID trong DB
    const isSessionValid = isDbSessionActive && tokenSessionId === dbSessionId;

    if (!isSessionValid) {
        return {
            valid: false,
            reason: 'SESSION_REVOKED_OR_REPLACED',
            tokenSessionId,
            dbSessionId
        };
    }

    return { valid: true, decoded, user };
}

/**
 * Express Middleware chuẩn hóa kiểm tra trạng thái đăng nhập
 */
function createAuthMiddleware({ getJwtSecret, getCurrentUser }) {
    return async (req, res, next) => {
        const token = req.cookies?.[COOKIE_NAME] ||
                      req.headers?.authorization?.replace(/^Bearer\s+/i, '');

        if (!token) {
            req.user = null;
            res.locals.user = null;
            return next();
        }

        const secret = typeof getJwtSecret === 'function' ? getJwtSecret() : getJwtSecret;
        const result = await verifySessionToken({
            token,
            jwtSecret: secret,
            getCurrentUser: (decoded) => getCurrentUser(decoded, req)
        });

        if (!result.valid) {
            revokeSession(res, req);
            req.user = null;
            res.locals.user = null;
            if (result.reason === 'SESSION_REVOKED_OR_REPLACED') {
                req.sessionReplaced = true;
            }
            return next();
        }

        req.sessionId = result.decoded.sessionId;
        req.user = result.user;
        res.locals.user = result.user;
        next();
    };
}

module.exports = {
    COOKIE_NAME,
    getCookieOptions,
    attachSession,
    revokeSession,
    verifySessionToken,
    createAuthMiddleware
};
