const crypto = require('crypto');
const { pool } = require('../config/db');
const { triggerOutboxFlush } = require('../events/outboxPublisher');

const SEPAY_WEBHOOK_SECRET = process.env.SEPAY_WEBHOOK_SECRET || '';
const WEBHOOK_TOLERANCE_SECONDS = 300;

if (!SEPAY_WEBHOOK_SECRET) {
    console.warn('[Payment Service] SEPAY_WEBHOOK_SECRET chưa được cấu hình: mọi webhook SePay sẽ bị từ chối.');
}

// Chữ ký = HMAC-SHA256(SEPAY_WEBHOOK_SECRET, `${timestamp}.${rawBody}`) dạng hex
function verifySepaySignature(signatureHeader, timestampHeader, rawBody) {
    if (!/^[0-9a-f]{64}$/i.test(signatureHeader)) return false;
    const expectedSig = crypto.createHmac('sha256', SEPAY_WEBHOOK_SECRET)
        .update(`${timestampHeader}.${rawBody}`)
        .digest();
    return crypto.timingSafeEqual(Buffer.from(signatureHeader, 'hex'), expectedSig);
}

function getBankConfig() {
    return {
        bankId: process.env.BANK_ID || 'MBBank',
        bankAccount: process.env.BANK_ACCOUNT || '0987654321',
        bankAccountName: (process.env.BANK_ACCOUNT_NAME || 'CINEVERSE VIP').toUpperCase()
    };
}

// Helper trích xuất Real Client IP
function getClientIp(req) {
    return req.headers['x-client-ip'] ||
           req.headers['cf-connecting-ip'] ||
           (req.headers['x-forwarded-for'] ? req.headers['x-forwarded-for'].split(',')[0].trim() : null) ||
           req.headers['x-real-ip'] ||
           req.socket?.remoteAddress ||
           '127.0.0.1';
}

function getUserAgent(req) {
    return req.headers['x-client-user-agent'] || req.headers['user-agent'] || 'unknown';
}

/**
 * 1. Lấy danh sách các gói VIP công khai
 * GET /plans hoặc GET /api/payment/plans
 */
