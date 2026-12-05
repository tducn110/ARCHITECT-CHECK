//! # Catalog Admin API
//!
//! CRUD phim cho trang `/admin/movies` (thay cho Mongo `movies`). Body nhận/trả theo hình dạng document v1
//! (`title`, `slug`, `danh_sach_server`, ...) để form admin và `utils/adminValidation.js` giữ nguyên.
//! Gateway chỉ chuyển tiếp `/api/admin/movies` cho role admin; service kiểm lại `x-user-role`.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/admin/movies", get(list_movies).post(create_movie))
        .route("/admin/movies/stats", get(stats))
        .route("/admin/movies/{id}", get(get_movie).put(update_movie))
        .with_state(pool)
}

/// UUID ổn định theo khóa; `scripts/catalog-import-sql.cjs` dùng cùng thuật toán (v5, NAMESPACE_OID)
pub fn stable_id(key: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, key.as_bytes())
}

fn forbidden_unless_admin(headers: &HeaderMap) -> Option<Response> {
    let role = headers.get("x-user-role").and_then(|h| h.to_str().ok()).unwrap_or("");
    (role != "admin").then(|| {
        (StatusCode::FORBIDDEN, Json(json!({ "success": false, "message": "Yêu cầu quyền quản trị viên." }))).into_response()
    })
}

fn db_error(e: sqlx::Error) -> Response {
    if let sqlx::Error::Database(db) = &e {
        if db.is_unique_violation() {
            return (StatusCode::CONFLICT, Json(json!({ "success": false, "code": "SLUG_TAKEN", "message": "Slug này đã tồn tại. Hãy chọn slug khác." }))).into_response();
        }
    }
    tracing::error!(error = %e, "catalog admin query failed");
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "success": false, "message": "Lỗi cơ sở dữ liệu." }))).into_response()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "success": false, "message": "Không tìm thấy phim." }))).into_response()
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    #[serde(rename = "type")]
    movie_type: Option<String>,
    state: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

fn summary_json(r: &sqlx::postgres::PgRow) -> Value {
    let meta: Option<Value> = r.get("metadata");
    json!({
        "_id": r.get::<Uuid, _>("movie_id").to_string(),
        "title": r.get::<String, _>("title"),
        "slug": r.get::<String, _>("slug"),
        "year": r.get::<Option<i32>, _>("release_year"),
        "type": meta.as_ref().and_then(|m| m.get("legacy_type")).cloned().unwrap_or_else(|| json!(r.get::<String, _>("movie_type"))),
        "isVip": r.get::<bool, _>("is_vip"),
        "isPublished": r.get::<String, _>("status") == "published",
        "poster_url": r.get::<Option<String>, _>("poster_url").unwrap_or_default(),
        "createdAt": r.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
    })
}

async fn list_movies(State(pool): State<PgPool>, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let page = q.page.unwrap_or(1).max(1);
    let pattern = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
    });
    let movie_type = q.movie_type.as_deref().filter(|t| !t.is_empty());
    let state = q.state.as_deref().filter(|s| ["published", "hidden", "vip"].contains(s));
    let filter = "status <> 'archived'
        AND ($1::text IS NULL OR title ILIKE $1 OR slug ILIKE $1)
        AND ($2::text IS NULL OR COALESCE(metadata->>'legacy_type', movie_type) = $2)
        AND ($3::text IS NULL OR ($3 = 'published' AND status = 'published') OR ($3 = 'hidden' AND status = 'draft') OR ($3 = 'vip' AND is_vip))";
    let rows = sqlx::query(&format!(
        "SELECT movie_id, title, slug, release_year, movie_type, status, is_vip, poster_url, metadata, created_at
         FROM movies WHERE {filter} ORDER BY created_at DESC, movie_id DESC LIMIT $4 OFFSET $5"
    ))
    .bind(&pattern).bind(movie_type).bind(state).bind(limit).bind((page - 1) * limit)
    .fetch_all(&pool)
    .await;
    let total = sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM movies WHERE {filter}"))
        .bind(&pattern).bind(movie_type).bind(state)
        .fetch_one(&pool)
        .await;
    match (rows, total) {
        (Ok(rows), Ok(total)) => Json(json!({
            "success": true, "items": rows.iter().map(summary_json).collect::<Vec<_>>(), "total": total, "page": page, "limit": limit
        })).into_response(),
        (Err(e), _) | (_, Err(e)) => db_error(e),
    }
}

