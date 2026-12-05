# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

API Gateway (Express + `http-proxy-middleware`), cổng 8090, là đường vào duy nhất từ web và từ SePay tới các service Rust. Package riêng: cài bằng `npm ci` trong thư mục này. Gói root không chứa `http-proxy-middleware`, nên `node src/server.js` chạy từ root sẽ lỗi.

- Khởi động bị từ chối nếu thiếu `JWT_SECRET` hoặc `JWT_SECRET` là chuỗi mặc định công khai cũ (`src/middleware/authMiddleware.js`). Secret phải giống identity-service và web.
- `authenticate(required)`: xóa `x-user-id` / `x-user-role` / `x-session-id` từ client, verify JWT (chỉ HS256), rồi gọi identity `/internal/validate-session`. Role và session lấy từ DB, cache 5 s (`SESSION_CACHE_TTL_MS`). `POST /api/auth/logout` xóa cache. `attachContextHeaders` gắn lại `x-user-*` từ user đã xác thực.
- Chặn ở tầng gateway: path chứa `.`/`..`/`\` sau khi decode đầy đủ, mọi segment `internal`, và các endpoint SEC-01 (`/api/auth/upgrade-vip`, `/api/payment/simulate-success`).
- Định tuyến: `pathRewrite` bỏ tiền tố `/api` (`/api/movies/x` -> `catalog:/movies/x`). `/api/admin/*` được khai báo bằng vòng lặp `ADMIN_ROUTES` (users, logs -> identity; movies -> catalog; plans, orders, entitlements, payment-stats -> payment; activity-stats -> user-activity), luôn qua `requireAdmin`. `/webhooks/sepay` đi thẳng tới payment, không qua xác thực JWT.
- `scripts/inspect-contract-source.cjs` chỉ nhận diện `app.use('<literal>', ...)`. Các route admin khai báo trong vòng lặp không có trong inventory proxy (7 proxy).
- Thêm một nhóm route mới: thêm proxy ở đây, mô phỏng endpoint đó trong `../../tests/helpers/fakeGateway.js`, rồi làm mới contract inventory (xem `../../CLAUDE.md`).
