# CineVerse v2 — Master Architectural Blueprint & Technical Specification

**Document Version:** 2.4.0 (Ingestion & Media Pipeline Standard)  
**Status:** ARCHITECTURALLY VERIFIED & APPROVED  
**Tác giả:** Antigravity AI Assistant & Engineering Lead  
**Tài liệu nền tảng đối chiếu:** `CineVerse_v2_Networking_Spec_v1.md` (NAS-001), Independent Architecture Audit v2026-11-14

---

## 1. Executive Summary & Core Architectural Invariants

Kiến trúc CineVerse v2 được xây dựng theo mô hình **Monorepo + Cargo Workspace + Independently Deployable Microservices** bằng ngôn ngữ Rust. Hệ thống tuân thủ nghiêm ngặt các ranh giới cách ly, loại bỏ hoàn toàn các tuyên bố tuyệt đối không có bằng chứng (như "100% race-free", "exactly-once delivery", "zero-risk", "luôn <1ms"), và neo chặt vào các **bất biến đo đếm được (measurable invariants)** cùng **mô hình thất bại thực tế (failure models)**.

### Năm Ranh giới Hệ thống (System Boundaries)
1. **Repository Boundary:** 1 Git Monorepo quản lý tập trung toàn bộ mã nguồn.
2. **Package Boundary:** Cargo Workspace với các crates chuyên biệt. Áp dụng luật phụ thuộc 1 chiều; cấm tuyệt đối service-to-service direct dependency và cấm "bãi rác dùng chung" (`junk-drawer common`).
3. **Runtime Boundary:** Mỗi microservice chạy trong 1 tiến trình (container/process) độc lập với resource quota riêng.
4. **Deployment Boundary:** Mỗi service có Dockerfile multi-stage riêng (`cargo-chef`). CI/CD kích hoạt dựa trên **Dynamic Affected-Service Matrix** (phân tích qua `cargo metadata` và `git diff`): thay đổi tại shared crates hoặc `Cargo.lock` sẽ kích hoạt build lại toàn bộ các service phụ thuộc; thay đổi cục bộ chỉ build đúng service đó.
5. **Data Boundary:** Phân định rõ ràng giữa **Logical Data Ownership** và **Physical Failure Domain**:
   - *Data Ownership:* Mỗi microservice sở hữu duy nhất 1 database logic, có migration scripts riêng, credentials/role riêng. Cấm 100% cross-database joins hoặc bypass query.
   - *Physical Topology:* Giai đoạn đầu vận hành trên **1 cụm High-Availability PostgreSQL Cluster dùng chung** (shared physical failure domain: chung server resources, WAL, connection pool budget, backup/recovery boundary). Khi SLO, tải hoặc compliance yêu cầu mới tách vật lý.

---

## 2. Danh mục Dịch vụ & Trách nhiệm Nghiệp vụ

| Tên Deployable | Trách nhiệm Nghiệp vụ duy nhất | Database Logic sở hữu | Phương thức Giao tiếp |
| :--- | :--- | :--- | :--- |
| **`identity-service`** | Tài khoản, mật khẩu (Argon2id), xác thực session, phát hành/thu hồi phiên đăng nhập | `identity_db` | HTTP REST (`/internal/v1/...`) + NATS (`UserCreated`) |
| **`catalog-service`** | Siêu dữ liệu phim, tập phim, bản quyền phân phối, Ingestion Worker (ACL) | `catalog_db` (Postgres relational + JSONB metadata) | HTTP REST (`/api/v1/movies`, `/internal/v1/...`) |
| **`playback-service`** | Quản lý phiên phát (Session Lease), kiểm tra bản quyền, ký CloudFront Signed Cookies HLS | `playback_db` | HTTP REST + NATS (`PlaybackSessionStarted`, tiêu thụ `EntitlementChanged`) |
| **`activity-service`** | Tiến độ xem (Watch Progress), danh sách yêu thích, cấu hình sở thích người dùng (Preferences) | `activity_db` | HTTP REST (`/api/v1/activity/...`) |
| **`payment-service`** | Gói cước, đơn hàng, xử lý webhook SePay, sổ cái Entitlements VIP, Outbox publisher | `payment_db` | HTTP Webhook Ingress + NATS (`EntitlementChanged`) |
| **`api-gateway / bff`** | Ingress công khai, lọc header x-user-*, xác thực session, ký Internal Context Token (Audience-bound) | *Không có DB* | Axum Reverse Proxy / Edge Router |
| **`pwa`** | Ứng dụng web React/Vite, lưu trữ offline fallback, giao diện xem phim | *Browser Cache* | HTTPS Client |

