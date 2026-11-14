use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginState {
    #[serde(default)]
    pub auto_tile: Option<bool>,
    #[serde(default)]
    pub tabs: HashMap<String, String>,
}

pub struct StateLock {
    file: File,
}

impl StateLock {
    pub fn acquire(state_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(state_dir).map_err(|e| format!("create state dir: {e}"))?;
        let lock_path = state_dir.join("tilish.lock");
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| format!("open lock file: {e}"))?;
        file.lock().map_err(|e| format!("lock state file: {e}"))?;
        Ok(Self { file })
    }
}

impl Drop for StateLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

pub fn state_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("HERDR_PLUGIN_STATE_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("herdr-tilish");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join(".local/state/herdr-tilish");
        }
    }
    std::env::temp_dir().join("herdr-tilish")
}

pub fn load_state(dir: &Path) -> PluginState {
    let path = dir.join("state.json");
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => PluginState::default(),
    }
}

pub fn save_state(dir: &Path, state: &PluginState) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create state dir: {e}"))?;
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("state.json.{}.{}.tmp", process::id(), seq));
    let final_path = dir.join("state.json");
    let data = serde_json::to_string_pretty(state).map_err(|e| format!("serialize state: {e}"))?;
    fs::write(&tmp, data).map_err(|e| format!("write temp state: {e}"))?;
    fs::rename(&tmp, &final_path).map_err(|e| format!("rename state: {e}"))?;
    Ok(())
}
