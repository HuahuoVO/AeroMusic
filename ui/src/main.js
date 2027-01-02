import { api, isTauri, listenEvent } from './api.js';
import { hydrateIcons, svgIcon } from './icons.js';
import { renderQrSvg } from './qrcode.js';
import { initParticles } from './stage.js';

const $ = (id) => document.getElementById(id);

const CACHE_KEYS = {
  auth: 'aero_auth_v1',
  playlists: 'aero_playlists_v1',
  daily: 'aero_daily_v1',
  fm: 'aero_fm_v1',
  theme: 'aero_theme_v1',
  quality: 'aero_quality_v1',
  playMode: 'aero_mode_v1',
  volume: 'aero_vol_v1',
  maxCacheMb: 'aero_cache_mb_v1',
  closeAction: 'aero_close_action_v1',
  barrageEnabled: 'aero_barrage_v1',
};

const AUTH_RETENTION_SECS = 30 * 24 * 60 * 60;
const MAX_INFINITE_SONGS = 300;
const MAX_INFINITE_PLAYLISTS = 200;

function readCache(key, fallback = null) {
  try {
    const raw = localStorage.getItem(key);
    return raw ? JSON.parse(raw) : fallback;
  } catch {
    return fallback;
  }
}

function writeCache(key, value) {
  try {
    if (value == null) {
      localStorage.removeItem(key);
      return;
    }
    // 防止本地列表缓存无限膨胀占用手机存储
    let payload = value;
    if (key === CACHE_KEYS.daily && Array.isArray(value)) payload = value.slice(0, 50);
    else if (key === CACHE_KEYS.fm && Array.isArray(value)) payload = value.slice(0, 30);
    else if (key === CACHE_KEYS.playlists && Array.isArray(value)) payload = value.slice(0, 100);
    localStorage.setItem(key, JSON.stringify(payload));
  } catch {}
}

function isAuthed(auth = state.auth) {
  if (!auth?.token || !(Number(auth?.userid) > 0)) return false;
  const exp = Number(auth?.expires_at || 0);
  if (exp > 0 && Math.floor(Date.now() / 1000) >= exp) return false;
  return true;
}

function persistAuth(auth) {
  if (!auth || !auth.token || !(Number(auth.userid) > 0)) {
    state.auth = null;
    writeCache(CACHE_KEYS.auth, null);
    return null;
  }
  const now = Math.floor(Date.now() / 1000);
  const normalized = {
    ...auth,
    saved_at: Number(auth.saved_at) || now,
    expires_at: Number(auth.expires_at) > now ? Number(auth.expires_at) : now + AUTH_RETENTION_SECS,
  };
  state.auth = normalized;
  writeCache(CACHE_KEYS.auth, normalized);
  return normalized;
}

function formatBytes(bytes) {
  const n = Math.max(0, Number(bytes) || 0);
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

function getLocalStorageCacheBytes() {
  let bytes = 0;
  for (const k of [CACHE_KEYS.playlists, CACHE_KEYS.daily, CACHE_KEYS.fm]) {
    try {
      const raw = localStorage.getItem(k);
      if (raw) bytes += raw.length * 2;
    } catch {}
  }
  return bytes;
}

const state = {
  auth: null,
  vipInfo: null,
  theme: 'light',
  quality: 'high',
  maxCacheMb: 100,
  view: 'daily',
  currentPlaylist: null,
  currentRank: null,
  searchKeyword: '',
  playlists: [],
  dailySongs: [],
  songs: [],
  fmSongs: [],
  fmIndex: 0,
  queue: [],
  queueIndex: -1,
  currentSong: null,
  lyrics: [],
  activeLyricIdx: -1,
  playMode: 'loop', // loop | one | shuffle
  isPlaying: false,
  pickSong: null,
  qrTimer: null,
  qrRunId: 0,
  qrKey: '',
  pendingRetry: null,
  lyricRaf: 0,
  wordNodes: [],
  menuSong: null,
  menuSongIdx: -1,
  playReqId: 0,
  lyricReqId: 0,
  climaxReqId: 0,
  viewReqId: 0,
  climax: null,
  playbackRate: 1,
  sleepEndAt: 0,
  sleepTimerId: null,
  seekDragging: false,
  backupUrls: [],
  lastVolume: 0.85,
  profileSyncDone: false,
  closeAction: 'ask', // ask | tray | exit
  desktopLyricEnabled: false,
  desktopLyricLocked: false,
  bgLyricTimer: null,
  lastDesktopPushAt: 0,
  lastDesktopPushSig: '',
  currentArtist: null,
  artistTab: 'hot',
  artistAlbums: [],
  followedArtists: [],
  followFeedLastAlbumId: 0,
  playlistTags: [],
  playlistCategoryId: 0,
  playlistRawSongs: [],
  playlistFilter: '',
  playlistSortMode: false,
  commentsCtx: {
    song: null,
    tab: 'hot',
    page: 1,
    specialId: '',
    songName: '',
    items: [],
    replyTarget: null,
    loading: false,
    hasMore: false,
  },
  barrageEnabled: false,
  barrageCache: {},
  barrageTimer: null,
  barrageCursor: 0,
  barrageLaneBusy: [0, 0, 0, 0],
  pager: { kind: '', page: 1, loading: false, hasMore: false, stage: 0, emptyStreak: 0, fallbackPage: 1 },
};

const isAndroidNative = () => Boolean(window.AeroAndroid);
const isWindowsDesktop = () => Boolean(isTauri() && !window.AeroAndroid && !/Android/i.test(navigator.userAgent));

const DEFAULT_ICON = './assets/music-icon.png';
const QUALITY_LABELS = {
  viper_clear: '超清',
  viper_atmos: '全景声',
  high: 'Hi-Res',
  flac: 'FLAC',
  '320': '320k',
  '128': '128k',
};

const audio = $('audioEl');
const particles = initParticles($('particleCanvas'));

// Folia-major 风格 StatusToast 卡片气泡（色调图标磁贴 + SVG 圆角倒计时排空环）
function toast(title, msOrOpts = 3000) {
  const opts = typeof msOrOpts === 'number' ? { ms: msOrOpts } : (msOrOpts || {});
  const ms = opts.ms ?? 3000;
  const tone = opts.tone || (String(title).includes('失败') || String(title).includes('错误') ? 'err' : String(title).includes('成功') || String(title).includes('已') ? 'ok' : 'info');
  const iconName = tone === 'ok' ? 'check' : tone === 'err' ? 'alert' : 'info';
  const stack = $('toastContainer');
  while (stack.children.length >= 4) stack.firstElementChild.remove();

  const el = document.createElement('div');
  el.className = `status-toast ${tone === 'ok' ? 'is-ok' : tone === 'err' ? 'is-err' : ''}`;
  el.innerHTML = `
    <div class="status-toast-icon-tile ${tone === 'ok' ? 'is-ok' : tone === 'err' ? 'is-err' : ''}">
      ${svgIcon(iconName, 16)}
      <svg class="status-toast-ring" viewBox="0 0 42 42" aria-hidden="true">
        <rect class="status-toast-ring-track" x="1" y="1" width="40" height="40" rx="12" pathLength="100"/>
        <rect class="status-toast-ring-progress" x="1" y="1" width="40" height="40" rx="12" pathLength="100" style="animation-duration:${ms}ms"/>
      </svg>
    </div>
    <div class="status-toast-body">
      <div class="status-toast-title">${escapeHtml(title)}</div>
      ${opts.subtitle ? `<div class="status-toast-sub">${escapeHtml(opts.subtitle)}</div>` : ''}
    </div>
    <button class="status-toast-close" type="button" aria-label="关闭">${svgIcon('winClose', 13)}</button>
  `;
  const dismiss = () => {
    if (el.classList.contains('is-leaving')) return;
    el.classList.add('is-leaving');
    setTimeout(() => el.remove(), 220);
  };
  el.querySelector('.status-toast-close').onclick = dismiss;
  const timer = setTimeout(dismiss, ms);
  el.addEventListener('pointerenter', () => {
    clearTimeout(timer);
    const prog = el.querySelector('.status-toast-ring-progress');
    if (prog) prog.style.animationPlayState = 'paused';
  });
  el.addEventListener('pointerleave', () => {
    const prog = el.querySelector('.status-toast-ring-progress');
    if (prog) prog.style.animationPlayState = 'running';
    setTimeout(dismiss, Math.min(ms, 1800));
  });
  stack.appendChild(el);
}

// 统一玻璃拟态确认气泡框（替代原生 window.confirm）
function glassConfirm({ title = '确认操作', message = '', okText = '确认', cancelText = '取消', danger = false } = {}) {
  return new Promise((resolve) => {
    $('confirmTitle').textContent = title;
    $('confirmMsg').textContent = message;
    const okBtn = $('confirmOkBtn');
    const cancelBtn = $('confirmCancelBtn');
    const tile = $('confirmTile');
    okBtn.textContent = okText;
    cancelBtn.textContent = cancelText;
    okBtn.classList.toggle('danger', danger);
    tile.classList.toggle('is-err', danger);
    tile.innerHTML = svgIcon(danger ? 'alert' : 'info', 16);
    openModal('confirmModal');

    const cleanup = (val) => {
      okBtn.onclick = null;
      cancelBtn.onclick = null;
      closeModal('confirmModal');
      resolve(val);
    };
    okBtn.onclick = () => cleanup(true);
    cancelBtn.onclick = () => cleanup(false);
  });
}

// Folia-major useRadioCardTilt.ts 复刻：桌面指针 3D 倾斜按压 + 动态光斑反射
function attachTilt(el, maxDeg = 5.5) {
  if (!el || el.dataset.tiltBound === '1') return;
  el.dataset.tiltBound = '1';
  el.classList.add('tilt-card');
  const skip = (e) => e.pointerType === 'touch' || (e.target instanceof Element && e.target.closest('button, input, select, a'));
  const apply = (e, pressed) => {
    const box = el.getBoundingClientRect();
    if (!box.width || !box.height) return;
    const nx = Math.max(-1, Math.min(1, ((e.clientX - box.left) / box.width) * 2 - 1));
    const ny = Math.max(-1, Math.min(1, ((e.clientY - box.top) / box.height) * 2 - 1));
    const depth = pressed ? 1.25 : 1;
    el.classList.add('is-tilting');
    el.style.transform = `perspective(900px) rotateX(${(-ny * maxDeg * depth).toFixed(2)}deg) rotateY(${(nx * maxDeg * depth).toFixed(2)}deg) scale(${pressed ? 0.98 : 1.012})`;
    el.style.setProperty('--gx', `${((nx + 1) * 50).toFixed(1)}%`);
    el.style.setProperty('--gy', `${((ny + 1) * 50).toFixed(1)}%`);
    el.style.setProperty('--glare-op', '1');
  };
  const reset = () => {
    el.classList.remove('is-tilting');
    el.style.transform = '';
    el.style.setProperty('--glare-op', '0');
  };
  el.addEventListener('pointermove', (e) => { if (!skip(e)) apply(e, e.buttons !== 0); });
  el.addEventListener('pointerdown', (e) => { if (!skip(e)) apply(e, true); });
  el.addEventListener('pointerup', (e) => { if (!skip(e)) apply(e, false); });
  el.addEventListener('pointerleave', reset);
  el.addEventListener('pointercancel', reset);
}

function setQualityUI(q) {
  state.quality = q;
  const lbl = $('qualityLabel');
  if (lbl) lbl.textContent = QUALITY_LABELS[q] || q;
  document.querySelectorAll('#qualityPopover .q-opt').forEach((b) => b.classList.toggle('active', b.dataset.q === q));
}

function toggleQualityPopover(force) {
  const wrap = $('qualityWrap');
  const pop = $('qualityPopover');
  if (!wrap || !pop) return;
  const next = typeof force === 'boolean' ? force : !pop.classList.contains('is-open');
  wrap.classList.toggle('is-open', next);
  pop.classList.toggle('is-open', next);
  pop.setAttribute('aria-hidden', String(!next));
}

function openSongMenu(song, idx, anchorEvent) {
  state.menuSong = song;
  state.menuSongIdx = idx;
  const pop = $('songMenuPopover');
  const remBtn = $('ctxRemoveBtn');
  remBtn.hidden = !(state.view === 'playlist' && state.currentPlaylist?.is_mine && song.fileid);
  const vp = $('winViewport');
  const vr = vp ? vp.getBoundingClientRect() : { left: 0, top: 0, width: window.innerWidth, height: window.innerHeight };
  const x = Math.min(vr.width - 184, Math.max(12, anchorEvent.clientX - vr.left - 150));
  const y = Math.min(vr.height - 170, Math.max(12, anchorEvent.clientY - vr.top + 6));
  pop.style.left = `${x}px`;
  pop.style.top = `${y}px`;
  pop.classList.add('is-open');
  pop.setAttribute('aria-hidden', 'false');
}

function closeSongMenu() {
  const pop = $('songMenuPopover');
  if (!pop) return;
  pop.classList.remove('is-open');
  pop.setAttribute('aria-hidden', 'true');
}

function fmtTime(sec) {
  if (!Number.isFinite(sec) || sec < 0) return '00:00';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

function pulseBtn(el) {
  if (!el) return;
  el.classList.remove('pop-anim');
  void el.offsetWidth;
  el.classList.add('pop-anim');
}

function openModal(id) {
  const el = $(id);
  if (!el) return;
  el.classList.add('is-open');
  el.setAttribute('aria-hidden', 'false');
}

function closeModal(id) {
  const el = $(id);
  if (!el) return;
  el.classList.remove('is-open');
  el.setAttribute('aria-hidden', 'true');
  if (id === 'loginModal') {
    state.qrRunId++;
    clearTimeout(state.qrTimer);
    clearInterval(state.qrTimer);
    state.qrTimer = null;
  }
}

function toggleQueue(force) {
  const el = $('queueDrawer');
  const next = typeof force === 'boolean' ? force : !el.classList.contains('is-open');
  el.classList.toggle('is-open', next);
  el.setAttribute('aria-hidden', String(!next));
}

function openRiskVerify(errText, retryFn) {
  state.pendingRetry = retryFn || null;
  $('riskTip').textContent = `当前请求触发了酷狗风控验证（${errText || '20028'}），请在安全验证完成后重试或前往手机概念版 App 操作。`;
  openModal('riskModal');
}

function setTheme(theme, persist = true) {
  state.theme = theme;
  document.documentElement.dataset.theme = theme;
  $('themeToggleBtn').innerHTML = svgIcon(theme === 'dark' ? 'sun' : 'moon', 18);
  document.querySelectorAll('#themeSeg .folia-seg-cell').forEach((b) => {
    b.classList.toggle('active', b.dataset.themePick === theme);
  });
  writeCache(CACHE_KEYS.theme, theme);
  if (persist) api.savePreferences({ theme }).catch(() => {});
}

function syncAndroidNotification() {
  const bridge = window.AeroAndroid;
  const song = state.currentSong;
  if (!bridge || !song) return;
  try {
    const durSec = Number.isFinite(audio.duration) && audio.duration > 0
      ? audio.duration
      : (song.duration_ms || 0) / 1000;
    const posSec = Number.isFinite(audio.currentTime) ? audio.currentTime : 0;
    bridge.updatePlayback(
      String(song.name || 'AeroMusic'),
      String(song.singer || ''),
      String(normalizeImgUrl(song.cover) || ''),
      Boolean(state.isPlaying),
      Math.max(0, Math.round(durSec * 1000)),
      Math.max(0, Math.round(posSec * 1000))
    );
  } catch {}
}

function syncPlayingState() {
  document.body.classList.toggle('is-playing', state.isPlaying);
  const icon = state.isPlaying ? 'pause' : 'play';
  $('pbPlayBtn').innerHTML = svgIcon(icon, 18);
  $('stPlayBtn').innerHTML = svgIcon(icon, 20);
  if (state.isPlaying) startLyricLoop();
  else stopLyricLoop();
  updateBgLyricTimer();
  pushDesktopLyricNow(true);
  if ('mediaSession' in navigator) {
    navigator.mediaSession.playbackState = state.isPlaying ? 'playing' : 'paused';
  }
  syncAndroidNotification();
}

function syncDesktopLyricUI() {
  const on = Boolean(state.desktopLyricEnabled);
  const locked = on && Boolean(state.desktopLyricLocked);
  const tip = on ? (locked ? '桌面歌词（已锁定穿透）' : '桌面歌词（已开启）') : '桌面歌词';
  [$('pbDesktopLyricBtn'), $('mobileDesktopLyricBtn'), $('stageDesktopLyricBtn')].forEach((b) => {
    if (!b) return;
    b.classList.toggle('is-active', on);
    b.title = tip;
  });
  if ($('settingsDesktopLyricChk')) $('settingsDesktopLyricChk').checked = on;
  if ($('npDesktopLyricChk')) $('npDesktopLyricChk').checked = on;
  if ($('settingsUnlockLyricBtn')) $('settingsUnlockLyricBtn').hidden = !locked;
  if ($('npUnlockLyricBtn')) $('npUnlockLyricBtn').hidden = !locked;
}

function setCloseActionUI(action, persist = true) {
  const valid = ['ask', 'tray', 'exit'].includes(action) ? action : 'ask';
  state.closeAction = valid;
  document.querySelectorAll('#closeActionSeg .folia-seg-cell').forEach((b) => {
    b.classList.toggle('active', b.dataset.closeAct === valid);
  });
  writeCache(CACHE_KEYS.closeAction, valid);
  if (persist) {
    api.savePreferences({ close_action: valid }).catch(() => {});
  }
}

function openCloseConfirmModal() {
  if ($('rememberCloseActionChk')) $('rememberCloseActionChk').checked = false;
  openModal('closeConfirmModal');
}

function handleWindowCloseClick() {
  if (!isWindowsDesktop()) {
    if (isTauri()) window.__TAURI_INTERNALS__.invoke('plugin:window|close').catch(() => {});
    return;
  }
  if (state.closeAction === 'tray') {
    api.hideToTray().catch(() => {});
  } else if (state.closeAction === 'exit') {
    api.exitApp().catch(() => {});
  } else {
    openCloseConfirmModal();
  }
}

function updateBgLyricTimer() {
  if (state.bgLyricTimer) {
    clearInterval(state.bgLyricTimer);
    state.bgLyricTimer = null;
  }
  if (state.isPlaying && state.desktopLyricEnabled) {
    const intervalMs = isAndroidNative() ? 100 : 200;
    state.bgLyricTimer = setInterval(() => {
      if (!state.isPlaying || !state.desktopLyricEnabled) return;
      syncWordLyrics(false);
    }, intervalMs);
  }
}

function pushDesktopLyricNow(force = false) {
  if (!state.desktopLyricEnabled) return;
  const now = performance.now();
  const idx = state.activeLyricIdx;
  const curObj = idx >= 0 && state.lyrics[idx] ? state.lyrics[idx] : null;
  const nextObj = idx >= 0 && state.lyrics[idx + 1] ? state.lyrics[idx + 1] : null;
  const song = state.currentSong;
  const songTitle = song?.name || '';
  const singer = song?.singer || '';
  const fallbackLine = songTitle ? (singer ? `${songTitle} · ${singer}` : songTitle) : 'AeroMusic · 桌面歌词';
  const lineText = curObj?.text ? String(curObj.text).trim() : '';
  const nextText = nextObj?.text ? String(nextObj.text).trim() : '';
  const posMs = Math.max(0, Math.round((audio.currentTime || 0) * 1000));

  if (isAndroidNative() && window.AeroAndroid?.updateDesktopLyric) {
    const displayLine = lineText || fallbackLine;
    let sungChars = 0;
    if (curObj && lineText) {
      const words = Array.isArray(curObj.words) && curObj.words.length
        ? curObj.words
        : [{ start_ms: curObj.time_ms, duration_ms: curObj.duration_ms || 3000, text: lineText }];
      for (const w of words) {
        const s = Number(w.start_ms) || 0;
        const d = Math.max(1, Number(w.duration_ms) || 1);
        const t = String(w.text || '');
        if (posMs >= s + d * 0.75) {
          sungChars += t.length;
        } else if (posMs > s) {
          const frac = Math.max(0, Math.min(1, (posMs - s) / d));
          sungChars += Math.round(t.length * frac);
        }
      }
    }
    const sig = `${displayLine}|${nextText}|${sungChars}|${state.isPlaying ? 1 : 0}`;
    if (!force && sig === state.lastDesktopPushSig) return;
    if (!force && now - state.lastDesktopPushAt < 70) return;
    state.lastDesktopPushAt = now;
    state.lastDesktopPushSig = sig;
    try {
      window.AeroAndroid.updateDesktopLyric(displayLine, nextText, sungChars, Boolean(state.isPlaying));
    } catch {}
    return;
  }

  if (isWindowsDesktop()) {
    const words = curObj
      ? (Array.isArray(curObj.words) && curObj.words.length
          ? curObj.words.map((w) => ({
              s: Number(w.start_ms) || 0,
              d: Math.max(1, Number(w.duration_ms) || 1),
              t: String(w.text || ''),
            }))
          : [{ s: Number(curObj.time_ms) || 0, d: Math.max(1, Number(curObj.duration_ms) || 3000), t: lineText }])
      : [];
    const sig = `${song?.hash || ''}|${idx}|${lineText}|${nextText}|${state.isPlaying ? 1 : 0}|${state.playbackRate}`;
    const lineChanged = sig !== state.lastDesktopPushSig;
    if (!force && !lineChanged && now - state.lastDesktopPushAt < 240) return;
    state.lastDesktopPushAt = now;
    state.lastDesktopPushSig = sig;
    api.pushDesktopLyric({
      song_hash: song?.hash || '',
      song_title: songTitle,
      singer,
      line_idx: idx,
      line: lineText,
      next_line: nextText,
      words,
      pos_ms: posMs,
      playing: Boolean(state.isPlaying),
      rate: Number(state.playbackRate) || 1,
    }).catch(() => {});
  }
}

async function setDesktopLyricEnabled(targetEnabled, { quiet = false } = {}) {
  const next = Boolean(targetEnabled);
  if (isAndroidNative()) {
    try {
      const res = window.AeroAndroid.setDesktopLyricEnabled(next);
      if (res === 'need_permission') {
        state.desktopLyricEnabled = false;
        syncDesktopLyricUI();
        const ok = await glassConfirm({
          title: '开启悬浮窗权限',
          message: '在手机桌面和其他应用上方显示歌词需要授予“显示在其他应用上层”权限，是否前往系统设置开启？',
          okText: '前往开启',
        });
        if (ok) {
          window.AeroAndroid.requestOverlayPermission();
        }
        return;
      }
      state.desktopLyricEnabled = res === 'ok';
      if (!state.desktopLyricEnabled) state.desktopLyricLocked = false;
      syncDesktopLyricUI();
      updateBgLyricTimer();
      if (state.desktopLyricEnabled) {
        pushDesktopLyricNow(true);
        if (!quiet) toast('已开启桌面悬浮歌词（轻触可调字号或锁定穿透）', { tone: 'ok', ms: 2600 });
      } else if (!quiet) {
        toast('已关闭桌面歌词', { tone: 'info', ms: 1600 });
      }
    } catch (e) {
      toast(`桌面歌词切换失败：${e}`, { tone: 'err' });
    }
    return;
  }

  if (isWindowsDesktop()) {
    try {
      const res = await api.toggleDesktopLyric(next);
      state.desktopLyricEnabled = Boolean(res?.enabled);
      state.desktopLyricLocked = Boolean(res?.locked);
      syncDesktopLyricUI();
      updateBgLyricTimer();
      if (state.desktopLyricEnabled) {
        pushDesktopLyricNow(true);
        setTimeout(() => pushDesktopLyricNow(true), 320);
        if (!quiet) toast('已开启桌面歌词（悬停可拖动、调配色或锁定穿透）', { tone: 'ok', ms: 2600 });
      } else if (!quiet) {
        toast('已关闭桌面歌词', { tone: 'info', ms: 1600 });
      }
    } catch (e) {
      toast(`桌面歌词切换失败：${e}`, { tone: 'err' });
    }
    return;
  }

  state.desktopLyricEnabled = next;
  syncDesktopLyricUI();
  if (!quiet) toast(next ? '桌面歌词悬浮窗将在 Windows / Android 客户端中启用' : '已关闭桌面歌词', { tone: 'info', ms: 2200 });
}

async function unlockDesktopLyric() {
  if (isAndroidNative()) {
    try { window.AeroAndroid.setDesktopLyricLocked(false); } catch {}
    state.desktopLyricLocked = false;
    syncDesktopLyricUI();
    toast('已解锁桌面歌词，现在可拖动或调节样式', { tone: 'ok', ms: 2200 });
    return;
  }
  if (isWindowsDesktop()) {
    try {
      await api.setDesktopLyricLocked(false);
      state.desktopLyricLocked = false;
      syncDesktopLyricUI();
      toast('已解锁桌面歌词穿透', { tone: 'ok', ms: 2000 });
    } catch (e) {
      toast(`解锁失败：${e}`, { tone: 'err' });
    }
  }
}

function updateMediaSession(song) {
  if (!('mediaSession' in navigator) || !song) return;
  try {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: song.name,
      artist: song.singer,
      album: song.album_name || 'AeroMusic',
      artwork: song.cover ? [{ src: song.cover, sizes: '400x400', type: 'image/jpeg' }] : [],
    });
    navigator.mediaSession.setActionHandler('play', () => {
      audio.play().catch(() => {});
      state.isPlaying = true;
      syncPlayingState();
    });
    navigator.mediaSession.setActionHandler('pause', () => {
      audio.pause();
      state.isPlaying = false;
      syncPlayingState();
    });
    navigator.mediaSession.setActionHandler('previoustrack', () => stepSong(-1));
    navigator.mediaSession.setActionHandler('nexttrack', () => stepSong(1));
    navigator.mediaSession.setActionHandler('seekto', (details) => {
      if (details.seekTime != null && audio.duration) audio.currentTime = details.seekTime;
    });
  } catch {
    // 某些旧 WebView 不支持全部 action
  }
}