async fn stats(State(pool): State<PgPool>, headers: HeaderMap) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let counts = sqlx::query(
        "SELECT COUNT(*) FILTER (WHERE status <> 'archived') AS total, COUNT(*) FILTER (WHERE status = 'published') AS published FROM movies",
    )
    .fetch_one(&pool)
    .await;
    let recent = sqlx::query(
        "SELECT movie_id, title, slug, release_year, movie_type, status, is_vip, poster_url, metadata, created_at
         FROM movies WHERE status <> 'archived' ORDER BY created_at DESC LIMIT 5",
    )
    .fetch_all(&pool)
    .await;
    match (counts, recent) {
        (Ok(c), Ok(recent)) => Json(json!({
            "success": true,
            "total": c.get::<i64, _>("total"),
            "published": c.get::<i64, _>("published"),
            "recent": recent.iter().map(summary_json).collect::<Vec<_>>()
        })).into_response(),
        (Err(e), _) | (_, Err(e)) => db_error(e),
    }
}

async fn get_movie(State(pool): State<PgPool>, headers: HeaderMap, Path(id): Path<Uuid>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    match load_movie(&pool, id).await {
        Ok(Some(m)) => Json(json!({ "success": true, "movie": m })).into_response(),
        Ok(None) => not_found(),
        Err(e) => db_error(e),
    }
}

