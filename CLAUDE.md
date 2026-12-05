# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Tài liệu, comment và commit message trong repo chủ yếu viết bằng **tiếng Việt**; giữ nguyên ngôn ngữ đó khi sửa.

## Tổng quan

**CineVerse**: web xem phim (HLS đa server, VIP paywall có xem thử 5 phút, thanh toán VietQR/SePay, trang admin). Ba lớp, gọi nhau một chiều:

```
Browser -> web (Express/EJS, thư mục gốc, :5000) -> API Gateway (services/api-gateway, :8090) -> 5 service Rust (backend/) -> Postgres (mỗi service một DB)
```

- **Web là BFF không giữ dữ liệu.** Không có database, không có model. Mọi dữ liệu đi qua `services/bffService.js` tới gateway. TMDB/OPhim/NguonC (`services/*Service.js`) chỉ là nguồn dự phòng cho phim chưa có trong catalog. MongoDB đã gỡ hoàn toàn ngày 2026-12-05; mọi nhắc tới Mongo trong `README.md`, `docs/` là tài liệu cũ.
- **Gateway** verify JWT, gọi identity `/internal/validate-session` (cache 5 s) để lấy role và session từ DB, xóa header `x-user-*` của client rồi gắn lại từ user đã xác thực, proxy `/api/*` và `/api/admin/*` (chỉ admin). Chi tiết: `services/api-gateway/CLAUDE.md`.
- **Service Rust** (identity, catalog, payment, playback, user-activity) sở hữu dữ liệu. Chi tiết: `backend/CLAUDE.md`.

Nguồn sự thật cần nhớ:
- Trạng thái VIP: `payment.user_entitlements`. Web đọc qua `/api/payment/entitlement` (`bffService.getMyEntitlement`), playback hỏi payment qua INT-03. Cột `identity.users.is_vip` là di sản, không dùng.
- Phiên đăng nhập (1 thiết bị): `identity.users.active_session_id`. JWT chứa `sessionId`; gateway và `middlewares/authMiddleware.js#checkUser` đều so với giá trị trong DB.
- Phim: `catalog` (Postgres). Bản ghi giữ trường hiển thị v1 (`genres`, `quality`, `top10_rank`...) trong cột `metadata` JSONB; API trả lại đúng hình dạng document v1 (`danh_sach_server`...) để view EJS không phải đổi.

## Lệnh thường dùng

```bash
npm ci
npm run dev                 # nodemon server.js; cần JWT_SECRET (không được là chuỗi mặc định công khai) và GATEWAY_URL
npm test                    # node --test tests/*.test.js, không cần DB hay gateway thật
node --test tests/admin.test.js   # một file; test trong cùng file dùng chung state theo thứ tự, lọc --test-name-pattern có thể fail
npm run lint                # ESLint flat config, kỳ vọng 0 lỗi

cargo test --manifest-path backend/Cargo.toml --workspace
cargo test --manifest-path backend/Cargo.toml -p payment-service test_int_03   # một service / một test
```

Contract checks (cần Python 3.12 venv với `tests/contracts/requirements.txt`, và `@asyncapi/parser@3.6.6` cài riêng, xem `architecture/README.md`):

```bash
python -m unittest discover -s tests/contracts -p 'test_*.py'
node scripts/inspect-contract-source.cjs --check        # route/boundary drift so với architecture/flows/current-source.json
python scripts/check-contract-compatibility.py --base <SHA>
NODE_PATH=<thư mục có @asyncapi/parser>/node_modules node scripts/check-asyncapi.cjs
```

Dữ liệu và vận hành (các script gọi `psql` qua `docker exec` vào container Postgres của stack, đổi bằng `CATALOG_PSQL` / `IDENTITY_PSQL`):

```bash
node scripts/catalog-import-sql.cjs deploy/seeds/movies_backup.json | docker exec -i cineverse-payment-db psql -U payment_admin -d cineverse_catalog
npm run admin:grant -- email@example.com     # cấp role admin trong identity, thu hồi phiên
npm run sync:top10                           # Top 10 TMDB -> catalog metadata.top10_rank; chạy bằng cron ngoài web
npm run crawl | npm run crawl:top-rated      # OPhim/TMDB -> catalog
```

## Web (thư mục gốc)

Luồng: `routes/` -> `middlewares/` -> `controllers/` -> `bffService` hoặc TMDB/OPhim -> `views/` (EJS, `layouts/main`, admin dùng `layouts/admin`). `routes/index.js` mount mọi router ở `/`, admin ở `/admin`.

