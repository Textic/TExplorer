use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value as TomlValue};

use crate::entry::{KnownFolderKind, ViewMode};
use crate::network::NetworkConnection;
use crate::settings::{
    AccentPreset, AnimationMode, AppSettings, DateFormat, IconStyle, QuickAccessItem,
    SidebarSection, SizeUnit,
    ThemePreset, WindowBackdrop,
};

/// Grouping mode for Details and Grid file views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupBy {
    #[default]
    #[serde(alias = "None")]
    None,
    #[serde(alias = "Type", alias = "kind", alias = "Kind")]
    Type,
    #[serde(
        alias = "DateModified",
        alias = "date",
        alias = "Date",
        alias = "modified"
    )]
    DateModified,
}

impl GroupBy {
    pub const ALL: [Self; 3] = [Self::None, Self::Type, Self::DateModified];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Type => "Type",
            Self::DateModified => "Date Modified",
        }
    }

    pub fn as_toml_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Type => "type",
            Self::DateModified => "date_modified",
        }
    }
}

/// Target filter determining when a user custom script appears in context menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptTarget {
    #[default]
    #[serde(alias = "Any")]
    Any,
    #[serde(alias = "Files", alias = "file")]
    Files,
    #[serde(alias = "Folders", alias = "folder", alias = "dirs")]
    Folders,
    #[serde(alias = "Background", alias = "bg", alias = "directory")]
    Background,
}

impl ScriptTarget {
    pub fn as_toml_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Files => "files",
            Self::Folders => "folders",
            Self::Background => "background",
        }
    }
}

/// User-defined context menu script entry configurable via `[[scripts]]` in `config.toml`
/// or auto-discovered from `<config_dir>/scripts/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomScript {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional lowercase file extensions (without leading dot, e.g. `["png", "jpg"]`).
    /// Empty means match any extension.
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub target: ScriptTarget,
    /// When `true`, launches inside the user's configured terminal instead of detached silently.
    #[serde(default)]
    pub terminal: bool,
    /// When `true`, asks for confirmation before running.
    #[serde(default)]
    pub confirm: bool,
}

impl Default for CustomScript {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            args: Vec::new(),
            extensions: Vec::new(),
            target: ScriptTarget::Any,
            terminal: false,
            confirm: false,
        }
    }
}

impl CustomScript {
    /// Returns `true` when this script matches the current selection context.
    pub fn matches_selection(
        &self,
        is_background: bool,
        has_files: bool,
        has_folders: bool,
        selected_extensions: &[String],
    ) -> bool {
        if self.name.trim().is_empty() || self.command.trim().is_empty() {
            return false;
        }
        if is_background {
            return matches!(self.target, ScriptTarget::Background | ScriptTarget::Any);
        }
        let target_ok = match self.target {
            ScriptTarget::Any => true,
            ScriptTarget::Files => has_files && !has_folders,
            ScriptTarget::Folders => has_folders && !has_files,
            ScriptTarget::Background => false,
        };
        if !target_ok {
            return false;
        }
        if self.extensions.is_empty() {
            return true;
        }
        !selected_extensions.is_empty()
            && selected_extensions.iter().all(|ext| {
                self.extensions
                    .iter()
                    .any(|allowed| allowed.trim_start_matches('.').eq_ignore_ascii_case(ext))
            })
    }
}

/// Parses a `#RRGGBB`, `RRGGBB`, `0xRRGGBB`, or `#RGB` hex color into `0x00RRGGBB`.
pub fn parse_hex_color(input: &str) -> Result<u32, String> {
    let trimmed = input.trim();
    let hex = trimmed
        .strip_prefix('#')
        .or_else(|| trimmed.strip_prefix("0x"))
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);

    if hex.len() == 3 {
        let mut expanded = String::with_capacity(6);
        for ch in hex.chars() {
            expanded.push(ch);
            expanded.push(ch);
        }
        return u32::from_str_radix(&expanded, 16)
            .map_err(|_| format!("Invalid hex color \"{input}\""));
    }

    if hex.len() == 6 {
        return u32::from_str_radix(hex, 16)
            .map_err(|_| format!("Invalid hex color \"{input}\""));
    }

    Err(format!(
        "Invalid hex color \"{input}\" (expected #RRGGBB or #RGB)"
    ))
}

/// Formats a `0x00RRGGBB` color as `#rrggbb`.
pub fn format_hex_color(color: u32) -> String {
    format!("#{:06x}", color & 0x00ff_ffff)
}

mod opt_hex_color {
    use super::*;
    use serde::de::{self, Visitor};

    pub fn serialize<S: Serializer>(val: &Option<u32>, s: S) -> Result<S::Ok, S::Error> {
        match val {
            Some(c) => s.serialize_str(&format_hex_color(*c)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
        struct HexVisitor;
        impl<'de> Visitor<'de> for HexVisitor {
            type Value = Option<u32>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a hex color string like \"#1e1e2e\" or integer")
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                if v.trim().is_empty() {
                    return Ok(None);
                }
                parse_hex_color(v).map(Some).map_err(E::custom)
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(Some((v as u32) & 0x00ff_ffff))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(Some((v as u32) & 0x00ff_ffff))
            }
        }
        d.deserialize_any(HexVisitor)
    }
}

/// Optional hex color overrides for every surface, border, text, accent, status, media,
/// and syntax-highlighting token in TExplorer's `Palette`.
/// Any `None` token inherits from `theme_file` or the active `theme` + `accent` preset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorOverrides {
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub bg_base: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub bg_surface: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub bg_elevated: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub bg_hover: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub border_subtle: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub border: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub resize_hover: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub text_primary: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub text_secondary: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub text_muted: Option<u32>,
    #[serde(
        alias = "accent_primary",
        with = "opt_hex_color",
        skip_serializing_if = "Option::is_none"
    )]
    pub accent: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub accent_hover: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub accent_active: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub accent_fg: Option<u32>,
    #[serde(
        alias = "success",
        with = "opt_hex_color",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_success: Option<u32>,
    #[serde(
        alias = "warning",
        with = "opt_hex_color",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_warning: Option<u32>,
    #[serde(
        alias = "error",
        with = "opt_hex_color",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_error: Option<u32>,
    #[serde(
        alias = "info",
        with = "opt_hex_color",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_info: Option<u32>,
    #[serde(
        alias = "violet",
        with = "opt_hex_color",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_violet: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub media_video: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub media_audio: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub syntax_keyword: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub syntax_string: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub syntax_comment: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub syntax_type: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub syntax_number: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub danger_hover: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub danger_active: Option<u32>,
    #[serde(with = "opt_hex_color", skip_serializing_if = "Option::is_none")]
    pub danger_fg: Option<u32>,
}

