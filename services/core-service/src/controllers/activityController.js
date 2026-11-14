const { pool } = require('../config/db');

function getAuthenticatedUserId(req) {
    return req.headers['x-user-id'] || req.user?.id || null;
}

// 1. Lấy danh sách yêu thích
exports.getFavorites = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const result = await pool.query(
            'SELECT movie_id as "movieId", tmdb_id as "tmdbId", title, poster_path, vote_average, release_date, overview, created_at as "createdAt" FROM favorites WHERE user_id = $1 ORDER BY created_at DESC',
            [userId]
        );

        return res.json({
            success: true,
            count: result.rows.length,
            favorites: result.rows
        });
    } catch (error) {
        console.error('[Activity] Lỗi getFavorites:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Thêm vào yêu thích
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

        await pool.query(
            `INSERT INTO favorites (user_id, movie_id, tmdb_id, title, poster_path, vote_average, release_date, overview, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW())
             ON CONFLICT (user_id, movie_id) DO UPDATE SET
                title = EXCLUDED.title,
                poster_path = EXCLUDED.poster_path,
                vote_average = EXCLUDED.vote_average,
                release_date = EXCLUDED.release_date,
                overview = EXCLUDED.overview,
                updated_at = NOW()`,
            [userId, canonicalId, numericTmdbId, String(title).trim(), poster_path || '', Number(vote_average) || 0, release_date || '', overview || '']
        );

        return res.status(201).json({ success: true, message: 'Đã thêm vào danh sách yêu thích.' });
    } catch (error) {
        console.error('[Activity] Lỗi addFavorite:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 3. Xóa khỏi yêu thích
exports.removeFavorite = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { movieId } = req.params;
        const result = await pool.query('DELETE FROM favorites WHERE user_id = $1 AND movie_id = $2 RETURNING id', [userId, String(movieId).trim()]);

        if (result.rows.length === 0) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim trong danh sách yêu thích.' });
        }

        return res.json({ success: true, message: 'Đã xóa khỏi danh sách yêu thích.' });
    } catch (error) {
        console.error('[Activity] Lỗi removeFavorite:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 4. Lấy lịch sử xem
exports.getWatchHistory = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const result = await pool.query(
            `SELECT movie_id as "movieId", tmdb_id as "tmdbId", movie_title as "movieTitle", poster_url as "posterUrl",
                    episode, "currentTime", duration, updated_at as "updatedAt"
             FROM watch_histories WHERE user_id = $1 ORDER BY updated_at DESC`,
            [userId]
        );

        const formatted = result.rows.map(r => {
            const cur = Number(r.currentTime) || 0;
            const dur = Number(r.duration) || 0;
            const progressPercent = dur > 0 ? Math.min(100, Math.max(0, Math.round((cur / dur) * 100))) : 0;
            return {
                ...r,
                currentTime: cur,
                duration: dur,
                progressPercent
            };
        });

        return res.json({ success: true, count: formatted.length, history: formatted });
    } catch (error) {
        console.error('[Activity] Lỗi getWatchHistory:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 5. Cập nhật tiến độ xem phim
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
        const cur = Math.max(0, Number(currentTime) || 0);
        const dur = Math.max(0, Number(duration) || 0);

        // Kiểm tra xem người dùng đã từng vượt mốc 30s của phim này chưa
        const prevRecord = await pool.query(
            'SELECT "currentTime" FROM watch_histories WHERE user_id = $1 AND movie_id = $2',
            [userId, canonicalId]
        );
        const prevTime = prevRecord.rows.length > 0 ? Number(prevRecord.rows[0].currentTime) || 0 : 0;

        // Nếu mới xem vượt qua 30 giây lần đầu trong lượt xem này -> tự động tăng view_count
        if (cur >= 30 && prevTime < 30) {
            pool.query(
                `UPDATE movies SET view_count = COALESCE(view_count, 0) + 1 
                 WHERE id = $1 OR slug = $1 OR (tmdb_id IS NOT NULL AND tmdb_id = $2)`,
                [canonicalId, numericTmdbId]
            ).catch(err => console.warn('[Activity] Không thể tự động tăng view_count:', err.message));
        }

        const result = await pool.query(
            `INSERT INTO watch_histories (user_id, movie_id, tmdb_id, movie_title, poster_url, episode, "currentTime", duration, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW())
             ON CONFLICT (user_id, movie_id) DO UPDATE SET
                movie_title = EXCLUDED.movie_title,
                poster_url = EXCLUDED.poster_url,
                episode = EXCLUDED.episode,
                "currentTime" = EXCLUDED."currentTime",
                duration = EXCLUDED.duration,
                updated_at = NOW()
             RETURNING *`,
            [userId, canonicalId, numericTmdbId, String(movieTitle).trim(), posterUrl || '', episode || 'Tập 1', cur, dur]
        );

        return res.json({
            success: true,
            message: 'Đã cập nhật tiến độ xem phim.',
            history: result.rows[0]
        });
    } catch (error) {
        console.error('[Activity] Lỗi recordProgress:', error.message);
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
        const result = await pool.query('DELETE FROM watch_histories WHERE user_id = $1 AND movie_id = $2 RETURNING id', [userId, String(movieId).trim()]);

        if (result.rows.length === 0) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy bản ghi lịch sử.' });
        }

        return res.json({ success: true, message: 'Đã xóa khỏi lịch sử xem.' });
    } catch (error) {
        console.error('[Activity] Lỗi deleteHistoryItem:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 7. Lấy sở thích
exports.getPreferences = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const result = await pool.query('SELECT genres, age FROM preferences WHERE user_id = $1', [userId]);
        const pref = result.rows[0];

        return res.json({
            success: true,
            preferences: pref && Array.isArray(pref.genres) ? pref.genres : [],
            age: pref ? pref.age : null
        });
    } catch (error) {
        console.error('[Activity] Lỗi getPreferences:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 8. Cập nhật sở thích
exports.updatePreferences = async (req, res) => {
    try {
        const userId = getAuthenticatedUserId(req);
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { genres, age } = req.body;
        const genresArr = Array.isArray(genres) ? genres : [];
        const parsedAge = age ? Number(age) : null;

        await pool.query(
            `INSERT INTO preferences (user_id, genres, age, updated_at)
             VALUES ($1, $2::jsonb, $3, NOW())
             ON CONFLICT (user_id) DO UPDATE SET
                genres = EXCLUDED.genres,
                age = EXCLUDED.age,
                updated_at = NOW()`,
            [userId, JSON.stringify(genresArr), parsedAge]
        );

        return res.json({ success: true, preferences: genresArr, age: parsedAge });
    } catch (error) {
        console.error('[Activity] Lỗi updatePreferences:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};
