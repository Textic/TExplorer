//! Centralized UI motion tokens, critically-damped springs, and GPUI animation helpers.
//!
//! Designed around TExplorer's minimalist flat-dark desktop philosophy (Linear / Zed feel):
//! fast, crisp, zero cartoonish overshoot, and immediately toggleable via `AnimationMode`
//! (`Full` / `Reduced` / `Off`) while respecting the OS `reduce_motion` accessibility flag.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, Hsla, IntoElement, ParentElement as _,
    Pixels, SpringAnimation, SpringConfig, Styled, Transformation, Window,
    assets::IconName as LucideIcon,
    base::{MotionReveal, MotionStatus, Presence, PresencePhase, PresenceSample, Transition},
    component::{Icon, IconName, Sizable as _, Size},
    div, ease_out_quint, percentage, pulsating_between, px, radians, relative,
};
use texplorer_core::AnimationMode;

// ---------------------------------------------------------------------------
// Motion Tokens (Durations & Critically-Damped Springs)
// ---------------------------------------------------------------------------

/// Ultra-fast micro-interactions: context menus, thumbnail pop-in.
pub const DURATION_MICRO: Duration = Duration::from_millis(95);

/// Modal dark backdrop scrim fade-in.
pub const DURATION_BACKDROP: Duration = Duration::from_millis(115);

/// Modal dialog cards: Command Palette, Global Search, QuickLook, Settings, Bulk Rename, Conflicts.
pub const DURATION_MODAL: Duration = Duration::from_millis(150);

/// Floating drawers & banners: Transfer Queue, Toast, P2P offers, File Picker bar.
pub const DURATION_DRAWER: Duration = Duration::from_millis(165);

/// Structural panel enter/exit reveal: Sidebar (`Ctrl+B`), Inspector (`Alt+P`), collapsible groups.
pub const DURATION_PANEL: Duration = Duration::from_millis(175);

/// Subtle fade-in for newly opened tabs and Disk Analyzer breakdown bars.
pub const DURATION_REVEAL: Duration = Duration::from_millis(145);

/// Opacity-only fade duration when `AnimationMode::Reduced` is active.
pub const DURATION_REDUCED_FADE: Duration = Duration::from_millis(85);

/// Shared synced rotation cycle for loading spinners.
pub const DURATION_SPINNER: Duration = Duration::from_millis(820);

/// Shared synced breathing cycle for live async status labels/badges.
pub const DURATION_PULSE: Duration = Duration::from_millis(1400);

/// Crisp, nearly critically-damped spring (~140 ms settle, zero bouncy overshoot):
/// chevrons, Dual-Pane active focus bar, toast vertical position glide.
pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(460.0, 40.0, 1.0);

/// Smooth, overdamped/critically-damped spring (~220 ms settle, never exceeds 100%):
/// live progress bars for Transfers, P2P, Updater, and Sidebar drive usage.
pub const SPRING_PROGRESS: SpringConfig = SpringConfig::new(220.0, 30.0, 1.0);

// ---------------------------------------------------------------------------
// Mode Resolution
// ---------------------------------------------------------------------------

/// Resolves the effective animation mode combining TExplorer's `settings.animations`
/// with GPUI's OS-level `App::reduce_motion()`.
#[inline]
pub fn resolve_mode(configured: AnimationMode, cx: &App) -> AnimationMode {
    match configured {
        AnimationMode::Off => AnimationMode::Off,
        AnimationMode::Reduced => AnimationMode::Reduced,
        AnimationMode::Full => {
            if cx.reduce_motion() {
                AnimationMode::Reduced
            } else {
                AnimationMode::Full
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Overlays, Modals, Menus & Floating Surfaces
// ---------------------------------------------------------------------------

/// Smoothly fades in a modal dark backdrop scrim.
pub fn animate_backdrop<E>(el: E, id: impl Into<ElementId>, mode: AnimationMode) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.into_any_element(),
        AnimationMode::Reduced => el
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_BACKDROP).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
    }
}

/// Animates a modal dialog card entering with a subtle upward lift (`+10 px -> 0 px`) + fade-in.
pub fn animate_modal_card<E>(el: E, id: impl Into<ElementId>, mode: AnimationMode) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.into_any_element(),
        AnimationMode::Reduced => el
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_MODAL).with_easing(ease_out_quint()),
                |this, t| this.opacity(t).mt(px((1.0 - t) * 10.0)),
            )
            .into_any_element(),
    }
}

/// Animates a floating context menu popping smoothly into its clamped `(left, top)` position.
pub fn animate_context_menu<E>(
    el: E,
    id: impl Into<ElementId>,
    top_px: f32,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.top(px(top_px)).into_any_element(),
        AnimationMode::Reduced => el
            .top(px(top_px))
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_MICRO).with_easing(ease_out_quint()),
                move |this, t| this.top(px(top_px + (1.0 - t) * 5.0)).opacity(t),
            )
            .into_any_element(),
    }
}

