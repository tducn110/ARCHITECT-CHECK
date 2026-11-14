const express = require('express');
const router = express.Router();
const controller = require('../controllers/paymentController');

// 1. VIP Plans
router.get(['/plans', '/payment/plans'], controller.getPlans);

// 2. Order management
router.post(['/create-order', '/payment/create-order'], controller.createOrder);
router.get(['/check-status/:orderCode', '/payment/check-status/:orderCode'], controller.checkOrderStatus);

// 3. Webhook SePay Ingress
router.post(['/webhooks/sepay', '/sepay-webhook', '/payment/sepay-webhook', '/'], controller.sepayWebhook);

// 4. SEC-01: Banned endpoints
router.all(['/simulate-success', '/payment/simulate-success'], controller.simulateSuccessBanned);

module.exports = router;
