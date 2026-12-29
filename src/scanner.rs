use crate::db::Db;
use html_escape::decode_html_entities;
use md5::{Digest, Md5};
use rusqlite::params;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

/// API shape for items in /api/index.json, /api/search, /api/new, /api/roulette.
#[derive(Debug, Clone, Serialize)]
pub struct TrackItem {
    pub id: String,
    pub creator: String,
    pub cat: String,
    pub title: String,
    /// Library-relative path: server-side only (path_of fallback). Not sent to clients.
    #[serde(skip_serializing)]
    pub rel: String,
    pub dur: f64,
    pub m: i64,
    /// Absolute path: server-side only (path_of / ffprobe). Never serialized to clients —
    /// it was 32% of the raw index payload and exposed the host's filesystem layout.
    #[serde(skip_serializing)]
    pub p: String,
    pub ha: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rg_gain: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rg_peak: Option<f64>,
}

/// Parse optional ID3v2 TXXX REPLAYGAIN_TRACK_GAIN (dB) and REPLAYGAIN_TRACK_PEAK.
pub fn parse_replaygain_tag(path: &Path) -> (Option<f64>, Option<f64>) {
    let Ok(tag) = id3::Tag::read_from_path(path) else {
        return (None, None);
    };
    let mut gain: Option<f64> = None;
    let mut peak: Option<f64> = None;
    for ext in tag.extended_texts() {
        let desc = ext.description.trim().to_ascii_uppercase();
        if desc == "REPLAYGAIN_TRACK_GAIN" {
            let cleaned = ext
                .value
                .trim()
                .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
                .trim();
            if let Ok(v) = cleaned.parse::<f64>() {
                if v.is_finite() && (-30.0..=30.0).contains(&v) {
                    gain = Some((v * 100.0).round() / 100.0);
                }
            }
        } else if desc == "REPLAYGAIN_TRACK_PEAK" {
            if let Ok(v) = ext.value.trim().parse::<f64>() {
                if v.is_finite() && v > 0.0 && v <= 4.0 {
                    peak = Some((v * 10000.0).round() / 10000.0);
                }
            }
        }
    }
    (gain, peak)
}

/// Exact port of reference/server.py hashlib_key(s): md5(s.encode()).hexdigest()[:12]
pub fn hashlib_key(s: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(s.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(12);
    for b in &digest[..6] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    hex
}

/// Display name for a top-level creator folder. A trailing `-Library` suffix is stripped.
pub fn creator_display_name(folder: &str) -> String {
    let stripped = folder.strip_suffix("-Library").unwrap_or(folder);
    if stripped.is_empty() {
        folder.to_string()
    } else {
        decode_html_entities(stripped).into_owned()
    }
}

/// Classify a track from its path components relative to the library root.
///
/// `rel_parts` includes the file name.
/// - `<Track>.mp3` -> creator "Library", category "General"
/// - `<Creator>/<Track>.mp3` -> creator, category "General"
/// - `<Creator>/<Category>/.../<Track>.mp3` -> creator, category
pub fn classify_library_path(rel_parts: &[&str], stem: &str) -> (String, String, String) {
    let (creator, cat) = if rel_parts.len() <= 1 {
        ("Library".to_string(), "General".to_string())
    } else if rel_parts.len() == 2 {
        (creator_display_name(rel_parts[0]), "General".to_string())
    } else {
        (
            creator_display_name(rel_parts[0]),
            decode_html_entities(rel_parts[1]).into_owned(),
        )
    };
    (creator, cat, decode_html_entities(stem).into_owned())
}

fn is_mp3(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("mp3"))
        .unwrap_or(false)
}