/// Đọc phim kèm toàn bộ nguồn phát (có link) theo hình dạng document v1 cho form admin
async fn load_movie(pool: &PgPool, id: Uuid) -> Result<Option<Value>, sqlx::Error> {
    let Some(m) = sqlx::query(
        "SELECT movie_id, slug, title, origin_name, overview, poster_url, backdrop_url, release_year, status, is_vip, metadata, updated_at
         FROM movies WHERE movie_id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let sources = sqlx::query(
        "SELECT e.slug, e.title, e.episode_number, s.server_name, s.stream_type, s.stream_url
         FROM episodes e JOIN episode_stream_sources s ON s.episode_id = e.episode_id
         WHERE e.movie_id = $1 ORDER BY s.server_name, s.stream_type, e.episode_number",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    // Nhóm theo (loại, server) giống movieInput: mỗi nhóm là một server trong form
    let mut groups: Vec<(String, String, Vec<Value>)> = Vec::new();
    for s in &sources {
        let kind = if s.get::<String, _>("stream_type") == "m3u8" { "m3u8" } else { "iframe" };
        let server: String = s.get("server_name");
        let url: String = s.get("stream_url");
        let pos = match groups.iter().position(|(k, n, _)| k == kind && *n == server) {
            Some(p) => p,
            None => {
                groups.push((kind.to_string(), server.clone(), Vec::new()));
                groups.len() - 1
            }
        };
        groups[pos].2.push(json!({
            "name": s.get::<String, _>("title"),
            "slug": s.get::<String, _>("slug"),
            "link_m3u8": if kind == "m3u8" { url.clone() } else { String::new() },
            "link_embed": if kind == "iframe" { url } else { String::new() },
        }));
    }
    let meta: Value = m.get::<Option<Value>, _>("metadata").unwrap_or_else(|| json!({}));
    let field = |k: &str, d: Value| meta.get(k).filter(|v| !v.is_null()).cloned().unwrap_or(d);
    Ok(Some(json!({
        "_id": id.to_string(),
        "revision": m.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
        "title": m.get::<String, _>("title"),
        "slug": m.get::<String, _>("slug"),
        "origin_name": m.get::<Option<String>, _>("origin_name").unwrap_or_default(),
        "overview": m.get::<Option<String>, _>("overview").unwrap_or_default(),
        "poster_url": m.get::<Option<String>, _>("poster_url").unwrap_or_default(),
        "backdrop_url": m.get::<Option<String>, _>("backdrop_url").unwrap_or_default(),
        "year": m.get::<Option<i32>, _>("release_year"),
        "type": field("legacy_type", json!("single")),
        "status": field("legacy_status", json!("completed")),
        "trailer_url": field("trailer_url", json!("")),
        "time": field("time", json!("")),
        "quality": field("quality", json!("HD")),
        "lang": field("lang", json!("Vietsub")),
        "episode_current": field("episode_current", json!("")),
        "episode_total": field("episode_total", json!("")),
        "actor": field("actor", json!([])),
        "director": field("director", json!([])),
        "genres": field("genres", json!([])),
        "countries": field("countries", json!([])),
        "isVip": m.get::<bool, _>("is_vip"),
        "isPublished": m.get::<String, _>("status") == "published",
        "danh_sach_server": groups.into_iter().map(|(kind, name, data)| json!({
            "server_name": name, "server_type": kind, "server_data": data
        })).collect::<Vec<_>>(),
    })))
}

/// Body đã được web kiểm tra bằng `utils/adminValidation.js#movieInput`; service kiểm lại các ràng buộc lưu trữ
#[derive(Deserialize)]
pub struct MovieInput {
    title: String,
    slug: String,
    #[serde(default)]
    origin_name: String,
    #[serde(default)]
    overview: String,
    year: Option<i32>,
    #[serde(rename = "type")]
    legacy_type: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    poster_url: String,
    #[serde(default)]
    backdrop_url: String,
    #[serde(default)]
    trailer_url: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    quality: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    episode_current: String,
    #[serde(default)]
    episode_total: String,
    #[serde(default)]
    actor: Vec<String>,
    #[serde(default)]
    director: Vec<String>,
    #[serde(default)]
    genres: Vec<Value>,
    #[serde(default)]
    countries: Vec<Value>,
    #[serde(rename = "isVip", default)]
    is_vip: bool,
    #[serde(rename = "isPublished", default)]
    is_published: bool,
    #[serde(default)]
    danh_sach_server: Vec<ServerGroup>,
    /// Optimistic concurrency cho update: `revision` lấy từ GET
    #[serde(default)]
    revision: Option<String>,
}

#[derive(Deserialize)]
struct ServerGroup {
    server_name: String,
    server_type: String,
    #[serde(default)]
    server_data: Vec<EpisodeLink>,
}

#[derive(Deserialize)]
struct EpisodeLink {
    name: String,
    slug: String,
    #[serde(default)]
    link_m3u8: String,
    #[serde(default)]
    link_embed: String,
}

fn opt(s: &str) -> Option<&str> {
    Some(s).filter(|v| !v.is_empty())
}

async fn create_movie(State(pool): State<PgPool>, headers: HeaderMap, Json(input): Json<MovieInput>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    save(&pool, Uuid::new_v4(), input, true).await
}

async fn update_movie(State(pool): State<PgPool>, headers: HeaderMap, Path(id): Path<Uuid>, Json(input): Json<MovieInput>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    save(&pool, id, input, false).await
}

async fn save(pool: &PgPool, id: Uuid, input: MovieInput, create: bool) -> Response {
    if input.title.trim().is_empty() || input.slug.trim().is_empty() || input.title.len() > 255 || input.slug.len() > 255 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "message": "Tiêu đề và slug là bắt buộc (tối đa 255 ký tự)." }))).into_response();
    }
    match save_tx(pool, id, &input, create).await {
        Ok(true) => match load_movie(pool, id).await {
            Ok(Some(m)) => (if create { StatusCode::CREATED } else { StatusCode::OK }, Json(json!({ "success": true, "movie": m }))).into_response(),
            Ok(None) => not_found(),
            Err(e) => db_error(e),
        },
        Ok(false) if create => db_error(sqlx::Error::RowNotFound),
        Ok(false) => (StatusCode::CONFLICT, Json(json!({
            "success": false, "code": "REVISION_CONFLICT", "message": "Phim vừa bị thay đổi. Hãy mở lại trang để tránh ghi đè."
        }))).into_response(),
        Err(e) => db_error(e),
    }
}

