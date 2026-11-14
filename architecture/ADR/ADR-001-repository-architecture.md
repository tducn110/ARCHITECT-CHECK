# ADR-001: Kiến Trúc Monorepo, Cargo Workspace và Shared Platform SDK

## 1. Trạng thái
**ĐÃ CHẤP THUẬN (ACCEPTED)** — Ngày: 14/11/2026

## 2. Ngữ cảnh
CineVerse v2 chuyển đổi từ kiến trúc Monolith (Node.js/MongoDB) sang hệ thống Microservices đa ngôn ngữ (Polyglot: Node.js cho BFF/Gateway và Rust Axum cho Backend Core Services). Việc phân tán mã nguồn thành nhiều repo độc lập quá sớm sẽ làm tăng chi phí quản lý hợp đồng (contract drift), phức tạp hóa quy trình CI/CD và gây khó khăn trong việc chia sẻ thư viện dùng chung giữa các ngôn ngữ.

## 3. Quyết định
1. **Mô hình Monorepo:** Toàn bộ hệ thống đặt chung trong một Git repository duy nhất:
   - `services/`: Chứa các service Node.js legacy và transitional BFF/Gateway.
   - `backend/`: Chứa Cargo Workspace cho toàn bộ Rust services và shared crates.
   - `packages/`: Chứa các Platform SDK nội bộ cho Node.js (`cineverse-auth-sdk`, `cineverse-context-sdk`).
   - `contracts/`: Chứa schema hợp đồng chuẩn hóa (OpenAPI 3.1.1, AsyncAPI 3.0, JSON Schemas).
   - `architecture/`: Chứa Blueprint, ADRs, và sơ đồ luồng dữ liệu.
2. **Cargo Workspace:** Sử dụng root `backend/Cargo.toml` quản lý dependencies tập trung và các shared crates:
   - `cineverse-core`: Kiểu dữ liệu miền (VndAmount, IdempotencyKey, Pagination).
   - `cineverse-contracts-api`: DTO, Problem Details (RFC 9457).
   - `cineverse-contracts-events`: CloudEvents envelope.
   - `cineverse-telemetry`: OpenTelemetry và structured logging.
3. **Loại bỏ Track node_modules:** Triệt để untrack toàn bộ thư mục `node_modules` khỏi Git và enforce trong `.gitignore`.

## 4. Hệ quả & Đánh đổi
- **Thuận lợi:** Đảm bảo tính nguyên tử khi thay đổi contract ( nguyên tử atomic commits giữa API producer và consumer); tái sử dụng tooling CI/CD tập trung.
- **Thách thức:** Cần cấu hình CI thông minh (dùng dependency graph và `cargo metadata`) để chỉ build lại các service bị ảnh hưởng khi shared crates thay đổi.