impl ColorOverrides {
    /// Merges `self` on top of `base` (any `Some` field in `self` overrides `base`).
    pub fn merge_over(&self, base: &Self) -> Self {
        Self {
            bg_base: self.bg_base.or(base.bg_base),
            bg_surface: self.bg_surface.or(base.bg_surface),
            bg_elevated: self.bg_elevated.or(base.bg_elevated),
            bg_hover: self.bg_hover.or(base.bg_hover),
            border_subtle: self.border_subtle.or(base.border_subtle),
            border: self.border.or(base.border),
            resize_hover: self.resize_hover.or(base.resize_hover),
            text_primary: self.text_primary.or(base.text_primary),
            text_secondary: self.text_secondary.or(base.text_secondary),
            text_muted: self.text_muted.or(base.text_muted),
            accent: self.accent.or(base.accent),
            accent_hover: self.accent_hover.or(base.accent_hover),
            accent_active: self.accent_active.or(base.accent_active),
            accent_fg: self.accent_fg.or(base.accent_fg),
            status_success: self.status_success.or(base.status_success),
            status_warning: self.status_warning.or(base.status_warning),
            status_error: self.status_error.or(base.status_error),
            status_info: self.status_info.or(base.status_info),
            status_violet: self.status_violet.or(base.status_violet),
            media_video: self.media_video.or(base.media_video),
            media_audio: self.media_audio.or(base.media_audio),
            syntax_keyword: self.syntax_keyword.or(base.syntax_keyword),
            syntax_string: self.syntax_string.or(base.syntax_string),
            syntax_comment: self.syntax_comment.or(base.syntax_comment),
            syntax_type: self.syntax_type.or(base.syntax_type),
            syntax_number: self.syntax_number.or(base.syntax_number),
            danger_hover: self.danger_hover.or(base.danger_hover),
            danger_active: self.danger_active.or(base.danger_active),
            danger_fg: self.danger_fg.or(base.danger_fg),
        }
    }

    pub fn active_count(&self) -> usize {
        [
            self.bg_base,
            self.bg_surface,
            self.bg_elevated,
            self.bg_hover,
            self.border_subtle,
            self.border,
            self.resize_hover,
            self.text_primary,
            self.text_secondary,
            self.text_muted,
            self.accent,
            self.accent_hover,
            self.accent_active,
            self.accent_fg,
            self.status_success,
            self.status_warning,
            self.status_error,
            self.status_info,
            self.status_violet,
            self.media_video,
            self.media_audio,
            self.syntax_keyword,
            self.syntax_string,
            self.syntax_comment,
            self.syntax_type,
            self.syntax_number,
            self.danger_hover,
            self.danger_active,
            self.danger_fg,
        ]
        .into_iter()
        .filter(Option::is_some)
        .count()
    }

    pub fn is_empty(&self) -> bool {
        self.active_count() == 0
    }
}

/// External TOML palette file referenced by `appearance.theme_file`.
/// Supports either a nested `[colors]` table or flat top-level color keys (ideal for pywal/matugen).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ThemeFile {
    pub name: Option<String>,
    pub mode: Option<String>,
    pub colors: ColorOverrides,
    #[serde(flatten)]
    pub flat_colors: ColorOverrides,
}

impl ThemeFile {
    pub fn resolved_colors(&self) -> ColorOverrides {
        self.colors.merge_over(&self.flat_colors)
    }

    pub fn resolved_is_dark(&self) -> Option<bool> {
        match self.mode.as_deref().map(str::trim) {
            Some(m) if m.eq_ignore_ascii_case("dark") => Some(true),
            Some(m) if m.eq_ignore_ascii_case("light") => Some(false),
            _ => None,
        }
    }
}

/// Result of loading `config.toml` + optional external `theme_file`.
#[derive(Debug, Clone)]
pub struct ConfigLoadResult {
    pub settings: AppSettings,
    pub effective_colors: ColorOverrides,
    pub theme_mode_override: Option<bool>,
    pub theme_name: Option<String>,
    pub resolved_theme_path: Option<PathBuf>,
    pub error: Option<String>,
    pub migrated_from_json: bool,
}

/// Expands a leading `~/` or `~\` against `dirs::home_dir()`.
pub fn expand_tilde(path: &str) -> PathBuf {
    let trimmed = path.trim();
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

/// Resolves `theme_file` relative to `config_dir` when it is not an absolute path.
pub fn resolve_theme_file_path(theme_file: &str, config_dir: &Path) -> Option<PathBuf> {
    let trimmed = theme_file.trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_tilde(trimmed);
    if expanded.is_absolute() {
        Some(expanded)
    } else {
        Some(config_dir.join(expanded))
    }
}

/// Loads an external theme TOML file and merges its palette under inline `[colors]`.
pub fn resolve_effective_colors(
    settings: &AppSettings,
    config_dir: &Path,
) -> (ColorOverrides, Option<bool>, Option<String>, Option<PathBuf>, Option<String>) {
    let Some(ref theme_file) = settings.theme_file else {
        return (settings.colors.clone(), None, None, None, None);
    };
    let Some(path) = resolve_theme_file_path(theme_file, config_dir) else {
        return (settings.colors.clone(), None, None, None, None);
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) => {
            return (
                settings.colors.clone(),
                None,
                None,
                Some(path.clone()),
                Some(format!(
                    "Failed to read theme_file \"{}\": {err}",
                    path.display()
                )),
            );
        }
    };
    match toml::from_str::<ThemeFile>(&raw) {
        Ok(tf) => {
            let merged = settings.colors.merge_over(&tf.resolved_colors());
            let mode = tf.resolved_is_dark();
            let name = tf.name.or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(ToOwned::to_owned)
            });
            (merged, mode, name, Some(path), None)
        }
        Err(err) => (
            settings.colors.clone(),
            None,
            None,
            Some(path.clone()),
            Some(format!("Invalid theme_file \"{}\": {err}", path.display())),
        ),
    }
}

