const bffService = require('../services/bffService');

/**
 * Danh sách phụ đề softsub của một tập phim (lấy từ catalog-service).
 * GET /api/movies/:id/episodes/:episodeSlug/subtitles
 */
exports.listEpisodeSubtitles = async (req, res) => {
    try {
        const movieSlug = req.params.id;
        const episodeSlug = req.params.episodeSlug;
        if (!movieSlug || !episodeSlug) {
            return res.status(400).json({ success: false, message: 'Thiếu movieId hoặc episodeSlug.' });
        }

        const data = await bffService.getEpisodeSubtitles(movieSlug, episodeSlug, req);
        return res.json(data || { success: false, subtitles: [] });
    } catch (err) {
        console.warn('[SubtitleController] Lỗi lấy phụ đề:', err.message);
        return res.status(502).json({ success: false, subtitles: [], message: 'Không tải được phụ đề.' });
    }
};