---

## 3. Kiến trúc Bảo mật & Ingress Gateway

```mermaid
sequenceDiagram
    autonumber
    actor Client as PWA / Browser
    participant GW as API Gateway (Edge)
    participant ID as Identity Service
    participant Svc as Downstream Service (Playback/Payment)

    Client->>GW: HTTPS Request + Cookie / Bearer
    Note over GW: 1. Scrub toàn bộ header x-user-* từ Client<br/>2. Lấy session_id từ Cookie/Token
    GW->>ID: GET /internal/v1/sessions/:id/validate
    alt Session không hợp lệ hoặc đã bị thu hồi
        ID-->>GW: 401 Unauthorized (UNAUTHENTICATED)
        GW-->>Client: 401 Problem Details (RFC 9457)
    else Session hợp lệ
        ID-->>GW: 200 OK (subjectId, scopes)
        Note over GW: 3. Ký Internal Context Token (Ed25519/HMAC):<br/>- iss: "cineverse-gateway"<br/>- aud: "<service-name>" (Audience binding)<br/>- sub: subjectId, sid: sessionId, scopes<br/>- exp: now + 60s (Short-lived)<br/>- kid: Active Key ID (Hỗ trợ key rotation)
        GW->>Svc: Forward Request + Header: X-Internal-Context
        Note over Svc: 4. Verify chữ ký, đúng aud, đúng exp<br/>5. Thực thi với trusted context
        Svc-->>GW: Response DTO
        GW-->>Client: Response JSON
    end
```

### Các nguyên tắc Ingress bắt buộc:
1. **Audience-bound & Short-lived Context:** Token nội bộ có hạn ngắn (60 giây), có `kid` để hỗ trợ key rotation không downtime, và bắt buộc chứa claim `aud` trỏ đích danh service nhận. Service từ chối token nếu `aud` không khớp định danh của nó.
2. **Workload Identity / Network Policy:** Mạng nội bộ (Private subnet / Docker overlay) được bảo vệ bằng Security Groups / NetworkPolicies. Internal endpoints (`/internal/v1/...`) chỉ nhận traffic từ API Gateway và các service được cấp quyền.

---

## 4. Xử lý Thanh toán SePay Webhook & Sổ cái Entitlement

### 4.1. Nguyên tắc Bất biến Bảo mật Webhook
- **Byte-Transparency:** Tuyệt đối không parse JSON rồi re-serialize ở Gateway trước khi chuyển tới Payment Service. Raw bytes nhận từ SePay được giữ nguyên vẹn từng byte để tính HMAC.
- **Authentication First, Always:** Chữ ký HMAC `X-SePay-Signature` phải được kiểm tra bằng `subtle::constant_time_eq` **trước mọi logic nghiệp vụ**. Không bao giờ cho phép một request bỏ qua bước xác thực chữ ký chỉ vì ID của nó đã tồn tại trong cơ sở dữ liệu.
- **Fast Durable Receipt ACK:** Không giữ kết nối HTTP của SePay mở trong lúc thực hiện đối soát API, gửi NATS, hoặc cập nhật Playback. Quy trình webhook được chia làm 2 pha:
  1. *Pha 1 (Synchronous Ingress):* Verify HMAC $\rightarrow$ Validate Schema $\rightarrow$ Ghi nhận receipt vào `webhook_receipts` $\rightarrow$ Trả ngay mã HTTP 200 `{ "success": true }` trong vòng 20ms để SePay hoàn tất retry.
  2. *Pha 2 (Transactional Settlement):* Background worker xử lý giao dịch nội bộ.

### 4.2. Khắc phục Xung đột Cửa sổ 300s và Chu kỳ Retry 33 phút
- Webhook nhận được với `abs(now - timestamp) <= 300s` và HMAC hợp lệ: Xử lý bình thường.
- Webhook nhận được với `timestamp > 300s`: Không tin cậy payload trong body. Payment Service chuyển giao dịch vào trạng thái `PENDING_RECONCILIATION` và gọi trực tiếp SePay Transaction API (`GET /v1/transactions/:id`) qua kênh HTTPS có chứng thực API Key để đối soát số dư thực tế trước khi hạch toán.

### 4.3. Máy Trạng thái Thanh toán (Payment FSM) & Chính sách Đơn Quá Hạn

