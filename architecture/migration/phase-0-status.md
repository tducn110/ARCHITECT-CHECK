# Trạng Thái Triển Khai Phase 0 (Phase 0 Pilot Baseline Status)
**Cập nhật lần cuối:** 14/11/2026 (12:38 UTC+7)  
**Môi trường:** `homeserver` (`100.80.6.17`) & Local Workspace (`/home/pro/Downloads/MOVIE/ARCHITECT-CHECK/`)

---

## 1. Mục Tiêu Phase 0
Thử nghiệm chuyển đổi (Pilot) microservice đầu tiên bằng ngôn ngữ Rust (`catalog-service`) theo mẫu hình **Strangler Fig**, xác lập nền tảng Cargo Workspace, kiểm chứng cơ chế cô lập cơ sở dữ liệu và bảo mật phiên đăng nhập.

---

## 2. Bảng Theo Dõi Trạng Thái Từng Thành Phần

| Thành phần | Trạng thái | Bằng chứng kiểm chứng |
| :--- | :---: | :--- |
| **Cargo Workspace & Shared Crates** | **VERIFIED** | `backend/Cargo.toml` quản lý 4 crates: `cineverse-core`, `cineverse-contracts-api`, `cineverse-contracts-events`, `cineverse-telemetry`. Compile sạch (`cargo check` exit 0, 0 warning). |
| **Catalog Database Migration** | **VERIFIED** | Bảng `movies`, `episodes`, `episode_stream_sources`, `outbox_events` đã tạo trên `cineverse_catalog` (PostgreSQL). |
| **Catalog Database Role Isolation** | **VERIFIED** | User `catalog_admin` sở hữu `cineverse_catalog`, bị từ chối truy cập sang `cineverse_payment` và `cineverse_identity` (SEC-06). |
| **ETL Dữ Liệu Phim** | **VERIFIED** | 42 movies, 247 episodes, 871 stream sources đã được chuẩn hóa từ MongoDB sang PostgreSQL. |
| **Catalog Service Rust Binary** | **VERIFIED** | Binary tối ưu release: 7.1 MB (stripped). Tiêu thụ tài nguyên thực tế: 2.4 MiB RAM, 0.00% CPU. |
| **Docker Packaging** | **VERIFIED** | Image `cineverse-catalog-service:v2` (36.8 MB compressed) chạy healthy trên homeserver cổng `127.0.0.1:8081`. |
| **BFF & Gateway Cutover** | **VERIFIED** | Gateway chuyển hướng `CATALOG_SERVICE_URL: http://catalog-service:8081`. `curl http://100.80.6.17:8090/api/movies` trả về dữ liệu từ Rust. |
| **Bảo Vệ Phim Draft (SEC-07 & CAT-01)** | **VERIFIED** | Endpoint chi tiết phim từ chối HTTP 404 với non-admin, trả 200 OK với admin. |
| **Bảo Vệ Nguồn Phát (CAT-04)** | **VERIFIED** | API công khai không rò rỉ `stream_url` (m3u8, embed). Chỉ internal API phục vụ Playback mới có link. |
| **Session Invariant (SEC-02)** | **VERIFIED** | Session equality phục hồi 100%: `token.sessionId === db.activeSessionId`. Đổi session ID trong DB lập tức đá phiên về `/login`. |
| **Untrack `node_modules` khỏi Git** | **VERIFIED** | Đã loại bỏ toàn bộ 3,248 file `node_modules` khỏi Git tracking và cập nhật `.gitignore`. |

---

## 3. Các Nhiệm Vụ Tiếp Theo Trong Phase 1 & 2
1. Đóng gói **Platform SDK**:
   - `packages/cineverse-auth-sdk/`: Chuẩn hóa quản lý Cookie và Session cho Node.js/Express.
   - `packages/cineverse-context-sdk/` & `backend/crates/cineverse-context/`: Chuẩn hóa ký và xác minh Ed25519 Verified Context Token giữa Gateway và các Backend microservices.
2. Mở rộng Ingestion Worker trong `catalog-service` có rate limiting, deduplication và SSRF protection.
3. Tiến hành chuẩn bị Phase P3: Di chuyển `identity-service` sang PostgreSQL và Argon2id.
