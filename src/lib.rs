use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "avi", "mov", "webm", "m4v"];

pub const CREATE_TABLE: &str = r#"
CREATE TABLE IF NOT EXISTS catalog_entries (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  station TEXT NOT NULL,
  path TEXT NOT NULL,
  title TEXT NOT NULL,
  duration REAL NOT NULL,
  tag TEXT NOT NULL,
  count INTEGER DEFAULT 0,
  hints TEXT,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  realpath TEXT,
  content_type TEXT DEFAULT 'feature',
  media_type TEXT DEFAULT 'video',
  UNIQUE(station, tag, path)
)
"#;

#[derive(Debug, Deserialize, Clone)]
#[allow(dead_code)]
pub struct StationConf {
    pub network_name: String,
    pub channel_number: Option<FlexNum>,
    pub content_dir: Option<String>,
    pub commercial_dir: Option<String>,
    pub bump_dir: Option<String>,
    pub commercial_free: Option<bool>,
    pub random_tags: Option<FlexBool>,
    pub day_templates: Option<HashMap<String, HashMap<String, DayEntry>>>,
    pub monday: Option<DayValue>,
    pub tuesday: Option<DayValue>,
    pub wednesday: Option<DayValue>,
    pub thursday: Option<DayValue>,
    pub friday: Option<DayValue>,
    pub saturday: Option<DayValue>,
    pub sunday: Option<DayValue>,
    pub date_overrides: Option<HashMap<String, HashMap<String, DayEntry>>>,
    #[serde(flatten)]
    pub _extra: HashMap<String, Value>,
}

