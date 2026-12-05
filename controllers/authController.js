const bffService = require('../services/bffService');

const SESSION_REPLACED_MESSAGE = 'Tài khoản của bạn đã được đăng nhập trên một thiết bị khác. Vui lòng đăng nhập lại.';
const {
    COOKIE_NAME,
    getCookieOptions,
    sanitizeRedirectUrl
} = require('../middlewares/authMiddleware');

const ONBOARDING_GENRES = [
    { id: 'hanh-dong', name: 'Hành động', emoji: '💥', icon: 'fa-solid fa-gun', desc: 'Kịch tính, đấu súng & nghẹt thở' },
    { id: 'tinh-cam', name: 'Tình cảm', emoji: '💖', icon: 'fa-solid fa-heart', desc: 'Lãng mạn, sâu lắng & cảm xúc' },
    { id: 'hoat-hinh', name: 'Hoạt hình', emoji: '🎨', icon: 'fa-solid fa-wand-magic-sparkles', desc: 'Sáng tạo, rực rỡ & anime' },
    { id: 'vien-tuong', name: 'Viễn tưởng', emoji: '🚀', icon: 'fa-solid fa-rocket', desc: 'Vũ trụ, tương lai & công nghệ' },
    { id: 'hai-huoc', name: 'Hài hước', emoji: '😂', icon: 'fa-solid fa-face-laugh-beam', desc: 'Vui vẻ, hóm hỉnh & thư giãn' },
    { id: 'kinh-di', name: 'Kinh dị', emoji: '👻', icon: 'fa-solid fa-ghost', desc: 'Rùng rợn, giật gân & ma mị' },
    { id: 'phieu-luu', name: 'Phiêu lưu', emoji: '🏹', icon: 'fa-solid fa-compass', desc: 'Khám phá bí ẩn & thám hiểm' },
    { id: 'bi-an', name: 'Bí ẩn', emoji: '🕵️', icon: 'fa-solid fa-user-secret', desc: 'Trinh thám, phá án & đấu trí' },
    { id: 'gia-dinh', name: 'Gia đình', emoji: '👨‍👩‍👧‍👦', icon: 'fa-solid fa-people-roof', desc: 'Gắn kết, bài học & ấm áp' },
    { id: 'toi-pham', name: 'Tội phạm', emoji: '🔍', icon: 'fa-solid fa-handcuffs', desc: 'Hành động hình sự & thế giới ngầm' },
    { id: 'gia-tuong', name: 'Giả tưởng', emoji: '🧙', icon: 'fa-solid fa-dragon', desc: 'Ma thuật, sử thi & thần thoại' },
    { id: 'chien-tranh', name: 'Chiến tranh', emoji: '⚔️', icon: 'fa-solid fa-shield-halved', desc: 'Chiến trường hào hùng & lịch sử' }
];

/**
 * 1. Hiển thị trang đăng nhập
 * GET /login
 */
exports.getLoginPage = (req, res) => {
    if (req.user) {
        return res.redirect('/');
    }

    const redirectUrl = sanitizeRedirectUrl(req.query.redirect || '/');
    let errorMessage = null;
    if (req.query.reason === 'session_replaced') {
        errorMessage = SESSION_REPLACED_MESSAGE;
    }

    res.render('pages/login', {
        title: 'Đăng Nhập - CineVerse',
        error: errorMessage,
        redirect: redirectUrl,
        usernameOrEmail: ''
    });
};

/**
 * 2. Xử lý đăng nhập
 * POST /login
 */
