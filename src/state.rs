use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

const MAX_FOCUS_HISTORY_PER_TAB: usize = 64;
const MAX_SUPPRESS_WINDOW_MS: u64 = 5_000;

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginState {
    #[serde(default)]
    pub auto_tile: Option<bool>,
    #[serde(default)]
    pub tabs: HashMap<String, String>,
    #[serde(default)]
    pub focus_history: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub suppress_focus_until_ms: Option<u64>,
    #[serde(default)]
    pub staging_tabs: HashMap<String, String>,
}

impl PluginState {
    pub fn is_focus_suppressed(&self, now_ms: u64) -> bool {
        self.suppress_focus_until_ms
            .is_some_and(|until| now_ms < until && until - now_ms <= MAX_SUPPRESS_WINDOW_MS)
    }

    pub fn suppress_focus_for(&mut self, duration_ms: u64) {
        let until = now_unix_ms().saturating_add(duration_ms);
        let next = self
            .suppress_focus_until_ms
            .map_or(until, |cur| cur.max(until));
        self.suppress_focus_until_ms = Some(next);
    }

    /// Record `pane_id` as the most recently focused pane in `tab_id`.
    /// Returns `true` if the stored history changed.
    pub fn record_focus(&mut self, tab_id: &str, pane_id: &str) -> bool {
        let history = self.focus_history.entry(tab_id.to_string()).or_default();
        if history.last().map(String::as_str) == Some(pane_id) {
            return false;
        }
        history.retain(|id| id != pane_id);
        history.push(pane_id.to_string());
        if history.len() > MAX_FOCUS_HISTORY_PER_TAB {
            let excess = history.len() - MAX_FOCUS_HISTORY_PER_TAB;
            history.drain(..excess);
        }
        true
    }

    /// Remove `pane_id` from `tab_id`'s focus history.
    /// Returns `true` if the stored history changed.
    pub fn remove_pane_from_history(&mut self, tab_id: &str, pane_id: &str) -> bool {
        let Some(history) = self.focus_history.get_mut(tab_id) else {
            return false;
        };
        let prev_len = history.len();
        history.retain(|id| id != pane_id);
        let changed = history.len() != prev_len;
        if history.is_empty() {
            self.focus_history.remove(tab_id);
        }
        changed
    }

    /// Retain only pane IDs that still exist in `live_pane_ids` for `tab_id`.
    /// Returns `true` if the stored history changed.
    pub fn prune_tab_history(&mut self, tab_id: &str, live_pane_ids: &[String]) -> bool {
        let Some(history) = self.focus_history.get_mut(tab_id) else {
            return false;
        };
        let prev_len = history.len();
        history.retain(|id| live_pane_ids.iter().any(|live| live == id));
        let changed = history.len() != prev_len;
        if history.is_empty() {
            self.focus_history.remove(tab_id);
        }
        changed
    }

    /// Return the most recently focused pane in `tab_id` that is still in `live_pane_ids`.
    pub fn last_focused_pane(&self, tab_id: &str, live_pane_ids: &[String]) -> Option<String> {
        let history = self.focus_history.get(tab_id)?;
        history
            .iter()
            .rev()
            .find(|id| live_pane_ids.iter().any(|live| live == *id))
            .cloned()
    }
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
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.is_empty() {
                return PathBuf::from(local).join("herdr-tilish");
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("herdr-tilish");
            }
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
    if let Err(e) = fs::rename(&tmp, &final_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename state: {e}"));
    }
    Ok(())
}
