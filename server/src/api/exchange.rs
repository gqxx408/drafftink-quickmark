//! P3 交换包收包、阅卷与结果按包回传 + `grade.updated` 回流 outbox。
//!
//! - `POST /api/exchange/packages`：收 `HomeworkPackage`，幂等创建考试/标准答案/名册与作答，
//!   复用 `statistics` 的聚合与窗口函数计算 `score_details`/`scores`/`exam_statistics`；
//! - `GET /api/exchange/packages/{package_id}/result`、`POST .../finalize`：返回契约
//!   `ExchangeResultPackage`，并在 outbox 写 `grade.updated`（`record_id = package_id`）；
//! - outbox 拉取/确认与按包拉取质量统计明细：供 gateway 薄 relay 回流 examgen 质量分。

use std::collections::BTreeMap;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use drafftink_contracts::{
    judge_answer, Actor, ActorRole, AnswerKind, EventEnvelope, EventPayload, ExchangeQuestionKind,
    ExchangeResultPackage, HomeworkPackage, ItemScore, Scope, StudentResult, SCHEMA_VERSION,
};
use serde::Deserialize;
use sqlx::{PgPool, Row};

use crate::error::{AppError, AppResult};

use super::{ApiResponse, AppState};

/// 按标准答案判客观题得分：复用契约 `judge_answer`（支持全半角/大小写归一化），多选排序后比对。
pub fn score_objective(
    kind: ExchangeQuestionKind,
    expected: &str,
    actual: Option<&str>,
    full_score: f64,
) -> f64 {
    let Some(raw_actual) = actual else {
        return 0.0;
    };
    if raw_actual.trim().is_empty() || expected.trim().is_empty() {
        return 0.0;
    }
    if kind == ExchangeQuestionKind::Multi {
        let mut e: Vec<char> = expected.chars().filter(|c| !c.is_whitespace()).collect();
        let mut a: Vec<char> = raw_actual.chars().filter(|c| !c.is_whitespace()).collect();
        e.sort_unstable();
        a.sort_unstable();
        let es: String = e.into_iter().map(|c| c.to_ascii_uppercase()).collect();
        let as_: String = a.into_iter().map(|c| c.to_ascii_uppercase()).collect();
        return if es == as_ { full_score } else { 0.0 };
    }
    if judge_answer(expected, raw_actual, AnswerKind::Auto).correct {
        full_score
    } else {
        0.0
    }
}

/// 由逐题标准与得分明细构造契约回传包（纯函数，可离线测试）。
pub fn build_result_package(
    package_id: &str,
    exam_id: &str,
    school_id: &str,
    class_id: &str,
    subject_id: &str,
    question_specs: &[(u32, Option<String>, f64)],
    score_rows: &[(String, u32, f64)],
) -> ExchangeResultPackage {
    let mut by_student: BTreeMap<String, Vec<ItemScore>> = BTreeMap::new();
    for (student_no, question_no, score) in score_rows {
        let full_score = question_specs
            .iter()
            .find(|(no, _, _)| no == question_no)
            .map(|(_, _, fs)| *fs)
            .unwrap_or(0.0);
        let item_id = question_specs
            .iter()
            .find(|(no, _, _)| no == question_no)
            .and_then(|(_, id, _)| id.clone());
        by_student
            .entry(student_no.clone())
            .or_default()
            .push(ItemScore {
                question_no: *question_no,
                item_id,
                score: *score,
                full_score,
            });
    }
    let students: Vec<StudentResult> = by_student
        .into_iter()
        .map(|(student_no, mut items)| {
            items.sort_by_key(|it| it.question_no);
            let total_score = items.iter().map(|it| it.score).sum();
            StudentResult {
                student_no,
                total_score,
                items,
            }
        })
        .collect();
    let question_stats = drafftink_contracts::compute_question_stats(&students);
    ExchangeResultPackage {
        schema_version: SCHEMA_VERSION,
        package_id: package_id.to_string(),
        exam_id: exam_id.to_string(),
        school_id: school_id.to_string(),
        class_id: class_id.to_string(),
        subject_id: subject_id.to_string(),
        students,
        question_stats,
    }
}