// ---------------------------------------------------------------------------
// Sectioned TOML Deserialization Layer
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TomlConfigDocument {
    appearance: Option<TomlAppearance>,
    colors: Option<ColorOverrides>,
    layout: Option<TomlLayout>,
    behavior: Option<TomlBehavior>,
    tools: Option<TomlTools>,
    keybindings: Option<BTreeMap<String, TomlShortcutBinding>>,
    network: Option<Vec<NetworkConnection>>,
    scripts: Option<Vec<CustomScript>>,
    // Flat fallback keys (if a user writes unsectioned keys at top-level)
    language: Option<String>,
    theme: Option<ThemePreset>,
    accent: Option<AccentPreset>,
    theme_file: Option<String>,
    window_backdrop: Option<WindowBackdrop>,
    backdrop_opacity: Option<u8>,
    icon_style: Option<IconStyle>,
    icon_theme: Option<String>,
    font_family: Option<String>,
    mono_font_family: Option<String>,
    font_size_px: Option<u8>,
    mono_font_size_px: Option<u8>,
    ui_scale_pct: Option<u16>,
    grid_item_size: Option<u16>,
    animations: Option<AnimationMode>,
    radius: Option<u8>,
    row_radius: Option<u8>,
    size_unit: Option<SizeUnit>,
    date_format: Option<DateFormat>,
    default_view_mode: Option<ViewMode>,
    default_group_by: Option<GroupBy>,
    show_tabs: Option<bool>,
    show_brand_title: Option<bool>,
    show_hidden_files: Option<bool>,
    show_file_extensions: Option<bool>,
    show_sidebar: Option<bool>,
    show_inspector: Option<bool>,
    #[serde(alias = "show_scrollbar")]
    show_file_list_scrollbar: Option<bool>,
    #[serde(alias = "show_recycle_bin", alias = "show_trash")]
    show_trash_in_quick_access: Option<bool>,
    show_sidebar_p2p_row: Option<bool>,
    calculate_folder_sizes: Option<bool>,
    use_mft_service: Option<bool>,
    auto_check_updates: Option<bool>,
    replace_default_explorer: Option<bool>,
    intercept_win_e: Option<bool>,
    win_e_new_window: Option<bool>,
    keep_running_in_background: Option<bool>,
    start_minimized_with_windows: Option<bool>,
    native_context_menu_default: Option<bool>,
    restore_tabs_on_startup: Option<bool>,
    remember_folder_sort: Option<bool>,
    sync_gtk_bookmarks: Option<bool>,
    sidebar_section_order: Option<Vec<SidebarSection>>,
    hidden_sidebar_sections: Option<Vec<SidebarSection>>,
    collapsed_sidebar_sections: Option<Vec<SidebarSection>>,
    quick_access_order: Option<Vec<KnownFolderKind>>,
    quick_access_items: Option<Vec<QuickAccessItem>>,
    hidden_quick_access: Option<Vec<KnownFolderKind>>,
    pinned_folders: Option<Vec<PathBuf>>,
    network_connections: Option<Vec<NetworkConnection>>,
    details_col_name: Option<u16>,
    details_col_modified: Option<u16>,
    details_col_type: Option<u16>,
    details_col_size: Option<u16>,
    quicklook_video_muted: Option<bool>,
    quicklook_video_volume: Option<u8>,
    terminal_command: Option<String>,
    editor_command: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TomlAppearance {
    language: Option<String>,
    theme: Option<ThemePreset>,
    accent: Option<AccentPreset>,
    theme_file: Option<String>,
    #[serde(alias = "backdrop")]
    window_backdrop: Option<WindowBackdrop>,
    backdrop_opacity: Option<u8>,
    icon_style: Option<IconStyle>,
    icon_theme: Option<String>,
    font_family: Option<String>,
    mono_font_family: Option<String>,
    #[serde(alias = "font_size")]
    font_size_px: Option<u8>,
    #[serde(alias = "mono_font_size")]
    mono_font_size_px: Option<u8>,
    #[serde(alias = "ui_scale")]
    ui_scale_pct: Option<u16>,
    grid_item_size: Option<u16>,
    animations: Option<AnimationMode>,
    radius: Option<u8>,
    row_radius: Option<u8>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TomlLayout {
    size_unit: Option<SizeUnit>,
    date_format: Option<DateFormat>,
    #[serde(alias = "view_mode")]
    default_view_mode: Option<ViewMode>,
    #[serde(alias = "group_by")]
    default_group_by: Option<GroupBy>,
    show_tabs: Option<bool>,
    show_brand_title: Option<bool>,
    show_hidden_files: Option<bool>,
    show_file_extensions: Option<bool>,
    show_sidebar: Option<bool>,
    show_inspector: Option<bool>,
    #[serde(alias = "show_scrollbar")]
    show_file_list_scrollbar: Option<bool>,
    #[serde(alias = "show_recycle_bin", alias = "show_trash")]
    show_trash_in_quick_access: Option<bool>,
    show_sidebar_p2p_row: Option<bool>,
    sidebar_section_order: Option<Vec<SidebarSection>>,
    hidden_sidebar_sections: Option<Vec<SidebarSection>>,
    collapsed_sidebar_sections: Option<Vec<SidebarSection>>,
    quick_access_order: Option<Vec<KnownFolderKind>>,
    quick_access_items: Option<Vec<QuickAccessItem>>,
    hidden_quick_access: Option<Vec<KnownFolderKind>>,
    pinned_folders: Option<Vec<PathBuf>>,
    details_col_name: Option<u16>,
    details_col_modified: Option<u16>,
    details_col_type: Option<u16>,
    details_col_size: Option<u16>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TomlBehavior {
    language: Option<String>,
    calculate_folder_sizes: Option<bool>,
    use_mft_service: Option<bool>,
    auto_check_updates: Option<bool>,
    replace_default_explorer: Option<bool>,
    intercept_win_e: Option<bool>,
    win_e_new_window: Option<bool>,
    keep_running_in_background: Option<bool>,
    start_minimized_with_windows: Option<bool>,
    native_context_menu_default: Option<bool>,
    restore_tabs_on_startup: Option<bool>,
    remember_folder_sort: Option<bool>,
    sync_gtk_bookmarks: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TomlTools {
    #[serde(alias = "terminal")]
    terminal_command: Option<String>,
    #[serde(alias = "editor")]
    editor_command: Option<String>,
    quicklook_video_muted: Option<bool>,
    quicklook_video_volume: Option<u8>,
}

/// Accepts either a single shortcut string (`"f5"`) or a list (`["f5", "ctrl-r"]`) in `[keybindings]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum TomlShortcutBinding {
    Single(String),
    Multiple(Vec<String>),
}

impl TomlShortcutBinding {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::Single(s) => {
                if s.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![s]
                }
            }
            Self::Multiple(v) => v,
        }
    }
}

