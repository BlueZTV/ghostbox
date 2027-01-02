use crate::cache::PrecompressedBlob;
use crate::media::{extract_art, make_small_thumb};
use crate::scanner::{scan, TrackItem};
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::process::Command;
use tokio_util::io::ReaderStream;

pub const PLACEHOLDER_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="160"><rect width="160" height="160" rx="14" fill="#241c31"/><text x="80" y="98" font-family="system-ui,sans-serif" font-size="52" font-weight="700" fill="#a06bff" text-anchor="middle">GB</text></svg>"##;

static PLACEHOLDER_BLOB: OnceLock<PrecompressedBlob> = OnceLock::new();

fn placeholder_blob() -> &'static PrecompressedBlob {
    PLACEHOLDER_BLOB.get_or_init(|| {
        PrecompressedBlob::build(
            r#"W/"gb-placeholder-v1""#.to_string(),
            PLACEHOLDER_SVG.to_vec(),
            true,
        )
    })
}

/// RFC 5987 / Python urllib.parse.quote safe set for Content-Disposition filename*
const RFC5987_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const MAX_JSON_BODY_BYTES: usize = 256 * 1024;
const AUDIO_STREAM_CHUNK_BYTES: usize = 128 * 1024;

fn unix_now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn build_router(state: AppState) -> Router {
    let post_routes = Router::new()
        .route("/api/playlist", post(api_playlist_post))
        .route("/api/smartplaylist", post(api_smartplaylist_post))
        .route(
            "/api/progress",
            get(api_progress_get).post(api_progress_post),
        )
        .route(
            "/api/bookmarks",
            get(api_bookmarks_get).post(api_bookmarks_post),
        )
        .route("/api/loops", get(api_loops_get).post(api_loops_post))
        .route("/api/samples", get(api_samples_get).post(api_samples_post))
        .route("/api/tags", get(api_tags_get).post(api_tags_post))
        .route("/api/fetch", get(api_fetch_get).post(api_fetch_post))
        .route(
            "/api/addcreator",
            get(api_addcreator_get).post(api_addcreator_post),
        )
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES));

    Router::new()
        .route("/", get(static_index).head(static_index))
        .route("/app.js", get(static_app_js).head(static_app_js))
        .route("/app.css", get(static_app_css).head(static_app_css))
        .route(
            "/placeholder.svg",
            get(placeholder_svg).head(placeholder_svg),
        )
        .route(
            "/manifest.webmanifest",
            get(static_manifest).head(static_manifest),
        )
        .route("/sw.js", get(static_sw).head(static_sw))
        .route("/icon-192.png", get(icon_192).head(icon_192))
        .route("/loop.gif", get(static_loop_gif).head(static_loop_gif))
        .route("/icon-180.png", get(icon_180).head(icon_180))
        .route("/icon-512.png", get(icon_512).head(icon_512))
        .route("/api/index.json", get(api_index_json).head(api_index_json))
        .route("/api/durations", get(api_durations))
        .route("/api/rescan", get(api_rescan).post(api_rescan))
        .route(
            "/api/settings",
            get(api_settings_get).post(api_settings_post),
        )
        .route("/api/listen", get(api_listen).post(api_listen))
        .route("/api/fav", get(api_fav))
        .route("/api/rate", get(api_rate))
        .route("/api/dj", get(api_dj))
        .route("/api/dj/stats", get(api_dj_stats))
        .route("/api/heatmap", get(api_heatmap))
        .route("/api/mark", get(api_mark))
        .route("/api/rgscan", get(api_rgscan_get).post(api_rgscan_post))
        .route("/api/rg/pending", get(api_rg_pending))
        .route("/api/rgbatch", post(api_rgbatch_post))
        .route("/api/cleanup/dupes", get(api_cleanup_dupes))
        .route("/api/cleanup/missingart", get(api_cleanup_missing))
        .route("/api/deletefile", post(api_deletefile_post))
        .route("/api/captions", get(api_captions).post(api_captions_post))
        .route("/api/captions/pending", get(api_captions_pending))
        .route("/api/capsearch", get(api_capsearch))
        .route("/api/history", get(api_history).post(api_history_post))
        .route("/api/backup", get(api_backup_get).post(api_backup_post))
        .route("/api/play", get(api_play))
        .route(
            "/api/telemetry",
            get(api_telemetry_get).post(api_telemetry_post),
        )
        .route("/api/roulette", get(api_roulette))
        .route("/api/new", get(api_new))
        .route("/api/search", get(api_search))
        .route("/api/playlists", get(api_playlists))
        .route("/api/fetch/status", get(api_fetch_status))
        .route("/api/addcreator/status", get(api_addcreator_status))
        .route("/audio", get(audio_stream).head(audio_stream))
        .route("/api/sample-export", get(api_sample_export))
        .route("/api/waveform", get(api_waveform))
        .route("/art", get(art_handler).head(art_handler))
        .route("/health", get(health))
        .route("/healthz", get(healthz))
        .merge(post_routes)
        .layer(axum::middleware::from_fn(security_headers))
        .with_state(state)
}

fn json_no_cache(val: Value) -> Response {
    let mut resp = Json(val).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

/// Serialize a typed struct directly to JSON bytes without building an intermediate serde_json::Value tree.
fn json_typed_no_cache<T: Serialize>(val: &T) -> Response {
    let bytes = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_LENGTH, bytes.len())
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(bytes))
        .unwrap()
}

#[derive(Serialize)]
struct SearchResp {
    items: Vec<Arc<TrackItem>>,
    total: usize,
}

#[derive(Serialize)]
struct NewResp {
    items: Vec<serde_json::Value>,
    now: f64,
}

#[derive(Serialize)]
struct RouletteResp {
    item: Option<Arc<TrackItem>>,
}

#[derive(Serialize)]
struct PlaylistsResp {
    playlists: HashMap<String, Vec<String>>,
}

fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    inm.split(',').any(|part| {
        let p = part.trim();
        p == "*" || p == etag || p.strip_prefix("W/") == etag.strip_prefix("W/")
    })
}

fn serve_precompressed_blob(
    blob: &PrecompressedBlob,
    mime: &'static str,
    cache: &'static str,
    method: Method,
    headers: &HeaderMap,
) -> Response {
    if etag_matches(headers, &blob.etag) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, &blob.etag)
            .header(header::CACHE_CONTROL, cache)
            .header(header::VARY, "Accept-Encoding")
            .body(Body::empty())
            .unwrap();
    }

    let ae = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok());
    let (encoding, bytes) = blob.select(ae);

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, bytes.len())
        .header(header::CACHE_CONTROL, cache)
        .header(header::ETAG, &blob.etag)
        .header(header::VARY, "Accept-Encoding");

    if let Some(enc) = encoding {
        builder = builder.header(header::CONTENT_ENCODING, enc);
    }

    if method == Method::HEAD {
        builder.body(Body::empty()).unwrap()
    } else {
        builder.body(Body::from(bytes)).unwrap()
    }
}

async fn serve_static_cached(
    st: &AppState,
    filename: &'static str,
    mime: &'static str,
    cache: &'static str,
    compress: bool,
    method: Method,
    headers: &HeaderMap,
) -> Response {
    let sc = st.static_cache.clone();
    let web_dir = st.config.web_dir.clone();
    let blob = tokio::task::spawn_blocking(move || sc.get_or_load(&web_dir, filename, compress))
        .await
        .ok()
        .flatten();
    match blob {
        Some(b) => serve_precompressed_blob(&b, mime, cache, method, headers),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn static_index(State(st): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    serve_static_cached(
        &st,
        "index.html",
        "text/html; charset=utf-8",
        "no-cache",
        true,
        method,
        &headers,
    )
    .await
}

async fn static_app_js(State(st): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    serve_static_cached(
        &st,
        "app.js",
        "text/javascript",
        "no-cache",
        true,
        method,
        &headers,
    )
    .await
}

async fn static_app_css(
    State(st): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    serve_static_cached(
        &st, "app.css", "text/css", "no-cache", true, method, &headers,
    )
    .await
}

async fn static_manifest(
    State(st): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    serve_static_cached(
        &st,
        "manifest.webmanifest",
        "application/manifest+json",
        "no-cache",
        true,
        method,
        &headers,
    )
    .await
}

async fn static_sw(State(st): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    serve_static_cached(
        &st,
        "sw.js",
        "text/javascript",
        "no-cache",
        true,
        method,
        &headers,
    )
    .await
}

async fn placeholder_svg(method: Method, headers: HeaderMap) -> Response {
    serve_precompressed_blob(
        placeholder_blob(),
        "image/svg+xml",
        "max-age=86400",
        method,
        &headers,
    )
}

async fn static_loop_gif(
    State(st): State<AppState>,
    method: Method,
    _headers: HeaderMap,
) -> Response {
    // Optional user-supplied loop.gif: first in the data directory, then in the web directory.
    let candidates = [
        st.config.data_dir.join("loop.gif"),
        st.config.web_dir.join("loop.gif"),
    ];
    let Some(path) = candidates.into_iter().find(|p| p.is_file()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let len = bytes.len();
    let mut resp = Response::new(if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes)
    });
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/gif"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&len.to_string()).unwrap_or(HeaderValue::from_static("0")),
    );
    resp
}

async fn icon_192(State(st): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    serve_static_cached(
        &st,
        "icon-192.png",
        "image/png",
        "max-age=86400",
        false,
        method,
        &headers,
    )
    .await
}

async fn icon_180(State(st): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    serve_static_cached(
        &st,
        "icon-180.png",
        "image/png",
        "max-age=86400",
        false,
        method,
        &headers,
    )
    .await
}

async fn icon_512(State(st): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    serve_static_cached(
        &st,
        "icon-512.png",
        "image/png",
        "max-age=86400",
        false,
        method,
        &headers,
    )
    .await
}

async fn health() -> Response {
    json_no_cache(json!({"ok": true}))
}

async fn healthz(State(st): State<AppState>) -> Response {
    let (art_entries, art_bytes) = st.art_cache.stats();
    let pending_durations = st.db.count_missing_durations();
    let pending_thumbs = st.db.count_unprobed_art();
    json_no_cache(json!({
        "ok": true,
        "uptime_s": st.started_at.elapsed().as_secs(),
        "tracks": st.item_count(),
        "rev": st.current_revision(),
        "art_cache_entries": art_entries,
        "art_cache_bytes": art_bytes,
        "pending_durations": pending_durations,
        "pending_thumbs": pending_thumbs,
    }))
}

async fn api_index_json(
    State(st): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let blob = st.get_index_blob_cached();
    serve_precompressed_blob(&blob, "application/json", "no-cache", method, &headers)
}

#[derive(Deserialize, Default)]
struct ListenBody {
    secs: Option<f64>,
}

/// Accumulate actually-played seconds per local calendar day (for the stats heatmap).
async fn api_listen(
    State(st): State<AppState>,
    method: Method,
    body: Option<Json<ListenBody>>,
) -> Response {
    if method == Method::GET {
        let days = st
            .db
            .kv_get_or::<HashMap<String, f64>>("listendays", HashMap::new());
        return json_no_cache(json!({"days": days}));
    }
    let secs = body.and_then(|b| b.0.secs).unwrap_or(0.0);
    if !secs.is_finite() || secs <= 0.0 {
        return json_no_cache(json!({"ok": false}));
    }
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let add = secs.min(600.0); // clamp one request to 10 min
    st.db
        .kv_update("listendays", HashMap::<String, f64>::new(), |m| {
            let e = m.entry(day).or_insert(0.0);
            *e = (*e + add).min(86400.0);
        });
    json_no_cache(json!({"ok": true}))
}

#[derive(Deserialize, Default)]
struct SettingsBody {
    cover_fallback: Option<String>,
}

async fn api_settings_get(State(st): State<AppState>) -> Response {
    let mut s = st
        .db
        .kv_get_or::<serde_json::Value>("settings", json!({"cover_fallback": "gb"}));
    if s.get("cover_fallback").is_none() {
        s["cover_fallback"] = json!("gb");
    }
    json_no_cache(s)
}

