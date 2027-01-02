//! 鉴权服务：两种模式共用 `Bearer` 头与 `drafftink_contracts::Actor` 扩展。
//!
//! - `Local`：教师机独立运行，本机口令登录 + HS256 自签 `AccessClaims`，零外部依赖。
//! - `Id`：P0 身份收敛，走 `drafftink-id` 的 `/api/id/token` 登录与 JWKS 公钥验签。
//!
//! 切换只需环境变量 `QUICKMARK_AUTH_MODE=id`，客户端登录流程与接口形状保持一致。

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use chrono::Utc;
use drafftink_contracts::{AccessClaims, Actor, ActorRole, Scope};
use drafftink_id_client::JwksVerifier;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{AuthMode, Config};
use crate::error::{AppError, AppResult};

pub const LOCAL_ISSUER: &str = "quickmark-local";
const LOCAL_ACTOR_ID: &str = "local-teacher";
const MAX_LOGIN_FAILURES: u32 = 5;
const LOCKOUT_SECS: u64 = 60;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    /// 仅 Id 模式使用；Local 模式忽略。
    pub username: Option<String>,
    pub password: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub mode: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeResponse {
    pub actor: Actor,
    pub mode: &'static str,
}

#[derive(Debug, Default)]
struct FailState {
    failures: u32,
    locked_until: Option<Instant>,
}

/// 本机口令认证器：持有口令哈希、HS256 签名密钥与简单失败节流。
pub struct LocalAuth {
    password_hash: [u8; 32],
    secret: Vec<u8>,
    audience: String,
    ttl_secs: i64,
    fails: Mutex<FailState>,
}

impl LocalAuth {
    pub fn new(password: &str, secret: &[u8], audience: &str, ttl_secs: i64) -> Self {
        Self {
            password_hash: sha256(password.as_bytes()),
            secret: secret.to_vec(),
            audience: audience.to_owned(),
            ttl_secs: ttl_secs.clamp(60, 24 * 60 * 60),
            fails: Mutex::new(FailState::default()),
        }
    }

    /// 校验口令并签发与 `drafftink-contracts::AccessClaims` 同形状的 HS256 token。
    pub fn login(&self, password: &str) -> AppResult<LoginResponse> {
        {
            let mut state = self.fails.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(until) = state.locked_until {
                if Instant::now() < until {
                    return Err(AppError::Unauthorized("口令错误次数过多，请稍后再试".into()));
                }
                state.locked_until = None;
                state.failures = 0;
            }
        }
        if !constant_time_eq(&self.password_hash, &sha256(password.as_bytes())) {
            let mut state = self.fails.lock().unwrap_or_else(|e| e.into_inner());
            state.failures += 1;
            if state.failures >= MAX_LOGIN_FAILURES {
                state.locked_until = Some(Instant::now() + Duration::from_secs(LOCKOUT_SECS));
                state.failures = 0;
            }
            return Err(AppError::Unauthorized("口令错误".into()));
        }
        {
            let mut state = self.fails.lock().unwrap_or_else(|e| e.into_inner());
            state.failures = 0;
            state.locked_until = None;
        }

        let now = Utc::now().timestamp();
        let claims = AccessClaims {
            sub: LOCAL_ACTOR_ID.to_owned(),
            aud: self.audience.clone(),
            iss: LOCAL_ISSUER.to_owned(),
            exp: now + self.ttl_secs,
            iat: now,
            role: ActorRole::SchoolAdmin,
            scope: Scope::new("local"),
        };
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(&self.secret),
        )
        .map_err(|e| AppError::Internal(format!("签发令牌失败: {e}")))?;
        Ok(LoginResponse {
            access_token: token,
            token_type: "Bearer",
            expires_in: self.ttl_secs,
            mode: "local",
        })
    }

    /// 验签并做契约级校验（aud/iss/iat/exp/scope），返回 Actor。
    pub fn verify(&self, token: &str) -> AppResult<Actor> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_audience(&[&self.audience]);
        validation.set_issuer(&[LOCAL_ISSUER]);
        validation.leeway = 0;
        let claims = decode::<AccessClaims>(
            token,
            &DecodingKey::from_secret(&self.secret),
            &validation,
        )
        .map_err(|_| AppError::Unauthorized("令牌无效".into()))?
        .claims;
        claims
            .validate_at(Utc::now(), Some(&self.audience), Some(LOCAL_ISSUER))
            .map_err(|_| AppError::Unauthorized("令牌无效或已过期".into()))
    }
}