/// Parses a `config.toml` string (sectioned or flat) into a clamped `AppSettings`.
pub fn parse_config_toml(raw: &str) -> Result<AppSettings, String> {
    let doc: TomlConfigDocument =
        toml::from_str(raw).map_err(|e| format!("TOML syntax error: {e}"))?;
    let mut s = AppSettings::default();

    // Flat top-level keys first (lowest precedence)
    if let Some(v) = doc.language { s.language = v; }
    if let Some(v) = doc.theme { s.theme = v; }
    if let Some(v) = doc.accent { s.accent = v; }
    if let Some(v) = doc.theme_file {
        s.theme_file = (!v.trim().is_empty()).then_some(v);
    }
    if let Some(v) = doc.window_backdrop { s.window_backdrop = v; }
    if let Some(v) = doc.backdrop_opacity { s.backdrop_opacity = v; }
    if let Some(v) = doc.icon_style { s.icon_style = v; }
    if let Some(v) = doc.icon_theme { s.icon_theme = v; }
    if let Some(v) = doc.font_family {
        s.font_family = (!v.trim().is_empty()).then_some(v);
    }
    if let Some(v) = doc.mono_font_family {
        s.mono_font_family = (!v.trim().is_empty()).then_some(v);
    }
    if let Some(v) = doc.font_size_px { s.font_size_px = v; }
    if let Some(v) = doc.mono_font_size_px { s.mono_font_size_px = v; }
    if let Some(v) = doc.ui_scale_pct { s.ui_scale_pct = v; }
    if let Some(v) = doc.grid_item_size { s.grid_item_size = v; }
    if let Some(v) = doc.animations { s.animations = v; }
    if let Some(v) = doc.radius { s.radius = v; }
    if let Some(v) = doc.row_radius { s.row_radius = v; }
    if let Some(v) = doc.size_unit { s.size_unit = v; }
    if let Some(v) = doc.date_format { s.date_format = v; }
    if let Some(v) = doc.default_view_mode { s.default_view_mode = v; }
    if let Some(v) = doc.default_group_by { s.default_group_by = v; }
    if let Some(v) = doc.show_tabs { s.show_tabs = v; }
    if let Some(v) = doc.show_brand_title { s.show_brand_title = v; }
    if let Some(v) = doc.show_hidden_files { s.show_hidden_files = v; }
    if let Some(v) = doc.show_file_extensions { s.show_file_extensions = v; }
    if let Some(v) = doc.show_sidebar { s.show_sidebar = v; }
    if let Some(v) = doc.show_inspector { s.show_inspector = v; }
    if let Some(v) = doc.show_file_list_scrollbar { s.show_file_list_scrollbar = v; }
    if let Some(v) = doc.show_trash_in_quick_access { s.show_trash_in_quick_access = v; }
    if let Some(v) = doc.show_sidebar_p2p_row { s.show_sidebar_p2p_row = v; }
    if let Some(v) = doc.calculate_folder_sizes { s.calculate_folder_sizes = v; }
    if let Some(v) = doc.use_mft_service { s.use_mft_service = v; }
    if let Some(v) = doc.auto_check_updates { s.auto_check_updates = v; }
    if let Some(v) = doc.replace_default_explorer { s.replace_default_explorer = v; }
    if let Some(v) = doc.intercept_win_e { s.intercept_win_e = v; }
    if let Some(v) = doc.win_e_new_window { s.win_e_new_window = v; }
    if let Some(v) = doc.keep_running_in_background { s.keep_running_in_background = v; }
    if let Some(v) = doc.start_minimized_with_windows { s.start_minimized_with_windows = v; }
    if let Some(v) = doc.native_context_menu_default { s.native_context_menu_default = v; }
    if let Some(v) = doc.restore_tabs_on_startup { s.restore_tabs_on_startup = v; }
    if let Some(v) = doc.remember_folder_sort { s.remember_folder_sort = v; }
    if let Some(v) = doc.sync_gtk_bookmarks { s.sync_gtk_bookmarks = v; }
    if let Some(v) = doc.sidebar_section_order { s.sidebar_section_order = v; }
    if let Some(v) = doc.hidden_sidebar_sections { s.hidden_sidebar_sections = v; }
    if let Some(v) = doc.collapsed_sidebar_sections { s.collapsed_sidebar_sections = v; }
    if let Some(v) = doc.quick_access_order { s.quick_access_order = v; }
    if let Some(v) = doc.quick_access_items { s.quick_access_items = v; }
    if let Some(v) = doc.hidden_quick_access { s.hidden_quick_access = v; }
    if let Some(v) = doc.pinned_folders { s.pinned_folders = v; }
    if let Some(v) = doc.network_connections { s.network_connections = v; }
    if let Some(v) = doc.details_col_name { s.details_col_name = v; }
    if let Some(v) = doc.details_col_modified { s.details_col_modified = v; }
    if let Some(v) = doc.details_col_type { s.details_col_type = v; }
    if let Some(v) = doc.details_col_size { s.details_col_size = v; }
    if let Some(v) = doc.quicklook_video_muted { s.quicklook_video_muted = v; }
    if let Some(v) = doc.quicklook_video_volume { s.quicklook_video_volume = v; }
    if let Some(v) = doc.terminal_command { s.terminal_command = v; }
    if let Some(v) = doc.editor_command { s.editor_command = v; }

    // Sectioned keys override flat keys
    if let Some(a) = doc.appearance {
        if let Some(v) = a.language { s.language = v; }
        if let Some(v) = a.theme { s.theme = v; }
        if let Some(v) = a.accent { s.accent = v; }
        if let Some(v) = a.theme_file {
            s.theme_file = (!v.trim().is_empty()).then_some(v);
        }
        if let Some(v) = a.window_backdrop { s.window_backdrop = v; }
        if let Some(v) = a.backdrop_opacity { s.backdrop_opacity = v; }
        if let Some(v) = a.icon_style { s.icon_style = v; }
        if let Some(v) = a.icon_theme { s.icon_theme = v; }
        if let Some(v) = a.font_family {
            s.font_family = (!v.trim().is_empty()).then_some(v);
        }
        if let Some(v) = a.mono_font_family {
            s.mono_font_family = (!v.trim().is_empty()).then_some(v);
        }
        if let Some(v) = a.font_size_px { s.font_size_px = v; }
        if let Some(v) = a.mono_font_size_px { s.mono_font_size_px = v; }
        if let Some(v) = a.ui_scale_pct { s.ui_scale_pct = v; }
        if let Some(v) = a.grid_item_size { s.grid_item_size = v; }
        if let Some(v) = a.animations { s.animations = v; }
        if let Some(v) = a.radius { s.radius = v; }
        if let Some(v) = a.row_radius { s.row_radius = v; }
    }

    if let Some(c) = doc.colors {
        s.colors = c;
    }

    if let Some(l) = doc.layout {
        if let Some(v) = l.size_unit { s.size_unit = v; }
        if let Some(v) = l.date_format { s.date_format = v; }
        if let Some(v) = l.default_view_mode { s.default_view_mode = v; }
        if let Some(v) = l.default_group_by { s.default_group_by = v; }
        if let Some(v) = l.show_tabs { s.show_tabs = v; }
        if let Some(v) = l.show_brand_title { s.show_brand_title = v; }
        if let Some(v) = l.show_hidden_files { s.show_hidden_files = v; }
        if let Some(v) = l.show_file_extensions { s.show_file_extensions = v; }
        if let Some(v) = l.show_sidebar { s.show_sidebar = v; }
        if let Some(v) = l.show_inspector { s.show_inspector = v; }
        if let Some(v) = l.show_file_list_scrollbar { s.show_file_list_scrollbar = v; }
        if let Some(v) = l.show_trash_in_quick_access { s.show_trash_in_quick_access = v; }
        if let Some(v) = l.show_sidebar_p2p_row { s.show_sidebar_p2p_row = v; }
        if let Some(v) = l.sidebar_section_order { s.sidebar_section_order = v; }
        if let Some(v) = l.hidden_sidebar_sections { s.hidden_sidebar_sections = v; }
        if let Some(v) = l.collapsed_sidebar_sections { s.collapsed_sidebar_sections = v; }
        if let Some(v) = l.quick_access_order { s.quick_access_order = v; }
        if let Some(v) = l.quick_access_items { s.quick_access_items = v; }
        if let Some(v) = l.hidden_quick_access { s.hidden_quick_access = v; }
        if let Some(v) = l.pinned_folders { s.pinned_folders = v; }
        if let Some(v) = l.details_col_name { s.details_col_name = v; }
        if let Some(v) = l.details_col_modified { s.details_col_modified = v; }
        if let Some(v) = l.details_col_type { s.details_col_type = v; }
        if let Some(v) = l.details_col_size { s.details_col_size = v; }
    }

    if let Some(b) = doc.behavior {
        if let Some(v) = b.language { s.language = v; }
        if let Some(v) = b.calculate_folder_sizes { s.calculate_folder_sizes = v; }
        if let Some(v) = b.use_mft_service { s.use_mft_service = v; }
        if let Some(v) = b.auto_check_updates { s.auto_check_updates = v; }
        if let Some(v) = b.replace_default_explorer { s.replace_default_explorer = v; }
        if let Some(v) = b.intercept_win_e { s.intercept_win_e = v; }
        if let Some(v) = b.win_e_new_window { s.win_e_new_window = v; }
        if let Some(v) = b.keep_running_in_background { s.keep_running_in_background = v; }
        if let Some(v) = b.start_minimized_with_windows { s.start_minimized_with_windows = v; }
        if let Some(v) = b.native_context_menu_default { s.native_context_menu_default = v; }
        if let Some(v) = b.restore_tabs_on_startup { s.restore_tabs_on_startup = v; }
        if let Some(v) = b.remember_folder_sort { s.remember_folder_sort = v; }
        if let Some(v) = b.sync_gtk_bookmarks { s.sync_gtk_bookmarks = v; }
    }

    if let Some(t) = doc.tools {
        if let Some(v) = t.terminal_command { s.terminal_command = v; }
        if let Some(v) = t.editor_command { s.editor_command = v; }
        if let Some(v) = t.quicklook_video_muted { s.quicklook_video_muted = v; }
        if let Some(v) = t.quicklook_video_volume { s.quicklook_video_volume = v; }
    }

    if let Some(kb) = doc.keybindings {
        s.keybindings = kb
            .into_iter()
            .map(|(k, v)| (k, v.into_vec()))
            .collect();
    }

    if let Some(net) = doc.network {
        s.network_connections = net;
    }
    if let Some(scripts) = doc.scripts {
        s.scripts = scripts;
    }

    s.clamp_values();
    Ok(s)
}