async fn api_settings_post(
    State(st): State<AppState>,
    body: Option<Json<SettingsBody>>,
) -> Response {
    let fb = body
        .and_then(|b| b.0.cover_fallback)
        .unwrap_or_else(|| "gb".to_string());
    let fb = if fb == "creator" { "creator" } else { "gb" };
    let _ = st
        .db
        .kv_update("settings", json!({"cover_fallback": "gb"}), |s| {
            s["cover_fallback"] = json!(fb);
        });
    json_no_cache(json!({"ok": true, "cover_fallback": fb}))
}

/// Manual "Rescan Library": wakes the incremental scanner immediately.
async fn api_rescan(State(st): State<AppState>) -> Response {
    st.request_rescan();
    json_no_cache(json!({"ok": true, "requested": true}))
}

async fn api_durations(State(st): State<AppState>) -> Response {
    let left = st.db.count_missing_durations();
    json_no_cache(json!({"filled": -1, "left": left}))
}

/// Parse an HTTP Range: bytes=... header.
/// Supports bytes=A-B, bytes=A-, and suffix bytes=-B.
pub fn parse_range(header_val: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let s = header_val.trim();
    let rest = s.strip_prefix("bytes=")?;
    let first = rest.split(',').next()?.trim();
    let (a_str, b_str) = first.split_once('-')?;

    if size == 0 {
        return Some(Err(()));
    }

    if a_str.is_empty() && b_str.is_empty() {
        return None;
    }

    if a_str.is_empty() {
        let suffix: u64 = b_str.parse().ok()?;
        if suffix == 0 {
            return Some(Err(()));
        }
        let start = size.saturating_sub(suffix);
        return Some(Ok((start, size - 1)));
    }

    let start: u64 = a_str.parse().ok()?;
    let end: u64 = if b_str.is_empty() {
        size - 1
    } else {
        b_str.parse::<u64>().ok()?.min(size - 1)
    };

    if start >= size || start > end {
        return Some(Err(()));
    }
    Some(Ok((start, end)))
}

fn if_range_allows_partial(headers: &HeaderMap, etag: &str, last_modified: &str) -> bool {
    let Some(ir) = headers.get(header::IF_RANGE).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let ir = ir.trim();
    ir == etag || ir == last_modified
}

async fn stream_file(
    path: &Path,
    mime: &'static str,
    cache: &'static str,
    download_name: Option<String>,
    head_only: bool,
    headers: &HeaderMap,
) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) if m.is_file() => m,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let size = meta.len();
    let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
    let mtime_secs = mtime
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let etag = format!(r#""au-{mtime_secs}-{size}""#);
    let last_modified = httpdate::fmt_http_date(mtime);

    let use_range = if_range_allows_partial(headers, &etag, &last_modified);

    let (status, start, end) = if use_range {
        if let Some(rng_hdr) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
            match parse_range(rng_hdr, size) {
                Some(Ok((s, e))) => (StatusCode::PARTIAL_CONTENT, s, e),
                Some(Err(())) => {
                    return Response::builder()
                        .status(StatusCode::RANGE_NOT_SATISFIABLE)
                        .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                        .header(header::CONTENT_LENGTH, "0")
                        .body(Body::empty())
                        .unwrap();
                }
                None => (StatusCode::OK, 0, size.saturating_sub(1)),
            }
        } else {
            (StatusCode::OK, 0, size.saturating_sub(1))
        }
    } else {
        (StatusCode::OK, 0, size.saturating_sub(1))
    };

    let content_len = if size == 0 { 0 } else { end - start + 1 };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len)
        .header(header::CACHE_CONTROL, cache)
        .header(header::ETAG, &etag)
        .header(header::LAST_MODIFIED, &last_modified);

    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"));
    }

    if let Some(dn) = download_name {
        let encoded = utf8_percent_encode(&dn, RFC5987_ENCODE_SET).to_string();
        let cd = HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{encoded}"))
            .unwrap_or_else(|_| HeaderValue::from_static(r#"attachment; filename="track.mp3""#));
        builder = builder.header(header::CONTENT_DISPOSITION, cd);
    }

    if head_only || content_len == 0 {
        return builder.body(Body::empty()).unwrap();
    }

    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    let limited = file.take(content_len);
    let stream = ReaderStream::with_capacity(limited, AUDIO_STREAM_CHUNK_BYTES);
    builder.body(Body::from_stream(stream)).unwrap()
}

fn sanitize_download_filename(title: &str) -> String {
    let mut cleaned = String::with_capacity(title.len());
    for ch in title.chars() {
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || !ch.is_ascii() {
            // non-ASCII (hearts, emoji, smart quotes) is invalid inside the HTTP
            // Content-Disposition filename="…" quoted-string and panicked the handler
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim();
    let truncated: String = trimmed.chars().take(180).collect();
    let base = if truncated.is_empty() {
        "track".to_string()
    } else {
        truncated
    };
    format!("{base}.mp3")
}

fn path_of(item: &TrackItem, lib_dir: &Path) -> PathBuf {
    if !item.p.is_empty() {
        PathBuf::from(&item.p)
    } else {
        lib_dir.join(&item.rel)
    }
}

#[derive(Deserialize)]
struct AudioQuery {
    id: Option<String>,
    dl: Option<String>,
}

async fn audio_stream(
    State(st): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(q): Query<AudioQuery>,
) -> Response {
    let id = q.id.unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = path_of(&item, &st.config.lib_dir);
    let dl = if q.dl.as_deref() == Some("1") {
        Some(sanitize_download_filename(&item.title))
    } else {
        None
    };
    stream_file(
        &path,
        "audio/mpeg",
        "no-cache",
        dl,
        method == Method::HEAD,
        &headers,
    )
    .await
}

#[derive(Deserialize)]
struct IdQuery {
    id: Option<String>,
    fb: Option<String>,
    s: Option<String>,
}

/// Serve the creator's profile picture for no-art tracks when the client asked
/// for it (`/art?id=...&fb=creator` and a `<pfp_dir>/<Creator>.jpg` exists).
async fn creator_pfp(pfp_dir: &std::path::Path, creator: &str) -> Option<Vec<u8>> {
    let safe: String = creator
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    for ext in ["jpg", "jpeg", "png"] {
        let f = pfp_dir.join(format!("{safe}.{ext}"));
        if let Ok(raw) = tokio::fs::read(&f).await {
            if raw.len() > 100 {
                return Some(raw);
            }
        }
    }
    None
}

fn serve_art_bytes(etag: &str, data: Bytes, method: Method, headers: &HeaderMap) -> Response {
    if etag_matches(headers, etag) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, etag)
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .body(Body::empty())
            .unwrap();
    }
    let builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/jpeg")
        .header(header::CONTENT_LENGTH, data.len())
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .header(header::ETAG, etag);
    if method == Method::HEAD {
        builder.body(Body::empty()).unwrap()
    } else {
        builder.body(Body::from(data)).unwrap()
    }
}

/// Resolve the on-disk path of a track's full-size extracted cover, running the
/// APIC extraction on the blocking pool when needed. None when the track has no art.
async fn ensure_big_art_path(st: &AppState, item: &TrackItem) -> Option<std::path::PathBuf> {
    let cached = st.config.thumbs_dir.join(format!("{}.jpg", item.id));
    if let Ok(meta) = tokio::fs::metadata(&cached).await {
        if meta.len() > 500 {
            return Some(cached);
        }
        if meta.len() == 0 {
            return None; // known no-art marker
        }
    }
    let st2 = st.clone();
    let item_id = item.id.clone();
    let src_path = path_of(item, &st.config.lib_dir);
    let known_ha = item.ha;
    let res = tokio::task::spawn_blocking(move || {
        let (art_path, ha) = extract_art(
            &item_id,
            &src_path,
            known_ha,
            &st2.config.thumbs_dir,
            &st2.db,
        );
        st2.update_item_art(&item_id, ha);
        st2.bump_revision();
        art_path
    })
    .await
    .ok()
    .flatten()?;
    if tokio::fs::metadata(&res)
        .await
        .map(|m| m.len() > 500)
        .unwrap_or(false)
    {
        Some(res)
    } else {
        None
    }
}

async fn art_handler(
    State(st): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(q): Query<IdQuery>,
) -> Response {
    let id = q.id.unwrap_or_default();
    let fb_creator = q.fb.as_deref() == Some("creator");
    let small = q.s.as_deref() == Some("1");
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    if item.ha == Some(0) {
        if fb_creator {
            if let Some(pfp) = creator_pfp(&st.config.pfp_dir, &item.creator).await {
                return ([(header::CONTENT_TYPE, "image/jpeg")], pfp).into_response();
            }
        }
        return placeholder_svg(method, headers).await;
    }

    let cache_key = if small {
        format!("{}-s", id)
    } else {
        id.clone()
    };
    if let Some(entry) = st.art_cache.get(&cache_key) {
        return serve_art_bytes(&entry.etag, entry.bytes, method, &headers);
    }

    let Some(big_path) = ensure_big_art_path(&st, &item).await else {
        if fb_creator {
            if let Some(pfp) = creator_pfp(&st.config.pfp_dir, &item.creator).await {
                return ([(header::CONTENT_TYPE, "image/jpeg")], pfp).into_response();
            }
        }
        return placeholder_svg(method, headers).await;
    };

    if small {
        let small_path = st.config.thumbs_dir.join(format!("{}-s.jpg", id));
        // Fast path: usually pre-generated by extract_art -> no blocking task.
        let exists = tokio::fs::metadata(&small_path)
            .await
            .map(|m| m.len() > 500)
            .unwrap_or(false);
        let made = if exists {
            true
        } else {
            let big = big_path.clone();
            let small2 = small_path.clone();
            tokio::task::spawn_blocking(move || make_small_thumb(&big, &small2))
                .await
                .unwrap_or(false)
        };
        if made {
            if let Ok(raw) = tokio::fs::read(&small_path).await {
                let entry = st.art_cache.insert(cache_key, Bytes::from(raw));
                return serve_art_bytes(&entry.etag, entry.bytes, method, &headers);
            }
        }
        // Small variant failed (no ffmpeg?) — fall through and serve the full cover.
    }

    if let Ok(raw) = tokio::fs::read(&big_path).await {
        let entry = st.art_cache.insert(id, Bytes::from(raw));
        return serve_art_bytes(&entry.etag, entry.bytes, method, &headers);
    }

    if fb_creator {
        if let Some(pfp) = creator_pfp(&st.config.pfp_dir, &item.creator).await {
            return ([(header::CONTENT_TYPE, "image/jpeg")], pfp).into_response();
        }
    }
    placeholder_svg(method, headers).await
}

#[derive(Deserialize)]
struct FavQuery {
    id: Option<String>,
    on: Option<String>,
}

async fn api_fav(State(st): State<AppState>, Query(q): Query<FavQuery>) -> Response {
    let id = q.id.unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let on = q.on.as_deref().unwrap_or("1") == "1";
    let favs: Vec<String> = st.db.kv_update("favs", Vec::new(), |favs| {
        if on {
            if !favs.contains(&item.id) {
                favs.push(item.id.clone());
            }
        } else {
            favs.retain(|x| x != &item.id);
        }
    });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "favs": favs}))
}

#[derive(Deserialize)]
struct RateQuery {
    id: Option<String>,
    v: Option<String>,
}

/// Thumbs up / thumbs down per track: v=1 likes, v=-1 dislikes, v=0 clears.
async fn api_rate(State(st): State<AppState>, Query(q): Query<RateQuery>) -> Response {
    let id = q.id.unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let v: i64 = match q.v.as_deref() {
        Some("1") => 1,
        Some("-1") => -1,
        _ => 0,
    };
    let ratings: HashMap<String, i64> =
        st.db
            .kv_update("ratings", HashMap::<String, i64>::new(), |r| {
                if v == 0 {
                    r.remove(&item.id);
                } else {
                    r.insert(item.id.clone(), v);
                }
            });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "v": v, "n": ratings.len()}))
}

