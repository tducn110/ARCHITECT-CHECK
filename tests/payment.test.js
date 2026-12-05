const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { startAppWithFakeGateway } = require('./helpers/fakeGateway');

// Web chỉ hiển thị và chuyển tiếp: giá, đơn, webhook (khóa/HMAC, số tiền, chống lặp) và cấp VIP thuộc payment-service
// và được test trong backend/services/payment-service/tests.
let ctx;
let cookie;
let createdOrderCode;

before(async () => {
    ctx = await startAppWithFakeGateway();
    const g = ctx.gateway;
    g.addPlan({ code: 'vip_1m', name: 'VIP 1 Tháng', durationDays: 30, price: 49000, badge: 'Gói Trải Nghiệm', order: 1 });
    g.addPlan({ code: 'vip_3m', name: 'VIP 3 Tháng', durationDays: 90, price: 129000, order: 2 });
    g.addPlan({ code: 'vip_old', name: 'Gói đã tắt', durationDays: 7, price: 1000, isActive: false });
    cookie = g.cookie(g.addUser({ username: 'paymenttester', email: 'payment@cineverse.test' }));
});
after(() => ctx.close());

const post = (path, body, auth = cookie, headers = {}) => fetch(ctx.base + path, {
    method: 'POST', headers: { 'Content-Type': 'application/json', Cookie: auth, ...headers }, body: JSON.stringify(body)
});

test('1. GET /pricing renders active plans with presentation fields from payment-service', async () => {
    const res = await fetch(`${ctx.base}/pricing`);
    assert.strictEqual(res.status, 200);
    const html = await res.text();
    assert.ok(html.includes('VIP 1 Tháng'));
    assert.ok(html.includes('49.000'));
    assert.ok(html.includes('Gói Trải Nghiệm'));
    assert.ok(!html.includes('Gói đã tắt'));
});

test('2. GET /api/payment/plans returns active plans in JSON', async () => {
    const data = await (await fetch(`${ctx.base}/api/payment/plans`)).json();
    assert.strictEqual(data.success, true);
    assert.deepEqual(data.plans.map(p => p.code), ['vip_1m', 'vip_3m']);
});

test('3.1 POST /api/payment/create-order rejects unauthenticated user with 401', async () => {
    const res = await post('/api/payment/create-order', { planCode: 'vip_1m' }, '');
    assert.strictEqual(res.status, 401);
});

test('3.2 POST /api/payment/create-order passes through unknown/inactive plan as 404', async () => {
    for (const planCode of ['khong_ton_tai', 'vip_old']) {
        assert.strictEqual((await post('/api/payment/create-order', { planCode })).status, 404);
    }
});

test('3.3 POST /api/payment/create-order creates order with price from payment-service (client price ignored)', async () => {
    const res = await post('/api/payment/create-order', { planCode: 'vip_1m', price: 1 });
    assert.strictEqual(res.status, 201);
    const data = await res.json();
    assert.ok(data.order.orderCode.startsWith('CV'));
    assert.strictEqual(data.order.amount, 49000);
    assert.ok(data.order.qrCodeUrl.includes('vietqr.io'));
    createdOrderCode = data.order.orderCode;
});

test('4. GET /api/payment/check-status/:orderCode returns status; rejects malformed codes', async () => {
    const data = await (await fetch(`${ctx.base}/api/payment/check-status/${createdOrderCode}`)).json();
    assert.strictEqual(data.status, 'pending');
    assert.strictEqual(data.isCompleted, false);
    assert.strictEqual((await fetch(`${ctx.base}/api/payment/check-status/CVNOTFOUND1`)).status, 404);
    assert.strictEqual((await fetch(`${ctx.base}/api/payment/check-status/${encodeURIComponent('a b')}`)).status, 400);
});

test('5. POST /api/payment/simulate-success is rejected (404) per SEC-01', async () => {
    const res = await post('/api/payment/simulate-success', { orderCode: createdOrderCode });
    assert.strictEqual(res.status, 404);
    assert.strictEqual(ctx.gateway.state.orders[0].status, 'pending');
});

test('6. POST /api/payment/sepay-webhook forwards body and auth header to payment-service and returns its verdict', async () => {
    const payload = { id: 1, content: `Thanh toan ${createdOrderCode}`, transferAmount: 49000, transferType: 'in' };
    let res = await post('/api/payment/sepay-webhook', payload, '', { Authorization: 'Apikey test-sepay-key' });
    assert.strictEqual(res.status, 200);
    const forwarded = ctx.gateway.state.webhooks.at(-1);
    assert.deepEqual(forwarded.body, payload);
    assert.strictEqual(forwarded.headers.authorization, 'Apikey test-sepay-key');
    res = await post('/api/payment/sepay-webhook', payload, '', { Authorization: 'Apikey wrong' });
    assert.strictEqual(res.status, 401);
    res = await post('/api/payment/sepay-webhook', payload, '');
    assert.strictEqual(res.status, 401);
});