function normalizeImgUrl(raw) {
  let s = String(raw || '').trim().replace('{size}', '400');
  if (s.startsWith('http://')) {
    const host = s.slice(7).split('/')[0].toLowerCase();
    if (host.endsWith('.kugou.com') || host.endsWith('.kgimg.com')) {
      s = 'https://' + s.slice(7);
    }
  }
  return s.startsWith('http://') || s.startsWith('https://') ? s : '';
}

function sanitizeAvatar(raw) {
  return normalizeImgUrl(raw);
}

async function copyTextSafe(text) {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {}
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.focus();
    ta.select();
    const ok = document.execCommand('copy');
    ta.remove();
    return Boolean(ok);
  } catch {
    return false;
  }
}

function renderProfile() {
  const auth = state.auth;
  const logged = isAuthed(auth);
  const pic = logged ? sanitizeAvatar(auth.pic) : '';
  $('userName').textContent = logged ? (auth.nickname || `用户 ${auth.userid}`) : (isTauri() ? '点击登录' : '预览模式');
  $('userSub').textContent = logged ? '概念版已连接' : 'AeroMusic';
  const av = $('userAvatar');
  const mAv = $('mobileAvatarImg');
  if (pic) {
    av.innerHTML = safeImgTag(pic);
    if (mAv) {
      mAv.referrerPolicy = 'no-referrer';
      mAv.onerror = () => { mAv.onerror = null; mAv.src = DEFAULT_ICON; };
      mAv.src = pic;
    }
  } else {
    av.innerHTML = `<img src="${DEFAULT_ICON}" alt="AeroMusic" />`;
    if (mAv) mAv.src = DEFAULT_ICON;
  }
  const isVip = Boolean(auth?.vip_type > 0 || state.vipInfo?.is_concept_vip || state.vipInfo?.is_vip);
  $('vipBadge').hidden = !isVip;
  const libLogin = $('libraryLoginCard');
  if (libLogin) libLogin.hidden = logged;

  // 若已登录但头像为空，自动静默拉取一次真实头像
  if (logged && !pic && isTauri() && !state.profileSyncDone) {
    state.profileSyncDone = true;
    api.refreshProfile().then((res) => {
      if (res?.auth && isAuthed(res.auth)) {
        persistAuth(res.auth);
        if (res.vip) state.vipInfo = res.vip;
        renderProfile();
      }
    }).catch(() => {});
  }
}

function updateProfileModalView() {
  const auth = state.auth;
  if (!isAuthed(auth)) return;
  const pic = sanitizeAvatar(auth.pic);
  const img = $('pfAvatarImg');
  if (img) {
    img.referrerPolicy = 'no-referrer';
    img.onerror = () => { img.onerror = null; img.src = DEFAULT_ICON; };
    img.src = pic || DEFAULT_ICON;
  }
  $('pfName').textContent = auth.nickname || `酷狗用户 ${auth.userid}`;
  $('pfUid').textContent = `UID: ${auth.userid}`;

  const vip = state.vipInfo;
  const vipEl = $('pfVipText');
  if (vip?.is_concept_vip || vip?.is_vip || auth.vip_type > 0) {
    const expStr = vip?.expire_time ? ` · 至 ${String(vip.expire_time).slice(0, 10)}` : '';
    vipEl.textContent = `概念版 VIP${expStr}`;
    vipEl.classList.add('vip');
  } else {
    vipEl.textContent = '普通账号（可每日免费领 VIP）';
    vipEl.classList.remove('vip');
  }

  const now = Math.floor(Date.now() / 1000);
  const remDays = auth.expires_at > now ? Math.max(1, Math.ceil((auth.expires_at - now) / 86400)) : 30;
  $('pfRetentionText').textContent = `本地免登剩余 ${remDays} 天`;
}

async function openProfileCenter() {
  if ($('pfSyncCodeBox')) $('pfSyncCodeBox').hidden = true;
  if ($('pfAuthQrBox')) $('pfAuthQrBox').hidden = true;
  updateProfileModalView();
  openModal('profileModal');
  refreshCacheStats();
  if (isTauri()) {
    try {
      const res = await api.refreshProfile();
      if (res?.auth && isAuthed(res.auth)) {
        persistAuth(res.auth);
        if (res.vip) state.vipInfo = res.vip;
        renderProfile();
        updateProfileModalView();
      }
    } catch {}
  }
}

async function refreshCacheStats() {
  let diskBytes = 0;
  try {
    if (window.AeroAndroid?.getCacheSizeBytes) {
      diskBytes = Number(window.AeroAndroid.getCacheSizeBytes()) || 0;
    } else if (isTauri()) {
      const info = await api.getCacheInfo();
      diskBytes = Number(info?.disk_bytes) || 0;
    }
  } catch {}
  const totalText = formatBytes(diskBytes + getLocalStorageCacheBytes());
  if ($('settingsCacheSize')) $('settingsCacheSize').textContent = totalText;
  if ($('pfCacheSize')) $('pfCacheSize').textContent = totalText;
}

function setCacheLimitUI(mb, persist = true) {
  const clamped = [50, 100, 200].includes(Number(mb)) ? Number(mb) : 100;
  state.maxCacheMb = clamped;
  document.querySelectorAll('#cacheLimitSeg .folia-seg-cell').forEach((b) => {
    b.classList.toggle('active', Number(b.dataset.cacheMb) === clamped);
  });
  writeCache(CACHE_KEYS.maxCacheMb, clamped);
  try { window.AeroAndroid?.setCacheLimitMb?.(clamped); } catch {}
  if (persist) {
    api.savePreferences({ max_cache_mb: clamped }).catch(() => {});
  }
}

async function clearAppCaches() {
  let freed = getLocalStorageCacheBytes();
  // 清理非登录态列表缓存与内存缓存，完整保留 30 天登录态与偏好设置
  writeCache(CACHE_KEYS.daily, null);
  writeCache(CACHE_KEYS.fm, null);
  writeCache(CACHE_KEYS.playlists, null);
  state.topPlaylists = [];
  state.rankList = [];
  state.hotSearch = [];
  try {
    if (window.AeroAndroid?.clearAppCache) {
      freed += Number(window.AeroAndroid.clearAppCache()) || 0;
    } else if (isTauri()) {
      const res = await api.clearCache();
      freed += Number(res?.freed_bytes) || 0;
    }
  } catch {}
  await refreshCacheStats();
  toast(`缓存已清理（释放 ${formatBytes(freed)}，已保留登录状态）`, { tone: 'ok' });
}

function switchLoginTab(tab) {
  document.querySelectorAll('[data-ltab]').forEach((x) => x.classList.toggle('active', x.dataset.ltab === tab));
  $('loginTabQr').hidden = tab !== 'qr';
  $('loginTabSms').hidden = tab !== 'sms';
  if ($('loginTabSync')) $('loginTabSync').hidden = tab !== 'sync';
  if (tab === 'qr') {
    startQrLogin();
  } else {
    state.qrRunId++;
    clearTimeout(state.qrTimer);
    state.qrTimer = null;
  }
}

function openLoginModal(preferTab) {
  const tab = preferTab || (window.innerWidth <= 820 ? 'sms' : 'qr');
  if ($('smsAccountPicker')) {
    $('smsAccountPicker').hidden = true;
    $('smsAccountPicker').innerHTML = '';
  }
  openModal('loginModal');
  switchLoginTab(tab);
}

function handleProfileTrigger() {
  if (isAuthed(state.auth)) {
    openProfileCenter();
  } else {
    openLoginModal();
  }
}

async function performLogout() {
  const ok = await glassConfirm({
    title: '退出登录',
    message: '退出后将清除本机保存的酷狗概念版 30 天登录凭证，是否继续？',
    okText: '退出登录',
    danger: true,
  });
  if (!ok) return;
  await api.logout().catch(() => {});
  state.auth = null;
  state.vipInfo = null;
  state.profileSyncDone = false;
  state.playlists = [];
  state.currentPlaylist = null;
  writeCache(CACHE_KEYS.auth, null);
  writeCache(CACHE_KEYS.playlists, null);
  renderProfile();
  renderPlaylists();
  try { window.AeroAndroid?.stopPlayback?.(); } catch {}
  closeModal('settingsModal');
  closeModal('profileModal');
  toast('已退出登录', { tone: 'info' });
}

function escapeHtml(s) {
  return String(s || '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

function safeImgTag(src, extraClass = '', loading = '') {
  const url = normalizeImgUrl(src);
  const cls = url ? extraClass : `${extraClass} is-default`.trim();
  const loadAttr = loading ? ` loading="${loading}"` : '';
  return `<img src="${escapeHtml(url || DEFAULT_ICON)}" class="${cls}" alt="" referrerpolicy="no-referrer"${loadAttr} onerror="this.onerror=null;this.src='${DEFAULT_ICON}';this.classList.add('is-default');" />`;
}

function syncPlayModeUI() {
  const icon = state.playMode === 'one' ? 'repeatOne' : state.playMode === 'shuffle' ? 'shuffle' : 'repeat';
  const title = state.playMode === 'one' ? '单曲循环' : state.playMode === 'shuffle' ? '随机播放' : '列表循环';
  [$('pbModeBtn'), $('stModeBtn')].forEach((b) => {
    if (!b) return;
    b.innerHTML = svgIcon(icon, 18);
    b.title = title;
  });
  if ($('npModeIcon')) $('npModeIcon').innerHTML = svgIcon(icon, 18);
  if ($('npModeLabel')) $('npModeLabel').textContent = title;
}

function cyclePlayMode() {
  const order = ['loop', 'one', 'shuffle'];
  const idx = order.indexOf(state.playMode);
  state.playMode = order[(idx + 1) % order.length];
  writeCache(CACHE_KEYS.playMode, state.playMode);
  syncPlayModeUI();
  const labels = { loop: '列表循环', one: '单曲循环', shuffle: '随机播放' };
  toast(`播放模式：${labels[state.playMode]}`, { tone: 'info', ms: 1600 });
}

// ---------- 交互式音浪波形进度滑块 + 副歌高潮标记 + 液态音浪音量滑块 ----------
function buildWaveHeights(seedStr, count) {
  let seed = 2166136261 >>> 0;
  const s = String(seedStr || 'aeromusic_wave_seed');
  for (let i = 0; i < s.length; i++) {
    seed ^= s.charCodeAt(i);
    seed = Math.imul(seed, 16777619) >>> 0;
  }
  const nextRand = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const out = [];
  for (let i = 0; i < count; i++) {
    const t = count > 1 ? i / (count - 1) : 0.5;
    // 自然音乐动态包络：柔和前奏 -> 丰满主歌/副歌 -> 轻盈尾奏
    const env = 0.32 + 0.56 * Math.sin(Math.PI * Math.pow(t, 0.85)) + 0.14 * Math.sin(t * Math.PI * 5);
    const jitter = 0.58 + nextRand() * 0.62;
    const h = Math.round(Math.max(20, Math.min(96, env * jitter * 86)));
    out.push(h);
  }
  return out;
}

function renderWaveSliderBars(bgEl, fillEl, seedStr, count) {
  if (!bgEl || !fillEl) return;
  const heights = buildWaveHeights(seedStr, count);
  const html = heights
    .map((h, idx) => `<span class="wave-bar" style="--h:${h}%;--idx:${idx}"></span>`)
    .join('');
  bgEl.innerHTML = html;
  fillEl.innerHTML = html;
}

function refreshAllWaveforms(seedStr) {
  renderWaveSliderBars($('pbWaveBg'), $('pbWaveFill'), seedStr, 52);
  renderWaveSliderBars($('stWaveBg'), $('stWaveFill'), seedStr, 44);
}

function updateWaveProgressUI(pct, curSec, durSec) {
  const clamped = Math.max(0, Math.min(100, Number(pct) || 0));
  const clip = `inset(0 ${(100 - clamped).toFixed(2)}% 0 0)`;
  if ($('pbWaveFill')) $('pbWaveFill').style.clipPath = clip;
  if ($('pbSliderThumb')) $('pbSliderThumb').style.left = `${clamped.toFixed(2)}%`;
  if ($('stWaveFill')) $('stWaveFill').style.clipPath = clip;
  if ($('stSliderThumb')) $('stSliderThumb').style.left = `${clamped.toFixed(2)}%`;
  if ($('pbMiniFill')) $('pbMiniFill').style.width = `${clamped.toFixed(2)}%`;
  if (Number.isFinite(curSec)) {
    const c = fmtTime(curSec);
    $('pbCurTime').textContent = c;
    if ($('stCurTime')) $('stCurTime').textContent = c;
  }
  if (Number.isFinite(durSec)) {
    const d = fmtTime(durSec);
    $('pbDurTime').textContent = d;
    if ($('stDurTime')) $('stDurTime').textContent = d;
  }
}

function renderClimaxMarkers() {
  const c = state.climax;
  const dur = (audio.duration && Number.isFinite(audio.duration) && audio.duration > 0)
    ? audio.duration
    : ((state.currentSong?.duration_ms || 0) / 1000);
  const bands = [$('pbClimaxBand'), $('stClimaxBand')];
  if (c && dur > 0 && c.end_ms > c.start_ms) {
    const startPct = Math.max(1, Math.min(95, ((c.start_ms / 1000) / dur) * 100));
    const widthPct = Math.max(2.5, Math.min(100 - startPct, (((c.end_ms - c.start_ms) / 1000) / dur) * 100));
    bands.forEach((b) => {
      if (!b) return;
      b.style.left = `${startPct.toFixed(2)}%`;
      b.style.width = `${widthPct.toFixed(2)}%`;
      b.hidden = false;
    });
    if ($('npClimaxBtn')) $('npClimaxBtn').classList.add('is-highlight');
    if ($('npClimaxLabel')) $('npClimaxLabel').textContent = `高潮 ${fmtTime(c.start_ms / 1000)}`;
  } else {
    bands.forEach((b) => { if (b) b.hidden = true; });
    if ($('npClimaxBtn')) $('npClimaxBtn').classList.remove('is-highlight');
    if ($('npClimaxLabel')) $('npClimaxLabel').textContent = '跳到高潮';
  }
}

async function loadSongClimax(song) {
  const reqId = ++state.climaxReqId;
  state.climax = null;
  renderClimaxMarkers();
  if (!song?.hash) return;
  try {
    const c = await api.songClimax(song.hash);
    if (reqId !== state.climaxReqId) return;
    state.climax = c && c.end_ms > c.start_ms ? c : null;
    renderClimaxMarkers();
  } catch {
    if (reqId === state.climaxReqId) {
      state.climax = null;
      renderClimaxMarkers();
    }
  }
}

function initVolumeWaveBars() {
  const bg = $('pbVolBg');
  const fill = $('pbVolFill');
  if (!bg || !fill) return;
  const count = 12;
  const html = Array.from({ length: count }, (_, i) => {
    const h = Math.round(24 + (i / (count - 1)) * 74);
    return `<span class="vol-bar" style="--vh:${h}%"></span>`;
  }).join('');
  bg.innerHTML = html;
  fill.innerHTML = html;
}

function applyVolume(v, persist = true) {
  const clamped = Math.max(0, Math.min(1, Number(v) || 0));
  audio.muted = clamped <= 0.001;
  audio.volume = clamped;
  if (clamped > 0.05) state.lastVolume = clamped;
  if (persist) writeCache(CACHE_KEYS.volume, clamped);
  syncVolumeUI();
}

function syncVolumeUI() {
  const v = Number(audio.volume) || 0;
  const muted = audio.muted || v <= 0.001;
  const eff = muted ? 0 : v;
  const pct = Math.round(eff * 100);
  const btn = $('pbMuteBtn');
  if (btn) {
    btn.innerHTML = svgIcon(muted ? 'volumeMute' : 'volume', 18);
    btn.title = muted ? '取消静音' : '静音';
  }
  if ($('pbVolFill')) $('pbVolFill').style.clipPath = `inset(0 ${(100 - pct).toFixed(1)}% 0 0)`;
  if ($('pbVolThumb')) $('pbVolThumb').style.left = `${pct}%`;
  if ($('pbVolTip')) {
    $('pbVolTip').style.left = `${Math.max(12, Math.min(88, pct))}%`;
    $('pbVolTip').textContent = `${pct}%`;
  }
}

function toggleMute() {
  if (audio.muted || audio.volume <= 0.001) {
    audio.muted = false;
    audio.volume = state.lastVolume > 0.05 ? state.lastVolume : 0.85;
  } else {
    state.lastVolume = audio.volume;
    audio.muted = true;
  }
  writeCache(CACHE_KEYS.volume, audio.muted ? 0 : audio.volume);
  syncVolumeUI();
}

// ---------- 当前歌曲悬浮操作面板（手机端 ... 与歌词页快捷操作） ----------
function setPlaybackRate(rate) {
  const r = Number(rate) || 1;
  state.playbackRate = r;
  audio.playbackRate = r;
  document.querySelectorAll('#speedSeg .folia-seg-cell').forEach((b) => {
    b.classList.toggle('active', Math.abs(Number(b.dataset.rate) - r) < 0.01);
  });
  pushDesktopLyricNow(true);
}

function updateSleepTimerUI() {
  const lbl = $('sleepRemainText');
  if (!lbl) return;
  if (state.sleepEndAt === -1) {
    lbl.textContent = '· 播完本首停止';
  } else if (state.sleepEndAt > Date.now()) {
    const remSec = Math.max(1, Math.ceil((state.sleepEndAt - Date.now()) / 1000));
    const m = Math.floor(remSec / 60);
    const s = remSec % 60;
    lbl.textContent = `· 剩余 ${m}:${String(s).padStart(2, '0')}`;
  } else {
    lbl.textContent = '';
  }
}

function setSleepTimer(minutes) {
  if (state.sleepTimerId) {
    clearInterval(state.sleepTimerId);
    state.sleepTimerId = null;
  }
  const m = Number(minutes) || 0;
  document.querySelectorAll('#sleepSeg .folia-seg-cell').forEach((b) => {
    b.classList.toggle('active', Number(b.dataset.sleep) === m);
  });
  if (m === 0) {
    state.sleepEndAt = 0;
    updateSleepTimerUI();
    toast('已关闭定时停止', { tone: 'info', ms: 1600 });
    return;
  }
  if (m === -1) {
    state.sleepEndAt = -1;
    updateSleepTimerUI();
    toast('将在当前歌曲播完后自动暂停', { tone: 'ok', ms: 2000 });
    return;
  }
  state.sleepEndAt = Date.now() + m * 60 * 1000;
  updateSleepTimerUI();
  state.sleepTimerId = setInterval(() => {
    if (state.sleepEndAt > 0 && Date.now() >= state.sleepEndAt) {
      clearInterval(state.sleepTimerId);
      state.sleepTimerId = null;
      state.sleepEndAt = 0;
      document.querySelectorAll('#sleepSeg .folia-seg-cell').forEach((b) => {
        b.classList.toggle('active', Number(b.dataset.sleep) === 0);
      });
      audio.pause();
      state.isPlaying = false;
      syncPlayingState();
      updateSleepTimerUI();
      toast('定时关闭时间到，已暂停播放', { tone: 'info', ms: 3000 });
    } else {
      updateSleepTimerUI();
    }
  }, 1000);
  toast(`已设定 ${m} 分钟后自动停止播放`, { tone: 'ok', ms: 2000 });
}

function openNowPlayingSheet() {
  const song = state.currentSong;
  const cover = song ? normalizeImgUrl(song.cover) : '';
  const img = $('npCoverImg');
  if (img) {
    img.onerror = () => { img.onerror = null; img.src = DEFAULT_ICON; };
    img.src = cover || DEFAULT_ICON;
  }
  $('npSongTitle').textContent = song?.name || '未在播放';
  const albumPart = song?.album_name ? ` · ${song.album_name}` : '';
  $('npSongSub').textContent = song ? `${song.singer || '未知歌手'}${albumPart}` : '选择一首歌开始聆听';
  syncPlayModeUI();
  syncDesktopLyricUI();
  syncStageBarrageUI();
  renderClimaxMarkers();
  updateSleepTimerUI();
  openModal('nowPlayingModal');
}

async function openSongCollectionView(title, desc, loaderFn) {
  const reqId = ++state.viewReqId;
  state.view = 'collection';
  state.currentPlaylist = null;
  $('heroBanner').hidden = true;
  $('libraryPanel').hidden = true;
  hideExtraPanels();
  $('trackSection').hidden = false;
  $('pageHeader').hidden = false;
  $('pageTitle').textContent = title;
  $('pageDesc').textContent = `${desc} · 正在加载...`;
  $('pageActions').innerHTML = `<button class="secondary-btn" id="playAllColBtn">播放全部</button>`;
  setupPager('', false);
  triggerViewEnter();
  try {
    const list = await loaderFn();
    if (reqId !== state.viewReqId) return;
    $('pageDesc').textContent = `${desc} · 共 ${list?.length || 0} 首`;
    renderSongs(list || []);
    $('playAllColBtn').onclick = () => state.songs.length && playFromList(state.songs, 0);
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    $('pageDesc').textContent = '加载失败';
    toast(`加载失败：${e}`, { tone: 'err' });
  }
}

function renderPlaylists() {
  const mine = state.playlists.filter((p) => p.is_mine);
  const collected = state.playlists.filter((p) => !p.is_mine);
  const mk = (list) => list.map((p) => `
    <button class="playlist-nav-item ${state.currentPlaylist?.listid === p.listid ? 'active' : ''}" data-gid="${escapeHtml(p.global_collection_id)}" data-lid="${p.listid}">
      <span class="pl-thumb">${safeImgTag(p.cover)}</span>
      <span class="pl-name">${escapeHtml(p.name)}</span>
    </button>
  `).join('');
  $('createdPlaylists').innerHTML = mk(mine) || '<div class="muted" style="padding:4px 10px">暂无自建歌单</div>';
  $('collectedPlaylists').innerHTML = mk(collected) || '<div class="muted" style="padding:4px 10px">暂无收藏歌单</div>';

  document.querySelectorAll('.playlist-nav-item').forEach((btn) => {
    btn.onclick = () => {
      const pl = state.playlists.find((p) => String(p.listid) === btn.dataset.lid);
      if (pl) openPlaylist(pl);
    };
  });

  renderLibraryPanel();
  renderShelf();
}

function renderLibraryPanel() {
  const grid = $('libraryGrid');
  if (!grid) return;
  grid.innerHTML = state.playlists.map((p) => `
    <button class="lib-pl-card" data-lid="${p.listid}">
      <div class="lib-pl-cover">${safeImgTag(p.cover)}</div>
      <div class="lib-pl-name">${escapeHtml(p.name)}</div>
      <div class="lib-pl-count">${p.count} 首歌曲</div>
    </button>
  `).join('') || '<div class="muted" style="padding:8px">登录或点击“新建歌单”创建你的歌单</div>';
  grid.querySelectorAll('.lib-pl-card').forEach((b) => {
    attachTilt(b, 6);
    b.onclick = () => {
      const pl = state.playlists.find((p) => String(p.listid) === b.dataset.lid);
      if (pl) openPlaylist(pl);
    };
  });
}

function renderShelf() {
  const track = $('shelfTrack');
  if (!track) return;
  track.innerHTML = state.playlists.map((p) => `
    <div class="shelf-card" data-lid="${p.listid}">
      <div class="shelf-cover">${safeImgTag(p.cover)}</div>
      <div class="shelf-name">${escapeHtml(p.name)}</div>
      <div class="shelf-count">${p.count} 首歌曲</div>
    </div>
  `).join('') || '<div class="muted">登录后展示你的 3D 歌单架</div>';
  track.querySelectorAll('.shelf-card').forEach((el) => {
    el.onclick = () => {
      const pl = state.playlists.find((p) => String(p.listid) === el.dataset.lid);
      if (pl) {
        $('shelfOverlay').hidden = true;
        closeStage();
        openPlaylist(pl);
      }
    };
  });
}

function renderSongs(songs, animate = true) {
  state.songs = songs;
  const list = $('trackList');
  const empty = $('emptyState');
  empty.hidden = songs.length > 0;
  if (!songs.length) {
    if (!isAuthed(state.auth) && state.view === 'daily') {
      empty.innerHTML = '<span>登录酷狗概念版后即可获取个性化每日推荐</span><button class="primary-btn" id="emptyLoginBtn">立即登录</button>';
      const btn = $('emptyLoginBtn');
      if (btn) btn.onclick = () => openLoginModal();
    } else {
      empty.textContent = '暂无歌曲，试试搜索或切换歌单';
    }
  }
  list.innerHTML = songs.map((s, idx) => {
    const playing = state.currentSong?.hash === s.hash;
    const isVip = s.privilege >= 8 || s.pay_type > 0;
    const eq = playing ? '<span class="eq-bars" aria-hidden="true"><i></i><i></i><i></i></span>' : '';
    const styleAttr = animate ? `style="--i:${Math.min(idx, 12)}"` : 'style="animation:none"';
    const opsHtml = state.playlistSortMode
      ? `
          <button class="row-btn sort-btn" data-act="up" data-idx="${idx}" title="上移"${idx === 0 ? ' disabled' : ''}>${svgIcon('arrowUp', 15)}</button>
          <button class="row-btn sort-btn" data-act="down" data-idx="${idx}" title="下移"${idx === songs.length - 1 ? ' disabled' : ''}>${svgIcon('arrowDown', 15)}</button>
        `
      : `
          <button class="row-btn" data-act="play" data-idx="${idx}" title="${playing && state.isPlaying ? '暂停' : '播放'}">${svgIcon(playing && state.isPlaying ? 'pause' : 'play', 16)}</button>
          <button class="row-btn" data-act="more" data-idx="${idx}" title="更多操作">${svgIcon('more', 16)}</button>
        `;
    return `
      <div class="track-row ${playing ? 'playing' : ''}" data-idx="${idx}" ${styleAttr}>
        <div class="track-cover">${safeImgTag(s.cover, '', 'lazy')}</div>
        <div class="track-main">
          <div class="track-name">${eq}${escapeHtml(s.name)}${isVip ? '<span class="vip-dot">VIP</span>' : ''}</div>
          <div class="track-singer is-clickable" data-singer-idx="${idx}" title="查看歌手主页">${escapeHtml(s.singer)}</div>
        </div>
        <div class="col-album">${escapeHtml(s.album_name || '—')}</div>
        <div class="col-dur">${fmtTime((s.duration_ms || 0) / 1000)}</div>
        <div class="col-ops">${opsHtml}</div>
      </div>
    `;
  }).join('');

  const handleRowPlay = (idx) => {
    if (state.playlistSortMode) return;
    const target = songs[idx];
    if (!target) return;
    if (state.currentSong?.hash === target.hash && audio.src) {
      if (audio.paused) { audio.play().catch(() => {}); state.isPlaying = true; }
      else { audio.pause(); state.isPlaying = false; }
      syncPlayingState();
      renderSongs(state.songs, false);
    } else {
      playFromList(songs, idx);
    }
  };

  list.querySelectorAll('.track-row').forEach((row) => {
    const i = Number(row.dataset.idx);
    row.onclick = (e) => {
      if (e.target.closest('.col-ops')) return;
      const singerEl = e.target.closest('.track-singer');
      if (singerEl && !state.playlistSortMode) {
        e.stopPropagation();
        const s = songs[i];
        if (s) openArtistDetail(s.singer_id, s.singer);
        return;
      }
      handleRowPlay(i);
    };
    row.oncontextmenu = (e) => { e.preventDefault(); openSongMenu(songs[i], i, e); };
    row.querySelectorAll('[data-act]').forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        const act = btn.dataset.act;
        if (act === 'play') handleRowPlay(i);
        if (act === 'more') openSongMenu(songs[i], i, e);
        if (act === 'up' || act === 'down') movePlaylistTrackOrder(i, act === 'up' ? -1 : 1);
      };
    });
  });
}

