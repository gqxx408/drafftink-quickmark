use std::sync::Arc;

use drafftink_id_client::JwksVerifier;
use quickmark_server::{build_router, config::Config, init_pool, run_migrations};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cfg = Config::from_env();
    let pool = init_pool(&cfg.database_url).await?;
    run_migrations(&pool).await?;

    // 统一身份验签：只拿 drafftink-id 的 JWKS 公钥，本服务不持任何签名私钥。
    let jwks_url = format!(
        "{}/.well-known/jwks.json",
        cfg.id_base_url.trim_end_matches('/')
    );
    let auth = Arc::new(JwksVerifier::new(jwks_url, cfg.id_issuer.clone(), cfg.audience.clone()));
    if let Err(err) = auth.refresh().await {
        tracing::warn!(%err, "JWKS 预热失败，将在首个请求时重试");
    }

    tracing::info!(addr = %cfg.bind_addr, "quickmark-server listening (LAN only)");
    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    axum::serve(listener, build_router(pool, auth)).await?;
    Ok(())
}
