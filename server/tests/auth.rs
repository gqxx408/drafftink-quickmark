//! Bearer 验签链路集成测试（P0 身份收敛）。
//! 测试内起真实 drafftink-id 服务（独立密钥环），走完整 HTTP 回环：
//! JWKS 拉取 → 验签 → 身份注入，与 netdisk 同一测试模式。

use std::sync::Arc;

use axum::http::StatusCode;
use axum::routing::get;
use axum::{Extension, Json, Router};
use drafftink_contracts::{Actor, ActorRole, Capability, Scope};
use drafftink_id::keys::KeyRing;
use drafftink_id::store::SqliteStore;
use drafftink_id::token::TokenService;
use drafftink_id_client::JwksVerifier;
use quickmark_server::auth::{AuthService, require_actor};

const ISSUER: &str = "drafftink-id";

struct TestId {
    base_url: String,
    tokens: Arc<TokenService>,
}

/// 在随机端口起真实 id 服务（内存 SQLite + 独立临时密钥环）。
async fn start_id_service() -> TestId {
    let key_dir = std::env::temp_dir().join(format!("qm-id-keys-{}", uuid::Uuid::new_v4()));
    let keys = Arc::new(KeyRing::open(&key_dir).expect("keyring"));
    std::fs::remove_dir_all(&key_dir).ok();
    let tokens = Arc::new(TokenService::new(
        keys,
        ISSUER.to_owned(),
        900,
        3600,
        vec!["quickmark".to_owned(), "drive".to_owned()],
    ));
    let store = Arc::new(SqliteStore::open(":memory:").expect("store"));
    let config = Arc::new(drafftink_id::Config {
        bind: "127.0.0.1:0".into(),
        db_path: ":memory:".into(),
        key_dir: ":memory:".into(),
        issuer: ISSUER.to_owned(),
        access_ttl_secs: 900,
        capability_ttl_secs: 3600,
        allowed_audiences: vec!["quickmark".to_owned(), "drive".to_owned()],
    });
    let app = drafftink_id::api::router(drafftink_id::api::AppState {
        store,
        tokens: tokens.clone(),
        config,
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    TestId { base_url, tokens }
}

fn teacher() -> Actor {
    Actor::new("teacher-1", ActorRole::Teacher, Scope::new("school-1"))
}

async fn test_app(id: &TestId) -> Router {
    let auth = Arc::new(JwksVerifier::new(
        format!("{}/.well-known/jwks.json", id.base_url),
        ISSUER,
        "quickmark",
    ));
    auth.refresh().await.expect("JWKS 预热");
    let auth = AuthService::from_jwks(auth);
    Router::new()
        .route(
            "/api/ping",
            get(|Extension(actor): Extension<Actor>| async move {
                Json(serde_json::json!({ "id": actor.id }))
            }),
        )
        .with_state(auth.clone())
        .route_layer(axum::middleware::from_fn_with_state(auth, require_actor))
}

async fn get_with_token(app: Router, token: Option<&str>) -> (StatusCode, serde_json::Value) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let mut req = reqwest::Client::new().get(format!("http://{addr}/api/ping"));
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    let resp = req.send().await.unwrap();
    let status = resp.status();
    let body = resp.json().await.unwrap_or_else(|_| serde_json::json!({}));
    (status, body)
}

#[tokio::test]
async fn valid_token_passes_and_injects_actor() {
    let id = start_id_service().await;
    let app = test_app(&id).await;
    let token = id
        .tokens
        .issue_access(&teacher(), "quickmark")
        .unwrap()
        .token;
    let (status, body) = get_with_token(app, Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], "teacher-1");
}

#[tokio::test]
async fn missing_and_invalid_tokens_are_rejected() {
    let id = start_id_service().await;
    let app = test_app(&id).await;

    let (status, body) = get_with_token(app.clone(), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], 40101);

    let (status, body) = get_with_token(app, Some("not-a-jwt")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], 40101);
}

#[tokio::test]
async fn wrong_audience_token_is_rejected() {
    let id = start_id_service().await;
    let app = test_app(&id).await;
    // 同签发者、同密钥，但受众是 drive——串用到 quickmark 必须被拒。
    let token = id.tokens.issue_access(&teacher(), "drive").unwrap().token;
    let (status, body) = get_with_token(app, Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], 40101);
}

/// 编译期哨兵：确保卡券签发链路与本服务受众兼容（与 id 服务同密钥验证受众绑定）。
#[tokio::test]
async fn capability_for_quickmark_audience_is_issuable() {
    let id = start_id_service().await;
    let (issued, claims) = id
        .tokens
        .issue_capability(
            &teacher(),
            "quickmark",
            Capability::Editor,
            Some("batch-1"),
            Some(600),
        )
        .unwrap();
    assert_eq!(claims.aud, "quickmark");
    assert!(id
        .tokens
        .verify_capability(&issued.token, "quickmark", Some("batch-1"))
        .is_ok());
}