// ---------------------------------------------------------------------------
// Comment-Preserving TOML Writer + Starter Template
// ---------------------------------------------------------------------------

static LAST_SELF_SAVE_MS: AtomicU64 = AtomicU64::new(0);

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Marks that TExplorer itself just wrote `config.toml` so the live-reload watcher skips
/// redundant reloads caused by GUI edits.
pub fn note_self_save() {
    LAST_SELF_SAVE_MS.store(now_epoch_ms(), Ordering::Release);
}

/// Returns `true` when `config.toml` was saved by TExplorer itself within the last `window_ms`.
pub fn is_recent_self_save(window_ms: u64) -> bool {
    let last = LAST_SELF_SAVE_MS.load(Ordering::Acquire);
    if last == 0 {
        return false;
    }
    now_epoch_ms().saturating_sub(last) <= window_ms
}

/// Generates a clean, commented starter `config.toml` tailored for dotfiles & Linux/Windows ricing.
pub fn render_starter_config_toml(settings: &AppSettings) -> String {
    let mut doc = STARTER_TEMPLATE
        .parse::<DocumentMut>()
        .expect("built-in starter config.toml must be valid TOML");
    apply_settings_to_toml_doc(&mut doc, settings);
    doc.to_string()
}

/// Updates an existing `config.toml` document in-place (preserving user comments and layout)
/// or renders the starter template when `existing_raw` is `None` or unparseable.
pub fn render_settings_preserving_comments(
    existing_raw: Option<&str>,
    settings: &AppSettings,
) -> String {
    let mut doc = existing_raw
        .and_then(|raw| raw.parse::<DocumentMut>().ok())
        .unwrap_or_else(|| {
            STARTER_TEMPLATE
                .parse::<DocumentMut>()
                .expect("built-in starter config.toml must be valid TOML")
        });
    apply_settings_to_toml_doc(&mut doc, settings);
    doc.to_string()
}

fn ensure_table<'a>(doc: &'a mut DocumentMut, name: &str) -> &'a mut Table {
    if !doc.contains_key(name) || !doc[name].is_table() {
        let mut t = Table::new();
        t.set_implicit(false);
        doc[name] = Item::Table(t);
    }
    doc[name].as_table_mut().expect("table ensured above")
}

fn toml_str_array(items: impl IntoIterator<Item = String>) -> Item {
    let mut arr = Array::new();
    for s in items {
        arr.push(s);
    }
    Item::Value(TomlValue::Array(arr))
}

fn set_opt_str(table: &mut Table, key: &str, value: &Option<String>) {
    match value {
        Some(v) if !v.trim().is_empty() => {
            table[key] = toml_edit::value(v.as_str());
        }
        _ => {
            table.remove(key);
        }
    }
}

fn set_opt_hex(table: &mut Table, key: &str, value: Option<u32>) {
    match value {
        Some(c) => {
            table[key] = toml_edit::value(format_hex_color(c));
        }
        None => {
            table.remove(key);
        }
    }
}

