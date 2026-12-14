#![allow(dead_code)]

use texplorer_core::{
    AccentPreset, AnimationMode, GroupBy, IconStyle, KnownFolderKind, ShortcutGroup,
    SidebarSection, SizeUnit, SortColumn, ThemePreset, ViewMode, WindowBackdrop,
};

/// Metadata describing one built-in UI translation bundled in `crates/texplorer-app/locales/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageInfo {
    pub code: &'static str,
    pub native_name: &'static str,
    pub english_name: &'static str,
}

/// Ordered list of supported UI languages. English (`"en"`) is always first and is the universal default.
pub const SUPPORTED_LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo {
        code: "en",
        native_name: "English",
        english_name: "English",
    },
    LanguageInfo {
        code: "es",
        native_name: "Español",
        english_name: "Spanish",
    },
    LanguageInfo {
        code: "pt-BR",
        native_name: "Português (Brasil)",
        english_name: "Portuguese (Brazil)",
    },
    LanguageInfo {
        code: "fr",
        native_name: "Français",
        english_name: "French",
    },
    LanguageInfo {
        code: "de",
        native_name: "Deutsch",
        english_name: "German",
    },
    LanguageInfo {
        code: "zh-CN",
        native_name: "简体中文",
        english_name: "Chinese (Simplified)",
    },
];

/// Normalizes a user-configured or OS-reported locale tag to one of our bundled locale codes,
/// falling back cleanly to `"en"` if unsupported.
pub fn match_supported_locale(raw: &str) -> &'static str {
    let norm = raw.trim().replace('_', "-").to_ascii_lowercase();
    if norm.is_empty() || norm == "en" || norm.starts_with("en-") {
        return "en";
    }
    if norm == "es" || norm.starts_with("es-") {
        return "es";
    }
    if norm == "pt" || norm.starts_with("pt-") {
        return "pt-BR";
    }
    if norm == "fr" || norm.starts_with("fr-") {
        return "fr";
    }
    if norm == "de" || norm.starts_with("de-") {
        return "de";
    }
    if norm == "zh" || norm.starts_with("zh-") {
        return "zh-CN";
    }
    "en"
}

/// Resolves the configured `language` setting (`"en"` default, `"auto"` opt-in, or an explicit code)
/// into the active bundled locale code.
pub fn resolve_effective_locale(setting: &str) -> &'static str {
    let trimmed = setting.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        let detected = sys_locale::get_locale().unwrap_or_else(|| "en".to_string());
        return match_supported_locale(&detected);
    }
    match_supported_locale(trimmed)
}

/// Applies the configured language globally across both `texplorer-app` (`rust_i18n`) and
/// `gpui-component`'s built-in widget menus. Returns the active resolved locale code.
pub fn apply_language_setting(setting: &str) -> &'static str {
    let resolved = resolve_effective_locale(setting);
    rust_i18n::set_locale(resolved);
    gpui_kit::component::set_locale(resolved);
    resolved
}

/// Returns human-friendly language metadata for a resolved locale code (defaults to English).
pub fn language_info(code: &str) -> &'static LanguageInfo {
    let resolved = match_supported_locale(code);
    SUPPORTED_LANGUAGES
        .iter()
        .find(|info| info.code == resolved)
        .unwrap_or(&SUPPORTED_LANGUAGES[0])
}

/// Looks up a translation key in the active locale (falling back to English if missing).
#[inline]
pub fn tr(key: &str) -> String {
    rust_i18n::t!(key).into_owned()
}

/// Looks up a translation key and replaces a single `%{name}` placeholder.
#[inline]
pub fn tr1(key: &str, name: &str, value: impl std::fmt::Display) -> String {
    rust_i18n::t!(key).replace(&format!("%{{{name}}}"), &value.to_string())
}

/// Looks up a translation key and replaces two `%{name}` placeholders.
#[inline]
pub fn tr2(
    key: &str,
    n1: &str,
    v1: impl std::fmt::Display,
    n2: &str,
    v2: impl std::fmt::Display,
) -> String {
    rust_i18n::t!(key)
        .replace(&format!("%{{{n1}}}"), &v1.to_string())
        .replace(&format!("%{{{n2}}}"), &v2.to_string())
}

/// Looks up a translation key and replaces three `%{name}` placeholders.
#[inline]
pub fn tr3(
    key: &str,
    n1: &str,
    v1: impl std::fmt::Display,
    n2: &str,
    v2: impl std::fmt::Display,
    n3: &str,
    v3: impl std::fmt::Display,
) -> String {
    rust_i18n::t!(key)
        .replace(&format!("%{{{n1}}}"), &v1.to_string())
        .replace(&format!("%{{{n2}}}"), &v2.to_string())
        .replace(&format!("%{{{n3}}}"), &v3.to_string())
}

