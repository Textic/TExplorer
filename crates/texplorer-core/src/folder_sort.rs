use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::entry::SortSpec;
use crate::location::Location;
use crate::settings::AppSettings;

const FOLDER_SORT_SCHEMA_VERSION: u32 = 1;
const MAX_SAVED_FOLDER_SORTS: usize = 512;

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn default_version() -> u32 {
    FOLDER_SORT_SCHEMA_VERSION
}

/// Normalizes a filesystem path into a canonical lookup string for per-folder sort persistence.
fn normalize_local_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(target_os = "windows")]
    {
        let mut s = raw.replace('/', "\\");
        // Strip trailing backslashes except for drive roots like `C:\` and UNC roots `\\server\share`.
        while s.len() > 3 && s.ends_with('\\') && !s.starts_with(r"\\") {
            s.pop();
        }
        if s.starts_with(r"\\") {
            while s.ends_with('\\') && s.len() > 2 {
                s.pop();
            }
        }
        s.to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut s = raw.into_owned();
        while s.len() > 1 && s.ends_with('/') {
            s.pop();
        }
        s
    }
}

/// Returns the canonical persistence key for a folder `Location`, or `None` for ephemeral/special
/// locations (`Home`, `DiskAnalyzer`, `Trash`, `Search`) that should not store per-folder sort overrides.
pub fn location_sort_key(loc: &Location) -> Option<String> {
    match loc {
        Location::Local(path) => {
            let key = normalize_local_path_key(path);
            if key.is_empty() {
                None
            } else {
                Some(format!("local:{key}"))
            }
        }
        Location::Remote {
            connection_id,
            remote_path,
            ..
        } => {
            let trimmed = remote_path.trim().trim_end_matches('/');
            let norm = if trimmed.is_empty() { "/" } else { trimmed };
            Some(format!("remote:{connection_id}:{norm}"))
        }
        Location::Archive {
            archive_path,
            inner_path,
        } => {
            let arch = normalize_local_path_key(archive_path);
            let inner = inner_path.trim().trim_matches('/');
            Some(format!("archive:{arch}:{inner}"))
        }
        Location::Home | Location::DiskAnalyzer | Location::Trash | Location::Search { .. } => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSortEntry {
    pub sort: SortSpec,
    #[serde(default)]
    pub last_used_ms: u64,
}

/// Persistent per-folder sort overrides stored at `<config_dir>/folder_sorts.json`.
///
/// Only folders whose sort differs from [`SortSpec::default()`] are stored, keeping the file
/// small and automatically capped to the 512 most recently used folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSortStore {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub folders: BTreeMap<String, FolderSortEntry>,
}

impl Default for FolderSortStore {
    fn default() -> Self {
        Self {
            version: FOLDER_SORT_SCHEMA_VERSION,
            folders: BTreeMap::new(),
        }
    }
}

impl FolderSortStore {
    /// Returns `<config_dir>/folder_sorts.json`.
    pub fn store_path() -> PathBuf {
        AppSettings::config_dir().join("folder_sorts.json")
    }

    /// Loads saved per-folder sorts from disk, returning an empty store if missing or invalid.
    pub fn load() -> Self {
        Self::load_from(&Self::store_path())
    }

    /// Loads saved per-folder sorts from a specific path (useful for tests).
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut parsed: Self = serde_json::from_str(&raw).unwrap_or_default();
        parsed.version = FOLDER_SORT_SCHEMA_VERSION;
        parsed.enforce_limit();
        parsed
    }

    /// Persists the store atomically to `<config_dir>/folder_sorts.json`.
    pub fn save(&self) -> Result<(), String> {
        self.save_to(&Self::store_path())
    }

    /// Persists the store atomically to a specific path (useful for tests).
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating folder sort directory: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing folder sorts: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &body)
            .map_err(|e| format!("Failed writing folder sorts temp file: {e}"))?;
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(path);
            if let Err(err) = std::fs::rename(&tmp, path) {
                let _ = std::fs::remove_file(&tmp);
                std::fs::write(path, &body)
                    .map_err(|e| format!("Failed saving folder sorts ({err}): {e}"))?;
            }
        }
        Ok(())
    }

    /// Returns the saved [`SortSpec`] for `loc`, if customized.
    pub fn get(&self, loc: &Location) -> Option<SortSpec> {
        let key = location_sort_key(loc)?;
        self.folders.get(&key).map(|e| e.sort)
    }

    /// Resolves the effective [`SortSpec`] for `loc` (saved override or [`SortSpec::default()`]).
    pub fn resolve(&self, loc: &Location) -> SortSpec {
        self.get(loc).unwrap_or_default()
    }

    /// Returns `true` when `loc` has a custom non-default sort saved.
    pub fn has_override(&self, loc: &Location) -> bool {
        self.get(loc).is_some()
    }

    /// Records a sort order for `loc`. Setting [`SortSpec::default()`] removes any override
    /// so the folder cleanly reverts to default sorting. Returns `true` if the store changed.
    pub fn set(&mut self, loc: &Location, sort: SortSpec) -> bool {
        let Some(key) = location_sort_key(loc) else {
            return false;
        };
        if sort == SortSpec::default() {
            return self.folders.remove(&key).is_some();
        }
        let now = now_epoch_ms();
        let changed = self
            .folders
            .get(&key)
            .is_none_or(|existing| existing.sort != sort);
        self.folders.insert(
            key,
            FolderSortEntry {
                sort,
                last_used_ms: now,
            },
        );
        self.enforce_limit();
        changed
    }

    /// Removes the saved sort override for `loc`, returning `true` if one existed.
    pub fn reset(&mut self, loc: &Location) -> bool {
        let Some(key) = location_sort_key(loc) else {
            return false;
        };
        self.folders.remove(&key).is_some()
    }

    /// Clears all saved per-folder sort overrides, returning `true` if any were removed.
    pub fn clear(&mut self) -> bool {
        if self.folders.is_empty() {
            return false;
        }
        self.folders.clear();
        true
    }

    /// Number of folders with custom saved sort orders.
    pub fn len(&self) -> usize {
        self.folders.len()
    }

    /// Returns `true` when no custom folder sorts are stored.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    fn enforce_limit(&mut self) {
        if self.folders.len() <= MAX_SAVED_FOLDER_SORTS {
            return;
        }
        let mut by_age: Vec<(u64, String)> = self
            .folders
            .iter()
            .map(|(k, v)| (v.last_used_ms, k.clone()))
            .collect();
        by_age.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let to_remove = self.folders.len().saturating_sub(MAX_SAVED_FOLDER_SORTS);
        for (_, key) in by_age.into_iter().take(to_remove) {
            self.folders.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::SortColumn;
    use uuid::Uuid;

    #[test]
    fn stores_and_resolves_per_folder_sort() {
        let mut store = FolderSortStore::default();
        let downloads = Location::local(if cfg!(target_os = "windows") {
            r"C:\Users\Dev\Downloads"
        } else {
            "/home/dev/Downloads"
        });
        let docs = Location::local(if cfg!(target_os = "windows") {
            r"C:\Users\Dev\Documents"
        } else {
            "/home/dev/Documents"
        });

        let by_date_desc = SortSpec {
            column: SortColumn::Modified,
            descending: true,
            folders_first: true,
        };
        assert!(store.set(&downloads, by_date_desc));
        assert_eq!(store.resolve(&downloads), by_date_desc);
        assert_eq!(store.resolve(&docs), SortSpec::default());
        assert!(store.has_override(&downloads));
        assert!(!store.has_override(&docs));
        assert_eq!(store.len(), 1);

        // Resetting back to default removes the override cleanly.
        assert!(store.set(&downloads, SortSpec::default()));
        assert!(!store.has_override(&downloads));
        assert!(store.is_empty());
    }

    #[test]
    fn special_locations_do_not_persist_overrides() {
        let mut store = FolderSortStore::default();
        let spec = SortSpec {
            column: SortColumn::Size,
            descending: true,
            folders_first: false,
        };
        assert!(!store.set(&Location::Home, spec));
        assert!(!store.set(&Location::Trash, spec));
        assert!(!store.set(&Location::DiskAnalyzer, spec));
        assert!(store.is_empty());
    }

    #[test]
    fn normalizes_trailing_separators_and_remote_paths() {
        let a = Location::local(if cfg!(target_os = "windows") {
            r"C:\Temp\Photos\"
        } else {
            "/tmp/photos/"
        });
        let b = Location::local(if cfg!(target_os = "windows") {
            r"c:\temp\photos"
        } else {
            "/tmp/photos"
        });
        assert_eq!(location_sort_key(&a), location_sort_key(&b));

        let cid = Uuid::new_v4();
        let r1 = Location::remote(
            cid,
            "NAS",
            crate::network::NetworkProtocol::Sftp,
            "/media/movies/",
        );
        let r2 = Location::remote(
            cid,
            "NAS",
            crate::network::NetworkProtocol::Sftp,
            "/media/movies",
        );
        assert_eq!(location_sort_key(&r1), location_sort_key(&r2));
    }

    #[test]
    fn roundtrip_save_and_load_from_disk() {
        let dir = std::env::temp_dir().join(format!("texplorer-fsort-{}", Uuid::new_v4()));
        let file = dir.join("folder_sorts.json");
        let mut store = FolderSortStore::default();
        let loc = Location::local(if cfg!(target_os = "windows") {
            r"C:\Work\Builds"
        } else {
            "/var/builds"
        });
        let spec = SortSpec {
            column: SortColumn::Size,
            descending: true,
            folders_first: true,
        };
        store.set(&loc, spec);
        store.save_to(&file).expect("save folder sorts");

        let reloaded = FolderSortStore::load_from(&file);
        assert_eq!(reloaded.resolve(&loc), spec);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn evicts_oldest_entries_above_limit() {
        let mut store = FolderSortStore::default();
        let spec = SortSpec {
            column: SortColumn::Modified,
            descending: true,
            folders_first: true,
        };
        for i in 0..(MAX_SAVED_FOLDER_SORTS + 20) {
            store.folders.insert(
                format!("local:/dir/{i:04}"),
                FolderSortEntry {
                    sort: spec,
                    last_used_ms: i as u64,
                },
            );
        }
        store.enforce_limit();
        assert_eq!(store.len(), MAX_SAVED_FOLDER_SORTS);
        assert!(!store.folders.contains_key("local:/dir/0000"));
        assert!(store.folders.contains_key(&format!(
            "local:/dir/{:04}",
            MAX_SAVED_FOLDER_SORTS + 19
        )));
    }
}
