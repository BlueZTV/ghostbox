use crate::db::Db;
use crate::state::AppState;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// Pure-Rust VBR-accurate MP3 duration probe (Xing/Info/VBRI + frame scan)
/// with automatic ffprobe fallback for malformed or non-standard files.
pub fn probe_duration(path: &Path, ffprobe_bin: &str) -> f64 {
    let pure_fallback = match mp3_duration::from_path(path) {
        Ok(d) => {
            let secs = d.as_secs_f64();
            if secs > 0.0 {
                return (secs * 10.0).round() / 10.0;
            }
            0.0
        }
        Err(e) => {
            let secs = e.at_duration.as_secs_f64();
            if secs > 0.0 {
                (secs * 10.0).round() / 10.0
            } else {
                0.0
            }
        }
    };

    if let Ok(output) = Command::new(ffprobe_bin)
        .args([
            "-v",
            "quiet",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
    {
        if output.status.success() {
            if let Ok(s) = std::str::from_utf8(&output.stdout) {
                if let Ok(v) = s.trim().parse::<f64>() {
                    if v.is_finite() && v > 0.0 {
                        return (v * 10.0).round() / 10.0;
                    }
                }
            }
        }
    }

    pure_fallback
}

/// Extract embedded ID3 APIC art to <thumbs_dir>/<id>.jpg atomically.
/// Writes a 0-byte marker file when no art is present so we don't re-probe.
/// Returns (Option<PathBuf>, i64_has_art).
pub fn extract_art(
    id: &str,
    src_path: &Path,
    known_ha: Option<i64>,
    thumbs_dir: &Path,
    db: &Db,
) -> (Option<PathBuf>, i64) {
    let _ = fs::create_dir_all(thumbs_dir);
    let out = thumbs_dir.join(format!("{id}.jpg"));

    if let Ok(meta) = fs::metadata(&out) {
        if meta.len() > 500 {
            if known_ha != Some(1) {
                db.set_art_flag(&src_path.to_string_lossy(), 1);
            }
            return (Some(out), 1);
        }
        if meta.len() == 0 {
            if known_ha != Some(0) {
                db.set_art_flag(&src_path.to_string_lossy(), 0);
            }
            return (None, 0);
        }
    }

    if known_ha == Some(0) {
        return (None, 0);
    }

    if !src_path.exists() {
        return (None, 0);
    }

    let mut found = false;
    if let Ok(tag) = id3::Tag::read_from_path(src_path) {
        for pic in tag.pictures() {
            if pic.data.len() > 500 {
                let tmp = thumbs_dir.join(format!("{id}.tmp"));
                if fs::write(&tmp, &pic.data).is_ok() && fs::rename(&tmp, &out).is_ok() {
                    found = true;
                } else {
                    let _ = fs::remove_file(&tmp);
                }
                break;
            }
        }
    }

    if !found && !out.exists() {
        let _ = fs::write(&out, b"");
    }

    if found {
        // pre-generate the card-size variant so the first scroll never pays an
        // on-demand ffmpeg resize per cover
        let small = thumbs_dir.join(format!("{id}-s.jpg"));
        make_small_thumb(&out, &small);
    }

    let ha = if found { 1 } else { 0 };
    db.set_art_flag(&src_path.to_string_lossy(), ha);
    (if found { Some(out) } else { None }, ha)
}

/// Spawn non-blocking background workers with bounded concurrency for incremental
/// scanning, duration filling, and thumbnail extraction.
pub fn spawn_bg_workers(state: AppState) {
    spawn_waveform_prewarm(state.clone());
    let concurrency = state.config.worker_concurrency.clamp(1, 8);

    // 1. Incremental filesystem scanner
    {
        let st = state.clone();
        let interval = Duration::from_secs(st.config.scan_interval_secs.max(1));
        tokio::spawn(async move {
            loop {
                // slice the wait so a manual "Rescan" can fire immediately
                let mut waited = Duration::ZERO;
                while waited < interval {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    waited += Duration::from_secs(1);
                    if st.take_rescan() {
                        break;
                    }
                }
                let st2 = st.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if crate::scanner::scan(&st2.db, &st2.config.lib_dir, None) {
                        st2.reload_index();
                    }
                })
                .await;
            }
        });
    }

    // 2. Bounded-parallel duration prober (batch of 60)
    {
        let st = state.clone();
        tokio::spawn(async move {
            let sem = Arc::new(Semaphore::new(concurrency));
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let st_fetch = st.clone();
                let paths = tokio::task::spawn_blocking(move || {
                    st_fetch.db.fetch_missing_duration_paths(60)
                })
                .await
                .unwrap_or_default();

                if paths.is_empty() {
                    tokio::time::sleep(Duration::from_secs(120)).await;
                    continue;
                }

                let mut handles = Vec::with_capacity(paths.len());
                for p in paths {
                    let permit = sem.clone().acquire_owned().await.ok();
                    let ffprobe = st.config.ffprobe_bin.clone();
                    handles.push(tokio::task::spawn_blocking(move || {
                        let _p = permit;
                        let d = probe_duration(Path::new(&p), &ffprobe);
                        (p, d)
                    }));
                }

                let mut updates = Vec::new();
                for h in handles {
                    if let Ok((p, d)) = h.await {
                        if d > 0.0 {
                            updates.push((p, d));
                        }
                    }
                }

                if !updates.is_empty() {
                    let st_up = st.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        st_up.db.update_durations_batch(&updates);
                        st_up.reload_index();
                    })
                    .await;
                }
            }
        });
    }

    // 3. Bounded-parallel cover art extractor (batch of 250)
    {
        let st = state.clone();
        tokio::spawn(async move {
            let sem = Arc::new(Semaphore::new(concurrency));
            loop {
                let st_fetch = st.clone();
                let rows =
                    tokio::task::spawn_blocking(move || st_fetch.db.fetch_unprobed_art_rows(250))
                        .await
                        .unwrap_or_default();

                if !rows.is_empty() {
                    let mut handles = Vec::with_capacity(rows.len());
                    for (id, path) in rows {
                        let permit = sem.clone().acquire_owned().await.ok();
                        let st2 = st.clone();
                        handles.push(tokio::task::spawn_blocking(move || {
                            let _p = permit;
                            let (_, ha) = extract_art(
                                &id,
                                Path::new(&path),
                                None,
                                &st2.config.thumbs_dir,
                                &st2.db,
                            );
                            st2.update_item_art(&id, ha);
                        }));
                    }
                    for h in handles {
                        let _ = h.await;
                    }
                    st.bump_revision();
                }

                tokio::time::sleep(Duration::from_secs(120)).await;
            }
        });
    }
}

