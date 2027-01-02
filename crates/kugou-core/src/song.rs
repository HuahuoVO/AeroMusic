use serde_json::{json, Value};

use crate::client::{normalize_kugou_img_url, KugouClient, KugouError, RequestSpec};
use crate::config::{LITE_PAGE_ID, LITE_PID, LITE_PID_VERSION, LITE_PPAGE_ID, QUALITY_LEVELS};
use crate::crypto::decode_krc;
use crate::types::{LyricLine, LyricWord, PlayUrlResult, SongItem};

impl KugouClient {
    /// 搜索歌曲（默认 type=song，走 /v2/search/song）
    pub async fn search_songs(
        &self,
        keywords: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::get("/v2/search/song")
            .x_router("complexsearch.kugou.com")
            .param("keyword", keywords)
            .param("page", page.max(1))
            .param("pagesize", pagesize.clamp(1, 50))
            .param("platform", "AndroidFilter")
            .param("iscorrection", 1)
            .param("privilegefilter", 0)
            .param("area_code", 1)
            .param("dopicfull", 1)
            .param("clientver", 201);
        let val = self.send_json(spec).await?;
        let lists = val
            .pointer("/data/lists")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(lists.into_iter().filter_map(parse_search_song).collect())
    }

    /// 获取歌曲各音质 hash 与权限（/privilege/lite）
    pub async fn privilege_lite(&self, hash: &str) -> Result<Value, KugouError> {
        let spec = RequestSpec::post("/v2/get_res_privilege/lite")
            .x_router("media.store.kugou.com")
            .body_json(json!({
                "appid": 3116,
                "area_code": "1",
                "behavior": "play",
                "clientver": 11440,
                "need_hash_offset": 1,
                "relate": 1,
                "resource": [{ "album_audio_id": 0, "album_id": 0, "hash": hash, "id": 0, "name": "", "page_id": 0, "type": "audio" }],
                "token": self.auth.token,
                "userid": self.auth.userid.to_string(),
                "vip": self.auth.vip_type
            }));
        self.send_json(spec).await
    }

    /// 直接调用 /v5/url 获取明文可播放音频 URL（绝不使用加密的 /song/url/new）
    pub async fn fetch_song_url_once(
        &self,
        hash: &str,
        quality: &str,
        album_id: u64,
        album_audio_id: u64,
        free_part: bool,
    ) -> Result<Option<PlayUrlResult>, KugouError> {
        let spec = RequestSpec::get("/v5/url")
            .x_router("trackercdn.kugou.com")
            .encrypt_play_key()
            .param("album_id", album_id)
            .param("area_code", 1)
            .param("hash", hash.to_lowercase())
            .param("ssa_flag", "is_fromtrack")
            .param("version", 11430)
            .param("page_id", LITE_PAGE_ID)
            .param("quality", quality)
            .param("album_audio_id", album_audio_id)
            .param("behavior", "play")
            .param("pid", LITE_PID)
            .param("cmd", 26)
            .param("pidversion", LITE_PID_VERSION)
            .param("IsFreePart", if free_part { 1 } else { 0 })
            .param("ppage_id", LITE_PPAGE_ID)
            .param("cdnBackup", 1)
            .param("module", "")
            .param("clientver", 11430);

        let val = self.send_json(spec).await?;
        let status = val.get("status").and_then(|x| x.as_i64()).unwrap_or(0);
        if status != 1 {
            return Ok(None);
        }
        let ext = val
            .get("extName")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_lowercase();
        if ext == "mp4" {
            return Ok(None);
        }
        let urls: Vec<String> = val
            .get("url")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|u| u.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let Some(first_url) = urls.first().cloned() else {
            return Ok(None);
        };
        let backup_urls: Vec<String> = val
            .get("backupUrl")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|u| u.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();

        Ok(Some(PlayUrlResult {
            url: first_url,
            backup_urls,
            quality: quality.to_string(),
            ext_name: ext,
            bit_rate: val.get("bitRate").and_then(|x| x.as_u64()).unwrap_or(0),
            file_size: val.get("fileSize").and_then(|x| x.as_u64()).unwrap_or(0),
            time_length_sec: val.get("timeLength").and_then(|x| x.as_u64()).unwrap_or(0),
            is_free_part: free_part,
            play_hash: hash.to_string(),
            mixsongid: None,
        }))
    }