function triggerViewEnter() {
  const scroll = $('contentScroll');
  scroll.classList.remove('view-entering');
  void scroll.offsetWidth;
  scroll.classList.add('view-entering');
  scroll.scrollTop = 0;
}

function updateFmCard() {
  const s = state.fmSongs[state.fmIndex];
  $('fmSongTitle').textContent = s ? `${s.name} · ${s.singer}` : '点击播放私人 FM';
  const img = $('fmCoverImg');
  if (img) {
    img.referrerPolicy = 'no-referrer';
    img.onerror = () => { img.onerror = null; img.src = DEFAULT_ICON; };
    img.src = normalizeImgUrl(s?.cover) || DEFAULT_ICON;
  }
}

async function playFromList(list, idx) {
  state.queue = list;
  state.queueIndex = idx;
  await playSong(list[idx]);
  renderQueue();
}

function stepSong(delta) {
  if (!state.queue.length) return;
  const next = state.playMode === 'shuffle'
    ? Math.floor(Math.random() * state.queue.length)
    : (state.queueIndex + delta + state.queue.length) % state.queue.length;
  playFromList(state.queue, next);
}

function triggerCoverSwap(el) {
  if (!el) return;
  el.classList.remove('cover-swap');
  void el.offsetWidth;
  el.classList.add('cover-swap');
}

function updateNavPill() {
  const pill = $('navPillIndicator');
  const active = document.querySelector('#primaryNav .nav-item.active');
  if (!pill) return;
  if (!active || window.innerWidth <= 820) {
    pill.style.opacity = '0';
    return;
  }
  pill.style.height = `${active.offsetHeight}px`;
  pill.style.transform = `translate3d(0, ${active.offsetTop}px, 0)`;
  pill.style.opacity = '1';
}

async function playSong(song) {
  if (!song) return;
  const reqId = ++state.playReqId;
  state.currentSong = song;
  state.backupUrls = [];
  $('pbTitle').textContent = song.name;
  $('pbArtist').textContent = song.singer;
  $('stageTitle').textContent = song.name;
  $('stageArtist').textContent = song.singer;
  const pbImg = $('pbCoverImg');
  const stImg = $('stageCoverImg');
  pbImg.referrerPolicy = 'no-referrer';
  stImg.referrerPolicy = 'no-referrer';
  const coverUrl = normalizeImgUrl(song.cover);
  if (coverUrl) {
    pbImg.onerror = () => { pbImg.onerror = null; pbImg.src = DEFAULT_ICON; pbImg.classList.add('is-default'); };
    stImg.onerror = () => { stImg.onerror = null; stImg.src = DEFAULT_ICON; stImg.classList.add('is-default'); };
    pbImg.src = coverUrl; pbImg.classList.remove('is-default');
    stImg.src = coverUrl; stImg.classList.remove('is-default');
  } else {
    pbImg.src = DEFAULT_ICON; pbImg.classList.add('is-default');
    stImg.src = DEFAULT_ICON; stImg.classList.add('is-default');
  }
  triggerCoverSwap(pbImg);
  triggerCoverSwap(stImg);
  updateMediaSession(song);
  syncAndroidNotification();
  renderSongs(state.songs, false);
  refreshAllWaveforms(song.hash || song.name);
  updateWaveProgressUI(0, 0, (song.duration_ms || 0) / 1000);
  state.lyrics = [];
  state.activeLyricIdx = -1;
  pushDesktopLyricNow(true);
  loadLyrics(song);
  loadSongClimax(song);
  if (state.barrageEnabled && $('cinemaStage')?.classList.contains('open')) {
    refreshStageBarrageForSong(song);
  }

  try {
    await api.ensureDevice();
    const res = await api.resolvePlayUrl(song, state.quality);
    if (reqId !== state.playReqId) return;
    state.backupUrls = Array.isArray(res.backup_urls) ? [...res.backup_urls] : [];
    $('stageQualityTag').textContent = `${res.quality.toUpperCase()}${res.is_free_part ? ' · 试听' : ''}`;
    audio.src = res.url;
    audio.playbackRate = state.playbackRate || 1;
    await audio.play();
    if (reqId !== state.playReqId) return;
    state.isPlaying = true;
    syncPlayingState();
    renderSongs(state.songs, false);
  } catch (err) {
    if (reqId !== state.playReqId) return;
    const msg = String(err.message || err);
    if (msg.includes('20028') || msg.includes('RiskCaptcha')) {
      openRiskVerify(msg, () => playSong(song));
    } else {
      toast(msg, { tone: 'err' });
    }
  }
}

async function loadLyrics(song) {
  const reqId = ++state.lyricReqId;
  try {
    const lines = await api.fetchLyrics(song);
    if (reqId !== state.lyricReqId) return;
    state.lyrics = lines || [];
    state.activeLyricIdx = -1;
    state.wordNodes = [];
    const host = $('stageLyrics');
    if (!state.lyrics.length) {
      host.innerHTML = '<div class="lyric-line active">纯音乐或暂无歌词</div>';
      pushDesktopLyricNow(true);
      return;
    }
    host.innerHTML = state.lyrics.map((l, i) => {
      const words = Array.isArray(l.words) && l.words.length
        ? l.words
        : [{ start_ms: l.time_ms, duration_ms: l.duration_ms || 3000, text: l.text }];
      const spans = words.map((w) => `<span class="lrc-word" data-s="${w.start_ms}" data-d="${w.duration_ms || 1}">${escapeHtml(w.text)}</span>`).join('');
      return `<div class="lyric-line" data-i="${i}">${spans}</div>`;
    }).join('');
    host.querySelectorAll('.lyric-line').forEach((el) => {
      state.wordNodes.push([...el.querySelectorAll('.lrc-word')]);
      el.onclick = () => {
        const line = state.lyrics[Number(el.dataset.i)];
        if (line && audio.duration) {
          audio.currentTime = line.time_ms / 1000;
          syncWordLyrics(true);
        }
      };
    });
    syncWordLyrics(true);
  } catch {
    $('stageLyrics').innerHTML = '<div class="lyric-line active">歌词加载失败</div>';
  }
}

// 60fps 逐字卡拉OK精准扫光同步
function syncWordLyrics(forceScroll = false) {
  if (!state.lyrics.length) return;
  const ms = (audio.currentTime || 0) * 1000;
  let idx = -1;
  for (let i = 0; i < state.lyrics.length; i++) {
    const cur = state.lyrics[i];
    const nextStart = i + 1 < state.lyrics.length ? state.lyrics[i + 1].time_ms : Infinity;
    if (ms >= cur.time_ms && ms < nextStart) {
      idx = i;
      break;
    }
  }
  if (idx === -1 && ms < state.lyrics[0].time_ms) idx = 0;

  const lineEls = $('stageLyrics').querySelectorAll('.lyric-line');
  if (idx !== -1 && (idx !== state.activeLyricIdx || forceScroll)) {
    state.activeLyricIdx = idx;
    lineEls.forEach((el, i) => el.classList.toggle('active', i === idx));
    // 严格仅滚动 #stageLyricsWrap 自身，绝不使用 scrollIntoView 避免把整页 .cinema-stage 顶上去！
    const wrap = $('stageLyricsWrap');
    const target = lineEls[idx];
    if (wrap && target && $('cinemaStage').classList.contains('open')) {
      const top = target.offsetTop - (wrap.clientHeight / 2) + (target.clientHeight / 2);
      wrap.scrollTo({ top: Math.max(0, top), behavior: forceScroll ? 'auto' : 'smooth' });
    }
  }

  if (idx >= 0 && state.wordNodes[idx]) {
    for (const node of state.wordNodes[idx]) {
      const s = Number(node.dataset.s);
      const d = Math.max(1, Number(node.dataset.d));
      const raw = (ms - s) / d;
      const pct = raw <= 0 ? 0 : raw >= 1 ? 100 : raw * 100;
      node.style.setProperty('--p', `${pct.toFixed(1)}%`);
      const singing = raw > 0 && raw < 1;
      const done = raw >= 1;
      node.classList.toggle('is-singing', singing);
      node.classList.toggle('is-done', done);
    }
  }
  if (state.desktopLyricEnabled) {
    pushDesktopLyricNow(Boolean(forceScroll));
  }
}

function startLyricLoop() {
  stopLyricLoop();
  const step = () => {
    syncWordLyrics(false);
    if (state.isPlaying) {
      state.lyricRaf = requestAnimationFrame(step);
    }
  };
  state.lyricRaf = requestAnimationFrame(step);
}

function stopLyricLoop() {
  if (state.lyricRaf) {
    cancelAnimationFrame(state.lyricRaf);
    state.lyricRaf = 0;
  }
}

function renderQueue() {
  $('queueList').innerHTML = state.queue.map((s, i) => `
    <div class="queue-item ${i === state.queueIndex ? 'playing' : ''}" data-qi="${i}">
      <span>${escapeHtml(s.name)} <small class="muted">${escapeHtml(s.singer)}</small></span>
      <span class="muted">${fmtTime((s.duration_ms || 0) / 1000)}</span>
    </div>
  `).join('') || '<div class="muted" style="padding:12px">队列为空</div>';
  $('queueList').querySelectorAll('.queue-item').forEach((el) => {
    el.onclick = () => playFromList(state.queue, Number(el.dataset.qi));
  });
}

function hideExtraPanels() {
  if ($('discoverPanel')) $('discoverPanel').hidden = true;
  if ($('hotSearchPanel')) $('hotSearchPanel').hidden = true;
  if ($('artistHero')) $('artistHero').hidden = true;
  if ($('searchArtistsPanel')) $('searchArtistsPanel').hidden = true;
  if ($('playlistToolsBar')) $('playlistToolsBar').hidden = true;
  if ($('similarPlPanel')) $('similarPlPanel').hidden = true;
  if ($('playlistTagDrawer')) $('playlistTagDrawer').hidden = true;
  state.playlistSortMode = false;
  state.playlistFilter = '';
  if ($('playlistFilterInput')) $('playlistFilterInput').value = '';
  if ($('plSortBanner')) $('plSortBanner').hidden = true;
}

function updateLoadMoreBar() {
  const bar = $('loadMoreBar');
  if (!bar) return;
  const p = state.pager;
  if (!p.kind) {
    bar.hidden = true;
    return;
  }
  bar.hidden = false;
  if (p.loading) bar.textContent = '正在加载更多...';
  else if (p.hasMore) bar.textContent = '下滑持续加载更多';
  else if (state.songs.length >= MAX_INFINITE_SONGS || (p.kind === 'discover_playlists' && (state.topPlaylists?.length || 0) >= MAX_INFINITE_PLAYLISTS)) {
    bar.textContent = '已达单页内存保护上限（切换页面或刷新可继续探索）';
  } else {
    bar.textContent = '已展示全部内容';
  }
}

function setupPager(kind, hasMore = false) {
  state.pager = { kind, page: 1, loading: false, hasMore, stage: 0, emptyStreak: 0, fallbackPage: 1 };
  updateLoadMoreBar();
}

function renderDiscoverPlaylistCards(list, append = false) {
  const grid = $('discoverGrid');
  if (!grid) return;
  const startIdx = append ? grid.children.length : 0;
  const html = list.map((p, i) => `
    <button class="lib-pl-card" data-tp="${startIdx + i}">
      <div class="lib-pl-cover">${safeImgTag(p.cover, '', 'lazy')}</div>
      <div class="lib-pl-name">${escapeHtml(p.name)}</div>
      <div class="lib-pl-count">${p.count ? `${p.count} 首` : '精选歌单'}</div>
    </button>
  `).join('');
  if (append) {
    grid.insertAdjacentHTML('beforeend', html);
  } else {
    grid.innerHTML = html || '<div class="muted" style="padding:8px">暂无推荐歌单</div>';
  }
  grid.querySelectorAll('.lib-pl-card').forEach((b) => {
    if (b.dataset.bound === '1') return;
    b.dataset.bound = '1';
    attachTilt(b, 6);
    b.onclick = () => openPlaylist(state.topPlaylists[Number(b.dataset.tp)]);
  });
}

function appendSongs(newSongs) {
  if (!Array.isArray(newSongs) || !newSongs.length) return 0;
  const seen = new Set(state.songs.map((s) => s.hash));
  const unique = newSongs.filter((s) => s?.hash && !seen.has(s.hash));
  if (!unique.length) return 0;
  const remain = Math.max(0, MAX_INFINITE_SONGS - state.songs.length);
  const batch = unique.slice(0, remain);
  if (!batch.length) return 0;
  const startIdx = state.songs.length;
  state.songs = [...state.songs, ...batch];

  const list = $('trackList');
  $('emptyState').hidden = state.songs.length > 0;
  const html = batch.map((s, offset) => {
    const idx = startIdx + offset;
    const playing = state.currentSong?.hash === s.hash;
    const isVip = s.privilege >= 8 || s.pay_type > 0;
    const eq = playing ? '<span class="eq-bars" aria-hidden="true"><i></i><i></i><i></i></span>' : '';
    return `
      <div class="track-row ${playing ? 'playing' : ''}" data-idx="${idx}" style="--i:${Math.min(offset, 10)}">
        <div class="track-cover">${safeImgTag(s.cover, '', 'lazy')}</div>
        <div class="track-main">
          <div class="track-name">${eq}${escapeHtml(s.name)}${isVip ? '<span class="vip-dot">VIP</span>' : ''}</div>
          <div class="track-singer is-clickable" data-singer-idx="${idx}" title="查看歌手主页">${escapeHtml(s.singer)}</div>
        </div>
        <div class="col-album">${escapeHtml(s.album_name || '—')}</div>
        <div class="col-dur">${fmtTime((s.duration_ms || 0) / 1000)}</div>
        <div class="col-ops">
          <button class="row-btn" data-act="play" data-idx="${idx}" title="${playing && state.isPlaying ? '暂停' : '播放'}">${svgIcon(playing && state.isPlaying ? 'pause' : 'play', 16)}</button>
          <button class="row-btn" data-act="more" data-idx="${idx}" title="更多操作">${svgIcon('more', 16)}</button>
        </div>
      </div>
    `;
  }).join('');
  list.insertAdjacentHTML('beforeend', html);

  const handleRowPlay = (idx) => {
    const target = state.songs[idx];
    if (!target) return;
    if (state.currentSong?.hash === target.hash && audio.src) {
      if (audio.paused) { audio.play().catch(() => {}); state.isPlaying = true; }
      else { audio.pause(); state.isPlaying = false; }
      syncPlayingState();
      renderSongs(state.songs, false);
    } else {
      playFromList(state.songs, idx);
    }
  };
  list.querySelectorAll('.track-row').forEach((row) => {
    if (row.dataset.bound === '1') return;
    row.dataset.bound = '1';
    const i = Number(row.dataset.idx);
    row.onclick = (e) => {
      if (e.target.closest('.col-ops')) return;
      if (e.target.closest('.track-singer')) {
        e.stopPropagation();
        const s = state.songs[i];
        if (s) openArtistDetail(s.singer_id, s.singer);
        return;
      }
      handleRowPlay(i);
    };
    row.oncontextmenu = (e) => { e.preventDefault(); openSongMenu(state.songs[i], i, e); };
    row.querySelectorAll('[data-act]').forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        if (btn.dataset.act === 'play') handleRowPlay(i);
        if (btn.dataset.act === 'more') openSongMenu(state.songs[i], i, e);
      };
    });
  });
  return batch.length;
}

