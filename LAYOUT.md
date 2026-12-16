<!-- trustmebro -->
<!-- Contract: keep the first line exactly `<!-- trustmebro -->`; the hooks ignore files without it. Format version: tmb:format=1. -->
# Project layout

Map of the code: where things are, what they do, how they connect. **Rule: when a change adds, moves or removes a folder, component, table or piece of logic, update this file in the same commit.** One line per entry; point to files, don't paste code.

Last updated: 2026-12-16.

## Overview

CineVerse là web xem phim (HLS, VIP, thanh toán VietQR/SePay, admin). Request đi vào web Express/EJS (`app.js`), là BFF không giữ dữ liệu: controller gọi API Gateway (`services/bffService.js` → `:8090`) tới 5 service Rust trong `backend/`, mỗi service sở hữu một database Postgres. TMDB/OPhim chỉ là nguồn dự phòng cho phim chưa có trong catalog. Contract đích ở `contracts/`, quyết định ở `architecture/`.

## Folder tree

```
movies/
├── server.js, app.js      entry web: kiểm JWT_SECRET và lắng nghe; dựng Express app (export cho test)
├── routes/                router Express; index.js mount tất cả ở `/`, admin ở `/admin`
├── middlewares/           auth (JWT cookie, 1 thiết bị), admin CSRF HMAC; errorHandler/validate rỗng
├── controllers/           auth, movie, favorite, watchHistory, payment, library, admin, subtitle; assistant rỗng
├── services/
│   ├── *.js               tích hợp ngoài: bffService (gateway), tmdb, ophim, nguonc, supabase; gemini rỗng
│   └── api-gateway/       gateway :8090: verify JWT + session/role qua identity, proxy /api/* và /api/admin/* tới service Rust
├── views/                 EJS: layouts/main + layouts/admin, pages/, partials/, admin/
├── public/                css/style.css, js/playerEngine.js (HLS.js đa server) và script trang
├── backend/               Cargo workspace Rust (Axum + SQLx/Postgres)
│   ├── crates/            cineverse-core (VND, idempotency), -context (Ed25519 context token), -contracts-api/-events (DTO), -telemetry
│   └── services/          catalog, identity, payment, playback, user-activity; mỗi service: domain/application/infrastructure/interfaces + admin.rs + migrations/
├── packages/              SDK Node: cineverse-auth-sdk (cookie/session), cineverse-context-sdk (context token)
├── contracts/             OpenAPI 3.1 (http/), AsyncAPI 3.0 (events/), JSON Schema (schemas/), storage proposals
├── architecture/          MASTER_BLUEPRINT, ADR-001..005, flow registry, ownership, DEPLOYMENT_RULES
├── deploy/                docker-compose.yml (stack v2), compose.infra, postgres-init/ (bootstrap DB), seeds/ (phim mẫu định dạng v1), Caddyfile
├── scripts/               catalog-import-sql + lib/catalogStore (ghi catalog), subtitle-import (nạp file .srt/.vtt), crawl/sync TMDB, admin grant, contract checkers, setup-db-rbac, backup/restore, verify-*.sh
├── tests/                 node:test cho web với gateway giả (helpers/fakeGateway.js); contracts/ (Python)
└── docs/, local-docs/     báo cáo LaTeX/PDF, handoff DevOps, ghi chú worker crawl
```

## Components

| Component | Path | Does | Depends on |
| :--- | :--- | :--- | :--- |
| Web (BFF) | `app.js`, `routes/`, `controllers/` | SSR EJS, cookie phiên, trang admin, chuyển tiếp webhook SePay | bffService, TMDB/OPhim/NguonC |
| BFF client | `services/bffService.js` | gọi gateway, forward cookie/JWT | API Gateway |
| API Gateway | `services/api-gateway/src/server.js` | verify JWT, validate-session, `requireAdmin` cho `/api/admin/*`, proxy | 5 service Rust |
| Identity | `backend/services/identity-service` | đăng ký/đăng nhập, Argon2id, session đơn, audit log; admin user + nhật ký admin (`admin.rs`) | Postgres `cineverse_identity` |
| Catalog | `backend/services/catalog-service` | phim, tập, nguồn stream, phụ đề tập; API legacy cho web; CRUD admin (`admin.rs`) | Postgres `cineverse_catalog` |
| Payment | `backend/services/payment-service` | gói VIP, đơn VietQR, webhook SePay, entitlement (nguồn sự thật VIP), outbox; admin gói/đơn/VIP (`admin.rs`) | Postgres `cineverse_payment` |
| Playback | `backend/services/playback-service` | phiên phát, kiểm entitlement, ký link | catalog, payment, Postgres `cineverse_playback` |
| User activity | `backend/services/user-activity-service` | favorites, watch history, preferences | Postgres `cineverse_activity` |
| Contract tooling | `scripts/inspect-contract-source.cjs`, `scripts/check-*.{py,cjs}`, `tests/contracts` | inventory route/model, kiểm schema và breaking change | `architecture/flows/current-source.json` |

