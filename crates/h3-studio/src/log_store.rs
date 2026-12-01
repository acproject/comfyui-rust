//! Persisted task-log store — survives app restarts and replaces the old
//! in-memory 300-line `ws_log` ring buffer.
//!
//! Stored in `~/.h3-studio/logs.json`, separate from `state.json`, so high-
//! volume log churn never risks the persisted project state. Newest entries
//! are at the back; the store is pruned to [`MAX_LOG_ENTRIES`] on append and
//! on load. Each entry carries a stable id so the UI can delete by id even
//! when the view is filtered.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Maximum number of log entries kept on disk / in memory (oldest evicted).
pub const MAX_LOG_ENTRIES: usize = 5000;

/// One persisted log line.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    /// Stable id used for delete-by-id. Includes a millisecond timestamp plus
    /// a per-session sequence number, so ids never collide across restarts.
    pub id: String,
    /// Unix epoch milliseconds — used for ordering and (future) time pruning.
    pub ts: u64,
    /// Full prompt_id for job correlation; `None` for global lines such as
    /// "ws · connected" that don't belong to a specific job.
    pub prompt_id: Option<String>,
    /// Full display text, including the `[short_id]` prefix (rendering unchanged).
    pub line: String,
}

/// Append-only, capped, persisted log store.
#[derive(Debug, Default)]
pub struct LogStore {
    /// Newest entry at the back.
    entries: VecDeque<LogEntry>,
    /// Set whenever entries change; cleared by [`LogStore::take_dirty`] which
    /// the poll loop uses to flush to disk on a 1.5s cadence. Not serialized
    /// (the manual Serialize/Deserialize impls only round-trip `entries`).
    dirty: bool,
    /// Monotonic per-session counter for id generation. Not serialized.
    seq: u64,
}

// Manual impl so `dirty`/`seq` (skipped) reset on load while `entries` round-trips.
impl Serialize for LogStore {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.entries.serialize(s)
    }
}

impl<'de> Deserialize<'de> for LogStore {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let entries = VecDeque::<LogEntry>::deserialize(d)?;
        Ok(LogStore { entries, dirty: false, seq: 0 })
    }
}

impl LogStore {
    /// On-disk path: `~/.h3-studio/logs.json`.
    pub fn log_path() -> PathBuf {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        home.join(".h3-studio").join("logs.json")
    }

    /// Load the persisted store; returns an empty store on any error (missing
    /// file or corrupt JSON) so a bad log file never crashes the app.
    pub fn load() -> Self {
        let mut store = Self::default();
        if let Ok(text) = std::fs::read_to_string(Self::log_path()) {
            if let Ok(entries) = serde_json::from_str::<VecDeque<LogEntry>>(&text) {
                store.entries = entries;
            }
        }
        store.prune();
        store
    }

    /// Overwrite the log file with the current entries (compact JSON).
    pub fn save(&self) {
        let path = Self::log_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(&self.entries) {
            let _ = std::fs::write(&path, text);
        }
    }

    /// Append a line tagged to an optional job. Marks the store dirty.
    pub fn append(&mut self, prompt_id: Option<&str>, line: String) {
        self.seq += 1;
        let ts = now_millis();
        let id = format!("{:016x}-{}", ts, self.seq);
        self.entries.push_back(LogEntry {
            id,
            ts,
            prompt_id: prompt_id.map(|s| s.to_string()),
            line,
        });
        self.prune();
        self.dirty = true;
    }

    /// Remove the entry with the given id. Returns true if something was removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        let removed = self.entries.len() != before;
        if removed {
            self.dirty = true;
        }
        removed
    }

    /// Consume and return the dirty flag, so the poll loop can flush once.
    pub fn take_dirty(&mut self) -> bool {
        let d = self.dirty;
        self.dirty = false;
        d
    }

    /// All entries, oldest first.
    pub fn entries(&self) -> &VecDeque<LogEntry> {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Drop oldest entries until at most [`MAX_LOG_ENTRIES`] remain.
    fn prune(&mut self) {
        while self.entries.len() > MAX_LOG_ENTRIES {
            self.entries.pop_front();
        }
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
