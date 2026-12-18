use std::path::{Path, PathBuf};

use texplorer_platform::{
    ElevatedOpError, TrashedItem, elevated_rename_item, elevated_transfer_paths, is_elevated,
    move_to_trash, move_to_trash_tracked, restore_trash_items,
};
use uuid::Uuid;

/// Reversible filesystem transaction recorded for `Ctrl+Z` / `Ctrl+Y`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoAction {
    Rename { from: PathBuf, to: PathBuf },
    BulkRename { pairs: Vec<(PathBuf, PathBuf)> },
    Move { pairs: Vec<(PathBuf, PathBuf)> },
    GroupIntoFolder {
        folder: PathBuf,
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    Copy { created: Vec<PathBuf> },
    CreateDir { path: PathBuf },
    CreateFile { path: PathBuf },
    Trash { items: Vec<TrashedItem> },
}

impl UndoAction {
    pub fn label(&self) -> String {
        match self {
            Self::Rename { to, .. } => {
                let name = to
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| to.display().to_string());
                format!("Rename \"{name}\"")
            }
            Self::BulkRename { pairs } => format!("Bulk Rename {} item(s)", pairs.len()),
            Self::Move { pairs } => format!("Move {} item(s)", pairs.len()),
            Self::GroupIntoFolder { folder, pairs } => {
                let name = folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("Group {} item(s) into \"{name}\"", pairs.len())
            }
            Self::Copy { created } => format!("Copy {} item(s)", created.len()),
            Self::CreateDir { path } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("Create folder \"{name}\"")
            }
            Self::CreateFile { path } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("Create file \"{name}\"")
            }
            Self::Trash { items } => {
                if items.len() == 1 {
                    let name = items[0]
                        .original_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| items[0].original_path.display().to_string());
                    format!("Delete \"{name}\"")
                } else {
                    format!("Delete {} item(s)", items.len())
                }
            }
        }
    }

    /// Returns the primary restored path after undoing this action (used to focus it in the pane).
    pub fn undo_focus_path(&self) -> Option<&Path> {
        match self {
            Self::Rename { from, .. } => Some(from.as_path()),
            Self::BulkRename { pairs } => pairs.first().map(|(from, _)| from.as_path()),
            Self::Move { pairs } | Self::GroupIntoFolder { pairs, .. } => {
                pairs.first().map(|(orig, _)| orig.as_path())
            }
            Self::Trash { items } => items.first().map(|i| i.original_path.as_path()),
            Self::Copy { .. } | Self::CreateDir { .. } | Self::CreateFile { .. } => None,
        }
    }

    pub fn execute_undo(&self) -> Result<Option<Self>, String> {
        match self {
            Self::Rename { from, to } => {
                if !to.exists() {
                    return Err(format!("Cannot undo rename: \"{}\" no longer exists.", to.display()));
                }
                if from.exists() {
                    return Err(format!("Cannot undo rename: \"{}\" already exists.", from.display()));
                }
                rename_with_elevation(to, from)
                    .map_err(|e| format!("Failed to undo rename: {e}"))?;
                Ok(Some(Self::Rename {
                    from: from.clone(),
                    to: to.clone(),
                }))
            }
            Self::BulkRename { pairs } => {
                let reversed: Vec<(PathBuf, PathBuf)> =
                    pairs.iter().map(|(from, to)| (to.clone(), from.clone())).collect();
                two_phase_rename_pairs(&reversed)?;
                Ok(Some(Self::BulkRename {
                    pairs: pairs.clone(),
                }))
            }
            Self::Move { pairs } => {
                let mut undone = Vec::new();
                for (orig, dest) in pairs.iter().rev() {
                    if !dest.exists() {
                        continue;
                    }
                    if orig.exists() {
                        return Err(format!(
                            "Cannot undo move: \"{}\" already exists.",
                            orig.display()
                        ));
                    }
                    if let Some(parent) = orig.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match std::fs::rename(dest, orig) {
                        Ok(()) => {}
                        Err(e)
                            if (e.kind() == std::io::ErrorKind::PermissionDenied
                                || e.raw_os_error() == Some(5))
                                && !is_elevated() =>
                        {
                            elevated_transfer_paths(true, &[(dest.clone(), orig.clone())])
                                .map_err(ElevatedOpError::into_message)?;
                        }
                        Err(_) => {
                            copy_recursively_simple(dest, orig)?;
                            remove_path_simple(dest)?;
                        }
                    }
                    undone.push((orig.clone(), dest.clone()));
                }
                undone.reverse();
                Ok(Some(Self::Move { pairs: undone }))
            }
            Self::GroupIntoFolder { folder, pairs } => {
                let mut undone = Vec::new();
                for (orig, dest) in pairs.iter().rev() {
                    if !dest.exists() {
                        continue;
                    }
                    if orig.exists() {
                        return Err(format!(
                            "Cannot undo grouping: \"{}\" already exists.",
                            orig.display()
                        ));
                    }
                    if let Some(parent) = orig.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match std::fs::rename(dest, orig) {
                        Ok(()) => {}
                        Err(e)
                            if (e.kind() == std::io::ErrorKind::PermissionDenied
                                || e.raw_os_error() == Some(5))
                                && !is_elevated() =>
                        {
                            elevated_transfer_paths(true, &[(dest.clone(), orig.clone())])
                                .map_err(ElevatedOpError::into_message)?;
                        }
                        Err(_) => {
                            copy_recursively_simple(dest, orig)?;
                            remove_path_simple(dest)?;
                        }
                    }
                    undone.push((orig.clone(), dest.clone()));
                }
                undone.reverse();
                // Remove the created folder only if it is now empty (never delete newly added user files).
                if folder.is_dir() {
                    let _ = std::fs::remove_dir(folder);
                }
                Ok(Some(Self::GroupIntoFolder {
                    folder: folder.clone(),
                    pairs: undone,
                }))
            }
            Self::Copy { created } => {
                let existing: Vec<PathBuf> =
                    created.iter().filter(|p| p.exists()).cloned().collect();
                if !existing.is_empty() {
                    move_to_trash(&existing)?;
                }
                // Copy undo moves copies to Recycle Bin and is not directly redoable.
                Ok(None)
            }
            Self::CreateDir { path } => {
                if path.is_dir() && std::fs::remove_dir(path).is_err() {
                    move_to_trash(std::slice::from_ref(path))?;
                }
                Ok(Some(Self::CreateDir { path: path.clone() }))
            }
            Self::CreateFile { path } => {
                if path.is_file() {
                    move_to_trash(std::slice::from_ref(path))?;
                }
                Ok(Some(Self::CreateFile { path: path.clone() }))
            }
            Self::Trash { items } => {
                if items.is_empty() {
                    return Err("Cannot undo delete: no trashed items were recorded.".to_string());
                }
                for item in items {
                    if item.original_path.symlink_metadata().is_ok() {
                        return Err(format!(
                            "Cannot undo delete: \"{}\" already exists.",
                            item.original_path.display()
                        ));
                    }
                }
                let ids: Vec<String> = items.iter().map(|i| i.trash_id.clone()).collect();
                let restored = restore_trash_items(&ids)?;
                if restored == 0 {
                    let bin = if cfg!(target_os = "windows") {
                        "Recycle Bin"
                    } else {
                        "Trash"
                    };
                    return Err(format!(
                        "Cannot undo delete: item(s) are no longer in the {bin}."
                    ));
                }
                Ok(Some(Self::Trash {
                    items: items.clone(),
                }))
            }
        }
    }

    pub fn execute_redo(&self) -> Result<Self, String> {
        match self {
            Self::Rename { from, to } => {
                if !from.exists() {
                    return Err(format!(
                        "Cannot redo rename: \"{}\" no longer exists.",
                        from.display()
                    ));
                }
                if to.exists() {
                    return Err(format!(
                        "Cannot redo rename: \"{}\" already exists.",
                        to.display()
                    ));
                }
                rename_with_elevation(from, to)
                    .map_err(|e| format!("Failed to redo rename: {e}"))?;
                Ok(self.clone())
            }
            Self::BulkRename { pairs } => {
                two_phase_rename_pairs(pairs)?;
                Ok(self.clone())
            }
            Self::Move { pairs } => {
                for (orig, dest) in pairs {
                    if !orig.exists() {
                        continue;
                    }
                    if dest.exists() {
                        return Err(format!(
                            "Cannot redo move: \"{}\" already exists.",
                            dest.display()
                        ));
                    }
                    if let Some(parent) = dest.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::rename(orig, dest).is_err() {
                        copy_recursively_simple(orig, dest)?;
                        remove_path_simple(orig)?;
                    }
                }
                Ok(self.clone())
            }
            Self::GroupIntoFolder { folder, pairs } => {
                std::fs::create_dir_all(folder)
                    .map_err(|e| format!("Failed to recreate folder for redo: {e}"))?;
                for (orig, dest) in pairs {
                    if !orig.exists() {
                        continue;
                    }
                    if dest.exists() {
                        return Err(format!(
                            "Cannot redo grouping: \"{}\" already exists.",
                            dest.display()
                        ));
                    }
                    if std::fs::rename(orig, dest).is_err() {
                        copy_recursively_simple(orig, dest)?;
                        remove_path_simple(orig)?;
                    }
                }
                Ok(self.clone())
            }
            Self::CreateDir { path } => {
                std::fs::create_dir_all(path)
                    .map_err(|e| format!("Failed to redo folder creation: {e}"))?;
                Ok(self.clone())
            }
            Self::CreateFile { path } => {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|e| format!("Failed to redo file creation: {e}"))?;
                Ok(self.clone())
            }
            Self::Copy { .. } => Err("Redoing an undone copy is not supported.".to_string()),
            Self::Trash { items } => {
                let existing: Vec<PathBuf> = items
                    .iter()
                    .map(|i| i.original_path.clone())
                    .filter(|p| p.symlink_metadata().is_ok())
                    .collect();
                if existing.is_empty() {
                    return Err("Cannot redo delete: item(s) no longer exist.".to_string());
                }
                let new_records = move_to_trash_tracked(&existing)?;
                Ok(Self::Trash { items: new_records })
            }
        }
    }
}

