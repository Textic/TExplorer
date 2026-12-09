//! Centralized keyboard shortcut catalog, normalization, display formatting, presets,
//! and conflict-safe override resolution shared between Settings UI, `config.toml`, and GPUI.

use std::collections::BTreeMap;

/// Logical category grouping actions in Settings → Shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutGroup {
    TabsAndPanes,
    Navigation,
    FilesAndClipboard,
    SearchAndTools,
    ViewAndWindow,
}

impl ShortcutGroup {
    pub const ALL: [Self; 5] = [
        Self::TabsAndPanes,
        Self::Navigation,
        Self::FilesAndClipboard,
        Self::SearchAndTools,
        Self::ViewAndWindow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TabsAndPanes => "Tabs & Dual Pane",
            Self::Navigation => "Navigation",
            Self::FilesAndClipboard => "Files & Clipboard",
            Self::SearchAndTools => "Search & Tools",
            Self::ViewAndWindow => "View & Window",
        }
    }
}

/// Built-in 1-click keymap presets available in Settings → Shortcuts → Customize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutPreset {
    /// Standard Windows Explorer shortcuts (`F5` / `Ctrl+R` refresh, `Alt+F5`/`Alt+F6` opposite pane).
    WindowsDefault,
    /// Orthodox Dual-Pane / Commander shortcuts (`F5` copy to opposite pane, `F6` move, `Ctrl+R` refresh).
    Commander,
}

impl ShortcutPreset {
    pub const ALL: [Self; 2] = [Self::WindowsDefault, Self::Commander];

    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsDefault => "Windows Default",
            Self::Commander => "Commander (F3–F8 / Tab)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::WindowsDefault => {
                "F5 refreshes folders; Alt+F5 / Alt+F6 copy and move to the opposite pane."
            }
            Self::Commander => {
                "F3 QuickLook, F4 edit, F5 copy, F6 move, Shift+F6 rename, F7 new folder, F8 trash, Tab switch pane, Ctrl+R refresh."
            }
        }
    }
}

/// Every workspace keyboard action exposed in TExplorer's shortcut catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    // Tabs & Dual Pane
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    ToggleSplitPane,
    SwitchActivePane,
    // Navigation
    FocusAddressBar,
    GoBack,
    GoForward,
    GoUp,
    RefreshPane,
    // Files & Clipboard
    SelectAllItems,
    CopySelected,
    CutSelected,
    PasteItems,
    CopyToOppositePane,
    MoveToOppositePane,
    CreateNewFolder,
    RenameSelected,
    DeleteToTrash,
    DeletePermanent,
    UndoActionCmd,
    RedoActionCmd,
    // Search & Tools
    FocusFilter,
    OpenGlobalSearch,
    OpenCommandPalette,
    OpenBulkRename,
    OpenInEditor,
    // View & Window
    ToggleSidebar,
    ToggleInspector,
    ToggleQuickLook,
    ToggleHiddenFiles,
    OpenSettings,
    CancelOrDismiss,
    Quit,
}

impl ShortcutAction {
    pub const ALL: [Self; 35] = [
        Self::NewTab,
        Self::CloseTab,
        Self::NextTab,
        Self::PrevTab,
        Self::ToggleSplitPane,
        Self::SwitchActivePane,
        Self::FocusAddressBar,
        Self::GoBack,
        Self::GoForward,
        Self::GoUp,
        Self::RefreshPane,
        Self::SelectAllItems,
        Self::CopySelected,
        Self::CutSelected,
        Self::PasteItems,
        Self::CopyToOppositePane,
        Self::MoveToOppositePane,
        Self::CreateNewFolder,
        Self::RenameSelected,
        Self::DeleteToTrash,
        Self::DeletePermanent,
        Self::UndoActionCmd,
        Self::RedoActionCmd,
        Self::FocusFilter,
        Self::OpenGlobalSearch,
        Self::OpenCommandPalette,
        Self::OpenBulkRename,
        Self::OpenInEditor,
        Self::ToggleSidebar,
        Self::ToggleInspector,
        Self::ToggleQuickLook,
        Self::ToggleHiddenFiles,
        Self::OpenSettings,
        Self::CancelOrDismiss,
        Self::Quit,
    ];

