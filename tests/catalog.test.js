const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { startAppWithFakeGateway } = require('./helpers/fakeGateway');

let ctx;
let member;
let vipMember;
const servers = [{ server_name: 'VIP Server', server_type: 'iframe', server_data: [{ name: 'Full', slug: 'full', link_embed: 'https://example.com/private-vip-player', link_m3u8: '' }] }];

before(async () => {
    ctx = await startAppWithFakeGateway();
    const g = ctx.gateway;
    g.addMovie({ title: 'Phim Catalog <b>', slug: 'phim-catalog', year: 2026, genres: [{ name: 'Hành Động', slug: 'hanh-dong' }] });
    g.addMovie({ title: 'Phim VIP', slug: 'phim-vip', isVip: true, danh_sach_server: servers });
    g.addMovie({ title: 'Phim Thường', slug: 'phim-thuong', danh_sach_server: [
        { server_name: 'Vietsub', server_type: 'm3u8', server_data: [
            { name: 'Tập 1', slug: 'tap-1', link_m3u8: 'https://streams.example.com/phim-thuong/tap-1.m3u8' },
            { name: 'Tập 2', slug: 'tap-2', link_m3u8: 'https://streams.example.com/phim-thuong/tap-2.m3u8' }
        ] }
    ] });
    g.addMovie({ title: 'Phim Ẩn', slug: 'phim-an', isPublished: false });
    member = g.addUser({ username: 'member', email: 'member@example.test' });
    vipMember = g.addUser({ username: 'vipmember', email: 'vip@example.test' });
    g.state.entitlements.set(vipMember.id, { isVip: true, vipExpiresAt: new Date(Date.now() + 86400000).toISOString(), vipPlan: 'VIP 1 Tháng' });
});
after(() => ctx.close());

const get = (path, cookie = '') => fetch(ctx.base + path, { headers: { Cookie: cookie }, redirect: 'manual' });

test('home and movie list render catalog movies (escaped), not TMDB', async () => {
    const home = await get('/');
    const html = await home.text();
    assert.equal(home.status, 200);
    assert.match(html, /Phim Catalog &lt;b&gt;/);
    assert.doesNotMatch(html, /Phim Ẩn/);
    const list = await (await get('/movies')).text();
    assert.match(list, /Phim Catalog/);
});

test('search and suggestions use catalog-service results first', async () => {
    const page = await (await get('/search?q=catalog')).text();
    assert.match(page, /Phim Catalog/);
    const { movies } = await (await get('/api/search?q=catalog')).json();
    assert.equal(movies.length, 1);
    assert.deepEqual(Object.keys(movies[0]), ['id', 'title', 'release_date']);
});

test('library hides unpublished movies and VIP sources from guests and non-VIP members', async () => {
    assert.equal((await get('/library/phim-an')).status, 404);
    for (const cookie of ['', ctx.gateway.cookie(member)]) {
        const html = await (await get('/library/phim-vip', cookie)).text();
        assert.doesNotMatch(html, /private-vip-player/);
        assert.match(html, /Phim dành cho thành viên VIP/);
    }
});

test('VIP status comes from payment entitlement, not identity', async () => {
    const html = await (await get('/library/phim-vip', ctx.gateway.cookie(vipMember))).text();
    assert.match(html, /private-vip-player/);
    const me = await (await get('/api/auth/me', ctx.gateway.cookie(vipMember))).json();
    assert.equal(me.user.isVip, true);
});

test('movieDetail dùng nguồn playback authorize cho phim thường, giấu link VIP với khách', async () => {
    const guestVip = await (await get('/movies/phim-vip')).text();
    assert.doesNotMatch(guestVip, /private-vip-player/);

    const vipHtml = await (await get('/movies/phim-vip', ctx.gateway.cookie(vipMember))).text();
    assert.match(vipHtml, /private-vip-player/);

    const html = await (await get('/movies/phim-thuong')).text();
    assert.match(html, /streams\.example\.com\/phim-thuong\/tap-1\.m3u8/);
    assert.match(html, /streams\.example\.com\/phim-thuong\/tap-2\.m3u8/);
});

test('gateway session check is enforced: replaced session logs the user out', async () => {
    const cookie = ctx.gateway.cookie(member);
    assert.equal((await get('/api/auth/me', cookie)).status, 200);
    member.activeSessionId = 'logged-in-elsewhere';
    assert.equal((await get('/api/auth/me', cookie)).status, 401);
    assert.equal((await get('/favorites', cookie)).status, 302);
});
