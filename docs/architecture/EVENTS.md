# CineVerse v2: Event Contracts & RabbitMQ Messaging Topology

## 1. RabbitMQ Topology Overview
- **Exchange:** `cineverse.events` (Type: `topic`, Durable: `true`)
- **Dead Letter Exchange (DLX):** `cineverse.dlx` (Type: `direct`, Durable: `true`)
- **Dead Letter Queue (DLQ):** `cineverse.deadletter.queue`

---

## 2. Queue & Routing Key Bindings

| Queue Name | Routing Key Pattern | Consumer Service | Mục đích xử lý |
| :--- | :--- | :--- | :--- |
| `playback.subscription.queue` | `payment.subscription.*` | **Playback Service** | Cập nhật cache quyền xem phim VIP ngay khi thanh toán hoàn tất |
| `identity.subscription.queue` | `payment.subscription.*` | **Identity Service** | Cập nhật `isVip`, `vipExpiresAt`, `vipPlan` trong hồ sơ người dùng |
| `activity.user.queue` | `user.created`, `user.deleted` | **User Activity Service** | Khởi tạo / dọn dẹp không gian lịch sử và yêu thích của người dùng |

---

## 3. Event Payloads (JSON Schema Contracts)

### Event: `payment.subscription.activated`
Được phát hành (published) bởi **Payment Service** thông qua cơ chế Transactional Outbox khi nhận webhook SePay hợp lệ.

```json
{
  "eventId": "evt_7f8a9b0c-1234-5678-90ab-cdef12345678",
  "eventType": "payment.subscription.activated",
  "aggregateId": "order_CV89218290",
  "timestamp": "2026-11-08T15:00:00.000Z",
  "version": "1.0",
  "payload": {
    "userId": "6724a1b2c3d4e5f678901234",
    "orderCode": "CV89218290",
    "planCode": "VIP_1MONTH",
    "planName": "Gói VIP 1 Tháng",
    "amount": 49000,
    "durationDays": 30,
    "transactionId": "SEPAY_TRX_9812739",
    "activatedAt": "2026-11-08T15:00:00.000Z",
    "expiresAt": "2026-12-08T15:00:00.000Z"
  }
}
```

### Event: `payment.subscription.expired`
Được phát hành khi gói đăng ký hết hạn (cron đối soát hoặc schedule).

```json
{
  "eventId": "evt_11223344-5566-7788-9900-aabbccddeeff",
  "eventType": "payment.subscription.expired",
  "aggregateId": "sub_6724a1b2c3d4e5f678901234",
  "timestamp": "2026-12-08T15:00:01.000Z",
  "version": "1.0",
  "payload": {
    "userId": "6724a1b2c3d4e5f678901234",
    "expiredAt": "2026-12-08T15:00:00.000Z"
  }
}
```

---

## 4. Đảm bảo Đơn Nhất & Kháng Lỗi (Idempotency & Resilience)
- **Transactional Outbox:** Khi cập nhật `orders` trong PostgreSQL, Payment Service đồng thời lưu event vào bảng `outbox_events` trong cùng một database transaction. Một background worker sẽ đọc outbox và gửi vào RabbitMQ.
- **Consumer Idempotency:** Mỗi message chứa `eventId` và `orderCode`. Consumer phải kiểm tra bảng hoặc cache idempotency trước khi xử lý, đảm bảo nếu nhận message trùng lặp (at-least-once delivery) cũng chỉ cập nhật hạn sử dụng 1 lần duy nhất.
- **Retry & Backoff:** Khi consumer gặp lỗi tạm thời (network/DB busy), message được retry tối đa 3 lần với exponential backoff trước khi chuyển sang Dead Letter Queue (`cineverse.deadletter.queue`).
