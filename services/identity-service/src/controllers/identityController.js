const crypto = require('crypto');
const jwt = require('jsonwebtoken');
const bcrypt = require('bcryptjs');
const { pool } = require('../config/db');

const JWT_SECRET = process.env.JWT_SECRET || 'cineverse-v2-dev-secret-key-change-in-prod';
const JWT_EXPIRES_IN = process.env.JWT_EXPIRES_IN || '7d';

const GENRE_MAP = {
    'hanh-dong': 'Hành động',
    'tinh-cam': 'Tình cảm',
    'hoat-hinh': 'Hoạt hình',
    'vien-tuong': 'Viễn tưởng',
    'hai-huoc': 'Hài hước',
    'kinh-di': 'Kinh dị',
    'phieu-luu': 'Phiêu lưu',
    'bi-an': 'Bí ẩn',
    'gia-dinh': 'Gia đình',
    'toi-pham': 'Tội phạm',
    'gia-tuong': 'Giả tưởng',
    'chien-tranh': 'Chiến tranh',
    'tai-lieu': 'Tài liệu',
    'chinh-kich': 'Chính kịch'
};

function generateToken(user, sessionId) {
    return jwt.sign(
        {
            id: user.id.toString(),
            role: user.role,
            sessionId: sessionId
        },
        JWT_SECRET,
        { expiresIn: JWT_EXPIRES_IN }
    );
}

function formatUser(row) {
    return {
        id: row.id,
        _id: row.id,
        username: row.username,
        email: row.email,
        role: row.role || 'user',
        isVip: Boolean(row.is_vip),
        vipExpiresAt: row.vip_expires_at,
        vipPlan: row.vip_plan,
        preferences: Array.isArray(row.preferences) ? row.preferences : [],
        age: row.age,
        activeSessionId: row.active_session_id
    };
}

// Helper trích xuất IP và User-Agent thực từ header do Gateway hoặc Proxy chuyển tiếp
function getClientIp(req) {
    return req.headers['x-client-ip'] ||
           req.headers['cf-connecting-ip'] ||
           (req.headers['x-forwarded-for'] ? req.headers['x-forwarded-for'].split(',')[0].trim() : null) ||
           req.headers['x-real-ip'] ||
           req.socket?.remoteAddress ||
           '127.0.0.1';
}

function getUserAgent(req) {
    return req.headers['x-client-user-agent'] || req.headers['user-agent'] || 'unknown';
}

// Ghi nhật ký kiểm toán bảo mật (Audit Log)
async function recordAuditLog({ userId = null, eventType, ipAddress, userAgent, metadata = {}, isSuspicious = false }) {
    try {
        await pool.query(
            `INSERT INTO security_audit_logs (user_id, event_type, ip_address, user_agent, metadata, is_suspicious, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, NOW())`,
            [userId, eventType, ipAddress, userAgent, JSON.stringify(metadata), isSuspicious]
        );
    } catch (err) {
        console.error('[Identity Audit] Lỗi ghi security_audit_log:', err.message);
    }
}

