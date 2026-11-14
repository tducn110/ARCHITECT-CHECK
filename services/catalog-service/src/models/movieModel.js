const mongoose = require('mongoose');

const episodeItemSchema = new mongoose.Schema(
    {
        name: { type: String, required: true, trim: true },
        slug: { type: String, required: true, trim: true },
        filename: { type: String, default: '' },
        // Nguồn phát nhạy cảm (chỉ Playback Service nội bộ mới được truy cập, công khai bị loại bỏ)
        link_m3u8: { type: String, default: '' },
        link_embed: { type: String, default: '' }
    },
    { _id: false }
);

const serverSchema = new mongoose.Schema(
    {
        server_name: { type: String, required: true, trim: true },
        server_type: { type: String, enum: ['m3u8', 'iframe'], default: 'm3u8' },
        server_data: [episodeItemSchema]
    },
    { _id: false }
);

const movieSchema = new mongoose.Schema(
    {
        title: { type: String, required: [true, 'Tên phim là bắt buộc'], trim: true, index: true },
        origin_name: { type: String, trim: true, default: '' },
        slug: { type: String, required: [true, 'Slug là bắt buộc'], unique: true, trim: true, lowercase: true, index: true },
        overview: { type: String, default: '' },
        poster_url: { type: String, default: '' },
        backdrop_url: { type: String, default: '' },
        trailer_url: { type: String, default: '' },
        time: { type: String, default: '' },
        episode_current: { type: String, default: 'Full' },
        episode_total: { type: String, default: '1' },
        quality: { type: String, default: 'HD' },
        lang: { type: String, default: 'Vietsub' },
        year: { type: Number, index: true },
        type: { type: String, enum: ['single', 'series', 'hoathinh', 'tvshows'], default: 'single', index: true },
        status: { type: String, enum: ['completed', 'ongoing', 'trailer'], default: 'completed' },
        genres: [
            {
                id: { type: String, default: '' },
                name: { type: String, required: true },
                slug: { type: String, required: true }
            }
        ],
        countries: [
            {
                id: { type: String, default: '' },
                name: { type: String, required: true },
                slug: { type: String, required: true }
            }
        ],
        actor: { type: [String], default: [] },
        director: { type: [String], default: [] },
        view_count: { type: Number, default: 0, index: true },
        rating: { type: Number, default: 0 },
        vote_count: { type: Number, default: 0 },
        isVip: { type: Boolean, default: false, index: true },
        isFeatured: { type: Boolean, default: false, index: true },
        tmdbId: { type: Number, index: true, default: null },
        isPublished: { type: Boolean, default: true, index: true },
        isDeleted: { type: Boolean, default: false, index: true },
        danh_sach_server: [serverSchema]
    },
    {
        timestamps: true
    }
);

module.exports = mongoose.model('Movie', movieSchema);