```mermaid
stateDiagram-v2
    [*] --> PENDING: Khởi tạo đơn hàng (15 phút TTL)
    PENDING --> COMPLETED: Thanh toán đúng số tiền (now <= expires_at)
    PENDING --> COMPLETED_OVERPAID: Thanh toán thừa tiền (Cấp VIP + Ghi sổ thừa)
    PENDING --> UNDERPAID: Thanh toán thiếu tiền (Khóa, KHÔNG cấp VIP)
    PENDING --> EXPIRED: Quá hạn 15 phút chưa nhận tiền

    EXPIRED --> SETTLEMENT_REVIEW: Tiền về muộn sau 15 phút
    SETTLEMENT_REVIEW --> COMPLETED_LATE: Phục hồi tự động (Gói còn mở bán cùng giá)
    SETTLEMENT_REVIEW --> MANUAL_REFUND: Gói cước đã đổi giá/dừng bán (Chờ hoàn tiền)

    UNDERPAID --> COMPLETED: Người dùng chuyển bù đủ số tiền
    COMPLETED --> [*]
    COMPLETED_OVERPAID --> [*]
    COMPLETED_LATE --> [*]
```

### 4.4. DDL & Cấu trúc Bảng Giao dịch Thanh toán
```sql
-- Bảng lưu vết biên nhận Webhook SePay (Durable Receipt)
CREATE TABLE webhook_receipts (
    provider VARCHAR(32) NOT NULL DEFAULT 'sepay',
    provider_transaction_id BIGINT NOT NULL, -- Khớp kiểu numeric ID thực tế của SePay
    payload_hash CHAR(64) NOT NULL,
    raw_payload JSONB NOT NULL,
    received_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (provider, provider_transaction_id)
);

-- Bảng thanh toán gắn liền với Đơn hàng
CREATE TABLE payments (
    payment_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id UUID NOT NULL REFERENCES orders(order_id),
    provider VARCHAR(32) NOT NULL DEFAULT 'sepay',
    provider_ref VARCHAR(128) NOT NULL, -- Tham chiếu ngân hàng / referenceCode
    amount_minor BIGINT NOT NULL CHECK (amount_minor >= 0),
    currency CHAR(3) NOT NULL CHECK (currency = 'VND'),
    paid_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT uq_payment_provider_ref UNIQUE (provider, provider_ref)
);

-- Sổ cái Entitlements VIP (Business Key: user_id + scope)
CREATE TABLE entitlements (
    entitlement_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL,
    scope VARCHAR(64) NOT NULL, -- Ví dụ: 'vip', 'premium_4k'
    valid_from TIMESTAMPTZ NOT NULL,
    valid_to TIMESTAMPTZ NOT NULL,
    status VARCHAR(32) NOT NULL CHECK (status IN ('active', 'expired', 'revoked')),
    version BIGINT NOT NULL DEFAULT 1,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_user_scope UNIQUE (user_id, scope),
    CONSTRAINT chk_entitlement_dates CHECK (valid_to > valid_from)
);
```

---

## 5. Bất biến Phân tán: Outbox, NATS JetStream & Inbox

### 5.1. Định nghĩa Bất biến (Effectively-Once Business Effect)
Hệ thống cam kết:
$$\text{Single Payment State Transition} \xrightarrow{\text{Outbox}} \text{At-Least-Once Delivery} \xrightarrow{\text{Inbox Deduplication}} \text{Effectively-Once Business Effect}$$

### 5.2. Thứ tự Sự kiện trên Cùng một Thực thể (Aggregate Sequencing)
Bảng `outbox_events` chứa `aggregate_id` và `aggregate_version` tăng đơn điệu. Khi worker sử dụng `FOR UPDATE SKIP LOCKED` để lấy việc, các events trên cùng 1 aggregate được xử lý tuần tự theo version:
```sql
CREATE TABLE outbox_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    aggregate_type VARCHAR(64) NOT NULL,
    aggregate_id UUID NOT NULL,
    aggregate_version BIGINT NOT NULL,
    event_type VARCHAR(128) NOT NULL,
    event_idempotency_key VARCHAR(256) NOT NULL UNIQUE,
    payload JSONB NOT NULL,
    trace_context JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    published_at TIMESTAMPTZ NULL,
    attempts INT NOT NULL DEFAULT 0,
    last_error TEXT NULL
);

-- Partial Index tối ưu hóa truy vấn hàng chưa publish
CREATE INDEX idx_outbox_unprocessed 
ON outbox_events (aggregate_id, aggregate_version ASC) 
WHERE published_at IS NULL;

-- Bảng Inbox Deduplication ở Consumer
CREATE TABLE processed_events (
    event_id UUID NOT NULL,
    consumer_name VARCHAR(64) NOT NULL,
    event_type VARCHAR(128) NOT NULL,
    processed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (event_id, consumer_name)
);
```

