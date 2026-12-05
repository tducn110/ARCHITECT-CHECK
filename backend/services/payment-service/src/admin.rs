//! # Payment Admin & Entitlement Read API
//!
//! - Công khai: `/payment/plan-catalog` (gói đang bán kèm trường hiển thị) cho trang /pricing.
//! - User đã đăng nhập: `/payment/entitlement` (VIP của chính mình). `user_entitlements` là nguồn sự thật duy nhất về VIP.
//! - Admin: gói cước, đơn hàng, cấp/thu hồi VIP, thống kê; gateway chỉ cho role admin, service kiểm lại `x-user-role`.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/payment/plan-catalog", get(plan_catalog))
        .route("/payment/entitlement", get(my_entitlement))
        .route("/admin/plans", get(admin_list_plans).post(admin_create_plan))
        .route("/admin/plans/{code}", put(admin_update_plan).delete(admin_delete_plan))
        .route("/admin/orders", get(admin_list_orders))
        .route("/admin/entitlements", get(admin_list_entitlements))
        .route("/admin/entitlements/{user_id}", put(admin_grant_vip).delete(admin_revoke_vip))
        .route("/admin/payment-stats", get(admin_stats))
        .with_state(pool)
}

fn forbidden_unless_admin(headers: &HeaderMap) -> Option<Response> {
    let role = headers.get("x-user-role").and_then(|h| h.to_str().ok()).unwrap_or("");
    (role != "admin").then(|| {
        (StatusCode::FORBIDDEN, Json(json!({ "success": false, "message": "Yêu cầu quyền quản trị viên." }))).into_response()
    })
}

fn db_error(e: sqlx::Error) -> Response {
    tracing::error!(error = %e, "payment admin query failed");
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "success": false, "message": "Lỗi cơ sở dữ liệu." }))).into_response()
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "message": msg }))).into_response()
}

const PLAN_COLUMNS: &str =
    "code, name, price, duration_days, original_price, badge, description, features, is_popular, is_active, sort_order";

fn plan_json(r: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": r.get::<String, _>("code"),
        "code": r.get::<String, _>("code"),
        "name": r.get::<String, _>("name"),
        "price": r.get::<i32, _>("price"),
        "durationDays": r.get::<i32, _>("duration_days"),
        "originalPrice": r.get::<i32, _>("original_price"),
        "badge": r.get::<String, _>("badge"),
        "description": r.get::<String, _>("description"),
        "features": r.get::<Value, _>("features"),
        "isPopular": r.get::<bool, _>("is_popular"),
        "isActive": r.get::<Option<bool>, _>("is_active").unwrap_or(true),
        "order": r.get::<Option<i32>, _>("sort_order").unwrap_or(0),
    })
}

async fn plan_catalog(State(pool): State<PgPool>) -> Response {
    match sqlx::query(&format!("SELECT {PLAN_COLUMNS} FROM vip_plans WHERE is_active ORDER BY sort_order, id"))
        .fetch_all(&pool)
        .await
    {
        Ok(rows) => Json(json!({ "success": true, "plans": rows.iter().map(plan_json).collect::<Vec<_>>() })).into_response(),
        Err(e) => db_error(e),
    }
}

fn entitlement_json(r: &sqlx::postgres::PgRow) -> Value {
    let expires: Option<chrono::DateTime<chrono::Utc>> = r.get("vip_expires_at");
    let active = r.get::<bool, _>("is_vip") && expires.map_or(true, |e| e > chrono::Utc::now());
    json!({
        "userId": r.get::<String, _>("user_id"),
        "isVip": active,
        "vipExpiresAt": expires,
        "vipPlan": if active { r.get::<Option<String>, _>("vip_plan") } else { None },
    })
}

