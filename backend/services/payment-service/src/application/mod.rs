//! # Payment Application Layer
//!
//! Hexagonal use-cases, SePay Webhook verification, VietQR generation, and transactional outbox.

use crate::domain::{Order, PaymentError, UserEntitlement, VipPlan};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::sync::Arc;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

// ==========================================
// Contract DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanDto {
    #[serde(rename = "planId")]
    pub plan_id: Uuid,
    pub name: String,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
    pub currency: String,
    #[serde(rename = "durationDays")]
    pub duration_days: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListPlansResponse {
    pub plans: Vec<PlanDto>,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePaymentResponse {
    #[serde(rename = "orderId")]
    pub order_id: Uuid,
    pub status: String,
    #[serde(rename = "checkoutUrl", skip_serializing_if = "Option::is_none")]
    pub checkout_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckEntitlementResponse {
    pub allowed: bool,
    #[serde(rename = "validUntil")]
    pub valid_until: Option<DateTime<Utc>>,
    #[serde(rename = "reasonCode")]
    pub reason_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankConfig {
    pub bank_id: String,
    pub bank_account: String,
    pub bank_account_name: String,
}

impl Default for BankConfig {
    fn default() -> Self {
        Self {
            bank_id: "MBBank".to_string(),
            bank_account: "0987654321".to_string(),
            bank_account_name: "CINEVERSE VIP".to_string(),
        }
    }
}

// ==========================================
// Repository Port
// ==========================================

#[async_trait::async_trait]
pub trait PaymentRepository: Send + Sync {
    async fn list_active_plans(&self) -> Result<Vec<VipPlan>, PaymentError>;
    async fn find_plan_by_code(&self, code: &str) -> Result<Option<VipPlan>, PaymentError>;
    async fn find_order_by_code(&self, order_code: &str) -> Result<Option<Order>, PaymentError>;
    async fn find_order_by_idempotency_key(&self, key: &str) -> Result<Option<Order>, PaymentError>;
    async fn count_pending_orders(&self, ip_address: &str, user_id: &str) -> Result<i64, PaymentError>;
    async fn create_order(&self, order: Order) -> Result<Order, PaymentError>;
    async fn is_transaction_logged(&self, transaction_id: &str) -> Result<bool, PaymentError>;
    async fn complete_order_and_grant_entitlement(
        &self,
        order: &Order,
        transaction_id: &str,
        payload_json: &serde_json::Value,
        ip_address: &str,
    ) -> Result<UserEntitlement, PaymentError>;
    async fn get_user_entitlement(&self, user_id: &str) -> Result<Option<UserEntitlement>, PaymentError>;
}

// ==========================================
// Application Service State & Logic
// ==========================================

#[derive(Clone)]
pub struct PaymentServiceState {
    pub repo: Arc<dyn PaymentRepository>,
    pub bank_config: BankConfig,
    pub webhook_secret: String,
    pub gateway_public_key: Option<[u8; 32]>,
}

impl PaymentServiceState {
    pub fn new(repo: Arc<dyn PaymentRepository>) -> Self {
        let bank_config = BankConfig {
            bank_id: std::env::var("BANK_ID").unwrap_or_else(|_| "MBBank".into()),
            bank_account: std::env::var("BANK_ACCOUNT").unwrap_or_else(|_| "0987654321".into()),
            bank_account_name: std::env::var("BANK_ACCOUNT_NAME")
                .unwrap_or_else(|_| "CINEVERSE VIP".into())
                .to_uppercase(),
        };
        let webhook_secret = std::env::var("SEPAY_WEBHOOK_SECRET")
            .or_else(|_| std::env::var("SEPAY_API_KEY"))
            .unwrap_or_default();

        Self {
            repo,
            bank_config,
            webhook_secret,
            gateway_public_key: None,
        }
    }

    pub fn with_gateway_public_key(mut self, public_key: Option<[u8; 32]>) -> Self {
        self.gateway_public_key = public_key;
        self
    }

    pub fn with_webhook_secret(mut self, secret: impl Into<String>) -> Self {
        self.webhook_secret = secret.into();
        self
    }

    /// BILL-01: ListPlans
    pub async fn list_plans(&self) -> Result<ListPlansResponse, PaymentError> {
        let plans = self.repo.list_active_plans().await?;
        let dtos = plans
            .into_iter()
            .map(|p| {
                // ponytail: Deterministic plan UUID from code maintains contract stability
                let plan_id = Uuid::new_v5(&Uuid::NAMESPACE_OID, p.code.as_bytes());
                PlanDto {
                    plan_id,
                    name: p.name,
                    amount_minor: p.price as i64,
                    currency: "VND".to_string(),
                    duration_days: p.duration_days,
                }
            })
            .collect();

        Ok(ListPlansResponse {
            plans: dtos,
            currency: "VND".to_string(),
        })
    }

    /// BILL-02: CreatePayment / Order with Idempotency Key
    pub async fn create_order(
        &self,
        user_id: &str,
        plan_identifier: &str,
        payment_method: Option<&str>,
        idempotency_key: Option<&str>,
        client_ip: &str,
        user_agent: &str,
    ) -> Result<Order, PaymentError> {
        // 1. Idempotency Check nếu có Idempotency-Key
        if let Some(key) = idempotency_key {
            if let Some(existing) = self.repo.find_order_by_idempotency_key(key).await? {
                // ponytail: Check payload match - if same user & plan, replay result
                if existing.user_id == user_id
                    && (existing.plan_code.eq_ignore_ascii_case(plan_identifier)
                        || Uuid::new_v5(&Uuid::NAMESPACE_OID, existing.plan_code.as_bytes()).to_string() == plan_identifier)
                {
                    return Ok(existing);
                } else {
                    return Err(PaymentError::IdempotencyConflict(format!(
                        "Idempotency-Key '{}' đã được sử dụng với payload khác",
                        key
                    )));
                }
            }
        }

        // 2. Anti-Spam / Rate Limit: Tối đa 5 pending orders trong 10 phút
        let is_local_ip = client_ip == "127.0.0.1"
            || client_ip == "::1"
            || client_ip.starts_with("172.")
            || client_ip.starts_with("10.");
        if !is_local_ip {
            let pending_count = self.repo.count_pending_orders(client_ip, user_id).await?;
            if pending_count >= 5 {
                return Err(PaymentError::TooManyRequests(
                    "Bạn đã tạo quá nhiều đơn hàng chưa thanh toán. Vui lòng hoàn tất đơn hàng trước đó hoặc chờ 10 phút."
                        .into(),
                ));
            }
        }

        // 3. Resolve Plan
        let plan = if let Ok(uuid) = Uuid::parse_str(plan_identifier) {
            // Match against active plans
            let plans = self.repo.list_active_plans().await?;
            plans
                .into_iter()
                .find(|p| Uuid::new_v5(&Uuid::NAMESPACE_OID, p.code.as_bytes()) == uuid)
        } else {
            self.repo.find_plan_by_code(plan_identifier).await?
        }
        .ok_or_else(|| PaymentError::NotFound("Gói VIP không tồn tại hoặc đã tạm dừng".into()))?;

        // 4. Generate Order Code & Transfer Content
        let random_suffix: String = (0..8)
            .map(|_| {
                let idx = rand::random::<usize>() % 36;
                b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[idx] as char
            })
            .collect();
        let order_code = format!("CV{}", random_suffix);
        let transfer_content = order_code.clone();

        // 5. Generate VietQR URL
        let encoded_acc_name = self.bank_config.bank_account_name.replace(' ', "%20");
        let qr_code_url = format!(
            "https://img.vietqr.io/image/{}-{}-compact2.png?amount={}&addInfo={}&accountName={}",
            self.bank_config.bank_id,
            self.bank_config.bank_account,
            plan.price,
            transfer_content,
            encoded_acc_name
        );

        let method = payment_method.unwrap_or("vietqr").to_string();
        let now = Utc::now();
        let expires_at = now + Duration::minutes(15);

        let order = Order {
            id: 0,
            order_code,
            user_id: user_id.to_string(),
            plan_code: plan.code,
            plan_name: plan.name,
            duration_days: plan.duration_days,
            amount: plan.price,
            payment_method: method,
            status: "pending".to_string(),
            transfer_content: Some(transfer_content),
            qr_code_url: Some(qr_code_url),
            transaction_id: None,
            paid_at: None,
            expires_at: Some(expires_at),
            idempotency_key: idempotency_key.map(|k| k.to_string()),
            created_at: now,
            ip_address: Some(client_ip.to_string()),
            user_agent: Some(user_agent.to_string()),
        };

        self.repo.create_order(order).await
    }

    /// BILL-03: Process SePay Webhook
    pub async fn process_sepay_webhook(
        &self,
        raw_body: &[u8],
        body_json: &serde_json::Value,
        signature_header: Option<&str>,
        timestamp_header: Option<&str>,
        client_ip: &str,
    ) -> Result<String, PaymentError> {
        // 1. SEC-03 & SEC-04: HMAC & Anti-Replay. Fail-closed: không có secret thì không chấp nhận webhook nào.
        if self.webhook_secret.is_empty() {
            return Err(PaymentError::Unauthorized(
                "SEPAY_WEBHOOK_SECRET chưa được cấu hình, từ chối Webhook".into(),
            ));
        }
        {
            let sig_hdr = signature_header.ok_or_else(|| {
                PaymentError::Unauthorized("Thiếu chữ ký xác thực Webhook SePay".into())
            })?;

            if let Some(ts_str) = timestamp_header {
                if let Ok(ts) = ts_str.parse::<i64>() {
                    let now = Utc::now().timestamp();
                    if (now - ts).abs() > 300 {
                        return Err(PaymentError::AntiReplayViolation(
                            "Yêu cầu Webhook đã hết hạn (Timestamp Anti-Replay violation)".into(),
                        ));
                    }
                }
            }

            // Clean header "Apikey ..."
            let clean_sig = sig_hdr.trim_start_matches("Apikey ").trim_start_matches("apikey ").trim();

            let mut mac = HmacSha256::new_from_slice(self.webhook_secret.as_bytes())
                .map_err(|e| PaymentError::Internal(e.to_string()))?;
            mac.update(raw_body);
            let expected_bytes = mac.finalize().into_bytes();
            let expected_hex = hex::encode(expected_bytes);

            let is_valid = if clean_sig.len() == expected_hex.len() {
                clean_sig.eq_ignore_ascii_case(&expected_hex)
            } else {
                // Static API Key fallback mode
                clean_sig == self.webhook_secret
            };

            if !is_valid {
                return Err(PaymentError::InvalidSignature("Chữ ký Webhook SePay không hợp lệ".into()));
            }
        }

        // 2. Parse payload fields
        let content = body_json
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let transfer_amount = body_json
            .get("transferAmount")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .unwrap_or(0) as i32;
        let transaction_id = body_json
            .get("id")
            .map(|v| v.to_string().trim_matches('"').to_string())
            .or_else(|| body_json.get("referenceCode").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| format!("SEPAY_{}", Utc::now().timestamp_millis()));

        // 3. SEC-05: Idempotency Check on transaction_id
        if self.repo.is_transaction_logged(&transaction_id).await? {
            tracing::info!(transaction_id = %transaction_id, "Giao dịch SePay đã ghi nhận trước đó (Idempotent OK)");
            return Ok("Giao dịch đã được ghi nhận trước đó (Idempotent Success)".into());
        }

        // 4. Extract Order Code dạng CV...
        let content_upper = content.to_uppercase();
        let order_code = extract_order_code(&content_upper)
            .ok_or_else(|| PaymentError::InvalidInput("Nội dung chuyển khoản không chứa mã đơn hàng CineVerse".into()))?;

        let order = self
            .repo
            .find_order_by_code(&order_code)
            .await?
            .ok_or_else(|| PaymentError::NotFound(format!("Không tìm thấy đơn hàng {}", order_code)))?;

        if order.status == "completed" {
            return Ok("Đơn hàng đã hoàn thành trước đó".into());
        }

        // 5. Check transfer amount
        if transfer_amount < order.amount {
            return Err(PaymentError::InsufficientAmount {
                expected: order.amount,
                actual: transfer_amount,
            });
        }

        // 6. Complete order & grant entitlement in 1 atomic transaction
        self.repo
            .complete_order_and_grant_entitlement(&order, &transaction_id, body_json, client_ip)
            .await?;

        Ok("Xác thực thanh toán thành công và đã kích hoạt gói VIP".into())
    }

    /// INT-03: CheckEntitlement
    pub async fn check_entitlement(&self, user_id: &str, _content_scope: &str) -> Result<CheckEntitlementResponse, PaymentError> {
        let ent = self.repo.get_user_entitlement(user_id).await?;

        match ent {
            Some(e) if e.is_vip => {
                let now = Utc::now();
                if let Some(exp) = e.vip_expires_at {
                    if exp > now {
                        return Ok(CheckEntitlementResponse {
                            allowed: true,
                            valid_until: Some(exp),
                            reason_code: "VIP_SUBSCRIPTION_ACTIVE".to_string(),
                        });
                    }
                }
                Ok(CheckEntitlementResponse {
                    allowed: false,
                    valid_until: e.vip_expires_at,
                    reason_code: "VIP_SUBSCRIPTION_EXPIRED".to_string(),
                })
            }
            _ => Ok(CheckEntitlementResponse {
                allowed: false,
                valid_until: None,
                reason_code: "NO_ACTIVE_SUBSCRIPTION".to_string(),
            }),
        }
    }
}

fn extract_order_code(content: &str) -> Option<String> {
    let re_start = content.find("CV")?;
    let slice = &content[re_start..];
    let mut len = 2;
    for ch in slice[2..].chars() {
        if ch.is_ascii_alphanumeric() && len < 16 {
            len += 1;
        } else {
            break;
        }
    }
    if len >= 8 {
        Some(slice[..len].to_string())
    } else {
        None
    }
}