/// DJ model: score every track 0..1 from local playback telemetry (completion rate,
/// skip rate, favourites, thumbs, recency) plus a per-creator affinity prior, and
/// exclude disliked tracks (rating -1 => s = -1). Cached in kv "dj_model", rebuilt
/// lazily when older than 6 h so the schedule is: every 6 hours of activity, or on
/// demand by deleting the kv / bumping events.
async fn api_dj(State(st): State<AppState>) -> Response {
    let cached = st
        .db
        .kv_get_or::<serde_json::Value>("dj_model", serde_json::Value::Null);
    let built = cached.get("built").and_then(|v| v.as_i64()).unwrap_or(0);
    let now = unix_now_ms();
    if !cached.is_null() && now - built < DJ_MODEL_TTL_MS {
        return json_no_cache(json!({"ok": true, "model": cached}));
    }
    let model = build_dj_model(&st);
    st.db.kv_set("dj_model", &model);
    json_no_cache(json!({"ok": true, "model": model}))
}

const DJ_MODEL_TTL_MS: i64 = 6 * 3600 * 1000;

/// DJ model v2: a small pairwise logistic model trained on local playback events
/// (completed vs skipped plays) over creator / category / series / tag / duration /
/// hour-of-day / transcript-keyword features, blended with the per-track heuristic
/// (favourites, thumbs, came counts, completion, skips, novelty). Outputs a score per
/// 6-hour bucket per track so picks are context-aware, plus a next-track Markov table
/// (what usually follows what in a session).
fn local_hour(ts_ms: i64) -> u32 {
    if ts_ms <= 0 {
        return 12;
    }
    use chrono::Timelike;
    let dt = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ts_ms)
        .unwrap_or_else(chrono::Utc::now);
    dt.with_timezone(&chrono::Local).hour()
}

fn caption_keywords(st: &AppState) -> std::collections::HashMap<String, Vec<String>> {
    use std::collections::{HashMap, HashSet};
    const STOP: &[&str] = &[
        "that", "this", "with", "have", "your", "youre", "just", "like", "what", "when", "will",
        "them", "they", "there", "here", "then", "than", "into", "over", "from", "about", "want",
        "were", "been", "some", "very", "dont", "doesnt", "cant", "wont", "could", "would",
        "should", "really", "know", "going", "gonna", "yeah", "okay", "right", "well", "let",
        "lets", "gonna", "make", "take", "come", "back", "more", "much", "good", "feel", "feels",
        "keep", "still", "even", "only", "also", "because", "girl", "boy", "man", "woman",
        "little", "every", "never", "again", "thing", "think", "thought",
    ];
    let stop: HashSet<&str> = STOP.iter().copied().collect();
    let rows = st.db.caption_texts(4000);
    let mut out = HashMap::new();
    for (id, text) in rows {
        let mut counts: HashMap<String, i64> = HashMap::new();
        for w in text.split(|c: char| !c.is_alphabetic()) {
            let wl = w.to_lowercase();
            if wl.len() < 4 || wl.len() > 20 || stop.contains(wl.as_str()) {
                continue;
            }
            *counts.entry(wl).or_insert(0) += 1;
        }
        if counts.is_empty() {
            continue;
        }
        let mut v: Vec<(String, i64)> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let terms: Vec<String> = v.into_iter().take(10).map(|(t, _)| t).collect();
        if !terms.is_empty() {
            out.insert(id, terms);
        }
    }
    out
}

fn dj_dur_bucket(dur: f64) -> &'static str {
    if dur < 300.0 {
        "du:0"
    } else if dur < 900.0 {
        "du:1"
    } else if dur < 1800.0 {
        "du:2"
    } else if dur < 3600.0 {
        "du:3"
    } else {
        "du:4"
    }
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn build_dj_model(st: &AppState) -> serde_json::Value {
    use std::collections::{HashMap, HashSet};

    let now_ms = unix_now_ms();
    let mut events = st.db.recent_playback_events(20_000, None);
    events.reverse(); // chronological

    let plays: HashMap<String, i64> = st.db.kv_get_or("plays", HashMap::new());
    let favs: Vec<String> = st.db.kv_get_or("favs", Vec::new());
    let favset: HashSet<String> = favs.iter().cloned().collect();
    let ratings: HashMap<String, i64> = st.db.kv_get_or("ratings", HashMap::new());
    let came: HashMap<String, i64> = st.db.kv_get_or("came", HashMap::new());
    let tags: HashMap<String, Vec<String>> = st.db.kv_get_or("tags", HashMap::new());
    let kws = caption_keywords(st);

    #[derive(Default, Clone)]
    struct Agg {
        attempts: i64,
        completes: i64,
        skips: i64,
        last_ts: i64,
    }
    let mut agg: HashMap<String, Agg> = HashMap::new();
    // training rows: (id, positive, negative, hour)
    let mut rows: Vec<(String, bool, bool, u32)> = Vec::new();
    let mut open: HashMap<String, Value> = HashMap::new();
    let mut trans: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut open_prev: HashMap<String, (String, i64, Option<i64>)> = HashMap::new();

    for ev in &events {
        let Some(id) = ev.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()) else {
            continue;
        };
        let name = ev.get("event").and_then(|v| v.as_str()).unwrap_or("");
        let ts = ev.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
        let a = agg.entry(id.clone()).or_default();
        if ts > a.last_ts {
            a.last_ts = ts;
        }
        match name {
            "start" => {
                a.attempts += 1;
                let meta = ev.get("meta").cloned().unwrap_or(Value::Null);
                let ctx = meta.get("ctx").cloned().unwrap_or(Value::Null);
                open.insert(id.clone(), ctx.clone());
                // Markov: start event carries `prev` (inside ctx) and `gap`; only chain
                // when the gap is small enough to be the same listening session.
                let prev = ctx.get("prev").and_then(|v| v.as_str()).unwrap_or("");
                let gap = ctx.get("gap").and_then(|v| v.as_i64()).unwrap_or(999999);
                let idx = ctx.get("idx").and_then(|v| v.as_i64()).unwrap_or(0);
                if !prev.is_empty() && prev != id && gap <= 1800 && idx > 1 {
                    *trans
                        .entry(prev.to_string())
                        .or_default()
                        .entry(id.clone())
                        .or_insert(0) += 1;
                }
                open_prev.insert(id.clone(), (String::new(), 0, None));
            }
            "stop" => {
                let meta = ev.get("meta").cloned().unwrap_or(Value::Null);
                let flag = |k: &str| -> bool {
                    meta.get(k)
                        .map(|v| v.as_i64().unwrap_or(0) == 1 || v.as_bool().unwrap_or(false))
                        .unwrap_or(false)
                };
                let completed = flag("completed");
                let skipped = flag("skipped");
                let listened = ev.get("listened").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let dur = ev.get("dur").and_then(|v| v.as_f64()).unwrap_or(0.0);
                if completed {
                    a.completes += 1;
                }
                if skipped {
                    a.skips += 1;
                }
                let frac = if dur > 0.0 { listened / dur } else { 0.0 };
                let pos = completed || (dur > 0.0 && frac >= 0.6);
                let neg = skipped || (dur > 0.0 && frac < 0.3 && !completed);
                let hour = local_hour(ts);
                if pos || neg {
                    rows.push((id.clone(), pos, neg && !pos, hour));
                }
                open.remove(&id);
            }
            _ => {}
        }
    }
    let _ = open_prev;

    // Feature fn for training / scoring (excluding hour).
    let feats_of = |id: &str, hour_b: u32, include_hour: bool| -> Vec<String> {
        let mut f: Vec<String> = Vec::new();
        if let Some(item) = st.item_by_id(id) {
            f.push(format!("cr:{}", item.creator.to_lowercase()));
            f.push(format!("ca:{}", item.cat.to_lowercase()));
            f.push(dj_dur_bucket(item.dur).to_string());
        }
        if let Some(tg) = tags.get(id) {
            for t in tg {
                f.push(format!("tg:{}", t.to_lowercase()));
            }
        }
        if let Some(kw) = kws.get(id) {
            for k in kw.iter().take(10) {
                f.push(format!("kw:{}", k));
            }
        }
        if include_hour {
            f.push(format!("hr:{}", hour_b));
        }
        f
    };

    // Train pairwise logistic (positive completed vs negative skipped) with SGD.
    let mut w: HashMap<String, f64> = HashMap::new();
    let lr = 0.07f64;
    for _epoch in 0..3 {
        for (id, pos, neg, hour) in &rows {
            if *pos == *neg {
                continue;
            }
            let y = if *pos { 1.0 } else { 0.0 };
            let hb = hour / 6;
            let feats = feats_of(id, hb, true);
            let mut z = *w.get("_bias").unwrap_or(&0.0);
            for k in &feats {
                z += *w.get(k).unwrap_or(&0.0);
            }
            let p = sigmoid(z);
            let g = lr * (y - p);
            *w.entry("_bias".to_string()).or_insert(0.0) += g;
            for k in &feats {
                let e = w.entry(k.clone()).or_insert(0.0);
                *e += g - 1e-4 * *e;
            }
            // hour weights
            for h in 0..4u32 {
                let key = format!("hr:{}", h);
                if h == hb {
                    let e = w.entry(key).or_insert(0.0);
                    *e += g * 0.5 - 1e-4 * *e;
                }
            }
        }
    }

    // Collect all library items for scoring.
    let items: Vec<(String, String, f64)> = {
        let g = st.index.read().expect("index rwlock poisoned");
        g.items
            .iter()
            .map(|it| (it.id.clone(), it.creator.clone(), it.dur))
            .collect()
    };

    // Creator affinity from the heuristic signal (used as a prior for sparse tracks).
    let mut sigs: HashMap<String, f64> = HashMap::new();
    for (id, a) in &agg {
        let mut sig = 0.0f64;
        let rating = ratings.get(id).copied().unwrap_or(0);
        if rating == 1 {
            sig += 0.30;
        }
        if favset.contains(id) {
            sig += 0.30;
        }
        if let Some(c) = came.get(id) {
            if *c > 0 {
                sig += (0.06 * ((*c as f64).ln_1p())).min(0.25);
            }
        }
        if a.attempts >= 2 {
            let cr = a.completes as f64 / a.attempts as f64;
            sig += (cr - 0.5) * 0.5;
            let sr = a.skips as f64 / a.attempts as f64;
            sig -= sr * 0.30;
        }
        if a.last_ts > 0 {
            let days = (now_ms as f64 - a.last_ts as f64) / 86_400_000.0;
            sig += (days / 14.0).min(1.0) * 0.20;
            if days < 1.0 {
                sig -= 0.15;
            }
        }
        if let Some(p) = plays.get(id) {
            if *p > 0 {
                sig -= 0.05 * ((*p as f64).ln_1p()).min(2.0);
            }
        }
        sigs.insert(id.clone(), sig.clamp(-1.0, 1.0));
    }
    let mut per_creator: HashMap<String, (f64, i64)> = HashMap::new();
    for (id, sig) in &sigs {
        if *sig <= -1.0 {
            continue;
        }
        if let Some(item) = st.item_by_id(id) {
            let e = per_creator.entry(item.creator.clone()).or_insert((0.0, 0));
            e.0 += *sig;
            e.1 += 1;
        }
    }
    let mut creators: HashMap<String, f64> = HashMap::new();
    for (name, (sum, n)) in per_creator {
        if n > 0 {
            creators.insert(name, (0.5 + (sum / n as f64) * 0.5).clamp(0.0, 1.0));
        }
    }

    let mut tracks = serde_json::Map::new();
    for (id, creator, _dur) in &items {
        let rating = ratings.get(id).copied().unwrap_or(0);
        if rating == -1 {
            tracks.insert(id.clone(), serde_json::json!([-1, -1, -1, -1, 0]));
            continue;
        }
        // heuristic part (same spirit as v1)
        let sig = sigs.get(id).copied().unwrap_or(0.0);
        let a = agg.get(id).cloned().unwrap_or_default();
        let prior = creators.get(creator).copied().unwrap_or(0.5);
        let mut h = 0.5 + sig * 0.5;
        if a.attempts < 2 {
            h = (h + 0.4 * (prior - 0.5)).clamp(0.0, 1.0);
        } else {
            h = h.clamp(0.0, 1.0);
        }
        // logistic base (excluding hour) + state nudges
        let base_feats = feats_of(id, 0, false);
        let mut z_base = *w.get("_bias").unwrap_or(&0.0);
        let mut max_w = 0.0f64;
        for k in &base_feats {
            let v = *w.get(k).unwrap_or(&0.0);
            z_base += v;
            if v.abs() > max_w {
                max_w = v.abs();
            }
        }
        // state nudges
        if rating == 1 {
            z_base += 0.6;
        }
        if favset.contains(id) {
            z_base += 0.35;
        }
        if let Some(c) = came.get(id) {
            if *c > 0 {
                z_base += (0.12 * ((*c as f64).ln_1p())).min(0.5);
            }
        }
        if let Some(p) = plays.get(id) {
            if *p > 0 {
                z_base -= (0.04 * ((*p as f64).ln_1p())).min(0.3);
            }
        }
        let has_signal = a.attempts > 0
            || rating != 0
            || favset.contains(id)
            || came.get(id).copied().unwrap_or(0) > 0
            || max_w > 0.02;
        if !has_signal {
            continue; // client defaults to 0.5
        }
        let mut arr = Vec::with_capacity(5);
        for hb in 0..4u32 {
            let z = z_base + *w.get(&format!("hr:{}", hb)).unwrap_or(&0.0);
            let l = sigmoid(z);
            let s = (0.55 * h + 0.45 * l).clamp(0.0, 1.0);
            arr.push(serde_json::json!((s * 1000.0).round() / 1000.0));
        }
        arr.push(serde_json::json!(a.attempts.clamp(0, 9)));
        tracks.insert(id.clone(), serde_json::Value::Array(arr));
    }

    // Markov next-track table (top 5 per track).
    let mut next = serde_json::Map::new();
    for (prev, m) in trans {
        let mut v: Vec<(String, i64)> = m.into_iter().collect();
        v.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
        let mut kept: Vec<Value> = v
            .iter()
            .filter(|(_, c)| *c >= 2)
            .take(5)
            .map(|(id, c)| serde_json::json!([id, c]))
            .collect();
        if kept.is_empty() {
            if let Some((id, c)) = v.first() {
                kept.push(serde_json::json!([id, c]));
            }
        }
        if !kept.is_empty() {
            next.insert(prev, serde_json::Value::Array(kept));
        }
    }

    serde_json::json!({
        "built": now_ms,
        "n": events.len(),
        "v": 2,
        "tracks": tracks,
        "creators": creators,
        "next": next,
    })
}

