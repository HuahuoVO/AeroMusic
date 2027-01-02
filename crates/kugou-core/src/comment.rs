use serde_json::{json, Value};

use crate::client::{
    extract_error_code, normalize_kugou_img_url, KugouClient, KugouError, RequestSpec, SignKind,
};
use crate::config::{LITE_APPID, LITE_CLIENTVER};
use crate::sign::sign_params_key;
use crate::types::{BarrageItem, BarragePage, CommentItem, CommentPage};

const COMMENT_HOST: &str = "m.comment.service.kugou.com";
const SONG_COMMENT_CODE: &str = "fc4be23b4e972707f36b8a828a93ba8a";
const SONG_BARRAGE_CODE: &str = "articulossong";

fn val_to_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn val_to_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn check_comment_ok(val: &Value, op: &str) -> Result<(), KugouError> {
    let status = val.get("status").and_then(|x| x.as_i64()).unwrap_or(1);
    let err_code = extract_error_code(val).unwrap_or(0);
    if status == 0 || err_code != 0 {
        let msg = val
            .get("msg")
            .or_else(|| val.get("error"))
            .or_else(|| val.get("errmsg"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        return Err(KugouError::Api {
            code: if err_code != 0 { err_code } else { -1 },
            message: if msg.is_empty() {
                format!("{op} failed: {val}")
            } else {
                msg
            },
        });
    }
    Ok(())
}

fn parse_comment_item(c: &Value, fallback_special_id: &str) -> Option<CommentItem> {
    let content = c.get("content").and_then(|x| x.as_str())?.to_string();
    let id = val_to_string(c.get("id"));
    let like_count = val_to_u64(c.pointer("/like/count").or_else(|| c.pointer("/like/likenum")));
    let special_id = {
        let s = val_to_string(c.get("special_child_id"));
        if s.is_empty() {
            fallback_special_id.to_string()
        } else {
            s
        }
    };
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
        special_id,
        puser: c
            .get("puser")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        pcontent: c
            .get("pcontent")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

impl KugouClient {
    /// 获取歌曲评论分页（支持热门 hot 与最新 newest，自动返回 special_id 供发评/回复/删评使用）
    pub async fn song_comments_page(
        &self,
        mixsongid: u64,
        hash: &str,
        sort: &str,
        page: u32,
        pagesize: u32,
    ) -> Result<CommentPage, KugouError> {
        if sort == "newest" && !hash.trim().is_empty() {
            let mut spec = RequestSpec::get("/r/v1/rank/newest")
                .base_url("http://m.comment.service.kugou.com")
                .param("ver", 10)
                .param("code", SONG_COMMENT_CODE)
                .param("mixsongid", mixsongid)
                .param("extdata", hash.trim())
                .param("schash", hash.trim())
                .param("p", page.max(1))
                .param("pagesize", pagesize.clamp(1, 50))
                .param("ret_relativity_label", 1)
                .param("ret_images", 1)
                .param("hidden_cmt", 1)
                .param("reply_version", 3);
            if !self.auth.token.is_empty() {
                spec = spec.param("clienttoken", &self.auth.token);
            }
            if self.auth.userid > 0 {
                spec = spec.param("kugouid", self.auth.userid);
            }
            if let Ok(val) = self.send_json(spec).await {
                let arr = val
                    .get("list")
                    .or_else(|| val.pointer("/data/list"))
                    .and_then(|x| x.as_array())
                    .cloned()
                    .unwrap_or_default();
                if !arr.is_empty() {
                    let mut special_id = val_to_string(
                        val.get("childrenid")
                            .or_else(|| arr.first().and_then(|x| x.get("special_child_id"))),
                    );
                    let mut song_name = val_to_string(
                        arr.first()
                            .and_then(|x| x.get("special_child_name").or_else(|| x.get("song_show_text"))),
                    );
                    if special_id.is_empty() {
                        if let Ok(meta) = self.resolve_song_comment_meta(mixsongid).await {
                            special_id = meta.0;
                            if song_name.is_empty() {
                                song_name = meta.1;
                            }
                        }
                    }
                    let items: Vec<CommentItem> = arr
                        .iter()
                        .filter_map(|c| parse_comment_item(c, &special_id))
                        .collect();
                    return Ok(CommentPage {
                        special_id,
                        song_name,
                        total: val_to_u64(val.get("count").or_else(|| val.get("total"))),
                        items,
                    });
                }
            }
        }

        self.song_comments_hot_page(mixsongid, page, pagesize).await
    }

    async fn song_comments_hot_page(
        &self,
        mixsongid: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<CommentPage, KugouError> {
        let spec = RequestSpec::post("/mcomment/v1/cmtlist")
            .param("ver", 6)
            .param("mixsongid", mixsongid)
            .param("need_show_image", 1)
            .param("p", page.max(1))
            .param("pagesize", pagesize.clamp(1, 50))
            .param("show_classify", 1)
            .param("show_hotword_list", 1)
            .param("extdata", "0")
            .param("code", SONG_COMMENT_CODE);
        let val = self.send_json(spec).await?;
        let arr = val
            .get("list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        let special_id = val_to_string(
            val.get("childrenid")
                .or_else(|| arr.first().and_then(|x| x.get("special_child_id"))),
        );
        let song_name = val_to_string(
            arr.first()
                .and_then(|x| x.get("special_child_name").or_else(|| x.get("song_show_text"))),
        );
        let items: Vec<CommentItem> = arr
            .iter()
            .filter_map(|c| parse_comment_item(c, &special_id))
            .collect();
        Ok(CommentPage {
            special_id,
            song_name,
            total: val_to_u64(val.get("count").or_else(|| val.get("total"))),
            items,
        })
    }

    async fn resolve_song_comment_meta(&self, mixsongid: u64) -> Result<(String, String), KugouError> {
        let p = self.song_comments_hot_page(mixsongid, 1, 1).await?;
        Ok((p.special_id, p.song_name))
    }

    /// 获取某条评论的楼层回复列表（对齐 KuGouMusicApi/module/comment_floor.js）
    pub async fn comment_floor(
        &self,
        special_id: &str,
        tid: &str,
        mixsongid: u64,
        page: u32,
        pagesize: u32,
    ) -> Result<Vec<CommentItem>, KugouError> {
        let mut spec = RequestSpec::post("/mcomment/v1/hot_replylist")
            .param("childrenid", special_id)
            .param("need_show_image", 1)
            .param("p", page.max(1))
            .param("pagesize", pagesize.clamp(1, 50))
            .param("show_classify", 1)
            .param("show_hotword_list", 1)
            .param("code", SONG_COMMENT_CODE)
            .param("tid", tid);
        if mixsongid > 0 {
            spec = spec.param("mixsongid", mixsongid);
        }
        let val = self.send_json(spec).await?;
        let arr = val
            .get("list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .iter()
            .filter_map(|c| parse_comment_item(c, special_id))
            .collect())
    }

    /// 发送歌曲评论或弹幕共用底层（对齐 KuGouMusicApi/module/_comment.js buildCommentSendConfig）
    async fn send_comment_pool(
        &self,
        code: &str,
        special_id: &str,
        song_name: &str,
        mixsongid: u64,
        content: &str,
    ) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let mut content_data = json!({
            "content": content.trim(),
            "images": []
        });
        if mixsongid > 0 {
            content_data["album_audio_id"] = json!(mixsongid);
        }
        let body_str = serde_json::to_string(&json!({ "data": content_data }))?;
        let key_src = format!("{now}{}{body_str}", self.device.mid);
        let key = sign_params_key(&key_src);

        let mut spec = RequestSpec::post("/index.php")
            .x_router(COMMENT_HOST)
            .clear_default_params()
            .sign(SignKind::None)
            .param("r", "commentsv3/add")
            .param("code", code)
            .param("childrenid", special_id)
            .param("kugouid", self.auth.userid)
            .param("ver", 6)
            .param("clienttoken", &self.auth.token)
            .param("appid", LITE_APPID)
            .param("clientver", LITE_CLIENTVER)
            .param("mid", &self.device.mid)
            .param("clienttime", now)
            .param("key", key)
            .param("uuid", "-")
            .param("dfid", dfid)
            .body_raw(body_str, "application/json; charset=UTF-8");
        if !song_name.trim().is_empty() {
            spec = spec.param("childrenname", song_name.trim());
        }
        let val = self.send_json(spec).await?;
        check_comment_ok(&val, "send_comment")?;
        Ok(val)
    }

    /// 发表歌曲评论（对齐 comment_music_send.js）
    pub async fn send_song_comment(
        &self,
        mixsongid: u64,
        special_id: Option<&str>,
        song_name: Option<&str>,
        content: &str,
    ) -> Result<Value, KugouError> {
        if content.trim().is_empty() {
            return Err(KugouError::Api {
                code: 400,
                message: "评论内容不能为空".into(),
            });
        }
        let mut sid = special_id.unwrap_or("").trim().to_string();
        let mut sname = song_name.unwrap_or("").trim().to_string();
        if (sid.is_empty() || sname.is_empty()) && mixsongid > 0 {
            if let Ok((r_sid, r_name)) = self.resolve_song_comment_meta(mixsongid).await {
                if sid.is_empty() {
                    sid = r_sid;
                }
                if sname.is_empty() {
                    sname = r_name;
                }
            }
        }
        if sid.is_empty() {
            return Err(KugouError::Api {
                code: 400,
                message: "无法解析该歌曲的评论资源 ID".into(),
            });
        }
        self.send_comment_pool(SONG_COMMENT_CODE, &sid, &sname, mixsongid, content)
            .await
    }

    /// 发送楼层回复（对齐 comment_floor_send.js / buildCommentReplyConfig）
    pub async fn reply_song_comment(
        &self,
        special_id: &str,
        song_name: &str,
        tid: &str,
        pid: Option<&str>,
        reply_user_name: Option<&str>,
        reply_content: Option<&str>,
        content: &str,
    ) -> Result<Value, KugouError> {
        if content.trim().is_empty() {
            return Err(KugouError::Api {
                code: 400,
                message: "回复内容不能为空".into(),
            });
        }
        let now = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let pid_val = pid.unwrap_or("0").trim();
        let pid_str = if pid_val.is_empty() { "0" } else { pid_val };
        let is_t = if pid_str == "0" { 1 } else { 0 };
        let final_content = match (
            reply_user_name.map(str::trim).filter(|s| !s.is_empty()),
            reply_content.map(str::trim).filter(|s| !s.is_empty()),
        ) {
            (Some(u), Some(pc)) if !content.contains("//@") => {
                format!("{}//@{u}:{pc}", content.trim())
            }
            _ => content.trim().to_string(),
        };
        let key = sign_params_key(&format!("{now}{}", self.device.mid));
        let mut spec = RequestSpec::post("/index.php")
            .x_router(COMMENT_HOST)
            .clear_default_params()
            .sign(SignKind::None)
            .param("r", "commentsv2/reply")
            .param("code", SONG_COMMENT_CODE)
            .param("childrenid", special_id)
            .param("kugouid", self.auth.userid)
            .param("ver", 6)
            .param("clienttoken", &self.auth.token)
            .param("appid", LITE_APPID)
            .param("clientver", LITE_CLIENTVER)
            .param("mid", &self.device.mid)
            .param("clienttime", now)
            .param("key", key)
            .param("uuid", "-")
            .param("dfid", dfid)
            .param("content", final_content)
            .param("tid", tid)
            .param("is_t", is_t)
            .param("pid", pid_str);
        if !song_name.trim().is_empty() {
            spec = spec.param("childrenname", song_name.trim());
        }
        let val = self.send_json(spec).await?;
        check_comment_ok(&val, "reply_song_comment")?;
        Ok(val)
    }

    /// 删除自己的评论或楼层回复（对齐 comment_music_del.js）
    pub async fn delete_song_comment(
        &self,
        special_id: &str,
        cid: &str,
        tid: Option<&str>,
    ) -> Result<Value, KugouError> {
        let now = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let key = sign_params_key(&format!("{now}{}", self.device.mid));
        let mut spec = RequestSpec::get("/index.php")
            .x_router(COMMENT_HOST)
            .clear_default_params()
            .sign(SignKind::None)
            .param("r", "commentsv2/delcomment")
            .param("code", SONG_COMMENT_CODE)
            .param("childrenid", special_id)
            .param("cid", cid)
            .param("kugouid", self.auth.userid)
            .param("ver", 6)
            .param("clienttoken", &self.auth.token)
            .param("appid", LITE_APPID)
            .param("clientver", LITE_CLIENTVER)
            .param("mid", &self.device.mid)
            .param("clienttime", now)
            .param("key", key)
            .param("uuid", "-")
            .param("dfid", dfid);
        if let Some(t) = tid.map(str::trim).filter(|s| !s.is_empty()) {
            spec = spec.param("tid", t);
        }
        let val = self.send_json(spec).await?;
        check_comment_ok(&val, "delete_song_comment")?;
        Ok(val)
    }

    /// 获取歌曲弹幕列表（对齐 KuGouMusicApi/module/song_barrage.js -> code=articulossong）
    pub async fn song_barrage(
        &self,
        hash: &str,
        mixsongid: u64,
        special_id: Option<&str>,
        page: u32,
        pagesize: u32,
    ) -> Result<BarragePage, KugouError> {
        let now = Self::unix_secs();
        let dfid = if self.device.dfid.is_empty() {
            "-"
        } else {
            &self.device.dfid
        };
        let sid_opt = special_id.map(str::trim).filter(|s| !s.is_empty());
        let mut spec = RequestSpec::get("/index.php")
            .x_router(COMMENT_HOST)
            .clear_default_params()
            .sign(SignKind::None)
            .param("r", "comments/getCommentWithLike")
            .param("code", SONG_BARRAGE_CODE)
            .param("p", page.max(1))
            .param("pagesize", pagesize.clamp(1, 50))
            .param("kugouid", self.auth.userid)
            .param("ver", 6)
            .param("clienttoken", &self.auth.token)
            .param("appid", LITE_APPID)
            .param("clientver", LITE_CLIENTVER)
            .param("mid", &self.device.mid)
            .param("clienttime", now)
            .param("key", sign_params_key(&now.to_string()))
            .param("uuid", "-")
            .param("dfid", dfid);
        if let Some(sid) = sid_opt {
            spec = spec.param("childrenid", sid);
        } else if !hash.trim().is_empty() {
            spec = spec.param("extdata", hash.trim());
        }
        if mixsongid > 0 {
            spec = spec.param("mixsongid", mixsongid);
        }

        let val = self.send_json(spec).await?;
        let arr = val
            .get("list")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        let resolved_sid = val_to_string(
            val.get("childrenid")
                .or_else(|| arr.first().and_then(|x| x.get("special_child_id"))),
        );
        let song_name = val_to_string(
            arr.first()
                .and_then(|x| x.get("special_child_name").or_else(|| x.get("song_show_text"))),
        );
        let items = arr
            .into_iter()
            .filter_map(|c| {
                let content = c.get("content").and_then(|x| x.as_str())?.trim().to_string();
                if content.is_empty() {
                    return None;
                }
                Some(BarrageItem {
                    id: val_to_string(c.get("id")),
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
                    like_count: val_to_u64(
                        c.pointer("/like/count").or_else(|| c.pointer("/like/likenum")),
                    ),
                })
            })
            .collect();
        Ok(BarragePage {
            special_id: resolved_sid,
            song_name,
            items,
        })
    }

    /// 发送歌曲弹幕（对齐 song_barrage_send.js）
    pub async fn send_song_barrage(
        &self,
        hash: &str,
        mixsongid: u64,
        special_id: Option<&str>,
        song_name: Option<&str>,
        content: &str,
    ) -> Result<Value, KugouError> {
        if content.trim().is_empty() {
            return Err(KugouError::Api {
                code: 400,
                message: "弹幕内容不能为空".into(),
            });
        }
        let mut sid = special_id.unwrap_or("").trim().to_string();
        let mut sname = song_name.unwrap_or("").trim().to_string();
        if sid.is_empty() {
            if let Ok(bp) = self.song_barrage(hash, mixsongid, None, 1, 1).await {
                sid = bp.special_id;
                if sname.is_empty() {
                    sname = bp.song_name;
                }
            }
        }
        if sid.is_empty() {
            return Err(KugouError::Api {
                code: 400,
                message: "无法解析该歌曲的弹幕池 ID".into(),
            });
        }
        self.send_comment_pool(SONG_BARRAGE_CODE, &sid, &sname, mixsongid, content)
            .await
    }
}
