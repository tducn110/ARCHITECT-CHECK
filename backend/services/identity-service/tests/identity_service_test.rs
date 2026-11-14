use async_trait::async_trait;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use identity_service::application::{
    IdentityServiceState, PasswordService, UserRepository,
};
use identity_service::domain::{IdentityError, SecurityAuditLogEntity, UserEntity};
use identity_service::infrastructure::{HybridPasswordService, JwtTokenService};
use identity_service::interfaces::router;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

struct MockUserRepo {
    users: Arc<Mutex<Vec<UserEntity>>>,
    audit_logs: Arc<Mutex<Vec<SecurityAuditLogEntity>>>,
}

impl MockUserRepo {
    fn new() -> Self {
        Self {
            users: Arc::new(Mutex::new(Vec::new())),
            audit_logs: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl UserRepository for MockUserRepo {
    async fn find_by_id(&self, id: &str) -> Result<Option<UserEntity>, IdentityError> {
        let lock = self.users.lock().unwrap();
        Ok(lock.iter().find(|u| u.id == id).cloned())
    }

    async fn find_by_email_or_username(&self, identifier: &str) -> Result<Option<UserEntity>, IdentityError> {
        let lock = self.users.lock().unwrap();
        Ok(lock
            .iter()
            .find(|u| u.email == identifier || u.username == identifier)
            .cloned())
    }

    async fn create_user(&self, user: &UserEntity) -> Result<UserEntity, IdentityError> {
        let mut lock = self.users.lock().unwrap();
        lock.push(user.clone());
        Ok(user.clone())
    }

    async fn update_active_session(&self, user_id: &str, session_id: Option<&str>) -> Result<(), IdentityError> {
        let mut lock = self.users.lock().unwrap();
        if let Some(user) = lock.iter_mut().find(|u| u.id == user_id) {
            user.active_session_id = session_id.map(|s| s.to_string());
        }
        Ok(())
    }

    async fn update_password(&self, user_id: &str, new_hash: &str) -> Result<(), IdentityError> {
        let mut lock = self.users.lock().unwrap();
        if let Some(user) = lock.iter_mut().find(|u| u.id == user_id) {
            user.password = new_hash.to_string();
        }
        Ok(())
    }

    async fn update_onboarding(&self, user_id: &str, preferences: serde_json::Value, age: Option<i32>) -> Result<UserEntity, IdentityError> {
        let mut lock = self.users.lock().unwrap();
        let user = lock.iter_mut().find(|u| u.id == user_id).ok_or_else(|| IdentityError::UserNotFound(user_id.to_string()))?;
        user.preferences = preferences;
        user.age = age;
        Ok(user.clone())
    }

    async fn expire_vip(&self, user_id: &str) -> Result<(), IdentityError> {
        let mut lock = self.users.lock().unwrap();
        if let Some(user) = lock.iter_mut().find(|u| u.id == user_id) {
            user.is_vip = false;
            user.vip_plan = None;
        }
        Ok(())
    }

    async fn record_audit_log(&self, log: &SecurityAuditLogEntity) -> Result<(), IdentityError> {
        let mut lock = self.audit_logs.lock().unwrap();
        lock.push(log.clone());
        Ok(())
    }

    async fn count_recent_audit_events(&self, ip: &str, event_type: &str, _minutes: i64) -> Result<i64, IdentityError> {
        let lock = self.audit_logs.lock().unwrap();
        let count = lock
            .iter()
            .filter(|l| l.ip_address == ip && l.event_type == event_type)
            .count() as i64;
        Ok(count)
    }

    async fn list_audit_logs(&self, limit: u32, offset: u32) -> Result<(Vec<SecurityAuditLogEntity>, i64), IdentityError> {
        let lock = self.audit_logs.lock().unwrap();
        let total = lock.len() as i64;
        let logs = lock
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .cloned()
            .collect();
        Ok((logs, total))
    }
}

#[tokio::test]
async fn test_transparent_rehash_from_legacy_bcrypt() {
    let pw_svc = HybridPasswordService::new();
    let raw_password = "SecurePassword123!";

    // Mật khẩu Bcrypt $2b$10$ tạo sẵn
    let salt = bcrypt::DEFAULT_COST;
    let legacy_bcrypt_hash = bcrypt::hash(raw_password, salt).unwrap();
    assert!(legacy_bcrypt_hash.starts_with("$2b$"));

    // Xác thực bằng HybridPasswordService
    let (is_valid, new_argon2) = pw_svc.verify_and_rehash(raw_password, &legacy_bcrypt_hash);
    assert!(is_valid, "Xác minh bcrypt thất bại");
    assert!(new_argon2.is_some(), "Không sinh hash Argon2id mới");

    let new_hash = new_argon2.unwrap();
    assert!(new_hash.starts_with("$argon2id$"), "Hash mới không phải Argon2id");

    // Xác thực lại bằng hash Argon2id mới
    let (is_valid_argon2, rehash_again) = pw_svc.verify_and_rehash(raw_password, &new_hash);
    assert!(is_valid_argon2, "Xác minh Argon2id thất bại");
    assert!(rehash_again.is_none(), "Argon2id không cần rehash lần hai");

    // Thử với mật khẩu sai
    let (wrong_pw_valid, _) = pw_svc.verify_and_rehash("WrongPassword", &new_hash);
    assert!(!wrong_pw_valid, "Mật khẩu sai nhưng lại hợp lệ");
}

#[tokio::test]
async fn test_single_active_session_enforcement() {
    let repo = Arc::new(MockUserRepo::new());
    let password_svc = Arc::new(HybridPasswordService::new());
    let token_svc = Arc::new(JwtTokenService::new("test-jwt-secret-key-1234567890", 3600));

    let state = IdentityServiceState::new(repo.clone(), password_svc, token_svc);
    let app = router(state);

    // 1. Đăng ký tài khoản
    let reg_body = serde_json::json!({
        "username": "tester",
        "email": "tester@cineverse.io",
        "password": "Password123!"
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/register")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&reg_body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::CREATED);

    // 2. Thiết bị 1 đăng nhập -> Nhận Token 1
    let login_body = serde_json::json!({
        "identifier": "tester",
        "password": "Password123!"
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&login_body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body_bytes = res.into_body().collect().await.unwrap().to_bytes();
    let login1_res: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    let token1 = login1_res["token"].as_str().unwrap().to_string();

    // 3. Thiết bị 1 xác thực session -> Hợp lệ
    let val1_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/internal/validate-session")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&serde_json::json!({ "token": token1 })).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(val1_res.status(), StatusCode::OK);

    // 4. Thiết bị 2 đăng nhập -> Nhận Token 2 (Thu hồi phiên của Thiết bị 1)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&login_body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    let body_bytes = res.into_body().collect().await.unwrap().to_bytes();
    let login2_res: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    let token2 = login2_res["token"].as_str().unwrap().to_string();

    // 5. Thiết bị 1 xác thực lại -> BỊ THU HỒI (UNAUTHORIZED - 401)
    let val_old_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/internal/validate-session")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&serde_json::json!({ "token": token1 })).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(val_old_res.status(), StatusCode::UNAUTHORIZED);
    let body_bytes = val_old_res.into_body().collect().await.unwrap().to_bytes();
    let val_old_json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(val_old_json["valid"], false);
    assert_eq!(val_old_json["message"], "Session superseded by newer login");

    // 6. Thiết bị 2 xác thực -> HỢP LỆ (OK - 200)
    let val_new_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/internal/validate-session")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&serde_json::json!({ "token": token2 })).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(val_new_res.status(), StatusCode::OK);
}