/// Stream-decode audio to mono 4 kHz PCM and accumulate per-bin peaks without
/// buffering the full decoded stream.
pub async fn compute_waveform_streaming(path: &Path, bins: usize, dur: f64) -> Option<Vec<f32>> {
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;

    let bins = bins.max(1);
    let mut child = tokio::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-ac", "1", "-ar", "4000", "-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;

    let mut sum_sq = vec![0.0f64; bins];
    let mut peak = vec![0.0f32; bins];
    let mut count = vec![0u32; bins];
    let expected = if dur > 0.5 {
        (dur * 4000.0).round() as usize
    } else {
        0
    };

    // Fallback envelope when duration is unknown: fixed windows, resampled later.
    let mut windows: Vec<(f64, f32, u32)> = Vec::new();
    let window_samples = 800usize; // 200 ms at 4 kHz
    let mut win_sq = 0.0f64;
    let mut win_peak = 0.0f32;
    let mut win_n = 0u32;

    let mut buf = vec![0u8; 8192];
    let mut carry: Option<u8> = None;
    let mut sample_i = 0usize;
    let mut any = false;

    loop {
        let n = stdout.read(&mut buf).await.ok()?;
        if n == 0 {
            break;
        }
        let mut i = 0usize;
        if let Some(lo) = carry.take() {
            if n > 0 {
                let sample = i16::from_le_bytes([lo, buf[0]]) as f32 / 32768.0;
                absorb_sample(
                    sample,
                    sample_i,
                    expected,
                    bins,
                    &mut sum_sq,
                    &mut peak,
                    &mut count,
                    &mut windows,
                    window_samples,
                    &mut win_sq,
                    &mut win_peak,
                    &mut win_n,
                );
                sample_i += 1;
                any = true;
                i = 1;
            } else {
                carry = Some(lo);
            }
        }
        while i + 1 < n {
            let sample = i16::from_le_bytes([buf[i], buf[i + 1]]) as f32 / 32768.0;
            absorb_sample(
                sample,
                sample_i,
                expected,
                bins,
                &mut sum_sq,
                &mut peak,
                &mut count,
                &mut windows,
                window_samples,
                &mut win_sq,
                &mut win_peak,
                &mut win_n,
            );
            sample_i += 1;
            any = true;
            i += 2;
        }
        if i < n {
            carry = Some(buf[i]);
        }
    }
    let status = child.wait().await.ok()?;
    if !status.success() || !any {
        return None;
    }
    if win_n > 0 {
        windows.push((win_sq, win_peak, win_n));
    }

    let mut raw = vec![0.0f32; bins];
    if expected > 0 {
        for (((c, sq), pk), slot) in count
            .iter()
            .zip(sum_sq.iter())
            .zip(peak.iter())
            .zip(raw.iter_mut())
        {
            let n = (*c).max(1) as f64;
            let rms = (*sq / n).sqrt() as f32;
            *slot = rms * 0.65 + *pk * 0.35;
        }
    } else if !windows.is_empty() {
        for (b, slot) in raw.iter_mut().enumerate() {
            let s0 = (b * windows.len()) / bins;
            let s1 = (((b + 1) * windows.len()) / bins)
                .max(s0 + 1)
                .min(windows.len());
            let mut sq = 0.0;
            let mut pk = 0.0f32;
            let mut nn = 0u32;
            for w in &windows[s0..s1] {
                sq += w.0;
                if w.1 > pk {
                    pk = w.1;
                }
                nn += w.2;
            }
            let rms = (sq / nn.max(1) as f64).sqrt() as f32;
            *slot = rms * 0.65 + pk * 0.35;
        }
    } else {
        return None;
    }
    let max_v = raw.iter().copied().fold(0.001f32, f32::max);
    Some(
        raw.into_iter()
            .map(|v| (((v / max_v).clamp(0.06, 1.0)) * 1000.0).round() / 1000.0)
            .collect(),
    )
}

