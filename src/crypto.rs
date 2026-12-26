use crate::error::{AppError, Result};
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub struct Crypto {
    key: [u8; 32],
}

impl Crypto {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }
    pub fn seal(&self, plaintext: &str, context: &str) -> Result<String> {
        let cipher = Aes256Gcm::new((&self.key).into());
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let encrypted = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| AppError::internal())?;
        let mut payload = nonce.to_vec();
        payload.extend(encrypted);
        Ok(URL_SAFE_NO_PAD.encode(payload))
    }
    pub fn open(&self, payload: &str, context: &str) -> Result<String> {
        let decoded = URL_SAFE_NO_PAD
            .decode(payload)
            .map_err(|_| AppError::internal())?;
        if decoded.len() < 28 {
            return Err(AppError::internal());
        }
        let cipher = Aes256Gcm::new((&self.key).into());
        let plain = cipher
            .decrypt(
                Nonce::from_slice(&decoded[..12]),
                Payload {
                    msg: &decoded[12..],
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| AppError::internal())?;
        String::from_utf8(plain).map_err(|_| AppError::internal())
    }
    pub fn csrf(&self, session: &str) -> Result<String> {
        let mut mac =
            <Hmac<Sha256> as Mac>::new_from_slice(&self.key).map_err(|_| AppError::internal())?;
        mac.update(b"center-ai/session/csrf/v1:");
        mac.update(session.as_bytes());
        Ok(URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
    }
    pub fn verify_csrf(&self, session: &str, supplied: &str) -> bool {
        let Ok(bytes) = URL_SAFE_NO_PAD.decode(supplied) else {
            return false;
        };
        let Ok(mut mac) = <Hmac<Sha256> as Mac>::new_from_slice(&self.key) else {
            return false;
        };
        mac.update(b"center-ai/session/csrf/v1:");
        mac.update(session.as_bytes());
        mac.verify_slice(&bytes).is_ok()
    }
}

pub fn token(prefix: &str) -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes))
}
pub fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub fn hash_password(password: &str) -> Result<String> {
    if !(12..=256).contains(&password.len()) {
        return Err(AppError::bad_request("密码长度必须为 12–256 字节"));
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|v| v.to_string())
        .map_err(|_| AppError::internal())
}
pub fn verify_password(password: &str, encoded: &str) -> bool {
    if password.len() > 256 {
        return false;
    }
    PasswordHash::new(encoded).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secrets_are_bound_to_record_and_authenticated() {
        let crypto = Crypto::new([7; 32]);
        let sealed = crypto.seal("upstream-secret", "channel/a").unwrap();
        assert!(!sealed.contains("upstream-secret"));
        assert_eq!(
            crypto.open(&sealed, "channel/a").unwrap(),
            "upstream-secret"
        );
        assert!(crypto.open(&sealed, "channel/b").is_err());
        assert!(Crypto::new([8; 32]).open(&sealed, "channel/a").is_err());
        assert_ne!(sealed, crypto.seal("upstream-secret", "channel/a").unwrap());
    }
    #[test]
    fn password_verification_and_csrf_are_session_specific() {
        let hash = hash_password("test-password-123").unwrap();
        assert!(verify_password("test-password-123", &hash));
        assert!(!verify_password("incorrect-password", &hash));
        let crypto = Crypto::new([7; 32]);
        assert_ne!(
            crypto.csrf("session-a").unwrap(),
            crypto.csrf("session-b").unwrap()
        );
    }
}
