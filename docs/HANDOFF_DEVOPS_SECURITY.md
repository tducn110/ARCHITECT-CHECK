# CineVerse v2 — Cẩm Nang Vận Hành DevOps, Security & Disaster Recovery

> **Phiên bản:** v2.0-Production-Hardened  
> **Cập nhật:** 14/11/2026  
> **Tài liệu tham chiếu:** [CineVerse v2 Master Architectural Blueprint](file:///home/pro/.gemini/antigravity-cli/brain/b1a9e224-4afb-4b96-9001-74d6b142bf0c/CineVerse_v2_Master_Architectural_Blueprint.md)

---

## 1. Tổng quan Kiến trúc Vận hành (High-Altitude Topology)

Hệ thống CineVerse v2 đã hoàn tất chuyển đổi toàn bộ Core Monolith sang **5 Microservices bằng Rust** (Axum, SQLx) và **Edge BFF Gateway bằng Node.js**, vận hành theo mô hình Zero-Trust và chuẩn bảo mật **CIS Docker Benchmark Level 2**.

```mermaid
flowchart TD
    subgraph Public_Internet["Mạng Internet Công Cộng & Tailscale"]
        Client["Browser / Mobile Client"]
        TS["Tailscale Funnel (HTTPS:443)"]
    end

    subgraph Host_Edge["Homeserver Host Edge"]
        Nginx["Host Nginx Reverse Proxy (Port 7680 / 80)"]
    end

    subgraph Ingress_Network["Mạng Loopback 127.0.0.1 (Cách ly Ingress)"]
        WebApp["cineverse-web-app (Port 5000)"]
        Gateway["cineverse-api-gateway (Port 8090)"]
    end

    subgraph Internal_Docker_Networks["Mạng Nội Bộ Docker (Internal Isolated Subnets)"]
        subgraph Core_Net["core-api-net & core-data-net"]
            Catalog["catalog-service (Rust :8081)"]
            Identity["identity-service (Rust :5001)"]
            Activity["user-activity-service (Rust :5003)"]
            Playback["playback-service (Rust :5004)"]
        end

        subgraph Payment_Net["payment-api-net & payment-data-net"]
            Payment["payment-service (Rust :5005)"]
        end

        subgraph Event_Net["event-net"]
            RabbitMQ["cineverse-rabbitmq (:5672)"]
        end

        subgraph Data_Storage["Storage Tier"]
            Postgres["cineverse-payment-db (PostgreSQL 16)"]
        end
    end

    subgraph Backup_Cloud["Google Drive Cloud Storage"]
        GDrive[("gdrive:Backups/CineVerse (GPG AES-256)")]
    end

    Client --> TS
    TS --> Nginx
    Nginx --> WebApp
    Nginx --> Gateway

    WebApp --> Gateway
    Gateway --> Catalog
    Gateway --> Identity
    Gateway --> Activity
    Gateway --> Playback
    Gateway --> Payment

    Playback -.-> Catalog
    Playback -.-> Payment

    Catalog --> Postgres
    Identity --> Postgres
    Activity --> Postgres
    Payment --> Postgres
    Playback --> Postgres

    Payment --> RabbitMQ
    Playback --> RabbitMQ

    Postgres -. Daily Encrypted Backup .-> GDrive
```

---

## 2. Danh mục Dịch vụ, Cổng & Cơ chế Bảo vệ

| Container Name | Công nghệ | Cổng Host | Network Subnets | Cơ chế Bảo mật CIS Level 2 |
| :--- | :--- | :--- | :--- | :--- |
| `cineverse-web-app` | Node.js 22 | `127.0.0.1:5000` | `core-api-net` | `cap_drop: ALL`, `no-new-privileges`, `tmpfs: /tmp` |
| `cineverse-api-gateway` | Node.js 22 | `127.0.0.1:8090` | `core-api-net`, `payment-api-net` | `cap_drop: ALL`, `no-new-privileges`, `tmpfs: /tmp` |
| `cineverse-catalog-service` | Rust (Axum) | `127.0.0.1:8081` | `core-data-net`, `core-api-net` | `read_only`, `cap_drop: ALL`, `user: 10001`, `tmpfs: /tmp` |
| `cineverse-identity-service` | Rust (Axum) | `127.0.0.1:5001` | `core-data-net`, `core-api-net` | `read_only`, `cap_drop: ALL`, `user: 10001`, `tmpfs: /tmp` |
| `cineverse-user-activity-service` | Rust (Axum) | `127.0.0.1:5003` | `core-data-net`, `core-api-net` | `read_only`, `cap_drop: ALL`, `user: 10001`, `tmpfs: /tmp` |
| `cineverse-playback-service` | Rust (Axum) | `127.0.0.1:5004` | `core-data-net`, `core-api-net`, `payment-api-net` | `read_only`, `cap_drop: ALL`, `user: 10001`, `tmpfs: /tmp` |
| `cineverse-payment-service` | Rust (Axum) | Không mở cổng | `payment-data-net`, `payment-api-net`, `event-net` | `read_only`, `cap_drop: ALL`, `user: 10001`, `tmpfs: /tmp` |
| `cineverse-payment-db` | PostgreSQL 16 | Không mở cổng | `payment-data-net`, `core-data-net` (Internal) | RBAC DDL/DML, Log rotation, Connection pool limits |
| `cineverse-rabbitmq` | RabbitMQ 3.13 | `127.0.0.1:15672` | `event-net` (Internal) | Management UI loopback-only |

> [!IMPORTANT]
> **Toàn bộ cổng Ingress đều khóa vào Loopback (`127.0.0.1`).** Tuyệt đối không bao giờ đổi thành `0.0.0.0` trong `deploy/docker-compose.yml`. Mọi truy cập từ bên ngoài bắt buộc phải đi qua Nginx Reverse Proxy / Tailscale để được gắn Security Headers và Rate Limiting.

---

## 3. Phân quyền Database: Tách biệt DDL vs DML (Least Privilege)

Để ngăn chặn triệt để nguy cơ SQL Injection làm sập hoặc xóa bảng dữ liệu (`DROP TABLE`, `ALTER TABLE`), mỗi microservice có 2 vai trò riêng biệt:

1. **Owner / Migration Role (`*_admin`):**
   - Chỉ dùng khi chạy migrations hoặc CI/CD pipeline.
   - Sở hữu Schema và Tables.
2. **Runtime Application Role (`*_app`):**
   - Dùng cho connection pool của microservice khi vận hành.
   - **Chỉ có quyền:** `SELECT`, `INSERT`, `UPDATE`, `DELETE` trên bảng và `USAGE, SELECT` trên sequences.
   - **Bị cấm hoàn toàn:** `DROP`, `ALTER`, `TRUNCATE`, `CREATE`.

### Danh sách Database & Credentials

| Microservice | Database Name | Migration Owner (DDL) | Runtime App Role (DML) |
| :--- | :--- | :--- | :--- |
| **Catalog** | `cineverse_catalog` | `catalog_admin` | `catalog_app` |
| **Identity** | `cineverse_identity` | `identity_admin` | `identity_app` |
| **Activity** | `cineverse_activity` | `activity_admin` | `activity_app` |
| **Payment** | `cineverse_payment` | `payment_admin` | `payment_app` |
| **Playback** | `cineverse_playback` | `playback_admin` | `playback_app` |

### SOP: Cách chạy Migration khi có bảng mới mà không bị lỗi Permission

Khi lập trình viên thêm migration mới (ví dụ bảng `user_devices`), hãy làm theo 2 bước đơn giản:

```bash
# Bước 1: Chạy migration bằng user admin sở hữu database
# Ví dụ chạy cho identity-service:
DATABASE_URL="postgres://identity_admin:identity_secure_password@127.0.0.1:5432/cineverse_identity" \
  sqlx migrate run --source backend/services/identity-service/migrations

# Bước 2: TỰ ĐỘNG KHÔNG CẦN LÀM GÌ THÊM!
# Vì hệ thống đã cấu hình:
# ALTER DEFAULT PRIVILEGES FOR ROLE identity_admin IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO identity_app;
# Nên mọi bảng mới do identity_admin tạo ra sẽ TỰ ĐỘNG cấp quyền DML cho identity_app!
```

> [!TIP]
> Nếu bạn muốn kiểm tra hoặc thiết lập lại toàn bộ phân quyền cho 5 database, chỉ cần chạy một lệnh duy nhất:
> ```bash
> bash scripts/setup-db-rbac.sh
> ```

---

## 4. Quản lý Bí mật (Secrets Management) & Quy trình Xoay vòng Khóa

Toàn bộ bí mật thực tế của môi trường Production được tách rời khỏi git và lưu tại:
- **Đường dẫn trên Host:** `/etc/cineverse/.env.production`
- **Quyền hạn bắt buộc:** `chmod 600` (chỉ user sở hữu có quyền đọc/ghi).
- **File mẫu trên repo:** `.env.production.example`

### Quy trình Xoay vòng Khóa (Secret Rotation SOP)

#### 1. Xoay vòng JWT Secret (Không gián đoạn người dùng)
1. Mở `/etc/cineverse/.env.production`.
2. Tạo khóa mới 32 bytes ngẫu nhiên: `openssl rand -hex 32`.
3. Cập nhật `JWT_SECRET=<new_key>`.
4. Khởi động lại Gateway và Auth:
   ```bash
   cd /home/tducn/projects/active/cineverse-v2
   docker compose --env-file /etc/cineverse/.env.production -f deploy/docker-compose.yml up -d identity-service api-gateway web-app
   ```

#### 2. Xoay vòng Password Database Microservice
1. Đổi mật khẩu trong PostgreSQL:
   ```bash
   docker exec cineverse-payment-db psql -U payment_admin -d postgres -c "ALTER ROLE playback_app WITH PASSWORD '<new_password>';"
   ```
2. Cập nhật URL trong `/etc/cineverse/.env.production`:
   ```bash
   PLAYBACK_DATABASE_URL=postgres://playback_app:<new_password>@payment-postgres:5432/cineverse_playback
   ```
3. Khởi động lại service tương ứng:
   ```bash
   docker compose --env-file /etc/cineverse/.env.production -f deploy/docker-compose.yml up -d playback-service
   ```

---

## 5. Sao lưu Tự động & Khôi phục Thảm họa (Backup & Disaster Recovery)

Hệ thống được trang bị kịch bản sao lưu mã hóa tự động lên **Google Drive** với các đặc tính:
- Mã hóa đối xứng **GPG AES-256**.
- Dump riêng biệt từng microservice database + Dump toàn bộ cluster.
- **Zero Local Retention:** Dữ liệu tạm tại `/tmp` được `shred` và xóa ngay lập tức sau khi upload.
- **Vòng đời 14 ngày:** Tự động dọn dẹp các bản backup quá 14 ngày trên Google Drive.
- **Lịch Cron:** Chạy tự động vào lúc **02:00 sáng mỗi ngày**.

### Lệnh chạy Backup thủ công
```bash
/home/tducn/projects/active/cineverse-v2/scripts/backup_to_gdrive.sh
```

### Quy trình Khôi phục Thảm họa (Restore Runbook)

Khi cần khôi phục dữ liệu từ Google Drive, sử dụng công cụ `restore_from_gdrive.sh`:

#### 1. Xem danh sách các bản backup hiện có trên Google Drive
```bash
./scripts/restore_from_gdrive.sh --list
```
*Kết quả mẫu:*
```
>>> Available CineVerse backups in Google Drive (gdrive:Backups/CineVerse):
20261114_081010/
```

#### 2. Khôi phục một Database cụ thể (Ví dụ: `cineverse_catalog`)
```bash
./scripts/restore_from_gdrive.sh --db cineverse_catalog --timestamp 20261114_081010
```
*Hệ thống sẽ tự động:*
1. Tải bản backup đã mã hóa `cineverse_catalog_20261114_081010.sql.gz.gpg` từ Google Drive về thư mục tạm an toàn (`chmod 700`).
2. Giải mã bằng GPG AES-256.
3. Yêu cầu xác nhận từ quản trị viên.
4. Nạp lại dữ liệu vào database `cineverse_catalog`.
5. Xóa sạch file tạm.

#### 3. Khôi phục Toàn bộ Hệ thống (Full Cluster Restore)
```bash
./scripts/restore_from_gdrive.sh --cluster --timestamp 20261114_081010
```

---

## 6. Sổ tay Vận hành Thường nhật (Day-to-Day Operations)

### Lệnh Điều khiển Hệ thống

```bash
# 1. Khởi động hoặc cập nhật toàn bộ stack
docker compose --env-file /etc/cineverse/.env.production -f deploy/docker-compose.yml up -d

# 2. Xem trạng thái và kiểm tra sức khỏe các container
docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}'

# 3. Xem log thời gian thực của một service cụ thể
docker logs -f --tail 100 cineverse-playback-service

# 4. Khởi động lại một service cụ thể
docker compose --env-file /etc/cineverse/.env.production -f deploy/docker-compose.yml restart payment-service
```

### Bộ Kiểm thử Tự động (Verification Suites)

Trước khi commit mã nguồn hoặc sau khi thay đổi cấu hình hạ tầng, chạy 3 bộ kiểm thử chuẩn:

```bash
# 1. Kiểm tra 4 cổng kiểm soát chất lượng (Contracts, Node tests, Rust tests, DevSecOps Audit)
bash scripts/verify-deploy-gates.sh

# 2. Kiểm tra cô lập mạng, chặn rò rỉ subnet và định tuyến Reverse Proxy
bash scripts/verify-network-checks.sh

# 3. Kiểm thử tích hợp E2E toàn diện 5 luồng nghiệp vụ thực tế qua API Gateway
bash scripts/verify-e2e-full-flow.sh http://127.0.0.1:8090
```

---

## 7. Xử lý Sự cố Thường gặp (Troubleshooting FAQ)

### Q1: Container báo lỗi `Read-only file system`?
- **Nguyên nhân:** Dịch vụ Rust đang chạy ở chế độ CIS Level 2 (`read_only: true`), không được phép ghi file vào thư mục gốc `/app`.
- **Cách khắc phục:** Ứng dụng phải ghi các file tạm (logs, socket tạm) vào thư mục `/tmp` (đã được cấp `tmpfs: 64MB`). Không ghi vào thư mục chứa mã nguồn.

### Q2: Service không kết nối được Database (`password authentication failed for user "*_app"`)?
- **Cách khắc phục:** Chạy `bash scripts/setup-db-rbac.sh` để tái đồng bộ mật khẩu và quyền hạn giữa PostgreSQL và file `/etc/cineverse/.env.production`.

### Q3: Muốn deploy độc lập trên VPS khác không dùng Nginx có sẵn?
- **Cách khắc phục:** Sử dụng file `deploy/Caddyfile` đi kèm repo. Chỉ cần chạy:
  ```bash
  caddy run --config deploy/Caddyfile
  ```
  Caddy sẽ tự động cấp chứng chỉ SSL Let's Encrypt và kích hoạt đầy đủ Security Headers.

---

## 8. Ma Trận Phạm Vi Kiến Trúc (Scope Matrix: v2 Implemented vs v3 Backlog)

Để đảm bảo tính minh bạch giữa các bên liên quan và đội ngũ phát triển, bảng dưới đây phân định ranh giới rõ ràng giữa các thành phần đã hoàn tất ở **v2 (Production Baseline)** và các hợp đồng định hướng cho **v3 (Future Roadmap)**:

| Thành phần / Dịch vụ | Ngôn ngữ / Công nghệ | Contract Tham chiếu | Trạng thái Nghiệm thu | Mô tả Phạm vi |
| :--- | :--- | :--- | :--- | :--- |
| **Identity Service** | Rust (Axum, SQLx) | `identity.openapi.yaml` | **✅ v2 PRODUCTION** | Đăng ký, đăng nhập Argon2id, Single Active Session (SAS), JWT, Ed25519 Context. |
| **Catalog Service** | Rust (Axum, SQLx) | `catalog.openapi.yaml` | **✅ v2 PRODUCTION** | Danh mục phim, chi tiết, quản trị xuất bản (ADM-01), tra cứu tập phim (INT-04). |
| **User Activity Service** | Rust (Axum, SQLx) | `activity.openapi.yaml` | **✅ v2 PRODUCTION** | Tiến độ xem phim (Optimistic locking), danh sách yêu thích, tuỳ biến giao diện. |
| **Payment Service** | Rust (Axum, SQLx) | `billing.openapi.yaml` | **✅ v2 PRODUCTION** | Gói cước VIP, tạo đơn hàng VietQR, xử lý SePay Webhook (HMAC), cấp phát quyền VIP. |
| **Playback Service** | Rust (Axum, SQLx) | `playback.openapi.yaml` | **✅ v2 PRODUCTION** | Phân quyền phiên xem, xác thực cấp phép VIP, ký manifest và token phát video. |
| **API Gateway (BFF)** | Node.js 22 | Reverse Proxy Core | **✅ v2 PRODUCTION** | Định tuyến Ingress, rate limiting, kiểm tra JWT, bóc tách x-user-id và Ed25519. |
| **Database Tier** | PostgreSQL 16 Alpine | 5 Logical DBs | **✅ v2 PRODUCTION** | Cách ly 5 database, phân quyền RBAC DDL vs DML, sao lưu mã hóa Google Drive. |
| *Payment Vendor Adapter* | TBD | `billing.openapi.yaml` (`INT-06`) | **⏳ v3 BACKLOG** | Tích hợp cổng thanh toán trực tiếp qua SDK ngân hàng quốc tế (Stripe/PayPal). |
| *Provider Normalizer* | TBD | `catalog.openapi.yaml` (`INT-07`) | **⏳ v3 BACKLOG** | Chuẩn hóa dữ liệu nguồn phim thô từ các đối tác cung cấp nội dung bên thứ 3. |
| *Analytics Service* | TBD | `analytics.openapi.yaml` | **⏳ v3 BACKLOG** | Thu thập sự kiện hành vi người dùng, ingest vào ClickHouse/Kafka phân tích dữ liệu lớn. |
| *Fine-grained Authorization* | TBD | `authorization.openapi.yaml` | **⏳ v3 BACKLOG** | Động cơ phân quyền RBAC/ABAC nâng cao dựa trên Open Policy Agent (OPA) / Casbin. |
| *Research & Survey Service* | TBD | `research.openapi.yaml` | **⏳ v3 BACKLOG** | Khảo sát người dùng trải nghiệm, trả thưởng coupon và phỏng vấn trực tiếp. |

