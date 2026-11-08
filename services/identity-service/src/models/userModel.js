const mongoose = require('mongoose');
const bcrypt = require('bcryptjs');

const userSchema = new mongoose.Schema(
    {
        username: {
            type: String,
            required: [true, 'Vui lòng nhập tên người dùng'],
            trim: true,
            minlength: [3, 'Tên người dùng phải có ít nhất 3 ký tự'],
            maxlength: [30, 'Tên người dùng không được vượt quá 30 ký tự'],
            unique: true,
            lowercase: true
        },
        email: {
            type: String,
            required: [true, 'Vui lòng nhập địa chỉ email'],
            trim: true,
            unique: true,
            lowercase: true,
            match: [
                /^[^\s@]+@[^\s@]+\.[^\s@]+$/,
                'Địa chỉ email không đúng định dạng'
            ]
        },
        password: {
            type: String,
            required: [true, 'Vui lòng nhập mật khẩu'],
            minlength: [6, 'Mật khẩu phải có ít nhất 6 ký tự']
        },
        role: {
            type: String,
            enum: ['user', 'admin'],
            default: 'user'
        },
        // @deprecated (legacy compatibility only) - Quyền xem phim thực tế do Playback Service sở hữu (Gate G4)
        isVip: {
            type: Boolean,
            default: false
        },
        // @deprecated (legacy compatibility only)
        vipExpiresAt: {
            type: Date,
            default: null
        },
        // @deprecated (legacy compatibility only)
        vipPlan: {
            type: String,
            default: null
        },
        activeSessionId: {
            type: String,
            default: null
        },
        isBlocked: {
            type: Boolean,
            default: false
        },
        preferences: {
            type: [String],
            default: []
        },
        age: {
            type: Number,
            default: null
        }
    },
    {
        timestamps: true,
        toJSON: {
            transform: function (doc, ret) {
                delete ret.password;
                delete ret.activeSessionId;
                delete ret.__v;
                return ret;
            }
        },
        toObject: {
            transform: function (doc, ret) {
                delete ret.password;
                delete ret.activeSessionId;
                delete ret.__v;
                return ret;
            }
        }
    }
);

userSchema.pre('save', async function () {
    if (!this.isModified('password')) {
        return;
    }
    const salt = await bcrypt.genSalt(10);
    this.password = await bcrypt.hash(this.password, salt);
});

userSchema.methods.comparePassword = async function (candidatePassword) {
    return bcrypt.compare(candidatePassword, this.password);
};

module.exports = mongoose.model('User', userSchema);