async function loadMoreCurrentView() {
  const p = state.pager;
  if (!p.kind || p.loading || !p.hasMore) return;
  const reqId = state.viewReqId;
  p.loading = true;
  updateLoadMoreBar();
  const nextPage = p.page + 1;
  let addedCount = 0;
  try {
    if (p.kind === 'daily') {
      // 每日推荐真正无限接力管线：
      // 阶段 0: everydayMore(30首) -> 阶段 1: everydayStyleRecommend(29首) -> 阶段 2+: 双路 personalFm(每屏10首) + 新歌兜底
      let batch = [];
      if (p.stage === 0) {
        p.stage = 1;
        batch = await api.everydayMore().catch(() => []);
      } else if (p.stage === 1) {
        p.stage = 2;
        batch = await api.everydayStyleRecommend().catch(() => []);
      } else {
        p.stage += 1;
        const [fmA, fmB] = await Promise.all([
          api.personalFm().catch(() => []),
          api.personalFm().catch(() => []),
        ]);
        batch = [...(fmA || []), ...(fmB || [])];
      }
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs(batch);
      // 若当轮结果全部命中去重，自动用新歌速递分页无缝接力，保证永不“只多加载一次就卡住”
      if (addedCount === 0) {
        const fb = await api.topSongs('all', p.fallbackPage++, 24).catch(() => []);
        if (reqId !== state.viewReqId) return;
        addedCount = appendSongs(fb);
      }
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 3;
      if (addedCount > 0) {
        state.dailySongs = state.songs.slice(0, 50);
        writeCache(CACHE_KEYS.daily, state.dailySongs);
      }
    } else if (p.kind === 'discover_playlists') {
      // 酷狗 special_recommend 第 2 页起每页约 6~9 条，并发拉 2 页一次补 14~18 个精选歌单
      const catId = state.playlistCategoryId || 0;
      const [pA, pB] = await Promise.all([
        api.topPlaylists(catId, nextPage, 24).catch(() => []),
        api.topPlaylists(catId, nextPage + 1, 24).catch(() => []),
      ]);
      if (reqId !== state.viewReqId) return;
      const merged = [...(pA || []), ...(pB || [])];
      const seen = new Set((state.topPlaylists || []).map((x) => x.global_collection_id));
      const unique = [];
      for (const x of merged) {
        if (x?.global_collection_id && !seen.has(x.global_collection_id)) {
          seen.add(x.global_collection_id);
          unique.push(x);
        }
      }
      if (unique.length) {
        state.topPlaylists = [...(state.topPlaylists || []), ...unique];
        renderDiscoverPlaylistCards(unique, true);
      }
      addedCount = unique.length;
      p.page = nextPage + 1;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (state.topPlaylists?.length || 0) < MAX_INFINITE_PLAYLISTS && p.emptyStreak < 3;
    } else if (p.kind === 'discover_follow') {
      const feed = await api.artistFollowNewsongs(state.followFeedLastAlbumId || 0, 30, 1);
      if (reqId !== state.viewReqId) return;
      if (feed?.last_album_id) state.followFeedLastAlbumId = feed.last_album_id;
      addedCount = appendSongs(feed?.songs || []);
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = Boolean(feed?.has_more) && state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 2;
    } else if (p.kind === 'artist_audios' && state.currentArtist) {
      const more = await api.artistAudios(state.currentArtist.author_id, state.artistTab === 'new' ? 'new' : 'hot', nextPage, 30);
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs(more);
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (more?.length || 0) >= 20 && state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 2;
    } else if (p.kind === 'artist_albums' && state.currentArtist) {
      const more = await api.artistAlbums(state.currentArtist.author_id, 'hot', nextPage, 30);
      if (reqId !== state.viewReqId) return;
      if (Array.isArray(more) && more.length) {
        const seen = new Set(state.artistAlbums.map((a) => a.album_id));
        const uniq = more.filter((a) => a?.album_id && !seen.has(a.album_id));
        state.artistAlbums = [...state.artistAlbums, ...uniq];
        renderArtistAlbumCards(uniq, true);
        addedCount = uniq.length;
      }
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (more?.length || 0) >= 20 && p.emptyStreak < 2;
    } else if (p.kind === 'discover_newsongs') {
      const more = await api.topSongs(state.newsongTab || 'all', nextPage, 30);
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs(more);
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (more?.length || 0) > 0 && state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 2;
    } else if (p.kind === 'discover_fm') {
      const [fmA, fmB] = await Promise.all([
        api.personalFm().catch(() => []),
        api.personalFm().catch(() => []),
      ]);
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs([...(fmA || []), ...(fmB || [])]);
      if (addedCount === 0) {
        const fb = await api.topSongs('all', p.fallbackPage++, 24).catch(() => []);
        if (reqId !== state.viewReqId) return;
        addedCount = appendSongs(fb);
      }
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 3;
    } else if (p.kind === 'rank' && state.currentRank) {
      const more = await api.rankAudio(state.currentRank.rankid, nextPage, 40);
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs(more);
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (more?.length || 0) > 0 && state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 2;
    } else if (p.kind === 'search' && state.searchKeyword) {
      const more = await api.searchSongs(state.searchKeyword, nextPage, 30);
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs(more);
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (more?.length || 0) > 0 && state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 2;
    } else if (p.kind === 'playlist' && state.currentPlaylist) {
      const pl = state.currentPlaylist;
      const more = await api.playlistTracks(pl.global_collection_id || '', {
        listid: pl.listid || null,
        isMine: Boolean(pl.is_mine),
        page: nextPage,
      });
      if (reqId !== state.viewReqId) return;
      addedCount = appendSongs(more);
      p.page = nextPage;
      p.emptyStreak = addedCount > 0 ? 0 : p.emptyStreak + 1;
      p.hasMore = (more?.length || 0) > 0 && state.songs.length < MAX_INFINITE_SONGS && p.emptyStreak < 2;
    }
  } catch {
    p.emptyStreak += 1;
    if (p.emptyStreak >= 3) p.hasMore = false;
  } finally {
    if (reqId === state.viewReqId) {
      p.loading = false;
      updateLoadMoreBar();
      // 若追加后视口依然停留在底部附近，稍微延后自动续载，避免用户反复上拉再下拉
      if (p.hasMore && addedCount > 0) {
        setTimeout(() => {
          if (reqId !== state.viewReqId || state.pager.loading || !state.pager.hasMore) return;
          const sc = $('contentScroll');
          if (sc && sc.scrollTop + sc.clientHeight >= sc.scrollHeight - 280) {
            loadMoreCurrentView();
          }
        }, 260);
      }
    }
  }
}

async function runSearch(kw) {
  const q = String(kw || '').trim();
  if (!q) return;
  const reqId = ++state.viewReqId;
  state.view = 'search';
  state.searchKeyword = q;
  state.currentPlaylist = null;
  $('searchInput').value = q;
  $('searchInput').blur();
  $('heroBanner').hidden = true;
  $('libraryPanel').hidden = true;
  hideExtraPanels();
  $('trackSection').hidden = false;
  $('pageHeader').hidden = false;
  $('pageTitle').textContent = `搜索：${q}`;
  $('pageDesc').textContent = '酷狗概念版实时检索结果';
  $('pageActions').innerHTML = '';
  setupPager('search', false);
  triggerViewEnter();
  try {
    const [songs, artists] = await Promise.all([
      api.searchSongs(q, 1, 30),
      api.searchArtists(q, 1, 8).catch(() => []),
    ]);
    if (reqId !== state.viewReqId) return;
    if (Array.isArray(artists) && artists.length && $('searchArtistsPanel') && $('searchArtistsStrip')) {
      $('searchArtistsPanel').hidden = false;
      renderArtistChipStrip($('searchArtistsStrip'), artists);
    }
    renderSongs(songs);
    setupPager('search', (songs?.length || 0) >= 20);
  } catch (err) {
    if (reqId !== state.viewReqId) return;
    toast(`搜索失败：${err}`, { tone: 'err' });
  }
}

function formatCompactCount(n) {
  const v = Number(n) || 0;
  if (v >= 100000000) return `${(v / 100000000).toFixed(1)}亿`;
  if (v >= 10000) return `${(v / 10000).toFixed(1)}万`;
  return String(v);
}

function renderArtistChipStrip(container, artists) {
  if (!container) return;
  container.innerHTML = (artists || []).map((a, idx) => `
    <button type="button" class="artist-chip-card" data-aidx="${idx}" title="${escapeHtml(a.author_name)}">
      <div class="artist-chip-avatar">${safeImgTag(a.avatar, '', 'lazy')}</div>
      <div class="artist-chip-name">${escapeHtml(a.author_name)}</div>
    </button>
  `).join('') || '<div class="muted" style="padding:6px">暂无相关歌手</div>';
  container.querySelectorAll('.artist-chip-card').forEach((btn) => {
    btn.onclick = () => {
      const a = artists[Number(btn.dataset.aidx)];
      if (a) openArtistDetail(a.author_id, a.author_name);
    };
  });
}

function renderArtistAlbumCards(list, append = false) {
  const grid = $('artistAlbumGrid');
  if (!grid) return;
  const startIdx = append ? grid.children.length : 0;
  const html = (list || []).map((a, i) => `
    <button class="lib-pl-card" data-alb="${startIdx + i}">
      <div class="lib-pl-cover">${safeImgTag(a.cover, '', 'lazy')}</div>
      <div class="lib-pl-name">${escapeHtml(a.album_name)}</div>
      <div class="lib-pl-count">${escapeHtml(a.publish_date || (a.song_count ? `${a.song_count} 首` : '专辑'))}</div>
    </button>
  `).join('');
  if (append) grid.insertAdjacentHTML('beforeend', html);
  else grid.innerHTML = html || '<div class="muted" style="padding:8px">暂无专辑</div>';
  grid.querySelectorAll('.lib-pl-card').forEach((b) => {
    if (b.dataset.bound === '1') return;
    b.dataset.bound = '1';
    attachTilt(b, 6);
    b.onclick = () => {
      const alb = state.artistAlbums[Number(b.dataset.alb)];
      if (!alb) return;
      openSongCollectionView(`专辑 · ${alb.album_name}`, `${alb.singer || state.currentArtist?.author_name || ''}${alb.publish_date ? ` · ${alb.publish_date}` : ''}`, () =>
        api.albumSongs(alb.album_id, 1, 50)
      );
    };
  });
}

function syncArtistFollowBtn() {
  const btn = $('artistFollowBtn');
  const a = state.currentArtist;
  if (!btn || !a) return;
  btn.textContent = a.is_followed ? '✓ 已关注' : '+ 关注';
  btn.classList.toggle('is-followed', Boolean(a.is_followed));
}

async function openArtistDetail(authorId, fallbackName = '') {
  closeStage();
  closeModal('nowPlayingModal');
  let aid = Number(authorId) || 0;
  const primaryName = String(fallbackName || '').split(/[、/&，,]/)[0].trim();
  if (!aid && primaryName) {
    try {
      const found = await api.searchArtists(primaryName, 1, 3);
      if (Array.isArray(found) && found.length) {
        const exact = found.find((a) => a.author_name === primaryName) || found[0];
        aid = Number(exact.author_id) || 0;
      }
    } catch {}
  }
  if (!aid) {
    if (primaryName) {
      toast(`未找到「${primaryName}」的歌手主页，已改为搜索歌曲`, { tone: 'info' });
      runSearch(primaryName);
    }
    return;
  }

  const reqId = ++state.viewReqId;
  state.view = 'artist';
  state.currentPlaylist = null;
  state.artistTab = 'hot';
  state.artistAlbums = [];
  $('heroBanner').hidden = true;
  $('libraryPanel').hidden = true;
  $('pageHeader').hidden = true;
  hideExtraPanels();
  $('artistHero').hidden = false;
  $('trackSection').hidden = false;
  $('artistAlbumGrid').hidden = true;
  $('artistTitle').textContent = primaryName || '加载中...';
  $('artistStats').innerHTML = '';
  $('artistIntro').textContent = '';
  $('artistIntro').classList.remove('is-expanded');
  const avImg = $('artistAvatarImg');
  if (avImg) avImg.src = DEFAULT_ICON;
  document.querySelectorAll('.nav-item').forEach((b) => b.classList.remove('active'));
  updateNavPill();
  triggerViewEnter();

  try {
    const [detail, followed] = await Promise.all([
      api.artistDetail(aid),
      state.followedArtists.length ? Promise.resolve(state.followedArtists) : (isAuthed(state.auth) ? api.userFollowedArtists().catch(() => []) : Promise.resolve([])),
    ]);
    if (reqId !== state.viewReqId) return;
    if (Array.isArray(followed) && followed.length) state.followedArtists = followed;
    const isFollowed = Boolean(detail.is_followed) || state.followedArtists.some((f) => Number(f.author_id) === Number(detail.author_id));
    state.currentArtist = { ...detail, is_followed: isFollowed };

    $('artistTitle').textContent = detail.author_name || primaryName || '歌手';
    if (avImg) {
      const pic = normalizeImgUrl(detail.avatar);
      avImg.onerror = () => { avImg.onerror = null; avImg.src = DEFAULT_ICON; };
      avImg.src = pic || DEFAULT_ICON;
    }
    const statPills = [];
    if (detail.song_count) statPills.push(`<span class="artist-stat-pill">${formatCompactCount(detail.song_count)} 首单曲</span>`);
    if (detail.album_count) statPills.push(`<span class="artist-stat-pill">${formatCompactCount(detail.album_count)} 张专辑</span>`);
    if (detail.fans_count) statPills.push(`<span class="artist-stat-pill">${formatCompactCount(detail.fans_count)} 粉丝</span>`);
    $('artistStats').innerHTML = statPills.join('');
    $('artistIntro').textContent = detail.intro || '点击查看该歌手的热门单曲与发行专辑';
    syncArtistFollowBtn();
    await loadArtistTab('hot');
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    toast(`歌手信息加载失败：${e}`, { tone: 'err' });
  }
}

async function loadArtistTab(tab = 'hot') {
  const a = state.currentArtist;
  if (!a) return;
  const reqId = ++state.viewReqId;
  state.artistTab = tab;
  document.querySelectorAll('#artistSeg .folia-seg-cell').forEach((b) => b.classList.toggle('active', b.dataset.atab === tab));
  const isAlbums = tab === 'albums';
  $('artistAlbumGrid').hidden = !isAlbums;
  $('trackSection').hidden = isAlbums;
  setupPager('', false);

  try {
    if (isAlbums) {
      $('artistAlbumGrid').innerHTML = '<div class="muted" style="padding:8px">正在加载歌手专辑...</div>';
      const albums = await api.artistAlbums(a.author_id, 'hot', 1, 30);
      if (reqId !== state.viewReqId) return;
      state.artistAlbums = albums || [];
      renderArtistAlbumCards(state.artistAlbums, false);
      setupPager('artist_albums', state.artistAlbums.length >= 20);
    } else {
      const songs = await api.artistAudios(a.author_id, tab === 'new' ? 'new' : 'hot', 1, 30);
      if (reqId !== state.viewReqId) return;
      renderSongs(songs || []);
      setupPager('artist_audios', (songs?.length || 0) >= 20);
    }
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    toast(`加载失败：${e}`, { tone: 'err' });
  }
}

async function toggleFollowCurrentArtist() {
  const a = state.currentArtist;
  if (!a) return;
  if (!isAuthed(state.auth)) {
    toast('请先登录酷狗概念版后再关注歌手', { tone: 'info' });
    openLoginModal();
    return;
  }
  const nextFollow = !a.is_followed;
  try {
    await api.artistSetFollow(a.author_id, nextFollow);
    a.is_followed = nextFollow;
    if (nextFollow) {
      if (!state.followedArtists.some((f) => Number(f.author_id) === Number(a.author_id))) {
        state.followedArtists = [a, ...state.followedArtists];
      }
    } else {
      state.followedArtists = state.followedArtists.filter((f) => Number(f.author_id) !== Number(a.author_id));
    }
    syncArtistFollowBtn();
    pulseBtn($('artistFollowBtn'));
    toast(nextFollow ? `已关注 ${a.author_name}` : `已取消关注 ${a.author_name}`, { tone: 'ok', ms: 1800 });
  } catch (e) {
    toast(`操作失败：${e}`, { tone: 'err' });
  }
}

// ---------- 歌单分类标签 / 编辑 / 排序 / 外部导入 / 相似歌单 ----------
async function loadPlaylistTagsIfNeeded() {
  const bar = $('playlistTagBar');
  const drawer = $('playlistTagDrawer');
  if (!bar) return;
  if (!state.playlistTags.length) {
    try {
      const tags = await api.playlistTags();
      state.playlistTags = Array.isArray(tags) ? tags : [];
    } catch {
      state.playlistTags = [];
    }
  }
  const preferredNames = ['华语', '欧美', '流行', '轻音乐', '学习', '工作', '运动', '治愈', '夜晚', '民谣', '古风', '电子'];
  const quick = [];
  for (const name of preferredNames) {
    const found = state.playlistTags.find((t) => t.tag_name === name);
    if (found) quick.push(found);
  }
  for (const t of state.playlistTags) {
    if (quick.length >= 12) break;
    if (!quick.some((q) => q.tag_id === t.tag_id)) quick.push(t);
  }

  bar.innerHTML = [
    `<button type="button" class="chip-btn ${state.playlistCategoryId === 0 ? 'active' : ''}" data-cat="0">全部推荐</button>`,
    ...quick.map((t) => `<button type="button" class="chip-btn ${state.playlistCategoryId === t.tag_id ? 'active' : ''}" data-cat="${t.tag_id}">${escapeHtml(t.tag_name)}</button>`),
  ].join('');
  bar.querySelectorAll('.chip-btn').forEach((b) => {
    b.onclick = () => selectPlaylistCategory(Number(b.dataset.cat) || 0);
  });

  if (drawer && state.playlistTags.length) {
    const groups = new Map();
    for (const t of state.playlistTags) {
      const g = t.parent_name || '精选';
      if (!groups.has(g)) groups.set(g, []);
      groups.get(g).push(t);
    }
    drawer.innerHTML = [...groups.entries()].map(([gName, items]) => `
      <div class="tag-group-row">
        <div class="tag-group-title">${escapeHtml(gName)}</div>
        <div class="tag-group-chips">
          ${items.map((t) => `<button type="button" class="chip-btn ${state.playlistCategoryId === t.tag_id ? 'active' : ''}" data-cat="${t.tag_id}">${escapeHtml(t.tag_name)}</button>`).join('')}
        </div>
      </div>
    `).join('');
    drawer.querySelectorAll('.chip-btn').forEach((b) => {
      b.onclick = () => {
        drawer.hidden = true;
        selectPlaylistCategory(Number(b.dataset.cat) || 0);
      };
    });
  }
}

async function selectPlaylistCategory(catId) {
  const reqId = ++state.viewReqId;
  state.playlistCategoryId = Number(catId) || 0;
  document.querySelectorAll('#playlistTagBar .chip-btn, #playlistTagDrawer .chip-btn').forEach((b) => {
    b.classList.toggle('active', Number(b.dataset.cat) === state.playlistCategoryId);
  });
  const grid = $('discoverGrid');
  if (!grid) return;
  grid.innerHTML = '<div class="muted" style="padding:8px">正在加载分类歌单...</div>';
  setupPager('', false);
  try {
    const pls = await api.topPlaylists(state.playlistCategoryId, 1, 24);
    if (reqId !== state.viewReqId) return;
    state.topPlaylists = pls || [];
    renderDiscoverPlaylistCards(state.topPlaylists, false);
    setupPager('discover_playlists', state.topPlaylists.length > 0);
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    toast(`分类歌单加载失败：${e}`, { tone: 'err' });
  }
}

function openEditPlaylistModal(pl) {
  if (!pl || !pl.is_mine) return;
  $('editPlaylistName').value = pl.name || '';
  $('editPlaylistTags').value = pl.tags || '';
  $('editPlaylistIntro').value = pl.intro || '';
  openModal('editPlaylistModal');
}

function openImportPlaylistModal() {
  if (!isAuthed(state.auth)) {
    toast('请先登录酷狗概念版账号后再导入歌单', { tone: 'info' });
    openLoginModal();
    return;
  }
  $('importPlaylistUrlInput').value = '';
  $('importPlaylistStatusTip').textContent = '提交后由酷狗云端自动匹配歌曲并生成到「创建的歌单」中';
  openModal('importPlaylistModal');
}

function applyPlaylistFilter(kw) {
  if (state.view !== 'playlist') return;
  state.playlistFilter = String(kw || '').trim().toLowerCase();
  if (!state.playlistFilter) {
    renderSongs(state.playlistRawSongs, false);
    return;
  }
  const filtered = state.playlistRawSongs.filter((s) =>
    (s.name || '').toLowerCase().includes(state.playlistFilter) ||
    (s.singer || '').toLowerCase().includes(state.playlistFilter) ||
    (s.album_name || '').toLowerCase().includes(state.playlistFilter)
  );
  renderSongs(filtered, false);
}

function setPlaylistSortMode(on) {
  state.playlistSortMode = Boolean(on);
  if ($('plSortBanner')) $('plSortBanner').hidden = !state.playlistSortMode;
  if ($('playlistFilterInput')) {
    $('playlistFilterInput').value = '';
    $('playlistFilterInput').disabled = state.playlistSortMode;
  }
  state.playlistFilter = '';
  renderSongs(state.playlistRawSongs, false);
}

function movePlaylistTrackOrder(idx, delta) {
  const target = idx + delta;
  if (target < 0 || target >= state.playlistRawSongs.length) return;
  const copy = [...state.playlistRawSongs];
  const [item] = copy.splice(idx, 1);
  copy.splice(target, 0, item);
  state.playlistRawSongs = copy;
  renderSongs(state.playlistRawSongs, false);
}

async function loadSimilarPlaylists(gid, reqId) {
  const panel = $('similarPlPanel');
  const strip = $('similarPlStrip');
  if (!panel || !strip || !gid) return;
  try {
    const list = await api.playlistSimilar(gid);
    if (reqId !== state.viewReqId) return;
    if (!Array.isArray(list) || !list.length) {
      panel.hidden = true;
      return;
    }
    const top = list.slice(0, 12);
    panel.hidden = false;
    strip.innerHTML = top.map((p, idx) => `
      <button class="lib-pl-card" data-sim="${idx}">
        <div class="lib-pl-cover">${safeImgTag(p.cover, '', 'lazy')}</div>
        <div class="lib-pl-name">${escapeHtml(p.name)}</div>
        <div class="lib-pl-count">${p.count ? `${p.count} 首` : '相似歌单'}</div>
      </button>
    `).join('');
    strip.querySelectorAll('.lib-pl-card').forEach((b) => {
      attachTilt(b, 5);
      b.onclick = () => openPlaylist(top[Number(b.dataset.sim)]);
    });
  } catch {
    if (panel) panel.hidden = true;
  }
}

async function loadHotSearch() {
  const host = $('hotSearchChips');
  if (!host) return;
  if (state.hotSearch?.length) {
    host.innerHTML = state.hotSearch.slice(0, 18).map((h) => `<button type="button" class="chip-btn" data-kw="${escapeHtml(h.keyword)}">${escapeHtml(h.keyword)}</button>`).join('');
    host.querySelectorAll('.chip-btn').forEach((b) => (b.onclick = () => runSearch(b.dataset.kw)));
    return;
  }
  host.innerHTML = '<span class="muted">加载热搜中...</span>';
  try {
    const list = await api.searchHot();
    state.hotSearch = Array.isArray(list) ? list : [];
    host.innerHTML = state.hotSearch.slice(0, 18).map((h) => `<button type="button" class="chip-btn" data-kw="${escapeHtml(h.keyword)}">${escapeHtml(h.keyword)}</button>`).join('') || '<span class="muted">暂无热搜</span>';
    host.querySelectorAll('.chip-btn').forEach((b) => (b.onclick = () => runSearch(b.dataset.kw)));
  } catch {
    host.innerHTML = '<span class="muted">热搜加载失败</span>';
  }
}

