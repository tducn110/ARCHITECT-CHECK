const crypto = require('crypto');
const jwt = require('jsonwebtoken');
const User = require('../models/userModel');

const LEGACY_DEFAULT_SECRET = 'cineverse-v2-dev-secret-key-change-in-prod';
const JWT_SECRET = process.env.JWT_SECRET;
if (!JWT_SECRET || JWT_SECRET === LEGACY_DEFAULT_SECRET) {
    throw new Error('[Identity Service] JWT_SECRET chưa được cấu hình hoặc đang dùng giá trị mặc định công khai. Từ chối khởi động.');
}
const JWT_EXPIRES_IN = process.env.JWT_EXPIRES_IN || '7d';

const GENRE_MAP = {
    'hanh-dong': 'Hành động',
    'tinh-cam': 'Tình cảm',
    'hoat-hinh': 'Hoạt hình',
    'vien-tuong': 'Viễn tưởng',
    'hai-huoc': 'Hài hước',
    'kinh-di': 'Kinh dị',
    'phieu-luu': 'Phiêu lưu',
    'bi-an': 'Bí ẩn',
    'gia-dinh': 'Gia đình',
    'toi-pham': 'Tội phạm',
    'gia-tuong': 'Giả tưởng',
    'chien-tranh': 'Chiến tranh',
    'tai-lieu': 'Tài liệu',
    'chinh-kich': 'Chính kịch'
};

const ONBOARDING_GENRES = Object.values(GENRE_MAP).concat(Object.keys(GENRE_MAP));

function generateToken(user, sessionId) {
    return jwt.sign(
        {
            id: user._id.toString(),
            role: user.role,
            sessionId: sessionId
        },
        JWT_SECRET,
        { expiresIn: JWT_EXPIRES_IN }
    );
}

