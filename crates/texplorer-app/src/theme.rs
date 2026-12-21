use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::{
    AnyView, App, Axis, ElementId, Entity, Hsla, MouseButton, SharedString, Window,
    WindowBackgroundAppearance,
    assets::IconName as LucideIcon,
    base::{ResizeHandleContext, ResizeHandleRenderer, ResizeHandleState},
    component::{
        Theme, ThemeMode,
        input::{Input, InputState},
        tooltip::Tooltip,
    },
    div, hsla,
    prelude::*,
    px, rgb, transparent_black,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use texplorer_core::{
    AccentPreset, AppSettings, ColorOverrides, DateFormat, DriveKind, FileKind, KnownFolderKind,
    SizeUnit, ThemePreset, WindowBackdrop,
};
use texplorer_platform::apply_window_backdrop;

pub const RADIUS_ROW: f32 = 6.;
pub const RADIUS_CONTROL: f32 = 4.;

/// Computes the effective GPUI root `rem` / UI font size from `settings.font_size_px`
/// scaled by `settings.ui_scale_pct` (`75..=150`).
///
/// `gpui-component`'s `Root::render` calls `window.set_rem_size(cx.theme().font_size)` every frame,
/// so both `Theme::font_size` and `window.set_rem_size` must use this exact value.
#[inline]
pub fn effective_rem_size(settings: &AppSettings) -> f32 {
    let base = f32::from(settings.font_size_px.clamp(10, 28)) + 0.5;
    let scale = f32::from(settings.ui_scale_pct.clamp(75, 150)) / 100.0;
    (base * scale).clamp(10.0, 32.0)
}

/// Computes the effective monospace font size scaled by `settings.ui_scale_pct`.
#[inline]
pub fn effective_mono_font_size(settings: &AppSettings) -> f32 {
    let base = f32::from(settings.mono_font_size_px.clamp(9, 26)) + 0.5;
    let scale = f32::from(settings.ui_scale_pct.clamp(75, 150)) / 100.0;
    (base * scale).clamp(9.0, 28.0)
}

/// Adjusts the brightness of a `0x00RRGGBB` color by `delta` (`-1.0..=1.0`) for auto-derived
/// hover/active accent states when a user overrides only `[colors].accent` in `config.toml`.
fn shift_hex_luminance(hex: u32, delta: f32) -> u32 {
    let r = ((hex >> 16) & 0xff) as f32;
    let g = ((hex >> 8) & 0xff) as f32;
    let b = (hex & 0xff) as f32;
    let adj = |ch: f32| -> u32 {
        let next = if delta >= 0.0 {
            ch + (255.0 - ch) * delta
        } else {
            ch * (1.0 + delta)
        };
        next.round().clamp(0.0, 255.0) as u32
    };
    (adj(r) << 16) | (adj(g) << 8) | adj(b)
}

/// Picks crisp black or white foreground text over an arbitrary custom accent hex color.
fn contrast_fg_for_hex(hex: u32) -> u32 {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if luma > 0.56 { 0x111111 } else { 0xffffff }
}

/// Resolved flat surface, text, semantic, accent, syntax, and backdrop palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub is_dark: bool,
    pub backdrop: WindowBackdrop,
    pub backdrop_opacity: u8,
    pub bg_base: u32,
    pub bg_surface: u32,
    pub bg_elevated: u32,
    pub bg_hover: u32,
    pub border_subtle: u32,
    pub border: u32,
    pub resize_hover: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent_primary: u32,
    pub accent_hover: u32,
    pub accent_active: u32,
    pub accent_fg: u32,
    pub status_success: u32,
    pub status_warning: u32,
    pub status_error: u32,
    pub status_info: u32,
    pub status_violet: u32,
    pub media_video: u32,
    pub media_audio: u32,
    pub syntax_keyword: u32,
    pub syntax_string: u32,
    pub syntax_comment: u32,
    pub syntax_type: u32,
    pub syntax_number: u32,
    pub danger_hover: u32,
    pub danger_active: u32,
    pub danger_fg: u32,
}

impl Palette {
    /// Returns `true` when any translucent Windows backdrop (Acrylic, Mica, Mica Alt, Transparent) is active.
    #[inline]
    pub fn is_translucent(self) -> bool {
        self.backdrop.is_translucent()
    }

    /// Smoothly scales a normalized opacity `base` (`0.0..=1.0`) by `factor` in the middle
    /// while hitting exact `0.0` at `0%` and exact `1.0` at `100%` with no sudden jump.
    #[inline]
    fn scale_surface_alpha(base: f32, factor: f32) -> f32 {
        let b = base.clamp(0.0, 1.0);
        (b * (factor + (1.0 - factor) * b)).clamp(0.0, 1.0)
    }

