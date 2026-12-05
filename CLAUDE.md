# CLAUDE.md

Hướng dẫn cho Claude Code khi làm việc trong repository này.

## Tổng quan

**CineVerse** là nền tảng xem phim trực tuyến (streaming HLS, VIP paywall, thanh toán VietQR/SePay, admin workspace). Repo chứa đồng thời ba lớp:

1. **Ứng dụng web (BFF, Node.js)** ở thư mục gốc: Express 5 + EJS, CommonJS. Không có database riêng: mọi dữ liệu đi qua API Gateway tới service Rust (`services/bffService.js`). MongoDB đã gỡ hoàn toàn (2026-12-05).
2. **API Gateway (Node.js)** trong `services/api-gateway/`: verify JWT, kiểm session/role qua identity, proxy `/api/*` (kể cả `/api/admin/*` chỉ cho admin) tới service Rust. Các bản Node cũ của từng service đã xóa.
3. **Backend Rust đích** trong `backend/` (Cargo workspace, Axum + SQLx/PostgreSQL), đang được chuyển dần theo mô hình Strangler Fig. `catalog-service` là service Rust đầu tiên đã cutover (Phase 0).

Tài liệu và comment trong code chủ yếu viết bằng **tiếng Việt**; giữ nguyên ngôn ngữ đó khi sửa.

## Lệnh thường dùng

```bash
npm install
npm run dev            # nodemon server.js, http://localhost:5000
npm start              # node server.js
npm test               # node --test tests/*.test.js; dùng gateway giả trong tiến trình (tests/helpers/fakeGateway.js), không cần DB
node --test tests/movies.test.js   # chạy một file test
npm run lint           # ESLint v10 flat config, kỳ vọng 0 error / 0 warning

npm run admin:grant -- email@example.com   # cấp quyền admin
npm run sync:top10 | npm run crawl | npm run crawl:top-rated
```

Rust:

```bash
cargo check --workspace --manifest-path backend/Cargo.toml
cargo test  --workspace --manifest-path backend/Cargo.toml -- --nocapture
```

Contract checks (Python 3.12 + venv, xem `architecture/README.md` mục "Chạy check"):

```bash
python -m unittest discover -s tests/contracts -p 'test_*.py' -v
NODE_PATH=<tools>/node_modules node scripts/check-asyncapi.cjs      # cần @asyncapi/parser@3.6.6
python scripts/check-contract-compatibility.py --base <SHA>
node scripts/inspect-contract-source.cjs --check                    # phát hiện route/model drift
```

Nạp phim vào catalog: `node scripts/catalog-import-sql.cjs <movies.json> | docker exec -i cineverse-payment-db psql -U payment_admin -d cineverse_catalog`. Script crawl/sync (`npm run crawl`, `sync:top10`) ghi catalog qua `scripts/lib/catalogStore.cjs` (biến `CATALOG_PSQL`); `admin:grant` dùng `IDENTITY_PSQL`. Đồng bộ Top 10 chạy bằng cron ngoài web.

## Kiến trúc monolith (MVC-S)

`server.js` kiểm `JWT_SECRET` rồi lắng nghe `PORT` (mặc định 5000). `app.js` dựng Express app (export riêng để test dùng `app.listen(0)`).

Luồng request: `routes/` → `middlewares/` → `controllers/` → `services/bffService.js` (gateway) hoặc tích hợp ngoài (TMDB/OPhim) → `views/` (EJS, layout `layouts/main`, admin dùng `layouts/admin`). VIP của user lấy từ payment-service (`/api/payment/entitlement`), không lấy từ identity.

