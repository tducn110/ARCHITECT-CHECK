<!-- trustmebro -->
<!-- Contract: keep the first line exactly `<!-- trustmebro -->`; the hooks ignore files without it. Format version: tmb:format=1. -->
# Project layout

Map of the code: where things are, what they do, how they connect. **Rule: when a change adds, moves or removes a folder, component, table or piece of logic, update this file in the same commit.** One line per entry; point to files, don't paste code.

Last updated: 2026-12-05.

## Overview

CineVerse là web xem phim (HLS, VIP, thanh toán VietQR/SePay, admin). Request đi vào monolith Express/EJS (`app.js`), controller gọi API Gateway (`services/bffService.js` → `:8090`) tới các service Rust trong `backend/`, và fallback về MongoDB local (`models/`) khi gateway lỗi hoặc trả rỗng. Đang chuyển dần theo Strangler Fig; contract đích ở `contracts/`, quyết định ở `architecture/`.

## Folder tree

```
movies/
├── server.js, app.js      entry monolith: kết nối Mongo + cron Top10 12h; dựng Express app (export cho test)
├── routes/                router Express; index.js mount tất cả ở `/`, admin ở `/admin`
├── middlewares/           auth (JWT cookie, 1 thiết bị), admin CSRF HMAC; errorHandler/validate rỗng
├── controllers/           auth, movie, favorite, watchHistory, payment, library, admin; assistant rỗng; subtitle (WIP, chưa mount)
├── services/
│   ├── *.js               tích hợp ngoài: bffService (gateway), tmdb, ophim, nguonc, supabase; gemini rỗng
│   ├── api-gateway/       Node BFF/gateway :8090, verify JWT, proxy tới service Rust
│   └── *-service/         bản Node cũ của identity/catalog/payment/playback/user-activity/core; không còn trong deploy
├── models/                Mongoose: user, movie, order, vipPlan, favorite, watchHistory, adminLog; chatLog rỗng
├── views/                 EJS: layouts/main + layouts/admin, pages/, partials/, admin/
├── public/                css/style.css, js/playerEngine.js (HLS.js đa server) và script trang
├── backend/               Cargo workspace Rust (Axum + SQLx/Postgres)
│   ├── crates/            cineverse-core (VND, idempotency), -context (Ed25519 context token), -contracts-api/-events (DTO), -telemetry
│   └── services/          catalog, identity, payment, playback, user-activity; mỗi service: domain/application/infrastructure/interfaces + migrations/
├── packages/              SDK Node: cineverse-auth-sdk (cookie/session), cineverse-context-sdk (context token)
├── contracts/             OpenAPI 3.1 (http/), AsyncAPI 3.0 (events/), JSON Schema (schemas/), storage proposals
├── architecture/          MASTER_BLUEPRINT, ADR-001..005, flow registry, ownership, DEPLOYMENT_RULES
├── deploy/                docker-compose.yml (stack v2), compose.infra, postgres-init/ (bootstrap DB), Caddyfile, init-mongo.js (v1)
├── scripts/               crawl/sync TMDB, admin grant, contract checkers, setup-db-rbac, backup/restore, verify-*.sh
├── tests/                 node:test cho monolith; contracts/ (Python); microservices/g3 (ghi DB thật, không chạy tùy tiện)
└── docs/, local-docs/     báo cáo LaTeX/PDF, handoff DevOps, ghi chú worker crawl
```

## Components