### 5.3. Chính sách NATS Consumer & Poison-Message DLQ
1. **Cấu hình Durable Pull Consumer:**
   - `AckPolicy`: `Explicit`
   - `AckWait`: 30 giây
   - `MaxDeliver`: 5
   - `Backoff`: Exponential backoff có jitter `[1s, 5s, 15s, 30s, 60s]`.
2. **Cơ chế Consumer-Owned DLQ Routing:**
   - Khi consumer nhận event có `delivery_count >= 5` và tiếp tục gặp lỗi không khắc phục được:
     - Consumer ghi nhận bản ghi vào bảng `dead_letter_events` của database local (chứa error stacktrace, payload, correlation ID).
     - Publish bản tin vào Dead-Letter Subject `dlq.movie.billing.entitlement.changed.v1`.
     - Thực hiện `ACK` bản tin gốc trên stream chính để tránh nghẽn hàng đợi (Zero Head-of-line blocking).
     - Bắn cảnh báo Prometheus/Slack Alert cho đội ngũ vận hành.

---

## 6. Phân hệ Phát lại & Bounded Revocation Lag HLS

### 6.1. Phân tách App Lease và CDN Credential
- **Application Session Lease:** Quản lý trong `playback_db` với thời hạn **TTL 90 giây**. Trình phát video gửi heartbeat định kỳ mỗi 30-45 giây để gia hạn lease.
- **CDN Credential (CloudFront Signed Cookies):** Gồm 3 cookies `CloudFront-Policy`, `CloudFront-Signature`, `CloudFront-Key-Pair-Id` do CloudFront tự thẩm định tại Edge.
- **Revocation Model (Bounded Revocation Lag):**
  - "FIFO Kick" thu hồi **Session Lease tức thì ở Application Layer** (`status = 'revoked'`).
  - Thiết bị bị kick sẽ không thể gia hạn heartbeat và **bị chặn cấp Signed Cookie mới**.
  - Thiết bị bị kick chỉ xem được tối đa trong khoảng **Cookie TTL còn lại (10 - 15 phút)** rồi bị CloudFront chặn 403 ở Edge. Mô hình này tối ưu 100% cache trên CDN và loại bỏ chi phí đắt đỏ của Lambda@Edge.

```mermaid
flowchart TD
    subgraph AppLayer["Application Layer (Strict Control)"]
        A[Heartbeat Request] --> B{Check Session Status}
        B -->|Active & Lease Valid| C[Gia hạn Lease +90s]
        B -->|Revoked via FIFO Kick| D[403 Forbidden: Session Terminated]
        C --> E{Cookie sắp hết hạn?}
        E -->|Yes| F[Cấp Signed Cookie mới 15 phút]
        E -->|No| G[Tiếp tục xem]
    end

    subgraph CDNLayer["CDN Edge Layer (CloudFront)"]
        H[Segment Request *.ts] --> I{Validate Cookie at Edge}
        I -->|Cookie Valid & Unexpired| J[Phát Video Segment]
        I -->|Cookie Expired| K[403 Denied at Edge]
    end

    D -.->|Chặn cấp cookie mới| F
```

---

## 7. Hạ tầng Cơ sở Dữ liệu & Ngân sách Tài nguyên

### 7.1. Cụm PostgreSQL Vận hành Ban đầu
- **Tô pô:** 1 Primary + 1 Standby (Streaming Replication, Patroni / Managed AWS RDS Aurora HA).
- **Phân tách Logic:** 5 database riêng biệt (`identity_db`, `catalog_db`, `playback_db`, `activity_db`, `payment_db`).
- **Ngân sách Connection Pool (PgBouncer Budgeting):**
  - PostgreSQL `max_connections = 200`.
  - Phân bổ qua PgBouncer (Transaction Pooling):
    * `identity-service`: max 25 connections.
    * `catalog-service`: max 30 connections.
    * `playback-service`: max 30 connections.
    * `activity-service`: max 25 connections.
    * `payment-service`: max 20 connections.
    * Dự phòng hệ thống: 70 connections.
- **Phân tách Vai trò (Role Separation):**
  * `cineverse_migrator`: Có quyền DDL (`CREATE`, `ALTER`, `DROP`), chỉ chạy trong pipeline CI/CD migration.
  * `cineverse_<service>_app`: Chỉ có quyền DML (`SELECT`, `INSERT`, `UPDATE`, `DELETE`) trên schema riêng, tuyệt đối không có quyền DDL trong runtime.

