# ADR-005: Chiến Lược Cắt Chuyển Hệ Thống (Strangler Fig Migration & Forward Recovery)

## 1. Trạng thái
**ĐÃ CHẤP THUẬN (ACCEPTED)** — Ngày: 14/11/2026

## 2. Ngữ cảnh
Bản audit chỉ ra rằng việc coi di chuyển Catalog là "zero-risk" là không có cơ sở. Nếu Catalog đổi ID hoặc cấu trúc dữ liệu mà không có mapping tương thích ngược, các service phụ thuộc hạ nguồn (Playback, User Activity) và client sẽ bị gãy vỡ. Đồng thời, việc rollback về MongoDB sau khi đã nhận writes mới ở PostgreSQL là rất rủi ro.

## 3. Quyết định
1. **Thứ tự Cắt Chuyển (Migration Order):**
   - **Giai đoạn 1: Catalog Service** (Độ phụ thuộc hạ nguồn thấp nhất, ít tác vụ ghi từ người dùng).
   - **Giai đoạn 2: Identity Service** (Thiết lập nền tảng xác thực, session và role).
   - **Giai đoạn 3: Activity Service** (Di chuyển Favorites và Watch History).
   - **Giai đoạn 4: Payment & Playback Service** (Triển khai đồng thời luồng giao dịch tiền và cấp quyền phát).
2. **Nguyên tắc Tương thích Ngược & Canonical ID Mapping:**
   - Mọi entity di chuyển từ MongoDB sang PostgreSQL bắt buộc phải lưu trường `legacy_mongo_id VARCHAR(24) NULL`.
   - Tạo index `WHERE legacy_mongo_id IS NOT NULL` để tra cứu hai chiều.
   - Các API công khai và nội bộ phải hỗ trợ định danh kép: chấp nhận cả UUID v4/v5 mới và Mongo ObjectId cũ trong giai đoạn chuyển đổi.
3. **Quy tắc Single Authoritative Writer:**
   - Tại bất kỳ thời điểm nào, một aggregate chỉ có DUY NHẤT MỘT service được phép ghi (Write Master).
   - Khi cắt chuyển Gateway sang Rust Service mới: Node.js cũ ngay lập tức chuyển sang chế độ Read-Only hoặc tắt hẳn.
4. **Chiến lược Phục hồi Tiến (Forward Recovery over Naive Rollback):**
   - Một khi service mới đã nhận dữ liệu ghi sản xuất (production writes), **tuyệt đối không rollback mù quáng bằng cách chuyển router về MongoDB cũ** (vì sẽ làm mất dữ liệu mới tạo).
   - Mọi lỗi sau cutover phải được khắc phục bằng bản vá nóng (hotfix) hoặc kịch bản reverse synchronization đã được kiểm chứng trước đó.

## 4. Hệ quả & Đánh đổi
- **Thuận lợi:** Đảm bảo hệ thống hoạt động liên tục (Zero Downtime) theo từng chặng nhỏ; dễ dàng khoanh vùng sự cố.
- **Chi phí:** Phải duy trì code mapping legacy và chạy song song kiểm tra đối soát (shadow validation) trước khi cắt chuyển chính thức.
