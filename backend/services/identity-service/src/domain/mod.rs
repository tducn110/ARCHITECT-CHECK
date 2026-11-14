//! # Identity Domain Layer
//!
//! Pure business entities and domain rules. Zero framework dependencies.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum IdentityError {
    #[error("Tài khoản không tồn tại: {0}")]
    UserNotFound(String),
    #[error("Tài khoản hoặc mật khẩu không chính xác")]
    InvalidCredentials,
    #[error("Tài khoản đã bị khóa. Vui lòng liên hệ quản trị viên.")]
    UserBlocked,
    #[error("Tên người dùng này đã tồn tại: {0}")]
    UsernameAlreadyTaken(String),
    #[error("Email này đã được sử dụng: {0}")]
    EmailAlreadyTaken(String),
    #[error("Dữ liệu đầu vào không hợp lệ: {0}")]
    InvalidInput(String),
    #[error("Tần suất yêu cầu vượt quá giới hạn: {0}")]
    RateLimitExceeded(String),
    #[error("Chưa xác thực hoặc phiên đăng nhập không hợp lệ: {0}")]
    Unauthorized(String),
    #[error("Yêu cầu quyền quản trị viên (admin)")]
    Forbidden,
    #[error("Lỗi cơ sở dữ liệu: {0}")]
    DatabaseError(String),
    #[error("Lỗi xử lý nội bộ: {0}")]
    InternalError(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserEntity {
    pub id: String,
    pub username: String,
    pub email: String,
    pub password: String,
    pub role: String,
    pub is_vip: bool,
    pub vip_expires_at: Option<DateTime<Utc>>,
    pub vip_plan: Option<String>,
    pub active_session_id: Option<String>,
    pub is_blocked: bool,
    pub preferences: serde_json::Value,
    pub age: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl UserEntity {
    /// Kiểm tra người dùng có đang sở hữu quyền VIP hợp lệ (chưa hết hạn)
    pub fn is_vip_active(&self) -> bool {
        if !self.is_vip {
            return false;
        }
        match self.vip_expires_at {
            Some(exp) => Utc::now() <= exp,
            None => true,
        }
    }

    /// Kiểm tra người dùng có quyền quản trị viên (admin)
    pub fn is_admin(&self) -> bool {
        self.role.eq_ignore_ascii_case("admin")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAuditLogEntity {
    pub id: Option<i32>,
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub event_type: String,
    pub ip_address: String,
    pub user_agent: Option<String>,
    pub metadata: serde_json::Value,
    pub is_suspicious: bool,
    pub created_at: DateTime<Utc>,
}