### 7.2. Chiến lược Chỉ mục Catalog Service
- Cột `server_data` lưu trữ thông tin nguồn phát (OPhim, NguonC, TMDB) dưới dạng JSONB.
- B-tree indexes cho các trường quan hệ/lọc tần suất cao (`movie_id`, `slug`, `status`, `release_year`).
- GIN index biểu thức chuyên biệt (Targeted Expression Index) cho danh sách thể loại:
  ```sql
  CREATE INDEX idx_catalog_genres ON movies USING GIN ((metadata->'genres'));
  ```

---

## 8. Cấu trúc Crate Rust & Quản trị CI/CD Workspace

### 8.1. Cấu trúc 4 Shared Crates Tối giản
1. `crates/cineverse-contracts-api`: Chứa structs DTOs (Serialize/Deserialize) khớp 1:1 với OpenAPI 3.1.1, struct `VerifiedContext` và `ProblemDetails` (RFC 9457).
2. `crates/cineverse-contracts-events`: Chứa CloudEvents 1.0 wrapper, domain event payloads (`UserCreatedV1`, `EntitlementChangedV1`), và NATS subject constants.
3. `crates/cineverse-telemetry`: Tracing subscriber, OpenTelemetry W3C tracecontext propagation, middleware `x-request-id`.
4. `crates/cineverse-core`: Chỉ chứa primitives phi nghiệp vụ: `VndAmount` (toán học số nguyên chống lỗi float), wrapper `IdempotencyKey`. Tuyệt đối cấm đưa domain/repository models vào crate này.

### 8.2. CI/CD Phụ thuộc Cargo (Dynamic Affected-Service Matrix)
Workflow GitHub Actions sử dụng công cụ phân tích đồ thị `cargo metadata` kết hợp `git diff`:
- Sửa đổi trong `backend/services/catalog-service/**` $\rightarrow$ Chỉ test và build image `catalog-service`.
- Sửa đổi trong `backend/crates/**`, root `Cargo.toml`, hoặc `Cargo.lock` $\rightarrow$ Ma trận CI tự động phát hiện các downstream crates phụ thuộc và kích hoạt build/test toàn bộ các services liên quan.
- Bổ sung `cargo-deny` chặn đứng mọi phụ thuộc chéo vi phạm kiến trúc.

---

## 9. Khả năng Phục hồi tại API Gateway (Resilience & Fault Tolerance)

```mermaid
flowchart TD
    Client[Incoming Request] --> RateLimiter{Two-Tier Rate Limiting}
    RateLimiter -->|Exceeded| R429[HTTP 429 Too Many Requests]
    RateLimiter -->|Pass| CB{Circuit Breaker & Timeout}

    CB -->|Open Circuit| Fallback{Graceful Degradation Policy}
    Fallback -->|Activity Service| FB_Act[HTTP 200 Safe Empty + PWA IndexedDB Cache]
    Fallback -->|Catalog Service| FB_Cat[HTTP 200 Stale-While-Revalidate Cache]
    Fallback -->|Identity / Payment| FB_Err[HTTP 503 Service Unavailable Problem JSON]

    CB -->|Closed / Healthy| Upstream[Forward to Downstream Microservice]
    Upstream -->|Timeout > 5s| R504[HTTP 504 Gateway Timeout]
```

### 9.1. Two-Tier Rate Limiting
- **Tier 1 (In-Memory Token Bucket via `governor`):** Chạy trong RAM của từng pod Gateway. Bảo vệ trước DDoS thô bạo với chi phí overhead 0ms.
- **Tier 2 (Distributed Sliding Window via Redis):** Áp dụng cho các routes nhạy cảm (`POST /api/v1/auth/login`, `POST /api/v1/payment/create-order`) với limit: 5 requests/giây per IP. Ngăn chặn triệt để brute force mật khẩu và spam đơn hàng xuyên các pods Gateway.

### 9.2. Per-Service Circuit Breaker & Timeout Policy (Tower Middleware)
- **Timeouts:** Áp dụng `tower::timeout::TimeoutLayer`:
  * Default downstream calls: 5.0 giây.
  * Catalog reads: 3.0 giây.
  * Payment webhooks: 10.0 giây.
- **Circuit Breaker Thresholds:**
  * Tỷ lệ lỗi $\ge 50\%$ trong cửa sổ trượt 10 giây (với tối thiểu 20 requests) $\rightarrow$ Chuyển trạng thái `OPEN`.
  * Thời gian phục hồi (Cool-off): 15-30 giây trước khi chuyển `HALF-OPEN` gửi canary traffic.
