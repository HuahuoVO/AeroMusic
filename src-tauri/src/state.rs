use kugou_core::{AuthSession, DeviceIdentity, KugouClient};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::Mutex;

fn default_max_cache_mb() -> u32 {
    100
}

fn default_close_action() -> String {
    "ask".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedState {
    pub device: DeviceIdentity,
    pub auth: AuthSession,
    pub preferred_quality: String,
    pub auto_claim_vip: bool,
    pub theme: String,
    #[serde(default = "default_max_cache_mb")]
    pub max_cache_mb: u32,
    /// Windows 关闭按钮行为："ask" | "tray" | "exit"
    #[serde(default = "default_close_action")]
    pub close_action: String,
    /// 是否默认开启桌面歌词
    #[serde(default)]
    pub desktop_lyric_enabled: bool,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            device: KugouClient::generate_device(),
            auth: AuthSession::default(),
            preferred_quality: "high".to_string(),
            auto_claim_vip: true,
            theme: "light".to_string(),
            max_cache_mb: default_max_cache_mb(),
            close_action: default_close_action(),
            desktop_lyric_enabled: false,
        }
    }
}

pub struct AppState {
    pub client: Mutex<KugouClient>,
    pub settings: Mutex<PersistedState>,
    pub store_path: PathBuf,
}

impl AppState {
    pub fn load(store_path: PathBuf) -> Self {
        let mut persisted: PersistedState = std::fs::read_to_string(&store_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let now = KugouClient::unix_secs();
        if persisted.auth.is_authenticated() {
            if persisted.auth.is_locally_expired(now) {
                persisted.auth = AuthSession::default();
            } else if persisted.auth.expires_at == 0 {
                persisted.auth.touch_retention(now);
            }
        }
        let client = KugouClient::new(Some(persisted.device.clone()), Some(persisted.auth.clone()));
        Self {
            client: Mutex::new(client),
            settings: Mutex::new(persisted),
            store_path,
        }
    }

    pub async fn save(&self) -> Result<(), String> {
        let client = self.client.lock().await;
        let mut settings = self.settings.lock().await;
        settings.device = client.device.clone();
        settings.auth = client.auth.clone();
        if let Some(parent) = self.store_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all {:?}: {e}", parent))?;
        }
        let json = serde_json::to_string_pretty(&*settings).map_err(|e| e.to_string())?;
        let tmp = self.store_path.with_extension("json.tmp");
        std::fs::write(&tmp, &json).map_err(|e| format!("write tmp {:?}: {e}", tmp))?;
        if let Err(_) = std::fs::rename(&tmp, &self.store_path) {
            std::fs::write(&self.store_path, &json).map_err(|e| format!("write {:?}: {e}", self.store_path))?;
            let _ = std::fs::remove_file(&tmp);
        }
        Ok(())
    }
}