    /// Per-backdrop tint scale calibrated so Acrylic, Mica, Mica Alt, and Transparent each
    /// balance desktop glass clarity with sharp text legibility across the full 0%–100% range.
    #[inline]
    fn backdrop_tint_base(self) -> f32 {
        let user = f32::from(WindowBackdrop::clamp_opacity(self.backdrop_opacity)) / 100.0;
        let mode_scale = match self.backdrop {
            WindowBackdrop::None => 1.0,
            WindowBackdrop::Acrylic => 1.0,
            WindowBackdrop::Mica => 0.78,
            WindowBackdrop::MicaAlt => 0.74,
            WindowBackdrop::Transparent => 1.0,
        };
        Self::scale_surface_alpha(user, mode_scale)
    }

    /// Root window canvas background: solid when opaque, fully transparent when translucent
    /// so child panels never double-stack alpha over the root.
    #[inline]
    pub fn window_bg(self) -> Hsla {
        if self.is_translucent() {
            transparent_black()
        } else {
            solid(self.bg_base)
        }
    }

    /// Pane wrapper container background: transparent when translucent so the navbar, file canvas,
    /// and footer each paint a single clean layer.
    #[inline]
    pub fn pane_container_bg(self) -> Hsla {
        if self.is_translucent() {
            transparent_black()
        } else {
            solid(self.bg_base)
        }
    }

    /// Top window titlebar / tab bar strip surface.
    #[inline]
    pub fn header_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                self.bg_elevated,
                Self::scale_surface_alpha(self.backdrop_tint_base(), 0.72),
            )
        } else {
            solid(self.bg_elevated)
        }
    }

    /// Left sidebar & right inspector glass rail surface.
    #[inline]
    pub fn sidebar_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                self.bg_surface,
                Self::scale_surface_alpha(self.backdrop_tint_base(), 0.76),
            )
        } else {
            solid(self.bg_surface)
        }
    }

    /// Pane navigation bar and bottom status footer surface.
    #[inline]
    pub fn chrome_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                self.bg_surface,
                Self::scale_surface_alpha(self.backdrop_tint_base(), 0.86),
            )
        } else {
            solid(self.bg_surface)
        }
    }

    /// Primary folder content surface (Details, Grid, Compact, Home, Disk Analyzer).
    #[inline]
    pub fn canvas_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(self.bg_base, self.backdrop_tint_base())
        } else {
            solid(self.bg_base)
        }
    }

    /// Elevated strip surface (e.g. Details table column header bar).
    #[inline]
    pub fn elevated_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                self.bg_elevated,
                Self::scale_surface_alpha(self.backdrop_tint_base(), 0.92),
            )
        } else {
            solid(self.bg_elevated)
        }
    }

    /// Interactive card surface over the main canvas (Home folders, drives, network tiles).
    #[inline]
    pub fn card_bg(self) -> Hsla {
        if self.is_translucent() {
            let scale = if self.is_dark { 0.56 } else { 0.72 };
            soft_tint(
                self.bg_surface,
                Self::scale_surface_alpha(self.backdrop_tint_base(), scale),
            )
        } else {
            solid(self.bg_surface)
        }
    }

    /// Hovered card / grid tile surface over the main canvas.
    #[inline]
    pub fn card_hover_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(self.bg_elevated, if self.is_dark { 0.64 } else { 0.78 })
        } else {
            solid(self.bg_elevated)
        }
    }

    /// Recessed input / pill container surface (address bar, quick filter, active tab).
    #[inline]
    pub fn input_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(self.bg_base, if self.is_dark { 0.48 } else { 0.66 })
        } else {
            solid(self.bg_base)
        }
    }

    /// Subtle translucent hover highlight for rows, sidebar items, and toolbar buttons.
    #[inline]
    pub fn hover_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                if self.is_dark { 0xffffff } else { 0x000000 },
                if self.is_dark { 0.08 } else { 0.05 },
            )
        } else {
            solid(self.bg_hover)
        }
    }

    /// Virtualized row outer gutter wrapper: transparent when translucent to avoid double-stacking.
    #[inline]
    pub fn row_outer_bg(self) -> Hsla {
        if self.is_translucent() {
            transparent_black()
        } else {
            solid(self.bg_base)
        }
    }

    /// Even row fill inside Details/Compact views.
    #[inline]
    pub fn row_even_bg(self) -> Hsla {
        if self.is_translucent() {
            transparent_black()
        } else {
            solid(self.bg_base)
        }
    }

    /// Subtle alternating zebra stripe inside Details view.
    #[inline]
    pub fn row_odd_bg(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                if self.is_dark { 0xffffff } else { 0x000000 },
                if self.is_dark { 0.028 } else { 0.024 },
            )
        } else {
            solid(self.bg_surface)
        }
    }

    /// 1px structural divider / panel cut line (delicate glass hairline when translucent).
    #[inline]
    pub fn border_cut(self) -> Hsla {
        if self.is_translucent() {
            soft_tint(
                if self.is_dark { 0xffffff } else { 0x000000 },
                if self.is_dark { 0.10 } else { 0.09 },
            )
        } else {
            solid(self.border_subtle)
        }
    }

    /// Backdrop scrim opacity tuned per luminance mode so modals feel balanced in dark & light
    /// while letting users preview Acrylic/Mica live behind the Settings modal.
    #[inline]
    pub fn backdrop_alpha(self) -> f32 {
        match (self.is_dark, self.is_translucent()) {
            (true, false) => 0.64,
            (false, false) => 0.32,
            (true, true) => 0.42,
            (false, true) => 0.22,
        }
    }
}

