//! # Identity Service Entrypoint
//!
//! Composition Root / Dependency Injection for CineVerse Identity Microservice.

use identity_service::application::IdentityServiceState;
use identity_service::infrastructure::{HybridPasswordService, JwtTokenService, PostgresUserRepository};
use identity_service::interfaces::router;
use sqlx::postgres::PgPoolOptions;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Khởi tạo Telemetry
    cineverse_telemetry::init_telemetry("identity-service");

    // 2. Nạp cấu hình từ môi trường
    let database_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://identity_admin:identity_secure_password@localhost:5432/cineverse_identity".to_string()
    });
    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "5001".to_string())
        .parse()
        .unwrap_or(5001);
    let jwt_secret = std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "cineverse-v2-dev-secret-key-change-in-prod".to_string());
    let jwt_ttl_seconds: i64 = std::env::var("JWT_TTL_SECONDS")
        .unwrap_or_else(|_| (7 * 24 * 3600).to_string())
        .parse()
        .unwrap_or(7 * 24 * 3600);

    // 3. Khởi tạo Connection Pool PostgreSQL
    tracing::info!("Đang kết nối cơ sở dữ liệu PostgreSQL cineverse_identity...");
    let pool = PgPoolOptions::new()
        .max_connections(25)
        .min_connections(3)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(60))
        .connect(&database_url)
        .await?;

    tracing::info!("Kết nối cơ sở dữ liệu cineverse_identity thành công");

    // 4. Lắp ráp kiến trúc Lục giác (Hexagonal Assembly)
    let repo = Arc::new(PostgresUserRepository::new(pool.clone()));
    let password_svc = Arc::new(HybridPasswordService::new());
    let token_svc = Arc::new(JwtTokenService::new(&jwt_secret, jwt_ttl_seconds));

    let state = IdentityServiceState::new(repo, password_svc, token_svc);

    // 5. Cấu hình HTTP Router
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = router(state)
        .merge(identity_service::admin::router(pool))
        .layer(TraceLayer::new_for_http())
        .layer(cors);

    // 6. Lắng nghe HTTP Server kèm Graceful Shutdown
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!(address = %addr, "Identity Service (Rust Axum) đang phục vụ tại cổng {}", port);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("Identity Service đã tắt an toàn (Graceful Shutdown)");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("Không thể cài đặt Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("Không thể cài đặt SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
