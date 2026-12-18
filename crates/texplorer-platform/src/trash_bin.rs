//! Cross-platform Trash / Recycle Bin inspection, item restoration, and permanent purging
//! powered by `trash::os_limited` (Windows Recycle Bin & Linux Freedesktop Trash).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Lightweight display entry representing one item currently in the OS Trash / Recycle Bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashEntry {
    /// Platform-specific opaque identifier used to target exact items for restore/purge.
    pub id: String,
    pub name: String,
    pub original_parent: PathBuf,
    pub original_path: PathBuf,
    /// Deletion timestamp (Unix seconds).
    pub deleted_secs: i64,
}

/// Tracks one trashed item's OS Trash identifier alongside its original location for `Ctrl+Z` Undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedItem {
    pub trash_id: String,
    pub original_path: PathBuf,
}

fn normalize_trash_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    #[cfg(target_os = "windows")]
    {
        let mut s = stripped.replace('/', "\\");
        while s.len() > 3 && s.ends_with('\\') {
            s.pop();
        }
        s.to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut s = stripped.to_string();
        while s.len() > 1 && s.ends_with('/') {
            s.pop();
        }
        s
    }
}

fn select_newly_trashed_items(
    paths: &[PathBuf],
    before_ids: &HashSet<String>,
    after_entries: &[TrashEntry],
) -> Vec<TrashedItem> {
    let mut wanted: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for p in paths {
        wanted
            .entry(normalize_trash_path_key(p))
            .or_default()
            .push(p.clone());
    }
    let mut records = Vec::new();
    for entry in after_entries {
        if before_ids.contains(&entry.id) {
            continue;
        }
        let key = normalize_trash_path_key(&entry.original_path);
        if let Some(bucket) = wanted.get_mut(&key)
            && let Some(orig) = bucket.pop()
        {
            records.push(TrashedItem {
                trash_id: entry.id.clone(),
                original_path: orig,
            });
            if bucket.is_empty() {
                wanted.remove(&key);
            }
            if wanted.is_empty() {
                break;
            }
        }
    }
    records
}

/// Moves `paths` to the OS Trash / Recycle Bin and captures the newly created Trash identifiers
/// so the operation can be undone cleanly via `restore_trash_items`.
pub fn move_to_trash_tracked(paths: &[PathBuf]) -> Result<Vec<TrashedItem>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let target_keys: HashSet<String> = paths.iter().map(|p| normalize_trash_path_key(p)).collect();
    let before_ids: HashSet<String> = list_trash_items()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| target_keys.contains(&normalize_trash_path_key(&e.original_path)))
        .map(|e| e.id)
        .collect();

    crate::move_to_trash(paths)?;

    let after = list_trash_items().unwrap_or_default();
    Ok(select_newly_trashed_items(paths, &before_ids, &after))
}

/// Lists all items currently in the OS Trash / Recycle Bin, newest first.
pub fn list_trash_items() -> Result<Vec<TrashEntry>, String> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let items = trash::os_limited::list()
            .map_err(|e| format!("Failed listing Trash items: {e}"))?;
        let mut out: Vec<TrashEntry> = items
            .into_iter()
            .map(|item| {
                let original_path = item.original_path();
                TrashEntry {
                    id: item.id.to_string_lossy().into_owned(),
                    name: item.name.to_string_lossy().into_owned(),
                    original_parent: item.original_parent,
                    original_path,
                    deleted_secs: item.time_deleted,
                }
            })
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.deleted_secs));
        Ok(out)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("Listing Trash items is not supported on this platform.".to_string())
    }
}

