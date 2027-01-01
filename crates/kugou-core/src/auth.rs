use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64_URL},
    Engine,
};
use serde_json::{json, Value};

use crate::client::{normalize_kugou_img_url, KugouClient, KugouError, RequestSpec, SignKind};
use crate::config::{
    LITE_APPID, LITE_CLIENTVER, LITE_T1_IV, LITE_T1_KEY, LITE_T2_IV, LITE_T2_KEY, LITE_TOKEN_IV,
    LITE_TOKEN_KEY, LOGIN_BASE, LOGIN_RETRY_BASE, LOGIN_SMS_BASE, LOGIN_UA, SRC_APPID,
    USERSERVICE_BASE, WEB_QR_APPID,
};
use crate::crypto::{
    aes256_cbc_encrypt_hex, login_aes_decrypt, login_aes_encrypt, playlist_aes_decrypt,
    playlist_aes_encrypt, random_string, rsa_encrypt_pkcs1_hex, rsa_raw_zero_padded_hex,
};
use crate::sign::sign_params_key;
use crate::types::{AuthSession, QrCheckResult, QrCodePayload};

fn clean_avatar_url(raw: &str) -> String {
    normalize_kugou_img_url(raw)
}

fn extract_qr_key(input: &str) -> String {
    let trimmed = input.trim();
    if let Some(idx) = trimmed.find("qrcode=") {
        let rest = &trimmed[idx + 7..];
        rest.split('&').next().unwrap_or("").trim().to_string()
    } else {
        trimmed.to_string()
    }
}

impl KugouClient {
    /// 调用 /risk/v3/r_register_dev 获取真实 dfid（播放 /song/url 必须先调用）
    pub async fn register_device(&mut self) -> Result<String, KugouError> {
        let payload = json!({
            "availableRamSize": 4983533568_u64,
            "availableRomSize": 48114719_u64,
            "availableSDSize": 48114717_u64,
            "basebandVer": "",
            "batteryLevel": 100,
            "batteryStatus": 3,
            "brand": "Redmi",
            "buildSerial": "unknown",
            "device": "marble",
            "imei": self.device.guid,
            "imsi": "",
            "manufacturer": "Xiaomi",
            "uuid": self.device.guid,
            "accelerometer": false,
            "accelerometerValue": "",
            "gravity": false,
            "gravityValue": "",
            "gyroscope": false,
            "gyroscopeValue": "",
            "light": false,
            "lightValue": "",
            "magnetic": false,
            "magneticValue": "",
            "orientation": false,
            "orientationValue": "",
            "pressure": false,
            "pressureValue": "",
            "step_counter": false,
            "step_counterValue": "",
            "temperature": false,
            "temperatureValue": ""
        });

        let (aes_seed, enc_b64) = playlist_aes_encrypt(&serde_json::to_string(&payload)?)?;
        let p_json = json!({
            "aes": aes_seed,
            "uid": self.auth.userid,
            "token": self.auth.token,
        });
        let p_hex = rsa_encrypt_pkcs1_hex(&serde_json::to_string(&p_json)?)?;

        let spec = RequestSpec::post("/risk/v3/r_register_dev")
            .base_url(USERSERVICE_BASE)
            .param("part", 1)
            .param("platid", 1)
            .param("p", p_hex)
            .body_raw(enc_b64, "text/plain");

        let resp_bytes = self.send_bytes(spec).await?;
        let decoded = playlist_aes_decrypt(&B64.encode(&resp_bytes), &aes_seed)?;
        let val: Value = serde_json::from_str(&decoded)?;
        let dfid = val
            .pointer("/data/dfid")
            .and_then(|x| x.as_str())
            .ok_or_else(|| KugouError::Api {
                code: val.get("error_code").and_then(|x| x.as_i64()).unwrap_or(-1),
                message: format!("register_dev failed: {}", val),
            })?
            .to_string();
        self.device.dfid = dfid.clone();
        Ok(dfid)
    }