exports.postLogin = async (req, res) => {
    const { usernameOrEmail, password, redirect } = req.body;
    const redirectUrl = sanitizeRedirectUrl(redirect || req.query.redirect || '/');
    const isApi = req.originalUrl.startsWith('/api/') || (req.headers.accept && req.headers.accept.includes('application/json'));

    try {
        if (!usernameOrEmail || !password) {
            const errorMsg = 'Vui lòng điền đầy đủ tên đăng nhập/email và mật khẩu.';
            if (isApi) {
                return res.status(400).json({ success: false, message: errorMsg });
            }
            return res.status(400).render('pages/login', {
                title: 'Đăng Nhập - CineVerse',
                error: errorMsg,
                redirect: redirectUrl,
                usernameOrEmail: usernameOrEmail || ''
            });
        }

        const normalizedIdentifier = usernameOrEmail.trim().toLowerCase();

        // Xác thực qua Identity Service (gateway); identity cấp token và session duy nhất
        const bffRes = await bffService.login(normalizedIdentifier, password, req);
        if (bffRes && bffRes.success && bffRes.token) {
            res.cookie(COOKIE_NAME, bffRes.token, getCookieOptions(req));
            if (isApi) {
                return res.json({
                    success: true,
                    message: bffRes.message || 'Đăng nhập thành công.',
                    user: bffRes.user
                });
            }
            return res.redirect(sanitizeRedirectUrl(bffRes.redirectTo || redirectUrl));
        }

        // Phản hồi lỗi chung để bảo mật, tránh dò quét tài khoản
        const failMsg = (bffRes && bffRes.message) || 'Tên đăng nhập hoặc mật khẩu không chính xác.';
        if (isApi) {
            return res.status(401).json({ success: false, message: failMsg });
        }
        return res.status(401).render('pages/login', {
            title: 'Đăng Nhập - CineVerse',
            error: failMsg,
            redirect: redirectUrl,
            usernameOrEmail
        });
    } catch (error) {
        console.error('Lỗi khi xử lý đăng nhập:', error.message);
        const serverErrorMsg = 'Đã có lỗi xảy ra trong quá trình đăng nhập. Vui lòng thử lại sau.';
        if (isApi) {
            return res.status(500).json({ success: false, message: serverErrorMsg });
        }
        return res.status(500).render('pages/login', {
            title: 'Đăng Nhập - CineVerse',
            error: serverErrorMsg,
            redirect: redirectUrl,
            usernameOrEmail: usernameOrEmail || ''
        });
    }
};

/**
 * 3. Hiển thị trang đăng ký
 * GET /register
 */
exports.getRegisterPage = (req, res) => {
    if (req.user) {
        return res.redirect('/');
    }

    const redirectUrl = sanitizeRedirectUrl(req.query.redirect || '/');
    res.render('pages/register', {
        title: 'Đăng Ký Tài Khoản - CineVerse',
        error: null,
        redirect: redirectUrl,
        formData: {}
    });
};

/**
 * 4. Xử lý đăng ký tài khoản mới
 * POST /register
 */
exports.postRegister = async (req, res) => {
    const { username, email, password, confirmPassword, redirect } = req.body;
    const redirectUrl = sanitizeRedirectUrl(redirect || req.query.redirect || '/');
    const isApi = req.originalUrl.startsWith('/api/') || (req.headers.accept && req.headers.accept.includes('application/json'));

    const formData = {
        username: username || '',
        email: email || ''
    };

    try {
        if (!username || !email || !password || !confirmPassword) {
            throw new Error('Vui lòng điền đầy đủ tất cả các trường.');
        }

        const normalizedUsername = username.trim().toLowerCase();
        const normalizedEmail = email.trim().toLowerCase();

        if (normalizedUsername.length < 3 || normalizedUsername.length > 30) {
            throw new Error('Tên người dùng phải có từ 3 đến 30 ký tự.');
        }

        const emailRegex = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
        if (!emailRegex.test(normalizedEmail)) {
            throw new Error('Định dạng email không hợp lệ.');
        }

        if (password.length < 6) {
            throw new Error('Mật khẩu phải chứa ít nhất 6 ký tự.');
        }

        if (password !== confirmPassword) {
            throw new Error('Mật khẩu xác nhận không khớp.');
        }

        const onboardingUrl = redirectUrl && redirectUrl !== '/'
            ? `/onboarding?redirect=${encodeURIComponent(redirectUrl)}`
            : '/onboarding';

        // Tạo tài khoản trong Identity Service (gateway)
        const bffRes = await bffService.register(normalizedUsername, normalizedEmail, password, req);
        if (!bffRes || !bffRes.success || !bffRes.token) {
            throw new Error((bffRes && bffRes.message) || 'Đăng ký tài khoản thất bại.');
        }
        res.cookie(COOKIE_NAME, bffRes.token, getCookieOptions(req));
        if (isApi) {
            return res.status(201).json({
                success: true,
                message: bffRes.message || 'Đăng ký tài khoản thành công.',
                user: bffRes.user,
                redirectTo: onboardingUrl
            });
        }
        return res.redirect(onboardingUrl);
    } catch (error) {
        if (isApi) {
            return res.status(400).json({ success: false, message: error.message });
        }
        return res.status(400).render('pages/register', {
            title: 'Đăng Ký Tài Khoản - CineVerse',
            error: error.message,
            redirect: redirectUrl,
            formData
        });
    }
};