/// Restores matching Trash entries by their `id` back to their original locations.
pub fn restore_trash_items(ids: &[String]) -> Result<usize, String> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        if ids.is_empty() {
            return Ok(0);
        }
        let items = trash::os_limited::list()
            .map_err(|e| format!("Failed reading Trash for restore: {e}"))?;
        let matched: Vec<_> = items
            .into_iter()
            .filter(|it| {
                let id_str = it.id.to_string_lossy();
                ids.iter().any(|wanted| wanted == id_str.as_ref())
            })
            .collect();
        let count = matched.len();
        if count == 0 {
            return Ok(0);
        }
        trash::os_limited::restore_all(matched)
            .map_err(|e| format!("Failed restoring Trash item(s): {e}"))?;
        Ok(count)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = ids;
        Err("Restoring Trash items is not supported on this platform.".to_string())
    }
}

/// Restores all items currently in the OS Trash / Recycle Bin.
pub fn restore_all_trash_items() -> Result<usize, String> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let items = trash::os_limited::list()
            .map_err(|e| format!("Failed reading Trash for restore: {e}"))?;
        let count = items.len();
        if count == 0 {
            return Ok(0);
        }
        trash::os_limited::restore_all(items)
            .map_err(|e| format!("Failed restoring Trash items: {e}"))?;
        Ok(count)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("Restoring Trash items is not supported on this platform.".to_string())
    }
}

/// Permanently deletes matching Trash entries by their `id`.
pub fn purge_trash_items(ids: &[String]) -> Result<usize, String> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        if ids.is_empty() {
            return Ok(0);
        }
        let items = trash::os_limited::list()
            .map_err(|e| format!("Failed reading Trash for purge: {e}"))?;
        let matched: Vec<_> = items
            .into_iter()
            .filter(|it| {
                let id_str = it.id.to_string_lossy();
                ids.iter().any(|wanted| wanted == id_str.as_ref())
            })
            .collect();
        let count = matched.len();
        if count == 0 {
            return Ok(0);
        }
        trash::os_limited::purge_all(matched)
            .map_err(|e| format!("Failed purging Trash item(s): {e}"))?;
        Ok(count)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = ids;
        Err("Purging Trash items is not supported on this platform.".to_string())
    }
}

/// Permanently empties all items from the OS Trash / Recycle Bin.
pub fn empty_trash() -> Result<usize, String> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let items = trash::os_limited::list()
            .map_err(|e| format!("Failed reading Trash: {e}"))?;
        let count = items.len();
        if count == 0 {
            return Ok(0);
        }
        trash::os_limited::purge_all(items)
            .map_err(|e| format!("Failed emptying Trash: {e}"))?;
        Ok(count)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("Emptying Trash is not supported on this platform.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_newly_trashed_items_and_ignores_older_duplicates() {
        let dir = PathBuf::from(if cfg!(target_os = "windows") {
            r"C:\Temp\Demo"
        } else {
            "/tmp/demo"
        });
        let a = dir.join("report.txt");
        let b = dir.join("photo.png");

        let mut before_ids = HashSet::new();
        before_ids.insert("old-trash-id-1".to_string());

        let after_entries = vec![
            TrashEntry {
                id: "new-trash-id-b".into(),
                name: "photo.png".into(),
                original_parent: dir.clone(),
                original_path: b.clone(),
                deleted_secs: 200,
            },
            TrashEntry {
                id: "new-trash-id-a".into(),
                name: "report.txt".into(),
                original_parent: dir.clone(),
                original_path: a.clone(),
                deleted_secs: 200,
            },
            TrashEntry {
                id: "old-trash-id-1".into(),
                name: "report.txt".into(),
                original_parent: dir.clone(),
                original_path: a.clone(),
                deleted_secs: 100,
            },
        ];

        let matched = select_newly_trashed_items(&[a.clone(), b.clone()], &before_ids, &after_entries);
        assert_eq!(matched.len(), 2);
        assert!(matched.iter().any(|r| r.trash_id == "new-trash-id-a" && r.original_path == a));
        assert!(matched.iter().any(|r| r.trash_id == "new-trash-id-b" && r.original_path == b));
        assert!(!matched.iter().any(|r| r.trash_id == "old-trash-id-1"));
    }
}
