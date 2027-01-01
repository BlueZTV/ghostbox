//! Optional captions pipeline.
//!
//! The server runs an external transcription helper (env GOONBOX_CAPTIONS_CMD or
//! GHOSTBOX_CAPTIONS_CMD) once per audio file. The helper prints
//! `{"segments":[{"s":start_sec,"e":end_sec,"t":"text"}, ...]}` on stdout; the segments
//! are stored in SQLite (`captions`) keyed by file mtime (`captions_done`) and used by
//! the captions viewer and transcript search. With no helper configured the whole
//! feature is dormant and nothing is transcribed.
//!
//! Suggested helper: tools/tinyasr-helper in this repo (uses the tinyasr library;
//! download the tinyasr models yourself).

use crate::db::{Db, PendingCaption};
use std::process::Command;
use std::time::Duration;

pub fn captions_cmd() -> Option<String> {
    for k in ["GOONBOX_CAPTIONS_CMD", "GHOSTBOX_CAPTIONS_CMD"] {
        if let Ok(v) = std::env::var(k) {
            let v = v.trim().to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

pub fn enabled() -> bool {
    captions_cmd().is_some()
}

/// Background worker: one file at a time, newest first, low CPU priority.
pub fn spawn_captions_worker(db: Db) {
    let Some(cmd) = captions_cmd() else {
        return;
    };
    std::thread::spawn(move || loop {
        let Some(p) = db.caption_next_pending() else {
            std::thread::sleep(Duration::from_secs(30));
            continue;
        };
        match run_one(&cmd, &p) {
            Ok(segs) => {
                db.caption_set(&p.id, p.mtime, &segs);
            }
            Err(e) => {
                eprintln!("captions {}: {}", p.id, e);
                // Don't spin on a broken file: remember this mtime so it is not
                // retried until the file changes.
                db.caption_mark_done(&p.id, p.mtime);
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    });
}

fn run_one(cmd: &str, p: &PendingCaption) -> Result<Vec<(f64, f64, String)>, String> {
    let out = Command::new("nice")
        .arg("-n")
        .arg("10")
        .arg(cmd)
        .arg(&p.path)
        .env("CAPTIONS_TITLE", &p.title)
        .env("CAPTIONS_CREATOR", &p.creator)
        .env("CAPTIONS_SERIES", &p.series)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err: String = String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(300)
            .collect();
        return Err(format!("helper exited {:?}: {}", out.status.code(), err));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("bad helper json: {e}"))?;
    let mut segs = Vec::new();
    for s in v
        .get("segments")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default()
    {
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
    Ok(segs)
}