/// Weekly self-check: how DJ-picked tracks compare with manually chosen ones.
async fn api_dj_stats(State(st): State<AppState>) -> Response {
    use std::collections::HashMap;
    let now = unix_now_ms();
    let cutoff = now - 7 * 86_400_000;
    let mut events = st.db.recent_playback_events(20_000, None);
    events.reverse();
    #[derive(Default, Clone)]
    struct Grp {
        stops: i64,
        completed: i64,
        skipped: i64,
        listened: f64,
        dur: f64,
        starts: i64,
    }
    let mut dj = Grp::default();
    let mut manual = Grp::default();
    let mut open_dj: HashMap<String, bool> = HashMap::new();
    let mut fav_adds = 0;
    let mut fav_removes = 0;
    let mut thumbs_up = 0;
    let mut thumbs_down = 0;
    let mut came_n = 0;
    let mut vias: HashMap<String, i64> = HashMap::new();
    for ev in &events {
        let ts = ev.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
        if ts < cutoff {
            continue;
        }
        let Some(id) = ev.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()) else {
            continue;
        };
        match ev.get("event").and_then(|v| v.as_str()).unwrap_or("") {
            "start" => {
                let meta = ev.get("meta").cloned().unwrap_or(Value::Null);
                let ctx = meta.get("ctx").cloned().unwrap_or(Value::Null);
                let is_dj = ctx.get("dj").and_then(|v| v.as_i64()).unwrap_or(0) == 1;
                if is_dj {
                    dj.starts += 1;
                } else {
                    manual.starts += 1;
                }
                let via = ctx
                    .get("via")
                    .and_then(|v| v.as_str())
                    .unwrap_or("manual")
                    .to_string();
                *vias.entry(via).or_insert(0) += 1;
                open_dj.insert(id, is_dj);
            }
            "stop" => {
                let meta = ev.get("meta").cloned().unwrap_or(Value::Null);
                let completed = meta.get("completed").and_then(|v| v.as_i64()).unwrap_or(0) == 1;
                let skipped = meta.get("skipped").and_then(|v| v.as_i64()).unwrap_or(0) == 1;
                let listened = ev.get("listened").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let dur = ev.get("dur").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let is_dj = open_dj.remove(&id).unwrap_or(false);
                let g = if is_dj { &mut dj } else { &mut manual };
                g.stops += 1;
                if completed {
                    g.completed += 1;
                }
                if skipped {
                    g.skipped += 1;
                }
                g.listened += listened;
                g.dur += dur;
            }
            "fav" => {
                let on = ev
                    .get("meta")
                    .and_then(|m| m.get("on"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(1);
                if on == 1 {
                    fav_adds += 1;
                } else {
                    fav_removes += 1;
                }
            }
            "rate" => {
                let v = ev
                    .get("meta")
                    .and_then(|m| m.get("v"))
                    .and_then(|x| x.as_i64())
                    .unwrap_or(0);
                if v == 1 {
                    thumbs_up += 1;
                } else if v == -1 {
                    thumbs_down += 1;
                }
            }
            "came" => came_n += 1,
            _ => {}
        }
    }
    let fmt = |g: &Grp| -> Value {
        let denom = if g.stops > 0 { g.stops as f64 } else { 1.0 };
        let lr = if g.dur > 0.0 {
            (g.listened / g.dur).min(1.0)
        } else {
            0.0
        };
        json!({
            "starts": g.starts,
            "stops": g.stops,
            "completed_rate": (g.completed as f64 / denom * 1000.0).round() / 1000.0,
            "skip_rate": (g.skipped as f64 / denom * 1000.0).round() / 1000.0,
            "avg_listened_frac": (lr * 1000.0).round() / 1000.0,
        })
    };
    json_no_cache(json!({
        "ok": true,
        "days": 7,
        "dj": fmt(&dj),
        "manual": fmt(&manual),
        "fav_adds": fav_adds,
        "fav_removes": fav_removes,
        "thumbs_up": thumbs_up,
        "thumbs_down": thumbs_down,
        "came": came_n,
        "vias": vias,
    }))
}

#[derive(Deserialize)]
struct RgBatchItem {
    id: String,
    gain: Option<f64>,
}

#[derive(Deserialize)]
struct RgBatchBody {
    items: Option<Vec<RgBatchItem>>,
}

/// List tracks still needing a loudness measurement (used by the Windows bulk runner).
async fn api_rg_pending(State(st): State<AppState>, Query(q): Query<LimitQuery>) -> Response {
    let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let rows = st.db.rg_pending(limit);
    let ids: Vec<String> = rows.into_iter().map(|(id, _)| id).collect();
    let (left, total) = st.db.rg_counts();
    json_no_cache(json!({"ok": true, "ids": ids, "left": left, "total": total}))
}

/// Accept measured loudness gains from a faster client (PC) and mark them scanned.
async fn api_rgbatch_post(State(st): State<AppState>, body: Option<Json<RgBatchBody>>) -> Response {
    let items = body.and_then(|b| b.0.items).unwrap_or_default();
    let mut n = 0usize;
    for it in items.into_iter().take(500) {
        if st.item_by_id(&it.id).is_none() {
            continue;
        }
        let g = it.gain.filter(|v| v.is_finite());
        st.db.rg_mark(&it.id, g);
        n += 1;
    }
    if n > 0 {
        st.reload_index();
    }
    let (left, total) = st.db.rg_counts();
    json_no_cache(json!({"ok": true, "stored": n, "left": left, "total": total}))
}

/// Playback heatmap for a track: aggregate the 10 s listen buckets recorded in
/// stop events into 100 bins shaped like the waveform.
async fn api_heatmap(State(st): State<AppState>, Query(q): Query<IdQuery>) -> Response {
    let id = q.id.unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let dur = item.dur.max(1.0);
    let metas = st.db.stop_bucket_metas(&id, 300);
    let mut bins = vec![0.0f64; 100];
    for m in &metas {
        let Ok(v) = serde_json::from_str::<Value>(m) else {
            continue;
        };
        let Some(map) = v.get("buckets").and_then(|b| b.as_object()) else {
            continue;
        };
        for (k, val) in map {
            let Some(bucket) = k.parse::<f64>().ok() else {
                continue;
            };
            let sec = bucket * 10.0 + 5.0;
            let frac = (sec / dur).clamp(0.0, 0.9999);
            let idx = (frac * 100.0) as usize;
            bins[idx] += val.as_f64().unwrap_or(0.0);
        }
    }
    let max = bins.iter().cloned().fold(0.0f64, f64::max);
    let out: Vec<f64> = if max > 0.0 {
        bins.iter()
            .map(|v| {
                let n = (v / max).powf(0.6);
                (n * 100.0).round() / 100.0
            })
            .collect()
    } else {
        bins
    };
    json_no_cache(json!({"ok": true, "bins": out, "plays": metas.len()}))
}

#[derive(Deserialize)]
struct MarkQuery {
    kind: Option<String>,
    id: Option<String>,
    on: Option<String>,
}

/// Triage marks: kind=kept (dismissed from the inbox) or kind=hidden (excluded from
/// lists/shuffle/DJ until "Show hidden" is on).
async fn api_mark(State(st): State<AppState>, Query(q): Query<MarkQuery>) -> Response {
    let kind = match q.kind.as_deref() {
        Some("hidden") => "hidden",
        _ => "kept",
    };
    let id = q.id.unwrap_or_default();
    if st.item_by_id(&id).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let on = q.on.as_deref().unwrap_or("1") == "1";
    let list: Vec<String> = st.db.kv_update(kind, Vec::<String>::new(), |v| {
        if on {
            if !v.contains(&id) {
                v.push(id.clone());
            }
        } else {
            v.retain(|x| x != &id);
        }
    });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "kind": kind, "n": list.len()}))
}

#[derive(Deserialize)]
struct RgActionBody {
    action: Option<String>,
}

async fn api_rgscan_get(State(st): State<AppState>) -> Response {
    let running = st.db.kv_get_or::<i64>("rgscan", 1) == 1;
    let (left, total) = st.db.rg_counts();
    json_no_cache(json!({"ok": true, "running": running, "left": left, "total": total}))
}

async fn api_rgscan_post(State(st): State<AppState>, body: Option<Json<RgActionBody>>) -> Response {
    let action = body
        .and_then(|b| b.0.action)
        .unwrap_or_else(|| "status".into());
    if action == "start" {
        st.db.kv_set("rgscan", &1i64);
    } else if action == "stop" {
        st.db.kv_set("rgscan", &0i64);
    }
    let running = st.db.kv_get_or::<i64>("rgscan", 1) == 1;
    let (left, total) = st.db.rg_counts();
    json_no_cache(json!({"ok": true, "running": running, "left": left, "total": total}))
}

