//! 酷狗概念版（platform=lite）协议常量
//! 对齐 KuGouMusicApi v1.6.3 与 MoeKoeMusic 默认配置

pub const GATEWAY_BASE: &str = "https://gateway.kugou.com";
pub const LOGIN_BASE: &str = "https://login-user.kugou.com";
pub const LOGIN_RETRY_BASE: &str = "https://loginserviceretry.kugou.com";
pub const LOGIN_SMS_BASE: &str = "http://login.user.kugou.com";
pub const USERSERVICE_BASE: &str = "https://userservice.kugou.com";

pub const SRC_APPID: u32 = 2919;
pub const LITE_APPID: u32 = 3116;
pub const LITE_CLIENTVER: u32 = 11440;
pub const WEB_QR_APPID: u32 = 1001;

/// 概念版 Android 签名盐（signatureAndroidParams / signParamsKey）
pub const LITE_SIGN_SALT: &str = "LnT6xpN3khm36zse0QzvmgTZ3waWdRSA";
/// Web 签名盐（二维码登录等）
pub const WEB_SIGN_SALT: &str = "NVPh5oo715z5DIWAeQlhMDsWXXQV4hwt";
/// 概念版 /song/url key 签名盐（signKey）
pub const LITE_PLAY_KEY_SALT: &str = "185672dd44712f60bb1736df5a377e82";
/// 设备注册签名盐
pub const REGISTER_SALT: &str = "1014";
/// 云盘签名盐
pub const CLOUD_SALT: &str = "ebd1ac3134c880bda6a2194537843caa0162e2e7";

/// 概念版登录态刷新 (login_by_token) p3 AES 密钥与 IV
pub const LITE_TOKEN_KEY: &str = "c24f74ca2820225badc01946dba4fdf7";
pub const LITE_TOKEN_IV: &str = "adc01946dba4fdf7";

/// 概念版手机号登录 t1 / t2 AES 密钥与 IV
pub const LITE_T1_KEY: &str = "5e4ef500e9597fe004bd09a46d8add98";
pub const LITE_T1_IV: &str = "04bd09a46d8add98";
pub const LITE_T2_KEY: &str = "fd14b35e3f81af3817a20ae7adae7020";
pub const LITE_T2_IV: &str = "17a20ae7adae7020";

/// 概念版默认页面追踪 ID（对齐 MoeKoeMusic & KuGouMusicApi）
pub const LITE_PAGE_ID: u64 = 967177915;
pub const LITE_PPAGE_ID: &str = "356753938,823673182,967485191";
pub const LITE_PID: u32 = 411;
pub const LITE_PID_VERSION: u32 = 3001;
pub const DEFAULT_UA: &str = "Android15-1070-11083-46-0-DiscoveryDRADProtocol-wifi";
pub const LOGIN_UA: &str = "Android16-1070-11440-130-0-LOGIN-wifi";

/// 概念版 RSA 公钥（PEM，严格按 RFC 7468 每 64 字符换行）
pub const LITE_RSA_PUBLIC_KEY_PEM: &str = "\
-----BEGIN PUBLIC KEY-----
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDECi0Np2UR87scwrvTr72L6oO0
1rBbbBPriSDFPxr3Z5syug0O24QyQO8bg27+0+4kBzTBTBOZ/WWU0WryL1JSXRTX
LgFVxtzIY41Pe7lPOgsfTCn5kZcvKhYKJesKnnJDNr5/abvTGf+rHG3YRwsCHcQ0
8/q6ifSioBszvb3QiwIDAQAB
-----END PUBLIC KEY-----";

/// 音质降级顺序（高 -> 低），对齐 MoeKoeMusic OnlineMusicQueue.js
pub const QUALITY_LEVELS: &[&str] = &[
    "viper_tape",
    "viper_clear",
    "viper_atmos",
    "high",
    "flac",
    "320",
    "128",
];

/// 登录失效错误码（官方仅 20017 / 20018 为登录态失效；30227 为云歌单未初始化）
pub const LOGIN_EXPIRED_CODES: &[i64] = &[20017, 20018];
/// 风控验证码错误码
pub const RISK_CAPTCHA_CODES: &[i64] = &[20028, 34139];
/// 今日 VIP 已领取（视作成功）
pub const VIP_ALREADY_RECEIVED_CODE: i64 = 131001;
