const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { startAppWithFakeGateway } = require('./helpers/fakeGateway');

let ctx;
let user;
let cookie;

before(async () => {
    ctx = await startAppWithFakeGateway();
    user = ctx.gateway.addUser({ username: 'onboarding_tester', email: 'onboarding@cineverse.test' });
    cookie = ctx.gateway.cookie(user);
});
after(() => ctx.close());

const post = (path, body, { json = true, auth = cookie } = {}) => fetch(ctx.base + path, {
    method: 'POST',
    headers: json
        ? { Cookie: auth, Accept: 'application/json', 'Content-Type': 'application/json' }
        : { Cookie: auth, 'Content-Type': 'application/x-www-form-urlencoded' },
    body: json ? JSON.stringify(body) : body.toString(),
    redirect: 'manual'
});

test('1. Unauthenticated request to /onboarding redirects to login page', async () => {
    const response = await fetch(`${ctx.base}/onboarding`, { redirect: 'manual' });
    assert.strictEqual(response.status, 302);
    const location = response.headers.get('location');
    assert.ok(location.includes('/login') && location.includes('onboarding'));
});

test('2. Authenticated user successfully accesses /onboarding view', async () => {
    const response = await fetch(`${ctx.base}/onboarding`, { headers: { Cookie: cookie } });
    assert.strictEqual(response.status, 200);
    const html = await response.text();
    for (const text of ['Khảo Sát Sở Thích', 'Hành động', 'Tình cảm', 'Hoạt hình', 'Bắt đầu khám phá']) {
        assert.ok(html.includes(text), `Trang phải có "${text}"`);
    }
});

test('3.1 Registration (form) creates the account in identity, sets the cookie and redirects to /onboarding', async () => {
    const body = new URLSearchParams({ username: 'newregisteruser', email: 'newuser@cineverse.test', password: 'password123', confirmPassword: 'password123' });
    const response = await post('/register', body, { json: false, auth: '' });
    assert.strictEqual(response.status, 302);
    assert.strictEqual(response.headers.get('location'), '/onboarding');
    assert.match(response.headers.get('set-cookie'), /cineverse_token=.+HttpOnly/i);
    assert.ok([...ctx.gateway.state.users.values()].some(u => u.username === 'newregisteruser'));
});

test('3.2 Registration via API returns 201; duplicate username surfaces identity error', async () => {
    const body = { username: 'apiuser', email: 'apiuser@cineverse.test', password: 'password123', confirmPassword: 'password123' };
    let response = await post('/register', body, { auth: '' });
    assert.strictEqual(response.status, 201);
    assert.strictEqual((await response.json()).redirectTo, '/onboarding');
    response = await post('/register', body, { auth: '' });
    assert.strictEqual(response.status, 400);
    assert.match((await response.json()).message, /đã tồn tại/);
});

test('3.3 Registration validates input before calling identity', async () => {
    const calls = ctx.gateway.state.calls.length;
    const response = await post('/register', { username: 'ab', email: 'bad', password: '1', confirmPassword: '2' }, { auth: '' });
    assert.strictEqual(response.status, 400);
    assert.strictEqual(ctx.gateway.state.calls.slice(calls).filter(c => c.includes('register')).length, 0);
});

test('4.1 POST /onboarding rejects fewer than 3 or more than 5 genres', async () => {
    for (const preferences of [['Hành động', 'Hoạt hình'], ['Hành động', 'Tình cảm', 'Hoạt hình', 'Kinh dị', 'Hài hước', 'Viễn tưởng']]) {
        const response = await post('/onboarding', { preferences });
        assert.strictEqual(response.status, 400);
        assert.ok((await response.json()).message.includes('3 đến 5 thể loại'));
    }
});

test('4.2 POST /onboarding accepts 3-5 genres and age, saving to identity', async () => {
    const chosenGenres = ['Hành động', 'Tình cảm', 'Hoạt hình'];
    const response = await post('/onboarding', { preferences: chosenGenres, age: 22 });
    assert.strictEqual(response.status, 200);
    const data = await response.json();
    assert.deepEqual(data.preferences, chosenGenres);
    assert.strictEqual(data.age, 22);
    assert.deepEqual(user.preferences, chosenGenres);
});

test('4.3 POST /onboarding via web form redirects to destination after saving preferences', async () => {
    const body = new URLSearchParams();
    for (const genre of ['Hành động', 'Tình cảm', 'Hoạt hình', 'Viễn tưởng']) body.append('preferences', genre);
    body.append('age', '25');
    body.append('redirect', '/movies');
    const response = await post('/onboarding', body, { json: false });
    assert.strictEqual(response.status, 302);
    assert.strictEqual(response.headers.get('location'), '/movies');
    assert.strictEqual(user.preferences.length, 4);
    assert.strictEqual(user.age, 25);
});

test('5. GET /api/auth/me returns updated preferences and age', async () => {
    const response = await fetch(`${ctx.base}/api/auth/me`, { headers: { Cookie: cookie } });
    assert.strictEqual(response.status, 200);
    const data = await response.json();
    assert.ok(data.user.preferences.includes('Hành động'));
    assert.strictEqual(data.user.age, 25);
});
