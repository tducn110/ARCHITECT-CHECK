const test = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const jwt = require('jsonwebtoken');

const GATEWAY_BASE = 'http://127.0.0.1:8090';
const JWT_SECRET = process.env.JWT_SECRET;
if (!JWT_SECRET) {
    throw new Error('Đặt JWT_SECRET giống giá trị trong deploy/.env trước khi chạy test microservices.');
}
const SEPAY_WEBHOOK_SECRET = process.env.SEPAY_WEBHOOK_SECRET;
if (!SEPAY_WEBHOOK_SECRET) {
    throw new Error('Set SEPAY_WEBHOOK_SECRET to the same value as the payment-service before running this suite.');
}

function signSepay(timestamp, body) {
    return crypto.createHmac('sha256', SEPAY_WEBHOOK_SECRET).update(`${timestamp}.${body}`).digest('hex');
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function createAuthCookie(payload) {
    const token = jwt.sign(payload, JWT_SECRET, { expiresIn: '1h' });
    return `cineverse_token=${token}`;
}

test('▶ Gate G4 & Gate G5 Acceptance Test Suite (Playback, Payment & Security Gates)', async (t) => {
    const adminUser = {
        id: '6724a1b2c3d4e5f678909999',
        username: 'superadmin',
        role: 'admin',
        sessionId: 'sess_admin_test_123'
    };

    const regularUser = {
        id: '6724a1b2c3d4e5f678901111',
        username: 'testmember',
        role: 'user',
        sessionId: 'sess_member_test_456'
    };

    const adminCookie = createAuthCookie(adminUser);
    const regularCookie = createAuthCookie(regularUser);

    let testVipMovieId = null;
    let testHiddenMovieId = null;

    // Chuẩn bị 2 bộ phim trong Catalog: 1 phim VIP published, 1 phim unpublished
    await t.test('SETUP: Tạo dữ liệu phim kiểm thử trong Catalog Service', async () => {
        const uniqueSuffix = Date.now();

        // 1. Phim VIP đã xuất bản
        const createVipRes = await fetch(`${GATEWAY_BASE}/api/admin/movies`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Cookie': adminCookie
            },
            body: JSON.stringify({
                title: `Phim Điện Ảnh VIP ${uniqueSuffix}`,
                slug: `phim-vip-${uniqueSuffix}`,
                year: 2026,
                isVip: true,
                isPublished: true,
                danh_sach_server: [
                    {
                        server_name: 'Server VIP Stream',
                        server_type: 'm3u8',
                        server_data: [
                            {
                                name: 'Tập 1',
                                slug: 'tap-1',
                                link_m3u8: 'https://cdn.example.com/stream-vip.m3u8'
                            }
                        ]
                    }
                ]
            })
        });
        const vipData = await createVipRes.json();
        assert.equal(createVipRes.status, 201);
        testVipMovieId = vipData.movie._id || vipData.movie.id;

        // 2. Phim chưa xuất bản (isPublished: false)
        const createHiddenRes = await fetch(`${GATEWAY_BASE}/api/admin/movies`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Cookie': adminCookie
            },
            body: JSON.stringify({
                title: `Phim Bí Mật ${uniqueSuffix}`,
                slug: `phim-an-${uniqueSuffix}`,
                year: 2026,
                isPublished: false,
                danh_sach_server: [
                    {
                        server_name: 'Server Internal',
                        server_type: 'm3u8',
                        server_data: [{ name: 'Full', slug: 'full', link_m3u8: 'https://cdn.example.com/hidden.m3u8' }]
                    }
                ]
            })
        });
        const hiddenData = await createHiddenRes.json();
        assert.equal(createHiddenRes.status, 201);
        testHiddenMovieId = hiddenData.movie._id || hiddenData.movie.id;
    });

    // 1. Kiểm tra liveness
    await t.test('API-02: Gateway Route Availability cho Playback & Payment', async () => {
        const gwHealth = await fetch(`${GATEWAY_BASE}/health`);
        assert.equal(gwHealth.status, 200);

        const plansRes = await fetch(`${GATEWAY_BASE}/api/payment/plans`);
        assert.equal(plansRes.status, 200);
        const plansData = await plansRes.json();
        assert.equal(plansData.success, true);
        assert.ok(plansData.plans.length >= 3, 'Phải có ít nhất 3 gói VIP mặc định từ PostgreSQL');
    });

    // 2. Gate G4: Playback Media Authorization & Entitlement
    await t.test('PLAY-01: Khách vãng lai xem phim VIP -> Freemium 5 phút preview (300s)', async () => {
        const res = await fetch(`${GATEWAY_BASE}/api/playback/authorize`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ movieId: testVipMovieId, episodeSlug: 'tap-1' })
        });

        assert.equal(res.status, 200);
        const data = await res.json();
        assert.equal(data.success, true);
        assert.equal(data.isVipRequired, true);
        assert.equal(data.canWatchFull, false);
        assert.equal(data.previewLimitSeconds, 300, 'Khách vãng lai bị giới hạn tối đa 300 giây (5 phút)');
        assert.ok(data.playbackToken, 'Phải cấp playbackToken có chữ ký');
        const ep = data.servers[0].server_data[0];
        assert.equal(ep.slug, 'tap-1');
        assert.equal(ep.link_m3u8, undefined, 'Khách không có quyền xem full không được nhận link_m3u8');
        assert.equal(ep.link_embed, undefined, 'Khách không có quyền xem full không được nhận link_embed');

        // Giải mã token kiểm tra payload
        const decoded = jwt.verify(data.playbackToken, JWT_SECRET);
        assert.equal(decoded.canWatchFull, false);
        assert.equal(decoded.previewLimitSeconds, 300);
    });

    await t.test('PLAY-02: Admin xem phim VIP -> Toàn quyền không bị giới hạn preview', async () => {
        const res = await fetch(`${GATEWAY_BASE}/api/playback/authorize`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Cookie': adminCookie
            },
            body: JSON.stringify({ movieId: testVipMovieId, episodeSlug: 'tap-1' })
        });

        assert.equal(res.status, 200);
        const data = await res.json();
        assert.equal(data.success, true);
        assert.equal(data.canWatchFull, true);
        assert.equal(data.previewLimitSeconds, null, 'Admin không bị giới hạn thời gian preview');
        assert.equal(data.servers[0].server_data[0].link_m3u8, 'https://cdn.example.com/stream-vip.m3u8');
    });

    await t.test('SEC-TC-07: Phim chưa xuất bản -> Playback Service từ chối cấp token cho người dùng thường', async () => {
        const res = await fetch(`${GATEWAY_BASE}/api/playback/authorize`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Cookie': regularCookie
            },
            body: JSON.stringify({ movieId: testHiddenMovieId, episodeSlug: 'full' })
        });

        assert.equal(res.status, 404, 'Người dùng thường xem phim ẩn phải nhận 404 Not Found');
    });

    await t.test('PLAY-03: Xác thực Playback Token hợp lệ và từ chối token giả mạo', async () => {
        const validToken = jwt.sign({ userId: 'u1', movieId: 'm1', canWatchFull: true }, JWT_SECRET, { expiresIn: '1h' });
        const verifyRes = await fetch(`${GATEWAY_BASE}/api/playback/token/verify/${validToken}`);
        assert.equal(verifyRes.status, 200);
        const verifyData = await verifyRes.json();
        assert.equal(verifyData.valid, true);

        const fakeToken = jwt.sign({ userId: 'attacker' }, 'wrong-secret-key');
        const fakeRes = await fetch(`${GATEWAY_BASE}/api/playback/token/verify/${fakeToken}`);
        assert.equal(fakeRes.status, 401, 'Token giả mạo phải nhận 401 Unauthorized');
    });

    // 3. Gate G5: Payment Service, VietQR & Security Gates
    let createdOrderCode = null;

    await t.test('PAY-01: Tạo đơn hàng thanh toán VietQR yêu cầu xác thực người dùng', async () => {
        // Unauthenticated request
        const unauthRes = await fetch(`${GATEWAY_BASE}/api/payment/create-order`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ planCode: 'vip_1month' })
        });
        assert.equal(unauthRes.status, 401);

        // Authenticated request
        const authRes = await fetch(`${GATEWAY_BASE}/api/payment/create-order`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Cookie': regularCookie
            },
            body: JSON.stringify({ planCode: 'vip_1month' })
        });

        assert.equal(authRes.status, 201);
        const orderData = await authRes.json();
        assert.equal(orderData.success, true);
        assert.ok(orderData.order.orderCode.startsWith('CV'), 'Mã đơn hàng phải có tiền tố CV');
        assert.equal(orderData.order.amount, 49000);
        assert.ok(orderData.order.qrCodeUrl.includes('img.vietqr.io'));
        createdOrderCode = orderData.order.orderCode;
    });

    await t.test('SEC-TC-01 & SEC-TC-02: Bypass endpoints cũ bị chặn hoàn toàn ở Gateway', async () => {
        const bypassAuth = await fetch(`${GATEWAY_BASE}/api/auth/upgrade-vip`, {
            method: 'POST',
            headers: { 'Cookie': regularCookie }
        });
        assert.equal(bypassAuth.status, 404, 'Endpoint /api/auth/upgrade-vip phải bị cấm 404');

        const bypassPayment = await fetch(`${GATEWAY_BASE}/api/payment/simulate-success`, {
            method: 'POST',
            headers: { 'Cookie': regularCookie }
        });
        assert.equal(bypassPayment.status, 404, 'Endpoint /api/payment/simulate-success phải bị cấm 404');
    });

    await t.test('SEC-TC-03: Webhook SePay thiếu hoặc sai chữ ký HMAC-SHA256 -> 401 Unauthorized', async () => {
        const payload = JSON.stringify({
            id: 10001,
            content: `Chuyen khoan ${createdOrderCode}`,
            transferAmount: 49000
        });

        const noSigRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: payload
        });
        assert.equal(noSigRes.status, 401, 'Thiếu chữ ký phải bị từ chối 401');

        const wrongSigRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': 'invalid_hmac_signature',
                'X-SePay-Timestamp': Math.floor(Date.now() / 1000).toString()
            },
            body: payload
        });
        assert.equal(wrongSigRes.status, 401, 'Sai chữ ký phải bị từ chối 401');

        const nowTs = Math.floor(Date.now() / 1000).toString();
        const staticKeyRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': SEPAY_WEBHOOK_SECRET,
                'Authorization': `Apikey ${SEPAY_WEBHOOK_SECRET}`,
                'X-SePay-Timestamp': nowTs
            },
            body: payload
        });
        assert.equal(staticKeyRes.status, 401, 'Secret tĩnh không được chấp nhận làm chữ ký');

        const noTimestampRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': crypto.createHmac('sha256', SEPAY_WEBHOOK_SECRET).update(payload).digest('hex')
            },
            body: payload
        });
        assert.equal(noTimestampRes.status, 401, 'Thiếu timestamp phải bị từ chối 401');

        const bodyOnlySigRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': crypto.createHmac('sha256', SEPAY_WEBHOOK_SECRET).update(payload).digest('hex'),
                'X-SePay-Timestamp': nowTs
            },
            body: payload
        });
        assert.equal(bodyOnlySigRes.status, 401, 'Chữ ký phải bao gồm timestamp');
    });

    await t.test('SEC-TC-04: Webhook SePay vi phạm Anti-Replay (quá 300 giây) -> 400 Bad Request', async () => {
        const staleTimestamp = Math.floor(Date.now() / 1000) - 400; // 400 giây trước
        const payload = JSON.stringify({
            id: 10002,
            content: `Chuyen khoan ${createdOrderCode}`,
            transferAmount: 49000
        });

        const sig = signSepay(staleTimestamp, payload);

        const replayRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': sig,
                'X-SePay-Timestamp': staleTimestamp.toString()
            },
            body: payload
        });
        assert.equal(replayRes.status, 400, 'Timestamp quá hạn phải bị từ chối 400 Anti-Replay');
    });

    await t.test('SEC-TC-05 & EVT-01: Webhook hợp lệ, Idempotency và Event Streaming qua RabbitMQ', async () => {
        const currentTimestamp = Math.floor(Date.now() / 1000).toString();
        const trxId = `TRX_TEST_${Date.now()}`;
        const webhookPayload = JSON.stringify({
            id: trxId,
            content: `THANH TOAN DON HANG ${createdOrderCode}`,
            transferAmount: 49000
        });

        const validSignature = signSepay(currentTimestamp, webhookPayload);

        // LẦN 1: Webhook gửi thành công
        const firstWebhookRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': validSignature,
                'X-SePay-Timestamp': currentTimestamp
            },
            body: webhookPayload
        });

        assert.equal(firstWebhookRes.status, 200);
        const webhookData = await firstWebhookRes.json();
        assert.equal(webhookData.success, true);

        // Kiểm tra đơn hàng đã đổi trạng thái thành completed
        const orderStatusRes = await fetch(`${GATEWAY_BASE}/api/payment/check-status/${createdOrderCode}`);
        const statusData = await orderStatusRes.json();
        assert.equal(statusData.status, 'completed');
        assert.equal(statusData.isCompleted, true);

        // LẦN 2 (SEC-05 Idempotency): Gửi lại cùng transactionId
        const secondWebhookRes = await fetch(`${GATEWAY_BASE}/webhooks/sepay`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'X-SePay-Signature': validSignature,
                'X-SePay-Timestamp': currentTimestamp
            },
            body: webhookPayload
        });
        assert.equal(secondWebhookRes.status, 200, 'Giao dịch lặp lại phải phản hồi 200 OK ngay');
        const secondData = await secondWebhookRes.json();
        assert.ok(secondData.message.includes('Idempotent'));

        // Chờ 3 giây để Outbox Worker đẩy event lên RabbitMQ và Playback Service consume
        console.log('   ⏳ Chờ 3 giây cho RabbitMQ Event Outbox & Consumer...');
        await sleep(3000);

        // Kiểm tra Playback Service đã nhận event và cấp quyền VIP cho regularUser
        const entRes = await fetch(`${GATEWAY_BASE}/api/playback/entitlement`, {
            headers: { 'Cookie': regularCookie }
        });
        const entData = await entRes.json();
        assert.equal(entData.isVip, true, 'User phải được nâng cấp VIP sau khi Payment Service phát hành event!');

        // Kiểm tra Playback Authorize cho regularUser: bây giờ xem phim VIP với canWatchFull = true!
        const postPayAuthRes = await fetch(`${GATEWAY_BASE}/api/playback/authorize`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Cookie': regularCookie
            },
            body: JSON.stringify({ movieId: testVipMovieId, episodeSlug: 'tap-1' })
        });
        const postPayData = await postPayAuthRes.json();
        assert.equal(postPayData.canWatchFull, true, 'Hội viên đã nâng cấp VIP phải được xem full phim VIP');
        assert.equal(postPayData.previewLimitSeconds, null);
    });

    await t.test('SEC-TC-06: Catalog Service bị Docker Network cô lập hoàn toàn khỏi Payment PostgreSQL', async () => {
        const { execSync } = require('child_process');
        try {
            // Thử kết nối từ bên trong cineverse-catalog-service tới payment-postgres
            execSync('docker exec cineverse-catalog-service nc -z -w 2 payment-postgres 5432 2>&1');
            assert.fail('Catalog service không được phép kết nối tới Payment database');
        } catch (err) {
            assert.ok(
                err.message.includes('bad address') || err.message.includes('timed out') || err.message.includes('Command failed'),
                'Kết nối bị từ chối thành công bởi Docker Network isolation'
            );
        }
    });
});