#[allow(clippy::too_many_arguments)]
fn absorb_sample(
    sample: f32,
    sample_i: usize,
    expected: usize,
    bins: usize,
    sum_sq: &mut [f64],
    peak: &mut [f32],
    count: &mut [u32],
    windows: &mut Vec<(f64, f32, u32)>,
    window_samples: usize,
    win_sq: &mut f64,
    win_peak: &mut f32,
    win_n: &mut u32,
) {
    let a = sample.abs();
    if expected > 0 {
        let mut b = sample_i
            .saturating_mul(bins)
            .checked_div(expected)
            .unwrap_or(bins.saturating_sub(1));
        if b >= bins {
            b = bins - 1;
        }
        sum_sq[b] += (sample as f64) * (sample as f64);
        if a > peak[b] {
            peak[b] = a;
        }
        count[b] += 1;
    } else {
        *win_sq += (sample as f64) * (sample as f64);
        if a > *win_peak {
            *win_peak = a;
        }
        *win_n += 1;
        if *win_n as usize >= window_samples {
            windows.push((*win_sq, *win_peak, *win_n));
            *win_sq = 0.0;
            *win_peak = 0.0;
            *win_n = 0;
        }
    }
}

pub fn waveform_cached(db: &Db, id: &str, mtime: i64) -> Option<Vec<f32>> {
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT bins FROM waveforms WHERE id=?1 AND mtime=?2",
            rusqlite::params![id, mtime],
            |r| r.get::<_, String>(0),
        )
        .ok()
    })
    .and_then(|s| serde_json::from_str::<Vec<f32>>(&s).ok())
}

pub fn waveform_store(db: &Db, id: &str, mtime: i64, bins: &[f32]) {
    if let Ok(bins_json) = serde_json::to_string(bins) {
        db.with_conn(|conn| {
            let _ = conn.execute(
                "INSERT INTO waveforms(id, mtime, bins) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET mtime=excluded.mtime, bins=excluded.bins",
                rusqlite::params![id, mtime, bins_json],
            );
        });
    }
}

