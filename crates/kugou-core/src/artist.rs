use serde_json::{json, Value};

use crate::client::{extract_error_code, normalize_kugou_img_url, KugouClient, KugouError, RequestSpec};
use crate::config::{LITE_APPID, LITE_CLIENTVER};
use crate::crypto::{login_aes_encrypt, rsa_encrypt_pkcs1_hex, rsa_raw_zero_padded_hex};
use crate::sign::sign_params_key;
use crate::song::parse_search_song;
use crate::types::{AlbumSummary, ArtistSummary, SongItem};

fn val_to_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn check_ok(val: &Value, op: &str) -> Result<(), KugouError> {
    let status = val.get("status").and_then(|x| x.as_i64()).unwrap_or(1);
    if status == 0 {
        let code = extract_error_code(val).unwrap_or(-1);
        let msg = val
            .get("error")
            .or_else(|| val.get("errmsg"))
            .or_else(|| val.get("msg"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        return Err(KugouError::Api {
            code,
            message: if msg.is_empty() {
                format!("{op} failed: {val}")
            } else {
                msg
            },
        });
    }
    Ok(())
}

impl KugouClient {
    /// 搜索歌手（严格对齐 KuGouMusicApi/module/search.js type=author）
    pub async fn search_artists(
        &self,
        keywords: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<ArtistSummary>, KugouError> {
        let spec = RequestSpec::get("/v1/search/author")
            .x_router("complexsearch.kugou.com")
            .param("albumhide", 0)
            .param("iscorrection", 1)
            .param("keyword", keywords)
            .param("nocollect", 0)
            .param("page", page.max(1))
            .param("pagesize", pagesize.clamp(1, 30))
            .param("platform", "AndroidFilter");
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/lists")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|a| {
                let author_id = val_to_u64(a.get("AuthorId").or_else(|| a.get("author_id")));
                if author_id == 0 {
                    return None;
                }
                let author_name = a
                    .get("AuthorName")
                    .or_else(|| a.get("author_name"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("未知歌手")
                    .to_string();
                let avatar = normalize_kugou_img_url(
                    a.get("Avatar")
                        .or_else(|| a.get("sizable_avatar"))
                        .or_else(|| a.get("avatar"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                Some(ArtistSummary {
                    author_id,
                    author_name,
                    avatar,
                    song_count: val_to_u64(a.get("AudioCount").or_else(|| a.get("song_count"))),
                    album_count: val_to_u64(a.get("AlbumCount").or_else(|| a.get("album_count"))),
                    fans_count: val_to_u64(a.get("FansNum").or_else(|| a.get("fansnums"))),
                    intro: a
                        .get("Intro")
                        .or_else(|| a.get("intro"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    is_followed: false,
                })
            })
            .collect())
    }

    /// 获取歌手详情（严格对齐 KuGouMusicApi/module/artist_detail.js）
    pub async fn artist_detail(&self, author_id: u64) -> Result<ArtistSummary, KugouError> {
        let spec = RequestSpec::post("/kmr/v3/author")
            .x_router("openapi.kugou.com")
            .header("kg-tid", "36")
            .body_json(json!({ "author_id": author_id }));
        let val = self.send_json(spec).await?;
        let d = val.get("data").unwrap_or(&val);
        let name = d
            .get("author_name")
            .or_else(|| d.get("singername"))
            .and_then(|x| x.as_str())
            .unwrap_or("未知歌手")
            .to_string();
        let avatar = normalize_kugou_img_url(
            d.get("sizable_avatar")
                .or_else(|| d.get("avatar"))
                .and_then(|x| x.as_str())
                .unwrap_or(""),
        );
        let intro = d
            .get("long_intro")
            .and_then(|x| x.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("content"))
            .and_then(|x| x.as_str())
            .or_else(|| d.get("intro").and_then(|x| x.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();
        Ok(ArtistSummary {
            author_id: val_to_u64(d.get("author_id")).max(author_id),
            author_name: name,
            avatar,
            song_count: val_to_u64(d.get("song_count")),
            album_count: val_to_u64(d.get("album_count")),
            fans_count: val_to_u64(d.get("fansnums").or_else(|| d.get("fans_count"))),
            intro,
            is_followed: d
                .get("is_follow")
                .or_else(|| d.get("is_followed"))
                .and_then(|x| x.as_i64())
                .map(|n| n == 1)
                .unwrap_or(false),
        })
    }

    /// 获取歌手单曲（严格对齐 KuGouMusicApi/module/artist_audios.js）
    /// sort: "hot" -> 1, "new" -> 2
    pub async fn artist_audios(
        &self,
        author_id: u64,
        sort: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let now = Self::unix_secs();
        let sort_code = if sort == "new" { 2 } else { 1 };
        let spec = RequestSpec::post("/kmr/v1/audio_group/author")
            .base_url("https://openapi.kugou.com")
            .x_router("openapi.kugou.com")
            .header("kg-tid", "220")
            .body_json(json!({
                "appid": LITE_APPID,
                "clientver": LITE_CLIENTVER,
                "mid": self.device.mid,
                "clienttime": now,
                "key": sign_params_key(&now.to_string()),
                "author_id": author_id,
                "pagesize": pagesize.clamp(1, 50),
                "page": page.max(1),
                "sort": sort_code,
                "area_code": "all"
            }));
        let val = self.send_json(spec).await?;
        let arr = val
            .get("data")
            .and_then(|x| x.as_array())
            .or_else(|| val.pointer("/data/lists").and_then(|x| x.as_array()))
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|item| {
                // artist_audios 的项常见字段：hash, audio_name, author_name, album_name, album_id, album_audio_id, timelength, sizable_cover
                let mut s = parse_search_song(item.clone())?;
                if s.name == "未知歌曲" {
                    if let Some(an) = item.get("audio_name").and_then(|x| x.as_str()) {
                        s.name = an.to_string();
                    }
                }
                if s.singer_id == 0 {
                    s.singer_id = author_id;
                }
                Some(s)
            })
            .collect())
    }

    /// 获取歌手专辑（严格对齐 KuGouMusicApi/module/artist_albums.js）
    /// sort: "hot" -> 3, "new" -> 1
    pub async fn artist_albums(
        &self,
        author_id: u64,
        sort: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<AlbumSummary>, KugouError> {
        let sort_code = if sort == "hot" { 3 } else { 1 };
        let spec = RequestSpec::post("/kmr/v1/author/albums")
            .x_router("openapi.kugou.com")
            .header("kg-tid", "36")
            .body_json(json!({
                "author_id": author_id,
                "pagesize": pagesize.clamp(1, 50),
                "page": page.max(1),
                "sort": sort_code,
                "category": 1,
                "area_code": "all"
            }));
        let val = self.send_json(spec).await?;
        let arr = val
            .get("data")
            .and_then(|x| x.as_array())
            .or_else(|| val.pointer("/data/lists").and_then(|x| x.as_array()))
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|a| {
                let album_id = val_to_u64(a.get("album_id").or_else(|| a.get("albumid")));
                if album_id == 0 {
                    return None;
                }
                let cover = normalize_kugou_img_url(
                    a.get("sizable_cover")
                        .or_else(|| a.get("imgurl"))
                        .or_else(|| a.get("cover"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                Some(AlbumSummary {
                    album_id,
                    album_name: a
                        .get("album_name")
                        .or_else(|| a.get("albumname"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("未知专辑")
                        .to_string(),
                    singer: a
                        .get("author_name")
                        .or_else(|| a.get("singername"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    cover,
                    publish_date: a
                        .get("publish_date")
                        .or_else(|| a.get("publishtime"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    song_count: val_to_u64(a.get("song_count").or_else(|| a.get("songcount"))),
                    intro: a
                        .get("intro")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect())
    }

    /// 关注 / 取消关注歌手（对齐 artist_follow.js / artist_unfollow.js）
    pub async fn artist_set_follow(&self, author_id: u64, follow: bool) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let (seed, enc_hex) = login_aes_encrypt(&serde_json::to_string(&json!({
            "singerid": author_id,
            "token": self.auth.token
        }))?)?;
        let p_hex = rsa_encrypt_pkcs1_hex(&serde_json::to_string(&json!({
            "clienttime": now,
            "key": seed
        }))?)?;
        let path = if follow {
            "/followservice/v3/follow_singer"
        } else {
            "/followservice/v3/unfollow_singer"
        };
        let spec = RequestSpec::post(path)
            .param("clienttime", now)
            .body_json(json!({
                "plat": 0,
                "userid": self.auth.userid,
                "singerid": author_id,
                "source": 7,
                "p": p_hex,
                "params": enc_hex
            }));
        let val = self.send_json(spec).await?;
        check_ok(&val, if follow { "artist_follow" } else { "artist_unfollow" })?;
        Ok(val)
    }

    /// 获取已关注的歌手列表（对齐 KuGouMusicApi/module/user_follow.js）
    pub async fn user_followed_artists(&self) -> Result<Vec<ArtistSummary>, KugouError> {
        if !self.auth.is_authenticated() {
            return Ok(Vec::new());
        }
        let now = Self::unix_secs();
        let p_hex = rsa_raw_zero_padded_hex(&serde_json::to_string(&json!({
            "clienttime": now,
            "token": self.auth.token
        }))?)?
        .to_uppercase();
        let spec = RequestSpec::post("/v4/follow_list")
            .x_router("relationuser.kugou.com")
            .param("plat", 1)
            .body_json(json!({
                "merge": 2,
                "need_iden_type": 1,
                "ext_params": "k_pic,jumptype,singerid,score",
                "userid": self.auth.userid.to_string(),
                "type": 0,
                "id_type": 0,
                "p": p_hex
            }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/lists")
            .or_else(|| val.pointer("/data/list"))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|a| {
                let author_id = val_to_u64(
                    a.get("singerid")
                        .or_else(|| a.get("author_id"))
                        .or_else(|| a.get("userid")),
                );
                if author_id == 0 {
                    return None;
                }
                let avatar = normalize_kugou_img_url(
                    a.get("pic")
                        .or_else(|| a.get("k_pic"))
                        .or_else(|| a.get("avatar"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                Some(ArtistSummary {
                    author_id,
                    author_name: a
                        .get("nickname")
                        .or_else(|| a.get("author_name"))
                        .or_else(|| a.get("singername"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("已关注歌手")
                        .to_string(),
                    avatar,
                    song_count: 0,
                    album_count: 0,
                    fans_count: 0,
                    intro: a
                        .get("source")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    is_followed: true,
                })
            })
            .collect())
    }

    /// 获取关注歌手的新歌动态（对齐 KuGouMusicApi/module/artist_follow_newsongs.js）
    pub async fn artist_follow_newsongs(
        &self,
        last_album_id: u64,
        pagesize: u32,
        opt_sort: u32,
    ) -> Result<Value, KugouError> {
        let sort_val = if opt_sort == 2 { 2 } else { 1 };
        let spec = RequestSpec::post("/feed/v1/follow/newsong_album_list")
            .param("last_album_id", last_album_id)
            .param("page_size", pagesize.clamp(1, 50))
            .param("opt_sort", sort_val)
            .body_json(json!({ "last_album_id": last_album_id }));
        let val = self.send_json(spec).await?;
        let raw_list = val
            .pointer("/data/list")
            .or_else(|| val.pointer("/data/lists"))
            .or_else(|| val.get("data"))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();

        let mut songs: Vec<SongItem> = Vec::new();
        let mut next_last_album_id = last_album_id;
        for entry in raw_list {
            let aid = val_to_u64(entry.get("album_id").or_else(|| entry.get("albumid")));
            if aid > 0 {
                next_last_album_id = aid;
            }
            let cover = normalize_kugou_img_url(
                entry
                    .get("img")
                    .or_else(|| entry.get("sizable_cover"))
                    .or_else(|| entry.get("cover"))
                    .and_then(|x| x.as_str())
                    .unwrap_or(""),
            );
            let album_name = entry
                .get("album_name")
                .or_else(|| entry.get("title"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let author_name = entry
                .get("singer_name")
                .or_else(|| entry.get("author_name"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let author_id = val_to_u64(entry.get("singer_id").or_else(|| entry.get("author_id")));

            if let Some(sub) = entry
                .get("audio_list")
                .or_else(|| entry.get("song_list"))
                .or_else(|| entry.get("songs"))
                .and_then(|x| x.as_array())
            {
                for item in sub {
                    if let Some(mut s) = parse_search_song(item.clone()) {
                        if s.cover.is_empty() {
                            s.cover = cover.clone();
                        }
                        if s.album_name.is_empty() {
                            s.album_name = album_name.clone();
                        }
                        if s.album_id == 0 {
                            s.album_id = aid;
                        }
                        if s.singer == "未知歌手" && !author_name.is_empty() {
                            s.singer = author_name.clone();
                        }
                        if s.singer_id == 0 {
                            s.singer_id = author_id;
                        }
                        songs.push(s);
                    }
                }
            } else if let Some(mut s) = parse_search_song(entry.clone()) {
                if s.cover.is_empty() {
                    s.cover = cover;
                }
                if s.album_name.is_empty() {
                    s.album_name = album_name;
                }
                if s.album_id == 0 {
                    s.album_id = aid;
                }
                if s.singer_id == 0 {
                    s.singer_id = author_id;
                }
                songs.push(s);
            }
        }
        Ok(json!({
            "songs": songs,
            "last_album_id": next_last_album_id,
            "has_more": val.pointer("/data/has_more").and_then(|x| x.as_i64()).unwrap_or(0) == 1
        }))
    }
}
