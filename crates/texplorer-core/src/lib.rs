//! Platform-agnostic domain models for T Explorer.

pub mod config_toml;
pub mod entry;
pub mod folder_sort;
pub mod location;
pub mod network;
pub mod session;
pub mod settings;
pub mod shortcuts;
pub mod workspace_model;

pub use config_toml::{
    ColorOverrides, ConfigLoadResult, CustomScript, GroupBy, ScriptTarget, ThemeFile,
    expand_tilde, format_hex_color, is_recent_self_save, note_self_save, parse_config_toml,
    parse_hex_color, render_settings_preserving_comments, render_starter_config_toml,
    resolve_effective_colors, resolve_theme_file_path,
};
pub use entry::{
    DriveKind, EntryFlags, FileEntry, FileKind, KnownFolder, KnownFolderKind, SortColumn, SortSpec,
    ViewMode, VolumeInfo, classify_extension, sort_entries,
};
pub use folder_sort::{FolderSortEntry, FolderSortStore, location_sort_key};
pub use location::{BreadcrumbSegment, Location, SearchScope};
pub use network::{
    NetworkConnection, NetworkProtocol, ParsedNetworkUri, SshAuthMode, join_remote_path,
    normalize_remote_path, normalize_smb_share_path, parse_network_uri, smb_path_matches_share,
    smb_server_host, smb_server_ipc_path, smb_share_root,
};
pub use session::{
    AppSession, DisplayArea, SavedPaneState, SavedTabState, WindowGeometry, resolve_window_restore,
};
pub use settings::{
    AccentPreset, AnimationMode, AppSettings, DateFormat, IconStyle, QuickAccessItem,
    SidebarSection, SizeUnit, ThemePreset, WindowBackdrop,
};
pub use shortcuts::{
    ShortcutAction, ShortcutGroup, ShortcutPreset, format_shortcut_display,
    format_shortcuts_display, normalize_live_keystroke, normalize_shortcut_str,
    preset_override_map, resolve_effective_bindings, sanitize_keybindings_map,
};
pub use workspace_model::{
    DetailsDisplayRow, GridDisplayRow, PaneModel, PaneSide, SelectionSet, TabModel,
    entry_group_bucket,
};
