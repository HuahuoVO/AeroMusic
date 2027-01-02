mod state;

use chrono::NaiveDate;
use kugou_core::{
    AlbumSummary, ArtistSummary, AuthSession, BarragePage, CommentItem, CommentPage,
    HotSearchItem, KugouClient, KugouError, LyricLine, PlayUrlResult, PlaylistSummary,
    PlaylistTag, QrCheckResult, QrCodePayload, RankSummary, SongClimax, SongItem, VipClaimResult,
    VipStatus,
};
use serde_json::{json, Value};
use state::AppState;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex as StdMutex, OnceLock};
use tauri::{Manager, State};
#[cfg(desktop)]
use tauri::Emitter;

static EXITING: AtomicBool = AtomicBool::new(false);
static DESKTOP_LYRIC_LOCKED: AtomicBool = AtomicBool::new(false);

fn last_lyric_store() -> &'static StdMutex<Option<Value>> {
    static STORE: OnceLock<StdMutex<Option<Value>>> = OnceLock::new();
    STORE.get_or_init(|| StdMutex::new(None))
}

#[cfg(desktop)]
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg(desktop)]
fn open_desktop_lyric_window(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("desktop-lyric") {
        let _ = w.unminimize();
        let _ = w.show();
        return Ok(());
    }
    let mut builder = tauri::WebviewWindowBuilder::new(
        app,
        "desktop-lyric",
        tauri::WebviewUrl::App("desktop-lyric.html".into()),
    )
    .title("AeroMusic 桌面歌词")
    .inner_size(820.0, 156.0)
    .min_inner_size(420.0, 96.0)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(true)
    .focused(false);

    if let Ok(Some(mon)) = app.primary_monitor() {
        let sf = mon.scale_factor().max(1.0);
        let mon_w = mon.size().width as f64 / sf;
        let mon_h = mon.size().height as f64 / sf;
        let x = ((mon_w - 820.0) / 2.0).max(20.0);
        let y = (mon_h - 216.0).max(60.0);
        builder = builder.position(x, y);
    }

    let win = builder.build().map_err(err_str)?;
    let locked = DESKTOP_LYRIC_LOCKED.load(Ordering::SeqCst);
    let _ = win.set_ignore_cursor_events(locked);
    Ok(())
}

#[cfg(desktop)]
fn set_desktop_lyric_window_enabled(app: &tauri::AppHandle, target_on: bool) -> Result<bool, String> {
    if target_on {
        DESKTOP_LYRIC_LOCKED.store(false, Ordering::SeqCst);
        open_desktop_lyric_window(app)?;
        let _ = app.emit_to(
            "main",
            "aero://desktop-lyric-toggled",
            json!({ "enabled": true, "locked": false }),
        );
        Ok(true)
    } else {
        DESKTOP_LYRIC_LOCKED.store(false, Ordering::SeqCst);
        if let Some(w) = app.get_webview_window("desktop-lyric") {
            let _ = w.set_ignore_cursor_events(false);
            let _ = w.close();
        }
        let _ = app.emit_to(
            "main",
            "aero://desktop-lyric-toggled",
            json!({ "enabled": false, "locked": false }),
        );
        Ok(false)
    }
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = std::fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn clear_dir_contents(path: &Path) -> u64 {
    let mut freed = 0u64;
    if let Ok(rd) = std::fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                freed = freed.saturating_add(dir_size_bytes(&p));
                let _ = std::fs::remove_dir_all(&p);
            } else if let Ok(meta) = entry.metadata() {
                let len = meta.len();
                if std::fs::remove_file(&p).is_ok() {
                    freed = freed.saturating_add(len);
                }
            }
        }
    }
    freed
}

fn err_str(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
fn is_window_maximized(#[allow(unused_variables)] window: tauri::Window) -> bool {
    #[cfg(desktop)]
    {
        window.is_maximized().unwrap_or(false)
    }
    #[cfg(not(desktop))]
    {
        false
    }
}

#[tauri::command]
fn hide_to_tray(#[allow(unused_variables)] app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    {
        if let Some(w) = app.get_webview_window("main") {
            w.hide().map_err(err_str)?;
        }
    }
    Ok(())
}

#[tauri::command]
fn exit_app(app: tauri::AppHandle) {
    EXITING.store(true, Ordering::SeqCst);
    #[cfg(desktop)]
    {
        if let Some(lw) = app.get_webview_window("desktop-lyric") {
            let _ = lw.close();
        }
    }
    app.exit(0);
}

