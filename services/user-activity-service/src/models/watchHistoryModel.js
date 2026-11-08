const mongoose = require('mongoose');

const watchHistorySchema = new mongoose.Schema(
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
        movieTitle: {
            type: String,
            required: [true, 'movieTitle là bắt buộc'],
            trim: true
        },
        posterUrl: {
            type: String,
            default: '',
            trim: true
        },
        episode: {
            type: String,
            default: 'Tập 1',
            trim: true
        },
        currentTime: {
            type: Number,
            default: 0,
            min: 0
        },
        duration: {
            type: Number,
            default: 0,
            min: 0
        }
    },
    {
        timestamps: true,
        toJSON: { virtuals: true },
        toObject: { virtuals: true }
    }
);

// Ràng buộc duy nhất: Mỗi user chỉ lưu 1 tiến độ xem cho 1 bộ phim
watchHistorySchema.index({ userId: 1, movieId: 1 }, { unique: true });
watchHistorySchema.index({ userId: 1, updatedAt: -1 });

watchHistorySchema.virtual('progressPercent').get(function () {
    if (!this.duration || this.duration <= 0) return 0;
    const percent = Math.round((this.currentTime / this.duration) * 100);
    return Math.min(100, Math.max(0, percent));
});

module.exports = mongoose.model('WatchHistory', watchHistorySchema);