fn apply_settings_to_toml_doc(doc: &mut DocumentMut, s: &AppSettings) {
    // [appearance]
    {
        let t = ensure_table(doc, "appearance");
        t["language"] = toml_edit::value(s.language.as_str());
        t["theme"] = toml_edit::value(s.theme.as_toml_str());
        t["accent"] = toml_edit::value(s.accent.as_toml_str());
        set_opt_str(t, "theme_file", &s.theme_file);
        t["window_backdrop"] = toml_edit::value(s.window_backdrop.as_toml_str());
        t["backdrop_opacity"] = toml_edit::value(i64::from(s.backdrop_opacity));
        t["icon_style"] = toml_edit::value(s.icon_style.as_toml_str());
        t["icon_theme"] = toml_edit::value(s.icon_theme.as_str());
        set_opt_str(t, "font_family", &s.font_family);
        set_opt_str(t, "mono_font_family", &s.mono_font_family);
        t["font_size_px"] = toml_edit::value(i64::from(s.font_size_px));
        t["mono_font_size_px"] = toml_edit::value(i64::from(s.mono_font_size_px));
        t["ui_scale_pct"] = toml_edit::value(i64::from(s.ui_scale_pct));
        t["grid_item_size"] = toml_edit::value(i64::from(s.grid_item_size));
        t["animations"] = toml_edit::value(s.animations.as_toml_str());
        t["radius"] = toml_edit::value(i64::from(s.radius));
        t["row_radius"] = toml_edit::value(i64::from(s.row_radius));
    }

    // [colors] — only write keys that are actually overridden (preserve commented examples)
    if !s.colors.is_empty() || doc.contains_key("colors") {
        let t = ensure_table(doc, "colors");
        set_opt_hex(t, "bg_base", s.colors.bg_base);
        set_opt_hex(t, "bg_surface", s.colors.bg_surface);
        set_opt_hex(t, "bg_elevated", s.colors.bg_elevated);
        set_opt_hex(t, "bg_hover", s.colors.bg_hover);
        set_opt_hex(t, "border_subtle", s.colors.border_subtle);
        set_opt_hex(t, "border", s.colors.border);
        set_opt_hex(t, "resize_hover", s.colors.resize_hover);
        set_opt_hex(t, "text_primary", s.colors.text_primary);
        set_opt_hex(t, "text_secondary", s.colors.text_secondary);
        set_opt_hex(t, "text_muted", s.colors.text_muted);
        set_opt_hex(t, "accent", s.colors.accent);
        set_opt_hex(t, "accent_hover", s.colors.accent_hover);
        set_opt_hex(t, "accent_active", s.colors.accent_active);
        set_opt_hex(t, "accent_fg", s.colors.accent_fg);
        set_opt_hex(t, "status_success", s.colors.status_success);
        set_opt_hex(t, "status_warning", s.colors.status_warning);
        set_opt_hex(t, "status_error", s.colors.status_error);
        set_opt_hex(t, "status_info", s.colors.status_info);
        set_opt_hex(t, "status_violet", s.colors.status_violet);
        set_opt_hex(t, "media_video", s.colors.media_video);
        set_opt_hex(t, "media_audio", s.colors.media_audio);
        set_opt_hex(t, "syntax_keyword", s.colors.syntax_keyword);
        set_opt_hex(t, "syntax_string", s.colors.syntax_string);
        set_opt_hex(t, "syntax_comment", s.colors.syntax_comment);
        set_opt_hex(t, "syntax_type", s.colors.syntax_type);
        set_opt_hex(t, "syntax_number", s.colors.syntax_number);
        set_opt_hex(t, "danger_hover", s.colors.danger_hover);
        set_opt_hex(t, "danger_active", s.colors.danger_active);
        set_opt_hex(t, "danger_fg", s.colors.danger_fg);
    }

    // [layout]
    {
        let t = ensure_table(doc, "layout");
        t["size_unit"] = toml_edit::value(s.size_unit.as_toml_str());
        t["date_format"] = toml_edit::value(s.date_format.as_toml_str());
        t["default_view_mode"] = toml_edit::value(s.default_view_mode.as_toml_str());
        t["default_group_by"] = toml_edit::value(s.default_group_by.as_toml_str());
        t["show_tabs"] = toml_edit::value(s.show_tabs);
        t["show_brand_title"] = toml_edit::value(s.show_brand_title);
        t["show_hidden_files"] = toml_edit::value(s.show_hidden_files);
        t["show_file_extensions"] = toml_edit::value(s.show_file_extensions);
        t["show_sidebar"] = toml_edit::value(s.show_sidebar);
        t["show_inspector"] = toml_edit::value(s.show_inspector);
        t["show_file_list_scrollbar"] = toml_edit::value(s.show_file_list_scrollbar);
        t["show_trash_in_quick_access"] = toml_edit::value(s.show_trash_in_quick_access);
        t["show_sidebar_p2p_row"] = toml_edit::value(s.show_sidebar_p2p_row);
        t["details_col_name"] = toml_edit::value(i64::from(s.details_col_name));
        t["details_col_modified"] = toml_edit::value(i64::from(s.details_col_modified));
        t["details_col_type"] = toml_edit::value(i64::from(s.details_col_type));
        t["details_col_size"] = toml_edit::value(i64::from(s.details_col_size));
        t["sidebar_section_order"] = toml_str_array(
            s.normalized_sidebar_order()
                .iter()
                .map(|sec| sec.as_toml_str().to_string()),
        );
        t["hidden_sidebar_sections"] = toml_str_array(
            s.hidden_sidebar_sections
                .iter()
                .filter(|sec| **sec != SidebarSection::Pinned)
                .map(|sec| sec.as_toml_str().to_string()),
        );
        t["collapsed_sidebar_sections"] = toml_str_array(
            s.collapsed_sidebar_sections
                .iter()
                .filter(|sec| **sec != SidebarSection::Pinned)
                .map(|sec| sec.as_toml_str().to_string()),
        );
        t["quick_access_order"] = toml_str_array(
            s.quick_access_order
                .iter()
                .filter_map(|k| serde_json::to_value(k).ok())
                .filter_map(|v| v.as_str().map(ToOwned::to_owned)),
        );
        if s.quick_access_items.is_empty() {
            t.remove("quick_access_items");
        } else {
            t["quick_access_items"] = toml_str_array(
                s.quick_access_items
                    .iter()
                    .map(QuickAccessItem::to_toml_token),
            );
        }
        t["hidden_quick_access"] = toml_str_array(
            s.hidden_quick_access
                .iter()
                .filter_map(|k| serde_json::to_value(k).ok())
                .filter_map(|v| v.as_str().map(ToOwned::to_owned)),
        );
        t["pinned_folders"] = toml_str_array(
            s.pinned_folders
                .iter()
                .map(|p| p.to_string_lossy().into_owned()),
        );
    }

    // [behavior]
    {
        let t = ensure_table(doc, "behavior");
        t["calculate_folder_sizes"] = toml_edit::value(s.calculate_folder_sizes);
        t["use_mft_service"] = toml_edit::value(s.use_mft_service);
        t["auto_check_updates"] = toml_edit::value(s.auto_check_updates);
        t["replace_default_explorer"] = toml_edit::value(s.replace_default_explorer);
        t["intercept_win_e"] = toml_edit::value(s.intercept_win_e);
        t["win_e_new_window"] = toml_edit::value(s.win_e_new_window);
        t["keep_running_in_background"] = toml_edit::value(s.keep_running_in_background);
        t["start_minimized_with_windows"] = toml_edit::value(s.start_minimized_with_windows);
        t["native_context_menu_default"] = toml_edit::value(s.native_context_menu_default);
        t["restore_tabs_on_startup"] = toml_edit::value(s.restore_tabs_on_startup);
        t["remember_folder_sort"] = toml_edit::value(s.remember_folder_sort);
        t["sync_gtk_bookmarks"] = toml_edit::value(s.sync_gtk_bookmarks);
    }

    // [tools]
    {
        let t = ensure_table(doc, "tools");
        t["terminal_command"] = toml_edit::value(s.terminal_command.as_str());
        t["editor_command"] = toml_edit::value(s.editor_command.as_str());
        t["quicklook_video_muted"] = toml_edit::value(s.quicklook_video_muted);
        t["quicklook_video_volume"] = toml_edit::value(i64::from(s.quicklook_video_volume));
    }

    // [keybindings] — only write custom overrides so default config stays clean
    if s.keybindings.is_empty() {
        doc.remove("keybindings");
    } else {
        let mut tbl = Table::new();
        tbl.set_implicit(false);
        for (k, bindings) in &s.keybindings {
            if bindings.len() == 1 {
                tbl[k.as_str()] = toml_edit::value(bindings[0].as_str());
            } else {
                tbl[k.as_str()] = toml_str_array(bindings.iter().cloned());
            }
        }
        doc["keybindings"] = Item::Table(tbl);
    }

    // [[network]]
    if s.network_connections.is_empty() {
        doc.remove("network");
    } else if let Ok(serialized) = toml::to_string(&NetworkWrapper {
        network: &s.network_connections,
    }) && let Ok(parsed) = serialized.parse::<DocumentMut>()
        && let Some(item) = parsed.get("network")
    {
        doc["network"] = item.clone();
    }

    // [[scripts]]
    if s.scripts.is_empty() {
        doc.remove("scripts");
    } else {
        let mut arr = ArrayOfTables::new();
        for sc in &s.scripts {
            let mut tbl = Table::new();
            tbl["name"] = toml_edit::value(sc.name.as_str());
            tbl["command"] = toml_edit::value(sc.command.as_str());
            if !sc.args.is_empty() {
                tbl["args"] = toml_str_array(sc.args.iter().cloned());
            }
            if !sc.extensions.is_empty() {
                tbl["extensions"] = toml_str_array(sc.extensions.iter().cloned());
            }
            tbl["target"] = toml_edit::value(sc.target.as_toml_str());
            if sc.terminal {
                tbl["terminal"] = toml_edit::value(true);
            }
            if sc.confirm {
                tbl["confirm"] = toml_edit::value(true);
            }
            arr.push(tbl);
        }
        doc["scripts"] = Item::ArrayOfTables(arr);
    }
}

