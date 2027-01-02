// 统一桥接层：Tauri 运行时走纯 Rust kugou-core 命令；浏览器单独打开时提供预览 Mock 数据
export const isTauri = () => Boolean(window.__TAURI_INTERNALS__);

export async function listenEvent(event, cb) {
  if (!isTauri()) return () => {};
  const handler = window.__TAURI_INTERNALS__.transformCallback((e) => cb(e?.payload, e));
  const eventId = await window.__TAURI_INTERNALS__.invoke('plugin:event|listen', {
    event,
    target: { kind: 'Any' },
    handler,
  });
  return () =>
    window.__TAURI_INTERNALS__.invoke('plugin:event|unlisten', { event, eventId }).catch(() => {});
}

const invoke = async (cmd, args = {}) => {
  if (isTauri()) {
    return window.__TAURI_INTERNALS__.invoke(cmd, args);
  }
  return mockInvoke(cmd, args);
};

const demoSongs = [
  { hash: 'C41E80A18D1448FA47086372999C7F43', name: '海阔天空', singer: 'BEYOND', album_name: '乐与怒', album_id: 973001, album_audio_id: 32155307, cover: '', duration_ms: 324000, privilege: 10, pay_type: 3 },
  { hash: 'B3A52A7A958BF0AED0EBFBA2E9A818B7', name: '晴天', singer: '周杰伦', album_name: '叶惠美', album_id: 970286, album_audio_id: 32100650, cover: '', duration_ms: 269000, privilege: 10, pay_type: 3 },
  { hash: '64B39A6828913E58E1ED1F7F6061A380', name: '孤勇者', singer: '陈奕迅', album_name: '孤勇者', album_id: 50600811, album_audio_id: 348254775, cover: '', duration_ms: 256000, privilege: 10, pay_type: 3 },
  { hash: 'EFEC0563692CAF94C184248B1D83227F', name: '海阔天空 (3D环绕版)', singer: 'BEYOND', album_name: '单曲精选', album_id: 0, album_audio_id: 129286547, cover: '', duration_ms: 316000, privilege: 0, pay_type: 0 },
  { hash: '1F534AA9C430706E9A7D252FE4CE11D9', name: '小熊 (依然依然)', singer: '概念精选', album_name: 'AI 免费听', album_id: 217907363, album_audio_id: 995881286, cover: '', duration_ms: 228000, privilege: 0, pay_type: 0 },
];

let mockPlaylists = [
  { listid: 1, global_collection_id: 'demo_1', name: '我喜欢', cover: '', count: 2, list_create_userid: 1, is_mine: true },
  { listid: 2, global_collection_id: 'demo_2', name: '深夜液态玻璃', cover: '', count: 3, list_create_userid: 1, is_mine: true },
];
const mockTracks = {
  demo_1: [demoSongs[0], demoSongs[1]],
  demo_2: [demoSongs[2], demoSongs[3], demoSongs[4]],
};

