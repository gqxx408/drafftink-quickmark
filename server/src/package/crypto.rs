//! 离线查询包加密（技术文档 §4.6.2）：PBKDF2-HMAC-SHA256 派生密钥 + Aes256Gcm。
//!
//! **与浏览器 Web Crypto API 必须逐参数一致**（前端不用 JS 加密库）：
//! - 密码：学号 + 查询码（UTF-8 拼接）
//! - 盐：每包 16 字节随机，base64 内联到 HTML
//! - 迭代：PBKDF2 120_000 次，hash = SHA-256
//! - 密钥：AES-GCM 256 bit（32 字节）
//! - nonce：每条学生记录独立 12 字节随机，base64 内联
//! - 密文：AES-GCM 输出 = ciphertext || 16 字节 tag（Rust 与 Web Crypto 一致）
//! - 完整性：SHA-256(canonical JSON of all records) 内联，页面加载先校验

use aes_gcm::aead::OsRng;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use aes_gcm::aead::Aead;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};

pub const PBKDF2_ITERATIONS: u32 = 120_000;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;

/// 一条学生记录的密文载荷（内联到 HTML 的 records 数组）
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EncryptedRecord {
    /// 记录索引：SHA-256(学号) 前 16 字节 hex。明文不含学号，避免随手翻看看到名单。
    pub key_id: String,
    /// base64(12 字节 nonce)
    pub nonce: String,
    /// base64(AES-GCM 密文 + tag)
    pub ciphertext: String,
}

/// 一个查询包的加密上下文
#[derive(Debug, Clone)]
pub struct PackageSeal {
    /// base64(16 字节盐)，全包共用
    pub salt_b64: String,
    /// 每条学生记录独立加密
    pub records: Vec<EncryptedRecord>,
    /// 整个 records 数组的 SHA-256（hex），用于完整性校验
    pub integrity_sha256: String,
}

fn b64() -> base64::engine::general_purpose::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// 记录索引 = SHA-256(学号) 前 16 字节 hex（与前端 crypto.subtle.digest 一致）
pub fn key_id(student_no: &str) -> String {
    let digest = Sha256::digest(student_no.as_bytes());
    hex::encode(&digest[..16])
}

/// 用学号 + 查询码派生 AES-256 密钥
fn derive_key(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, PBKDF2_ITERATIONS, &mut key);
    key
}

/// 加密单条记录。password = 学号 + 查询码；nonce 独立随机。
pub fn encrypt_record(password: &str, salt: &[u8], plaintext: &[u8]) -> Result<EncryptedRecord, String> {
    let key = derive_key(password, salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("AES 初始化失败: {e}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext)
        .map_err(|e| format!("AES 加密失败: {e}"))?;
    Ok(EncryptedRecord {
        key_id: String::new(), // 由调用方根据学号填充
        nonce: b64().encode(nonce_bytes),
        ciphertext: b64().encode(ct),
    })
}

/// 对 records 数组计算完整性摘要（对规范化后的 JSON 字节计算，与内联到 HTML 的字节一致）
pub fn seal_records(salt: &[u8], records: &mut [EncryptedRecord], student_nos: &[String]) -> Result<PackageSeal, String> {
    if records.len() != student_nos.len() {
        return Err("记录数与学号数不一致".into());
    }
    for (rec, no) in records.iter_mut().zip(student_nos.iter()) {
        rec.key_id = key_id(no);
    }
    let canonical = serde_json::to_vec(records).map_err(|e| e.to_string())?;
    let digest = hex::encode(Sha256::digest(&canonical));
    Ok(PackageSeal {
        salt_b64: b64().encode(salt),
        records: records.to_vec(),
        integrity_sha256: digest,
    })
}

/// 生成随机盐
pub fn random_salt() -> [u8; SALT_LEN] {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    salt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_id_is_stable_and_hides_student_no() {
        let id = key_id("202601001");
        assert_eq!(id.len(), 32);
        assert_eq!(id, key_id("202601001"));
        assert_ne!(id, key_id("202601002"));
        assert!(!id.contains("202601001"));
    }

    #[test]
    fn encrypt_roundtrip_with_derived_key() {
        let salt = [7u8; SALT_LEN];
        let password = "202601001654321";
        let plain = br#"{"total":88.5,"rank":3}"#;
        let rec = encrypt_record(password, &salt, plain).unwrap();
        let key = derive_key(password, &salt);
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce_b = b64().decode(&rec.nonce).unwrap();
        let ct = b64().decode(&rec.ciphertext).unwrap();
        let out = cipher
            .decrypt(Nonce::from_slice(&nonce_b), ct.as_slice())
            .unwrap();
        assert_eq!(out.as_slice(), plain);
    }

    #[test]
    fn wrong_password_fails_decrypt() {
        let salt = [3u8; SALT_LEN];
        let rec = encrypt_record("202601001correct", &salt, b"secret").unwrap();
        let key = derive_key("202601001wrong", &salt);
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce_b = b64().decode(&rec.nonce).unwrap();
        let ct = b64().decode(&rec.ciphertext).unwrap();
        assert!(cipher
            .decrypt(Nonce::from_slice(&nonce_b), ct.as_slice())
            .is_err());
    }

    #[test]
    fn each_record_has_independent_nonce() {
        let salt = [9u8; SALT_LEN];
        let a = encrypt_record("p", &salt, b"same").unwrap();
        let b = encrypt_record("p", &salt, b"same").unwrap();
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
    }

    #[test]
    fn seal_integrity_changes_with_records() {
        let salt = [1u8; SALT_LEN];
        let mut recs = vec![encrypt_record("p", &salt, b"a").unwrap()];
        let nos = vec!["S1".to_string()];
        let seal1 = seal_records(&salt, &mut recs, &nos).unwrap();
        let digest1 = seal1.integrity_sha256.clone();
        let mut recs2 = recs.clone();
        recs2[0].ciphertext = b64().encode(b"tampered");
        let seal2 = seal_records(&salt, &mut recs2, &nos).unwrap();
        assert_ne!(digest1, seal2.integrity_sha256);
    }
}
