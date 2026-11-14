const { pool } = require('../config/db');

function formatMovie(row, isPublic = true) {
    if (!row) return null;
    let servers = row.danh_sach_server;
    if (typeof servers === 'string') {
        try { servers = JSON.parse(servers); } catch { servers = []; }
    }
    if (!Array.isArray(servers)) servers = [];

    if (isPublic) {
        servers = servers.map(s => ({
            server_name: s.server_name,
            server_type: s.server_type,
            server_data: (s.server_data || []).map(ep => ({
                name: ep.name,
                slug: ep.slug,
                filename: ep.filename
                // Cố ý loại bỏ link_m3u8 và link_embed đối với public
            }))
        }));
    }

    return {
        _id: row.id,
        id: row.id,
        title: row.title,
        origin_name: row.origin_name || '',
        slug: row.slug,
        overview: row.overview || '',
        poster_url: row.poster_url || '',
        backdrop_url: row.backdrop_url || '',
        trailer_url: row.trailer_url || '',
        time: row.time || '',
        episode_current: row.episode_current || 'Full',
        episode_total: row.episode_total || '1',
        quality: row.quality || 'HD',
        lang: row.lang || 'Vietsub',
        year: row.year,
        type: row.type || 'single',
        status: row.status || 'completed',
        genres: Array.isArray(row.genres) ? row.genres : [],
        countries: Array.isArray(row.countries) ? row.countries : [],
        actor: Array.isArray(row.actor) ? row.actor : [],
        director: Array.isArray(row.director) ? row.director : [],
        view_count: row.view_count || 0,
        rating: Number(row.rating) || 0,
        vote_count: row.vote_count || 0,
        isVip: Boolean(row.is_vip),
        isFeatured: Boolean(row.is_featured),
        tmdbId: row.tmdb_id,
        isPublished: Boolean(row.is_published),
        isDeleted: Boolean(row.is_deleted),
        danh_sach_server: servers,
        createdAt: row.created_at,
        updatedAt: row.updated_at
    };
}