#[derive(Debug, Deserialize, Clone)]
#[allow(dead_code)]
pub struct StationFile {
    pub station_conf: StationConf,
    #[serde(flatten)]
    pub _extra: HashMap<String, Value>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum FlexNum {
    Num(f64),
    Str(String),
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
#[allow(dead_code)]
pub enum FlexBool {
    Str(String),
    Bool(bool),
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
#[allow(dead_code)]
pub enum DayValue {
    Template(String),
    Object(DayObject),
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
#[allow(dead_code)]
pub enum DayEntry {
    Str(String),
    Object(DayObject),
}

#[derive(Debug, Deserialize, Clone)]
#[allow(dead_code)]
pub struct DayObject {
    pub tags: Option<TagsValue>,
    #[serde(flatten)]
    pub _extra: HashMap<String, Value>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
#[allow(dead_code)]
pub enum TagsValue {
    Str(String),
    Arr(Vec<String>),
}

impl StationConf {
    pub fn channel_number_f64(&self) -> f64 {
        match &self.channel_number {
            Some(FlexNum::Num(n)) => *n,
            Some(FlexNum::Str(s)) => s.parse::<f64>().unwrap_or(0.0),
            None => f64::INFINITY,
        }
    }

    pub fn content_dir_basename(&self) -> String {
        match &self.content_dir {
            Some(d) => {
                let norm = d.replace('\\', "/");
                norm.split('/')
                    .last()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("content")
                    .to_string()
            }
            None => "content".to_string(),
        }
    }

    pub fn is_commercial_free(&self) -> bool {
        self.commercial_free.unwrap_or(false)
    }
}

impl TagsValue {
    pub fn as_strings(&self) -> Vec<String> {
        match self {
            TagsValue::Str(s) => vec![s.clone()],
            TagsValue::Arr(v) => v.clone(),
        }
    }
}

pub fn load_configs(config_dir: &Path) -> Result<Vec<StationConf>, String> {
    let mut entries: Vec<_> = match fs::read_dir(config_dir) {
        Ok(e) => e.filter_map(|x| x.ok()).collect(),
        Err(e) => return Err(format!("cannot read config dir {config_dir:?}: {e}")),
    };
    entries.sort_by_key(|e| e.file_name());

    let mut stations = Vec::new();
    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(OsStr::to_str) != Some("json") {
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("skipping {}: {e}", path.display());
                continue;
            }
        };
        match serde_json::from_str::<StationFile>(&text) {
            Ok(file) => stations.push(file.station_conf),
            Err(e) => eprintln!("skipping {}: {e}", path.display()),
        }
    }

    stations.sort_by(|a, b| {
        a.channel_number_f64()
            .partial_cmp(&b.channel_number_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(stations)
}

pub fn collect_tags(conf: &StationConf) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();

    if let Some(templates) = &conf.day_templates {
        for (_tmpl, days) in templates {
            for (_day, entry) in days {
                if let DayEntry::Object(obj) = entry {
                    if let Some(tv) = &obj.tags {
                        tags.extend(tv.as_strings());
                    }
                }
            }
        }
    }

    for day in [
        &conf.monday,
        &conf.tuesday,
        &conf.wednesday,
        &conf.thursday,
        &conf.friday,
        &conf.saturday,
        &conf.sunday,
    ] {
        if let Some(DayValue::Object(obj)) = day {
            if let Some(tv) = &obj.tags {
                tags.extend(tv.as_strings());
            }
        }
    }

    if let Some(overrides) = &conf.date_overrides {
        for (_date, days) in overrides {
            for (_day, entry) in days {
                if let DayEntry::Object(obj) = entry {
                    if let Some(tv) = &obj.tags {
                        tags.extend(tv.as_strings());
                    }
                }
            }
        }
    }

    if let Some(bd) = &conf.bump_dir {
        tags.push(bd.clone());
    }
    if let Some(cd) = &conf.commercial_dir {
        tags.push(cd.clone());
    }

    tags.sort();
    tags.dedup();
    tags
}

#[derive(Default)]
pub struct ScanStats {
    pub files_found: usize,
    pub rows_inserted: usize,
    pub probe_failures: usize,
}

pub fn scan_tag_folder(
    conn: &rusqlite::Connection,
    station: &str,
    catalog_root: &Path,
    content_dir_basename: &str,
    tag: &str,
    commercial_free: bool,
    commercial_dir: &Option<String>,
    bump_dir: &Option<String>,
    stats: &mut ScanStats,
) -> std::io::Result<()> {
    let folder = catalog_root.join(content_dir_basename).join(tag);
    let mut visited: HashSet<PathBuf> = HashSet::new();
    walk_dir(&folder, &mut visited, &mut |path| {
        process_file(
            conn,
            station,
            catalog_root,
            tag,
            commercial_free,
            commercial_dir,
            bump_dir,
            path,
            stats,
        );
    })?;
    Ok(())
}

fn walk_dir(dir: &Path, visited: &mut HashSet<PathBuf>, cb: &mut dyn FnMut(&Path)) -> std::io::Result<()> {
    let canon = match dir.canonicalize() {
        Ok(c) => c,
        Err(_) => return Ok(()),
    };
    if !visited.insert(canon) {
        return Ok(());
    }

    let mut entries: Vec<_> = match fs::read_dir(dir) {
        Ok(e) => e.filter_map(|x| x.ok()).collect(),
        Err(_) => return Ok(()),
    };
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let metadata = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if metadata.is_dir() {
            walk_dir(&path, visited, cb)?;
        } else if metadata.is_file() {
            if is_video(&path) {
                cb(&path);
            }
        }
    }
    Ok(())
}

fn is_video(path: &Path) -> bool {
    match path.extension().and_then(OsStr::to_str) {
        Some(ext) => VIDEO_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)),
        None => false,
    }
}

fn process_file(
    conn: &rusqlite::Connection,
    station: &str,
    catalog_root: &Path,
    tag: &str,
    commercial_free: bool,
    commercial_dir: &Option<String>,
    bump_dir: &Option<String>,
    path: &Path,
    stats: &mut ScanStats,
) {
    stats.files_found += 1;
    let (duration, hints) = probe_duration(path);
    if hints.is_some() {
        stats.probe_failures += 1;
    }

    let rel = path
        .strip_prefix(catalog_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let title = path
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or("")
        .to_string();
    let realpath = realpath_if_symlinked(path);
    let content_type = if bump_dir.as_deref() == Some(tag) {
        "bump"
    } else if !commercial_free && commercial_dir.as_deref() == Some(tag) {
        "commercial"
    } else {
        "feature"
    };

    let changed = conn
        .execute(
            "INSERT OR IGNORE INTO catalog_entries (station, path, title, duration, tag, count, hints, realpath, content_type, media_type) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                station,
                rel,
                title,
                duration,
                tag,
                0_i64,
                hints,
                realpath,
                content_type,
                "video"
            ],
        )
        .unwrap_or(0);
    if changed > 0 {
        stats.rows_inserted += 1;
    }
}

fn probe_duration(path: &Path) -> (f64, Option<String>) {
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output();

    let output = match output {
        Ok(o) => o,
        Err(e) => return (0.0, Some(format!("ffprobe spawn error: {e}"))),
    };

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return (
            0.0,
            Some(if err.is_empty() {
                "ffprobe failed".into()
            } else {
                err
            }),
        );
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match text.parse::<f64>() {
        Ok(d) => (d, None),
        Err(e) => (0.0, Some(format!("parse error: {e}"))),
    }
}

fn realpath_if_symlinked(path: &Path) -> Option<String> {
    let mut cur = path.to_path_buf();
    loop {
        if let Ok(m) = fs::symlink_metadata(&cur) {
            if m.file_type().is_symlink() {
                return fs::canonicalize(path)
                    .ok()
                    .and_then(|c| c.to_str().map(|s| s.to_string()));
            }
        }
        match cur.parent() {
            Some(p) => cur = p.to_path_buf(),
            None => break,
        }
    }
    None
}
