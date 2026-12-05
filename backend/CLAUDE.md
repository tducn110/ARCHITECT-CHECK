# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Cargo workspace của 5 service Rust (Axum + SQLx/Postgres) và các crate dùng chung. Xem `../CLAUDE.md` cho bức tranh toàn hệ thống.

## Lệnh

```bash
cargo check --workspace
cargo test --workspace
cargo test -p catalog-service --lib                 # chỉ unit test trong src/
cargo test -p payment-service --test payment_service_test test_bill_03
```

SQL dùng `sqlx::query(...)` lúc runtime, không dùng macro `query!`, nên build và test không cần `DATABASE_URL` hay database.

## Cấu trúc một service (`services/<tên>-service/src/`)

- `domain/` (entity, lỗi) -> `application/` (trait `*Repository`, `*ServiceState`, use case) -> `infrastructure/` (`Postgres*Repository` và `InMemory*Repository`) -> `interfaces/` (router Axum). `main.rs` là composition root.
- Router có hai nhóm route: đường chuẩn theo `contracts/http/*.openapi.yaml` (`/api/v1/...`, `/internal/v1/...`) và đường "legacy" trả JSON theo hình dạng v1 cho web (`/movies`, `/payment/...`, `/favorites`...). Gateway bỏ tiền tố `/api` khi proxy, nên một handler thường được mount ở cả `/x`, `/api/x`, `/<domain>/x`.
- `admin.rs` (identity, catalog, payment, user-activity) truy vấn thẳng `PgPool`, không qua trait repository, được `merge` vào router trong `main.rs`. Nó cũng chứa vài route không phải admin: payment `/payment/plan-catalog` và `/payment/entitlement`. Mọi handler admin tự kiểm `x-user-role == admin` (ngoài kiểm ở gateway).
- Test tích hợp trong `tests/` dựng router với repository `InMemory*` rồi gọi `oneshot`. Vì vậy `admin.rs` (Postgres trực tiếp) không có test tích hợp; chỉ có unit test thuần trong file.

## Danh tính người gọi

- Hiện tại: service đọc `x-user-id` / `x-user-role` do gateway gắn (gateway xóa header cùng tên từ client). Chế độ chữ ký Ed25519 (`x-cineverse-context`, `crates/cineverse-context`) đã có code nhưng gateway chưa ký và chưa có `CINEVERSE_GATEWAY_PUBLIC_KEY_HEX`.
- Mặc định `ALLOW_LEGACY_HEADERS` khác nhau giữa các service: catalog `false`, payment và user-activity `true`. Ai gọi thẳng được service trong network nội bộ thì giả danh được user. Xem AUDIT A4.

## Hợp đồng giữa service

- playback -> payment `POST /internal/v1/billing/entitlement-decisions` (INT-03): body `{userId, contentScope}`, trả `{allowed, validUntil, reasonCode}`. `vip_expires_at` NULL nghĩa là VIP vĩnh viễn. Contract v1 ghi `userId` dạng UUID nhưng identity cấp id hex 24 ký tự, nên payment tạm nhận chuỗi (`shortcut:` trong `payment-service/src/interfaces/mod.rs`, AUDIT A16).
- playback -> catalog: lấy nguồn phát nội bộ. Phim chỉ có link khi đi qua playback; API catalog công khai không trả link.
- Id ổn định: catalog `admin::stable_id` (UUID v5, `NAMESPACE_OID`) phải trùng thuật toán với `scripts/catalog-import-sql.cjs#uuidFrom`, có unit test khóa giá trị. Episode id dựng từ `episode:<movie_id>:<slug>` để lịch sử xem ở user-activity không mất liên kết khi sửa phim.

## Migrations

- `services/*/migrations/*.sql` không được service tự chạy lúc khởi động. Chúng được `../deploy/postgres-init/01-bootstrap.sh` chạy theo thứ tự tên file với role `<svc>_admin`, khi volume Postgres còn trống.
- Volume đã có dữ liệu: phải chạy file migration mới bằng tay (`SET ROLE <svc>_admin;` rồi nội dung file), sau đó `scripts/setup-db-rbac.sh` để cấp lại quyền DML cho `<svc>_app`.
- Role app chỉ có DML. Mọi DDL phải nằm trong migration.

## Build image

`services/*/Dockerfile.release` chỉ copy `target/release/<bin>` vào `debian:bookworm-slim`. Binary phải được build trên glibc tương thích (ví dụ trong container `rust:1.93-bookworm`), rồi `docker build --no-cache -f services/<svc>/Dockerfile.release .` từ thư mục này. Không dùng `--no-cache` thì legacy builder có thể giữ binary cũ. `Dockerfile` (multi-stage, cargo-chef) là phương án tự build trong Docker.
