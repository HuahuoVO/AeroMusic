use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use flate2::read::ZlibDecoder;
use md5::{Digest, Md5};
use num_bigint::BigUint;
use rand::{distributions::Alphanumeric, Rng};
use rsa::{pkcs8::DecodePublicKey, traits::PublicKeyParts, Pkcs1v15Encrypt, RsaPublicKey};
use std::io::Read;
use thiserror::Error;

use crate::config::LITE_RSA_PUBLIC_KEY_PEM;

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;
type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("RSA key parse failed: {0}")]
    RsaKey(String),
    #[error("RSA encrypt failed: {0}")]
    RsaEncrypt(String),
    #[error("AES error: {0}")]
    Aes(String),
    #[error("Invalid hex: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("Invalid base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("UTF-8 decode failed: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("KRC decode failed: {0}")]
    Krc(String),
}

pub fn md5_hex(input: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn random_string(len: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(len)
        .map(char::from)
        .collect()
}

/// 根据 GUID MD5 派生设备 MID（对齐 KuGouMusicApi calculateMid）
pub fn calculate_mid(guid_md5: &str) -> String {
    let md5_str = if guid_md5.len() == 32 && guid_md5.chars().all(|c| c.is_ascii_hexdigit()) {
        guid_md5.to_lowercase()
    } else {
        md5_hex(guid_md5)
    };
    BigUint::parse_bytes(md5_str.as_bytes(), 16)
        .map(|n| n.to_string())
        .unwrap_or_else(|| "0".to_string())
}

/// 生成云歌单请求用随机 6 位字母数字 key + AES-128-CBC 原始密文字节（对应 createCloudRequest）
pub fn aes128_cbc_encrypt_bytes(plaintext: &str) -> Result<(String, Vec<u8>), CryptoError> {
    let key_seed = random_string(6);
    let hash = md5_hex(&key_seed);
    let aes_key = &hash.as_bytes()[0..16];
    let aes_iv = &hash.as_bytes()[16..32];
    let pt = plaintext.as_bytes();
    let mut buf = vec![0u8; pt.len() + 16];
    buf[..pt.len()].copy_from_slice(pt);
    let ct = Aes128CbcEnc::new_from_slices(aes_key, aes_iv)
        .map_err(|e| CryptoError::Aes(e.to_string()))?
        .encrypt_padded_mut::<Pkcs7>(&mut buf, pt.len())
        .map_err(|e| CryptoError::Aes(e.to_string()))?;
    Ok((key_seed, ct.to_vec()))
}

pub fn aes128_cbc_decrypt_bytes(raw_cipher: &[u8], key_seed: &str) -> Result<String, CryptoError> {
    let hash = md5_hex(key_seed);
    let aes_key = &hash.as_bytes()[0..16];
    let aes_iv = &hash.as_bytes()[16..32];
    let mut buf = raw_cipher.to_vec();
    let pt = Aes128CbcDec::new_from_slices(aes_key, aes_iv)
        .map_err(|e| CryptoError::Aes(e.to_string()))?
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|e| CryptoError::Aes(e.to_string()))?;
    Ok(String::from_utf8(pt.to_vec())?)
}

/// 生成歌单/设备注册用随机 6 位小写 key + AES-128-CBC (Base64)
pub fn playlist_aes_encrypt(plaintext: &str) -> Result<(String, String), CryptoError> {
    let key_seed = random_string(6).to_lowercase();
    let hash = md5_hex(&key_seed);
    let aes_key = &hash.as_bytes()[0..16];
    let aes_iv = &hash.as_bytes()[16..32];
    let mut buf = vec![0u8; plaintext.len() + 16];
    let pt = plaintext.as_bytes();
    buf[..pt.len()].copy_from_slice(pt);
    let ct = Aes128CbcEnc::new_from_slices(aes_key, aes_iv)
        .map_err(|e| CryptoError::Aes(e.to_string()))?
        .encrypt_padded_mut::<Pkcs7>(&mut buf, pt.len())
        .map_err(|e| CryptoError::Aes(e.to_string()))?;
    Ok((key_seed, B64.encode(ct)))
}

pub fn playlist_aes_decrypt(b64_cipher: &str, key_seed: &str) -> Result<String, CryptoError> {
    let hash = md5_hex(key_seed);
    let aes_key = &hash.as_bytes()[0..16];
    let aes_iv = &hash.as_bytes()[16..32];
    let mut buf = B64.decode(b64_cipher)?;
    let pt = Aes128CbcDec::new_from_slices(aes_key, aes_iv)
        .map_err(|e| CryptoError::Aes(e.to_string()))?
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|e| CryptoError::Aes(e.to_string()))?;
    Ok(String::from_utf8(pt.to_vec())?)
}