// 1. Đăng ký tài khoản
exports.register = async (req, res) => {
    try {
        const { username, email, password } = req.body;
        if (!username || !email || !password) {
            return res.status(400).json({ success: false, message: 'Vui lòng điền đầy đủ thông tin.' });
        }

        const existingUser = await User.findOne({
            $or: [{ email: email.toLowerCase().trim() }, { username: username.toLowerCase().trim() }]
        });

        if (existingUser) {
            return res.status(400).json({
                success: false,
                message: existingUser.email === email.toLowerCase().trim()
                    ? 'Email này đã được sử dụng.'
                    : 'Tên người dùng này đã tồn tại.'
            });
        }

        const sessionId = crypto.randomUUID();
        const newUser = await User.create({
            username: username.toLowerCase().trim(),
            email: email.toLowerCase().trim(),
            password,
            activeSessionId: sessionId
        });

        const token = generateToken(newUser, sessionId);

        return res.status(201).json({
            success: true,
            message: 'Đăng ký thành công.',
            token,
            redirectTo: '/onboarding',
            user: {
                id: newUser._id,
                username: newUser.username,
                email: newUser.email,
                role: newUser.role,
                isVip: newUser.isVip,
                preferences: newUser.preferences,
                age: newUser.age
            }
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 2. Đăng nhập
exports.login = async (req, res) => {
    try {
        const { identifier, password } = req.body;
        if (!identifier || !password) {
            return res.status(400).json({ success: false, message: 'Vui lòng nhập tài khoản và mật khẩu.' });
        }

        const cleanIdentifier = identifier.toLowerCase().trim();
        const user = await User.findOne({
            $or: [{ email: cleanIdentifier }, { username: cleanIdentifier }]
        });

        if (!user) {
            return res.status(401).json({ success: false, message: 'Tài khoản hoặc mật khẩu không đúng.' });
        }

        if (user.isBlocked) {
            return res.status(403).json({ success: false, message: 'Tài khoản của bạn đã bị khóa. Vui lòng liên hệ quản trị viên.' });
        }

        const isMatch = await user.comparePassword(password);
        if (!isMatch) {
            return res.status(401).json({ success: false, message: 'Tài khoản hoặc mật khẩu không đúng.' });
        }

        // Tạo phiên đăng nhập duy nhất (Single-device session)
        const sessionId = crypto.randomUUID();
        user.activeSessionId = sessionId;
        await user.save();

        const token = generateToken(user, sessionId);

        const needsOnboarding = (!user.preferences || user.preferences.length === 0) && !user.age;
        const redirectTo = needsOnboarding ? '/onboarding' : '/';

        return res.json({
            success: true,
            message: 'Đăng nhập thành công.',
            token,
            redirectTo,
            user: {
                id: user._id,
                username: user.username,
                email: user.email,
                role: user.role,
                isVip: user.isVip,
                vipExpiresAt: user.vipExpiresAt,
                preferences: user.preferences,
                age: user.age
            }
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 3. Đăng xuất
exports.logout = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.user?.id;
        if (userId) {
            await User.findByIdAndUpdate(userId, { activeSessionId: null });
        }
        return res.json({ success: true, message: 'Đăng xuất thành công.' });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 4. Lấy thông tin user hiện tại (GET /api/auth/me)
exports.getCurrentUser = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.user?.id;
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Chưa xác thực.' });
        }

        const user = await User.findById(userId);
        if (!user || user.isBlocked) {
            return res.status(401).json({ success: false, message: 'Tài khoản không tồn tại hoặc đã bị khóa.' });
        }

        const sessionId = req.headers['x-session-id'];
        if (!sessionId || !user.activeSessionId || sessionId !== user.activeSessionId) {
            return res.status(401).json({ success: false, message: 'Phiên đăng nhập đã bị thu hồi hoặc đã hết hạn.' });
        }

        // Kiểm tra hết hạn VIP tự động
        if (user.isVip && user.vipExpiresAt && new Date() > user.vipExpiresAt) {
            user.isVip = false;
            user.vipPlan = null;
            await user.save();
        }

        return res.json({
            success: true,
            user: {
                id: user._id,
                username: user.username,
                email: user.email,
                role: user.role,
                isVip: user.isVip,
                vipExpiresAt: user.vipExpiresAt,
                vipPlan: user.vipPlan,
                preferences: user.preferences,
                age: user.age,
                isBlocked: user.isBlocked,
                activeSessionId: user.activeSessionId
            }
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 5. Khảo sát sở thích (POST /api/auth/onboarding)
exports.postOnboarding = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || req.user?.id;
        if (!userId) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        let rawGenres = req.body.genres || req.body.preferences || [];
        if (typeof rawGenres === 'string') rawGenres = [rawGenres];

        // Normalize genres (support slug or display name)
        const normalized = rawGenres.map(g => {
            if (typeof g !== 'string') return null;
            const clean = g.trim();
            const lower = clean.toLowerCase();
            if (GENRE_MAP[lower]) return GENRE_MAP[lower];
            return clean;
        }).filter(Boolean);

        const uniqueGenres = Array.from(new Set(normalized));

        if (uniqueGenres.length < 3) {
            return res.status(400).json({ success: false, message: 'Vui lòng chọn ít nhất 3 thể loại yêu thích.' });
        }
        if (uniqueGenres.length > 5) {
            return res.status(400).json({ success: false, message: 'Chỉ được chọn tối đa 5 thể loại.' });
        }

        let parsedAge = null;
        const age = req.body.age;
        if (age !== undefined && age !== null && String(age).trim() !== '') {
            parsedAge = Number(age);
            if (isNaN(parsedAge) || parsedAge < 1 || parsedAge > 120) {
                return res.status(400).json({ success: false, message: 'Độ tuổi không hợp lệ (từ 1 đến 120).' });
            }
        }

        const updatedUser = await User.findByIdAndUpdate(
            userId,
            { preferences: uniqueGenres, age: parsedAge },
            { new: true }
        );

        return res.json({
            success: true,
            message: 'Lưu sở thích thành công.',
            preferences: updatedUser ? updatedUser.preferences : uniqueGenres,
            age: updatedUser ? updatedUser.age : parsedAge,
            redirectTo: '/'
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

// 6. Xác thực Token & Session (Internal Service API cho Gateway)
exports.validateSession = async (req, res) => {
    try {
        const { token } = req.body;
        if (!token) {
            return res.status(401).json({ valid: false, message: 'Missing token' });
        }

        const decoded = jwt.verify(token, JWT_SECRET, { algorithms: ['HS256'] });
        const user = await User.findById(decoded.id);

        if (!user || user.isBlocked) {
            return res.status(401).json({ valid: false, message: 'User blocked or deleted' });
        }

        // So khớp activeSessionId để đảm bảo 1 tài khoản chỉ đăng nhập 1 thiết bị
        // Phiên đã đăng xuất (activeSessionId = null) hoặc bị thay thế đều bị từ chối
        if (!decoded.sessionId || !user.activeSessionId || decoded.sessionId !== user.activeSessionId) {
            return res.status(401).json({ valid: false, message: 'Session revoked or superseded' });
        }

        return res.json({
            valid: true,
            user: {
                id: user._id.toString(),
                role: user.role,
                isVip: user.isVip,
                username: user.username
            }
        });
    } catch (error) {
        return res.status(401).json({ valid: false, message: error.message });
    }
};
