const crypto = require('crypto');
const VipPlan = require('../models/vipPlanModel');
const Order = require('../models/orderModel');
const User = require('../models/userModel');
const bffService = require('../services/bffService');

/**
 * Lấy cấu hình thông tin ngân hàng nhận thanh toán VietQR
 */
function getBankConfig() {
    return {
        bankId: process.env.BANK_ID || 'MBBank',
        bankAccount: process.env.BANK_ACCOUNT || '0987654321',
        bankAccountName: (process.env.BANK_ACCOUNT_NAME || 'CINEVERSE VIP').toUpperCase()
    };
}

/**
 * 1. Hiển thị trang bảng giá VIP công khai
 * GET /pricing
 */
exports.getPricingPage = async (req, res) => {
    try {
        let plans = [];
        if (process.env.NODE_ENV !== 'test') {
            try {
                const bffPlans = await bffService.getVipPlans();
                if (Array.isArray(bffPlans) && bffPlans.length > 0) {
                    plans = bffPlans;
                }
            } catch (_bffErr) { /* fallback */ }
        }

        if (plans.length === 0) {
            await VipPlan.seedDefaultPlans();
            plans = await VipPlan.find({ isActive: true }).sort({ order: 1 });
        }

        res.render('pages/pricing', {
            title: 'Bảng Giá Gói VIP - CineVerse',
            plans,
            user: req.user || null
        });
    } catch (error) {
        console.error('Lỗi khi tải trang bảng giá:', error.message);
        res.status(500).render('pages/error', {
            title: 'Lỗi máy chủ',
            message: 'Không thể tải bảng giá lúc này. Vui lòng thử lại sau.'
        });
    }
};

/**
 * 2. API lấy danh sách các gói cước đang hoạt động
 * GET /api/payment/plans
 */