exports.getPlans = async (_req, res) => {
    try {
        const result = await pool.query(`
            SELECT code, name, price, duration_days as "durationDays", sort_order
            FROM vip_plans
            WHERE is_active = TRUE
            ORDER BY sort_order ASC
        `);
        return res.json({ success: true, plans: result.rows });
    } catch (error) {
        console.error('[Payment Service] Lỗi getPlans:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

/**
 * 2. Khởi tạo đơn hàng thanh toán VietQR
 * POST /create-order hoặc POST /api/payment/create-order
 */
exports.createOrder = async (req, res) => {
    try {
        const userId = req.headers['x-user-id'] || null;
        if (!userId) {
            return res.status(401).json({
                success: false,
                requireAuth: true,
                message: 'Vui lòng đăng nhập để nâng cấp gói VIP.'
            });
        }

        const clientIp = getClientIp(req);
        const userAgent = getUserAgent(req);

        // Anti-Fraud & Spam Protection: Giới hạn tối đa 5 đơn hàng chưa thanh toán trong 10 phút từ 1 IP hoặc 1 tài khoản
        if (clientIp !== '127.0.0.1' && clientIp !== '::1' && !clientIp.startsWith('172.') && !clientIp.startsWith('10.')) {
            const pendingCheck = await pool.query(
                `SELECT COUNT(*) as pending_count 
                 FROM orders 
                 WHERE (ip_address = $1 OR user_id = $2) 
                   AND status = 'pending' 
                   AND created_at > NOW() - INTERVAL '10 minutes'`,
                [clientIp, userId]
            );
            const pendingCount = parseInt(pendingCheck.rows[0].pending_count) || 0;
            if (pendingCount >= 5) {
                return res.status(429).json({
                    success: false,
                    message: 'Bạn đã tạo quá nhiều đơn hàng chưa thanh toán. Vui lòng hoàn tất chuyển khoản đơn hàng trước đó hoặc chờ 10 phút.'
                });
            }
        }

        const { planCode, paymentMethod } = req.body;
        if (!planCode) {
            return res.status(400).json({ success: false, message: 'Vui lòng chọn gói cước VIP.' });
        }

        const cleanCode = String(planCode).trim().toLowerCase();
        const planResult = await pool.query(
            'SELECT * FROM vip_plans WHERE code = $1 AND is_active = TRUE',
            [cleanCode]
        );

        if (planResult.rows.length === 0) {
            return res.status(404).json({ success: false, message: 'Gói cước không tồn tại hoặc đã tạm dừng.' });
        }

        const plan = planResult.rows[0];
        const randomSuffix = crypto.randomBytes(3).toString('hex').toUpperCase();
        const orderCode = `CV${Date.now().toString().slice(-4)}${randomSuffix}`;
        const bank = getBankConfig();
        const transferContent = orderCode;
        const qrCodeUrl = `https://img.vietqr.io/image/${encodeURIComponent(bank.bankId)}-${encodeURIComponent(bank.bankAccount)}-compact2.png?amount=${plan.price}&addInfo=${encodeURIComponent(transferContent)}&accountName=${encodeURIComponent(bank.bankAccountName)}`;
        const expiresAt = new Date(Date.now() + 15 * 60 * 1000);

        const method = paymentMethod === 'momo' || paymentMethod === 'vnpay' ? paymentMethod : 'vietqr';

        await pool.query(`
            INSERT INTO orders (
                order_code, user_id, plan_code, plan_name, duration_days,
                amount, payment_method, status, transfer_content, qr_code_url, expires_at,
                ip_address, user_agent
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', $8, $9, $10, $11, $12)
        `, [
            orderCode, userId, plan.code, plan.name, plan.duration_days,
            plan.price, method, transferContent, qrCodeUrl, expiresAt,
            clientIp, userAgent
        ]);

        return res.status(201).json({
            success: true,
            order: {
                orderCode,
                planName: plan.name,
                durationDays: plan.duration_days,
                amount: plan.price,
                paymentMethod: method,
                transferContent,
                qrCodeUrl,
                expiresAt
            },
            bankInfo: bank
        });
    } catch (error) {
        console.error('[Payment Service] Lỗi createOrder:', error.message);
        return res.status(500).json({ success: false, message: 'Lỗi máy chủ khi tạo đơn hàng.' });
    }
};

/**
 * 3. Kiểm tra trạng thái đơn hàng
 * GET /check-status/:orderCode hoặc GET /api/payment/check-status/:orderCode
 */
exports.checkOrderStatus = async (req, res) => {
    try {
        const { orderCode } = req.params;
        const result = await pool.query(
            'SELECT order_code, status, plan_name, amount, paid_at FROM orders WHERE order_code = $1',
            [orderCode]
        );

        if (result.rows.length === 0) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy đơn hàng.' });
        }

        const order = result.rows[0];
        return res.json({
            success: true,
            status: order.status,
            isCompleted: order.status === 'completed',
            isExpired: order.status === 'expired',
            planName: order.plan_name,
            amount: order.amount,
            paidAt: order.paid_at
        });
    } catch (error) {
        return res.status(500).json({ success: false, message: error.message });
    }
};

/**
 * 4. Xử lý Webhook SePay (Bảo mật 4 lớp: Signature, Anti-Replay, Idempotency, Transactional Outbox)
 * POST /webhooks/sepay hoặc POST /api/payment/sepay-webhook
 */
exports.sepayWebhook = async (req, res) => {
    try {
        if (!SEPAY_WEBHOOK_SECRET) {
            return res.status(503).json({ success: false, message: 'Webhook SePay chưa được cấu hình.' });
        }

        const rawBody = req.rawBody;
        const signatureHeader = String(req.headers['x-sepay-signature'] || '').trim();
        const timestampHeader = String(req.headers['x-sepay-timestamp'] || '').trim();

        if (!rawBody || !signatureHeader || !timestampHeader) {
            return res.status(401).json({ success: false, message: 'Thiếu chữ ký hoặc timestamp xác thực Webhook SePay.' });
        }

        // SEC-04: Anti-Replay, timestamp bắt buộc và không lệch quá 300 giây
        if (!/^\d{1,12}$/.test(timestampHeader)
            || Math.abs(Math.floor(Date.now() / 1000) - Number(timestampHeader)) > WEBHOOK_TOLERANCE_SECONDS) {
            return res.status(400).json({
                success: false,
                message: 'Yêu cầu Webhook đã hết hạn (Timestamp Anti-Replay violation).'
            });
        }

        // SEC-03: Chỉ chấp nhận chữ ký HMAC-SHA256 trên timestamp + raw body
        if (!verifySepaySignature(signatureHeader, timestampHeader, rawBody)) {
            return res.status(401).json({ success: false, message: 'Chữ ký Webhook SePay không hợp lệ.' });
        }

        const { content, transferAmount, id, referenceCode } = req.body;
        if (!content || !transferAmount) {
            return res.status(400).json({ success: false, message: 'Dữ liệu giao dịch không đầy đủ.' });
        }

        const transactionId = String(id || referenceCode || `SEPAY_${Date.now()}`);

        // SEC-05: Kiểm tra tính đơn nhất (Idempotency)
        const dupCheck = await pool.query(
            'SELECT id FROM webhook_logs WHERE transaction_id = $1',
            [transactionId]
        );
        if (dupCheck.rows.length > 0) {
            console.log(`[Payment Service] Bỏ qua giao dịch trùng lặp: ${transactionId} (Idempotent OK)`);
            return res.status(200).json({
                success: true,
                message: 'Giao dịch đã được ghi nhận trước đó (Idempotent Success).'
            });
        }

        // Bóc tách mã đơn hàng dạng CV... trong nội dung chuyển khoản
        const contentStr = String(content).toUpperCase();
        const codeMatch = contentStr.match(/CV[A-Z0-9]{6,14}/);
        if (!codeMatch) {
            return res.json({ success: true, message: 'Nội dung chuyển khoản không chứa mã đơn hàng CineVerse.' });
        }

        const orderCode = codeMatch[0];
        const orderResult = await pool.query(
            'SELECT * FROM orders WHERE order_code = $1 AND status = $2',
            [orderCode, 'pending']
        );

        if (orderResult.rows.length === 0) {
            return res.json({ success: true, message: 'Không tìm thấy đơn hàng đang chờ tương ứng.' });
        }

        let order = orderResult.rows[0];

        // Kiểm tra số tiền chuyển
        if (Number(transferAmount) < order.amount) {
            return res.status(400).json({
                success: false,
                message: `Số tiền chuyển (${transferAmount}đ) không đủ so với giá gói (${order.amount}đ).`
            });
        }

        // Thực hiện Transactional Outbox trong cùng 1 Database Transaction
        const webhookIp = getClientIp(req);
        const client = await pool.connect();
        try {
            await client.query('BEGIN');

            // 1. Lưu log webhook đảm bảo Idempotency kèm IP
            await client.query(
                'INSERT INTO webhook_logs (transaction_id, payload, status, ip_address) VALUES ($1, $2, $3, $4)',
                [transactionId, JSON.stringify(req.body), 'processed', webhookIp]
            );

            // 2. Cập nhật đơn hàng thành completed (atomic: chỉ 1 webhook thắng)
            const now = new Date();
            const updateResult = await client.query(
                `UPDATE orders SET status = 'completed', paid_at = $1, transaction_id = $2
                 WHERE id = $3 AND status = 'pending'
                 RETURNING *`,
                [now, transactionId, order.id]
            );

            if (updateResult.rows.length === 0) {
                await client.query('ROLLBACK');
                return res.json({ success: true, message: 'Đơn hàng đã được xử lý trước đó.' });
            }
            order = updateResult.rows[0];

            // 3. Tính toán thời gian hết hạn VIP
            const expiresAt = new Date(now.getTime() + order.duration_days * 24 * 60 * 60 * 1000);

            // 4. Lưu event vào bảng outbox_events
            const eventId = `evt_${crypto.randomUUID()}`;
            const eventPayload = {
                userId: order.user_id,
                orderCode: order.order_code,
                planCode: order.plan_code,
                planName: order.plan_name,
                amount: order.amount,
                durationDays: order.duration_days,
                transactionId,
                activatedAt: now.toISOString(),
                expiresAt: expiresAt.toISOString()
            };

            await client.query(`
                INSERT INTO outbox_events (event_id, event_type, aggregate_id, payload, status)
                VALUES ($1, $2, $3, $4, 'pending')
            `, [eventId, 'payment.subscription.activated', order.order_code, JSON.stringify(eventPayload)]);

            await client.query('COMMIT');

            console.log(`[Payment Service] Đơn hàng ${order.order_code} đã thanh toán thành công. Outbox event đã ghi.`);

            // Kích hoạt worker đẩy ngay lập tức ra RabbitMQ
            setImmediate(triggerOutboxFlush);

            return res.json({
                success: true,
                message: 'Xác thực thanh toán thành công và đã phát hành sự kiện kích hoạt VIP.'
            });
        } catch (trxErr) {
            await client.query('ROLLBACK');
            if (trxErr.code === '23505') {
                return res.status(200).json({
                    success: true,
                    message: 'Giao dịch đã được ghi nhận trước đó (Idempotent Success).'
                });
            }
            throw trxErr;
        } finally {
            client.release();
        }
    } catch (error) {
        console.error('[Payment Service] Lỗi xử lý SePay Webhook:', error.message);
        return res.status(500).json({ success: false, message: error.message });
    }
};

/**
 * SEC-01: Chặn hoàn toàn bypass simulate-success
 */
exports.simulateSuccessBanned = (_req, res) => {
    return res.status(404).json({
        success: false,
        message: 'Endpoint giả lập thanh toán đã bị gỡ bỏ theo chính sách bảo mật v2.'
    });
};
