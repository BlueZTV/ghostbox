//! Background ReplayGain scan.
//!
//! Measures integrated loudness with ffmpeg's ebur128 filter for files that have not
//! been scanned yet, storing `rg_gain` in the DB so the ReplayGain toggle evens out
//! the whole library. Opt-in and resumable: the worker only runs while kv "rgscan"
//! is 1 (started from the app), one file at a time at low priority.

use crate::state::AppState;
use std::process::Stdio;
use std::time::Duration;

fn parse_integrated(stderr: &str) -> Option<f64> {
    let mut last = None;
    for chunk in stderr.split("Integrated loudness:") {
        for line in chunk.lines().take(6) {
            let l = line.trim();
            if let Some(v) = l.strip_prefix("I:") {
                let num: String = v
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                    .collect();
                if let Ok(f) = num.parse::<f64>() {
                    last = Some(f);
                }
            }
        }
    }
    last
}

fn measure(path: &str) -> Option<f64> {
    let out = std::process::Command::new("nice")
        .arg("-n")
        .arg("15")
        .arg("ffmpeg")
        .args([
            "-hide_banner",
            "-nostats",
            "-i",
            path,
            "-af",
            "ebur128=peak=true",
            "-f",
            "null",
            "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    let err = String::from_utf8_lossy(&out.stderr);
    let i = parse_integrated(&err)?;
    if !i.is_finite() || i <= -70.0 {
        return None;
    }
    // Target -18 LUFS for spoken word; clamp silly values.
    let g = (-18.0 - i).clamp(-15.0, 15.0);
    Some((g * 100.0).round() / 100.0)
}

pub fn spawn_loudness_worker(state: AppState) {
    std::thread::spawn(move || {
        let mut since_reload = 0;
        loop {
            // Always on in the background unless explicitly paused from the cleanup dialog
            let paused = state.db.kv_get_or::<i64>("rgscan", 1) == 0;
            if paused {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            let batch = state.db.rg_pending(4);
            if batch.is_empty() {
                std::thread::sleep(Duration::from_secs(60));
                continue;
            }
            for (id, path) in batch {
                let gain = measure(&path);
                state.db.rg_mark(&id, gain);
                since_reload += 1;
                if since_reload >= 12 {
                    since_reload = 0;
                    state.reload_index();
                }
            }
        }
    });
}
