const Favorite = require('../models/favoriteModel');
const WatchHistory = require('../models/watchHistoryModel');
const Preference = require('../models/preferenceModel');

function getAuthenticatedUserId(req) {
    return req.headers['x-user-id'] || null;
}

// 1. Lấy danh sách phim yêu thích (ACT-01)
exports.getFavorites = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const favorites = await Favorite.find({ userId }).sort({ createdAt: -1 });
        return res.json({ success: true, count: favorites.length, favorites });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Thêm phim vào danh sách yêu thích (ACT-02)
exports.addFavorite = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { movieId, title, poster_path, vote_average, release_date, overview, tmdbId } = req.body;
        if (!movieId || !title) {
            return res.status(400).json({ success: false, message: 'movieId và title là bắt buộc.' });
        }

        const canonicalId = String(movieId).trim();
        const numericTmdbId = tmdbId ? Number(tmdbId) : (!isNaN(Number(canonicalId)) ? Number(canonicalId) : null);

        const favorite = await Favorite.findOneAndUpdate(
            { userId, movieId: canonicalId },
            {
                userId,
                movieId: canonicalId,
                tmdbId: numericTmdbId,
                title: String(title).trim(),
                poster_path: poster_path || '',
                vote_average: Number(vote_average) || 0,
                release_date: release_date || '',
                overview: overview || ''
            },
            { upsert: true, new: true, setDefaultsOnInsert: true }
        );

        return res.status(201).json({ success: true, message: 'Đã thêm vào danh sách yêu thích.', favorite });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 3. Xóa phim khỏi danh sách yêu thích
exports.removeFavorite = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { movieId } = req.params;
        const result = await Favorite.findOneAndDelete({ userId, movieId: String(movieId).trim() });

        if (!result) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim trong danh sách yêu thích.' });
        }

        return res.json({ success: true, message: 'Đã xóa khỏi danh sách yêu thích.' });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 4. Lấy lịch sử xem (ACT-01)
exports.getWatchHistory = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const history = await WatchHistory.find({ userId }).sort({ updatedAt: -1 });
        return res.json({ success: true, count: history.length, history });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 5. Cập nhật tiến độ xem phim (Watch Progress - ACT-02, ACT-03)
exports.recordProgress = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { movieId, movieTitle, posterUrl, episode, currentTime, duration, tmdbId } = req.body;
        if (!movieId || !movieTitle) {
            return res.status(400).json({ success: false, message: 'movieId và movieTitle là bắt buộc.' });
        }

        const canonicalId = String(movieId).trim();
        const numericTmdbId = tmdbId ? Number(tmdbId) : (!isNaN(Number(canonicalId)) ? Number(canonicalId) : null);

        const updatedHistory = await WatchHistory.findOneAndUpdate(
            { userId, movieId: canonicalId },
            {
                userId,
                movieId: canonicalId,
                tmdbId: numericTmdbId,
                movieTitle: String(movieTitle).trim(),
                posterUrl: posterUrl || '',
                episode: episode || 'Tập 1',
                currentTime: Math.max(0, Number(currentTime) || 0),
                duration: Math.max(0, Number(duration) || 0)
            },
            { upsert: true, new: true, setDefaultsOnInsert: true }
        );

        return res.json({
            success: true,
            message: 'Đã cập nhật tiến độ xem phim.',
            history: updatedHistory
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 6. Xóa lịch sử xem
exports.deleteHistoryItem = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { movieId } = req.params;
        const result = await WatchHistory.findOneAndDelete({ userId, movieId: String(movieId).trim() });

        if (!result) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy bản ghi lịch sử.' });
        }

        return res.json({ success: true, message: 'Đã xóa khỏi lịch sử xem.' });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 7. Lấy sở thích xem phim (Preferences)
exports.getPreferences = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const pref = await Preference.findOne({ userId });
        return res.json({
            success: true,
            preferences: pref ? pref.genres : [],
            age: pref ? pref.age : null
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 8. Cập nhật sở thích xem phim
exports.updatePreferences = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { genres, age } = req.body;
        const pref = await Preference.findOneAndUpdate(
            { userId },
            { userId, genres: Array.isArray(genres) ? genres : [], age: age ? Number(age) : null },
            { upsert: true, new: true, setDefaultsOnInsert: true }
        );

        return res.json({ success: true, preferences: pref.genres, age: pref.age });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};
