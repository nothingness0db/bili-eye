use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use ring::aead;
use ring::rand::{SecureRandom, SystemRandom};

use crate::config::CONFIG_DIR;

const NONCE_LEN: usize = 12;

pub struct SecretStore {
    key: Vec<u8>,
}

impl SecretStore {
    pub fn load() -> Result<Self> {
        let path = key_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("创建 Operator 密钥目录失败")?;
        }
        let key = if path.is_file() {
            std::fs::read(&path).context("读取 Operator 加密密钥失败")?
        } else {
            let mut key = vec![0_u8; 32];
            SystemRandom::new()
                .fill(&mut key)
                .map_err(|_| anyhow::anyhow!("生成 Operator 加密密钥失败"))?;
            std::fs::write(&path, &key).context("保存 Operator 加密密钥失败")?;
            restrict_key_permissions(&path)?;
            key
        };
        ensure!(key.len() == 32, "Operator 加密密钥长度无效");
        Ok(Self { key })
    }

    pub fn encrypt(&self, plaintext: &str) -> Result<(String, String)> {
        let mut nonce = [0_u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("生成密钥随机数失败"))?;
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &self.key)
                .map_err(|_| anyhow::anyhow!("初始化密钥加密器失败"))?,
        );
        let mut encrypted = plaintext.as_bytes().to_vec();
        key.seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::empty(),
            &mut encrypted,
        )
        .map_err(|_| anyhow::anyhow!("加密模型服务密钥失败"))?;
        let mut payload = nonce.to_vec();
        payload.extend(encrypted);
        let suffix = plaintext
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>();
        Ok((BASE64_STANDARD.encode(payload), suffix))
    }

    pub fn decrypt(&self, encoded: &str) -> Result<String> {
        let payload = BASE64_STANDARD.decode(encoded).context("解析模型服务密钥失败")?;
        ensure!(payload.len() > NONCE_LEN, "模型服务密钥数据不完整");
        let (nonce, encrypted) = payload.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce.try_into().context("模型服务密钥 nonce 无效")?;
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &self.key)
                .map_err(|_| anyhow::anyhow!("初始化密钥解密器失败"))?,
        );
        let mut encrypted = encrypted.to_vec();
        let plaintext = key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::empty(),
                &mut encrypted,
            )
            .map_err(|_| anyhow::anyhow!("解密模型服务密钥失败"))?;
        String::from_utf8(plaintext.to_vec()).context("模型服务密钥编码无效")
    }
}

fn key_path() -> PathBuf {
    CONFIG_DIR.join("operator").join("model-secrets.key")
}

#[cfg(unix)]
fn restrict_key_permissions(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).context("设置密钥文件权限失败")
}

#[cfg(not(unix))]
fn restrict_key_permissions(_path: &std::path::Path) -> Result<()> {
    Ok(())
}

pub fn masked_secret(suffix: Option<&str>) -> Option<String> {
    suffix.map(|suffix| format!("••••{suffix}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_encryption_and_mask() {
        let store = SecretStore { key: vec![7; 32] };
        let (cipher, suffix) = store.encrypt("sk-secret-1234").unwrap();
        assert_ne!(cipher, "sk-secret-1234");
        assert_eq!(store.decrypt(&cipher).unwrap(), "sk-secret-1234");
        assert_eq!(suffix, "1234");
        assert_eq!(masked_secret(Some(&suffix)).unwrap(), "••••1234");
    }
}
