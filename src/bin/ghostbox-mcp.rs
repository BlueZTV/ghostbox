//! GhostBox MCP server (Model Context Protocol, stdio transport).
//!
//! Lets AI agents drive a GhostBox server over its HTTP API:
//! search the library, read stats, manage playlists and tags, and import
//! creators from a URL ("add this creator").
//!
//! Zero extra tooling: plain newline-delimited JSON-RPC on stdin/stdout.
//!
//! Env:
//!     GHOSTBOX_URL    base URL of the server (default http://127.0.0.1:8420)
//!     GHOSTBOX_TOKEN  optional Bearer token for proxied deployments
//!
//! MCP client config:
//!     "ghostbox": {
//!       "command": "/path/to/ghostbox-mcp",
//!       "env": { "GHOSTBOX_URL": "http://127.0.0.1:8420" }
//!     }

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

const PROTOCOL_VERSION: &str = "2025-06-18";
const ADD_POLL_SECS: u64 = 1200;

fn base() -> String {
    std::env::var("GHOSTBOX_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8420".to_string())
        .trim_end_matches('/')
        .to_string()
}

fn token() -> String {
    std::env::var("GHOSTBOX_TOKEN").unwrap_or_default()
}

fn http_get(path: &str) -> Result<Value, String> {
    let url = format!("{}{}", base(), path);
    let mut req = ureq::get(&url).timeout(Duration::from_secs(180));
    let t = token();
    if !t.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", t));
    }
    req = req
        .set("Accept", "application/json")
        .set("User-Agent", "ghostbox-mcp/1.0");
    match req.call() {
        Ok(resp) => {
            let text = resp
                .into_string()
                .map_err(|e| format!("read failed: {e}"))?;
            serde_json::from_str(&text).map_err(|e| format!("bad json: {e}"))
        }
        Err(e) => Err(format!("request failed: {e}")),
    }
}

fn http_post(path: &str, body: &Value) -> Result<Value, String> {
    let url = format!("{}{}", base(), path);
    let mut req = ureq::post(&url)
        .timeout(Duration::from_secs(180))
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", "ghostbox-mcp/1.0");
    let t = token();
    if !t.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", t));
    }
    let payload = body.to_string();
    match req.send_string(&payload) {
        Ok(resp) => {
            let text = resp
                .into_string()
                .map_err(|e| format!("read failed: {e}"))?;
            serde_json::from_str(&text).map_err(|e| format!("bad json: {e}"))
        }
        Err(e) => Err(format!("request failed: {e}")),
    }
}