#[derive(Serialize)]
struct NetworkWrapper<'a> {
    network: &'a [NetworkConnection],
}

const STARTER_TEMPLATE: &str = r###"# ==============================================================================
# TExplorer Configuration (Live-Reloaded)
# ==============================================================================
# Linux:   ~/.config/texplorer/config.toml  ($XDG_CONFIG_HOME/texplorer/config.toml)
# Windows: %APPDATA%\TExplorer\config.toml
#
# Save this file in any editor (Neovim, VS Code, Nano, etc.) to reload colors,
# typography, layout, and scripts instantly without restarting TExplorer.
# Changes made in the Settings UI preserve your comments in this file.

[appearance]
# UI language: "en" (default) | "es" | "pt-BR" | "fr" | "de" | "zh-CN" | "auto"
language = "en"
# Preset: "files_system" | "files_dark" | "files_light" | "obsidian_dark"
theme = "files_system"
# Accent: "files_blue" | "files_cobalt" | "files_teal" | "emerald" | "violet" | "monochrome"
accent = "files_blue"
# Optional external TOML palette file (relative to config dir or absolute, supports ~/):
# Ideal for Catppuccin, Gruvbox, Tokyo Night, pywal, or matugen templates!
# theme_file = "themes/catppuccin-mocha.toml"
# Backdrop (Windows): "none" | "acrylic" | "mica" | "mica_alt" | "transparent"
window_backdrop = "none"
backdrop_opacity = 78
# Icons: "system_files" | "system_all" | "minimal"
icon_style = "system_files"
# Linux Freedesktop icon theme ("auto" follows GTK/KDE, or e.g. "Papirus-Dark", "Adwaita")
icon_theme = "auto"
# Optional font overrides (uncomment to customize):
# font_family = "Inter"
# mono_font_family = "JetBrainsMono Nerd Font"
font_size_px = 15
mono_font_size_px = 13
# UI scale percentage (75..=150, default 100)
ui_scale_pct = 100
# Grid tile size in pixels (80..=180, default 116)
grid_item_size = 116
# UI animations: "full" | "reduced" | "off" (also accepts true / false)
animations = "full"
# Corner radius in pixels
radius = 4
row_radius = 6

[colors]
# Uncomment any hex color below to override the active theme / theme_file:
# bg_base = "#1e1e2e"
# bg_surface = "#181825"
# bg_elevated = "#313244"
# bg_hover = "#45475a"
# border_subtle = "#313244"
# border = "#45475a"
# text_primary = "#cdd6f4"
# text_secondary = "#bac2de"
# text_muted = "#6c7086"
# accent = "#89b4fa"
# accent_hover = "#b4befe"
# accent_fg = "#11111b"
# status_success = "#a6e3a1"
# status_warning = "#f9e2af"
# status_error = "#f38ba8"
# status_info = "#89dceb"

[layout]
# size_unit: "binary" (KiB/MiB/GiB) | "decimal" (KB/MB/GB)
size_unit = "binary"
# date_format: "iso" (YYYY-MM-DD) | "dmy" (DD/MM/YYYY) | "mdy" (MM/DD/YYYY) | "auto"
date_format = "iso"
# default_view_mode: "details" | "grid" | "compact"
default_view_mode = "details"
# default_group_by: "none" | "type" | "date_modified"
default_group_by = "none"
show_tabs = true
show_brand_title = true
show_hidden_files = false
show_file_extensions = true
show_sidebar = true
show_inspector = false
show_file_list_scrollbar = true
show_trash_in_quick_access = true
show_sidebar_p2p_row = false

[behavior]
calculate_folder_sizes = true
use_mft_service = true
auto_check_updates = true
restore_tabs_on_startup = true
remember_folder_sort = true
sync_gtk_bookmarks = true

[tools]
terminal_command = "wt.exe"
editor_command = "code"
quicklook_video_muted = true
quicklook_video_volume = 70

# Optional keyboard shortcut overrides (live-reloaded, also editable in Settings -> Shortcuts):
# [keybindings]
# copy_to_opposite_pane = "f5"
# move_to_opposite_pane = "f6"
# refresh_pane = "ctrl-r"

