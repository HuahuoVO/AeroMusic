use reqwest::{
    header::{HeaderMap, HeaderValue, CONTENT_TYPE, USER_AGENT},
    Client, Method,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use uuid::Uuid;

use crate::config::{
    DEFAULT_UA, GATEWAY_BASE, LITE_APPID, LITE_CLIENTVER, LOGIN_EXPIRED_CODES, RISK_CAPTCHA_CODES,
};
use crate::crypto::{
    aes128_cbc_decrypt_bytes, aes128_cbc_encrypt_bytes, calculate_mid, md5_hex, random_string,
    rsa_encrypt_pkcs1_hex,
};
use crate::sign::{sign_params_key, sign_play_key, signature_android, signature_web};
use crate::types::{AuthSession, DeviceIdentity};

#[derive(Debug, Error)]
pub enum KugouError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Crypto error: {0}")]
    Crypto(#[from] crate::crypto::CryptoError),
    #[error("Login expired (code={0})")]
    LoginExpired(i64),
    #[error("Risk captcha required (code={code}, ssa_code={ssa_code})")]
    RiskCaptcha { code: i64, ssa_code: String },
    #[error("API error (code={code}): {message}")]
    Api { code: i64, message: String },
    #[error("No playable URL available")]
    NoPlayableUrl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind {
    Android,
    Web,
    None,
}

pub struct RawResponse {
    pub json: Value,
    pub ssa_code: Option<String>,
}

pub struct RequestSpec {
    pub base_url: String,
    pub path: String,
    pub method: Method,
    pub params: BTreeMap<String, String>,
    pub body_json: Option<Value>,
    pub body_raw: Option<String>,
    pub content_type: Option<String>,
    pub x_router: Option<String>,
    pub user_agent: Option<String>,
    pub sign: SignKind,
    pub encrypt_play_key: bool,
    pub clear_auth: bool,
    pub clear_default_params: bool,
    pub extra_headers: Vec<(String, String)>,
}

impl RequestSpec {
    pub fn get(path: &str) -> Self {
        Self {
            base_url: GATEWAY_BASE.to_string(),
            path: path.to_string(),
            method: Method::GET,
            params: BTreeMap::new(),
            body_json: None,
            body_raw: None,
            content_type: None,
            x_router: None,
            user_agent: None,
            sign: SignKind::Android,
            encrypt_play_key: false,
            clear_auth: false,
            clear_default_params: false,
            extra_headers: Vec::new(),
        }
    }

    pub fn post(path: &str) -> Self {
        let mut s = Self::get(path);
        s.method = Method::POST;
        s
    }

    pub fn base_url(mut self, url: &str) -> Self {
        self.base_url = url.trim_end_matches('/').to_string();
        self
    }

    pub fn x_router(mut self, router: &str) -> Self {
        self.x_router = Some(router.to_string());
        self
    }

    pub fn ua(mut self, ua: &str) -> Self {
        self.user_agent = Some(ua.to_string());
        self
    }

    pub fn param(mut self, k: &str, v: impl ToString) -> Self {
        self.params.insert(k.to_string(), v.to_string());
        self
    }

    pub fn body_json(mut self, v: Value) -> Self {
        self.body_json = Some(v);
        self
    }

    pub fn body_raw(mut self, raw: String, content_type: &str) -> Self {
        self.body_raw = Some(raw);
        self.content_type = Some(content_type.to_string());
        self
    }

    pub fn sign(mut self, kind: SignKind) -> Self {
        self.sign = kind;
        self
    }

    pub fn encrypt_play_key(mut self) -> Self {
        self.encrypt_play_key = true;
        self
    }

    pub fn clear_auth(mut self) -> Self {
        self.clear_auth = true;
        self
    }

    pub fn clear_default_params(mut self) -> Self {
        self.clear_default_params = true;
        self
    }

    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.extra_headers.push((k.to_string(), v.to_string()));
        self
    }
}

#[derive(Clone)]
pub struct KugouClient {
    http: Client,
    pub device: DeviceIdentity,
    pub auth: AuthSession,
}

impl KugouClient {
    pub fn new(device: Option<DeviceIdentity>, auth: Option<AuthSession>) -> Self {
        let http = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("failed to build reqwest client");
        let device = device.unwrap_or_else(Self::generate_device);
        Self {
            http,
            device,
            auth: auth.unwrap_or_default(),
        }
    }

    pub fn generate_device() -> DeviceIdentity {
        let guid = md5_hex(&Uuid::new_v4().to_string());
        let mid = calculate_mid(&guid);
        DeviceIdentity {
            dfid: "-".to_string(),
            guid,
            mid,
            dev: random_string(10).to_uppercase(),
            mac: "02:00:00:00:00:00".to_string(),
        }
    }

    pub fn unix_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }

    pub fn unix_millis() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }

    pub async fn send_raw(&self, spec: RequestSpec) -> Result<RawResponse, KugouError> {
        let now_sec = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };

        let mut params = BTreeMap::new();
        if !spec.clear_default_params {
            params.insert("dfid".to_string(), dfid.to_string());
            params.insert("mid".to_string(), self.device.mid.clone());
            params.insert("uuid".to_string(), "-".to_string());
            params.insert("appid".to_string(), LITE_APPID.to_string());
            params.insert("clientver".to_string(), LITE_CLIENTVER.to_string());
            params.insert("clienttime".to_string(), now_sec.to_string());
            if !spec.clear_auth {
                if !self.auth.token.is_empty() {
                    params.insert("token".to_string(), self.auth.token.clone());
                }
                if self.auth.userid > 0 {
                    params.insert("userid".to_string(), self.auth.userid.to_string());
                }
            }
        }
        for (k, v) in spec.params {
            params.insert(k, v);
        }

        if spec.encrypt_play_key {
            let hash = params.get("hash").cloned().unwrap_or_default();
            let uid = params
                .get("userid")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(self.auth.userid);
            let key = sign_play_key(&hash, &self.device.mid, uid);
            params.insert("key".to_string(), key);
        }

        let body_str = if let Some(raw) = &spec.body_raw {
            raw.clone()
        } else if let Some(v) = &spec.body_json {
            serde_json::to_string(v)?
        } else {
            String::new()
        };

        match spec.sign {
            SignKind::Android => {
                if !params.contains_key("signature") {
                    let sig = signature_android(&params, &body_str);
                    params.insert("signature".to_string(), sig);
                }
            }
            SignKind::Web => {
                if !params.contains_key("signature") {
                    let sig = signature_web(&params, &body_str);
                    params.insert("signature".to_string(), sig);
                }
            }
            SignKind::None => {}
        }

        let mut headers = HeaderMap::new();
        let ua = spec.user_agent.as_deref().unwrap_or(DEFAULT_UA);
        headers.insert(USER_AGENT, HeaderValue::from_str(ua).unwrap());
        headers.insert("dfid", HeaderValue::from_str(dfid).unwrap());
        headers.insert("mid", HeaderValue::from_str(&self.device.mid).unwrap());
        headers.insert(
            "clienttime",
            HeaderValue::from_str(&now_sec.to_string()).unwrap(),
        );
        headers.insert("kg-rc", HeaderValue::from_static("1"));
        headers.insert("kg-thash", HeaderValue::from_static("5d816a0"));
        headers.insert("kg-rec", HeaderValue::from_static("1"));
        headers.insert(
            "kg-rf",
            HeaderValue::from_static("B9EDA08A64250DEFFBCADDEE00F8F25F"),
        );

        if let Some(router) = &spec.x_router {
            if let Ok(hv) = HeaderValue::from_str(router) {
                headers.insert("x-router", hv);
            }
        }
        for (k, v) in &spec.extra_headers {
            if let (Ok(hn), Ok(hv)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                headers.insert(hn, hv);
            }
        }

        let full_url = format!("{}{}", spec.base_url, spec.path);
        let mut req = self.http.request(spec.method, full_url).headers(headers);

        let query_vec: Vec<(String, String)> = params.into_iter().collect();
        req = req.query(&query_vec);

        if !body_str.is_empty() {
            let ct = spec
                .content_type
                .as_deref()
                .unwrap_or("application/json;charset=utf-8");
            req = req
                .header(CONTENT_TYPE, ct)
                .body(body_str);
        }

        let resp = req.send().await?;
        let ssa_code = resp
            .headers()
            .get("ssa-code")
            .or_else(|| resp.headers().get("SSA-CODE"))
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);

        let bytes = resp.bytes().await?;
        let json: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(&bytes).into_owned())
        });

        Ok(RawResponse { json, ssa_code })
    }

    pub async fn send_json(&self, spec: RequestSpec) -> Result<Value, KugouError> {
        let raw = self.send_raw(spec).await?;
        if let Some(ssa) = raw.ssa_code {
            let code = extract_error_code(&raw.json).unwrap_or(20028);
            return Err(KugouError::RiskCaptcha { code, ssa_code: ssa });
        }
        if let Some(code) = extract_error_code(&raw.json) {
            if RISK_CAPTCHA_CODES.contains(&code) {
                return Err(KugouError::RiskCaptcha {
                    code,
                    ssa_code: String::new(),
                });
            }
            if LOGIN_EXPIRED_CODES.contains(&code) {
                return Err(KugouError::LoginExpired(code));
            }
        }
        Ok(raw.json)
    }

    /// 供需要原始字节响应的接口使用（如 /risk/v3/r_register_dev）
    pub async fn send_bytes(&self, spec: RequestSpec) -> Result<Vec<u8>, KugouError> {
        let now_sec = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let mut params = BTreeMap::new();
        params.insert("dfid".to_string(), dfid.to_string());
        params.insert("mid".to_string(), self.device.mid.clone());
        params.insert("uuid".to_string(), "-".to_string());
        params.insert("appid".to_string(), LITE_APPID.to_string());
        params.insert("clientver".to_string(), LITE_CLIENTVER.to_string());
        params.insert("clienttime".to_string(), now_sec.to_string());
        for (k, v) in spec.params {
            params.insert(k, v);
        }
        let body_str = spec.body_raw.clone().unwrap_or_default();
        if matches!(spec.sign, SignKind::Android) {
            let sig = signature_android(&params, &body_str);
            params.insert("signature".to_string(), sig);
        }
        let full_url = format!("{}{}", spec.base_url, spec.path);
        let mut req = self
            .http
            .request(spec.method, full_url)
            .header(USER_AGENT, DEFAULT_UA)
            .header("dfid", dfid)
            .header("mid", &self.device.mid)
            .header("clienttime", now_sec.to_string());
        if let Some(router) = &spec.x_router {
            if let Ok(hv) = HeaderValue::from_str(router) {
                req = req.header("x-router", hv);
            }
        }
        let resp = req
            .query(&params.into_iter().collect::<Vec<_>>())
            .body(body_str)
            .send()
            .await?;
        Ok(resp.bytes().await?.to_vec())
    }

    /// 云歌单加密协议请求（严格对齐 KuGouMusicApi createCloudRequest）
    /// 用于 /v1/modify_list、/v1/modify_song_sort 等 cloudlist.service.kugou.com 加密写接口
    pub async fn send_cloud_json(&self, path: &str, data: Value) -> Result<Value, KugouError> {
        let now_sec = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let plain = serde_json::to_string(&data)?;
        let (aes_seed, cipher_bytes) = aes128_cbc_encrypt_bytes(&plain)?;
        let portrait = rsa_encrypt_pkcs1_hex(&serde_json::to_string(&serde_json::json!({
            "aes": aes_seed,
            "uid": self.auth.userid,
            "token": self.auth.token,
        }))?)?
        .to_uppercase();
        let key = sign_params_key(&now_sec.to_string());

        let query = vec![
            ("appid", LITE_APPID.to_string()),
            ("clientver", LITE_CLIENTVER.to_string()),
            ("mid", self.device.mid.clone()),
            ("clienttime", now_sec.to_string()),
            ("key", key),
            ("dfid", dfid.to_string()),
            ("p", portrait),
        ];

        let full_url = format!("{GATEWAY_BASE}{path}");
        let resp = self
            .http
            .post(full_url)
            .header(USER_AGENT, DEFAULT_UA)
            .header(CONTENT_TYPE, "application/json;charset=utf-8")
            .header("x-router", "cloudlist.service.kugou.com")
            .header("dfid", dfid)
            .header("clienttime", now_sec.to_string())
            .header("mid", &self.device.mid)
            .header("kg-rc", "1")
            .header("kg-thash", "5d816a0")
            .header("kg-rec", "1")
            .header("kg-rf", "B9EDA08A64250DEFFBCADDEE00F8F25F")
            .query(&query)
            .body(cipher_bytes)
            .send()
            .await?;

        let raw = resp.bytes().await?;
        let text = match aes128_cbc_decrypt_bytes(&raw, &aes_seed) {
            Ok(dec) if !dec.is_empty() => dec,
            _ => String::from_utf8_lossy(&raw).into_owned(),
        };
        let val: Value = serde_json::from_str(&text)
            .unwrap_or_else(|_| serde_json::json!({ "status": 0, "msg": text }));
        if let Some(code) = extract_error_code(&val) {
            if LOGIN_EXPIRED_CODES.contains(&code) {
                return Err(KugouError::LoginExpired(code));
            }
            if RISK_CAPTCHA_CODES.contains(&code) {
                return Err(KugouError::RiskCaptcha {
                    code,
                    ssa_code: String::new(),
                });
            }
        }
        Ok(val)
    }
}

pub fn extract_error_code(v: &Value) -> Option<i64> {
    v.get("error_code")
        .or_else(|| v.get("errcode"))
        .and_then(|x| x.as_i64())
        .filter(|&c| c != 0)
}

/// 统一规范酷狗图片/头像 URL：替换 {size} 并为官方图床升级为 https://，避免 Android HTTPS WebView 混合内容拦截
pub fn normalize_kugou_img_url(raw: &str) -> String {
    let s = raw.trim().replace("{size}", "400");
    if let Some(rest) = s.strip_prefix("http://") {
        let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
        if host.ends_with(".kugou.com") || host.ends_with(".kgimg.com") {
            return format!("https://{rest}");
        }
        return s;
    }
    if s.starts_with("https://") {
        s
    } else {
        String::new()
    }
}