/// Animates a bottom-anchored floating surface (Transfer Drawer, P2P cards) rising softly into place.
pub fn animate_bottom_surface<E>(
    el: E,
    id: impl Into<ElementId>,
    bottom_px: f32,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.bottom(px(bottom_px)).into_any_element(),
        AnimationMode::Reduced => el
            .bottom(px(bottom_px))
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_DRAWER).with_easing(ease_out_quint()),
                move |this, t| this.bottom(px(bottom_px - (1.0 - t) * 10.0)).opacity(t),
            )
            .into_any_element(),
    }
}

/// Smoothly springs the vertical `bottom` position of a floating overlay (e.g. Toast gliding
/// when the Transfer Drawer opens/closes underneath it).
pub fn animate_spring_bottom<E>(
    el: E,
    id: impl Into<ElementId>,
    bottom_px: f32,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Full => el
            .with_spring(
                id,
                SpringAnimation::new(SPRING_SNAPPY).to(px(bottom_px)),
                |this, y: Pixels| this.bottom(y),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => el.bottom(px(bottom_px)).into_any_element(),
    }
}

/// Subtle one-shot opacity fade-in (ideal for decoded thumbnails, new tabs, inline previews).
pub fn animate_fade_in<E>(
    el: E,
    id: impl Into<ElementId>,
    duration: Duration,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.into_any_element(),
        AnimationMode::Reduced => el
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(duration).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
    }
}

/// Subtle slide-up + fade entrance for newly shown inline banners/bars (toast content, picker bar).
pub fn animate_slide_up_fade<E>(
    el: E,
    id: impl Into<ElementId>,
    offset_px: f32,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.into_any_element(),
        AnimationMode::Reduced => el
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_DRAWER).with_easing(ease_out_quint()),
                move |this, t| this.opacity(t).mb(px(-(1.0 - t) * offset_px)),
            )
            .into_any_element(),
    }
}

// ---------------------------------------------------------------------------
// Progress Bars, Spinners & Async States
// ---------------------------------------------------------------------------

/// Smoothly springs a live progress bar fill width (`0.0..=1.0`) across bursty progress updates.
pub fn animate_live_progress<E>(
    el: E,
    id: impl Into<ElementId>,
    fraction: f32,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    let clamped = fraction.clamp(0.0, 1.0);
    match mode {
        AnimationMode::Full => el
            .with_spring(
                id,
                SpringAnimation::new(SPRING_PROGRESS).to(clamped),
                |this, v: f32| this.w(relative(v.clamp(0.0, 1.0))),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => el.w(relative(clamped)).into_any_element(),
    }
}

/// One-shot proportional bar sweep (`0 -> fraction`) for breakdown lists like Disk Analyzer.
pub fn animate_bar_reveal<E>(
    el: E,
    id: impl Into<ElementId>,
    fraction: f32,
    mode: AnimationMode,
) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    let clamped = fraction.clamp(0.0, 1.0);
    match mode {
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_REVEAL).with_easing(ease_out_quint()),
                move |this, t| this.w(relative((clamped * t).clamp(0.0, 1.0))),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => el.w(relative(clamped)).into_any_element(),
    }
}

/// Synced GPU-rotated spinner icon using `gpui-kit`'s bundled `IconName::Loader`.
/// Renders calmly static in `Reduced` / `Off` modes.
pub fn animate_spinner(
    id: impl Into<ElementId>,
    color: Hsla,
    size: Size,
    mode: AnimationMode,
) -> AnyElement {
    let icon = Icon::new(IconName::Loader).with_size(size).text_color(color);
    match mode {
        AnimationMode::Full => icon
            .with_animation(
                id,
                Animation::new(DURATION_SPINNER).repeat_synced(),
                |this, delta| this.transform(Transformation::rotate(percentage(delta))),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => icon.into_any_element(),
    }
}

/// Subtle synced opacity pulse (`0.45..=1.0`) for active async status pills/labels.
pub fn animate_pulse<E>(el: E, id: impl Into<ElementId>, mode: AnimationMode) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_PULSE)
                    .repeat_synced()
                    .with_easing(pulsating_between(0.48, 1.0)),
                |this, alpha| this.opacity(alpha),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => el.into_any_element(),
    }
}

// ---------------------------------------------------------------------------
// Phase 2: Chevrons, Dual-Pane Focus & Structural Panels
// ---------------------------------------------------------------------------

