use chrono::{Local, Timelike};
use std::time::Duration;

use crate::state::AppState;

/// Spawn a lightweight background scheduler mirroring `cps/schedule.py` & `background_scheduler.py`.
/// Runs at most once per local day when the current hour falls inside
/// `[schedule_start_time, schedule_start_time + schedule_duration)`.
pub fn spawn_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut last_run_day: Option<String> = None;
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        // Skip the immediate startup tick so we don't thrash disk at boot.
        ticker.tick().await;

        loop {
            ticker.tick().await;
            let cfg = state.config.read().clone();
            let any_enabled = cfg.schedule_metadata_backup
                || cfg.schedule_generate_book_covers
                || cfg.schedule_generate_series_covers
                || cfg.schedule_reconnect;
            if !any_enabled {
                continue;
            }

            let now = Local::now();
            let hour = now.hour() as i64;
            let start = cfg.schedule_start_time.clamp(0, 23);
            let dur = cfg.schedule_duration.clamp(1, 24);
            let end = start + dur;
            let in_window = (hour >= start && hour < end)
                || (end > 24 && hour < (end - 24));
            if !in_window {
                continue;
            }

            let day_key = now.format("%Y-%m-%d").to_string();
            if last_run_day.as_deref() == Some(day_key.as_str()) {
                continue;
            }
            last_run_day = Some(day_key);

            if cfg.schedule_reconnect {
                if let Some(dir) = cfg.config_calibre_dir.as_deref() {
                    let meta_path = std::path::Path::new(dir).join("metadata.db");
                    if meta_path.is_file() {
                        let task_id = state
                            .tasks
                            .enqueue("scheduler", "Reconnect DB", "Scheduled Calibre DB reconnect");
                        if let Ok(reopened) = shelf_db::CalibreDb::open(dir) {
                            *state.calibre_db.write() = Some(reopened);
                            state.tasks.mark_finished(&task_id, "Reconnected metadata.db");
                        } else {
                            state.tasks.mark_failed(&task_id, "Failed reopening metadata.db");
                        }
                    }
                }
            }

            if cfg.schedule_metadata_backup {
                if let Some(db) = state.current_calibre_db() {
                    let task_id = state
                        .tasks
                        .enqueue("scheduler", "Metadata Backup", "Scheduled metadata.opf backup");
                    let worker = state.tasks.clone();
                    tokio::task::spawn_blocking(move || {
                        worker.mark_running(&task_id, 10);
                        let filter = shelf_db::BookFilter {
                            limit: 500,
                            ..Default::default()
                        };
                        let Ok((books, _)) = db.query_books_full(&filter) else {
                            worker.mark_failed(&task_id, "Failed querying library");
                            return;
                        };
                        let mut written = 0usize;
                        for b in &books {
                            crate::editbooks::write_metadata_opf(&db, b.id);
                            written += 1;
                        }
                        worker.mark_finished(
                            &task_id,
                            &format!("Backed up {written} metadata.opf file(s)"),
                        );
                    });
                }
            }

            if cfg.schedule_generate_book_covers {
                if let Some(db) = state.current_calibre_db() {
                    let task_id = state
                        .tasks
                        .enqueue("scheduler", "Thumbnails", "Scheduled cover thumbnail generation");
                    let worker = state.tasks.clone();
                    let cache_root = shelf_core::constants::cache_dir();
                    tokio::task::spawn_blocking(move || {
                        worker.mark_running(&task_id, 10);
                        let filter = shelf_db::BookFilter {
                            limit: 500,
                            ..Default::default()
                        };
                        let Ok((books, _)) = db.query_books_full(&filter) else {
                            worker.mark_failed(&task_id, "Failed querying library");
                            return;
                        };
                        let mut generated = 0usize;
                        for b in &books {
                            if let Ok(Some(cover)) = db.resolve_cover_file(b.id) {
                                let out = shelf_media::thumbnail::get_or_create_thumbnail(
                                    &cover,
                                    &cache_root,
                                    b.id,
                                    "medium",
                                );
                                if out != cover {
                                    generated += 1;
                                }
                            }
                        }
                        worker.mark_finished(
                            &task_id,
                            &format!("Warmed {generated} book cover thumbnail(s)"),
                        );
                    });
                }
            }
        }
    });
}
