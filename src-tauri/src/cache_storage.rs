use crate::config::AppConfig;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager};

const DICTIONARY_DIR: &str = "dictionary";
const TTS_DIR: &str = "tts";
const CACHE_FILE: &str = "minitrans-cache.sqlite";
const DICTIONARY_FILE: &str = "ecdict.db";
static WRITE_TEST_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheLocationSource {
    Custom,
    Portable,
    SystemFallback,
}

#[derive(Clone, Debug)]
pub struct CachePaths {
    pub root: PathBuf,
    pub dictionary_dir: PathBuf,
    pub tts_dir: PathBuf,
    pub source: CacheLocationSource,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStorageInfo {
    pub root: String,
    pub dictionary_dir: String,
    pub tts_dir: String,
    pub source: &'static str,
}

impl From<&CachePaths> for CacheStorageInfo {
    fn from(paths: &CachePaths) -> Self {
        Self {
            root: paths.root.to_string_lossy().into_owned(),
            dictionary_dir: paths.dictionary_dir.to_string_lossy().into_owned(),
            tts_dir: paths.tts_dir.to_string_lossy().into_owned(),
            source: match paths.source {
                CacheLocationSource::Custom => "custom",
                CacheLocationSource::Portable => "portable",
                CacheLocationSource::SystemFallback => "system-fallback",
            },
        }
    }
}

pub fn validate_cache_root(path: &Path) -> Result<(), String> {
    let _guard = WRITE_TEST_LOCK
        .lock()
        .map_err(|_| "缓存目录写入检查暂不可用。".to_string())?;
    fs::create_dir_all(path)
        .map_err(|error| format!("无法创建缓存目录 {}：{error}", path.display()))?;
    let probe = path.join(".write_test");
    let probe = if probe.exists() {
        path.join(format!(".write_test-{}", uuid::Uuid::new_v4().simple()))
    } else {
        probe
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|error| format!("缓存目录不可写 {}：{error}", path.display()))?;
    use std::io::Write;
    if let Err(error) = file.write_all(b"minitrans") {
        drop(file);
        let _ = fs::remove_file(&probe);
        return Err(format!("缓存目录写入测试失败：{error}"));
    }
    drop(file);
    fs::remove_file(&probe).map_err(|error| format!("无法清理缓存目录写入测试文件：{error}"))?;
    Ok(())
}

fn system_paths(app: &AppHandle) -> (PathBuf, PathBuf) {
    let local = app
        .path()
        .app_local_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("MiniTrans"));
    let tts = app
        .path()
        .app_cache_dir()
        .unwrap_or_else(|_| local.join("cache"))
        .join(TTS_DIR);
    (local.join(DICTIONARY_DIR), tts)
}

pub fn resolve_cache_paths(app: &AppHandle, config: &AppConfig) -> CachePaths {
    if let Some(custom) = config
        .custom_cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        let root = PathBuf::from(custom);
        if validate_cache_root(&root).is_ok() {
            return CachePaths {
                dictionary_dir: root.join(DICTIONARY_DIR),
                tts_dir: root.join(TTS_DIR),
                root,
                source: CacheLocationSource::Custom,
            };
        }
    }

    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            let root = parent.join("cache");
            if validate_cache_root(&root).is_ok() {
                return CachePaths {
                    dictionary_dir: root.join(DICTIONARY_DIR),
                    tts_dir: root.join(TTS_DIR),
                    root,
                    source: CacheLocationSource::Portable,
                };
            }
        }
    }

    let (dictionary_dir, tts_dir) = system_paths(app);
    let root = dictionary_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("MiniTrans"));
    CachePaths {
        root,
        dictionary_dir,
        tts_dir,
        source: CacheLocationSource::SystemFallback,
    }
}

pub fn resolve_cache_root(app: &AppHandle, config: &AppConfig) -> PathBuf {
    resolve_cache_paths(app, config).root
}

pub fn migrate_legacy_cache_on_first_portable_launch(
    app: &AppHandle,
    paths: &CachePaths,
) -> Result<(), String> {
    if paths.source != CacheLocationSource::Portable {
        return Ok(());
    }
    let (legacy_dictionary, legacy_tts) = system_paths(app);
    fs::create_dir_all(&paths.dictionary_dir)
        .map_err(|error| format!("无法准备便携词典缓存目录：{error}"))?;

    let old_cache = legacy_dictionary.join(CACHE_FILE);
    let new_cache = paths.dictionary_dir.join(CACHE_FILE);
    if !new_cache.exists() && old_cache.is_file() {
        copy_sqlite_with_sidecars(&old_cache, &new_cache)?;
    }
    let old_dictionary = legacy_dictionary.join(DICTIONARY_FILE);
    let new_dictionary = paths.dictionary_dir.join(DICTIONARY_FILE);
    if !new_dictionary.exists() && old_dictionary.is_file() {
        if let Err(error) = fs::copy(&old_dictionary, &new_dictionary) {
            crate::startup_log(&format!("portable ECDICT migration deferred: {error}"));
        }
    }
    if legacy_tts.is_dir() && paths.tts_dir != legacy_tts {
        copy_directory_atomic(&legacy_tts, &paths.tts_dir)?;
    }
    Ok(())
}

pub fn copy_sqlite_with_sidecars(source: &Path, destination: &Path) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("无法创建缓存数据库目录：{error}"))?;
    }
    fs::copy(source, destination).map_err(|error| format!("复制 AI 缓存数据库失败：{error}"))?;
    for suffix in ["-wal"] {
        let source_sidecar = PathBuf::from(format!("{}{suffix}", source.display()));
        let destination_sidecar = PathBuf::from(format!("{}{suffix}", destination.display()));
        if source_sidecar.is_file() {
            fs::copy(source_sidecar, destination_sidecar)
                .map_err(|error| format!("复制 AI 缓存数据库附属文件失败：{error}"))?;
        }
    }
    Ok(())
}

pub fn copy_directory_atomic(source: &Path, destination: &Path) -> Result<(), String> {
    if source == destination {
        return Ok(());
    }
    if destination.exists() {
        return copy_directory_contents(source, destination)
            .map_err(|error| format!("合并 TTS 缓存失败：{error}"));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| "目标缓存目录无父目录。".to_string())?;
    fs::create_dir_all(parent).map_err(|error| format!("无法准备缓存目录：{error}"))?;
    let staging = parent.join(format!(".tts-migrating-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir(&staging).map_err(|error| format!("无法创建 TTS 迁移目录：{error}"))?;
    let result = copy_directory_contents(source, &staging)
        .and_then(|_| fs::rename(&staging, destination).map_err(|error| error.to_string()));
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result.map_err(|error| format!("复制 TTS 缓存失败：{error}"))
}

fn copy_directory_contents(source: &Path, destination: &Path) -> Result<(), String> {
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = destination.join(entry.file_name());
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            copy_directory_contents(&entry.path(), &target)?;
        } else if kind.is_file() && !target.exists() {
            fs::copy(entry.path(), target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
