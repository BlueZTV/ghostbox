//! Built-in creator importer (pure Rust; replaces the old Python helper).
//!
//! Downloads a creator's uploads as MP3s into the library folder:
//!
//! ```text
//! <GHOSTBOX_LIB_DIR>/<Creator>/<Category>/<Title>.mp3
//! ```
//!
//! Accepts YouTube channels, playlists and single videos, plus any other site
//! yt-dlp can extract audio from (SoundCloud, Bandcamp, most video sites).
//! Profile-style audio hosts that yt-dlp has no extractor for are scraped
//! directly here. Categories are generic library words: `--category` wins,
//! otherwise new items land in `General`.
//!
//! Exposed both as the `ghostbox import <url>` subcommand and built into the
//! server's `+ Add Creator` endpoint (no external script required).

use regex_lite::Regex;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120 Safari/537.36";

/// Make a folder/title-safe name: swap forbidden characters for spaces, collapse
/// whitespace, trim dots, cap at 80 chars, fall back to "Unknown".
pub fn sanitize(name: &str) -> String {
    let bad = Regex::new(r#"[<>:"/\\|?*]"#).unwrap();
    let ws = Regex::new(r"\s+").unwrap();
    let s = bad.replace_all(name, " ");
    let s = ws.replace_all(&s, " ");
    let s = s.trim().trim_matches('.');
    let out: String = s.chars().take(80).collect();
    if out.is_empty() {
        "Unknown".to_string()
    } else {
        out
    }
}

/// Category is a generic, library-friendly word (Podcasts, ASMR, Music, ...);
/// without an explicit choice everything lands in "General" (scanner fallback).
pub fn category_for(arg: Option<&str>) -> String {
    match arg {
        Some(c) if !c.trim().is_empty() => sanitize(c),
        _ => "General".to_string(),
    }
}

fn which(bin: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(':') {
            let p = Path::new(dir).join(bin);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn find_tool(name: &str) -> Option<PathBuf> {
    if let Some(p) = which(name) {
        return Some(p);
    }
    let home = std::env::var("HOME").ok()?;
    let local = PathBuf::from(home).join(".local/bin").join(name);
    if local.is_file() {
        return Some(local);
    }
    None
}

fn ytdlp() -> Result<PathBuf, String> {
    if let Ok(p) = std::env::var("GHOSTBOX_YTDLP") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
    }
    find_tool("yt-dlp")
        .ok_or_else(|| "yt-dlp not found on PATH (needed to import video/audio sites)".to_string())
}

fn ytdlp_base() -> Vec<String> {
    let mut base = vec![
        "--no-warnings".to_string(),
        "--no-progress".to_string(),
        "--ignore-config".to_string(),
    ];
    for key in ["GHOSTBOX_YTDLP_COOKIES", "YT_DLP_COOKIES"] {
        if let Ok(c) = std::env::var(key) {
            if !c.is_empty() && Path::new(&c).exists() {
                base.push("--cookies".to_string());
                base.push(c);
                break;
            }
        }
    }
    base
}

/// Ask yt-dlp what a URL contains: (metadata JSON, is_single_video).
fn probe(url: &str) -> Result<(Value, bool), String> {
    let exe = ytdlp()?;
    let out = Command::new(&exe)
        .args(ytdlp_base())
        .args(["-J", "--flat-playlist", url])
        .output()
        .map_err(|e| format!("could not run yt-dlp: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.trim().rsplit('\n').next().unwrap_or("").trim();
    if !out.status.success() || line.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: String = err
            .trim()
            .chars()
            .rev()
            .take(300)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(format!("could not read {url}: {tail}"));
    }
    let info: Value = serde_json::from_str(line).map_err(|e| format!("bad yt-dlp output: {e}"))?;
    let is_single = match info.get("entries").and_then(|e| e.as_array()) {
        Some(a) => a.is_empty(),
        None => true,
    };
    Ok((info, is_single))
}

fn creator_name(info: &Value) -> String {
    for k in [
        "channel",
        "uploader",
        "creator",
        "playlist_uploader",
        "uploader_id",
    ] {
        if let Some(v) = info.get(k).and_then(|v| v.as_str()) {
            if !v.trim().is_empty() {
                return sanitize(v);
            }
        }
    }
    match info.get("title").and_then(|v| v.as_str()) {
        Some(t) if !t.trim().is_empty() => sanitize(t),
        _ => "Unknown".to_string(),
    }
}

fn fetch_text(url: &str, referer: Option<&str>) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .build();
    let mut req = agent.get(url).set("User-Agent", UA);
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    resp.into_string().map_err(|e| e.to_string())
}

fn fetch_bytes(url: &str, referer: Option<&str>) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        .build();
    let mut req = agent.get(url).set("User-Agent", UA);
    if let Some(r) = referer {
        req = req.set("Referer", r);
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    resp.into_reader()
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

fn host_of(url: &str) -> String {
    let re = Regex::new(r"(?i)^https?://([^/]+)").unwrap();
    re.captures(url)
        .map(|c| c[1].to_lowercase())
        .unwrap_or_default()
}

/// Hosts that yt-dlp has no extractor for and that the importer scrapes itself.
fn is_profile_audio_site(url: &str) -> bool {
    host_of(url).contains("soundgasm.net")
}

/// Convert a downloaded sound to MP3 with ID3 tags (no cover art available).
fn sound_to_mp3(
    media: &[u8],
    ext: &str,
    target: &Path,
    title: &str,
    artist: &str,
    source_url: &str,
) -> Result<(), String> {
    let ffmpeg = find_tool("ffmpeg").unwrap_or_else(|| PathBuf::from("/usr/bin/ffmpeg"));
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = target.with_file_name(format!(
        ".gb-import-{}-{}.{}",
        std::process::id(),
        stamp,
        ext
    ));
    std::fs::write(&tmp, media).map_err(|e| format!("write temp: {e}"))?;
    let mut cmd = Command::new(&ffmpeg);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(&tmp)
        .args(["-metadata", &format!("title={title}")])
        .args(["-metadata", &format!("artist={artist}")])
        .args(["-metadata", &format!("comment={source_url}")])
        .args(["-id3v2_version", "3"]);
    if ext == "mp3" {
        cmd.args(["-c:a", "copy"]);
    } else {
        cmd.args(["-c:a", "libmp3lame", "-q:a", "2"]);
    }
    cmd.arg(target);
    let out = cmd.output();
    let _ = std::fs::remove_file(&tmp);
    match out {
        Ok(o) if o.status.success() && target.exists() => Ok(()),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let last = err.trim().lines().last().unwrap_or("ffmpeg failed");
            Err(last.chars().take(160).collect())
        }
        Err(e) => Err(e.to_string()),
    }
}

fn import_profile_audio(
    url: &str,
    lib: &Path,
    folder_suffix: &str,
    category: Option<&str>,
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let re = Regex::new(
        r"(?i)^https?://(?:www\.)?soundgasm\.net/u/([A-Za-z0-9_.-]+)(?:/([A-Za-z0-9_.-]+))?",
    )
    .unwrap();
    let caps = re
        .captures(url)
        .ok_or_else(|| "expected a profile URL (https://<host>/u/<user>[/<slug>])".to_string())?;
    let user = caps[1].to_string();
    let slug = caps.get(2).map(|m| m.as_str().to_string());

    let items: Vec<(String, String)> = if let Some(s) = slug {
        vec![(url.to_string(), s.replace('-', " "))]
    } else {
        let page = fetch_text(&format!("https://soundgasm.net/u/{user}"), None)?;
        let link_re = Regex::new(
            r#"(?s)<div class="sound-details"><a href="(https?://soundgasm\.net/u/[^"]+)"[^>]*>(.*?)</a>"#,
        )
        .unwrap();
        let tag_re = Regex::new(r"<[^>]+>").unwrap();
        link_re
            .captures_iter(&page)
            .map(|c| {
                let href = c[1].to_string();
                let raw = tag_re.replace_all(&c[2], "");
                let title = html_escape::decode_html_entities(&raw).trim().to_string();
                (href, title)
            })
            .collect()
    };

    let cat = category_for(category);
    let out_dir = lib
        .join(format!("{}{}", sanitize(&user), folder_suffix))
        .join(&cat);
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    log(&format!(
        "creator: {user}  ({} sound{} found)",
        items.len(),
        if items.len() == 1 { "" } else { "s" }
    ));
    log(&format!("folder:  {}", out_dir.display()));

    let media_re =
        Regex::new(r"https://media\.soundgasm\.net/sounds/[0-9a-f]+\.(m4a|mp3)").unwrap();
    let mut ok = 0usize;
    let mut skip = 0usize;
    let mut fail = 0usize;
    for (i, (link, title)) in items.iter().enumerate() {
        let title = if title.is_empty() {
            "Untitled"
        } else {
            title.as_str()
        };
        let target = out_dir.join(format!("{}.mp3", sanitize(title)));
        if target.exists() {
            skip += 1;
            continue;
        }
        log(&format!(
            "[{}/{}] {}",
            i + 1,
            items.len(),
            title.chars().take(70).collect::<String>()
        ));
        let result = (|| -> Result<(), String> {
            let audio_page = fetch_text(link, None)?;
            let m = media_re
                .captures(&audio_page)
                .ok_or_else(|| "no media URL on page".to_string())?;
            let media_url = m.get(0).unwrap().as_str().to_string();
            let ext = m[1].to_string();
            let data = fetch_bytes(&media_url, Some(link))?;
            if data.len() < 1024 {
                return Err("empty media response".to_string());
            }
            sound_to_mp3(&data, &ext, &target, title, &user, link)?;
            Ok(())
        })();
        match result {
            Ok(()) => ok += 1,
            Err(e) => {
                log(&format!(
                    "  skip: {}",
                    e.chars().take(120).collect::<String>()
                ));
                fail += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }

    let n_files = count_mp3(&out_dir);
    log(&format!(
        "DONE: {user} — {n_files} mp3 in {} (new {ok}, skipped {})",
        out_dir.display(),
        skip + fail
    ));
    if n_files > 0 {
        Ok(())
    } else {
        Err("no mp3 files imported".to_string())
    }
}

fn count_mp3(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| {
                    e.path()
                        .extension()
                        .map(|x| x.eq_ignore_ascii_case("mp3"))
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

fn mp3_has_cover(p: &Path) -> bool {
    id3::Tag::read_from_path(p)
        // real covers are tens of KB; a few-hundred-byte APIC is a broken embed
        .map(|t| t.pictures().any(|pic| pic.data.len() >= 10_000))
        .unwrap_or(false)
}

/// Attach a cover image to an existing mp3 (ID3 APIC, stream-copy so audio is untouched).
fn attach_cover(mp3: &Path, img: &Path) -> bool {
    let ffmpeg = find_tool("ffmpeg").unwrap_or_else(|| PathBuf::from("/usr/bin/ffmpeg"));
    let tmp = mp3.with_extension("cov.mp3");
    let out = Command::new(&ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(mp3)
        .arg("-i")
        .arg(img)
        .args([
            "-map",
            "0:0",
            "-map",
            "1:0",
            "-c",
            "copy",
            "-id3v2_version",
            "3",
            "-metadata:s:v",
            "title=Album cover",
            "-metadata:s:v",
            "comment=Cover (front)",
        ])
        .arg(&tmp)
        .output();
    match out {
        Ok(o) if o.status.success() && tmp.exists() => std::fs::rename(&tmp, mp3).is_ok(),
        _ => {
            let _ = std::fs::remove_file(&tmp);
            false
        }
    }
}

fn download_ytdlp(
    exe: &Path,
    entry_url: &str,
    out_dir: &Path,
    archive: &Path,
    log: &mut dyn FnMut(&str),
) -> bool {
    let out_tpl = out_dir.join("%(title).120s.%(ext)s");
    let out = Command::new(exe)
        .args(ytdlp_base())
        .args([
            "-x",
            "--audio-format",
            "mp3",
            "--audio-quality",
            "2",
            "--embed-metadata",
            "--write-thumbnail",
            "--convert-thumbnails",
            "jpg",
            "--add-metadata",
            "--no-overwrites",
            "--no-playlist",
            "--download-archive",
        ])
        .arg(archive)
        .args(["--referer", entry_url])
        .arg("-o")
        .arg(&out_tpl)
        .arg("--")
        .arg(entry_url)
        .output();
    match out {
        Ok(o) if o.status.success() => {
            // Cover enforcement: pair each thumbnail jpg in the folder with its mp3 and attach
            // the APIC ourselves (yt-dlp's embed step can abort on hosts with hotlink-protected CDNs).
            let mut embedded = 0;
            let mut missing = 0;
            let mut entries: Vec<PathBuf> = std::fs::read_dir(out_dir)
                .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
                .unwrap_or_default();
            entries.sort();
            for img in entries.iter().filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("image"))
                    .unwrap_or(false)
            }) {
                let mp3 = img.with_extension("mp3");
                if !mp3.exists() {
                    continue;
                }
                if !mp3_has_cover(&mp3) && attach_cover(&mp3, img) {
                    embedded += 1;
                    let _ = std::fs::remove_file(img);
                }
            }
            for mp3 in entries.iter().filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e == "mp3")
                    .unwrap_or(false)
            }) {
                if !mp3_has_cover(mp3) {
                    missing += 1;
                }
            }
            if missing > 0 {
                log(&format!(
                    "  cover: {} attached, {} mp3 still without cover art",
                    embedded, missing
                ));
            }
            true
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let err2 = String::from_utf8_lossy(&o.stdout);
            let text = if err.trim().is_empty() { err2 } else { err };
            let last = text.trim().lines().last().unwrap_or("unknown error");
            log(&format!(
                "  skip: {}",
                last.chars().take(160).collect::<String>()
            ));
            false
        }
        Err(e) => {
            log(&format!("  skip: {e}"));
            false
        }
    }
}

/// Import a creator from `url` into `lib/<Creator>/<Category>/`.
/// Logs progress through `log`; Ok(()) when at least one MP3 ends up in the folder.
pub fn run(
    url: &str,
    lib: &Path,
    folder_suffix: &str,
    category: Option<&str>,
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let url = url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        log("ERROR: pass a full URL");
        return Err("pass a full URL".to_string());
    }
    let lib = if let Some(h) = lib.to_str() {
        if let Some(rest) = h.strip_prefix("~/") {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest)
        } else {
            lib.to_path_buf()
        }
    } else {
        lib.to_path_buf()
    };

    if is_profile_audio_site(url) {
        return import_profile_audio(url, &lib, folder_suffix, category, log);
    }

    let (info, is_single) = probe(url).map_err(|e| {
        log(&format!("ERROR: {e}"));
        e
    })?;
    let name = creator_name(&info);
    let folder_name = format!("{name}{folder_suffix}");
    let cat = category_for(category);
    let out_dir = lib.join(&folder_name).join(&cat);
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    let archive = lib.join(&folder_name).join(".ghostbox-downloads.txt");

    let entries_owned: Vec<Value> = if is_single {
        vec![info.clone()]
    } else {
        info.get("entries")
            .and_then(|e| e.as_array())
            .map(|a| a.iter().filter(|x| !x.is_null()).cloned().collect())
            .unwrap_or_default()
    };
    log(&format!(
        "creator: {name}  ({} found)",
        if is_single {
            "1 video".to_string()
        } else {
            format!("{} entries", entries_owned.len())
        }
    ));
    log(&format!("folder:  {}", out_dir.display()));

    let exe = ytdlp().map_err(|e| {
        log(&format!("ERROR: {e}"));
        e
    })?;
    let mut ok = 0usize;
    let mut fail = 0usize;
    for (i, e) in entries_owned.iter().enumerate() {
        let mut eurl = e
            .get("webpage_url")
            .and_then(|v| v.as_str())
            .or_else(|| e.get("url").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        if eurl.is_empty() {
            continue;
        }
        if !eurl.starts_with("http://") && !eurl.starts_with("https://") {
            eurl = format!("https://www.youtube.com/watch?v={eurl}");
        }
        let title: String = e
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or(&eurl)
            .chars()
            .take(70)
            .collect();
        log(&format!("[{}/{}] {title}", i + 1, entries_owned.len()));
        if download_ytdlp(&exe, &eurl, &out_dir, &archive, log) {
            ok += 1;
        } else {
            fail += 1;
        }
        std::thread::sleep(Duration::from_millis(500));
    }

    let n_files = count_mp3(&out_dir);
    log(&format!(
        "DONE: {name} — {n_files} mp3 in {} (new {ok}, failed {fail})",
        out_dir.display()
    ));
    if n_files > 0 {
        Ok(())
    } else {
        Err("no mp3 files imported".to_string())
    }
}

