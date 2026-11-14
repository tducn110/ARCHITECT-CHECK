# ADR-004: Tính Nhất Quán Sự Kiện (Transactional Outbox + Inbox Pattern qua NATS JetStream)

## 1. Trạng thái
**ĐÃ CHẤP THUẬN (ACCEPTED)** — Ngày: 14/11/2026

## 2. Ngữ cảnh
Bản audit chỉ ra rằng việc tuyên bố "đảm bảo giao nhận exactly-once bằng 5 hàng rào toán học" là sai về mặt lý thuyết hệ thống phân tán. Mạng truyền tải (transport broker như NATS JetStream hay RabbitMQ) về cơ bản chỉ đảm bảo **at-least-once delivery**. Việc publisher bị crash sau khi publish nhưng trước khi kịp ghi nhận `published_at` vào DB sẽ luôn dẫn đến việc phát lại (redelivery/duplicate delivery).

## 3. Quyết định
1. **Thay thế tuyên bố "Exactly-once Transport" thành "Effectively-once Business Processing":**
   - Không giả định broker giao đúng 1 lần. Chấp nhận và thiết kế hệ thống sẵn sàng cho việc nhận duplicate event.
2. **Transactional Outbox tại Producer (Payment / Catalog):**
   - Ghi event vào bảng `outbox_events` trong cùng một database transaction với nghiệp vụ chính.
   - Worker quét outbox bằng câu lệnh `SELECT ... FOR UPDATE SKIP LOCKED` để tránh tranh chấp giữa nhiều worker.
   - Chỉ đánh dấu `published_at = NOW()` sau khi nhận được ACK xác nhận từ NATS JetStream (`publish_confirmation`).
3. **Idempotent Inbox tại Consumer (Playback / Identity):**
   - Mọi consumer khi nhận event phải ghi `event_id` vào bảng `processed_events` có ràng buộc `UNIQUE (event_id)`.
   - Nếu `event_id` đã tồn tại: Consumer ACK message ngay lập tức và bỏ qua xử lý nghiệp vụ lặp lại.
4. **Quản lý Poison Message & Dead Letter Queue (DLQ):**
   - Cấu hình consumer NATS JetStream với `MaxDeliver = 5` và `AckWait = 30s`.
   - Sau 5 lần retry thất bại, worker chuyển message vào subject `dlq.<service-name>` kèm thông tin lỗi và ACK message gốc.

## 4. Hệ quả & Đánh đổi
- **Thuận lợi:** Đảm bảo không bao giờ mất event (zero data loss) và bảo vệ hệ thống khỏi xử lý lặp giao dịch tài chính hay cấp VIP trùng lặp.
- **Chi phí:** Tăng thêm bảng outbox/inbox và các lượt ghi kiểm tra idempotency trong cơ sở dữ liệu.