fn dup_key(title: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for c in title.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

#[derive(Deserialize)]
struct LimitQuery {
    limit: Option<i64>,
}

#[derive(Deserialize)]
struct CleanupQuery {
    creator: Option<String>,
    limit: Option<i64>,
    find: Option<String>,
}

/// Duplicate groups (same normalised title and duration within ~1 s), optionally for one creator.
async fn api_cleanup_dupes(State(st): State<AppState>, Query(q): Query<CleanupQuery>) -> Response {
    let creator = q.creator.unwrap_or_default();
    let c = if creator.is_empty() {
        None
    } else {
        Some(creator.as_str())
    };
    let find = q.find.unwrap_or_default().to_lowercase();
    let briefs = st.db.file_briefs(c);
    let mut by_title: std::collections::HashMap<String, Vec<(f64, String, String)>> =
        std::collections::HashMap::new();
    for (id, title, cr, dur, _ha) in &briefs {
        if !find.is_empty() && !title.to_lowercase().contains(&find) {
            continue;
        }
        let k = dup_key(title);
        if k.is_empty() {
            continue;
        }
        by_title
            .entry(k)
            .or_default()
            .push((*dur, id.clone(), cr.clone()));
    }
    let mut out: Vec<Value> = Vec::new();
    for (k, mut v) in by_title {
        if v.len() < 2 {
            continue;
        }
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        // cluster entries whose durations are within ~1 s of each other
        let mut clusters: Vec<Vec<(f64, String, String)>> = Vec::new();
        for it in v {
            if let Some(last) = clusters.last_mut() {
                if (it.0 - last.last().map(|x| x.0).unwrap_or(it.0)).abs() <= 1.2 {
                    last.push(it);
                    continue;
                }
            }
            clusters.push(vec![it]);
        }
        for cl in clusters {
            if cl.len() < 2 {
                continue;
            }
            let items: Vec<Value> = cl
                .iter()
                .map(|(dur, id, cr)| json!({"id": id, "title": k, "creator": cr, "dur": (dur * 10.0).round() / 10.0}))
                .collect();
            out.push(json!({"key": k, "items": items}));
        }
    }
    out.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    out.truncate(200);
    json_no_cache(json!({"ok": true, "groups": out, "files": briefs.len()}))
}

/// Files with no embedded/cover art, optionally for one creator.
async fn api_cleanup_missing(
    State(st): State<AppState>,
    Query(q): Query<CleanupQuery>,
) -> Response {
    let creator = q.creator.unwrap_or_default();
    let c = if creator.is_empty() {
        None
    } else {
        Some(creator.as_str())
    };
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);
    let find = q.find.unwrap_or_default().to_lowercase();
    let briefs = st.db.file_briefs(c);
    let missing: Vec<Value> = briefs
        .iter()
        .filter(|(_, t, _, _, ha)| *ha == 0 && (find.is_empty() || t.to_lowercase().contains(&find)))
        .map(|(id, title, cr, dur, _)| json!({"id": id, "title": title, "creator": cr, "dur": (dur * 10.0).round() / 10.0}))
        .collect();
    let total = missing.len();
    let items: Vec<Value> = missing.into_iter().take(limit as usize).collect();
    json_no_cache(json!({"ok": true, "total": total, "items": items}))
}

#[derive(Deserialize)]
struct DeleteBody {
    id: Option<String>,
}

/// Move one duplicate file out of the library into <data_dir>/trash/ and drop its row.
async fn api_deletefile_post(
    State(st): State<AppState>,
    body: Option<Json<DeleteBody>>,
) -> Response {
    let id = body.and_then(|b| b.0.id).unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = st.db.remove_file_row(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let p = std::path::PathBuf::from(&path);
    let lib =
        std::fs::canonicalize(&st.config.lib_dir).unwrap_or_else(|_| st.config.lib_dir.clone());
    let pcan = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
    let mut trashed = false;
    if pcan.starts_with(&lib) && p.exists() {
        let trash_dir = st.config.data_dir.join("trash");
        let _ = std::fs::create_dir_all(&trash_dir);
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("mp3");
        let dest = trash_dir.join(format!("{}.{}", item.id, ext));
        if std::fs::rename(&p, &dest).is_ok() || {
            std::fs::copy(&p, &dest).is_ok() && std::fs::remove_file(&p).is_ok()
        } {
            trashed = true;
        }
    }
    st.reload_index();
    json_no_cache(json!({"ok": true, "id": id, "trashed": trashed}))
}

async fn security_headers(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    if !h.contains_key(header::X_CONTENT_TYPE_OPTIONS) {
        h.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
    }
    if !h.contains_key(header::REFERRER_POLICY) {
        h.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
    }
    if !h.contains_key(header::X_FRAME_OPTIONS) {
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    if !h.contains_key(header::HeaderName::from_static("permissions-policy")) {
        h.insert(
            header::HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"),
        );
    }
    if !h.contains_key(header::HeaderName::from_static("content-security-policy")) {
        h.insert(
            header::HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static(
                "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; \
                 style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; \
                 connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'self'; \
                 frame-ancestors 'self'",
            ),
        );
    }
    resp
}

#[derive(Deserialize)]
struct CaptionQuery {
    id: Option<String>,
}

async fn api_captions(State(st): State<AppState>, Query(q): Query<CaptionQuery>) -> Response {
    let id = q.id.unwrap_or_default();
    if st.item_by_id(&id).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let segs = st.db.caption_get(&id);
    let ready = st.db.caption_is_done(&id);
    json_no_cache(json!({
        "ok": true,
        "ready": ready,
        "enabled": crate::captions::enabled(),
        "segs": segs,
    }))
}

#[derive(Deserialize)]
struct CapSearchQuery {
    q: Option<String>,
    limit: Option<i64>,
}

async fn api_capsearch(State(st): State<AppState>, Query(q): Query<CapSearchQuery>) -> Response {
    let query = q.q.unwrap_or_default();
    let query = query.trim();
    if query.chars().count() < 2 {
        return json_no_cache(json!({"ok": true, "hits": []}));
    }
    let limit = q.limit.unwrap_or(12).clamp(1, 50);
    let hits = st.db.caption_search(query, limit);
    json_no_cache(json!({"ok": true, "hits": hits}))
}

#[derive(Deserialize)]
struct CaptionPostBody {
    id: Option<String>,
    mtime: Option<i64>,
    /// Raw helper output: {"segments":[{"s":..,"e":..,"t":".."}]} (or a bare segments array)
    segments: Option<Value>,
}

fn parse_caption_segments(v: Option<&Value>) -> Vec<(f64, f64, String)> {
    let arr = match v {
        Some(Value::Array(a)) => Some(a.clone()),
        Some(obj) => obj.get("segments").and_then(|s| s.as_array()).cloned(),
        None => None,
    };
    let mut segs = Vec::new();
    for s in arr.unwrap_or_default() {
        let a = s.get("s").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let b = s.get("e").and_then(|x| x.as_f64()).unwrap_or(a);
        let t = s
            .get("t")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if !t.is_empty() {
            segs.push((a, b, t));
        }
    }
    segs
}

/// Accept captions produced elsewhere (e.g. a faster Windows/Linux worker pulling
/// GET /api/captions/pending and POSTing results back).
async fn api_captions_post(
    State(st): State<AppState>,
    body: Option<Json<CaptionPostBody>>,
) -> Response {
    let Some(b) = body.map(|b| b.0) else {
        return json_no_cache(json!({"ok": false, "error": "no body"}));
    };
    let id = b.id.unwrap_or_default();
    let Some(_item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cur_mtime = st.db.file_mtime(&id).unwrap_or(0);
    let given = b.mtime.unwrap_or(-1);
    if given != cur_mtime {
        return json_no_cache(json!({"ok": false, "error": "mtime mismatch", "mtime": cur_mtime}));
    }
    let segs = parse_caption_segments(b.segments.as_ref());
    if segs.is_empty() {
        return json_no_cache(json!({"ok": false, "error": "no segments"}));
    }
    let n = segs.len();
    st.db.caption_set(&id, cur_mtime, &segs);
    json_no_cache(json!({
        "ok": true,
        "stored": n,
        "left": st.db.caption_pending_count(),
    }))
}

async fn api_captions_pending(
    State(st): State<AppState>,
    Query(q): Query<CapSearchQuery>,
) -> Response {
    // reuse limit parsing: CapSearchQuery has q + limit
    let limit = q.limit.unwrap_or(25).clamp(1, 200);
    let list = st.db.caption_pending_list(limit);
    let items: Vec<Value> = list
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "mtime": p.mtime,
                "title": p.title,
                "creator": p.creator,
                "series": p.series,
            })
        })
        .collect();
    json_no_cache(json!({
        "ok": true,
        "left": st.db.caption_pending_count(),
        "enabled": crate::captions::enabled(),
        "items": items,
    }))
}

#[derive(Clone, Serialize, Deserialize)]
struct ListenEntry {
    hid: String,
    id: String,
    ts: i64,
    pos: f64,
    dur: f64,
}

fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn load_listen_history(st: &AppState) -> Vec<ListenEntry> {
    st.db.kv_get_or("listen_history", Vec::<ListenEntry>::new())
}

fn listen_history_response(hist: Vec<ListenEntry>) -> Response {
    json_no_cache(json!({ "history": hist }))
}

async fn api_history(State(st): State<AppState>, Query(q): Query<IdQuery>) -> Response {
    // GET without ?id= returns the chronological listening log.
    // GET with ?id= keeps the legacy recently-played id list used by roulette / recent sort.
    if q.id.as_deref().unwrap_or("").is_empty() {
        return listen_history_response(load_listen_history(&st));
    }
    let id = q.id.unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut changed = false;
    st.db.kv_update("history", Vec::<String>::new(), |h| {
        if h.last().map(|s| s.as_str()) != Some(item.id.as_str()) {
            h.push(item.id.clone());
            if h.len() > 200 {
                let drain_n = h.len() - 200;
                h.drain(0..drain_n);
            }
            changed = true;
        }
    });
    if changed {
        st.db.kv_update("lastseen", json!({}), |ls| {
            if let Some(obj) = ls.as_object_mut() {
                obj.insert("visit".to_string(), json!(unix_now_f64()));
            } else {
                *ls = json!({"visit": unix_now_f64()});
            }
        });
        st.bump_revision();
    }
    json_no_cache(json!({"ok": true}))
}

#[derive(Deserialize)]
struct HistoryPost {
    action: Option<String>,
    id: Option<String>,
    hid: Option<String>,
    pos: Option<f64>,
    dur: Option<f64>,
}

async fn api_history_post(State(st): State<AppState>, Json(body): Json<HistoryPost>) -> Response {
    let action = body.action.unwrap_or_default();
    match action.as_str() {
        "record" => {
            let id = body.id.unwrap_or_default();
            let Some(item) = st.item_by_id(&id) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let now = unix_now_ms();
            let pos = body.pos.unwrap_or(0.0);
            let dur = body.dur.unwrap_or(0.0);
            let hist = st
                .db
                .kv_update("listen_history", Vec::<ListenEntry>::new(), |hist| {
                    if let Some(top) = hist.first_mut() {
                        if top.id == item.id && now.saturating_sub(top.ts) <= 60_000 {
                            top.ts = now;
                            top.pos = pos;
                            top.dur = dur;
                            return;
                        }
                    }
                    let hid = format!("{now}-{:x}", rand::random::<u32>());
                    hist.insert(
                        0,
                        ListenEntry {
                            hid,
                            id: item.id.clone(),
                            ts: now,
                            pos,
                            dur,
                        },
                    );
                    if hist.len() > 200 {
                        hist.truncate(200);
                    }
                });
            st.bump_revision();
            listen_history_response(hist)
        }
        "delete" => {
            let hid = body.hid.unwrap_or_default();
            let hist = st
                .db
                .kv_update("listen_history", Vec::<ListenEntry>::new(), |hist| {
                    hist.retain(|e| e.hid != hid);
                });
            st.bump_revision();
            listen_history_response(hist)
        }
        "clear" => {
            st.db.kv_set("listen_history", &Vec::<ListenEntry>::new());
            st.bump_revision();
            listen_history_response(Vec::new())
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "unknown action"})),
        )
            .into_response(),
    }
}