async fn my_entitlement(State(pool): State<PgPool>, headers: HeaderMap) -> Response {
    // x-user-id chỉ do gateway gắn sau khi xác thực JWT (gateway xóa header cùng tên từ client)
    let Some(user_id) = headers.get("x-user-id").and_then(|h| h.to_str().ok()).filter(|s| !s.is_empty()) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "success": false, "message": "Vui lòng đăng nhập." }))).into_response();
    };
    match sqlx::query("SELECT user_id, is_vip, vip_expires_at, vip_plan FROM user_entitlements WHERE user_id = $1")
        .bind(user_id)
        .fetch_optional(&pool)
        .await
    {
        Ok(Some(r)) => Json(json!({ "success": true, "entitlement": entitlement_json(&r) })).into_response(),
        Ok(None) => Json(json!({ "success": true, "entitlement": { "userId": user_id, "isVip": false, "vipExpiresAt": null, "vipPlan": null } })).into_response(),
        Err(e) => db_error(e),
    }
}

async fn admin_list_plans(State(pool): State<PgPool>, headers: HeaderMap) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    match sqlx::query(&format!("SELECT {PLAN_COLUMNS} FROM vip_plans ORDER BY sort_order, id")).fetch_all(&pool).await {
        Ok(rows) => Json(json!({ "success": true, "plans": rows.iter().map(plan_json).collect::<Vec<_>>() })).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanBody {
    code: String,
    name: String,
    price: i32,
    duration_days: i32,
    #[serde(default)]
    original_price: i32,
    #[serde(default)]
    badge: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    is_popular: bool,
    #[serde(default = "default_true")]
    is_active: bool,
    #[serde(default)]
    order: i32,
}

fn default_true() -> bool {
    true
}

impl PlanBody {
    fn validate(&mut self) -> Result<(), &'static str> {
        self.code = self.code.trim().to_lowercase();
        self.name = self.name.trim().to_string();
        if self.code.is_empty() || self.name.is_empty() || self.code.len() > 50 || self.name.len() > 100 {
            return Err("Vui lòng nhập đầy đủ mã gói (tối đa 50 ký tự) và tên gói (tối đa 100 ký tự).");
        }
        if !self.code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err("Mã gói chỉ gồm chữ, số, '_' hoặc '-'.");
        }
        if self.price < 0 || self.original_price < 0 || self.duration_days < 1 {
            return Err("Giá không được âm và thời hạn tối thiểu 1 ngày.");
        }
        Ok(())
    }
}

async fn admin_create_plan(State(pool): State<PgPool>, headers: HeaderMap, Json(mut b): Json<PlanBody>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    if let Err(msg) = b.validate() {
        return bad_request(msg);
    }
    let res = sqlx::query(&format!(
        "INSERT INTO vip_plans (code, name, price, duration_days, original_price, badge, description, features, is_popular, is_active, sort_order)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) ON CONFLICT (code) DO NOTHING RETURNING {PLAN_COLUMNS}"
    ))
    .bind(&b.code).bind(&b.name).bind(b.price).bind(b.duration_days).bind(b.original_price)
    .bind(&b.badge).bind(&b.description).bind(json!(b.features)).bind(b.is_popular).bind(b.is_active).bind(b.order)
    .fetch_optional(&pool)
    .await;
    match res {
        Ok(Some(r)) => (StatusCode::CREATED, Json(json!({ "success": true, "plan": plan_json(&r) }))).into_response(),
        Ok(None) => (StatusCode::CONFLICT, Json(json!({ "success": false, "message": "Mã gói đã tồn tại." }))).into_response(),
        Err(e) => db_error(e),
    }
}