fn qs(s: &str) -> String {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

fn fmt_dur(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}h{:02}m{:02}s", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

fn track_line(x: &Value, plays: &Value) -> String {
    let mut bits = vec![s(x, "title"), "by".into(), s(x, "creator")];
    let cat = s(x, "cat");
    if !cat.is_empty() && cat != "General" {
        bits.push(format!("({cat})"));
    }
    let dur = x.get("dur").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if dur > 0.0 {
        bits.push(format!("[{}]", fmt_dur(dur)));
    }
    if let Some(n) = plays.get(s(x, "id")).and_then(|v| v.as_i64()) {
        if n > 0 {
            bits.push(format!("plays: {n}"));
        }
    }
    format!("{}  id={}", bits.join(" "), s(x, "id"))
}

// ------------------------------------------------------------------ tools

fn tool_overview(_a: &Value) -> Result<String, String> {
    let d = http_get("/api/index.json")?;
    let items = d
        .get("items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let state = d.get("state").cloned().unwrap_or(Value::Null);
    let mut creators: std::collections::BTreeMap<String, usize> = Default::default();
    let mut cats: std::collections::BTreeMap<String, usize> = Default::default();
    let mut total = 0.0;
    for x in &items {
        *creators.entry(s(x, "creator")).or_insert(0) += 1;
        *cats.entry(s(x, "cat")).or_insert(0) += 1;
        total += x.get("dur").and_then(|v| v.as_f64()).unwrap_or(0.0);
    }
    let plays = state.get("plays").cloned().unwrap_or(json!({}));
    let mut pv: Vec<(String, i64)> = plays
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    pv.sort_by_key(|(_, n)| -n);
    let top_plays = if pv.is_empty() {
        "none".to_string()
    } else {
        pv.iter()
            .take(5)
            .map(|(id, n)| format!("{id} x{n}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let pl = state
        .get("playlists")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .map(|(k, v)| format!("{} ({})", k, v.as_array().map(|a| a.len()).unwrap_or(0)))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| "none".into());
    let favs = state
        .get("favs")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let mut cs: Vec<(&String, &usize)> = creators.iter().collect();
    cs.sort_by_key(|(_, v)| std::cmp::Reverse(**v));
    let mut ks: Vec<(&String, &usize)> = cats.iter().collect();
    ks.sort_by_key(|(_, v)| std::cmp::Reverse(**v));
    Ok(format!(
        "Tracks: {}\nCreators: {}\nTotal runtime: {}\nFavourites: {}\nPlaylists: {}\nMost played: {}\n\nCreators: {}\n\nCategories: {}",
        items.len(),
        creators.len(),
        fmt_dur(total),
        favs,
        pl,
        top_plays,
        cs.iter().map(|(k, v)| format!("{k} ({v})")).collect::<Vec<_>>().join(", "),
        ks.iter().map(|(k, v)| format!("{k} ({v})")).collect::<Vec<_>>().join(", ")
    ))
}

fn tool_list_creators(_a: &Value) -> Result<String, String> {
    let d = http_get("/api/index.json")?;
    let items = d
        .get("items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut c: std::collections::BTreeMap<String, (usize, f64)> = Default::default();
    for x in &items {
        let e = c.entry(s(x, "creator")).or_insert((0, 0.0));
        e.0 += 1;
        e.1 += x.get("dur").and_then(|v| v.as_f64()).unwrap_or(0.0);
    }
    let mut v: Vec<_> = c.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
    if v.is_empty() {
        return Ok("No creators.".into());
    }
    Ok(v.iter()
        .map(|(k, (n, d))| format!("{k}: {n} tracks, {}", fmt_dur(*d)))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn tool_search(a: &Value) -> Result<String, String> {
    let limit = a
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(25)
        .min(200);
    let mut params = vec![format!("limit={limit}")];
    if let Some(q) = a.get("query").and_then(|v| v.as_str()) {
        if !q.is_empty() {
            params.push(format!("q={}", qs(q)));
        }
    }
    if let Some(c) = a.get("creator").and_then(|v| v.as_str()) {
        if !c.is_empty() {
            params.push(format!("creator={}", qs(c)));
        }
    }
    if let Some(c) = a.get("category").and_then(|v| v.as_str()) {
        if !c.is_empty() {
            params.push(format!("cat={}", qs(c)));
        }
    }
    let d = http_get(&format!("/api/search?{}", params.join("&")))?;
    let items = d
        .get("items")
        .or_else(|| d.get("results"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if items.is_empty() {
        return Ok("No matches.".into());
    }
    let plays = d
        .get("state")
        .and_then(|st| st.get("plays"))
        .cloned()
        .unwrap_or(json!({}));
    let mut out = vec![format!("{} result(s):", items.len())];
    for x in &items {
        out.push(track_line(x, &plays));
    }
    Ok(out.join("\n"))
}

fn tool_add_creator(a: &Value) -> Result<String, String> {
    let url = a
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if url.is_empty() {
        return Ok(
            "ERROR: url is required (a creator profile or playlist link the importer supports)"
                .into(),
        );
    }
    let wait = a.get("wait").and_then(|v| v.as_bool()).unwrap_or(true);
    http_post("/api/addcreator", &json!({"url": url}))?;
    if !wait {
        return Ok("Import started. Poll tool add_creator_status for progress.".into());
    }
    let t0 = Instant::now();
    let mut last = String::new();
    while t0.elapsed().as_secs() < ADD_POLL_SECS {
        std::thread::sleep(Duration::from_secs(3));
        let d = match http_get("/api/addcreator/status") {
            Ok(d) => d,
            Err(e) => return Ok(format!("status poll failed: {e}")),
        };
        let adv = d.get("add").cloned().unwrap_or_else(|| d.clone());
        let status = s(&adv, "status");
        let log = s(&adv, "log");
        if (status == "done" || status == "error")
            && (log != last || adv.get("finished").map(|v| !v.is_null()).unwrap_or(false))
        {
            let lines: Vec<&str> = log.lines().collect();
            let tail = lines[lines.len().saturating_sub(12)..].join("\n");
            return Ok(format!("Import {status}.\n{tail}"));
        }
        last = log;
    }
    let lines: Vec<&str> = last.lines().collect();
    Ok(format!(
        "Still running after {} min. Poll add_creator_status; last log:\n{}",
        ADD_POLL_SECS / 60,
        lines[lines.len().saturating_sub(12)..].join("\n")
    ))
}

fn tool_add_creator_status(_a: &Value) -> Result<String, String> {
    let d = http_get("/api/addcreator/status")?;
    let adv = d.get("add").cloned().unwrap_or(d);
    let log = s(&adv, "log");
    let tail: String = log
        .chars()
        .rev()
        .take(2000)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Ok(format!(
        "status: {}\nurl: {}\nlog:\n{}",
        s(&adv, "status"),
        s(&adv, "detail"),
        if tail.trim().is_empty() {
            "(no log)".into()
        } else {
            tail
        }
    ))
}

fn tool_rescan(_a: &Value) -> Result<String, String> {
    let d = http_post("/api/rescan", &json!({}))?;
    Ok(format!(
        "Rescan requested: {} (scanner picks it up within a second)",
        d.get("ok").and_then(|v| v.as_bool()).unwrap_or(false)
    ))
}

fn tool_list_playlists(_a: &Value) -> Result<String, String> {
    let d = http_get("/api/index.json")?;
    let state = d.get("state").cloned().unwrap_or(Value::Null);
    let pls = state
        .get("playlists")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let spl = state
        .get("smartplaylists")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if pls.is_empty() && spl.is_empty() {
        return Ok("No playlists.".into());
    }
    let mut out: Vec<String> = pls
        .iter()
        .map(|(k, v)| {
            format!(
                "{}: {} tracks",
                k,
                v.as_array().map(|a| a.len()).unwrap_or(0)
            )
        })
        .collect();
    out.extend(spl.iter().map(|x| format!("smart: {}", s(x, "name"))));
    Ok(out.join("\n"))
}

fn tool_playlist(a: &Value) -> Result<String, String> {
    let action = a.get("action").and_then(|v| v.as_str()).unwrap_or("add");
    let name = a
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let tid = a
        .get("track_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return Ok("ERROR: name is required".into());
    }
    let d = http_post(
        "/api/playlist",
        &json!({"action": action, "name": name, "id": tid}),
    )?;
    let out: Vec<String> = d
        .get("playlists")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .map(|(k, v)| {
                    format!(
                        "{}: {} tracks",
                        k,
                        v.as_array().map(|a| a.len()).unwrap_or(0)
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(format!(
        "Playlist '{name}' {action} ok.\n{}",
        out.join("\n")
    ))
}

fn tool_tag_track(a: &Value) -> Result<String, String> {
    let action = a.get("action").and_then(|v| v.as_str()).unwrap_or("add");
    let tid = a
        .get("track_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let tag = a
        .get("tag")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if tid.is_empty() || tag.is_empty() {
        return Ok("ERROR: track_id and tag are required".into());
    }
    http_post(
        "/api/tags",
        &json!({"action": action, "id": tid, "tag": tag}),
    )?;
    Ok(format!("Tag '{tag}' {action} on {tid}: ok"))
}

fn tool_fav(a: &Value) -> Result<String, String> {
    let tid = a
        .get("track_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let on = match a.get("on") {
        Some(Value::String(v)) => {
            !(v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"))
        }
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(1) != 0,
        _ => true,
    };
    let d = http_get(&format!(
        "/api/fav?id={}&on={}",
        qs(&tid),
        if on { 1 } else { 0 }
    ))?;
    Ok(format!(
        "Favourite {tid}: {} ({} total)",
        d.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        d.get("favs")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0)
    ))
}

fn tools() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("library_overview", "Overview of the audio library: track count, creators, categories, total runtime, favourites and playlists.", json!({"type":"object","properties":{}})),
        ("list_creators", "List every creator in the library with track counts and total runtime.", json!({"type":"object","properties":{}})),
        ("search", "Search tracks by text and/or filter by creator or category. Returns ids usable with the playlist/tag/favourite tools.", json!({"type":"object","properties":{"query":{"type":"string","description":"Free text over titles, creators, categories and tags"},"creator":{"type":"string","description":"Exact creator name filter"},"category":{"type":"string","description":"Exact category filter"},"limit":{"type":"integer","description":"Max results (default 25)"}}})),
        ("add_creator", "Import a new creator from a URL (YouTube channel/playlist/video, or any profile the server's importer supports). Waits for the import to finish and returns its log.", json!({"type":"object","properties":{"url":{"type":"string","description":"Creator/playlist URL"},"wait":{"type":"boolean","description":"Wait for completion (default true; long imports can take many minutes)"}},"required":["url"]})),
        ("add_creator_status", "Current status and log of the creator import task.", json!({"type":"object","properties":{}})),
        ("rescan", "Ask the server to rescan the library folder now (picks up files added out of band).", json!({"type":"object","properties":{}})),
        ("list_playlists", "List playlists (and smart playlists) with track counts.", json!({"type":"object","properties":{}})),
        ("playlist", "Create/delete a playlist, or add/remove a track from one.", json!({"type":"object","properties":{"action":{"type":"string","enum":["create","delete","add","remove"]},"name":{"type":"string"},"track_id":{"type":"string","description":"Track id, required for add/remove"}},"required":["action","name"]})),
        ("tag_track", "Add or remove a tag on one track (tags are global library state).", json!({"type":"object","properties":{"action":{"type":"string","enum":["add","remove"]},"track_id":{"type":"string"},"tag":{"type":"string"}},"required":["action","track_id","tag"]})),
        ("fav", "Favourite or unfavourite a track.", json!({"type":"object","properties":{"track_id":{"type":"string"},"on":{"type":"string","description":"1 to favourite, 0 to unfavourite"}},"required":["track_id"]})),
    ]
}

fn call_tool(name: &str, args: &Value) -> Result<String, String> {
    match name {
        "library_overview" => tool_overview(args),
        "list_creators" => tool_list_creators(args),
        "search" => tool_search(args),
        "add_creator" => tool_add_creator(args),
        "add_creator_status" => tool_add_creator_status(args),
        "rescan" => tool_rescan(args),
        "list_playlists" => tool_list_playlists(args),
        "playlist" => tool_playlist(args),
        "tag_track" => tool_tag_track(args),
        "fav" => tool_fav(args),
        _ => Err(format!("Unknown tool: {name}")),
    }
}

fn handle(msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = msg.get("id").cloned();
    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0", "id": id,
            "result": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "ghostbox", "version": "1.0.0" }
            }
        })),
        "notifications/initialized" => None,
        "ping" => Some(json!({"jsonrpc": "2.0", "id": id, "result": {}})),
        "tools/list" => {
            let ts: Vec<Value> = tools()
                .into_iter()
                .map(|(n, d, sc)| json!({"name": n, "description": d, "inputSchema": sc}))
                .collect();
            Some(json!({"jsonrpc": "2.0", "id": id, "result": {"tools": ts}}))
        }
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let known = tools().iter().any(|(n, _, _)| *n == name);
            if !known {
                return Some(json!({"jsonrpc": "2.0", "id": id, "result": {
                    "content": [{"type": "text", "text": format!("Unknown tool: {name}")}], "isError": true
                }}));
            }
            let (text, is_err) = match call_tool(name, &args) {
                Ok(t) => (t, false),
                Err(e) => (format!("Tool failed: {e}"), true),
            };
            Some(json!({"jsonrpc": "2.0", "id": id, "result": {
                "content": [{"type": "text", "text": text}], "isError": is_err
            }}))
        }
        m if m.starts_with("notifications/") => None,
        _ => {
            if id.is_some() {
                Some(
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("Unknown method: {method}")}}),
                )
            } else {
                None
            }
        }
    }
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("bad json line: {e}");
                continue;
            }
        };
        if let Some(resp) = handle(&msg) {
            let _ = writeln!(out, "{}", serde_json::to_string(&resp).unwrap_or_default());
            let _ = out.flush();
        }
    }
}