fn minimal_template_json(name: &str) -> serde_json::Value {
    serde_json::json!({
        "template_id": format!("exchange-{name}"),
        "name": name,
        "page_size": { "width": 2480, "height": 3508 },
        "anchor": {
            "type": "corner",
            "points": [[0.04, 0.04], [0.96, 0.04], [0.04, 0.96], [0.96, 0.96]]
        },
        "blocks": []
    })
}

fn grade_updated_envelope(
    school_id: &str,
    class_id: &str,
    subject_id: &str,
    package_id: &str,
) -> EventEnvelope {
    EventEnvelope {
        // 确定性 event_id：同一交换包重复 finalize 不会在 outbox 产生多条事件。
        event_id: format!("evt-grade-updated-{package_id}"),
        schema_version: SCHEMA_VERSION,
        occurred_at: Utc::now(),
        actor: Actor::new("quickmark", ActorRole::Teacher, Scope::new(school_id)),
        payload: EventPayload::GradeUpdated {
            school_id: school_id.to_owned(),
            class_id: class_id.to_owned(),
            subject_id: subject_id.to_owned(),
            // 引用契约：正文只放 package_id，分数明细由订阅方按包同步拉取。
            record_id: package_id.to_owned(),
        },
        causes: vec![],
    }
}

async fn emit_grade_updated(
    pool: &PgPool,
    school_id: &str,
    class_id: &str,
    subject_id: &str,
    package_id: &str,
) -> AppResult<()> {
    let envelope = grade_updated_envelope(school_id, class_id, subject_id, package_id);
    let payload =
        serde_json::to_value(&envelope).map_err(|_| AppError::Internal("serialize".into()))?;
    sqlx::query(
        r#"INSERT INTO event_outbox (event_id, school_id, topic, payload_json)
           VALUES ($1, $2, 'grade.updated', $3)
           ON CONFLICT (event_id) DO NOTHING"#,
    )
    .bind(&envelope.event_id)
    .bind(school_id)
    .bind(payload)
    .execute(pool)
    .await?;
    Ok(())
}

async fn load_result_package(pool: &PgPool, package_id: &str) -> AppResult<ExchangeResultPackage> {
    let meta = sqlx::query(
        r#"SELECT exam_id, school_id, class_id, subject_id FROM exchange_package WHERE package_id = $1"#,
    )
    .bind(package_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound("exchange package".into()))?;
    let exam_id: i64 = meta.get("exam_id");
    let school_id: String = meta.get("school_id");
    let class_id: String = meta.get("class_id");
    let subject_id: String = meta.get("subject_id");

    let qrows = sqlx::query(
        r#"SELECT question_no, item_id, full_score::float8 AS full_score
           FROM exam_answers WHERE exam_id = $1 ORDER BY question_no"#,
    )
    .bind(exam_id)
    .fetch_all(pool)
    .await?;
    let specs: Vec<(u32, Option<String>, f64)> = qrows
        .iter()
        .map(|r| {
            let no: i32 = r.get("question_no");
            (no.max(0) as u32, r.get("item_id"), r.get("full_score"))
        })
        .collect();

    let srows = sqlx::query(
        r#"SELECT st.student_no, sd.question_no, sd.score::float8 AS score
           FROM score_details sd JOIN students st ON st.id = sd.student_id
           WHERE sd.exam_id = $1 ORDER BY st.student_no, sd.question_no"#,
    )
    .bind(exam_id)
    .fetch_all(pool)
    .await?;
    let scores: Vec<(String, u32, f64)> = srows
        .into_iter()
        .map(|r| {
            let no: i32 = r.get("question_no");
            (r.get("student_no"), no.max(0) as u32, r.get("score"))
        })
        .collect();

    Ok(build_result_package(
        package_id,
        &exam_id.to_string(),
        &school_id,
        &class_id,
        &subject_id,
        &specs,
        &scores,
    ))
}

