const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { startAppWithFakeGateway } = require('./helpers/fakeGateway');

let ctx;

before(async () => {
    ctx = await startAppWithFakeGateway();
    const g = ctx.gateway;
    g.addMovie({
        title: 'Phim Có Sub',
        slug: 'phim-co-sub',
        danh_sach_server: [
            {
                server_name: 'Vietsub',
                server_type: 'm3u8',
                server_data: [{ name: 'Tập 1', slug: 'tap-1', link_m3u8: 'https://example.com/e1.m3u8' }]
            }
        ]
    });
    g.addSubtitles('phim-co-sub', 'tap-1', [
        {
            subtitle_id: 'sub-1',
            episode_id: 'ep-1',
            language_code: 'vi',
            label: 'Tiếng Việt',
            format: 'vtt',
            content: 'WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nXin chào',
            is_default: true
        }
    ]);
});
after(() => ctx.close());

test('GET /api/movies/:id/episodes/:slug/subtitles trả danh sách phụ đề của tập', async () => {
    const res = await fetch(`${ctx.base}/api/movies/phim-co-sub/episodes/tap-1/subtitles`);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.success, true);
    assert.equal(body.subtitles.length, 1);
    assert.equal(body.subtitles[0].label, 'Tiếng Việt');
    assert.equal(body.subtitles[0].is_default, true);
    assert.match(body.subtitles[0].content, /^WEBVTT/);
});

test('tập/phim không tồn tại trả danh sách rỗng (BFF nuốt 404 đường đọc)', async () => {
    for (const path of [
        '/api/movies/phim-co-sub/episodes/tap-99/subtitles',
        '/api/movies/phim-khong-co/episodes/tap-1/subtitles'
    ]) {
        const res = await fetch(`${ctx.base}${path}`);
        assert.equal(res.status, 200);
        const body = await res.json();
        assert.deepEqual(body.subtitles, []);
    }
});