async function openRank(rank) {
  const reqId = ++state.viewReqId;
  state.view = 'rank';
  state.currentRank = rank;
  state.currentPlaylist = null;
  $('heroBanner').hidden = true;
  $('libraryPanel').hidden = true;
  hideExtraPanels();
  $('trackSection').hidden = false;
  $('pageHeader').hidden = false;
  $('pageTitle').textContent = rank.rankname;
  $('pageDesc').textContent = rank.update_frequency ? `更新频率：${rank.update_frequency}` : '酷狗热榜实时曲目';
  $('pageActions').innerHTML = `
    <button class="secondary-btn" id="backDiscoverBtn">返回发现</button>
    <button class="secondary-btn" id="playAllRankBtn">播放全部</button>
  `;
  $('backDiscoverBtn').onclick = () => switchView('discover');
  setupPager('rank', false);
  triggerViewEnter();
  try {
    const songs = await api.rankAudio(rank.rankid, 1, 40);
    if (reqId !== state.viewReqId) return;
    renderSongs(songs);
    setupPager('rank', (songs?.length || 0) >= 30);
    $('playAllRankBtn').onclick = () => state.songs.length && playFromList(state.songs, 0);
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    toast(`榜单加载失败：${e}`, { tone: 'err' });
  }
}

async function loadDiscoverTab(tab = 'playlists', newsongTab = 'all') {
  const reqId = ++state.viewReqId;
  state.discoverTab = tab;
  state.newsongTab = newsongTab;
  document.querySelectorAll('#discoverSeg .folia-seg-cell').forEach((b) => b.classList.toggle('active', b.dataset.dtab === tab));
  document.querySelectorAll('#newsongSubtabs .chip-btn').forEach((b) => b.classList.toggle('active', b.dataset.nstab === newsongTab));
  $('newsongSubtabs').hidden = tab !== 'newsongs';
  if ($('playlistTagWrap')) $('playlistTagWrap').hidden = tab !== 'playlists';
  if ($('playlistTagDrawer')) $('playlistTagDrawer').hidden = true;
  if ($('followedArtistsStrip')) $('followedArtistsStrip').hidden = tab !== 'follow';

  const grid = $('discoverGrid');
  const showGrid = tab === 'playlists' || tab === 'ranks';
  grid.hidden = !showGrid;
  $('trackSection').hidden = showGrid;
  setupPager('', false);

  try {
    if (tab === 'playlists') {
      loadPlaylistTagsIfNeeded().catch(() => {});
      if (!state.topPlaylists?.length) {
        grid.innerHTML = '<div class="muted" style="padding:8px">正在加载推荐歌单...</div>';
        const pls = await api.topPlaylists(state.playlistCategoryId || 0, 1, 24);
        if (reqId !== state.viewReqId) return;
        state.topPlaylists = pls || [];
      }
      renderDiscoverPlaylistCards(state.topPlaylists, false);
      setupPager('discover_playlists', state.topPlaylists.length > 0);
    } else if (tab === 'ranks') {
      grid.innerHTML = '<div class="muted" style="padding:8px">正在加载排行榜...</div>';
      const ranks = state.rankList?.length ? state.rankList : await api.rankList();
      if (reqId !== state.viewReqId) return;
      state.rankList = ranks || [];
      grid.innerHTML = state.rankList.slice(0, 30).map((r, idx) => `
        <button class="lib-pl-card" data-rk="${idx}">
          <div class="lib-pl-cover">${safeImgTag(r.cover, '', 'lazy')}</div>
          <div class="lib-pl-name">${escapeHtml(r.rankname)}</div>
          <div class="lib-pl-count">${escapeHtml(r.update_frequency || '热榜')}</div>
        </button>
      `).join('') || '<div class="muted" style="padding:8px">暂无排行榜</div>';
      grid.querySelectorAll('.lib-pl-card').forEach((b) => {
        attachTilt(b, 6);
        b.onclick = () => openRank(state.rankList[Number(b.dataset.rk)]);
      });
    } else if (tab === 'newsongs') {
      const songs = await api.topSongs(newsongTab, 1, 30);
      if (reqId !== state.viewReqId) return;
      renderSongs(songs || []);
      setupPager('discover_newsongs', (songs?.length || 0) >= 20);
    } else if (tab === 'follow') {
      const strip = $('followedArtistsStrip');
      if (!isAuthed(state.auth)) {
        if (strip) strip.innerHTML = '<div class="muted" style="padding:6px">登录后可查看已关注歌手与最新发行单曲</div>';
        renderSongs([]);
        return;
      }
      if (strip) strip.innerHTML = '<div class="muted" style="padding:6px">正在加载关注的歌手...</div>';
      const [followed, feed] = await Promise.all([
        api.userFollowedArtists().catch(() => []),
        api.artistFollowNewsongs(0, 30, 1).catch(() => ({ songs: [], last_album_id: 0, has_more: false })),
      ]);
      if (reqId !== state.viewReqId) return;
      state.followedArtists = Array.isArray(followed) ? followed : [];
      if (strip) {
        if (state.followedArtists.length) {
          renderArtistChipStrip(strip, state.followedArtists);
        } else {
          strip.innerHTML = '<div class="muted" style="padding:6px">暂未关注歌手，点击任意歌曲的歌手名即可进入主页并关注</div>';
        }
      }
      state.followFeedLastAlbumId = Number(feed?.last_album_id) || 0;
      renderSongs(feed?.songs || []);
      setupPager('discover_follow', Boolean(feed?.has_more));
    } else if (tab === 'fm') {
      const fm = state.fmSongs.length ? state.fmSongs : await api.personalFm();
      if (reqId !== state.viewReqId) return;
      state.fmSongs = fm || [];
      updateFmCard();
      renderSongs(state.fmSongs);
      setupPager('discover_fm', true);
    }
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    toast(`加载失败：${e}`, { tone: 'err' });
  }
}

// ---------- 评论互动（热门/最新/楼层回复/发评/删评）与 歌曲弹幕 ----------
function setReplyTarget(target = null) {
  state.commentsCtx.replyTarget = target;
  const chip = $('replyTargetChip');
  const textEl = $('replyTargetText');
  const input = $('commentComposerInput');
  if (target && chip && textEl) {
    textEl.textContent = `回复 @${target.userName}`;
    chip.hidden = false;
    if (input) {
      input.placeholder = `回复 @${target.userName}...`;
      input.focus();
    }
  } else {
    if (chip) chip.hidden = true;
    if (input) {
      input.placeholder = state.commentsCtx.tab === 'barrage'
        ? '发一条歌曲弹幕和听友互动...'
        : '写下此刻听歌的心情...';
    }
  }
}

function renderCommentsList() {
  const ctx = state.commentsCtx;
  const host = $('commentsList');
  const myUid = Number(state.auth?.userid) || 0;
  if (!ctx.items.length) {
    host.innerHTML = `<div class="muted" style="padding:20px;text-align:center">${ctx.tab === 'barrage' ? '暂无弹幕，快来发第一条吧' : '暂无评论，快来抢沙发'}</div>`;
    return;
  }
  host.innerHTML = ctx.items.map((c, idx) => {
    const canDel = ctx.tab !== 'barrage' && myUid > 0 && Number(c.user_id) === myUid;
    const replyCount = Number(c.reply_num) || 0;
    const actionsHtml = ctx.tab === 'barrage'
      ? `<div class="cmt-actions-row"><span>${escapeHtml(c.addtime)}</span></div>`
      : `
        <div class="cmt-actions-row">
          <span>${escapeHtml(c.addtime)}</span>
          <button type="button" class="cmt-act-btn" data-cact="reply" data-cidx="${idx}">回复</button>
          ${replyCount > 0 ? `<button type="button" class="cmt-act-btn" data-cact="floor" data-cidx="${idx}">展开 ${replyCount} 条回复</button>` : ''}
          ${canDel ? `<button type="button" class="cmt-act-btn danger" data-cact="del" data-cidx="${idx}">删除</button>` : ''}
        </div>
        <div class="cmt-floor-box" id="cmtFloor_${idx}" hidden></div>
      `;
    return `
      <div class="cmt-item" data-cidx="${idx}">
        <div class="cmt-avatar">${safeImgTag(c.user_pic, '', 'lazy')}</div>
        <div class="cmt-body">
          <div class="cmt-meta">
            <span class="cmt-user">${escapeHtml(c.user_name)}</span>
            <span>♥ ${c.like_count || 0}</span>
          </div>
          <div class="cmt-text">${escapeHtml(c.content)}</div>
          ${actionsHtml}
        </div>
      </div>
    `;
  }).join('');

  host.querySelectorAll('[data-cact]').forEach((btn) => {
    btn.onclick = async () => {
      const idx = Number(btn.dataset.cidx);
      const item = ctx.items[idx];
      if (!item) return;
      const act = btn.dataset.cact;
      if (act === 'reply') {
        setReplyTarget({ tid: item.id, pid: '0', userName: item.user_name, content: '' });
      } else if (act === 'floor') {
        await toggleFloorReplies(idx, item, btn);
      } else if (act === 'del') {
        const ok = await glassConfirm({ title: '删除评论', message: '确定删除这条评论吗？', okText: '删除', danger: true });
        if (!ok) return;
        try {
          await api.deleteSongComment({ specialId: item.special_id || ctx.specialId, cid: item.id });
          ctx.items.splice(idx, 1);
          renderCommentsList();
          toast('评论已删除', { tone: 'ok', ms: 1800 });
        } catch (e) {
          toast(`删除失败：${e}`, { tone: 'err' });
        }
      }
    };
  });
}

async function toggleFloorReplies(idx, parentItem, triggerBtn) {
  const ctx = state.commentsCtx;
  const box = $(`cmtFloor_${idx}`);
  if (!box) return;
  if (!box.hidden) {
    box.hidden = true;
    triggerBtn.textContent = `展开 ${parentItem.reply_num || 0} 条回复`;
    return;
  }
  box.hidden = false;
  box.innerHTML = '<div class="muted" style="font-size:11.5px">加载楼层回复中...</div>';
  triggerBtn.textContent = '收起回复';
  try {
    const sid = parentItem.special_id || ctx.specialId;
    const replies = await api.commentFloor(sid, parentItem.id, ctx.song?.album_audio_id || 0, 1, 20);
    const myUid = Number(state.auth?.userid) || 0;
    if (!Array.isArray(replies) || !replies.length) {
      box.innerHTML = '<div class="muted" style="font-size:11.5px">暂无楼层回复</div>';
      return;
    }
    box.innerHTML = replies.map((r, rIdx) => {
      const canDel = myUid > 0 && Number(r.user_id) === myUid;
      return `
        <div class="cmt-floor-item">
          <div class="cmt-floor-head">
            <span class="cmt-floor-user">${escapeHtml(r.user_name)}</span>
            <span class="muted">${escapeHtml(r.addtime)}</span>
          </div>
          <div class="cmt-floor-text">${escapeHtml(r.content)}</div>
          <div class="cmt-actions-row">
            <button type="button" class="cmt-act-btn" data-fact="reply" data-ridx="${rIdx}">回复</button>
            ${canDel ? `<button type="button" class="cmt-act-btn danger" data-fact="del" data-ridx="${rIdx}">删除</button>` : ''}
          </div>
        </div>
      `;
    }).join('');
    box.querySelectorAll('[data-fact]').forEach((b) => {
      b.onclick = async () => {
        const r = replies[Number(b.dataset.ridx)];
        if (!r) return;
        if (b.dataset.fact === 'reply') {
          setReplyTarget({ tid: parentItem.id, pid: r.id, userName: r.user_name, content: r.content });
        } else if (b.dataset.fact === 'del') {
          const ok = await glassConfirm({ title: '删除回复', message: '确定删除这条回复吗？', okText: '删除', danger: true });
          if (!ok) return;
          try {
            await api.deleteSongComment({ specialId: sid, cid: r.id, tid: parentItem.id });
            b.closest('.cmt-floor-item')?.remove();
            toast('回复已删除', { tone: 'ok', ms: 1600 });
          } catch (e) {
            toast(`删除失败：${e}`, { tone: 'err' });
          }
        }
      };
    });
  } catch (e) {
    box.innerHTML = `<div class="muted" style="font-size:11.5px">回复加载失败：${escapeHtml(e)}</div>`;
  }
}

async function loadCommentsTab(tab = 'hot', append = false) {
  const ctx = state.commentsCtx;
  if (!ctx.song || ctx.loading) return;
  ctx.tab = tab;
  if (!append) {
    ctx.page = 1;
    ctx.items = [];
    setReplyTarget(null);
  }
  document.querySelectorAll('#commentsSeg .folia-seg-cell').forEach((b) => b.classList.toggle('active', b.dataset.ctab === tab));
  const host = $('commentsList');
  if (!append) {
    host.innerHTML = '<div class="muted" style="padding:18px;text-align:center">正在加载...</div>';
  }
  ctx.loading = true;
  if ($('commentsLoadMoreWrap')) $('commentsLoadMoreWrap').hidden = true;
  try {
    if (tab === 'barrage') {
      const bp = await api.songBarrage(ctx.song.hash || '', {
        mixsongid: ctx.song.album_audio_id || 0,
        page: ctx.page,
        pagesize: 35,
      });
      if (bp?.special_id) ctx.specialId = bp.special_id;
      if (bp?.song_name) ctx.songName = bp.song_name;
      const list = bp?.items || [];
      ctx.items = append ? [...ctx.items, ...list] : list;
      ctx.hasMore = list.length >= 25;
      if (!append && ctx.song.hash) {
        state.barrageCache[ctx.song.hash] = { specialId: ctx.specialId, songName: ctx.songName, items: list };
      }
      if ($('commentsTotalBadge')) $('commentsTotalBadge').textContent = list.length ? `${ctx.items.length}+ 条弹幕` : '';
    } else {
      if (!ctx.song.album_audio_id) {
        host.innerHTML = '<div class="muted" style="padding:16px;text-align:center">当前歌曲暂无评论 ID，可切到「歌曲弹幕」查看</div>';
        return;
      }
      const cp = await api.songCommentsPage(ctx.song.album_audio_id, {
        hash: ctx.song.hash || '',
        sort: tab,
        page: ctx.page,
        pagesize: 25,
      });
      if (cp?.special_id) ctx.specialId = cp.special_id;
      if (cp?.song_name) ctx.songName = cp.song_name;
      const list = cp?.items || [];
      ctx.items = append ? [...ctx.items, ...list] : list;
      ctx.hasMore = list.length >= 20;
      if ($('commentsTotalBadge')) {
        $('commentsTotalBadge').textContent = cp?.total ? `${formatCompactCount(cp.total)} 条` : '';
      }
    }
    renderCommentsList();
    if ($('commentsLoadMoreWrap')) $('commentsLoadMoreWrap').hidden = !ctx.hasMore;
  } catch (e) {
    if (!append) host.innerHTML = `<div class="muted" style="padding:16px;text-align:center">加载失败：${escapeHtml(e)}</div>`;
    else toast(`加载更多失败：${e}`, { tone: 'err' });
  } finally {
    ctx.loading = false;
  }
}

async function openComments(song, initialTab = 'hot') {
  if (!song) return;
  state.commentsCtx = {
    song,
    tab: initialTab,
    page: 1,
    specialId: '',
    songName: song.name || '',
    items: [],
    replyTarget: null,
    loading: false,
    hasMore: false,
  };
  $('commentsTitle').textContent = `评论 · ${song.name}`;
  if ($('commentsTotalBadge')) $('commentsTotalBadge').textContent = '';
  if ($('commentComposerInput')) $('commentComposerInput').value = '';
  openModal('commentsModal');
  await loadCommentsTab(initialTab, false);
}

async function submitCommentOrBarrage() {
  const ctx = state.commentsCtx;
  if (!ctx.song) return;
  if (!isAuthed(state.auth)) {
    toast('请先登录酷狗概念版账号后再发表互动', { tone: 'info' });
    openLoginModal();
    return;
  }
  const input = $('commentComposerInput');
  const text = input?.value?.trim() || '';
  if (!text) return toast('请输入内容后再发送', { tone: 'info', ms: 1600 });

  const btn = $('commentSendBtn');
  if (btn) btn.disabled = true;
  try {
    if (ctx.tab === 'barrage') {
      await api.sendSongBarrage({
        hash: ctx.song.hash || '',
        mixsongid: ctx.song.album_audio_id || 0,
        specialId: ctx.specialId || null,
        songName: ctx.songName || ctx.song.name || '',
        content: text,
      });
      input.value = '';
      const mineItem = {
        id: String(Date.now()),
        user_id: state.auth?.userid || 0,
        user_name: state.auth?.nickname || '我',
        user_pic: state.auth?.pic || '',
        content: text,
        addtime: '刚刚',
        like_count: 0,
      };
      ctx.items = [mineItem, ...ctx.items];
      renderCommentsList();
      if (state.currentSong?.hash === ctx.song.hash && state.barrageEnabled) {
        spawnBarragePill(mineItem, true);
      }
      toast('弹幕已发射！', { tone: 'ok', ms: 1800 });
    } else if (ctx.replyTarget) {
      const rt = ctx.replyTarget;
      await api.replySongComment({
        specialId: ctx.specialId,
        songName: ctx.songName || ctx.song.name || '',
        tid: rt.tid,
        pid: rt.pid || '0',
        replyUserName: rt.pid && rt.pid !== '0' ? rt.userName : null,
        replyContent: rt.pid && rt.pid !== '0' ? rt.content : null,
        content: text,
      });
      input.value = '';
      setReplyTarget(null);
      toast('回复已发送', { tone: 'ok', ms: 1800 });
      await loadCommentsTab(ctx.tab, false);
    } else {
      await api.sendSongComment({
        mixsongid: ctx.song.album_audio_id || 0,
        specialId: ctx.specialId || null,
        songName: ctx.songName || ctx.song.name || '',
        content: text,
      });
      input.value = '';
      toast('评论已发布', { tone: 'ok', ms: 1800 });
      await loadCommentsTab('newest', false);
    }
  } catch (e) {
    toast(`发送失败：${e}`, { tone: 'err' });
  } finally {
    if (btn) btn.disabled = false;
  }
}

// ---------- 沉浸歌词舞台实时歌曲弹幕引擎 ----------
function syncStageBarrageUI() {
  const on = Boolean(state.barrageEnabled);
  if ($('stageBarrageBtn')) {
    $('stageBarrageBtn').classList.toggle('is-active', on);
    $('stageBarrageBtn').title = on ? '关闭歌曲弹幕' : '开启歌曲弹幕';
  }
  if ($('npBarrageChk')) $('npBarrageChk').checked = on;
  if ($('stageBarrageComposer')) $('stageBarrageComposer').hidden = !on;
}

function stopStageBarrageLoop() {
  if (state.barrageTimer) {
    clearInterval(state.barrageTimer);
    state.barrageTimer = null;
  }
  const layer = $('stageBarrageLayer');
  if (layer) layer.innerHTML = '';
}

function spawnBarragePill(item, isMine = false) {
  const layer = $('stageBarrageLayer');
  if (!layer || !item?.content) return;
  if (layer.children.length >= 10) layer.firstElementChild?.remove();
  const now = Date.now();
  const lanes = [6, 26, 46, 66];
  let bestLane = 0;
  let oldest = Infinity;
  for (let i = 0; i < lanes.length; i++) {
    if (state.barrageLaneBusy[i] < oldest) {
      oldest = state.barrageLaneBusy[i];
      bestLane = i;
    }
  }
  state.barrageLaneBusy[bestLane] = now;
  const dur = (9.5 + Math.random() * 3.8).toFixed(2);
  const pill = document.createElement('div');
  pill.className = `barrage-pill${isMine ? ' is-mine' : ''}`;
  pill.style.top = `${lanes[bestLane]}%`;
  pill.style.setProperty('--dur', `${dur}s`);
  pill.innerHTML = `
    <span class="barrage-avatar">${safeImgTag(item.user_pic, '', 'lazy')}</span>
    <span class="barrage-text">${escapeHtml(item.content)}</span>
  `;
  pill.addEventListener('animationend', () => pill.remove(), { once: true });
  layer.appendChild(pill);
}

async function refreshStageBarrageForSong(song) {
  stopStageBarrageLoop();
  if (!state.barrageEnabled || !song?.hash) return;
  const reqHash = song.hash;
  let cached = state.barrageCache[reqHash];
  if (!cached) {
    try {
      const bp = await api.songBarrage(song.hash, { mixsongid: song.album_audio_id || 0, page: 1, pagesize: 40 });
      cached = { specialId: bp?.special_id || '', songName: bp?.song_name || song.name || '', items: bp?.items || [] };
      state.barrageCache[reqHash] = cached;
    } catch {
      cached = { specialId: '', songName: song.name || '', items: [] };
    }
  }
  if (!state.barrageEnabled || state.currentSong?.hash !== reqHash || !$('cinemaStage')?.classList.contains('open')) return;
  state.barrageCursor = 0;
  if (cached.items.length) {
    spawnBarragePill(cached.items[state.barrageCursor++ % cached.items.length], false);
  }
  state.barrageTimer = setInterval(() => {
    if (!state.barrageEnabled || !$('cinemaStage')?.classList.contains('open')) {
      stopStageBarrageLoop();
      return;
    }
    const list = state.barrageCache[state.currentSong?.hash]?.items || [];
    if (!list.length) return;
    spawnBarragePill(list[state.barrageCursor++ % list.length], false);
  }, 1900);
}

function toggleStageBarrage() {
  state.barrageEnabled = !state.barrageEnabled;
  writeCache(CACHE_KEYS.barrageEnabled, state.barrageEnabled);
  syncStageBarrageUI();
  if (state.barrageEnabled) {
    if (state.currentSong && $('cinemaStage')?.classList.contains('open')) {
      refreshStageBarrageForSong(state.currentSong);
    }
    toast('已开启舞台歌曲弹幕', { tone: 'ok', ms: 1600 });
  } else {
    stopStageBarrageLoop();
    toast('已关闭歌曲弹幕', { tone: 'info', ms: 1400 });
  }
}

async function sendStageBarrageNow() {
  const song = state.currentSong;
  if (!song) return;
  if (!isAuthed(state.auth)) {
    toast('请先登录酷狗概念版账号后再发送弹幕', { tone: 'info' });
    openLoginModal();
    return;
  }
  const input = $('stageBarrageInput');
  const text = input?.value?.trim() || '';
  if (!text) return;
  const cached = state.barrageCache[song.hash] || { specialId: '', songName: song.name || '', items: [] };
  try {
    await api.sendSongBarrage({
      hash: song.hash,
      mixsongid: song.album_audio_id || 0,
      specialId: cached.specialId || null,
      songName: cached.songName || song.name || '',
      content: text,
    });
    input.value = '';
    const mineItem = {
      id: String(Date.now()),
      user_id: state.auth?.userid || 0,
      user_name: state.auth?.nickname || '我',
      user_pic: state.auth?.pic || '',
      content: text,
      addtime: '刚刚',
      like_count: 0,
    };
    cached.items = [mineItem, ...(cached.items || [])];
    state.barrageCache[song.hash] = cached;
    spawnBarragePill(mineItem, true);
    toast('弹幕已发射！', { tone: 'ok', ms: 1600 });
  } catch (e) {
    toast(`弹幕发送失败：${e}`, { tone: 'err' });
  }
}

