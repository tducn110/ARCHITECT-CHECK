//! # Payment Infrastructure Layer
//!
//! PostgreSQL SQLx Repository and In-Memory Test Repository implementing `PaymentRepository`.

use crate::application::PaymentRepository;
use crate::domain::{Order, PaymentError, UserEntitlement, VipPlan};
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::sync::RwLock;
use uuid::Uuid;

// ==========================================
// PostgreSQL Implementation
// ==========================================

pub struct PostgresPaymentRepository {
    pool: PgPool,
}

impl PostgresPaymentRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait::async_trait]
impl PaymentRepository for PostgresPaymentRepository {
    async fn list_active_plans(&self) -> Result<Vec<VipPlan>, PaymentError> {
        let rows = sqlx::query(
            r#"
            SELECT id, code, name, price, duration_days, is_active, sort_order
            FROM vip_plans
            WHERE is_active = TRUE
            ORDER BY sort_order ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|r| VipPlan {
                id: r.get("id"),
                code: r.get("code"),
                name: r.get("name"),
                price: r.get("price"),
                duration_days: r.get("duration_days"),
                is_active: r.get("is_active"),
                sort_order: r.get("sort_order"),
            })
            .collect())
    }

    async fn find_plan_by_code(&self, code: &str) -> Result<Option<VipPlan>, PaymentError> {
        let row = sqlx::query(
            r#"
            SELECT id, code, name, price, duration_days, is_active, sort_order
            FROM vip_plans
            WHERE code = $1 AND is_active = TRUE
            "#,
        )
        .bind(code)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(row.map(|r| VipPlan {
            id: r.get("id"),
            code: r.get("code"),
            name: r.get("name"),
            price: r.get("price"),
            duration_days: r.get("duration_days"),
            is_active: r.get("is_active"),
            sort_order: r.get("sort_order"),
        }))
    }

    async fn find_order_by_code(&self, order_code: &str) -> Result<Option<Order>, PaymentError> {
        let row = sqlx::query(
            r#"
            SELECT id, order_code, user_id, plan_code, plan_name, duration_days, amount,
                   payment_method, status, transfer_content, qr_code_url, transaction_id,
                   paid_at, expires_at, idempotency_key, created_at, ip_address, user_agent
            FROM orders
            WHERE order_code = $1
            "#,
        )
        .bind(order_code)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(row.map(map_order_row))
    }

    async fn find_order_by_idempotency_key(&self, key: &str) -> Result<Option<Order>, PaymentError> {
        let row = sqlx::query(
            r#"
            SELECT id, order_code, user_id, plan_code, plan_name, duration_days, amount,
                   payment_method, status, transfer_content, qr_code_url, transaction_id,
                   paid_at, expires_at, idempotency_key, created_at, ip_address, user_agent
            FROM orders
            WHERE idempotency_key = $1
            "#,
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(row.map(map_order_row))
    }

    async fn count_pending_orders(&self, ip_address: &str, user_id: &str) -> Result<i64, PaymentError> {
        let row = sqlx::query(
            r#"
            SELECT COUNT(*) as count
            FROM orders
            WHERE (ip_address = $1 OR user_id = $2)
              AND status = 'pending'
              AND created_at > NOW() - INTERVAL '10 minutes'
            "#,
        )
        .bind(ip_address)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        let count: i64 = row.get("count");
        Ok(count)
    }

    async fn create_order(&self, order: Order) -> Result<Order, PaymentError> {
        let row = sqlx::query(
            r#"
            INSERT INTO orders (order_code, user_id, plan_code, plan_name, duration_days, amount, payment_method, status, transfer_content, qr_code_url, idempotency_key, created_at, expires_at, ip_address, user_agent)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            RETURNING id, order_code, user_id, plan_code, plan_name, duration_days, amount, payment_method, status, transfer_content, qr_code_url, transaction_id, paid_at, expires_at, idempotency_key, created_at, ip_address, user_agent
            "#,
        )
        .bind(&order.order_code)
        .bind(&order.user_id)
        .bind(&order.plan_code)
        .bind(&order.plan_name)
        .bind(order.duration_days)
        .bind(order.amount)
        .bind(&order.payment_method)
        .bind(&order.status)
        .bind(&order.transfer_content)
        .bind(&order.qr_code_url)
        .bind(&order.idempotency_key)
        .bind(order.created_at)
        .bind(order.expires_at)
        .bind(&order.ip_address)
        .bind(&order.user_agent)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(map_order_row(row))
    }

    async fn is_transaction_logged(&self, transaction_id: &str) -> Result<bool, PaymentError> {
        let row = sqlx::query("SELECT 1 FROM webhook_logs WHERE transaction_id = $1 LIMIT 1")
            .bind(transaction_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(row.is_some())
    }

    async fn complete_order_and_grant_entitlement(
        &self,
        order: &Order,
        transaction_id: &str,
        payload_json: &serde_json::Value,
        ip_address: &str,
    ) -> Result<UserEntitlement, PaymentError> {
        let mut tx = self.pool.begin().await.map_err(|e| PaymentError::Database(e.to_string()))?;

        // 1. Log webhook
        sqlx::query(
            "INSERT INTO webhook_logs (transaction_id, payload, status, ip_address) VALUES ($1, $2, 'processed', $3)",
        )
        .bind(transaction_id)
        .bind(payload_json)
        .bind(ip_address)
        .execute(&mut *tx)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        // 2. Complete order
        let now = Utc::now();
        sqlx::query(
            "UPDATE orders SET status = 'completed', paid_at = $1, transaction_id = $2 WHERE id = $3",
        )
        .bind(now)
        .bind(transaction_id)
        .bind(order.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        // 3. Check existing entitlement to extend
        let existing_ent = sqlx::query(
            "SELECT vip_expires_at FROM user_entitlements WHERE user_id = $1",
        )
        .bind(&order.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        let current_expiry: Option<DateTime<Utc>> = existing_ent.and_then(|r| r.get("vip_expires_at"));
        let base_time = match current_expiry {
            Some(exp) if exp > now => exp,
            _ => now,
        };
        let new_expiry = base_time + Duration::days(order.duration_days as i64);

        // 4. Upsert user_entitlements
        let ent_row = sqlx::query(
            r#"
            INSERT INTO user_entitlements (user_id, is_vip, vip_expires_at, vip_plan, updated_at, created_at)
            VALUES ($1, TRUE, $2, $3, $4, $4)
            ON CONFLICT (user_id) DO UPDATE SET
                is_vip = TRUE,
                vip_expires_at = EXCLUDED.vip_expires_at,
                vip_plan = EXCLUDED.vip_plan,
                updated_at = EXCLUDED.updated_at
            RETURNING user_id, is_vip, vip_expires_at, vip_plan, updated_at, created_at
            "#,
        )
        .bind(&order.user_id)
        .bind(new_expiry)
        .bind(&order.plan_name)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        // 5. Write outbox event
        let event_id = format!("evt_{}", Uuid::new_v4());
        let event_payload = serde_json::json!({
            "userId": order.user_id,
            "orderCode": order.order_code,
            "planCode": order.plan_code,
            "planName": order.plan_name,
            "amount": order.amount,
            "durationDays": order.duration_days,
            "transactionId": transaction_id,
            "activatedAt": now.to_rfc3339(),
            "expiresAt": new_expiry.to_rfc3339()
        });

        sqlx::query(
            r#"
            INSERT INTO outbox_events (event_id, event_type, aggregate_id, payload, status)
            VALUES ($1, 'payment.subscription.activated', $2, $3, 'pending')
            "#,
        )
        .bind(&event_id)
        .bind(&order.order_code)
        .bind(&event_payload)
        .execute(&mut *tx)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        tx.commit().await.map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(UserEntitlement {
            user_id: ent_row.get("user_id"),
            is_vip: ent_row.get("is_vip"),
            vip_expires_at: ent_row.get("vip_expires_at"),
            vip_plan: ent_row.get("vip_plan"),
            updated_at: ent_row.get("updated_at"),
            created_at: ent_row.get("created_at"),
        })
    }

    async fn get_user_entitlement(&self, user_id: &str) -> Result<Option<UserEntitlement>, PaymentError> {
        let row = sqlx::query(
            r#"
            SELECT user_id, is_vip, vip_expires_at, vip_plan, updated_at, created_at
            FROM user_entitlements
            WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| PaymentError::Database(e.to_string()))?;

        Ok(row.map(|r| UserEntitlement {
            user_id: r.get("user_id"),
            is_vip: r.get("is_vip"),
            vip_expires_at: r.get("vip_expires_at"),
            vip_plan: r.get("vip_plan"),
            updated_at: r.get("updated_at"),
            created_at: r.get("created_at"),
        }))
    }
}

fn map_order_row(r: sqlx::postgres::PgRow) -> Order {
    Order {
        id: r.get("id"),
        order_code: r.get("order_code"),
        user_id: r.get("user_id"),
        plan_code: r.get("plan_code"),
        plan_name: r.get("plan_name"),
        duration_days: r.get("duration_days"),
        amount: r.get("amount"),
        payment_method: r.get("payment_method"),
        status: r.get("status"),
        transfer_content: r.get("transfer_content"),
        qr_code_url: r.get("qr_code_url"),
        transaction_id: r.get("transaction_id"),
        paid_at: r.get("paid_at"),
        expires_at: r.get("expires_at"),
        idempotency_key: r.get("idempotency_key"),
        created_at: r.get("created_at"),
        ip_address: r.get("ip_address"),
        user_agent: r.get("user_agent"),
    }
}

// ==========================================
// In-Memory Implementation (For Testing / Fast Isolation)
// ==========================================

pub struct InMemoryPaymentRepository {
    plans: RwLock<Vec<VipPlan>>,
    orders: RwLock<HashMap<String, Order>>,
    webhook_logs: RwLock<HashMap<String, serde_json::Value>>,
    entitlements: RwLock<HashMap<String, UserEntitlement>>,
}

impl Default for InMemoryPaymentRepository {
    fn default() -> Self {
        let initial_plans = vec![
            VipPlan {
                id: 1,
                code: "vip_1month".to_string(),
                name: "Gói VIP 1 Tháng".to_string(),
                price: 49000,
                duration_days: 30,
                is_active: true,
                sort_order: 1,
            },
            VipPlan {
                id: 2,
                code: "vip_3month".to_string(),
                name: "Gói VIP 3 Tháng".to_string(),
                price: 129000,
                duration_days: 90,
                is_active: true,
                sort_order: 2,
            },
            VipPlan {
                id: 3,
                code: "vip_1year".to_string(),
                name: "Gói VIP 1 Năm".to_string(),
                price: 459000,
                duration_days: 365,
                is_active: true,
                sort_order: 3,
            },
        ];

        Self {
            plans: RwLock::new(initial_plans),
            orders: RwLock::new(HashMap::new()),
            webhook_logs: RwLock::new(HashMap::new()),
            entitlements: RwLock::new(HashMap::new()),
        }
    }
}

impl InMemoryPaymentRepository {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait::async_trait]
impl PaymentRepository for InMemoryPaymentRepository {
    async fn list_active_plans(&self) -> Result<Vec<VipPlan>, PaymentError> {
        let plans = self.plans.read().unwrap();
        Ok(plans.clone())
    }

    async fn find_plan_by_code(&self, code: &str) -> Result<Option<VipPlan>, PaymentError> {
        let plans = self.plans.read().unwrap();
        Ok(plans.iter().find(|p| p.code.eq_ignore_ascii_case(code)).cloned())
    }

    async fn find_order_by_code(&self, order_code: &str) -> Result<Option<Order>, PaymentError> {
        let orders = self.orders.read().unwrap();
        Ok(orders.get(order_code).cloned())
    }

    async fn find_order_by_idempotency_key(&self, key: &str) -> Result<Option<Order>, PaymentError> {
        let orders = self.orders.read().unwrap();
        Ok(orders.values().find(|o| o.idempotency_key.as_deref() == Some(key)).cloned())
    }

    async fn count_pending_orders(&self, ip_address: &str, user_id: &str) -> Result<i64, PaymentError> {
        let orders = self.orders.read().unwrap();
        let now = Utc::now();
        let ten_minutes_ago = now - Duration::minutes(10);
        let count = orders
            .values()
            .filter(|o| {
                (o.ip_address.as_deref() == Some(ip_address) || o.user_id == user_id)
                    && o.status == "pending"
                    && o.created_at > ten_minutes_ago
            })
            .count() as i64;
        Ok(count)
    }

    async fn create_order(&self, mut order: Order) -> Result<Order, PaymentError> {
        let mut orders = self.orders.write().unwrap();
        order.id = (orders.len() + 1) as i32;
        orders.insert(order.order_code.clone(), order.clone());
        Ok(order)
    }

    async fn is_transaction_logged(&self, transaction_id: &str) -> Result<bool, PaymentError> {
        let logs = self.webhook_logs.read().unwrap();
        Ok(logs.contains_key(transaction_id))
    }

    async fn complete_order_and_grant_entitlement(
        &self,
        order: &Order,
        transaction_id: &str,
        payload_json: &serde_json::Value,
        _ip_address: &str,
    ) -> Result<UserEntitlement, PaymentError> {
        // 1. Log webhook
        {
            let mut logs = self.webhook_logs.write().unwrap();
            logs.insert(transaction_id.to_string(), payload_json.clone());
        }

        // 2. Update order
        let now = Utc::now();
        {
            let mut orders = self.orders.write().unwrap();
            if let Some(ord) = orders.get_mut(&order.order_code) {
                ord.status = "completed".to_string();
                ord.paid_at = Some(now);
                ord.transaction_id = Some(transaction_id.to_string());
            }
        }

        // 3. Update entitlement
        let mut ents = self.entitlements.write().unwrap();
        let current_exp = ents.get(&order.user_id).and_then(|e| e.vip_expires_at);
        let base_time = match current_exp {
            Some(exp) if exp > now => exp,
            _ => now,
        };
        let new_expiry = base_time + Duration::days(order.duration_days as i64);

        let entitlement = UserEntitlement {
            user_id: order.user_id.clone(),
            is_vip: true,
            vip_expires_at: Some(new_expiry),
            vip_plan: Some(order.plan_name.clone()),
            updated_at: now,
            created_at: now,
        };
        ents.insert(order.user_id.clone(), entitlement.clone());

        Ok(entitlement)
    }

    async fn get_user_entitlement(&self, user_id: &str) -> Result<Option<UserEntitlement>, PaymentError> {
        let ents = self.entitlements.read().unwrap();
        Ok(ents.get(user_id).cloned())
    }
}
