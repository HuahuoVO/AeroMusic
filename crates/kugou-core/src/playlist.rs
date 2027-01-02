use serde_json::{json, Value};

use crate::client::{
    extract_error_code, normalize_kugou_img_url, KugouClient, KugouError, RequestSpec, SignKind,
};
use crate::config::{LITE_APPID, LITE_CLIENTVER};
use crate::crypto::{playlist_aes_decrypt, playlist_aes_encrypt, rsa_encrypt_pkcs1_hex};
use crate::sign::sign_params_key;
use crate::types::{PlaylistSummary, PlaylistTag, SongItem};

fn val_to_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn check_api_ok(val: &Value, op: &str) -> Result<(), KugouError> {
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

fn strip_audio_ext(s: &str) -> &str {
    for ext in [".mp3", ".flac", ".m4a", ".wav", ".ogg", ".MP3", ".FLAC"] {
        if let Some(stripped) = s.strip_suffix(ext) {
            return stripped;
        }
    }
    s
}

fn parse_playlist_track(v: Value) -> Option<SongItem> {
    let hash = v
        .get("hash")
        .or_else(|| v.get("FileHash"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())?
        .to_string();
    let raw_full = v.get("name").and_then(|x| x.as_str()).unwrap_or("未知歌曲");
    let clean_full = strip_audio_ext(raw_full);
    let singer_from_info = v
        .pointer("/singerinfo/0/name")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let (singer, name) = if let Some((a, b)) = clean_full.split_once(" - ") {
        (a.trim().to_string(), b.trim().to_string())
    } else if !singer_from_info.is_empty() {
        (singer_from_info.to_string(), clean_full.trim().to_string())
    } else {
        ("未知歌手".to_string(), clean_full.trim().to_string())
    };
    let cover = normalize_kugou_img_url(
        v.get("cover")
            .or_else(|| v.get("sizable_cover"))
            .or_else(|| v.get("album_sizable_cover"))
            .or_else(|| v.pointer("/trans_param/union_cover"))
            .and_then(|x| x.as_str())
            .unwrap_or(""),
    );
    let dur_raw = val_to_u64(v.get("timelen").or_else(|| v.get("duration")));
    let duration_ms = if dur_raw > 0 && dur_raw < 10_000 {
        dur_raw * 1000
    } else {
        dur_raw
    };
    let singer_id = val_to_u64(
        v.pointer("/singerinfo/0/id")
            .or_else(|| v.pointer("/authors/0/base/author_id"))
            .or_else(|| v.get("author_id")),
    );
    Some(SongItem {
        hash,
        name,
        singer,
        singer_id,
        album_name: v
            .pointer("/albuminfo/name")
            .or_else(|| v.get("album_name"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        album_id: val_to_u64(v.get("album_id")),
        album_audio_id: val_to_u64(
            v.get("mixsongid")
                .or_else(|| v.get("add_mixsongid"))
                .or_else(|| v.get("album_audio_id")),
        ),
        cover,
        duration_ms,
        privilege: v
            .get("privilege")
            .or_else(|| v.get("media_privilege"))
            .and_then(|x| x.as_i64())
            .unwrap_or(0),
        pay_type: v
            .get("pay_type")
            .or_else(|| v.get("media_pay_type"))
            .and_then(|x| x.as_i64())
            .unwrap_or(0),
        hq_hash: String::new(),
        sq_hash: String::new(),
        mv_hash: v
            .get("mvhash")
            .or_else(|| v.get("mv_hash"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        fileid: v.get("fileid").and_then(|x| x.as_u64()),
    })
}

impl KugouClient {
    /// 获取用户全部歌单（严格对齐 KuGouMusicApi/module/user_playlist.js）
    /// 若返回 30227（部分新号/副号首次未初始化云歌单版本号），自动用 total_ver=0 重试一次
    pub async fn user_playlists(&self, pagesize: u32) -> Result<Vec<PlaylistSummary>, KugouError> {
        let mut last_err = None;
        for (total_ver, list_type) in [(979_u64, 2_u64), (0_u64, 2_u64), (0_u64, 0_u64)] {
            let spec = RequestSpec::post("/v7/get_all_list")
                .x_router("cloudlist.service.kugou.com")
                .param("plat", 1)
                .param("userid", self.auth.userid)
                .param("token", &self.auth.token)
                .body_json(json!({
                    "userid": self.auth.userid,
                    "token": self.auth.token,
                    "total_ver": total_ver,
                    "type": list_type,
                    "page": 1,
                    "pagesize": pagesize.clamp(1, 200)
                }));
            let val = self.send_json(spec).await?;
            match check_api_ok(&val, "user_playlists") {
                Ok(()) => {
                    let total_ver = val_to_u64(val.pointer("/data/total_ver"));
                    let arr = val
                        .pointer("/data/info")
                        .and_then(|x| x.as_array())
                        .cloned()
                        .unwrap_or_default();
                    return Ok(arr
                        .into_iter()
                        .map(|p| {
                            let creator = val_to_u64(p.get("list_create_userid"));
                            let is_mine = creator == 0 || creator == self.auth.userid;
                            PlaylistSummary {
                                listid: val_to_u64(p.get("listid")),
                                global_collection_id: p
                                    .get("global_collection_id")
                                    .or_else(|| p.get("list_create_gid"))
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                name: p
                                    .get("name")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("未命名歌单")
                                    .to_string(),
                                cover: normalize_kugou_img_url(
                                    p.get("pic").and_then(|x| x.as_str()).unwrap_or(""),
                                ),
                                count: val_to_u64(p.get("count")),
                                list_create_userid: creator,
                                is_mine,
                                intro: p
                                    .get("intro")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                tags: p
                                    .get("tags")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                total_ver,
                                list_ver: val_to_u64(p.get("list_ver")),
                                sort: val_to_u64(p.get("sort")),
                            }
                        })
                        .collect());
                }
                Err(KugouError::Api { code: 30227, message }) => {
                    last_err = Some(KugouError::Api { code: 30227, message });
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last_err.unwrap_or(KugouError::Api {
            code: 30227,
            message: format!("cloudlist /v7/get_all_list returned 30227 (uid={})", self.auth.userid),
        }))
    }

    /// 创建自建歌单（严格对齐 KuGouMusicApi/module/playlist_add.js）
    pub async fn create_playlist(&self, name: &str, is_private: bool) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let spec = RequestSpec::post("/cloudlist.service/v5/add_list")
            .param("last_time", now)
            .param("last_area", "gztx")
            .param("userid", self.auth.userid)
            .param("token", &self.auth.token)
            .body_json(json!({
                "userid": self.auth.userid,
                "token": self.auth.token,
                "total_ver": 0,
                "name": name,
                "type": 0,
                "source": 1,
                "is_pri": if is_private { 1 } else { 0 },
                "list_create_userid": self.auth.userid,
                "list_create_gid": "",
                "from_shupinmv": 0
            }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "create_playlist")?;
        Ok(val)
    }

    /// 收藏公开/推荐歌单（对应 KuGouMusicApi/module/playlist_add.js type=1）
    pub async fn collect_playlist(
        &self,
        name: &str,
        list_create_userid: u64,
        list_create_listid: u64,
        list_create_gid: &str,
    ) -> Result<Value, KugouError> {
        let spec = RequestSpec::post("/cloudlist.service/v5/add_list").body_json(json!({
            "userid": self.auth.userid,
            "token": self.auth.token,
            "total_ver": 0,
            "name": name,
            "type": 1,
            "source": 1,
            "is_pri": 0,
            "list_create_userid": list_create_userid,
            "list_create_listid": list_create_listid,
            "list_create_gid": list_create_gid,
            "from_shupinmv": 0
        }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "collect_playlist")?;
        Ok(val)
    }

    /// 向歌单添加歌曲（对应 /playlist/tracks/add）
    pub async fn add_tracks_to_playlist(
        &self,
        listid: u64,
        songs: &[SongItem],
    ) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let data: Vec<Value> = songs
            .iter()
            .map(|s| {
                json!({
                    "number": 1,
                    "name": format!("{} - {}", s.singer, s.name).replace(',', ""),
                    "hash": s.hash,
                    "size": 0,
                    "sort": 0,
                    "timelen": s.duration_ms,
                    "bitrate": 0,
                    "album_id": s.album_id,
                    "mixsongid": s.album_audio_id
                })
            })
            .collect();

        let spec = RequestSpec::post("/cloudlist.service/v6/add_song")
            .param("last_time", now)
            .param("last_area", "gztx")
            .param("userid", self.auth.userid)
            .param("token", &self.auth.token)
            .body_json(json!({
                "userid": self.auth.userid,
                "token": self.auth.token,
                "listid": listid,
                "list_ver": 0,
                "type": 0,
                "slow_upload": 1,
                "scene": "false;null",
                "data": data
            }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "add_tracks_to_playlist")?;
        Ok(val)
    }

    /// 从歌单移除歌曲（对应 /playlist/tracks/del）
    pub async fn remove_tracks_from_playlist(
        &self,
        listid: u64,
        fileids: &[u64],
    ) -> Result<Value, KugouError> {
        let data: Vec<Value> = fileids.iter().map(|id| json!({ "fileid": id })).collect();
        let spec = RequestSpec::post("/v4/delete_songs")
            .x_router("cloudlist.service.kugou.com")
            .body_json(json!({
                "listid": listid,
                "userid": self.auth.userid,
                "data": data,
                "type": 0,
                "token": self.auth.token,
                "list_ver": 0
            }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "remove_tracks_from_playlist")?;
        Ok(val)
    }

    /// 删除/取消收藏歌单（对应 /playlist/del，AES + RSA 加密协议）
    pub async fn delete_playlist(&self, listid: u64) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let payload = json!({
            "listid": listid,
            "total_ver": 0,
            "type": 1
        });
        let (aes_seed, enc_b64) = playlist_aes_encrypt(&serde_json::to_string(&payload)?)?;
        let p_hex = rsa_encrypt_pkcs1_hex(&serde_json::to_string(&json!({
            "aes": aes_seed,
            "uid": self.auth.userid,
            "token": self.auth.token,
        }))?)?
        .to_uppercase();

        let spec = RequestSpec::post("/v2/delete_list")
            .x_router("cloudlist.service.kugou.com")
            .param("clienttime", now)
            .param("key", sign_params_key(&now.to_string()))
            .param("last_area", "gztx")
            .param("last_time", now)
            .param("p", p_hex)
            .body_raw(enc_b64, "text/plain");

        let bytes = self.send_bytes(spec).await?;
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        let text = match playlist_aes_decrypt(&B64.encode(&bytes), &aes_seed) {
            Ok(dec) => dec,
            Err(_) => String::from_utf8_lossy(&bytes).into_owned(),
        };
        let val: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
        check_api_ok(&val, "delete_playlist")?;
        Ok(val)
    }

    /// 云歌单最新版接口（对应 KuGouMusicApi/module/playlist_track_all_new.js -> /v4/get_list_all_file_v3）
    /// 自建/隐私/刚添加歌曲的个人歌单优先走此接口，响应实时且完整
    pub async fn playlist_tracks_v3(
        &self,
        listid: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let spec = RequestSpec::post("/v4/get_list_all_file_v3")
            .x_router("cloudlist.service.kugou.com")
            .body_json(json!({
                "listid": listid,
                "userid": self.auth.userid,
                "type": 0,
                "page": page.max(1),
                "pagesize": pagesize.clamp(1, 300),
                "area_code": 1,
                "allplatform": 1,
                "show_cover": 1,
                "token": self.auth.token
            }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "playlist_tracks_v3")?;
        let arr = val
            .pointer("/data/info")
            .or_else(|| val.pointer("/data/songs"))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_playlist_track).collect())
    }

    /// 获取公开/推荐/收藏歌单歌曲（严格对齐 KuGouMusicApi/module/playlist_track_all.js）
    pub async fn playlist_tracks(
        &self,
        global_collection_id: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        let ps = pagesize.clamp(1, 300);
        let begin_idx = (page.max(1) - 1) * ps;
        let spec = RequestSpec::get("/pubsongs/v2/get_other_list_file_nofilt")
            .param("area_code", 1)
            .param("begin_idx", begin_idx)
            .param("plat", 1)
            .param("type", 1)
            .param("mode", 1)
            .param("personal_switch", 1)
            .param("extend_fields", "abtags,hot_cmt,popularization")
            .param("pagesize", ps)
            .param("global_collection_id", global_collection_id);
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/songs")
            .or_else(|| val.pointer("/data/info"))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().filter_map(parse_playlist_track).collect())
    }

    /// 智能拉取歌单歌曲：个人云歌单优先 v3（实时无延迟），公开/推荐歌单走 pubsongs v2，双向兜底
    pub async fn playlist_tracks_smart(
        &self,
        global_collection_id: &str,
        listid: Option<u64>,
        is_mine: bool,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<SongItem>, KugouError> {
        if is_mine && self.auth.is_authenticated() {
            if let Some(lid) = listid.filter(|&x| x > 0) {
                if let Ok(tracks) = self.playlist_tracks_v3(lid, page, pagesize).await {
                    if !tracks.is_empty() || global_collection_id.is_empty() {
                        return Ok(tracks);
                    }
                }
            }
        }
        if !global_collection_id.is_empty() {
            let tracks = self
                .playlist_tracks(global_collection_id, page, pagesize)
                .await?;
            if !tracks.is_empty() {
                return Ok(tracks);
            }
        }
        if self.auth.is_authenticated() {
            if let Some(lid) = listid.filter(|&x| x > 0) {
                return self.playlist_tracks_v3(lid, page, pagesize).await;
            }
        }
        Ok(Vec::new())
    }

    /// 修改自建歌单信息：重命名、修改简介/标签/排序（对齐 KuGouMusicApi/module/playlist_update.js）
    pub async fn playlist_update(
        &self,
        listid: u64,
        name: Option<&str>,
        intro: Option<&str>,
        tags: Option<&str>,
        sort: Option<u64>,
    ) -> Result<Value, KugouError> {
        // 先拉取最新 total_ver 与原字段，避免版本号过旧被云歌单拒绝
        let mut total_ver = 0u64;
        let mut cur_sort = sort.unwrap_or(0);
        let mut cur_tags = tags.unwrap_or("").to_string();
        let mut cur_intro = intro.unwrap_or("").to_string();
        if let Ok(pls) = self.user_playlists(100).await {
            if let Some(first) = pls.first() {
                total_ver = first.total_ver;
            }
            if let Some(existing) = pls.iter().find(|p| p.listid == listid) {
                if sort.is_none() {
                    cur_sort = existing.sort;
                }
                if tags.is_none() {
                    cur_tags = existing.tags.clone();
                }
                if intro.is_none() {
                    cur_intro = existing.intro.clone();
                }
            }
        }

        let mut payload = json!({
            "total_ver": total_ver,
            "listid": listid,
            "type": 0,
            "sort": cur_sort,
            "tags": cur_tags,
            "intro": cur_intro,
        });
        if let Some(n) = name.map(str::trim).filter(|s| !s.is_empty()) {
            payload["name"] = json!(n);
        }
        let val = self.send_cloud_json("/v1/modify_list", payload).await?;
        check_api_ok(&val, "playlist_update")?;
        Ok(val)
    }

    /// 对歌单内歌曲进行自定义排序（对齐 KuGouMusicApi/module/playlist_tracks_sort.js）
    /// ordered_fileids: 排好顺序后的 fileid 列表（sort 依次赋 1..N）
    pub async fn playlist_tracks_sort(
        &self,
        listid: u64,
        ordered_fileids: &[u64],
    ) -> Result<Value, KugouError> {
        if ordered_fileids.is_empty() {
            return Ok(json!({ "status": 1 }));
        }
        // 拉取该歌单最新 list_ver
        let ver_spec = RequestSpec::post("/v4/get_list_all_file_v3")
            .x_router("cloudlist.service.kugou.com")
            .body_json(json!({
                "listid": listid,
                "userid": self.auth.userid,
                "type": 0,
                "page": 1,
                "pagesize": 1,
                "area_code": 1,
                "allplatform": 1,
                "show_cover": 0,
                "token": self.auth.token
            }));
        let list_ver = self
            .send_json(ver_spec)
            .await
            .ok()
            .map(|v| val_to_u64(v.pointer("/data/list_ver").or_else(|| v.pointer("/data/ver"))))
            .unwrap_or(0);

        let resource: Vec<Value> = ordered_fileids
            .iter()
            .enumerate()
            .map(|(i, &fid)| json!({ "fileid": fid, "sort": (i + 1) as u64 }))
            .collect();

        let payload = json!({
            "listid": listid,
            "list_ver": list_ver,
            "type": 0,
            "data": resource
        });
        let val = self.send_cloud_json("/v1/modify_song_sort", payload).await?;
        check_api_ok(&val, "playlist_tracks_sort")?;
        Ok(val)
    }

    /// 通过外部歌单链接创建云端导入任务（对齐 KuGouMusicApi/module/import_playlist.js）
    pub async fn import_playlist_url(&self, url: &str) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let spec = RequestSpec::post("/assetservice/import/v1/add_task")
            .clear_default_params()
            .sign(SignKind::Android)
            .param("appid", LITE_APPID)
            .param("clientver", LITE_CLIENTVER)
            .param("clienttime", now)
            .param("mid", &self.device.mid)
            .param("uuid", "-")
            .param("dfid", dfid)
            .body_json(json!({
                "userid": self.auth.userid.to_string(),
                "token": self.auth.token,
                "source": 3,
                "task_type": 0,
                "url": url.trim()
            }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "import_playlist_url")?;
        Ok(val)
    }

    /// 查询外部歌单导入任务进度（status: 3=成功, >=10=失败, 其余=处理中）
    pub async fn import_playlist_status(&self, ids: &[u64]) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let spec = RequestSpec::post("/assetservice/import/v1/query_task_status")
            .clear_default_params()
            .sign(SignKind::Android)
            .param("appid", LITE_APPID)
            .param("clientver", LITE_CLIENTVER)
            .param("clienttime", now)
            .param("mid", &self.device.mid)
            .param("uuid", "-")
            .param("dfid", dfid)
            .body_json(json!({
                "userid": self.auth.userid.to_string(),
                "token": self.auth.token,
                "ids": ids
            }));
        let val = self.send_json(spec).await?;
        check_api_ok(&val, "import_playlist_status")?;
        Ok(val)
    }

    /// 获取歌单分类标签（对齐 KuGouMusicApi/module/playlist_tags.js）
    pub async fn playlist_tags(&self) -> Result<Vec<PlaylistTag>, KugouError> {
        let spec = RequestSpec::post("/pubsongs/v1/get_tags_by_type").body_json(json!({
            "tag_type": "collection",
            "tag_id": 0,
            "source": 3
        }));
        let val = self.send_json(spec).await?;
        let mut out = Vec::new();
        let groups = val
            .get("data")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        for g in groups {
            let parent_name = g
                .get("tag_name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(sons) = g.get("son").and_then(|x| x.as_array()) {
                for s in sons {
                    let tid = val_to_u64(s.get("tag_id"));
                    let tname = s
                        .get("tag_name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim();
                    if tid > 0 && !tname.is_empty() && !out.iter().any(|x: &PlaylistTag| x.tag_id == tid) {
                        out.push(PlaylistTag {
                            tag_id: tid,
                            tag_name: tname.to_string(),
                            parent_name: parent_name.clone(),
                        });
                    }
                }
            } else {
                let tid = val_to_u64(g.get("tag_id"));
                if tid > 0 && !parent_name.is_empty() {
                    out.push(PlaylistTag {
                        tag_id: tid,
                        tag_name: parent_name,
                        parent_name: String::new(),
                    });
                }
            }
        }
        Ok(out)
    }

    /// 获取相似歌单推荐（对齐 KuGouMusicApi/module/playlist_similar.js）
    pub async fn playlist_similar(
        &self,
        global_collection_id: &str,
    ) -> Result<Vec<PlaylistSummary>, KugouError> {
        if global_collection_id.trim().is_empty() {
            return Ok(Vec::new());
        }
        let now_ms = Self::unix_millis();
        let spec = RequestSpec::post("/pubsongs/v1/kmr_get_similar_lists").body_json(json!({
            "appid": LITE_APPID,
            "clientver": LITE_CLIENTVER,
            "clienttime": now_ms,
            "key": sign_params_key(&now_ms.to_string()),
            "userid": self.auth.userid,
            "ugc": 1,
            "show_list": 1,
            "need_songs": 1,
            "data": [{ "global_collection_id": global_collection_id.trim() }]
        }));
        let val = self.send_json(spec).await?;
        let arr = val
            .pointer("/data/0/collection_list")
            .or_else(|| val.pointer("/data/0/list"))
            .or_else(|| val.pointer("/data/list"))
            .or_else(|| val.get("data"))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|p| {
                let gid = p
                    .get("global_collection_id")
                    .or_else(|| p.get("gid"))
                    .and_then(|x| x.as_str())?
                    .to_string();
                let cover = normalize_kugou_img_url(
                    p.get("flexible_cover")
                        .or_else(|| p.get("cover"))
                        .or_else(|| p.get("pic"))
                        .or_else(|| p.get("imgurl"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(""),
                );
                Some(PlaylistSummary {
                    listid: val_to_u64(
                        p.get("collection_id")
                            .or_else(|| p.get("specialid"))
                            .or_else(|| p.get("listid")),
                    ),
                    global_collection_id: gid,
                    name: p
                        .get("collection_name")
                        .or_else(|| p.get("name"))
                        .or_else(|| p.get("specialname"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("相似歌单")
                        .to_string(),
                    cover,
                    count: val_to_u64(
                        p.get("song_count")
                            .or_else(|| p.get("count"))
                            .or_else(|| p.get("songcount")),
                    ),
                    list_create_userid: val_to_u64(
                        p.get("user_id")
                            .or_else(|| p.get("suid"))
                            .or_else(|| p.get("list_create_userid")),
                    ),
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
}