async function switchView(view) {
  const reqId = ++state.viewReqId;
  state.view = view;
  state.currentPlaylist = null;
  document.querySelectorAll('.nav-item, .mnav-item').forEach((b) => {
    const active = b.dataset.view === view;
    b.classList.toggle('active', active);
    if (b.classList.contains('mnav-item')) b.setAttribute('aria-current', active ? 'page' : 'false');
  });
  const isDaily = view === 'daily';
  const isLib = view === 'library';
  const isDiscover = view === 'discover';
  const isSearch = view === 'search';
  $('heroBanner').hidden = !isDaily;
  $('pageHeader').hidden = isDaily;
  $('libraryPanel').hidden = !isLib;
  hideExtraPanels();
  if ($('discoverPanel')) $('discoverPanel').hidden = !isDiscover;
  if ($('hotSearchPanel')) $('hotSearchPanel').hidden = !isSearch;
  $('trackSection').hidden = isLib;
  $('pageActions').innerHTML = '';
  setupPager('', false);
  // 移动端切换底部 Tab 时主动收起软键盘，避免搜索页自动弹出遮挡热搜
  if (window.innerWidth <= 820 && document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }
  renderPlaylists();
  updateNavPill();
  triggerViewEnter();

  try {
    if (view === 'daily') {
      if (state.dailySongs.length) {
        renderSongs(state.dailySongs, false);
        setupPager('daily', true);
      }
      api.everydayRecommend().then((songs) => {
        if (Array.isArray(songs) && songs.length) {
          state.dailySongs = songs;
          writeCache(CACHE_KEYS.daily, songs);
          if (state.view === 'daily' && reqId === state.viewReqId) {
            renderSongs(songs, !state.songs.length);
            setupPager('daily', true);
          }
        } else if (state.view === 'daily' && reqId === state.viewReqId && !state.dailySongs.length) {
          renderSongs([], false);
        }
      }).catch((e) => {
        if (!state.dailySongs.length && state.view === 'daily') toast(`加载失败：${e}`);
      });
    } else if (view === 'search') {
      $('pageTitle').textContent = '搜索曲库';
      $('pageDesc').textContent = '点击上方搜索框输入关键词，或直接点选热门搜索';
      loadHotSearch();
      if (window.innerWidth > 820) $('searchInput').focus();
    } else if (view === 'discover') {
      $('pageTitle').textContent = '探索发现';
      $('pageDesc').textContent = '分类歌单、排行榜、新歌速递、关注新歌与私人 FM';
      await loadDiscoverTab(state.discoverTab || 'playlists', state.newsongTab || 'all');
    } else if (view === 'history') {
      $('pageTitle').textContent = '播放历史';
      $('pageDesc').textContent = isAuthed(state.auth) ? '酷狗云端听歌历史记录' : '本次会话播放记录';
      if (isAuthed(state.auth)) {
        try {
          const hist = await api.userHistory();
          if (reqId === state.viewReqId) renderSongs(hist?.length ? hist : state.queue);
        } catch {
          if (reqId === state.viewReqId) renderSongs(state.queue);
        }
      } else {
        renderSongs(state.queue);
      }
    } else if (view === 'library') {
      $('pageTitle').textContent = '我的歌单';
      $('pageDesc').textContent = '管理自建歌单与收藏曲目';
      $('pageActions').innerHTML = `
        <button class="secondary-btn" id="mobileRefreshPlBtn">刷新</button>
        <button class="secondary-btn" id="mobileImportPlBtn">导入</button>
        <button class="primary-btn" id="mobileNewPlBtn">新建歌单</button>
      `;
      $('mobileNewPlBtn').onclick = () => openModal('newPlaylistModal');
      $('mobileImportPlBtn').onclick = () => openImportPlaylistModal();
      $('mobileRefreshPlBtn').onclick = () => refreshPlaylistsQuietly(true);
      renderLibraryPanel();
      if (isAuthed(state.auth)) {
        refreshPlaylistsQuietly(false);
      }
    }
  } catch (e) {
    toast(`加载失败：${e}`, { tone: 'err' });
  }
}

async function openPlaylist(pl) {
  if (!pl) return;
  const reqId = ++state.viewReqId;
  state.view = 'playlist';
  state.currentPlaylist = pl;
  $('heroBanner').hidden = true;
  $('libraryPanel').hidden = true;
  hideExtraPanels();
  $('trackSection').hidden = false;
  $('pageHeader').hidden = false;
  $('pageTitle').textContent = pl.name;
  $('pageDesc').textContent = pl.count ? `${pl.count} 首歌曲 · 正在加载...` : '正在加载歌单曲目...';
  $('pageActions').innerHTML = `
    <button class="secondary-btn" id="playAllPlBtn">播放全部</button>
    ${pl.is_mine
      ? `
          <button class="secondary-btn" id="editPlBtn">编辑</button>
          <button class="secondary-btn" id="sortPlBtn">排序</button>
          <button class="secondary-btn danger" id="delPlBtn">删除</button>
        `
      : (isAuthed(state.auth) && pl.global_collection_id ? `<button class="secondary-btn" id="collectPlBtn">收藏歌单</button>` : '')}
  `;
  document.querySelectorAll('.nav-item').forEach((b) => b.classList.remove('active'));
  updateNavPill();
  setupPager('playlist', false);
  renderPlaylists();
  updateNavPill();
  triggerViewEnter();
  try {
    const tracks = await api.playlistTracks(pl.global_collection_id || '', {
      listid: pl.listid || null,
      isMine: Boolean(pl.is_mine),
    });
    if (reqId !== state.viewReqId) return;
    state.playlistRawSongs = [...(tracks || [])];
    const introSuffix = pl.intro ? ` · ${pl.intro}` : '';
    $('pageDesc').textContent = `${tracks.length} 首歌曲${introSuffix}`;
    if ($('playlistToolsBar')) $('playlistToolsBar').hidden = tracks.length === 0;
    renderSongs(tracks);
    setupPager('playlist', tracks.length >= 250);
    $('playAllPlBtn').onclick = () => state.songs.length && playFromList(state.songs, 0);
    if ($('editPlBtn')) {
      $('editPlBtn').onclick = () => openEditPlaylistModal(pl);
    }
    if ($('sortPlBtn')) {
      $('sortPlBtn').onclick = () => {
        if (!state.playlistRawSongs.some((s) => Number(s.fileid) > 0)) {
          toast('当前歌单曲目缺少 fileid，请稍后刷新后再排序', { tone: 'info' });
          return;
        }
        setPlaylistSortMode(!state.playlistSortMode);
      };
    }
    if (pl.global_collection_id) {
      loadSimilarPlaylists(pl.global_collection_id, reqId);
    }
    if ($('collectPlBtn')) {
      $('collectPlBtn').onclick = async () => {
        try {
          await api.collectPlaylist(pl);
          toast('已收藏歌单到我的音乐', { tone: 'ok' });
          setTimeout(() => refreshPlaylistsQuietly(false), 1200);
        } catch (err) {
          toast(`收藏失败：${err}`, { tone: 'err' });
        }
      };
    }
    if ($('delPlBtn')) {
      $('delPlBtn').onclick = async () => {
        const ok = await glassConfirm({
          title: '删除歌单',
          message: `确定删除歌单「${pl.name}」吗？此操作无法撤销。`,
          okText: '确认删除',
          danger: true,
        });
        if (!ok) return;
        try {
          await api.deletePlaylist(pl.listid);
          toast('歌单已删除', { tone: 'ok' });
          state.playlists = state.playlists.filter((p) => p.listid !== pl.listid);
          writeCache(CACHE_KEYS.playlists, state.playlists);
          renderPlaylists();
          await switchView('daily');
          refreshPlaylistsQuietly(false);
        } catch (err) {
          toast(`删除失败：${err}`, { tone: 'err' });
        }
      };
    }
  } catch (e) {
    if (reqId !== state.viewReqId) return;
    $('pageDesc').textContent = '歌单曲目加载失败';
    toast(`歌单加载失败：${e}`, { tone: 'err' });
  }
}

function openAddToPlaylist(song) {
  state.pickSong = song;
  $('pickSongName').textContent = `${song.name} · ${song.singer}`;
  const mine = state.playlists.filter((p) => p.is_mine);
  $('pickPlaylistList').innerHTML = mine.map((p) => `
    <button class="pick-pl-item" data-lid="${p.listid}">♪ ${escapeHtml(p.name)} <span class="muted">(${p.count})</span></button>
  `).join('') || '<div class="muted">请先新建一个歌单</div>';
  $('pickPlaylistList').querySelectorAll('.pick-pl-item').forEach((b) => {
    b.onclick = async () => {
      try {
        const lid = Number(b.dataset.lid);
        await api.addTracksToPlaylist(lid, [song]);
        const target = state.playlists.find((p) => p.listid === lid);
        if (target) {
          target.count = (target.count || 0) + 1;
          writeCache(CACHE_KEYS.playlists, state.playlists);
          renderPlaylists();
        }
        toast('已添加到歌单（云端同步可能有短暂延迟）', { tone: 'ok' });
        closeModal('addToPlaylistModal');
        setTimeout(refreshPlaylistsQuietly, 1500);
      } catch (e) {
        toast(`添加失败：${e}`, { tone: 'err' });
      }
    };
  });
  openModal('addToPlaylistModal');
}

function openStage() {
  const st = $('cinemaStage');
  st.style.transform = '';
  st.style.opacity = '';
  st.scrollTop = 0;
  window.scrollTo(0, 0);
  st.classList.add('open');
  st.setAttribute('aria-hidden', 'false');
  particles.start();
  syncWordLyrics(true);
  if (state.barrageEnabled && state.currentSong) {
    refreshStageBarrageForSong(state.currentSong);
  }
}
function closeStage() {
  const st = $('cinemaStage');
  st.style.transform = '';
  st.style.opacity = '';
  st.classList.remove('open');
  st.setAttribute('aria-hidden', 'true');
  particles.stop();
  stopStageBarrageLoop();
}

function renderLocalQr(url) {
  try {
    $('qrCanvasHost').innerHTML = renderQrSvg(url, { margin: 2, fg: '#0f172a', bg: '#ffffff' });
  } catch {
    $('qrCanvasHost').innerHTML = `<div style="font-size:11px;word-break:break-all">${escapeHtml(url)}</div>`;
  }
}

async function startQrLogin() {
  const runId = ++state.qrRunId;
  clearTimeout(state.qrTimer);
  clearInterval(state.qrTimer);
  state.qrTimer = null;
  if (!isTauri()) {
    const demoUrl = 'https://h5.kugou.com/apps/loginQRCode/html/index.html?qrcode=PREVIEW_MODE_AERO_MUSIC_QR_00001';
    renderLocalQr(demoUrl);
    $('qrStatusText').textContent = '预览模式：已用本地零依赖 SVG 生成器渲染标准二维码（Tauri 中可真扫登录）';
    return;
  }
  try {
    await api.ensureDevice();
    const res = await api.qrCreate();
    if (runId !== state.qrRunId) return;
    state.qrKey = res.key;
    renderLocalQr(res.url);
    if ($('qrKeyBar') && $('qrKeyText')) {
      $('qrKeyText').textContent = `授权码：${res.key}`;
      $('qrKeyBar').hidden = false;
    }
    $('qrStatusText').textContent = '使用手机酷狗 App 扫码，或复制下方授权码在已登录的电脑端个人中心一键授权';

    const poll = async () => {
      if (runId !== state.qrRunId) return;
      try {
        const ck = await api.qrCheck(state.qrKey);
        if (runId !== state.qrRunId) return;
        if (ck.status === 2) {
          $('qrStatusText').textContent = `${ck.nickname || ''} 已扫码，请在手机确认`;
        } else if (ck.status === 4 && ck.auth) {
          state.qrRunId++;
          persistAuth(ck.auth);
          state.profileSyncDone = Boolean(ck.auth.pic);
          renderProfile();
          closeModal('loginModal');
          toast(`欢迎回来，${ck.auth.nickname || '用户'}（已保持 30 天免登）`, { tone: 'ok' });
          refreshAllData({ includeMaint: true });
          return;
        } else if (ck.status === 0) {
          state.qrRunId++;
          $('qrStatusText').textContent = '二维码已过期，请点击刷新';
          return;
        }
      } catch (err) {
        if (runId !== state.qrRunId) return;
        $('qrStatusText').textContent = `状态检查重试中：${String(err).slice(0, 40)}`;
      }
      if (runId === state.qrRunId) {
        state.qrTimer = setTimeout(poll, 1800);
      }
    };
    state.qrTimer = setTimeout(poll, 1500);
  } catch (e) {
    toast(`二维码生成失败：${e}`, { tone: 'err' });
  }
}

function bindTouchGestures() {
  // 1) 沉浸舞台多方向跟手关闭：支持左滑返回、右滑返回、以及下滑返回（歌词区保留纵向滚动，横向左/右滑随时可返回）
  const stage = $('cinemaStage');
  let sx = 0, sy = 0, dx = 0, dy = 0, axis = '', active = false, inLyrics = false;
  stage.addEventListener('touchstart', (e) => {
    if (e.target.closest('.shelf-overlay') || e.target.closest('.stage-footer') || e.target.closest('.stage-progress-row') || e.target.closest('.stage-dock') || e.target.closest('.stage-barrage-composer')) return;
    const t = e.touches[0];
    sx = t.clientX;
    sy = t.clientY;
    dx = 0;
    dy = 0;
    axis = '';
    inLyrics = Boolean(e.target.closest('.stage-lyrics-wrap'));
    active = true;
  }, { passive: true });
  stage.addEventListener('touchmove', (e) => {
    if (!active) return;
    const t = e.touches[0];
    dx = t.clientX - sx;
    dy = t.clientY - sy;
    if (!axis && (Math.abs(dx) > 10 || Math.abs(dy) > 10)) {
      if (Math.abs(dx) > Math.abs(dy) * 1.15) {
        axis = 'x';
        stage.classList.add('dragging');
      } else if (dy > 0) {
        const lrcWrap = $('stageLyricsWrap');
        if (!inLyrics || (lrcWrap && lrcWrap.scrollTop <= 2)) {
          axis = 'y';
          stage.classList.add('dragging');
        } else {
          active = false;
          return;
        }
      } else {
        active = false;
        return;
      }
    }
    if (axis === 'x') {
      const ratio = Math.min(1, Math.abs(dx) / Math.max(240, window.innerWidth));
      stage.style.transform = `translate3d(${dx}px, 0, 0) scale(${(1 - ratio * 0.04).toFixed(3)})`;
      stage.style.opacity = String(Math.max(0.45, 1 - ratio * 0.45));
    } else if (axis === 'y' && dy > 0) {
      const scale = Math.max(0.92, 1 - dy / 2200);
      stage.style.transform = `translate3d(0, ${dy}px, 0) scale(${scale})`;
    }
  }, { passive: true });
  const finishStageDrag = () => {
    if (!active && !axis) return;
    const curAxis = axis;
    active = false;
    axis = '';
    stage.classList.remove('dragging');
    if (curAxis === 'x' && Math.abs(dx) > 68) {
      closeStage();
    } else if (curAxis === 'y' && dy > 96) {
      closeStage();
    } else {
      stage.style.transform = '';
      stage.style.opacity = '';
    }
  };
  stage.addEventListener('touchend', finishStageDrag, { passive: true });
  stage.addEventListener('touchcancel', finishStageDrag, { passive: true });

  // 2) Android 迷你悬浮播放条：左右滑切歌、上滑打开沉浸舞台
  const bar = $('playerBar');
  let bx = 0, by = 0, barTouchValid = false;
  bar.addEventListener('touchstart', (e) => {
    if (e.target.closest('button, .wave-slider, .vol-wave-slider, .quality-popover')) {
      barTouchValid = false;
      return;
    }
    barTouchValid = true;
    bx = e.touches[0].clientX;
    by = e.touches[0].clientY;
  }, { passive: true });
  bar.addEventListener('touchend', (e) => {
    if (!barTouchValid || !e.changedTouches.length) return;
    barTouchValid = false;
    const dx = e.changedTouches[0].clientX - bx;
    const dby = e.changedTouches[0].clientY - by;
    if (Math.abs(dx) > 58 && Math.abs(dx) > Math.abs(dby)) {
      stepSong(dx < 0 ? 1 : -1);
    } else if (dby < -48 && Math.abs(dby) > Math.abs(dx)) {
      openStage();
    }
  }, { passive: true });

  // 3) Android 底部弹出面板 & 队列抽屉：原生跟手下滑关闭
  const bindSheetDismiss = (sheetEl, closeFn) => {
    if (!sheetEl) return;
    let startY = 0, curDy = 0, dragging = false;
    sheetEl.addEventListener('touchstart', (e) => {
      if (window.innerWidth > 820) return;
      if (e.target.closest('input, textarea, select')) return;
      const onHandle = Boolean(e.target.closest('.sheet-handle, .modal-head, .np-song-head'));
      if (!onHandle && sheetEl.scrollTop > 2) return;
      startY = e.touches[0].clientY;
      curDy = 0;
      dragging = true;
    }, { passive: true });
    sheetEl.addEventListener('touchmove', (e) => {
      if (!dragging) return;
      const dy = e.touches[0].clientY - startY;
      if (dy <= 0) {
        if (curDy > 0) {
          curDy = 0;
          sheetEl.style.transform = '';
        }
        return;
      }
      if (curDy === 0 && dy < 8) return;
      curDy = dy;
      sheetEl.classList.add('is-sheet-dragging');
      sheetEl.style.transform = `translate3d(0, ${dy}px, 0)`;
    }, { passive: true });
    const finish = () => {
      if (!dragging) return;
      dragging = false;
      sheetEl.classList.remove('is-sheet-dragging');
      const shouldClose = curDy > 74;
      curDy = 0;
      sheetEl.style.transform = '';
      if (shouldClose) closeFn();
    };
    sheetEl.addEventListener('touchend', finish, { passive: true });
    sheetEl.addEventListener('touchcancel', finish, { passive: true });
  };
  document.querySelectorAll('.modal-backdrop').forEach((bd) => {
    const sheet = bd.querySelector('.modal-glass');
    bindSheetDismiss(sheet, () => closeModal(bd.id));
  });
  bindSheetDismiss($('queueDrawer'), () => toggleQueue(false));
  window.addEventListener('resize', () => updateNavPill(), { passive: true });
}

async function refreshPlaylistsQuietly(showFeedback = false) {
  if (!isAuthed(state.auth)) {
    if (showFeedback) toast('请先登录酷狗概念版账号', { tone: 'info' });
    return;
  }
  try {
    await api.ensureDevice().catch(() => {});
    const pls = await api.userPlaylists();
    if (Array.isArray(pls)) {
      state.playlists = pls;
      writeCache(CACHE_KEYS.playlists, pls);
      renderPlaylists();
      if (showFeedback) toast(`已同步 ${pls.length} 个歌单`, { tone: 'ok', ms: 1600 });
    }
  } catch (e) {
    console.warn('refreshPlaylistsQuietly:', e);
    if (showFeedback) toast(`歌单同步失败：${e}`, { tone: 'err' });
  }
}

async function refreshAllData({ includeMaint = false } = {}) {
  const tasks = [];

  if (isAuthed(state.auth)) {
    tasks.push(
      api.userPlaylists().then((pls) => {
        if (Array.isArray(pls)) {
          state.playlists = pls;
          writeCache(CACHE_KEYS.playlists, pls);
          renderPlaylists();
        }
      }).catch((e) => {
        const msg = String(e || '');
        if (msg.includes('30227') || msg.includes('失效')) {
          toast(msg, { tone: 'err', ms: 4200 });
        }
      })
    );
  }

  tasks.push(
    api.everydayRecommend().then((songs) => {
      if (Array.isArray(songs) && songs.length) {
        state.dailySongs = songs;
        writeCache(CACHE_KEYS.daily, songs);
        if (state.view === 'daily') {
          renderSongs(songs, !state.songs.length);
          setupPager('daily', true);
        }
      }
    })
  );

  tasks.push(
    api.personalFm().then((fm) => {
      if (Array.isArray(fm) && fm.length) {
        state.fmSongs = fm;
        state.fmIndex = 0;
        writeCache(CACHE_KEYS.fm, fm);
        updateFmCard();
      }
    })
  );

  if (includeMaint && isAuthed(state.auth)) {
    api.startupMaintenance()
      .then((maint) => {
        if (maint?.vip_claim?.message) toast(maint.vip_claim.message, { tone: 'info' });
        return api.getSession();
      })
      .then((sess) => {
        if (sess?.auth && isAuthed(sess.auth)) {
          persistAuth(sess.auth);
          renderProfile();
        }
      })
      .catch(() => {});
  }

  await Promise.allSettled(tasks);
}

