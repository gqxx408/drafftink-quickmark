//! Tauri 壳的 commands（技术文档 §7.1）。
//! 业务规则在 Rust 服务端；客户端只调内网 API 并把结果交给 Vue。

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const DEFAULT_API_BASE: &str = "http://127.0.0.1:8080";

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiEnvelope<T> {
    pub code: i32,
    pub data: T,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub version: i32,
    pub definition: serde_json::Value,
    pub base_image_path: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TemplatePayload {
    pub name: String,
    pub definition: serde_json::Value,
    pub base_image_path: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DerivePayload {
    pub name: Option<String>,
    pub definition: Option<serde_json::Value>,
    pub base_image_path: Option<String>,
}

fn api_base() -> String {
    std::env::var("QUICKMARK_API_BASE").unwrap_or_else(|_| DEFAULT_API_BASE.into())
}

/// 统一身份收敛后业务路由需 Bearer（`aud=quickmark` 的 id token）；
/// 由宿主进程环境变量注入，前端不接触 token。
fn api_token() -> Option<String> {
    std::env::var("QUICKMARK_TOKEN")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// 统一内网请求：任何非 2xx 或非 0 业务码都转成前端可读错误。
async fn call_api<T: DeserializeOwned>(
    method: reqwest::Method,
    path: &str,
    body: Option<&serde_json::Value>,
) -> Result<ApiEnvelope<T>, String> {
    let url = format!("{}{}", api_base(), path);
    let client = reqwest::Client::new();
    let mut req = client.request(method, &url);
    if let Some(token) = api_token() {
        req = req.bearer_auth(token);
    }
    if let Some(payload) = body {
        req = req.json(payload);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("无法连接内网服务 {url}: {e}"))?;
    let status = resp.status();
    let parsed = resp
        .json::<ApiEnvelope<T>>()
        .await
        .map_err(|e| format!("响应解析失败: {e}"))?;
    if !status.is_success() || parsed.code != 0 {
        return Err(parsed.message.clone());
    }
    Ok(parsed)
}

/// GET /api/templates —— 模板列表（每个名字的最新版本）。
#[tauri::command]
async fn fetch_templates() -> Result<ApiEnvelope<Vec<Template>>, String> {
    call_api(reqwest::Method::GET, "/api/templates", None).await
}

/// GET /api/templates/{id} —— 指定版本详情。
#[tauri::command]
async fn fetch_template(id: i64) -> Result<ApiEnvelope<Template>, String> {
    call_api(reqwest::Method::GET, &format!("/api/templates/{id}"), None).await
}

/// GET /api/templates/{id}/versions —— 版本历史。
#[tauri::command]
async fn fetch_template_versions(id: i64) -> Result<ApiEnvelope<Vec<Template>>, String> {
    call_api(
        reqwest::Method::GET,
        &format!("/api/templates/{id}/versions"),
        None,
    )
    .await
}

/// POST /api/templates —— 新建。
#[tauri::command]
async fn create_template(payload: TemplatePayload) -> Result<ApiEnvelope<Template>, String> {
    let body = serde_json::to_value(&payload).map_err(|e| e.to_string())?;
    call_api(reqwest::Method::POST, "/api/templates", Some(&body)).await
}

/// PUT /api/templates/{id} —— 保存为新版本（旧版本不可变）。
#[tauri::command]
async fn update_template(
    id: i64,
    payload: TemplatePayload,
) -> Result<ApiEnvelope<Template>, String> {
    let body = serde_json::to_value(&payload).map_err(|e| e.to_string())?;
    call_api(
        reqwest::Method::PUT,
        &format!("/api/templates/{id}"),
        Some(&body),
    )
    .await
}

/// POST /api/templates/{id}/derive —— 复制派生。
#[tauri::command]
async fn derive_template(
    id: i64,
    payload: DerivePayload,
) -> Result<ApiEnvelope<Template>, String> {
    let body = serde_json::to_value(&payload).map_err(|e| e.to_string())?;
    call_api(
        reqwest::Method::POST,
        &format!("/api/templates/{id}/derive"),
        Some(&body),
    )
    .await
}

/// 四角点（0~1 相对坐标，TL,TR,BR,BL）
#[derive(Debug, Serialize, Deserialize, Clone, Copy)]
pub struct Corner {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AlignRequest {
    pub template_id: i64,
    pub image_paths: Vec<String>,
    pub corner_prior: Option<[Corner; 4]>,
}

/// POST /api/align —— 批量配准（§4.2）
#[tauri::command]
async fn align_scans(payload: AlignRequest) -> Result<ApiEnvelope<serde_json::Value>, String> {
    let body = serde_json::to_value(&payload).map_err(|e| e.to_string())?;
    call_api(reqwest::Method::POST, "/api/align", Some(&body)).await
}

// ── M3 阅卷 commands ──────────────────────────────────────────

/// POST /api/exams —— 创建考试
#[tauri::command]
async fn create_exam(payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, "/api/exams", Some(&payload)).await
}

/// GET /api/exams —— 考试列表
#[tauri::command]
async fn list_exams() -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(reqwest::Method::GET, "/api/exams", None).await
}

/// POST /api/exams/{id}/answers —— 批量标准答案
#[tauri::command]
async fn put_answers(
    id: i64,
    payload: serde_json::Value,
) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        &format!("/api/exams/{id}/answers"),
        Some(&payload),
    )
    .await
}