exports.getActivePlans = async (_req, res) => {
    try {
        if (process.env.NODE_ENV !== 'test') {
            try {
                const bffPlans = await bffService.getVipPlans();
                if (Array.isArray(bffPlans) && bffPlans.length > 0) {
                    return res.json({ success: true, plans: bffPlans });
                }
            } catch (_bffErr) { /* fallback */ }
        }

        await VipPlan.seedDefaultPlans();
        const plans = await VipPlan.find({ isActive: true }).sort({ order: 1 });
        return res.json({ success: true, plans });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

/**
 * 3. API Khởi tạo đơn hàng thanh toán VietQR
 * POST /api/payment/create-order
 */
exports.createOrder = async (req, res) => {
    try {
        if (!req.user) {
            return res.status(401).json({
                success: false,
                requireAuth: true,
                message: 'Vui lòng đăng nhập để nâng cấp gói VIP.'
            });
        }

        const { planCode, paymentMethod } = req.body;
        if (!planCode) {
            return res.status(400).json({ success: false, message: 'Vui lòng chọn gói cước VIP.' });
        }

        // Lấy giá và thông tin gói trực tiếp từ database (bảo mật, chống sửa giá)
        const plan = await VipPlan.findOne({ code: String(planCode).trim().toLowerCase(), isActive: true });
        if (!plan) {
            return res.status(404).json({ success: false, message: 'Gói cước không tồn tại hoặc đã tạm dừng.' });
        }

        // Sinh mã đơn hàng duy nhất ngẫu nhiên (VD: CV + 6 ký tự số/chữ hoa)
        const randomSuffix = crypto.randomBytes(3).toString('hex').toUpperCase();
        const orderCode = `CV${Date.now().toString().slice(-4)}${randomSuffix}`;

        const bank = getBankConfig();
        const transferContent = orderCode;

        // Sinh đường dẫn ảnh mã VietQR chuẩn quốc gia
        const qrCodeUrl = `https://img.vietqr.io/image/${encodeURIComponent(bank.bankId)}-${encodeURIComponent(bank.bankAccount)}-compact2.png?amount=${plan.price}&addInfo=${encodeURIComponent(transferContent)}&accountName=${encodeURIComponent(bank.bankAccountName)}`;

        const order = await Order.create({
            orderCode,
            user: req.user._id,
            planId: plan._id,
            planCode: plan.code,
            planName: plan.name,
            durationDays: plan.durationDays,
            amount: plan.price,
            paymentMethod: paymentMethod === 'momo' || paymentMethod === 'vnpay' ? paymentMethod : 'vietqr',
            status: 'pending',
            transferContent,
            qrCodeUrl,
            expiresAt: new Date(Date.now() + 15 * 60 * 1000)
        });

        return res.status(201).json({
            success: true,
            order: {
                orderCode: order.orderCode,
                planName: order.planName,
                durationDays: order.durationDays,
                amount: order.amount,
                paymentMethod: order.paymentMethod,
                transferContent: order.transferContent,
                qrCodeUrl: order.qrCodeUrl,
                expiresAt: order.expiresAt
            },
            bankInfo: bank
        });
    } catch (error) {
        console.error('Lỗi khi tạo đơn hàng thanh toán:', error.message);
        return res.status(500).json({ success: false, message: 'Lỗi máy chủ khi tạo đơn hàng.' });
    }
};

/**
 * 4. API Polling kiểm tra trạng thái thanh toán của đơn hàng
 * GET /api/payment/check-status/:orderCode
 */
exports.checkOrderStatus = async (req, res) => {
    try {
        const { orderCode } = req.params;
        if (!orderCode) {
            return res.status(400).json({ success: false, message: 'Thiếu mã đơn hàng.' });
        }

        // Ưu tiên 1: Tra cứu trạng thái từ Payment Microservice & PostgreSQL qua API Gateway (BFF)
        if (process.env.NODE_ENV !== 'test') {
            try {
                const bffStatus = await bffService.checkPaymentStatus(orderCode);
                if (bffStatus && bffStatus.success) {
                    return res.json(bffStatus);
                }
            } catch (_bffErr) { /* fallback */ }
        }

        const order = await Order.findOne({ orderCode: String(orderCode).trim().toUpperCase() });
        if (!order) {
            return res.status(404).json({ success: false, message: 'Đơn hàng không tồn tại.' });
        }

        // Tự động chuyển trạng thái expired nếu quá hạn 15 phút
        if (order.status === 'pending' && new Date() > order.expiresAt) {
            order.status = 'expired';
            await order.save();
        }

        return res.json({
            success: true,
            orderCode: order.orderCode,
            status: order.status,
            isCompleted: order.status === 'completed',
            isExpired: order.status === 'expired'
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

/**
 * Xác thực API Key của SePay (fail-closed: từ chối mọi request nếu chưa cấu hình SEPAY_API_KEY)
 */
function isValidSepayApiKey(req) {
    const expectedApiKey = process.env.SEPAY_API_KEY;
    if (!expectedApiKey) return false;

    const authHeader = String(req.headers['authorization'] || '');
    const provided = authHeader.startsWith('Apikey ')
        ? authHeader.slice('Apikey '.length)
        : String(req.headers['x-api-key'] || '');
    if (!provided) return false;

    const providedHash = crypto.createHash('sha256').update(provided).digest();
    const expectedHash = crypto.createHash('sha256').update(expectedApiKey).digest();
    return crypto.timingSafeEqual(providedHash, expectedHash);
}

/**
 * 5. Webhook tiếp nhận thanh toán tự động từ SePay khi có biến động số dư ngân hàng
 * POST /api/payment/sepay-webhook
 */
exports.sepayWebhook = async (req, res) => {
    try {
        if (!isValidSepayApiKey(req)) {
            return res.status(401).json({ success: false, message: 'Sai mã xác thực Webhook SePay.' });
        }

        const { content, transferAmount, id, referenceCode } = req.body || {};
        if (!content || !transferAmount) {
            return res.status(400).json({ success: false, message: 'Dữ liệu giao dịch không đầy đủ.' });
        }

        // Trích xuất mã đơn hàng dạng CV... trong nội dung chuyển khoản
        const contentStr = String(content).toUpperCase();
        const codeMatch = contentStr.match(/CV[A-Z0-9]{6,14}/);
        if (!codeMatch) {
            return res.json({ success: true, message: 'Nội dung chuyển khoản không chứa mã đơn hàng CineVerse.' });
        }

        const matchedCode = codeMatch[0];
        const pendingOrder = await Order.findOne({ orderCode: matchedCode, status: 'pending' });
        if (!pendingOrder) {
            return res.json({ success: true, message: 'Không tìm thấy đơn hàng đang chờ tương ứng.' });
        }

        const now = new Date();
        if (pendingOrder.expiresAt && new Date(pendingOrder.expiresAt) <= now) {
            return res.status(400).json({ success: false, message: 'Đơn hàng đã hết hạn thanh toán.' });
        }

        // Kiểm tra số tiền chuyển phải >= số tiền đơn hàng
        const paidAmount = Number(transferAmount);
        if (!Number.isFinite(paidAmount) || paidAmount < pendingOrder.amount) {
            return res.status(400).json({
                success: false,
                message: `Số tiền chuyển (${transferAmount}đ) không đủ so với giá gói (${pendingOrder.amount}đ).`
            });
        }

        // Chuyển trạng thái nguyên tử: chỉ một lần gọi webhook được phép hoàn tất đơn
        const order = await Order.findOneAndUpdate(
            {
                orderCode: matchedCode,
                status: 'pending',
                expiresAt: { $gt: now },
                amount: { $lte: paidAmount }
            },
            {
                $set: {
                    status: 'completed',
                    paidAt: now,
                    transactionId: String(id || referenceCode || 'SEPAY_' + Date.now())
                }
            },
            { new: true }
        );
        if (!order) {
            return res.json({ success: true, message: 'Đơn hàng đã được xử lý trước đó.' });
        }

        // Tự động cấp quyền và gia hạn thời gian VIP cho người dùng
        const user = await User.findById(order.user);
        if (user) {
            const currentExpire = user.vipExpiresAt && user.vipExpiresAt > now ? user.vipExpiresAt : now;
            const newExpire = new Date(currentExpire.getTime() + order.durationDays * 24 * 60 * 60 * 1000);

            user.isVip = true;
            user.vipExpiresAt = newExpire;
            user.vipPlan = order.planName;
            await user.save();
        }

        return res.json({
            success: true,
            message: 'Đã xác nhận thanh toán và nâng cấp VIP thành công.',
            orderCode: order.orderCode
        });
    } catch (error) {
        console.error('Lỗi khi xử lý SePay Webhook:', error.message);
        return res.status(500).json({ success: false, message: 'Lỗi xử lý webhook.' });
    }
};

/**
 * 6. API Giả lập thanh toán thành công (Sandbox Simulator 1-Click cho Demo/Chấm điểm)
 * POST /api/payment/simulate-success
 */
exports.simulateSuccess = async (req, res) => {
    try {
        if (!req.user) {
            return res.status(401).json({ success: false, message: 'Vui lòng đăng nhập.' });
        }

        const { orderCode } = req.body;
        if (!orderCode) {
            return res.status(400).json({ success: false, message: 'Thiếu mã đơn hàng.' });
        }

        const order = await Order.findOne({
            orderCode: String(orderCode).trim().toUpperCase()
        });

        if (!order) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy đơn hàng.' });
        }

        if (order.status === 'completed') {
            return res.json({ success: true, message: 'Đơn hàng này đã được thanh toán trước đó.' });
        }

        if (order.status === 'expired' || new Date() > order.expiresAt) {
            return res.status(400).json({ success: false, message: 'Đơn hàng này đã hết hạn (quá 15 phút).' });
        }

        // Cập nhật hoàn tất đơn hàng
        order.status = 'completed';
        order.paidAt = new Date();
        order.transactionId = `SANDBOX_${Date.now()}`;
        await order.save();

        // Cấp quyền và cộng dồn ngày VIP cho người dùng
        const user = await User.findById(order.user);
        if (user) {
            const now = new Date();
            const currentExpire = user.vipExpiresAt && user.vipExpiresAt > now ? user.vipExpiresAt : now;
            const newExpire = new Date(currentExpire.getTime() + order.durationDays * 24 * 60 * 60 * 1000);

            user.isVip = true;
            user.vipExpiresAt = newExpire;
            user.vipPlan = order.planName;
            await user.save();
        }

        return res.json({
            success: true,
            message: '🎉 Thanh toán giả lập thành công! Gói VIP đã được kích hoạt.',
            order: {
                orderCode: order.orderCode,
                planName: order.planName,
                durationDays: order.durationDays,
                status: order.status
            }
        });
    } catch (error) {
        console.error('Lỗi khi giả lập thanh toán:', error.message);
        return res.status(500).json({ success: false, message: 'Lỗi server.' });
    }
};