function bindEvents() {
  $('sidebarToggleBtn').onclick = () => $('sidebar').classList.toggle('collapsed');
  $('createdToggle').onclick = (e) => e.currentTarget.closest('.nav-section').classList.toggle('collapsed');
  $('collectedToggle').onclick = (e) => e.currentTarget.closest('.nav-section').classList.toggle('collapsed');
  $('themeToggleBtn').onclick = () => setTheme(state.theme === 'dark' ? 'light' : 'dark');
  document.querySelectorAll('#themeSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => setTheme(b.dataset.themePick);
  });
  attachTilt($('fmCard'), 5);
  attachTilt($('stageCoverWrap') || document.querySelector('.stage-cover-wrap'), 6);
  $('profileBtn').onclick = handleProfileTrigger;
  if ($('mobileProfileBtn')) $('mobileProfileBtn').onclick = handleProfileTrigger;
  if ($('libraryLoginBtn')) $('libraryLoginBtn').onclick = () => openLoginModal();
  if ($('settingsVipBtn')) $('settingsVipBtn').onclick = () => $('vipClaimBtn').click();
  if ($('pfVipClaimBtn')) $('pfVipClaimBtn').onclick = () => $('vipClaimBtn').click();
  if ($('pfSyncBtn')) {
    $('pfSyncBtn').onclick = async () => {
      await openProfileCenter();
      await refreshPlaylistsQuietly(true);
    };
  }
  if ($('pfExportSyncBtn')) {
    $('pfExportSyncBtn').onclick = async () => {
      try {
        const code = await api.exportSyncCode();
        if ($('pfSyncCodeOut')) $('pfSyncCodeOut').value = code;
        if ($('pfSyncCodeBox')) $('pfSyncCodeBox').hidden = false;
        const copied = await copyTextSafe(code);
        toast(copied ? '跨端同步口令已复制到剪贴板' : '已生成同步口令，请在下方手动全选复制', { tone: 'ok' });
      } catch (e) {
        toast(`导出失败：${e}`, { tone: 'err' });
      }
    };
  }
  if ($('pfAuthQrToggleBtn')) {
    $('pfAuthQrToggleBtn').onclick = () => {
      const box = $('pfAuthQrBox');
      if (box) box.hidden = !box.hidden;
    };
  }
  if ($('pfAuthQrSubmitBtn')) {
    $('pfAuthQrSubmitBtn').onclick = async () => {
      const raw = $('pfAuthQrInput')?.value?.trim() || '';
      if (!raw) return toast('请粘贴目标设备生成的二维码授权码', { tone: 'err' });
      try {
        await api.qrAuthorize(raw);
        if ($('pfAuthQrInput')) $('pfAuthQrInput').value = '';
        if ($('pfAuthQrBox')) $('pfAuthQrBox').hidden = true;
        toast('已授权目标设备登录，请返回另一台设备查看', { tone: 'ok' });
      } catch (e) {
        toast(`授权失败：${e}`, { tone: 'err' });
      }
    };
  }
  if ($('pfDiagBtn')) {
    $('pfDiagBtn').onclick = async () => {
      try {
        const diag = await api.getDiagnostics();
        const text = JSON.stringify(diag);
        const copied = await copyTextSafe(text);
        toast(copied ? '诊断信息已复制（不含密钥）' : `UID:${diag.uid} | ${diag.user_playlists}`, { tone: 'info', ms: 3600 });
      } catch (e) {
        toast(`诊断失败：${e}`, { tone: 'err' });
      }
    };
  }
  if ($('pfClearCacheBtn')) $('pfClearCacheBtn').onclick = clearAppCaches;
  if ($('settingsClearCacheBtn')) $('settingsClearCacheBtn').onclick = clearAppCaches;
  if ($('pfSwitchAccountBtn')) {
    $('pfSwitchAccountBtn').onclick = () => {
      closeModal('profileModal');
      openLoginModal();
    };
  }
  if ($('pfLogoutBtn')) $('pfLogoutBtn').onclick = performLogout;
  document.querySelectorAll('#cacheLimitSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => {
      const mb = Number(b.dataset.cacheMb);
      setCacheLimitUI(mb, true);
      toast(`缓存上限已设为 ${mb} MB（超出将自动清理）`, { tone: 'info', ms: 1800 });
    };
  });
  $('settingsBtn').onclick = () => { openModal('settingsModal'); refreshCacheStats(); };
  if ($('loadMoreBar')) $('loadMoreBar').onclick = () => loadMoreCurrentView();
  const scrollEl = $('contentScroll');
  scrollEl.addEventListener('scroll', () => {
    if (scrollEl.scrollTop + scrollEl.clientHeight >= scrollEl.scrollHeight - 320) {
      loadMoreCurrentView();
    }
  }, { passive: true });
  if ('IntersectionObserver' in window && $('loadMoreBar')) {
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) loadMoreCurrentView();
    }, { root: scrollEl, rootMargin: '320px 0px' });
    io.observe($('loadMoreBar'));
  }
  $('newPlaylistBtn').onclick = () => openModal('newPlaylistModal');
  if ($('importPlaylistBtn')) $('importPlaylistBtn').onclick = () => openImportPlaylistModal();
  if ($('artistFollowBtn')) $('artistFollowBtn').onclick = toggleFollowCurrentArtist;
  if ($('artistIntro')) $('artistIntro').onclick = () => $('artistIntro').classList.toggle('is-expanded');
  document.querySelectorAll('#artistSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => loadArtistTab(b.dataset.atab);
  });
  if ($('artistPlayAllBtn')) {
    $('artistPlayAllBtn').onclick = () => state.songs.length && playFromList(state.songs, 0);
  }
  if ($('pbArtist')) {
    $('pbArtist').classList.add('is-clickable');
    $('pbArtist').title = '查看歌手主页';
    $('pbArtist').onclick = (e) => {
      if (!state.currentSong) return;
      e.stopPropagation();
      openArtistDetail(state.currentSong.singer_id, state.currentSong.singer);
    };
  }
  if ($('stageArtist')) {
    $('stageArtist').classList.add('is-clickable');
    $('stageArtist').title = '查看歌手主页';
    $('stageArtist').onclick = () => {
      if (!state.currentSong) return;
      openArtistDetail(state.currentSong.singer_id, state.currentSong.singer);
    };
  }
  if ($('playlistTagExpandBtn')) {
    $('playlistTagExpandBtn').onclick = () => {
      const d = $('playlistTagDrawer');
      if (d) d.hidden = !d.hidden;
    };
  }
  if ($('playlistFilterInput')) {
    $('playlistFilterInput').addEventListener('input', (e) => applyPlaylistFilter(e.target.value));
  }
  if ($('cancelSortPlBtn')) {
    $('cancelSortPlBtn').onclick = () => {
      setPlaylistSortMode(false);
      if (state.currentPlaylist) openPlaylist(state.currentPlaylist);
    };
  }
  if ($('saveSortPlBtn')) {
    $('saveSortPlBtn').onclick = async () => {
      const pl = state.currentPlaylist;
      if (!pl || !pl.is_mine) return;
      const fids = state.playlistRawSongs.map((s) => Number(s.fileid)).filter((id) => id > 0);
      if (!fids.length) return toast('无可保存的曲目顺序', { tone: 'info' });
      try {
        await api.playlistTracksSort(pl.listid, fids);
        setPlaylistSortMode(false);
        toast('歌单排序已同步到酷狗云端', { tone: 'ok' });
      } catch (err) {
        toast(`保存排序失败：${err}`, { tone: 'err' });
      }
    };
  }
  if ($('confirmEditPlaylist')) {
    $('confirmEditPlaylist').onclick = async () => {
      const pl = state.currentPlaylist;
      if (!pl || !pl.is_mine) return;
      const name = $('editPlaylistName').value.trim();
      const tags = $('editPlaylistTags').value.trim();
      const intro = $('editPlaylistIntro').value.trim();
      if (!name) return toast('歌单名称不能为空', { tone: 'err' });
      try {
        await api.playlistUpdate(pl.listid, { name, intro, tags });
        pl.name = name;
        pl.tags = tags;
        pl.intro = intro;
        const idx = state.playlists.findIndex((p) => p.listid === pl.listid);
        if (idx >= 0) {
          state.playlists[idx] = { ...state.playlists[idx], name, tags, intro };
          writeCache(CACHE_KEYS.playlists, state.playlists);
        }
        $('pageTitle').textContent = name;
        $('pageDesc').textContent = `${state.playlistRawSongs.length} 首歌曲${intro ? ` · ${intro}` : ''}`;
        renderPlaylists();
        closeModal('editPlaylistModal');
        toast('歌单信息已更新', { tone: 'ok' });
      } catch (err) {
        toast(`修改失败：${err}`, { tone: 'err' });
      }
    };
  }
  if ($('confirmImportPlaylist')) {
    $('confirmImportPlaylist').onclick = async () => {
      const raw = $('importPlaylistUrlInput').value.trim();
      const urlMatch = raw.match(/https?:\/\/[^\s"'<>]+/i);
      const url = urlMatch ? urlMatch[0] : raw;
      if (!url || !/^https?:\/\//i.test(url)) {
        return toast('请粘贴包含 https:// 的外部歌单分享链接', { tone: 'err' });
      }
      const btn = $('confirmImportPlaylist');
      const tip = $('importPlaylistStatusTip');
      btn.disabled = true;
      tip.textContent = '正在提交云端导入任务...';
      try {
        const res = await api.importPlaylistUrl(url);
        const taskId = Number(res?.data?.task_id || res?.data?.id || res?.task_id || 0);
        if (!taskId) {
          tip.textContent = '导入任务已提交，稍后在歌单列表中刷新查看';
          toast('已提交歌单导入任务', { tone: 'ok' });
          setTimeout(() => refreshPlaylistsQuietly(true), 3000);
          return;
        }
        tip.textContent = `云端解析中（任务 #${taskId}），请稍候...`;
        for (let attempt = 0; attempt < 15; attempt++) {
          await new Promise((r) => setTimeout(r, 2000));
          const st = await api.importPlaylistStatus([taskId]).catch(() => null);
          const item = (st?.data?.list || st?.data?.tasks || st?.data || [])[0] || st?.data;
          const code = Number(item?.status ?? item?.task_status ?? 0);
          if (code === 3) {
            tip.textContent = '歌单导入成功！正在同步歌单列表...';
            toast('外部歌单导入成功！', { tone: 'ok' });
            closeModal('importPlaylistModal');
            await refreshPlaylistsQuietly(true);
            return;
          }
          if (code >= 10) {
            throw new Error(item?.err_msg || item?.msg || `导入任务失败（状态码 ${code}）`);
          }
        }
        tip.textContent = '云端仍在后台匹配歌曲，可先关闭弹窗稍后刷新歌单';
        toast('歌单正在后台导入中，稍后刷新查看', { tone: 'info' });
        setTimeout(() => refreshPlaylistsQuietly(false), 5000);
      } catch (err) {
        tip.textContent = `导入失败：${err}`;
        toast(`导入失败：${err}`, { tone: 'err' });
      } finally {
        btn.disabled = false;
      }
    };
  }
  if ($('stageBarrageBtn')) $('stageBarrageBtn').onclick = toggleStageBarrage;
  if ($('npBarrageChk')) {
    $('npBarrageChk').onchange = (e) => {
      if (Boolean(e.target.checked) !== Boolean(state.barrageEnabled)) {
        toggleStageBarrage();
      }
    };
  }
  if ($('npShelfBtn')) {
    $('npShelfBtn').onclick = () => {
      closeModal('nowPlayingModal');
      if (!$('cinemaStage')?.classList.contains('open')) openStage();
      if ($('shelfOverlay')) $('shelfOverlay').hidden = false;
    };
  }
  if ($('stageBarrageSendBtn')) $('stageBarrageSendBtn').onclick = sendStageBarrageNow;
  if ($('stageBarrageInput')) {
    $('stageBarrageInput').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); sendStageBarrageNow(); }
    });
  }
  document.querySelectorAll('#commentsSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => loadCommentsTab(b.dataset.ctab, false);
  });
  if ($('commentsLoadMoreBtn')) {
    $('commentsLoadMoreBtn').onclick = () => {
      state.commentsCtx.page += 1;
      loadCommentsTab(state.commentsCtx.tab, true);
    };
  }
  if ($('cancelReplyBtn')) $('cancelReplyBtn').onclick = () => setReplyTarget(null);
  if ($('commentSendBtn')) $('commentSendBtn').onclick = submitCommentOrBarrage;
  if ($('commentComposerInput')) {
    $('commentComposerInput').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); submitCommentOrBarrage(); }
    });
  }
  $('stageOpenBtn').onclick = openStage;
  $('pbLyricBtn').onclick = openStage;
  $('openStageFromBar').onclick = openStage;
  $('stageCloseBtn').onclick = closeStage;
  if ($('stageCommentBtn')) $('stageCommentBtn').onclick = () => state.currentSong && openComments(state.currentSong);
  $('stageShelfToggleBtn').onclick = () => ($('shelfOverlay').hidden = false);
  $('shelfCloseBtn').onclick = () => ($('shelfOverlay').hidden = true);
  document.querySelectorAll('#discoverSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => loadDiscoverTab(b.dataset.dtab, state.newsongTab || 'all');
  });
  document.querySelectorAll('#newsongSubtabs .chip-btn').forEach((b) => {
    b.onclick = () => loadDiscoverTab('newsongs', b.dataset.nstab);
  });
  $('cinemaStage').addEventListener('contextmenu', (e) => {
    e.preventDefault();
    $('shelfOverlay').hidden = !$('shelfOverlay').hidden;
  });

  $('pbQueueBtn').onclick = () => toggleQueue();
  $('queueCloseBtn').onclick = () => toggleQueue(false);

  document.querySelectorAll('[data-close]').forEach((b) => {
    b.onclick = () => closeModal(b.dataset.close);
  });
  document.querySelectorAll('.modal-backdrop').forEach((bd) => {
    bd.addEventListener('click', (e) => {
      if (e.target === bd) closeModal(bd.id);
    });
  });
  document.querySelectorAll('.nav-item, .mnav-item').forEach((b) => {
    b.onclick = () => switchView(b.dataset.view);
  });

  window.addEventListener('keydown', (e) => {
    const typing = e.target instanceof HTMLElement && ['INPUT', 'TEXTAREA'].includes(e.target.tagName);
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      $('searchInput').focus();
    } else if (e.key === 'Escape') {
      ['closeConfirmModal', 'editPlaylistModal', 'importPlaylistModal', 'nowPlayingModal', 'loginModal', 'profileModal', 'newPlaylistModal', 'addToPlaylistModal', 'settingsModal', 'riskModal', 'confirmModal', 'commentsModal'].forEach(closeModal);
      toggleQueue(false);
      toggleQualityPopover(false);
      closeSongMenu();
    } else if (!typing && e.code === 'Space' && state.currentSong) {
      e.preventDefault();
      $('pbPlayBtn').click();
    } else if (!typing && e.key === 'ArrowRight' && audio.duration) {
      audio.currentTime = Math.min(audio.duration, audio.currentTime + 5);
      syncWordLyrics(true);
    } else if (!typing && e.key === 'ArrowLeft' && audio.duration) {
      audio.currentTime = Math.max(0, audio.currentTime - 5);
      syncWordLyrics(true);
    }
  });
  document.addEventListener('click', (e) => {
    if (!e.target.closest('#qualityWrap')) toggleQualityPopover(false);
    if (!e.target.closest('#songMenuPopover')) closeSongMenu();
  });

  // 自定义玻璃音质选择气泡
  $('qualityTrigger').onclick = (e) => { e.stopPropagation(); toggleQualityPopover(); };
  document.querySelectorAll('#qualityPopover .q-opt').forEach((btn) => {
    btn.onclick = (e) => {
      e.stopPropagation();
      const q = btn.dataset.q;
      setQualityUI(q);
      writeCache(CACHE_KEYS.quality, q);
      toggleQualityPopover(false);
      api.savePreferences({ preferred_quality: q }).catch(() => {});
      toast(`已切换音质为 ${QUALITY_LABELS[q] || q}`, { tone: 'info', ms: 1800 });
      if (state.currentSong) playSong(state.currentSong);
    };
  });

  // 歌曲气泡操作菜单
  $('ctxPlayBtn').onclick = () => {
    if (state.menuSong) playFromList(state.songs, state.menuSongIdx >= 0 ? state.menuSongIdx : 0);
    closeSongMenu();
  };
  $('ctxNextBtn').onclick = () => {
    if (state.menuSong) {
      const insertAt = Math.max(0, state.queueIndex + 1);
      state.queue.splice(insertAt, 0, state.menuSong);
      renderQueue();
      toast(`已加入下一首播放`, { subtitle: state.menuSong.name, tone: 'ok', ms: 2000 });
    }
    closeSongMenu();
  };
  if ($('ctxArtistBtn')) {
    $('ctxArtistBtn').onclick = () => {
      const s = state.menuSong;
      closeSongMenu();
      if (s) openArtistDetail(s.singer_id, s.singer);
    };
  }
  $('ctxAddPlBtn').onclick = () => {
    const s = state.menuSong;
    closeSongMenu();
    if (s) openAddToPlaylist(s);
  };
  if ($('ctxCommentBtn')) {
    $('ctxCommentBtn').onclick = () => {
      const s = state.menuSong;
      closeSongMenu();
      if (s) openComments(s);
    };
  }
  $('ctxRemoveBtn').onclick = async () => {
    const s = state.menuSong;
    const pl = state.currentPlaylist;
    closeSongMenu();
    if (!s || !pl || !s.fileid) return;
    const ok = await glassConfirm({
      title: '移出歌单',
      message: `将「${s.name}」从歌单「${pl.name}」中移除？`,
      okText: '移除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.removeTracksFromPlaylist(pl.listid, [s.fileid]);
      if (pl.count > 0) {
        pl.count -= 1;
        writeCache(CACHE_KEYS.playlists, state.playlists);
        renderPlaylists();
      }
      toast('已从歌单移除', { tone: 'ok' });
      openPlaylist(pl);
    } catch (err) {
      toast(`移除失败：${err}`, { tone: 'err' });
    }
  };
  $('searchInput').addEventListener('keydown', async (e) => {
    if (e.key !== 'Enter') return;
    await runSearch($('searchInput').value);
  });

  const togglePlay = () => {
    if (!state.currentSong) return;
    pulseBtn($('pbPlayBtn'));
    pulseBtn($('stPlayBtn'));
    if (audio.paused) { audio.play().catch(() => {}); state.isPlaying = true; }
    else { audio.pause(); state.isPlaying = false; }
    syncPlayingState();
    renderSongs(state.songs, false);
  };
  $('pbPlayBtn').onclick = togglePlay;
  $('stPlayBtn').onclick = togglePlay;
  $('pbNextBtn').onclick = () => stepSong(1);
  $('stNextBtn').onclick = () => stepSong(1);
  $('pbPrevBtn').onclick = () => stepSong(-1);
  $('stPrevBtn').onclick = () => stepSong(-1);
  $('pbModeBtn').onclick = cyclePlayMode;
  $('stModeBtn').onclick = cyclePlayMode;
  $('pbMuteBtn').onclick = toggleMute;
  $('pbLikeBtn').onclick = () => { pulseBtn($('pbLikeBtn')); if (state.currentSong) openAddToPlaylist(state.currentSong); };
  $('stLikeBtn').onclick = () => { pulseBtn($('stLikeBtn')); if (state.currentSong) openAddToPlaylist(state.currentSong); };
  if ($('pbMoreBtn')) $('pbMoreBtn').onclick = (e) => { e.stopPropagation(); openNowPlayingSheet(); };
  if ($('stageMoreBtn')) $('stageMoreBtn').onclick = () => openNowPlayingSheet();

  // 双端桌面歌词按钮与解锁穿透控制
  const toggleDesktopLyricClick = (e) => {
    e?.stopPropagation?.();
    pulseBtn(e?.currentTarget);
    setDesktopLyricEnabled(!state.desktopLyricEnabled);
  };
  if ($('pbDesktopLyricBtn')) $('pbDesktopLyricBtn').onclick = toggleDesktopLyricClick;
  if ($('mobileDesktopLyricBtn')) $('mobileDesktopLyricBtn').onclick = toggleDesktopLyricClick;
  if ($('stageDesktopLyricBtn')) $('stageDesktopLyricBtn').onclick = toggleDesktopLyricClick;
  if ($('settingsDesktopLyricChk')) {
    $('settingsDesktopLyricChk').onchange = (e) => setDesktopLyricEnabled(e.target.checked);
  }
  if ($('npDesktopLyricChk')) {
    $('npDesktopLyricChk').onchange = (e) => setDesktopLyricEnabled(e.target.checked);
  }
  if ($('settingsUnlockLyricBtn')) $('settingsUnlockLyricBtn').onclick = unlockDesktopLyric;
  if ($('npUnlockLyricBtn')) $('npUnlockLyricBtn').onclick = unlockDesktopLyric;

  // Windows 关闭按钮行为偏好 & 关闭确认选择弹窗
  document.querySelectorAll('#closeActionSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => {
      const act = b.dataset.closeAct;
      setCloseActionUI(act, true);
      const tips = { ask: '每次点击关闭时询问', tray: '点击关闭将直接最小化到系统托盘', exit: '点击关闭将直接退出程序' };
      toast(tips[act] || '已保存关闭行为', { tone: 'info', ms: 1800 });
    };
  });
  if ($('closeToTrayBtn')) {
    $('closeToTrayBtn').onclick = async () => {
      if ($('rememberCloseActionChk')?.checked) {
        setCloseActionUI('tray', true);
      }
      closeModal('closeConfirmModal');
      await api.hideToTray().catch(() => {});
    };
  }
  if ($('closeExitBtn')) {
    $('closeExitBtn').onclick = async () => {
      if ($('rememberCloseActionChk')?.checked) {
        await api.savePreferences({ close_action: 'exit' }).catch(() => {});
        setCloseActionUI('exit', false);
      }
      closeModal('closeConfirmModal');
      await api.exitApp().catch(() => {});
    };
  }

  // 当前歌曲悬浮操作面板事件
  if ($('npQuickLikeBtn')) {
    $('npQuickLikeBtn').onclick = async () => {
      const s = state.currentSong;
      if (!s) return;
      pulseBtn($('npQuickLikeBtn'));
      const likePl = state.playlists.find((p) => p.is_mine && p.name === '我喜欢');
      if (isAuthed(state.auth) && likePl) {
        try {
          await api.addTracksToPlaylist(likePl.listid, [s]);
          likePl.count = (likePl.count || 0) + 1;
          writeCache(CACHE_KEYS.playlists, state.playlists);
          renderPlaylists();
          toast(`已加入「我喜欢」`, { subtitle: s.name, tone: 'ok' });
          setTimeout(refreshPlaylistsQuietly, 1500);
          return;
        } catch (err) {
          toast(`加入失败：${err}`, { tone: 'err' });
          return;
        }
      }
      closeModal('nowPlayingModal');
      openAddToPlaylist(s);
    };
  }
  if ($('npAddPlBtn')) {
    $('npAddPlBtn').onclick = () => {
      const s = state.currentSong;
      closeModal('nowPlayingModal');
      if (s) openAddToPlaylist(s);
    };
  }
  if ($('npClimaxBtn')) {
    $('npClimaxBtn').onclick = async () => {
      const s = state.currentSong;
      if (!s) return;
      let c = state.climax;
      if (!c) {
        try { c = await api.songClimax(s.hash); state.climax = c; renderClimaxMarkers(); } catch {}
      }
      if (!c || !(c.end_ms > c.start_ms)) {
        toast('该歌曲暂无酷狗高潮标记', { tone: 'info' });
        return;
      }
      const targetSec = c.start_ms / 1000;
      if (audio.duration && targetSec < audio.duration) {
        audio.currentTime = targetSec;
        if (audio.paused) { audio.play().catch(() => {}); state.isPlaying = true; syncPlayingState(); }
        syncWordLyrics(true);
        syncAndroidNotification();
        closeModal('nowPlayingModal');
        toast(`已跳转至高潮段 ${fmtTime(targetSec)}`, { tone: 'ok', ms: 2000 });
      } else {
        toast('音频尚未加载完成，请稍后重试', { tone: 'info' });
      }
    };
  }
  if ($('npRelatedBtn')) {
    $('npRelatedBtn').onclick = () => {
      const s = state.currentSong;
      if (!s) return;
      closeModal('nowPlayingModal');
      closeStage();
      if (!s.album_audio_id) {
        runSearch(s.name);
        return;
      }
      openSongCollectionView(`相关版本 · ${s.name}`, '现场 / 翻唱 / 环绕 / 伴奏版本', () =>
        api.audioRelated(s.album_audio_id, 1, 30)
      );
    };
  }
  if ($('npAlbumBtn')) {
    $('npAlbumBtn').onclick = () => {
      const s = state.currentSong;
      if (!s) return;
      closeModal('nowPlayingModal');
      closeStage();
      if (!s.album_id) {
        toast('该歌曲暂无专辑信息，已改为搜索同曲', { tone: 'info' });
        runSearch(`${s.singer} ${s.name}`);
        return;
      }
      openSongCollectionView(`专辑 · ${s.album_name || s.name}`, `歌手：${s.singer}`, () =>
        api.albumSongs(s.album_id, 1, 50)
      );
    };
  }
  if ($('npCommentBtn')) {
    $('npCommentBtn').onclick = () => {
      const s = state.currentSong;
      closeModal('nowPlayingModal');
      if (s) openComments(s);
    };
  }
  if ($('npSingerBtn')) {
    $('npSingerBtn').onclick = () => {
      const s = state.currentSong;
      closeModal('nowPlayingModal');
      closeStage();
      if (s) openArtistDetail(s.singer_id, s.singer);
    };
  }
  if ($('npQueueBtn')) {
    $('npQueueBtn').onclick = () => {
      closeModal('nowPlayingModal');
      closeStage();
      toggleQueue(true);
    };
  }
  if ($('npModeBtn')) {
    $('npModeBtn').onclick = () => cyclePlayMode();
  }
  document.querySelectorAll('#speedSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => {
      const r = Number(b.dataset.rate) || 1;
      setPlaybackRate(r);
      toast(`播放倍速：${r}x`, { tone: 'info', ms: 1500 });
    };
  });
  document.querySelectorAll('#sleepSeg .folia-seg-cell').forEach((b) => {
    b.onclick = () => setSleepTimer(Number(b.dataset.sleep));
  });
  if ($('npShareBtn')) {
    $('npShareBtn').onclick = async () => {
      const s = state.currentSong;
      if (!s) return;
      const text = `正在用 AeroMusic 听《${s.name}》 - ${s.singer}`;
      const ok = await copyTextSafe(text);
      toast(ok ? '已复制歌曲分享文案' : text, { tone: 'ok', ms: 2200 });
    };
  }

  // 液态音浪音量滑块（点击 / 拖拽 / 滚轮）
  const volSlider = $('pbVolSlider');
  const volCtrl = $('volControl');
  if (volSlider && volCtrl) {
    const pickVolFromEvent = (e) => {
      const rect = volSlider.getBoundingClientRect();
      if (!rect.width) return 0.85;
      return Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    };
    let volDragging = false;
    volSlider.addEventListener('pointerdown', (e) => {
      volDragging = true;
      volCtrl.classList.add('is-dragging');
      volSlider.setPointerCapture?.(e.pointerId);
      applyVolume(pickVolFromEvent(e), false);
    });
    volSlider.addEventListener('pointermove', (e) => {
      if (!volDragging) return;
      applyVolume(pickVolFromEvent(e), false);
    });
    const endVolDrag = (e) => {
      if (!volDragging) return;
      volDragging = false;
      volCtrl.classList.remove('is-dragging');
      applyVolume(pickVolFromEvent(e), true);
    };
    volSlider.addEventListener('pointerup', endVolDrag);
    volSlider.addEventListener('pointercancel', () => {
      volDragging = false;
      volCtrl.classList.remove('is-dragging');
    });
    let wheelTimer = null;
    volCtrl.addEventListener('wheel', (e) => {
      e.preventDefault();
      const delta = e.deltaY < 0 ? 0.05 : -0.05;
      const cur = audio.muted ? 0 : (Number(audio.volume) || 0);
      applyVolume(cur + delta, true);
      volCtrl.classList.add('is-wheeling');
      clearTimeout(wheelTimer);
      wheelTimer = setTimeout(() => volCtrl.classList.remove('is-wheeling'), 900);
    }, { passive: false });
  }

  audio.addEventListener('timeupdate', () => {
    if (state.seekDragging) return;
    const dur = audio.duration || 0;
    const cur = audio.currentTime || 0;
    const pct = dur ? (cur / dur) * 100 : 0;
    updateWaveProgressUI(pct, cur, dur);
    if (!state.isPlaying || state.desktopLyricEnabled || document.hidden) syncWordLyrics(false);
  });
  audio.addEventListener('error', () => {
    if (!state.currentSong) return;
    if (state.backupUrls.length) {
      const nextUrl = state.backupUrls.shift();
      audio.src = nextUrl;
      audio.play().catch(() => {});
      return;
    }
    state.isPlaying = false;
    syncPlayingState();
    toast('当前音频节点无法播放，可尝试切换音质或下一首', { tone: 'err' });
  });
  audio.addEventListener('ended', () => {
    stopLyricLoop();
    if (state.sleepEndAt === -1) {
      state.sleepEndAt = 0;
      document.querySelectorAll('#sleepSeg .folia-seg-cell').forEach((b) => {
        b.classList.toggle('active', Number(b.dataset.sleep) === 0);
      });
      state.isPlaying = false;
      syncPlayingState();
      updateSleepTimerUI();
      toast('本首已播放完毕，已自动停止', { tone: 'info', ms: 2600 });
      return;
    }
    if (state.playMode === 'one') { audio.currentTime = 0; audio.play().catch(() => {}); }
    else stepSong(1);
  });
  audio.addEventListener('loadedmetadata', () => {
    const dur = audio.duration || 0;
    const durStr = fmtTime(dur);
    $('pbDurTime').textContent = durStr;
    if ($('stDurTime')) $('stDurTime').textContent = durStr;
    renderClimaxMarkers();
    syncAndroidNotification();
  });
  audio.addEventListener('seeked', () => {
    syncAndroidNotification();
    if (state.desktopLyricEnabled) pushDesktopLyricNow(true);
  });

  const bindWaveSeek = (el, tipEl) => {
    if (!el) return;
    const getRatio = (e) => {
      const rect = el.getBoundingClientRect();
      if (!rect.width) return 0;
      return Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    };
    const updateTip = (ratio) => {
      const dur = audio.duration || ((state.currentSong?.duration_ms || 0) / 1000);
      if (!tipEl || !(dur > 0)) return;
      const sec = ratio * dur;
      const ms = sec * 1000;
      const inClimax = state.climax && ms >= state.climax.start_ms && ms <= state.climax.end_ms;
      tipEl.textContent = inClimax ? `${fmtTime(sec)} · 高潮` : fmtTime(sec);
      tipEl.style.left = `${Math.max(8, Math.min(92, ratio * 100)).toFixed(2)}%`;
    };
    let activeDrag = false;
    el.addEventListener('pointerenter', () => el.classList.add('is-hovering'));
    el.addEventListener('pointerleave', () => { if (!activeDrag) el.classList.remove('is-hovering'); });
    el.addEventListener('pointerdown', (e) => {
      if (!audio.duration) return;
      e.stopPropagation();
      activeDrag = true;
      state.seekDragging = true;
      el.classList.add('is-dragging');
      el.setPointerCapture?.(e.pointerId);
      const r = getRatio(e);
      updateWaveProgressUI(r * 100, r * audio.duration, audio.duration);
      updateTip(r);
    });
    el.addEventListener('pointermove', (e) => {
      const r = getRatio(e);
      updateTip(r);
      if (!activeDrag || !audio.duration) return;
      updateWaveProgressUI(r * 100, r * audio.duration, audio.duration);
    });
    const finishSeek = (e) => {
      if (!activeDrag) return;
      activeDrag = false;
      state.seekDragging = false;
      el.classList.remove('is-dragging');
      el.classList.remove('is-hovering');
      if (audio.duration) {
        const r = getRatio(e);
        audio.currentTime = r * audio.duration;
        updateWaveProgressUI(r * 100, audio.currentTime, audio.duration);
        syncWordLyrics(true);
        syncAndroidNotification();
      }
    };
    el.addEventListener('pointerup', finishSeek);
    el.addEventListener('pointercancel', () => {
      activeDrag = false;
      state.seekDragging = false;
      el.classList.remove('is-dragging');
      el.classList.remove('is-hovering');
    });
  };
  bindWaveSeek($('pbSlider'), $('pbSeekTip'));
  bindWaveSeek($('stSlider'), $('stSeekTip'));

  $('fmPlayBtn').onclick = () => state.fmSongs.length && playFromList(state.fmSongs, state.fmIndex);
  $('fmSwitchBtn').onclick = () => {
    if (!state.fmSongs.length) return;
    state.fmIndex = (state.fmIndex + 1) % state.fmSongs.length;
    updateFmCard();
    playFromList(state.fmSongs, state.fmIndex);
  };
  $('fmRefreshBtn').onclick = async () => {
    state.fmSongs = await api.personalFm();
    state.fmIndex = 0;
    updateFmCard();
    toast('已刷新红心 Radio');
  };
  $('fmLikeBtn').onclick = () => { pulseBtn($('fmLikeBtn')); if (state.fmSongs[state.fmIndex]) openAddToPlaylist(state.fmSongs[state.fmIndex]); };

  $('vipClaimBtn').onclick = async () => {
    pulseBtn($('vipClaimBtn'));
    try {
      const res = await api.claimDailyVip();
      toast(res?.message || '已触发概念版每日 VIP 领取');
    } catch (e) {
      toast(`领取失败：${e}`);
    }
  };

  $('riskRetryBtn').onclick = () => {
    closeModal('riskModal');
    const fn = state.pendingRetry;
    state.pendingRetry = null;
    if (fn) fn();
  };

  document.querySelectorAll('[data-ltab]').forEach((t) => {
    t.onclick = () => switchLoginTab(t.dataset.ltab);
  });
  $('qrRefreshBtn').onclick = startQrLogin;
  if ($('qrCopyKeyBtn')) {
    $('qrCopyKeyBtn').onclick = async () => {
      if (!state.qrKey) return toast('请先生成二维码', { tone: 'info' });
      const copied = await copyTextSafe(state.qrKey);
      toast(copied ? '授权码已复制，可粘贴到已登录电脑端的「个人中心 → 授权其他设备扫码」' : `授权码：${state.qrKey}`, { tone: 'ok', ms: 3500 });
    };
  }
  if ($('syncLoginBtn')) {
    $('syncLoginBtn').onclick = async () => {
      const code = $('syncCodeInput')?.value?.trim() || '';
      if (!code) return toast('请粘贴同步口令（AERO1:...）', { tone: 'err' });
      try {
        const auth = await api.importSyncCode(code);
        if (!isAuthed(auth)) {
          toast('同步口令无效，请重新从电脑端复制', { tone: 'err' });
          return;
        }
        persistAuth(auth);
        state.profileSyncDone = Boolean(sanitizeAvatar(auth.pic));
        if ($('syncCodeInput')) $('syncCodeInput').value = '';
        renderProfile();
        closeModal('loginModal');
        toast(`跨端同步成功！欢迎回来，${auth.nickname || `用户 ${auth.userid}`}`, { tone: 'ok' });
        refreshAllData({ includeMaint: true });
      } catch (e) {
        toast(`同步登录失败：${e}`, { tone: 'err' });
      }
    };
  }
  $('smsSendBtn').onclick = async () => {
    const mobile = $('smsMobile').value.trim();
    if (!/^1\d{10}$/.test(mobile)) return toast('请输入正确的手机号');
    try { await api.sendSms(mobile); toast('验证码请求已发送'); } catch (e) { toast(`发送失败：${e}`); }
  };
  const doSmsLogin = async (selectedUserId = null) => {
    const mobile = $('smsMobile').value.trim();
    const code = $('smsCode').value.trim();
    if (!/^1\d{10}$/.test(mobile)) return toast('请输入正确的手机号', { tone: 'err' });
    if (!code) return toast('请输入短信验证码', { tone: 'err' });
    try {
      const res = await api.loginCellphone(mobile, code, selectedUserId);
      if (res?.need_select && Array.isArray(res.accounts) && res.accounts.length) {
        const host = $('smsAccountPicker');
        host.hidden = false;
        host.innerHTML = `<div class="sms-account-tip">该手机号绑定了多个酷狗账号，请选择要登录的账号：</div>` +
          res.accounts.map((a) => `
            <button type="button" class="sms-account-item" data-uid="${a.userid}">
              <span class="sms-account-av">${safeImgTag(a.pic)}</span>
              <span class="sms-account-meta">
                <div class="sms-account-nick">${escapeHtml(a.nickname || '酷狗用户')}</div>
                <div class="sms-account-uid">UID: ${a.userid}</div>
              </span>
            </button>
          `).join('');
        host.querySelectorAll('.sms-account-item').forEach((btn) => {
          btn.onclick = () => doSmsLogin(Number(btn.dataset.uid));
        });
        toast('请选择要登录的酷狗账号', { tone: 'info' });
        return;
      }
      const sess = await api.getSession();
      if (!isAuthed(sess?.auth)) {
        toast('登录未获取到有效凭证，请重试', { tone: 'err' });
        return;
      }
      persistAuth(sess.auth);
      state.profileSyncDone = Boolean(sanitizeAvatar(sess.auth.pic));
      renderProfile();
      closeModal('loginModal');
      toast(`欢迎回来，${state.auth?.nickname || '用户'}（已保持 30 天免登）`, { tone: 'ok' });
      refreshAllData({ includeMaint: true });
    } catch (e) {
      toast(`登录失败：${e}`, { tone: 'err' });
    }
  };
  $('smsLoginBtn').onclick = () => doSmsLogin(null);

  $('confirmCreatePlaylist').onclick = async () => {
    const name = $('newPlaylistName').value.trim();
    if (!name) return toast('请输入歌单名称');
    try {
      const res = await api.createPlaylist(name, $('newPlaylistPrivate').checked);
      $('newPlaylistName').value = '';
      closeModal('newPlaylistModal');

      // 立即乐观插入歌单，确保桌面端与 Android 无需等待云端延迟即可看到
      const rawInfo = Array.isArray(res?.data?.info) ? res.data.info[0] : (res?.data?.info || res?.data || {});
      const listid = Number(rawInfo?.listid || Date.now());
      const gid = String(rawInfo?.global_collection_id || `temp_${listid}`);
      if (!state.playlists.some((p) => p.listid === listid)) {
        state.playlists = [
          {
            listid,
            global_collection_id: gid,
            name,
            cover: '',
            count: 0,
            list_create_userid: state.auth?.userid || 0,
            is_mine: true,
          },
          ...state.playlists,
        ];
        writeCache(CACHE_KEYS.playlists, state.playlists);
        renderPlaylists();
      }

      toast('歌单已创建', { tone: 'ok' });
      // 云端同步存在短暂延迟，后台二次校准
      setTimeout(refreshPlaylistsQuietly, 1500);
      setTimeout(refreshPlaylistsQuietly, 4000);
    } catch (e) { toast(`创建失败：${e}`, { tone: 'err' }); }
  };

  $('autoClaimVipChk').onchange = (e) => api.savePreferences({ auto_claim_vip: e.target.checked }).catch(() => {});
  $('logoutBtn').onclick = performLogout;

  if (isTauri()) {
    const win = window.__TAURI_INTERNALS__.invoke;
    const isDesktopWin = !window.AeroAndroid && !/Android/i.test(navigator.userAgent);
    const syncWinMaxState = () => {
      if (!isDesktopWin) return;
      win('is_window_maximized')
        .then((m) => document.documentElement.classList.toggle('is-maximized', Boolean(m)))
        .catch(() => {});
    };
    if (isDesktopWin) {
      document.documentElement.classList.add('is-win-desktop');
      syncWinMaxState();
      window.addEventListener('resize', () => syncWinMaxState(), { passive: true });
    }
    $('winMin').onclick = () => win('plugin:window|minimize').catch(() => {});
    $('winMax').onclick = () => {
      win('plugin:window|toggle_maximize')
        .then(() => setTimeout(syncWinMaxState, 80))
        .catch(() => {});
    };
    $('winClose').onclick = handleWindowCloseClick;
  } else {
    $('winControls').style.display = 'none';
  }

  bindTouchGestures();
}

