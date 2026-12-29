use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub lib_dir: PathBuf,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub thumbs_dir: PathBuf,
    pub legacy_state_path: PathBuf,
    pub web_dir: PathBuf,
    pub bind_addr: String,
    pub port: u16,
    pub ffprobe_bin: String,
    pub fetch_cmd: String,
    pub add_creator_cmd: String,
    pub scan_interval_secs: u64,
    pub enable_bg_workers: bool,
    pub art_cache_max_bytes: usize,
    pub worker_concurrency: usize,
    pub backup_dir: PathBuf,
    pub backup_keep: usize,
    pub pfp_dir: PathBuf,
}

impl Config {
    pub fn from_env() -> Self {
        let lib_dir = env::var("GHOSTBOX_LIB_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./library"));

        let data_dir = env::var("GHOSTBOX_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./data"));

        let db_path = env::var("GHOSTBOX_DB_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| data_dir.join("ghostbox.db"));

        let thumbs_dir = env::var("GHOSTBOX_THUMBS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let legacy_thumbs = data_dir.join("ghostbox-thumbs");
                if legacy_thumbs.exists() {
                    legacy_thumbs
                } else {
                    data_dir.join("thumbs")
                }
            });

        let legacy_state_path = data_dir.join("ghostbox-state.json");

        let web_dir = env::var("GHOSTBOX_WEB_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let candidates = [
                    PathBuf::from("ghostbox-web"),
                    PathBuf::from("."),
                ];
                for c in candidates {
                    if c.join("index.html").exists() {
                        return c;
                    }
                }
                PathBuf::from("ghostbox-web")
            });

        let bind_addr = env::var("GHOSTBOX_BIND").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port = env::var("GHOSTBOX_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(8420);

        let ffprobe_bin = env::var("GHOSTBOX_FFPROBE").unwrap_or_else(|_| "ffprobe".to_string());

        let fetch_cmd = env::var("GHOSTBOX_FETCH_CMD").unwrap_or_default().trim().to_string();
        let add_creator_cmd = {
            let from_env = env::var("GHOSTBOX_ADD_CREATOR_CMD")
                .unwrap_or_default()
                .trim()
                .to_string();
            if !from_env.is_empty() {
                from_env
            } else {
                // Default to the bundled importer (tools/add_creator.py) when it sits next
                // to the install: web dir's parent, the cwd, or next to the binary.
                let mut cands: Vec<PathBuf> = Vec::new();
                if let Some(parent) = web_dir.parent() {
                    cands.push(parent.join("tools/add_creator.py"));
                }
                cands.push(PathBuf::from("tools/add_creator.py"));
                if let Ok(exe) = env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        cands.push(dir.join("tools/add_creator.py"));
                        if let Some(grand) = dir.parent() {
                            cands.push(grand.join("tools/add_creator.py"));
                        }
                    }
                }
                cands
                    .into_iter()
                    .find(|c| c.is_file())
                    .map(|c| format!("python3 {}", c.display()))
                    .unwrap_or_default()
            }
        };

        let scan_interval_secs = env::var("GHOSTBOX_SCAN_INTERVAL_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(15);

        let enable_bg_workers = env::var("GHOSTBOX_BG_WORKERS")
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);

        let art_cache_mb = env::var("GHOSTBOX_ART_CACHE_MB")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(24);
        let art_cache_max_bytes = art_cache_mb.saturating_mul(1024 * 1024);

        let default_workers = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 3))
            .unwrap_or(2);
        let worker_concurrency = env::var("GHOSTBOX_WORKER_THREADS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .map(|n| n.clamp(1, 8))
            .unwrap_or(default_workers);

        Self {
            lib_dir,
            data_dir: data_dir.clone(),
            db_path,
            thumbs_dir,
            legacy_state_path,
            web_dir,
            bind_addr,
            port,
            ffprobe_bin,
            fetch_cmd,
            add_creator_cmd,
            scan_interval_secs,
            enable_bg_workers,
            art_cache_max_bytes,
            worker_concurrency,
            backup_dir: env::var("GHOSTBOX_BACKUP_DIR")
                .map(PathBuf::from)
                .ok()
                .unwrap_or_else(|| data_dir.clone().join("backups")),
            backup_keep: env::var("GHOSTBOX_BACKUP_KEEP")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(14),
            pfp_dir: env::var("GHOSTBOX_PFP_DIR")
                .map(PathBuf::from)
                .ok()
                .unwrap_or_else(|| data_dir.clone().join("pfps")),
        }
    }
}
