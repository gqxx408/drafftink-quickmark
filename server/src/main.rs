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

    tracing::info!(addr = %cfg.bind_addr, "quickmark-server listening (LAN only)");
    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    axum::serve(listener, build_router(pool)).await?;
    Ok(())
}
