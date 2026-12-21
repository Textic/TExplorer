use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{
    Context, Entity, KeyDownEvent, MouseButton, MouseDownEvent, ObjectFit, SharedString,
    UniformListScrollHandle,
    assets::IconName as LucideIcon,
    component::{
        Icon, Sizable as _, Size, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div, img, prelude::*, px, uniform_list,
};
use texplorer_core::{FileEntry, SearchScope};
use texplorer_mft::IndexServiceInstallState;

use crate::theme::{
    RADIUS_CONTROL, RADIUS_ROW, file_kind_visual, format_size, format_timestamp, full_hit_input,
    soft_tint, solid,
};
use crate::ui::motion::{animate_backdrop, animate_modal_card, animate_pulse, animate_spinner};
use crate::ui::workspace::Workspace;
use crate::i18n::tr;

/// Interactive state for the `Ctrl+K` Global Search overlay.
pub struct GlobalSearchState {
    pub input: Entity<InputState>,
    pub scroll_handle: UniformListScrollHandle,
    pub scope: SearchScope,
    pub active_folder: Option<PathBuf>,
    pub query_text: String,
    pub results: Vec<FileEntry>,
    pub total_matches: usize,
    pub elapsed_ms: u64,
    pub from_mft: bool,
    pub truncated: bool,
    pub searching: bool,
    pub selected_idx: usize,
    pub generation: u64,
    pub cancel_flag: Arc<AtomicBool>,
}

/// Renders the Everything-style `Ctrl+K` Global Search modal with scope switching,
/// engine indicator (`MFT Instant` vs `Parallel Fallback`), and virtualized hit rows.
pub fn render_global_search_modal(
    ws: &Workspace,
    state: &GlobalSearchState,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let p = ws.palette();
    let anim = ws.animation_mode(cx);
    let is_global = matches!(state.scope, SearchScope::Global);
    let has_folder_scope = state.active_folder.is_some();
    let result_count = state.results.len();
    let has_query = !state.query_text.trim().is_empty();
    let searching = state.searching;
    let service_running = ws.service_install_state == IndexServiceInstallState::Running
        && ws.settings.use_mft_service;
    let using_mft = if has_query && !searching && result_count > 0 {
        state.from_mft
    } else {
        service_running
    };

    let status_summary: SharedString = if !has_query {
        "Syntax: ext:rs;toml  •  size:>10mb  •  dir:  •  file:  •  !exclude  •  /regex/".into()
    } else if searching {
        "Searching...".into()
    } else if state.truncated {
        format!(
            "Showing {} of {} matches ({} ms)",
            result_count, state.total_matches, state.elapsed_ms
        )
        .into()
    } else {
        format!("{} matches ({} ms)", result_count, state.elapsed_ms).into()
    };

    let folder_scope_label: SharedString = state
        .active_folder
        .as_ref()
        .and_then(|dir| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Current Folder".to_string())
        .into();

    div()
        .id("global-search-overlay")
        .absolute()
        .inset_0()
        .flex()
        .items_start()
        .justify_center()
        .pt(px(76.))
        .occlude()
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            let key = ev.keystroke.key.as_str();
            match key {
                "up" => {
                    this.move_global_search_selection(-1, cx);
                    cx.stop_propagation();
                }
                "down" => {
                    this.move_global_search_selection(1, cx);
                    cx.stop_propagation();
                }
                "escape" => {
                    this.close_global_search(window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        }))
        .child(animate_backdrop(
            div()
                .id("global-search-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui_kit::hsla(0.0, 0.0, 0.0, p.backdrop_alpha()))
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.close_global_search(window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.close_global_search(window, cx);
                    }),
                ),
            "global-search-backdrop-anim",
            anim,
        ))
        .child(animate_modal_card(
            v_flex()
                .id("global-search-card")
                .relative()
                .w(px(760.))
                .h(px(540.))
                .bg(solid(p.bg_surface))
                .border_1()
                .border_color(solid(p.border))
                .rounded(px(RADIUS_ROW))
                .overflow_hidden()
                .occlude()
                // Search Input Bar
                .child(
                    h_flex()
                        .w_full()
                        .h(px(48.))
                        .px_3p5()
                        .gap_2p5()
                        .flex_shrink_0()
                        .items_center()
                        .bg(solid(p.bg_elevated))
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(if searching {
                            animate_spinner(
                                "gs-search-spinner",
                                solid(p.accent_primary),
                                Size::Small,
                                anim,
                            )
                        } else {
                            Icon::new(LucideIcon::Search)
                                .small()
                                .text_color(solid(p.accent_primary))
                                .into_any_element()
                        })
                        .child(
                            full_hit_input(
                                "global-search-input-hit",
                                &state.input,
                                Input::new(&state.input)
                                    .with_size(Size::Small)
                                    .appearance(false),
                            )
                            .flex_1()
                            .min_w_0(),
                        )
                        // Scope Switcher
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_1()
                                .p_0p5()
                                .rounded(px(RADIUS_CONTROL))
                                .bg(solid(p.bg_base))
                                .border_1()
                                .border_color(solid(p.border_subtle))
                                .child(
                                    div()
                                        .id("gs-scope-global")
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(3.))
                                        .cursor_pointer()
                                        .text_size(px(13.))
                                        .font_medium()
                                        .bg(if is_global {
                                            soft_tint(p.accent_primary, 0.16)
                                        } else {
                                            gpui_kit::transparent_black()
                                        })
                                        .text_color(if is_global {
                                            solid(p.accent_primary)
                                        } else {
                                            solid(p.text_muted)
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_global_search_scope(SearchScope::Global, cx);
                                        }))
                                        .child(tr("global_search.everywhere")),
                                )
                                .when(has_folder_scope, |el| {
                                    let active_dir = state.active_folder.clone().unwrap();
                                    el.child(
                                        div()
                                            .id("gs-scope-folder")
                                            .max_w(px(130.))
                                            .truncate()
                                            .px_2()
                                            .py_0p5()
                                            .rounded(px(3.))
                                            .cursor_pointer()
                                            .text_size(px(13.))
                                            .font_medium()
                                            .bg(if !is_global {
                                                soft_tint(p.accent_primary, 0.16)
                                            } else {
                                                gpui_kit::transparent_black()
                                            })
                                            .text_color(if !is_global {
                                                solid(p.accent_primary)
                                            } else {
                                                solid(p.text_muted)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_global_search_scope(
                                                    SearchScope::Folder(active_dir.clone()),
                                                    cx,
                                                );
                                            }))
                                            .child(folder_scope_label),
                                    )
                                }),
                        )
                        .child(
                            Button::new("gs-close")
                                .with_size(Size::XSmall)
                                .ghost()
                                .icon(LucideIcon::X)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_global_search(window, cx);
                                })),
                        ),
                )
                // Status & Engine strip
                .child(
                    h_flex()
                        .w_full()
                        .h(px(34.))
                        .px_3p5()
                        .gap_2()
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .bg(solid(p.bg_surface))
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .py_0p5()
                                        .gap_1()
                                        .items_center()
                                        .rounded(px(3.))
                                        .bg(if using_mft {
                                            soft_tint(p.status_success, 0.14)
                                        } else {
                                            solid(p.bg_elevated)
                                        })
                                        .child(
                                            div()
                                                .w(px(6.))
                                                .h(px(6.))
                                                .rounded(px(999.))
                                                .bg(solid(if using_mft {
                                                    p.status_success
                                                } else {
                                                    p.text_muted
                                                })),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_semibold()
                                                .text_color(solid(if using_mft {
                                                    p.status_success
                                                } else {
                                                    p.text_secondary
                                                }))
                                                .child(if using_mft {
                                                    "MFT Instant"
                                                } else {
                                                    "Parallel Fallback"
                                                }),
                                        ),
                                )
                                .child(if searching {
                                    animate_pulse(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(13.))
                                            .text_color(solid(p.accent_primary))
                                            .child(status_summary),
                                        "gs-searching-pulse",
                                        anim,
                                    )
                                } else {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(solid(p.text_muted))
                                        .child(status_summary)
                                        .into_any_element()
                                }),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_1p5()
                                .when(!service_running, |el| {
                                    el.child(
                                        div()
                                            .id("gs-setup-mft")
                                            .px_2()
                                            .py_0p5()
                                            .rounded(px(RADIUS_CONTROL))
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .font_medium()
                                            .text_color(solid(p.accent_primary))
                                            .hover(move |s| {
                                                s.bg(soft_tint(p.accent_primary, 0.12))
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_global_search(window, cx);
                                                this.open_settings_category(
                                                    crate::ui::modals::SettingsCategory::Search,
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .child(tr("global_search.setup_mft")),
                                    )
                                })
                                .when(has_query, |el| {
                                    el.child(
                                        div()
                                            .id("gs-open-tab")
                                            .px_2()
                                            .py_0p5()
                                            .rounded(px(RADIUS_CONTROL))
                                            .cursor_pointer()
                                            .bg(solid(p.bg_elevated))
                                            .border_1()
                                            .border_color(solid(p.border_subtle))
                                            .text_size(px(12.))
                                            .font_medium()
                                            .text_color(solid(p.text_primary))
                                            .hover(move |s| s.bg(solid(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_global_search_in_tab(window, cx);
                                            }))
                                            .child(tr("global_search.open_in_tab")),
                                    )
                                }),
                        ),
                )
                // Virtualized Results Area
                .child(div().flex_1().min_h_0().w_full().bg(solid(p.bg_base)).child(
                    if !has_query {
                        v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .gap_1p5()
                            .px_6()
                            .child(
                                Icon::new(LucideIcon::Search)
                                    .large()
                                    .text_color(solid(p.text_muted)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(solid(p.text_primary))
                                    .child(tr("global_search.empty_title")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(solid(p.text_muted))
                                    .child(tr("global_search.empty_hint")),
                            )
                            .into_any_element()
                    } else if result_count == 0 && !searching {
                        v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(solid(p.text_primary))
                                    .child(tr("global_search.no_matches")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(solid(p.text_muted))
                                    .child(tr("global_search.no_matches_hint")),
                            )
                            .into_any_element()
                    } else {
                        uniform_list(
                            "global-search-results-list",
                            result_count,
                            cx.processor(|this, range: Range<usize>, _window, cx| {
                                render_search_result_rows(this, range, cx)
                            }),
                        )
                        .track_scroll(&state.scroll_handle)
                        .size_full()
                        .into_any_element()
                    },
                ))
                // Footer Shortcut Strip
                .child(
                    h_flex()
                        .w_full()
                        .h(px(32.))
                        .px_3p5()
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .bg(solid(p.bg_elevated))
                        .border_t_1()
                        .border_color(solid(p.border_subtle))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(solid(p.text_muted))
                                .child(tr("global_search.footer_shortcuts")),
                        ),
                ),
            "global-search-card-anim",
            anim,
        ))
}

