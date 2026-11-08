# CineVerse v2: Gate G3 Contracts & Domain Specifications

## 1. Catalog Service Specification
- **Database:** `cineverse_catalog` (MongoDB)
- **Role & Credentials:** `catalog_user` / `catalog_secure_password`
- **Port:** Internal `5002` (mạng `core-data-net` & `core-api-net`)
- **Entities:** `movies`, `genres`, `ingestion_jobs`

### Quy tắc xuất bản & Bảo vệ nguồn phát (CAT-01 -> CAT-04)
1. **Quy tắc xuất bản:**
   - Mọi truy vấn công khai (List, Search, Detail, Genres) bắt buộc phải lọc `{ isPublished: true, isDeleted: false }`.
   - Phim có `isPublished: false` hoặc `isDeleted: true` chỉ được truy cập bởi Admin (`x-user-role === 'admin'`). Người dùng vãng lai hoặc hội viên thường gọi vào sẽ nhận `404 Not Found`.
2. **Quy tắc bảo mật nguồn phát (CAT-04):**
   - API công khai `GET /api/movies/:id` chỉ trả về danh sách tập (`name`, `slug`, `filename`) nhưng **loại bỏ hoàn toàn các đường link nhạy cảm** (`link_m3u8`, `link_embed`).
   - Nguồn phát thực tế sẽ do **Playback Service** kiểm tra quyền VIP và cấp phát qua streaming token/signed URL tại Gate G4.

---

## 2. User Activity Service Specification
- **Database:** `cineverse_activity` (MongoDB)
- **Role & Credentials:** `activity_user` / `activity_secure_password`
- **Port:** Internal `5003` (mạng `core-data-net` & `core-api-net`)
- **Entities:** `favorites`, `watch_histories`, `user_preferences`

### Quy tắc Định danh & Sở hữu Dữ liệu (ACT-01 -> ACT-03)
1. **Kiểm tra sở hữu tuyệt đối (Ownership Enforcement - ACT-01):**
   - Mọi request yêu thích / lịch sử xem đều lấy `userId` từ header `x-user-id` do Gateway đã xác thực và đính kèm.
   - User A tuyệt đối không thể đọc, cập nhật hoặc xóa lịch sử / phim yêu thích của User B.
2. **Chuẩn hóa `movieId` (Canonical Movie Identifier - ACT-02, ACT-03):**
   - Hỗ trợ lưu trữ cả định dạng Mongo `ObjectId` dạng chuỗi và TMDB `numericId` dưới dạng chuẩn `canonicalMovieId` (String) kết hợp `tmdbId` (Number nếu có).
   - Dữ liệu phim được phi chuẩn hóa (denormalized) có chủ đích: lưu lại `title`, `posterUrl`, `voteAverage` tại thời điểm thêm vào danh sách để User Activity không cần query chéo sang Catalog DB.
3. **Không truy cập chéo Database (NET-01):**
   - User Activity Service chỉ kết nối với database `cineverse_activity`.
   - Mọi truy cập vào `cineverse_catalog` bằng tài khoản `activity_user` đều bị MongoDB phân quyền từ chối (`MongoServerError: not authorized on cineverse_catalog`).

---

## 3. Điều chỉnh Identity Service & Trạng thái VIP (SEC-Review)
- **Trường `User.isVip` trong Identity Service:**
  - Được đánh dấu `@deprecated (legacy compatibility only)`.
  - Identity Service **không sở hữu logic quyết định quyền xem phim VIP**.
  - Quyền xem phim (Entitlement) sẽ do **Playback Service** sở hữu và kiểm tra tại Gate G4.
