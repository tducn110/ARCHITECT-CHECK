//! # User Activity Service Entrypoint
//!
//! Composition Root / Dependency Injection for CineVerse User Activity Service.

use sqlx::postgres::PgPoolOptions;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use user_activity_service::application::ActivityServiceState;
use user_activity_service::infrastructure::PostgresActivityRepository;
use user_activity_service::interfaces;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Initialize Telemetry
    cineverse_telemetry::init_telemetry("user-activity-service");

    // 2. Load Configuration
    let database_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://cineverse_activity:activity_secret@localhost:5432/cineverse_activity".to_string()
    });
    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "5003".to_string())
        .parse()
        .unwrap_or(5003);

    // 3. Setup PostgreSQL Connection Pool
    tracing::info!("Connecting to PostgreSQL database (cineverse_activity)...");
    let pool = PgPoolOptions::new()
        .max_connections(30)
        .min_connections(5)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(60))
        .connect(&database_url)
        .await?;

    tracing::info!("Database connection pool established successfully");

    // 4. Assemble Hexagonal Architecture (Composition Root)
    let repo = Arc::new(PostgresActivityRepository::new(pool.clone()));
    let gateway_public_key = std::env::var("CINEVERSE_GATEWAY_PUBLIC_KEY_HEX")
        .ok()
        .and_then(|hex_str| cineverse_context::decode_hex_public_key(&hex_str).ok());

    if gateway_public_key.is_some() {
        tracing::info!("Loaded Ed25519 Gateway Public Key for x-cineverse-context verification");
    } else {
        tracing::warn!("CINEVERSE_GATEWAY_PUBLIC_KEY_HEX not set; relying on transitional fallback");
    }

    let state = ActivityServiceState::new(repo).with_gateway_public_key(gateway_public_key);

    // 5. Setup HTTP Router with Tower Middleware
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = interfaces::router(state)
        .merge(user_activity_service::admin::router(pool))
        .layer(TraceLayer::new_for_http())
        .layer(cors);

    // 6. Start Axum Server with Graceful Shutdown
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!(listen_addr = %addr, "Starting CineVerse User Activity Service");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("User Activity Service shutdown complete");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("Failed to listen for Ctrl+C signal");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("Failed to listen for SIGTERM signal")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            tracing::info!("Received Ctrl+C signal, initiating graceful shutdown");
        },
        _ = terminate => {
            tracing::info!("Received SIGTERM signal, initiating graceful shutdown");
        },
    }
}
