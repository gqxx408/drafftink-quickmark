//! 第 4 步集成验证：异步任务进度、考试状态流转、主观题回看/改分/打回。
//! 需要本地 PG（DATABASE_URL）；CI 无库时自动跳过，不阻塞 CI。

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use drafftink_contracts::{Actor, ActorRole, Scope};
use drafftink_id::keys::KeyRing;
use drafftink_id::store::SqliteStore;
use drafftink_id::token::TokenService;
use drafftink_id_client::JwksVerifier;
use quickmark_server::{build_router, config::Config, init_pool};
use tower::ServiceExt;

async fn send(app: &Router, token: &str, method: Method, uri: &str, body: Option<serde_json::Value>) -> (StatusCode, serde_json::Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("Authorization", format!("Bearer {token}"));
    let has_body = body.is_some();
    let payload = body
        .map(|v| serde_json::to_vec(&v).unwrap())
        .unwrap_or_default();
    if has_body {
        req = req.header("Content-Type", "application/json");
    }
    let req = req.body(Body::from(payload)).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn step4_status_task_and_marking_flow() {
    let Ok(db_url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL 未设置，跳过集成验证");
        return;
    };
    let pool = match init_pool(&db_url).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("PG 不可用（{e}），跳过集成验证");
            return;
        }
    };

    // 起真实 drafftink-id 服务签发 quickmark 受众 token
    let key_dir = std::env::temp_dir().join(format!("qm-s4-keys-{}", uuid::Uuid::new_v4()));
    let keys = Arc::new(KeyRing::open(&key_dir).unwrap());
    std::fs::remove_dir_all(&key_dir).ok();
    let tokens = Arc::new(TokenService::new(
        keys,
        "drafftink-id".into(),
        900,
        3600,
        vec!["quickmark".into()],
    ));
    let id_cfg = Arc::new(drafftink_id::Config {
        bind: "127.0.0.1:0".into(),
        db_path: ":memory:".into(),
        key_dir: ":memory:".into(),
        issuer: "drafftink-id".into(),
        access_ttl_secs: 900,
        capability_ttl_secs: 3600,
        allowed_audiences: vec!["quickmark".into()],
    });
    let id_app = drafftink_id::api::router(drafftink_id::api::AppState {
        store: Arc::new(SqliteStore::open(":memory:").unwrap()),
        tokens: tokens.clone(),
        config: id_cfg,
    });
    let id_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", id_listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(id_listener, id_app).await.unwrap() });

    let auth = Arc::new(JwksVerifier::new(
        format!("{base_url}/.well-known/jwks.json"),
        "drafftink-id",
        "quickmark",
    ));
    auth.refresh().await.unwrap();
    let cfg = Config::from_env();
    let app = build_router(pool.clone(), auth);
    let token = tokens
        .issue_access(&Actor::new("t1", ActorRole::Teacher, Scope::new("s1")), "quickmark")
        .unwrap()
        .token;

    // 1. 建考试 + 状态流转校验
    let (st, body) = send(&app, &token, Method::POST, "/api/exams", Some(serde_json::json!({
        "name": "第4步验证", "subject": "数学", "template_id": 1, "template_version": 1
    }))).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let exam_id = body["data"]["id"].as_i64().unwrap();

    let (st, _) = send(&app, &token, Method::POST, &format!("/api/exams/{exam_id}/status"),
        Some(serde_json::json!({"status":"published"}))).await;
    assert_eq!(st, StatusCode::OK); // draft -> published 允许跳过
    let (st, body) = send(&app, &token, Method::POST, &format!("/api/exams/{exam_id}/status"),
        Some(serde_json::json!({"status":"draft"}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "不允许回退: {body}");
    assert_eq!(body["code"], 40001);

    // 2. 异步任务：提交一张合成扫描图，轮询 /api/tasks/:id
    let scan = std::env::temp_dir().join(format!("qm-s4-scan-{}.png", uuid::Uuid::new_v4()));
    let img = image::GrayImage::from_pixel(300, 400, image::Luma([255]));
    img.save(&scan).unwrap();
    let (st, body) = send(&app, &token, Method::POST, "/api/align/async", Some(serde_json::json!({
        "template_id": 1,
        "image_paths": [scan.to_string_lossy()],
        "exam_id": exam_id,
    }))).await;
    assert_eq!(st, StatusCode::OK, "align/async body={body}");
    let task_id = body["data"]["task_id"].as_str().unwrap().to_string();
    let mut done = false;
    for _ in 0..50 {
        let (st, t) = send(&app, &token, Method::GET, &format!("/api/tasks/{task_id}"), None).await;
        assert_eq!(st, StatusCode::OK, "get_task body={t}");
        if t["data"]["status"] == "done" {
            done = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(done, "异步配准任务未完成");
    std::fs::remove_file(&scan).ok();

    // 3. 主观题回看/改分/打回
    let (st, prog) = send(&app, &token, Method::GET, &format!("/api/exams/{exam_id}/marking/progress"), None).await;
    assert_eq!(st, StatusCode::OK, "{prog}");
    let items = prog["data"].as_array().unwrap();
    assert!(items.len() >= 2, "模板有 2 道主观题");
    let sheet_id = items[0]["sheet_id"].as_i64().unwrap();
    let qno = items[0]["question_no"].as_i64().unwrap();

    let (st, slice) = send(&app, &token, Method::GET,
        &format!("/api/exams/{exam_id}/marking/slice?sheet_id={sheet_id}&question_no={qno}"), None).await;
    assert_eq!(st, StatusCode::OK, "{slice}");
    assert_eq!(slice["data"]["sheet_id"], sheet_id);

    let (st, _) = send(&app, &token, Method::POST, "/api/marking/subjective", Some(serde_json::json!({
        "scores": [{"sheet_id": sheet_id, "question_no": qno, "score": 9, "comment": "验证"}]
    }))).await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send(&app, &token, Method::DELETE,
        &format!("/api/marking/subjective?sheet_id={sheet_id}&question_no={qno}"), None).await;
    assert_eq!(st, StatusCode::OK);

    let (st, prog2) = send(&app, &token, Method::GET, &format!("/api/exams/{exam_id}/marking/progress"), None).await;
    assert_eq!(st, StatusCode::OK);
    let still_marked = prog2["data"].as_array().unwrap().iter()
        .any(|x| x["sheet_id"] == sheet_id && x["question_no"] == qno && x["marked"] == true);
    assert!(!still_marked, "打回重批后应变为待阅");

    // 清理测试考试
    let _ = sqlx::query("DELETE FROM exams WHERE id = $1").bind(exam_id).execute(&pool).await;
    let _ = cfg;
}
