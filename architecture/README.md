# Movie Platform — Data Flow & Contract Modeling

Bộ này chuyển brief thành artifact có thể đọc, kiểm tra tự động và dùng khi triển khai backend Rust. Mục tiêu sản phẩm vẫn là có web demo: Movie Platform → trải nghiệm thật → feedback/phỏng vấn/reward → analytics → cải tiến.

Nguồn chuẩn cho **hiện trạng** là source tại `587e77ecfc456e260f1f24e1c1e29c7f0a405873` và inventory bên dưới. `package-lock.json` có diff cập nhật bảo mật từ công việc trước và được giữ nguyên trong lần bổ sung contract. Những file contract mới là **thiết kế đích**, chưa phải handler Rust đang chạy. Việc tạo tài liệu này không migrate dữ liệu hoặc thay runtime hiện tại.

## Đọc từ đâu

| Cần xem | Artifact |
|---|---|
| 82 khai báo route, 200 path sau mount/alias, 8 proxy, 12 model, 70 function controller | [Current source inventory](flows/current-source.json) |
| 90 flow HTTP/proxy hiện tại, input/output quan sát được và nguồn | [Current Flow Registry](flows/current-flow-registry.yaml) |
| 29 browser call/form/media boundary và 10 provider HTTP callsite tìm thấy tĩnh | [Current external boundaries](flows/current-external-boundaries.yaml) |
| 35 flow đích với đủ 20 cột, auth/error/retry/test | [Target Flow Registry](flows/flow-registry.yaml) |
| 288 mục field và 4 field trusted authentication context | [Field Lineage](flows/field-lineage.yaml) |
| Module, database và writer owner | [Module registry](ownership/module-registry.yaml), [Database ownership](ownership/database-ownership.yaml) |
| Sequence toàn kiến trúc qua vòng đời demo | [Architecture sequence](diagrams/architecture-sequence.mmd) |
| Hợp đồng HTTP của 8 module | [OpenAPI files](../contracts/http/) |
| 7 event và hợp đồng publish/consume | [AsyncAPI](../contracts/events/platform.asyncapi.yaml) |
| RabbitMQ đang có trong source | [Current RabbitMQ](../contracts/events/current-rabbitmq.yaml) |
| Kiểu dữ liệu/index hiện tại và storage đích | Current inventory `storage`; [Storage proposals](../contracts/storage/) |
| Xung đột, phần thiếu và thứ tự làm demo/Rust | [Gap & migration plan](GAPS-AND-MIGRATION.md) |
| Requirement → output → check → trạng thái | [Verification matrix](VERIFICATION.md) |

Các registry lớn được serialize dưới dạng JSON trong file `.yaml`: JSON là tập con của YAML 1.2. Cách này giữ dữ liệu máy đọc được, diff ổn định và chạy compatibility gate bằng thư viện chuẩn. Không đổi tùy ý sang cú pháp YAML khác nếu chưa cập nhật compatibility checker. Schema JSON không dùng URL mạng để resolve reference; domain `.invalid` chỉ làm namespace, không phải deployment.

## Ý nghĩa của một flow

`Nguồn → Schema In → Function → Business Rules → State Owner → Persistence/Side Effect → Schema Out → Consumer`.

Schema In HTTP bao gồm `headers`, `path`, `query`, `body`; OpenAPI trình bày chúng ở đúng vị trí wire. Authentication là security scheme và trusted context riêng. Schema Out là DTO trả ra; persistence dictionary mô tả dữ liệu lưu thực tế. Ví dụ: `password` đầu vào → hash trong `credentials.password_hash` → không có password/hash trong response.

Field `userId` của người đang gọi được lấy từ Identity đã kiểm tra session, rồi đưa vào domain command. Trường `sessionId` của auth session khác `sessionId` của playback session. `verified.v1.json` mô tả context này; x-user headers do client gửi không có giá trị xác thực.

Luồng hiện tại được đánh dấu `SOURCE_OBSERVED`: có bằng chứng source, không đồng nghĩa đã kiểm tra request thực tế. `current-source.json` giữ nguyên alias theo file/router/path và không gộp các endpoint trùng tên giữa deployment. Collector dùng AST đọc source và nạp **model definition** mà không mở Mongo connection. Các route động, implicit HEAD/OPTIONS, static assets, cron và browser event không được tính vào 200 path. Proxy được inventory riêng.

