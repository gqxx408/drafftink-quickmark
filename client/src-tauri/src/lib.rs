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

/// 统一内网请求：任何非 2xx 或非 0 业务码都转成前端可读错误。
async fn call_api<T: DeserializeOwned>(
    method: reqwest::Method,
    path: &str,
    body: Option<&serde_json::Value>,
) -> Result<ApiEnvelope<T>, String> {
    let url = format!("{}{}", api_base(), path);
    let client = reqwest::Client::new();
    let mut req = client.request(method, &url);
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            fetch_templates,
            fetch_template,
            fetch_template_versions,
            create_template,
            update_template,
            derive_template,
            align_scans,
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
