//! 登录闭环集成测试：本机口令模式无需 PG / drafftink-id 即可跑通
//! POST /api/auth/login → Bearer → GET /api/auth/me → 业务路由鉴权放行。

use quickmark_server::{
    auth::AuthService, build_router_with_auth, config::{AuthMode, Config},
};
use sqlx::postgres::PgPoolOptions;

fn cfg(mode: AuthMode) -> Config {
    Config {
        database_url: "postgres://postgres:postgres@127.0.0.1:5432/quickmark".into(),
        bind_addr: "127.0.0.1:0".into(),
        id_base_url: "http://127.0.0.1:8100".into(),
        id_issuer: "drafftink-id".into(),
        audience: "quickmark".into(),
        auth_mode: mode,
        local_password: Some("teacher-pw".into()),
        local_secret: Some("test-local-secret".into()),
        token_ttl_secs: 3600,
        data_dir: std::env::temp_dir()
            .join(format!("qm-login-test-{}", uuid::Uuid::new_v4()))
            .to_string_lossy()
            .into_owned(),
    }
}

#[tokio::test]
async fn local_login_grants_access_to_business_routes() {
    let cfg = cfg(AuthMode::Local);
    let (auth, generated) = AuthService::from_config(&cfg).expect("auth");
    assert_eq!(auth.mode(), "local");
    assert!(generated.is_none(), "已配置固定口令时不应随机生成");

    let pool = PgPoolOptions::new()
        .connect_lazy(&cfg.database_url)
        .expect("lazy pool");
    let app = build_router_with_auth(pool, auth.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // 1. 未登录访问业务路由 → 401
    let resp = client.get(format!("{base}/api/templates")).send().await.unwrap();
    assert_eq!(resp.status(), 401);

    // 2. 错误口令 → 401
    let resp = client
        .post(format!("{base}/api/auth/login"))
        .json(&serde_json::json!({ "password": "wrong" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);

    // 3. 正确口令 → 拿到 token
    let resp = client
        .post(format!("{base}/api/auth/login"))
        .json(&serde_json::json!({ "password": "teacher-pw" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["code"], 0);
    assert_eq!(body["data"]["mode"], "local");
    assert_eq!(body["data"]["tokenType"], "Bearer");
    let token = body["data"]["accessToken"].as_str().unwrap();

    // 4. Bearer 访问 /api/auth/me → 身份与模式
    let resp = client
        .get(format!("{base}/api/auth/me"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["mode"], "local");
    assert_eq!(body["data"]["actor"]["id"], "local-teacher");

    // 5. 业务路由已过鉴权（无 PG 时会到数据库层 500，而不是 401）
    let resp = client
        .get(format!("{base}/api/templates"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_ne!(resp.status(), 401, "有效 token 应通过鉴权中间件");

    // 6. 篡改 token → 401
    let mut parts: Vec<&str> = token.split('.').collect();
    parts[2] = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let resp = client
        .get(format!("{base}/api/auth/me"))
        .bearer_auth(parts.join("."))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn id_mode_is_selectable() {
    let cfg = cfg(AuthMode::Id);
    let (auth, generated) = AuthService::from_config(&cfg).unwrap();
    assert_eq!(auth.mode(), "id");
    assert!(generated.is_none());
    // 无 id 服务时，本机口令不应被接受
    assert!(auth
        .login(quickmark_server::auth::LoginRequest {
            username: Some("teacher".into()),
            password: "teacher-pw".into(),
        })
        .await
        .is_err());
}
