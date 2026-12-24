use junkyardtv::{collect_tags, load_configs, scan_tag_folder, StationConf, ScanStats};
use rusqlite;
use std::env;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut config_dir = PathBuf::from("config");
    let mut catalog_root = PathBuf::from(".");
    let mut station_filter: Option<String> = None;
    let mut force = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--config-dir" => {
                config_dir = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
                i += 2;
            }
            "--catalog-root" => {
                catalog_root = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
                i += 2;
            }
            "--station" => {
                station_filter = args.get(i + 1).cloned();
                i += 2;
            }
            "--force" => {
                force = true;
                i += 1;
            }
            _ => {
                eprintln!("unknown argument: {}", args[i]);
                i += 1;
            }
        }
    }

    let stations = match load_configs(&config_dir) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    let stations: Vec<StationConf> = stations
        .into_iter()
        .filter(|s| {
            station_filter.as_deref().is_none()
                || station_filter.as_deref() == Some(s.network_name.as_str())
        })
        .collect();

    if stations.is_empty() {
        eprintln!("no stations matched");
        std::process::exit(1);
    }

    let db_path = catalog_root.join("junkyardtv.db");
    let conn = rusqlite::Connection::open(&db_path).expect("failed to open catalog database");
    conn.execute_batch(junkyardtv::CREATE_TABLE)
        .expect("failed to create catalog table");

    let mut total_stations = 0usize;
    let mut total_tags_checked = 0usize;
    let mut total_tags_missing = 0usize;
    let mut total_files_found = 0usize;
    let mut total_rows_inserted = 0usize;
    let mut total_probe_failures = 0usize;

    for conf in &stations {
        let mut stats = ScanStats::default();
        let content_dir_basename = conf.content_dir_basename();

        if force {
            let _ = conn.execute(
                "DELETE FROM catalog_entries WHERE station = ?1",
                rusqlite::params![conf.network_name],
            );
        }

        let tags = collect_tags(conf);

        // bump_dir is required: must be configured and its folder must exist
        let bump_dir = match &conf.bump_dir {
            Some(b) => b,
            None => {
                eprintln!(
                    "error: station {}: bump_dir is required but not configured",
                    conf.network_name
                );
                std::process::exit(1);
            }
        };
        let bump_folder = catalog_root.join(&content_dir_basename).join(bump_dir);
        if !bump_folder.exists() {
            eprintln!(
                "error: station {} bump_dir {}: folder not found: {}",
                conf.network_name,
                bump_dir,
                bump_folder.display()
            );
            std::process::exit(1);
        }

        let mut tags_missing = 0usize;

        for tag in &tags {
            let folder = catalog_root.join(&content_dir_basename).join(tag);
            if !folder.exists() {
                eprintln!(
                    "error: station {} tag {}: folder not found: {}",
                    conf.network_name,
                    tag,
                    folder.display()
                );
                tags_missing += 1;
                continue;
            }
            let _ = scan_tag_folder(
                &conn,
                &conf.network_name,
                &catalog_root,
                &content_dir_basename,
                tag,
                conf.is_commercial_free(),
                &conf.commercial_dir,
                &conf.bump_dir,
                &mut stats,
            );
        }

        total_stations += 1;
        total_tags_checked += tags.len();
        total_tags_missing += tags_missing;
        total_files_found += stats.files_found;
        total_rows_inserted += stats.rows_inserted;
        total_probe_failures += stats.probe_failures;

        println!(
            "station {}: tags checked {}, tags missing {}, files found {}, rows inserted {}, probe failures {}",
            conf.network_name,
            tags.len(),
            tags_missing,
            stats.files_found,
            stats.rows_inserted,
            stats.probe_failures
        );
    }

    println!(
        "total: stations {}: tags checked {}, tags missing {}, files found {}, rows inserted {}, probe failures {}",
        total_stations,
        total_tags_checked,
        total_tags_missing,
        total_files_found,
        total_rows_inserted,
        total_probe_failures
    );
}
