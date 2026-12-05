const bffService = require('../services/bffService');

// user-activity-service trả snake_case; view và client JS dùng movieId
const toView = (f) => ({ ...f, movieId: String(f.movieId || f.movie_id) });

const validMovieId = (value) => (typeof value === 'string' || typeof value === 'number') && /^[\w-]{1,128}$/.test(String(value));

/**
 * 1. Render giao diện trang danh sách phim yêu thích của người dùng hiện tại
 * GET /favorites (Được bảo vệ bởi requireAuth)
 */
exports.getFavoritesPage = async (req, res) => {
    try {
        const [favorites, continueWatching] = await Promise.all([
            bffService.getFavorites(req),
            bffService.getWatchHistory(req)
        ]);
        res.render('pages/favorites', {
            title: 'Phim Yêu Thích & Lịch Sử Xem - CineVerse',
            movies: favorites.map(toView),
            continueWatching: continueWatching.slice(0, 12)
        });
    } catch (error) {
        console.error('Lỗi khi tải danh sách phim yêu thích:', error.message);
        res.render('pages/favorites', {
            title: 'Phim Yêu Thích - CineVerse',
            movies: [],
            continueWatching: [],
            error: 'Không thể tải danh sách phim yêu thích vào lúc này.'
        });
    }
};

/**
 * 2. Lấy danh sách ID các phim đã được yêu thích của người dùng hiện tại
 * GET /api/favorites/ids (Được bảo vệ bởi requireAuth)
 */
exports.getFavoriteIds = async (req, res) => {
    const favorites = await bffService.getFavorites(req);
    return res.json({ success: true, ids: favorites.map((f) => toView(f).movieId) });
};

/**
 * 3. Lấy toàn bộ danh sách phim yêu thích dạng JSON của người dùng hiện tại
 * GET /api/favorites (Được bảo vệ bởi requireAuth)
 */
exports.getAllFavoritesApi = async (req, res) => {
    const favorites = (await bffService.getFavorites(req)).map(toView);
    return res.json({ success: true, count: favorites.length, data: favorites });
};

const favoritePayload = (body) => ({
    movieId: String(body.movieId),
    title: body.title ? String(body.title).trim().slice(0, 255) : 'Không có tiêu đề',
    poster_path: body.poster_path ? String(body.poster_path).trim().slice(0, 255) : '',
    vote_average: Number(body.vote_average) || 0,
    release_date: body.release_date ? String(body.release_date).trim().slice(0, 64) : '',
    overview: body.overview ? String(body.overview).trim() : '',
    tmdbId: /^\d{1,9}$/.test(String(body.movieId)) ? Number(body.movieId) : undefined
});

const gatewayError = (res, error, action) => {
    console.error(`Lỗi khi ${action}:`, error.message);
    const status = error.response ? error.response.status : 502;
    return res.status(status >= 400 && status < 500 ? status : 502).json({
        success: false,
        message: 'Không thể cập nhật danh sách yêu thích lúc này. Vui lòng thử lại.'
    });
};

/**
 * 4. Toggle thêm/xóa phim khỏi danh sách yêu thích của người dùng hiện tại
 * POST /api/favorites/toggle (Được bảo vệ bởi requireAuth)
 */
exports.toggleFavorite = async (req, res) => {
    if (!validMovieId(req.body.movieId)) {
        return res.status(400).json({ success: false, message: 'movieId không hợp lệ.' });
    }
    try {
        const movieId = String(req.body.movieId);
        const existing = (await bffService.getFavorites(req)).map(toView).find((f) => f.movieId === movieId);
        if (existing) {
            await bffService.removeFavorite(movieId, req);
            return res.json({
                success: true,
                isFavorite: false,
                message: `Đã xóa "${existing.title || 'phim'}" khỏi danh sách yêu thích.`
            });
        }
        const payload = favoritePayload(req.body);
        const saved = await bffService.addFavorite(payload, req);
        return res.status(201).json({
            success: true,
            isFavorite: true,
            message: `Đã thêm "${payload.title}" vào danh sách yêu thích.`,
            data: saved && saved.favorite
        });
    } catch (error) {
        return gatewayError(res, error, 'toggle yêu thích');
    }
};

/**
 * 5. Thêm phim vào yêu thích (Explicit POST)
 * POST /api/favorites (Được bảo vệ bởi requireAuth)
 */
exports.addFavorite = async (req, res) => {
    if (!validMovieId(req.body.movieId)) {
        return res.status(400).json({ success: false, message: 'movieId không hợp lệ.' });
    }
    try {
        const payload = favoritePayload(req.body);
        const saved = await bffService.addFavorite(payload, req);
        return res.json({
            success: true,
            isFavorite: true,
            message: `Đã lưu "${payload.title}" vào danh sách yêu thích.`,
            data: saved && saved.favorite
        });
    } catch (error) {
        return gatewayError(res, error, 'thêm yêu thích');
    }
};

/**
 * 6. Xóa phim khỏi yêu thích bằng movieId
 * DELETE /api/favorites/:movieId (Được bảo vệ bởi requireAuth)
 */
exports.removeFavorite = async (req, res) => {
    if (!validMovieId(req.params.movieId)) {
        return res.status(400).json({ success: false, message: 'movieId không hợp lệ.' });
    }
    try {
        await bffService.removeFavorite(String(req.params.movieId), req);
        return res.json({ success: true, isFavorite: false, message: 'Đã xóa khỏi danh sách yêu thích.' });
    } catch (error) {
        return gatewayError(res, error, 'xóa yêu thích');
    }
};