/// Maps `WindowBackdrop` to GPUI's `WindowBackgroundAppearance` so DirectX clears the swapchain
/// with transparent premultiplied alpha whenever translucency is enabled.
pub fn gpui_window_background(backdrop: WindowBackdrop) -> WindowBackgroundAppearance {
    match backdrop {
        WindowBackdrop::None => WindowBackgroundAppearance::Opaque,
        WindowBackdrop::Acrylic => WindowBackgroundAppearance::Blurred,
        WindowBackdrop::Mica => WindowBackgroundAppearance::MicaBackdrop,
        WindowBackdrop::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
        WindowBackdrop::Transparent => WindowBackgroundAppearance::Transparent,
    }
}

/// Applies both GPUI's swapchain background mode and native Windows DWM/Acrylic backdrop state
/// cleanly so live mode switches leave zero stale OS composition artifacts.
pub fn apply_backdrop_to_window(window: &mut Window, backdrop: WindowBackdrop, is_dark: bool) {
    window.set_background_appearance(gpui_window_background(backdrop));
    if let Ok(wh) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = wh.as_raw()
    {
        apply_window_backdrop(win32.hwnd.get(), backdrop, is_dark);
    }
    window.refresh();
}

/// Resolves the active `Palette` from the chosen `ThemePreset`, `AccentPreset`, OS mode,
/// and window backdrop preferences.
pub fn resolve_palette(
    theme: ThemePreset,
    accent: AccentPreset,
    system_is_dark: bool,
    backdrop: WindowBackdrop,
    backdrop_opacity: u8,
) -> Palette {
    let is_dark = theme.resolves_dark(system_is_dark);
    let accent_primary = accent.primary_hex_for(is_dark);
    let accent_hover = accent.hover_hex_for(is_dark);
    let accent_active = accent.active_hex_for(is_dark);
    let accent_fg = accent.text_on_accent_hex_for(is_dark);
    let backdrop_opacity = WindowBackdrop::clamp_opacity(backdrop_opacity);

    let mut palette = match (theme, is_dark) {
        // Obsidian Dark (Neutral Carbon Black) flat surface palette
        (ThemePreset::ObsidianDark, _) => Palette {
            is_dark: true,
            backdrop,
            backdrop_opacity,
            bg_base: 0x09090b,
            bg_surface: 0x111113,
            bg_elevated: 0x18181b,
            bg_hover: 0x202024,
            border_subtle: 0x27272a,
            border: 0x323236,
            resize_hover: 0x3f3f46,
            text_primary: 0xf4f4f5,
            text_secondary: 0xa1a1aa,
            text_muted: 0x71717a,
            accent_primary,
            accent_hover,
            accent_active,
            accent_fg,
            status_success: 0x34d399,
            status_warning: 0xfbbf24,
            status_error: 0xf87171,
            status_info: 0x60a5fa,
            status_violet: 0xa78bfa,
            media_video: 0xf472b6,
            media_audio: 0x38bdf8,
            syntax_keyword: 0xa78bfa,
            syntax_string: 0x34d399,
            syntax_comment: 0x71717a,
            syntax_type: 0x60a5fa,
            syntax_number: 0xfbbf24,
            danger_hover: 0xef4444,
            danger_active: 0xdc2626,
            danger_fg: 0x09090b,
        },
        // Fluent / WinUI 3 Files Dark palette (deep matte-black surface hierarchy with Files accents & semantics)
        (_, true) => Palette {
            is_dark: true,
            backdrop,
            backdrop_opacity,
            bg_base: 0x111111,
            bg_surface: 0x0b0b0b,
            bg_elevated: 0x161616,
            bg_hover: 0x1f1f1f,
            border_subtle: 0x222222,
            border: 0x2d2d2d,
            resize_hover: 0x3f3f3f,
            text_primary: 0xffffff,
            text_secondary: 0xcecece,
            text_muted: 0x949494,
            accent_primary,
            accent_hover,
            accent_active,
            accent_fg,
            status_success: 0x6ccb5f,
            status_warning: 0xfce100,
            status_error: 0xff99a4,
            status_info: 0x50c0ff,
            status_violet: 0xc586c0,
            media_video: 0xf472b6,
            media_audio: 0x50c0ff,
            syntax_keyword: 0xc586c0,
            syntax_string: 0xce9178,
            syntax_comment: 0x6a9955,
            syntax_type: 0x9cdcfe,
            syntax_number: 0xfce100,
            danger_hover: 0xf87171,
            danger_active: 0xef4444,
            danger_fg: 0x111111,
        },
        // Fluent / WinUI 3 Files Light palette (composited solid tokens from files-community/Files)
        (_, false) => Palette {
            is_dark: false,
            backdrop,
            backdrop_opacity,
            bg_base: 0xfafafa,
            bg_surface: 0xf2f2f2,
            bg_elevated: 0xffffff,
            bg_hover: 0xeaeaea,
            border_subtle: 0xe3e3e3,
            border: 0xd1d1d1,
            resize_hover: 0xb8b8b8,
            text_primary: 0x1a1a1a,
            text_secondary: 0x5f5f5f,
            text_muted: 0x858585,
            accent_primary,
            accent_hover,
            accent_active,
            accent_fg,
            status_success: 0x0f7b0f,
            status_warning: 0x9d5d00,
            status_error: 0xc42b1c,
            status_info: 0x0070cb,
            status_violet: 0xaf00db,
            media_video: 0xc2185b,
            media_audio: 0x0070cb,
            syntax_keyword: 0xaf00db,
            syntax_string: 0xa31515,
            syntax_comment: 0x008000,
            syntax_type: 0x0451a5,
            syntax_number: 0x9d5d00,
            danger_hover: 0xa82315,
            danger_active: 0x8d1d12,
            danger_fg: 0xffffff,
        },
    };
    let _ = &mut palette;
    palette
}