/// POST /api/exams/{id}/recognize —— 选择题识别
#[tauri::command]
async fn recognize_exam(id: i64) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        &format!("/api/exams/{id}/recognize"),
        None,
    )
    .await
}

/// GET /api/exams/{id}/uncertain —— 存疑复核队列
#[tauri::command]
async fn uncertain_queue(id: i64) -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(
        reqwest::Method::GET,
        &format!("/api/exams/{id}/uncertain"),
        None,
    )
    .await
}

/// POST /api/review/objective —— 批量确认存疑项
#[tauri::command]
async fn review_objective(payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, "/api/review/objective", Some(&payload)).await
}

/// GET /api/exams/{id}/marking/next —— 下一份待阅主观题切片
#[tauri::command]
async fn marking_next(id: i64) -> Result<ApiEnvelope<Option<serde_json::Value>>, String> {
    call_api(
        reqwest::Method::GET,
        &format!("/api/exams/{id}/marking/next"),
        None,
    )
    .await
}

/// POST /api/marking/subjective —— 提交主观题给分
#[tauri::command]
async fn submit_subjective(payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, "/api/marking/subjective", Some(&payload)).await
}

/// POST /api/exams/{id}/finalize —— 汇总总分
#[tauri::command]
async fn finalize_exam(id: i64) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        &format!("/api/exams/{id}/finalize"),
        None,
    )
    .await
}

// ── M4 统计与发布 commands ───────────────────────────────────

/// POST /api/students —— 批量导入名册
#[tauri::command]
async fn import_roster(payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, "/api/students", Some(&payload)).await
}

/// GET /api/students —— 名册
#[tauri::command]
async fn list_students() -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(reqwest::Method::GET, "/api/students", None).await
}

/// GET /api/exams/{id}/sheets —— 答题卡绑定状态
#[tauri::command]
async fn list_sheets(id: i64) -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(reqwest::Method::GET, &format!("/api/exams/{id}/sheets"), None).await
}

/// POST /api/exams/{id}/bind —— 批量绑定学生
#[tauri::command]
async fn bind_sheets(id: i64, payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, &format!("/api/exams/{id}/bind"), Some(&payload)).await
}

/// GET /api/exams/{id}/statistics —— 统计
#[tauri::command]
async fn exam_statistics(id: i64) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::GET, &format!("/api/exams/{id}/statistics"), None).await
}

/// POST /api/exams/{id}/publish —— 生成离线查询包
#[tauri::command]
async fn publish_package(id: i64, payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, &format!("/api/exams/{id}/publish"), Some(&payload)).await
}

/// GET /api/exams/{id}/answers —— 读取标准答案
#[tauri::command]
async fn get_exam_answers(id: i64) -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(
        reqwest::Method::GET,
        &format!("/api/exams/{id}/answers"),
        None,
    )
    .await
}

/// POST /api/exams/{id}/bind/auto —— 按文件名自动绑定学生
#[tauri::command]
async fn auto_bind_sheets(id: i64) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        &format!("/api/exams/{id}/bind/auto"),
        None,
    )
    .await
}

/// GET /api/exams/{id}/packages —— 发布记录
#[tauri::command]
async fn list_packages(id: i64) -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(reqwest::Method::GET, &format!("/api/exams/{id}/packages"), None).await
}

// ── P3 作业/答卷交换包（跨产品主链）────────────────────────────