pub fn theme_preset_label(preset: ThemePreset) -> String {
    tr(match preset {
        ThemePreset::FilesSystem => "settings.theme_files_system",
        ThemePreset::FilesDark => "settings.theme_files_dark",
        ThemePreset::FilesLight => "settings.theme_files_light",
        ThemePreset::ObsidianDark => "settings.theme_obsidian_dark",
    })
}

pub fn accent_preset_label(accent: AccentPreset) -> String {
    tr(match accent {
        AccentPreset::FilesBlue => "settings.accent_files_blue",
        AccentPreset::FilesCobalt => "settings.accent_files_cobalt",
        AccentPreset::FilesTeal => "settings.accent_files_teal",
        AccentPreset::Emerald => "settings.accent_emerald",
        AccentPreset::Violet => "settings.accent_violet",
        AccentPreset::Monochrome => "settings.accent_monochrome",
    })
}

pub fn backdrop_label(b: WindowBackdrop) -> String {
    tr(match b {
        WindowBackdrop::None => "settings.backdrop_none",
        WindowBackdrop::Acrylic => "settings.backdrop_acrylic",
        WindowBackdrop::Mica => "settings.backdrop_mica",
        WindowBackdrop::MicaAlt => "settings.backdrop_mica_alt",
        WindowBackdrop::Transparent => "settings.backdrop_transparent",
    })
}

pub fn backdrop_desc(b: WindowBackdrop) -> String {
    tr(match b {
        WindowBackdrop::None => "settings.backdrop_none_desc",
        WindowBackdrop::Acrylic => "settings.backdrop_acrylic_desc",
        WindowBackdrop::Mica => "settings.backdrop_mica_desc",
        WindowBackdrop::MicaAlt => "settings.backdrop_mica_alt_desc",
        WindowBackdrop::Transparent => "settings.backdrop_transparent_desc",
    })
}

pub fn animation_mode_label(mode: AnimationMode) -> String {
    tr(match mode {
        AnimationMode::Full => "settings.anim_full",
        AnimationMode::Reduced => "settings.anim_reduced",
        AnimationMode::Off => "settings.anim_off",
    })
}

pub fn animation_mode_desc(mode: AnimationMode) -> String {
    tr(match mode {
        AnimationMode::Full => "settings.anim_full_desc",
        AnimationMode::Reduced => "settings.anim_reduced_desc",
        AnimationMode::Off => "settings.anim_off_desc",
    })
}

pub fn icon_style_label(style: IconStyle) -> String {
    tr(match style {
        IconStyle::SystemFiles => "settings.icon_system_files",
        IconStyle::SystemAll => "settings.icon_system_all",
        IconStyle::Minimal => "settings.icon_minimal",
    })
}

pub fn size_unit_label(unit: SizeUnit) -> String {
    tr(match unit {
        SizeUnit::Binary => "settings.size_binary",
        SizeUnit::Decimal => "settings.size_decimal",
    })
}

pub fn view_mode_label(mode: ViewMode) -> String {
    tr(match mode {
        ViewMode::Details => "view.details",
        ViewMode::Grid => "view.grid",
        ViewMode::Compact => "view.compact",
    })
}

pub fn group_by_label(group: GroupBy) -> String {
    tr(match group {
        GroupBy::None => "view.group_none",
        GroupBy::Type => "view.group_type",
        GroupBy::DateModified => "view.group_date",
    })
}

pub fn sort_column_label(col: SortColumn) -> String {
    tr(match col {
        SortColumn::Name => "sort.name",
        SortColumn::Modified => "sort.modified",
        SortColumn::Type => "sort.type",
        SortColumn::Size => "sort.size",
    })
}

pub fn sidebar_section_label(sec: SidebarSection) -> String {
    tr(match sec {
        SidebarSection::QuickAccess => "nav.quick_access",
        SidebarSection::Pinned => "nav.pinned",
        SidebarSection::Drives => "nav.drives",
        SidebarSection::Network => "nav.network",
        SidebarSection::LinuxWsl => "nav.linux_wsl",
    })
}

pub fn sidebar_section_header(sec: SidebarSection) -> String {
    tr(match sec {
        SidebarSection::QuickAccess => "nav.quick_access_header",
        SidebarSection::Pinned => "nav.pinned_header",
        SidebarSection::Drives => "nav.drives_header",
        SidebarSection::Network => "nav.network_header",
        SidebarSection::LinuxWsl => "nav.linux_wsl_header",
    })
}

pub fn known_folder_label(kind: KnownFolderKind) -> String {
    tr(match kind {
        KnownFolderKind::Desktop => "nav.known_desktop",
        KnownFolderKind::Downloads => "nav.known_downloads",
        KnownFolderKind::Documents => "nav.known_documents",
        KnownFolderKind::Pictures => "nav.known_pictures",
        KnownFolderKind::Music => "nav.known_music",
        KnownFolderKind::Videos => "nav.known_videos",
        KnownFolderKind::UserHome => "nav.known_user_home",
    })
}