- `routes/index.js` mount mọi router ở `/`, riêng `adminRoutes` ở `/admin`.
- `middlewares/authMiddleware.js`: `checkUser` (giải mã JWT trong cookie, so `sessionId` với `user.activeSessionId` để giới hạn 1 thiết bị), `requireAuth`, `requireAdmin`. `adminMiddleware.js` lo CSRF HMAC-SHA256 và Cache-Control.
- `services/`: `tmdbService` (TMDB, `language: vi-VN`, timeout 8000ms), `ophimService`, `nguoncService` (nguồn phát), `supabaseService` (lưu file), `bffService`.
- `public/js/playerEngine.js` là player HLS.js đa server; `public/css/style.css` là stylesheet chính.
- Một số file đang rỗng (placeholder): `controllers/assistantController.js`, `routes/assistantRoutes.js`, `services/geminiService.js`, `middlewares/errorHandler.js`, `middlewares/validateMiddleware.js`, `utils/cleanJson.js`, `utils/formatMovie.js`, `public/js/{chat,main,trailer}.js`, `views/pages/error.ejs`.

Biến môi trường: xem `.env.example` (`MONGODB_URI`, `JWT_SECRET`, `TMDB_*`, `OPHIM_BASE_URL`, `SUPABASE_*`, `BANK_*`, `SEPAY_API_KEY`). Không đọc hay commit `.env`.

## Kiểm thử

- Dùng `node:test` + `node:assert/strict`, không có framework khác. Test thường mock `axios.create` / thay hàm service trước khi `require('../app')`, rồi gọi HTTP thật bằng `fetch`.
- Các file: `admin`, `catalog`, `movies`, `search`, `onboarding`, `payment`, `watchHistoryAndVip`. Tổng kỳ vọng hiện tại là **49/49 pass**. Nghiệp vụ thanh toán/webhook/VIP được test trong `backend/services/*/tests`.
- Bất biến bảo mật được test và không được phá: escape XSS khi render, CSRF cho admin, không lộ `stream_url` cho public, `POST /api/auth/upgrade-vip` phải trả 404 (SEC-01), xác thực HMAC/số tiền của webhook SePay.

## Contracts và kiến trúc đích

- `contracts/`: OpenAPI **3.1.1** (`http/`), AsyncAPI **3.0.0** + CloudEvents 1.0 (`events/`), JSON Schema 2020-12 (`schemas/`), đề xuất storage (`storage/`). Lỗi theo `application/problem+json` (RFC 9457) với `code`, `requestId`.
- `architecture/`: `MASTER_BLUEPRINT.md`, ADR, flow registry, field lineage, ownership. Các file registry lớn `.yaml` thực chất là **JSON** (tập con YAML 1.2); giữ định dạng JSON để compatibility checker hoạt động.
- Flow đích đều là `PROPOSED`, `runtime_enforced: false`. Thêm/sửa route hoặc model trong monolith sẽ làm lệch inventory (57 route declarations, 59 mounted paths, 0 model, 7 gateway proxy, 38 external boundary); cập nhật `architecture/flows/current-source.json` qua `scripts/inspect-contract-source.cjs` khi cần.
- Breaking change contract: giữ version cũ, thêm version mới và mô tả migration cho consumer.
- `userId` của người gọi phải lấy từ trusted context đã xác thực (Ed25519 Verified Context Token, `packages/cineverse-context-sdk`, `backend/crates/cineverse-context`), không tin header `x-user-*` từ client.

## CI và triển khai

- `.github/workflows/contracts.yml` chạy 4 job: contracts (Gate 1), Node tests với gateway giả (Gate 2), Rust check/test (Gate 3), `npm audit --omit=dev --audit-level=high` + kiểm `deploy/docker-compose.yml` có ít nhất 8 service (Gate 4).
- Quy tắc deploy đầy đủ (5 gate, thứ tự rollout migration → health probe → gateway route) ở `architecture/DEPLOYMENT_RULES.md`.
- `deploy/docker-compose.yml`: postgres, rabbitmq, identity/payment/catalog/user-activity/playback service, api-gateway, web-app, với các network tách biệt (`core-api-net`, `payment-data-net`, ...). Dockerfile gốc dùng `node:22-alpine`.

## Lưu ý

- `node_modules/`, `backend/target/` là generated, không sửa và không commit.
- `.env` thật nằm trong thư mục này; không in nội dung của nó.
- Link `file:///c:/Users/...` trong `README.md` là đường dẫn từ máy Windows cũ, không phải đường dẫn hiện tại.