/// Resolves the active `Palette` from `AppSettings`, an optional external `theme_file` mode
/// override, and merged `[colors]` hex overrides.
pub fn resolve_palette_with_overrides(
    settings: &AppSettings,
    colors: &ColorOverrides,
    theme_mode_override: Option<bool>,
    system_is_dark: bool,
) -> Palette {
    let effective_theme = match theme_mode_override {
        Some(true) if settings.theme == ThemePreset::FilesLight => ThemePreset::FilesDark,
        Some(false) if settings.theme != ThemePreset::FilesLight => ThemePreset::FilesLight,
        _ => settings.theme,
    };
    let effective_sys_dark = theme_mode_override.unwrap_or(system_is_dark);
    let mut p = resolve_palette(
        effective_theme,
        settings.accent,
        effective_sys_dark,
        settings.window_backdrop,
        settings.backdrop_opacity,
    );
    if let Some(dark) = theme_mode_override {
        p.is_dark = dark;
    }

    if let Some(v) = colors.bg_base { p.bg_base = v; }
    if let Some(v) = colors.bg_surface { p.bg_surface = v; }
    if let Some(v) = colors.bg_elevated { p.bg_elevated = v; }
    if let Some(v) = colors.bg_hover { p.bg_hover = v; }
    if let Some(v) = colors.border_subtle { p.border_subtle = v; }
    if let Some(v) = colors.border { p.border = v; }
    if let Some(v) = colors.resize_hover { p.resize_hover = v; }
    if let Some(v) = colors.text_primary { p.text_primary = v; }
    if let Some(v) = colors.text_secondary { p.text_secondary = v; }
    if let Some(v) = colors.text_muted { p.text_muted = v; }
    if let Some(v) = colors.accent {
        p.accent_primary = v;
        p.accent_hover = colors.accent_hover.unwrap_or_else(|| {
            shift_hex_luminance(v, if p.is_dark { 0.14 } else { -0.14 })
        });
        p.accent_active = colors.accent_active.unwrap_or_else(|| {
            shift_hex_luminance(v, if p.is_dark { -0.16 } else { -0.24 })
        });
        p.accent_fg = colors.accent_fg.unwrap_or_else(|| contrast_fg_for_hex(v));
    } else {
        if let Some(v) = colors.accent_hover { p.accent_hover = v; }
        if let Some(v) = colors.accent_active { p.accent_active = v; }
        if let Some(v) = colors.accent_fg { p.accent_fg = v; }
    }
    if let Some(v) = colors.status_success { p.status_success = v; }
    if let Some(v) = colors.status_warning { p.status_warning = v; }
    if let Some(v) = colors.status_error { p.status_error = v; }
    if let Some(v) = colors.status_info { p.status_info = v; }
    if let Some(v) = colors.status_violet { p.status_violet = v; }
    if let Some(v) = colors.media_video { p.media_video = v; }
    if let Some(v) = colors.media_audio { p.media_audio = v; }
    if let Some(v) = colors.syntax_keyword { p.syntax_keyword = v; }
    if let Some(v) = colors.syntax_string { p.syntax_string = v; }
    if let Some(v) = colors.syntax_comment { p.syntax_comment = v; }
    if let Some(v) = colors.syntax_type { p.syntax_type = v; }
    if let Some(v) = colors.syntax_number { p.syntax_number = v; }
    if let Some(v) = colors.danger_hover { p.danger_hover = v; }
    if let Some(v) = colors.danger_active { p.danger_active = v; }
    if let Some(v) = colors.danger_fg { p.danger_fg = v; }
    p
}

