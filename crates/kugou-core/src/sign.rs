use std::collections::BTreeMap;

use crate::config::{
    CLOUD_SALT, LITE_APPID, LITE_CLIENTVER, LITE_PLAY_KEY_SALT, LITE_SIGN_SALT, REGISTER_SALT,
    WEB_SIGN_SALT,
};
use crate::crypto::md5_hex;

/// 概念版 Android signature: MD5(salt + sorted("k=v") + body + salt)
pub fn signature_android(params: &BTreeMap<String, String>, body: &str) -> String {
    let mut s = String::with_capacity(256);
    s.push_str(LITE_SIGN_SALT);
    for (k, v) in params {
        s.push_str(k);
        s.push('=');
        s.push_str(v);
    }
    s.push_str(body);
    s.push_str(LITE_SIGN_SALT);
    md5_hex(&s)
}

/// Web 版 signature（二维码登录接口）
pub fn signature_web(params: &BTreeMap<String, String>, body: &str) -> String {
    let mut s = String::with_capacity(256);
    s.push_str(WEB_SIGN_SALT);
    let mut pairs: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
    pairs.sort();
    for p in pairs {
        s.push_str(&p);
    }
    s.push_str(body);
    s.push_str(WEB_SIGN_SALT);
    md5_hex(&s)
}

/// 设备注册签名: MD5("1014" + sorted(values) + "1014")
pub fn signature_register(params: &BTreeMap<String, String>) -> String {
    let mut vals: Vec<&str> = params.values().map(String::as_str).collect();
    vals.sort_unstable();
    let mut s = String::from(REGISTER_SALT);
    for v in vals {
        s.push_str(v);
    }
    s.push_str(REGISTER_SALT);
    md5_hex(&s)
}

/// /song/url 所需的 key 参数
pub fn sign_play_key(hash: &str, mid: &str, userid: u64) -> String {
    md5_hex(&format!(
        "{}{}{}{}{}",
        hash.to_lowercase(),
        LITE_PLAY_KEY_SALT,
        LITE_APPID,
        mid,
        userid
    ))
}

/// signParamsKey: MD5(appid + salt + clientver + data)
pub fn sign_params_key(data: &str) -> String {
    md5_hex(&format!(
        "{}{}{}{}",
        LITE_APPID, LITE_SIGN_SALT, LITE_CLIENTVER, data
    ))
}

/// 云盘 URL key
pub fn sign_cloud_key(hash: &str, pid: u32) -> String {
    md5_hex(&format!("musicclound{}{}{}", hash, pid, CLOUD_SALT))
}
