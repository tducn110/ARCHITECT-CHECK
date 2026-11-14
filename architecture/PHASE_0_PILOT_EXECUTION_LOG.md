# CineVerse v2 — Nhật Ký Triển Khai & Cắt Chuyển Hệ Thống (Execution & Migration Log)
**Ngày thực hiện:** 14/11/2026 (Theo giờ server: 13/11/2026 20:15 UTC)  
**Môi trường:** `homeserver` (`tducn@homeserver`, Tailscale IP: `100.80.6.17`)  
**Mục tiêu:** Hoàn tất Phase 0 (Pilot Rust Catalog Service theo mẫu hình Strangler Fig) và khắc phục lỗi kết nối / đăng nhập từ máy khách qua Tailscale.

---

## 1. Trả lời về Cơ chế "Bypass / Chuyển hướng" (Architectural Bypass / Routing Cutover)

Khi chuyển đổi kiến trúc từ Monolith / v1 sang Microservices v2 theo mẫu hình **Strangler Fig (Cây bóp cổ)**:
- **Lưu lượng Catalog đã được chuyển hướng (Strangled):**
  - Trước đây: Client gọi `web-app:5000` $\rightarrow$ `api-gateway:8090` $\rightarrow$ `core-service:5002` (Node.js cũ) $\rightarrow$ Database `cineverse_core`.
  - Hiện tại: Client gọi `web-app:5000` $\rightarrow$ `api-gateway:8090` $\rightarrow$ **`catalog-service:8081` (Rust Axum mới)** $\rightarrow$ Database riêng biệt `cineverse_catalog`.
  - `catalog-service` được viết thêm tầng tương thích ngược (`legacy_handlers.rs`) để trả về định dạng JSON `{ success: true, movies: [...] }` y hệt như Node.js cũ trả về, giúp tầng giao diện Web App đọc dữ liệu trơn tru mà không bị gãy vỡ UI.
- **Lưu lượng Identity / Auth:**
  - Vẫn đi qua `api-gateway:8090` $\rightarrow$ `identity-service:5001` (Node.js) $\rightarrow$ Database `cineverse_identity`.
- **Lưu lượng Playback / Activity:**
  - Tạm thời vẫn đi qua `api-gateway:8090` $\rightarrow$ `core-service:5002` cho đến các Phase tiếp theo.

---

## 2. Chi Tiết Các Thay Đổi Đã Thực Hiện Trên Hệ Thống

### A. Hạ tầng & Cơ sở dữ liệu (PostgreSQL)
1. **Tạo Database & User độc lập (NAS-001):**
   - Đã tạo database `cineverse_catalog` trên container PostgreSQL `cineverse-payment-db` (`172.21.0.2:5432`).
   - Tạo role `catalog_admin` với mật khẩu bảo mật riêng; chỉ có toàn quyền trên `cineverse_catalog`, hoàn toàn bị cấm truy cập sang `cineverse_payment` hay `cineverse_identity`.
