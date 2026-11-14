const jwt = require('jsonwebtoken');

const JWT_SECRET = process.env.JWT_SECRET || 'cineverse-v2-dev-secret-key-change-in-prod';

exports.authenticate = (required = true) => {
    return (req, res, next) => {
        // SEC-02: Luôn tẩy sạch các header định danh do client gửi lên nhằm chống header spoofing / giả mạo quyền
        delete req.headers['x-user-id'];
        delete req.headers['x-user-role'];
        delete req.headers['x-session-id'];
        req.user = null;

        let token = null;

        if (req.cookies && req.cookies.cineverse_token) {
            token = req.cookies.cineverse_token;
        } else if (req.headers.authorization && req.headers.authorization.startsWith('Bearer ')) {
            token = req.headers.authorization.split(' ')[1];
        }

        if (!token) {
            if (required) {
                return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
            }
            return next();
        }

        try {
            const decoded = jwt.verify(token, JWT_SECRET);
            req.user = decoded;

            // Đính kèm các header ngữ cảnh người dùng gửi tới microservice nội bộ
            req.headers['x-user-id'] = decoded.id;
            req.headers['x-user-role'] = decoded.role || 'user';
            req.headers['x-session-id'] = decoded.sessionId || '';

            return next();
        } catch (err) {
            if (required) {
                return res.status(401).json({ success: false, message: 'Phiên đăng nhập không hợp lệ hoặc đã hết hạn.' });
            }
            return next();
        }
    };
};

exports.requireAdmin = (req, res, next) => {
    if (!req.user || req.user.role !== 'admin') {
        return res.status(403).json({ success: false, message: 'Truy cập bị từ chối. Yêu cầu quyền quản trị viên.' });
    }
    return next();
};
