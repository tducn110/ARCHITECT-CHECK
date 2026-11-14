# Current → Target và đường đi tới demo Rust

Baseline source: `587e77ecfc456e260f1f24e1c1e29c7f0a405873`. Các finding dưới đây là phân tích source [A]; đường khai thác/ảnh hưởng dự kiến là suy luận [C]. Chưa chạy stack microservices hoặc gọi provider live trong lần modeling này.

## Chênh lệch có bằng chứng

| ID | Source/owner | Quan sát [A] | Hệ quả / việc phải làm khi migrate [C/D] |
|---|---|---|---|
| GAP-01 | `services/api-gateway/src/middleware/authMiddleware.js#authenticate` | Chỉ verify JWT, không gọi `validateSession`; không xóa x-user-* do caller gửi khi optional auth thiếu/sai token | Target INT-01 phải xác thực session/revocation; scrub client context trước khi gắn trusted context |
| GAP-02 | `services/catalog-service/src/server.js`, `routes/catalogRoutes.js`, `controllers/catalogController.js#getInternalMovieSource` | Router được mount nhiều prefix; internal source handler không kiểm service identity; response chứa nguồn phát đầy đủ | Suy luận: đường `/api/movies/internal/:id/source` có thể đi qua proxy public rồi tới internal source alias. Phải kiểm tra ingress thực và dùng allowlist, internal service auth; chưa claim đã reproduce trên network |
| GAP-03 | `services/identity-service/src/controllers/identityController.js#validateSession` | Chỉ từ chối mismatch nếu cả token sessionId và activeSessionId đều có giá trị | Token cũ có thể không bị từ chối chỉ vì activeSessionId đã thành null; cần điều kiện active/non-revoked độc lập và negative test |
| GAP-04 | Identity `postOnboarding` và Activity `updatePreferences` | Hai writer/store đều có preferences + age; rules khác nhau | Target Activity là owner; backfill có đối chiếu, chuyển writer/reader cùng contract, giữ rollback; không gộp dữ liệu theo last-write đoán mò |
| GAP-05 | `services/identity-service/src/events/paymentConsumer.js` | JSON.parse; cộng durationDays mỗi lần; không eventId dedupe; nack không requeue; không cấu hình DLX tại consumer | Consumer replay có thể gia hạn lặp; target dùng entitlement state/version, unique receipt, explicit dead-letter topology và test duplicate/reordered event |
| GAP-06 | `docs/architecture/EVENTS.md`, `SECURITY_GATES.md` | Mô tả outbox, HMAC, retry, idempotency; implementation tương ứng không có đầy đủ | Các phát biểu tài liệu là yêu cầu đích, không phải proof của behavior hiện tại |
| GAP-07 | `controllers/paymentController.js#sepayWebhook` | API key chỉ kiểm khi có env; cập nhật order rồi user riêng; không transaction/unique provider receipt | Chọn và xác minh provider contract thật; atomic receipt/payment/entitlement/outbox; test concurrent duplicate và crash giữa các bước |
| GAP-08 | `services/api-gateway/src/server.js` và `deploy/docker-compose.yml` | Có target payment-service nhưng không có implementation; chưa có Playback service | Demo microservices đầy đủ còn thiếu Billing/Playback; schema presence không thay thế runnable services |
| GAP-09 | Legacy routes `upgrade-vip`, `toggle-vip`, `simulate-success`; Gateway block hai đường | Các endpoint mutation legacy vẫn tồn tại; Gateway không phải entrypoint của toàn bộ EJS app | Public deployment phải kiểm actual ingress; không suy ra tất cả đường nâng VIP đều bị chặn. Sandbox payment phải là môi trường/demo adapter rõ ràng |
| GAP-10 | `services/catalog-service/...#togglePublish` | Toggle boolean, không expectedVersion; `createMovie` nhận trực tiếp req.body | Target ADM-01 dùng desired status + optimistic version + allowlisted DTO; retry không đảo trạng thái lần nữa |
| GAP-11 | Catalog models và legacy player | Episode nằm trong array bằng name/slug; link HLS/iframe từ nguồn ngoài; chưa có episode UUID hoặc URL signer | Backfill stable episode mapping; chỉ phát demo clip có quyền sử dụng và source được kiểm soát; không hứa signed URL bảo vệ external iframe |
| GAP-12 | Activity `recordProgress` | Upsert theo userId/movieId; currentTime/duration; không clientEventId/expectedVersion | Target ACT-01 theo user/episode, chống duplicate và stale write; migration ID/time mapping cần test |
| GAP-13 | Source inventory | Không tìm thấy Research/Reward, coupon ledger, analytics ingestion/cohort dashboard hoặc native application | Các module này mang PROPOSED; admin dashboard legacy không tương đương Analytics Dashboard trong brief |
| GAP-14 | `app.js`, `server.js`, `views/`, legacy controllers | Web render trực tiếp bằng EJS và truy model; chưa gọi API v1 của Rust | Có Rust service chưa đủ để UI dùng nó. Phải có bước chuyển UI/BFF sang contract mới và test qua browser |
| GAP-15 | Dockerfiles service | `npm install --omit=dev`, không có service lockfile; source là Node.js | Contract này không tự đổi image/build sang Rust. Khi port cần Cargo.lock, image build, readiness và graceful shutdown tương ứng |
| GAP-16 | Tests/README | Root `npm test` chỉ `tests/*.test.js`; G3 suite nằm trong thư mục con và ghi DB/container | Không dùng 46 root tests để chứng minh microservices/contract/native/production. Test G3 cần môi trường disposable riêng |

