const mongoose = require('mongoose');

const preferenceSchema = new mongoose.Schema(
    {
        userId: {
            type: String,
            required: true,
            unique: true,
            index: true
        },
        genres: {
            type: [String],
            default: []
        },
        age: {
            type: Number,
            default: null
        }
    },
    {
        timestamps: true
    }
);

module.exports = mongoose.model('Preference', preferenceSchema);