async function mockInvoke(cmd, args) {
  switch (cmd) {
    case 'get_session':
      return {
        auth: { token: '', userid: 0, nickname: '预览模式', pic: '', vip_type: 0 },
        has_dfid: true,
        preferred_quality: 'high',
        auto_claim_vip: true,
        theme: document.documentElement.dataset.theme || 'light',
        close_action: 'ask',
        desktop_lyric_enabled: false,
      };
    case 'toggle_desktop_lyric':
      return { enabled: Boolean(args?.enabled), locked: false };
    case 'set_desktop_lyric_locked':
      return Boolean(args?.locked);
    case 'get_desktop_lyric_state':
      return { enabled: false, locked: false, latest: null };
    case 'hide_to_tray':
    case 'exit_app':
    case 'push_desktop_lyric':
    case 'desktop_lyric_action':
      return null;
    case 'ensure_device':
      return 'MOCK_DFID';
    case 'startup_maintenance':
      return { renewed: false, vip_claim: null };
    case 'everyday_recommend':
    case 'everyday_more':
    case 'everyday_style_recommend':
    case 'personal_fm':
      return demoSongs;
    case 'refresh_profile':
      return { auth: { token: '', userid: 0, nickname: '预览模式', pic: '', vip_type: 0 }, vip: null };
    case 'get_cache_info':
      return { disk_bytes: 0, path: '' };
    case 'clear_cache':
      return { freed_bytes: 0 };
    case 'search_songs':
      return demoSongs.filter((s) => !args.keywords || s.name.includes(args.keywords) || s.singer.includes(args.keywords));
    case 'user_playlists':
      return mockPlaylists;
    case 'playlist_tracks':
      return mockTracks[args.globalCollectionId] || [];
    case 'top_playlists':
      return mockPlaylists;
    case 'rank_list':
      return [
        { rankid: 8888, rankname: '酷狗 TOP500', cover: '', update_frequency: '每天' },
        { rankid: 6666, rankname: '酷狗飙升榜', cover: '', update_frequency: '每天' },
      ];
    case 'rank_audio':
    case 'top_songs':
    case 'user_history':
      return demoSongs;
    case 'search_hot':
      return [
        { keyword: '周杰伦', reason: '热搜' },
        { keyword: '海阔天空', reason: '经典' },
        { keyword: '孤勇者', reason: '热歌' },
      ];
    case 'song_comments':
      return [
        { id: '1', user_id: 0, user_name: 'AeroMusic 听友', user_pic: '', content: '液态玻璃与逐字歌词太顺滑了！', addtime: '刚刚', like_count: 99, reply_num: 1, special_id: 'demo_sid' },
      ];
    case 'song_comments_page':
      return {
        special_id: 'demo_sid',
        song_name: '演示歌曲',
        total: 2,
        items: [
          { id: '1', user_id: 0, user_name: 'AeroMusic 听友', user_pic: '', content: '液态玻璃与逐字歌词太顺滑了！', addtime: '刚刚', like_count: 99, reply_num: 1, special_id: 'demo_sid' },
          { id: '2', user_id: 0, user_name: '深夜听歌人', user_pic: '', content: '这一句副歌每次听到都起鸡皮疙瘩', addtime: '5分钟前', like_count: 42, reply_num: 0, special_id: 'demo_sid' },
        ],
      };
    case 'comment_floor':
      return [
        { id: '101', user_id: 0, user_name: '回音', user_pic: '', content: '同感，尤其是桌面歌词扫光效果！', addtime: '刚刚', like_count: 6, reply_num: 0, special_id: 'demo_sid' },
      ];
    case 'song_barrage':
      return {
        special_id: 'demo_sid',
        song_name: '演示歌曲',
        items: [
          { id: 'b1', user_id: 0, user_name: '星尘', user_pic: '', content: '前奏一响青春回来了', addtime: '刚刚', like_count: 18 },
          { id: 'b2', user_id: 0, user_name: '晚风', user_pic: '', content: '2027 还在听的集合！', addtime: '刚刚', like_count: 35 },
        ],
      };
    case 'send_song_comment':
    case 'reply_song_comment':
    case 'delete_song_comment':
    case 'send_song_barrage':
    case 'playlist_update':
    case 'playlist_tracks_sort':
    case 'artist_set_follow':
      return { status: 1 };
    case 'import_playlist_url':
      return { status: 1, data: { task_id: 1001 } };
    case 'import_playlist_status':
      return { status: 1, data: { list: [{ id: 1001, status: 3 }] } };
    case 'playlist_tags':
      return [
        { tag_id: 587, tag_name: '学习', parent_name: '场景' },
        { tag_id: 660, tag_name: '工作', parent_name: '场景' },
        { tag_id: 69, tag_name: '运动', parent_name: '场景' },
        { tag_id: 9, tag_name: '华语', parent_name: '语种' },
        { tag_id: 34, tag_name: '轻音乐', parent_name: '风格' },
      ];
    case 'playlist_similar':
      return mockPlaylists;
    case 'search_artists':
    case 'user_followed_artists':
      return [
        { author_id: 3520, author_name: '周杰伦', avatar: '', song_count: 1905, album_count: 50, fans_count: 26165126, intro: '华语流行乐男歌手、音乐人。', is_followed: true },
      ];
    case 'artist_detail':
      return { author_id: args.authorId || 3520, author_name: '周杰伦', avatar: '', song_count: 1905, album_count: 50, fans_count: 26165126, intro: '华语流行乐男歌手、音乐人、词曲作者。', is_followed: false };
    case 'artist_audios':
      return demoSongs;
    case 'artist_albums':
      return [{ album_id: 960399, album_name: '魔杰座', singer: '周杰伦', cover: '', publish_date: '2008-10-15', song_count: 11, intro: '' }];
    case 'artist_follow_newsongs':
      return { songs: demoSongs, last_album_id: 0, has_more: false };
    case 'song_climax':
      return { start_ms: 128400, end_ms: 154700, duration_ms: 26300 };
    case 'audio_related':
    case 'album_songs':
      return demoSongs;
    case 'create_playlist': {
      const id = Date.now() % 100000;
      const gid = `demo_${id}`;
      mockPlaylists = [...mockPlaylists, { listid: id, global_collection_id: gid, name: args.name, cover: '', count: 0, list_create_userid: 1, is_mine: true }];
      mockTracks[gid] = [];
      return { status: 1, data: { info: { listid: id, global_collection_id: gid } } };
    }
    case 'add_tracks_to_playlist': {
      const pl = mockPlaylists.find((p) => p.listid === args.listid);
      if (pl) {
        mockTracks[pl.global_collection_id] = [...(mockTracks[pl.global_collection_id] || []), ...(args.songs || [])];
        pl.count = mockTracks[pl.global_collection_id].length;
      }
      return { status: 1 };
    }
    case 'claim_daily_vip':
      return { claimed_today: true, upgraded: true, error_code: 0, message: '预览模式：已模拟领取概念版 1 天 VIP' };
    case 'fetch_lyrics': {
      const mk = (t0, text, per = 380) => ({
        time_ms: t0,
        duration_ms: text.length * per,
        text,
        words: [...text].map((ch, i) => ({ start_ms: t0 + i * per, duration_ms: per, text: ch })),
      });
      return [
        mk(0, 'AeroMusic · 液态玻璃与暗场电影舞台', 240),
        mk(4000, '今天我 寒夜里看雪飘过', 420),
        mk(9500, '怀着冷却了的心窝 漂远方', 420),
        mk(15000, '风雨里追赶 雾里分不清影踪', 420),
        mk(21000, '天空海阔你与我 可会变', 420),
      ];
    }
    case 'resolve_play_url':
      throw new Error('当前为浏览器 UI 预览模式；使用 Tauri 启动后将由 Rust kugou-core 真实拉取音频流');
    default:
      return null;
  }
}

