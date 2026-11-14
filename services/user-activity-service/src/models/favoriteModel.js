const mongoose = require('mongoose');

const favoriteSchema = new mongoose.Schema(
    {
        userId: {
            type: String,
            required: [true, 'userId là bắt buộc'],
            index: true
        },
        movieId: {
            type: String,
            required: [true, 'movieId là bắt buộc'],
            trim: true
        },
        tmdbId: {
            type: Number,
            default: null,
            index: true
        },
        title: {
            type: String,
            required: [true, 'Tiêu đề phim là bắt buộc'],
            trim: true
        },
        poster_path: {
            type: String,
            default: ''
        },
        vote_average: {
            type: Number,
            default: 0
        },
        release_date: {
            type: String,
            default: ''
        },
        overview: {
            type: String,
            default: ''
        }
    },
    {
        timestamps: true
    }
);

// Ràng buộc duy nhất: Mỗi user chỉ thích 1 phim 1 lần
favoriteSchema.index({ userId: 1, movieId: 1 }, { unique: true });

module.exports = mongoose.model('Favorite', favoriteSchema);