- **Graceful Degradation (Xuống cấp có kiểm soát):**
  * *`activity-service` gặp sự cố:* Gateway trả về dữ liệu rỗng kèm header `X-Degraded-Mode: true`. PWA nhận diện và lưu tạm tiến độ xem/yêu thích vào IndexedDB. **Người dùng vẫn xem được phim bình thường không gián đoạn**.
  * *`catalog-service` gặp sự cố:* Gateway phục vụ Stale-While-Revalidate Cache cho trang chủ và danh sách phim hot từ Redis.
  * *`identity` hoặc `payment` gặp sự cố:* Fast-fail ngay bằng mã `503 Service Unavailable` theo RFC 9457 để bảo vệ dữ liệu và tiền bạc, không chấp nhận degraded state.

---

## 10. Ingestion Worker & Ổn định ID Tập phim (Episode UUID Stabilization)

```mermaid
erDiagram
    movies ||--o{ episodes : "has many"
    episodes ||--o{ episode_stream_sources : "streams via"

    movies {
        uuid movie_id PK
        bigint tmdb_id UK
        string imdb_id
        string slug UK
        string title
        string poster_url
        string backdrop_url
        boolean is_vip
        string status
    }

    episodes {
        uuid episode_id PK
        uuid movie_id FK
        int episode_number
        string slug
        string title
        boolean is_vip
    }

    episode_stream_sources {
        uuid source_id PK
        uuid episode_id FK
        string provider
        string server_name
        string stream_type
        text stream_url
        boolean is_active
        timestamptz last_checked_at
    }
```

### 10.1. DDL Bảng Tập phim và Nguồn phát trực tuyến
```sql
CREATE TABLE movies (
    movie_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    legacy_mongo_id VARCHAR(24) UNIQUE NULL,
    tmdb_id BIGINT UNIQUE NULL,
    imdb_id VARCHAR(32) NULL,
    slug VARCHAR(255) NOT NULL UNIQUE,
    title VARCHAR(255) NOT NULL,
    origin_name VARCHAR(255) NULL,
    overview TEXT NULL,
    poster_url TEXT NULL,
    backdrop_url TEXT NULL,
    release_year INT NULL,
    movie_type VARCHAR(32) NOT NULL CHECK (movie_type IN ('single', 'series')),
    status VARCHAR(32) NOT NULL CHECK (status IN ('published', 'draft', 'archived')),
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    metadata JSONB NULL, -- Lưu trữ thông tin phụ mở rộng
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE episodes (
    episode_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    movie_id UUID NOT NULL REFERENCES movies(movie_id) ON DELETE CASCADE,
    episode_number INT NOT NULL, -- 0: Phim lẻ / Full, 1: Tập 1, 2: Tập 2...
    slug VARCHAR(128) NOT NULL,
    title VARCHAR(255) NOT NULL,
    duration_seconds INT NULL,
    is_vip BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_movie_episode UNIQUE (movie_id, episode_number)
);

CREATE TABLE episode_stream_sources (
    source_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    episode_id UUID NOT NULL REFERENCES episodes(episode_id) ON DELETE CASCADE,
    provider VARCHAR(32) NOT NULL, -- 'ophim', 'nguonc', 'vidsrc', 's3_cdn'
    server_name VARCHAR(64) NOT NULL, -- 'Vietsub #1', 'Thuyết Minh', 'Backup Iframe'
    stream_type VARCHAR(16) NOT NULL CHECK (stream_type IN ('m3u8', 'iframe', 'mp4')),
    stream_url TEXT NOT NULL,
    quality VARCHAR(16) NOT NULL DEFAULT 'auto',
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    last_checked_at TIMESTAMPTZ NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_episode_provider_server UNIQUE (episode_id, provider, server_name)
);
```

### 10.2. Bất biến Ổn định ID Tập phim (Episode UUID Invariant)
1. **Khóa Ngoại Bất Biến:** `episode_id` là UUID v4 sinh một lần duy nhất và **vĩnh viễn không thay đổi**.
2. **Idempotent Re-crawling:** Khi Ingestion Worker cào lại dữ liệu từ OPhim / NguonC, nó chỉ cập nhật bản ghi tại bảng `episode_stream_sources` (`stream_url`, `last_checked_at`). Khóa `episode_id` được giữ nguyên. Do đó, tiến độ xem của người dùng trong `activity-service` (`watch_progress`) và các phiên phát trong `playback-service` không bao giờ bị mồ côi hay gián đoạn.
3. **Đối soát Thứ bậc Đa Nguồn:**
   - Ưu tiên 1: Khớp theo `tmdb_id`.
   - Ưu tiên 2: Khớp theo `imdb_id`.
   - Ưu tiên 3: Khớp theo `slug` hoặc `(origin_name, release_year)`.