/// 鉴权服务：Local 与 Id 两种模式对上层暴露同一接口。
pub struct AuthService {
    kind: AuthKind,
}

enum AuthKind {
    Local(LocalAuth),
    Id {
        verifier: Arc<JwksVerifier>,
        id_base_url: Option<String>,
        audience: String,
    },
}

impl AuthService {
    /// 按配置构造。返回值为「自动生成的临时口令」（仅 Local 且未配置口令时有值），
    /// 由 main 打印到控制台提示老师。
    pub fn from_config(cfg: &Config) -> AppResult<(Arc<Self>, Option<String>)> {
        match cfg.auth_mode {
            AuthMode::Id => {
                let jwks_url = format!(
                    "{}/.well-known/jwks.json",
                    cfg.id_base_url.trim_end_matches('/')
                );
                let verifier = Arc::new(JwksVerifier::new(
                    jwks_url,
                    cfg.id_issuer.clone(),
                    cfg.audience.clone(),
                ));
                Ok((
                    Arc::new(Self {
                        kind: AuthKind::Id {
                            verifier,
                            id_base_url: Some(cfg.id_base_url.clone()),
                            audience: cfg.audience.clone(),
                        },
                    }),
                    None,
                ))
            }
            AuthMode::Local => {
                let secret = local_secret(cfg)?;
                let generated_password = if cfg.local_password.is_none() {
                    Some(random_password())
                } else {
                    None
                };
                let password = cfg
                    .local_password
                    .clone()
                    .unwrap_or_else(|| generated_password.clone().unwrap_or_default());
                let local = LocalAuth::new(
                    &password,
                    &secret,
                    &cfg.audience,
                    cfg.token_ttl_secs,
                );
                Ok((
                    Arc::new(Self {
                        kind: AuthKind::Local(local),
                    }),
                    generated_password,
                ))
            }
        }
    }

    /// 兼容既有测试：仅 JWKS 验签的 Id 模式（无登录代理）。
    pub fn from_jwks(verifier: Arc<JwksVerifier>) -> Arc<Self> {
        Arc::new(Self {
            kind: AuthKind::Id {
                verifier,
                id_base_url: None,
                audience: String::new(),
            },
        })
    }

    pub fn mode(&self) -> &'static str {
        match self.kind {
            AuthKind::Local(_) => "local",
            AuthKind::Id { .. } => "id",
        }
    }

    /// Id 模式的 JWKS 预热，Local 模式为空操作。
    pub async fn warmup(&self) {
        if let AuthKind::Id { verifier, .. } = &self.kind
            && let Err(err) = verifier.refresh().await
        {
            tracing::warn!(%err, "JWKS 预热失败，将在首个请求时重试");
        }
    }

    pub async fn login(&self, input: LoginRequest) -> AppResult<LoginResponse> {
        match &self.kind {
            AuthKind::Local(local) => local.login(&input.password),
            AuthKind::Id {
                id_base_url,
                audience,
                ..
            } => {
                let Some(base) = id_base_url else {
                    return Err(AppError::Unauthorized("当前实例未启用统一身份登录".into()));
                };
                let url = format!("{}/api/id/token", base.trim_end_matches('/'));
                let resp = reqwest::Client::builder()
                    .timeout(Duration::from_secs(5))
                    .build()
                    .unwrap_or_default()
                    .post(&url)
                    .json(&serde_json::json!({
                        "username": input.username.unwrap_or_default(),
                        "password": input.password,
                        "audience": audience,
                    }))
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("身份服务不可用: {e}")))?;
                if !resp.status().is_success() {
                    return Err(AppError::Unauthorized("用户名或口令错误".into()));
                }
                let body: serde_json::Value = resp
                    .json()
                    .await
                    .map_err(|_| AppError::Unauthorized("身份服务响应无效".into()))?;
                let token = body
                    .get("accessToken")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| AppError::Unauthorized("身份服务未返回令牌".into()))?;
                let expires_in = body.get("expiresIn").and_then(|v| v.as_i64()).unwrap_or(900);
                Ok(LoginResponse {
                    access_token: token.to_owned(),
                    token_type: "Bearer",
                    expires_in,
                    mode: "id",
                })
            }
        }
    }

    pub async fn verify_access(&self, raw: &str) -> AppResult<Actor> {
        match &self.kind {
            AuthKind::Local(local) => local.verify(raw),
            AuthKind::Id { verifier, .. } => verifier
                .verify_access(raw)
                .await
                .map_err(|_| AppError::Unauthorized("令牌无效".into())),
        }
    }
}

