//! Cryptography tool: password-based text/file encryption (AES-256-GCM with
//! Argon2id key derivation), Ed25519 signatures and random tokens.

use std::fs::File;
use std::io::{Read, Write};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::Argon2;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::Serialize;

const TEXT_PREFIX: &str = "tbxc1:";
const FILE_MAGIC: &[u8; 5] = b"TBXE1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;
const FILE_CHUNK: usize = 1024 * 1024;
const WRONG_PASSWORD: &str = "Wrong password or corrupted data";

/// A generated Ed25519 key pair, both keys base64 (standard alphabet).
#[derive(Debug, Clone, Serialize)]
pub struct KeyPair {
    pub public_key: String,
    pub secret_key: String,
}

fn err<T>(msg: &str) -> crate::Result<T> {
    Err(msg.to_string().into())
}

fn derive_key(password: &str, salt: &[u8]) -> crate::Result<[u8; KEY_LEN]> {
    let mut key = [0u8; KEY_LEN];
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|_| "Key derivation failed".to_string())?;
    Ok(key)
}

fn fill_random(buf: &mut [u8]) {
    OsRng.fill_bytes(buf);
}

/// Encrypt `plaintext` with a password.
///
/// Payload: `"tbxc1:" + base64(salt(16) || nonce(12) || ciphertext+tag)`.
pub fn encrypt_text(password: &str, plaintext: &str) -> crate::Result<String> {
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    fill_random(&mut salt);
    fill_random(&mut nonce_bytes);
    let key = derive_key(password, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Invalid key length".to_string())?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_bytes())
        .map_err(|_| "Encryption failed".to_string())?;
    let mut payload = Vec::with_capacity(SALT_LEN + NONCE_LEN + ciphertext.len());
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&ciphertext);
    Ok(format!("{TEXT_PREFIX}{}", STANDARD.encode(payload)))
}

fn decrypt_payload(password: &str, data: &[u8]) -> crate::Result<Vec<u8>> {
    if data.len() < SALT_LEN + NONCE_LEN + TAG_LEN {
        return Err(WRONG_PASSWORD.to_string().into());
    }
    let salt = &data[..SALT_LEN];
    let nonce_bytes = &data[SALT_LEN..SALT_LEN + NONCE_LEN];
    let ciphertext = &data[SALT_LEN + NONCE_LEN..];
    let key = derive_key(password, salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Invalid key length".to_string())?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| WRONG_PASSWORD.to_string())?;
    Ok(plaintext)
}

/// Decrypt a payload produced by [`encrypt_text`].
///
/// Wrong password or tampered data yields `"Wrong password or corrupted data"`.
pub fn decrypt_text(password: &str, payload: &str) -> crate::Result<String> {
    let encoded = payload
        .trim()
        .strip_prefix(TEXT_PREFIX)
        .ok_or_else(|| "Invalid encrypted payload".to_string())?;
    let data = STANDARD
        .decode(encoded.trim())
        .map_err(|_| "Invalid encrypted payload".to_string())?;
    let plaintext = decrypt_payload(password, &data)?;
    String::from_utf8(plaintext).map_err(|_| "Decrypted data is not valid UTF-8".to_string().into())
}

fn chunk_nonce(base: &[u8; NONCE_LEN], index: u32) -> [u8; NONCE_LEN] {
    let mut nonce = *base;
    nonce[8..].copy_from_slice(&index.to_be_bytes());
    nonce
}

/// Encrypt `src` into `dst`.
///
/// File format: magic `TBXE1` + salt(16) + base nonce(12), followed by
/// length-prefixed (u32 little-endian) AES-256-GCM chunks of at most 1 MiB
/// plaintext. Each chunk uses a unique nonce derived from the base nonce and
/// its chunk index.
pub fn encrypt_file(password: &str, src: &str, dst: &str) -> crate::Result<()> {
    let result = encrypt_file_inner(password, src, dst);
    if result.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    result
}

fn encrypt_file_inner(password: &str, src: &str, dst: &str) -> crate::Result<()> {
    let mut input = File::open(src)?;
    let mut salt = [0u8; SALT_LEN];
    let mut base_nonce = [0u8; NONCE_LEN];
    fill_random(&mut salt);
    fill_random(&mut base_nonce);
    let key = derive_key(password, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Invalid key length".to_string())?;

    let mut output = File::create(dst)?;
    output.write_all(FILE_MAGIC)?;
    output.write_all(&salt)?;
    output.write_all(&base_nonce)?;

    let mut buf = vec![0u8; FILE_CHUNK];
    let mut index: u32 = 0;
    let mut first = true;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 && !first {
            break;
        }
        let nonce = chunk_nonce(&base_nonce, index);
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), &buf[..n])
            .map_err(|_| "Encryption failed".to_string())?;
        output.write_all(&(ct.len() as u32).to_le_bytes())?;
        output.write_all(&ct)?;
        index = index.checked_add(1).ok_or("File is too large")?;
        first = false;
        if n < FILE_CHUNK {
            break;
        }
    }
    // End-of-stream marker so truncated files are always detected.
    output.write_all(&0u32.to_le_bytes())?;
    output.flush()?;
    Ok(())
}

