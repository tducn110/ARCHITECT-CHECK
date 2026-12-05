const bffService = require('../services/bffService');
const { text, url } = require('../utils/adminValidation');

const safeUrl = value => { try { return url(value); } catch { return ''; } };

exports.list = async (req, res) => {
    try {
        const q = text(req.query.q, 100);
        const page = req.query.page === undefined ? '1' : req.query.page;
        if (typeof page !== 'string' || !/^[1-9]\d{0,4}$/.test(page)) return res.status(400).send('Trang không hợp lệ.');
        // catalog-service chỉ trả phim đã xuất bản và tự escape từ khóa tìm kiếm
        const result = q
            ? await bffService.searchMovies(q, Number(page), req)
            : await bffService.getMovies({ page: Number(page), limit: 20 }, req);
        if (!result || !result.success) throw new Error('catalog-service không phản hồi');
        const movies = (result.movies || []).map(m => ({
            title: m.title, slug: m.slug, year: m.year, quality: m.quality, isVip: Boolean(m.isVip), poster_url: safeUrl(m.poster_url)
        }));
        const total = result.total || movies.length;
        res.render('pages/library', { title: 'Thư viện phim | CineVerse', movies, total, q, page: Number(page), pages: Math.ceil(total / 20) });
    } catch (error) {
        console.error('Library:', error.message);
        res.status(error.status || 503).send(error.status === 400 ? error.message : 'Chưa thể tải kho phim. Vui lòng thử lại.');
    }
};

exports.detail = async (req, res) => {
    try {
        const detail = await bffService.getMovieDetail(req.params.slug, req);
        const movie = detail && detail.success ? detail.movie : null;
        if (!movie) return res.status(404).send('Không tìm thấy phim.');
        res.set('Cache-Control', 'no-store');
        const allowed = !movie.isVip || Boolean(req.user && (req.user.isVip || req.user.role === 'admin'));
        movie.poster_url = safeUrl(movie.poster_url);
        // Nguồn phát chỉ lấy qua playback-service (kiểm entitlement); không truyền nguồn VIP khi chưa có quyền
        let episodes = [];
        if (allowed) {
            const playback = await bffService.authorizePlayback(movie.id || movie._id, undefined, req);
            if (playback && playback.success && playback.canWatchFull) {
                episodes = (playback.servers || []).flatMap(server => (server.server_data || []).map(episode => {
                    const hls = safeUrl(episode.link_m3u8);
                    return { name: `${server.server_name} · ${episode.name}`, embed: safeUrl(episode.link_embed), hls, type: hls ? 'm3u8' : 'iframe' };
                })).filter(episode => episode.type === 'iframe' ? episode.embed : episode.hls);
            }
        }
        delete movie.danh_sach_server;
        const selection = req.query.episode === undefined ? '0' : req.query.episode;
        if (typeof selection !== 'string' || !/^\d{1,4}$/.test(selection)) return res.status(400).send('Tập phim không hợp lệ.');
        const selected = episodes[Number(selection)] || episodes[0] || null;
        res.render('pages/libraryDetail', { title: 'Chi tiết phim | CineVerse', movie, episodes, selected, allowed });
    } catch (error) {
        console.error('Library detail:', error.message);
        res.status(503).send('Chưa thể tải phim. Vui lòng thử lại.');
    }
};
