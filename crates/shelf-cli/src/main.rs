use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Timelike;
use clap::Parser;
use parking_lot::RwLock;
use rand::RngCore;

use shelf_auth::{hash_password, Fernet, SessionManager};
use shelf_core::{constants, validation::valid_password};
use shelf_db::{AppDb, CalibreDb};
use shelf_web::AppState;

/// Calibre-Web Rust server (mirrors `cps/cli.py` flags).
#[derive(Parser, Debug)]
#[command(
    name = "shelfrs",
    version = constants::STABLE_VERSION,
    about = "Calibre-Web is a web app providing an interface for browsing, reading and downloading eBooks"
)]
struct Args {
    /// Path and name to settings db, e.g. /opt/cw.db
    #[arg(short = 'p', long = "settings")]
    settings_path: Option<PathBuf>,

    /// Path and name to gdrive db, e.g. /opt/gd.db
    #[arg(short = 'g', long = "gdrive")]
    gdrive_path: Option<PathBuf>,

    /// Path to Calibre library directory (containing metadata.db)
    #[arg(long = "library")]
    library_path: Option<PathBuf>,

    /// Path to SSL certfile
    #[arg(short = 'c', long = "certfile")]
    certfile: Option<PathBuf>,

    /// Path to SSL keyfile
    #[arg(short = 'k', long = "keyfile")]
    keyfile: Option<PathBuf>,

    /// Path to Calibre-Web logfile
    #[arg(short = 'o', long = "logfile")]
    logfile: Option<PathBuf>,

    /// Server IP address to listen on
    #[arg(short = 'i', long = "ip")]
    ip_address: Option<IpAddr>,

    /// Server port override
    #[arg(long = "port")]
    port: Option<u16>,

    /// Use memory backend for rate limiter
    #[arg(short = 'm', long = "memory-backend")]
    memory_backend: bool,

    /// Set specific username to new password (user:pass) and exit
    #[arg(short = 's', long = "set-password")]
    user_credentials: Option<String>,

    /// Allow loading covers from localhost
    #[arg(short = 'l', long = "allow-localhost")]
    allow_localhost: bool,

    /// Dry run of updater and exit
    #[arg(short = 'd', long = "dry-run")]
    dry_run: bool,

    /// Enable public /reconnect endpoint
    #[arg(short = 'r', long = "reconnect")]
    reconnect_enable: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();

    if args.certfile.is_some() != args.keyfile.is_some() {
        anyhow::bail!("Certfile and Keyfile have to be used together.");
    }

    let mut settings_path = args
        .settings_path
        .unwrap_or_else(|| constants::config_dir().join(constants::DEFAULT_SETTINGS_FILE));
    if settings_path.is_dir() {
        settings_path = settings_path.join(constants::DEFAULT_SETTINGS_FILE);
    }

    let key_dir = settings_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let app_db = AppDb::open(&settings_path)?;
    app_db.ensure_default_users_with(|| hash_password(constants::DEFAULT_PASSWORD))?;
    if let Ok(Some(admin)) = app_db.find_user_by_name("admin") {
        if shelf_auth::verify_password(constants::DEFAULT_PASSWORD, &admin.password) {
            tracing::warn!(
                "SECURITY WARNING: The 'admin' account is still using the default password ('{}'). Change it immediately before exposing ShelfRS to a network!",
                constants::DEFAULT_PASSWORD
            );
        }
    }

    let fernet = Fernet::load_or_create_key_file(&key_dir)?;
    let mut config = app_db.load_config()?;

    // Autodetect external Calibre, kepubify, and unrar binaries (mirrors cps/config_sql.py:init_config).
    let mut bin_changed = false;
    if config.config_binariesdir.is_none() {
        let dir = shelf_core::binary_helper::autodetect_calibre_dir();
        if !dir.is_empty() {
            let conv = std::path::Path::new(&dir).join(shelf_core::binary_helper::SUPPORTED_CALIBRE_BINARIES[0]);
            if conv.is_file() {
                config.config_converterpath = Some(conv.to_string_lossy().into_owned());
            }
            tracing::info!("Autodetected Calibre binaries at {dir}");
        }
        config.config_binariesdir = Some(dir);
        bin_changed = true;
    }
    if config.config_kepubifypath.is_none() {
        let dir = shelf_core::binary_helper::autodetect_kepubify_dir();
        if !dir.is_empty() {
            tracing::info!("Autodetected kepubify at {dir}");
        }
        config.config_kepubifypath = Some(dir);
        bin_changed = true;
    }
    if config.config_rarfile_location.is_none() {
        let dir = shelf_core::binary_helper::autodetect_unrar_dir();
        if !dir.is_empty() {
            tracing::info!("Autodetected unrar at {dir}");
        }
        config.config_rarfile_location = Some(dir);
        bin_changed = true;
    }
    if bin_changed {
        let _ = app_db.save_config(&config);
    }