/// POST /api/exchange/packages —— 收 homework 作业包并按包阅卷
#[tauri::command]
async fn ingest_exchange_package(
    package: serde_json::Value,
) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, "/api/exchange/packages", Some(&package)).await
}

/// GET /api/exchange/packages/{packageId}/result —— 取回传结果包
#[tauri::command]
async fn get_exchange_result(
    package_id: String,
) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::GET,
        &format!("/api/exchange/packages/{package_id}/result"),
        None,
    )
    .await
}

/// POST /api/exchange/packages/{packageId}/finalize —— 汇总并发出 grade.updated
#[tauri::command]
async fn finalize_exchange_package(
    package_id: String,
) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        &format!("/api/exchange/packages/{package_id}/finalize"),
        None,
    )
    .await
}

/// GET /api/exchange/outbox —— 待投递的 grade.updated 事件
#[tauri::command]
async fn list_exchange_outbox() -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(reqwest::Method::GET, "/api/exchange/outbox?limit=100", None).await
}

/// POST /api/exchange/outbox/ack —— 确认事件已投递（网关使用，也供排障手动确认）
#[tauri::command]
async fn ack_exchange_outbox(event_id: String) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        "/api/exchange/outbox/ack",
        Some(&serde_json::json!({ "eventId": event_id })),
    )
    .await
}

// ── M5 双屏（§4.4：主屏阅卷、副屏统计）────────────────────────

/// 显示/聚焦统计副窗口（若无则创建）
#[tauri::command]
async fn open_stats_window(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    if let Some(win) = app.get_webview_window("stats") {
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
    } else {
        let win = tauri::WebviewWindowBuilder::new(
            &app,
            "stats",
            tauri::WebviewUrl::App("index.html?window=stats".into()),
        )
        .title("QuickMark 统计副屏")
        .inner_size(900.0, 640.0)
        .build()
        .map_err(|e| e.to_string())?;
        win.show().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 主屏把统计快照推给副屏（Tauri event，前端零轮询）
#[tauri::command]
async fn push_stats(app: tauri::AppHandle, stats: serde_json::Value) -> Result<(), String> {
    use tauri::Emitter;
    app.emit_to("stats", "quickmark://stats-update", stats)
        .map_err(|e| e.to_string())
}

// ── 原生对话框（文档 §7.1：pick_scan_folder / export_query_package）──

fn path_to_string(p: tauri_plugin_dialog::FilePath) -> Result<String, String> {
    p.into_path()
        .map(|pb| pb.to_string_lossy().into_owned())
        .map_err(|e| format!("路径转换失败: {e}"))
}

/// 原生选择扫描图目录（取消返回 None）
#[tauri::command]
async fn pick_scan_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    match app
        .dialog()
        .file()
        .set_title("选择扫描图目录")
        .blocking_pick_folder()
    {
        Some(p) => Ok(Some(path_to_string(p)?)),
        None => Ok(None),
    }
}

/// 原生选择基准图（PNG/JPG/JPEG/BMP/WEBP）
#[tauri::command]
async fn pick_template_image(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    match app
        .dialog()
        .file()
        .set_title("选择答题卡基准图")
        .add_filter("图片", &["png", "jpg", "jpeg", "bmp", "webp"])
        .blocking_pick_file()
    {
        Some(p) => Ok(Some(path_to_string(p)?)),
        None => Ok(None),
    }
}

/// 原生选择名册 CSV / 文本文件
#[tauri::command]
async fn pick_roster_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    match app
        .dialog()
        .file()
        .set_title("选择学生名册 CSV")
        .add_filter("CSV / 文本", &["csv", "txt"])
        .blocking_pick_file()
    {
        Some(p) => Ok(Some(path_to_string(p)?)),
        None => Ok(None),
    }
}

/// 读取本地 UTF-8 文本（名册 CSV）
#[tauri::command]
async fn read_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|e| format!("读取文件失败 {path}: {e}"))
}

/// 列出目录中的扫描图（按文件名排序），供配准页直接展示
#[tauri::command]
async fn list_images_in_folder(folder: String) -> Result<Vec<String>, String> {
    const EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp"];
    let dir = std::path::Path::new(&folder);
    let entries = std::fs::read_dir(dir).map_err(|e| format!("无法读取目录 {folder}: {e}"))?;
    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let ok = p
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| EXTS.contains(&s.to_ascii_lowercase().as_str()))
            .unwrap_or(false);
        if ok && p.is_file() {
            paths.push(p.to_string_lossy().into_owned());
        }
    }
    paths.sort();
    Ok(paths)
}

