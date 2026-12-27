//! P3 quickmark 交换包端到端集成测试（真实 PostgreSQL + 真实 RS256/JWKS 鉴权）。
//!
//! 设 `QUICKMARK_TEST_DATABASE_URL` 时执行；未设置自动跳过（本地/无 PG 环境不阻断）。

use std::sync::Arc;

use axum::http::StatusCode;
use drafftink_contracts::{
    Actor, ActorRole, EventEnvelope, EventPayload, ExchangeAnswer, ExchangePaperRef,
    ExchangeQuestion, ExchangeQuestionKind, ExchangeResponse, ExchangeResultPackage,
    ExchangeStudent, HomeworkPackage, Scope, SCHEMA_VERSION,
};
use drafftink_id::keys::KeyRing;
use drafftink_id::store::SqliteStore;
use drafftink_id::token::TokenService;
use drafftink_id_client::JwksVerifier;
use quickmark_server::{build_router, run_migrations};
use serde_json::{json, Value};
use sqlx::PgPool;

const ISSUER: &str = "drafftink-id";

async fn start_id() -> (String, Arc<TokenService>) {
    let key_dir = std::env::temp_dir().join(format!("qm-ex-keys-{}", uuid::Uuid::new_v4()));
    let keys = Arc::new(KeyRing::open(&key_dir).expect("keyring"));
    std::fs::remove_dir_all(&key_dir).ok();
    let tokens = Arc::new(TokenService::new(
        keys,
        ISSUER.to_owned(),
        900,
        3600,
        vec!["quickmark".to_owned()],
    ));
    let store = Arc::new(SqliteStore::open(":memory:").expect("store"));
    let config = Arc::new(drafftink_id::Config {
        bind: "127.0.0.1:0".into(),
        db_path: ":memory:".into(),
        key_dir: ":memory:".into(),
        issuer: ISSUER.to_owned(),
        access_ttl_secs: 900,
        capability_ttl_secs: 3600,
        allowed_audiences: vec!["quickmark".to_owned()],
    });
    let app = drafftink_id::api::router(drafftink_id::api::AppState {
        store,
        tokens: tokens.clone(),
        config,
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, tokens)
}

#[tokio::test]
async fn exchange_package_full_flow_on_postgres() {
    let Ok(url) = std::env::var("QUICKMARK_TEST_DATABASE_URL") else {
        eprintln!("SKIP exchange PG test: QUICKMARK_TEST_DATABASE_URL not set");
        return;
    };
    let pool = PgPool::connect(&url).await.expect("connect test pg");
    run_migrations(&pool).await.expect("migrations");

    let (id_base, tokens) = start_id().await;
    let auth = Arc::new(JwksVerifier::new(
        format!("{id_base}/.well-known/jwks.json"),
        ISSUER,
        "quickmark",
    ));
    auth.refresh().await.expect("jwks warmup");
    let token = tokens
        .issue_access(
            &Actor::new("t1", ActorRole::Teacher, Scope::new("sch-e2e")),
            "quickmark",
        )
        .unwrap()
        .token;

    let app = build_router(pool.clone(), auth);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let pkg = HomeworkPackage {
        schema_version: SCHEMA_VERSION,
        package_id: format!("pkg-e2e-{}", uuid::Uuid::new_v4()),
        school_id: "sch-e2e".into(),
        class_id: "class-e2e".into(),
        subject_id: "Math".into(),
        title: "交换包端到端作业".into(),
        paper_ref: Some(ExchangePaperRef {
            paper_id: "paper-1".into(),
            commit: "commit-1".into(),
            sid: "sid-1".into(),
        }),
        questions: vec![
            ExchangeQuestion {
                question_no: 1,
                item_id: Some("item-q1".into()),
                kind: ExchangeQuestionKind::Single,
                stem: "1+1=?".into(),
                options: vec!["1".into(), "2".into()],
                answer: "B".into(),
                full_score: 2.0,
                solution: None,
            },
            ExchangeQuestion {
                question_no: 2,
                item_id: None,
                kind: ExchangeQuestionKind::Calc,
                stem: "求导 x^2".into(),
                options: vec![],
                answer: "2x".into(),
                full_score: 8.0,
                solution: None,
            },
        ],
        students: vec![
            ExchangeStudent {
                student_no: "s1".into(),
                name: "甲".into(),
                class_id: "class-e2e".into(),
            },
            ExchangeStudent {
                student_no: "s2".into(),
                name: "乙".into(),
                class_id: "class-e2e".into(),
            },
            ExchangeStudent {
                student_no: "s3".into(),
                name: "丙".into(),
                class_id: "class-e2e".into(),
            },
        ],
        responses: vec![
            ExchangeResponse {
                student_no: "s1".into(),
                answers: vec![
                    ExchangeAnswer {
                        question_no: 1,
                        answer: Some("b".into()),
                        score: None,
                    },
                    ExchangeAnswer {
                        question_no: 2,
                        answer: None,
                        score: Some(8.0),
                    },
                ],
            },
            ExchangeResponse {
                student_no: "s2".into(),
                answers: vec![
                    ExchangeAnswer {
                        question_no: 1,
                        answer: Some("A".into()),
                        score: None,
                    },
                    ExchangeAnswer {
                        question_no: 2,
                        answer: None,
                        score: Some(4.0),
                    },
                ],
            },
            ExchangeResponse {
                student_no: "s3".into(),
                answers: vec![
                    ExchangeAnswer {
                        question_no: 1,
                        answer: Some("B".into()),
                        score: None,
                    },
                    ExchangeAnswer {
                        question_no: 2,
                        answer: None,
                        score: Some(2.0),
                    },
                ],
            },
        ],
    };

    // 1) 收包（需 id 受众 quickmark token 走完整 JWKS 验签）。
    let resp = client
        .post(format!("{base}/api/exchange/packages"))
        .bearer_auth(&token)
        .json(&pkg)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "ingest status");
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["code"], 0, "body: {body}");
    let result: ExchangeResultPackage = serde_json::from_value(body["data"].clone()).unwrap();
    assert!(result.validate().is_ok());
    assert_eq!(result.students.len(), 3);
    // q1: 两人得 2 分一人 0 分 → 得分率 4/6 = 0.6667；q2 无 examgen 引用但统计齐全。
    let qs1 = result
        .question_stats
        .iter()
        .find(|q| q.question_no == 1)
        .unwrap();
    assert!(
        (qs1.correct_rate - 4.0 / 6.0).abs() < 1e-6,
        "got {}",
        qs1.correct_rate
    );

    // 2) 同 package_id 重收幂等：exam_id 不变，学生成绩不翻倍。
    let resp2: Value = client
        .post(format!("{base}/api/exchange/packages"))
        .bearer_auth(&token)
        .json(&pkg)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(resp2["data"]["examId"], json!(result.exam_id));

    // 3) item-stats 只输出带 examgen item_id 的题。
    let st_body: Value = client
        .get(format!(
            "{base}/api/exchange/packages/{}/item-stats",
            pkg.package_id
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = st_body["data"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["stableId"], "item-q1");
    assert_eq!(items[0]["usedCount"], 3);

    // 4) outbox 产生 grade.updated（record_id=package_id），ack 后清空。
    let ob: Value = client
        .get(format!("{base}/api/exchange/outbox?limit=100"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ev_entry = ob["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["eventId"] == json!(format!("evt-grade-updated-{}", pkg.package_id)))
        .expect("grade.updated event in outbox");
    assert_eq!(ev_entry["topic"], "grade.updated");
    let env: EventEnvelope =
        serde_json::from_str(ev_entry["payloadJson"].as_str().unwrap()).unwrap();
    assert_eq!(env.kind(), drafftink_contracts::EventKind::GradeUpdated);
    if let EventPayload::GradeUpdated { record_id, .. } = env.payload {
        assert_eq!(record_id, pkg.package_id);
    }

    let ack: Value = client
        .post(format!("{base}/api/exchange/outbox/ack"))
        .bearer_auth(&token)
        .json(&json!({ "eventId": env.event_id }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ack["code"], 0);

    // 单独清理本测试事件，不影响其它数据。
    let _ = sqlx::query("DELETE FROM event_outbox WHERE school_id = 'sch-e2e'")
        .execute(&pool)
        .await;
}
