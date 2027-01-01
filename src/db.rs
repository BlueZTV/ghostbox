use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// One file waiting for caption transcription.
pub struct PendingCaption {
    pub id: String,
    pub path: String,
    pub mtime: i64,
    pub title: String,
    pub creator: String,
    pub series: String,
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        // Defence in depth: the library DB holds private listening data — keep it
        // owner-only even if it was created by a more permissive process.
        #[cfg(unix)]
        {
            if let Ok(meta) = fs::metadata(path) {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode() & 0o777;
                if mode & 0o077 != 0 {
                    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
                }
            }
        }
        conn.execute_batch(
            "
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;
            PRAGMA busy_timeout=5000;
            PRAGMA temp_store=MEMORY;
            PRAGMA mmap_size=67108864;
            PRAGMA cache_size=-16000;
            CREATE TABLE IF NOT EXISTS files(
              id TEXT PRIMARY KEY,
              path TEXT UNIQUE NOT NULL,
              creator TEXT,
              cat TEXT,
              title TEXT,
              rel TEXT,
              dur REAL DEFAULT 0,
              mtime INTEGER,
              size INTEGER,
              has_art INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_files_creator ON files(creator);
            CREATE INDEX IF NOT EXISTS idx_files_dur ON files(dur);
            CREATE INDEX IF NOT EXISTS idx_files_has_art ON files(has_art);
            -- never referenced by a query (checked with EXPLAIN QUERY PLAN): drop
            -- them so file inserts/updates don't maintain dead indexes
            DROP INDEX IF EXISTS idx_files_cat;
            DROP INDEX IF EXISTS idx_files_mtime;
            CREATE TABLE IF NOT EXISTS kv(
              key TEXT PRIMARY KEY,
              value TEXT
            );
            CREATE TABLE IF NOT EXISTS waveforms(
              id TEXT PRIMARY KEY,
              mtime INTEGER NOT NULL,
              bins TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS playback_events(
              seq INTEGER PRIMARY KEY AUTOINCREMENT,
              ts INTEGER NOT NULL,
              client TEXT,
              id TEXT,
              event TEXT NOT NULL,
              pos REAL,
              dur REAL,
              listened REAL,
              meta TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_pe_ts ON playback_events(ts);
            CREATE INDEX IF NOT EXISTS idx_pe_id ON playback_events(id);
            CREATE TABLE IF NOT EXISTS captions(
              id TEXT NOT NULL,
              seq INTEGER NOT NULL,
              s REAL NOT NULL,
              e REAL NOT NULL,
              t TEXT NOT NULL,
              PRIMARY KEY(id, seq)
            );
            CREATE TABLE IF NOT EXISTS captions_done(
              id TEXT PRIMARY KEY,
              mtime INTEGER
            );
            ",
        )?;
        let _ = conn.execute("ALTER TABLE files ADD COLUMN rg_gain REAL", []);
        let _ = conn.execute("ALTER TABLE files ADD COLUMN rg_peak REAL", []);
        // loudness-scan bookkeeping (ReplayGain may also come from tags; the scanner
        // writes rg_scanned=0 rows here when the tag is absent)
        let _ = conn.execute(
            "ALTER TABLE files ADD COLUMN rg_scanned INTEGER DEFAULT 0",
            [],
        );
        // orphan waveform rows (files that were renamed/removed) are never read
        let _ = conn.execute(
            "DELETE FROM waveforms WHERE id NOT IN (SELECT id FROM files)",
            [],
        );
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn with_conn<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&mut Connection) -> R,
    {
        let mut guard = self.conn.lock().expect("db mutex poisoned");
        f(&mut guard)
    }

    /// Checkpoint WAL cleanly on graceful shutdown.
    pub fn wal_checkpoint_truncate(&self) {
        self.with_conn(|conn| {
            let _ = conn.execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);");
        });
    }

    /// Store a batch of client playback telemetry events (one row each).
    pub fn insert_playback_events(&self, events: &[Value]) -> usize {
        let mut n = 0usize;
        self.with_conn(|conn| {
            let Ok(tx) = conn.transaction() else {
                return;
            };
            if let Ok(mut stmt) = tx.prepare(
                "INSERT INTO playback_events(ts,client,id,event,pos,dur,listened,meta)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            ) {
                for ev in events {
                    let ts = ev.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
                    let client = ev.get("cid").and_then(|v| v.as_str());
                    let id = ev.get("id").and_then(|v| v.as_str());
                    let event = ev.get("event").and_then(|v| v.as_str()).unwrap_or("");
                    let pos = ev.get("pos").and_then(|v| v.as_f64());
                    let dur = ev.get("dur").and_then(|v| v.as_f64());
                    let listened = ev.get("listened").and_then(|v| v.as_f64());
                    let mut meta_map = ev.as_object().cloned().unwrap_or_default();
                    for k in ["ts", "cid", "id", "event", "pos", "dur", "listened"] {
                        meta_map.remove(k);
                    }
                    let meta = serde_json::to_string(&Value::Object(meta_map)).unwrap_or_default();
                    if stmt
                        .execute(params![ts, client, id, event, pos, dur, listened, meta])
                        .is_ok()
                    {
                        n += 1;
                    }
                }
            }
            let _ = tx.commit();
        });
        n
    }

    /// Most recent telemetry events (newest first), optionally for one track.
    pub fn recent_playback_events(&self, limit: i64, id: Option<&str>) -> Vec<Value> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let sql = match id {
                Some(_) => "SELECT seq,ts,client,id,event,pos,dur,listened,meta FROM playback_events WHERE id=?1 ORDER BY seq DESC LIMIT ?2",
                None => "SELECT seq,ts,client,id,event,pos,dur,listened,meta FROM playback_events ORDER BY seq DESC LIMIT ?1",
            };
            let Ok(mut stmt) = conn.prepare(sql) else {
                return out;
            };
            let map_row = |r: &rusqlite::Row| -> rusqlite::Result<Value> {
                let meta: Option<String> = r.get(8)?;
                let meta_v: Value = meta
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or(Value::Null);
                let mut o = serde_json::Map::new();
                o.insert("seq".into(), serde_json::json!(r.get::<_, i64>(0)?));
                o.insert("ts".into(), serde_json::json!(r.get::<_, i64>(1)?));
                o.insert("client".into(), serde_json::json!(r.get::<_, Option<String>>(2)?));
                o.insert("id".into(), serde_json::json!(r.get::<_, Option<String>>(3)?));
                o.insert("event".into(), serde_json::json!(r.get::<_, String>(4)?));
                o.insert("pos".into(), serde_json::json!(r.get::<_, Option<f64>>(5)?));
                o.insert("dur".into(), serde_json::json!(r.get::<_, Option<f64>>(6)?));
                o.insert("listened".into(), serde_json::json!(r.get::<_, Option<f64>>(7)?));
                o.insert("meta".into(), meta_v);
                Ok(Value::Object(o))
            };
            let rows = match id {
                Some(idv) => stmt
                    .query_map(params![idv, limit], map_row)
                    .map(|it| it.filter_map(|r| r.ok()).collect::<Vec<_>>()),
                None => stmt
                    .query_map(params![limit], map_row)
                    .map(|it| it.filter_map(|r| r.ok()).collect::<Vec<_>>()),
            };
            if let Ok(v) = rows {
                out = v;
            }
            out
        })
    }

    // ---- Captions (optional transcript pipeline) ----

    /// Newest file whose mtime differs from its stored caption mtime (or has none).
    /// Joined caption text per track (for transcript keyword features).
    pub fn caption_texts(&self, limit: i64) -> Vec<(String, String)> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let Ok(mut stmt) =
                conn.prepare("SELECT id, GROUP_CONCAT(t, ' ') FROM captions GROUP BY id LIMIT ?1")
            else {
                return out;
            };
            let rows = stmt.query_map(params![limit], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            });
            if let Ok(it) = rows {
                out = it.filter_map(|r| r.ok()).collect();
            }
            out
        })
    }

    pub fn caption_pending_count(&self) -> i64 {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM files f LEFT JOIN captions_done c ON c.id = f.id
                 WHERE c.id IS NULL OR c.mtime IS NULL OR c.mtime != COALESCE(f.mtime, 0)",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0)
        })
    }

    /// The first `limit` files still awaiting captions (same order as the worker).
    pub fn caption_pending_list(&self, limit: i64) -> Vec<PendingCaption> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let Ok(mut stmt) = conn.prepare(
                "SELECT f.id, f.path, COALESCE(f.mtime, 0), COALESCE(f.title, ''), COALESCE(f.creator, ''), COALESCE(f.series, '')
                 FROM files f LEFT JOIN captions_done c ON c.id = f.id
                 WHERE c.id IS NULL OR c.mtime IS NULL OR c.mtime != COALESCE(f.mtime, 0)
                 ORDER BY (COALESCE(f.dur, 0) > 3600) ASC, COALESCE(f.mtime, 0) DESC LIMIT ?1",
            ) else {
                return out;
            };
            let rows = stmt.query_map(params![limit], |r| {
                Ok(PendingCaption {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    mtime: r.get(2)?,
                    title: r.get(3)?,
                    creator: r.get(4)?,
                    series: r.get(5)?,
                })
            });
            if let Ok(it) = rows {
                out = it.filter_map(|r| r.ok()).collect();
            }
            out
        })
    }

    pub fn file_mtime(&self, id: &str) -> Option<i64> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT COALESCE(mtime, 0) FROM files WHERE id=?1",
                params![id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .unwrap_or(None)
        })
    }

    pub fn caption_next_pending(&self) -> Option<PendingCaption> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT f.id, f.path, COALESCE(f.mtime, 0), COALESCE(f.title, ''), COALESCE(f.creator, ''), COALESCE(f.series, '')
                 FROM files f LEFT JOIN captions_done c ON c.id = f.id
                 WHERE c.id IS NULL OR c.mtime IS NULL OR c.mtime != COALESCE(f.mtime, 0)
                 ORDER BY (COALESCE(f.dur, 0) > 3600) ASC, COALESCE(f.mtime, 0) DESC LIMIT 1",
                [],
                |r| {
                    Ok(PendingCaption {
                        id: r.get(0)?,
                        path: r.get(1)?,
                        mtime: r.get(2)?,
                        title: r.get(3)?,
                        creator: r.get(4)?,
                        series: r.get(5)?,
                    })
                },
            )
            .optional()
            .unwrap_or(None)
        })
    }

    /// Replace a file's caption segments and remember the mtime they were made from.
    pub fn caption_set(&self, id: &str, mtime: i64, segs: &[(f64, f64, String)]) {
        self.with_conn(|conn| {
            let Ok(tx) = conn.transaction() else {
                return;
            };
            let _ = tx.execute("DELETE FROM captions WHERE id=?1", params![id]);
            if let Ok(mut stmt) =
                tx.prepare("INSERT INTO captions(id, seq, s, e, t) VALUES(?1, ?2, ?3, ?4, ?5)")
            {
                for (i, (s, e, t)) in segs.iter().enumerate() {
                    let _ = stmt.execute(params![id, i as i64, s, e, t]);
                }
            }
            let _ = tx.execute(
                "INSERT INTO captions_done(id, mtime) VALUES(?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET mtime=excluded.mtime",
                params![id, mtime],
            );
            let _ = tx.commit();
        });
    }

    pub fn caption_mark_done(&self, id: &str, mtime: i64) {
        self.with_conn(|conn| {
            let _ = conn.execute(
                "INSERT INTO captions_done(id, mtime) VALUES(?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET mtime=excluded.mtime",
                params![id, mtime],
            );
        });
    }

    pub fn caption_is_done(&self, id: &str) -> bool {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT 1 FROM captions_done WHERE id=?1",
                params![id],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
        })
    }

    pub fn caption_get(&self, id: &str) -> Vec<serde_json::Value> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let Ok(mut stmt) =
                conn.prepare("SELECT s, e, t FROM captions WHERE id=?1 ORDER BY seq ASC")
            else {
                return out;
            };
            let rows = stmt.query_map(params![id], |r| {
                Ok(serde_json::json!({
                    "s": r.get::<_, f64>(0)?,
                    "e": r.get::<_, f64>(1)?,
                    "t": r.get::<_, String>(2)?,
                }))
            });
            if let Ok(it) = rows {
                out = it.filter_map(|r| r.ok()).collect();
            }
            out
        })
    }

    /// Case-insensitive substring search over caption segments.
    pub fn caption_search(&self, q: &str, limit: i64) -> Vec<serde_json::Value> {
        let esc = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pat = format!("%{esc}%");
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let Ok(mut stmt) = conn.prepare(
                "SELECT id, s, e, t FROM captions WHERE t LIKE ?1 ESCAPE '\\' ORDER BY e DESC LIMIT ?2",
            ) else {
                return out;
            };
            let rows = stmt.query_map(params![pat, limit], |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "s": r.get::<_, f64>(1)?,
                    "e": r.get::<_, f64>(2)?,
                    "t": r.get::<_, String>(3)?,
                }))
            });
            if let Ok(it) = rows {
                out = it.filter_map(|r| r.ok()).collect();
            }
            out
        })
    }

    // ---- Loudness scan (ReplayGain for files without tags) ----

    pub fn rg_counts(&self) -> (i64, i64) {
        self.with_conn(|conn| {
            let left = conn
                .query_row(
                    "SELECT COUNT(*) FROM files WHERE dur > 0 AND (rg_scanned IS NULL OR rg_scanned = 0)",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0);
            let total = conn
                .query_row("SELECT COUNT(*) FROM files WHERE dur > 0", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap_or(0);
            (left, total)
        })
    }

    /// Next batch of files that still need a loudness measurement.
    pub fn rg_pending(&self, limit: i64) -> Vec<(String, String)> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let Ok(mut stmt) = conn.prepare(
                "SELECT id, path FROM files
                 WHERE dur > 0 AND (rg_scanned IS NULL OR rg_scanned = 0)
                 ORDER BY mtime DESC LIMIT ?1",
            ) else {
                return out;
            };
            let rows = stmt.query_map(params![limit], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            });
            if let Ok(it) = rows {
                out = it.filter_map(|r| r.ok()).collect();
            }
            out
        })
    }

    /// Store the measured gain (None when measurement failed) and mark the file done.
    pub fn rg_mark(&self, id: &str, gain: Option<f64>) {
        self.with_conn(|conn| {
            let _ = conn.execute(
                "UPDATE files SET rg_gain = COALESCE(?2, rg_gain), rg_scanned = 1 WHERE id = ?1",
                params![id, gain],
            );
        });
    }

    // ---- Playback-event derived heatmaps + library cleanup ----

    /// Raw stop-event metadata for one track (bucket heatmaps are derived from these).
    pub fn stop_bucket_metas(&self, id: &str, limit: i64) -> Vec<String> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let Ok(mut stmt) = conn.prepare(
                "SELECT meta FROM playback_events
                 WHERE id = ?1 AND event = 'stop' AND meta IS NOT NULL
                 ORDER BY seq DESC LIMIT ?2",
            ) else {
                return out;
            };
            let rows = stmt.query_map(params![id, limit], |r| r.get::<_, Option<String>>(0));
            if let Ok(it) = rows {
                for s in it.filter_map(|r| r.ok()).flatten() {
                    out.push(s);
                }
            }
            out
        })
    }

    /// (id, title, creator, dur) briefs, optionally for one creator (cleanup tools).
    pub fn file_briefs(&self, creator: Option<&str>) -> Vec<(String, String, String, f64, i64)> {
        self.with_conn(|conn| {
            let map = |r: &rusqlite::Row| -> rusqlite::Result<(String, String, String, f64, i64)> {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            };
            let mut out = Vec::new();
            if let Some(c) = creator {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT id, title, creator, COALESCE(dur,0), COALESCE(has_art,0)
                     FROM files WHERE creator = ?1",
                ) {
                    if let Ok(it) = stmt.query_map(params![c], map) {
                        out = it.filter_map(|r| r.ok()).collect();
                    }
                }
            } else if let Ok(mut stmt) = conn.prepare(
                "SELECT id, title, creator, COALESCE(dur,0), COALESCE(has_art,0) FROM files",
            ) {
                if let Ok(it) = stmt.query_map([], map) {
                    out = it.filter_map(|r| r.ok()).collect();
                }
            }
            out
        })
    }

    /// Remove a file's DB row; returns the stored library path for the caller to trash.
    pub fn remove_file_row(&self, id: &str) -> Option<String> {
        self.with_conn(|conn| {
            let path: Option<String> = conn
                .query_row("SELECT path FROM files WHERE id = ?1", params![id], |r| {
                    r.get(0)
                })
                .optional()
                .ok()
                .flatten();
            if path.is_some() {
                let _ = conn.execute("DELETE FROM files WHERE id = ?1", params![id]);
            }
            path
        })
    }

    /// Start-event counts per track since a timestamp (ms) — powers the On Repeat auto playlist.
    pub fn play_counts_since(&self, since_ms: i64) -> std::collections::HashMap<String, i64> {
        self.with_conn(|conn| {
            let mut out = std::collections::HashMap::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT id, COUNT(*) FROM playback_events
                 WHERE event = 'start' AND ts >= ?1 GROUP BY id",
            ) {
                if let Ok(it) = stmt.query_map(params![since_ms], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                }) {
                    for (id, n) in it.flatten() {
                        out.insert(id, n);
                    }
                }
            }
            out
        })
    }

    pub fn kv_get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row("SELECT value FROM kv WHERE key=?1", params![key], |r| {
                    r.get(0)
                })
                .optional()
                .ok()
                .flatten();
            raw.and_then(|s| serde_json::from_str(&s).ok())
        })
    }

    pub fn kv_get_or<T: DeserializeOwned>(&self, key: &str, default: T) -> T {
        self.kv_get(key).unwrap_or(default)
    }

    pub fn kv_set<T: Serialize>(&self, key: &str, val: &T) {
        if let Ok(raw) = serde_json::to_string(val) {
            self.with_conn(|conn| {
                let _ = conn.execute(
                    "INSERT INTO kv(key,value) VALUES(?1,?2)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, raw],
                );
            });
        }
    }

    pub fn kv_prefix(&self, prefix: &str) -> Vec<(String, Value)> {
        self.with_conn(|conn| {
            let mut out = Vec::new();
            let like = format!("{prefix}%");
            if let Ok(mut stmt) = conn.prepare("SELECT key, value FROM kv WHERE key LIKE ?1") {
                if let Ok(rows) = stmt.query_map(params![like], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    for row in rows.flatten() {
                        if let Ok(v) = serde_json::from_str::<Value>(&row.1) {
                            out.push((row.0, v));
                        }
                    }
                }
            }
            out
        })
    }

    /// Atomic read-modify-write under the DB lock.
    pub fn kv_update<T, F>(&self, key: &str, default: T, f: F) -> T
    where
        T: DeserializeOwned + Serialize,
        F: FnOnce(&mut T),
    {
        self.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row("SELECT value FROM kv WHERE key=?1", params![key], |r| {
                    r.get(0)
                })
                .optional()
                .ok()
                .flatten();
            let mut val: T = raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(default);
            f(&mut val);
            if let Ok(encoded) = serde_json::to_string(&val) {
                let _ = conn.execute(
                    "INSERT INTO kv(key,value) VALUES(?1,?2)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, encoded],
                );
            }
            val
        })
    }

    /// One-off migration from legacy ghostbox-state.json into kv table.
    /// Returns legacy durations map (path -> seconds).
    pub fn migrate_legacy(&self, legacy_state_path: &Path) -> HashMap<String, f64> {
        let Ok(text) = fs::read_to_string(legacy_state_path) else {
            return HashMap::new();
        };
        let Ok(st) = serde_json::from_str::<Value>(&text) else {
            return HashMap::new();
        };
        let Some(obj) = st.as_object() else {
            return HashMap::new();
        };

        self.with_conn(|conn| {
            let count: i64 = conn
                .query_row("SELECT count(*) FROM kv", [], |r| r.get(0))
                .unwrap_or(0);
            if count == 0 {
                for k in ["favs", "history", "playlists", "lastseen"] {
                    if let Some(v) = obj.get(k) {
                        if let Ok(s) = serde_json::to_string(v) {
                            let _ = conn.execute(
                                "INSERT OR REPLACE INTO kv(key,value) VALUES(?1,?2)",
                                params![k, s],
                            );
                        }
                    }
                }
            }
        });

        let mut durs = HashMap::new();
        if let Some(dur_obj) = obj.get("durations").and_then(|v| v.as_object()) {
            for (k, v) in dur_obj {
                if let Some(d) = v.as_f64() {
                    durs.insert(k.clone(), d);
                }
            }
        }
        durs
    }

    pub fn set_art_flag(&self, path: &str, has_art: i64) {
        self.with_conn(|conn| {
            let _ = conn.execute(
                "UPDATE files SET has_art=?1 WHERE path=?2",
                params![has_art, path],
            );
        });
    }

    pub fn count_missing_durations(&self) -> i64 {
        self.with_conn(|conn| {
            conn.query_row("SELECT count(*) FROM files WHERE dur = 0", [], |r| r.get(0))
                .unwrap_or(0)
        })
    }

    pub fn count_unprobed_art(&self) -> i64 {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT count(*) FROM files WHERE has_art IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0)
        })
    }

    pub fn fetch_missing_duration_paths(&self, limit: usize) -> Vec<String> {
        self.with_conn(|conn| {
            let Ok(mut stmt) = conn.prepare("SELECT path FROM files WHERE dur = 0 LIMIT ?1") else {
                return Vec::new();
            };
            let rows = stmt
                .query_map(params![limit as i64], |r| r.get::<_, String>(0))
                .ok();
            match rows {
                Some(iter) => iter.filter_map(|r| r.ok()).collect(),
                None => Vec::new(),
            }
        })
    }

    pub fn update_durations_batch(&self, updates: &[(String, f64)]) {
        if updates.is_empty() {
            return;
        }
        self.with_conn(|conn| {
            let Ok(tx) = conn.transaction() else {
                return;
            };
            if let Ok(mut stmt) = tx.prepare("UPDATE files SET dur=?1 WHERE path=?2") {
                for (path, dur) in updates {
                    let _ = stmt.execute(params![dur, path]);
                }
            }
            let _ = tx.commit();
        });
    }

    pub fn fetch_unprobed_art_rows(&self, limit: usize) -> Vec<(String, String)> {
        self.with_conn(|conn| {
            let Ok(mut stmt) =
                conn.prepare("SELECT id, path FROM files WHERE has_art IS NULL LIMIT ?1")
            else {
                return Vec::new();
            };
            let rows = stmt
                .query_map(params![limit as i64], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .ok();
            match rows {
                Some(iter) => iter.filter_map(|r| r.ok()).collect(),
                None => Vec::new(),
            }
        })
    }
}