/**
 * 5. Xử lý đăng xuất
 * GET/POST /logout
 */
exports.logout = async (req, res) => {
    try {
        await bffService.logout(req);
    } catch (_) { /* best-effort: lỗi phụ không chặn luồng chính */ }

    res.clearCookie(COOKIE_NAME, getCookieOptions(req));

    const isApi = req.originalUrl.startsWith('/api/') || (req.headers.accept && req.headers.accept.includes('application/json'));
    if (isApi) {
        return res.json({ success: true, message: 'Đã đăng xuất thành công.' });
    }

    return res.redirect('/');
};

/**
 * 6. API lấy thông tin người dùng hiện tại
 * GET /api/auth/me
 */
exports.getCurrentUser = (req, res) => {
    if (req.sessionReplaced) {
        return res.status(401).json({
            success: false,
            code: 'SESSION_REPLACED',
            message: SESSION_REPLACED_MESSAGE
        });
    }

    if (!req.user) {
        return res.status(401).json({ success: false, user: null });
    }
    return res.json({
        success: true,
        user: {
            id: req.user._id,
            username: req.user.username,
            email: req.user.email,
            isVip: Boolean(req.user.isVip),
            role: req.user.role || 'user',
            preferences: req.user.preferences || [],
            age: req.user.age ?? null
        }
    });
};

/**
 * 9. Hiển thị trang Onboarding (chọn thể loại phim yêu thích)
 * GET /onboarding
 */
exports.getOnboardingPage = (req, res) => {
    if (!req.user) {
        const redirectUrl = sanitizeRedirectUrl(req.originalUrl);
        return res.redirect(`/login?redirect=${encodeURIComponent(redirectUrl)}`);
    }

    const redirectUrl = sanitizeRedirectUrl(req.query.redirect || '/');
    res.render('pages/onboarding', {
        title: 'Khảo Sát Sở Thích - CineVerse',
        user: req.user,
        genres: ONBOARDING_GENRES,
        currentPreferences: req.user.preferences || [],
        currentAge: req.user.age ?? '',
        redirect: redirectUrl,
        error: null
    });
};

/**
 * 10. Xử lý lưu sở thích (preferences) và độ tuổi (age) sau onboarding
 * POST /onboarding
 */
