//! Crash recovery: while a worksheet has unsaved changes, a copy is written
//! every few seconds to `<settings folder>/recovery/<pid>-<tab>.json`. A
//! clean exit, saving or closing the tab removes it. Copies that a running
//! program no longer refreshes (older than [`STALE_AFTER`]) are left over
//! from a crash and are offered for restoring at the next start.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How often running programs refresh their copies.
pub const INTERVAL: Duration = Duration::from_secs(15);
/// Copies not refreshed for this long belong to a program that ended.
pub const STALE_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The recovery file itself.
    pub path: PathBuf,
    /// The worksheet's own file, if it had one.
    pub file: Option<PathBuf>,
    pub text: String,
    /// Seconds since the epoch when the copy was written.
    pub saved: u64,
}

pub fn dir_for(settings_path: &Path) -> PathBuf {
    settings_path.parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("recovery")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn name(pid: u32, tab: u64) -> String {
    format!("{pid}-{tab}.json")
}

/// Write (or refresh) the copy of one worksheet.
pub fn store(dir: &Path, pid: u32, tab: u64, file: Option<&Path>, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let v = json!({ "file": file.map(|f| f.display().to_string()), "text": text, "saved": now_secs() });
    let target = dir.join(name(pid, tab));
    let tmp = target.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&v).unwrap_or_default())?;
    std::fs::rename(tmp, target)
}

/// Remove the copy of one worksheet (saved, closed or discarded).
pub fn remove(dir: &Path, pid: u32, tab: u64) {
    let _ = std::fs::remove_file(dir.join(name(pid, tab)));
}

/// Remove every copy of this program (clean exit).
pub fn remove_all_of(dir: &Path, pid: u32) {
    let prefix = format!("{pid}-");
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Copies left behind by programs that ended without cleaning up.
pub fn orphans(dir: &Path, own_pid: u32) -> Vec<Entry> {
    let own = format!("{own_pid}-");
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if !n.ends_with(".json") || n.starts_with(&own) {
            continue;
        }
        let fresh = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|age| age < STALE_AFTER);
        if fresh {
            continue; // another running copy of the program
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else { continue };
        let Some(text) = v.get("text").and_then(Value::as_str) else { continue };
        out.push(Entry {
            path: e.path(),
            file: v.get("file").and_then(Value::as_str).map(PathBuf::from),
            text: text.to_string(),
            saved: v.get("saved").and_then(Value::as_u64).unwrap_or(0),
        });
    }
    out.sort_by_key(|e| e.saved);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_find_and_remove() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("recovery");
        store(&dir, 111, 1, Some(Path::new("/x/a.cpd")), "a = 1").unwrap();
        store(&dir, 111, 2, None, "b = 2").unwrap();
        store(&dir, 222, 1, None, "mine").unwrap();
        // Fresh copies belong to a running program: not offered yet.
        assert!(orphans(&dir, 222).is_empty());
        // Make the other program's copies old.
        let old = SystemTime::now() - Duration::from_secs(600);
        for n in ["111-1.json", "111-2.json"] {
            let f = std::fs::File::options().write(true).open(dir.join(n)).unwrap();
            f.set_modified(old).unwrap();
        }
        let found = orphans(&dir, 222);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|e| e.file.as_deref() == Some(Path::new("/x/a.cpd")) && e.text == "a = 1"));
        remove_all_of(&dir, 111);
        assert!(orphans(&dir, 222).is_empty());
        remove(&dir, 222, 1);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }
}
