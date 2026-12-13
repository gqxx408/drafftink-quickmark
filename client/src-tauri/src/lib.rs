//! Tauri 壳的 commands（技术文档 §7.1）。
//! 业务规则在 Rust 服务端；客户端只调内网 API 并把结果交给 Vue。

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

fn api_base() -> String {
    std::env::var("QUICKMARK_API_BASE").unwrap_or_else(|_| DEFAULT_API_BASE.into())
}

/// GET /api/templates —— M0 验收：客户端取回内网模板数据。
#[tauri::command]
async fn fetch_templates() -> Result<ApiEnvelope<Vec<Template>>, String> {
    let url = format!("{}/api/templates", api_base());
    let client = reqwest::Client::new();
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("无法连接内网服务 {url}: {e}"))?;
    resp.json::<ApiEnvelope<Vec<Template>>>()
        .await
        .map_err(|e| format!("响应解析失败: {e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![fetch_templates])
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
}