## Tương thích và các quyết định cần giữ

- **Storage:** current là MongoDB + consumer RabbitMQ và PostgreSQL infrastructure khai báo. Target là PostgreSQL/Neo4j/MongoDB/ClickHouse và NATS JetStream. Không dual-write hoặc đổi bus trong im lặng; cần adapter, mapping, backfill và cutover riêng.
- **IDs:** user ObjectId → UUID qua mapping rõ ràng; movie giữ opaque ID; episode UUID sinh từ Catalog rồi giữ stable qua provider mapping. Không biến TMDB ID và ObjectId thành cùng namespace. API v1 mới không được giả vờ wire-compatible với các path unversioned đang có.
- **Preferences:** Activity sở hữu bản gốc; Identity chỉ giữ account/auth. Với age dữ liệu cũ, không xóa hoặc sửa giá trị ngoài rule nếu chưa có migration policy.
- **Entitlements:** Billing sở hữu; Playback yêu cầu quyết định. `Identity.isVip` cũ là compatibility projection, không đủ để cho phép phát premium.
- **Rewards:** 5 loại trong brief: registration, interview, contribution, bug report, beta. Ledger gắn evidence/cause và rule unique. RES-02 trong gói này đặc tả luồng survey submission; các trigger khác qua reward_causes cần handler/consumer riêng trước khi tuyên bố 5 loại đã chạy.
- **Provider contract:** BILL-03 mô tả normalized payment fact sau adapter. Wire format và chữ ký provider còn `PENDING_PROVIDER_SELECTION`; không coi security scheme placeholder là tài liệu chính thức của SePay.
- **Native:** chỉ có schema và auth binding thiết kế; chưa có ứng dụng native. Web mutation phải có CSRF/Origin enforcement; JSON Schema không thay thế authorization/business rules.

## Triển khai theo milestone sản phẩm

Các milestone là kế hoạch [D], chưa phải work đã hoàn thành. Giữ hướng backend Rust mà bạn đã chọn; hoàn thành từng đường trải nghiệm từ browser tới persistence rồi mới mở rộng số service.

| Milestone | Đầu ra review được | Điều kiện kiểm chứng |
|---|---|---|
| M0 — Contract baseline | Bộ artifact hiện tại + source inventory + gap list | Schema/ref/fixture/spec/drift check pass; user review semantics |
| M1 — Movie demo chạy được | Web xem danh sách/chi tiết, demo clip ổn định, empty/error/recovery; Rust Catalog/Activity API đầu tiên | Browser gọi đúng API Rust; dữ liệu lưu thật trong DB demo riêng; reload còn state; không dựa provider live không ổn định |
| M2 — Identity và UI integration | Rust register/login/logout, trusted context, single-device, onboarding; EJS view bridge trong giai đoạn chuyển tiếp hoặc Rust SSR view được port rõ ràng | Session revoke, invalid user/context, CSRF và role negative tests; mapping data có rollback; không hai writer auth |
| M3 — Playback/VIP | Rust Playback orchestration, signer có khả năng kiểm soát asset, Billing sandbox | End-to-end play/pause/resume + entitlement expire/revoke; không user tự cấp premium |
| M4 — Research & Rewards | Feedback/consent, interview completion, ledger/coupon self-view/redeem; rule cho 5 loại có evidence | Duplicate cause không cấp hai lần; user A không đọc reward B; feedback tiêu cực vẫn đủ điều kiện theo cùng rule |
| M5 — Analytics/public demo | Event ingestion, consumer, dashboard usage và D1; public URL cùng revision | Dataset có nguồn, consent, không PII/raw note; ACK/lag hiển thị đúng; retention mẫu số bằng 0 trả null |
| M6 — Chọn extraction | Tách process/module và bổ sung graph/warehouse/cache theo nhu cầu đã kiểm chứng | Trace và dependency failure tests; load test có workload/latency/RAM thực; không suy đoán tăng tốc chỉ do Rust |

Rust deployment có thể bắt đầu bằng ít process với module owner rõ ràng; nếu giữ microservices ngay thì từng service vẫn phải đáp ứng cùng flow contract. Không có benchmark chứng minh chuyển Rust sẽ tăng throughput hoặc giảm RAM cho workload repo này.

Demo acceptance tối thiểu đi theo một người dùng: đăng ký → onboarding → tìm phim → xem/tiếp tục xem → favorite → gửi feedback → nhận/redeem coupon → analyst xem event aggregate. Phần interview và rule cho bug/beta/contribution cần màn hình/role và evidence tương ứng, không tạo participant hoặc insight giả để lấp dữ liệu dashboard.
