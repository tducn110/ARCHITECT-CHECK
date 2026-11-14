# Requirement → Output → Evidence → Status

Ngày kiểm tra: 2026-11-09 (Asia/Ho_Chi_Minh). Baseline: `587e77ecfc456e260f1f24e1c1e29c7f0a405873`. Các con số trong báo cáo là phạm vi source/artifact, không phải tỷ lệ sản phẩm hoàn thành.

Kết quả thực chạy local: **14 nhóm unittest PASS**, bao gồm **78 positive examples**, **330 required-field removal cases** và các negative case về format, unknown fields, token transport, analytics whitelist, event envelope. **8 OpenAPI document** qua `openapi-spec-validator`; AsyncAPI qua `@asyncapi/parser@3.6.6`; source snapshot khớp 82 declaration/200 path expansion/12 model. Sau khi bổ sung case compatibility enum/closed-response, nhóm test compatibility được chạy riêng và PASS. `git diff --check` PASS. Python toolchain chạy trong venv tạm, Node AsyncAPI tooling cài ở thư mục tạm ngoài repo; không thay dependency của ứng dụng trong lần này.

Compatibility check với `HEAD` trả **BOOTSTRAP** vì commit gốc chưa có contract schemas; đây không phải bằng chứng tương thích ngược với API legacy. GitHub Actions chưa chạy; các test implementation/DB/provider/browser bên dưới chưa chạy.

| Requirement | Output | Check | Trạng thái / giới hạn |
|---|---|---|---|
| Inventory source hiện có trước thiết kế | current-source.json; current-flow-registry.yaml; current-external-boundaries.yaml | AST route/mount/proxy scan; 29 browser/form/media + 10 provider callsite; controller lexical scan; Mongoose schema paths/indexes; source SHA256 drift | SOURCE_OBSERVED; không query DB; chưa chạy từng URL; dynamic runtime traffic chưa inventory đầy đủ |
| 20 cột bắt buộc cho flow | 90 current boundary record; 35 target flow record | test_flow_completeness; giữ alias/effective path theo từng deployment | Artifact checked; current required-fields có branch semantics phải đọc source |
| Input/output/persistence phân biệt | Request/response schema bundle; current model dictionary; proposed SQL/graph/Mongo/warehouse files | Metaschema validation + field refs + review ownership | Structure checked; SQL/Neo4j/ClickHouse constraints chưa thực thi |
| Toàn bộ ID API/internal trong brief | 17 primary + 10 internal + 8 supplemental = 35 flow | Registry/schema/example/OpenAPI parity | PROPOSED; chưa implement handler Rust |
| Web/Native/Admin boundary | OpenAPI security scheme; trusted context schema; module registry | Cookie/bearer shape negative tests; no client userId in PLAY-01 | Artifact checked; actual CSRF/service identity/session revocation chưa enforce |
| HTTP contracts 8 module | 8 OpenAPI 3.1.1 documents; 32 operations | Official OpenAPI spec validator with local references | Spec checked; generator/Rust handlers chưa kiểm |
| Event contracts | 7 CloudEvents schema; AsyncAPI 3.0; current RabbitMQ snapshot | AsyncAPI parser; producer/consumer data schema equality; required envelope negative cases | Artifact checked; bus/outbox/consumer runtime chưa chạy |
| Field-level lineage | 288 API field entries + 4 trusted-context fields | Coverage of schema fields; every field reference resolves | Design mapping; chưa trace dữ liệu người dùng thật |
| PLAY-01 chi tiết | request/response schema; field dictionary; sequence; storage proposal | Invalid/missing UUID, URI, time, quality, duplicated qualities, forged subject cases | Contract examples checked; player/asset signer/session lifecycle chưa chạy |
| Reward không phụ thuộc feedback tích cực | Research flow rules; unique cause ledger; SQL proposal | Design review + acceptance cases bên dưới | Chưa có Research implementation hoặc participant result |
| CI chống contract drift | contracts.yml; inspect-contract-source.cjs; compatibility checker | Local invocation and synthetic breaking changes | Local checks verified; GitHub Actions chưa chạy vì chưa push |
| Không nhầm ACK với hoàn thành nghiệp vụ | INT-08/09 publish ACK; AN-01 202; INT-10 consumer ACK | Registry/sequence/event review | Design checked; fault injection/crash recovery chưa chạy |
| Giữ scope và dữ liệu cũ | Chỉ thêm modeling/tooling/docs + cache ignore | Git status/diff review; không app import hoặc DB writes trong checks | Không migrate Rust/runtime/database; package-lock diff cũ giữ nguyên |

