//! tinyasr-helper: transcribes one audio file to caption segments on stdout.
//!
//! Usage: tinyasr-helper <audio-file>
//! Env:
//!   CAPTIONS_MODELS_DIR  models directory (default: ./models) with a tinyasr .tzf
//!                        model, silero_vad.onnx and optionally tinypar.tpar
//!   CAPTIONS_THREADS     decode threads (default 3)
//!   CAPTIONS_BEAM        beam width (default 4)
//!   CAPTIONS_TITLE / CAPTIONS_CREATOR / CAPTIONS_SERIES  hotword hints
//! Output: {"segments":[{"s":start_sec,"e":end_sec,"t":"text"}, ...]}
use std::io::Read;
use std::process::{Command, Stdio};

fn json_str(s: &str) -> String {
    serde_json::Value::String(s.to_string()).to_string()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: tinyasr-helper <audio-file>");
        std::process::exit(2);
    }
    let audio = &args[1];
    let models_dir = std::env::var("CAPTIONS_MODELS_DIR").unwrap_or_else(|_| "models".into());
    let threads: usize = std::env::var("CAPTIONS_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let beam: usize = std::env::var("CAPTIONS_BEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(4);

    let mut tzf: Option<std::path::PathBuf> = None;
    let mut vad: Option<std::path::PathBuf> = None;
    let mut par: Option<std::path::PathBuf> = None;
    let entries = match std::fs::read_dir(&models_dir) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("models dir {}: {}", models_dir, e);
            std::process::exit(3);
        }
    };
    for e in entries.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.ends_with(".tzf") {
            if n.contains("en") {
                tzf = Some(e.path());
            } else if tzf.is_none() {
                tzf = Some(e.path());
            }
        } else if n.starts_with("silero_vad") && n.ends_with(".onnx") {
            vad = Some(e.path());
        } else if n.starts_with("tinypar") && n.ends_with(".tpar") {
            par = Some(e.path());
        }
    }
    let (Some(tzf), Some(vad)) = (tzf, vad) else {
        eprintln!("no tinyasr model / silero_vad.onnx in {}", models_dir);
        std::process::exit(3);
    };

    let mut m = match tinyasr::Models::load_file(&tzf, &vad) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("model load: {e}");
            std::process::exit(4);
        }
    };
    if let Some(p) = par {
        let _ = m.set_para_file(Some(&p));
    }
    m.set_threads(threads);

    // ffmpeg: env override, then a copy next to this exe, then PATH.
    let ffmpeg = {
        let mut found = None;
        if let Ok(p) = std::env::var("CAPTIONS_FFMPEG") {
            let p = p.trim().to_string();
            if !p.is_empty() {
                found = Some(p);
            }
        }
        if found.is_none() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    for name in ["ffmpeg.exe", "ffmpeg"] {
                        let c = dir.join(name);
                        if c.is_file() {
                            found = Some(c.to_string_lossy().to_string());
                            break;
                        }
                    }
                }
            }
        }
        found.unwrap_or_else(|| "ffmpeg".to_string())
    };
    let mut child = match Command::new(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-i", audio, "-ac", "1", "-ar", "16000", "-f", "f32le", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ffmpeg spawn: {e}");
            std::process::exit(5);
        }
    };
    let mut out = child.stdout.take().expect("ffmpeg stdout");

    let mut tr = match tinyasr::Transcription::new(&m, "en", beam) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(6);
        }
    };
    let hw: Vec<String> = ["CAPTIONS_TITLE", "CAPTIONS_CREATOR", "CAPTIONS_SERIES"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .filter(|v| !v.trim().is_empty())
        .collect();
    if !hw.is_empty() {
        let refs: Vec<&str> = hw.iter().map(|s| s.as_str()).collect();
        tr.set_context_phrases(&refs, 0.0);
    }

    let bytes_per_chunk = 16000 * 4 * 4; // 4 s of f32le mono 16 kHz
    let mut buf = vec![0u8; bytes_per_chunk];
    let mut eof = false;
    let mut words: Vec<(f32, f32, String, bool)> = Vec::new();
    loop {
        if !eof {
            let mut filled = 0usize;
            while filled < buf.len() {
                match out.read(&mut buf[filled..]) {
                    Ok(0) => {
                        eof = true;
                        break;
                    }
                    Ok(n) => filled += n,
                    Err(_) => {
                        eof = true;
                        break;
                    }
                }
            }
            let n = filled / 4;
            if n > 0 {
                // le f32 samples straight from the byte buffer
                let pcm: Vec<f32> = buf[..n * 4]
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                tr.push(&pcm);
            }
            if eof {
                tr.finish();
            }
        }
        let mut got = false;
        for piece in tr.by_ref() {
            for w in piece {
                words.push((w.start, w.end, w.text, w.join));
                got = true;
            }
        }
        if eof && !got {
            break;
        }
    }
    let _ = child.wait();

    // Group words into caption segments: sentence punctuation or a long gap.
    let mut segs: Vec<(f32, f32, String)> = Vec::new();
    let mut cs = 0f32;
    let mut ce = 0f32;
    let mut ct = String::new();
    let mut have = false;
    for (start, end, text, join) in &words {
        if !have {
            cs = *start;
            ct.clear();
            have = true;
        } else if !*join && !ct.is_empty() {
            ct.push(' ');
        }
        ct.push_str(text);
        ce = *end;
        let ends_sentence = text.ends_with('.') || text.ends_with('!') || text.ends_with('?') || text.ends_with("…");
        if (ends_sentence && ct.len() >= 12) || ct.len() > 500 {
            segs.push((cs, ce, std::mem::take(&mut ct)));
            have = false;
        }
    }
    if have && !ct.is_empty() {
        segs.push((cs, ce, ct));
    }

    let mut out_s = String::from("{\"segments\":[");
    for (i, (a, b, t)) in segs.iter().enumerate() {
        if i > 0 {
            out_s.push(',');
        }
        out_s.push_str(&format!("{{\"s\":{:.3},\"e\":{:.3},\"t\":{}}}", a, b, json_str(t)));
    }
    out_s.push_str("]}");
    println!("{out_s}");
}
