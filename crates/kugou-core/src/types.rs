use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub dfid: String,
    pub guid: String,
    pub mid: String,
    pub dev: String,
    pub mac: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AuthSession {
    pub token: String,
    pub userid: u64,
    pub t1: String,
    pub nickname: String,
    pub pic: String,
    pub vip_type: i64,
    pub vip_token: String,
    #[serde(default)]
    pub last_vip_request_date: Option<String>,
    #[serde(default)]
    pub last_login_renew_date: Option<String>,
    /// 本地保存登录时间戳（秒）
    #[serde(default)]
    pub saved_at: u64,
    /// 本地免登过期时间戳（秒，默认 30 天）
    #[serde(default)]
    pub expires_at: u64,
}

impl AuthSession {
    pub const LOCAL_RETENTION_SECS: u64 = 30 * 24 * 60 * 60;

    pub fn is_authenticated(&self) -> bool {
        !self.token.is_empty() && self.userid > 0
    }

    pub fn touch_retention(&mut self, now_secs: u64) {
        self.saved_at = now_secs;
        self.expires_at = now_secs + Self::LOCAL_RETENTION_SECS;
    }

    pub fn is_locally_expired(&self, now_secs: u64) -> bool {
        self.expires_at > 0 && now_secs >= self.expires_at
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub status: i64,
    pub error_code: i64,
    pub ssa_code: Option<String>,
    pub data: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrCodePayload {
    pub key: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrCheckResult {
    /// 0=过期, 1=等待扫码, 2=待确认, 4=登录成功
    pub status: i64,
    pub nickname: Option<String>,
    pub pic: Option<String>,
    pub auth: Option<AuthSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongItem {
    pub hash: String,
    pub name: String,
    pub singer: String,
    pub album_name: String,
    pub album_id: u64,
    pub album_audio_id: u64,
    pub cover: String,
    pub duration_ms: u64,
    pub privilege: i64,
    pub pay_type: i64,
    #[serde(default)]
    pub hq_hash: String,
    #[serde(default)]
    pub sq_hash: String,
    #[serde(default)]
    pub mv_hash: String,
    #[serde(default)]
    pub fileid: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayUrlResult {
    pub url: String,
    pub backup_urls: Vec<String>,
    pub quality: String,
    pub ext_name: String,
    pub bit_rate: u64,
    pub file_size: u64,
    pub time_length_sec: u64,
    pub is_free_part: bool,
    pub play_hash: String,
    pub mixsongid: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricWord {
    pub start_ms: u64,
    pub duration_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_ms: u64,
    #[serde(default)]
    pub duration_ms: u64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistSummary {
    pub listid: u64,
    pub global_collection_id: String,
    pub name: String,
    pub cover: String,
    pub count: u64,
    pub list_create_userid: u64,
    pub is_mine: bool,
    #[serde(default)]
    pub intro: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankSummary {
    pub rankid: u64,
    pub rankname: String,
    pub cover: String,
    pub update_frequency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotSearchItem {
    pub keyword: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommentItem {
    pub id: String,
    pub user_name: String,
    pub user_pic: String,
    pub content: String,
    pub addtime: String,
    pub like_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongClimax {
    pub start_ms: u64,
    pub end_ms: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VipClaimResult {
    pub claimed_today: bool,
    pub upgraded: bool,
    pub error_code: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VipStatus {
    pub is_vip: bool,
    pub is_concept_vip: bool,
    pub product_type: String,
    pub is_paid: bool,
    pub expire_time: String,
    pub raw: Value,
}
