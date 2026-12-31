use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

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
            ",
        )?;
        let _ = conn.execute("ALTER TABLE files ADD COLUMN rg_gain REAL", []);
        let _ = conn.execute("ALTER TABLE files ADD COLUMN rg_peak REAL", []);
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