/// Decrypt a file produced by [`encrypt_file`].
pub fn decrypt_file(password: &str, src: &str, dst: &str) -> crate::Result<()> {
    let result = decrypt_file_inner(password, src, dst);
    if result.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    result
}

fn decrypt_file_inner(password: &str, src: &str, dst: &str) -> crate::Result<()> {
    let mut input = File::open(src)?;
    let mut header = [0u8; 5 + SALT_LEN + NONCE_LEN];
    input
        .read_exact(&mut header)
        .map_err(|_| "Invalid encrypted file header".to_string())?;
    if &header[..5] != FILE_MAGIC {
        return err("Invalid encrypted file header");
    }
    let mut salt = [0u8; SALT_LEN];
    let mut base_nonce = [0u8; NONCE_LEN];
    salt.copy_from_slice(&header[5..5 + SALT_LEN]);
    base_nonce.copy_from_slice(&header[5 + SALT_LEN..]);
    let key = derive_key(password, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Invalid key length".to_string())?;

    let mut output = File::create(dst)?;
    let mut index: u32 = 0;
    loop {
        let mut len_bytes = [0u8; 4];
        input
            .read_exact(&mut len_bytes)
            .map_err(|_| WRONG_PASSWORD.to_string())?;
        let len = u32::from_le_bytes(len_bytes) as usize;
        if len == 0 {
            if index == 0 {
                return Err(WRONG_PASSWORD.to_string().into());
            }
            break;
        }
        if len < TAG_LEN || len > FILE_CHUNK + TAG_LEN {
            return Err(WRONG_PASSWORD.to_string().into());
        }
        let mut ct = vec![0u8; len];
        input
            .read_exact(&mut ct)
            .map_err(|_| WRONG_PASSWORD.to_string())?;
        let nonce = chunk_nonce(&base_nonce, index);
        let pt = cipher
            .decrypt(Nonce::from_slice(&nonce), ct.as_slice())
            .map_err(|_| WRONG_PASSWORD.to_string())?;
        output.write_all(&pt)?;
        index = index.checked_add(1).ok_or(WRONG_PASSWORD)?;
    }
    output.flush()?;
    Ok(())
}

/// Generate a new Ed25519 key pair.
pub fn generate_keypair() -> crate::Result<KeyPair> {
    let signing = SigningKey::generate(&mut OsRng);
    let public = signing.verifying_key().to_bytes();
    let secret = signing.to_bytes();
    Ok(KeyPair {
        public_key: STANDARD.encode(public),
        secret_key: STANDARD.encode(secret),
    })
}

fn decode_fixed<const N: usize>(b64: &str, what: &str) -> crate::Result<[u8; N]> {
    let bytes = STANDARD
        .decode(b64.trim())
        .map_err(|_| format!("Invalid {what} encoding"))?;
    if bytes.len() != N {
        return Err(format!("Invalid {what} length").into());
    }
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Sign `message` with a base64 secret key; returns a base64 signature.
pub fn sign_text(secret_key_b64: &str, message: &str) -> crate::Result<String> {
    let secret = decode_fixed::<32>(secret_key_b64, "secret key")?;
    let signing = SigningKey::from_bytes(&secret);
    let sig = signing.sign(message.as_bytes());
    Ok(STANDARD.encode(sig.to_bytes()))
}

/// Verify a base64 signature over `message` with a base64 public key.
pub fn verify_text(
    public_key_b64: &str,
    message: &str,
    signature_b64: &str,
) -> crate::Result<bool> {
    let public = decode_fixed::<32>(public_key_b64, "public key")?;
    let sig_bytes = decode_fixed::<64>(signature_b64, "signature")?;
    let verifying = VerifyingKey::from_bytes(&public).map_err(|_| "Invalid public key")?;
    let signature = Signature::from_bytes(&sig_bytes);
    Ok(verifying
        .verify(message.as_bytes(), &signature)
        .is_ok())
}

/// `count` cryptographically secure random bytes.
pub fn random_bytes(count: usize) -> Vec<u8> {
    let mut buf = vec![0u8; count];
    fill_random(&mut buf);
    buf
}

/// Random token: `bytes` random bytes encoded as unpadded base64url.
pub fn random_token(bytes: usize) -> String {
    URL_SAFE_NO_PAD.encode(random_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trip() {
        let payload = encrypt_text("hunter2", "Hello, world! ünïcode").unwrap();
        assert!(payload.starts_with("tbxc1:"));
        let recovered = decrypt_text("hunter2", &payload).unwrap();
        assert_eq!(recovered, "Hello, world! ünïcode");

        // Random salt/nonce → different ciphertexts for the same input.
        let other = encrypt_text("hunter2", "Hello, world! ünïcode").unwrap();
        assert_ne!(payload, other);

        // Empty plaintext round-trips too.
        let empty = encrypt_text("pw", "").unwrap();
        assert_eq!(decrypt_text("pw", &empty).unwrap(), "");
    }

    #[test]
    fn text_wrong_password_and_tampering() {
        let payload = encrypt_text("right", "secret message").unwrap();
        let e = decrypt_text("wrong", &payload).unwrap_err().to_string();
        assert_eq!(e, WRONG_PASSWORD);

        let encoded = payload.strip_prefix("tbxc1:").unwrap();
        let mut raw = STANDARD.decode(encoded).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x01;
        let tampered = format!("tbxc1:{}", STANDARD.encode(&raw));
        assert_eq!(
            decrypt_text("right", &tampered).unwrap_err().to_string(),
            WRONG_PASSWORD
        );

        // Truncated data.
        let short = format!("tbxc1:{}", STANDARD.encode(&raw[..10]));
        assert!(decrypt_text("right", &short).is_err());

        // Missing prefix / bad base64.
        assert!(decrypt_text("right", "nope").is_err());
        assert!(decrypt_text("right", "tbxc1:!!!").is_err());
    }

    #[test]
    fn file_round_trip_and_tamper() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("plain.bin");
        let enc = dir.path().join("plain.enc");
        let dec = dir.path().join("plain.dec");

        // Larger than one chunk to exercise multi-chunk streaming.
        let data: Vec<u8> = (0..(FILE_CHUNK + 12_345))
            .map(|i| (i % 251) as u8)
            .collect();
        std::fs::write(&src, &data).unwrap();
        let s = |p: &std::path::Path| p.to_string_lossy().to_string();

        encrypt_file("file-pw", &s(&src), &s(&enc)).unwrap();
        let raw = std::fs::read(&enc).unwrap();
        assert_eq!(&raw[..5], b"TBXE1");

        decrypt_file("file-pw", &s(&enc), &s(&dec)).unwrap();
        assert_eq!(std::fs::read(&dec).unwrap(), data);

        // Wrong password leaves no output file behind.
        let bad = dir.path().join("bad.dec");
        let e = decrypt_file("wrong", &s(&enc), &s(&bad)).unwrap_err().to_string();
        assert_eq!(e, WRONG_PASSWORD);
        assert!(!bad.exists());

        // Tampered ciphertext is rejected.
        let mut tampered = raw.clone();
        let pos = tampered.len() / 2;
        tampered[pos] ^= 0x80;
        let enc2 = dir.path().join("bad.enc");
        std::fs::write(&enc2, &tampered).unwrap();
        let e = decrypt_file("file-pw", &s(&enc2), &s(&bad))
            .unwrap_err()
            .to_string();
        assert_eq!(e, WRONG_PASSWORD);

        // Truncated file is rejected.
        let enc3 = dir.path().join("trunc.enc");
        std::fs::write(&enc3, &raw[..raw.len() - 5]).unwrap();
        assert!(decrypt_file("file-pw", &s(&enc3), &s(&bad)).is_err());

        // Bad magic.
        let enc4 = dir.path().join("magic.enc");
        let mut wrong_magic = raw.clone();
        wrong_magic[0] = b'X';
        std::fs::write(&enc4, &wrong_magic).unwrap();
        assert!(decrypt_file("file-pw", &s(&enc4), &s(&bad)).is_err());
    }

    #[test]
    fn empty_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("empty");
        let enc = dir.path().join("empty.enc");
        let dec = dir.path().join("empty.dec");
        std::fs::write(&src, b"").unwrap();
        let s = |p: &std::path::Path| p.to_string_lossy().to_string();
        encrypt_file("pw", &s(&src), &s(&enc)).unwrap();
        decrypt_file("pw", &s(&enc), &s(&dec)).unwrap();
        assert_eq!(std::fs::read(&dec).unwrap(), b"");
    }

    #[test]
    fn signatures() {
        let kp = generate_keypair().unwrap();
        let sig = sign_text(&kp.secret_key, "hello ed25519").unwrap();
        assert!(verify_text(&kp.public_key, "hello ed25519", &sig).unwrap());
        assert!(!verify_text(&kp.public_key, "tampered", &sig).unwrap());

        let other = generate_keypair().unwrap();
        assert!(!verify_text(&other.public_key, "hello ed25519", &sig).unwrap());
        assert_ne!(kp.public_key, other.public_key);

        // Malformed inputs produce errors, not panics.
        assert!(verify_text("not base64!", "m", &sig).is_err());
        assert!(verify_text(&kp.public_key, "m", "AAAA").is_err());
        assert!(sign_text("AAAA", "m").is_err());
    }

    #[test]
    fn random_helpers() {
        assert_eq!(random_bytes(0).len(), 0);
        assert_eq!(random_bytes(17).len(), 17);
        assert_ne!(random_bytes(32), random_bytes(32));
        let token = random_token(16);
        assert_eq!(token.len(), 22); // 16 bytes unpadded base64url
        assert!(token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_ne!(token, random_token(16));
    }
}