## Acceptance cần chạy khi triển khai

Các case sau là **DESIGNED, NOT EXECUTED**. Chúng khác fixture/schema test đã chạy: cần implementation, database/provider/broker hoặc browser thực.

| Case | Flow | Assertion cần có |
|---|---|---|
| IMPL-ID-01 | ID-01 | Normalize email; parallel duplicate register chỉ tạo một account; chỉ hash được lưu; không password/hash trong response/log |
| IMPL-ID-02 | ID-02/03, INT-01 | Session bị revoke/null/blocked/expired hoặc replaced đều từ chối; cookie không có JSON token, native token đúng audience/issuer |
| IMPL-AZ-01 | AZ-01/INT-02 | Fake x-user-role/x-user-id, unknown resource và policy timeout không cho phép thao tác |
| IMPL-CAT-01 | CAT-01/02 | Hidden/deleted không xuất hiện ở list/search/detail; public DTO không chứa stream URL/sourceRef |
| IMPL-CAT-02 | CAT-03/INT-07 | Provider thiếu title/episode mapping bị quarantine; không fabricate data; retry giữ stable movie/episode IDs |
| IMPL-ADM-01 | ADM-01 | Concurrent stale expectedVersion trả 409; retry cùng desired status không toggle ngược; actor audit đúng |
| IMPL-PLAY-01 | PLAY-01 | Thiếu field bị từ chối trước business; premium denied không tạo success session/event |
| IMPL-PLAY-02 | PLAY-01/INT-05 | Signer fail không commit started session; output expiry không vượt entitlement/URL expiry; asset không kiểm soát bị từ chối |
| IMPL-PLAY-03 | PLAY-01 | DB commit fail sau sign không trả success; duplicate idempotency key không tạo hai session/event |
| IMPL-ACT-01 | ACT-01 | User B không dùng playback session của A; repeated clientEventId không tăng version; stale expectedVersion 409; seek hợp lệ không bị cấm chỉ vì position giảm |
| IMPL-ACT-02 | ACT-02/03/04, ID-05 | Self-only read/write; favorite unique; preferences chỉ một writer sau cutover |
| IMPL-BILL-01 | BILL-02/INT-06 | Client price bị bỏ qua; duplicate key khác payload 409; provider timeout reconcile trước retry |
| IMPL-BILL-02 | BILL-03/INT-09 | Verify raw provider request; reject forged/replayed payload; concurrent duplicate receipt không cấp entitlement hai lần |
| IMPL-BILL-03 | BILL-03 | Inject crash giữa receipt/order/payment/entitlement/outbox: transaction không để partial state |
| IMPL-RES-01 | RES-01/02 | Survey version/question type/consent được kiểm; positive và negative feedback cùng eligibility; duplicate cause chỉ một ledger entry |
| IMPL-RES-02 | RES-03/04/05 | Interview có consent/researcher; coupon thuộc đúng user; concurrent redemption chỉ một lần; expired coupon bị từ chối |
| IMPL-RES-03 | Reward causes | 5 trigger registration/interview/contribution/bug/beta cần evidence riêng; approval workflow không tạo outcome giả |
| IMPL-AN-01 | AN-01/INT-10 | Before broker ACK không trả accepted; broker ACK không được đánh dấu persisted; redelivery không làm tăng aggregate |
| IMPL-AN-02 | AN-02 | Query dedupe eventId; D1 dùng cohort UTC ngày hoạt động đầu đã quan sát; empty denominator null; không lộ PII |
| IMPL-EVENT-01 | INT-08/09/10 | Same event source+id khi replay; stale entitlement version không overwrite mới; retry exhausted tới durable dead-letter |
| IMPL-UI-01 | Movie + Research + Analytics | Browser flow đầy đủ, reload có persistence, error/empty/loading/recovery; dùng demo data gắn nhãn, không gán kết quả người dùng thật |

Không tự gắn ACCEPTED: cần user/owner review contract và xác nhận điều kiện demo. Việc check artifact pass không thay thế acceptance các case trên.