    /// 1) 生成扫码登录二维码 Key 与链接（推荐首选登录方式）
    pub async fn qr_create(&self) -> Result<QrCodePayload, KugouError> {
        let spec = RequestSpec::get("/v2/qrcode")
            .base_url(LOGIN_BASE)
            .sign(SignKind::Web)
            .clear_auth()
            .param("appid", WEB_QR_APPID)
            .param("type", 1)
            .param("plat", 4)
            .param(
                "qrcode_txt",
                format!(
                    "https://h5.kugou.com/apps/loginQRCode/html/index.html?appid={}&",
                    LITE_APPID
                ),
            )
            .param("srcappid", SRC_APPID);
        let val = self.send_json(spec).await?;
        let key = val
            .pointer("/data/qrcode")
            .and_then(|x| x.as_str())
            .ok_or_else(|| KugouError::Api {
                code: -1,
                message: "missing qrcode key".into(),
            })?
            .to_string();
        let url = format!(
            "https://h5.kugou.com/apps/loginQRCode/html/index.html?qrcode={}",
            key
        );
        Ok(QrCodePayload { key, url })
    }

    /// 2) 轮询扫码状态（0=过期, 1=等待扫码, 2=待确认, 4=登录成功）
    pub async fn qr_check(&mut self, key: &str) -> Result<QrCheckResult, KugouError> {
        let spec = RequestSpec::get("/v2/get_userinfo_qrcode")
            .base_url(LOGIN_BASE)
            .sign(SignKind::Web)
            .clear_auth()
            .param("plat", 4)
            .param("appid", LITE_APPID)
            .param("srcappid", SRC_APPID)
            .param("qrcode", key)
            .param("dev", &self.device.dev);
        let val = self.send_json(spec).await?;
        let data = val.get("data").cloned().unwrap_or(Value::Null);
        let status = data.get("status").and_then(|x| x.as_i64()).unwrap_or(0);
        let nickname = data.get("nickname").and_then(|x| x.as_str()).map(ToString::to_string);
        let pic = data.get("pic").and_then(|x| x.as_str()).map(ToString::to_string);

        let auth = if status == 4 {
            let token = data
                .get("token")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string();
            let userid = data
                .get("userid")
                .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
                .unwrap_or(0);
            let now = Self::unix_secs();
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            let mut session = AuthSession {
                token,
                userid,
                nickname: nickname.clone().unwrap_or_default(),
                pic: clean_avatar_url(pic.as_deref().unwrap_or("")),
                last_login_renew_date: Some(today),
                ..Default::default()
            };
            session.touch_retention(now);
            self.auth = session;
            // 扫码接口通常不返回头像 pic，立即补拉 user_detail 获取真实头像与昵称
            let _ = self.refresh_profile().await;
            Some(self.auth.clone())
        } else {
            None
        };

        Ok(QrCheckResult {
            status,
            nickname: auth.as_ref().map(|a| a.nickname.clone()).or(nickname),
            pic: auth.as_ref().map(|a| a.pic.clone()).or(pic),
            auth,
        })
    }