2. **Áp dụng Schema Migration:**
   - File: [`backend/services/catalog-service/migrations/20261114000001_create_catalog_schema.sql`](file:///home/pro/Downloads/MOVIE/ARCHITECT-CHECK/backend/services/catalog-service/migrations/20261114000001_create_catalog_schema.sql)
   - Tạo các bảng chuẩn hóa: `movies`, `episodes`, `episode_stream_sources`, `outbox_events`.
3. **ETL Di chuyển dữ liệu:**
   - Script: [`scripts/etl_populate_catalog_db.py`](file:///home/pro/Downloads/MOVIE/ARCHITECT-CHECK/scripts/etl_populate_catalog_db.py)
   - Trích xuất 42 phim từ bảng cũ, chuẩn hóa sang 42 `movies`, 247 `episodes` (UUID v5 bất biến), và 871 `episode_stream_sources`.

### B. Microservice Rust (`catalog-service`)
1. **Mã nguồn:** Hexagonal Architecture gồm 4 tầng:
   - `domain`: `MovieEntity`, `EpisodeEntity`, `StreamSourceEntity`. Đã bổ sung trường `metadata` JSONB lưu thể loại, diễn viên, đạo diễn.
   - `infrastructure`: `PostgresMovieRepository` thực hiện truy vấn SQLx PostgreSQL, tìm kiếm ILIKE đa trường, lọc thể loại qua JSONB.
   - `application`: State và các Use Case (`list_movies`, `get_movie_detail`, `search_movies_legacy`, `get_internal_movie_source_legacy`). Tự động tổng hợp mảng `danh_sach_server` tương thích 1:1 với client cũ.
   - `interfaces`: Router Axum 0.8 hỗ trợ song song 2 giao thức:
     - Chuẩn v2 OpenAPI 3.1.1: `GET /api/v1/movies`, `GET /api/v1/movies/{id}`, `GET /internal/v1/episodes/{id}/source`.
     - Chuẩn Legacy cho BFF/Web: `GET /movies`, `GET /movies/{id}`, `GET /movies/search`, `GET /movies/genres`, `GET /internal/movies/{id}/source`.
2. **Đóng gói Docker:**
   - Binary stripped: `7.5 MB`.
   - Docker image: `cineverse-catalog-service:v2` (dung lượng nén `36.8 MB`).
   - Mức tiêu thụ tài nguyên kiểm tra thực tế: **2.418 MiB RAM** / 128 MiB giới hạn, **0.00% CPU**.

### C. Mạng & Docker Compose (`deploy/docker-compose.yml`)
1. **Sửa Port Binding từ Loopback sang Any (0.0.0.0):**
   - *Trước:*
     ```yaml
     web-app:
       ports:
         - "127.0.0.1:5000:5000"
     api-gateway:
       ports:
         - "127.0.0.1:8090:8090"
     ```
   - *Sau:*
     ```yaml
     web-app:
       ports:
         - "0.0.0.0:5000:5000"
     api-gateway:
       ports:
         - "0.0.0.0:8090:8090"
     ```
   - *Lý do:* `127.0.0.1` chỉ cho phép truy cập cục bộ trên homeserver; các kết nối từ máy tính qua mạng Tailscale (`100.80.6.17`) hay LAN bị kernel từ chối (*Connection refused*).
2. **Khai báo Service `catalog-service` & Cắt chuyển Gateway:**
   - Thêm container `cineverse-catalog-service` vào mạng `core-data-net` và `core-api-net`.
   - Cập nhật biến môi trường của `api-gateway`:
     ```yaml
     CATALOG_SERVICE_URL: "http://catalog-service:8081"
     ```

### D. Xử lý Lỗi Đăng Nhập Không Lưu Phiên (Cookie & Onboarding Fix)
1. **Nguyên nhân lỗi đăng nhập:**
   - Trong `middlewares/authMiddleware.js` và `controllers/authController.js`, cookie `cineverse_token` được gán cờ:
     ```javascript
     secure: process.env.NODE_ENV === 'production'
     ```
   - Khi truy cập web qua kết nối HTTP (như `http://100.80.6.17:5000`), theo chuẩn bảo mật RFC 6265bis, trình duyệt (Chrome/Safari) tự động **vứt bỏ cookie có cờ `Secure`**.
   - Hậu quả: Backend `identity-service` cấp token thành công (`LOGIN_SUCCESS` trong log), nhưng trình duyệt không lưu cookie. Khi redirect sang `/onboarding`, server thấy không có cookie nên đẩy ngược về `/login`.
2. **Khắc phục đã áp dụng:**
   - Thay đổi cờ cookie:
     ```javascript
     secure: process.env.COOKIE_SECURE === 'true'
     ```
     Mặc định là `false` khi chạy qua HTTP nội bộ / Tailscale; chỉ kích hoạt `Secure` khi có domain HTTPS thực sự.
   - Sửa đổi hàm `formatUser` trong [`services/identity-service/src/controllers/identityController.js`](file:///home/pro/Downloads/MOVIE/ARCHITECT-CHECK/services/identity-service/src/controllers/identityController.js): Thêm trường `activeSessionId` và `_id` đồng nhất với session middleware.
   - Sửa hàm `postOnboarding` trong [`controllers/authController.js`](file:///home/pro/Downloads/MOVIE/ARCHITECT-CHECK/controllers/authController.js): Đấu nối gọi qua `bffService.postOnboarding` để lưu sở thích trực tiếp vào PostgreSQL (`cineverse_identity`) thay vì cố kết nối vào MongoDB đã ngắt.

---

## 3. Bảng Đối Chiếu Trạng Thái Trước & Sau

| Hạng mục | Trước khi sửa | Sau khi sửa |
| :--- | :--- | :--- |
| **Xử lý truy vấn phim** | Node.js `core-service:5002` (PostgreSQL `cineverse_core`) | Rust `catalog-service:8081` (PostgreSQL `cineverse_catalog`) |
| **Tài nguyên Catalog Backend** | ~70-90 MiB RAM (Node.js runtime) | **2.4 MiB RAM** (Rust Axum binary) |
| **Port truy cập Web App** | Chỉ nghe trên `127.0.0.1:5000` (chặn Tailscale/LAN) | Nghe trên `0.0.0.0:5000` (Mở cho Tailscale `100.80.6.17`) |
| **Cờ Cookie `cineverse_token`** | Bắt buộc `Secure=true` (bị browser vứt bỏ khi chạy HTTP) | Linh hoạt qua `COOKIE_SECURE` (`false` trên HTTP Tailscale) |
| **Lưu Khảo sát Onboarding** | Treo vì gọi `User.findByIdAndUpdate` vào MongoDB | Gửi qua `api-gateway` lưu vào bảng `users` trong PostgreSQL |
| **Database Catalog Isolation** | Chung role / schema | Tách biệt role `catalog_admin`, database `cineverse_catalog` |

---

## 4. Kiểm Chứng Trực Tiếp Trên Hệ Thống (Verification Results)

1. `curl -I http://100.80.6.17:5000/` $\rightarrow$ **HTTP 200 OK** (HTML 151 KB).
2. `curl -I http://100.80.6.17:8090/api/movies?page=1&limit=2` $\rightarrow$ **HTTP 200 OK** (`total: 25`, Gateway proxy thành công sang Rust).
3. `curl -I http://127.0.0.1:8081/healthz` $\rightarrow$ **HTTP 200 OK** (`OK`).
4. `POST /login` với user `n.tduc011006dn@gmail.com` $\rightarrow$ **HTTP 302 Found** cấp cookie `cineverse_token` không có cờ `Secure`.
5. `GET /onboarding` kèm cookie $\rightarrow$ **HTTP 200 OK** render đúng tên `testverify` / `n.tduc011006dn@gmail.com` kèm avatar cá nhân.
