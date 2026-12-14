use gpui_kit::{
    Context, Decorations, InteractiveElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    SharedString, StatefulInteractiveElement, Window, WindowControlArea,
    assets::IconName as LucideIcon,
    component::{
        Icon, IconName, Sizable as _, Size, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div, prelude::*, px,
};
use texplorer_core::Location;

use crate::i18n;
use crate::theme::{Palette, RADIUS_CONTROL, path_tooltip, soft_tint, solid};
use crate::ui::motion::{animate_spinner, animate_tab_enter};
use crate::ui::workspace::Workspace;
use crate::updater::UpdateState;

/// Renders the 38px integrated frameless titlebar with optional brand text (`TExplorer`),
/// optional scrollable tabs, a dedicated `WindowControlArea::Drag` spacer, update indicator,
/// layout controls, and native window controls.
pub fn render_header(
    ws: &Workspace,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let p = ws.palette();
    let anim = ws.animation_mode(cx);
    let active_tab = ws.active_tab_index;
    let split_active = ws.active_tab().map(|t| t.model.split_enabled).unwrap_or(false);
    let show_tabs = ws.settings.show_tabs;
    let show_brand = ws.settings.show_brand_title;
    let show_window_controls = should_show_window_controls_for_platform(
        cfg!(target_os = "linux"),
        cfg!(target_os = "macos"),
        window.window_decorations(),
    );
    let linux_client_decorated = cfg!(target_os = "linux") && show_window_controls;

    let update_pill: Option<(SharedString, bool)> = match &ws.update_state {
        UpdateState::Available(info) => Some((format!("Update {}", info.tag_name).into(), false)),
        UpdateState::Downloading { info, .. } => {
            Some((format!("Downloading {}...", info.tag_name).into(), true))
        }
        UpdateState::Installing(info) => {
            Some((format!("Installing {}...", info.tag_name).into(), true))
        }
        _ => None,
    };

    h_flex()
        .id("app-header-bar")
        .w_full()
        .h(px(40.))
        .flex_shrink_0()
        .items_center()
        .bg(p.header_bg())
        .border_b_1()
        .border_color(p.border_cut())
        // Minimal text-only brand area without emblem icon (toggleable in Settings)
        .when(show_brand, |el| {
            let brand = attach_titlebar_drag(
                h_flex()
                    .id("hdr-brand-drag")
                    .h_full()
                    .pl_3()
                    .pr_2()
                    .items_center()
                    .flex_shrink_0(),
                linux_client_decorated,
                cx,
            );
            el.child(
                brand.child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(solid(p.text_primary))
                        .child(if cfg!(debug_assertions) {
                            "TExplorer (Dev)"
                        } else {
                            "TExplorer"
                        }),
                ),
            )
        })
        // Sidebar toggle (sibling outside Drag area so clicks always register)
        .child(
            div()
                .flex_shrink_0()
                .map(|d| if show_brand { d.pr_1p5() } else { d.pl_2().pr_1p5() })
                .child(
                    Button::new("hdr-toggle-sidebar")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(IconName::PanelLeft)
                        .tooltip(i18n::tr("nav.toggle_sidebar"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_sidebar(cx);
                        })),
                ),
        )
        // Optional scrollable tab strip + new tab button
        .when(show_tabs, |el| {
            el.child(
                h_flex()
                    .id("header-tab-strip")
                    .flex_initial()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap_1()
                    .overflow_x_scroll()
                    .children(ws.tabs.iter().enumerate().map(|(idx, tab)| {
                        let is_active = idx == active_tab;
                        let tab_anim_key = tab.model.id.as_u128() as u64;
                        let title: SharedString = match tab.model.active_pane_ref().location {
                            Location::Home => i18n::tr("nav.home").into(),
                            Location::Trash => i18n::trash_label().into(),
                            Location::DiskAnalyzer => i18n::tr("nav.disk_analyzer").into(),
                            _ => tab.model.title().into(),
                        };
                        let tab_full_path: SharedString =
                            tab.model.active_pane_ref().location.display_path().into();
                        let is_split = tab.model.split_enabled;
                        let tab_icon = match tab.model.active_pane_ref().location {
                            Location::Home => LucideIcon::House,
                            Location::Archive { .. } => LucideIcon::FileArchive,
                            Location::Search { .. } => LucideIcon::Search,
                            Location::DiskAnalyzer => LucideIcon::HardDrive,
                            Location::Trash => LucideIcon::Trash,
                            _ => LucideIcon::Folder,
                        };

                        animate_tab_enter(
                            h_flex()
                                .id(("tab-item", idx))
                            .h(px(30.))
                            .max_w(px(210.))
                            .min_w(px(104.))
                            .px_2()
                            .gap_1p5()
                            .items_center()
                            .rounded(px(RADIUS_CONTROL))
                            .cursor_pointer()
                            .tooltip(move |window, cx| {
                                path_tooltip(tab_full_path.clone(), window, cx)
                            })
                            .bg(if is_active {
                                p.input_bg()
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .border_1()
                            .border_color(if is_active {
                                p.border_cut()
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .hover(move |s| {
                                if is_active {
                                    s
                                } else {
                                    s.bg(p.hover_bg())
                                }
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    this.select_tab(idx, window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    this.close_tab_at(idx, window, cx);
                                }),
                            )
                            .child(
                                Icon::new(tab_icon).xsmall().text_color(if is_active {
                                    solid(p.accent_primary)
                                } else {
                                    solid(p.text_muted)
                                }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if is_active {
                                        solid(p.text_primary)
                                    } else {
                                        solid(p.text_secondary)
                                    })
                                    .child(title),
                            )
                            .when(is_split, |inner| {
                                inner.child(
                                    Icon::new(LucideIcon::Columns2)
                                        .xsmall()
                                        .text_color(solid(p.text_muted)),
                                )
                            })
                            .child(
                                div()
                                    .id(("tab-close", idx))
                                    .w(px(16.))
                                    .h(px(16.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(3.))
                                    .text_color(solid(p.text_muted))
                                    .hover(move |s| {
                                        s.bg(solid(p.bg_hover)).text_color(solid(p.text_primary))
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                            window.prevent_default();
                                            this.close_tab_at(idx, window, cx);
                                        }),
                                    )
                                    .child(Icon::new(LucideIcon::X).xsmall()),
                            ),
                            ("tab-enter", tab_anim_key),
                            anim,
                        )
                    })),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .pl_1()
                    .child(
                        Button::new("hdr-new-tab")
                            .with_size(Size::XSmall)
                            .ghost()
                            .icon(LucideIcon::Plus)
                            .tooltip(i18n::tr("nav.new_tab"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_new_tab(Location::Home, window, cx);
                            })),
                    ),
            )
        })
        // Flexible draggable empty titlebar spacer
        .child(attach_titlebar_drag(
            div().id("hdr-titlebar-drag").flex_1().min_w(px(36.)).h_full(),
            linux_client_decorated,
            cx,
        ))
        // Right utility controls (outside Drag area)
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .map(|el| if show_window_controls { el.pr_1p5() } else { el.pr_2() })
                .when_some(update_pill, |el, (label, is_busy)| {
                    el.child(
                        div()
                            .id("hdr-update-pill")
                            .h(px(26.))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_1()
                            .rounded(px(RADIUS_CONTROL))
                            .cursor_pointer()
                            .bg(soft_tint(p.accent_primary, 0.16))
                            .border_1()
                            .border_color(soft_tint(p.accent_primary, 0.35))
                            .text_size(px(12.5))
                            .font_medium()
                            .text_color(solid(p.accent_primary))
                            .hover(move |s| s.bg(soft_tint(p.accent_primary, 0.24)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings_category(
                                    crate::ui::modals::SettingsCategory::Updates,
                                    window,
                                    cx,
                                );
                            }))
                            .child(if is_busy {
                                animate_spinner(
                                    "hdr-update-spinner",
                                    solid(p.accent_primary),
                                    Size::XSmall,
                                    anim,
                                )
                            } else {
                                Icon::new(LucideIcon::Download)
                                    .xsmall()
                                    .into_any_element()
                            })
                            .child(label),
                    )
                })
                .child(
                    div()
                        .id("hdr-global-search")
                        .h(px(28.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .rounded(px(RADIUS_CONTROL))
                        .cursor_pointer()
                        .bg(p.input_bg())
                        .border_1()
                        .border_color(p.border_cut())
                        .text_color(solid(p.text_secondary))
                        .hover(move |s| {
                            s.bg(p.hover_bg())
                                .border_color(solid(p.border))
                                .text_color(solid(p.text_primary))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_global_search(window, cx);
                        }))
                        .child(Icon::new(LucideIcon::Search).xsmall())
                        .child(div().text_xs().font_medium().child(i18n::tr("common.search")))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(solid(p.text_muted))
                                .child("Ctrl+K"),
                        ),
                )
                .child(
                    div()
                        .id("hdr-toggle-split")
                        .h(px(28.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded(px(RADIUS_CONTROL))
                        .cursor_pointer()
                        .bg(if split_active {
                            soft_tint(p.accent_primary, 0.14)
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .text_color(if split_active {
                            solid(p.accent_primary)
                        } else {
                            solid(p.text_secondary)
                        })
                        .hover(move |s| {
                            if split_active {
                                s
                            } else {
                                s.bg(p.hover_bg()).text_color(solid(p.text_primary))
                            }
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_split_active_tab(window, cx);
                        }))
                        .child(Icon::new(LucideIcon::Columns2).xsmall())
                        .child(div().text_xs().font_medium().child(i18n::tr("nav.split_pane"))),
                )
                .child(
                    Button::new("hdr-toggle-inspector")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(IconName::PanelRight)
                        .tooltip(i18n::tr("nav.toggle_inspector"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_inspector(cx);
                        })),
                )
                .child(
                    Button::new("hdr-open-settings")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(IconName::Settings)
                        .tooltip(i18n::tr("nav.settings"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings_modal(window, cx);
                        })),
                ),
        )
        // Native window controls flush at the right edge (hidden on Linux when the WM renders
        // server-side decorations so minimize/maximize/close buttons are never duplicated).
        .when(show_window_controls, |el| {
            el.child(render_window_controls(window, p, cx))
        })
}

fn should_show_window_controls_for_platform(
    is_linux: bool,
    is_macos: bool,
    decorations: Decorations,
) -> bool {
    if is_macos {
        false
    } else if is_linux {
        matches!(decorations, Decorations::Client { .. })
    } else {
        true
    }
}

fn attach_titlebar_drag<E>(
    el: E,
    linux_client_decorated: bool,
    cx: &mut Context<Workspace>,
) -> E
where
    E: InteractiveElement + StatefulInteractiveElement,
{
    let el = el.window_control_area(WindowControlArea::Drag);
    if !linux_client_decorated {
        return el;
    }
    el.on_mouse_down(
        MouseButton::Left,
        cx.listener(|this, event: &MouseDownEvent, window, _| {
            if event.click_count >= 2 {
                this.titlebar_drag_armed = false;
                window.zoom_window();
            } else {
                this.titlebar_drag_armed = true;
            }
        }),
    )
    .on_mouse_up(
        MouseButton::Left,
        cx.listener(|this, _, _, _| {
            this.titlebar_drag_armed = false;
        }),
    )
    .on_mouse_up_out(
        MouseButton::Left,
        cx.listener(|this, _, _, _| {
            this.titlebar_drag_armed = false;
        }),
    )
    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
        if event.pressed_button != Some(MouseButton::Left) {
            this.titlebar_drag_armed = false;
            return;
        }
        if this.titlebar_drag_armed {
            this.titlebar_drag_armed = false;
            cx.stop_active_drag(window);
            window.start_window_move();
        }
    }))
}