async fn admin_update_plan(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(code): Path<String>,
    Json(mut b): Json<PlanBody>,
) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    if let Err(msg) = b.validate() {
        return bad_request(msg);
    }
    let res = sqlx::query(&format!(
        "UPDATE vip_plans SET code = $2, name = $3, price = $4, duration_days = $5, original_price = $6, badge = $7,
                description = $8, features = $9, is_popular = $10, is_active = $11, sort_order = $12, updated_at = NOW()
         WHERE code = $1 RETURNING {PLAN_COLUMNS}"
    ))
    .bind(&code).bind(&b.code).bind(&b.name).bind(b.price).bind(b.duration_days).bind(b.original_price)
    .bind(&b.badge).bind(&b.description).bind(json!(b.features)).bind(b.is_popular).bind(b.is_active).bind(b.order)
    .fetch_optional(&pool)
    .await;
    match res {
        Ok(Some(r)) => Json(json!({ "success": true, "plan": plan_json(&r) })).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, Json(json!({ "success": false, "message": "Không tìm thấy gói cước." }))).into_response(),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            (StatusCode::CONFLICT, Json(json!({ "success": false, "message": "Mã gói đã tồn tại." }))).into_response()
        }
        Err(e) => db_error(e),
    }
}

async fn admin_delete_plan(State(pool): State<PgPool>, headers: HeaderMap, Path(code): Path<String>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    // Đơn hàng lưu bản sao plan_code/plan_name/duration nên xóa gói không làm hỏng lịch sử đơn
    match sqlx::query("DELETE FROM vip_plans WHERE code = $1").bind(&code).execute(&pool).await {
        Ok(r) if r.rows_affected() > 0 => Json(json!({ "success": true })).into_response(),
        Ok(_) => (StatusCode::NOT_FOUND, Json(json!({ "success": false, "message": "Không tìm thấy gói cước." }))).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
struct OrderQuery {
    q: Option<String>,
    state: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

async fn admin_list_orders(State(pool): State<PgPool>, headers: HeaderMap, Query(q): Query<OrderQuery>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let page = q.page.unwrap_or(1).max(1);
    let pattern = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
    });
    let state = q.state.as_deref().filter(|s| ["pending", "completed", "expired", "failed"].contains(s));
    let filter = "($1::text IS NULL OR order_code ILIKE $1) AND ($2::text IS NULL OR status = $2)";
    let rows = sqlx::query(&format!(
        "SELECT order_code, user_id, plan_code, plan_name, duration_days, amount, payment_method, status,
                transaction_id, paid_at, expires_at, created_at
         FROM orders WHERE {filter} ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4"
    ))
    .bind(&pattern).bind(state).bind(limit).bind((page - 1) * limit)
    .fetch_all(&pool)
    .await;
    let total = sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM orders WHERE {filter}"))
        .bind(&pattern).bind(state)
        .fetch_one(&pool)
        .await;
    let revenue = sqlx::query_scalar::<_, i64>("SELECT COALESCE(SUM(amount), 0)::bigint FROM orders WHERE status = 'completed'")
        .fetch_one(&pool)
        .await;
    match (rows, total, revenue) {
        (Ok(rows), Ok(total), Ok(revenue)) => {
            let items: Vec<Value> = rows
                .iter()
                .map(|r| {
                    json!({
                        "orderCode": r.get::<String, _>("order_code"),
                        "userId": r.get::<String, _>("user_id"),
                        "planCode": r.get::<String, _>("plan_code"),
                        "planName": r.get::<String, _>("plan_name"),
                        "durationDays": r.get::<i32, _>("duration_days"),
                        "amount": r.get::<i32, _>("amount"),
                        "paymentMethod": r.get::<Option<String>, _>("payment_method"),
                        "status": r.get::<Option<String>, _>("status"),
                        "transactionId": r.get::<Option<String>, _>("transaction_id"),
                        "paidAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at"),
                        "expiresAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at"),
                        "createdAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("created_at"),
                    })
                })
                .collect();
            Json(json!({ "success": true, "items": items, "total": total, "totalRevenue": revenue, "page": page, "limit": limit })).into_response()
        }
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => db_error(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntitlementQuery {
    /// Danh sách user id, phân tách bằng dấu phẩy
    user_ids: Option<String>,
    /// `true`: trả mọi user đang có VIP hiệu lực (khi không truyền userIds)
    active: Option<bool>,
}

async fn admin_list_entitlements(State(pool): State<PgPool>, headers: HeaderMap, Query(q): Query<EntitlementQuery>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    let ids: Vec<String> = q
        .user_ids
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(200)
        .map(str::to_string)
        .collect();
    let only_active = ids.is_empty() && q.active == Some(true);
    match sqlx::query(
        "SELECT user_id, is_vip, vip_expires_at, vip_plan FROM user_entitlements
         WHERE ($2 AND is_vip AND (vip_expires_at IS NULL OR vip_expires_at > NOW())) OR user_id = ANY($1)
         ORDER BY updated_at DESC LIMIT 1000",
    )
        .bind(&ids)
        .bind(only_active)
        .fetch_all(&pool)
        .await
    {
        Ok(rows) => Json(json!({ "success": true, "entitlements": rows.iter().map(entitlement_json).collect::<Vec<_>>() })).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrantBody {
    #[serde(default)]
    plan_code: String,
    /// VIP không thời hạn (vip_expires_at = NULL)
    #[serde(default)]
    lifetime: bool,
}

async fn admin_grant_vip(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(user_id): Path<String>,
    Json(b): Json<GrantBody>,
) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    if b.lifetime {
        let res = sqlx::query(
            "INSERT INTO user_entitlements (user_id, is_vip, vip_expires_at, vip_plan, updated_at) VALUES ($1, TRUE, NULL, 'Vĩnh viễn', NOW())
             ON CONFLICT (user_id) DO UPDATE SET is_vip = TRUE, vip_expires_at = NULL, vip_plan = 'Vĩnh viễn', updated_at = NOW()
             RETURNING user_id, is_vip, vip_expires_at, vip_plan",
        )
        .bind(&user_id)
        .fetch_one(&pool)
        .await;
        return match res {
            Ok(r) => Json(json!({ "success": true, "entitlement": entitlement_json(&r) })).into_response(),
            Err(e) => db_error(e),
        };
    }
    // Cộng dồn từ hạn hiện tại nếu còn hiệu lực, giống luồng thanh toán
    let res = sqlx::query(
        "INSERT INTO user_entitlements (user_id, is_vip, vip_expires_at, vip_plan, updated_at)
         SELECT $1, TRUE, NOW() + make_interval(days => p.duration_days), p.name, NOW() FROM vip_plans p WHERE p.code = $2
         ON CONFLICT (user_id) DO UPDATE SET is_vip = TRUE, vip_plan = EXCLUDED.vip_plan, updated_at = NOW(),
           vip_expires_at = GREATEST(COALESCE(user_entitlements.vip_expires_at, NOW()), NOW())
                            + (EXCLUDED.vip_expires_at - NOW())
         RETURNING user_id, is_vip, vip_expires_at, vip_plan",
    )
    .bind(&user_id)
    .bind(&b.plan_code)
    .fetch_optional(&pool)
    .await;
    match res {
        Ok(Some(r)) => Json(json!({ "success": true, "entitlement": entitlement_json(&r) })).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, Json(json!({ "success": false, "message": "Không tìm thấy gói cước." }))).into_response(),
        Err(e) => db_error(e),
    }
}

async fn admin_revoke_vip(State(pool): State<PgPool>, headers: HeaderMap, Path(user_id): Path<String>) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    match sqlx::query(
        "UPDATE user_entitlements SET is_vip = FALSE, vip_expires_at = NULL, vip_plan = NULL, updated_at = NOW() WHERE user_id = $1",
    )
    .bind(&user_id)
    .execute(&pool)
    .await
    {
        Ok(_) => Json(json!({ "success": true })).into_response(),
        Err(e) => db_error(e),
    }
}

async fn admin_stats(State(pool): State<PgPool>, headers: HeaderMap) -> Response {
    if let Some(r) = forbidden_unless_admin(&headers) {
        return r;
    }
    match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM user_entitlements WHERE is_vip AND (vip_expires_at IS NULL OR vip_expires_at > NOW())",
    )
    .fetch_one(&pool)
    .await
    {
        Ok(vip) => Json(json!({ "success": true, "vipActive": vip })).into_response(),
        Err(e) => db_error(e),
    }
}
