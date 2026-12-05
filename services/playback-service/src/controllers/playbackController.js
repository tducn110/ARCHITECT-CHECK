const jwt = require('jsonwebtoken');
const axios = require('axios');
const Entitlement = require('../models/entitlementModel');

const CATALOG_SERVICE_URL = process.env.CATALOG_SERVICE_URL || 'http://catalog-service:5002';
const LEGACY_DEFAULT_SECRET = 'cineverse-v2-dev-secret-key-change-in-prod';
const JWT_SECRET = process.env.JWT_SECRET;
if (!JWT_SECRET || JWT_SECRET === LEGACY_DEFAULT_SECRET) {
    throw new Error('[Playback Service] JWT_SECRET chưa được cấu hình hoặc đang dùng giá trị mặc định công khai. Từ chối khởi động.');
}

function stripStreamLinks(server) {
    const episodes = Array.isArray(server && server.server_data) ? server.server_data : [];
    return {
        server_name: server && server.server_name,
        server_type: server && server.server_type,
        server_data: episodes.map((ep) => ({
            name: ep && ep.name,
            slug: ep && ep.slug
        }))
    };
}

/**
 * 1. Cấp quyền xem và Playback Token an toàn
 * POST /api/playback/authorize hoặc POST /authorize
 */
exports.authorizePlayback = async (req, res) => {
    try {
        const { movieId, episodeSlug, serverIndex = 0 } = req.body;
        const userId = req.headers['x-user-id'] || null;
        const userRole = req.headers['x-user-role'] || 'user';

        if (!movieId) {
            return res.status(400).json({ success: false, message: 'Thiếu movieId cần phát.' });
        }

        // Lấy nguồn phát từ Catalog Service (Internal API)
        let movieSource;
        try {
            const resp = await axios.get(`${CATALOG_SERVICE_URL}/internal/movies/${movieId}/source`, {
                timeout: 5000
            });
            movieSource = resp.data;
        } catch (catErr) {
            if (catErr.response && catErr.response.status === 404) {
                return res.status(404).json({ success: false, message: 'Không tìm thấy phim yêu cầu.' });
            }
            return res.status(502).json({ success: false, message: 'Không thể kết nối Catalog Service.' });
        }

        if (!movieSource || !movieSource.success) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy thông tin phim.' });
        }

        // SEC-TC-07: Phim ẩn/chưa xuất bản chỉ cho phép Admin xem
        if (!movieSource.isPublished && userRole !== 'admin') {
            return res.status(404).json({
                success: false,
                message: 'Phim hiện chưa được xuất bản hoặc đã ngừng chiếu.'
            });
        }

        let canWatchFull = true;
        let isVipActive = false;
        const isVipRequired = Boolean(movieSource.isVip);

        // Kiểm tra quyền VIP nếu phim yêu cầu VIP
        if (isVipRequired) {
            if (userRole === 'admin') {
                canWatchFull = true;
                isVipActive = true;
            } else if (userId) {
                const ent = await Entitlement.findOne({ userId });
                if (ent && ent.isVip && ent.vipExpiresAt && new Date(ent.vipExpiresAt) > new Date()) {
                    canWatchFull = true;
                    isVipActive = true;
                } else {
                    canWatchFull = false;
                    isVipActive = false;
                }
            } else {
                // Khách vãng lai
                canWatchFull = false;
                isVipActive = false;
            }
        }

        const previewLimitSeconds = canWatchFull ? null : 300; // Khóa 5 phút cho Free/Khách

        // Ký Playback Token chứng thực quyền phát
        const playbackToken = jwt.sign(
            {
                userId: userId || 'anonymous',
                movieId: String(movieSource.id),
                episodeSlug: episodeSlug || 'full',
                canWatchFull,
                isVipActive,
                previewLimitSeconds,
                issuedAt: Date.now()
            },
            JWT_SECRET,
            { expiresIn: '6h' }
        );

        // Chưa có quyền xem full: chỉ trả metadata server/tập, không lộ link phát
        const rawServers = Array.isArray(movieSource.danh_sach_server) ? movieSource.danh_sach_server : [];
        const servers = canWatchFull ? rawServers : rawServers.map(stripStreamLinks);

        return res.json({
            success: true,
            movieId: movieSource.id,
            title: movieSource.title,
            isVipRequired,
            isVipActive,
            canWatchFull,
            previewLimitSeconds,
            playbackToken,
            servers
        });
    } catch (error) {
        console.error('[Playback Service] Lỗi authorizePlayback:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

/**
 * 2. Xác minh tính hợp lệ của Playback Token
 * GET /token/verify/:token hoặc GET /api/playback/token/verify/:token
 */
exports.verifyPlaybackToken = async (req, res) => {
    try {
        const { token } = req.params;
        if (!token) {
            return res.status(400).json({ success: false, message: 'Thiếu playback token.' });
        }

        const payload = jwt.verify(token, JWT_SECRET, { algorithms: ['HS256'] });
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

/**
 * 3. Tra cứu quyền hạn (Entitlement) của người dùng hiện tại
 * GET /entitlement hoặc GET /api/playback/entitlement
 */
exports.getUserEntitlement = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'];
        const userRole = req.headers['x-user-role'] || 'user';

        if (!userId) {
            return res.json({
                success: true,
                isVip: false,
                role: 'guest',
                message: 'Khách vãng lai'
            });
        }

        if (userRole === 'admin') {
            return res.json({
                success: true,
                isVip: true,
                role: 'admin',
                vipPlan: 'ADMIN_PERMANENT'
            });
        }

        const ent = await Entitlement.findOne({ userId });
        const now = new Date();
        const isVip = Boolean(ent && ent.isVip && ent.vipExpiresAt && new Date(ent.vipExpiresAt) > now);

        return res.json({
            success: true,
            userId,
            isVip,
            vipExpiresAt: ent?.vipExpiresAt || null,
            vipPlan: ent?.vipPlan || null
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};