fn unix_now_ms_backup() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn backup_state(st: &AppState) -> Value {
    let mut progress = serde_json::Map::new();
    for (k, v) in st.db.kv_prefix("client:") {
        progress.insert(k, v);
    }
    json!({
        "favs": st.db.kv_get_or("favs", Vec::<String>::new()),
        "playlists": st.db.kv_get_or("playlists", HashMap::<String, Vec<String>>::new()),
        "smartplaylists": st.db.kv_get_or("smartplaylists", Vec::<Value>::new()),
        "tags": st.db.kv_get_or("tags", HashMap::<String, Vec<String>>::new()),
        "bookmarks": st.db.kv_get_or("bookmarks", HashMap::<String, Vec<Value>>::new()),
        "loops": st.db.kv_get_or("loops", HashMap::<String, Vec<Value>>::new()),
        "samples": st.db.kv_get_or("samples", Vec::<Value>::new()),
        "history": st.db.kv_get_or("listen_history", Vec::<Value>::new()),
        "recent": st.db.kv_get_or("history", Vec::<String>::new()),
        "plays": st.db.kv_get_or("plays", HashMap::<String, i64>::new()),
        "progress": progress,
    })
}

async fn api_backup_get(State(st): State<AppState>) -> Response {
    let body = json!({
        "version": "0.4.2",
        "exported_at": unix_now_ms_backup(),
        "state": backup_state(&st),
    });
    let bytes = serde_json::to_vec_pretty(&body).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .header(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment; filename=\"ghostbox-backup.json\""),
        )
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn api_backup_post(State(st): State<AppState>, Json(body): Json<Value>) -> Response {
    let Some(obj) = body.as_object() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid backup"})),
        )
            .into_response();
    };
    let Some(state) = obj.get("state").and_then(|s| s.as_object()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid backup"})),
        )
            .into_response();
    };
    let mut restored: Vec<String> = Vec::new();
    let known = [
        "favs",
        "playlists",
        "smartplaylists",
        "tags",
        "bookmarks",
        "loops",
        "samples",
        "plays",
    ];
    for key in known {
        if let Some(v) = state.get(key) {
            st.db.kv_set(key, v);
            restored.push(key.to_string());
        }
    }
    if let Some(v) = state.get("history") {
        let is_log = v
            .as_array()
            .map(|a| a.iter().any(|e| e.is_object()))
            .unwrap_or(false)
            || v.as_array().map(|a| a.is_empty()).unwrap_or(false);
        if is_log {
            st.db.kv_set("listen_history", v);
            restored.push("history".to_string());
        } else if v
            .as_array()
            .map(|a| a.iter().all(|e| e.is_string()))
            .unwrap_or(false)
        {
            st.db.kv_set("history", v);
            restored.push("recent".to_string());
        }
    }
    if let Some(v) = state.get("recent") {
        if v.is_array() {
            st.db.kv_set("history", v);
            if !restored.iter().any(|k| k == "recent") {
                restored.push("recent".to_string());
            }
        }
    }
    if let Some(v) = state.get("listen_history") {
        if v.is_array() {
            st.db.kv_set("listen_history", v);
            if !restored.iter().any(|k| k == "history") {
                restored.push("history".to_string());
            }
        }
    }
    if let Some(progress) = state.get("progress").and_then(|p| p.as_object()) {
        for (k, v) in progress {
            if k.starts_with("client:") && k.len() <= 80 {
                st.db.kv_set(k, v);
            }
        }
        restored.push("progress".to_string());
    }
    st.bump_revision();
    json_no_cache(json!({"ok": true, "keys": restored}))
}

async fn api_play(State(st): State<AppState>, Query(q): Query<IdQuery>) -> Response {
    let id = q.id.unwrap_or_default();
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut new_count = 0_i64;
    st.db
        .kv_update("plays", HashMap::<String, i64>::new(), |plays| {
            let entry = plays.entry(item.id.clone()).or_insert(0);
            *entry += 1;
            new_count = *entry;
        });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "plays": new_count}))
}

#[derive(Deserialize)]
struct TelemetryQuery {
    limit: Option<i64>,
    id: Option<String>,
}

async fn api_telemetry_get(
    State(st): State<AppState>,
    Query(q): Query<TelemetryQuery>,
) -> Response {
    let limit = q.limit.unwrap_or(200).clamp(1, 5000);
    let events = st.db.recent_playback_events(limit, q.id.as_deref());
    json_no_cache(json!({"ok": true, "events": events}))
}

async fn api_telemetry_post(State(st): State<AppState>, body: Option<Json<Value>>) -> Response {
    let events: Vec<Value> = body
        .as_ref()
        .and_then(|b| b.0.get("events"))
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    if events.is_empty() {
        return json_no_cache(json!({"ok": true, "stored": 0}));
    }
    let capped: Vec<Value> = events.into_iter().take(500).collect();
    let n = st.db.insert_playback_events(&capped);
    json_no_cache(json!({"ok": true, "stored": n}))
}

#[derive(Deserialize)]
struct RouletteQuery {
    cat: Option<String>,
    creator: Option<String>,
}

async fn api_roulette(State(st): State<AppState>, Query(q): Query<RouletteQuery>) -> Response {
    let cat = q.cat.unwrap_or_default();
    let cr = q.creator.unwrap_or_default();

    let hist_vec: Vec<String> = st.db.kv_get_or("history", Vec::new());
    let recent_start = hist_vec.len().saturating_sub(40);
    let hist_set: HashSet<&str> = hist_vec[recent_start..]
        .iter()
        .map(|s| s.as_str())
        .collect();

    let chosen: Option<Arc<TrackItem>> = {
        let guard = st.index.read().expect("index rwlock poisoned");
        let pool: Vec<&Arc<TrackItem>> = guard
            .items
            .iter()
            .filter(|e| (cat.is_empty() || e.cat == cat) && (cr.is_empty() || e.creator == cr))
            .collect();

        let fresh: Vec<&Arc<TrackItem>> = pool
            .iter()
            .copied()
            .filter(|e| !hist_set.contains(e.id.as_str()))
            .collect();
        let candidates = if !fresh.is_empty() { &fresh } else { &pool };
        let mut rng = rand::thread_rng();
        candidates.choose(&mut rng).map(|e| (*e).clone())
    };

    json_typed_no_cache(&RouletteResp { item: chosen })
}

#[derive(Deserialize)]
struct NewQuery {
    since: Option<String>,
}

async fn api_new(State(st): State<AppState>, Query(q): Query<NewQuery>) -> Response {
    let since: f64 = q
        .since
        .as_deref()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    // Only id + title are rendered by the "new since last visit" strip; sending full
    // items here (up to the whole library when since=0) was 600 KB+ of dead payload.
    let items: Vec<serde_json::Value> = {
        let guard = st.index.read().expect("index rwlock poisoned");
        guard
            .items
            .iter()
            .filter(|e| (e.m as f64) > since)
            .map(|e| serde_json::json!({"id": e.id, "title": e.title}))
            .collect()
    };
    json_typed_no_cache(&NewResp {
        items,
        now: unix_now_f64(),
    })
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
    creator: Option<String>,
    cat: Option<String>,
    limit: Option<String>,
}

async fn api_search(State(st): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    let ql = q.q.unwrap_or_default().to_lowercase();
    let cr = q.creator.unwrap_or_default();
    let cat = q.cat.unwrap_or_default();
    let lim: usize = q
        .limit
        .as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(100);

    let out: Vec<Arc<TrackItem>> = {
        let guard = st.index.read().expect("index rwlock poisoned");
        let mut res = Vec::new();
        for (i, e) in guard.items.iter().enumerate() {
            if !cr.is_empty() && e.creator != cr {
                continue;
            }
            if !cat.is_empty() && e.cat != cat {
                continue;
            }
            if !ql.is_empty() {
                let s = &guard.search[i];
                if !s.title_l.contains(&ql) && !s.cat_l.contains(&ql) && !s.creator_l.contains(&ql)
                {
                    continue;
                }
            }
            res.push(e.clone());
            if res.len() >= lim {
                break;
            }
        }
        res
    };

    let total = out.len();
    json_typed_no_cache(&SearchResp { items: out, total })
}

async fn api_playlists(State(st): State<AppState>) -> Response {
    let pls: HashMap<String, Vec<String>> = st.db.kv_get_or("playlists", HashMap::new());
    json_typed_no_cache(&PlaylistsResp { playlists: pls })
}

#[derive(Deserialize)]
struct PlaylistBody {
    action: Option<String>,
    name: Option<String>,
    id: Option<String>,
    ids: Option<Vec<String>>,
    playlists: Option<HashMap<String, Vec<String>>>,
}

async fn api_playlist_post(
    State(st): State<AppState>,
    body: Option<Json<PlaylistBody>>,
) -> Response {
    let body = body.map(|b| b.0).unwrap_or(PlaylistBody {
        action: None,
        name: None,
        id: None,
        ids: None,
        playlists: None,
    });
    let action = body.action.unwrap_or_default();
    let name: String = body
        .name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(60)
        .collect();
    let idv = body.id.unwrap_or_default();

    let pls = st.db.kv_update(
        "playlists",
        HashMap::<String, Vec<String>>::new(),
        |pls| match action.as_str() {
            "create" if !name.is_empty() => {
                pls.entry(name.clone()).or_default();
            }
            "delete" if !name.is_empty() => {
                pls.remove(&name);
            }
            "add" if !name.is_empty() && !idv.is_empty() => {
                let list = pls.entry(name.clone()).or_default();
                if !list.contains(&idv) {
                    list.push(idv.clone());
                }
            }
            "addmany" if !name.is_empty() => {
                // Bulk add (e.g. "Add all shown to playlist") in one round-trip.
                let list = pls.entry(name.clone()).or_default();
                for x in body.ids.iter().flatten().take(5000) {
                    if !list.contains(x) {
                        list.push(x.clone());
                    }
                }
            }
            "remove" if !name.is_empty() && !idv.is_empty() => {
                if let Some(list) = pls.get_mut(&name) {
                    list.retain(|x| x != &idv);
                }
            }
            "import" => {
                // Playlist portability: merge an exported playlists map (no deletes).
                if let Some(map) = &body.playlists {
                    for (n, ids) in map {
                        pls.entry(n.clone())
                            .or_default()
                            .extend(ids.iter().cloned());
                        let list = pls.get_mut(n).unwrap();
                        list.sort();
                        list.dedup();
                    }
                }
            }
            _ => {}
        },
    );
    st.bump_revision();
    json_no_cache(json!({"ok": true, "playlists": pls}))
}

#[derive(Deserialize)]
struct SmartPlaylistBody {
    action: Option<String>,
    name: Option<String>,
    rule: Option<Value>,
    smartplaylists: Option<Vec<Value>>,
}

async fn api_smartplaylist_post(
    State(st): State<AppState>,
    body: Option<Json<SmartPlaylistBody>>,
) -> Response {
    let body = body.map(|b| b.0).unwrap_or(SmartPlaylistBody {
        action: None,
        name: None,
        rule: None,
        smartplaylists: None,
    });
    let action = body.action.unwrap_or_default();
    let name: String = body
        .name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(60)
        .collect();
    let rule = body.rule.unwrap_or_else(|| json!({}));

    let spl = st
        .db
        .kv_update("smartplaylists", Vec::<Value>::new(), |spl| {
            if action == "delete" {
                spl.retain(|s| s.get("name").and_then(|v| v.as_str()) != Some(name.as_str()));
            } else if (action == "create" || action == "update") && !name.is_empty() {
                spl.retain(|s| s.get("name").and_then(|v| v.as_str()) != Some(name.as_str()));
                spl.push(json!({"name": name, "rule": rule}));
            } else if action == "import" {
                // Smart-playlist portability: merge by name, incoming wins.
                if let Some(list) = &body.smartplaylists {
                    for sp in list {
                        let n = sp.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                        if n.is_empty() {
                            continue;
                        }
                        spl.retain(|s| s.get("name").and_then(|v| v.as_str()) != Some(n));
                        spl.push(sp.clone());
                    }
                }
            }
        });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "smartplaylists": spl}))
}

#[derive(Deserialize)]
struct ProgressQuery {
    client: Option<String>,
}

#[derive(Deserialize)]
struct BookmarkBody {
    action: Option<String>,
    id: Option<String>,
    bid: Option<String>,
    pos: Option<f64>,
    label: Option<String>,
}

async fn api_bookmarks_get(State(st): State<AppState>) -> Response {
    let bookmarks: HashMap<String, Vec<Value>> = st.db.kv_get_or("bookmarks", HashMap::new());
    json_no_cache(json!({"bookmarks": bookmarks}))
}