    /// MoeKoeMusic 同款多音质降级链解析
    pub async fn resolve_play_url(
        &self,
        hash: &str,
        target_quality: &str,
        album_id: u64,
        album_audio_id: u64,
    ) -> Result<PlayUrlResult, KugouError> {
        if !self.auth.is_authenticated() {
            if let Some(res) = self
                .fetch_song_url_once(hash, "128", album_id, album_audio_id, true)
                .await?
            {
                return Ok(res);
            }
            return Err(KugouError::NoPlayableUrl);
        }

        let start_idx = QUALITY_LEVELS
            .iter()
            .position(|&q| q == target_quality)
            .unwrap_or(QUALITY_LEVELS.len() - 1);
        let fallback_qualities = &QUALITY_LEVELS[start_idx..];

        let mut mixsongid = if album_audio_id > 0 {
            Some(album_audio_id)
        } else {
            None
        };
        let mut q_hash_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();

        if let Ok(priv_val) = self.privilege_lite(hash).await {
            if let Some(item) = priv_val.pointer("/data/0") {
                if let Some(aai) = item.get("album_audio_id").and_then(|x| x.as_u64()) {
                    if aai > 0 {
                        mixsongid = Some(aai);
                    }
                }
                if let Some(q) = item.get("quality").and_then(|x| x.as_str()) {
                    if let Some(h) = item.get("hash").and_then(|x| x.as_str()) {
                        q_hash_map.insert(q.to_string(), h.to_string());
                    }
                }
                if let Some(rel) = item.get("relate_goods").and_then(|x| x.as_array()) {
                    for g in rel {
                        let lv = g.get("level").and_then(|x| x.as_i64()).unwrap_or(0);
                        if lv == 0 {
                            continue;
                        }
                        if let (Some(q), Some(h)) = (
                            g.get("quality").and_then(|x| x.as_str()),
                            g.get("hash").and_then(|x| x.as_str()),
                        ) {
                            q_hash_map
                                .entry(q.to_string())
                                .or_insert_with(|| h.to_string());
                        }
                    }
                }
            }
        }

        for &q in fallback_qualities {
            let h = q_hash_map
                .get(q)
                .map(String::as_str)
                .unwrap_or(hash);
            if let Some(mut res) = self
                .fetch_song_url_once(h, q, album_id, album_audio_id, false)
                .await?
            {
                res.mixsongid = mixsongid;
                return Ok(res);
            }
        }

        // 最后尝试试听片段兜底
        if let Some(mut res) = self
            .fetch_song_url_once(hash, "128", album_id, album_audio_id, true)
            .await?
        {
            res.mixsongid = mixsongid;
            return Ok(res);
        }

        Err(KugouError::NoPlayableUrl)
    }

    /// 优先获取并解码 KRC 逐字歌词，若无则回退 LRC（并自动插值字时间轴）
    pub async fn fetch_lyrics(&self, keywords: &str, hash: &str) -> Result<Vec<LyricLine>, KugouError> {
        let search_spec = RequestSpec::get("/search")
            .base_url("https://lyrics.kugou.com")
            .param("ver", 1)
            .param("man", "yes")
            .param("client", "pc")
            .param("keyword", keywords)
            .param("hash", hash.to_lowercase());
        let s_val = self.send_json(search_spec).await?;
        let Some(cand) = s_val.pointer("/candidates/0") else {
            return Ok(Vec::new());
        };
        let id = cand.get("id").and_then(|x| x.as_str()).unwrap_or("");
        let accesskey = cand.get("accesskey").and_then(|x| x.as_str()).unwrap_or("");
        if id.is_empty() || accesskey.is_empty() {
            return Ok(Vec::new());
        }

        // 1) 优先 KRC 逐字时间轴歌词
        let krc_spec = RequestSpec::get("/download")
            .base_url("https://lyrics.kugou.com")
            .param("ver", 1)
            .param("client", "android")
            .param("id", id)
            .param("accesskey", accesskey)
            .param("fmt", "krc")
            .param("charset", "utf8");
        if let Ok(k_val) = self.send_json(krc_spec).await {
            let b64 = k_val.get("content").and_then(|x| x.as_str()).unwrap_or("");
            let ctype = k_val.get("contenttype").and_then(|x| x.as_i64()).unwrap_or(0);
            if !b64.is_empty() && ctype == 0 {
                if let Ok(krc_text) = decode_krc(b64) {
                    let lines = parse_krc(&krc_text);
                    if !lines.is_empty() {
                        return Ok(lines);
                    }
                }
            }
        }

        // 2) 回退标准 LRC（按字符均匀插值生成逐字扫光）
        let dl_spec = RequestSpec::get("/download")
            .base_url("https://lyrics.kugou.com")
            .param("ver", 1)
            .param("client", "pc")
            .param("id", id)
            .param("accesskey", accesskey)
            .param("fmt", "lrc")
            .param("charset", "utf8");
        let l_val = self.send_json(dl_spec).await?;
        let b64 = l_val.get("content").and_then(|x| x.as_str()).unwrap_or("");
        if b64.is_empty() {
            return Ok(Vec::new());
        }
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        let raw = B64.decode(b64.trim()).unwrap_or_default();
        let text = String::from_utf8_lossy(&raw);
        Ok(parse_lrc(&text))
    }
}