    /// Stable snake_case key used in `[keybindings]` inside `config.toml`.
    pub fn config_key(self) -> &'static str {
        match self {
            Self::NewTab => "new_tab",
            Self::CloseTab => "close_tab",
            Self::NextTab => "next_tab",
            Self::PrevTab => "prev_tab",
            Self::ToggleSplitPane => "toggle_split_pane",
            Self::SwitchActivePane => "switch_active_pane",
            Self::FocusAddressBar => "focus_address_bar",
            Self::GoBack => "go_back",
            Self::GoForward => "go_forward",
            Self::GoUp => "go_up",
            Self::RefreshPane => "refresh_pane",
            Self::SelectAllItems => "select_all",
            Self::CopySelected => "copy",
            Self::CutSelected => "cut",
            Self::PasteItems => "paste",
            Self::CopyToOppositePane => "copy_to_opposite_pane",
            Self::MoveToOppositePane => "move_to_opposite_pane",
            Self::CreateNewFolder => "new_folder",
            Self::RenameSelected => "rename",
            Self::DeleteToTrash => "delete_to_trash",
            Self::DeletePermanent => "delete_permanent",
            Self::UndoActionCmd => "undo",
            Self::RedoActionCmd => "redo",
            Self::FocusFilter => "focus_filter",
            Self::OpenGlobalSearch => "global_search",
            Self::OpenCommandPalette => "command_palette",
            Self::OpenBulkRename => "bulk_rename",
            Self::OpenInEditor => "open_in_editor",
            Self::ToggleSidebar => "toggle_sidebar",
            Self::ToggleInspector => "toggle_inspector",
            Self::ToggleQuickLook => "quick_look",
            Self::ToggleHiddenFiles => "toggle_hidden_files",
            Self::OpenSettings => "open_settings",
            Self::CancelOrDismiss => "cancel_or_dismiss",
            Self::Quit => "quit",
        }
    }

    pub fn from_config_key(key: &str) -> Option<Self> {
        let normalized = key.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|a| a.config_key() == normalized.as_str())
    }

    pub fn group(self) -> ShortcutGroup {
        match self {
            Self::NewTab
            | Self::CloseTab
            | Self::NextTab
            | Self::PrevTab
            | Self::ToggleSplitPane
            | Self::SwitchActivePane => ShortcutGroup::TabsAndPanes,
            Self::FocusAddressBar
            | Self::GoBack
            | Self::GoForward
            | Self::GoUp
            | Self::RefreshPane => ShortcutGroup::Navigation,
            Self::SelectAllItems
            | Self::CopySelected
            | Self::CutSelected
            | Self::PasteItems
            | Self::CopyToOppositePane
            | Self::MoveToOppositePane
            | Self::CreateNewFolder
            | Self::RenameSelected
            | Self::DeleteToTrash
            | Self::DeletePermanent
            | Self::UndoActionCmd
            | Self::RedoActionCmd => ShortcutGroup::FilesAndClipboard,
            Self::FocusFilter
            | Self::OpenGlobalSearch
            | Self::OpenCommandPalette
            | Self::OpenBulkRename
            | Self::OpenInEditor => ShortcutGroup::SearchAndTools,
            Self::ToggleSidebar
            | Self::ToggleInspector
            | Self::ToggleQuickLook
            | Self::ToggleHiddenFiles
            | Self::OpenSettings
            | Self::CancelOrDismiss
            | Self::Quit => ShortcutGroup::ViewAndWindow,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::NewTab => "New Tab",
            Self::CloseTab => "Close Tab",
            Self::NextTab => "Next Tab",
            Self::PrevTab => "Previous Tab",
            Self::ToggleSplitPane => "Toggle Dual Pane",
            Self::SwitchActivePane => "Switch Active Pane",
            Self::FocusAddressBar => "Focus Address Bar",
            Self::GoBack => "Go Back",
            Self::GoForward => "Go Forward",
            Self::GoUp => "Go Up Folder",
            Self::RefreshPane => "Refresh Folder",
            Self::SelectAllItems => "Select All",
            Self::CopySelected => "Copy",
            Self::CutSelected => "Cut",
            Self::PasteItems => "Paste",
            Self::CopyToOppositePane => "Copy to Opposite Pane",
            Self::MoveToOppositePane => "Move to Opposite Pane",
            Self::CreateNewFolder => "New Folder",
            Self::RenameSelected => "Rename",
            Self::DeleteToTrash => "Move to Trash / Recycle Bin",
            Self::DeletePermanent => "Delete Permanently",
            Self::UndoActionCmd => "Undo",
            Self::RedoActionCmd => "Redo",
            Self::FocusFilter => "Quick Filter",
            Self::OpenGlobalSearch => "Global File Search",
            Self::OpenCommandPalette => "Command Palette",
            Self::OpenBulkRename => "Bulk Rename",
            Self::OpenInEditor => "Open in Editor",
            Self::ToggleSidebar => "Toggle Sidebar",
            Self::ToggleInspector => "Toggle Inspector",
            Self::ToggleQuickLook => "QuickLook Preview",
            Self::ToggleHiddenFiles => "Toggle Hidden Files",
            Self::OpenSettings => "Open Settings",
            Self::CancelOrDismiss => "Cancel / Dismiss",
            Self::Quit => "Quit TExplorer",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::NewTab => "Open a new explorer tab.",
            Self::CloseTab => "Close the active tab.",
            Self::NextTab => "Switch to the next open tab.",
            Self::PrevTab => "Switch to the previous open tab.",
            Self::ToggleSplitPane => "Split or unsplit the active tab into Dual Pane mode.",
            Self::SwitchActivePane => "Move keyboard focus between the left and right panes.",
            Self::FocusAddressBar => "Focus and edit the current folder path.",
            Self::GoBack => "Navigate back to the previous folder in history.",
            Self::GoForward => "Navigate forward in folder history.",
            Self::GoUp => "Navigate up to the parent directory.",
            Self::RefreshPane => "Reload the active folder listing.",
            Self::SelectAllItems => "Select all visible items in the active pane.",
            Self::CopySelected => "Copy selected items to the system clipboard.",
            Self::CutSelected => "Cut selected items to move them on paste.",
            Self::PasteItems => "Paste files from the clipboard into the active folder.",
            Self::CopyToOppositePane => {
                "Copy selected items directly into the opposite Dual Pane folder."
            }
            Self::MoveToOppositePane => {
                "Move selected items directly into the opposite Dual Pane folder."
            }
            Self::CreateNewFolder => "Create a new folder in the active directory.",
            Self::RenameSelected => "Rename the primary selected file or folder.",
            Self::DeleteToTrash => "Move selected items to the Trash or Recycle Bin.",
            Self::DeletePermanent => "Permanently delete selected items without using Trash.",
            Self::UndoActionCmd => "Undo the last rename, move, or group-into-folder action.",
            Self::RedoActionCmd => "Redo the previously undone file operation.",
            Self::FocusFilter => "Filter files in the current folder by name.",
            Self::OpenGlobalSearch => "Search files across local drives (MFT / parallel).",
            Self::OpenCommandPalette => "Open quick command search for actions and themes.",
            Self::OpenBulkRename => "Batch rename selected items with templates or regex.",
            Self::OpenInEditor => {
                "Open the selected file or active folder in your configured code editor."
            }
            Self::ToggleSidebar => "Show or hide the left navigation sidebar.",
            Self::ToggleInspector => "Show or hide the right preview and inspector panel.",
            Self::ToggleQuickLook => {
                "Open or close instant QuickLook preview for the selected item."
            }
            Self::ToggleHiddenFiles => "Show or hide hidden and dot files in the active pane.",
            Self::OpenSettings => "Open the TExplorer Settings window.",
            Self::CancelOrDismiss => "Close active modals, QuickLook, address edit, or quick filter.",
            Self::Quit => "Exit TExplorer completely.",
        }
    }

    /// Default canonical GPUI keystroke strings for this action.
    pub fn default_bindings(self) -> &'static [&'static str] {
        match self {
            Self::NewTab => &["ctrl-t"],
            Self::CloseTab => &["ctrl-w"],
            Self::NextTab => &["ctrl-tab"],
            Self::PrevTab => &["ctrl-shift-tab"],
            Self::ToggleSplitPane => &["ctrl-\\", "f3"],
            Self::SwitchActivePane => &["ctrl-shift-s"],
            Self::FocusAddressBar => &["ctrl-l", "alt-d"],
            Self::GoBack => &["alt-left"],
            Self::GoForward => &["alt-right"],
            Self::GoUp => &["alt-up"],
            Self::RefreshPane => &["f5", "ctrl-r"],
            Self::SelectAllItems => &["ctrl-a"],
            Self::CopySelected => &["ctrl-c"],
            Self::CutSelected => &["ctrl-x"],
            Self::PasteItems => &["ctrl-v"],
            Self::CopyToOppositePane => &["alt-f5"],
            Self::MoveToOppositePane => &["alt-f6"],
            Self::CreateNewFolder => &["ctrl-shift-n"],
            Self::RenameSelected => &["f2"],
            Self::DeleteToTrash => &["delete"],
            Self::DeletePermanent => &["shift-delete"],
            Self::UndoActionCmd => &["ctrl-z"],
            Self::RedoActionCmd => &["ctrl-y", "ctrl-shift-z"],
            Self::FocusFilter => &["ctrl-f"],
            Self::OpenGlobalSearch => &["ctrl-k"],
            Self::OpenCommandPalette => &["ctrl-shift-p"],
            Self::OpenBulkRename => &["ctrl-shift-r"],
            Self::OpenInEditor => &["alt-e"],
            Self::ToggleSidebar => &["ctrl-b"],
            Self::ToggleInspector => &["alt-p"],
            Self::ToggleQuickLook => &["space"],
            Self::ToggleHiddenFiles => &["ctrl-h"],
            Self::OpenSettings => &["ctrl-,"],
            Self::CancelOrDismiss => &["escape"],
            Self::Quit => &["ctrl-q"],
        }
    }

    /// Whether this shortcut can be customized in the Customize tab (`Escape` stays reserved
    /// so users can always cancel recording and close modals).
    #[inline]
    pub fn is_customizable(self) -> bool {
        !matches!(self, Self::CancelOrDismiss)
    }
}

