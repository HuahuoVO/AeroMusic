use chrono::Local;
use serde_json::Value;
use std::time::Duration;

use crate::client::{extract_error_code, KugouClient, KugouError, RequestSpec};
use crate::config::VIP_ALREADY_RECEIVED_CODE;
use crate::types::{VipClaimResult, VipStatus};

impl KugouClient {
    /// 只读查询 VIP 权益状态（绝不误调 /youth/v1/ad/play_report！）
    pub async fn vip_detail(&self) -> Result<VipStatus, KugouError> {
        let spec = RequestSpec::get("/v1/union_vipinfo")
            .x_router("kugouvip.kugou.com");
        let val = self.send_json(spec).await?;
        let data = val.get("data").cloned().unwrap_or(Value::Null);
        let is_vip = data.get("is_vip").and_then(|x| x.as_i64()).unwrap_or(0) == 1;

        let mut is_concept_vip = false;
        let mut product_type = String::new();
        let mut is_paid = false;
        let mut expire_time = String::new();

        if let Some(arr) = data.get("busi_vip").and_then(|x| x.as_array()) {
            for b in arr {
                if b.get("busi_type").and_then(|x| x.as_str()) == Some("concept") {
                    if b.get("is_vip").and_then(|x| x.as_i64()).unwrap_or(0) == 1 {
                        is_concept_vip = true;
                        product_type = b
                            .get("product_type")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        is_paid = b.get("is_paid_vip").and_then(|x| x.as_i64()).unwrap_or(0) == 1;
                        expire_time = b
                            .get("vip_end_time")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        break;
                    }
                }
            }
        }

        Ok(VipStatus {
            is_vip,
            is_concept_vip,
            product_type,
            is_paid,
            expire_time,
            raw: data,
        })
    }

    /// 领取 1 天畅听 VIP（/youth/day/vip）
    pub async fn claim_daily_listen_vip(&self, receive_day: &str) -> Result<Value, KugouError> {
        let spec = RequestSpec::post("/youth/v1/recharge/receive_vip_listen_song")
            .param("source_id", 90139)
            .param("receive_day", receive_day)
            .header("content-type", "application/x-www-form-urlencoded");
        self.send_json(spec).await
    }

    /// 升级为 1 天概念版 VIP（/youth/day/vip/upgrade）
    pub async fn upgrade_daily_vip(&self) -> Result<Value, KugouError> {
        let spec = RequestSpec::post("/youth/v1/listen_song/upgrade_vip_reward")
            .param("kugouid", self.auth.userid)
            .param("ad_type", 1);
        self.send_json(spec).await
    }

    /// MoeKoeMusic 同款每日一次自动领取流程：receive -> sleep(500ms) -> upgrade
    pub async fn run_daily_vip_flow(&mut self, force: bool) -> Result<VipClaimResult, KugouError> {
        if !self.auth.is_authenticated() {
            return Ok(VipClaimResult {
                claimed_today: false,
                upgraded: false,
                error_code: -1,
                message: "未登录".into(),
            });
        }
        let today = Local::now().format("%Y-%m-%d").to_string();
        if !force && self.auth.last_vip_request_date.as_deref() == Some(today.as_str()) {
            return Ok(VipClaimResult {
                claimed_today: true,
                upgraded: false,
                error_code: 0,
                message: "今日已执行过领取".into(),
            });
        }

        let mut msg: String;
        let mut code = 0i64;
        let mut claimed = false;
        let mut upgraded = false;

        match self.claim_daily_listen_vip(&today).await {
            Ok(v) => {
                if let Some(ec) = extract_error_code(&v) {
                    code = ec;
                    if ec == VIP_ALREADY_RECEIVED_CODE {
                        claimed = true;
                        msg = "今日已领取畅听 VIP".into();
                    } else {
                        msg = format!("领取畅听 VIP 返回码 {}", ec);
                    }
                } else {
                    claimed = true;
                    msg = "已领取 1 天畅听 VIP".into();
                }
            }
            Err(KugouError::RiskCaptcha { code: c, .. }) => {
                self.auth.last_vip_request_date = Some(today);
                return Ok(VipClaimResult {
                    claimed_today: false,
                    upgraded: false,
                    error_code: c,
                    message: "当前账号触发风控，请前往手机概念版 App 领取".into(),
                });
            }
            Err(e) => {
                msg = format!("领取畅听 VIP 失败: {}", e);
            }
        }

        tokio::time::sleep(Duration::from_millis(500)).await;

        match self.upgrade_daily_vip().await {
            Ok(v) => {
                if let Some(ec) = extract_error_code(&v) {
                    if ec == VIP_ALREADY_RECEIVED_CODE {
                        upgraded = true;
                    } else if code == 0 {
                        code = ec;
                    }
                } else {
                    upgraded = true;
                    msg = "已领取并升级至 1 天概念版 VIP".into();
                }
            }
            Err(e) => {
                if msg.is_empty() {
                    msg = format!("升级概念版 VIP 失败: {}", e);
                }
            }
        }

        // 无论成败记录当天日期，避免反复触发风控（对齐 MoeKoeMusic Helpers.js）
        self.auth.last_vip_request_date = Some(today);

        Ok(VipClaimResult {
            claimed_today: claimed,
            upgraded,
            error_code: code,
            message: msg,
        })
    }
}
