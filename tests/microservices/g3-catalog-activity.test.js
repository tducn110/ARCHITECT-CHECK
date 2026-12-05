const { test, before, describe } = require('node:test');
const assert = require('node:assert/strict');
const { execSync } = require('node:child_process');

const BASE_URL = 'http://127.0.0.1:8090';
let adminToken = '';
let userAToken = '';
let userBToken = '';
const timestamp = Date.now();
const publishedMovieSlug = `phim-chuan-${timestamp}`;
const unpublishedMovieSlug = `phim-an-${timestamp}`;

describe('Gate G3 Acceptance Test Suite', () => {

    before(async () => {
        // 1. Tạo User A
        const regA = await fetch(`${BASE_URL}/api/auth/register`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                username: `user_a_${timestamp}`,
                email: `user_a_${timestamp}@example.com`,
                password: 'Password123!'
            })
        });
        const dataA = await regA.json();
        userAToken = dataA.token;

        // 2. Tạo User B
        const regB = await fetch(`${BASE_URL}/api/auth/register`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                username: `user_b_${timestamp}`,
                email: `user_b_${timestamp}@example.com`,
                password: 'Password123!'
            })
        });
        const dataB = await regB.json();
        userBToken = dataB.token;

        // 3. Tạo Admin
        const adminEmail = `admin_${timestamp}@example.com`;
        await fetch(`${BASE_URL}/api/auth/register`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                username: `admin_${timestamp}`,
                email: adminEmail,
                password: 'AdminPassword123!'
            })
        });

        // Nâng role thành admin trực tiếp trong MongoDB container qua docker exec
        execSync(`docker exec cineverse-mongodb mongosh cineverse_identity -u admin -p cineverse_dev_password --authenticationDatabase admin --eval "db.users.updateOne({ email: '${adminEmail}' }, { \\$set: { role: 'admin' } })"`);

        // Login lại để nhận JWT có role: admin
        const loginAdmin = await fetch(`${BASE_URL}/api/auth/login`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                identifier: adminEmail,
                password: 'AdminPassword123!'
            })
        });
        const loginData = await loginAdmin.json();
        adminToken = loginData.token;
    });

    test('API-01: Gateway Health and Route Availability', async () => {
        const res = await fetch(`${BASE_URL}/health`);
        assert.equal(res.status, 200);
        const body = await res.json();
        assert.equal(body.service, 'api-gateway');
        assert.equal(body.status, 'healthy');
    });

    test('CAT-01: Admin tạo phim published qua Gateway -> Public truy vấn thành công 200 OK', async () => {
        // Admin tạo phim qua Gateway
        const createRes = await fetch(`${BASE_URL}/api/admin/movies`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Authorization': `Bearer ${adminToken}`
            },
            body: JSON.stringify({
                title: 'Phim Chuẩn Điện Ảnh 2026',
                slug: publishedMovieSlug,
                overview: 'Mô tả phim published chuẩn 4K',
                year: 2026,
                isPublished: true,
                isDeleted: false,
                danh_sach_server: [{
                    server_name: 'VIP Server (HLS)',
                    server_type: 'm3u8',
                    server_data: [{
                        name: 'Tập 1',
                        slug: 'tap-1',
                        filename: 'episode_1.mp4',
                        link_m3u8: 'https://cdn.example.com/secret/master.m3u8',
                        link_embed: 'https://embed.example.com/secret-player'
                    }]
                }]
            })
        });

        assert.equal(createRes.status, 201);
        const created = await createRes.json();
        assert.equal(created.success, true);
        assert.equal(created.movie.slug, publishedMovieSlug);

        // Khách vãng lai truy vấn chi tiết phim qua Gateway
        const getRes = await fetch(`${BASE_URL}/api/movies/${publishedMovieSlug}`);
        assert.equal(getRes.status, 200);
        const getBody = await getRes.json();
        assert.equal(getBody.success, true);
        assert.equal(getBody.movie.title, 'Phim Chuẩn Điện Ảnh 2026');
    });

    test('CAT-02: Phim chưa xuất bản (isPublished: false) -> Trả về 404 cho Public User', async () => {
        // Admin tạo phim chưa xuất bản
        const createUnpub = await fetch(`${BASE_URL}/api/admin/movies`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Authorization': `Bearer ${adminToken}`
            },
            body: JSON.stringify({
                title: 'Phim Chưa Xuất Bản',
                slug: unpublishedMovieSlug,
                isPublished: false,
                isDeleted: false
            })
        });
        assert.equal(createUnpub.status, 201);

        // Khách vãng lai gọi vào phim unpublished -> Phải nhận 404
        const publicReq = await fetch(`${BASE_URL}/api/movies/${unpublishedMovieSlug}`);
        assert.equal(publicReq.status, 404);

        // User A (member thường) gọi vào phim unpublished -> Phải nhận 404
        const userReq = await fetch(`${BASE_URL}/api/movies/${unpublishedMovieSlug}`, {
            headers: { 'Authorization': `Bearer ${userAToken}` }
        });
        assert.equal(userReq.status, 404);
    });

    test('CAT-03: Tìm kiếm công khai -> Tuyệt đối không trả về phim ẩn/chưa xuất bản', async () => {
        const searchRes = await fetch(`${BASE_URL}/api/movies/search?q=Chưa+Xuất+Bản`);
        assert.equal(searchRes.status, 200);
        const body = await searchRes.json();
        assert.equal(body.success, true);
        assert.equal(body.movies.length, 0, 'Phim isPublished:false không được xuất hiện trong tìm kiếm');
    });

    test('CAT-04: Public Movie Detail -> Tuyệt đối loại bỏ link_m3u8 và link_embed', async () => {
        const res = await fetch(`${BASE_URL}/api/movies/${publishedMovieSlug}`);
        assert.equal(res.status, 200);
        const body = await res.json();
        const serverData = body.movie.danh_sach_server[0].server_data[0];

        assert.equal(serverData.name, 'Tập 1');
        assert.equal(serverData.link_m3u8, undefined, 'link_m3u8 nhạy cảm phải bị loại bỏ');
        assert.equal(serverData.link_embed, undefined, 'link_embed nhạy cảm phải bị loại bỏ');
    });

    test('ACT-01: Cô lập người dùng: User A không thể đọc hoặc can thiệp dữ liệu User B', async () => {
        // User A thêm phim vào yêu thích
        const addA = await fetch(`${BASE_URL}/api/favorites`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Authorization': `Bearer ${userAToken}`
            },
            body: JSON.stringify({
                movieId: publishedMovieSlug,
                title: 'Phim Chuẩn Điện Ảnh 2026',
                poster_path: '/poster.jpg'
            })
        });
        assert.equal(addA.status, 201);

        // User B kiểm tra danh sách yêu thích của mình -> Phải là 0
        const getB = await fetch(`${BASE_URL}/api/favorites`, {
            headers: { 'Authorization': `Bearer ${userBToken}` }
        });
        assert.equal(getB.status, 200);
        const bodyB = await getB.json();
        assert.equal(bodyB.count, 0, 'User B không được thấy favorites của User A');

        // User A kiểm tra danh sách yêu thích của mình -> Thấy đúng 1 phim
        const getA = await fetch(`${BASE_URL}/api/favorites`, {
            headers: { 'Authorization': `Bearer ${userAToken}` }
        });
        assert.equal(getA.status, 200);
        const bodyA = await getA.json();
        assert.equal(bodyA.count, 1);
        assert.equal(bodyA.favorites[0].movieId, publishedMovieSlug);
    });

    test('ACT-02: Ghi nhận Watch Progress với canonical movieId và tính toán progressPercent', async () => {
        const progressRes = await fetch(`${BASE_URL}/api/history`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
                'Authorization': `Bearer ${userAToken}`
            },
            body: JSON.stringify({
                movieId: '550',
                tmdbId: 550,
                movieTitle: 'Fight Club',
                episode: 'Full',
                currentTime: 3600,
                duration: 7200
            })
        });
        assert.equal(progressRes.status, 200);

        // Đọc lại lịch sử xem
        const historyRes = await fetch(`${BASE_URL}/api/history`, {
            headers: { 'Authorization': `Bearer ${userAToken}` }
        });
        assert.equal(historyRes.status, 200);
        const hBody = await historyRes.json();
        assert.equal(hBody.count, 1);
        assert.equal(hBody.history[0].progressPercent, 50, 'Tiến độ 3600/7200 phải là 50%');
    });

    test('ACT-03: Cập nhật sở thích (Preferences) trong User Activity Service', async () => {
        const prefRes = await fetch(`${BASE_URL}/api/preferences`, {
            method: 'PUT',
            headers: {
                'Content-Type': 'application/json',
                'Authorization': `Bearer ${userAToken}`
            },
            body: JSON.stringify({
                genres: ['Hành Động', 'Kinh Dị', 'Viễn Tưởng'],
                age: 25
            })
        });
        assert.equal(prefRes.status, 200);
        const prefBody = await prefRes.json();
        assert.equal(prefBody.age, 25);
        assert.deepEqual(prefBody.preferences, ['Hành Động', 'Kinh Dị', 'Viễn Tưởng']);
    });

    test('NET-01: Activity Service bị MongoDB từ chối nếu thử query trực tiếp Catalog DB', async () => {
        let accessDenied = false;
        try {
            // Thực thi kiểm tra bên trong container cineverse-activity-service
            execSync(`docker exec cineverse-activity-service node -e "const mongoose = require('mongoose'); mongoose.connect('mongodb://activity_user:activity_secure_password@mongodb:27017/cineverse_catalog?authSource=cineverse_activity', { serverSelectionTimeoutMS: 2000 }).then(async (c) => { await c.connection.db.collection('movies').findOne({}); process.exit(0); }).catch(() => process.exit(1));"`);
        } catch (_err) {
            accessDenied = true;
        }

        assert.equal(accessDenied, true, 'Tài khoản activity_user không được phép truy cập cineverse_catalog');
    });

    test('DEP-01: Khởi động lại Catalog Service -> Gateway & Identity vẫn phản hồi bình thường', async () => {
        execSync('docker restart cineverse-catalog-service');
        // Chờ 2 giây để container khởi động lại
        await new Promise(r => setTimeout(r, 2000));

        // Kiểm tra Gateway & Identity Service vẫn hoạt động 100%
        const health = await fetch(`${BASE_URL}/health`);
        assert.equal(health.status, 200);

        const me = await fetch(`${BASE_URL}/api/auth/me`, {
            headers: { 'Authorization': `Bearer ${userAToken}` }
        });
        assert.equal(me.status, 200);
    });

    test('DEP-02: Khởi động lại Activity Service độc lập -> Catalog Service không bị khởi động lại', async () => {
        // Lấy thời điểm start của Catalog container
        const beforeUptime = execSync('docker inspect -f "{{.State.StartedAt}}" cineverse-catalog-service').toString().trim();

        execSync('docker restart cineverse-activity-service');
        await new Promise(r => setTimeout(r, 2000));

        const afterUptime = execSync('docker inspect -f "{{.State.StartedAt}}" cineverse-catalog-service').toString().trim();

        assert.equal(beforeUptime, afterUptime, 'Catalog container không bị restart hoặc ảnh hưởng khi Activity Service restart');
    });
});
