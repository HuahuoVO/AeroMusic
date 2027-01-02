use kugou_core::config::{LITE_T1_IV, LITE_T1_KEY};
use kugou_core::crypto::{
    aes128_cbc_decrypt_bytes, aes128_cbc_encrypt_bytes, aes256_cbc_encrypt_hex, login_aes_decrypt,
    login_aes_encrypt, playlist_aes_decrypt, playlist_aes_encrypt, rsa_encrypt_pkcs1_hex,
    rsa_raw_zero_padded_hex,
};
use kugou_core::sign::sign_params_key;
use kugou_core::KugouClient;

#[test]
fn crypto_roundtrip_and_rsa_parse() {
    let (seed, ct) = playlist_aes_encrypt(r#"{"hello":"kugou"}"#).expect("playlist encrypt");
    let pt = playlist_aes_decrypt(&ct, &seed).expect("playlist decrypt");
    assert_eq!(pt, r#"{"hello":"kugou"}"#);

    let (cseed, cbytes) = aes128_cbc_encrypt_bytes(r#"{"listid":123,"name":"test"}"#).expect("cloud enc");
    let cpt = aes128_cbc_decrypt_bytes(&cbytes, &cseed).expect("cloud dec");
    assert_eq!(cpt, r#"{"listid":123,"name":"test"}"#);

    let (lseed, lct) = login_aes_encrypt(r#"{"mobile":"13800000000"}"#).expect("login encrypt");
    let lpt = login_aes_decrypt(&lct, &lseed).expect("login decrypt");
    assert_eq!(lpt, r#"{"mobile":"13800000000"}"#);

    let p = rsa_encrypt_pkcs1_hex(r#"{"aes":"abc123","uid":0,"token":""}"#).expect("rsa pkcs1");
    assert_eq!(p.len(), 256);

    let raw = rsa_raw_zero_padded_hex(r#"{"clienttime_ms":1,"key":"abc"}"#).expect("rsa raw");
    assert_eq!(raw.len(), 256);

    // 严格对拍 Node KuGouMusicApi (platform=lite) 的 t1 / signParamsKey / pk 向量
    let t1 = aes256_cbc_encrypt_hex("|1700000000000", LITE_T1_KEY, LITE_T1_IV).expect("t1");
    assert_eq!(t1, "7586bc68c78aa9b94609abd54a220dbe");
    assert_eq!(
        sign_params_key("1700000000000"),
        "d0ea4884a9807886a7c7e582cda713fa"
    );
    let pk = rsa_raw_zero_padded_hex(r#"{"clienttime_ms":1700000000000,"key":"abcdef0123456789"}"#)
        .expect("pk")
        .to_uppercase();
    assert!(
        pk.starts_with("1B03D86AC62AA5E3B80505FCF8F9B85A51BF3CDA44CDA5584FE1C7EB01258C9C"),
        "pk mismatch: {}",
        &pk[..64]
    );

    // 验证官方图床 http -> https 升级（修复 Android HTTPS WebView 混合内容拦截头像）
    assert_eq!(
        kugou_core::client::normalize_kugou_img_url(
            "http://imge.kugou.com/kugouicon/{size}/20230616/test.jpg"
        ),
        "https://imge.kugou.com/kugouicon/400/20230616/test.jpg"
    );

    // 验证跨端同步口令导出格式
    let mut c = KugouClient::new(None, None);
    c.auth.userid = 123456789;
    c.auth.token = "a".repeat(64);
    c.auth.nickname = "aero-demo-user".to_string();
    let sync = c.export_sync_code().expect("export_sync_code");
    assert!(sync.starts_with("AERO1:"));
}

#[tokio::test]
async fn live_register_qr_search_play_lyrics() {
    let mut client = KugouClient::new(None, None);
    let dfid = client.register_device().await.expect("register_device failed");
    assert!(!dfid.is_empty() && dfid != "-", "invalid dfid: {dfid}");
    println!("register_device OK: dfid={}...", &dfid[..8.min(dfid.len())]);

    let qr = client.qr_create().await.expect("qr_create failed");
    assert!(!qr.key.is_empty() && qr.url.contains(&qr.key));
    println!("qr_create OK: key={} url={}", qr.key, qr.url);

    let songs = client.search_songs("海阔天空", 1, 10).await.expect("search_songs failed");
    assert!(!songs.is_empty(), "search returned empty");
    println!("search_songs OK: count={} first={}", songs.len(), songs[0].name);

    // Pick a free song or use the known free 3D version
    let play = client
        .resolve_play_url("EFEC0563692CAF94C184248B1D83227F", "128", 0, 129286547)
        .await
        .expect("resolve_play_url failed");
    assert!(play.url.starts_with("http"), "bad play url: {}", play.url);
    println!("resolve_play_url OK: ext={} size={} url_prefix={}", play.ext_name, play.file_size, &play.url[..60.min(play.url.len())]);

    let lyrics = client
        .fetch_lyrics("BEYOND 海阔天空", "C41E80A18D1448FA47086372999C7F43")
        .await
        .expect("fetch_lyrics failed");
    assert!(!lyrics.is_empty(), "lyrics empty");
    let word_count: usize = lyrics.iter().map(|l| l.words.len()).sum();
    assert!(word_count > 0, "expected word-level timestamps in lyrics");
    println!(
        "fetch_lyrics OK: lines={} total_words={} sample_line='{}' first_words={:?}",
        lyrics.len(),
        word_count,
        lyrics.get(3).map(|l| l.text.as_str()).unwrap_or(""),
        lyrics.get(3).map(|l| &l.words[..l.words.len().min(4)])
    );
}

#[tokio::test]
async fn live_playlists_with_saved_session() {
    let Ok(sess_path) = std::env::var("KUGOU_TEST_SESSION") else {
        println!("skipping playlist test: set KUGOU_TEST_SESSION to run");
        return;
    };
    let Ok(raw) = std::fs::read_to_string(&sess_path) else {
        println!("skipping playlist test: no saved session");
        return;
    };
    let v: serde_json::Value = serde_json::from_str(&raw).expect("parse session");
    let ck = &v["cookies"];
    let device = kugou_core::DeviceIdentity {
        dfid: ck["dfid"].as_str().unwrap_or("-").to_string(),
        guid: ck["KUGOU_API_GUID"].as_str().unwrap_or("").to_string(),
        mid: ck["KUGOU_API_MID"].as_str().unwrap_or("").to_string(),
        dev: ck["KUGOU_API_DEV"].as_str().unwrap_or("").to_string(),
        mac: ck["KUGOU_API_MAC"].as_str().unwrap_or("02:00:00:00:00:00").to_string(),
    };
    let auth = kugou_core::AuthSession {
        token: ck["token"].as_str().unwrap_or("").to_string(),
        userid: ck["userid"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
        ..Default::default()
    };
    if !auth.is_authenticated() {
        println!("skipping playlist test: unauthenticated session");
        return;
    }
    let client = KugouClient::new(Some(device), Some(auth));
    let lists = client.user_playlists(100).await.expect("user_playlists failed");
    println!("user_playlists OK: count={} names={:?}", lists.len(), lists.iter().map(|p| (&p.listid, &p.name, p.is_mine)).collect::<Vec<_>>());
    assert!(!lists.is_empty(), "expected at least 1 playlist for logged-in user");

    let tmp_name = format!("__kugou_rust_tmp_{}", KugouClient::unix_secs() % 10000);
    let created = client.create_playlist(&tmp_name, false).await.expect("create_playlist failed");
    let listid = created.pointer("/data/info/listid")
        .or_else(|| created.pointer("/data/info/list_create_listid"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    println!("create_playlist OK: listid={listid}");
    assert!(listid > 0, "expected created listid > 0, got: {created}");

    let _ = client.delete_playlist(listid).await.expect("delete_playlist failed");
    println!("delete_playlist cleanup OK: listid={listid}");
}

#[tokio::test]
async fn live_playlist_tracks_and_extended_apis() {
    let Ok(sess_path) = std::env::var("KUGOU_TEST_SESSION") else {
        println!("skipping extended API test: set KUGOU_TEST_SESSION to run");
        return;
    };
    let Ok(raw) = std::fs::read_to_string(&sess_path) else {
        println!("skipping extended API test: no saved session");
        return;
    };
    let v: serde_json::Value = serde_json::from_str(&raw).expect("parse session");
    let ck = &v["cookies"];
    let ud = &v["userData"];
    let device = kugou_core::DeviceIdentity {
        dfid: ck["dfid"].as_str().unwrap_or("-").to_string(),
        guid: ck["KUGOU_API_GUID"].as_str().unwrap_or("").to_string(),
        mid: ck["KUGOU_API_MID"].as_str().unwrap_or("").to_string(),
        dev: ck["KUGOU_API_DEV"].as_str().unwrap_or("").to_string(),
        mac: ck["KUGOU_API_MAC"].as_str().unwrap_or("02:00:00:00:00:00").to_string(),
    };
    let auth = kugou_core::AuthSession {
        token: ud["token"].as_str().or_else(|| ck["token"].as_str()).unwrap_or("").to_string(),
        userid: ud["userid"].as_u64()
            .or_else(|| ck["userid"].as_str().and_then(|s| s.parse().ok()))
            .unwrap_or(0),
        ..Default::default()
    };
    let mut client = KugouClient::new(Some(device), Some(auth));

    let prof = client.refresh_profile().await.expect("refresh_profile failed");
    println!("refresh_profile OK: nick={} pic={}", prof.nickname, prof.pic);
    assert!(!prof.pic.is_empty(), "expected non-empty avatar pic from user_detail");

    let more_daily = client.everyday_more().await.expect("everyday_more failed");
    println!("everyday_more OK: len={}", more_daily.len());
    assert!(!more_daily.is_empty(), "expected everyday_more songs");

    let pls = client.user_playlists(50).await.expect("user_playlists failed");
    println!("user_playlists OK: {:?}", pls.iter().map(|p| (&p.listid, &p.name, p.count)).collect::<Vec<_>>());
    if let Some(p) = pls.iter().find(|p| p.count > 0) {
        let t_v3 = client.playlist_tracks_v3(p.listid, 1, 50).await.expect("playlist_tracks_v3 failed");
        println!("playlist_tracks_v3 OK ({}): len={} first={:?}", p.name, t_v3.len(), t_v3.first().map(|s| (&s.name, &s.singer, s.duration_ms)));
        assert!(!t_v3.is_empty(), "expected tracks in playlist {}", p.name);

        let t_pub = client.playlist_tracks(&p.global_collection_id, 1, 50).await.expect("playlist_tracks pub failed");
        println!("playlist_tracks pub OK ({}): len={} first={:?}", p.name, t_pub.len(), t_pub.first().map(|s| (&s.name, &s.singer, s.duration_ms)));
        assert!(!t_pub.is_empty(), "expected tracks via pub endpoint for {}", p.name);
    }

    let daily = client.everyday_recommend().await.expect("everyday_recommend failed");
    println!("everyday_recommend OK: len={}", daily.len());
    assert!(!daily.is_empty());

    let fm = client.personal_fm().await.expect("personal_fm failed");
    println!("personal_fm OK: len={}", fm.len());
    assert!(!fm.is_empty());

    let top_pls = client.top_playlists(0, 1, 10).await.expect("top_playlists failed");
    println!("top_playlists OK: len={} first={:?}", top_pls.len(), top_pls.first().map(|p| (&p.name, &p.global_collection_id)));
    assert!(!top_pls.is_empty());
    let pub_tracks = client.playlist_tracks(&top_pls[0].global_collection_id, 1, 10).await.expect("top_playlist tracks failed");
    println!("top_playlist[0] tracks OK: len={} first={:?}", pub_tracks.len(), pub_tracks.first().map(|s| (&s.name, &s.singer)));
    assert!(!pub_tracks.is_empty());

    let ranks = client.rank_list().await.expect("rank_list failed");
    println!("rank_list OK: len={} first={:?}", ranks.len(), ranks.first().map(|r| (r.rankid, &r.rankname)));
    assert!(!ranks.is_empty());
    let r_songs = client.rank_audio(ranks[0].rankid, 1, 10).await.expect("rank_audio failed");
    println!("rank_audio OK: len={} first={:?}", r_songs.len(), r_songs.first().map(|s| (&s.name, &s.singer)));
    assert!(!r_songs.is_empty());

    let top_s = client.top_songs("all", 1, 10).await.expect("top_songs failed");
    println!("top_songs OK: len={} first={:?}", top_s.len(), top_s.first().map(|s| (&s.name, &s.singer)));
    assert!(!top_s.is_empty());

    let hot = client.search_hot().await.expect("search_hot failed");
    println!("search_hot OK: len={} top3={:?}", hot.len(), hot.iter().take(3).map(|h| &h.keyword).collect::<Vec<_>>());
    assert!(!hot.is_empty());

    let hist = client.user_history_songs().await.expect("user_history_songs failed");
    println!("user_history_songs OK: len={} first={:?}", hist.len(), hist.first().map(|s| (&s.name, &s.singer)));

    let cmts = client.song_comments(32155307, 1, 5).await.expect("song_comments failed");
    println!("song_comments OK: len={} first={:?}", cmts.len(), cmts.first().map(|c| (&c.user_name, &c.content)));
    assert!(!cmts.is_empty());

    let climax = client.song_climax("C41E80A18D1448FA47086372999C7F43").await.expect("song_climax failed");
    println!("song_climax OK: {:?}", climax);
    assert!(climax.is_some(), "expected climax range for 海阔天空");

    let related = client.audio_related(32155307, 1, 10).await.expect("audio_related failed");
    println!("audio_related OK: len={} first={:?}", related.len(), related.first().map(|s| (&s.name, &s.singer, &s.hash)));
    assert!(!related.is_empty(), "expected related audio versions");
}

#[tokio::test]
async fn live_artist_playlist_comment_barrage() {
    let mut client = KugouClient::new(None, None);
    let _ = client.register_device().await;

    let artists = client.search_artists("周杰伦", 1, 5).await.expect("search_artists");
    println!("search_artists OK: count={} first={:?}", artists.len(), artists.first());
    assert!(!artists.is_empty(), "expected artist search results");
    let aid = artists[0].author_id;

    let detail = client.artist_detail(aid).await.expect("artist_detail");
    println!("artist_detail OK: id={} name={} songs={} albums={} fans={}", detail.author_id, detail.author_name, detail.song_count, detail.album_count, detail.fans_count);
    assert!(!detail.author_name.is_empty());

    let audios = client.artist_audios(aid, "hot", 1, 10).await.expect("artist_audios");
    println!("artist_audios OK: count={} first={:?}", audios.len(), audios.first().map(|s| (&s.name, &s.singer, &s.hash)));
    assert!(!audios.is_empty(), "expected artist_audios");

    let albums = client.artist_albums(aid, "hot", 1, 10).await.expect("artist_albums");
    println!("artist_albums OK: count={} first={:?}", albums.len(), albums.first().map(|a| (a.album_id, &a.album_name, &a.publish_date)));
    assert!(!albums.is_empty(), "expected artist_albums");

    let tags = client.playlist_tags().await.expect("playlist_tags");
    println!("playlist_tags OK: count={} sample={:?}", tags.len(), tags.iter().take(6).collect::<Vec<_>>());
    assert!(!tags.is_empty(), "expected playlist_tags");

    let top = client.top_playlists(tags[0].tag_id, 1, 6).await.expect("top_playlists by tag");
    println!("top_playlists(tag={}:{}) OK: count={} first={:?}", tags[0].tag_id, tags[0].tag_name, top.len(), top.first().map(|p| &p.name));
    let top0 = client.top_playlists(0, 1, 6).await.expect("top_playlists 0");
    println!("top_playlists(0) OK: count={} first={:?}", top0.len(), top0.first().map(|p| (&p.name, &p.global_collection_id)));
    if let Some(first_pl) = top.first().or(top0.first()) {
        let sim = client.playlist_similar(&first_pl.global_collection_id).await.expect("playlist_similar");
        println!("playlist_similar OK: count={} first={:?}", sim.len(), sim.first().map(|p| (&p.name, &p.global_collection_id)));
        assert!(!sim.is_empty(), "expected similar playlists");
    }

    let cpage = client.song_comments_page(32155307, "C41E80A18D1448FA47086372999C7F43", "hot", 1, 10).await.expect("song_comments_page hot");
    println!("song_comments_page(hot) OK: special_id={} total={} len={}", cpage.special_id, cpage.total, cpage.items.len());
    assert!(!cpage.items.is_empty(), "expected hot comments");
    assert!(!cpage.special_id.is_empty(), "expected special_id");

    let cnew = client.song_comments_page(32155307, "C41E80A18D1448FA47086372999C7F43", "newest", 1, 10).await.expect("song_comments_page newest");
    println!("song_comments_page(newest) OK: special_id={} len={}", cnew.special_id, cnew.items.len());
    assert!(!cnew.items.is_empty(), "expected newest comments");

    if let Some(with_reply) = cpage.items.iter().find(|c| c.reply_num > 0).or(cpage.items.first()) {
        let floor = client.comment_floor(&cpage.special_id, &with_reply.id, 32155307, 1, 5).await.expect("comment_floor");
        println!("comment_floor OK: tid={} count={}", with_reply.id, floor.len());
    }

    let bpage = client.song_barrage("C41E80A18D1448FA47086372999C7F43", 32155307, None, 1, 15).await.expect("song_barrage");
    println!("song_barrage OK: special_id={} count={} first={:?}", bpage.special_id, bpage.items.len(), bpage.items.first().map(|b| (&b.user_name, &b.content)));
}
