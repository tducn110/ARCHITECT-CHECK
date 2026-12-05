// Cấp quyền admin cho tài khoản đã đăng ký (identity Postgres). Thu hồi phiên để lần đăng nhập sau nhận role mới.
// Lệnh psql cấu hình bằng IDENTITY_PSQL, mặc định chạy trong container Postgres của stack v2.
const { spawnSync } = require('node:child_process');

const email = process.argv[2];
if (!email || !/^[^\s@'"]+@[^\s@'"]+\.[^\s@'"]+$/.test(email)) {
    console.error('Cách dùng: npm run admin:grant -- email-tai-khoan-da-dang-ky');
    process.exit(1);
}
const psql = (process.env.IDENTITY_PSQL || 'docker exec -i cineverse-payment-db psql -U payment_admin -d cineverse_identity').split(/\s+/);
const sql = `SET ROLE identity_admin;
UPDATE users SET role = 'admin', active_session_id = NULL, updated_at = NOW()
WHERE email = lower('${email.trim()}') AND NOT is_blocked RETURNING username;`;
const res = spawnSync(psql[0], [...psql.slice(1), '-v', 'ON_ERROR_STOP=1', '-qtAX'], { input: sql, encoding: 'utf8' });
if (res.status !== 0) {
    console.error(`psql lỗi: ${res.stderr || res.error}`);
    process.exit(1);
}
const username = res.stdout.trim();
if (!username) {
    console.error('Không tìm thấy tài khoản hoạt động có email này. Hãy đăng ký trước.');
    process.exit(1);
}
console.log(`Đã cấp quyền admin cho ${username}. Đăng nhập lại rồi mở /admin.`);