    /// 3) 使用当前已登录账号授权另一台设备的二维码登录（严格对齐 KuGouMusicApi/module/login_qr_authorize.js）
    pub async fn qr_authorize(&self, qrcode_or_url: &str) -> Result<Value, KugouError> {
        if !self.auth.is_authenticated() {
            return Err(KugouError::Api {
                code: 401,
                message: "当前设备尚未登录，无法授权其他设备".into(),
            });
        }
        let qrcode = extract_qr_key(qrcode_or_url);
        if qrcode.is_empty()
            || !qrcode
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(KugouError::Api {
                code: 400,
                message: "授权码格式无效，请粘贴目标设备生成的二维码 Key 或完整链接".into(),
            });
        }
        let body_str = serde_json::to_string(&json!({
            "plat": 1,
            "userid": self.auth.userid,
            "token": self.auth.token,
            "qrcode": qrcode,
            "type": 1
        }))?;
        let scan_spec = RequestSpec::post("/v2/scan")
            .base_url(LOGIN_BASE)
            .sign(SignKind::Web)
            .param("appid", LITE_APPID)
            .param("srcappid", SRC_APPID)
            .param("clientver", LITE_CLIENTVER)
            .body_raw(body_str.clone(), "application/json");
        let scan_res = self.send_json(scan_spec).await?;
        let scan_ok = scan_res.get("status").and_then(|x| x.as_i64()) == Some(1);
        if !scan_ok {
            let code = crate::client::extract_error_code(&scan_res).unwrap_or(-1);
            return Err(KugouError::Api {
                code,
                message: format!("登记扫码失败（错误码 {code}）：{scan_res}"),
            });
        }
        let auth_spec = RequestSpec::post("/v2/authorize")
            .base_url(LOGIN_BASE)
            .sign(SignKind::Web)
            .param("appid", LITE_APPID)
            .param("srcappid", SRC_APPID)
            .param("clientver", LITE_CLIENTVER)
            .body_raw(body_str, "application/json");
        let auth_res = self.send_json(auth_spec).await?;
        let auth_ok = auth_res.get("status").and_then(|x| x.as_i64()) == Some(1);
        if !auth_ok {
            let code = crate::client::extract_error_code(&auth_res).unwrap_or(-1);
            return Err(KugouError::Api {
                code,
                message: format!("确认授权失败（错误码 {code}）：{auth_res}"),
            });
        }
        Ok(json!({ "authorized": true, "qrcode": qrcode, "userid": self.auth.userid }))
    }

    /// 发送短信验证码（注意可能存在风控或延迟，UI 推荐优先扫码登录）
    pub async fn send_sms_code(&self, mobile: &str) -> Result<Value, KugouError> {
        let spec = RequestSpec::post("/v7/send_mobile_code")
            .base_url(LOGIN_SMS_BASE)
            .clear_auth()
            .body_json(json!({
                "businessid": 5,
                "mobile": mobile,
                "plat": 3
            }));
        self.send_json(spec).await
    }

    /// 手机号验证码登录（概念版 t1/t2 + support_multi）
    pub async fn login_cellphone(
        &mut self,
        mobile: &str,
        code: &str,
        userid_opt: Option<u64>,
    ) -> Result<Value, KugouError> {
        let now_ms = Self::unix_millis();
        let (seed, params_hex) = login_aes_encrypt(&serde_json::to_string(&json!({
            "mobile": mobile,
            "code": code,
        }))?)?;
        let masked_mobile = if mobile.len() >= 11 {
            format!("{}*****{}", &mobile[..2], &mobile[10..11])
        } else {
            mobile.to_string()
        };
        let t2 = aes256_cbc_encrypt_hex(
            &format!(
                "{}|0f607264fc6318a92b9e13c65db7cd3c|{}|{}|{}",
                self.device.guid, self.device.mac, self.device.dev, now_ms
            ),
            LITE_T2_KEY,
            LITE_T2_IV,
        )?;
        let t1 = aes256_cbc_encrypt_hex(&format!("|{}", now_ms), LITE_T1_KEY, LITE_T1_IV)?;
        let pk = rsa_raw_zero_padded_hex(&serde_json::to_string(&json!({
            "clienttime_ms": now_ms,
            "key": seed,
        }))?)?
        .to_uppercase();

        let req_dfid = if self.device.dfid.is_empty() || self.device.dfid == "-" {
            random_string(24)
        } else {
            self.device.dfid.clone()
        };
        let mut body = json!({
            "plat": 1,
            "support_multi": 1,
            "t1": t1,
            "t2": t2,
            "clienttime_ms": now_ms,
            "mobile": masked_mobile,
            "key": sign_params_key(&now_ms.to_string()),
            "pk": pk,
            "params": params_hex,
            "dfid": req_dfid,
            "dev": self.device.dev,
            "gitversion": "5f0b7c4"
        });
        if let Some(uid) = userid_opt {
            body["userid"] = json!(uid);
        }

        let spec = RequestSpec::post("/v7/login_by_verifycode")
            .base_url(LOGIN_RETRY_BASE)
            .clear_auth()
            .ua(LOGIN_UA)
            .header("support-calm", "1")
            .body_json(body);
        let mut val = self.send_json(spec).await?;

        let status = val.get("status").and_then(|x| x.as_i64()).unwrap_or(0);
        if status != 1 {
            // 手机号绑定了多个酷狗账号（error_code=34175 或返回 data.info_list）-> 交由前端选择账号
            if let Some(list) = val.pointer("/data/info_list").and_then(|x| x.as_array()) {
                if !list.is_empty() {
                    let accounts: Vec<Value> = list
                        .iter()
                        .map(|a| {
                            let uid = a
                                .get("userid")
                                .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
                                .unwrap_or(0);
                            let nick = a
                                .get("nickname")
                                .or_else(|| a.get("username"))
                                .and_then(|x| x.as_str())
                                .unwrap_or("酷狗用户");
                            let pic = clean_avatar_url(
                                a.get("pic").and_then(|x| x.as_str()).unwrap_or(""),
                            );
                            json!({ "userid": uid, "nickname": nick, "pic": pic })
                        })
                        .collect();
                    return Ok(json!({ "need_select": true, "accounts": accounts }));
                }
            }
            let code = crate::client::extract_error_code(&val).unwrap_or(-1);
            let msg = match code {
                20020 | 34182 => "验证码已失效或错误，请重新获取".to_string(),
                20021 => "验证码错误，请检查后重试".to_string(),
                30799 => "该手机号今日操作次数已达上限，请明天再试".to_string(),
                34175 => "该手机号绑定了多个账号，请重新获取验证码并选择目标账号".to_string(),
                _ => val
                    .get("data")
                    .and_then(|x| x.as_str())
                    .or_else(|| val.get("error").and_then(|x| x.as_str()))
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("短信登录失败（错误码 {code}）")),
            };
            return Err(KugouError::Api { code, message: msg });
        }

        let mut secu_err: Option<String> = None;
        if let Some(secu) = val.pointer("/data/secu_params").and_then(|x| x.as_str()) {
            match login_aes_decrypt(secu, &seed) {
                Ok(dec) => {
                    if let Some(data_map) = val.get_mut("data").and_then(|x| x.as_object_mut()) {
                        if let Ok(Value::Object(om)) = serde_json::from_str::<Value>(&dec) {
                            for (k, v) in om {
                                data_map.insert(k, v);
                            }
                        } else if !dec.trim().is_empty() {
                            data_map.insert("token".to_string(), Value::String(dec.trim().to_string()));
                        }
                    }
                }
                Err(e) => {
                    secu_err = Some(e.to_string());
                }
            }
        }
        if let Some(d) = val.get("data") {
            let tok = d.get("token").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let uid = d
                .get("userid")
                .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
                .unwrap_or(0);
            if tok.is_empty() || uid == 0 {
                let extra = secu_err
                    .map(|e| format!("（secu_params 解密失败: {e}）"))
                    .unwrap_or_default();
                return Err(KugouError::Api {
                    code: -1,
                    message: format!("登录响应缺少 token 或 userid{extra}，请重试"),
                });
            }
            self.auth.token = tok;
            self.auth.userid = uid;
            self.auth.t1 = d.get("t1").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let nick_raw = d
                .get("nickname")
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    d.get("username")
                        .and_then(|x| x.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or_default();
            self.auth.nickname = nick_raw.to_string();
            self.auth.pic = clean_avatar_url(d.get("pic").and_then(|x| x.as_str()).unwrap_or(""));
            self.auth.vip_type = d.get("vip_type").and_then(|x| x.as_i64()).unwrap_or(0);
            self.auth.vip_token = d.get("vip_token").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            self.auth.last_login_renew_date = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
            self.auth.touch_retention(Self::unix_secs());
        }
        // 登录成功后无论 pic 是否为空，一律调用 user_detail 补齐真实昵称与头像
        if self.auth.is_authenticated() {
            let _ = self.refresh_profile().await;
        }
        Ok(val)
    }

    /// 刷新/续期登录态（严格对齐 KuGouMusicApi/module/login_token.js，维持 30 天本地免登）
    pub async fn renew_token(&mut self) -> Result<Value, KugouError> {
        let now_ms = Self::unix_millis();
        let now_sec = now_ms / 1000;
        let p3 = aes256_cbc_encrypt_hex(
            &serde_json::to_string(&json!({
                "clienttime": now_sec,
                "token": self.auth.token,
            }))?,
            LITE_TOKEN_KEY,
            LITE_TOKEN_IV,
        )?;
        let (seed, params_hex) = login_aes_encrypt("{}")?;
        let pk = rsa_raw_zero_padded_hex(&serde_json::to_string(&json!({
            "clienttime_ms": now_ms,
            "key": seed,
        }))?)?;
        let t2 = aes256_cbc_encrypt_hex(
            &format!(
                "{}|0f607264fc6318a92b9e13c65db7cd3c|{}|{}|{}",
                self.device.guid, self.device.mac, self.device.dev, now_ms
            ),
            LITE_T2_KEY,
            LITE_T2_IV,
        )?;
        let t1_plain = if self.auth.t1.is_empty() {
            format!("|{}", now_ms)
        } else {
            format!("{}|{}", self.auth.t1, now_ms)
        };
        let t1 = aes256_cbc_encrypt_hex(&t1_plain, LITE_T1_KEY, LITE_T1_IV)?;

        let body = json!({
            "dfid": if self.device.dfid.is_empty() { "-" } else { &self.device.dfid },
            "p3": p3,
            "plat": 1,
            "t1": t1,
            "t2": t2,
            "t3": "MCwwLDAsMCwwLDAsMCwwLDA=",
            "pk": pk,
            "params": params_hex,
            "userid": self.auth.userid,
            "clienttime_ms": now_ms,
            "dev": self.device.dev,
        });

        let spec = RequestSpec::post("/v5/login_by_token")
            .base_url(LOGIN_SMS_BASE)
            .body_json(body);
        let mut val = self.send_json(spec).await?;
        if val.get("status").and_then(|x| x.as_i64()) == Some(1) {
            if let Some(secu) = val.pointer("/data/secu_params").and_then(|x| x.as_str()) {
                if let Ok(dec) = login_aes_decrypt(secu, &seed) {
                    if let Some(data_map) = val.get_mut("data").and_then(|x| x.as_object_mut()) {
                        if let Ok(Value::Object(om)) = serde_json::from_str::<Value>(&dec) {
                            for (k, v) in om {
                                data_map.insert(k, v);
                            }
                        } else if !dec.trim().is_empty() {
                            data_map.insert("token".to_string(), Value::String(dec.trim().to_string()));
                        }
                    }
                }
            }
            if let Some(d) = val.get("data") {
                if let Some(t) = d.get("token").and_then(|x| x.as_str()) {
                    if !t.is_empty() {
                        self.auth.token = t.to_string();
                    }
                }
                if let Some(t1_new) = d.get("t1").and_then(|x| x.as_str()) {
                    if !t1_new.is_empty() {
                        self.auth.t1 = t1_new.to_string();
                    }
                }
                if let Some(vt) = d.get("vip_type").and_then(|x| x.as_i64()) {
                    self.auth.vip_type = vt;
                }
                if let Some(vtk) = d.get("vip_token").and_then(|x| x.as_str()) {
                    if !vtk.is_empty() {
                        self.auth.vip_token = vtk.to_string();
                    }
                }
                if let Some(nick) = d.get("nickname").and_then(|x| x.as_str()) {
                    if !nick.is_empty() {
                        self.auth.nickname = nick.to_string();
                    }
                }
                if let Some(pic) = d.get("pic").and_then(|x| x.as_str()) {
                    let clean = clean_avatar_url(pic);
                    if !clean.is_empty() {
                        self.auth.pic = clean;
                    }
                }
                self.auth.last_login_renew_date = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
                self.auth.touch_retention(now_sec);
            }
        }
        Ok(val)
    }

    /// 获取用户详情（严格对齐 KuGouMusicApi/module/user_detail.js -> POST /v3/get_my_info）
    pub async fn user_detail(&self) -> Result<Value, KugouError> {
        let now_sec = Self::unix_secs();
        let pk = rsa_raw_zero_padded_hex(&serde_json::to_string(&json!({
            "token": self.auth.token,
            "clienttime": now_sec,
        }))?)?
        .to_uppercase();
        let spec = RequestSpec::post("/v3/get_my_info")
            .x_router("usercenter.kugou.com")
            .param("plat", 1)
            .body_json(json!({
                "visit_time": now_sec,
                "usertype": 1,
                "p": pk,
                "userid": self.auth.userid,
            }));
        self.send_json(spec).await
    }

    /// 刷新并同步真实头像、昵称与 VIP 类型到当前会话
    pub async fn refresh_profile(&mut self) -> Result<AuthSession, KugouError> {
        if !self.auth.is_authenticated() {
            return Ok(self.auth.clone());
        }
        let val = self.user_detail().await?;
        if let Some(d) = val.get("data") {
            if let Some(nick) = d.get("nickname").and_then(|x| x.as_str()) {
                if !nick.is_empty() {
                    self.auth.nickname = nick.to_string();
                }
            }
            if let Some(pic) = d.get("pic").and_then(|x| x.as_str()) {
                let clean = clean_avatar_url(pic);
                if !clean.is_empty() {
                    self.auth.pic = clean;
                }
            }
            if let Some(vt) = d.get("vip_type").and_then(|x| x.as_i64()) {
                self.auth.vip_type = vt;
            }
        }
        Ok(self.auth.clone())
    }

    /// 导出跨端同步口令（AERO1:...），方便电脑端已登录的微信/扫码账号一键同步到 Android
    pub fn export_sync_code(&self) -> Result<String, KugouError> {
        if !self.auth.is_authenticated() {
            return Err(KugouError::Api {
                code: 401,
                message: "当前尚未登录，无法生成同步口令".into(),
            });
        }
        let payload = json!({
            "v": 1,
            "auth": self.auth,
            "device": self.device,
        });
        let bytes = serde_json::to_vec(&payload)?;
        Ok(format!("AERO1:{}", B64_URL.encode(bytes)))
    }

    /// 导入跨端同步口令并立即刷新用户资料（昵称、头像、VIP）
    pub async fn import_sync_code(&mut self, raw: &str) -> Result<AuthSession, KugouError> {
        let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
        let body = compact.strip_prefix("AERO1:").unwrap_or(&compact);
        if body.is_empty() {
            return Err(KugouError::Api {
                code: 400,
                message: "同步口令为空".into(),
            });
        }
        let decoded = B64_URL
            .decode(body)
            .or_else(|_| B64.decode(body))
            .map_err(|_| KugouError::Api {
                code: 400,
                message: "同步口令格式无效，请从已登录的 AeroMusic 个人中心重新复制".into(),
            })?;
        let val: Value = serde_json::from_slice(&decoded).map_err(|_| KugouError::Api {
            code: 400,
            message: "同步口令内容已损坏，请重新复制".into(),
        })?;
        let mut auth: AuthSession = serde_json::from_value(
            val.get("auth").cloned().unwrap_or(Value::Null),
        )
        .map_err(|_| KugouError::Api {
            code: 400,
            message: "同步口令缺少账号凭证".into(),
        })?;
        if !auth.is_authenticated() {
            return Err(KugouError::Api {
                code: 400,
                message: "同步口令中的账号凭证无效".into(),
            });
        }
        if let Ok(dev) = serde_json::from_value::<crate::types::DeviceIdentity>(
            val.get("device").cloned().unwrap_or(Value::Null),
        ) {
            if !dev.mid.is_empty() && !dev.guid.is_empty() {
                self.device = dev;
            }
        }
        auth.pic = clean_avatar_url(&auth.pic);
        auth.touch_retention(Self::unix_secs());
        self.auth = auth;
        if self.device.dfid.is_empty() || self.device.dfid == "-" {
            let _ = self.register_device().await;
        }
        let _ = self.refresh_profile().await;
        Ok(self.auth.clone())
    }
}