async fn api_bookmarks_post(
    State(st): State<AppState>,
    body: Option<Json<BookmarkBody>>,
) -> Response {
    let body = body.map(|b| b.0).unwrap_or(BookmarkBody {
        action: None,
        id: None,
        bid: None,
        pos: None,
        label: None,
    });
    let action = body.action.unwrap_or_default();
    let idv = body.id.unwrap_or_default();
    let bid = body.bid.unwrap_or_default();
    let pos = body.pos.unwrap_or(0.0);
    let label: String = body
        .label
        .unwrap_or_default()
        .trim()
        .chars()
        .take(64)
        .collect();

    let bookmarks = st
        .db
        .kv_update("bookmarks", HashMap::<String, Vec<Value>>::new(), |map| {
            if action == "add" && !idv.is_empty() && pos.is_finite() && pos >= 0.0 {
                let ts = (unix_now_f64() * 1000.0) as u64;
                let r: u32 = rand::random();
                let new_bid = format!("b_{ts:x}_{:04x}", r & 0xffff);
                let rounded = (pos * 10.0).round() / 10.0;
                let list = map.entry(idv.clone()).or_default();
                list.push(json!({"bid": new_bid, "pos": rounded, "label": label}));
                list.sort_by(|a, b| {
                    let pa = a.get("pos").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let pb = b.get("pos").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    pa.partial_cmp(&pb).unwrap_or(std::cmp::Ordering::Equal)
                });
                if list.len() > 50 {
                    list.truncate(50);
                }
            } else if action == "delete" && !idv.is_empty() && !bid.is_empty() {
                if let Some(list) = map.get_mut(&idv) {
                    list.retain(|x| x.get("bid").and_then(|v| v.as_str()) != Some(bid.as_str()));
                    if list.is_empty() {
                        map.remove(&idv);
                    }
                }
            }
        });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "bookmarks": bookmarks}))
}

#[derive(Deserialize)]
struct LoopBody {
    action: Option<String>,
    id: Option<String>,
    lid: Option<String>,
    a: Option<f64>,
    b: Option<f64>,
    label: Option<String>,
}

async fn api_loops_get(State(st): State<AppState>) -> Response {
    let loops: HashMap<String, Vec<Value>> = st.db.kv_get_or("loops", HashMap::new());
    json_no_cache(json!({"loops": loops}))
}

async fn api_loops_post(State(st): State<AppState>, body: Option<Json<LoopBody>>) -> Response {
    let body = body.map(|b| b.0).unwrap_or(LoopBody {
        action: None,
        id: None,
        lid: None,
        a: None,
        b: None,
        label: None,
    });
    let action = body.action.unwrap_or_default();
    let idv = body.id.unwrap_or_default();
    let lid = body.lid.unwrap_or_default();
    let a = body.a.unwrap_or(0.0);
    let b = body.b.unwrap_or(0.0);
    let label: String = body
        .label
        .unwrap_or_default()
        .trim()
        .chars()
        .take(64)
        .collect();

    let loops = st
        .db
        .kv_update("loops", HashMap::<String, Vec<Value>>::new(), |map| {
            if action == "add"
                && !idv.is_empty()
                && a.is_finite()
                && b.is_finite()
                && a >= 0.0
                && b > a + 0.4
            {
                let ts = (unix_now_f64() * 1000.0) as u64;
                let r: u32 = rand::random();
                let new_lid = format!("l_{ts:x}_{:04x}", r & 0xffff);
                let ra = (a * 10.0).round() / 10.0;
                let rb = (b * 10.0).round() / 10.0;
                let list = map.entry(idv.clone()).or_default();
                list.push(json!({"lid": new_lid, "a": ra, "b": rb, "label": label}));
                list.sort_by(|x, y| {
                    let pa = x.get("a").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let pb = y.get("a").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    pa.partial_cmp(&pb).unwrap_or(std::cmp::Ordering::Equal)
                });
                if list.len() > 30 {
                    list.truncate(30);
                }
            } else if action == "delete" && !idv.is_empty() && !lid.is_empty() {
                if let Some(list) = map.get_mut(&idv) {
                    list.retain(|x| x.get("lid").and_then(|v| v.as_str()) != Some(lid.as_str()));
                    if list.is_empty() {
                        map.remove(&idv);
                    }
                }
            }
        });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "loops": loops}))
}

#[derive(Deserialize)]
struct SampleBody {
    action: Option<String>,
    id: Option<String>,
    sid: Option<String>,
    a: Option<f64>,
    b: Option<f64>,
    label: Option<String>,
    loop_mode: Option<bool>,
}

async fn api_samples_get(State(st): State<AppState>) -> Response {
    let samples: Vec<Value> = st.db.kv_get_or("samples", Vec::new());
    json_no_cache(json!({"samples": samples}))
}

async fn api_samples_post(State(st): State<AppState>, body: Option<Json<SampleBody>>) -> Response {
    let body = body.map(|b| b.0).unwrap_or(SampleBody {
        action: None,
        id: None,
        sid: None,
        a: None,
        b: None,
        label: None,
        loop_mode: None,
    });
    let action = body.action.unwrap_or_default();
    let idv = body.id.unwrap_or_default();
    let sid = body.sid.unwrap_or_default();
    let a = body.a.unwrap_or(0.0);
    let b = body.b.unwrap_or(0.0);
    let loop_mode = body.loop_mode.unwrap_or(true);
    let label: String = body
        .label
        .unwrap_or_default()
        .trim()
        .chars()
        .take(64)
        .collect();

    let samples = st.db.kv_update("samples", Vec::<Value>::new(), |list| {
        if action == "add"
            && !idv.is_empty()
            && a.is_finite()
            && b.is_finite()
            && a >= 0.0
            && b > a + 0.4
        {
            let ts = (unix_now_f64() * 1000.0) as u64;
            let r: u32 = rand::random();
            let new_sid = format!("s_{ts:x}_{:04x}", r & 0xffff);
            let ra = (a * 10.0).round() / 10.0;
            let rb = (b * 10.0).round() / 10.0;
            list.insert(
                0,
                json!({
                    "sid": new_sid,
                    "id": idv,
                    "a": ra,
                    "b": rb,
                    "label": label,
                    "loop_mode": loop_mode,
                    "created": ts / 1000,
                }),
            );
            if list.len() > 200 {
                list.truncate(200);
            }
        } else if action == "delete" && !sid.is_empty() {
            list.retain(|x| x.get("sid").and_then(|v| v.as_str()) != Some(sid.as_str()));
        }
    });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "samples": samples}))
}

#[derive(Deserialize)]
struct SampleExportQuery {
    id: Option<String>,
    a: Option<f64>,
    b: Option<f64>,
    name: Option<String>,
}

/// Pure-Rust proportional MP3 byte-slice fallback when ffmpeg is unavailable.
fn slice_mp3_bytes_fallback(data: &[u8], dur: f64, a: f64, b: f64) -> Vec<u8> {
    // Skip ID3v2 header if present
    let audio_start = if data.len() >= 10 && &data[0..3] == b"ID3" {
        let sz = (((data[6] & 0x7f) as usize) << 21)
            | (((data[7] & 0x7f) as usize) << 14)
            | (((data[8] & 0x7f) as usize) << 7)
            | ((data[9] & 0x7f) as usize);
        (10 + sz).min(data.len())
    } else {
        0
    };
    let audio = &data[audio_start..];
    if audio.is_empty() || !dur.is_finite() || dur <= 0.0 {
        return audio.to_vec();
    }
    let fa = (a / dur).clamp(0.0, 1.0);
    let fb = (b / dur).clamp(fa, 1.0);
    let s = ((audio.len() as f64) * fa) as usize;
    let e = (((audio.len() as f64) * fb) as usize).max((s + 417).min(audio.len()));
    audio[s.min(audio.len())..e.min(audio.len())].to_vec()
}

async fn api_sample_export(
    State(st): State<AppState>,
    Query(q): Query<SampleExportQuery>,
) -> Response {
    let Some(id) = q.id.filter(|s| !s.is_empty()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let a = q.a.unwrap_or(0.0).max(0.0);
    let b = q.b.unwrap_or(0.0);
    if !a.is_finite() || !b.is_finite() || b <= a + 0.2 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let path = PathBuf::from(&item.p);
    if !path.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }

    let label = q
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&item.title);
    let raw_fname = format!("{label}_{:.0}s-{:.0}s.mp3", a, b);
    let safe_ascii = sanitize_download_filename(&raw_fname);
    let encoded = utf8_percent_encode(&raw_fname, RFC5987_ENCODE_SET).to_string();
    let cd = format!(r#"attachment; filename="{safe_ascii}"; filename*=UTF-8''{encoded}"#);

    // Prefer ffmpeg stream-copy when installed; fall back to pure-Rust byte-range slice
    let a_str = format!("{a:.3}");
    let b_str = format!("{b:.3}");
    let ff_out = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &a_str,
            "-to",
            &b_str,
            "-i",
        ])
        .arg(&path)
        .args(["-c", "copy", "-f", "mp3", "pipe:1"])
        .output()
        .await;

    let bytes: Vec<u8> = match ff_out {
        Ok(out) if out.status.success() && !out.stdout.is_empty() => out.stdout,
        _ => match tokio::fs::read(&path).await {
            Ok(raw) => {
                let dur = if item.dur > 0.0 {
                    item.dur
                } else {
                    crate::media::probe_duration(&path, &st.config.ffprobe_bin)
                };
                slice_mp3_bytes_fallback(&raw, dur, a, b)
            }
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
    };

    if bytes.is_empty() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "audio/mpeg")
        .header(header::CONTENT_LENGTH, bytes.len())
        .header(header::CONTENT_DISPOSITION, cd)
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(bytes))
        .unwrap()
}

#[derive(Deserialize)]
struct TagsBody {
    action: Option<String>,
    id: Option<String>,
    tag: Option<String>,
    tags: Option<Vec<String>>,
    from: Option<String>,
    to: Option<String>,
}

fn normalize_tag(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_control())
        .take(32)
        .collect::<String>()
        .trim()
        .to_string()
}

async fn api_tags_get(State(st): State<AppState>) -> Response {
    let tags: HashMap<String, Vec<String>> = st.db.kv_get_or("tags", HashMap::new());
    json_no_cache(json!({"tags": tags}))
}

async fn api_tags_post(State(st): State<AppState>, body: Option<Json<TagsBody>>) -> Response {
    let body = body.map(|b| b.0).unwrap_or(TagsBody {
        action: None,
        id: None,
        tag: None,
        tags: None,
        from: None,
        to: None,
    });
    let action = body.action.unwrap_or_default();
    let idv = body.id.unwrap_or_default();
    let one_tag = normalize_tag(body.tag.as_deref().unwrap_or(""));
    let multi_tags = body.tags;

    let from_tag = normalize_tag(body.from.as_deref().unwrap_or(""));
    let to_tag = normalize_tag(body.to.as_deref().unwrap_or(""));
    let tags = st
        .db
        .kv_update("tags", HashMap::<String, Vec<String>>::new(), |map| {
            // Global tag-manager operations (no track id required)
            if action == "rename" {
                if !from_tag.is_empty() && !to_tag.is_empty() {
                    for list in map.values_mut() {
                        if list.iter().any(|t| t == &from_tag) {
                            for t in list.iter_mut() {
                                if *t == from_tag {
                                    *t = to_tag.clone();
                                }
                            }
                            list.sort();
                            list.dedup();
                            list.truncate(24);
                        }
                    }
                    map.retain(|_, v| !v.is_empty());
                }
                return;
            }
            if action == "delete" {
                if !from_tag.is_empty() {
                    for list in map.values_mut() {
                        list.retain(|t| t != &from_tag);
                    }
                    map.retain(|_, v| !v.is_empty());
                }
                return;
            }
            if idv.is_empty() {
                return;
            }
            match action.as_str() {
                "add" if !one_tag.is_empty() => {
                    let list = map.entry(idv.clone()).or_default();
                    if !list.contains(&one_tag) && list.len() < 24 {
                        list.push(one_tag.clone());
                        list.sort();
                    }
                }
                "remove" if !one_tag.is_empty() => {
                    if let Some(list) = map.get_mut(&idv) {
                        list.retain(|t| t != &one_tag);
                        if list.is_empty() {
                            map.remove(&idv);
                        }
                    }
                }
                "set" => {
                    let mut clean: Vec<String> = multi_tags
                        .as_deref()
                        .unwrap_or(&[])
                        .iter()
                        .map(|s| normalize_tag(s))
                        .filter(|s| !s.is_empty())
                        .collect();
                    clean.sort();
                    clean.dedup();
                    clean.truncate(24);
                    if clean.is_empty() {
                        map.remove(&idv);
                    } else {
                        map.insert(idv.clone(), clean);
                    }
                }
                _ => {}
            }
        });
    st.bump_revision();
    json_no_cache(json!({"ok": true, "tags": tags}))
}