async function boot() {
  hydrateIcons();
  refreshAllWaveforms('aeromusic_init');
  initVolumeWaveBars();
  bindEvents();

  // 注册 Android 原生通知栏 / 锁屏 / 桌面歌词与 Windows 系统托盘媒体控制回调
  window.__aeroMediaAction = (cmd, posMs) => {
    if (cmd === 'toggle') {
      if (!state.currentSong) return;
      if (audio.paused) { audio.play().catch(() => {}); state.isPlaying = true; }
      else { audio.pause(); state.isPlaying = false; }
      syncPlayingState();
      renderSongs(state.songs, false);
    } else if (cmd === 'play') {
      if (state.currentSong) { audio.play().catch(() => {}); state.isPlaying = true; syncPlayingState(); renderSongs(state.songs, false); }
    } else if (cmd === 'pause') {
      audio.pause(); state.isPlaying = false; syncPlayingState(); renderSongs(state.songs, false);
    } else if (cmd === 'next') {
      stepSong(1);
    } else if (cmd === 'prev') {
      stepSong(-1);
    } else if (cmd === 'seek' && posMs >= 0 && audio.duration) {
      audio.currentTime = Math.min(audio.duration, posMs / 1000);
      syncWordLyrics(true);
      syncAndroidNotification();
    }
  };

  // 注册 Android 原生桌面悬浮歌词状态同步回调
  window.__aeroDesktopLyricChanged = (enabled, locked) => {
    const prevLocked = state.desktopLyricLocked;
    state.desktopLyricEnabled = Boolean(enabled);
    state.desktopLyricLocked = Boolean(locked);
    syncDesktopLyricUI();
    updateBgLyricTimer();
    if (state.desktopLyricEnabled) {
      pushDesktopLyricNow(true);
      if (state.desktopLyricLocked && !prevLocked) {
        toast('桌面歌词已锁定穿透，可在设置或 ⋯ 菜单中解锁', { tone: 'info', ms: 3200 });
      }
    }
  };

  // 注册 Windows 桌面端系统托盘与桌面歌词窗口事件
  if (isWindowsDesktop()) {
    listenEvent('aero://ask-close', () => openCloseConfirmModal()).catch(() => {});
    listenEvent('aero://media-action', (action) => {
      if (typeof action === 'string') window.__aeroMediaAction?.(action, -1);
    }).catch(() => {});
    listenEvent('aero://desktop-lyric-toggled', (info) => {
      state.desktopLyricEnabled = Boolean(info?.enabled);
      state.desktopLyricLocked = Boolean(info?.locked);
      syncDesktopLyricUI();
      updateBgLyricTimer();
      if (state.desktopLyricEnabled) {
        pushDesktopLyricNow(true);
        setTimeout(() => pushDesktopLyricNow(true), 320);
      }
    }).catch(() => {});
    listenEvent('aero://lyric-lock-changed', (locked) => {
      const nextLocked = Boolean(locked);
      const changed = nextLocked !== state.desktopLyricLocked;
      state.desktopLyricLocked = nextLocked;
      syncDesktopLyricUI();
      if (changed && nextLocked) {
        toast('桌面歌词已锁定穿透（可在托盘右键菜单或设置中解锁）', { tone: 'info', ms: 3400 });
      }
    }).catch(() => {});
  }

  // 注册 Android 物理返回键处理（优先关闭浮层，主页返回后台继续播放）
  window.__aeroHandleBack = () => {
    const modals = ['closeConfirmModal', 'editPlaylistModal', 'importPlaylistModal', 'confirmModal', 'nowPlayingModal', 'profileModal', 'commentsModal', 'riskModal', 'addToPlaylistModal', 'newPlaylistModal', 'settingsModal', 'loginModal'];
    for (const id of modals) {
      if ($(id)?.classList.contains('is-open')) { closeModal(id); return 'handled'; }
    }
    if ($('songMenuPopover')?.classList.contains('is-open')) { closeSongMenu(); return 'handled'; }
    if ($('qualityPopover')?.classList.contains('is-open')) { toggleQualityPopover(false); return 'handled'; }
    if ($('queueDrawer')?.classList.contains('is-open')) { toggleQueue(false); return 'handled'; }
    if ($('shelfOverlay') && !$('shelfOverlay').hidden) { $('shelfOverlay').hidden = true; return 'handled'; }
    if ($('cinemaStage')?.classList.contains('open')) { closeStage(); return 'handled'; }
    return 'exit';
  };

  // 1) 0ms 秒开：优先用 localStorage 缓存直接渲染界面
  const cachedTheme = readCache(CACHE_KEYS.theme, 'light');
  const cachedQuality = readCache(CACHE_KEYS.quality, 'high');
  const cachedMode = readCache(CACHE_KEYS.playMode, 'loop');
  const cachedVol = readCache(CACHE_KEYS.volume, 0.85);
  const cachedMaxMb = readCache(CACHE_KEYS.maxCacheMb, 100);
  const cachedCloseAction = readCache(CACHE_KEYS.closeAction, 'ask');
  const cachedBarrage = readCache(CACHE_KEYS.barrageEnabled, false);
  const cachedAuth = readCache(CACHE_KEYS.auth, null);
  const cachedPlaylists = readCache(CACHE_KEYS.playlists, []);
  const cachedDaily = readCache(CACHE_KEYS.daily, []);
  const cachedFm = readCache(CACHE_KEYS.fm, []);

  setTheme(cachedTheme || 'light', false);
  setQualityUI(cachedQuality || 'high');
  setCacheLimitUI(cachedMaxMb || 100, false);
  setCloseActionUI(cachedCloseAction || 'ask', false);
  state.barrageEnabled = Boolean(cachedBarrage);
  syncStageBarrageUI();
  if (isAndroidNative()) {
    try {
      state.desktopLyricEnabled = Boolean(window.AeroAndroid.isDesktopLyricEnabled?.());
      state.desktopLyricLocked = Boolean(window.AeroAndroid.isDesktopLyricLocked?.());
    } catch {}
  }
  syncDesktopLyricUI();
  if (['loop', 'one', 'shuffle'].includes(cachedMode)) state.playMode = cachedMode;
  syncPlayModeUI();
  const volNum = Number.isFinite(Number(cachedVol)) ? Math.max(0, Math.min(1, Number(cachedVol))) : 0.85;
  audio.volume = volNum;
  audio.muted = volNum <= 0.001;
  state.lastVolume = volNum > 0.05 ? volNum : 0.85;
  syncVolumeUI();
  if (isAuthed(cachedAuth)) state.auth = cachedAuth;
  if (Array.isArray(cachedPlaylists) && cachedPlaylists.length) state.playlists = cachedPlaylists;
  if (Array.isArray(cachedDaily) && cachedDaily.length) state.dailySongs = cachedDaily;
  if (Array.isArray(cachedFm) && cachedFm.length) state.fmSongs = cachedFm;

  renderProfile();
  renderPlaylists();
  if (state.dailySongs.length) {
    renderSongs(state.dailySongs, false);
    setupPager('daily', true);
  }
  updateFmCard();
  requestAnimationFrame(() => {
    updateNavPill();
  });

  // 2) 与 Rust 宿主对齐 session（若磁盘 session 丢失但 WebView 缓存仍在，自动回填并落盘）
  try {
    const sess = await api.getSession();
    if (isAuthed(sess?.auth)) {
      persistAuth(sess.auth);
    } else if (isAuthed(cachedAuth) && isTauri()) {
      await api.restoreAuth(cachedAuth).catch(() => {});
    }
    if (sess?.preferred_quality && !readCache(CACHE_KEYS.quality)) setQualityUI(sess.preferred_quality);
    if (sess?.max_cache_mb && !readCache(CACHE_KEYS.maxCacheMb)) setCacheLimitUI(sess.max_cache_mb, false);
    if (sess?.close_action) setCloseActionUI(sess.close_action, false);
    $('autoClaimVipChk').checked = sess?.auto_claim_vip !== false;
    if (sess?.theme && !readCache(CACHE_KEYS.theme)) setTheme(sess.theme, false);
    renderProfile();
    if (isWindowsDesktop() && sess?.desktop_lyric_enabled) {
      setDesktopLyricEnabled(true, { quiet: true }).catch(() => {});
    }
  } catch (e) {
    console.warn('getSession:', e);
  }

  // 3) 先确保设备 dfid 已就绪，再后台并发刷新歌单、日推、私人 FM 与每日 VIP（绝不阻塞 0ms 首屏缓存渲染）
  (async () => {
    if (isTauri()) {
      await api.ensureDevice().catch(() => {});
    }
    await refreshAllData({ includeMaint: true });
  })();

  if (!isTauri()) {
    toast('当前为 UI 预览模式（完整音频流与登录需在 Tauri/Rust 宿主中运行）', 3600);
  }
}

boot();
