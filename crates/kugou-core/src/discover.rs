use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::client::{normalize_kugou_img_url, KugouClient, KugouError, RequestSpec, SignKind};
use crate::config::{LITE_APPID, LITE_CLIENTVER};
use crate::crypto::md5_hex;
use crate::sign::sign_params_key;
use crate::song::parse_search_song;
use crate::types::{CommentItem, HotSearchItem, PlaylistSummary, RankSummary, SongClimax, SongItem};

fn val_to_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

impl KugouClient {
    /// 每日推荐（严格对齐 KuGouMusicApi/module/everyday_recommend.js）
    pub async fn everyday_recommend(&self) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/everyday_song_recommend")
            .x_router("everydayrec.service.kugou.com")
            .param("platform", "ios");
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/song_list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 每日推荐加载更多（严格对齐 KuGouMusicApi/module/everyday_more.js -> /everyday/api/v1/more）
    pub async fn everyday_more(&self) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/everyday/api/v1/more")
            .x_router("everydayrec.service.kugou.com")
            .body_json(json!({ "platform": "ios" }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/song_list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 每日风格推荐（严格对齐 KuGouMusicApi/module/everyday_style_recommend.js）
    pub async fn everyday_style_recommend(&self) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/everydayrec.service/everyday_style_recommend")
            .param("tagids", "")
            .body_json(json!({}));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/song_list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 私人 FM / 红心 Radio（严格对齐 KuGouMusicApi/module/personal_fm.js）
    pub async fn personal_fm(&self) -> Result<Vec<SongItem>, KugouError> {
        let now_ms = Self::unix_millis();
        let mut body = json!({
            "appid": LITE_APPID,
            "clienttime": now_ms,
            "mid": self.device.mid,
            "action": "play",
            "recommend_source_locked": 0,
            "song_pool_id": 0,
            "callerid": 0,
            "m_type": 1,
            "platform": "ios",
            "area_code": 1,
            "remain_songcnt": 0,
            "clientver": LITE_CLIENTVER,
            "is_overplay": 0,
            "mode": "normal",
            "fakem": "ca981cfc583a4c37f28d2d49000013c16a0a",
            "key": sign_params_key(&now_ms.to_string()),
        });
        if self.auth.userid > 0 {
            body["userid"] = json!(self.auth.userid);
            body["kguid"] = json!(self.auth.userid);
        }
        if !self.auth.token.is_empty() {
            body["token"] = json!(self.auth.token);
        }
        if self.auth.vip_type > 0 {
            body["vip_type"] = json!(self.auth.vip_type);
        }

        let spec = RequestSpec::post("/v2/personal_recommend")
            .x_router("persnfm.service.kugou.com")
            .body_json(body);
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/song_list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 云端听歌历史（严格对齐 KuGouMusicApi/module/user_history.js）
    pub async fn user_history_songs(&self) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/playhistory/v1/get_songs").body_json(json!({
            "token": self.auth.token,
            "userid": self.auth.userid,
            "source_classify": "app",
            "to_subdivide_sr": 1
        }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/songs")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|item| {
                let info = item.get("info").cloned().unwrap_or(item);
                parse_search_song(info)
            })
            .collect())
    }

    /// 推荐歌单（严格对齐 KuGouMusicApi/module/top_playlist.js）
    /// category_id: 0=推荐, 11292=Hi-Res
    pub async fn top_playlists(
        &self,
        category_id: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<PlaylistSummary>, KugouError> {
        let now = Self::unix_secs();
        let spec = RequestSpec::post("/v2/special_recommend")
            .x_router("specialrec.service.kugou.com")
            .body_json(json!({
                "appid": LITE_APPID,
                "mid": self.device.mid,
                "clientver": LITE_CLIENTVER,
                "platform": "android",
                "clienttime": now.to_string(),
                "userid": self.auth.userid,
                "module_id": 1,
                "page": page.max(1),
                "pagesize": pagesize.clamp(1, 50),
                "key": sign_params_key(&now.to_string()),
                "special_recommend": {
                    "withtag": 1,
                    "withsong": 1,
                    "sort": 1,
                    "ugc": 1,
                    "is_selected": 0,
                    "withrecommend": 1,
                    "area_code": 1,
                    "categoryid": category_id
                },
                "req_multi": 1,
                "retrun_min": 5,
                "return_special_falg": 1
            }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/special_list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|p| {
                let gid = p
                    .get("global_collection_id")
                    .and_then(|x| x.as_str())?
                    .to_string();
                let cover = normalize_kugou_img_url(
                    p.get("flexible_cover")
                        .or_else(|| p.get("imgurl"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                Some(PlaylistSummary {
                    listid: val_to_u64(p.get("specialid")),
                    global_collection_id: gid,
                    name: p
                        .get("specialname")
                        .and_then(|x| x.as_str())
                        .unwrap_or("精选歌单")
                        .to_string(),
                    cover,
                    count: val_to_u64(p.get("songcount")),
                    list_create_userid: val_to_u64(p.get("suid")),
                    is_mine: false,
                    intro: p
                        .get("intro")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    tags: String::new(),
                    total_ver: 0,
                    list_ver: 0,
                    sort: 0,
                })
            })
            .collect())
    }

    /// 排行榜列表（严格对齐 KuGouMusicApi/module/rank_list.js）
    pub async fn rank_list(&self) -> Result<Vec<RankSummary>, KugouError> {
        let spec = RequestSpec::get("/ocean/v6/rank/list")
            .param("plat", 2)
            .param("withsong", 1)
            .param("parentid", 0);
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/info")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|r| {
                let rankid = val_to_u64(r.get("rankid"));
                if rankid == 0 {
                    return None;
                }
                let cover = normalize_kugou_img_url(
                    r.get("imgurl")
                        .or_else(|| r.get("album_img_9"))
                        .or_else(|| r.get("banner_9"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                Some(RankSummary {
                    rankid,
                    rankname: r
                        .get("rankname")
                        .and_then(|x| x.as_str())
                        .unwrap_or("热榜")
                        .to_string(),
                    cover,
                    update_frequency: r
                        .get("update_frequency")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect())
    }

    /// 排行榜歌曲列表（严格对齐 KuGouMusicApi/module/rank_audio.js）
    pub async fn rank_audio(
        &self,
        rankid: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/openapi/kmr/v2/rank/audio")
            .header("kg-tid", "369")
            .body_json(json!({
                "show_portrait_mv": 1,
                "show_type_total": 1,
                "filter_original_remarks": 1,
                "area_code": 1,
                "pagesize": pagesize.clamp(1, 100),
                "rank_cid": 0,
                "type": 1,
                "page": page.max(1),
                "rank_id": rankid
            }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/songlist")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 新歌速递（严格对齐 KuGouMusicApi/module/top_song.js）
    /// tab: all=0, chinese=21608, eu=28, korea=24045, japan=24047
    pub async fn top_songs(
        &self,
        tab: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let rank_id: u64 = match tab {
            "chinese" | "华语" => 21608,
            "eu" | "欧美" => 28,
            "korea" | "韩国" => 24045,
            "japan" | "日本" => 24047,
            _ => 0,
        };
        let spec = RequestSpec::post("/musicadservice/container/v1/newsong_publish").body_json(
            json!({
                "show_video": 1,
                "filter_original_remarks": 1,
                "user_id": self.auth.userid,
                "page": page.max(1),
                "pagesize": pagesize.clamp(1, 100),
                "rank_id": rank_id,
                "area_code": "1"
            }),
        );
        let val = self.send_json(spec).await?;
        let arr = val
            .get("data")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 热搜榜（严格对齐 KuGouMusicApi/module/search_hot.js）
    pub async fn search_hot(&self) -> Result<Vec<HotSearchItem>, KugouError> {
        let spec = RequestSpec::get("/api/v3/search/hot_tab")
            .x_router("msearch.kugou.com")
            .param("navid", 1)
            .param("plat", 2);
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/list/0/keywords")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|k| {
                let keyword = k.get("keyword").and_then(|x| x.as_str())?.to_string();
                let reason = k
                    .get("reason")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                Some(HotSearchItem { keyword, reason })
            })
            .collect())
    }

    /// 搜索建议（严格对齐 KuGouMusicApi/module/search_suggest.js）
    pub async fn search_suggest(&self, keywords: &str) -> Result<Vec<String>, KugouError> {
        let spec = RequestSpec::get("/v2/getSearchTip")
            .x_router("searchtip.kugou.com")
            .param("keyword", keywords)
            .param("AlbumTipCount", 6)
            .param("CorrectTipCount", 6)
            .param("MVTipCount", 4)
            .param("MusicTipCount", 10)
            .param("radiotip", 1);
        let val = self.send_json(spec).await?;
        let mut out = Vec::new();
        if let Some(groups) = val.get("data").and_then(|x| x.as_array()) {
            for g in groups {
                if let Some(recs) = g.get("RecordDatas").and_then(|x| x.as_array()) {
                    for r in recs {
                        if let Some(h) = r.get("HintInfo").and_then(|x| x.as_str()) {
                            if !h.is_empty() && !out.iter().any(|x| x == h) {
                                out.push(h.to_string());
                            }
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// 歌曲评论（严格对齐 KuGouMusicApi/module/comment_music.js）
    pub async fn song_comments(
        &self,
        mixsongid: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<CommentItem>, KugouError> {
        let spec = RequestSpec::post("/mcomment/v1/cmtlist")
            .param("ver", 6)
            .param("mixsongid", mixsongid)
            .param("need_show_image", 1)
            .param("p", page.max(1))
            .param("pagesize", pagesize.clamp(1, 50))
            .param("show_classify", 1)
            .param("show_hotword_list", 1)
            .param("extdata", "0")
            .param("code", "fc4be23b4e972707f36b8a828a93ba8a");
        let val = self.send_json(spec).await?;
        let arr = val
            .get("list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|c| {
                let content = c.get("content").and_then(|x| x.as_str())?.to_string();
                let id = c
                    .get("id")
                    .map(|x| x.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();
                let like_count = val_to_u64(c.pointer("/like/count").or_else(|| c.pointer("/like/likenum")));
                Some(CommentItem {
                    id,
                    user_id: val_to_u64(c.get("user_id")),
                    user_name: c
                        .get("user_name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("听友")
                        .to_string(),
                    user_pic: normalize_kugou_img_url(
                        c.get("user_pic").and_then(|x| x.as_str()).unwrap_or(""),
                    ),
                    content,
                    addtime: c
                        .get("addtime")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    like_count,
                    reply_num: val_to_u64(c.get("reply_num")),
                    special_id: c
                        .get("special_child_id")
                        .map(|x| x.to_string().trim_matches('"').to_string())
                        .unwrap_or_default(),
                    puser: String::new(),
                    pcontent: String::new(),
                })
            })
            .collect())
    }

    /// 专辑歌曲列表（严格对齐 KuGouMusicApi/module/album_songs.js）
    pub async fn album_songs(
        &self,
        album_id: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/v1/album_audio/lite")
            .x_router("openapi.kugou.com")
            .header("kg-tid", "255")
            .body_json(json!({
                "album_id": album_id,
                "is_buy": "",
                "page": page.max(1),
                "pagesize": pagesize.clamp(1, 100)
            }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/songs")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_search_song).collect())
    }

    /// 获取歌曲高潮/副歌片段位置（严格对齐 KuGouMusicApi/module/song_climax.js）
    pub async fn song_climax(&self, hash: &str) -> Result<Option<SongClimax>, KugouError> {
        if hash.trim().is_empty() {
            return Ok(None);
        }
        let data_param = serde_json::to_string(&json!([{ "hash": hash.trim() }]))?;
        let spec = RequestSpec::get("/v1/audio_climax/audio")
            .base_url("https://expendablekmrcdn.kugou.com")
            .param("data", data_param);
        let val = self.send_json(spec).await?;
        let first = val
            .get("data")
            .and_then(|x| x.as_array())
            .and_then(|a| a.first());
        let Some(item) = first else {
            return Ok(None);
        };
        let start_ms = val_to_u64(item.get("start_time"));
        let end_ms = val_to_u64(item.get("end_time"));
        let duration_ms = val_to_u64(item.get("timelength"));
        if end_ms > start_ms {
            Ok(Some(SongClimax {
                start_ms,
                end_ms,
                duration_ms: if duration_ms > 0 {
                    duration_ms
                } else {
                    end_ms - start_ms
                },
            }))
        } else {
            Ok(None)
        }
    }

    /// 获取相关版本/翻唱/现场/伴奏歌曲（严格对齐 KuGouMusicApi/module/audio_related.js）
    pub async fn audio_related(
        &self,
        album_audio_id: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        if album_audio_id == 0 {
            return Ok(Vec::new());
        }
        let mut params = BTreeMap::new();
        params.insert("album_audio_id".to_string(), album_audio_id.to_string());
        params.insert("appid".to_string(), "1005".to_string());
        params.insert("area_code".to_string(), "1".to_string());
        params.insert("clientver".to_string(), "12329".to_string());
        params.insert("page".to_string(), page.max(1).to_string());
        params.insert("pagesize".to_string(), pagesize.clamp(1, 50).to_string());
        params.insert("show_input".to_string(), "1".to_string());
        params.insert("show_type".to_string(), "0".to_string());
        params.insert("sort".to_string(), "1".to_string());
        params.insert("type".to_string(), "0".to_string());
        params.insert("version".to_string(), "1".to_string());

        const STD_SALT: &str = "OIlwieks28dk2k092lksi2UIkp";
        let mut sign_src = String::from(STD_SALT);
        for (k, v) in &params {
            sign_src.push_str(k);
            sign_src.push('=');
            sign_src.push_str(v);
        }
        sign_src.push_str(STD_SALT);
        let sig = md5_hex(&sign_src);

        let mut spec = RequestSpec::get("/v3/album_audio/related")
            .base_url("https://listkmrp3cdnretry.kugou.com")
            .clear_default_params()
            .sign(SignKind::None);
        for (k, v) in params {
            spec = spec.param(&k, v);
        }
        spec = spec.param("signature", sig);

        let val = self.send_json(spec).await?;
        let arr = val
            .get("data")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|item| {
                let hash = item
                    .pointer("/audio_info/hash")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty())?
                    .to_string();
                let name = item
                    .pointer("/base/songname")
                    .and_then(|x| x.as_str())
                    .unwrap_or("未知歌曲")
                    .to_string();
                let singer = item
                    .pointer("/base/author_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("未知歌手")
                    .to_string();
                let cover = normalize_kugou_img_url(
                    item.pointer("/album_info/sizable_cover")
                        .or_else(|| item.pointer("/authors/0/base/avatar"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                let duration_ms = val_to_u64(item.pointer("/audio_info/timelength"));
                let singer_id = val_to_u64(
                    item.pointer("/authors/0/base/author_id")
                        .or_else(|| item.pointer("/base/author_id")),
                );
                Some(SongItem {
                    hash,
                    name,
                    singer,
                    singer_id,
                    album_name: item
                        .pointer("/base/album_name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    album_id: val_to_u64(item.pointer("/base/album_id")),
                    album_audio_id: val_to_u64(item.pointer("/base/album_audio_id")),
                    cover,
                    duration_ms,
                    privilege: item
                        .pointer("/copyright/privilege")
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0),
                    pay_type: item
                        .pointer("/copyright/pay_type")
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0),
                    hq_hash: item
                        .pointer("/audio_info/hash_320")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    sq_hash: item
                        .pointer("/audio_info/hash_flac")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    mv_hash: String::new(),
                    fileid: None,
                })
            })
            .collect())
    }
}