// 1. Đăng ký tài khoản
exports.register = async (req, res) => {
    try {
        const ipAddress = getClientIp(req);
        const userAgent = getUserAgent(req);

        // Anti-abuse: Giới hạn tối đa 5 tài khoản đăng ký từ 1 IP trong 1 giờ (áp dụng cho external IP)
        if (ipAddress !== '127.0.0.1' && ipAddress !== '::1' && !ipAddress.startsWith('172.') && !ipAddress.startsWith('10.')) {
            const recentRegs = await pool.query(
                `SELECT COUNT(*) as reg_count FROM security_audit_logs 
                 WHERE ip_address = $1 AND event_type = 'REGISTER_SUCCESS' AND created_at > NOW() - INTERVAL '1 hour'`,
                [ipAddress]
            );
            if (parseInt(recentRegs.rows[0].reg_count) >= 5) {
                await recordAuditLog({
                    eventType: 'SUSPICIOUS_ATTEMPT',
                    ipAddress,
                    userAgent,
                    metadata: { reason: 'Registration flood limit reached' },
                    isSuspicious: true
                });
                return res.status(429).json({
                    success: false,
                    message: 'IP của bạn đã đăng ký quá nhiều tài khoản. Vui lòng thử lại sau 1 giờ.'
                });
            }
        }

        const { username, email, password } = req.body;
        if (!username || !email || !password) {
            return res.status(400).json({ success: false, message: 'Vui lòng điền đầy đủ thông tin.' });
        }

        const cleanEmail = email.toLowerCase().trim();
        const cleanUsername = username.toLowerCase().trim();

        const dupCheck = await pool.query(
            'SELECT email, username FROM users WHERE email = $1 OR username = $2 LIMIT 1',
            [cleanEmail, cleanUsername]
        );

        if (dupCheck.rows.length > 0) {
            const existing = dupCheck.rows[0];
            return res.status(400).json({
                success: false,
                message: existing.email === cleanEmail
                    ? 'Email này đã được sử dụng.'
                    : 'Tên người dùng này đã tồn tại.'
            });
        }

        const salt = await bcrypt.genSalt(10);
        const hashedPassword = await bcrypt.hash(password, salt);
        const userId = crypto.randomUUID().replace(/-/g, '').slice(0, 24);
        const sessionId = crypto.randomUUID();

        const insertRes = await pool.query(
            `INSERT INTO users (id, username, email, password, active_session_id, role, is_vip, preferences)
             VALUES ($1, $2, $3, $4, $5, 'user', FALSE, '[]'::jsonb)
             RETURNING *`,
            [userId, cleanUsername, cleanEmail, hashedPassword, sessionId]
        );

        const newUser = insertRes.rows[0];
        const token = generateToken(newUser, sessionId);

        // Ghi log kiểm toán đăng ký thành công
        await recordAuditLog({
            userId: newUser.id,
            eventType: 'REGISTER_SUCCESS',
            ipAddress,
            userAgent,
            metadata: { username: newUser.username, email: newUser.email }
        });

        return res.status(201).json({
            success: true,
            message: 'Đăng ký thành công.',
            token,
            redirectTo: '/onboarding',
            user: formatUser(newUser)
        });
    } catch (error) {
        console.error('[Identity Service] Lỗi register:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Đăng nhập
exports.login = async (req, res) => {
    try {
        const ipAddress = getClientIp(req);
        const userAgent = getUserAgent(req);

        // Anti-brute-force: Kiểm tra số lần đăng nhập thất bại từ IP này trong 15 phút qua (áp dụng cho external IP)
        let failedCount = 0;
        if (ipAddress !== '127.0.0.1' && ipAddress !== '::1' && !ipAddress.startsWith('172.') && !ipAddress.startsWith('10.')) {
            const failedAttemptsRes = await pool.query(
                `SELECT COUNT(*) as failed_count 
                 FROM security_audit_logs 
                 WHERE ip_address = $1 
                   AND event_type = 'LOGIN_FAILED' 
                   AND created_at > NOW() - INTERVAL '15 minutes'`,
                [ipAddress]
            );
            failedCount = parseInt(failedAttemptsRes.rows[0].failed_count) || 0;
            if (failedCount >= 5) {
                await recordAuditLog({
                    eventType: 'SUSPICIOUS_ATTEMPT',
                    ipAddress,
                    userAgent,
                    metadata: { reason: 'Rate limit exceeded: too many failed logins', failedCount },
                    isSuspicious: true
                });
                return res.status(429).json({
                    success: false,
                    message: 'IP của bạn đã thực hiện quá nhiều lần đăng nhập không thành công. Vui lòng chờ 15 phút trước khi thử lại.'
                });
            }
        }

        const { identifier, password } = req.body;
        if (!identifier || !password) {
            return res.status(400).json({ success: false, message: 'Vui lòng nhập tài khoản và mật khẩu.' });
        }

        const cleanIdentifier = identifier.toLowerCase().trim();
        const userRes = await pool.query(
            'SELECT * FROM users WHERE email = $1 OR username = $1 LIMIT 1',
            [cleanIdentifier]
        );

        if (userRes.rows.length === 0) {
            await recordAuditLog({
                eventType: 'LOGIN_FAILED',
                ipAddress,
                userAgent,
                metadata: { identifier: cleanIdentifier, reason: 'user_not_found' },
                isSuspicious: failedCount >= 3
            });
            return res.status(401).json({ success: false, message: 'Tài khoản hoặc mật khẩu không đúng.' });
        }

        const user = userRes.rows[0];

        if (user.is_blocked) {
            await recordAuditLog({
                userId: user.id,
                eventType: 'BLOCKED_ACCESS',
                ipAddress,
                userAgent,
                metadata: { username: user.username },
                isSuspicious: true
            });
            return res.status(403).json({ success: false, message: 'Tài khoản của bạn đã bị khóa. Vui lòng liên hệ quản trị viên.' });
        }

        const isMatch = await bcrypt.compare(password, user.password);
        if (!isMatch) {
            await recordAuditLog({
                userId: user.id,
                eventType: 'LOGIN_FAILED',
                ipAddress,
                userAgent,
                metadata: { username: user.username, reason: 'wrong_password' },
                isSuspicious: failedCount >= 3
            });
            return res.status(401).json({ success: false, message: 'Tài khoản hoặc mật khẩu không đúng.' });
        }

        // Tạo phiên đăng nhập duy nhất (Single-device session) - Thu hồi phiên cũ trên thiết bị khác
        const sessionId = crypto.randomUUID();
        await pool.query('UPDATE users SET active_session_id = $1 WHERE id = $2', [sessionId, user.id]);

        user.active_session_id = sessionId;
        const token = generateToken(user, sessionId);

        // Ghi log kiểm toán đăng nhập thành công kèm IP & User-Agent
        await recordAuditLog({
            userId: user.id,
            eventType: 'LOGIN_SUCCESS',
            ipAddress,
            userAgent,
            metadata: { username: user.username, sessionId }
        });

        const prefs = Array.isArray(user.preferences) ? user.preferences : [];
        const needsOnboarding = prefs.length === 0 && !user.age;
        const redirectTo = needsOnboarding ? '/onboarding' : '/';

        return res.json({
            success: true,
            message: 'Đăng nhập thành công.',
            token,
            redirectTo,
            user: formatUser(user)
        });
    } catch (error) {
        console.error('[Identity Service] Lỗi login:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 3. Đăng xuất
exports.logout = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.user?.id;
        const ipAddress = getClientIp(req);
        const userAgent = getUserAgent(req);

        if (userId) {
            await pool.query('UPDATE users SET active_session_id = NULL WHERE id = $1', [userId]);
            await recordAuditLog({
                userId,
                eventType: 'LOGOUT',
                ipAddress,
                userAgent
            });
        }
        return res.json({ success: true, message: 'Đăng xuất thành công.' });
    } catch (error) {
        console.error('[Identity Service] Lỗi logout:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 4. Lấy thông tin user hiện tại (GET /api/auth/me)
exports.getCurrentUser = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.user?.id;
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Chưa xác thực.' });
        }

        const userRes = await pool.query('SELECT * FROM users WHERE id = $1', [userId]);
        if (userRes.rows.length === 0 || userRes.rows[0].is_blocked) {
            return res.status(401).json({ success: false, message: 'Tài khoản không tồn tại hoặc đã bị khóa.' });
        }

        let user = userRes.rows[0];

        // Kiểm tra hết hạn VIP tự động
        if (user.is_vip && user.vip_expires_at && new Date() > new Date(user.vip_expires_at)) {
            await pool.query('UPDATE users SET is_vip = FALSE, vip_plan = NULL WHERE id = $1', [user.id]);
            user.is_vip = false;
            user.vip_plan = null;
        }

        return res.json({
            success: true,
            user: formatUser(user)
        });
    } catch (error) {
        console.error('[Identity Service] Lỗi getCurrentUser:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 5. Khảo sát sở thích (POST /api/auth/onboarding)
exports.postOnboarding = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.user?.id;
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        let rawGenres = req.body.genres || req.body.preferences || [];
        if (typeof rawGenres === 'string') rawGenres = [rawGenres];

        const normalized = rawGenres.map(g => {
            if (typeof g !== 'string') return null;
            const clean = g.trim();
            const lower = clean.toLowerCase();
            if (GENRE_MAP[lower]) return GENRE_MAP[lower];
            return clean;
        }).filter(Boolean);

        const uniqueGenres = Array.from(new Set(normalized));

        if (uniqueGenres.length < 3) {
            return res.status(400).json({ success: false, message: 'Vui lòng chọn ít nhất 3 thể loại yêu thích.' });
        }
        if (uniqueGenres.length > 5) {
            return res.status(400).json({ success: false, message: 'Chỉ được chọn tối đa 5 thể loại.' });
        }

        let parsedAge = null;
        const age = req.body.age;
        if (age !== undefined && age !== null && String(age).trim() !== '') {
            parsedAge = Number(age);
            if (isNaN(parsedAge) || parsedAge < 1 || parsedAge > 120) {
                return res.status(400).json({ success: false, message: 'Độ tuổi không hợp lệ (từ 1 đến 120).' });
            }
        }

        const updateRes = await pool.query(
            'UPDATE users SET preferences = $1::jsonb, age = $2, updated_at = NOW() WHERE id = $3 RETURNING *',
            [JSON.stringify(uniqueGenres), parsedAge, userId]
        );

        return res.json({
            success: true,
            message: 'Lưu sở thích thành công.',
            preferences: updateRes.rows.length > 0 ? updateRes.rows[0].preferences : uniqueGenres,
            age: updateRes.rows.length > 0 ? updateRes.rows[0].age : parsedAge,
            redirectTo: '/'
        });
    } catch (error) {
        console.error('[Identity Service] Lỗi postOnboarding:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 6. Xác thực Token & Session (Internal Service API cho Gateway)
exports.validateSession = async (req, res) => {
    try {
        const { token } = req.body;
        if (!token) {
            return res.status(401).json({ valid: false, message: 'Missing token' });
        }

        const decoded = jwt.verify(token, JWT_SECRET);
        const userRes = await pool.query('SELECT id, role, is_vip, username, active_session_id, is_blocked FROM users WHERE id = $1', [decoded.id]);

        if (userRes.rows.length === 0 || userRes.rows[0].is_blocked) {
            return res.status(401).json({ valid: false, message: 'User blocked or deleted' });
        }

        const user = userRes.rows[0];

        // So khớp activeSessionId để đảm bảo 1 tài khoản chỉ đăng nhập 1 thiết bị
        if (decoded.sessionId && user.active_session_id && decoded.sessionId !== user.active_session_id) {
            return res.status(401).json({ valid: false, message: 'Session superseded by newer login' });
        }

        return res.json({
            valid: true,
            user: {
                id: user.id.toString(),
                role: user.role,
                isVip: Boolean(user.is_vip),
                username: user.username
            }
        });
    } catch (error) {
        return res.status(401).json({ valid: false, message: error.message });
    }
};

// 7. Lấy danh sách Security Audit Logs (Dành cho Admin kiểm soát gian lận và IP bất thường)
exports.getAuditLogs = async (req, res) => {
    try {
        const userRole = req.headers['x-user-role'] || 'user';
        if (userRole !== 'admin') {
            return res.status(403).json({ success: false, message: 'Yêu cầu quyền admin.' });
        }

        const page = Math.max(1, parseInt(req.query.page) || 1);
        const limit = Math.min(100, Math.max(1, parseInt(req.query.limit) || 20));
        const offset = (page - 1) * limit;

        const countRes = await pool.query('SELECT COUNT(*) as total FROM security_audit_logs');
        const total = parseInt(countRes.rows[0].total) || 0;

        const result = await pool.query(
            `SELECT l.*, u.username 
             FROM security_audit_logs l
             LEFT JOIN users u ON l.user_id = u.id
             ORDER BY l.created_at DESC
             LIMIT $1 OFFSET $2`,
            [limit, offset]
        );

        return res.json({
            success: true,
            total,
            page,
            limit,
            logs: result.rows
        });
    } catch (error) {
        console.error('[Identity Audit] Lỗi getAuditLogs:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};