pub fn shortcut_group_label(group: ShortcutGroup) -> String {
    tr(match group {
        ShortcutGroup::Navigation => "settings.shortcuts_group_navigation",
        ShortcutGroup::TabsAndPanes => "settings.shortcuts_group_panes_tabs",
        ShortcutGroup::FilesAndClipboard => "settings.shortcuts_group_files",
        ShortcutGroup::SearchAndTools | ShortcutGroup::ViewAndWindow => {
            "settings.shortcuts_group_view_tools"
        }
    })
}

pub fn trash_label() -> String {
    if cfg!(target_os = "windows") {
        tr("nav.recycle_bin")
    } else {
        tr("nav.trash")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn extract_yaml_leaf_keys(raw: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let mut section = String::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if !line.starts_with(' ') && trimmed.ends_with(':') {
                section = trimmed.trim_end_matches(':').trim_matches('"').to_string();
                continue;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim().trim_matches('"');
                let full_key = if section.is_empty() {
                    key.to_string()
                } else {
                    format!("{section}.{key}")
                };
                out.insert(full_key, v.trim().to_string());
            }
        }
        out
    }

    fn extract_placeholders(value: &str) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        let mut rest = value;
        while let Some(start) = rest.find("%{") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find('}') {
                set.insert(after[..end].to_string());
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        set
    }

    #[test]
    fn default_language_is_english_and_normalizes_codes() {
        assert_eq!(texplorer_core::AppSettings::default().language, "en");
        assert_eq!(resolve_effective_locale(""), "en");
        assert_eq!(resolve_effective_locale("en"), "en");
        assert_eq!(resolve_effective_locale("en-US"), "en");
        assert_eq!(resolve_effective_locale("es-CL"), "es");
        assert_eq!(resolve_effective_locale("pt_BR"), "pt-BR");
        assert_eq!(resolve_effective_locale("pt"), "pt-BR");
        assert_eq!(resolve_effective_locale("fr-CA"), "fr");
        assert_eq!(resolve_effective_locale("de-AT"), "de");
        assert_eq!(resolve_effective_locale("zh_CN"), "zh-CN");
        assert_eq!(resolve_effective_locale("unknown-lang"), "en");
    }

    #[test]
    fn all_locale_files_match_english_keys_and_placeholders() {
        let locales_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let en_raw = std::fs::read_to_string(locales_dir.join("en.yml")).expect("read en.yml");
        let en_keys = extract_yaml_leaf_keys(&en_raw);
        assert!(
            en_keys.len() >= 150,
            "expected comprehensive en.yml keys, found {}",
            en_keys.len()
        );

        for lang in SUPPORTED_LANGUAGES {
            let path = locales_dir.join(format!("{}.yml", lang.code));
            let raw = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
            let keys = extract_yaml_leaf_keys(&raw);

            let missing: Vec<&String> = en_keys
                .keys()
                .filter(|k| !keys.contains_key(*k))
                .collect();
            let extra: Vec<&String> = keys
                .keys()
                .filter(|k| !en_keys.contains_key(*k))
                .collect();
            assert!(
                missing.is_empty(),
                "locale {} is missing keys: {:?}",
                lang.code,
                missing
            );
            assert!(
                extra.is_empty(),
                "locale {} has extra keys: {:?}",
                lang.code,
                extra
            );

            for (k, en_val) in &en_keys {
                let loc_val = &keys[k];
                assert_eq!(
                    extract_placeholders(en_val),
                    extract_placeholders(loc_val),
                    "placeholder mismatch in locale {} for key {}",
                    lang.code,
                    k
                );
            }
        }
    }

    #[test]
    fn rust_i18n_switches_locales_live() {
        assert_eq!(apply_language_setting("en"), "en");
        assert_eq!(tr("settings.cat_language"), "Language");

        assert_eq!(apply_language_setting("es"), "es");
        assert_eq!(tr("settings.cat_language"), "Idioma");

        assert_eq!(apply_language_setting("pt-BR"), "pt-BR");
        assert_eq!(tr("settings.title"), "Configurações");

        assert_eq!(apply_language_setting("fr"), "fr");
        assert_eq!(tr("settings.title"), "Paramètres");

        assert_eq!(apply_language_setting("de"), "de");
        assert_eq!(tr("settings.title"), "Einstellungen");

        assert_eq!(apply_language_setting("zh-CN"), "zh-CN");
        assert_eq!(tr("settings.title"), "设置");

        // Restore English default at end of test
        apply_language_setting("en");
    }
}