## Contract đích và trạng thái

| Nhóm | Flow ID | Vai trò |
|---|---|---|
| Identity | ID-01, ID-02, ID-03, ID-04 | Đăng ký, đăng nhập, đăng xuất, profile hiện tại |
| Onboarding | ID-05 | Lưu preferences vào Activity; giữ ID từ taxonomy ban đầu để truy vết |
| Authorization | AZ-01, INT-02 | Subject/action/resource và policy version |
| Catalog | CAT-01, CAT-02, CAT-03, ADM-01 | Tìm/danh sách, chi tiết, import, publish có version |
| Playback | PLAY-01 | Cấp session/URL phát sau khi kiểm tra quyền |
| Activity | ACT-01, ACT-02, ACT-03, ACT-04 | Progress, thêm favorite, đọc progress, xóa favorite |
| Billing | BILL-01, BILL-02, BILL-03 | Gói cước, tạo order, kết quả provider |
| Research & Rewards | RES-01 … RES-05 | Feedback, cấp reward, interview, đổi coupon, đọc ledger |
| Analytics | AN-01, AN-02 | Thu nhận event có consent, dashboard aggregate |
| Internal boundaries | INT-01 … INT-10 | Session check, policy, entitlement, asset, signer, adapter, publish và consume |

Tất cả 35 flow đích mang `PROPOSED`, `runtime_enforced: false`. Schema/fixture pass chỉ xác minh contract artifact. Để một flow được xem là verified ở implementation cần test handler thực, auth negative case, DB constraint, provider và event consumer tương ứng. Chưa có native app hoặc Rust implementation được tạo bởi bộ này.

## PLAY-01: ví dụ xuyên suốt

Entry: `POST /api/v1/playback/sessions`; input body yêu cầu `episodeId` UUID, `deviceId`, `preferredQuality`. Gateway xác thực session qua INT-01; Playback dùng trusted subject để kiểm tra INT-02/INT-03, lấy asset qua INT-04 và ký URL qua INT-05. [PLAY-01 sequence](diagrams/data-flow.mmd); [sequence toàn architecture](diagrams/architecture-sequence.mmd).

Storage Adapter chỉ ký media origin mà nền tảng kiểm soát. Iframe/HLS bên thứ ba chưa có khả năng đó phải trả `CONTENT_UNAVAILABLE` hoặc dùng một contract provider khác có ghi rõ giới hạn. Chất lượng yêu cầu không phải bảo đảm có nguồn 4K.

Sinh session ID trước; ký URL thành công rồi validate response; sau đó commit session + outbox + kết quả idempotency trong cùng transaction. Nếu DB fail, không trả success hoặc phát started event. TTL URL phải không dài hơn hạn session/entitlement. Không log URL chứa token. Trong phạm vi thiết kế, Redis là cache tùy chọn, PostgreSQL là source of truth của session.

Ví dụ field lineage: request `episodeId` → `CreatePlaybackSessionCommand.episodeId` → `playback_sessions.episode_id`; verified subject → `command.userId` → `playback_sessions.user_id`; generated playback ID → DB → response `sessionId`. Full mapping gồm type, bắt buộc, nguồn, owner, đích lưu và consumer ở registry field.

## HTTP, event và lỗi

