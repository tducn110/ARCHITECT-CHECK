const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const tmdbService = require('../services/tmdbService');
const ophimService = require('../services/ophimService');
const { startAppWithFakeGateway } = require('./helpers/fakeGateway');

let ctx;
let user;
let cookie;
const orig = { getMovieDetail: tmdbService.getMovieDetail, searchOphim: ophimService.searchOphim, getFirstEpisode: ophimService.getFirstEpisode };

before(async () => {
    ctx = await startAppWithFakeGateway();
    user = ctx.gateway.addUser({ username: 'testuser', email: 'test@cineverse.test' });
    cookie = ctx.gateway.cookie(user);
});
after(() => {
    Object.assign(tmdbService, { getMovieDetail: orig.getMovieDetail });
    Object.assign(ophimService, { searchOphim: orig.searchOphim, getFirstEpisode: orig.getFirstEpisode });
    return ctx.close();
});

const post = (path, body) => fetch(ctx.base + path, {
    method: 'POST', headers: { 'Content-Type': 'application/json', Cookie: cookie }, body: JSON.stringify(body)
});

test('movieDetail page (TMDB movie) renders HLS player, multi-server buttons and resume banner from activity history', async () => {
    tmdbService.getMovieDetail = async (id) => ({
        id: Number(id), title: 'Deadpool & Wolverine', original_title: 'Deadpool & Wolverine', overview: 'Marvel superhero film',
        poster_path: '/deadpool.jpg', backdrop_path: '/deadpool_bg.jpg', runtime: 128, release_date: '2024-07-26',
        vote_average: 8.2, genres: [{ id: 28, name: 'Hành động' }]
    });
    ophimService.searchOphim = async () => [{ slug: 'deadpool-va-wolverine' }];
    ophimService.getFirstEpisode = async () => ({
        m3u8Url: 'https://cdn.cineverse.test/stream/deadpool/index.m3u8', embedUrl: 'https://player.phimapi.com/player/?url=deadpool'
    });
    ctx.gateway.state.history.push({ userId: user.id, movieId: '533535', currentTime: 145, duration: 7680 });

    const response = await fetch(`${ctx.base}/movies/533535`, { headers: { Cookie: cookie } });
    assert.equal(response.status, 200);
    const html = await response.text();
    for (const marker of [/hls\.js/, /id="cineversePlayer"/, /id="fallbackPlayer"/, /Server 1/, /Server 2/, /vipPaywallOverlay/, /resumeBanner/]) {
        assert.match(html, marker);
    }
});

test('POST /api/history validates input and saves watch position to user-activity-service', async () => {
    assert.equal((await post('/api/history', { movieId: 'bad id!' })).status, 400);
    const res = await post('/api/history', {
        movieId: 533535, movieTitle: 'Deadpool & Wolverine', posterUrl: 'https://image.tmdb.org/t/p/w500/deadpool.jpg',
        episode: 'Tập 1', currentTime: 240.7, duration: 7200
    });
    assert.equal(res.status, 200);
    const saved = ctx.gateway.state.history.find(h => h.userId === user.id && h.movieId === '533535');
    assert.equal(saved.currentTime, 240);
    assert.equal(saved.duration, 7200);
    assert.equal(saved.tmdbId, 533535);
});

test('GET /api/history returns user watch list; guests get 401', async () => {
    const result = await (await fetch(`${ctx.base}/api/history`, { headers: { Cookie: cookie } })).json();
    assert.equal(result.success, true);
    assert.equal(result.data[0].movieId, '533535');
    assert.equal((await fetch(`${ctx.base}/api/history`)).status, 401);
});

test('favorites toggle adds then removes through user-activity-service', async () => {
    let data = await (await post('/api/favorites/toggle', { movieId: 533535, title: 'Deadpool' })).json();
    assert.equal(data.isFavorite, true);
    assert.deepEqual((await (await fetch(`${ctx.base}/api/favorites/ids`, { headers: { Cookie: cookie } })).json()).ids, ['533535']);
    data = await (await post('/api/favorites/toggle', { movieId: 533535 })).json();
    assert.equal(data.isFavorite, false);
    assert.equal(ctx.gateway.state.favorites.length, 0);
});

test('POST /api/auth/upgrade-vip is rejected (404) per SEC-01 security policy', async () => {
    const res = await post('/api/auth/upgrade-vip', {});
    assert.equal(res.status, 404);
    assert.equal((await res.json()).success, false);
});

test('catalog VIP movie enforces VIP for regular users and bypasses for admin', async () => {
    const movie = ctx.gateway.addMovie({ title: 'Thương Nguyên Đồ', slug: 'thuong-nguyen-do', isVip: true, tmdbId: 229192 });
    const regularHtml = await (await fetch(`${ctx.base}/movies/${movie.slug}`, { headers: { Cookie: cookie } })).text();
    assert.match(regularHtml, /"isMovieVip":true/);
    assert.match(regularHtml, /"isVipUser":false/);
    assert.match(regularHtml, /badge-vip-pill/);

    const admin = ctx.gateway.addUser({ username: 'adminuser', email: 'admin@cineverse.test', role: 'admin' });
    const adminHtml = await (await fetch(`${ctx.base}/movies/${movie.slug}`, { headers: { Cookie: ctx.gateway.cookie(admin) } })).text();
    assert.match(adminHtml, /"isMovieVip":true/);
    assert.match(adminHtml, /"isVipUser":true/);
});