**Flows**
- Xem trang phim: browser → `routes/movieRoutes.js` → `movieController` → bffService → gateway → catalog; không có trong catalog → TMDB.
- Đăng nhập: `/login` → `authController.postLogin` → gateway → identity → cookie JWT → `authMiddleware.checkUser` (gateway `/api/auth/me` + `/api/payment/entitlement`).
- Mua VIP: `/api/payment/create-order` → `paymentController.createOrder` → gateway → payment-service (VietQR) → webhook SePay (web chuyển tiếp hoặc gọi thẳng gateway) → entitlement + outbox.
- Trang admin: `/admin/*` → `adminController` → bffService.admin → gateway `/api/admin/*` → identity/catalog/payment/activity.
- Phát video: `public/js/playerEngine.js` → web `/api/playback` (`routes/playbackRoutes.js`) → gateway → playback-service → catalog + payment (INT-03).
- Phụ đề: `playerEngine.js` fetch `/api/movies/:slug/episodes/:ep/subtitles` → `subtitleController` → bffService → gateway → catalog; nạp file bằng `scripts/subtitle-import.cjs`.

## Database

Defined in: `backend/services/*/migrations/*.sql` (Postgres). Bootstrap: `deploy/postgres-init/01-bootstrap.sh`. Không còn MongoDB.

| Table / collection | Key fields | Relations |
| :--- | :--- | :--- |
| identity: `users`, `security_audit_logs` | id, email, role, is_vip, active_session_id | audit.user_id → users.id |
| catalog: `movies`, `episodes`, `episode_stream_sources`, `episode_subtitles`, `outbox_events` | slug, tmdb_id, is_vip | episode → movie, source/subtitle → episode |
| payment: `vip_plans`, `orders`, `webhook_logs`, `user_entitlements`, `outbox_events` | order_code, amount, status; plan có badge/features | order → plan; entitlement theo user_id |
| playback: `playback_sessions`, `playback_entitlements`, `outbox_events` | session, user_id, episode_id | tham chiếu id từ catalog/payment (không FK chéo DB) |
| activity: `user_favorites`, `watch_history`, `user_preferences`, `outbox_events` | (user_id, movie_id), (user_id, episode_id) | user_id từ identity |

## Logic

- **Giới hạn 1 thiết bị**: gateway validate-session + web so `sessionId` trong JWT với `activeSessionId` từ identity → `middlewares/authMiddleware.js:checkUser`
- **CSRF admin**: token HMAC-SHA256 → `middlewares/adminMiddleware.js`
- **Ẩn stream_url với public, VIP gate**: → `controllers/movieController.js` + `backend/services/playback-service/src/application`
- **Đơn VIP và webhook SePay (HMAC/Apikey fail-closed, số tiền, chống lặp)**: → `backend/services/payment-service/src/application:process_sepay_webhook`; web chỉ chuyển tiếp (`controllers/paymentController.js:sepayWebhook`)
- **Quyền xem VIP**: payment `check_entitlement` (INT-03) ← playback `get_user_entitlement`; web lấy VIP qua `bffService.getMyEntitlement`
- **Endpoint cấm (SEC-01)**: `simulate-success`, `upgrade-vip`, `toggle-vip` trả 404 → `routes/paymentRoutes.js`, `routes/authRoutes.js`, gateway
- **Đồng bộ Top 10 TMDB**: → `scripts/syncTop10TMDB.js` ghi `metadata.top10_rank` trong catalog; chạy bằng cron ngoài web
- **Nạp/crawl phim**: → `scripts/catalog-import-sql.cjs:movieSql` (id ổn định UUID v5, cùng thuật toán `catalog-service admin::stable_id`)
- **Trusted context giữa service**: token Ed25519 → `backend/crates/cineverse-context/src`, `packages/cineverse-context-sdk`
- **Phân quyền DB DDL/DML**: → `deploy/postgres-init/01-bootstrap.sh` (volume mới), `scripts/setup-db-rbac.sh` (áp lại)
