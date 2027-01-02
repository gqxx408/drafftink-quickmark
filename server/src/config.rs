//! 服务端配置：全部来自环境变量，见 .env.example（技术文档 §2.3 C1 网络边界）。

use std::env;

/// 鉴权模式（第 5 步：本机口令独立运行 ↔ drafftink-id 统一身份）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMode {
    /// 单机教师机：本机口令 + HS256 自签 token，不依赖 drafftink-id。
    Local,
    /// P0 身份收敛：从 drafftink-id 拉 JWKS 公钥验签 RS256 token。
    Id,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    /// drafftink-id 服务地址（Id 模式下验签与登录代理均用此处）。
    pub id_base_url: String,
    /// 统一身份签发者（iss）串，须与 id 服务配置一致。
    pub id_issuer: String,
    /// 本产品受众，验签时强制绑定，防止 token 串用。
    pub audience: String,
    pub auth_mode: AuthMode,
    /// 本机口令（仅 Local 模式；未设置时启动随机生成并打印到控制台）。
    pub local_password: Option<String>,
    /// 本机 token 签名密钥（仅 Local 模式；未设置时持久化到 data/local_auth.secret）。
    pub local_secret: Option<String>,
    /// 登录 token 有效期（秒），上限 24h 以符合契约的 max_age 窗口。
    pub token_ttl_secs: i64,
    /// 本机签名密钥持久化目录，默认 data/。
    pub data_dir: String,
}

impl Config {
    pub fn from_env() -> Self {
        let mode = match env::var("QUICKMARK_AUTH_MODE")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "id" | "jwks" | "drafftink-id" => AuthMode::Id,
            _ => AuthMode::Local,
        };
        let ttl = env::var("QUICKMARK_TOKEN_TTL_SECS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(12 * 60 * 60)
            .clamp(60, 24 * 60 * 60);

        Self {
            database_url: env::var("DATABASE_URL")
                .unwrap_or_else(|_| "postgres://postgres:postgres@127.0.0.1:5432/quickmark".into()),
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            id_base_url: env::var("ID_BASE_URL").unwrap_or_else(|_| "http://127.0.0.1:8100".into()),
            id_issuer: env::var("ID_ISSUER").unwrap_or_else(|_| "drafftink-id".into()),
            audience: env::var("QUICKMARK_AUDIENCE").unwrap_or_else(|_| "quickmark".into()),
            auth_mode: mode,
            local_password: env::var("QUICKMARK_LOCAL_PASSWORD")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            local_secret: env::var("QUICKMARK_LOCAL_SECRET")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            token_ttl_secs: ttl,
            data_dir: env::var("QUICKMARK_DATA_DIR").unwrap_or_else(|_| "data".into()),
        }
    }
}