#[inline]
pub fn solid(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Returns a translucent flat tint derived from a hex color for soft badges and selection fills.
pub fn soft_tint(hex: u32, alpha: f32) -> Hsla {
    let base: Hsla = rgb(hex).into();
    hsla(base.h, base.s, base.l, alpha)
}

/// Builds a `gpui-kit` `Tooltip` showing a full path, clamped to the current window width so
/// long paths remain readable even when the window is narrowed.
pub fn path_tooltip(path: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    let max_w = (f32::from(window.viewport_size().width) - 40.0).clamp(180.0, 680.0);
    Tooltip::new(path).max_w(px(max_w)).build(window, cx)
}

/// Crisp 1px flat panel cut divider at rest; expands cleanly to 2px on hover or drag.
pub fn crisp_resize_handle_appearance(palette: Palette) -> ResizeHandleRenderer {
    Rc::new(move |handle: &ResizeHandleContext, _, _| {
        let axis = handle.axis();
        let (color, thick) = match handle.state() {
            ResizeHandleState::Idle => (palette.border_cut(), false),
            ResizeHandleState::Hovered => (solid(palette.resize_hover), true),
            ResizeHandleState::Pressed | ResizeHandleState::Dragging => {
                (solid(palette.accent_primary), true)
            }
        };

        Some(
            div()
                .flex_none()
                .bg(color)
                .map(|d| match (axis, thick) {
                    (Axis::Horizontal, false) => d.w(px(1.)).h_full(),
                    (Axis::Horizontal, true) => d.w(px(2.)).h_full(),
                    (Axis::Vertical, false) => d.h(px(1.)).w_full(),
                    (Axis::Vertical, true) => d.h(px(2.)).w_full(),
                })
                .into_any_element(),
        )
    })
}

/// Applies the active flat theme palette together with custom typography and corner-radius
/// settings from `config.toml` (`font_family`, `mono_font_family`, `font_size_px`, `radius`, etc.).
pub fn apply_theme(p: Palette, settings: &AppSettings, cx: &mut App) {
    Theme::change(
        if p.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    Theme::update(cx, |theme| {
        theme.shadow = false;
        theme.focus_ring = false;
        theme.radius = px(f32::from(settings.radius));
        theme.radius_lg = px(f32::from(settings.row_radius));
        theme.font_size = px(effective_rem_size(settings));
        theme.mono_font_size = px(effective_mono_font_size(settings));
        if let Some(ref font) = settings.font_family
            && !font.trim().is_empty()
        {
            theme.font_family = SharedString::from(font.trim().to_string());
        }
        if let Some(ref mono) = settings.mono_font_family
            && !mono.trim().is_empty()
        {
            theme.mono_font_family = SharedString::from(mono.trim().to_string());
        }

        let bg_base = p.canvas_bg();
        let bg_surface = p.sidebar_bg();
        let bg_elevated = solid(p.bg_elevated);
        let bg_hover = p.hover_bg();
        let border = p.border_cut();
        let fg = solid(p.text_primary);
        let fg_muted = solid(p.text_secondary);

        let primary = solid(p.accent_primary);
        let primary_hover = solid(p.accent_hover);
        let primary_active = solid(p.accent_active);
        let primary_fg = solid(p.accent_fg);

        let danger = solid(p.status_error);
        let danger_hover = solid(p.danger_hover);
        let danger_active = solid(p.danger_active);
        let danger_fg = solid(p.danger_fg);

        let c = &mut theme.colors;
        c.background = bg_base;
        c.foreground = fg;
        c.border = border;
        c.input = border;
        c.caret = primary;
        c.ring = primary;
        c.selection = soft_tint(p.accent_primary, if p.is_dark { 0.22 } else { 0.16 });
        c.drag_border = primary;
        c.drop_target = bg_hover;

        c.muted = bg_elevated;
        c.muted_foreground = fg_muted;
        c.accent = bg_hover;
        c.accent_foreground = fg;

        c.primary = primary;
        c.primary_hover = primary_hover;
        c.primary_active = primary_active;
        c.primary_foreground = primary_fg;

        c.secondary = bg_elevated;
        c.secondary_hover = bg_hover;
        c.secondary_active = bg_hover;
        c.secondary_foreground = fg;

        c.button = bg_elevated;
        c.button_hover = bg_hover;
        c.button_active = bg_hover;
        c.button_foreground = fg;

        c.button_primary = primary;
        c.button_primary_hover = primary_hover;
        c.button_primary_active = primary_active;
        c.button_primary_foreground = primary_fg;

        c.button_secondary = bg_elevated;
        c.button_secondary_hover = bg_hover;
        c.button_secondary_active = bg_hover;
        c.button_secondary_foreground = fg;

        c.danger = danger;
        c.danger_hover = danger_hover;
        c.danger_active = danger_active;
        c.danger_foreground = danger_fg;
        c.button_danger = danger;
        c.button_danger_hover = danger_hover;
        c.button_danger_active = danger_active;
        c.button_danger_foreground = danger_fg;

        c.popover = bg_elevated;
        c.popover_foreground = fg;

        c.sidebar = bg_surface;
        c.sidebar_foreground = fg;
        c.sidebar_border = border;
        c.sidebar_accent = bg_elevated;
        c.sidebar_accent_foreground = fg;
        c.sidebar_primary = primary;
        c.sidebar_primary_foreground = primary_fg;

        c.list = bg_surface;
        c.list_even = bg_surface;
        c.list_head = bg_elevated;
        c.list_hover = bg_elevated;
        c.list_active = bg_elevated;
        c.list_active_border = primary;
        c.list_highlight_foreground = primary;

        c.tab_bar = bg_elevated;
        c.tab_bar_segmented = bg_surface;
        c.tab = bg_elevated;
        c.tab_foreground = fg_muted;
        c.tab_active = bg_base;
        c.tab_active_foreground = fg;

        c.title_bar = p.header_bg();
        c.title_bar_border = border;
        c.status_bar = p.chrome_bg();
        c.status_bar_border = border;

        c.scrollbar = if p.is_translucent() {
            transparent_black()
        } else {
            bg_base
        };
        c.scrollbar_thumb = solid(p.border);
        c.scrollbar_thumb_hover = solid(p.resize_hover);

        c.switch = bg_hover;
        c.switch_thumb = fg;
        c.link = primary;
        c.link_hover = primary_hover;
        c.link_active = primary_active;
    });
}

/// Wraps a borderless single-line `Input` so clicks anywhere in its vertical height focus it.
pub fn full_hit_input(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    input: Input,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let target = state.clone();
    div()
        .id(id)
        .h_full()
        .flex()
        .items_center()
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !window.default_prevented() {
                target.update(cx, |s, cx| s.focus(window, cx));
                window.prevent_default();
            }
        })
        .child(input.h_full().py_0())
}

