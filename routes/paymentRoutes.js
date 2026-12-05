const express = require('express');
const router = express.Router();
const paymentController = require('../controllers/paymentController');
const { requireAuth } = require('../middlewares/authMiddleware');

// 1. Trang Bảng giá gói VIP
router.get('/pricing', paymentController.getPricingPage);

// 2. API lấy danh sách gói cước hoạt động
router.get('/api/payment/plans', paymentController.getActivePlans);

// 3. API tạo đơn hàng thanh toán VietQR
router.post('/api/payment/create-order', requireAuth, paymentController.createOrder);

// 4. API Polling kiểm tra trạng thái đơn hàng
router.get('/api/payment/check-status/:orderCode', paymentController.checkOrderStatus);

// 5. Webhook nhận thông báo biến động số dư tự động từ SePay
router.post('/api/payment/sepay-webhook', paymentController.sepayWebhook);

// SEC-01 Banned Endpoint: Giả lập thanh toán bị cấm trong production & v2
router.all('/api/payment/simulate-success', (req, res) => {
    return res.status(404).json({
        success: false,
        message: 'Endpoint giả lập thanh toán đã bị xóa bỏ theo chính sách bảo mật v2.'
    });
});

module.exports = router;