/// 原生保存查询包：复制生成文件到用户指定位置并打开所在目录（§7.1 export_query_package）
#[tauri::command]
async fn export_query_package(
    app: tauri::AppHandle,
    source_path: String,
    default_name: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let target = app
        .dialog()
        .file()
        .set_title("导出成绩查询包")
        .set_file_name(&default_name)
        .add_filter("HTML 查询包", &["html", "htm"])
        .blocking_save_file();
    let Some(target) = target else { return Ok(None) };
    let target_path = target
        .into_path()
        .map_err(|e| format!("路径转换失败: {e}"))?;
    std::fs::copy(&source_path, &target_path)
        .map_err(|e| format!("复制查询包失败: {e}"))?;
    // 打开所在目录方便老师发班级群（失败不阻断导出）
    if let Some(dir) = target_path.parent() {
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(dir).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
    Ok(Some(target_path.to_string_lossy().into_owned()))
}

// ── 第 4 步：回看/改分/打回、任务进度、考试状态 ───────────────

#[tauri::command]
async fn marking_progress(id: i64) -> Result<ApiEnvelope<Vec<serde_json::Value>>, String> {
    call_api(reqwest::Method::GET, &format!("/api/exams/{id}/marking/progress"), None).await
}

#[tauri::command]
async fn marking_slice(
    id: i64,
    sheet_id: i64,
    question_no: i32,
) -> Result<ApiEnvelope<Option<serde_json::Value>>, String> {
    call_api(
        reqwest::Method::GET,
        &format!("/api/exams/{id}/marking/slice?sheet_id={sheet_id}&question_no={question_no}"),
        None,
    )
    .await
}

#[tauri::command]
async fn reset_subjective(sheet_id: i64, question_no: i32) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::DELETE,
        &format!("/api/marking/subjective?sheet_id={sheet_id}&question_no={question_no}"),
        None,
    )
    .await
}

#[tauri::command]
async fn align_scans_async(payload: serde_json::Value) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::POST, "/api/align/async", Some(&payload)).await
}

#[tauri::command]
async fn get_task(task_id: String) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(reqwest::Method::GET, &format!("/api/tasks/{task_id}"), None).await
}

#[tauri::command]
async fn change_exam_status(id: i64, status: String) -> Result<ApiEnvelope<serde_json::Value>, String> {
    call_api(
        reqwest::Method::POST,
        &format!("/api/exams/{id}/status"),
        Some(&serde_json::json!({ "status": status })),
    )
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            fetch_templates,
            fetch_template,
            fetch_template_versions,
            create_template,
            update_template,
            derive_template,
            align_scans,
            create_exam,
            list_exams,
            put_answers,
            recognize_exam,
            uncertain_queue,
            review_objective,
            marking_next,
            submit_subjective,
            finalize_exam,
            import_roster,
            list_students,
            list_sheets,
            bind_sheets,
            exam_statistics,
            publish_package,
            list_packages,
            open_stats_window,
            push_stats,
            ingest_exchange_package,
            get_exchange_result,
            finalize_exchange_package,
            list_exchange_outbox,
            ack_exchange_outbox,
            pick_scan_folder,
            pick_template_image,
            pick_roster_file,
            read_text_file,
            list_images_in_folder,
            export_query_package,
            get_exam_answers,
            auto_bind_sheets,
            marking_progress,
            marking_slice,
            reset_subjective,
            align_scans_async,
            get_task,
            change_exam_status,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_shape_is_stable() {
        // §6.2 统一响应：code/data/message 三字段
        let json = serde_json::to_value(ApiEnvelope {
            code: 0,
            data: vec![1, 2, 3],
            message: String::new(),
        })
        .unwrap();
        assert_eq!(json["code"], 0);
        assert_eq!(json["data"][2], 3);
        assert_eq!(json["message"], "");
    }

    #[test]
    fn payload_serializes_with_snake_case_fields() {
        let payload = TemplatePayload {
            name: "t".into(),
            definition: serde_json::json!({"blocks": []}),
            base_image_path: "data/templates/t.png".into(),
        };
        let json = serde_json::to_value(payload).unwrap();
        assert_eq!(json["base_image_path"], "data/templates/t.png");
        assert!(json["definition"]["blocks"].is_array());
    }
}
