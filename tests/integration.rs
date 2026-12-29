use axum::http::{HeaderMap, Method, Request, StatusCode};
use ghostbox::config::Config;
use ghostbox::db::Db;
use ghostbox::media::{extract_art, probe_duration};
use ghostbox::routes::build_router;
use ghostbox::scanner::{hashlib_key, scan};
use ghostbox::state::AppState;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use id3::frame::{Picture, PictureType};
use id3::TagLike;
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use tempfile::TempDir;
use tokio::net::TcpStream;

struct Resp {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Resp {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("valid json body")
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

async fn http_req(
    addr: SocketAddr,
    method: Method,
    path: &str,
    extra_headers: &[(&str, &str)],
    raw_body: Option<(Bytes, &'static str)>,
) -> Resp {
    let stream = TcpStream::connect(addr).await.unwrap();
    let io = TokioIo::new(stream);
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await.unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("host", addr.to_string());
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let body = if let Some((b, ct)) = raw_body {
        builder = builder.header("content-type", ct);
        Full::new(b)
    } else {
        Full::new(Bytes::new())
    };

    let req = builder.body(body).unwrap();
    let res = sender.send_request(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    Resp {
        status,
        headers,
        body,
    }
}

async fn http_get(addr: SocketAddr, path: &str) -> Resp {
    http_req(addr, Method::GET, path, &[], None).await
}

async fn http_post_json(addr: SocketAddr, path: &str, val: Value) -> Resp {
    let bytes = Bytes::from(serde_json::to_vec(&val).unwrap());
    http_req(
        addr,
        Method::POST,
        path,
        &[],
        Some((bytes, "application/json")),
    )
    .await
}

fn make_valid_mp3_bytes(frames: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(frames * 417);
    for i in 0..frames {
        let frame_len = 417;
        out.push(0xFF);
        out.push(0xFB);
        out.push(0x90);
        out.push(0x00);
        for b in 4..frame_len {
            out.push(((i + b) & 0xFF) as u8);
        }
    }
    out
}

fn write_mp3(path: &Path, frames: usize, with_art: bool) {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).unwrap();
    }
    let mp3_bytes = make_valid_mp3_bytes(frames);
    fs::write(path, &mp3_bytes).unwrap();

    if with_art {
        let mut tag = id3::Tag::new();
        let mut fake_jpg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        fake_jpg.extend(vec![0xAB; 700]);
        fake_jpg.push(0xFF);
        fake_jpg.push(0xD9);
        tag.add_frame(Picture {
            mime_type: "image/jpeg".to_string(),
            picture_type: PictureType::CoverFront,
            description: "cover".to_string(),
            data: fake_jpg,
        });
        tag.write_to_path(path, id3::Version::Id3v23).unwrap();
    }
}

fn build_fixture_env() -> (TempDir, Config, String, String, String) {
    let tmp = TempDir::new().unwrap();
    let lib_dir = tmp.path().join("library");
    let data_dir = tmp.path().join("data");
    let thumbs_dir = data_dir.join("thumbs");
    let web_dir = tmp.path().join("web");
    fs::create_dir_all(&web_dir).unwrap();
    fs::write(
        web_dir.join("index.html"),
        "<!doctype html><title>GhostBox</title>",
    )
    .unwrap();
    // Large enough (>128B) to trigger pre-compression
    fs::write(
        web_dir.join("app.js"),
        "console.log('ghostbox-v2');
"
        .repeat(40),
    )
    .unwrap();
    fs::write(
        web_dir.join("app.css"),
        "body{background:#000;color:#fff}
"
        .repeat(20),
    )
    .unwrap();
    fs::write(
        web_dir.join("manifest.webmanifest"),
        r#"{"name":"GhostBox"}"#,
    )
    .unwrap();
    fs::write(web_dir.join("sw.js"), "// service worker").unwrap();
    fs::write(
        web_dir.join("icon-192.png"),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
    )
    .unwrap();
    fs::write(
        web_dir.join("icon-512.png"),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
    )
    .unwrap();

    let p1 = lib_dir.join("Synthwave-Library/Albums/Late Night/Cozy &amp; Warm.mp3");
    write_mp3(&p1, 50, true);

    let p2 = lib_dir.join("Podcasts/Tech/Drift Off.mp3");
    write_mp3(&p2, 40, false);

    let p3 = lib_dir.join("Ambient/Focus/Arc 1/Chapter One.mp3");
    write_mp3(&p3, 60, false);

    let id1 = hashlib_key(&p1.to_string_lossy());
    let id2 = hashlib_key(&p2.to_string_lossy());
    let id3 = hashlib_key(&p3.to_string_lossy());

    let cfg = Config {
        lib_dir,
        data_dir: data_dir.clone(),
        db_path: data_dir.join("ghostbox.db"),
        thumbs_dir,
        legacy_state_path: data_dir.join("ghostbox-state.json"),
        web_dir,
        bind_addr: "127.0.0.1".to_string(),
        port: 0,
        ffprobe_bin: "ffprobe".to_string(),
        fetch_cmd: String::new(),
        add_creator_cmd: String::new(),
        scan_interval_secs: 60,
        enable_bg_workers: false,
        art_cache_max_bytes: 8 * 1024 * 1024,
        worker_concurrency: 2,
        backup_dir: data_dir.join("backups"),
        backup_keep: 3,
        pfp_dir: data_dir.join("pfps"),
    };

    (tmp, cfg, id1, id2, id3)
}

#[test]
fn test_core_scan_classify_media_and_legacy_migration() {
    let (_tmp, cfg, id1, id2, id3) = build_fixture_env();

    fs::create_dir_all(&cfg.data_dir).unwrap();
    fs::write(
        &cfg.legacy_state_path,
        json!({
            "favs": [id1],
            "history": [id2],
            "playlists": {"Chill": [id1, id2]},
            "durations": {}
        })
        .to_string(),
    )
    .unwrap();

    let db = Db::open(&cfg.db_path).unwrap();
    let legacy = db.migrate_legacy(&cfg.legacy_state_path);
    assert!(scan(&db, &cfg.lib_dir, Some(&legacy)));
    assert!(!scan(&db, &cfg.lib_dir, None));

    let state = AppState::new(cfg.clone(), db.clone());
    assert_eq!(state.item_count(), 3);

    let i1 = state.item_by_id(&id1).unwrap();
    assert_eq!(i1.creator, "Synthwave");
    assert_eq!(i1.cat, "Albums");
    assert_eq!(i1.title, "Cozy & Warm");

    let i2 = state.item_by_id(&id2).unwrap();
    assert_eq!(i2.creator, "Podcasts");
    assert_eq!(i2.cat, "Tech");

    let i3 = state.item_by_id(&id3).unwrap();
    assert_eq!(i3.creator, "Ambient");
    assert_eq!(i3.cat, "Focus");

    let favs: Vec<String> = db.kv_get_or("favs", Vec::new());
    assert_eq!(favs, vec![id1.clone()]);

    let dur1 = probe_duration(Path::new(&i1.p), &cfg.ffprobe_bin);
    assert!((1.0..=2.0).contains(&dur1), "unexpected duration {dur1}");

    let (art1, ha1) = extract_art(&i1.id, Path::new(&i1.p), None, &cfg.thumbs_dir, &db);
    assert_eq!(ha1, 1);
    assert!(art1.unwrap().metadata().unwrap().len() > 500);

    let (art2, ha2) = extract_art(&i2.id, Path::new(&i2.p), None, &cfg.thumbs_dir, &db);
    assert_eq!(ha2, 0);
    assert!(art2.is_none());
    assert_eq!(
        cfg.thumbs_dir
            .join(format!("{}.jpg", i2.id))
            .metadata()
            .unwrap()
            .len(),
        0
    );

    fs::remove_file(&i3.p).unwrap();
    assert!(scan(&db, &cfg.lib_dir, None));
    state.reload_index();
    assert_eq!(state.item_count(), 2);
    assert!(state.item_by_id(&id3).is_none());

    // WAL checkpoint on shutdown succeeds cleanly
    db.wal_checkpoint_truncate();
}

#[tokio::test]
async fn test_http_routes_optimisations_and_security() {
    let (_tmp, cfg, id1, id2, id3) = build_fixture_env();
    let db = Db::open(&cfg.db_path).unwrap();
    scan(&db, &cfg.lib_dir, None);
    let state = AppState::new(cfg.clone(), db);
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let srv = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // 1. Static routes + pre-compressed br/gzip + ETag/304
    for (route, want_ct) in [
        ("/", "text/html"),
        ("/app.js", "text/javascript"),
        ("/app.css", "text/css"),
        ("/placeholder.svg", "image/svg+xml"),
        ("/manifest.webmanifest", "application/manifest+json"),
        ("/sw.js", "text/javascript"),
        ("/icon-192.png", "image/png"),
        ("/icon-512.png", "image/png"),
    ] {
        let r = http_get(addr, route).await;
        assert_eq!(r.status, 200, "route {route}");
        let ct = r.header("content-type").unwrap();
        assert!(ct.contains(want_ct), "route {route} ct={ct}");
        assert!(r.header("etag").is_some(), "route {route} missing etag");
    }

    let js_br = http_req(
        addr,
        Method::GET,
        "/app.js",
        &[("accept-encoding", "gzip, br")],
        None,
    )
    .await;
    assert_eq!(js_br.status, 200);
    assert_eq!(js_br.header("content-encoding"), Some("br"));
    assert_eq!(js_br.header("vary"), Some("Accept-Encoding"));
    let js_etag = js_br.header("etag").unwrap().to_string();

    let js_gz = http_req(
        addr,
        Method::GET,
        "/app.js",
        &[("accept-encoding", "gzip")],
        None,
    )
    .await;
    assert_eq!(js_gz.status, 200);
    assert_eq!(js_gz.header("content-encoding"), Some("gzip"));

    let js_304 = http_req(
        addr,
        Method::GET,
        "/app.js",
        &[("if-none-match", &js_etag)],
        None,
    )
    .await;
    assert_eq!(js_304.status, 304);

    // 2. /api/index.json pre-compressed br/gzip + ETag / 304
    let r = http_get(addr, "/api/index.json").await;
    assert_eq!(r.status, 200);
    let etag = r.header("etag").unwrap().to_string();
    let idx = r.json();
    assert_eq!(idx["items"].as_array().unwrap().len(), 3);
    assert!(idx["fetch"]["status"].is_string());
    assert!(idx["state"]["favs"].is_array());
    assert!(idx["state"]["playlists"].is_object());
    assert!(idx["state"]["smartplaylists"].is_array());

    let idx_br = http_req(
        addr,
        Method::GET,
        "/api/index.json",
        &[("accept-encoding", "br, gzip")],
        None,
    )
    .await;
    assert_eq!(idx_br.status, 200);
    assert_eq!(idx_br.header("content-encoding"), Some("br"));
    assert!(idx_br.body.len() < r.body.len());

    let idx_gz = http_req(
        addr,
        Method::GET,
        "/api/index.json",
        &[("accept-encoding", "gzip")],
        None,
    )
    .await;
    assert_eq!(idx_gz.status, 200);
    assert_eq!(idx_gz.header("content-encoding"), Some("gzip"));
    assert!(idx_gz.body.len() < r.body.len());

    let r304 = http_req(
        addr,
        Method::GET,
        "/api/index.json",
        &[("if-none-match", &etag)],
        None,
    )
    .await;
    assert_eq!(r304.status, 304);

    // 3. /audio: HEAD, full GET, ETag/Last-Modified, If-Range match & mismatch, Range 206, suffix, 416, dl=1, 404
    let head_a = http_req(addr, Method::HEAD, &format!("/audio?id={id1}"), &[], None).await;
    assert_eq!(head_a.status, 200);
    assert!(head_a.body.is_empty());
    assert_eq!(head_a.header("accept-ranges"), Some("bytes"));
    let audio_etag = head_a.header("etag").unwrap().to_string();
    assert!(head_a.header("last-modified").is_some());

    let full = http_get(addr, &format!("/audio?id={id1}")).await;
    assert_eq!(full.status, 200);
    let full_bytes = full.body;
    assert!(full_bytes.len() > 10_000);

    let r206 = http_req(
        addr,
        Method::GET,
        &format!("/audio?id={id1}"),
        &[("range", "bytes=0-255"), ("if-range", &audio_etag)],
        None,
    )
    .await;
    assert_eq!(r206.status, 206);
    assert_eq!(
        r206.header("content-range"),
        Some(format!("bytes 0-255/{}", full_bytes.len()).as_str())
    );
    assert_eq!(r206.body.as_ref(), &full_bytes[0..256]);

    // If-Range mismatch must ignore Range and return full 200
    let r_ir_miss = http_req(
        addr,
        Method::GET,
        &format!("/audio?id={id1}"),
        &[("range", "bytes=0-255"), ("if-range", r#""stale-etag""#)],
        None,
    )
    .await;
    assert_eq!(r_ir_miss.status, 200);
    assert_eq!(r_ir_miss.body.len(), full_bytes.len());

    let r_suffix = http_req(
        addr,
        Method::GET,
        &format!("/audio?id={id1}"),
        &[("range", "bytes=-100")],
        None,
    )
    .await;
    assert_eq!(r_suffix.status, 206);
    assert_eq!(
        r_suffix.body.as_ref(),
        &full_bytes[full_bytes.len() - 100..]
    );

    let r416 = http_req(
        addr,
        Method::GET,
        &format!("/audio?id={id1}"),
        &[("range", "bytes=99999999-")],
        None,
    )
    .await;
    assert_eq!(r416.status, 416);

    let r_dl = http_get(addr, &format!("/audio?id={id1}&dl=1")).await;
    assert_eq!(r_dl.status, 200);
    let cd = r_dl.header("content-disposition").unwrap();
    assert!(cd.starts_with("attachment; filename*=UTF-8''"), "cd={cd}");
    assert!(cd.ends_with(".mp3"), "cd={cd}");

    // 4. 20 concurrent Range streams
    let mut handles = Vec::new();
    for i in 0..20usize {
        let path = format!("/audio?id={id1}");
        let start = i * 500;
        let end = start + 499;
        let expected = full_bytes[start..=end].to_vec();
        handles.push(tokio::spawn(async move {
            let range = format!("bytes={start}-{end}");
            let resp = http_req(addr, Method::GET, &path, &[("range", &range)], None).await;
            assert_eq!(resp.status, 206);
            assert_eq!(resp.body.as_ref(), expected.as_slice());
        }));
    }
    for h in handles {
        h.await.unwrap();
    }

    // 5. /art RAM cache + ETag/304 + SVG placeholder
    let art_ok = http_get(addr, &format!("/art?id={id1}")).await;
    assert_eq!(art_ok.status, 200);
    assert_eq!(art_ok.header("content-type"), Some("image/jpeg"));
    let art_etag = art_ok.header("etag").unwrap().to_string();
    assert!(art_ok.body.len() > 500);

    let art_304 = http_req(
        addr,
        Method::GET,
        &format!("/art?id={id1}"),
        &[("if-none-match", &art_etag)],
        None,
    )
    .await;
    assert_eq!(art_304.status, 304);

    let art_ph = http_get(addr, &format!("/art?id={id2}")).await;
    assert_eq!(art_ph.status, 200);
    assert_eq!(art_ph.header("content-type"), Some("image/svg+xml"));
    let svg = art_ph.text();
    assert!(svg.contains("#a06bff") && svg.contains("#241c31") && svg.contains(">GB<"));

    // 6. /healthz telemetry
    let hz = http_get(addr, "/healthz").await.json();
    assert_eq!(hz["ok"], true);
    assert_eq!(hz["tracks"], 3);
    assert!(hz["art_cache_entries"].as_u64().unwrap() >= 1);
    assert!(hz["art_cache_bytes"].as_u64().unwrap() > 500);

    // 7. Favs, Plays, History, Playlists, SmartPlaylists, Progress, Search, Roulette, New
    assert_eq!(
        http_get(addr, &format!("/api/fav?id={id1}&on=1"))
            .await
            .json()["favs"],
        json!([id1])
    );
    // Mutation must invalidate index ETag
    assert_eq!(
        http_req(
            addr,
            Method::GET,
            "/api/index.json",
            &[("if-none-match", &etag)],
            None
        )
        .await
        .status,
        200
    );
    assert_eq!(
        http_get(addr, &format!("/api/fav?id={id1}&on=0"))
            .await
            .json()["favs"],
        json!([])
    );
    assert_eq!(
        http_get(addr, &format!("/api/play?id={id1}")).await.json()["plays"],
        1
    );
    assert_eq!(
        http_get(addr, &format!("/api/history?id={id1}"))
            .await
            .json()["ok"],
        true
    );

    assert_eq!(
        http_post_json(
            addr,
            "/api/playlist",
            json!({"action":"add","name":"Night","id":id1})
        )
        .await
        .json()["playlists"]["Night"],
        json!([id1])
    );
    assert_eq!(
        http_post_json(
            addr,
            "/api/smartplaylist",
            json!({"action":"create","name":"Calm","rule":{"creator":"Ambient","max":300}})
        )
        .await
        .json()["smartplaylists"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    http_post_json(
        addr,
        "/api/progress",
        json!({"client":"p1","id":id1,"pos":42.5}),
    )
    .await;
    assert_eq!(
        http_get(addr, "/api/progress?client=p1").await.json()["progress"]["pos"],
        42.5
    );
    assert_eq!(
        http_get(addr, "/api/search?q=chapter").await.json()["total"],
        1
    );
    assert_eq!(
        http_get(addr, "/api/roulette?cat=Focus").await.json()["item"]["id"],
        id3
    );
    assert_eq!(
        http_get(addr, "/api/new?since=0").await.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(http_get(addr, "/api/durations").await.json()["filled"], -1);

    // 7b. Bookmarks & Saved A-B Loops API + /api/index.json state
    let bm_add = http_post_json(
        addr,
        "/api/bookmarks",
        json!({"action":"add","id":id1,"pos":12.34,"label":"Favorite"}),
    )
    .await
    .json();
    let bm_list = bm_add["bookmarks"][&id1].as_array().unwrap();
    assert_eq!(bm_list.len(), 1);
    assert_eq!(bm_list[0]["pos"], 12.3);
    let bid = bm_list[0]["bid"].as_str().unwrap().to_string();
    assert_eq!(
        http_get(addr, "/api/bookmarks").await.json()["bookmarks"][&id1]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let lp_add = http_post_json(
        addr,
        "/api/loops",
        json!({"action":"add","id":id1,"a":5.0,"b":15.5,"label":"Hook"}),
    )
    .await
    .json();
    let lp_list = lp_add["loops"][&id1].as_array().unwrap();
    assert_eq!(lp_list.len(), 1);
    let lid = lp_list[0]["lid"].as_str().unwrap().to_string();
    assert_eq!(
        http_get(addr, "/api/loops").await.json()["loops"][&id1]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let idx_v4 = http_get(addr, "/api/index.json").await.json();
    assert_eq!(
        idx_v4["state"]["bookmarks"][&id1].as_array().unwrap().len(),
        1
    );
    assert_eq!(idx_v4["state"]["loops"][&id1].as_array().unwrap().len(), 1);

    let bm_del = http_post_json(
        addr,
        "/api/bookmarks",
        json!({"action":"delete","id":id1,"bid":bid}),
    )
    .await
    .json();
    assert!(bm_del["bookmarks"].get(&id1).is_none());
    let lp_del = http_post_json(
        addr,
        "/api/loops",
        json!({"action":"delete","id":id1,"lid":lid}),
    )
    .await
    .json();
    assert!(lp_del["loops"].get(&id1).is_none());

    // 7c. Global Samples API + MP3 Clip Export
    let sm_add = http_post_json(
        addr,
        "/api/samples",
        json!({"action":"add","id":id1,"a":0.1,"b":1.0,"label":"Intro Hook","loop_mode":true}),
    )
    .await
    .json();
    let sm_list = sm_add["samples"].as_array().unwrap();
    assert_eq!(sm_list.len(), 1);
    let sid = sm_list[0]["sid"].as_str().unwrap().to_string();
    assert_eq!(
        http_get(addr, "/api/samples").await.json()["samples"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let idx_sm = http_get(addr, "/api/index.json").await.json();
    assert_eq!(idx_sm["state"]["samples"].as_array().unwrap().len(), 1);

    let exp = http_get(
        addr,
        &format!("/api/sample-export?id={id1}&a=0.1&b=1.0&name=Intro"),
    )
    .await;
    assert_eq!(exp.status, 200);
    assert!(exp.header("content-type").unwrap().contains("audio/mpeg"));
    assert!(exp
        .header("content-disposition")
        .unwrap()
        .contains("attachment"));
    assert!(!exp.body.is_empty());

    let sm_del = http_post_json(addr, "/api/samples", json!({"action":"delete","sid":sid}))
        .await
        .json();
    assert_eq!(sm_del["samples"].as_array().unwrap().len(), 0);

    // 7d. Waveform scrubber endpoint (100 bins + cached) & Custom Tags API
    let wf1 = http_get(addr, &format!("/api/waveform?id={id1}&bins=100")).await;
    assert_eq!(wf1.status, 200);
    let wf1_j = wf1.json();
    assert_eq!(wf1_j["bins"].as_array().unwrap().len(), 100);
    // Second call hits SQLite waveforms cache
    let wf2 = http_get(addr, &format!("/api/waveform?id={id1}&bins=100")).await;
    assert_eq!(wf2.status, 200);
    assert_eq!(wf2.json()["bins"].as_array().unwrap().len(), 100);
    let etag = wf1.header("etag").unwrap_or("").to_string();
    assert!(etag.starts_with("W/\"wf-"), "etag={etag}");
    assert!(etag.contains("-100"), "etag={etag}");
    assert_eq!(
        wf1.header("cache-control").unwrap_or(""),
        "private, max-age=604800, stale-while-revalidate=86400"
    );
    let wf304 = http_req(
        addr,
        Method::GET,
        &format!("/api/waveform?id={id1}&bins=100"),
        &[("if-none-match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(wf304.status, 304);
    assert!(wf304.body.is_empty());

    let rev_before = http_get(addr, "/healthz").await.json()["rev"]
        .as_u64()
        .unwrap();
    http_post_json(
        addr,
        "/api/progress",
        json!({"client":"p-rev","id":id1,"pos":12.0}),
    )
    .await;
    http_post_json(
        addr,
        "/api/progress",
        json!({"client":"p-rev","id":id1,"pos":18.5}),
    )
    .await;
    let rev_after = http_get(addr, "/healthz").await.json()["rev"]
        .as_u64()
        .unwrap();
    assert_eq!(
        rev_before, rev_after,
        "progress timestamp saves must not rebuild the index"
    );

    let t_add = http_post_json(
        addr,
        "/api/tags",
        json!({"action":"add","id":id1,"tag":"  Chill  "}),
    )
    .await
    .json();
    assert_eq!(t_add["tags"][&id1], json!(["chill"]));
    let t_set = http_post_json(
        addr,
        "/api/tags",
        json!({"action":"set","id":id1,"tags":["Sleep","ASMR","sleep"]}),
    )
    .await
    .json();
    assert_eq!(t_set["tags"][&id1], json!(["asmr", "sleep"]));
    let idx_tg = http_get(addr, "/api/index.json").await.json();
    assert_eq!(idx_tg["state"]["tags"][&id1], json!(["asmr", "sleep"]));
    let t_rm = http_post_json(
        addr,
        "/api/tags",
        json!({"action":"remove","id":id1,"tag":"asmr"}),
    )
    .await
    .json();
    assert_eq!(t_rm["tags"][&id1], json!(["sleep"]));

    // 8. Hardening: path traversal & body size limit (>256 KB)
    for bad in [
        "/../etc/passwd",
        "/%2e%2e/Cargo.toml",
        "/audio?id=../../etc/passwd",
        "/art?id=../../etc/passwd",
    ] {
        assert_eq!(http_get(addr, bad).await.status, 404, "bad path {bad}");
    }

    let huge = Bytes::from(format!(
        r#"{{"action":"create","name":"{}"}}"#,
        "x".repeat(300 * 1024)
    ));
    let r_huge = http_req(
        addr,
        Method::POST,
        "/api/playlist",
        &[],
        Some((huge, "application/json")),
    )
    .await;
    assert_eq!(r_huge.status, 413);

    srv.abort();
}

#[tokio::test]
async fn test_listening_history_and_play_counts() {
    let (_tmp, cfg, id1, id2, _id3) = build_fixture_env();
    let db = Db::open(&cfg.db_path).unwrap();
    scan(&db, &cfg.lib_dir, None);
    let state = AppState::new(cfg.clone(), db);
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let empty = http_get(addr, "/api/history").await;
    assert_eq!(empty.status, 200);
    assert_eq!(empty.json()["history"].as_array().unwrap().len(), 0);

    let rec1 = http_post_json(
        addr,
        "/api/history",
        json!({"action": "record", "id": id1, "pos": 0, "dur": 12}),
    )
    .await;
    assert_eq!(rec1.status, 200);
    let h1 = rec1.json();
    assert_eq!(h1["history"].as_array().unwrap().len(), 1);
    assert_eq!(h1["history"][0]["id"], id1);
    let hid1 = h1["history"][0]["hid"].as_str().unwrap().to_string();
    assert!(h1["history"][0]["ts"].as_i64().unwrap() > 0);

    // Same track within 60s updates the top entry instead of duplicating.
    let rec1b = http_post_json(
        addr,
        "/api/history",
        json!({"action": "record", "id": id1, "pos": 4, "dur": 12}),
    )
    .await;
    assert_eq!(rec1b.status, 200);
    let h1b = rec1b.json();
    assert_eq!(h1b["history"].as_array().unwrap().len(), 1);
    assert_eq!(h1b["history"][0]["hid"], hid1);
    assert_eq!(h1b["history"][0]["pos"], 4.0);

    let rec2 = http_post_json(
        addr,
        "/api/history",
        json!({"action": "record", "id": id2, "pos": 1, "dur": 9}),
    )
    .await;
    assert_eq!(rec2.status, 200);
    let h2 = rec2.json();
    assert_eq!(h2["history"].as_array().unwrap().len(), 2);
    assert_eq!(h2["history"][0]["id"], id2);
    assert_eq!(h2["history"][1]["id"], id1);
    let hid2 = h2["history"][0]["hid"].as_str().unwrap().to_string();

    let idx = http_get(addr, "/api/index.json").await;
    assert_eq!(idx.status, 200);
    let state = &idx.json()["state"];
    assert_eq!(state["history"].as_array().unwrap().len(), 2);
    assert_eq!(state["history"][0]["id"], id2);
    assert!(state["recent"].is_array());

    let del = http_post_json(
        addr,
        "/api/history",
        json!({"action": "delete", "hid": hid2}),
    )
    .await;
    assert_eq!(del.status, 200);
    let hd = del.json();
    assert_eq!(hd["history"].as_array().unwrap().len(), 1);
    assert_eq!(hd["history"][0]["hid"], hid1);

    let clr = http_post_json(addr, "/api/history", json!({"action": "clear"})).await;
    assert_eq!(clr.status, 200);
    assert_eq!(clr.json()["history"].as_array().unwrap().len(), 0);

    // Play counts persist and increment once per request; clients guard sessions.
    let p1 = http_get(addr, &format!("/api/play?id={id1}")).await;
    assert_eq!(p1.status, 200);
    assert_eq!(p1.json()["plays"], 1);
    let p2 = http_get(addr, &format!("/api/play?id={id1}")).await;
    assert_eq!(p2.json()["plays"], 2);
    let p3 = http_get(addr, &format!("/api/play?id={id2}")).await;
    assert_eq!(p3.json()["plays"], 1);
    let idx2 = http_get(addr, "/api/index.json").await;
    let plays = &idx2.json()["state"]["plays"];
    assert_eq!(plays[&id1], 2);
    assert_eq!(plays[&id2], 1);

    srv.abort();
}

#[tokio::test]
async fn test_backup_export_and_restore() {
    let (_tmp, cfg, id1, id2, _id3) = build_fixture_env();
    let db = Db::open(&cfg.db_path).unwrap();
    scan(&db, &cfg.lib_dir, None);
    let state = AppState::new(cfg.clone(), db);
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let fav = http_get(addr, &format!("/api/fav?id={id1}&on=1")).await;
    assert_eq!(fav.status, 200);
    let play = http_get(addr, &format!("/api/play?id={id1}")).await;
    assert_eq!(play.status, 200);
    let hist = http_post_json(
        addr,
        "/api/history",
        json!({"action": "record", "id": id2, "pos": 2, "dur": 8}),
    )
    .await;
    assert_eq!(hist.status, 200);
    let tag = http_post_json(
        addr,
        "/api/tags",
        json!({"action": "add", "id": id1, "tag": "backup"}),
    )
    .await;
    assert_eq!(tag.status, 200, "{}", tag.text());

    let exported = http_get(addr, "/api/backup").await;
    assert_eq!(exported.status, 200);
    let cd = exported.header("content-disposition").unwrap_or("");
    assert!(cd.contains("ghostbox-backup.json"), "{cd}");
    let backup = exported.json();
    assert_eq!(backup["version"], "0.4.2");
    assert!(backup["exported_at"].as_i64().unwrap() > 0);
    assert!(backup["state"]["favs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == &json!(id1)));
    assert_eq!(backup["state"]["plays"][&id1], 1);
    assert_eq!(backup["state"]["history"][0]["id"], id2);

    // Mutate state after export.
    let unfav = http_get(addr, &format!("/api/fav?id={id1}&on=0")).await;
    assert_eq!(unfav.status, 200);
    let cleared = http_post_json(addr, "/api/history", json!({"action": "clear"})).await;
    assert_eq!(cleared.status, 200);

    let restored = http_post_json(addr, "/api/backup", backup.clone()).await;
    assert_eq!(restored.status, 200, "{}", restored.text());
    let rr = restored.json();
    assert_eq!(rr["ok"], true);
    let keys = rr["keys"].as_array().unwrap();
    assert!(keys.iter().any(|k| k == "favs"));
    assert!(keys.iter().any(|k| k == "history"));

    let idx = http_get(addr, "/api/index.json").await.json();
    let st = &idx["state"];
    assert!(st["favs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == &json!(id1)));
    assert_eq!(st["plays"][&id1], 1);
    assert_eq!(st["history"][0]["id"], id2);
    assert!(st["tags"][&id1]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "backup"));

    let bad = http_post_json(addr, "/api/backup", json!({"nope": true})).await;
    assert_eq!(bad.status, 400);

    srv.abort();
}