#[tauri::command]
async fn toggle_desktop_lyric(
    #[allow(unused_variables)] app: tauri::AppHandle,
    state: State<'_, AppState>,
    enabled: Option<bool>,
) -> Result<Value, String> {
    #[cfg(desktop)]
    {
        let currently_open = app.get_webview_window("desktop-lyric").is_some();
        let target = enabled.unwrap_or(!currently_open);
        let actual = set_desktop_lyric_window_enabled(&app, target)?;
        {
            let mut s = state.settings.lock().await;
            s.desktop_lyric_enabled = actual;
        }
        let _ = state.save().await;
        Ok(json!({
            "enabled": actual,
            "locked": DESKTOP_LYRIC_LOCKED.load(Ordering::SeqCst)
        }))
    }
    #[cfg(not(desktop))]
    {
        let target = enabled.unwrap_or(false);
        {
            let mut s = state.settings.lock().await;
            s.desktop_lyric_enabled = target;
        }
        let _ = state.save().await;
        Ok(json!({ "enabled": target, "locked": false }))
    }
}

#[tauri::command]
fn set_desktop_lyric_locked(
    #[allow(unused_variables)] app: tauri::AppHandle,
    locked: bool,
) -> Result<bool, String> {
    DESKTOP_LYRIC_LOCKED.store(locked, Ordering::SeqCst);
    #[cfg(desktop)]
    {
        if let Some(w) = app.get_webview_window("desktop-lyric") {
            w.set_ignore_cursor_events(locked).map_err(err_str)?;
        }
        let _ = app.emit_to("main", "aero://lyric-lock-changed", locked);
        let _ = app.emit_to("desktop-lyric", "aero://lyric-lock-changed", locked);
    }
    Ok(locked)
}

#[tauri::command]
fn get_desktop_lyric_state(#[allow(unused_variables)] app: tauri::AppHandle) -> Value {
    let latest = last_lyric_store()
        .lock()
        .ok()
        .and_then(|g| g.clone());
    #[cfg(desktop)]
    let enabled = app.get_webview_window("desktop-lyric").is_some();
    #[cfg(not(desktop))]
    let enabled = false;
    json!({
        "enabled": enabled,
        "locked": DESKTOP_LYRIC_LOCKED.load(Ordering::SeqCst),
        "latest": latest
    })
}

#[tauri::command]
fn push_desktop_lyric(#[allow(unused_variables)] app: tauri::AppHandle, payload: Value) {
    if let Ok(mut g) = last_lyric_store().lock() {
        *g = Some(payload.clone());
    }
    #[cfg(desktop)]
    {
        if app.get_webview_window("desktop-lyric").is_some() {
            let _ = app.emit_to("desktop-lyric", "aero://lyric-sync", payload);
        }
    }
}

#[tauri::command]
fn desktop_lyric_action(
    #[allow(unused_variables)] app: tauri::AppHandle,
    #[allow(unused_variables)] action: String,
) {
    #[cfg(desktop)]
    {
        if action == "show_main" {
            show_main_window(&app);
        } else {
            let _ = app.emit_to("main", "aero://media-action", action);
        }
    }
}

#[tauri::command]
async fn get_session(state: State<'_, AppState>) -> Result<Value, String> {
    let client = state.client.lock().await;
    let settings = state.settings.lock().await;
    Ok(json!({
        "auth": client.auth,
        "has_dfid": !client.device.dfid.is_empty() && client.device.dfid != "-",
        "preferred_quality": settings.preferred_quality,
        "auto_claim_vip": settings.auto_claim_vip,
        "theme": settings.theme,
        "max_cache_mb": settings.max_cache_mb,
        "close_action": settings.close_action,
        "desktop_lyric_enabled": settings.desktop_lyric_enabled
    }))
}

#[tauri::command]
async fn ensure_device(state: State<'_, AppState>) -> Result<String, String> {
    let dfid = {
        let mut client = state.client.lock().await;
        if !client.device.dfid.is_empty() && client.device.dfid != "-" {
            return Ok(client.device.dfid.clone());
        }
        client.register_device().await.map_err(err_str)?
    };
    state.save().await?;
    Ok(dfid)
}

#[tauri::command]
async fn qr_create(state: State<'_, AppState>) -> Result<QrCodePayload, String> {
    let client = state.client.lock().await;
    client.qr_create().await.map_err(err_str)
}

#[tauri::command]
async fn restore_auth(state: State<'_, AppState>, mut auth: AuthSession) -> Result<(), String> {
    if !auth.is_authenticated() {
        return Ok(());
    }
    let now = KugouClient::unix_secs();
    if auth.is_locally_expired(now) {
        return Ok(());
    }
    if auth.expires_at == 0 {
        auth.touch_retention(now);
    }
    {
        let mut client = state.client.lock().await;
        if !client.auth.is_authenticated() {
            client.auth = auth;
        }
    }
    state.save().await
}

