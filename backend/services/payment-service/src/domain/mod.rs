//! # Payment Domain Layer
//!
//! Domain entities, value objects, and business invariant errors for Billing & Payment.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VipPlan {
    pub id: i32,
    pub code: String,
    pub name: String,
    pub price: i32,
    pub duration_days: i32,
    pub is_active: bool,
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub id: i32,
    pub order_code: String,
    pub user_id: String,
    pub plan_code: String,
    pub plan_name: String,
    pub duration_days: i32,
    pub amount: i32,
    pub payment_method: String,
    pub status: String,
    pub transfer_content: Option<String>,
    pub qr_code_url: Option<String>,
    pub transaction_id: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub idempotency_key: Option<String>,
    pub created_at: DateTime<Utc>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserEntitlement {
    pub user_id: String,
    pub is_vip: bool,
    pub vip_expires_at: Option<DateTime<Utc>>,
    pub vip_plan: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Error)]
pub enum PaymentError {
    #[error("Yêu cầu không hợp lệ: {0}")]
    InvalidInput(String),

    #[error("Không tìm thấy dữ liệu: {0}")]
    NotFound(String),

    #[error("Chưa xác thực danh tính: {0}")]
    Unauthorized(String),

    #[error("Xung đột Idempotency (Idempotency-Key đã dùng với payload khác): {0}")]
    IdempotencyConflict(String),

    #[error("Chữ ký số Webhook không hợp lệ: {0}")]
    InvalidSignature(String),

    #[error("Timestamp Webhook đã hết hạn (Anti-Replay violation): {0}")]
    AntiReplayViolation(String),

    #[error("Số lượng đơn hàng chưa thanh toán vượt giới hạn (Anti-Spam Rate Limit): {0}")]
    TooManyRequests(String),

    #[error("Số tiền chuyển khoản không đủ: nhận được {actual} VND, yêu cầu {expected} VND")]
    InsufficientAmount { expected: i32, actual: i32 },

    #[error("Lỗi cơ sở dữ liệu: {0}")]
    Database(String),

    #[error("Lỗi nội bộ hệ thống: {0}")]
    Internal(String),
}