/// Returns the semantic Lucide icon and flat accent color for a file category.
pub fn file_kind_visual(kind: FileKind, p: Palette) -> (LucideIcon, u32) {
    match kind {
        FileKind::Folder => (LucideIcon::Folder, p.accent_primary),
        FileKind::Image => (LucideIcon::FileImage, p.status_violet),
        FileKind::Video => (LucideIcon::Film, p.media_video),
        FileKind::Audio => (LucideIcon::Music, p.media_audio),
        FileKind::Code => (LucideIcon::FileCode, p.status_info),
        FileKind::Document => (LucideIcon::FileText, p.text_primary),
        FileKind::Archive => (LucideIcon::FileArchive, p.status_warning),
        FileKind::Executable => (LucideIcon::Package, p.status_success),
        FileKind::Symlink => (LucideIcon::Link, p.status_info),
        FileKind::Other => (LucideIcon::File, p.text_secondary),
    }
}

pub fn known_folder_icon(kind: KnownFolderKind) -> LucideIcon {
    match kind {
        KnownFolderKind::Desktop => LucideIcon::Monitor,
        KnownFolderKind::Downloads => LucideIcon::Download,
        KnownFolderKind::Documents => LucideIcon::FileText,
        KnownFolderKind::Pictures => LucideIcon::Image,
        KnownFolderKind::Music => LucideIcon::Music,
        KnownFolderKind::Videos => LucideIcon::Film,
        KnownFolderKind::UserHome => LucideIcon::House,
    }
}

pub fn drive_kind_icon(kind: DriveKind) -> LucideIcon {
    match kind {
        DriveKind::Fixed | DriveKind::RamDisk | DriveKind::Unknown => LucideIcon::HardDrive,
        DriveKind::Removable => LucideIcon::Usb,
        DriveKind::Network => LucideIcon::Network,
        DriveKind::Optical => LucideIcon::Disc,
        DriveKind::Wsl => LucideIcon::Terminal,
    }
}

pub fn usage_bar_color(fraction: f32, p: Palette) -> u32 {
    if fraction >= 0.92 {
        p.status_error
    } else if fraction >= 0.80 {
        p.status_warning
    } else {
        p.accent_primary
    }
}