| Component | Path | Does | Depends on |
| :--- | :--- | :--- | :--- |
| Web monolith | `app.js`, `routes/`, `controllers/` | SSR EJS, auth cookie, admin, payment v1 | bffService, Mongo models, TMDB/OPhim/NguonC |
| BFF client | `services/bffService.js` | gọi gateway, forward cookie/JWT | API Gateway |
| API Gateway | `services/api-gateway/src/server.js` | verify JWT, proxy `/api/*` tới service | 5 service Rust |
| Identity | `backend/services/identity-service` | đăng ký/đăng nhập, Argon2id, session đơn, audit log | Postgres `cineverse_identity` |
| Catalog | `backend/services/catalog-service` | phim, tập, nguồn stream; API legacy cho monolith | Postgres `cineverse_catalog` |
| Payment | `backend/services/payment-service` | gói VIP, đơn VietQR, webhook SePay, entitlement, outbox | Postgres `cineverse_payment` |
| Playback | `backend/services/playback-service` | phiên phát, kiểm entitlement, ký link | catalog, payment, Postgres `cineverse_playback` |
| User activity | `backend/services/user-activity-service` | favorites, watch history, preferences | Postgres `cineverse_activity` |
| Contract tooling | `scripts/inspect-contract-source.cjs`, `scripts/check-*.{py,cjs}`, `tests/contracts` | inventory route/model, kiểm schema và breaking change | `architecture/flows/current-source.json` |

**Flows**
- Xem trang phim: browser → `routes/movieRoutes.js` → `movieController` → bffService → gateway → catalog; lỗi/rỗng → `models/movieModel` (Mongo).
- Đăng nhập: `/login` → `authController.postLogin` → gateway → identity → cookie JWT → `authMiddleware.checkUser` (gateway `/me`, fallback Mongo User).
- Mua VIP: `/api/payment/create-order` → `paymentController.createOrder` → gateway → payment-service (VietQR) → webhook SePay → entitlement + outbox.
- Phát video: `public/js/playerEngine.js` → gateway → playback-service → catalog + payment entitlement.

## Database

Defined in: `backend/services/*/migrations/*.sql` (Postgres, đích) và `models/*.js` (MongoDB, monolith v1/fallback). Bootstrap Postgres: `deploy/postgres-init/01-bootstrap.sh`.

| Table / collection | Key fields | Relations |
| :--- | :--- | :--- |
| identity: `users`, `security_audit_logs` | id, email, role, is_vip, active_session_id | audit.user_id → users.id |
| catalog: `movies`, `episodes`, `episode_stream_sources`, `outbox_events` | slug, tmdb_id, is_vip | episode → movie, source → episode |
| payment: `vip_plans`, `orders`, `webhook_logs`, `user_entitlements`, `outbox_events` | order_code, amount, status | order → plan; entitlement theo user_id |
| playback: `playback_sessions`, `playback_entitlements`, `outbox_events` | session, user_id, episode_id | tham chiếu id từ catalog/payment (không FK chéo DB) |
| activity: `user_favorites`, `watch_history`, `user_preferences`, `outbox_events` | (user_id, movie_id), (user_id, episode_id) | user_id từ identity |
| Mongo: `users`, `movies`, `orders`, `vipplans`, `favorites`, `watchhistories`, `adminlogs` | | dữ liệu v1, vẫn được đọc/ghi khi fallback |

## Logic

- **Giới hạn 1 thiết bị**: so `sessionId` trong JWT với `activeSessionId` → `middlewares/authMiddleware.js:checkUser`
- **CSRF admin**: token HMAC-SHA256 → `middlewares/adminMiddleware.js`
- **Ẩn stream_url với public, VIP gate**: → `controllers/movieController.js` + `backend/services/playback-service/src/application`
- **Đơn VIP và webhook SePay (HMAC, số tiền)**: → `controllers/paymentController.js:sepayWebhook`, `backend/services/payment-service/src/interfaces`
- **Giả lập thanh toán (sandbox)**: đánh dấu đơn đã trả và cấp VIP → `controllers/paymentController.js:simulateSuccess` (đã chặn 404 trên nhánh `v2-microservices-arch`, chưa trên `main`)
- **Đồng bộ Top 10 TMDB mỗi 12h**: → `scripts/syncTop10TMDB.js`, gọi từ `server.js`
- **Trusted context giữa service**: token Ed25519 → `backend/crates/cineverse-context/src`, `packages/cineverse-context-sdk`
- **Phân quyền DB DDL/DML**: → `deploy/postgres-init/01-bootstrap.sh` (volume mới), `scripts/setup-db-rbac.sh` (áp lại)