pub fn parse_search_song(v: Value) -> Option<SongItem> {
    let hash = v
        .get("FileHash")
        .or_else(|| v.get("hash"))
        .or_else(|| v.pointer("/deprecated/hash"))
        .or_else(|| v.pointer("/audio_info/hash"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())?
        .to_string();
    let cover = normalize_kugou_img_url(
        v.get("Image")
            .or_else(|| v.get("image"))
            .or_else(|| v.get("sizable_cover"))
            .or_else(|| v.get("album_sizable_cover"))
            .or_else(|| v.get("cover"))
            .or_else(|| v.pointer("/trans_param/union_cover"))
            .or_else(|| v.pointer("/album_info/sizable_cover"))
            .and_then(|x| x.as_str())
            .unwrap_or(""),
    );
    let dur_raw = v
        .get("Duration")
        .or_else(|| v.get("duration"))
        .or_else(|| v.get("timelen"))
        .or_else(|| v.get("timelength"))
        .or_else(|| v.get("time_length"))
        .or_else(|| v.pointer("/deprecated/duration"))
        .or_else(|| v.pointer("/audio_info/duration"))
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);
    let duration_ms = if dur_raw > 0 && dur_raw < 10_000 { dur_raw * 1000 } else { dur_raw };
    let raw_name = v
        .get("SongName")
        .or_else(|| v.get("songname"))
        .or_else(|| v.get("ori_audio_name"))
        .or_else(|| v.get("FileName"))
        .or_else(|| v.get("filename"))
        .or_else(|| v.get("name"))
        .and_then(|x| x.as_str())
        .unwrap_or("未知歌曲");
    let raw_singer = v
        .get("SingerName")
        .or_else(|| v.get("singername"))
        .or_else(|| v.get("author_name"))
        .or_else(|| v.get("show_author_name"))
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let (name, singer) = if !raw_singer.is_empty() {
        (raw_name.to_string(), raw_singer.to_string())
    } else if let Some((s, n)) = raw_name.split_once(" - ") {
        (n.to_string(), s.to_string())
    } else {
        (raw_name.to_string(), "未知歌手".to_string())
    };
    let singer_id = v
        .pointer("/Singers/0/id")
        .or_else(|| v.pointer("/singerinfo/0/id"))
        .or_else(|| v.pointer("/authors/0/base/author_id"))
        .or_else(|| v.pointer("/authors/0/author_id"))
        .or_else(|| v.get("author_id"))
        .or_else(|| v.get("SingerId"))
        .or_else(|| v.get("singerid"))
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);
    Some(SongItem {
        hash,
        name,
        singer,
        singer_id,
        album_name: v
            .get("AlbumName")
            .or_else(|| v.get("album_name"))
            .or_else(|| v.pointer("/album_info/album_name"))
            .or_else(|| v.pointer("/albuminfo/name"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        album_id: v
            .get("AlbumID")
            .or_else(|| v.get("album_id"))
            .and_then(|x| x.as_str().and_then(|s| s.parse().ok()).or_else(|| x.as_u64()))
            .unwrap_or(0),
        album_audio_id: v
            .get("MixSongID")
            .or_else(|| v.get("mixsongid"))
            .or_else(|| v.get("album_audio_id"))
            .or_else(|| v.get("Audioid"))
            .or_else(|| v.get("audio_id"))
            .and_then(|x| x.as_str().and_then(|s| s.parse().ok()).or_else(|| x.as_u64()))
            .unwrap_or(0),
        cover,
        duration_ms,
        privilege: v
            .get("Privilege")
            .or_else(|| v.get("privilege"))
            .or_else(|| v.get("media_privilege"))
            .or_else(|| v.get("privilege_128"))
            .and_then(|x| x.as_i64())
            .unwrap_or(0),
        pay_type: v
            .get("PayType")
            .or_else(|| v.get("pay_type"))
            .or_else(|| v.get("media_pay_type"))
            .or_else(|| v.pointer("/deprecated/pay_type"))
            .and_then(|x| x.as_i64())
            .unwrap_or(0),
        hq_hash: v
            .get("HQFileHash")
            .or_else(|| v.get("hash_320"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        sq_hash: v
            .get("SQFileHash")
            .or_else(|| v.get("hash_flac"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        mv_hash: v
            .get("MvHash")
            .or_else(|| v.get("mv_hash"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        fileid: v.get("fileid").and_then(|x| x.as_u64()),
    })
}

/// 解析酷狗 KRC 逐字歌词格式：
/// `[line_start_ms,line_dur_ms]<offset_ms,dur_ms,0>字<offset_ms,dur_ms,0>词...`
pub fn parse_krc(krc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in krc.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if !line.starts_with('[') {
            continue;
        }
        let Some(end_bracket) = line.find(']') else {
            continue;
        };
        let head = &line[1..end_bracket];
        let Some((s_str, d_str)) = head.split_once(',') else {
            continue;
        };
        let (Ok(line_start), Ok(line_dur)) = (s_str.parse::<u64>(), d_str.parse::<u64>()) else {
            continue;
        };
        let body = &line[end_bracket + 1..];
        let mut words = Vec::new();
        let mut full_text = String::new();
        let mut rest = body;
        while let Some(lt) = rest.find('<') {
            let after_lt = &rest[lt + 1..];
            let Some(gt) = after_lt.find('>') else {
                break;
            };
            let meta = &after_lt[..gt];
            let text_part = &after_lt[gt + 1..];
            let next_lt = text_part.find('<').unwrap_or(text_part.len());
            let token = &text_part[..next_lt];
            rest = &text_part[next_lt..];

            let mut parts = meta.split(',');
            let offset = parts.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
            let dur = parts.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
            if !token.is_empty() {
                full_text.push_str(token);
                words.push(LyricWord {
                    start_ms: line_start + offset,
                    duration_ms: dur.max(1),
                    text: token.to_string(),
                });
            }
        }
        let clean = full_text.trim();
        if clean.is_empty() {
            continue;
        }
        lines.push(LyricLine {
            time_ms: line_start,
            duration_ms: line_dur,
            text: clean.to_string(),
            words,
        });
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in lrc.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if !line.starts_with('[') {
            continue;
        }
        let Some(end_bracket) = line.find(']') else {
            continue;
        };
        let ts = &line[1..end_bracket];
        let text = line[end_bracket + 1..].trim();
        if text.is_empty() {
            continue;
        }
        if let Some((m, s)) = ts.split_once(':') {
            if let (Ok(min), Ok(sec)) = (m.parse::<u64>(), s.parse::<f64>()) {
                let time_ms = min * 60_000 + (sec * 1000.0) as u64;
                lines.push(LyricLine {
                    time_ms,
                    duration_ms: 0,
                    text: text.to_string(),
                    words: Vec::new(),
                });
            }
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    // 为 LRC 行按下一行起始时间均匀插值字时间轴
    let len = lines.len();
    for i in 0..len {
        let start = lines[i].time_ms;
        let dur = if i + 1 < len {
            lines[i + 1].time_ms.saturating_sub(start).clamp(600, 10_000)
        } else {
            4_000
        };
        lines[i].duration_ms = dur;
        let chars: Vec<char> = lines[i].text.chars().collect();
        if !chars.is_empty() {
            let per = (dur as f64 / chars.len() as f64).max(40.0);
            lines[i].words = chars
                .into_iter()
                .enumerate()
                .map(|(idx, ch)| LyricWord {
                    start_ms: start + (idx as f64 * per) as u64,
                    duration_ms: per as u64,
                    text: ch.to_string(),
                })
                .collect();
        }
    }
    lines
}