pub fn format_size(bytes: u64, unit: SizeUnit) -> String {
    let (base, suffixes): (f64, [&str; 6]) = match unit {
        SizeUnit::Binary => (1024.0, ["B", "KiB", "MiB", "GiB", "TiB", "PiB"]),
        SizeUnit::Decimal => (1000.0, ["B", "KB", "MB", "GB", "TB", "PB"]),
    };
    if bytes < base as u64 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= base && idx + 1 < suffixes.len() {
        val /= base;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", suffixes[idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", suffixes[idx])
    } else {
        format!("{val:.2} {}", suffixes[idx])
    }
}

static LOCAL_UTC_OFFSET_SECS: LazyLock<i64> = LazyLock::new(|| {
    i64::from(chrono::Local::now().offset().local_minus_utc())
});

static SYSTEM_LOCALE: LazyLock<String> = LazyLock::new(|| {
    sys_locale::get_locale().unwrap_or_else(|| "en".to_string())
});

/// Maps a BCP-47 / POSIX locale tag to its conventional numeric date order (`Iso`, `Dmy`, or `Mdy`).
pub fn date_format_for_locale(raw: &str) -> DateFormat {
    let norm = raw.trim().replace('_', "-").to_ascii_lowercase();
    if norm.is_empty() {
        return DateFormat::Iso;
    }
    if norm.starts_with("en-us") || norm.starts_with("en-ph") {
        return DateFormat::Mdy;
    }
    if norm.starts_with("zh")
        || norm.starts_with("ja")
        || norm.starts_with("ko")
        || norm.starts_with("hu")
        || norm.starts_with("sv")
        || norm.starts_with("lt")
        || norm.starts_with("en-ca")
        || norm.starts_with("fr-ca")
    {
        return DateFormat::Iso;
    }
    if norm.starts_with("pt")
        || norm.starts_with("es")
        || norm.starts_with("fr")
        || norm.starts_with("de")
        || norm.starts_with("it")
        || norm.starts_with("nl")
        || norm.starts_with("ru")
        || norm.starts_with("uk")
        || norm.starts_with("pl")
        || norm.starts_with("tr")
        || norm.starts_with("ar")
        || norm.starts_with("hi")
        || norm.starts_with("id")
        || norm.starts_with("vi")
        || norm.starts_with("th")
        || norm.starts_with("en-gb")
        || norm.starts_with("en-au")
        || norm.starts_with("en-nz")
        || norm.starts_with("en-ie")
        || norm.starts_with("en-in")
        || norm.starts_with("en-za")
        || norm.starts_with("en-sg")
    {
        return DateFormat::Dmy;
    }
    DateFormat::Iso
}

/// Resolves `DateFormat::Auto` to a concrete format (`Iso`, `Dmy`, or `Mdy`) without syscalls.
/// Prefers the active non-English UI locale when set, otherwise falls back to the cached OS locale.
pub fn resolve_date_format(fmt: DateFormat) -> DateFormat {
    match fmt {
        DateFormat::Auto => {
            let ui_locale = rust_i18n::locale();
            let ui_str: &str = ui_locale.as_ref();
            if !ui_str.is_empty() && !ui_str.eq_ignore_ascii_case("en") {
                date_format_for_locale(ui_str)
            } else {
                date_format_for_locale(&SYSTEM_LOCALE)
            }
        }
        other => other,
    }
}

/// Fast, syscall-free timestamp formatter safe inside virtualized frames.
pub fn format_timestamp(unix_secs: i64, fmt: DateFormat) -> String {
    if unix_secs <= 0 {
        return "—".to_string();
    }
    let local_secs = unix_secs.saturating_add(*LOCAL_UTC_OFFSET_SECS);
    let days = local_secs.div_euclid(86_400);
    let secs_of_day = local_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let (year, month, day) = civil_from_days(days);
    match resolve_date_format(fmt) {
        DateFormat::Dmy => format!("{day:02}/{month:02}/{year:04} {hour:02}:{minute:02}"),
        DateFormat::Mdy => format!("{month:02}/{day:02}/{year:04} {hour:02}:{minute:02}"),
        DateFormat::Iso | DateFormat::Auto => {
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
        }
    }
}