fn two_phase_rename_pairs(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
    for (src, dst) in pairs {
        if !src.exists() {
            continue;
        }
        let parent = src.parent().unwrap_or_else(|| Path::new(""));
        let tmp = parent.join(format!(".texplorer_undo_{}", Uuid::new_v4().simple()));
        if let Err(err) = std::fs::rename(src, &tmp) {
            for (o, t, _) in staged.iter().rev() {
                let _ = std::fs::rename(t, o);
            }
            return Err(format!("Failed staging batch rename: {err}"));
        }
        staged.push((src.clone(), tmp, dst.clone()));
    }
    for (i, (_, tmp, dst)) in staged.iter().enumerate() {
        if let Err(err) = std::fs::rename(tmp, dst) {
            for (o, _, d) in staged[..i].iter().rev() {
                let _ = std::fs::rename(d, o);
            }
            for (o, t, _) in &staged[i..] {
                let _ = std::fs::rename(t, o);
            }
            return Err(format!("Failed completing batch rename: {err}"));
        }
    }
    Ok(())
}

fn copy_recursively_simple(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(src)
        .map_err(|e| format!("Failed reading \"{}\": {e}", src.display()))?;
    if meta.is_dir() {
        std::fs::create_dir_all(dst)
            .map_err(|e| format!("Failed creating \"{}\": {e}", dst.display()))?;
        for entry in std::fs::read_dir(src)
            .map_err(|e| format!("Failed listing \"{}\": {e}", src.display()))?
        {
            let entry = entry.map_err(|e| format!("Failed reading dir entry: {e}"))?;
            copy_recursively_simple(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)
            .map_err(|e| format!("Failed copying \"{}\": {e}", src.display()))?;
    }
    Ok(())
}

fn remove_path_simple(path: &std::path::Path) -> Result<(), String> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
            .map_err(|e| format!("Failed removing \"{}\": {e}", path.display()))
    } else {
        std::fs::remove_file(path)
            .map_err(|e| format!("Failed removing \"{}\": {e}", path.display()))
    }
}