- `bffService` nuốt lỗi ở đường đọc (trả mảng rỗng / `null`) và ném lỗi ở đường ghi. `bffService.admin(method, path, req, {params, data})` ném `Error` có `status`, `code` lấy từ service; `adminController` dựa vào `status === 409` (xung đột revision) và `code === 'SLUG_TAKEN'`.
- Trang admin: CSRF là HMAC của `admin:<userId>:<activeSessionId>` (`middlewares/adminMiddleware.js`). Optimistic concurrency dùng chuỗi `revision` (timestamp `updated_at`) do service trả, gửi lại qua form. Mọi thao tác ghi đi qua `audited()` để ghi nhật ký vào identity.
- Phát video: `public/js/playerEngine.js` gọi `/api/playback/*` của web, được `routes/playbackRoutes.js` proxy sang gateway (chặn path traversal). Trang chi tiết phim công khai không chứa link phát; link chỉ có trong response của playback.
- Webhook SePay gửi tới web (`/api/payment/sepay-webhook`) chỉ được chuyển tiếp nguyên body và header xác thực sang gateway `/webhooks/sepay`. Mọi kiểm tra (khóa, HMAC, số tiền, chống lặp) nằm ở payment-service.
- File rỗng (placeholder): `controllers/assistantController.js`, `routes/assistantRoutes.js`, `services/geminiService.js`, `middlewares/{errorHandler,validateMiddleware}.js`, `utils/{cleanJson,formatMovie}.js`, `public/js/{chat,main,trailer}.js`, `views/pages/error.ejs`.

Biến môi trường web: `.env.example` (`GATEWAY_URL`, `JWT_SECRET` phải giống gateway và identity, `TMDB_*`, `OPHIM_BASE_URL`, `SUPABASE_*`, `BANK_*`). Không đọc, in hay commit `.env`.

## Kiểm thử web

- `node:test` + `node:assert/strict`. Test gọi HTTP thật bằng `fetch` vào `app.listen(0)`.
- `tests/helpers/fakeGateway.js#startAppWithFakeGateway` dựng gateway giả trong tiến trình (state trong bộ nhớ, mô phỏng identity/catalog/payment/activity/playback/admin) và đặt `GATEWAY_URL` **trước** khi `require('../app')`, vì `bffService` đọc biến này lúc nạp module. Khi thêm lời gọi gateway mới ở web, phải mô phỏng endpoint đó trong fake, nếu không fake trả 404.
- `movies.test.js`, `search.test.js` cố ý trỏ `GATEWAY_URL` vào cổng chết để kiểm đường dự phòng TMDB.
- Bất biến không được phá: escape XSS khi render, CSRF admin, không lộ link phát VIP cho khách hoặc user không VIP, `simulate-success` / `upgrade-vip` / `toggle-vip` trả 404 (SEC-01), user bị khóa không đăng nhập được, phiên bị thay thế thì bị đăng xuất.

## Contracts và kiến trúc

- `contracts/`: OpenAPI 3.1.1 (`http/`), AsyncAPI 3.0.0 + CloudEvents (`events/`), JSON Schema 2020-12 (`schemas/`). Lỗi dạng `application/problem+json` (RFC 9457). Breaking change: giữ version cũ, thêm version mới, mô tả migration. `check-contract-compatibility.py` chặn đổi `format` / `minLength`... trên schema cũ.
- `architecture/`: ADR-001..005, `MASTER_BLUEPRINT.md`, `DEPLOYMENT_RULES.md`, `AUDIT_2026_12_05.md` (các vấn đề còn mở A4, A6/A7, A16, A20, A21). Các file `.yaml` lớn trong `architecture/flows/` thực chất là **JSON**; giữ định dạng JSON.
- Khi đổi route, controller, view hoặc `public/js` của web: chạy `node scripts/inspect-contract-source.cjs > architecture/flows/current-source.json`, rồi thêm/xóa flow tương ứng trong `current-flow-registry.yaml` (khớp `route_id`) và `current-external-boundaries.yaml` (khớp số boundary). Inventory hiện tại: 57 route declarations, 59 mounted paths, 0 model, 7 proxy, 38 boundary. Chỉ sinh inventory từ cây code sẽ commit: file chưa commit trong `controllers/`, `public/js`, `views/` cũng bị băm vào.

## CI và triển khai

- `.github/workflows/contracts.yml`: Gate 1 contracts, Gate 2 `npm test` (không cần DB), Gate 3 `cargo check/test`, Gate 4 `npm audit --omit=dev --audit-level=high` và kiểm compose có ít nhất 8 service.
- Stack và bootstrap database: `deploy/CLAUDE.md`. Quy tắc rollout: `architecture/DEPLOYMENT_RULES.md`.
- Trạng thái công việc: `ROADMAP.md` (trustmebro, tick kèm bằng chứng). Bản đồ code: `LAYOUT.md`.

## Lưu ý

- `node_modules/`, `backend/target/` là generated, không sửa và không commit.
- Link `file:///c:/Users/...` trong `README.md` là đường dẫn từ máy Windows cũ.