/// 中间件：解析 `Authorization: Bearer <token>` 并验签，成功后注入 `Actor`。
pub async fn require_actor(
    State(auth): State<Arc<AuthService>>,
    mut req: Request,
    next: Next,
) -> AppResult<Response> {
    let raw = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Unauthorized("缺少 Bearer 令牌".into()))?;
    let actor = auth.verify_access(raw).await?;
    req.extensions_mut().insert(actor);
    Ok(next.run(req).await)
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 本机签名密钥：优先环境变量，否则持久化到 data/local_auth.secret（重启后 token 仍有效）。
fn local_secret(cfg: &Config) -> AppResult<Vec<u8>> {
    if let Some(s) = &cfg.local_secret {
        return Ok(sha256(s.as_bytes()).to_vec());
    }
    let dir = Path::new(&cfg.data_dir);
    std::fs::create_dir_all(dir)
        .map_err(|e| AppError::Internal(format!("无法创建数据目录: {e}")))?;
    let path = dir.join("local_auth.secret");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let bytes = hex::decode(existing.trim()).ok();
        if let Some(b) = bytes.filter(|b| b.len() >= 32) {
            return Ok(b);
        }
    }
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let encoded = hex::encode(raw);
    std::fs::write(&path, &encoded)
        .map_err(|e| AppError::Internal(format!("无法写入本机签名密钥: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).ok();
    }
    Ok(raw.to_vec())
}

fn random_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    (0..12)
        .map(|_| ALPHABET[(rng.next_u32() as usize) % ALPHABET.len()] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local() -> LocalAuth {
        LocalAuth::new("teacher-pw", b"test-secret-32-bytes-long-enough", "quickmark", 3600)
    }

    #[test]
    fn login_then_verify_returns_actor() {
        let auth = local();
        let token = auth.login("teacher-pw").unwrap();
        assert_eq!(token.mode, "local");
        assert_eq!(token.token_type, "Bearer");
        assert_eq!(token.expires_in, 3600);
        let actor = auth.verify(&token.access_token).unwrap();
        assert_eq!(actor.id, LOCAL_ACTOR_ID);
        assert_eq!(actor.role, ActorRole::SchoolAdmin);
    }

    #[test]
    fn wrong_password_rejected() {
        let auth = local();
        assert!(auth.login("wrong").is_err());
    }

    #[test]
    fn tampered_token_rejected() {
        let auth = local();
        let token = auth.login("teacher-pw").unwrap().access_token;
        let mut parts: Vec<&str> = token.split('.').collect();
        parts[2] = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        assert!(auth.verify(&parts.join(".")).is_err());
    }

    #[test]
    fn expired_token_rejected() {
        let auth = LocalAuth::new(
            "teacher-pw",
            b"test-secret-32-bytes-long-enough",
            "quickmark",
            60,
        );
        let now = Utc::now().timestamp();
        let claims = AccessClaims {
            sub: LOCAL_ACTOR_ID.to_owned(),
            aud: "quickmark".into(),
            iss: LOCAL_ISSUER.to_owned(),
            iat: now - 7200,
            exp: now - 60,
            role: ActorRole::SchoolAdmin,
            scope: Scope::new("local"),
        };
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(b"test-secret-32-bytes-long-enough"),
        )
        .unwrap();
        assert!(auth.verify(&token).is_err());
    }

    #[test]
    fn audience_mismatch_rejected() {
        let auth = local();
        let now = Utc::now().timestamp();
        let claims = AccessClaims {
            sub: LOCAL_ACTOR_ID.to_owned(),
            aud: "other-app".into(),
            iss: LOCAL_ISSUER.to_owned(),
            iat: now,
            exp: now + 3600,
            role: ActorRole::SchoolAdmin,
            scope: Scope::new("local"),
        };
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(b"test-secret-32-bytes-long-enough"),
        )
        .unwrap();
        assert!(auth.verify(&token).is_err());
    }

    #[test]
    fn lockout_after_five_failures() {
        let auth = local();
        for _ in 0..5 {
            assert!(auth.login("bad").is_err());
        }
        let err = auth.login("teacher-pw").unwrap_err().to_string();
        assert!(err.contains("次数过多"), "got {err}");
    }
}
