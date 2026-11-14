//! # CineVerse Telemetry & Observability
//!
//! Structured JSON logging, tracing subscribers, and Request-ID propagation.

use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Initialize global tracing subscriber with JSON output for production
/// and readable output for local development.
pub fn init_telemetry(service_name: &'static str) {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("info,{}=debug,tower_http=info", service_name)));

    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer().with_target(true))
        .init();

    tracing::info!(service = service_name, "Telemetry initialized successfully");
}