fn rename_with_elevation(from: &Path, to: &Path) -> Result<(), String> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e)
            if (e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(5))
                && !is_elevated() =>
        {
            if from.parent() == to.parent()
                && let Some(new_name) = to.file_name().and_then(|n| n.to_str())
            {
                elevated_rename_item(from, new_name)
                    .map(|_| ())
                    .map_err(ElevatedOpError::into_message)
            } else {
                elevated_transfer_paths(true, &[(from.to_path_buf(), to.to_path_buf())])
                    .map_err(ElevatedOpError::into_message)
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Bounded stack storing up to 100 undoable/redoable filesystem operations.
#[derive(Debug, Default)]
pub struct UndoHistory {
    undo_stack: Vec<UndoAction>,
    redo_stack: Vec<UndoAction>,
}

impl UndoHistory {
    const MAX_ENTRIES: usize = 100;

    pub fn push(&mut self, action: UndoAction) {
        self.undo_stack.push(action);
        if self.undo_stack.len() > Self::MAX_ENTRIES {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn pop_undo(&mut self) -> Option<UndoAction> {
        self.undo_stack.pop()
    }

    pub fn pop_redo(&mut self) -> Option<UndoAction> {
        self.redo_stack.pop()
    }

    pub fn push_undo_preserve_redo(&mut self, action: UndoAction) {
        self.undo_stack.push(action);
        if self.undo_stack.len() > Self::MAX_ENTRIES {
            self.undo_stack.remove(0);
        }
    }

    pub fn push_redo(&mut self, action: UndoAction) {
        self.redo_stack.push(action);
        if self.redo_stack.len() > Self::MAX_ENTRIES {
            self.redo_stack.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> Result<String, String> {
        let Some(action) = self.undo_stack.pop() else {
            return Err("Nothing to undo.".to_string());
        };
        let label = action.label();
        match action.execute_undo() {
            Ok(Some(redo_action)) => {
                self.redo_stack.push(redo_action);
                Ok(format!("Undid {label}"))
            }
            Ok(None) => Ok(format!("Undid {label}")),
            Err(err) => {
                // Keep stack intact on failure so user can resolve the blocker and retry.
                self.undo_stack.push(action);
                Err(err)
            }
        }
    }

    pub fn redo(&mut self) -> Result<String, String> {
        let Some(action) = self.redo_stack.pop() else {
            return Err("Nothing to redo.".to_string());
        };
        let label = action.label();
        match action.execute_redo() {
            Ok(undo_action) => {
                self.undo_stack.push(undo_action);
                Ok(format!("Redid {label}"))
            }
            Err(err) => {
                self.redo_stack.push(action);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_rename_and_move_round_trip() {
        let root = std::env::temp_dir().join(format!("texplorer_undo_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir_a = root.join("A");
        let dir_b = root.join("B");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();

        let f1 = dir_a.join("old.txt");
        let f2 = dir_a.join("new.txt");
        std::fs::write(&f1, b"hello").unwrap();
        std::fs::rename(&f1, &f2).unwrap();

        let mut hist = UndoHistory::default();
        hist.push(UndoAction::Rename {
            from: f1.clone(),
            to: f2.clone(),
        });

        assert!(hist.can_undo());
        hist.undo().unwrap();
        assert!(f1.exists() && !f2.exists());

        assert!(hist.can_redo());
        hist.redo().unwrap();
        assert!(f2.exists() && !f1.exists());

        let moved = dir_b.join("new.txt");
        std::fs::rename(&f2, &moved).unwrap();
        hist.push(UndoAction::Move {
            pairs: vec![(f2.clone(), moved.clone())],
        });
        hist.undo().unwrap();
        assert!(f2.exists() && !moved.exists());
        hist.redo().unwrap();
        assert!(moved.exists() && !f2.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn undo_and_redo_group_into_folder_round_trip() {
        let root = std::env::temp_dir().join(format!(
            "texplorer_undo_group_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let f1 = root.join("a.txt");
        let f2 = root.join("b.txt");
        std::fs::write(&f1, b"1").unwrap();
        std::fs::write(&f2, b"2").unwrap();

        let grouped_dir = root.join("Grouped");
        std::fs::create_dir(&grouped_dir).unwrap();
        let d1 = grouped_dir.join("a.txt");
        let d2 = grouped_dir.join("b.txt");
        std::fs::rename(&f1, &d1).unwrap();
        std::fs::rename(&f2, &d2).unwrap();

        let mut hist = UndoHistory::default();
        hist.push(UndoAction::GroupIntoFolder {
            folder: grouped_dir.clone(),
            pairs: vec![(f1.clone(), d1.clone()), (f2.clone(), d2.clone())],
        });

        hist.undo().unwrap();
        assert!(f1.exists() && f2.exists());
        assert!(!grouped_dir.exists());

        hist.redo().unwrap();
        assert!(grouped_dir.is_dir() && d1.exists() && d2.exists());
        assert!(!f1.exists() && !f2.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_undo_action_formats_label_and_guards_existing_destination() {
        let root = std::env::temp_dir().join(format!(
            "texplorer_undo_trash_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let existing = root.join("conflict.txt");
        std::fs::write(&existing, b"keep me").unwrap();

        let single = UndoAction::Trash {
            items: vec![TrashedItem {
                trash_id: "fake-id".into(),
                original_path: existing.clone(),
            }],
        };
        assert_eq!(single.label(), "Delete \"conflict.txt\"");
        assert_eq!(single.undo_focus_path(), Some(existing.as_path()));
        let err = single.execute_undo().unwrap_err();
        assert!(err.contains("already exists"));

        let multi = UndoAction::Trash {
            items: vec![
                TrashedItem {
                    trash_id: "id-1".into(),
                    original_path: root.join("a.txt"),
                },
                TrashedItem {
                    trash_id: "id-2".into(),
                    original_path: root.join("b.txt"),
                },
            ],
        };
        assert_eq!(multi.label(), "Delete 2 item(s)");

        let _ = std::fs::remove_dir_all(&root);
    }
}
