# ADR-003: Xác Thực Ngữ Cảnh Tin Cậy Nội Bộ (Signed Trusted Context qua Ed25519)

## 1. Trạng thái
**ĐÃ CHẤP THUẬN (ACCEPTED)** — Ngày: 14/11/2026

## 2. Ngữ cảnh
Trước đây, API Gateway chỉ đính kèm các header thô (`x-user-id`, `x-user-role`, `x-session-id`) khi proxy sang backend. Nếu một kẻ tấn công hoặc container bị thỏa hiệp gửi request trực tiếp vào mạng nội bộ của microservices (bỏ qua Gateway), chúng có thể mạo danh bất kỳ user nào hoặc tự gán header `x-user-role: admin` để truy cập trái phép phim chưa xuất bản hoặc thông tin nhạy cảm.

## 3. Quyết định
1. **Loại bỏ việc tin tưởng header thô:** Các microservices backend (Rust / Node) tuyệt đối không tin tưởng trực tiếp các header `x-user-*`.
2. **Ký số Context Token tại Gateway:**
   - Khi request đến Gateway và được xác thực hợp lệ, Gateway dùng khóa bí mật **Ed25519** ký một **Verified Context Token (JWS)** ngắn hạn (TTL = 30 giây).
   - Payload chứa:
     ```json
     {
       "iss": "cineverse-api-gateway",
       "aud": "catalog-service",
       "sub": "user-uuid",
       "role": "admin",
       "scopes": ["catalog:read", "catalog:write"],
       "sid": "session-uuid",
       "requestId": "request-uuid",
       "iat": 1794600000,
       "exp": 1794600030,
       "jti": "context-uuid"
     }
     ```
3. **Xác minh chữ ký tại Backend Service:**
   - Backend sử dụng khóa công khai Ed25519 của Gateway để verify chữ ký, kiểm tra `iss`, `aud` (bắt buộc đúng tên service của mình), `exp`, và `role`.
   - Nếu token thiếu, sai chữ ký, hết hạn hoặc sai `aud`, request bị từ chối ngay lập tức với HTTP `401 Unauthorized` hoặc `403 Forbidden`.

## 4. Hệ quả & Đánh đổi
- **Thuận lợi:** Khóa chặt ranh giới Zero-Trust nội bộ; triệt tiêu hoàn toàn nguy cơ giả mạo quyền admin khi gọi trực tiếp vào backend (giải quyết triệt để Audit Finding F-08 và SEC-04).
- **Chi phí:** Tăng một lượng nhỏ CPU để ký và verify Ed25519 (Ed25519 rất nhanh, mất < 50 microsecond trên modern CPU).
