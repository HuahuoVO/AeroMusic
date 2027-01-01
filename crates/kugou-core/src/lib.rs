pub mod auth;
pub mod client;
pub mod config;
pub mod crypto;
pub mod discover;
pub mod playlist;
pub mod sign;
pub mod song;
pub mod types;
pub mod vip;

pub use client::{KugouClient, KugouError};
pub use types::{
    AuthSession, CommentItem, DeviceIdentity, HotSearchItem, LyricLine, PlayUrlResult,
    PlaylistSummary, QrCheckResult, QrCodePayload, RankSummary, SongClimax, SongItem,
    VipClaimResult, VipStatus,
};
