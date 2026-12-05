# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Triển khai stack v2. Production chạy trên homeserver bằng `docker compose --env-file /etc/cineverse/.env.production -f deploy/docker-compose.yml up -d` (xem `../docs/HANDOFF_DEVOPS_SECURITY.md`). Thứ tự rollout và các gate: `../architecture/DEPLOYMENT_RULES.md` (tài liệu này còn ghi số liệu cũ: 82 route, 12 model, 46 test).

- `docker-compose.yml`: một Postgres dùng chung (`payment-postgres`, 5 database), RabbitMQ, 5 service Rust (image `cineverse-<svc>-service:v2` phải build trước, xem `../backend/CLAUDE.md`), `api-gateway` và `web-app` build từ source. Network tách theo vai trò (`core-api-net`, `payment-data-net`...). Port chỉ publish ở `127.0.0.1`; Caddy (`Caddyfile`) là edge TLS.
- Bắt buộc có `JWT_SECRET` (cú pháp `${JWT_SECRET:?}`, thiếu thì compose dừng) và nên có `SEPAY_WEBHOOK_SECRET` (rỗng thì payment-service từ chối mọi webhook). Mẫu: `.env.example`; khi chạy compose từ đây thì `deploy/.env` được đọc. Mật khẩu DB của role app và `payment_admin` vẫn có giá trị mặc định trong compose; production phải ghi đè (AUDIT A6/A7).
- `postgres-init/01-bootstrap.sh` chỉ chạy khi volume `postgres-data` còn trống. Script tạo role `<svc>_admin` (NOLOGIN, owner) và `<svc>_app` (LOGIN, chỉ DML), tạo database, chạy migration được mount ở `/migrations/<svc>`, rồi cấp quyền. `payment_admin` vừa là `POSTGRES_USER` (superuser) vừa là owner DB payment. Với volume đã có dữ liệu, dùng `../scripts/setup-db-rbac.sh` để áp lại quyền và tự chạy migration mới.
- Dữ liệu phim không tự có sau bootstrap. Nạp bằng `../scripts/catalog-import-sql.cjs` (ví dụ với `seeds/movies_backup.json`) hoặc crawl.
- Web không còn chạy cron. Đặt cron trên host chạy `npm run sync:top10`; script cần `docker exec` vào container `cineverse-payment-db` (đổi bằng `CATALOG_PSQL`).
- `docker-compose.infra.yml` là bản hạ tầng (Postgres, RabbitMQ) không publish port DB và không mount `postgres-init`.
- Máy dev hiện tại không có plugin `docker compose`. Kiểm tra cục bộ bằng các lệnh `docker run` tương đương, với tên container khác production.