4. **Bảo toàn Tài sản Hình ảnh (Chống Chết Ảnh):**
   - Ingestion Worker tải poster và backdrop từ nguồn ngoài, upload trực tiếp lên private storage CDN (S3/Supabase), lưu URL CDN vĩnh viễn vào `poster_url` và `backdrop_url`.
5. **Kiểm soát Egress & SSRF Protection:**
   - Worker là CLI subcommand / background task thuộc `catalog-service` (không biến thành microservice thứ 6 theo chuẩn NAS-001).
   - HTTP client có bộ lọc chặn tuyệt đối các dải IP nội bộ private subnet (`10.40.0.0/16`, `127.0.0.1`, `169.254.169.254`).
   - Tích hợp throttle giãn cách 800ms - 1200ms giữa mỗi phim và tự động đảo domain fallback (`ophim1.com` $\leftrightarrow$ `phimapi.com`) khi gặp 429/5xx.

---

## 11. Lộ trình Di chuyển (Strangler Fig & Oplog Bounds)

```mermaid
flowchart TD
    P0["Phase 0: Catalog Pilot (Low-Side-Effect Candidate)"]
    P1["Phase 1: Identity & Transparent Argon2id Rehash"]
    P2["Phase 2: Activity & Preferences Transfer (Fix GAP-04)"]
    P3["Phase 3: Payment & Playback Coordinated Cutover"]
    P4["Phase 4: PWA Full Switch & Monolith Decommission"]

    P0 --> P1 --> P2 --> P3 --> P4
```

### Chi tiết Các Giai đoạn:
1. **Phase 0 — Catalog Service Pilot:**
   - Ứng viên thử nghiệm rủi ro tác dụng phụ thấp (Low-side-effect candidate).
   - Khởi tạo bảng `legacy_mongo_id VARCHAR(24) UNIQUE` để bảo đảm tính tương thích ánh xạ ID.
2. **Phase 1 — Identity Service:**
   - Di chuyển tài khoản người dùng sang `identity_db`.
   - **Transparent Rehash:** Khi user đăng nhập, kiểm tra mật khẩu qua bcrypt (`$2a$`, `$2b$`). Nếu khớp, tự động rehash sang Argon2id và lưu lại.
3. **Phase 2 — Activity Service:**
   - Cắt chuyển quyền sở hữu `preferences` từ Identity sang Activity, triệt tiêu lỗi dual-write (GAP-04).
4. **Phase 3 — Payment & Playback:**
   - Kích hoạt Webhook SePay byte-transparent, Transactional Outbox, và NATS JetStream.
5. **Phase 4 — Decommission:**
   - Bật PWA, tắt Gateway route cũ và ngắt kết nối MongoDB.

---

## 12. Ma trận Kiểm thử Chấp nhận & Kịch bản Thất bại

| Kịch bản Thất bại | Hành vi Hệ thống Cam kết | Bằng chứng Kiểm chứng |
| :--- | :--- | :--- |
| **100 Webhooks SePay gửi đồng thời** | Đúng 1 transaction ghi nhận đơn hàng thành công, 99 request trả về ACK 200 idempotent | Bảng `payments` chỉ có 1 row với `provider_ref`; không duplicate entitlement |
| **Crash tiến trình sau khi NATS nhận event nhưng trước khi DB đánh dấu published** | Outbox worker sau khi restart gửi lại event với cùng `event_id` | Consumer Inbox kiểm tra trùng qua bảng `processed_events` và bỏ qua |
| **NATS Broker đứt kết nối kéo dài** | Retry tối đa 5 lần theo exponential backoff $\rightarrow$ Chuyển vào DLQ subject + lưu `dead_letter_events` | Stream chính không bị nghẽn, cảnh báo kích hoạt để đối soát |
| **Thiết bị thứ 3 xem phim khi VIP tối đa 2 thiết bị** | FIFO Kick thu hồi Session Lease của thiết bị 1 ở app layer | Thiết bị 1 mất quyền gia hạn heartbeat; xem nốt tối đa theo cookie TTL (15m) rồi bị chặn |
| **Webhook trễ > 5 phút (Retry muộn SePay)** | Đánh dấu `is_delayed_webhook`, gọi REST API SePay xác thực giao dịch | Không từ chối nhầm tiền của khách, chỉ hạch toán khi API SePay xác nhận có tiền |
| **Activity Service sập đột ngột** | Gateway kích hoạt Circuit Breaker, trả fallback rỗng, PWA cache IndexedDB | Trình duyệt xem phim vẫn chạy mượt mà, không bị gián đoạn video |
| **DDoS đăng nhập vét cạn mật khẩu** | Redis Sliding-Window Rate Limiter chặn 429 sau 5 req/s per IP | Database Identity không bị nghẽn CPU vì tính toán hash Argon2id |
| **Crawler cào lại toàn bộ kho phim** | `episodes` giữ nguyên `episode_id`, chỉ upsert `episode_stream_sources` | Tiến độ xem của người dùng không bị reset hay đứt gãy |

