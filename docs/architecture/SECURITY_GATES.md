# CineVerse v2: Security Gates & Verification Policies

## 1. Loại Bỏ Các Đường Dẫn Bypass (SEC-01 Remediation)

Trong mã nguồn v1 cũ (monolith), có hai endpoint giả lập cho phép bypass kiểm tra thanh toán:
1. `POST /api/payment/simulate-success` (tự động complete order và cấp VIP không cần tiền thật).
2. `POST /api/auth/upgrade-vip` (tự động nâng cấp tài khoản lên VIP 30 ngày chỉ với một nút bấm).

### Chính sách v2:
- **Production Ban:** Tuyệt đối không xuất hiện các router này trong bản release production hoặc public API Gateway.
- **Tách biệt Môi trường Test:** Trong môi trường CI/Local Test, chỉ cho phép kiểm thử qua SePay Webhook Mock có chữ ký HMAC hợp lệ.
- **Security Unit Test:** Viết các bài test xác nhận rằng người dùng bình thường hoặc khách vãng lai gọi các endpoint này sẽ nhận về `404 Not Found` hoặc `403 Forbidden`.

---

## 2. Tiêu Chuẩn Xác Thực Webhook SePay (HMAC-SHA256 & Anti-Replay)

Mọi webhook từ SePay gửi tới `POST /webhooks/sepay` bắt buộc phải trải qua 4 lớp kiểm tra:

1. **Header Chữ ký:** Bắt buộc có `X-SePay-Signature` và `X-SePay-Timestamp`.
2. **Kiểm tra Timestamp (Anti-Replay):**
   $$\Delta t = |t_{\text{current}} - t_{\text{header}}| \le 300\text{ giây (5 phút)}$$
   Nếu quá 5 phút, từ chối request ngay lập tức với mã lỗi `400 Bad Request`.
3. **Tính toán HMAC-SHA256:**
   $$\text{Signature} = \text{HMAC-SHA256}(\text{timestamp} + \text{"."} + \text{rawRequestBody}, \text{SEPAY\_WEBHOOK\_SECRET})$$
   Chữ ký dạng hex, so sánh bằng `crypto.timingSafeEqual` để chống Timing Attack. Không chấp nhận secret tĩnh (`Apikey ...`) làm chữ ký.
   Nếu `SEPAY_WEBHOOK_SECRET` trống, mọi webhook bị từ chối (fail closed). Secret được truyền qua biến môi trường (`deploy/.env`), không commit vào repo.
4. **Idempotency (Chống trùng lặp giao dịch):**
   Lưu `transactionId` từ SePay vào bảng `webhook_logs` với ràng buộc `UNIQUE`. Nếu `transactionId` đã tồn tại, phản hồi `200 OK` ngay mà không xử lý lại hoặc kéo dài hạn VIP lặp lại.

---

## 3. Danh Mục Các Scenario Kiểm Thử Chấp Nhận (Acceptance Matrix)

| Test ID | Kịch bản kiểm tra | Kỳ vọng hệ thống |
| :--- | :--- | :--- |
| **SEC-TC-01** | User tự gọi API `POST /api/auth/upgrade-vip` | `404 Not Found` |
| **SEC-TC-02** | User gọi `POST /api/payment/simulate-success` | `404 Not Found` |
| **SEC-TC-03** | Webhook SePay thiếu secret hoặc sai chữ ký | `401 Unauthorized` |
| **SEC-TC-04** | Webhook SePay gửi timestamp quá 5 phút trước | `400 Bad Request` |
| **SEC-TC-05** | Webhook SePay gửi cùng 1 `transactionId` 2 lần | Lần 1: cập nhật VIP; Lần 2: 200 OK giữ nguyên hạn VIP |
| **SEC-TC-06** | Catalog Service thử truy cập PostgreSQL của Payment | Kết nối bị từ chối bởi Docker Network isolation |
| **SEC-TC-07** | Phim có `isPublished: false` được gọi bởi người dùng thường | `404 Not Found`, không rò rỉ metadata hoặc link video |