#[tauri::command]
async fn qr_check(state: State<'_, AppState>, key: String) -> Result<QrCheckResult, String> {
    let res = {
        let mut client = state.client.lock().await;
        client.qr_check(&key).await.map_err(err_str)?
    };
    if res.status == 4 {
        state.save().await?;
    }
    Ok(res)
}

#[tauri::command]
async fn qr_authorize(state: State<'_, AppState>, qrcode: String) -> Result<Value, String> {
    let client = state.client.lock().await;
    client.qr_authorize(&qrcode).await.map_err(err_str)
}

#[tauri::command]
async fn export_sync_code(state: State<'_, AppState>) -> Result<String, String> {
    let client = state.client.lock().await;
    client.export_sync_code().map_err(err_str)
}

#[tauri::command]
async fn import_sync_code(state: State<'_, AppState>, code: String) -> Result<AuthSession, String> {
    let auth = {
        let mut client = state.client.lock().await;
        client.import_sync_code(&code).await.map_err(err_str)?
    };
    state.save().await?;
    Ok(auth)
}

#[tauri::command]
async fn get_diagnostics(state: State<'_, AppState>) -> Result<Value, String> {
    let (uid, nick, pic_scheme, tok_len, t1_len, dfid_ok, mid_len, detail_probe, pl_probe) = {
        let client = state.client.lock().await;
        let uid = client.auth.userid;
        let nick = client.auth.nickname.clone();
        let pic_scheme = if client.auth.pic.starts_with("https://") {
            "https"
        } else if client.auth.pic.starts_with("http://") {
            "http"
        } else {
            "empty"
        };
        let tok_len = client.auth.token.len();
        let t1_len = client.auth.t1.len();
        let dfid_ok = !client.device.dfid.is_empty() && client.device.dfid != "-";
        let mid_len = client.device.mid.len();
        let detail_probe = if client.auth.is_authenticated() {
            match client.user_detail().await {
                Ok(v) => format!(
                    "status={} err={} nick={}",
                    v.get("status").and_then(|x| x.as_i64()).unwrap_or(-1),
                    v.get("error_code").and_then(|x| x.as_i64()).unwrap_or(0),
                    v.pointer("/data/nickname").and_then(|x| x.as_str()).unwrap_or("")
                ),
                Err(e) => format!("err:{e}"),
            }
        } else {
            "unauthenticated".to_string()
        };
        let pl_probe = if client.auth.is_authenticated() {
            match client.user_playlists(20).await {
                Ok(list) => format!("ok:count={}", list.len()),
                Err(e) => format!("err:{e}"),
            }
        } else {
            "unauthenticated".to_string()
        };
        (uid, nick, pic_scheme, tok_len, t1_len, dfid_ok, mid_len, detail_probe, pl_probe)
    };
    Ok(json!({
        "uid": uid,
        "nickname": nick,
        "pic_scheme": pic_scheme,
        "tok_len": tok_len,
        "t1_len": t1_len,
        "dfid_ok": dfid_ok,
        "mid_len": mid_len,
        "user_detail": detail_probe,
        "user_playlists": pl_probe
    }))
}

#[tauri::command]
async fn send_sms(state: State<'_, AppState>, mobile: String) -> Result<Value, String> {
    let client = state.client.lock().await;
    client.send_sms_code(&mobile).await.map_err(err_str)
}

#[tauri::command]
async fn login_cellphone(
    state: State<'_, AppState>,
    mobile: String,
    code: String,
    userid: Option<u64>,
) -> Result<Value, String> {
    let res = {
        let mut client = state.client.lock().await;
        if client.device.dfid.is_empty() || client.device.dfid == "-" {
            let _ = client.register_device().await;
        }
        client
            .login_cellphone(&mobile, &code, userid)
            .await
            .map_err(err_str)?
    };
    if res.get("need_select").and_then(|x| x.as_bool()) != Some(true) {
        state.save().await?;
    }
    Ok(res)
}

#[tauri::command]
async fn logout(state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut client = state.client.lock().await;
        client.auth = AuthSession::default();
    }
    state.save().await
}

