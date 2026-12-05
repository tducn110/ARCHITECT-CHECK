const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs/promises');
const path = require('node:path');
const { startAppWithFakeGateway } = require('./helpers/fakeGateway');

let ctx;
let g;
let admin;
let member;
let adminCookie;
let memberCookie;
let movie;
const uploaded = [];

// CSRF admin: HMAC gắn với phiên hiện tại (middlewares/adminMiddleware.js)
function csrf(user) {
    return crypto.createHmac('sha256', process.env.JWT_SECRET).update(`admin:${user.id}:${user.activeSessionId}`).digest('hex');
}
function get(url, auth = adminCookie) {
    return fetch(ctx.base + url, { headers: { Cookie: auth }, redirect: 'manual' });
}
function post(url, body, auth = adminCookie) {
    return fetch(ctx.base + url, { method: 'POST', headers: { Cookie: auth }, body: new URLSearchParams(body), redirect: 'manual' });
}
const input = () => ({ title: 'Phim kiểm thử <script>alert(1)</script>', slug: 'phim-kiem-thu', type: 'single', status: 'completed', isVip: 'false', isPublished: 'false', year: '2026',
    'episodes[0][server]': 'Test Server', 'episodes[0][type]': 'iframe', 'episodes[0][name]': 'Full', 'episodes[0][slug]': 'full',
    'episodes[0][embed]': 'https://example.com/private-test-player', 'episodes[0][hls]': '', _csrf: csrf(admin) });

before(async () => {
    ctx = await startAppWithFakeGateway();
    g = ctx.gateway;
    admin = g.addUser({ username: 'testadmin', email: 'admin@example.test', password: 'Admin-test-2026!', role: 'admin', session: 'admin-test-session' });
    member = g.addUser({ username: 'testmember', email: 'member@example.test', password: 'Member-test-2026!', session: 'member-test-session' });
    adminCookie = g.cookie(admin);
    memberCookie = g.cookie(member);
});
after(async () => {
    for (const file of uploaded) await fs.unlink(file).catch(() => {});
    await ctx.close();
});

test('all admin pages and writes reject guests and ordinary members', async () => {
    for (const endpoint of ['/admin', '/admin/users', '/admin/movies', '/admin/movies/new', '/admin/logs', '/admin/unknown']) {
        assert.equal((await get(endpoint, '')).status, 302);
        assert.equal((await get(endpoint, memberCookie)).status, 403);
    }
    for (const endpoint of ['/admin/movies', `/admin/users/${member.id}`, '/admin/upload', '/admin/logout']) {
        assert.equal((await post(endpoint, {}, memberCookie)).status, 403);
        assert.equal((await post(endpoint, {}, '')).status, 302);
    }
    assert.equal(g.state.logs.length, 0);
});

test('admin pages render service data with no cached/private auth fields', async () => {
    for (const endpoint of ['/admin', '/admin/users', '/admin/movies', '/admin/movies/new', '/admin/logs', '/admin/plans', '/admin/orders']) {
        const response = await get(endpoint);
        const html = await response.text();
        assert.equal(response.status, 200, `${endpoint}: ${html.slice(0, 300)}`);
        assert.equal(response.headers.get('cache-control'), 'no-store');
        assert.doesNotMatch(html, /admin-test-session|member-test-session|Member-test-2026/);
    }
    assert.equal((await get('/admin/users?page=0')).status, 400);
    assert.equal((await get('/admin/movies?state=bogus')).status, 400);
});

test('mutations require a valid session-bound CSRF token', async () => {
    assert.equal((await post('/admin/movies', {})).status, 403);
    assert.equal((await post('/admin/movies', { ...input(), _csrf: csrf(member) })).status, 403);
    assert.equal(g.state.movies.size, 0);
});

test('create movie preserves episodes, escapes titles, validates fields and retains failed input', async () => {
    let response = await post('/admin/movies', input());
    assert.equal(response.status, 302, await response.text());
    movie = [...g.state.movies.values()].find(m => m.slug === 'phim-kiem-thu');
    assert.equal(movie.danh_sach_server[0].server_data[0].link_embed, 'https://example.com/private-test-player');
    assert.equal((await get('/library/phim-kiem-thu', '')).status, 404);
    const html = await (await get('/admin/movies')).text();
    assert.match(html, /&lt;script&gt;/);
    assert.doesNotMatch(html, /<script>alert/);
    response = await post('/admin/movies', { ...input(), slug: 'invalid-new', year: '1000' });
    assert.equal(response.status, 400);
    const failed = await response.text();
    assert.match(failed, /Test Server/);
    assert.match(failed, /private-test-player/);
    response = await post('/admin/movies', input());
    assert.equal(response.status, 400);
    assert.match(await response.text(), /Slug này đã tồn tại/);
    assert.equal((await post('/admin/movies', { ...input(), slug: 'bad-url', poster_url: 'javascript:alert(1)' })).status, 400);
});

test('publish and hide affect public detail; stale revisions cannot overwrite', async () => {
    const stale = movie.revision;
    assert.equal((await post(`/admin/movies/${movie.id}`, { ...input(), revision: stale, isPublished: 'true' })).status, 302);
    assert.equal((await get('/library/phim-kiem-thu', '')).status, 200);
    assert.equal((await post(`/admin/movies/${movie.id}`, { ...input(), revision: stale, isPublished: 'true' })).status, 409);
    assert.equal((await post(`/admin/movies/${movie.id}`, { ...input(), revision: movie.revision, isPublished: 'false' })).status, 302);
    assert.equal((await get('/library/phim-kiem-thu', '')).status, 404);
});