/// Spring-rotated disclosure chevron (`0°` collapsed right → `90°` expanded down).
pub fn animate_chevron(
    id: impl Into<ElementId>,
    collapsed: bool,
    mode: AnimationMode,
) -> AnyElement {
    let target_angle = if collapsed { 0.0 } else { FRAC_PI_2 };
    let icon = Icon::new(LucideIcon::ChevronRight).xsmall();
    match mode {
        AnimationMode::Full => icon
            .with_spring(
                id,
                SpringAnimation::new(SPRING_SNAPPY).to(target_angle),
                |this, angle: f32| this.rotate(radians(angle)),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => {
            icon.rotate(radians(target_angle)).into_any_element()
        }
    }
}

/// Spring-interpolated `2px` top focus strip for Dual-Pane active/inactive highlighting.
pub fn animate_focus_bar(
    id: impl Into<ElementId>,
    active: bool,
    active_color: Hsla,
    idle_color: Hsla,
    mode: AnimationMode,
) -> AnyElement {
    let bar = div().w_full().h(px(2.));
    match mode {
        AnimationMode::Full => bar
            .with_spring(
                id,
                SpringAnimation::new(SPRING_SNAPPY).to(active),
                move |this, phase| this.bg(phase.interpolate_clamped(idle_color, active_color)),
            )
            .into_any_element(),
        AnimationMode::Reduced | AnimationMode::Off => bar
            .bg(if active { active_color } else { idle_color })
            .into_any_element(),
    }
}

/// Samples enter/exit presence for collapsible structural panels (Sidebar, Inspector, sections)
/// without triggering a startup slide before the user toggles the panel for the first time.
pub fn sample_panel_presence(
    id: &'static str,
    visible: bool,
    ever_toggled: bool,
    mode: AnimationMode,
    window: &mut Window,
    cx: &mut App,
) -> PresenceSample {
    if !ever_toggled || mode == AnimationMode::Off {
        return PresenceSample {
            phase: if visible {
                PresencePhase::Present
            } else {
                PresencePhase::Absent
            },
            progress: if visible { 1.0 } else { 0.0 },
            status: MotionStatus::Finished,
        };
    }

    let duration = match mode {
        AnimationMode::Full => DURATION_PANEL,
        AnimationMode::Reduced => DURATION_REDUCED_FADE,
        AnimationMode::Off => Duration::ZERO,
    };
    Presence::new(id, visible)
        .transition(Transition::new(duration).ease(ease_out_quint()))
        .sample(window, cx)
}

/// Wraps a collapsible vertical section body using `MotionReveal` while entering or exiting,
/// rendering the raw body without extra layout cost once settled in `PresencePhase::Present`.
pub fn wrap_collapsible_body(
    id: &'static str,
    sample: PresenceSample,
    mode: AnimationMode,
    body: AnyElement,
) -> AnyElement {
    match (mode, sample.phase) {
        (AnimationMode::Full, PresencePhase::Entering | PresencePhase::Exiting) => {
            MotionReveal::new(
                (id, 99usize),
                sample.progress,
                div()
                    .w_full()
                    .opacity(0.35 + 0.65 * sample.progress)
                    .child(body)
                    .into_any_element(),
            )
            .into_any_element()
        }
        (AnimationMode::Reduced, PresencePhase::Entering | PresencePhase::Exiting) => {
            div().w_full().opacity(sample.progress).child(body).into_any_element()
        }
        _ => body,
    }
}

/// Crisp horizontal slide + fade entrance for newly opened header tabs (never disturbs
/// `WindowControlArea::Drag` or tab strip scrolling once settled).
pub fn animate_tab_enter<E>(el: E, id: impl Into<ElementId>, mode: AnimationMode) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    match mode {
        AnimationMode::Off => el.into_any_element(),
        AnimationMode::Reduced => el
            .with_animation(
                id,
                Animation::new(DURATION_REDUCED_FADE).with_easing(ease_out_quint()),
                |this, t| this.opacity(t),
            )
            .into_any_element(),
        AnimationMode::Full => el
            .with_animation(
                id,
                Animation::new(DURATION_REVEAL).with_easing(ease_out_quint()),
                |this, t| this.opacity(t).ml(px(-(1.0 - t) * 6.0)),
            )
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_configs_are_well_damped_without_cartoonish_bounce() {
        for cfg in [SPRING_SNAPPY, SPRING_PROGRESS] {
            let (_omega, zeta) = cfg.canonical();
            assert!(
                (0.90..=1.15).contains(&zeta),
                "expected near-critically-damped spring, got zeta={zeta:.3}"
            );
        }
    }

    #[test]
    fn animation_durations_stay_snappy_for_desktop_explorer() {
        assert!(DURATION_MICRO <= Duration::from_millis(120));
        assert!(DURATION_MODAL <= Duration::from_millis(180));
        assert!(DURATION_PANEL <= Duration::from_millis(200));
    }
}