#[tauri::command]
async fn startup_maintenance(state: State<'_, AppState>) -> Result<Value, String> {
    let auto_claim = state.settings.lock().await.auto_claim_vip;
    let today = chrono::Local::now().date_naive();
    let now = KugouClient::unix_secs();
    let mut renewed = false;
    let mut vip_result: Option<VipClaimResult> = None;

    {
        let mut client = state.client.lock().await;
        if client.auth.is_authenticated() {
            // 每 5 天自动续期 token，确保本地 30 天内免登持续有效
            let should_renew = client
                .auth
                .last_login_renew_date
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                .map(|last| (today - last).num_days() >= 5)
                .unwrap_or(false);
            if should_renew {
                if let Ok(v) = client.renew_token().await {
                    if v.get("status").and_then(|x| x.as_i64()) == Some(1) {
                        client.auth.last_login_renew_date = Some(today.format("%Y-%m-%d").to_string());
                        client.auth.touch_retention(now);
                        renewed = true;
                    }
                }
            }
            // 若旧登录态缺少头像，自动补拉一次真实头像与昵称
            if client.auth.pic.is_empty() {
                let _ = client.refresh_profile().await;
            }
            if auto_claim {
                if let Ok(vr) = client.run_daily_vip_flow(false).await {
                    vip_result = Some(vr);
                }
            }
        }
    }
    state.save().await?;
    Ok(json!({ "renewed": renewed, "vip_claim": vip_result }))
}

#[tauri::command]
async fn refresh_profile(state: State<'_, AppState>) -> Result<Value, String> {
    let (auth, vip) = {
        let mut client = state.client.lock().await;
        let _ = client.refresh_profile().await;
        let vip = client.vip_detail().await.ok();
        (client.auth.clone(), vip)
    };
    let _ = state.save().await;
    Ok(json!({ "auth": auth, "vip": vip }))
}

#[tauri::command]
async fn get_cache_info(app: tauri::AppHandle) -> Result<Value, String> {
    let cache_dir = app
        .path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("AeroMusicCache"));
    let bytes = dir_size_bytes(&cache_dir);
    Ok(json!({ "disk_bytes": bytes, "path": cache_dir }))
}

#[tauri::command]
async fn clear_cache(app: tauri::AppHandle) -> Result<Value, String> {
    let cache_dir = app
        .path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("AeroMusicCache"));
    let freed = clear_dir_contents(&cache_dir);
    Ok(json!({ "freed_bytes": freed }))
}

#[tauri::command]
async fn vip_status(state: State<'_, AppState>) -> Result<VipStatus, String> {
    let client = state.client.lock().await;
    client.vip_detail().await.map_err(err_str)
}

#[tauri::command]
async fn claim_daily_vip(state: State<'_, AppState>) -> Result<VipClaimResult, String> {
    let res = {
        let mut client = state.client.lock().await;
        client.run_daily_vip_flow(true).await.map_err(err_str)?
    };
    state.save().await?;
    Ok(res)
}