OpenAPI khóa ở **3.1.1**, AsyncAPI ở **3.0.0**, JSON Schema **2020-12**, CloudEvents envelope **1.0**. Đây là phiên bản được chọn và đã có validator chạy trong bộ check; không tuyên bố là phiên bản mới nhất hoặc code generator Rust đã tương thích. Nguồn: [OpenAPI 3.1.1](https://spec.openapis.org/oas/v3.1.1.html), [AsyncAPI 3.0.0](https://www.asyncapi.com/docs/reference/specification/v3.0.0), [JSON Schema validation](https://json-schema.org/draft/2020-12/json-schema-validation), [CloudEvents 1.0.2](https://github.com/cloudevents/spec/blob/v1.0.2/cloudevents/spec.md).

Web đăng nhập dùng cookie HttpOnly/Secure và kiểm tra CSRF/Origin ở mutations; response cookie không chứa accessToken. Native dùng bearer và response có token; runtime còn phải kiểm tra issuer/audience/algorithm/expiry/session revocation. Internal endpoint chỉ nhận service identity, không publish qua Gateway.

Error dùng [`application/problem+json` theo RFC 9457](https://www.rfc-editor.org/rfc/rfc9457.html) với extension `code`, `requestId`. Mapping đích: INVALID_INPUT 400, UNAUTHENTICATED 401, ACCESS_DENIED 403, SUBSCRIPTION_REQUIRED 402, CONTENT_UNAVAILABLE 404, CONFLICT 409, PROVIDER_UNAVAILABLE 503, INTERNAL_ERROR 500. Không đưa stack, credential hoặc private source vào `detail`. Error response phải được validate như success response.

INT-08/09 kết thúc ở **durable broker publish ACK**. AN-01 trả 202 sau ACK của JetStream; chưa chứng minh ClickHouse đã có dữ liệu. INT-10 kết thúc sau insert và consumer ACK. CloudEvent giữ `id` và `source` khi retry. Transactional outbox, consumer dedupe, backoff giới hạn và dead-letter stream là yêu cầu đích, chưa có runtime implementation. ClickHouse ReplacingMergeTree dedupe dần; dashboard phải query theo event ID/FINAL, không dùng raw row count làm bằng chứng exactly-once.

Nguồn cho delivery/persistence semantics: [NATS JetStream](https://docs.nats.io/concepts/jetstream), [consumer acknowledgement](https://docs.nats.io/learn/jetstream/pull-consumers), [ClickHouse ReplacingMergeTree](https://clickhouse.com/docs/reference/engines/table-engines/mergetree-family/replacingmergetree).

`retentionD1` được định nghĩa theo cohort ngày hoạt động đầu tiên đã quan sát, UTC: số subject quay lại ngày kế tiếp / số subject trong cohort đủ thời gian quan sát. Nếu mẫu số bằng 0 trả null. Metric này chưa phải retention theo ngày đăng ký. Subject analytics là pseudonym phía server; không lấy tùy ý từ client và không thu password/token/ghi chú phỏng vấn.

## Chạy check

```bash
npm ci --ignore-scripts
python3 -m venv /tmp/cineverse-contract-venv
/tmp/cineverse-contract-venv/bin/pip install -r tests/contracts/requirements.txt
/tmp/cineverse-contract-venv/bin/python -m unittest discover -s tests/contracts -p 'test_*.py' -v
npm install --prefix /tmp/cineverse-contract-tools --no-audit --no-fund --ignore-scripts @asyncapi/parser@3.6.6
NODE_PATH=/tmp/cineverse-contract-tools/node_modules node scripts/check-asyncapi.cjs
/tmp/cineverse-contract-venv/bin/python scripts/check-contract-compatibility.py --base HEAD
```

Các lệnh này kiểm artifact và model definition; không chạy test G3 hiện có vì suite đó tạo user/phim, nâng quyền qua Docker và ghi database. `npm ci` có thể làm dirty các file `node_modules` đang bị track trong repository gốc; không commit generated dependencies cùng bộ contract.

CI mới trong `.github/workflows/contracts.yml` thực hiện schema validation, fixture dương/âm, route inventory drift, field reference coverage, OpenAPI/AsyncAPI spec và structural compatibility với base commit. Checker compatibility thận trọng với field/type/enum/required/constraint/owner/auth changes, nhưng không chứng minh tương đương business logic. Lần bootstrap chưa có contract trên base sẽ báo không có baseline so sánh. Khi đổi breaking contract cần giữ version cũ, thêm version mới và mô tả consumer migration.

Các check không mở app trên `localhost:5000`, không xác minh public deployment, playback browser, provider live, SQL/Neo4j/ClickHouse constraints hoặc chấp thuận của người dùng. [Verification matrix](VERIFICATION.md) ghi ranh giới bằng chứng cụ thể.
