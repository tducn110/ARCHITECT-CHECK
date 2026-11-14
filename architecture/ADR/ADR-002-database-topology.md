# ADR-002: Kiến Trúc Cơ Sở Dữ Liệu PostgreSQL & Phân Vùng Lỗi (Failure Domain)

## 1. Trạng thái
**ĐÃ CHẤP THUẬN (ACCEPTED)** — Ngày: 14/11/2026

## 2. Ngữ cảnh
Bản thiết kế ban đầu từng đề cập tới "5 instance database riêng biệt" nhưng đồng thời lại cấu hình 1 container PostgreSQL duy nhất. Việc nhầm lẫn giữa sở hữu logic (logical ownership) và cách ly vật lý (physical failure domain) dẫn đến hiểu sai về khả năng chịu lỗi và tính độc lập của các service.

## 3. Quyết định
1. **Giai đoạn Hiện tại (Homelab / Staging / Phase 0-2):**
   - Triển khai **1 PostgreSQL 16 HA Cluster** duy nhất.
   - Tạo **5 Logical Databases** độc lập tương ứng với 5 Bounded Contexts:
     * `cineverse_identity` (User, credentials, sessions)
     * `cineverse_catalog` (Movies, episodes, streams, outbox)
     * `cineverse_activity` (Favorites, watch history)
     * `cineverse_payment` (Intents, receipts, transactions, outbox)
     * `cineverse_playback` (Entitlements, playback sessions)
2. **Quyền hạn & Role Isolation (SEC-06):**
   - Mỗi service sở hữu một Database Role riêng (`catalog_admin`, `identity_admin`, `payment_admin`,...).
   - Role của service A bị cấm tuyệt đối (REVOKE ALL) quyền truy cập sang database của service B.
3. **Điều kiện Tách Cụm Vật Lý (Physical Separation Threshold):**
   - Chỉ tách `cineverse_payment` hoặc `cineverse_identity` thành cụm PostgreSQL vật lý riêng khi:
     * Tải IOPS/CPU vượt quá 70% công suất cụm chính, hoặc
     * Đòi hỏi RPO/RTO và chính sách sao lưu/mã hóa tuân thủ tài chính (PCI-DSS / ISO 27001) bắt buộc.

## 4. Hệ quả & Đánh đổi
- **Thuận lợi:** Tối ưu tài nguyên RAM trên homeserver/staging (chỉ chạy 1 instance PostgreSQL); đảm bảo nghiêm ngặt ranh giới sở hữu dữ liệu.
- **Rủi ro:** Chia sẻ chung tài nguyên CPU/RAM/WAL; nếu container PostgreSQL crash, toàn bộ 5 service đều bị ảnh hưởng.
