# CineVerse v2 — Deployment Rules & CI/CD Quality Gates

Tài liệu này chuẩn hóa toàn bộ quy tắc kiểm thử, điều kiện tự động hóa CI/CD và quy trình triển khai (Deployment Protocol) cho hệ thống CineVerse v2, đảm bảo 100% thay đổi mã nguồn trước khi deploy lên homeserver/production đều vượt qua 5 cổng kiểm định nghiêm ngặt.

---

## 1. Hệ thống 5 Cổng Kiểm Định (The 5 Deployment Gates)

Mỗi lần `git push` hoặc tạo `pull_request` lên repository `tducn110/ARCHITECT-CHECK`, GitHub Actions tự động kích hoạt 3 Job song song, và quy trình deploy production phải thỏa mãn toàn bộ 5 Gate:

```mermaid
flowchart TD
    subgraph CI["GitHub Actions CI Pipeline"]
        G1["Gate 1: Contracts & Lineage<br/>(OpenAPI, AsyncAPI, 82 Routes, 12 Models)"]
        G2["Gate 2: Node App & Security<br/>(46/46 Tests Pass, SEC-01 VIP Paywall)"]
        G3["Gate 3: Rust Backend Workspace<br/>(Cargo Check, Ed25519 SEC-07, SAS, Argon2id)"]
    end

    subgraph CD["Deployment Runbook (Homeserver / Prod)"]
        G4["Gate 4: Container Build & Network Isolation<br/>(Docker Multi-Stage, cineverse-net, SEC-TC-06)"]
        G5["Gate 5: Rollout Sequence & Probes<br/>(Migration first -> Health Probe -> Gateway Route)"]
    end

    CI --> CD
```

---

### Gate 1: Contracts, Schemas & Route Inventory
- **Mục tiêu:** Chống phá vỡ hợp đồng dữ liệu, ngăn chặn API drift và endpoint uncontracted.
- **Tiêu chuẩn kiểm thử:**
  1. `python -m unittest discover -s tests/contracts -p 'test_*.py' -v`: Đạt 14/14 test cases (78 positive examples, 330 required-field removal assertions).
  2. `node scripts/inspect-contract-source.cjs --check`:
     - Khớp chính xác **82 route declarations** và **200 mounted routes** của baseline hệ thống.
     - Khớp chính xác **12 Mongoose storage models**.
     - Khớp chính xác **8 Gateway proxies** (`/api/auth`, `/api/admin/movies`, `/api/movies`, `/api/favorites`, `/api/history`, `/api/preferences`, `/api/payment`, `/webhooks/sepay`).
     - Khớp chính xác **39 external boundaries** (29 client + 10 provider).
  3. `python scripts/check-contract-compatibility.py --base <BASE_SHA>`: Đảm bảo không có breaking change đơn phương trên 10 schema contract file.
  4. `node scripts/check-asyncapi.cjs`: Xác thực cú pháp AsyncAPI 3.0 cho CloudEvents envelopes.

---

### Gate 2: Node.js Web Application & Security Suite
- **Mục tiêu:** Đảm bảo toàn bộ 46 test chức năng và bảo mật của ứng dụng web/legacy gateway luôn pass 100%.
- **Tiêu chuẩn kiểm thử:**
  - Lệnh chạy: `npm test` (`node --test tests/*.test.js`).
  - Đạt **46 / 46 tests PASS (0 failures, 0 errors)**:
    * `tests/admin.test.js`: Phân quyền Admin, CSRF token bắt buộc, upload file validation, chống ghi đè race condition.
    * `tests/movies.test.js`: Phân trang, bộ lọc thể loại, che giấu stream URLs đối với public.
    * `tests/search.test.js`: Live TMDB search, suggestion sanitization, XSS character escaping.
    * `tests/onboarding.test.js`: Giới hạn 3-5 thể loại, cập nhật độ tuổi, redirect hợp lệ, mock fallback execution.
    * `tests/payment.test.js`: VietQR payment orders, SePay HMAC/transferAmount validation.
    * `tests/watchHistoryAndVip.test.js`: Lưu tọa độ giây, danh sách tiếp tục xem, **chặn đứng trực tiếp endpoint `POST /api/auth/upgrade-vip` (404) theo chính sách bảo mật SEC-01**.

