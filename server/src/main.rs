use quickmark_server::{
    auth::AuthService, build_router_with_auth, config::Config, init_pool, run_migrations,
};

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

    let (auth, generated_password) = AuthService::from_config(&cfg)?;
    auth.warmup().await;
    if let Some(password) = generated_password {
        println!("====================================================");
        println!("QuickMark 本机登录口令: {password}");
        println!("（可用 QUICKMARK_LOCAL_PASSWORD 指定固定口令）");
        println!("====================================================");
    }

    tracing::info!(
        addr = %cfg.bind_addr,
        mode = auth.mode(),
        "quickmark-server listening (LAN only)"
    );
    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    axum::serve(listener, build_router_with_auth(pool, auth)).await?;
    Ok(())
}