fn render_window_controls(
    window: &Window,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let is_linux = cfg!(target_os = "linux");
    let supported = window.window_controls();
    let max_icon = if window.is_maximized() {
        IconName::WindowRestore
    } else {
        IconName::WindowMaximize
    };

    h_flex()
        .h_full()
        .flex_shrink_0()
        .items_center()
        .when(!is_linux || supported.minimize, |el| {
            el.child(window_control_btn(
                "win-min",
                IconName::WindowMinimize,
                WindowControlArea::Min,
                false,
                p,
                cx,
            ))
        })
        .when(!is_linux || supported.maximize, |el| {
            el.child(window_control_btn(
                "win-max",
                max_icon,
                WindowControlArea::Max,
                false,
                p,
                cx,
            ))
        })
        .child(window_control_btn(
            "win-close",
            IconName::WindowClose,
            WindowControlArea::Close,
            true,
            p,
            cx,
        ))
}

fn window_control_btn(
    id: &'static str,
    icon: IconName,
    area: WindowControlArea,
    is_close: bool,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let is_linux = cfg!(target_os = "linux");
    div()
        .id(id)
        .w(px(36.))
        .h_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(solid(p.text_muted))
        .hover(move |s| {
            if is_close {
                s.bg(solid(p.status_error)).text_color(solid(p.danger_fg))
            } else {
                s.bg(p.hover_bg()).text_color(solid(p.text_primary))
            }
        })
        .when(!is_linux, |el| el.window_control_area(area))
        .when(is_linux, |el| {
            el.on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                match area {
                    WindowControlArea::Min => window.minimize_window(),
                    WindowControlArea::Max => window.zoom_window(),
                    WindowControlArea::Close => {
                        this.save_session(Some(window));
                        if cx.windows().len() <= 1 {
                            this.request_app_quit(Some(window), cx);
                        } else {
                            window.remove_window();
                        }
                    }
                    WindowControlArea::Drag => {}
                }
            }))
        })
        .child(Icon::new(icon).small())
}

#[cfg(test)]
mod tests {
    use super::should_show_window_controls_for_platform;
    use gpui_kit::{Decorations, Tiling};

    #[test]
    fn hides_custom_window_controls_on_linux_server_decorations() {
        assert!(!should_show_window_controls_for_platform(
            true,
            false,
            Decorations::Server
        ));
        assert!(should_show_window_controls_for_platform(
            true,
            false,
            Decorations::Client {
                tiling: Tiling::default(),
            }
        ));
        assert!(should_show_window_controls_for_platform(
            false,
            false,
            Decorations::Server
        ));
        assert!(!should_show_window_controls_for_platform(
            false,
            true,
            Decorations::Server
        ));
    }
}