---

### Gate 3: Rust Backend Workspace & Security Invariants
- **Mục tiêu:** Xác thực tính toàn vẹn của các microservice Rust, crate chia sẻ, và cơ chế mật mã học.
- **Tiêu chuẩn kiểm thử:**
  - Lệnh kiểm tra: `cargo check --workspace --manifest-path backend/Cargo.toml` (Exit code 0, không có compilation error).
  - Lệnh test: `cargo test --workspace --manifest-path backend/Cargo.toml`:
    * `cineverse-context`: Kiểm thử ký/giải mã Ed25519 trên header `x-cineverse-context`, từ chối token sai audience, từ chối token bị can thiệp payload.
    * `cross_lang_test`: Xác minh tính tương thích chéo (cross-language) giữa Node.js crypto Ed25519 và Rust `ed25519-dalek`.
    * `catalog-service`: Kiểm thử SEC-07 draft access isolation (chỉ cho phép truy cập phim draft khi có Ed25519 signed context chứa role `admin`).
    * `identity-service`: Kiểm thử Single Active Session (SAS) revocation và Transparent Password Rehash từ legacy Bcrypt sang Argon2id khi người dùng đăng nhập.

---

### Gate 4: Container Build & Network Topology Gate
- **Mục tiêu:** Đảm bảo các image Docker được build độc lập, dung lượng tối ưu (< 50MB cho Rust release binary) và mạng Docker tuân thủ nghiêm ngặt nguyên tắc cô lập.
- **Tiêu chuẩn:**
  1. Rust services sử dụng multi-stage build với `cargo-chef` hoặc static musl:
     - `cineverse-catalog-service:v2`: ~37 MB.
     - `cineverse-identity-service:v2`: ~37 MB.
  2. **SEC-TC-06 Network Isolation Invariant:**
     - `cineverse-catalog-service` và `cineverse-user-activity-service` tuyệt đối không được cấp quyền truy cập network tới `cineverse-payment-db`.
     - Chỉ có `cineverse-payment-service` và DBA container được phép nằm trong subnet database thanh toán.

---

### Gate 5: Production Rollout Sequence & Probes
- **Mục tiêu:** Triển khai không gián đoạn (zero-downtime) trên homeserver (`tducn@homeserver`).
- **Thứ tự thực hiện bắt buộc (Execution Order):**
  1. **Bước 1 — Database Migration:** Chạy migration SQLx trên PostgreSQL đích trước khi khởi chạy binary mới.
     ```bash
     sqlx migrate run --source backend/services/<service>/migrations
     ```
  2. **Bước 2 — Container Start & Health Probe:** Khởi động container mới với cổng loopback (`127.0.0.1:<PORT>`). Kiểm tra liveness probe:
     ```bash
     curl -sf http://127.0.0.1:<PORT>/healthz || exit 1
     ```
  3. **Bước 3 — Gateway Route Cutover:** Cập nhật upstream của API Gateway hoặc Nginx sang port của container mới sau khi probe báo `healthy`.
  4. **Bước 4 — Container Prune & Outbox Verification:** Kiểm tra queue JetStream / Outbox table không bị kẹt thông điệp lỗi.

---

## 2. Script Tự Động Kiểm Chứng Toàn Diện (Local Pre-flight)

Để đảm bảo không bao giờ bị lỗi CI khi push lên remote, chạy script kiểm tra:

```bash
bash scripts/verify-deploy-gates.sh
```

Nếu toàn bộ 3 Gates local đều hiện `[PASS]`, commit và push an toàn lên GitHub.
