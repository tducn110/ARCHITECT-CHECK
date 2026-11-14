//! # Identity Infrastructure Layer
//!
//! PostgreSQL persistence with SQLx, Argon2id & Bcrypt password services, and JWT tokens.

use crate::application::{PasswordService, TokenClaims, TokenService, UserRepository};
use crate::domain::{IdentityError, SecurityAuditLogEntity, UserEntity};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use async_trait::async_trait;
use chrono::Utc;
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

// ==========================================
// 1. PostgreSQL User Repository
// ==========================================

pub struct PostgresUserRepository {
    pool: PgPool,
}

impl PostgresUserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl UserRepository for PostgresUserRepository {
    async fn find_by_id(&self, id: &str) -> Result<Option<UserEntity>, IdentityError> {
        let row = sqlx::query(
            r#"
            SELECT id, username, email, password, role, is_vip, vip_expires_at,
                   vip_plan, active_session_id, is_blocked, preferences, age, created_at, updated_at
            FROM users
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(row.map(map_user_row))
    }

    async fn find_by_email_or_username(&self, identifier: &str) -> Result<Option<UserEntity>, IdentityError> {
        let row = sqlx::query(
            r#"
            SELECT id, username, email, password, role, is_vip, vip_expires_at,
                   vip_plan, active_session_id, is_blocked, preferences, age, created_at, updated_at
            FROM users
            WHERE email = $1 OR username = $1
            LIMIT 1
            "#,
        )
        .bind(identifier)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(row.map(map_user_row))
    }

    async fn create_user(&self, user: &UserEntity) -> Result<UserEntity, IdentityError> {
        let row = sqlx::query(
            r#"
            INSERT INTO users (id, username, email, password, role, is_vip, active_session_id, is_blocked, preferences, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            RETURNING id, username, email, password, role, is_vip, vip_expires_at,
                      vip_plan, active_session_id, is_blocked, preferences, age, created_at, updated_at
            "#,
        )
        .bind(&user.id)
        .bind(&user.username)
        .bind(&user.email)
        .bind(&user.password)
        .bind(&user.role)
        .bind(user.is_vip)
        .bind(&user.active_session_id)
        .bind(user.is_blocked)
        .bind(&user.preferences)
        .bind(user.created_at)
        .bind(user.updated_at)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(map_user_row(row))
    }

    async fn update_active_session(&self, user_id: &str, session_id: Option<&str>) -> Result<(), IdentityError> {
        sqlx::query(
            r#"
            UPDATE users
            SET active_session_id = $1, updated_at = NOW()
            WHERE id = $2
            "#,
        )
        .bind(session_id)
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(())
    }

    async fn update_password(&self, user_id: &str, new_hash: &str) -> Result<(), IdentityError> {
        sqlx::query(
            r#"
            UPDATE users
            SET password = $1, updated_at = NOW()
            WHERE id = $2
            "#,
        )
        .bind(new_hash)
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(())
    }

    async fn update_onboarding(&self, user_id: &str, preferences: serde_json::Value, age: Option<i32>) -> Result<UserEntity, IdentityError> {
        let row = sqlx::query(
            r#"
            UPDATE users
            SET preferences = $1, age = $2, updated_at = NOW()
            WHERE id = $3
            RETURNING id, username, email, password, role, is_vip, vip_expires_at,
                      vip_plan, active_session_id, is_blocked, preferences, age, created_at, updated_at
            "#,
        )
        .bind(preferences)
        .bind(age)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(map_user_row(row))
    }

    async fn expire_vip(&self, user_id: &str) -> Result<(), IdentityError> {
        sqlx::query(
            r#"
            UPDATE users
            SET is_vip = FALSE, vip_plan = NULL, updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(())
    }

    async fn record_audit_log(&self, log: &SecurityAuditLogEntity) -> Result<(), IdentityError> {
        sqlx::query(
            r#"
            INSERT INTO security_audit_logs (user_id, event_type, ip_address, user_agent, metadata, is_suspicious, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(&log.user_id)
        .bind(&log.event_type)
        .bind(&log.ip_address)
        .bind(&log.user_agent)
        .bind(&log.metadata)
        .bind(log.is_suspicious)
        .bind(log.created_at)
        .execute(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        Ok(())
    }

    async fn count_recent_audit_events(&self, ip: &str, event_type: &str, minutes: i64) -> Result<i64, IdentityError> {
        let count_row = sqlx::query(
            r#"
            SELECT COUNT(*) as event_count
            FROM security_audit_logs
            WHERE ip_address = $1 AND event_type = $2 AND created_at > NOW() - make_interval(mins => $3::int)
            "#,
        )
        .bind(ip)
        .bind(event_type)
        .bind(minutes as i32)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        let count: i64 = count_row.try_get("event_count").unwrap_or(0);
        Ok(count)
    }

    async fn list_audit_logs(&self, limit: u32, offset: u32) -> Result<(Vec<SecurityAuditLogEntity>, i64), IdentityError> {
        let total_row = sqlx::query("SELECT COUNT(*) as total FROM security_audit_logs")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;
        let total: i64 = total_row.try_get("total").unwrap_or(0);

        let rows = sqlx::query(
            r#"
            SELECT l.id, l.user_id, u.username, l.event_type, l.ip_address, l.user_agent, l.metadata, l.is_suspicious, l.created_at
            FROM security_audit_logs l
            LEFT JOIN users u ON l.user_id = u.id
            ORDER BY l.created_at DESC
            LIMIT $1 OFFSET $2
            "#,
        )
        .bind(limit as i64)
        .bind(offset as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| IdentityError::DatabaseError(e.to_string()))?;

        let logs = rows
            .into_iter()
            .map(|r| SecurityAuditLogEntity {
                id: r.try_get("id").ok(),
                user_id: r.try_get("user_id").ok(),
                username: r.try_get("username").ok(),
                event_type: r.try_get("event_type").unwrap_or_default(),
                ip_address: r.try_get("ip_address").unwrap_or_default(),
                user_agent: r.try_get("user_agent").ok(),
                metadata: r.try_get("metadata").unwrap_or(serde_json::json!({})),
                is_suspicious: r.try_get("is_suspicious").unwrap_or(false),
                created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
            })
            .collect();

        Ok((logs, total))
    }
}

fn map_user_row(row: sqlx::postgres::PgRow) -> UserEntity {
    UserEntity {
        id: row.try_get("id").unwrap_or_default(),
        username: row.try_get("username").unwrap_or_default(),
        email: row.try_get("email").unwrap_or_default(),
        password: row.try_get("password").unwrap_or_default(),
        role: row.try_get("role").unwrap_or_else(|_| "user".to_string()),
        is_vip: row.try_get("is_vip").unwrap_or(false),
        vip_expires_at: row.try_get("vip_expires_at").ok(),
        vip_plan: row.try_get("vip_plan").ok(),
        active_session_id: row.try_get("active_session_id").ok(),
        is_blocked: row.try_get("is_blocked").unwrap_or(false),
        preferences: row.try_get("preferences").unwrap_or(serde_json::json!([])),
        age: row.try_get("age").ok(),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: row.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

// ==========================================
// 2. Password Service (Argon2id + Bcrypt Rehash)
// ==========================================

pub struct HybridPasswordService;

impl HybridPasswordService {
    pub fn new() -> Self {
        Self
    }
}

impl Default for HybridPasswordService {
    fn default() -> Self {
        Self::new()
    }
}

impl PasswordService for HybridPasswordService {
    fn hash_password(&self, password: &str) -> Result<String, IdentityError> {
        let salt = SaltString::generate(&mut OsRng);
        let argon2 = Argon2::default();
        let hash = argon2
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| IdentityError::InternalError(format!("Argon2 hash error: {}", e)))?
            .to_string();

        Ok(hash)
    }

    fn verify_and_rehash(&self, password: &str, stored_hash: &str) -> (bool, Option<String>) {
        // Trường hợp 1: Mật khẩu đã được hash bằng Argon2id ($argon2id$...)
        if stored_hash.starts_with("$argon2") {
            if let Ok(parsed_hash) = PasswordHash::new(stored_hash) {
                let is_valid = Argon2::default()
                    .verify_password(password.as_bytes(), &parsed_hash)
                    .is_ok();
                return (is_valid, None);
            }
            return (false, None);
        }

        // Trường hợp 2: Mật khẩu cũ được hash bằng Bcrypt ($2a$, $2b$...)
        if stored_hash.starts_with("$2") {
            if let Ok(is_valid) = bcrypt::verify(password, stored_hash) {
                if is_valid {
                    // Mật khẩu khớp -> Thực hiện rehash sang Argon2id ngay lập tức!
                    let new_argon2 = self.hash_password(password).ok();
                    return (true, new_argon2);
                }
            }
            return (false, None);
        }

        (false, None)
    }
}

// ==========================================
// 3. JWT Token Service
// ==========================================

pub struct JwtTokenService {
    secret: Vec<u8>,
    ttl_seconds: i64,
}

impl JwtTokenService {
    pub fn new(secret: &str, ttl_seconds: i64) -> Self {
        Self {
            secret: secret.as_bytes().to_vec(),
            ttl_seconds,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct JwtClaimsInternal {
    id: String,
    role: String,
    #[serde(rename = "sessionId", skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    exp: i64,
}

impl TokenService for JwtTokenService {
    fn generate_token(&self, user: &UserEntity, session_id: &str) -> Result<String, IdentityError> {
        let exp = Utc::now().timestamp() + self.ttl_seconds;
        let claims = JwtClaimsInternal {
            id: user.id.clone(),
            role: user.role.clone(),
            session_id: Some(session_id.to_string()),
            exp,
        };

        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(&self.secret),
        )
        .map_err(|e| IdentityError::InternalError(format!("JWT encode error: {}", e)))
    }

    fn validate_token(&self, token: &str) -> Result<TokenClaims, IdentityError> {
        let mut validation = Validation::default();
        validation.validate_exp = true;

        let token_data = decode::<JwtClaimsInternal>(
            token,
            &DecodingKey::from_secret(&self.secret),
            &validation,
        )
        .map_err(|e| IdentityError::Unauthorized(format!("Invalid token: {}", e)))?;

        Ok(TokenClaims {
            id: token_data.claims.id,
            role: token_data.claims.role,
            session_id: token_data.claims.session_id,
            exp: token_data.claims.exp,
        })
    }
}
