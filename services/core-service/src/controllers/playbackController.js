const jwt = require('jsonwebtoken');
const { pool } = require('../config/db');

const JWT_SECRET = process.env.JWT_SECRET || 'cineverse-v2-dev-secret-key-change-in-prod';

// 1. Cấp quyền xem và Playback Token
exports.authorizePlayback = async (req, res) => {
    try {
        const { movieId, episodeSlug, serverIndex = 0 } = req.body;
        const userId = req.headers['x-user-id'] || null;
        const userRole = req.headers['x-user-role'] || 'user';

        if (!movieId) {
            return res.status(400).json({ success: false, message: 'Thiếu movieId cần phát.' });
        }

        // Truy vấn trực tiếp bảng movies trong PostgreSQL
        let query = 'SELECT * FROM movies WHERE slug = $1 OR id = $1';
        let params = [movieId];
        if (!isNaN(Number(movieId))) {
            query += ' OR tmdb_id = $2';
            params.push(Number(movieId));
        }
        query += ' LIMIT 1';

        const movieRes = await pool.query(query, params);
        if (movieRes.rows.length === 0 || movieRes.rows[0].is_deleted) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim yêu cầu.' });
        }

        const movie = movieRes.rows[0];

        // SEC-TC-07: Phim ẩn/chưa xuất bản chỉ cho phép Admin xem
        if (!movie.is_published && userRole !== 'admin') {
            return res.status(404).json({
                success: false,
                message: 'Phim hiện chưa được xuất bản hoặc đã ngừng chiếu.'
            });
        }

        let canWatchFull = true;
        let isVipActive = false;
        const isVipRequired = Boolean(movie.is_vip);

        // Kiểm tra quyền VIP nếu phim yêu cầu VIP
        if (isVipRequired) {
            if (userRole === 'admin') {
                canWatchFull = true;
                isVipActive = true;
            } else if (userId) {
                const entRes = await pool.query('SELECT * FROM entitlements WHERE user_id = $1', [userId]);
                const ent = entRes.rows[0];
                if (ent && ent.is_vip && ent.vip_expires_at && new Date(ent.vip_expires_at) > new Date()) {
                    canWatchFull = true;
                    isVipActive = true;
                } else {
                    canWatchFull = false;
                    isVipActive = false;
                }
            } else {
                canWatchFull = false;
                isVipActive = false;
            }
        }

        const previewLimitSeconds = canWatchFull ? null : 300; // Khóa 5 phút cho Free/Khách

        // Ký Playback Token
        const playbackToken = jwt.sign(
            {
                userId: userId || 'anonymous',
                movieId: String(movie.id),
                episodeSlug: episodeSlug || 'full',
                canWatchFull,
                isVipActive,
                previewLimitSeconds,
                issuedAt: Date.now()
            },
            JWT_SECRET,
            { expiresIn: '6h' }
        );

        let servers = movie.danh_sach_server;
        if (typeof servers === 'string') {
            try { servers = JSON.parse(servers); } catch { servers = []; }
        }

        return res.json({
            success: true,
            movieId: movie.id,
            title: movie.title,
            isVipRequired,
            isVipActive,
            canWatchFull,
            previewLimitSeconds,
            playbackToken,
            servers: servers || []
        });
    } catch (error) {
        console.error('[Playback] Lỗi authorizePlayback:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Xác minh tính hợp lệ của Playback Token
exports.verifyPlaybackToken = async (req, res) => {
    try {
        const { token } = req.params;
        if (!token) {
            return res.status(400).json({ success: false, message: 'Thiếu playback token.' });
        }

        const payload = jwt.verify(token, JWT_SECRET);
        return res.json({
            success: true,
            valid: true,
            payload
        });
    } catch (err) {
        return res.status(401).json({
            success: false,
            valid: false,
            message: 'Playback token không hợp lệ hoặc đã hết hạn.'
        });
    }
};

// 3. Lấy thông tin quyền lợi xem phim của người dùng
exports.getUserEntitlement = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.query.userId || null;
        const userRole = req.headers['x-user-role'] || 'user';

        if (userRole === 'admin') {
            return res.json({
                success: true,
                isVip: true,
                role: 'admin',
                vipPlan: 'VIP Vĩnh Viễn (Admin)',
                vipExpiresAt: null
            });
        }

        if (!userId) {
            return res.json({
                success: true,
                isVip: false,
                role: 'guest',
                vipPlan: null,
                vipExpiresAt: null
            });
        }

        const result = await pool.query('SELECT * FROM entitlements WHERE user_id = $1', [userId]);
        const ent = result.rows[0];

        const isVip = Boolean(ent && ent.is_vip && ent.vip_expires_at && new Date(ent.vip_expires_at) > new Date());

        return res.json({
            success: true,
            isVip,
            role: userRole,
            vipPlan: isVip ? ent.vip_plan : null,
            vipExpiresAt: isVip ? ent.vip_expires_at : null
        });
    } catch (error) {
        console.error('[Playback] Lỗi getUserEntitlement:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};