/// Trả về false khi update không khớp revision (hoặc phim không tồn tại)
async fn save_tx(pool: &PgPool, id: Uuid, m: &MovieInput, create: bool) -> Result<bool, sqlx::Error> {
    let metadata = json!({
        "genres": m.genres, "countries": m.countries, "actor": m.actor, "director": m.director,
        "legacy_type": m.legacy_type, "legacy_status": m.status, "episode_current": m.episode_current,
        "episode_total": m.episode_total, "quality": m.quality, "lang": m.lang, "time": m.time, "trailer_url": m.trailer_url,
    });
    let movie_type = if m.legacy_type == "single" { "single" } else { "series" };
    let status = if m.is_published { "published" } else { "draft" };
    let mut tx = pool.begin().await?;
    let affected = if create {
        sqlx::query(
            "INSERT INTO movies (movie_id, slug, title, origin_name, overview, poster_url, backdrop_url, release_year, movie_type, status, is_vip, metadata)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id).bind(&m.slug).bind(&m.title).bind(opt(&m.origin_name)).bind(opt(&m.overview)).bind(opt(&m.poster_url))
        .bind(opt(&m.backdrop_url)).bind(m.year).bind(movie_type).bind(status).bind(m.is_vip).bind(&metadata)
        .execute(&mut *tx)
        .await?
        .rows_affected()
    } else {
        // metadata gộp (||) để giữ các trường không có trên form như rating, view_count, top10_rank
        sqlx::query(
            "UPDATE movies SET slug = $2, title = $3, origin_name = $4, overview = $5, poster_url = $6, backdrop_url = $7,
                    release_year = $8, movie_type = $9, status = $10, is_vip = $11,
                    metadata = COALESCE(metadata, '{}'::jsonb) || $12, updated_at = NOW()
             WHERE movie_id = $1 AND ($13::timestamptz IS NULL OR updated_at = $13::timestamptz)",
        )
        .bind(id).bind(&m.slug).bind(&m.title).bind(opt(&m.origin_name)).bind(opt(&m.overview)).bind(opt(&m.poster_url))
        .bind(opt(&m.backdrop_url)).bind(m.year).bind(movie_type).bind(status).bind(m.is_vip).bind(&metadata)
        .bind(m.revision.as_deref().filter(|r| !r.is_empty()))
        .execute(&mut *tx)
        .await?
        .rows_affected()
    };
    if affected == 0 {
        return Ok(false);
    }

    // Tập giữ id ổn định theo (phim, slug tập) để lịch sử xem ở user-activity không bị mồ côi
    let mut kept: Vec<Uuid> = Vec::new();
    for group in &m.danh_sach_server {
        for ep in &group.server_data {
            let ep_id = stable_id(&format!("episode:{}:{}", id, ep.slug));
            if !kept.contains(&ep_id) {
                kept.push(ep_id);
                sqlx::query(
                    "INSERT INTO episodes (episode_id, movie_id, episode_number, slug, title, is_vip) VALUES ($1, $2, $3, $4, $5, $6)
                     ON CONFLICT (episode_id) DO UPDATE SET episode_number = EXCLUDED.episode_number, title = EXCLUDED.title,
                       is_vip = EXCLUDED.is_vip, updated_at = NOW()",
                )
                // episode_number tạm âm để tránh đụng ràng buộc unique khi đổi thứ tự; chuẩn hóa ở dưới
                .bind(ep_id).bind(id).bind(-(kept.len() as i32)).bind(&ep.slug).bind(&ep.name).bind(m.is_vip)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    sqlx::query("DELETE FROM episodes WHERE movie_id = $1 AND NOT (episode_id = ANY($2))")
        .bind(id).bind(&kept)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE episodes SET episode_number = -episode_number WHERE movie_id = $1 AND episode_number < 0")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM episode_stream_sources WHERE episode_id = ANY($1)")
        .bind(&kept)
        .execute(&mut *tx)
        .await?;
    for group in &m.danh_sach_server {
        let (provider, stream_type) = if group.server_type == "m3u8" { ("legacy-m3u8", "m3u8") } else { ("legacy-embed", "iframe") };
        for ep in &group.server_data {
            let url = if stream_type == "m3u8" { &ep.link_m3u8 } else { &ep.link_embed };
            if url.is_empty() {
                continue;
            }
            sqlx::query(
                "INSERT INTO episode_stream_sources (episode_id, provider, server_name, stream_type, stream_url) VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (episode_id, provider, server_name) DO UPDATE SET stream_url = EXCLUDED.stream_url",
            )
            .bind(stable_id(&format!("episode:{}:{}", id, ep.slug)))
            .bind(provider)
            .bind(group.server_name.chars().take(64).collect::<String>())
            .bind(stream_type)
            .bind(url)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn stable_id_matches_import_script() {
        // Giá trị do scripts/catalog-import-sql.cjs sinh cho cùng khóa; lệch là importer và admin tạo id khác nhau
        assert_eq!(super::stable_id("movie:test").to_string(), "00d36142-7c9c-5dba-b379-4bf3b2774ff8");
    }
}