# Custom context-menu scripts can be placed as executables in <config_dir>/scripts/
# OR declared explicitly below:
# [[scripts]]
# name = "Optimize PNG"
# command = "oxipng"
# args = ["-o", "4"]
# extensions = ["png"]
# target = "files"       # "any" | "files" | "folders" | "background"
# terminal = false
# confirm = false
"###;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors_in_multiple_formats() {
        assert_eq!(parse_hex_color("#1e1e2e").unwrap(), 0x1e1e2e);
        assert_eq!(parse_hex_color("50C0FF").unwrap(), 0x50c0ff);
        assert_eq!(parse_hex_color("0x34d399").unwrap(), 0x34d399);
        assert_eq!(parse_hex_color("#abc").unwrap(), 0xaabbcc);
        assert!(parse_hex_color("not-a-color").is_err());
        assert_eq!(format_hex_color(0x50c0ff), "#50c0ff");
    }

    #[test]
    fn parses_sectioned_config_toml_with_colors_and_scripts() {
        let raw = r##"
[appearance]
theme = "obsidian_dark"
accent = "violet"
theme_file = "themes/catppuccin.toml"
icon_theme = "Papirus-Dark"
font_family = "Inter"
mono_font_family = "JetBrainsMono Nerd Font"
font_size_px = 16
ui_scale_pct = 110
grid_item_size = 140
radius = 8
row_radius = 10

[colors]
bg_base = "#1e1e2e"
accent = "#cba6f7"
syntax_keyword = "#f38ba8"

[layout]
default_view_mode = "grid"
default_group_by = "date_modified"
show_hidden_files = true

[tools]
terminal_command = "kitty"
editor_command = "nvim"

[[scripts]]
name = "Compress Image"
command = "oxipng"
args = ["-o", "4"]
extensions = ["png"]
target = "files"
terminal = true
"##;
        let s = parse_config_toml(raw).unwrap();
        assert_eq!(s.theme, ThemePreset::ObsidianDark);
        assert_eq!(s.accent, AccentPreset::Violet);
        assert_eq!(s.theme_file.as_deref(), Some("themes/catppuccin.toml"));
        assert_eq!(s.icon_theme, "Papirus-Dark");
        assert_eq!(s.font_family.as_deref(), Some("Inter"));
        assert_eq!(s.mono_font_family.as_deref(), Some("JetBrainsMono Nerd Font"));
        assert_eq!(s.font_size_px, 16);
        assert_eq!(s.ui_scale_pct, 110);
        assert_eq!(s.grid_item_size, 140);
        assert_eq!(s.radius, 8);
        assert_eq!(s.row_radius, 10);
        assert_eq!(s.colors.bg_base, Some(0x1e1e2e));
        assert_eq!(s.colors.accent, Some(0xcba6f7));
        assert_eq!(s.colors.syntax_keyword, Some(0xf38ba8));
        assert_eq!(s.default_view_mode, ViewMode::Grid);
        assert_eq!(s.default_group_by, GroupBy::DateModified);
        assert!(s.show_hidden_files);
        assert_eq!(s.terminal_command, "kitty");
        assert_eq!(s.editor_command, "nvim");
        assert_eq!(s.scripts.len(), 1);
        assert_eq!(s.scripts[0].name, "Compress Image");
        assert!(s.scripts[0].terminal);
    }

    #[test]
    fn preserves_user_comments_when_saving_from_gui() {
        let initial = r##"
# My custom Hyprland dotfile comment
[appearance]
theme = "files_dark"
# Keep this comment right above accent!
accent = "files_blue"

[colors]
# Catppuccin base
bg_base = "#1e1e2e"
"##;
        let mut settings = parse_config_toml(initial).unwrap();
        settings.accent = AccentPreset::Emerald;
        settings.ui_scale_pct = 115;

        let updated = render_settings_preserving_comments(Some(initial), &settings);
        assert!(updated.contains("# My custom Hyprland dotfile comment"));
        assert!(updated.contains("# Keep this comment right above accent!"));
        assert!(updated.contains("# Catppuccin base"));
        let reparsed = parse_config_toml(&updated).unwrap();
        assert_eq!(reparsed.accent, AccentPreset::Emerald);
        assert_eq!(reparsed.ui_scale_pct, 115);
        assert_eq!(reparsed.colors.bg_base, Some(0x1e1e2e));
    }

    #[test]
    fn starter_template_round_trips_cleanly() {
        let defaults = AppSettings::default();
        let toml_text = render_starter_config_toml(&defaults);
        let parsed = parse_config_toml(&toml_text).unwrap();
        assert_eq!(parsed, defaults);
    }

    #[test]
    fn merges_external_theme_file_under_inline_colors() {
        let dir = std::env::temp_dir().join(format!(
            "texplorer-theme-test-{}",
            uuid::Uuid::new_v4()
        ));
        let themes = dir.join("themes");
        std::fs::create_dir_all(&themes).unwrap();
        std::fs::write(
            themes.join("mocha.toml"),
            "name = \"Catppuccin Mocha\"\nmode = \"dark\"\n[colors]\nbg_base = \"#1e1e2e\"\naccent = \"#89b4fa\"\n",
        )
        .unwrap();

        let settings = AppSettings {
            theme_file: Some("themes/mocha.toml".to_string()),
            colors: ColorOverrides {
                accent: Some(0xf5c2e7), // Inline override beats theme_file
                ..Default::default()
            },
            ..Default::default()
        };

        let (colors, mode, name, path, err) = resolve_effective_colors(&settings, &dir);
        assert!(err.is_none());
        assert_eq!(mode, Some(true));
        assert_eq!(name.as_deref(), Some("Catppuccin Mocha"));
        assert!(path.is_some());
        assert_eq!(colors.bg_base, Some(0x1e1e2e));
        assert_eq!(colors.accent, Some(0xf5c2e7));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_animation_mode_strings_and_booleans() {
        let off_bool = parse_config_toml("[appearance]\nanimations = false\n").unwrap();
        assert_eq!(off_bool.animations, AnimationMode::Off);
        let on_bool = parse_config_toml("animations = true\n").unwrap();
        assert_eq!(on_bool.animations, AnimationMode::Full);
        let reduced = parse_config_toml("[appearance]\nanimations = \"reduced\"\n").unwrap();
        assert_eq!(reduced.animations, AnimationMode::Reduced);
    }

    #[test]
    fn parses_trash_quick_access_toggle_and_legacy_pinned_section() {
        let parsed = parse_config_toml(
            "[layout]\nshow_file_list_scrollbar = false\nshow_trash_in_quick_access = false\nsidebar_section_order = [\"pinned\", \"drives\", \"quick_access\"]\n",
        )
        .unwrap();
        assert!(!parsed.show_file_list_scrollbar);
        assert!(!parsed.show_trash_in_quick_access);
        assert_eq!(
            parsed.normalized_sidebar_order(),
            vec![
                SidebarSection::Drives,
                SidebarSection::QuickAccess,
                SidebarSection::Network,
                SidebarSection::LinuxWsl,
            ]
        );

        let unified = parse_config_toml(
            "[layout]\npinned_folders = [\"C:\\\\Projects\"]\nquick_access_items = [\"known:desktop\", \"pinned:C:\\\\Projects\", \"trash\", \"known:downloads\"]\n",
        )
        .unwrap();
        assert_eq!(unified.quick_access_items.len(), 4);
        assert_eq!(unified.quick_access_items[1], QuickAccessItem::Pinned(PathBuf::from(r"C:\Projects")));
        assert_eq!(unified.quick_access_items[2], QuickAccessItem::Trash);
    }

    #[test]
    fn parses_and_round_trips_custom_keybindings_section() {
        let mut s = parse_config_toml(
            "[keybindings]\ncopy_to_opposite_pane = \"F5\"\nmove_to_opposite_pane = [\"F6\"]\nrefresh_pane = \"Ctrl+R\"\n",
        )
        .unwrap();
        assert_eq!(
            s.effective_shortcuts(crate::ShortcutAction::CopyToOppositePane),
            vec!["f5"]
        );
        assert_eq!(
            s.effective_shortcuts(crate::ShortcutAction::MoveToOppositePane),
            vec!["f6"]
        );
        assert_eq!(
            s.effective_shortcuts(crate::ShortcutAction::RefreshPane),
            vec!["ctrl-r"]
        );
        assert_eq!(s.active_shortcut_preset(), None);
        s.apply_shortcut_preset(crate::ShortcutPreset::Commander);
        assert_eq!(
            s.active_shortcut_preset(),
            Some(crate::ShortcutPreset::Commander)
        );
        let serialized = render_settings_preserving_comments(None, &s);
        let reparsed = parse_config_toml(&serialized).unwrap();
        assert_eq!(reparsed.keybindings, s.keybindings);

        // Assigning F5 back to Refresh cleanly removes it from CopyToOppositePane.
        let conflict = s
            .assign_shortcut(crate::ShortcutAction::RefreshPane, "F5")
            .unwrap();
        assert_eq!(conflict, Some(crate::ShortcutAction::CopyToOppositePane));
        assert!(
            s.effective_shortcuts(crate::ShortcutAction::CopyToOppositePane)
                .is_empty()
        );
    }
}