/// Incremental filesystem scan -> files table. Returns true if anything changed.
pub fn scan(db: &Db, lib_dir: &Path, legacy_durs: Option<&HashMap<String, f64>>) -> bool {
    let existing: HashMap<String, (i64, i64)> = db.with_conn(|conn| {
        let Ok(mut stmt) = conn.prepare("SELECT path, mtime, size FROM files") else {
            return HashMap::new();
        };
        let mut map = HashMap::new();
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        }) {
            for row in rows.flatten() {
                map.insert(row.0, (row.1, row.2));
            }
        }
        map
    });

    let mut seen: HashSet<String> = HashSet::with_capacity(existing.len());
    type UpsertRow = (
        String,
        String,
        String,
        String,
        String,
        String,
        f64,
        i64,
        i64,
        Option<f64>,
        Option<f64>,
    );
    let mut upserts: Vec<UpsertRow> = Vec::new();

    for entry in WalkDir::new(lib_dir)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !is_mp3(path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let size = meta.len() as i64;
        let p_str = path.to_string_lossy().into_owned();
        seen.insert(p_str.clone());

        if let Some(&(prev_m, prev_s)) = existing.get(&p_str) {
            if prev_m == mtime && prev_s == size {
                continue;
            }
        }

        let Ok(rel) = path.strip_prefix(lib_dir) else {
            continue;
        };
        let rel_parts_owned: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let rel_parts: Vec<&str> = rel_parts_owned.iter().map(|s| s.as_str()).collect();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (creator, cat, title) = classify_library_path(&rel_parts, &stem);
        let rel_str = rel.to_string_lossy().into_owned();
        let dur = legacy_durs
            .and_then(|m| m.get(&p_str).copied())
            .unwrap_or(0.0);
        let id = hashlib_key(&p_str);
        let (rg_gain, rg_peak) = parse_replaygain_tag(path);

        upserts.push((
            id, p_str, creator, cat, title, rel_str, dur, mtime, size, rg_gain, rg_peak,
        ));
    }

    let deletes: Vec<String> = existing
        .keys()
        .filter(|p| !seen.contains(*p))
        .cloned()
        .collect();

    if upserts.is_empty() && deletes.is_empty() {
        return false;
    }

    db.with_conn(|conn| {
        let Ok(tx) = conn.transaction() else {
            return;
        };
        if !upserts.is_empty() {
            if let Ok(mut stmt) = tx.prepare(
                "INSERT INTO files(id, path, creator, cat, title, rel, dur, mtime, size, rg_gain, rg_peak)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
                 ON CONFLICT(path) DO UPDATE SET
                   creator=excluded.creator, cat=excluded.cat,
                   title=excluded.title, rel=excluded.rel, mtime=excluded.mtime, size=excluded.size,
                   rg_gain=excluded.rg_gain, rg_peak=excluded.rg_peak",
            ) {
                for u in &upserts {
                    let _ = stmt.execute(params![
                        u.0, u.1, u.2, u.3, u.4, u.5, u.6, u.7, u.8, u.9, u.10
                    ]);
                }
            }
        }
        if !deletes.is_empty() {
            if let Ok(mut stmt) = tx.prepare("DELETE FROM files WHERE path=?1") {
                for p in &deletes {
                    let _ = stmt.execute(params![p]);
                }
            }
        }
        let _ = tx.commit();
    });

    true
}

pub fn load_items_from_db(db: &Db) -> Vec<TrackItem> {
    db.with_conn(|conn| {
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, creator, cat, title, rel, dur, mtime, path, has_art, rg_gain, rg_peak
             FROM files ORDER BY creator, path",
        ) else {
            return Vec::new();
        };
        let rows = stmt
            .query_map([], |r| {
                Ok(TrackItem {
                    id: r.get(0)?,
                    creator: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    cat: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    title: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    rel: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    dur: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                    m: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                    p: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    ha: r.get::<_, Option<i64>>(8)?,
                    rg_gain: r.get::<_, Option<f64>>(9)?,
                    rg_peak: r.get::<_, Option<f64>>(10)?,
                })
            })
            .ok();
        match rows {
            Some(iter) => iter.filter_map(|r| r.ok()).collect(),
            None => Vec::new(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hashlib_key_matches_python_md5() {
        // Python: hashlib.md5(b"/tmp/test.mp3").hexdigest()[:12]
        assert_eq!(hashlib_key("/tmp/test.mp3"), "4f71914f5def");
    }

    #[test]
    fn test_classify_generic_layouts() {
        let (creator, cat, title) = classify_library_path(&["loose.mp3"], "Loose &amp; Track");
        assert_eq!(creator, "Library");
        assert_eq!(cat, "General");
        assert_eq!(title, "Loose & Track");

        let (creator, cat, title) =
            classify_library_path(&["Synthwave", "Night Drive.mp3"], "Night Drive");
        assert_eq!(creator, "Synthwave");
        assert_eq!(cat, "General");
        assert_eq!(title, "Night Drive");

        let (creator, cat, _) =
            classify_library_path(&["Podcasts-Library", "Tech", "Episode 1.mp3"], "Episode 1");
        assert_eq!(creator, "Podcasts");
        assert_eq!(cat, "Tech");

        let (creator, cat, title) = classify_library_path(
            &["Ambient", "Focus &amp; Calm", "Deep", "Part 2", "Drift.mp3"],
            "Drift &#39;2&#39;",
        );
        assert_eq!(creator, "Ambient");
        assert_eq!(cat, "Focus & Calm");
        assert_eq!(title, "Drift '2'");
    }

    #[test]
    fn test_parse_replaygain_id3v2_txxx() {
        use id3::TagLike;
        let dir = tempfile::tempdir().unwrap();
        let mp3 = dir.path().join("rg_test.mp3");
        std::fs::write(&mp3, b"").unwrap();
        let mut tag = id3::Tag::new();
        tag.add_frame(id3::frame::ExtendedText {
            description: "REPLAYGAIN_TRACK_GAIN".to_string(),
            value: "-3.45 dB".to_string(),
        });
        tag.add_frame(id3::frame::ExtendedText {
            description: "replaygain_track_peak".to_string(),
            value: "0.912345".to_string(),
        });
        tag.write_to_path(&mp3, id3::Version::Id3v24).unwrap();
        let (g, p) = parse_replaygain_tag(&mp3);
        assert_eq!(g, Some(-3.45));
        assert_eq!(p, Some(0.9123));
    }
}
