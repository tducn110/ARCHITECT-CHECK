const bffService = require('../services/bffService');

// movieId có thể là TMDB id (số), id catalog (UUID) hoặc id v1 (hex)
const validMovieId = (value) => (typeof value === 'string' || typeof value === 'number') && /^[\w-]{1,128}$/.test(String(value));

const requireLogin = (req, res) => {
    if (req.user) return false;
    res.status(401).json({ success: false, requireAuth: true, message: 'Vui lòng đăng nhập để dùng lịch sử xem.' });
    return true;
};

const gatewayError = (res, error, action) => {
    console.error(`Lỗi khi ${action}:`, error.message);
    return res.status(502).json({ success: false, message: `Không thể ${action} lúc này. Vui lòng thử lại.` });
};

/**
 * 1. Lưu hoặc cập nhật vị trí xem phim của người dùng hiện tại (Upsert)
 * POST /api/history
 */
exports.saveHistory = async (req, res) => {
    if (requireLogin(req, res)) return;
    const { movieId, movieTitle, posterUrl, episode, currentTime, duration } = req.body;
    if (!validMovieId(movieId)) {
        return res.status(400).json({ success: false, message: 'movieId không hợp lệ.' });
    }
    try {
        const activityRes = await bffService.saveWatchProgress({
            movieId: String(movieId),
            movieTitle: movieTitle ? String(movieTitle).trim().slice(0, 255) : 'Không có tiêu đề',
            posterUrl: posterUrl ? String(posterUrl).trim().slice(0, 255) : '',
            episode: episode ? String(episode).trim().slice(0, 64) : 'Tập 1',
            currentTime: Math.max(0, Math.floor(Number(currentTime) || 0)),
            duration: Math.max(0, Math.floor(Number(duration) || 0)),
            tmdbId: /^\d{1,9}$/.test(String(movieId)) ? Number(movieId) : undefined
        }, req);
        return res.json({
            success: true,
            message: 'Đã lưu lịch sử xem thành công.',
            data: activityRes && (activityRes.history || activityRes.data)
        });
    } catch (error) {
        return gatewayError(res, error, 'lưu lịch sử xem');
    }
};

/**
 * 2. Lấy danh sách toàn bộ phim đang xem dở của người dùng hiện tại
 * GET /api/history
 */
exports.getHistoryList = async (req, res) => {
    if (requireLogin(req, res)) return;
    try {
        const limit = Math.min(50, Math.max(1, Number(req.query.limit) || 20));
        const list = (await bffService.getWatchHistory(req)).slice(0, limit);
        return res.json({ success: true, count: list.length, data: list });
    } catch (error) {
        return gatewayError(res, error, 'tải lịch sử xem');
    }
};

/**
 * 3. Lấy vị trí xem dở của một bộ phim cụ thể
 * GET /api/history/:movieId
 */
exports.getMovieHistory = async (req, res) => {
    if (requireLogin(req, res)) return;
    const movieId = req.params.movieId;
    if (!validMovieId(movieId)) {
        return res.status(400).json({ success: false, message: 'movieId không hợp lệ.' });
    }
    try {
        const match = (await bffService.getWatchHistory(req))
            .find((h) => String(h.movieId) === movieId || String(h.tmdbId) === movieId);
        return res.json({ success: true, data: match || null });
    } catch (error) {
        return gatewayError(res, error, 'tải lịch sử phim');
    }
};

/**
 * 4. Xóa một mục lịch sử xem của người dùng
 * DELETE /api/history/:movieId
 */
exports.deleteHistoryItem = async (req, res) => {
    if (requireLogin(req, res)) return;
    const movieId = req.params.movieId;
    if (!validMovieId(movieId)) {
        return res.status(400).json({ success: false, message: 'movieId không hợp lệ.' });
    }
    try {
        await bffService.removeWatchHistory(movieId, req);
        return res.json({ success: true, message: 'Đã xóa khỏi lịch sử xem thành công.' });
    } catch (error) {
        return gatewayError(res, error, 'xóa lịch sử xem');
    }
};