/// CLI entry for `ghostbox import <url> [--lib DIR] [--category NAME] [--folder-suffix SUF]`.
/// Returns the process exit code.
pub fn cli(args: &[String]) -> i32 {
    let mut url: Option<String> = None;
    let mut lib = std::env::var("GHOSTBOX_LIB_DIR").unwrap_or_else(|_| "./library".to_string());
    let mut category: Option<String> = None;
    let mut suffix = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--lib" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    lib = v.clone();
                }
            }
            "--category" => {
                i += 1;
                category = args.get(i).cloned();
            }
            "--folder-suffix" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    suffix = v.clone();
                }
            }
            "--help" | "-h" => {
                println!("usage: ghostbox import <url> [--lib DIR] [--category NAME] [--folder-suffix SUF]");
                return 0;
            }
            a if url.is_none() && !a.starts_with('-') => url = Some(a.to_string()),
            _ => {}
        }
        i += 1;
    }
    let Some(url) = url else {
        println!(
            "usage: ghostbox import <url> [--lib DIR] [--category NAME] [--folder-suffix SUF]"
        );
        return 2;
    };
    let mut log = |line: &str| {
        println!("{line}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
    };
    match run(
        &url,
        Path::new(&lib),
        &suffix,
        category.as_deref(),
        &mut log,
    ) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_swaps_bad_chars_and_caps() {
        assert_eq!(sanitize("a/b:c*d?e"), "a b c d e");
        assert_eq!(sanitize("  ..Name.. "), "Name");
        assert_eq!(sanitize(""), "Unknown");
        assert_eq!(sanitize(&"x".repeat(200)).len(), 80);
    }

    #[test]
    fn categories_are_generic_by_default() {
        assert_eq!(category_for(None), "General");
        assert_eq!(category_for(Some("  ")), "General");
        assert_eq!(category_for(Some("ASMR")), "ASMR");
        assert_eq!(category_for(Some("Podcasts/2026")), "Podcasts 2026");
    }

    #[test]
    fn host_detection() {
        assert!(is_profile_audio_site("https://soundgasm.net/u/someone"));
        assert!(!is_profile_audio_site("https://www.youtube.com/@channel"));
    }

    #[test]
    fn rejects_non_urls() {
        let mut lines = Vec::new();
        let mut log = |l: &str| lines.push(l.to_string());
        assert!(run("not a url", Path::new("/tmp"), "", None, &mut log).is_err());
    }
}
