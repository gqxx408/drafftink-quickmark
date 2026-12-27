//! 服务端配置：全部来自环境变量，见 .env.example（技术文档 §2.3 C1 网络边界）。

use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    /// drafftink-id 服务地址（P0 身份收敛：验签用 JWKS 公钥来自此处）。
    pub id_base_url: String,
    /// 身份签发者（iss）串，须与 id 服务配置一致。
    pub id_issuer: String,
    /// 本产品受众，验签时强制绑定，防止 token 串用。
    pub audience: String,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            database_url: env::var("DATABASE_URL")
                .unwrap_or_else(|_| "postgres://postgres:postgres@127.0.0.1:5432/quickmark".into()),
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            id_base_url: env::var("ID_BASE_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into()),
            id_issuer: env::var("ID_ISSUER").unwrap_or_else(|_| "drafftink-id".into()),
            audience: env::var("QUICKMARK_AUDIENCE").unwrap_or_else(|_| "quickmark".into()),
        }
    }
}