export const api = {
  getSession: () => invoke('get_session'),
  restoreAuth: (auth) => invoke('restore_auth', { auth }),
  ensureDevice: () => invoke('ensure_device'),
  qrCreate: () => invoke('qr_create'),
  qrCheck: (key) => invoke('qr_check', { key }),
  qrAuthorize: (qrcode) => invoke('qr_authorize', { qrcode }),
  exportSyncCode: () => invoke('export_sync_code'),
  importSyncCode: (code) => invoke('import_sync_code', { code }),
  getDiagnostics: () => invoke('get_diagnostics'),
  sendSms: (mobile) => invoke('send_sms', { mobile }),
  loginCellphone: (mobile, code, userid = null) => invoke('login_cellphone', { mobile, code, userid }),
  logout: () => invoke('logout'),
  startupMaintenance: () => invoke('startup_maintenance'),
  refreshProfile: () => invoke('refresh_profile'),
  getCacheInfo: () => invoke('get_cache_info'),
  clearCache: () => invoke('clear_cache'),
  vipStatus: () => invoke('vip_status'),
  claimDailyVip: () => invoke('claim_daily_vip'),
  searchSongs: (keywords, page = 1, pagesize = 30) => invoke('search_songs', { keywords, page, pagesize }),
  resolvePlayUrl: (song, quality) =>
    invoke('resolve_play_url', {
      hash: song.hash,
      quality,
      albumId: song.album_id || 0,
      albumAudioId: song.album_audio_id || 0,
    }),
  fetchLyrics: (song) => invoke('fetch_lyrics', { keywords: `${song.singer} ${song.name}`, hash: song.hash }),
  everydayRecommend: () => invoke('everyday_recommend'),
  everydayMore: () => invoke('everyday_more'),
  everydayStyleRecommend: () => invoke('everyday_style_recommend'),
  personalFm: () => invoke('personal_fm'),
  userPlaylists: () => invoke('user_playlists'),
  playlistTracks: (globalCollectionId, { listid = null, isMine = false, page = 1 } = {}) =>
    invoke('playlist_tracks', { globalCollectionId, listid, isMine, page }),
  collectPlaylist: (pl) =>
    invoke('collect_playlist', {
      name: pl.name,
      listCreateUserid: pl.list_create_userid || 0,
      listCreateListid: pl.listid || 0,
      listCreateGid: pl.global_collection_id || '',
    }),
  topPlaylists: (categoryId = 0, page = 1, pagesize = 24) =>
    invoke('top_playlists', { categoryId, page, pagesize }),
  rankList: () => invoke('rank_list'),
  rankAudio: (rankid, page = 1, pagesize = 50) => invoke('rank_audio', { rankid, page, pagesize }),
  topSongs: (tab = 'all', page = 1, pagesize = 50) => invoke('top_songs', { tab, page, pagesize }),
  searchHot: () => invoke('search_hot'),
  searchSuggest: (keywords) => invoke('search_suggest', { keywords }),
  userHistory: () => invoke('user_history'),
  songComments: (mixsongid, page = 1, pagesize = 30) => invoke('song_comments', { mixsongid, page, pagesize }),
  albumSongs: (albumId, page = 1, pagesize = 50) => invoke('album_songs', { albumId, page, pagesize }),
  songClimax: (hash) => invoke('song_climax', { hash }),
  audioRelated: (albumAudioId, page = 1, pagesize = 30) => invoke('audio_related', { albumAudioId, page, pagesize }),
  createPlaylist: (name, isPrivate = false) => invoke('create_playlist', { name, isPrivate }),
  deletePlaylist: (listid) => invoke('delete_playlist', { listid }),
  addTracksToPlaylist: (listid, songs) => invoke('add_tracks_to_playlist', { listid, songs }),
  removeTracksFromPlaylist: (listid, fileids) => invoke('remove_tracks_from_playlist', { listid, fileids }),
  playlistUpdate: (listid, { name = null, intro = null, tags = null, sort = null } = {}) =>
    invoke('playlist_update', { listid, name, intro, tags, sort }),
  playlistTracksSort: (listid, orderedFileids) =>
    invoke('playlist_tracks_sort', { listid, orderedFileids }),
  importPlaylistUrl: (url) => invoke('import_playlist_url', { url }),
  importPlaylistStatus: (ids) => invoke('import_playlist_status', { ids }),
  playlistTags: () => invoke('playlist_tags'),
  playlistSimilar: (globalCollectionId) => invoke('playlist_similar', { globalCollectionId }),
  searchArtists: (keywords, page = 1, pagesize = 20) => invoke('search_artists', { keywords, page, pagesize }),
  artistDetail: (authorId) => invoke('artist_detail', { authorId }),
  artistAudios: (authorId, sort = 'hot', page = 1, pagesize = 30) =>
    invoke('artist_audios', { authorId, sort, page, pagesize }),
  artistAlbums: (authorId, sort = 'hot', page = 1, pagesize = 30) =>
    invoke('artist_albums', { authorId, sort, page, pagesize }),
  artistSetFollow: (authorId, follow) => invoke('artist_set_follow', { authorId, follow }),
  userFollowedArtists: () => invoke('user_followed_artists'),
  artistFollowNewsongs: (lastAlbumId = 0, pagesize = 30, optSort = 1) =>
    invoke('artist_follow_newsongs', { lastAlbumId, pagesize, optSort }),
  songCommentsPage: (mixsongid, { hash = '', sort = 'hot', page = 1, pagesize = 30 } = {}) =>
    invoke('song_comments_page', { mixsongid, hash, sort, page, pagesize }),
  commentFloor: (specialId, tid, mixsongid = 0, page = 1, pagesize = 30) =>
    invoke('comment_floor', { specialId, tid, mixsongid, page, pagesize }),
  sendSongComment: ({ mixsongid, specialId = null, songName = null, content }) =>
    invoke('send_song_comment', { mixsongid, specialId, songName, content }),
  replySongComment: ({ specialId, songName = '', tid, pid = '0', replyUserName = null, replyContent = null, content }) =>
    invoke('reply_song_comment', { specialId, songName, tid, pid, replyUserName, replyContent, content }),
  deleteSongComment: ({ specialId, cid, tid = null }) =>
    invoke('delete_song_comment', { specialId, cid, tid }),
  songBarrage: (hash, { mixsongid = 0, specialId = null, page = 1, pagesize = 40 } = {}) =>
    invoke('song_barrage', { hash, mixsongid, specialId, page, pagesize }),
  sendSongBarrage: ({ hash, mixsongid = 0, specialId = null, songName = null, content }) =>
    invoke('send_song_barrage', { hash, mixsongid, specialId, songName, content }),
  savePreferences: (prefs) => invoke('save_preferences', prefs),
  hideToTray: () => invoke('hide_to_tray'),
  exitApp: () => invoke('exit_app'),
  toggleDesktopLyric: (enabled = null) => invoke('toggle_desktop_lyric', { enabled }),
  setDesktopLyricLocked: (locked) => invoke('set_desktop_lyric_locked', { locked }),
  getDesktopLyricState: () => invoke('get_desktop_lyric_state'),
  pushDesktopLyric: (payload) => invoke('push_desktop_lyric', { payload }),
  desktopLyricAction: (action) => invoke('desktop_lyric_action', { action }),
};
