use axum::serve::ListenerExt;
use ghostbox::config::Config;
use ghostbox::db::Db;
use ghostbox::media::spawn_backup_worker;
use ghostbox::media::spawn_bg_workers;
use ghostbox::routes::build_router;
use ghostbox::scanner::scan;
use ghostbox::state::AppState;
use std::fs;
use std::net::SocketAddr;
use std::time::Instant;

#[tokio::main]
async fn main() {
    // CLI subcommand: `ghostbox import <url> [...]` runs the built-in importer standalone.
    let cli_args: Vec<String> = std::env::args().collect();
    if cli_args.get(1).map(|s| s.as_str()) == Some("import") {
        std::process::exit(ghostbox::import::cli(&cli_args[2..]));
    }
    let boot_t0 = Instant::now();
    let config = Config::from_env();
    let _ = fs::create_dir_all(&config.data_dir);
    let _ = fs::create_dir_all(&config.thumbs_dir);

    let db = Db::open(&config.db_path).expect("failed to open ghostbox SQLite database");
    let legacy = db.migrate_legacy(&config.legacy_state_path);
    scan(&db, &config.lib_dir, Some(&legacy));
    let scan_ms = boot_t0.elapsed().as_millis();

    let state = AppState::new(config.clone(), db.clone());
    let count = state.item_count();

    // Warm pre-compressed /api/index.json and static web assets in RAM at startup
    let _ = state.get_index_blob_cached();
    for (fname, compress) in [
        ("index.html", true),
        ("app.js", true),
        ("app.css", true),
        ("manifest.webmanifest", true),
        ("sw.js", true),
        ("icon-192.png", false),
        ("icon-512.png", false),
    ] {
        let _ = state
            .static_cache
            .get_or_load(&config.web_dir, fname, compress);
    }

    if config.enable_bg_workers {
        spawn_bg_workers(state.clone());
        spawn_backup_worker(state.clone());
        ghostbox::captions::spawn_captions_worker(db.clone());
        ghostbox::loudness::spawn_loudness_worker(state.clone());
    }

    let app = build_router(state);
    let addr: SocketAddr = format!("{}:{}", config.bind_addr, config.port)
        .parse()
        .expect("invalid GHOSTBOX_BIND / GHOSTBOX_PORT");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener")
        .tap_io(|tcp_stream| {
            let _ = tcp_stream.set_nodelay(true);
        });

    println!(
        "ghostbox on http://{}:{} (self-hosted) — {} items (lib={}, scan={}ms, art_cache={}MB, workers={})",
        config.bind_addr,
        config.port,
        count,
        config.lib_dir.display(),
        scan_ms,
        config.art_cache_max_bytes / (1024 * 1024),
        config.worker_concurrency
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");

    // Clean WAL checkpoint before process exit
    db.wal_checkpoint_truncate();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