#[tauri::command]
async fn search_songs(
    state: State<'_, AppState>,
    keywords: String,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .search_songs(&keywords, page.unwrap_or(1), pagesize.unwrap_or(30))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn resolve_play_url(
    state: State<'_, AppState>,
    hash: String,
    quality: Option<String>,
    album_id: Option<u64>,
    album_audio_id: Option<u64>,
) -> Result<PlayUrlResult, String> {
    let target_q = match quality {
        Some(q) if !q.is_empty() => q,
        _ => state.settings.lock().await.preferred_quality.clone(),
    };
    let client = state.client.lock().await;
    client
        .resolve_play_url(&hash, &target_q, album_id.unwrap_or(0), album_audio_id.unwrap_or(0))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn fetch_lyrics(
    state: State<'_, AppState>,
    keywords: String,
    hash: String,
) -> Result<Vec<LyricLine>, String> {
    let client = state.client.lock().await;
    client.fetch_lyrics(&keywords, &hash).await.map_err(err_str)
}

#[tauri::command]
async fn everyday_recommend(state: State<'_, AppState>) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client.everyday_recommend().await.map_err(err_str)
}

#[tauri::command]
async fn everyday_more(state: State<'_, AppState>) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client.everyday_more().await.map_err(err_str)
}

#[tauri::command]
async fn everyday_style_recommend(state: State<'_, AppState>) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client.everyday_style_recommend().await.map_err(err_str)
}

#[tauri::command]
async fn personal_fm(state: State<'_, AppState>) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client.personal_fm().await.map_err(err_str)
}

#[tauri::command]
async fn user_playlists(state: State<'_, AppState>) -> Result<Vec<PlaylistSummary>, String> {
    let first = {
        let client = state.client.lock().await;
        client.user_playlists(100).await
    };
    match first {
        Ok(list) => Ok(list),
        Err(KugouError::Api { code: 30227, .. }) => {
            // 先尝试 renew_token 同步一次，如仍返回 30227 则如实反馈 UID 与原因引导
            let (uid, retried) = {
                let mut client = state.client.lock().await;
                let _ = client.renew_token().await;
                let uid = client.auth.userid;
                (uid, client.user_playlists(100).await)
            };
            let _ = state.save().await;
            retried.map_err(|_| {
                format!(
                    "歌单接口返回 30227（当前 UID: {uid}）：请核对与电脑端 UID 是否一致（酷狗微信扫码号与未绑定手机的短信登录号属于不同 UID）；若不一致，可在电脑端「个人中心」复制同步口令到手机「口令同步」一键登录主号"
                )
            })
        }
        Err(KugouError::LoginExpired(code)) => {
            let retried = {
                let mut client = state.client.lock().await;
                let _ = client.renew_token().await;
                client.user_playlists(100).await
            };
            let _ = state.save().await;
            retried.map_err(|_| {
                format!("登录凭证已失效（错误码 {code}），请点击左上角头像进入个人中心退出后重新登录")
            })
        }
        Err(e) => Err(err_str(e)),
    }
}

#[tauri::command]
async fn playlist_tracks(
    state: State<'_, AppState>,
    global_collection_id: String,
    listid: Option<u64>,
    is_mine: Option<bool>,
    page: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .playlist_tracks_smart(
            &global_collection_id,
            listid,
            is_mine.unwrap_or(false),
            page.unwrap_or(1),
            300,
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn collect_playlist(
    state: State<'_, AppState>,
    name: String,
    list_create_userid: u64,
    list_create_listid: u64,
    list_create_gid: String,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .collect_playlist(&name, list_create_userid, list_create_listid, &list_create_gid)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn top_playlists(
    state: State<'_, AppState>,
    category_id: Option<u64>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<PlaylistSummary>, String> {
    let client = state.client.lock().await;
    client
        .top_playlists(category_id.unwrap_or(0), page.unwrap_or(1), pagesize.unwrap_or(24))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn rank_list(state: State<'_, AppState>) -> Result<Vec<RankSummary>, String> {
    let client = state.client.lock().await;
    client.rank_list().await.map_err(err_str)
}

#[tauri::command]
async fn rank_audio(
    state: State<'_, AppState>,
    rankid: u64,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .rank_audio(rankid, page.unwrap_or(1), pagesize.unwrap_or(50))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn top_songs(
    state: State<'_, AppState>,
    tab: Option<String>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .top_songs(tab.as_deref().unwrap_or("all"), page.unwrap_or(1), pagesize.unwrap_or(50))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn search_hot(state: State<'_, AppState>) -> Result<Vec<HotSearchItem>, String> {
    let client = state.client.lock().await;
    client.search_hot().await.map_err(err_str)
}

#[tauri::command]
async fn search_suggest(state: State<'_, AppState>, keywords: String) -> Result<Vec<String>, String> {
    let client = state.client.lock().await;
    client.search_suggest(&keywords).await.map_err(err_str)
}

#[tauri::command]
async fn user_history(state: State<'_, AppState>) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client.user_history_songs().await.map_err(err_str)
}

#[tauri::command]
async fn song_comments(
    state: State<'_, AppState>,
    mixsongid: u64,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<CommentItem>, String> {
    let client = state.client.lock().await;
    client
        .song_comments(mixsongid, page.unwrap_or(1), pagesize.unwrap_or(30))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn album_songs(
    state: State<'_, AppState>,
    album_id: u64,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .album_songs(album_id, page.unwrap_or(1), pagesize.unwrap_or(50))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn song_climax(
    state: State<'_, AppState>,
    hash: String,
) -> Result<Option<SongClimax>, String> {
    let client = state.client.lock().await;
    client.song_climax(&hash).await.map_err(err_str)
}

#[tauri::command]
async fn audio_related(
    state: State<'_, AppState>,
    album_audio_id: u64,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .audio_related(album_audio_id, page.unwrap_or(1), pagesize.unwrap_or(30))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn create_playlist(
    state: State<'_, AppState>,
    name: String,
    is_private: Option<bool>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .create_playlist(&name, is_private.unwrap_or(false))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn delete_playlist(state: State<'_, AppState>, listid: u64) -> Result<Value, String> {
    let client = state.client.lock().await;
    client.delete_playlist(listid).await.map_err(err_str)
}

#[tauri::command]
async fn add_tracks_to_playlist(
    state: State<'_, AppState>,
    listid: u64,
    songs: Vec<SongItem>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .add_tracks_to_playlist(listid, &songs)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn remove_tracks_from_playlist(
    state: State<'_, AppState>,
    listid: u64,
    fileids: Vec<u64>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .remove_tracks_from_playlist(listid, &fileids)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn playlist_update(
    state: State<'_, AppState>,
    listid: u64,
    name: Option<String>,
    intro: Option<String>,
    tags: Option<String>,
    sort: Option<u64>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .playlist_update(
            listid,
            name.as_deref(),
            intro.as_deref(),
            tags.as_deref(),
            sort,
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn playlist_tracks_sort(
    state: State<'_, AppState>,
    listid: u64,
    ordered_fileids: Vec<u64>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .playlist_tracks_sort(listid, &ordered_fileids)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn import_playlist_url(state: State<'_, AppState>, url: String) -> Result<Value, String> {
    let client = state.client.lock().await;
    client.import_playlist_url(&url).await.map_err(err_str)
}

#[tauri::command]
async fn import_playlist_status(
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client.import_playlist_status(&ids).await.map_err(err_str)
}

#[tauri::command]
async fn playlist_tags(state: State<'_, AppState>) -> Result<Vec<PlaylistTag>, String> {
    let client = state.client.lock().await;
    client.playlist_tags().await.map_err(err_str)
}

#[tauri::command]
async fn playlist_similar(
    state: State<'_, AppState>,
    global_collection_id: String,
) -> Result<Vec<PlaylistSummary>, String> {
    let client = state.client.lock().await;
    client
        .playlist_similar(&global_collection_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn search_artists(
    state: State<'_, AppState>,
    keywords: String,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<ArtistSummary>, String> {
    let client = state.client.lock().await;
    client
        .search_artists(&keywords, page.unwrap_or(1), pagesize.unwrap_or(20))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn artist_detail(
    state: State<'_, AppState>,
    author_id: u64,
) -> Result<ArtistSummary, String> {
    let client = state.client.lock().await;
    client.artist_detail(author_id).await.map_err(err_str)
}

#[tauri::command]
async fn artist_audios(
    state: State<'_, AppState>,
    author_id: u64,
    sort: Option<String>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<SongItem>, String> {
    let client = state.client.lock().await;
    client
        .artist_audios(
            author_id,
            sort.as_deref().unwrap_or("hot"),
            page.unwrap_or(1),
            pagesize.unwrap_or(30),
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn artist_albums(
    state: State<'_, AppState>,
    author_id: u64,
    sort: Option<String>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<AlbumSummary>, String> {
    let client = state.client.lock().await;
    client
        .artist_albums(
            author_id,
            sort.as_deref().unwrap_or("hot"),
            page.unwrap_or(1),
            pagesize.unwrap_or(30),
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn artist_set_follow(
    state: State<'_, AppState>,
    author_id: u64,
    follow: bool,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .artist_set_follow(author_id, follow)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn user_followed_artists(state: State<'_, AppState>) -> Result<Vec<ArtistSummary>, String> {
    let client = state.client.lock().await;
    client.user_followed_artists().await.map_err(err_str)
}

#[tauri::command]
async fn artist_follow_newsongs(
    state: State<'_, AppState>,
    last_album_id: Option<u64>,
    pagesize: Option<u32>,
    opt_sort: Option<u32>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .artist_follow_newsongs(
            last_album_id.unwrap_or(0),
            pagesize.unwrap_or(30),
            opt_sort.unwrap_or(1),
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn song_comments_page(
    state: State<'_, AppState>,
    mixsongid: u64,
    hash: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<CommentPage, String> {
    let client = state.client.lock().await;
    client
        .song_comments_page(
            mixsongid,
            hash.as_deref().unwrap_or(""),
            sort.as_deref().unwrap_or("hot"),
            page.unwrap_or(1),
            pagesize.unwrap_or(30),
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn comment_floor(
    state: State<'_, AppState>,
    special_id: String,
    tid: String,
    mixsongid: Option<u64>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<Vec<CommentItem>, String> {
    let client = state.client.lock().await;
    client
        .comment_floor(
            &special_id,
            &tid,
            mixsongid.unwrap_or(0),
            page.unwrap_or(1),
            pagesize.unwrap_or(30),
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn send_song_comment(
    state: State<'_, AppState>,
    mixsongid: u64,
    special_id: Option<String>,
    song_name: Option<String>,
    content: String,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .send_song_comment(
            mixsongid,
            special_id.as_deref(),
            song_name.as_deref(),
            &content,
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn reply_song_comment(
    state: State<'_, AppState>,
    special_id: String,
    song_name: Option<String>,
    tid: String,
    pid: Option<String>,
    reply_user_name: Option<String>,
    reply_content: Option<String>,
    content: String,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .reply_song_comment(
            &special_id,
            song_name.as_deref().unwrap_or(""),
            &tid,
            pid.as_deref(),
            reply_user_name.as_deref(),
            reply_content.as_deref(),
            &content,
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn delete_song_comment(
    state: State<'_, AppState>,
    special_id: String,
    cid: String,
    tid: Option<String>,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .delete_song_comment(&special_id, &cid, tid.as_deref())
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn song_barrage(
    state: State<'_, AppState>,
    hash: String,
    mixsongid: Option<u64>,
    special_id: Option<String>,
    page: Option<u32>,
    pagesize: Option<u32>,
) -> Result<BarragePage, String> {
    let client = state.client.lock().await;
    client
        .song_barrage(
            &hash,
            mixsongid.unwrap_or(0),
            special_id.as_deref(),
            page.unwrap_or(1),
            pagesize.unwrap_or(40),
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn send_song_barrage(
    state: State<'_, AppState>,
    hash: String,
    mixsongid: Option<u64>,
    special_id: Option<String>,
    song_name: Option<String>,
    content: String,
) -> Result<Value, String> {
    let client = state.client.lock().await;
    client
        .send_song_barrage(
            &hash,
            mixsongid.unwrap_or(0),
            special_id.as_deref(),
            song_name.as_deref(),
            &content,
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn save_preferences(
    state: State<'_, AppState>,
    preferred_quality: Option<String>,
    auto_claim_vip: Option<bool>,
    theme: Option<String>,
    max_cache_mb: Option<u32>,
    close_action: Option<String>,
    desktop_lyric_enabled: Option<bool>,
) -> Result<(), String> {
    {
        let mut s = state.settings.lock().await;
        if let Some(q) = preferred_quality {
            s.preferred_quality = q;
        }
        if let Some(a) = auto_claim_vip {
            s.auto_claim_vip = a;
        }
        if let Some(t) = theme {
            s.theme = t;
        }
        if let Some(mb) = max_cache_mb {
            s.max_cache_mb = mb.clamp(30, 500);
        }
        if let Some(ca) = close_action {
            if matches!(ca.as_str(), "ask" | "tray" | "exit") {
                s.close_action = ca;
            }
        }
        if let Some(dl) = desktop_lyric_enabled {
            s.desktop_lyric_enabled = dl;
        }
    }
    state.save().await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .setup(|app| {
            let dir = app
                .path()
                .app_data_dir()
                .or_else(|_| app.path().app_local_data_dir())
                .unwrap_or_else(|_| std::env::temp_dir().join("AeroMusic"));
            let _ = std::fs::create_dir_all(&dir);
            let store_path = dir.join("session.json");
            app.manage(AppState::load(store_path));

            #[cfg(desktop)]
            {
                use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

                let show_i = MenuItem::with_id(app, "tray_show", "显示 AeroMusic", true, None::<&str>)?;
                let toggle_i = MenuItem::with_id(app, "tray_toggle", "播放 / 暂停", true, None::<&str>)?;
                let prev_i = MenuItem::with_id(app, "tray_prev", "上一首", true, None::<&str>)?;
                let next_i = MenuItem::with_id(app, "tray_next", "下一首", true, None::<&str>)?;
                let sep1 = PredefinedMenuItem::separator(app)?;
                let lyric_i = MenuItem::with_id(app, "tray_lyric", "显示 / 隐藏桌面歌词", true, None::<&str>)?;
                let unlock_i = MenuItem::with_id(app, "tray_unlock_lyric", "解锁桌面歌词穿透", true, None::<&str>)?;
                let sep2 = PredefinedMenuItem::separator(app)?;
                let quit_i = MenuItem::with_id(app, "tray_quit", "退出 AeroMusic", true, None::<&str>)?;

                let menu = Menu::with_items(
                    app,
                    &[
                        &show_i, &toggle_i, &prev_i, &next_i, &sep1, &lyric_i, &unlock_i, &sep2, &quit_i,
                    ],
                )?;

                let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                    .menu(&menu)
                    .tooltip("AeroMusic")
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app_handle, event| match event.id.as_ref() {
                        "tray_show" => show_main_window(app_handle),
                        "tray_toggle" => {
                            let _ = app_handle.emit_to("main", "aero://media-action", "toggle");
                        }
                        "tray_prev" => {
                            let _ = app_handle.emit_to("main", "aero://media-action", "prev");
                        }
                        "tray_next" => {
                            let _ = app_handle.emit_to("main", "aero://media-action", "next");
                        }
                        "tray_lyric" => {
                            let is_open = app_handle.get_webview_window("desktop-lyric").is_some();
                            if let Ok(actual) = set_desktop_lyric_window_enabled(app_handle, !is_open) {
                                let app_clone = app_handle.clone();
                                tauri::async_runtime::spawn(async move {
                                    let st = app_clone.state::<AppState>();
                                    {
                                        let mut s = st.settings.lock().await;
                                        s.desktop_lyric_enabled = actual;
                                    }
                                    let _ = st.save().await;
                                });
                            }
                        }
                        "tray_unlock_lyric" => {
                            DESKTOP_LYRIC_LOCKED.store(false, Ordering::SeqCst);
                            if let Some(w) = app_handle.get_webview_window("desktop-lyric") {
                                let _ = w.set_ignore_cursor_events(false);
                            }
                            let _ = app_handle.emit_to("main", "aero://lyric-lock-changed", false);
                            let _ = app_handle.emit_to("desktop-lyric", "aero://lyric-lock-changed", false);
                        }
                        "tray_quit" => {
                            EXITING.store(true, Ordering::SeqCst);
                            if let Some(lw) = app_handle.get_webview_window("desktop-lyric") {
                                let _ = lw.close();
                            }
                            app_handle.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| match event {
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                        | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        } => {
                            show_main_window(tray.app_handle());
                        }
                        _ => {}
                    });

                if let Some(icon) = app.default_window_icon().cloned() {
                    tray_builder = tray_builder.icon(icon);
                }
                let _ = tray_builder.build(app);
            }

            Ok(())
        });

    #[cfg(desktop)]
    let builder = builder.on_window_event(|window, event| match event {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            if window.label() == "main" {
                if EXITING.load(Ordering::SeqCst) {
                    if let Some(lw) = window.app_handle().get_webview_window("desktop-lyric") {
                        let _ = lw.close();
                    }
                    return;
                }
                let action = {
                    let st = window.app_handle().state::<AppState>();
                    tauri::async_runtime::block_on(async { st.settings.lock().await.close_action.clone() })
                };
                match action.as_str() {
                    "tray" => {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                    "exit" => {
                        EXITING.store(true, Ordering::SeqCst);
                        if let Some(lw) = window.app_handle().get_webview_window("desktop-lyric") {
                            let _ = lw.close();
                        }
                        window.app_handle().exit(0);
                    }
                    _ => {
                        api.prevent_close();
                        let _ = window.emit("aero://ask-close", ());
                    }
                }
            } else if window.label() == "desktop-lyric" && !EXITING.load(Ordering::SeqCst) {
                DESKTOP_LYRIC_LOCKED.store(false, Ordering::SeqCst);
                let _ = window.app_handle().emit_to(
                    "main",
                    "aero://desktop-lyric-toggled",
                    json!({ "enabled": false, "locked": false }),
                );
                let app_clone = window.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    let st = app_clone.state::<AppState>();
                    {
                        let mut s = st.settings.lock().await;
                        s.desktop_lyric_enabled = false;
                    }
                    let _ = st.save().await;
                });
            }
        }
        _ => {}
    });

    builder
        .invoke_handler(tauri::generate_handler![
            is_window_maximized,
            hide_to_tray,
            exit_app,
            toggle_desktop_lyric,
            set_desktop_lyric_locked,
            get_desktop_lyric_state,
            push_desktop_lyric,
            desktop_lyric_action,
            get_session,
            restore_auth,
            ensure_device,
            qr_create,
            qr_check,
            qr_authorize,
            export_sync_code,
            import_sync_code,
            get_diagnostics,
            send_sms,
            login_cellphone,
            logout,
            startup_maintenance,
            refresh_profile,
            get_cache_info,
            clear_cache,
            vip_status,
            claim_daily_vip,
            search_songs,
            resolve_play_url,
            fetch_lyrics,
            everyday_recommend,
            everyday_more,
            everyday_style_recommend,
            personal_fm,
            user_playlists,
            playlist_tracks,
            collect_playlist,
            top_playlists,
            rank_list,
            rank_audio,
            top_songs,
            search_hot,
            search_suggest,
            user_history,
            song_comments,
            album_songs,
            song_climax,
            audio_related,
            create_playlist,
            delete_playlist,
            add_tracks_to_playlist,
            remove_tracks_from_playlist,
            playlist_update,
            playlist_tracks_sort,
            import_playlist_url,
            import_playlist_status,
            playlist_tags,
            playlist_similar,
            search_artists,
            artist_detail,
            artist_audios,
            artist_albums,
            artist_set_follow,
            user_followed_artists,
            artist_follow_newsongs,
            song_comments_page,
            comment_floor,
            send_song_comment,
            reply_song_comment,
            delete_song_comment,
            song_barrage,
            send_song_barrage,
            save_preferences,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AeroMusic");
}
