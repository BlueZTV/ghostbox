use crate::cache::{ArtCache, PrecompressedBlob, StaticCache};
use crate::config::Config;
use crate::db::Db;
use crate::scanner::{load_items_from_db, TrackItem};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;
use tokio::sync::{Mutex as AsyncMutex, Notify, Semaphore};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchStatus {
    pub status: String,
    pub detail: String,
    pub last: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<f64>,
}

/// Intern a repeated string (creator, category, series) into the index name table.
fn intern_name(s: &str, names: &mut Vec<String>, map: &mut HashMap<String, usize>) -> usize {
    if let Some(i) = map.get(s) {
        return *i;
    }
    let i = names.len();
    names.push(s.to_string());
    map.insert(s.to_string(), i);
    i
}

impl Default for FetchStatus {
    fn default() -> Self {
        Self {
            status: "idle".to_string(),
            detail: String::new(),
            last: String::new(),
            started: None,
            finished: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddStatus {
    pub status: String,
    pub detail: String,
    pub log: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<f64>,
}

impl Default for AddStatus {
    fn default() -> Self {
        Self {
            status: "idle".to_string(),
            detail: String::new(),
            log: String::new(),
            finished: None,
        }
    }
}

pub struct SearchEntry {
    pub title_l: String,
    pub cat_l: String,
    pub creator_l: String,
}

pub struct IndexCache {
    pub items: Vec<Arc<TrackItem>>,
    pub search: Vec<SearchEntry>,
    pub by_id: HashMap<String, Arc<TrackItem>>,
    pub cached_index: Option<(u64, Arc<PrecompressedBlob>)>,
}

impl IndexCache {
    pub fn from_items(raw_items: Vec<TrackItem>) -> Self {
        let mut by_id = HashMap::with_capacity(raw_items.len());
        let mut search = Vec::with_capacity(raw_items.len());
        let mut items = Vec::with_capacity(raw_items.len());
        for item in raw_items {
            search.push(SearchEntry {
                title_l: item.title.to_lowercase(),
                cat_l: item.cat.to_lowercase(),
                creator_l: item.creator.to_lowercase(),
            });
            let arc = Arc::new(item);
            by_id.insert(arc.id.clone(), arc.clone());
            items.push(arc);
        }
        Self {
            items,
            search,
            by_id,
            cached_index: None,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub index: Arc<RwLock<IndexCache>>,
    pub revision: Arc<AtomicU64>,
    pub static_cache: StaticCache,
    pub art_cache: ArtCache,
    pub started_at: Instant,
    pub fetch_status: Arc<RwLock<FetchStatus>>,
    pub add_status: Arc<RwLock<AddStatus>>,
    pub fetch_lock: Arc<AsyncMutex<()>>,
    pub add_lock: Arc<AsyncMutex<()>>,
    pub wave_sem: Arc<Semaphore>,
    pub wave_inflight: Arc<std::sync::Mutex<HashMap<String, Arc<WaveJob>>>>,
    pub rescan_flag: Arc<std::sync::atomic::AtomicBool>,
}

pub struct WaveJob {
    pub notify: Notify,
    pub result: std::sync::Mutex<Option<Vec<f32>>>,
}

impl AppState {
    pub fn new(config: Config, db: Db) -> Self {
        let art_cache = ArtCache::new(config.art_cache_max_bytes);
        let items = load_items_from_db(&db);
        Self {
            config: Arc::new(config),
            db,
            index: Arc::new(RwLock::new(IndexCache::from_items(items))),
            revision: Arc::new(AtomicU64::new(1)),
            static_cache: StaticCache::new(),
            art_cache,
            started_at: Instant::now(),
            fetch_status: Arc::new(RwLock::new(FetchStatus::default())),
            add_status: Arc::new(RwLock::new(AddStatus::default())),
            fetch_lock: Arc::new(AsyncMutex::new(())),
            add_lock: Arc::new(AsyncMutex::new(())),
            wave_sem: Arc::new(Semaphore::new(2)),
            wave_inflight: Arc::new(std::sync::Mutex::new(HashMap::new())),

            rescan_flag: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Front-end "Rescan Library": the scanner loop checks this every second.
    pub fn request_rescan(&self) {
        self.rescan_flag
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn take_rescan(&self) -> bool {
        self.rescan_flag
            .swap(false, std::sync::atomic::Ordering::SeqCst)
    }

    pub fn bump_revision(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    pub fn reload_index(&self) {
        let items = load_items_from_db(&self.db);
        let mut guard = self.index.write().expect("index rwlock poisoned");
        *guard = IndexCache::from_items(items);
        self.bump_revision();
    }

    /// O(1) zero-copy Arc lookup by track ID.
    pub fn item_by_id(&self, id: &str) -> Option<Arc<TrackItem>> {
        let guard = self.index.read().expect("index rwlock poisoned");
        guard.by_id.get(id).cloned()
    }

    pub fn update_item_art(&self, id: &str, ha: i64) {
        let mut guard = self.index.write().expect("index rwlock poisoned");
        if let Some(old) = guard.by_id.get(id).cloned() {
            if old.ha == Some(ha) {
                return;
            }
            let mut updated = (*old).clone();
            updated.ha = Some(ha);
            let new_arc = Arc::new(updated);
            guard.by_id.insert(id.to_string(), new_arc.clone());
            if let Some(slot) = guard.items.iter_mut().find(|it| it.id == id) {
                *slot = new_arc;
            }
            guard.cached_index = None;
        }
    }

    pub fn item_count(&self) -> usize {
        self.index
            .read()
            .expect("index rwlock poisoned")
            .items
            .len()
    }

    /// Return pre-serialized & pre-compressed (raw + gzip + brotli) blob for /api/index.json.
    pub fn get_index_blob_cached(&self) -> Arc<PrecompressedBlob> {
        let rev = self.current_revision();
        {
            let guard = self.index.read().expect("index rwlock poisoned");
            if let Some((cached_rev, ref blob)) = guard.cached_index {
                if cached_rev == rev {
                    return blob.clone();
                }
            }
        }

        let favs: Vec<String> = self.db.kv_get_or("favs", Vec::new());
        let recent: Vec<String> = self.db.kv_get_or("history", Vec::new());
        let history: Vec<Value> = self.db.kv_get_or("listen_history", Vec::new());
        let playlists: HashMap<String, Vec<String>> =
            self.db.kv_get_or("playlists", HashMap::new());
        let plays: HashMap<String, i64> = self.db.kv_get_or("plays", HashMap::new());
        let smartplaylists: Vec<Value> = self.db.kv_get_or("smartplaylists", Vec::new());
        let bookmarks: HashMap<String, Vec<Value>> = self.db.kv_get_or("bookmarks", HashMap::new());
        let loops: HashMap<String, Vec<Value>> = self.db.kv_get_or("loops", HashMap::new());
        let samples: Vec<Value> = self.db.kv_get_or("samples", Vec::new());
        let tags: HashMap<String, Vec<String>> = self.db.kv_get_or("tags", HashMap::new());
        let ratings: HashMap<String, i64> = self.db.kv_get_or("ratings", HashMap::new());
        let kept: Vec<String> = self.db.kv_get_or("kept", Vec::new());
        let hidden: Vec<String> = self.db.kv_get_or("hidden", Vec::new());
        let since7d = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
            - 7 * 86_400_000;
        let plays7d = self.db.play_counts_since(since7d);
        let fetch = self
            .fetch_status
            .read()
            .expect("fetch_status rwlock poisoned")
            .clone();

        let etag = format!(r#"W/"gb-r{rev}""#);
        let raw = {
            let guard = self.index.read().expect("index rwlock poisoned");
            let has_add_creator = true; // built-in Rust importer is always available
            let mut names: Vec<String> = Vec::new();
            let mut nidx: HashMap<String, usize> = HashMap::new();
            let rows: Vec<serde_json::Value> = guard
                .items
                .iter()
                .map(|it| {
                    let ci = intern_name(&it.creator, &mut names, &mut nidx);
                    let cj = intern_name(&it.cat, &mut names, &mut nidx);
                    {
                        // trailing nulls (replay-gain, set on ~0 tracks) are omitted:
                        // the client reads i[8]/i[9] with != null, which undefined
                        // satisfies — saves ~12 bytes per item in the payload.
                        let mut row = vec![
                            serde_json::json!(it.id),
                            serde_json::json!(ci),
                            serde_json::json!(cj),
                            serde_json::json!(it.title),
                            serde_json::json!(it.dur),
                            serde_json::json!(it.m),
                            serde_json::json!(it.ha),
                            serde_json::json!(-1i32),
                        ];
                        if let Some(g) = it.rg_gain {
                            row.push(serde_json::json!(g));
                            if let Some(p) = it.rg_peak {
                                row.push(serde_json::json!(p));
                            }
                        }
                        serde_json::Value::Array(row)
                    }
                })
                .collect();
            serde_json::to_vec(&serde_json::json!({
                "v": 2,
                "n": names,
                "items": rows,
                "has_add_creator": has_add_creator,
                "fetch": fetch,
                "state": {
                    "favs": favs,
                    "history": history,
                    "recent": recent,
                    "playlists": playlists,
                    "plays": plays,
                    "smartplaylists": smartplaylists,
                    "bookmarks": bookmarks,
                    "loops": loops,
                    "samples": samples,
                    "tags": tags,
                    "ratings": ratings,
                    "kept": kept,
                    "hidden": hidden,
                    "plays7d": plays7d,
                }
            }))
            .unwrap_or_else(|_| b"{}".to_vec())
        };

        // q2: ~25 ms instead of ~47 ms per rebuild on the Pi for ~2.6% more bytes
        let blob = Arc::new(PrecompressedBlob::build_with_quality(etag, raw, true, 2));
        {
            let mut guard = self.index.write().expect("index rwlock poisoned");
            if self.current_revision() == rev {
                guard.cached_index = Some((rev, blob.clone()));
            }
        }
        blob
    }
}