    if let Some(creds) = args.user_credentials {
        let Some((username, password)) = creds.split_once(':') else {
            anyhow::bail!("No valid 'username:password' format");
        };
        if password.is_empty() {
            anyhow::bail!("Empty password is not allowed");
        }
        valid_password(password, &config)?;
        let new_hash = hash_password(password)?;
        if app_db.update_user_password(username, &new_hash)? {
            println!("Password for user '{username}' changed");
            return Ok(());
        } else {
            anyhow::bail!("Username '{username}' not valid, can't change password");
        }
    }

    if args.dry_run {
        let st = shelf_services::check_github_update(shelf_core::constants::STABLE_VERSION);
        println!(
            "Updater dry-run: current={} latest={} update_available={} error={}",
            st.current_version,
            st.latest_version.as_deref().unwrap_or("unknown"),
            st.update_available,
            st.error.as_deref().unwrap_or("none")
        );
        return Ok(());
    }

    let session_key = if let Ok(env_secret) = std::env::var("SECRET_KEY") {
        env_secret.into_bytes()
    } else {
        app_db.get_or_create_session_key(|| {
            let mut key = vec![0u8; 32];
            rand::rng().fill_bytes(&mut key);
            key
        })?
    };

    if let Some(lib_dir) = args.library_path {
        let dir_str = lib_dir.to_string_lossy().to_string();
        let calibre_db = CalibreDb::open(&lib_dir)?;
        let uuid = calibre_db.library_uuid().ok().flatten();
        app_db.set_calibre_dir(&dir_str, uuid.as_deref())?;
        config.config_calibre_dir = Some(dir_str);
        config.refresh_db_configured();
    }

    let calibre_db = config
        .config_calibre_dir
        .as_deref()
        .filter(|d| !d.is_empty())
        .and_then(|dir| {
            let split_books = if config.config_calibre_split {
                config
                    .config_calibre_split_dir
                    .as_deref()
                    .filter(|s| !s.is_empty())
            } else {
                None
            };
            let res = match split_books {
                Some(books_dir) => CalibreDb::open_split(dir, books_dir),
                None => CalibreDb::open(dir),
            };
            match res {
                Ok(db) => {
                    if app_db.network_share_mode() {
                        db.apply_network_share_pragmas(true);
                        tracing::info!("Applied SMB/NFS Network Share Mode SQLite PRAGMAs");
                    }
                    if let Some(bd) = split_books {
                        tracing::info!("Opened split Calibre library: db={dir}, books={bd}");
                    } else {
                        tracing::info!("Opened Calibre library at {dir}");
                    }
                    Some(db)
                }
                Err(e) => {
                    tracing::warn!("Could not open Calibre library at {dir}: {e}");
                    None
                }
            }
        });

    let port = args
        .port
        .unwrap_or_else(|| if config.config_port > 0 { config.config_port } else { constants::default_port() });
    let ip = args.ip_address.unwrap_or_else(|| IpAddr::from([0, 0, 0, 0]));
    let addr = SocketAddr::new(ip, port);

    let certfile = args
        .certfile
        .clone()
        .or_else(|| config.config_certfile.as_deref().filter(|s| !s.is_empty()).map(PathBuf::from));
    let keyfile = args
        .keyfile
        .clone()
        .or_else(|| config.config_keyfile.as_deref().filter(|s| !s.is_empty()).map(PathBuf::from));

    let cookie_prefix = std::env::var("COOKIE_PREFIX").unwrap_or_default();
    let state = AppState {
        app_db,
        calibre_db: Arc::new(RwLock::new(calibre_db)),
        config: Arc::new(RwLock::new(config)),
        fernet,
        sessions: SessionManager::new(session_key),
        cookie_name: format!("{cookie_prefix}session"),
        tasks: shelf_services::TaskWorker::new(),
        reconnect_enabled: args.reconnect_enable
            || std::env::var("CALIBRE_RECONNECT").is_ok(),
    };