exports.postOnboarding = async (req, res) => {
    const isApi = req.originalUrl.startsWith('/api/') || (req.headers.accept && req.headers.accept.includes('application/json'));

    if (!req.user) {
        if (isApi) {
            return res.status(401).json({
                success: false,
                requireAuth: true,
                message: 'Vui lòng đăng nhập để lưu sở thích phim.'
            });
        }
        return res.redirect('/login?redirect=%2Fonboarding');
    }

    const redirectUrl = sanitizeRedirectUrl(req.body.redirect || req.query.redirect || '/');

    try {
        let { preferences, genres, age } = req.body;
        let selectedPreferences = preferences !== undefined ? preferences : genres;

        if (typeof selectedPreferences === 'string') {
            try {
                const parsed = JSON.parse(selectedPreferences);
                if (Array.isArray(parsed)) {
                    selectedPreferences = parsed;
                } else {
                    selectedPreferences = [selectedPreferences];
                }
            } catch (_err) {
                if (selectedPreferences.includes(',')) {
                    selectedPreferences = selectedPreferences.split(',').map((g) => g.trim());
                } else if (selectedPreferences.trim().length > 0) {
                    selectedPreferences = [selectedPreferences.trim()];
                } else {
                    selectedPreferences = [];
                }
            }
        }

        if (!Array.isArray(selectedPreferences)) {
            selectedPreferences = [];
        }

        // Chuẩn hóa và làm sạch mảng sở thích
        selectedPreferences = selectedPreferences
            .map((item) => (typeof item === 'string' ? item.trim() : ''))
            .filter((item) => item.length > 0);

        // Loại bỏ trùng lặp nếu có
        selectedPreferences = [...new Set(selectedPreferences)];

        // Kiểm tra số lượng: 3 - 5 thể loại
        if (selectedPreferences.length < 3 || selectedPreferences.length > 5) {
            const errorMsg = 'Vui lòng chọn từ 3 đến 5 thể loại phim yêu thích.';
            if (isApi) {
                return res.status(400).json({ success: false, message: errorMsg });
            }
            return res.status(400).render('pages/onboarding', {
                title: 'Khảo Sát Sở Thích - CineVerse',
                user: req.user,
                genres: ONBOARDING_GENRES,
                currentPreferences: selectedPreferences,
                currentAge: age || req.user.age || '',
                redirect: redirectUrl,
                error: errorMsg
            });
        }

        const updateData = {
            preferences: selectedPreferences
        };

        if (age !== undefined && age !== null && String(age).trim() !== '') {
            const parsedAge = Number(age);
            if (Number.isInteger(parsedAge) && parsedAge >= 1 && parsedAge <= 120) {
                updateData.age = parsedAge;
            } else {
                const ageError = 'Độ tuổi không hợp lệ (từ 1 đến 120 tuổi).';
                if (isApi) {
                    return res.status(400).json({ success: false, message: ageError });
                }
                return res.status(400).render('pages/onboarding', {
                    title: 'Khảo Sát Sở Thích - CineVerse',
                    user: req.user,
                    genres: ONBOARDING_GENRES,
                    currentPreferences: selectedPreferences,
                    currentAge: age,
                    redirect: redirectUrl,
                    error: ageError
                });
            }
        }

        // Lưu preferences qua Identity Service (gateway)
        const bffRes = await bffService.postOnboarding(selectedPreferences, updateData.age, req);
        if (!bffRes || !bffRes.success) {
            throw new Error((bffRes && bffRes.message) || 'Identity service từ chối lưu sở thích.');
        }
        const updatedUser = {
            preferences: bffRes.preferences || selectedPreferences,
            age: bffRes.age !== undefined ? bffRes.age : updateData.age
        };

        if (req.user) {
            req.user.preferences = updatedUser?.preferences || selectedPreferences;
            if (updateData.age !== undefined) {
                req.user.age = updateData.age;
            }
        }

        if (isApi) {
            return res.json({
                success: true,
                message: 'Đã lưu sở thích thành công!',
                preferences: updatedUser ? updatedUser.preferences : selectedPreferences,
                age: updatedUser ? (updatedUser.age ?? null) : (updateData.age ?? null),
                redirectTo: redirectUrl
            });
        }

        return res.redirect(redirectUrl);
    } catch (error) {
        console.error('Lỗi khi lưu preferences onboarding:', error.message);
        const serverError = 'Đã có lỗi xảy ra khi lưu sở thích. Vui lòng thử lại.';
        if (isApi) {
            return res.status(500).json({ success: false, message: serverError });
        }
        return res.status(500).render('pages/onboarding', {
            title: 'Khảo Sát Sở Thích - CineVerse',
            user: req.user,
            genres: ONBOARDING_GENRES,
            currentPreferences: [],
            currentAge: '',
            redirect: redirectUrl,
            error: serverError
        });
    }
};

exports.ONBOARDING_GENRES = ONBOARDING_GENRES;
