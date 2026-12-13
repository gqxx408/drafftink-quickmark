//! 开发辅助：生成固定 PBKDF2 参数的密文向量，供 Node Web Crypto 交叉验证。
//! 用法：cargo run --release -p quickmark-server --example gen_vectors > /tmp/vectors.json

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use sha2::Sha256;

fn main() {
    let b64 = base64::engine::general_purpose::STANDARD;
    let password = "202601001654321";
    let salt = [7u8; 16];
    let nonce = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    let plain_str = r#"{"student_no":"202601001","name":"张三","total":26,"rank":1,"wrong":[]}"#;
    let plain: &[u8] = plain_str.as_bytes();

    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, 120_000, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), plain)
        .unwrap();

    println!(
        "{}",
        serde_json::json!({
            "password": password,
            "salt_b64": b64.encode(salt),
            "nonce_b64": b64.encode(nonce),
            "ciphertext_b64": b64.encode(ct),
            "plaintext": plain_str,
        })
    );
}