/// Normalizes a raw shortcut string (`"Ctrl+Shift+P"`, `"alt-f5"`, `"F6"`, `"Del"`, etc.)
/// into canonical GPUI keystroke syntax (`"ctrl-shift-p"`, `"alt-f5"`, `"f6"`, `"delete"`).
///
/// Rejects lone modifiers and plain unmodified letters/digits so type-ahead file search never breaks.
pub fn normalize_shortcut_str(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Shortcut cannot be empty.".to_string());
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut cmd = false;
    let mut key_token: Option<String> = None;

    // Split on `+` or `-` while preserving a trailing literal `-` key (e.g. `ctrl--` or `ctrl+-`).
    let mut tokens: Vec<&str> = Vec::new();
    let bytes = trimmed.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'+' || b == b'-' {
            if i > start {
                tokens.push(&trimmed[start..i]);
            }
            // Handle literal `-` key at end (e.g., `ctrl--` or `ctrl+-`)
            if b == b'-' && i + 1 == bytes.len() {
                tokens.push("-");
                start = bytes.len();
                break;
            }
            if b == b'+' && i + 1 == bytes.len() {
                tokens.push("+");
                start = bytes.len();
                break;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        tokens.push(&trimmed[start..]);
    }

    for tok in tokens {
        let lower = tok.trim().to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        match lower.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" | "opt" => alt = true,
            "shift" => shift = true,
            "cmd" | "super" | "meta" | "win" | "platform" => cmd = true,
            _ => {
                if key_token.is_some() {
                    return Err(format!("Shortcut \"{trimmed}\" contains multiple keys."));
                }
                key_token = Some(canonical_key_name(&lower)?);
            }
        }
    }

    let Some(key) = key_token else {
        return Err("Press a key along with any modifiers (not just Shift/Ctrl/Alt).".to_string());
    };

    let has_modifier = ctrl || alt || cmd;
    let allowed_unmodified = matches!(
        key.as_str(),
        "f1" | "f2"
            | "f3"
            | "f4"
            | "f5"
            | "f6"
            | "f7"
            | "f8"
            | "f9"
            | "f10"
            | "f11"
            | "f12"
            | "delete"
            | "insert"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "escape"
            | "backspace"
            | "space"
            | "tab"
    );

    if !has_modifier && !allowed_unmodified {
        return Err(format!(
            "\"{}\" requires Ctrl, Alt, or Cmd (so typing in file lists still works).",
            format_key_part(&key)
        ));
    }

    let mut parts: Vec<&str> = Vec::with_capacity(5);
    if ctrl {
        parts.push("ctrl");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    if cmd {
        parts.push("cmd");
    }
    parts.push(&key);
    Ok(parts.join("-"))
}

/// Builds a normalized GPUI shortcut string directly from live key-down parts.
pub fn normalize_live_keystroke(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    platform: bool,
) -> Result<String, String> {
    let mut parts: Vec<String> = Vec::with_capacity(5);
    if ctrl {
        parts.push("ctrl".to_string());
    }
    if alt {
        parts.push("alt".to_string());
    }
    if shift {
        parts.push("shift".to_string());
    }
    if platform {
        parts.push("cmd".to_string());
    }
    parts.push(key.trim().to_string());
    normalize_shortcut_str(&parts.join("+"))
}

fn canonical_key_name(lower: &str) -> Result<String, String> {
    let mapped = match lower {
        "esc" | "escape" => "escape",
        "del" | "delete" => "delete",
        "ins" | "insert" => "insert",
        "ret" | "return" | "enter" => "enter",
        "bs" | "backspace" => "backspace",
        "spc" | "space" => "space",
        "tab" => "tab",
        "up" | "arrowup" => "up",
        "down" | "arrowdown" => "down",
        "left" | "arrowleft" => "left",
        "right" | "arrowright" => "right",
        "home" => "home",
        "end" => "end",
        "pgup" | "pageup" => "pageup",
        "pgdn" | "pagedown" => "pagedown",
        "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11" | "f12" => {
            lower
        }
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "minus" => "-",
        "equal" | "equals" => "=",
        "plus" => "+",
        k if k.len() == 1 => {
            let ch = k.chars().next().unwrap();
            if ch.is_ascii_alphanumeric()
                || matches!(
                    ch,
                    '\\' | ',' | '.' | '/' | '-' | '=' | '+' | '[' | ']' | ';' | '\'' | '`'
                )
            {
                k
            } else {
                return Err(format!("Unsupported shortcut key \"{lower}\"."));
            }
        }
        _ => return Err(format!("Unsupported shortcut key \"{lower}\".")),
    };
    Ok(mapped.to_string())
}

fn format_key_part(part: &str) -> String {
    match part {
        "ctrl" => "Ctrl".to_string(),
        "alt" => "Alt".to_string(),
        "shift" => "Shift".to_string(),
        "cmd" | "super" | "platform" => {
            if cfg!(target_os = "macos") {
                "Cmd".to_string()
            } else {
                "Super".to_string()
            }
        }
        "escape" => "Esc".to_string(),
        "delete" => "Del".to_string(),
        "insert" => "Ins".to_string(),
        "backspace" => "Backspace".to_string(),
        "enter" => "Enter".to_string(),
        "space" => "Space".to_string(),
        "tab" => "Tab".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PgUp".to_string(),
        "pagedown" => "PgDn".to_string(),
        k if k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) => {
            k.to_ascii_uppercase()
        }
        k if k.len() == 1 => k.to_ascii_uppercase(),
        other => other.to_string(),
    }
}