---

## 13. Hồ sơ Triển khai & Kiểm chứng Thực tế Phase 0 (Live Homeserver Record)
> Xem chi tiết đầy đủ nhật ký kỹ thuật tại: [PHASE_0_PILOT_EXECUTION_LOG.md](file:///home/pro/Downloads/MOVIE/ARCHITECT-CHECK/architecture/PHASE_0_PILOT_EXECUTION_LOG.md)

### 13.1. Thông số Môi trường Homeserver
- **Host & Network:** `tducn@homeserver` (IP Tailscale: `100.80.6.17`, Linux 6.8.0 Ubuntu 24.04).
- **PostgreSQL Cluster:** Docker container `cineverse-payment-db` (Postgres 16 Alpine, mạng `cineverse-core-data-net`).
- **Database & Role riêng biệt (NAS-001):** 
  - Database: `cineverse_catalog`
  - Role: `catalog_admin` (chỉ có quyền hạn trên schema `cineverse_catalog`, không truy cập `cineverse_payment` hay `cineverse_identity`).
- **Schema Migrations Applied:** `20261114000001_create_catalog_schema.sql` (`movies`, `episodes`, `episode_stream_sources`, `outbox_events`).

### 13.2. Kết quả Di chuyển Dữ liệu (ETL Normalization)
- **Script:** [etl_populate_catalog_db.py](file:///home/pro/Downloads/MOVIE/ARCHITECT-CHECK/scripts/etl_populate_catalog_db.py)
- **Số lượng bản ghi chuẩn hóa:**
  - `movies`: **42 phim** (bao gồm `slug`, `title`, `overview`, `metadata` JSONB chứa genres/actors/directors).
  - `episodes`: **247 tập phim** (UUID v5 xác định theo không gian tên `cineverse.ep.{movie_id}.{ep_number}`).
  - `episode_stream_sources`: **871 luồng phát** (tách bạch độc lập m3u8 và iframe embed).

### 13.3. Đo đạc Tài nguyên Container (Production Rust Binary)
- **Binary kích thước:** `7.5 MB` (bản release stripped, biên dịch với `rustls-tls` thuần Rust, zero OpenSSL C dependency).
- **Docker Image:** `cineverse-catalog-service:v2` (dung lượng nén `36.8 MB`).
- **Thực tế kiểm tra `docker stats`:**
  - **RAM sử dụng:** `2.418 MiB / 128 MiB` (chỉ chiếm **1.89%** quota cấp phát).
  - **CPU sử dụng:** `0.00%` ở trạng thái idle/serving.
  - **PIDs:** 9 threads.

### 13.4. Kiểm thử Cắt chuyển Luồng (Strangler Fig Validation)
- **Định tuyến Gateway:** `api-gateway:8090` chuyển `CATALOG_SERVICE_URL: "http://catalog-service:8081"`.
- **Smoke Tests Kết quả:**
  - `GET http://127.0.0.1:8081/healthz` $\rightarrow$ `HTTP 200 OK`
  - `GET http://127.0.0.1:8090/api/movies?page=1&limit=2` $\rightarrow$ `HTTP 200` (`total: 25`, paginated movies)
  - `GET http://127.0.0.1:8090/api/movies/search?q=Than` $\rightarrow$ `HTTP 200` (`total: 3`)
  - `GET http://127.0.0.1:8090/api/movies/genres` $\rightarrow$ `HTTP 200` (`genres: 7`)
  - `GET http://127.0.0.1:8090/api/movies/muc-than-ky` $\rightarrow$ `HTTP 200` (full movie detail & public episodes)
  - `GET http://127.0.0.1:8081/internal/movies/muc-than-ky/source` $\rightarrow$ `HTTP 200` (5 streaming servers with m3u8/embed URLs for Playback Service)
  - `GET http://127.0.0.1:5000/` (Web App Consumer) $\rightarrow$ `HTTP 200`, render HTML trực tiếp kho phim Mục Thần Ký không lỗi.
  - `GET http://127.0.0.1:5000/movies/muc-than-ky` $\rightarrow$ `HTTP 200`, player giao diện nạp server mượt mà.