/// Build or reuse a waveform, with semaphore + in-flight dedupe.
pub async fn waveform_for_track(
    st: &AppState,
    id: &str,
    mtime: i64,
    path: &Path,
    dur: f64,
    bins: usize,
) -> Vec<f32> {
    if bins == 100 {
        if let Some(cached) = waveform_cached(&st.db, id, mtime) {
            return cached;
        }
    }
    let key = format!("{id}:{mtime}:{bins}");
    let (job, leader) = {
        let mut map = st.wave_inflight.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(&key) {
            (existing.clone(), false)
        } else {
            let job = Arc::new(crate::state::WaveJob {
                notify: tokio::sync::Notify::new(),
                result: std::sync::Mutex::new(None),
            });
            map.insert(key.clone(), job.clone());
            (job, true)
        }
    };

    if !leader {
        let notified = job.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if job
            .result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
        {
            notified.await;
        }
        if let Some(bins_v) = job.result.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return bins_v;
        }
        if bins == 100 {
            if let Some(cached) = waveform_cached(&st.db, id, mtime) {
                return cached;
            }
        }
        return vec![0.2; bins];
    }

    let permit = st.wave_sem.acquire().await.ok();
    let bins_v = match compute_waveform_streaming(path, bins, dur).await {
        Some(v) => v,
        None => match tokio::fs::read(path).await {
            Ok(raw) => bucket_mp3_bytes_fallback_media(&raw, bins),
            Err(_) => vec![0.2; bins],
        },
    };
    drop(permit);
    if bins == 100 {
        waveform_store(&st.db, id, mtime, &bins_v);
    }
    *job.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(bins_v.clone());
    job.notify.notify_waiters();
    {
        let mut map = st.wave_inflight.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&key);
    }
    bins_v
}

fn bucket_mp3_bytes_fallback_media(data: &[u8], bins: usize) -> Vec<f32> {
    let audio_start = if data.len() >= 10 && &data[0..3] == b"ID3" {
        let sz = (((data[6] & 0x7f) as usize) << 21)
            | (((data[7] & 0x7f) as usize) << 14)
            | (((data[8] & 0x7f) as usize) << 7)
            | ((data[9] & 0x7f) as usize);
        (10 + sz).min(data.len())
    } else {
        0
    };
    let payload = &data[audio_start..];
    if payload.len() < bins || bins == 0 {
        return vec![0.25; bins];
    }
    let mut raw = vec![0.0f32; bins];
    let mut max_v = 0.001f32;
    for (b, slot) in raw.iter_mut().enumerate() {
        let s0 = (b * payload.len()) / bins;
        let s1 = (((b + 1) * payload.len()) / bins)
            .max(s0 + 1)
            .min(payload.len());
        let mut acc = 0.0f64;
        let step = ((s1 - s0) / 128).max(1);
        let mut cnt = 0usize;
        let mut i = s0;
        while i < s1 {
            acc += payload[i] as f64;
            cnt += 1;
            i += step;
        }
        let v = (acc / cnt.max(1) as f64) as f32;
        *slot = v;
        if v > max_v {
            max_v = v;
        }
    }
    raw.into_iter()
        .map(|v| (((v / max_v).clamp(0.08, 1.0)) * 1000.0).round() / 1000.0)
        .collect()
}

pub fn spawn_waveform_prewarm(state: AppState) {
    tokio::spawn(async move {
        // Skip silently if ffmpeg is unavailable.
        let ffmpeg_ok = tokio::process::Command::new("ffmpeg")
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        if !ffmpeg_ok {
            return;
        }
        loop {
            let st = state.clone();
            let next = tokio::task::spawn_blocking(move || {
                st.db.with_conn(|conn| {
                    conn.query_row(
                        "SELECT f.id, f.path, f.mtime, f.dur FROM files f
                         LEFT JOIN waveforms w ON w.id = f.id AND w.mtime = f.mtime
                         WHERE w.id IS NULL
                         LIMIT 1",
                        [],
                        |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, i64>(2)?,
                                r.get::<_, f64>(3).unwrap_or(0.0),
                            ))
                        },
                    )
                    .ok()
                })
            })
            .await
            .ok()
            .flatten();

            let Some((id, path, mtime, dur)) = next else {
                tokio::time::sleep(Duration::from_secs(120)).await;
                continue;
            };
            let p = PathBuf::from(&path);
            if p.is_file() {
                let _ = waveform_for_track(&state, &id, mtime, &p, dur, 100).await;
            } else {
                // Avoid spinning on a missing file: store a tiny placeholder.
                waveform_store(&state.db, &id, mtime, &vec![0.2; 100]);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
}
/// Nightly SQLite backup (WAL-safe via the rusqlite backup API) + 14-deep retention.
pub fn backup_db(state: &AppState) -> Result<PathBuf, String> {
    use rusqlite::backup::Backup;
    use rusqlite::Connection;

    let dir = &state.config.backup_dir;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!(
        "ghostbox-{}.db",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    let src = Connection::open(&state.config.db_path).map_err(|e| e.to_string())?;
    let mut dst = Connection::open(&out).map_err(|e| e.to_string())?;
    let bk = Backup::new(&src, &mut dst).map_err(|e| e.to_string())?;
    bk.run_to_completion(64, Duration::from_millis(10), None)
        .map_err(|e| e.to_string())?;
    drop(bk);
    dst.close().map_err(|e| e.1.to_string())?;
    drop(src);
    let kept = prune_backups(dir, state.config.backup_keep);
    let kb = out.metadata().map(|m| m.len() / 1024).unwrap_or(0);
    println!(
        "ghostbox: db backup → {} ({} KB, kept {})",
        out.display(),
        kb,
        kept
    );
    Ok(out)
}

/// Delete the oldest `ghostbox-*.db` beyond `keep`; returns the number kept.
pub fn prune_backups(dir: &Path, keep: usize) -> usize {
    if keep == 0 {
        return 0;
    }
    let mut files: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("ghostbox-") && n.ends_with(".db"))
                    .unwrap_or(false)
            })
            .collect(),
        Err(_) => return 0,
    };
    files.sort();
    let excess = files.len().saturating_sub(keep);
    for f in &files[..excess] {
        let _ = fs::remove_file(f);
    }
    files.len() - excess
}

