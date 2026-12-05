const bffService = require('../services/bffService');

// Toàn bộ nghiệp vụ thanh toán (gói, đơn, webhook, cấp VIP) thuộc payment-service; web chỉ hiển thị và chuyển tiếp.

/**
 * 1. Hiển thị trang bảng giá VIP công khai
 * GET /pricing
 */
exports.getPricingPage = async (req, res) => {
    const plans = await bffService.getPlanCatalog();
    res.render('pages/pricing', {
        title: 'Bảng Giá Gói VIP - CineVerse',
        plans,
        user: req.user || null,
        error: plans.length === 0 ? 'Chưa tải được bảng giá. Vui lòng thử lại sau.' : null
    });
};

/**
 * 2. API lấy danh sách các gói cước đang hoạt động
 * GET /api/payment/plans
 */
exports.getActivePlans = async (_req, res) => {
    const plans = await bffService.getPlanCatalog();
    if (plans.length === 0) {
        return res.status(502).json({ success: false, message: 'Chưa tải được danh sách gói cước.' });
    }
    return res.json({ success: true, plans });
};

/**
 * 3. API Khởi tạo đơn hàng thanh toán VietQR (giá lấy từ payment-service, client không gửi giá)
 * POST /api/payment/create-order
 */
exports.createOrder = async (req, res) => {
    if (!req.user) {
        return res.status(401).json({ success: false, requireAuth: true, message: 'Vui lòng đăng nhập để nâng cấp gói VIP.' });
    }
    const { planCode, paymentMethod } = req.body;
    if (!planCode || typeof planCode !== 'string') {
        return res.status(400).json({ success: false, message: 'Vui lòng chọn gói cước VIP.' });
    }
    try {
        const bffRes = await bffService.createPaymentOrder(planCode.trim().toLowerCase(), paymentMethod, req);
        if (bffRes && bffRes.success) {
            return res.status(201).json(bffRes);
        }
        const status = (bffRes && bffRes.status) || (bffRes && bffRes.requireAuth ? 401 : 400);
        return res.status(status >= 400 && status < 600 ? status : 400).json(bffRes || { success: false });
    } catch (error) {
        console.error('Lỗi khi tạo đơn hàng thanh toán:', error.message);
        return res.status(502).json({ success: false, message: 'Chưa thể tạo đơn hàng lúc này. Vui lòng thử lại.' });
    }
};

/**
 * 4. API Polling kiểm tra trạng thái thanh toán của đơn hàng
 * GET /api/payment/check-status/:orderCode
 */
exports.checkOrderStatus = async (req, res) => {
    const { orderCode } = req.params;
    if (!orderCode || !/^[A-Za-z0-9]{4,50}$/.test(orderCode)) {
        return res.status(400).json({ success: false, message: 'Mã đơn hàng không hợp lệ.' });
    }
    const result = await bffService.checkPaymentStatus(orderCode.toUpperCase(), req);
    if (!result || !result.success) {
        const status = (result && result.httpStatus) || 502;
        return res.status(status).json({ success: false, message: status === 404 ? 'Đơn hàng không tồn tại.' : 'Chưa kiểm tra được trạng thái đơn hàng.' });
    }
    return res.json(result);
};

/**
 * 5. Webhook SePay gửi tới domain web: chuyển nguyên vẹn sang payment-service (nơi kiểm khóa/HMAC, số tiền, cấp VIP)
 * POST /api/payment/sepay-webhook
 */
exports.sepayWebhook = async (req, res) => {
    const { status, data } = await bffService.forwardSepayWebhook(req);
    return res.status(status).json(data);
};