// 1. Lấy danh sách phim công khai
exports.getMovies = async (req, res) => {
    try {
        const page = Math.max(1, parseInt(req.query.page) || 1);
        const limit = Math.min(50, Math.max(1, parseInt(req.query.limit) || 12));
        const offset = (page - 1) * limit;
        const { genre, type, year, isFeatured } = req.query;

        let whereClauses = ['is_published = TRUE', 'is_deleted = FALSE'];
        let params = [];
        let pIndex = 1;

        if (genre) {
            whereClauses.push(`EXISTS (SELECT 1 FROM jsonb_array_elements(genres) elem WHERE elem->>'slug' = $${pIndex})`);
            params.push(genre);
            pIndex++;
        }
        if (type) {
            whereClauses.push(`type = $${pIndex}`);
            params.push(type);
            pIndex++;
        }
        if (year) {
            whereClauses.push(`year = $${pIndex}`);
            params.push(parseInt(year));
            pIndex++;
        }
        if (isFeatured === 'true') {
            whereClauses.push('is_featured = TRUE');
        }

        const whereSql = whereClauses.length > 0 ? `WHERE ${whereClauses.join(' AND ')}` : '';

        const countRes = await pool.query(`SELECT COUNT(*) as total FROM movies ${whereSql}`, params);
        const total = parseInt(countRes.rows[0].total) || 0;

        const moviesRes = await pool.query(
            `SELECT * FROM movies ${whereSql} ORDER BY created_at DESC LIMIT $${pIndex} OFFSET $${pIndex + 1}`,
            [...params, limit, offset]
        );

        return res.json({
            success: true,
            total,
            page,
            totalPages: Math.ceil(total / limit),
            movies: moviesRes.rows.map(m => formatMovie(m, true))
        });
    } catch (error) {
        console.error('[Catalog] Lỗi getMovies:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Chi tiết phim công khai
exports.getMovieDetail = async (req, res) => {
    try {
        const { id } = req.params;
        const userRole = req.headers['x-user-role'];

        let query = 'SELECT * FROM movies WHERE slug = $1 OR id = $1';
        let params = [id];

        if (!isNaN(Number(id))) {
            query += ' OR tmdb_id = $2';
            params.push(Number(id));
        }

        query += ' LIMIT 1';

        const result = await pool.query(query, params);
        if (result.rows.length === 0 || result.rows[0].is_deleted) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim.' });
        }

        const movie = result.rows[0];
        if (!movie.is_published && userRole !== 'admin') {
            return res.status(404).json({ success: false, message: 'Phim này hiện không còn khả dụng hoặc chưa được xuất bản.' });
        }

        return res.json({
            success: true,
            movie: formatMovie(movie, true)
        });
    } catch (error) {
        console.error('[Catalog] Lỗi getMovieDetail:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 3. Tìm kiếm phim công khai
exports.searchMovies = async (req, res) => {
    try {
        const { q, page = 1, limit = 12 } = req.query;
        if (!q || q.trim() === '') {
            return res.json({ success: true, total: 0, movies: [] });
        }

        const pNum = Math.max(1, parseInt(page) || 1);
        const lNum = Math.min(50, Math.max(1, parseInt(limit) || 12));
        const offset = (pNum - 1) * lNum;

        const searchPattern = `%${q.trim()}%`;
        const whereSql = `WHERE is_published = TRUE AND is_deleted = FALSE AND (title ILIKE $1 OR origin_name ILIKE $1 OR slug ILIKE $1)`;

        const countRes = await pool.query(`SELECT COUNT(*) as total FROM movies ${whereSql}`, [searchPattern]);
        const total = parseInt(countRes.rows[0].total) || 0;

        const moviesRes = await pool.query(
            `SELECT * FROM movies ${whereSql} ORDER BY created_at DESC LIMIT $2 OFFSET $3`,
            [searchPattern, lNum, offset]
        );

        return res.json({
            success: true,
            total,
            movies: moviesRes.rows.map(m => formatMovie(m, true))
        });
    } catch (error) {
        console.error('[Catalog] Lỗi searchMovies:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 4. Lấy danh sách thể loại
exports.getGenres = async (req, res) => {
    try {
        const result = await pool.query(`
            SELECT DISTINCT elem FROM movies, jsonb_array_elements(genres) elem
            WHERE is_published = TRUE AND is_deleted = FALSE
        `);
        const genres = result.rows.map(r => r.elem);
        return res.json({ success: true, genres });
    } catch (error) {
        console.error('[Catalog] Lỗi getGenres:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 5. Admin: Quản lý danh sách phim
exports.getAdminMovies = async (req, res) => {
    try {
        const userRole = req.headers['x-user-role'];
        if (userRole !== 'admin') {
            return res.status(403).json({ success: false, message: 'Yêu cầu quyền admin.' });
        }

        const page = Math.max(1, parseInt(req.query.page) || 1);
        const limit = Math.min(100, parseInt(req.query.limit) || 20);
        const offset = (page - 1) * limit;

        const countRes = await pool.query('SELECT COUNT(*) as total FROM movies WHERE is_deleted = FALSE');
        const total = parseInt(countRes.rows[0].total) || 0;

        const moviesRes = await pool.query(
            'SELECT * FROM movies WHERE is_deleted = FALSE ORDER BY created_at DESC LIMIT $1 OFFSET $2',
            [limit, offset]
        );

        return res.json({
            success: true,
            total,
            page,
            movies: moviesRes.rows.map(m => formatMovie(m, false))
        });
    } catch (error) {
        console.error('[Catalog] Lỗi getAdminMovies:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 6. Admin: Tạo phim mới
exports.createMovie = async (req, res) => {
    try {
        const userRole = req.headers['x-user-role'];
        if (userRole !== 'admin') {
            return res.status(403).json({ success: false, message: 'Yêu cầu quyền admin.' });
        }

        const b = req.body;
        if (!b.title || !b.slug) {
            return res.status(400).json({ success: false, message: 'Tiêu đề và slug là bắt buộc.' });
        }

        const crypto = require('crypto');
        const id = crypto.randomUUID().replace(/-/g, '').slice(0, 24);

        const insertRes = await pool.query(
            `INSERT INTO movies (
                id, title, origin_name, slug, overview, poster_url, backdrop_url, trailer_url,
                time, episode_current, episode_total, quality, lang, year, type, status,
                genres, countries, actor, director, is_vip, is_featured, tmdb_id,
                is_published, is_deleted, danh_sach_server
            ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8,
                $9, $10, $11, $12, $13, $14, $15, $16,
                $17::jsonb, $18::jsonb, $19::jsonb, $20::jsonb, $21, $22, $23,
                $24, FALSE, $25::jsonb
            ) RETURNING *`,
            [
                id, b.title, b.origin_name || '', b.slug, b.overview || '', b.poster_url || '', b.backdrop_url || '', b.trailer_url || '',
                b.time || '', b.episode_current || 'Full', b.episode_total || '1', b.quality || 'HD', b.lang || 'Vietsub', b.year || null, b.type || 'single', b.status || 'completed',
                JSON.stringify(b.genres || []), JSON.stringify(b.countries || []), JSON.stringify(b.actor || []), JSON.stringify(b.director || []),
                Boolean(b.isVip), Boolean(b.isFeatured), b.tmdbId || null, b.isPublished !== undefined ? Boolean(b.isPublished) : true,
                JSON.stringify(b.danh_sach_server || [])
            ]
        );

        return res.status(201).json({ success: true, movie: formatMovie(insertRes.rows[0], false) });
    } catch (error) {
        console.error('[Catalog] Lỗi createMovie:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 7. Admin: Toggle trạng thái xuất bản
exports.togglePublish = async (req, res) => {
    try {
        const userRole = req.headers['x-user-role'];
        if (userRole !== 'admin') {
            return res.status(403).json({ success: false, message: 'Yêu cầu quyền admin.' });
        }

        const { id } = req.params;
        const result = await pool.query(
            'UPDATE movies SET is_published = NOT is_published, updated_at = NOW() WHERE id = $1 RETURNING is_published',
            [id]
        );

        if (result.rows.length === 0) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim.' });
        }

        return res.json({ success: true, isPublished: Boolean(result.rows[0].is_published) });
    } catch (error) {
        console.error('[Catalog] Lỗi togglePublish:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 8. Internal API dành cho Playback
exports.getInternalMovieSource = async (req, res) => {
    try {
        const { id } = req.params;
        let query = 'SELECT * FROM movies WHERE slug = $1 OR id = $1';
        let params = [id];
        if (!isNaN(Number(id))) {
            query += ' OR tmdb_id = $2';
            params.push(Number(id));
        }
        query += ' LIMIT 1';

        const result = await pool.query(query, params);
        if (result.rows.length === 0 || result.rows[0].is_deleted) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim' });
        }

        const movie = result.rows[0];
        let servers = movie.danh_sach_server;
        if (typeof servers === 'string') {
            try { servers = JSON.parse(servers); } catch { servers = []; }
        }

        return res.json({
            success: true,
            id: movie.id,
            title: movie.title,
            isVip: Boolean(movie.is_vip),
            isPublished: Boolean(movie.is_published),
            danh_sach_server: servers || []
        });
    } catch (error) {
        console.error('[Catalog] Lỗi getInternalMovieSource:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 9. Tăng lượt xem phim (View Count Increment khi phát phim hoặc xem đủ 30 giây)
exports.incrementViewCount = async (req, res) => {
    try {
        const { id } = req.params;
        if (!id) {
            return res.status(400).json({ success: false, message: 'Thiếu movieId.' });
        }

        let query = 'UPDATE movies SET view_count = COALESCE(view_count, 0) + 1 WHERE slug = $1 OR id = $1';
        let params = [id];
        if (!isNaN(Number(id))) {
            query += ' OR tmdb_id = $2';
            params.push(Number(id));
        }
        query += ' RETURNING id, title, slug, view_count';

        const result = await pool.query(query, params);
        if (result.rows.length === 0) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim yêu cầu.' });
        }

        return res.json({
            success: true,
            movieId: result.rows[0].id,
            title: result.rows[0].title,
            viewCount: result.rows[0].view_count
        });
    } catch (error) {
        console.error('[Catalog] Lỗi incrementViewCount:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};