test('VIP sources never appear in HTML for guests or non-VIP users', async () => {
    assert.equal((await post(`/admin/movies/${movie.id}`, { ...input(), revision: movie.revision, isPublished: 'true', isVip: 'true' })).status, 302);
    assert.doesNotMatch(await (await get('/library/phim-kiem-thu', '')).text(), /private-test-player/);
    assert.doesNotMatch(await (await get('/library/phim-kiem-thu', memberCookie)).text(), /private-test-player/);
    assert.match(await (await get('/library/phim-kiem-thu')).text(), /private-test-player/);
});

test('user update is allowlisted, revokes sessions, and protects every admin account', async () => {
    const body = { _csrf: csrf(admin), revision: member.updatedAt, role: 'user', isVip: 'true', isBlocked: 'true', username: 'hacked' };
    assert.equal((await post(`/admin/users/${member.id}`, body)).status, 302);
    assert.equal(member.username, 'testmember');
    assert.equal(member.isBlocked, true);
    assert.equal(member.activeSessionId, null);
    assert.equal((await get('/admin', memberCookie)).status, 302);
    assert.equal((await post(`/admin/users/${admin.id}`, { ...body, revision: admin.updatedAt })).status, 409);
    assert.equal(admin.role, 'admin');
});

test('blocked accounts cannot login; login rotates the session', async () => {
    let response = await post('/login', { usernameOrEmail: 'testmember', password: 'Member-test-2026!' }, '');
    assert.equal(response.status, 401);
    response = await post('/login', { usernameOrEmail: 'testadmin', password: 'Admin-test-2026!', redirect: '/admin' }, '');
    assert.equal(response.status, 302);
    const freshCookie = response.headers.get('set-cookie').split(';')[0];
    assert.equal((await get('/admin', adminCookie)).status, 302);
    assert.equal((await get('/admin', freshCookie)).status, 200);
    adminCookie = freshCookie;
});

test('upload enforces CSRF, file size and file signatures and audits writes', async () => {
    const headers = () => ({ Cookie: adminCookie, 'Content-Type': 'image/png', 'X-CSRF-Token': csrf(admin) });
    let response = await fetch(ctx.base + '/admin/upload', { method: 'POST', headers: headers(), body: Buffer.from('<script>alert(1)</script>') });
    assert.equal(response.status, 400);
    response = await fetch(ctx.base + '/admin/upload', { method: 'POST', headers: headers(), body: Buffer.alloc(5 * 1024 * 1024 + 1) });
    assert.equal(response.status, 413);
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=', 'base64');
    response = await fetch(ctx.base + '/admin/upload', { method: 'POST', headers: headers(), body: png });
    assert.equal(response.status, 200, await response.clone().text());
    const result = await response.json();
    assert.match(result.url, /^\/uploads\/admin\/[a-f0-9-]+\.png$/);
    uploaded.push(path.join(__dirname, '../public', result.url));
    const uploadedImage = await get(result.url);
    assert.equal(uploadedImage.status, 200);
    assert.equal(uploadedImage.headers.get('x-content-type-options'), 'nosniff');
    assert.ok(g.state.logs.filter(l => l.status === 'success').length >= 4);
    assert.ok(g.state.logs.some(l => l.status === 'failed'));
    assert.ok(g.state.logs.every(l => l.actorName === 'testadmin'));
});

test('role is rechecked on every request (from identity), logout invalidates session', async () => {
    const other = g.addUser({ username: 'otheradmin', email: 'other@example.test', role: 'admin' });
    const auth = g.cookie(other);
    assert.equal((await get('/admin', auth)).status, 200);
    other.role = 'user';
    assert.equal((await get('/admin', auth)).status, 403);
    assert.equal((await post('/admin/logout', { _csrf: csrf(admin) })).status, 302);
    assert.equal((await get('/admin', adminCookie)).status, 302);
});

test('admin grants and removes VIP through payment-service according to the managed plan', async () => {
    const login = await post('/login', { usernameOrEmail: 'testadmin', password: 'Admin-test-2026!', redirect: '/admin' }, '');
    adminCookie = login.headers.get('set-cookie').split(';')[0];
    g.addPlan({ code: 'test_plan_admin_60d', name: 'Gói Thử Nghiệm 60 Ngày', durationDays: 60, price: 99000 });
    const body = () => ({ _csrf: csrf(admin), revision: member.updatedAt, role: 'user', isBlocked: 'false' });

    assert.equal((await post(`/admin/users/${member.id}`, { ...body(), vipPlanAction: 'test_plan_admin_60d' })).status, 302);
    let entitlement = g.state.entitlements.get(member.id);
    assert.equal(entitlement.vipPlan, 'Gói Thử Nghiệm 60 Ngày');
    const days = Math.round((new Date(entitlement.vipExpiresAt).getTime() - Date.now()) / 86400000);
    assert.ok(days >= 59 && days <= 61);
    assert.match(await (await get('/admin/users')).text(), /Gói Thử Nghiệm 60 Ngày/);

    assert.equal((await post(`/admin/users/${member.id}`, { ...body(), vipPlanAction: 'remove' })).status, 302);
    entitlement = g.state.entitlements.get(member.id);
    assert.equal(entitlement.isVip, false);
    assert.equal(entitlement.vipExpiresAt, null);
});
