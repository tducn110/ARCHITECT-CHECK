const mongoose = require('mongoose');
const Movie = require('../models/movieModel');

// Hàm loại bỏ link stream nhạy cảm đối với public API (CAT-04)
function sanitizeMovieForPublic(movieDoc) {
    if (!movieDoc) return null;
    const movie = movieDoc.toObject ? movieDoc.toObject() : { ...movieDoc };

    if (Array.isArray(movie.danh_sach_server)) {
        movie.danh_sach_server = movie.danh_sach_server.map(server => ({
            server_name: server.server_name,
            server_type: server.server_type,
            server_data: (server.server_data || []).map(ep => ({
                name: ep.name,
                slug: ep.slug,
                filename: ep.filename
                // Cố ý loại bỏ link_m3u8 và link_embed
            }))
        }));
    }
    return movie;
}

// 1. Lấy danh sách phim công khai (CAT-01, CAT-02)
exports.getMovies = async (req, res) => {
    try {
        const page = Math.max(1, parseInt(req.query.page) || 1);
        const limit = Math.min(50, Math.max(1, parseInt(req.query.limit) || 12));
        const { genre, type, year, isFeatured } = req.query;

        // BẮT BUỘC: Chỉ lấy phim đã công khai và chưa bị xóa
        const query = { isPublished: true, isDeleted: false };

        if (genre) query['genres.slug'] = genre;
        if (type) query.type = type;
        if (year) query.year = parseInt(year);
        if (isFeatured === 'true') query.isFeatured = true;

        const total = await Movie.countDocuments(query);
        const movies = await Movie.find(query)
            .select('-danh_sach_server.server_data.link_m3u8 -danh_sach_server.server_data.link_embed')
            .sort({ createdAt: -1 })
            .skip((page - 1) * limit)
            .limit(limit);

        return res.json({
            success: true,
            total,
            page,
            totalPages: Math.ceil(total / limit),
            movies: movies.map(sanitizeMovieForPublic)
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Chi tiết phim công khai (CAT-02, CAT-04)
exports.getMovieDetail = async (req, res) => {
    try {
        const { id } = req.params;
        const userRole = req.headers['x-user-role'];

        // Tìm phim theo ObjectId, slug hoặc TMDB ID
        const queryConditions = [{ slug: id }];
        if (mongoose.isValidObjectId(id)) {
            queryConditions.push({ _id: id });
        }
        if (!isNaN(Number(id))) {
            queryConditions.push({ tmdbId: Number(id) });
        }

        const movie = await Movie.findOne({ $or: queryConditions });

        if (!movie || movie.isDeleted) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim.' });
        }

        // CAT-02: Phim chưa công khai chỉ admin mới được xem
        if (!movie.isPublished && userRole !== 'admin') {
            return res.status(404).json({ success: false, message: 'Phim này hiện không còn khả dụng hoặc chưa được xuất bản.' });
        }

        // CAT-04: Xóa sạch link stream đối với public request
        const safeMovie = sanitizeMovieForPublic(movie);

        return res.json({
            success: true,
            movie: safeMovie
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

const MAX_SEARCH_LENGTH = 100;

function escapeRegex(str) {
    return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

// 3. Tìm kiếm phim công khai (CAT-03)
exports.searchMovies = async (req, res) => {
    try {
        const { q } = req.query;
        if (typeof q !== 'string' || q.trim() === '') {
            return res.json({ success: true, total: 0, movies: [] });
        }

        const keyword = q.trim();
        if (keyword.length > MAX_SEARCH_LENGTH) {
            return res.status(400).json({ success: false, message: `Từ khóa tìm kiếm tối đa ${MAX_SEARCH_LENGTH} ký tự.` });
        }

        const page = Math.max(1, parseInt(req.query.page) || 1);
        const limit = Math.min(50, Math.max(1, parseInt(req.query.limit) || 12));

        const regex = new RegExp(escapeRegex(keyword), 'i');
        // CAT-03: Tuyệt đối không trả về phim đã ẩn hoặc xóa trong kết quả tìm kiếm
        const query = {
            isPublished: true,
            isDeleted: false,
            $or: [{ title: regex }, { origin_name: regex }, { slug: regex }]
        };

        const total = await Movie.countDocuments(query);
        const movies = await Movie.find(query)
            .select('-danh_sach_server.server_data.link_m3u8 -danh_sach_server.server_data.link_embed')
            .skip((page - 1) * limit)
            .limit(limit);

        return res.json({
            success: true,
            total,
            movies: movies.map(sanitizeMovieForPublic)
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 4. Lấy danh sách thể loại
exports.getGenres = async (req, res) => {
    try {
        const genres = await Movie.distinct('genres', { isPublished: true, isDeleted: false });
        return res.json({ success: true, genres });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 5. Admin: Quản lý danh sách phim (kể cả chưa xuất bản)
exports.getAdminMovies = async (req, res) => {
    try {
        const userRole = req.headers['x-user-role'];
        if (userRole !== 'admin') {
            return res.status(403).json({ success: false, message: 'Yêu cầu quyền admin.' });
        }

        const page = Math.max(1, parseInt(req.query.page) || 1);
        const limit = Math.min(100, parseInt(req.query.limit) || 20);

        const total = await Movie.countDocuments({ isDeleted: false });
        const movies = await Movie.find({ isDeleted: false })
            .sort({ createdAt: -1 })
            .skip((page - 1) * limit)
            .limit(limit);

        return res.json({
            success: true,
            total,
            page,
            movies
        });
    } catch (error) {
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

        const { title, slug } = req.body;
        if (!title || !slug) {
            return res.status(400).json({ success: false, message: 'Tiêu đề và slug là bắt buộc.' });
        }

        const newMovie = await Movie.create(req.body);
        return res.status(201).json({ success: true, movie: newMovie });
    } catch (error) {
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
        const movie = await Movie.findById(id);
        if (!movie) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim.' });
        }

        movie.isPublished = !movie.isPublished;
        await movie.save();

        return res.json({ success: true, isPublished: movie.isPublished });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 8. Internal API dành cho Playback Service (Gate G4)
exports.getInternalMovieSource = async (req, res) => {
    try {
        const { id } = req.params;
        const queryConditions = [{ slug: id }];
        if (mongoose.isValidObjectId(id)) queryConditions.push({ _id: id });
        if (!isNaN(Number(id))) queryConditions.push({ tmdbId: Number(id) });

        const movie = await Movie.findOne({ $or: queryConditions });
        if (!movie || movie.isDeleted) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy phim' });
        }

        // Trả về đầy đủ nguồn phát cho Playback Service kiểm tra quyền và cấp token
        return res.json({
            success: true,
            id: movie._id,
            title: movie.title,
            isVip: movie.isVip,
            isPublished: movie.isPublished,
            danh_sach_server: movie.danh_sach_server
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};