fn render_search_result_rows(
    ws: &mut Workspace,
    range: Range<usize>,
    cx: &mut Context<Workspace>,
) -> Vec<gpui_kit::AnyElement> {
    let p = ws.palette();
    let unit = ws.settings.size_unit;
    let date_format = ws.settings.date_format;
    let mut visible_items = Vec::with_capacity(range.len());
    if let Some(state) = ws.global_search.as_ref() {
        let selected_idx = state.selected_idx;
        for idx in range {
            if let Some(entry) = state.results.get(idx) {
                visible_items.push((idx, entry.clone(), idx == selected_idx));
            }
        }
    }

    let mut sys_icons = Vec::with_capacity(visible_items.len());
    for (_, entry, _) in &visible_items {
        sys_icons.push(ws.get_or_request_entry_icon(entry, 32));
    }

    visible_items
        .into_iter()
        .zip(sys_icons)
        .map(|((idx, entry, selected), sys_icon)| {
            let (icon, icon_hex) = file_kind_visual(entry.kind, p);
            let name: SharedString = entry.name.clone().into();
            let parent_dir: SharedString = entry
                .location
                .as_local_path()
                .and_then(|path| path.parent())
                .map(|par| par.display().to_string())
                .unwrap_or_default()
                .into();
            let size_label: SharedString = match entry.size {
                Some(bytes) => format_size(bytes, unit).into(),
                None => "Folder".into(),
            };
            let mod_label: SharedString = format_timestamp(entry.modified_secs, date_format).into();
            let loc_open = entry.location.clone();
            let is_dir = entry.is_dir();
            let reveal_path = entry.location.as_local_path().map(|path| path.to_path_buf());
            let row_icon = if let Some(render_img) = sys_icon {
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .child(
                        img(render_img)
                            .w(px(16.))
                            .h(px(16.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element()
            } else {
                Icon::new(icon)
                    .small()
                    .text_color(solid(icon_hex))
                    .into_any_element()
            };

            h_flex()
                .id(("gs-row", idx))
                .w_full()
                .h(px(50.))
                .px_3()
                .gap_2p5()
                .items_center()
                .cursor_pointer()
                .bg(if selected {
                    soft_tint(p.accent_primary, if p.is_dark { 0.16 } else { 0.12 })
                } else {
                    solid(p.bg_base)
                })
                .border_b_1()
                .border_color(if selected {
                    solid(p.accent_primary)
                } else {
                    solid(p.border_subtle)
                })
                .hover(move |s| {
                    if selected {
                        s
                    } else {
                        s.bg(solid(p.bg_hover))
                    }
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        if let Some(gs) = this.global_search.as_mut() {
                            gs.selected_idx = idx;
                        }
                        if ev.click_count >= 2 && !ev.modifiers.shift && !ev.modifiers.control {
                            this.close_global_search(window, cx);
                            this.open_location_or_file(loc_open.clone(), is_dir, window, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                )
                .child(row_icon)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .font_semibold()
                                .text_color(solid(p.text_primary))
                                .child(name),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(solid(p.text_muted))
                                .child(parent_dir),
                        ),
                )
                .child(
                    v_flex()
                        .flex_shrink_0()
                        .items_end()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(solid(p.text_secondary))
                                .child(size_label),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(solid(p.text_muted))
                                .child(mod_label),
                        ),
                )
                .when_some(reveal_path, |el, path| {
                    el.child(
                        div()
                            .id(("gs-reveal", idx))
                            .w(px(24.))
                            .h(px(24.))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .rounded(px(RADIUS_CONTROL))
                            .text_color(solid(p.text_muted))
                            .hover(move |s| {
                                s.bg(solid(p.bg_elevated))
                                    .text_color(solid(p.accent_primary))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    window.prevent_default();
                                    this.reveal_search_hit_in_pane(&path, window, cx);
                                }),
                            )
                            .child(Icon::new(LucideIcon::FolderOpen).xsmall()),
                    )
                })
                .into_any_element()
        })
        .collect()
}
