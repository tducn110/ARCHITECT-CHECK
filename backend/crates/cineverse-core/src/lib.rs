//! # CineVerse Core Primitive Types
//!
//! Technical primitives only. Strictly zero domain entities or database models.

use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

/// Safe integer representation of Vietnam Dong (VND).
///
/// Guaranteed zero floating-point inaccuracy. Exponent is 0 (VND has no fractional cents).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VndAmount(i64);

#[derive(Debug, Error)]
pub enum AmountError {
    #[error("Số tiền không được âm: {0}")]
    NegativeAmount(i64),
    #[error("Tràn số khi tính toán số tiền")]
    Overflow,
}

impl VndAmount {
    pub const ZERO: Self = Self(0);

    pub fn from_minor(amount: i64) -> Result<Self, AmountError> {
        if amount < 0 {
            return Err(AmountError::NegativeAmount(amount));
        }
        Ok(Self(amount))
    }

    pub fn as_minor(&self) -> i64 {
        self.0
    }

    pub fn checked_add(&self, other: Self) -> Result<Self, AmountError> {
        self.0
            .checked_add(other.0)
            .map(Self)
            .ok_or(AmountError::Overflow)
    }

    pub fn checked_sub(&self, other: Self) -> Result<Self, AmountError> {
        let res = self.0.checked_sub(other.0).ok_or(AmountError::Overflow)?;
        if res < 0 {
            return Err(AmountError::NegativeAmount(res));
        }
        Ok(Self(res))
    }
}

impl fmt::Display for VndAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} VND", self.0)
    }
}

/// Idempotency Key wrapper for mutating operations
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IdempotencyKey(String);

impl IdempotencyKey {
    pub fn new(key: impl Into<String>) -> Result<Self, &'static str> {
        let s = key.into();
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err("Idempotency key cannot be empty");
        }
        if trimmed.len() > 128 {
            return Err("Idempotency key exceeds 128 characters");
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Standard Paginated Request
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PageQuery {
    pub page: Option<u32>,
    pub limit: Option<u32>,
}

impl PageQuery {
    pub fn page_or_default(&self) -> u32 {
        self.page.unwrap_or(1).max(1)
    }

    pub fn limit_or_default(&self, max_limit: u32) -> u32 {
        self.limit.unwrap_or(24).clamp(1, max_limit)
    }

    pub fn offset(&self, max_limit: u32) -> u32 {
        (self.page_or_default() - 1) * self.limit_or_default(max_limit)
    }
}

/// Standard Paginated Response Envelope
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginatedResponse<T> {
    pub items: Vec<T>,
    pub total_items: i64,
    pub current_page: u32,
    pub total_pages: u32,
    pub limit: u32,
}

impl<T> PaginatedResponse<T> {
    pub fn new(items: Vec<T>, total_items: i64, page: u32, limit: u32) -> Self {
        let total_pages = if total_items == 0 || limit == 0 {
            1
        } else {
            ((total_items as f64) / (limit as f64)).ceil() as u32
        };

        Self {
            items,
            total_items,
            current_page: page,
            total_pages,
            limit,
        }
    }
}
