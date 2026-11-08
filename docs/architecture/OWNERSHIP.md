# CineVerse v2: Service & Data Ownership Matrix

## 1. Nguyên tắc cốt lõi (Core Principles)
- **Database-per-Service:** Mỗi microservice sở hữu duy nhất một kho lưu trữ dữ liệu logical.
- **Zero Cross-Database Queries:** Nghiêm cấm tuyệt đối một service truy cập trực tiếp vào database hoặc collection của service khác. Mọi trao đổi dữ liệu bắt buộc phải thông qua REST API có xác thực hoặc RabbitMQ Asynchronous Events.
- **Single Source of Truth:** Không tồn tại dữ liệu nghiệp vụ có hai chủ sở hữu (no duplicated owners).

---

## 2. Bảng Phân Định Trách Nhiệm & Quyền Sở Hữu Dữ Liệu (Ownership Table)

| Microservice | Bounded Context | Trách nhiệm nghiệp vụ | Database Engine & Schema/Database | Thực thể dữ liệu sở hữu (Entities) | Truy cập cấm (Forbidden) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **API Gateway / BFF** | Ingress & Routing | Route traffic từ Nginx/Cloudflare, xác thực JWT tập trung, rate limiting, request correlation ID | Không có database riêng (Stateless) | Không sở hữu dữ liệu nghiệp vụ | Không kết nối trực tiếp vào bất kỳ database nào |
| **Identity Service** | User & Auth | Đăng ký, đăng nhập, JWT sessions, quản lý Profile, Preferences, Tuổi, Roles (User/Admin), trạng thái tài khoản (Active/Blocked) | **MongoDB** (`cineverse_identity`) | `users`, `sessions`, `admin_logs` | Không truy cập database `movies`, `orders` |
| **Catalog Service** | Content & Media Metadata | Danh mục phim, chi tiết phim, danh sách tập, đồng bộ TMDB/OPhim, tìm kiếm, gợi ý thể loại | **MongoDB** (`cineverse_catalog`) | `movies`, `genres`, `sync_checkpoints` | Không lưu lịch sử xem hoặc tài khoản người dùng |
| **User Activity Service**| User Interactions | Theo dõi tiến độ xem (watch position/progress), danh sách phim yêu thích (favorites) | **MongoDB** (`cineverse_activity`) | `watch_histories`, `favorites` | Không sửa đổi user profile hay danh mục phim gốc |
| **Playback Service** | Media Authorization | Xác thực quyền xem (Free vs VIP), kiểm tra tính hợp lệ của phiên xem, cấp signed playback token/URL cho HLS player | **MongoDB** (`cineverse_playback`) hoặc in-memory entitlement cache | `entitlement_cache`, `playback_tokens` | Không thực hiện thanh toán, không cấp phát VIP trực tiếp |
| **Payment Service** | Financial & Subscriptions | Quản lý gói VIP, tạo đơn hàng VietQR, nhận & xác thực chữ ký HMAC-SHA256 Webhook SePay, chống replay/idempotency, Transactional Outbox | **PostgreSQL** (`cineverse_payment`) | `orders`, `vip_plans`, `webhook_logs`, `outbox_events` | Bị cô lập mạng hoàn toàn (`payment-data-net`, `internal: true`). Không truy cập MongoDB |

---

## 3. ID Mapping & Service Contracts

1. **User Identifier (`userId`):**
   - Định danh người dùng là `String` (chuỗi hex 24 ký tự từ Mongo ObjectId hoặc UUID) do **Identity Service** phát hành.
   - Các service khác (`User Activity`, `Payment`, `Playback`) chỉ lưu trữ `userId` dưới dạng khóa ngoại logic, không chứa logic sửa đổi thông tin định danh người dùng.

2. **Movie Identifier (`movieId` & `tmdbId`):**
   - **Catalog Service** sở hữu `movieId` (Internal ObjectId) và `tmdbId` (Numeric ID từ The Movie Database).
   - **User Activity Service** và **Playback Service** tham chiếu phim qua `movieId` và `tmdbId` do Catalog cung cấp.

3. **Order Identifier (`orderCode`):**
   - **Payment Service** sở hữu định dạng mã đơn hàng `CV` + random string (VD: `CV9A8B7C6D`).
   - Mọi tra cứu trạng thái đơn hàng đều thông qua `orderCode`.
