//! # Identity Application Layer
//!
//! Driven Ports (Traits), DTOs, and Application Use Cases.

use crate::domain::{IdentityError, SecurityAuditLogEntity, UserEntity};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

// ==========================================
// DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserResponseDto {
    pub id: String,
    pub _id: String,
    pub username: String,
    pub email: String,
    pub role: String,
    #[serde(rename = "isVip")]
    pub is_vip: bool,
    #[serde(rename = "vipExpiresAt")]
    pub vip_expires_at: Option<DateTime<Utc>>,
    #[serde(rename = "vipPlan")]
    pub vip_plan: Option<String>,
    pub preferences: serde_json::Value,
    pub age: Option<i32>,
    #[serde(rename = "activeSessionId")]
    pub active_session_id: Option<String>,
}

impl From<UserEntity> for UserResponseDto {
    fn from(user: UserEntity) -> Self {
        let is_vip_active = user.is_vip_active();
        Self {
            _id: user.id.clone(),
            id: user.id,
            username: user.username,
            email: user.email,
            role: user.role,
            is_vip: is_vip_active,
            vip_expires_at: user.vip_expires_at,
            vip_plan: user.vip_plan,
            preferences: user.preferences,
            age: user.age,
            active_session_id: user.active_session_id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUserDto {
    pub id: String,
    pub role: String,
    pub is_vip: bool,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthResponseDto {
    pub success: bool,
    pub message: String,
    pub token: String,
    pub redirect_to: String,
    pub user: UserResponseDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateSessionResponseDto {
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<SessionUserDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenClaims {
    pub id: String,
    pub role: String,
    #[serde(rename = "sessionId", default)]
    pub session_id: Option<String>,
    pub exp: i64,
}

// ==========================================
// Ports
// ==========================================

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn find_by_id(&self, id: &str) -> Result<Option<UserEntity>, IdentityError>;
    async fn find_by_email_or_username(&self, identifier: &str) -> Result<Option<UserEntity>, IdentityError>;
    async fn create_user(&self, user: &UserEntity) -> Result<UserEntity, IdentityError>;
    async fn update_active_session(&self, user_id: &str, session_id: Option<&str>) -> Result<(), IdentityError>;
    async fn update_password(&self, user_id: &str, new_hash: &str) -> Result<(), IdentityError>;
    async fn update_onboarding(&self, user_id: &str, preferences: serde_json::Value, age: Option<i32>) -> Result<UserEntity, IdentityError>;
    async fn expire_vip(&self, user_id: &str) -> Result<(), IdentityError>;
    async fn record_audit_log(&self, log: &SecurityAuditLogEntity) -> Result<(), IdentityError>;
    async fn count_recent_audit_events(&self, ip: &str, event_type: &str, minutes: i64) -> Result<i64, IdentityError>;
    async fn list_audit_logs(&self, limit: u32, offset: u32) -> Result<(Vec<SecurityAuditLogEntity>, i64), IdentityError>;
}

pub trait PasswordService: Send + Sync {
    fn hash_password(&self, password: &str) -> Result<String, IdentityError>;
    fn verify_and_rehash(&self, password: &str, stored_hash: &str) -> (bool, Option<String>);
}

pub trait TokenService: Send + Sync {
    fn generate_token(&self, user: &UserEntity, session_id: &str) -> Result<String, IdentityError>;
    fn validate_token(&self, token: &str) -> Result<TokenClaims, IdentityError>;
}

// ==========================================
// Application State & Orchestration
// ==========================================

#[derive(Clone)]
pub struct IdentityServiceState {
    pub repo: Arc<dyn UserRepository>,
    pub password_svc: Arc<dyn PasswordService>,
    pub token_svc: Arc<dyn TokenService>,
}

impl IdentityServiceState {
    pub fn new(
        repo: Arc<dyn UserRepository>,
        password_svc: Arc<dyn PasswordService>,
        token_svc: Arc<dyn TokenService>,
    ) -> Self {
        Self {
            repo,
            password_svc,
            token_svc,
        }
    }

    /// Đăng ký tài khoản mới (Register)
    pub async fn register(
        &self,
        username: &str,
        email: &str,
        password: &str,
        ip: &str,
        user_agent: Option<&str>,
    ) -> Result<AuthResponseDto, IdentityError> {
        let clean_email = email.trim().to_lowercase();
        let clean_username = username.trim().to_lowercase();

        if clean_email.is_empty() || clean_username.is_empty() || password.is_empty() {
            return Err(IdentityError::InvalidInput("Vui lòng điền đầy đủ thông tin.".to_string()));
        }

        // Anti-abuse: Giới hạn tối đa 5 lần đăng ký từ 1 IP ngoài nội bộ trong 1 giờ
        if ip != "127.0.0.1" && ip != "::1" && !ip.starts_with("172.") && !ip.starts_with("10.") {
            let recent_count = self.repo.count_recent_audit_events(ip, "REGISTER_SUCCESS", 60).await?;
            if recent_count >= 5 {
                let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
                    id: None,
                    user_id: None,
                    username: None,
                    event_type: "SUSPICIOUS_ATTEMPT".to_string(),
                    ip_address: ip.to_string(),
                    user_agent: user_agent.map(|s| s.to_string()),
                    metadata: serde_json::json!({ "reason": "Registration flood limit reached" }),
                    is_suspicious: true,
                    created_at: Utc::now(),
                }).await;

                return Err(IdentityError::RateLimitExceeded(
                    "IP của bạn đã đăng ký quá nhiều tài khoản. Vui lòng thử lại sau 1 giờ.".to_string(),
                ));
            }
        }

        // Kiểm tra trùng username hoặc email
        if let Some(existing) = self.repo.find_by_email_or_username(&clean_email).await? {
            if existing.email == clean_email {
                return Err(IdentityError::EmailAlreadyTaken("Email này đã được sử dụng.".to_string()));
            }
        }
        if let Some(existing) = self.repo.find_by_email_or_username(&clean_username).await? {
            if existing.username == clean_username {
                return Err(IdentityError::UsernameAlreadyTaken("Tên người dùng này đã tồn tại.".to_string()));
            }
        }

        // Hash mật khẩu bằng Argon2id
        let hashed_pw = self.password_svc.hash_password(password)?;
        let user_id = Uuid::new_v4().simple().to_string()[..24].to_string();
        let session_id = Uuid::new_v4().to_string();

        let new_user = UserEntity {
            id: user_id,
            username: clean_username,
            email: clean_email,
            password: hashed_pw,
            role: "user".to_string(),
            is_vip: false,
            vip_expires_at: None,
            vip_plan: None,
            active_session_id: Some(session_id.clone()),
            is_blocked: false,
            preferences: serde_json::json!([]),
            age: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let saved_user = self.repo.create_user(&new_user).await?;
        let token = self.token_svc.generate_token(&saved_user, &session_id)?;

        // Ghi Audit log
        let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
            id: None,
            user_id: Some(saved_user.id.clone()),
            username: Some(saved_user.username.clone()),
            event_type: "REGISTER_SUCCESS".to_string(),
            ip_address: ip.to_string(),
            user_agent: user_agent.map(|s| s.to_string()),
            metadata: serde_json::json!({ "username": saved_user.username, "email": saved_user.email }),
            is_suspicious: false,
            created_at: Utc::now(),
        }).await;

        Ok(AuthResponseDto {
            success: true,
            message: "Đăng ký thành công.".to_string(),
            token,
            redirect_to: "/onboarding".to_string(),
            user: UserResponseDto::from(saved_user),
        })
    }

    /// Đăng nhập (Login with Transparent Argon2id Rehash)
    pub async fn login(
        &self,
        identifier: &str,
        password: &str,
        ip: &str,
        user_agent: Option<&str>,
    ) -> Result<AuthResponseDto, IdentityError> {
        let clean_identifier = identifier.trim().to_lowercase();
        if clean_identifier.is_empty() || password.is_empty() {
            return Err(IdentityError::InvalidInput("Vui lòng nhập tài khoản và mật khẩu.".to_string()));
        }

        // Anti-brute-force rate limiting: tối đa 5 lần thất bại trong 15 phút
        let mut failed_count = 0;
        if ip != "127.0.0.1" && ip != "::1" && !ip.starts_with("172.") && !ip.starts_with("10.") {
            failed_count = self.repo.count_recent_audit_events(ip, "LOGIN_FAILED", 15).await?;
            if failed_count >= 5 {
                let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
                    id: None,
                    user_id: None,
                    username: None,
                    event_type: "SUSPICIOUS_ATTEMPT".to_string(),
                    ip_address: ip.to_string(),
                    user_agent: user_agent.map(|s| s.to_string()),
                    metadata: serde_json::json!({ "reason": "Rate limit exceeded: too many failed logins", "failedCount": failed_count }),
                    is_suspicious: true,
                    created_at: Utc::now(),
                }).await;

                return Err(IdentityError::RateLimitExceeded(
                    "IP của bạn đã thực hiện quá nhiều lần đăng nhập không thành công. Vui lòng chờ 15 phút trước khi thử lại.".to_string(),
                ));
            }
        }

        let user = match self.repo.find_by_email_or_username(&clean_identifier).await? {
            Some(u) => u,
            None => {
                let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
                    id: None,
                    user_id: None,
                    username: None,
                    event_type: "LOGIN_FAILED".to_string(),
                    ip_address: ip.to_string(),
                    user_agent: user_agent.map(|s| s.to_string()),
                    metadata: serde_json::json!({ "identifier": clean_identifier, "reason": "user_not_found" }),
                    is_suspicious: failed_count >= 3,
                    created_at: Utc::now(),
                }).await;
                return Err(IdentityError::InvalidCredentials);
            }
        };

        if user.is_blocked {
            let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
                id: None,
                user_id: Some(user.id.clone()),
                username: Some(user.username.clone()),
                event_type: "BLOCKED_ACCESS".to_string(),
                ip_address: ip.to_string(),
                user_agent: user_agent.map(|s| s.to_string()),
                metadata: serde_json::json!({ "username": user.username }),
                is_suspicious: true,
                created_at: Utc::now(),
            }).await;
            return Err(IdentityError::UserBlocked);
        }

        // Xác minh mật khẩu & Transparent Rehash từ bcrypt sang Argon2id
        let (is_valid, new_argon2_hash) = self.password_svc.verify_and_rehash(password, &user.password);
        if !is_valid {
            let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
                id: None,
                user_id: Some(user.id.clone()),
                username: Some(user.username.clone()),
                event_type: "LOGIN_FAILED".to_string(),
                ip_address: ip.to_string(),
                user_agent: user_agent.map(|s| s.to_string()),
                metadata: serde_json::json!({ "username": user.username, "reason": "wrong_password" }),
                is_suspicious: failed_count >= 3,
                created_at: Utc::now(),
            }).await;
            return Err(IdentityError::InvalidCredentials);
        }

        // Nếu phát hiện mật khẩu dạng cũ ($2a$, $2b$), tự động cập nhật sang Argon2id (Master Blueprint Phase 1)
        if let Some(new_hash) = new_argon2_hash {
            tracing::info!(user_id = %user.id, "Thực hiện Transparent Rehash mật khẩu sang Argon2id thành công");
            let _ = self.repo.update_password(&user.id, &new_hash).await;
        }

        // Single Active Session (SAS): Sinh session ID mới, thu hồi phiên cũ
        let new_session_id = Uuid::new_v4().to_string();
        self.repo.update_active_session(&user.id, Some(&new_session_id)).await?;

        let token = self.token_svc.generate_token(&user, &new_session_id)?;

        let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
            id: None,
            user_id: Some(user.id.clone()),
            username: Some(user.username.clone()),
            event_type: "LOGIN_SUCCESS".to_string(),
            ip_address: ip.to_string(),
            user_agent: user_agent.map(|s| s.to_string()),
            metadata: serde_json::json!({ "username": user.username, "sessionId": new_session_id }),
            is_suspicious: false,
            created_at: Utc::now(),
        }).await;

        let needs_onboarding = match &user.preferences {
            serde_json::Value::Array(arr) => arr.is_empty() && user.age.is_none(),
            _ => true,
        };
        let redirect_to = if needs_onboarding { "/onboarding" } else { "/" };

        let mut user_dto = UserResponseDto::from(user);
        user_dto.active_session_id = Some(new_session_id);

        Ok(AuthResponseDto {
            success: true,
            message: "Đăng nhập thành công.".to_string(),
            token,
            redirect_to: redirect_to.to_string(),
            user: user_dto,
        })
    }

    /// Đăng xuất (Logout)
    pub async fn logout(&self, user_id: &str, ip: &str, user_agent: Option<&str>) -> Result<(), IdentityError> {
        self.repo.update_active_session(user_id, None).await?;
        let _ = self.repo.record_audit_log(&SecurityAuditLogEntity {
            id: None,
            user_id: Some(user_id.to_string()),
            username: None,
            event_type: "LOGOUT".to_string(),
            ip_address: ip.to_string(),
            user_agent: user_agent.map(|s| s.to_string()),
            metadata: serde_json::json!({}),
            is_suspicious: false,
            created_at: Utc::now(),
        }).await;
        Ok(())
    }

    /// Lấy thông tin user hiện tại (Get Me)
    pub async fn get_current_user(&self, user_id: &str) -> Result<UserResponseDto, IdentityError> {
        let user = self.repo.find_by_id(user_id).await?
            .ok_or_else(|| IdentityError::UserNotFound(user_id.to_string()))?;

        if user.is_blocked {
            return Err(IdentityError::UserBlocked);
        }

        // Tự động kiểm tra hết hạn VIP
        if user.is_vip && user.vip_expires_at.is_some() && Utc::now() > user.vip_expires_at.unwrap() {
            let _ = self.repo.expire_vip(&user.id).await;
        }

        Ok(UserResponseDto::from(user))
    }

    /// Lưu khảo sát sở thích (Onboarding)
    pub async fn post_onboarding(
        &self,
        user_id: &str,
        raw_genres: Vec<String>,
        age: Option<i32>,
    ) -> Result<UserResponseDto, IdentityError> {
        let genre_map: HashMap<&str, &str> = [
            ("hanh-dong", "Hành động"),
            ("tinh-cam", "Tình cảm"),
            ("hoat-hinh", "Hoạt hình"),
            ("vien-tuong", "Viễn tưởng"),
            ("hai-huoc", "Hài hước"),
            ("kinh-di", "Kinh dị"),
            ("phieu-luu", "Phiêu lưu"),
            ("bi-an", "Bí ẩn"),
            ("gia-dinh", "Gia đình"),
            ("toi-pham", "Tội phạm"),
            ("gia-tuong", "Giả tưởng"),
            ("chien-tranh", "Chiến tranh"),
            ("tai-lieu", "Tài liệu"),
            ("chinh-kich", "Chính kịch"),
        ].into_iter().collect();

        let mut normalized = Vec::new();
        for g in raw_genres {
            let clean = g.trim();
            if clean.is_empty() { continue; }
            let lower = clean.to_lowercase();
            if let Some(&canonical) = genre_map.get(lower.as_str()) {
                if !normalized.contains(&canonical.to_string()) {
                    normalized.push(canonical.to_string());
                }
            } else if !normalized.contains(&clean.to_string()) {
                normalized.push(clean.to_string());
            }
        }

        if normalized.len() < 3 {
            return Err(IdentityError::InvalidInput("Vui lòng chọn ít nhất 3 thể loại yêu thích.".to_string()));
        }
        if normalized.len() > 5 {
            return Err(IdentityError::InvalidInput("Chỉ được chọn tối đa 5 thể loại.".to_string()));
        }

        if let Some(a) = age {
            if !(1..=120).contains(&a) {
                return Err(IdentityError::InvalidInput("Độ tuổi không hợp lệ (từ 1 đến 120).".to_string()));
            }
        }

        let updated_user = self.repo.update_onboarding(user_id, serde_json::json!(normalized), age).await?;
        Ok(UserResponseDto::from(updated_user))
    }

    /// Xác thực Token & Session (Internal Service API cho Gateway)
    pub async fn validate_session(&self, token: &str) -> ValidateSessionResponseDto {
        let claims = match self.token_svc.validate_token(token) {
            Ok(c) => c,
            Err(err) => return ValidateSessionResponseDto {
                valid: false,
                message: Some(err.to_string()),
                user: None,
            },
        };

        let user = match self.repo.find_by_id(&claims.id).await {
            Ok(Some(u)) => u,
            _ => return ValidateSessionResponseDto {
                valid: false,
                message: Some("User blocked or deleted".to_string()),
                user: None,
            },
        };

        if user.is_blocked {
            return ValidateSessionResponseDto {
                valid: false,
                message: Some("User is blocked".to_string()),
                user: None,
            };
        }

        // Single Active Session check: Token session phải khớp với active_session_id trong DB
        if let (Some(token_sid), Some(db_sid)) = (claims.session_id.as_deref(), user.active_session_id.as_deref()) {
            if token_sid != db_sid {
                return ValidateSessionResponseDto {
                    valid: false,
                    message: Some("Session superseded by newer login".to_string()),
                    user: None,
                };
            }
        }

        let is_vip = user.is_vip_active();
        ValidateSessionResponseDto {
            valid: true,
            message: None,
            user: Some(SessionUserDto {
                id: user.id,
                role: user.role,
                is_vip,
                username: user.username,
            }),
        }
    }

    /// Lấy danh sách Audit Logs (Dành cho Admin)
    pub async fn list_audit_logs(&self, is_admin: bool, page: u32, limit: u32) -> Result<(Vec<SecurityAuditLogEntity>, i64), IdentityError> {
        if !is_admin {
            return Err(IdentityError::Forbidden);
        }
        let safe_page = page.max(1);
        let safe_limit = limit.clamp(1, 100);
        let offset = (safe_page - 1) * safe_limit;
        self.repo.list_audit_logs(safe_limit, offset).await
    }
}