fn secs_until_next_run(hour: u32, min: u32) -> u64 {
    use chrono::TimeZone;
    let now = chrono::Local::now();
    let next = now.date_naive().and_hms_opt(hour, min, 0).unwrap();
    let mut next = chrono::Local
        .from_local_datetime(&next)
        .single()
        .unwrap_or(now);
    if next <= now {
        next += chrono::Duration::hours(24);
    }
    (next - now).num_seconds().max(60) as u64
}

/// Nightly 04:15 local backup worker; immediate first backup if none exists yet.
pub fn spawn_backup_worker(state: AppState) {
    tokio::spawn(async move {
        // first run: cover the gap if the newest backup is older than ~20 h
        {
            let st = state.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let newest = std::fs::read_dir(&st.config.backup_dir)
                    .ok()
                    .and_then(|rd| {
                        rd.flatten()
                            .filter_map(|e| e.metadata().ok().map(|m| m.modified().ok()))
                            .flatten()
                            .max()
                    });
                let stale = newest
                    .map(|m| m.elapsed().map(|e| e.as_secs() > 20 * 3600).unwrap_or(true))
                    .unwrap_or(true);
                if stale {
                    let _ = backup_db(&st);
                }
            })
            .await;
        }
        loop {
            tokio::time::sleep(Duration::from_secs(secs_until_next_run(4, 15))).await;
            let st2 = state.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = backup_db(&st2);
            })
            .await;
        }
    });
}

#[cfg(test)]
mod waveform_tests {
    use super::*;

    #[tokio::test]
    async fn streaming_waveform_returns_requested_bins() {
        let dir = tempfile::tempdir().unwrap();
        let mp3 = dir.path().join("tone.mp3");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "libmp3lame",
            ])
            .arg(&mp3)
            .status();
        if status.map(|s| !s.success()).unwrap_or(true) {
            return;
        }
        let bins = compute_waveform_streaming(&mp3, 32, 1.0)
            .await
            .expect("waveform");
        assert_eq!(bins.len(), 32);
        assert!(bins.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    }
}

/// Downscale an extracted cover to a small card variant (<= 192 px wide) with ffmpeg.
/// Writes to a temp file then renames, so concurrent callers never see a partial file.
/// Returns false when ffmpeg is missing or fails; the caller then serves the
/// full-size cover instead.
#[allow(clippy::items_after_test_module)]
pub fn make_small_thumb(src: &Path, dest: &Path) -> bool {
    if dest.exists() {
        return true;
    }
    let tmp = dest.with_extension("tmp.jpg");
    let out = std::process::Command::new("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(src)
        .args(["-vf", "scale=min(192\\,iw):-2", "-q:v", "4"])
        .arg(&tmp)
        .output();
    match out {
        Ok(o) if o.status.success() && tmp.exists() => std::fs::rename(&tmp, dest).is_ok(),
        _ => {
            let _ = std::fs::remove_file(&tmp);
            false
        }
    }
}