/// POST /api/exchange/packages —— 收作业交换包（按 `package_id` 幂等）。
pub async fn ingest_package(
    State(pool): State<PgPool>,
    Json(pkg): Json<HomeworkPackage>,
) -> AppResult<Json<ApiResponse<ExchangeResultPackage>>> {
    pkg.validate()
        .map_err(|_| AppError::BadRequest("交换包契约校验失败".into()))?;

    let exists: Option<i64> =
        sqlx::query_scalar("SELECT exam_id FROM exchange_package WHERE package_id = $1")
            .bind(&pkg.package_id)
            .fetch_optional(&pool)
            .await?;
    if exists.is_some() {
        // 幂等重收：直接返回既有结果，不重复建考试/累加作答。
        return Ok(Json(ApiResponse::ok(
            load_result_package(&pool, &pkg.package_id).await?,
        )));
    }

    let mut tx = pool.begin().await?;
    let template_name = format!("exchange-{}", pkg.package_id);
    let template_id: i64 = sqlx::query_scalar(
        r#"INSERT INTO templates (name, version, definition, base_image_path)
           VALUES ($1, 1, $2, '') RETURNING id"#,
    )
    .bind(&template_name)
    .bind(minimal_template_json(&pkg.package_id))
    .fetch_one(&mut *tx)
    .await?;

    let exam_id: i64 = sqlx::query_scalar(
        r#"INSERT INTO exams (name, subject, template_id, template_version, held_at, status)
           VALUES ($1, $2, $3, 1, CURRENT_DATE, 'marking') RETURNING id"#,
    )
    .bind(&pkg.title)
    .bind(&pkg.subject_id)
    .bind(template_id)
    .fetch_one(&mut *tx)
    .await?;

    for q in &pkg.questions {
        let q_type = q.kind.channel();
        sqlx::query(
            r#"INSERT INTO exam_answers (exam_id, question_no, q_type, answer, full_score, item_id)
               VALUES ($1, $2, $3, $4, $5, $6)"#,
        )
        .bind(exam_id)
        .bind(q.question_no as i32)
        .bind(q_type)
        .bind(&q.answer)
        .bind(q.full_score)
        .bind(&q.item_id)
        .execute(&mut *tx)
        .await?;
    }

    let mut student_ids: BTreeMap<String, i64> = BTreeMap::new();
    for s in &pkg.students {
        let id: i64 = sqlx::query_scalar(
            r#"INSERT INTO students (student_no, name, class_id, active)
               VALUES ($1, $2, $3, TRUE)
               ON CONFLICT (student_no) DO UPDATE SET name = EXCLUDED.name, class_id = EXCLUDED.class_id, active = TRUE
               RETURNING id"#,
        )
        .bind(&s.student_no)
        .bind(&s.name)
        .bind(&s.class_id)
        .fetch_one(&mut *tx)
        .await?;
        student_ids.insert(s.student_no.clone(), id);
    }

    let batch_id: i64 = sqlx::query_scalar(
        r#"INSERT INTO scan_batches (exam_id, label) VALUES ($1, 'exchange') RETURNING id"#,
    )
    .bind(exam_id)
    .fetch_one(&mut *tx)
    .await?;

    for r in &pkg.responses {
        let student_id = *student_ids
            .get(&r.student_no)
            .ok_or_else(|| AppError::BadRequest("作答学生不在名册中".into()))?;
        let image_path = format!("exchange://{}/{}", pkg.package_id, r.student_no);
        let sheet_id: i64 = sqlx::query_scalar(
            r#"INSERT INTO answer_sheets (exam_id, student_id, batch_id, image_path, align_status, homography)
               VALUES ($1, $2, $3, $4, 'ok', $5) RETURNING id"#,
        )
        .bind(exam_id)
        .bind(student_id)
        .bind(batch_id)
        .bind(image_path)
        .bind(serde_json::json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]))
        .fetch_one(&mut *tx)
        .await?;

        for a in &r.answers {
            let Some(q) = pkg
                .questions
                .iter()
                .find(|q| q.question_no == a.question_no)
            else {
                continue;
            };
            if q.kind.is_objective() {
                let score = score_objective(q.kind, &q.answer, a.answer.as_deref(), q.full_score);
                sqlx::query(
                    r#"INSERT INTO objective_answers (sheet_id, question_no, detected, confirmed, score)
                       VALUES ($1, $2, $3, $4, $5)"#,
                )
                .bind(sheet_id)
                .bind(q.question_no as i32)
                .bind(&a.answer)
                .bind(&a.answer)
                .bind(score)
                .execute(&mut *tx)
                .await?;
            } else {
                let score = a.score.unwrap_or(0.0).clamp(0.0, q.full_score);
                sqlx::query(
                    r#"INSERT INTO subjective_scores (sheet_id, question_no, score)
                       VALUES ($1, $2, $3)"#,
                )
                .bind(sheet_id)
                .bind(q.question_no as i32)
                .bind(score)
                .execute(&mut *tx)
                .await?;
            }
        }
    }

    sqlx::query(
        r#"INSERT INTO exchange_package (package_id, exam_id, school_id, class_id, subject_id)
           VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(&pkg.package_id)
    .bind(exam_id)
    .bind(&pkg.school_id)
    .bind(&pkg.class_id)
    .bind(&pkg.subject_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    super::statistics::refresh_aggregates(&pool, exam_id).await?;
    super::statistics::cache_statistics(&pool, exam_id).await?;
    emit_grade_updated(
        &pool,
        &pkg.school_id,
        &pkg.class_id,
        &pkg.subject_id,
        &pkg.package_id,
    )
    .await?;

    Ok(Json(ApiResponse::ok(
        load_result_package(&pool, &pkg.package_id).await?,
    )))
}

/// GET /api/exchange/packages/{package_id}/result —— 按包回传阅卷结果。
pub async fn get_result(
    State(pool): State<PgPool>,
    Path(package_id): Path<String>,
) -> AppResult<Json<ApiResponse<ExchangeResultPackage>>> {
    let exam_id: i64 =
        sqlx::query_scalar("SELECT exam_id FROM exchange_package WHERE package_id = $1")
            .bind(&package_id)
            .fetch_optional(&pool)
            .await?
            .ok_or_else(|| AppError::NotFound("exchange package".into()))?;
    super::statistics::refresh_aggregates(&pool, exam_id).await?;
    Ok(Json(ApiResponse::ok(
        load_result_package(&pool, &package_id).await?,
    )))
}

/// POST /api/exchange/packages/{package_id}/finalize —— 完成阅卷，重算统计并发出 `grade.updated`。
pub async fn finalize_package(
    State(pool): State<PgPool>,
    Path(package_id): Path<String>,
) -> AppResult<Json<ApiResponse<ExchangeResultPackage>>> {
    let exam_id: i64 =
        sqlx::query_scalar("SELECT exam_id FROM exchange_package WHERE package_id = $1")
            .bind(&package_id)
            .fetch_optional(&pool)
            .await?
            .ok_or_else(|| AppError::NotFound("exchange package".into()))?;
    super::statistics::refresh_aggregates(&pool, exam_id).await?;
    super::statistics::cache_statistics(&pool, exam_id).await?;
    let result = load_result_package(&pool, &package_id).await?;
    emit_grade_updated(
        &pool,
        &result.school_id,
        &result.class_id,
        &result.subject_id,
        &result.package_id,
    )
    .await?;
    Ok(Json(ApiResponse::ok(result)))
}

#[derive(Deserialize)]
pub struct OutboxQuery {
    pub limit: Option<usize>,
}

/// GET /api/exchange/outbox —— 供 gateway relay 拉取未投递事件（与 admin outbox 同 JSON 形状）。
pub async fn list_outbox(
    State(pool): State<PgPool>,
    Query(query): Query<OutboxQuery>,
) -> AppResult<Json<ApiResponse<Vec<serde_json::Value>>>> {
    let limit = query.limit.unwrap_or(100).clamp(1, 1000) as i64;
    let rows = sqlx::query(
        r#"SELECT event_id, school_id, topic, payload_json, occurred_at
           FROM event_outbox WHERE delivered_at IS NULL
           ORDER BY occurred_at ASC LIMIT $1"#,
    )
    .bind(limit)
    .fetch_all(&pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let ev: chrono::DateTime<Utc> = r.get("occurred_at");
        let payload: serde_json::Value = r.get("payload_json");
        out.push(serde_json::json!({
            "eventId": r.get::<String, _>("event_id"),
            "schoolId": r.get::<String, _>("school_id"),
            "topic": r.get::<String, _>("topic"),
            "payloadJson": payload.to_string(),
            "occurredAt": ev.to_rfc3339(),
        }));
    }
    Ok(Json(ApiResponse::ok(out)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AckBody {
    pub event_id: String,
}

/// POST /api/exchange/outbox/ack —— 确认投递（幂等）。
pub async fn ack_outbox(
    State(pool): State<PgPool>,
    Json(body): Json<AckBody>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    sqlx::query(
        "UPDATE event_outbox SET delivered_at = COALESCE(delivered_at, now()) WHERE event_id = $1",
    )
    .bind(&body.event_id)
    .execute(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({ "acked": true }))))
}

/// GET /api/exchange/packages/{package_id}/item-stats —— 供 gateway 按引用解析回写统计明细。
///
/// 只返回带 examgen `item_id` 引用的题；`stableId` 即 examgen 题库稳定 ID。
pub async fn item_stats_for_package(
    State(pool): State<PgPool>,
    Path(package_id): Path<String>,
) -> AppResult<Json<ApiResponse<Vec<serde_json::Value>>>> {
    let result = load_result_package(&pool, &package_id).await?;
    let mut entries = Vec::new();
    for qs in result.question_stats {
        if let Some(stable_id) = qs.item_id.filter(|id| !id.is_empty()) {
            entries.push(serde_json::json!({
                "stableId": stable_id,
                "correctRate": qs.correct_rate,
                "discrimination": qs.discrimination,
                "usedCount": qs.answered_count as i32,
                "minutes": 5,
            }));
        }
    }
    Ok(Json(ApiResponse::ok(entries)))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/exchange/packages", post(ingest_package))
        .route(
            "/api/exchange/packages/{package_id}/result",
            get(get_result),
        )
        .route(
            "/api/exchange/packages/{package_id}/finalize",
            post(finalize_package),
        )
        .route(
            "/api/exchange/packages/{package_id}/item-stats",
            get(item_stats_for_package),
        )
        .route("/api/exchange/outbox", get(list_outbox))
        .route("/api/exchange/outbox/ack", post(ack_outbox))
}

#[cfg(test)]
mod tests {
    use super::*;
    use drafftink_contracts::ExchangeQuestionKind as K;

    #[test]
    fn objective_scoring_reuses_contract_judge() {
        assert_eq!(score_objective(K::Single, "A", Some("a"), 4.0), 4.0);
        assert_eq!(score_objective(K::Single, "A", Some("B"), 4.0), 0.0);
        assert_eq!(score_objective(K::Single, "A", None, 4.0), 0.0);
        assert_eq!(score_objective(K::Multi, "AB", Some("BA"), 4.0), 4.0);
        assert_eq!(score_objective(K::Multi, "AB", Some("A"), 4.0), 0.0);
        assert_eq!(score_objective(K::Judge, "1", Some("1"), 2.0), 2.0);
    }

    #[test]
    fn result_package_links_only_examgen_referenced_items() {
        let specs = vec![
            (1u32, Some("examgen-q1".to_string()), 2.0),
            (2u32, None, 8.0),
        ];
        let scores = vec![
            ("s1".to_string(), 1u32, 2.0),
            ("s1".to_string(), 2u32, 6.0),
            ("s2".to_string(), 1u32, 0.0),
            ("s2".to_string(), 2u32, 4.0),
        ];
        let pkg = build_result_package("p1", "10", "sch-1", "c1", "Math", &specs, &scores);
        assert!(pkg.validate().is_ok());
        assert_eq!(pkg.students.len(), 2);
        assert_eq!(pkg.students[0].total_score, 8.0);
        assert_eq!(pkg.question_stats.len(), 2);
        assert_eq!(pkg.question_stats[0].item_id.as_deref(), Some("examgen-q1"));
        assert!((pkg.question_stats[0].correct_rate - 0.5).abs() < 1e-9);
        assert_eq!(pkg.question_stats[1].item_id, None);

        let env = grade_updated_envelope("sch-1", "c1", "Math", "p1");
        assert!(env.validate().is_ok());
        assert_eq!(env.kind(), drafftink_contracts::EventKind::GradeUpdated);
        if let EventPayload::GradeUpdated { record_id, .. } = env.payload {
            assert_eq!(record_id, "p1");
        } else {
            panic!("expected grade_updated");
        }
    }
}
