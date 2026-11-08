const mongoose = require('mongoose');

const entitlementSchema = new mongoose.Schema({
    userId: {
        type: String,
        required: true,
        unique: true,
        index: true
    },
    isVip: {
        type: Boolean,
        default: false,
        index: true
    },
    vipExpiresAt: {
        type: Date,
        default: null
    },
    vipPlan: {
        type: String,
        default: null
    },
    lastUpdated: {
        type: Date,
        default: Date.now
    }
}, { timestamps: true });

module.exports = mongoose.model('Entitlement', entitlementSchema);