/// Formats a canonical GPUI keystroke (`"ctrl-shift-p"`) for display (`"Ctrl+Shift+P"`).
pub fn format_shortcut_display(binding: &str) -> String {
    let trimmed = binding.trim();
    if trimmed.is_empty() {
        return "Unassigned".to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    let bytes = trimmed.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'-' {
            if i > start {
                parts.push(format_key_part(&trimmed[start..i]));
            }
            if i + 1 == bytes.len() {
                parts.push("-".to_string());
                start = bytes.len();
                break;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        parts.push(format_key_part(&trimmed[start..]));
    }
    parts.join("+")
}

/// Formats all bindings for an action (`"F5 / Ctrl+R"`, or `"Unassigned"` when empty).
pub fn format_shortcuts_display(bindings: &[String]) -> String {
    if bindings.is_empty() {
        return "Unassigned".to_string();
    }
    bindings
        .iter()
        .map(|b| format_shortcut_display(b))
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Resolves effective bindings for `action` given the user's `[keybindings]` override map.
pub fn resolve_effective_bindings(
    overrides: &BTreeMap<String, Vec<String>>,
    action: ShortcutAction,
) -> Vec<String> {
    if !action.is_customizable() {
        return action
            .default_bindings()
            .iter()
            .map(|s| (*s).to_string())
            .collect();
    }
    if let Some(custom) = overrides.get(action.config_key()) {
        return custom.clone();
    }
    action
        .default_bindings()
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// Returns the default override map representing a `ShortcutPreset`.
pub fn preset_override_map(preset: ShortcutPreset) -> BTreeMap<String, Vec<String>> {
    let mut map = BTreeMap::new();
    match preset {
        ShortcutPreset::WindowsDefault => {}
        ShortcutPreset::Commander => {
            map.insert(
                ShortcutAction::ToggleSplitPane.config_key().to_string(),
                vec!["ctrl-\\".to_string()],
            );
            map.insert(
                ShortcutAction::SwitchActivePane.config_key().to_string(),
                vec!["tab".to_string(), "ctrl-shift-s".to_string()],
            );
            map.insert(
                ShortcutAction::ToggleQuickLook.config_key().to_string(),
                vec!["f3".to_string(), "space".to_string()],
            );
            map.insert(
                ShortcutAction::OpenInEditor.config_key().to_string(),
                vec!["f4".to_string()],
            );
            map.insert(
                ShortcutAction::CopyToOppositePane.config_key().to_string(),
                vec!["f5".to_string()],
            );
            map.insert(
                ShortcutAction::MoveToOppositePane.config_key().to_string(),
                vec!["f6".to_string()],
            );
            map.insert(
                ShortcutAction::RenameSelected.config_key().to_string(),
                vec!["shift-f6".to_string(), "f2".to_string()],
            );
            map.insert(
                ShortcutAction::CreateNewFolder.config_key().to_string(),
                vec!["f7".to_string(), "ctrl-shift-n".to_string()],
            );
            map.insert(
                ShortcutAction::DeleteToTrash.config_key().to_string(),
                vec!["f8".to_string(), "delete".to_string()],
            );
            map.insert(
                ShortcutAction::RefreshPane.config_key().to_string(),
                vec!["ctrl-r".to_string()],
            );
        }
    }
    map
}

/// Sanitizes a raw user-edited keybindings map from `config.toml`, keeping only valid,
/// normalized bindings for known customizable actions and removing no-op default entries.
pub fn sanitize_keybindings_map(
    raw: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    let mut clean = BTreeMap::new();
    for (k, list) in raw {
        let Some(action) = ShortcutAction::from_config_key(k) else {
            continue;
        };
        if !action.is_customizable() {
            continue;
        }
        let mut normalized_list: Vec<String> = Vec::new();
        for entry in list {
            if let Ok(norm) = normalize_shortcut_str(entry)
                && !normalized_list.contains(&norm)
            {
                normalized_list.push(norm);
            }
        }
        let defaults: Vec<String> = action
            .default_bindings()
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        if normalized_list != defaults {
            clean.insert(action.config_key().to_string(), normalized_list);
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_formats_shortcuts_cleanly() {
        assert_eq!(normalize_shortcut_str("Ctrl+Shift+P").unwrap(), "ctrl-shift-p");
        assert_eq!(normalize_shortcut_str("F5").unwrap(), "f5");
        assert_eq!(normalize_shortcut_str("Alt+F6").unwrap(), "alt-f6");
        assert_eq!(normalize_shortcut_str("Shift+Del").unwrap(), "shift-delete");
        assert_eq!(normalize_shortcut_str("ctrl--").unwrap(), "ctrl--");
        assert!(normalize_shortcut_str("a").is_err());
        assert!(normalize_shortcut_str("ctrl").is_err());

        assert_eq!(format_shortcut_display("ctrl-shift-p"), "Ctrl+Shift+P");
        assert_eq!(format_shortcut_display("alt-f5"), "Alt+F5");
        assert_eq!(format_shortcut_display("shift-delete"), "Shift+Del");
        assert_eq!(format_shortcut_display("ctrl-\\"), "Ctrl+\\");
        assert_eq!(format_shortcut_display("ctrl--"), "Ctrl+-");
    }

    #[test]
    fn commander_preset_binds_full_orthodox_keymap_without_conflicts() {
        for preset in ShortcutPreset::ALL {
            let map = preset_override_map(preset);
            let mut seen = std::collections::HashSet::new();
            for action in ShortcutAction::ALL {
                for binding in resolve_effective_bindings(&map, action) {
                    assert!(
                        seen.insert(binding.clone()),
                        "duplicate binding `{binding}` in preset {preset:?} for {action:?}"
                    );
                }
            }
        }

        let map = preset_override_map(ShortcutPreset::Commander);
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::ToggleQuickLook),
            vec!["f3", "space"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::OpenInEditor),
            vec!["f4"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::CopyToOppositePane),
            vec!["f5"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::MoveToOppositePane),
            vec!["f6"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::RenameSelected),
            vec!["shift-f6", "f2"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::CreateNewFolder),
            vec!["f7", "ctrl-shift-n"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::DeleteToTrash),
            vec!["f8", "delete"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::SwitchActivePane),
            vec!["tab", "ctrl-shift-s"]
        );
        assert_eq!(
            resolve_effective_bindings(&map, ShortcutAction::RefreshPane),
            vec!["ctrl-r"]
        );
    }
}