/// Howard Hinnant's civil-from-days algorithm converting days since 1970-01-01 to `(Y, M, D)`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_backdrop_keeps_every_surface_solid_and_translucent_avoids_double_stacking() {
        let opaque = resolve_palette(
            ThemePreset::FilesDark,
            AccentPreset::FilesBlue,
            true,
            WindowBackdrop::None,
            WindowBackdrop::DEFAULT_OPACITY,
        );
        assert!(!opaque.is_translucent());
        assert_eq!(opaque.window_bg().a, 1.0);
        assert_eq!(opaque.pane_container_bg().a, 1.0);
        assert_eq!(opaque.canvas_bg().a, 1.0);
        assert_eq!(opaque.sidebar_bg().a, 1.0);
        assert_eq!(opaque.header_bg().a, 1.0);
        assert_eq!(opaque.row_outer_bg().a, 1.0);

        for mode in [
            WindowBackdrop::Acrylic,
            WindowBackdrop::Mica,
            WindowBackdrop::MicaAlt,
            WindowBackdrop::Transparent,
        ] {
            let glass = resolve_palette(
                ThemePreset::FilesDark,
                AccentPreset::FilesBlue,
                true,
                mode,
                78,
            );
            assert!(glass.is_translucent());
            // Wrapper containers must stay alpha=0 so child panels never double-stack opacity.
            assert_eq!(glass.window_bg().a, 0.0);
            assert_eq!(glass.pane_container_bg().a, 0.0);
            assert_eq!(glass.row_outer_bg().a, 0.0);
            // Content panels stay semi-transparent with sidebar slightly glassier than file canvas.
            assert!(glass.canvas_bg().a > 0.2 && glass.canvas_bg().a < 1.0);
            assert!(glass.sidebar_bg().a > 0.1 && glass.sidebar_bg().a < glass.canvas_bg().a);
            assert!(glass.header_bg().a > 0.1 && glass.header_bg().a < glass.canvas_bg().a);
        }

        for mode in [
            WindowBackdrop::Acrylic,
            WindowBackdrop::Mica,
            WindowBackdrop::MicaAlt,
            WindowBackdrop::Transparent,
        ] {
            let fully_clear = resolve_palette(
                ThemePreset::FilesDark,
                AccentPreset::FilesBlue,
                true,
                mode,
                0,
            );
            assert_eq!(fully_clear.canvas_bg().a, 0.0);
            assert_eq!(fully_clear.sidebar_bg().a, 0.0);
            assert_eq!(fully_clear.header_bg().a, 0.0);

            let fully_solid = resolve_palette(
                ThemePreset::FilesDark,
                AccentPreset::FilesBlue,
                true,
                mode,
                100,
            );
            assert_eq!(fully_solid.canvas_bg().a, 1.0);
            assert_eq!(fully_solid.sidebar_bg().a, 1.0);
            assert_eq!(fully_solid.header_bg().a, 1.0);
        }
    }

    #[test]
    fn date_format_locale_mapping_and_timestamp_output() {
        assert_eq!(date_format_for_locale("pt-BR"), DateFormat::Dmy);
        assert_eq!(date_format_for_locale("pt_BR.UTF-8"), DateFormat::Dmy);
        assert_eq!(date_format_for_locale("es"), DateFormat::Dmy);
        assert_eq!(date_format_for_locale("fr-FR"), DateFormat::Dmy);
        assert_eq!(date_format_for_locale("de"), DateFormat::Dmy);
        assert_eq!(date_format_for_locale("en-GB"), DateFormat::Dmy);
        assert_eq!(date_format_for_locale("en-US"), DateFormat::Mdy);
        assert_eq!(date_format_for_locale("zh-CN"), DateFormat::Iso);
        assert_eq!(date_format_for_locale("en-CA"), DateFormat::Iso);
        assert_eq!(date_format_for_locale("en"), DateFormat::Iso);

        assert_eq!(format_timestamp(0, DateFormat::Iso), "—");
        assert_eq!(format_timestamp(-10, DateFormat::Dmy), "—");

        // Use a timestamp where local offset shifts cannot alter the separator/order structure.
        let sample = 1_766_275_200; // 2025-12-21 00:00 UTC
        let iso = format_timestamp(sample, DateFormat::Iso);
        let dmy = format_timestamp(sample, DateFormat::Dmy);
        let mdy = format_timestamp(sample, DateFormat::Mdy);
        assert_eq!(iso.len(), 16);
        assert_eq!(dmy.len(), 16);
        assert_eq!(mdy.len(), 16);
        assert_eq!(&iso[4..5], "-");
        assert_eq!(&iso[7..8], "-");
        assert_eq!(&dmy[2..3], "/");
        assert_eq!(&dmy[5..6], "/");
        assert_eq!(&mdy[2..3], "/");
        assert_eq!(&mdy[5..6], "/");
        // Verify YYYY, MM, DD parts match across all three formats
        assert_eq!(&iso[0..4], &dmy[6..10]);
        assert_eq!(&iso[0..4], &mdy[6..10]);
        assert_eq!(&iso[5..7], &dmy[3..5]);
        assert_eq!(&iso[5..7], &mdy[0..2]);
        assert_eq!(&iso[8..10], &dmy[0..2]);
        assert_eq!(&iso[8..10], &mdy[3..5]);
        assert_eq!(&iso[11..16], &dmy[11..16]);
        assert_eq!(&iso[11..16], &mdy[11..16]);
    }
}