/// 手机登录用 AES-256-CBC（指定 32 字节 key 与 16 字节 iv）
pub fn aes256_cbc_encrypt_hex(plaintext: &str, key: &str, iv: &str) -> Result<String, CryptoError> {
    let pt = plaintext.as_bytes();
    let mut buf = vec![0u8; pt.len() + 16];
    buf[..pt.len()].copy_from_slice(pt);
    let ct = Aes256CbcEnc::new_from_slices(key.as_bytes(), iv.as_bytes())
        .map_err(|e| CryptoError::Aes(e.to_string()))?
        .encrypt_padded_mut::<Pkcs7>(&mut buf, pt.len())
        .map_err(|e| CryptoError::Aes(e.to_string()))?;
    Ok(hex::encode(ct))
}

/// 手机登录 params 加密：随机 16 位 seed -> key = md5(seed), iv = key[16..32]
pub fn login_aes_encrypt(plaintext: &str) -> Result<(String, String), CryptoError> {
    let seed = random_string(16).to_lowercase();
    let key = md5_hex(&seed);
    let iv = &key[16..32];
    let hex_ct = aes256_cbc_encrypt_hex(plaintext, &key, iv)?;
    Ok((seed, hex_ct))
}

pub fn login_aes_decrypt(hex_cipher: &str, seed: &str) -> Result<String, CryptoError> {
    let key = md5_hex(seed);
    let iv = &key[16..32];
    let mut buf = hex::decode(hex_cipher)?;
    let pt = Aes256CbcDec::new_from_slices(key.as_bytes(), iv.as_bytes())
        .map_err(|e| CryptoError::Aes(e.to_string()))?
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|e| CryptoError::Aes(e.to_string()))?;
    Ok(String::from_utf8(pt.to_vec())?)
}

/// RSAES-PKCS1-v1_5 加密，返回小写 hex（对应 rsaEncrypt2）
pub fn rsa_encrypt_pkcs1_hex(plaintext: &str) -> Result<String, CryptoError> {
    let pub_key = RsaPublicKey::from_public_key_pem(LITE_RSA_PUBLIC_KEY_PEM)
        .map_err(|e| CryptoError::RsaKey(e.to_string()))?;
    let mut rng = rand::thread_rng();
    let enc = pub_key
        .encrypt(&mut rng, Pkcs1v15Encrypt, plaintext.as_bytes())
        .map_err(|e| CryptoError::RsaEncrypt(e.to_string()))?;
    Ok(hex::encode(enc))
}

/// Raw RSA zero-padded 加密（对应 cryptoRSAEncrypt，用于手机登录 pk 字段）
pub fn rsa_raw_zero_padded_hex(plaintext: &str) -> Result<String, CryptoError> {
    let pub_key = RsaPublicKey::from_public_key_pem(LITE_RSA_PUBLIC_KEY_PEM)
        .map_err(|e| CryptoError::RsaKey(e.to_string()))?;
    let key_len = pub_key.size();
    let data = plaintext.as_bytes();
    if data.len() > key_len {
        return Err(CryptoError::RsaEncrypt("plaintext exceeds key size".into()));
    }
    let mut padded = vec![0u8; key_len];
    padded[..data.len()].copy_from_slice(data);
    let m = BigUint::from_bytes_be(&padded);
    let e = BigUint::from_bytes_be(&pub_key.e().to_bytes_be());
    let n = BigUint::from_bytes_be(&pub_key.n().to_bytes_be());
    let c = m.modpow(&e, &n);
    let mut out = c.to_bytes_be();
    if out.len() < key_len {
        let mut fixed = vec![0u8; key_len - out.len()];
        fixed.extend_from_slice(&out);
        out = fixed;
    }
    Ok(hex::encode(out))
}

/// 酷狗 KRC 逐字歌词解码（XOR 固定密钥 + zlib 解压）
pub fn decode_krc(b64_content: &str) -> Result<String, CryptoError> {
    const KRC_KEY: [u8; 16] = [
        0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47,
        0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69,
    ];
    let raw = B64.decode(b64_content.trim())?;
    if raw.len() <= 4 {
        return Err(CryptoError::Krc("payload too short".into()));
    }
    let mut body = raw[4..].to_vec();
    for (i, b) in body.iter_mut().enumerate() {
        *b ^= KRC_KEY[i % KRC_KEY.len()];
    }
    let mut decoder = ZlibDecoder::new(&body[..]);
    let mut out = String::new();
    decoder
        .read_to_string(&mut out)
        .map_err(|e| CryptoError::Krc(e.to_string()))?;
    Ok(out)
}