    let sched_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            interval.tick().await;
            if let Ok((tokens, sessions)) = sched_state.app_db.cleanup_expired() {
                if tokens > 0 || sessions > 0 {
                    tracing::info!("Scheduler cleaned {tokens} expired token(s), {sessions} expired session(s)");
                }
            }
            let hour = chrono::Local::now().hour() as i64;
            let cfg = sched_state.config.read().clone();
            if hour == cfg.schedule_start_time {
                if cfg.schedule_reconnect {
                    if let Some(dir) = cfg.config_calibre_dir.as_deref().filter(|s| !s.is_empty()) {
                        let split_dir = if cfg.config_calibre_split {
                            cfg.config_calibre_split_dir.as_deref().filter(|s| !s.is_empty())
                        } else {
                            None
                        };
                        let reopened = match split_dir {
                            Some(bd) => CalibreDb::open_split(dir, bd),
                            None => CalibreDb::open(dir),
                        };
                        if let Ok(db) = reopened {
                            *sched_state.calibre_db.write() = Some(db);
                            tracing::info!("Scheduled DB reconnect completed");
                        }
                    }
                }
                if cfg.schedule_metadata_backup {
                    if let Some(db) = sched_state.current_calibre_db() {
                        let task_id = sched_state.tasks.enqueue("System", "Scheduled Metadata Backup", "Writing metadata.opf files");
                        let worker = sched_state.tasks.clone();
                        tokio::task::spawn_blocking(move || {
                            worker.mark_running(&task_id, 10);
                            if let Ok((books, _)) = db.query_books_full(&shelf_db::BookFilter { limit: 500, ..Default::default() }) {
                                let mut written = 0usize;
                                for b in &books {
                                    let authors: Vec<String> = b.authors.iter().map(|a| a.name.clone()).collect();
                                    let tags: Vec<String> = b.tags.iter().map(|t| t.name.clone()).collect();
                                    let opf = shelf_services::generate_opf_xml(&shelf_services::OpfMetadata {
                                        uuid: &b.uuid,
                                        title: &b.title,
                                        title_sort: &b.sort,
                                        authors: &authors,
                                        tags: &tags,
                                        series: b.series.as_ref().map(|s| s.name.as_str()),
                                        series_index: b.series_index,
                                        publisher: b.publishers.first().map(|p| p.name.as_str()),
                                        languages: &b.languages,
                                        description: b.comments.as_deref(),
                                        pubdate: &b.pubdate,
                                        rating: b.rating,
                                    });
                                    let dir = db.library_dir().join(&b.path);
                                    if dir.is_dir() && std::fs::write(dir.join("metadata.opf"), opf).is_ok() {
                                        written += 1;
                                    }
                                }
                                worker.mark_finished(&task_id, &format!("Scheduled backup wrote {written} OPF file(s)"));
                            } else {
                                worker.mark_failed(&task_id, "Failed querying library");
                            }
                        });
                    }
                }
                if cfg.schedule_generate_book_covers {
                    if let Some(db) = sched_state.current_calibre_db() {
                        let task_id = sched_state.tasks.enqueue("System", "Scheduled Thumbnails", "Refreshing cover thumbnails");
                        let worker = sched_state.tasks.clone();
                        let cache_root = std::env::temp_dir().join("shelfrs-cache");
                        tokio::task::spawn_blocking(move || {
                            worker.mark_running(&task_id, 10);
                            let mut count = 0usize;
                            if let Ok((books, _)) = db.query_books_full(&shelf_db::BookFilter { limit: 5000, ..Default::default() }) {
                                for b in &books {
                                    if b.has_cover {
                                        let cover = db.library_dir().join(&b.path).join("cover.jpg");
                                        if cover.is_file() {
                                            for res in ["sm", "md", "lg"] {
                                                let _ = shelf_media::thumbnail::get_or_create_thumbnail(&cover, &cache_root, b.id, res);
                                            }
                                            count += 1;
                                        }
                                    }
                                }
                            }
                            worker.mark_finished(&task_id, &format!("Scheduled thumbnails processed {count} book(s)"));
                        });
                    }
                }
            }
        }
    });

    if let (Some(cert), Some(key)) = (certfile, keyfile) {
        shelf_web::serve_tls(state, addr, &cert, &key).await?;
    } else {
        shelf_web::serve(state, addr).await?;
    }
    Ok(())
}
