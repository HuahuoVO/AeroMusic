pub mod artist;
pub mod auth;
pub mod client;
pub mod comment;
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
    AlbumSummary, ArtistSummary, AuthSession, BarrageItem, BarragePage, CommentItem, CommentPage,
    DeviceIdentity, HotSearchItem, LyricLine, PlayUrlResult, PlaylistSummary, PlaylistTag,
    QrCheckResult, QrCodePayload, RankSummary, SongClimax, SongItem, VipClaimResult, VipStatus,
};