#[derive(Deserialize)]
struct WaveformQuery {
    id: Option<String>,
    bins: Option<usize>,
}

async fn api_waveform(
    State(st): State<AppState>,
    Query(q): Query<WaveformQuery>,
    headers: HeaderMap,
) -> Response {
    let Some(id) = q.id.filter(|s| !s.is_empty()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(item) = st.item_by_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let bins_n = q.bins.unwrap_or(100).clamp(16, 200);
    let mtime = item.m;
    let etag = format!("W/\"wf-{}-{}-{}\"", item.id, mtime, bins_n);
    let etag_hv =
        HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("W/\"wf\""));
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(',').any(|part| part.trim() == etag))
        .unwrap_or(false)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, etag_hv)
            .header(
                header::CACHE_CONTROL,
                "private, max-age=604800, stale-while-revalidate=86400",
            )
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
    }

    let path = PathBuf::from(&item.p);
    if !path.is_file() && crate::media::waveform_cached(&st.db, &id, mtime).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }

    let bins =
        crate::media::waveform_for_track(&st, &item.id, mtime, &path, item.dur, bins_n).await;
    let body = serde_json::to_vec(&json!({"id": id, "bins": bins})).unwrap_or_default();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ETAG, etag_hv)
        .header(
            header::CACHE_CONTROL,
            "private, max-age=604800, stale-while-revalidate=86400",
        )
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn api_progress_get(State(st): State<AppState>, Query(q): Query<ProgressQuery>) -> Response {
    let cid = q.client.unwrap_or_default();
    if cid.is_empty() {
        return json_no_cache(json!({"progress": null}));
    }
    let val: Option<Value> = st.db.kv_get(&format!("client:{cid}"));
    json_no_cache(json!({"progress": val}))
}

#[derive(Deserialize)]
struct ProgressBody {
    client: Option<String>,
    id: Option<Value>,
    pos: Option<f64>,
}

async fn api_progress_post(
    State(st): State<AppState>,
    body: Option<Json<ProgressBody>>,
) -> Response {
    let body = body.map(|b| b.0).unwrap_or(ProgressBody {
        client: None,
        id: None,
        pos: None,
    });
    let cid: String = body
        .client
        .unwrap_or_default()
        .trim()
        .chars()
        .take(64)
        .collect();
    if !cid.is_empty() {
        let pos = body.pos.unwrap_or(0.0);
        let id = body.id.unwrap_or(Value::Null);
        st.db.kv_set(
            &format!("client:{cid}"),
            &json!({"id": id, "pos": pos, "ts": unix_now_f64()}),
        );
    }
    json_no_cache(json!({"ok": true}))
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}

fn spawn_fetch_task(st: AppState, url: String) {
    tokio::spawn(async move {
        let _guard = st.fetch_lock.lock().await;
        {
            let mut fs = st.fetch_status.write().unwrap();
            fs.status = "running".to_string();
            fs.detail = url.clone();
            fs.started = Some(unix_now_f64());
        }
        st.bump_revision();

        let script = st.config.fetch_cmd.clone();
        if script.is_empty() {
            let mut fs = st.fetch_status.write().unwrap();
            fs.status = "error".to_string();
            fs.detail = "GHOSTBOX_FETCH_CMD is not configured".to_string();
            fs.finished = Some(unix_now_f64());
            st.bump_revision();
            return;
        }
        let res = tokio::time::timeout(
            Duration::from_secs(1800),
            Command::new("sh")
                .arg("-c")
                .arg(format!("{script} \"$1\""))
                .arg("ghostbox-hook")
                .arg(&url)
                .output(),
        )
        .await;

        match res {
            Ok(Ok(output)) => {
                let ok = output.status.success();
                let out_s = String::from_utf8_lossy(&output.stdout);
                let err_s = String::from_utf8_lossy(&output.stderr);
                let msg = if !out_s.is_empty() { &out_s } else { &err_s };
                let mut fs = st.fetch_status.write().unwrap();
                fs.status = if ok { "done" } else { "error" }.to_string();
                fs.detail = tail_chars(msg, 300);
                fs.finished = Some(unix_now_f64());
            }
            Ok(Err(e)) => {
                let mut fs = st.fetch_status.write().unwrap();
                fs.status = "error".to_string();
                fs.detail = e.to_string().chars().take(200).collect();
                fs.finished = Some(unix_now_f64());
            }
            Err(_) => {
                let mut fs = st.fetch_status.write().unwrap();
                fs.status = "error".to_string();
                fs.detail = "timeout".to_string();
                fs.finished = Some(unix_now_f64());
            }
        }
        st.bump_revision();

        let st2 = st.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if scan(&st2.db, &st2.config.lib_dir, None) {
                st2.reload_index();
            }
        })
        .await;
    });
}

fn spawn_add_creator_task(st: AppState, url: String) {
    tokio::spawn(async move {
        let _guard = st.add_lock.lock().await;
        {
            let mut ads = st.add_status.write().unwrap();
            ads.status = "running".to_string();
            ads.detail = url.clone();
            ads.log.clear();
        }

        let script = st.config.add_creator_cmd.clone();
        if script.is_empty() {
            // Built-in Rust importer: runs in-process, no external script needed.
            let lib = st.config.lib_dir.clone();
            let url_c = url.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                let mut lines: Vec<String> = Vec::new();
                let r =
                    crate::import::run(&url_c, &lib, "", None, &mut |l| lines.push(l.to_string()));
                (r, lines)
            })
            .await;
            {
                let mut ads = st.add_status.write().unwrap();
                match outcome {
                    Ok((Ok(()), lines)) => {
                        ads.status = "done".to_string();
                        ads.log = tail_chars(&lines.join("\n"), 500);
                    }
                    Ok((Err(e), lines)) => {
                        ads.status = "error".to_string();
                        let mut all = lines.join("\n");
                        if !all.is_empty() {
                            all.push('\n');
                        }
                        all.push_str(&e);
                        ads.log = tail_chars(&all, 500);
                    }
                    Err(e) => {
                        ads.status = "error".to_string();
                        ads.log = e.to_string().chars().take(300).collect();
                    }
                }
                ads.finished = Some(unix_now_f64());
            }
            let st2 = st.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if scan(&st2.db, &st2.config.lib_dir, None) {
                    st2.reload_index();
                }
            })
            .await;
            return;
        }
        let res = tokio::time::timeout(
            Duration::from_secs(14400),
            Command::new("sh")
                .arg("-c")
                .arg(format!("{script} \"$1\""))
                .arg("ghostbox-hook")
                .arg(&url)
                .output(),
        )
        .await;

        match res {
            Ok(Ok(output)) => {
                let ok = output.status.success();
                let out_s = String::from_utf8_lossy(&output.stdout);
                let err_s = String::from_utf8_lossy(&output.stderr);
                let msg = if !out_s.is_empty() { &out_s } else { &err_s };
                let mut ads = st.add_status.write().unwrap();
                ads.status = if ok { "done" } else { "error" }.to_string();
                ads.log = tail_chars(msg, 500);
                ads.finished = Some(unix_now_f64());
            }
            Ok(Err(e)) => {
                let mut ads = st.add_status.write().unwrap();
                ads.status = "error".to_string();
                ads.log = e.to_string().chars().take(300).collect();
                ads.finished = Some(unix_now_f64());
            }
            Err(_) => {
                let mut ads = st.add_status.write().unwrap();
                ads.status = "error".to_string();
                ads.log = "timeout".to_string();
                ads.finished = Some(unix_now_f64());
            }
        }

        let st2 = st.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if scan(&st2.db, &st2.config.lib_dir, None) {
                st2.reload_index();
            }
        })
        .await;
    });
}

#[derive(Deserialize)]
struct UrlQuery {
    url: Option<String>,
}

#[derive(Deserialize)]
struct UrlBody {
    url: Option<String>,
}

async fn api_fetch_get(State(st): State<AppState>, Query(q): Query<UrlQuery>) -> Response {
    let url = q.url.unwrap_or_default().trim().to_string();
    if url.is_empty() {
        let fetch = st.fetch_status.read().unwrap().clone();
        return json_no_cache(json!({"ok": false, "error": "no url", "fetch": fetch}));
    }
    spawn_fetch_task(st, url);
    json_no_cache(json!({"ok": true, "started": true}))
}

async fn api_fetch_post(State(st): State<AppState>, body: Option<Json<UrlBody>>) -> Response {
    let url = body
        .and_then(|b| b.0.url)
        .unwrap_or_default()
        .trim()
        .to_string();
    if url.is_empty() {
        return json_no_cache(json!({"ok": false, "error": "no url"}));
    }
    spawn_fetch_task(st, url);
    json_no_cache(json!({"ok": true, "started": true}))
}

async fn api_fetch_status(State(st): State<AppState>) -> Response {
    let fetch = st.fetch_status.read().unwrap().clone();
    json_no_cache(json!({"fetch": fetch}))
}

async fn api_addcreator_get(State(st): State<AppState>, Query(q): Query<UrlQuery>) -> Response {
    let url = q.url.unwrap_or_default().trim().to_string();
    if url.is_empty() {
        let add = st.add_status.read().unwrap().clone();
        return json_no_cache(json!({"ok": false, "error": "no url", "add": add}));
    }
    spawn_add_creator_task(st, url);
    json_no_cache(json!({"ok": true, "started": true}))
}

async fn api_addcreator_post(State(st): State<AppState>, body: Option<Json<UrlBody>>) -> Response {
    let url = body
        .and_then(|b| b.0.url)
        .unwrap_or_default()
        .trim()
        .to_string();
    if url.is_empty() {
        return json_no_cache(json!({"ok": false, "error": "no url"}));
    }
    spawn_add_creator_task(st, url);
    json_no_cache(json!({"ok": true, "started": true}))
}

async fn api_addcreator_status(State(st): State<AppState>) -> Response {
    let add = st.add_status.read().unwrap().clone();
    json_no_cache(json!({"add": add}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_range() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some(Ok((0, 99))));
        assert_eq!(parse_range("bytes=500-", 1000), Some(Ok((500, 999))));
        assert_eq!(parse_range("bytes=-100", 1000), Some(Ok((900, 999))));
        assert_eq!(parse_range("bytes=0-5000", 1000), Some(Ok((0, 999))));
        assert_eq!(parse_range("bytes=1000-1200", 1000), Some(Err(())));
        assert_eq!(parse_range("bytes=500-200", 1000), Some(Err(())));
        assert_eq!(parse_range("bytes=-0", 1000), Some(Err(())));
        assert_eq!(parse_range("bytes=0-10", 0), Some(Err(())));
    }

    #[test]
    fn test_sanitize_download_filename() {
        assert_eq!(
            sanitize_download_filename("Hello: World/Test?"),
            "Hello  World Test.mp3"
        );
        // non-ASCII must never reach the Content-Disposition header (panicked before)
        let s = sanitize_download_filename("No Need To Be Shy ♥");
        assert!(s.is_ascii(), "{s:?}");
        assert_eq!(s, "No Need To Be Shy.mp3");
        assert!(HeaderValue::from_str(&format!(r#"attachment; filename="{s}""#)).is_ok());
    }
}
