use std::path::PathBuf;

use gpui_kit::{
    Context, DragMoveEvent, Entity, MouseButton, MouseDownEvent, MouseUpEvent, Render, ScrollDelta,
    ScrollEvent, SharedString, Window,
    assets::IconName as LucideIcon,
    canvas,
    component::{
        Disableable as _, Icon, Sizable as _, Size, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputState},
        scroll::ScrollableElement as _,
        v_flex,
    },
    div, prelude::*, px, relative,
};
use texplorer_core::{
    AccentPreset, AnimationMode, DateFormat, IconStyle, PaneSide, QuickAccessItem, ShortcutAction,
    ShortcutGroup, ShortcutPreset, SidebarSection, SizeUnit, ThemePreset, ViewMode, WindowBackdrop,
    format_shortcut_display,
};
use texplorer_mft::IndexServiceInstallState;
use texplorer_platform::{DefaultExplorerStatus, DesktopAppEntry, supports_native_mica};
use uuid::Uuid;

use crate::i18n;
use crate::theme::{
    Palette, RADIUS_CONTROL, RADIUS_ROW, full_hit_input, known_folder_icon, resolve_date_format,
    soft_tint, solid,
};
use crate::ui::motion::{animate_backdrop, animate_live_progress, animate_modal_card, animate_spinner};
use crate::ui::network::{
    NetworkConnectModalState, P2pModalState, render_network_connect_modal, render_p2p_modal,
};
use crate::ui::sidebar::{
    DraggedQuickAccessItem, DraggedSidebarSection, SidebarDragGhost,
};
use crate::ui::workspace::Workspace;
use crate::updater::{CURRENT_VERSION, UpdateState, format_download_bytes};

/// Drag token for smooth pointer-captured dragging of the Surface Opacity slider
/// (uses GPUI's `DispatchPhase::Capture` `on_drag_move`, immune to modal `.occlude()`).
#[derive(Clone)]
struct DragBackdropOpacity;

/// Invisible drag ghost so dragging the slider moves only the thumb smoothly.
struct EmptySliderDragView;

impl Render for EmptySliderDragView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Active navigation section in the left rail of the Settings modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCategory {
    #[default]
    Appearance,
    Language,
    Interface,
    Shortcuts,
    Search,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    Windows,
    Updates,
}

/// Active sub-tab inside `SettingsCategory::Shortcuts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShortcutsSubTab {
    #[default]
    All,
    Customize,
}

impl SettingsCategory {
    #[cfg(target_os = "windows")]
    pub const ALL: &'static [Self] = &[
        Self::Appearance,
        Self::Language,
        Self::Interface,
        Self::Shortcuts,
        Self::Search,
        Self::Windows,
        Self::Updates,
    ];

    #[cfg(not(target_os = "windows"))]
    pub const ALL: &'static [Self] = &[
        Self::Appearance,
        Self::Language,
        Self::Interface,
        Self::Shortcuts,
        Self::Search,
        Self::Updates,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Appearance => "set-cat-appearance",
            Self::Language => "set-cat-language",
            Self::Interface => "set-cat-interface",
            Self::Shortcuts => "set-cat-shortcuts",
            Self::Search => "set-cat-search",
            Self::Windows => "set-cat-windows",
            Self::Updates => "set-cat-updates",
        }
    }

    pub fn label(self) -> String {
        i18n::tr(match self {
            Self::Appearance => "settings.cat_appearance",
            Self::Language => "settings.cat_language",
            Self::Interface => "settings.cat_interface",
            Self::Shortcuts => "settings.cat_shortcuts",
            Self::Search => "settings.cat_search",
            Self::Windows => "settings.cat_windows",
            Self::Updates => "settings.cat_updates",
        })
    }

    pub fn icon(self) -> LucideIcon {
        match self {
            Self::Appearance => LucideIcon::Eye,
            Self::Language => LucideIcon::Globe,
            Self::Interface => LucideIcon::LayoutList,
            Self::Shortcuts => LucideIcon::Keyboard,
            Self::Search => LucideIcon::Search,
            Self::Windows => LucideIcon::Monitor,
            Self::Updates => LucideIcon::Download,
        }
    }
}

/// Modal dialog state for Settings, Network connections, P2P transfers, and quick file prompts.
#[derive(Clone)]
pub enum ActiveModal {
    Settings,
    TextPrompt {
        title: &'static str,
        confirm_label: &'static str,
        kind: TextPromptKind,
        input: Entity<InputState>,
    },
    ConfirmPermanentDelete {
        side: PaneSide,
        paths: Vec<PathBuf>,
    },
    ConfirmRemoveNetwork {
        id: Uuid,
        name: String,
        host: String,
        protocol_badge: &'static str,
    },
    NetworkConnect(NetworkConnectModalState),
    P2p(P2pModalState),
    OpenWithPicker {
        path: PathBuf,
        apps: Vec<DesktopAppEntry>,
    },
}

#[derive(Clone)]
pub enum ArchivePasswordRetry {
    BrowsePane(PaneSide),
    Extract {
        archive_path: PathBuf,
        inner_paths: Vec<String>,
        dest_dir: PathBuf,
    },
    Preview,
}

#[derive(Clone)]
pub enum TextPromptKind {
    NewFolder { side: PaneSide, parent: PathBuf },
    GroupIntoNewFolder {
        side: PaneSide,
        parent: PathBuf,
        sources: Vec<PathBuf>,
    },
    NewFile { side: PaneSide, parent: PathBuf },
    Rename { side: PaneSide, target: PathBuf },
    RemoteNewFolder {
        side: PaneSide,
        connection_id: Uuid,
        parent_remote_path: String,
    },
    RemoteRename {
        side: PaneSide,
        connection_id: Uuid,
        remote_path: String,
    },
    ArchivePassword {
        archive_path: PathBuf,
        retry: ArchivePasswordRetry,
    },
    LuksUnlock {
        device: String,
        label: String,
    },
}

impl TextPromptKind {
    pub fn is_masked(&self) -> bool {
        matches!(self, Self::ArchivePassword { .. } | Self::LuksUnlock { .. })
    }
}

pub fn render_active_modal(
    ws: &Workspace,
    modal: &ActiveModal,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let p = ws.palette();
    let anim = ws.animation_mode(cx);
    let modal_key: u64 = match modal {
        ActiveModal::Settings => 1,
        ActiveModal::TextPrompt { .. } => 2,
        ActiveModal::ConfirmPermanentDelete { .. } => 3,
        ActiveModal::ConfirmRemoveNetwork { .. } => 7,
        ActiveModal::NetworkConnect(_) => 4,
        ActiveModal::P2p(_) => 5,
        ActiveModal::OpenWithPicker { .. } => 6,
    };
    let card = match modal {
        ActiveModal::Settings => render_settings_card(ws, p, cx).into_any_element(),
        ActiveModal::TextPrompt {
            title,
            confirm_label,
            kind,
            input,
        } => {
            let subtitle = match kind {
                TextPromptKind::GroupIntoNewFolder { sources, .. } => {
                    let n = sources.len();
                    Some(if n == 1 {
                        "Create a new folder and move 1 selected item into it.".to_string()
                    } else {
                        format!("Create a new folder and move {n} selected items into it.")
                    })
                }
                TextPromptKind::ArchivePassword { archive_path, .. } => {
                    let name = archive_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| archive_path.display().to_string());
                    Some(format!("Enter the password to unlock \"{name}\"."))
                }
                TextPromptKind::LuksUnlock { device, label } => Some(format!(
                    "Enter LUKS passphrase to unlock and mount \"{label}\" ({device})."
                )),
                _ => None,
            };
            render_text_prompt_card(
                title,
                confirm_label,
                subtitle,
                kind.is_masked(),
                input,
                p,
                cx,
            )
            .into_any_element()
        }
        ActiveModal::ConfirmPermanentDelete { paths, .. } => {
            render_delete_confirm_card(paths, p, cx).into_any_element()
        }
        ActiveModal::ConfirmRemoveNetwork {
            name,
            host,
            protocol_badge,
            ..
        } => render_remove_network_confirm_card(name, host, protocol_badge, p, cx)
            .into_any_element(),
        ActiveModal::NetworkConnect(form) => {
            render_network_connect_modal(ws, form, p, cx).into_any_element()
        }
        ActiveModal::P2p(state) => render_p2p_modal(ws, state, p, cx).into_any_element(),
        ActiveModal::OpenWithPicker { path, apps } => {
            render_open_with_card(path, apps, p, cx).into_any_element()
        }
    };

    div()
        .id("modal-overlay")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .child(animate_backdrop(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui_kit::hsla(0.0, 0.0, 0.0, p.backdrop_alpha()))
                .occlude()
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.close_modal(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.close_modal(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.close_modal(cx);
                    }),
                ),
            "modal-backdrop-anim",
            anim,
        ))
        .child(animate_modal_card(
            div().relative().occlude().child(card),
            ("modal-card-anim", modal_key),
            anim,
        ))
}

fn render_text_prompt_card(
    title: &'static str,
    confirm_label: &'static str,
    subtitle: Option<String>,
    masked: bool,
    input: &Entity<InputState>,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let mut input_el = Input::new(input).with_size(Size::Small).appearance(false);
    if masked {
        input_el = input_el.mask_toggle();
    }
    v_flex()
        .id("prompt-modal-card")
        .w(px(420.))
        .bg(solid(p.bg_surface))
        .border_1()
        .border_color(solid(p.border))
        .rounded(px(RADIUS_ROW))
        .overflow_hidden()
        .occlude()
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .px_3p5()
                .items_center()
                .justify_between()
                .bg(solid(p.bg_elevated))
                .border_b_1()
                .border_color(solid(p.border_subtle))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(solid(p.text_primary))
                        .child(title),
                )
                .child(
                    Button::new("prompt-close")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(LucideIcon::X)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_modal(cx);
                        })),
                ),
        )
        .child(
            v_flex()
                .p_4()
                .gap_3()
                .when_some(subtitle, |el, text| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(solid(p.text_secondary))
                            .child(text),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .h(px(34.))
                        .px_2p5()
                        .rounded(px(RADIUS_ROW))
                        .bg(solid(p.bg_base))
                        .border_1()
                        .border_color(solid(p.border))
                        .child(full_hit_input("prompt-text-input", input, input_el)),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("prompt-cancel")
                                .with_size(Size::Small)
                                .label(i18n::tr("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("prompt-confirm")
                                .with_size(Size::Small)
                                .primary()
                                .label(confirm_label)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_text_prompt(window, cx);
                                })),
                        ),
                ),
        )
}

fn render_open_with_card(
    path: &std::path::Path,
    apps: &[DesktopAppEntry],
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let file_name: SharedString = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
        .into();
    let fallback_path = path.to_path_buf();

    v_flex()
        .id("open-with-modal-card")
        .w(px(440.))
        .max_h(px(520.))
        .bg(solid(p.bg_surface))
        .border_1()
        .border_color(solid(p.border))
        .rounded(px(RADIUS_ROW))
        .overflow_hidden()
        .occlude()
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .px_3p5()
                .items_center()
                .justify_between()
                .bg(solid(p.bg_elevated))
                .border_b_1()
                .border_color(solid(p.border_subtle))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(solid(p.text_primary))
                        .child(i18n::tr("modal.open_with_title")),
                )
                .child(
                    Button::new("open-with-close")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(LucideIcon::X)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_modal(cx);
                        })),
                ),
        )
        .child(
            div()
                .px_3p5()
                .py_2()
                .border_b_1()
                .border_color(solid(p.border_subtle))
                .text_xs()
                .truncate()
                .text_color(solid(p.text_secondary))
                .child(format!("Choose an application to open \"{file_name}\"")),
        )
        .child(
            v_flex()
                .id("open-with-app-list")
                .flex_1()
                .max_h(px(360.))
                .overflow_y_scrollbar()
                .p_2()
                .gap_1()
                .when(apps.is_empty(), |el| {
                    el.child(
                        div()
                            .p_4()
                            .text_xs()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("modal.no_desktop_apps")),
                    )
                })
                .children(apps.iter().enumerate().map(|(i, app)| {
                    let app_clone = app.clone();
                    let target_path = path.to_path_buf();
                    let name: SharedString = app.name.clone().into();
                    let id_str: SharedString = app.desktop_id.clone().into();
                    h_flex()
                        .id(("open-with-app", i))
                        .w_full()
                        .h(px(36.))
                        .px_2p5()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .rounded(px(RADIUS_CONTROL))
                        .cursor_pointer()
                        .hover(move |s| s.bg(solid(p.bg_hover)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.launch_open_with_app(
                                app_clone.clone(),
                                target_path.clone(),
                                window,
                                cx,
                            );
                        }))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::new(if app.terminal {
                                        LucideIcon::Terminal
                                    } else {
                                        LucideIcon::ExternalLink
                                    })
                                    .xsmall()
                                    .text_color(solid(p.accent_primary)),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(solid(p.text_primary))
                                        .child(name),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(solid(p.text_muted))
                                .child(id_str),
                        )
                })),
        )
        .child(
            h_flex()
                .w_full()
                .px_3p5()
                .py_2p5()
                .justify_between()
                .items_center()
                .border_t_1()
                .border_color(solid(p.border_subtle))
                .bg(solid(p.bg_elevated))
                .child(
                    Button::new("open-with-default")
                        .with_size(Size::Small)
                        .ghost()
                        .label(i18n::tr("modal.system_default"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close_modal(cx);
                            this.open_item_local(fallback_path.clone());
                        })),
                )
                .child(
                    Button::new("open-with-cancel")
                        .with_size(Size::Small)
                        .label(i18n::tr("common.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_modal(cx);
                        })),
                ),
        )
}

fn render_delete_confirm_card(
    paths: &[PathBuf],
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let summary: SharedString = if paths.len() == 1 {
        format!(
            "Permanently delete \"{}\"? This cannot be undone.",
            paths[0]
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| paths[0].display().to_string())
        )
        .into()
    } else {
        format!(
            "Permanently delete {} selected items? This cannot be undone.",
            paths.len()
        )
        .into()
    };

    v_flex()
        .id("confirm-del-card")
        .w(px(440.))
        .bg(solid(p.bg_surface))
        .border_1()
        .border_color(solid(p.border))
        .rounded(px(RADIUS_ROW))
        .overflow_hidden()
        .occlude()
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .px_3p5()
                .items_center()
                .justify_between()
                .bg(solid(p.bg_elevated))
                .border_b_1()
                .border_color(solid(p.border_subtle))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(solid(p.status_error))
                        .child(i18n::tr("modal.confirm_delete_title")),
                ),
        )
        .child(
            v_flex()
                .p_4()
                .gap_4()
                .child(
                    div()
                        .text_xs()
                        .text_color(solid(p.text_secondary))
                        .child(summary),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("confirm-del-cancel")
                                .with_size(Size::Small)
                                .label(i18n::tr("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("confirm-del-ok")
                                .with_size(Size::Small)
                                .danger()
                                .label(i18n::tr("modal.delete_forever"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_permanent_delete(window, cx);
                                })),
                        ),
                ),
        )
}

fn render_remove_network_confirm_card(
    name: &str,
    host: &str,
    protocol_badge: &'static str,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let summary: SharedString = i18n::tr2(
        "modal.confirm_remove_network_body",
        "name",
        name,
        "host",
        if host.is_empty() {
            protocol_badge.to_string()
        } else {
            format!("{protocol_badge} · {host}")
        },
    )
    .into();

    v_flex()
        .id("confirm-remove-net-card")
        .w(px(450.))
        .bg(solid(p.bg_surface))
        .border_1()
        .border_color(solid(p.border))
        .rounded(px(RADIUS_ROW))
        .overflow_hidden()
        .occlude()
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .px_3p5()
                .items_center()
                .justify_between()
                .bg(solid(p.bg_elevated))
                .border_b_1()
                .border_color(solid(p.border_subtle))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(LucideIcon::TriangleAlert)
                                .small()
                                .text_color(solid(p.status_error)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(solid(p.status_error))
                                .child(i18n::tr("modal.confirm_remove_network_title")),
                        ),
                ),
        )
        .child(
            v_flex()
                .p_4()
                .gap_4()
                .child(
                    div()
                        .text_xs()
                        .text_color(solid(p.text_secondary))
                        .child(summary),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("confirm-remove-net-cancel")
                                .with_size(Size::Small)
                                .label(i18n::tr("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("confirm-remove-net-ok")
                                .with_size(Size::Small)
                                .danger()
                                .label(i18n::tr("common.remove"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_remove_network_connection(cx);
                                })),
                        ),
                ),
        )
}

fn render_settings_card(
    ws: &Workspace,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let status = &ws.default_explorer_status;
    let (status_label, status_hex): (&'static str, u32) = match status {
        DefaultExplorerStatus::Enabled => ("Active", p.status_success),
        DefaultExplorerStatus::OutdatedPath(_) => ("Needs Update", p.status_warning),
        DefaultExplorerStatus::Disabled => ("Windows Default", p.text_secondary),
        DefaultExplorerStatus::UnsupportedPlatform => ("Windows Only", p.text_muted),
    };
    let is_windows = !matches!(status, DefaultExplorerStatus::UnsupportedPlatform);
    let is_enabled = matches!(status, DefaultExplorerStatus::Enabled);

    let svc_state = ws.service_install_state;
    let svc_busy = ws.service_busy;
    let (svc_badge_label, svc_badge_hex): (SharedString, u32) = match svc_state {
        IndexServiceInstallState::Running => {
            if let Some(live) = &ws.service_live_status {
                if live.indexing {
                    ("Indexing MFT...".into(), p.status_info)
                } else if live.total_entries > 0 {
                    (
                        format!("Active ({} items)", live.total_entries).into(),
                        p.status_success,
                    )
                } else {
                    ("Active".into(), p.status_success)
                }
            } else {
                ("Active".into(), p.status_success)
            }
        }
        IndexServiceInstallState::Stopped => ("Stopped".into(), p.status_warning),
        IndexServiceInstallState::NotInstalled => ("Not Installed".into(), p.text_secondary),
        IndexServiceInstallState::Unavailable => ("Windows Only".into(), p.text_muted),
    };
    let svc_supported = svc_state != IndexServiceInstallState::Unavailable;
    let svc_running = svc_state == IndexServiceInstallState::Running;
    let svc_stopped = svc_state == IndexServiceInstallState::Stopped;
    let svc_not_installed = svc_state == IndexServiceInstallState::NotInstalled;

    let theme_subtitle: SharedString = if ws.settings.theme == ThemePreset::FilesSystem {
        let mode_label = if ws.system_is_dark {
            i18n::tr("settings.theme_mode_dark")
        } else {
            i18n::tr("settings.theme_mode_light")
        };
        rust_i18n::t!("settings.theme_files_system_desc", mode = mode_label)
            .to_string()
            .into()
    } else {
        i18n::tr("settings.theme_files_order_desc").into()
    };

    let update_busy = ws.update_state.is_busy();
    let update_anim = ws.animation_mode(cx);
    let update_download_frac: Option<f32> = match &ws.update_state {
        UpdateState::Downloading {
            downloaded_bytes,
            total_bytes: Some(total),
            ..
        } if *total > 0 => Some((*downloaded_bytes as f32 / *total as f32).clamp(0.0, 1.0)),
        _ => None,
    };
    let (update_summary, update_hex): (SharedString, u32) = match &ws.update_state {
        UpdateState::Idle => (
            format!("Installed v{CURRENT_VERSION}").into(),
            p.text_secondary,
        ),
        UpdateState::Checking => ("Checking GitHub Releases...".into(), p.status_info),
        UpdateState::UpToDate => (
            format!("v{CURRENT_VERSION} is up to date").into(),
            p.status_success,
        ),
        UpdateState::Available(info) => {
            let date_part = if info.published_at.is_empty() {
                String::new()
            } else {
                format!(" ({})", info.published_at)
            };
            (
                format!("Update {} available{date_part}", info.tag_name).into(),
                p.status_success,
            )
        }
        UpdateState::Downloading {
            info,
            downloaded_bytes,
            total_bytes,
        } => {
            let progress = match total_bytes {
                Some(total) if *total > 0 => format!(
                    "Downloading {} — {} / {}",
                    info.tag_name,
                    format_download_bytes(*downloaded_bytes),
                    format_download_bytes(*total)
                ),
                _ => format!(
                    "Downloading {} — {}",
                    info.tag_name,
                    format_download_bytes(*downloaded_bytes)
                ),
            };
            (progress.into(), p.status_info)
        }
        UpdateState::Installing(info) => (
            format!("Installing {} and restarting...", info.tag_name).into(),
            p.status_info,
        ),
        UpdateState::Failed(err) => (err.clone().into(), p.status_error),
    };

    let install_action_label: Option<&'static str> = match &ws.update_state {
        UpdateState::Available(info) => {
            if info.supports_in_app_install() {
                Some("Download & Install")
            } else {
                Some("Download from GitHub")
            }
        }
        _ => None,
    };

    let active_category = ws.settings_category;
    let has_update_badge = matches!(ws.update_state, UpdateState::Available(_));
    let config_path_display: SharedString =
        texplorer_core::AppSettings::config_path().to_string_lossy().into_owned().into();
    let custom_color_count = ws.effective_colors.active_count();
    let config_status_note: SharedString = if let Some(ref err) = ws.config_error {
        rust_i18n::t!("settings.config_warning", err = err)
            .to_string()
            .into()
    } else if let Some(ref name) = ws.active_theme_name {
        rust_i18n::t!(
            "settings.config_live_reloaded_theme",
            name = name,
            count = custom_color_count
        )
        .to_string()
        .into()
    } else if custom_color_count > 0 {
        rust_i18n::t!(
            "settings.config_live_reloaded_overrides",
            count = custom_color_count
        )
        .to_string()
        .into()
    } else {
        rust_i18n::t!("settings.config_live_reloaded", path = config_path_display)
            .to_string()
            .into()
    };

    let appearance_section = v_flex()
        .gap_2()
        .child(section_heading(i18n::tr("settings.cat_appearance").to_uppercase(), p))
        .child(
            v_flex()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .overflow_hidden()
                // Live-reloaded config.toml bar (custom colors, theme_file, fonts, scripts)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label_shared(
                            i18n::tr("settings.config_file"),
                            config_status_note,
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .child(
                                    Button::new("settings-open-config-toml")
                                        .with_size(Size::XSmall)
                                        .primary()
                                        .label(i18n::tr("settings.open_config_toml"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_config_file(cx);
                                        })),
                                )
                                .child(
                                    Button::new("settings-reload-config-toml")
                                        .with_size(Size::XSmall)
                                        .ghost()
                                        .label(i18n::tr("settings.reload_config"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.request_config_reload(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("settings-open-config-dir")
                                        .with_size(Size::XSmall)
                                        .ghost()
                                        .label(i18n::tr("settings.open_themes_folder"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_config_folder(window, cx);
                                        })),
                                )
                                .when(
                                    ws.active_theme_name.is_some() || custom_color_count > 0,
                                    |el| {
                                        el.child(
                                            Button::new("settings-clear-custom-colors")
                                                .with_size(Size::XSmall)
                                                .ghost()
                                                .label(i18n::tr("settings.reset_custom_colors"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.clear_custom_color_overrides(window, cx);
                                                })),
                                        )
                                    },
                                ),
                        ),
                )
                // UI Scale & Grid Tile Size (configurable here and in config.toml)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.ui_scale"),
                            i18n::tr("settings.ui_scale_desc"),
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(
                                    [
                                        (85u16, "85%"),
                                        (90, "90%"),
                                        (100, "100%"),
                                        (110, "110%"),
                                        (125, "125%"),
                                        (140, "140%"),
                                    ]
                                    .into_iter()
                                    .map(|(pct, label)| {
                                        let id: SharedString = format!("ui-scale-{pct}").into();
                                        choice_pill(
                                            id,
                                            label,
                                            ws.settings.ui_scale_pct == pct,
                                            p,
                                            cx.listener(move |this, _, window, cx| {
                                                this.set_ui_scale_pct(pct, window, cx);
                                            }),
                                        )
                                    }),
                                )
                                .when(
                                    !matches!(
                                        ws.settings.ui_scale_pct,
                                        85 | 90 | 100 | 110 | 125 | 140
                                    ),
                                    |el| {
                                        let custom_lbl: SharedString = rust_i18n::t!(
                                            "settings.custom_pct",
                                            pct = ws.settings.ui_scale_pct
                                        )
                                        .to_string()
                                        .into();
                                        el.child(
                                            div()
                                                .px_2p5()
                                                .py_1()
                                                .rounded(px(RADIUS_CONTROL))
                                                .bg(soft_tint(p.accent_primary, 0.14))
                                                .border_1()
                                                .border_color(solid(p.accent_primary))
                                                .text_xs()
                                                .font_medium()
                                                .text_color(solid(p.accent_primary))
                                                .child(custom_lbl),
                                        )
                                    },
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.grid_tile_size"),
                            i18n::tr("settings.grid_tile_size_desc"),
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(
                                    [
                                        (92u16, rust_i18n::t!("settings.grid_size_small", px = 92)),
                                        (116, rust_i18n::t!("settings.grid_size_default", px = 116)),
                                        (144, rust_i18n::t!("settings.grid_size_large", px = 144)),
                                        (168, rust_i18n::t!("settings.grid_size_xl", px = 168)),
                                    ]
                                    .into_iter()
                                    .map(|(px_size, label)| {
                                        let id: SharedString =
                                            format!("grid-size-{px_size}").into();
                                        choice_pill(
                                            id,
                                            label.to_string(),
                                            ws.settings.grid_item_size == px_size,
                                            p,
                                            cx.listener(move |this, _, _, cx| {
                                                this.set_grid_item_size(px_size, cx);
                                            }),
                                        )
                                    }),
                                )
                                .when(
                                    !matches!(ws.settings.grid_item_size, 92 | 116 | 144 | 168),
                                    |el| {
                                        let custom_lbl: SharedString = rust_i18n::t!(
                                            "settings.custom_px",
                                            px = ws.settings.grid_item_size
                                        )
                                        .to_string()
                                        .into();
                                        el.child(
                                            div()
                                                .px_2p5()
                                                .py_1()
                                                .rounded(px(RADIUS_CONTROL))
                                                .bg(soft_tint(p.accent_primary, 0.14))
                                                .border_1()
                                                .border_color(solid(p.accent_primary))
                                                .text_xs()
                                                .font_medium()
                                                .text_color(solid(p.accent_primary))
                                                .child(custom_lbl),
                                        )
                                    },
                                ),
                        ),
                )
                // UI Animations selector (Full / Reduced / Off — also `animations` in config.toml)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.animations"),
                            i18n::animation_mode_desc(ws.settings.animations),
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(AnimationMode::ALL.into_iter().map(|mode| {
                                    let id: SharedString =
                                        format!("anim-mode-{}", mode.as_toml_str()).into();
                                    choice_pill(
                                        id,
                                        i18n::animation_mode_label(mode),
                                        ws.settings.animations == mode,
                                        p,
                                        cx.listener(move |this, _, _, cx| {
                                            this.set_animation_mode(mode, cx);
                                        }),
                                    )
                                })),
                        ),
                )
                // Theme Palette selector (Files System / Files Dark / Files Light / Obsidian)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label_shared(i18n::tr("settings.theme_preset"), theme_subtitle, p))
                        .child(h_flex().flex_wrap().gap_1p5().children(
                            ThemePreset::ALL.into_iter().map(|preset| {
                                let active = ws.settings.theme == preset;
                                let (swatch_bg, swatch_border) = match preset {
                                    ThemePreset::FilesSystem => (
                                        if ws.system_is_dark { 0x111111 } else { 0xfafafa },
                                        p.accent_primary,
                                    ),
                                    ThemePreset::FilesDark => (0x111111, 0x50c0ff),
                                    ThemePreset::FilesLight => (0xfafafa, 0x0070cb),
                                    ThemePreset::ObsidianDark => (0x09090b, 0x34d399),
                                };

                                div()
                                    .id(preset.label())
                                    .px_2p5()
                                    .py_1()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .rounded(px(RADIUS_CONTROL))
                                    .cursor_pointer()
                                    .bg(if active {
                                        soft_tint(p.accent_primary, 0.14)
                                    } else {
                                        solid(p.bg_surface)
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        solid(p.accent_primary)
                                    } else {
                                        solid(p.border_subtle)
                                    })
                                    .hover(move |s| {
                                        if active {
                                            s
                                        } else {
                                            s.bg(solid(p.bg_hover))
                                        }
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_theme(preset, window, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(10.))
                                            .h(px(10.))
                                            .rounded(px(999.))
                                            .bg(solid(swatch_bg))
                                            .border_1()
                                            .border_color(solid(swatch_border)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(if active {
                                                solid(p.accent_primary)
                                            } else {
                                                solid(p.text_primary)
                                            })
                                            .child(i18n::theme_preset_label(preset)),
                                    )
                            }),
                        )),
                )
                // Accent selector (Files colors first, then Obsidian colors)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.accent_color"),
                            i18n::tr("settings.accent_color_desc"),
                            p,
                        ))
                        .child(h_flex().flex_wrap().gap_1p5().children(
                            AccentPreset::ALL.into_iter().map(|preset| {
                                let active = ws.settings.accent == preset;
                                let dot_hex = preset.primary_hex_for(p.is_dark);

                                div()
                                    .id(preset.label())
                                    .px_2()
                                    .py_1()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .rounded(px(RADIUS_CONTROL))
                                    .cursor_pointer()
                                    .bg(if active {
                                        soft_tint(dot_hex, 0.14)
                                    } else {
                                        solid(p.bg_surface)
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        solid(dot_hex)
                                    } else {
                                        solid(p.border_subtle)
                                    })
                                    .hover(move |s| {
                                        if active {
                                            s
                                        } else {
                                            s.bg(solid(p.bg_hover))
                                        }
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_accent(preset, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(10.))
                                            .h(px(10.))
                                            .rounded(px(999.))
                                            .bg(solid(dot_hex)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(solid(p.text_primary))
                                            .child(i18n::accent_preset_label(preset)),
                                    )
                            }),
                        )),
                )
                // Window Backdrop (Acrylic / Mica / Transparency — Windows DWM only)
                .when(is_windows, |el| el.child({
                    let current_backdrop = ws.settings.window_backdrop;
                    let current_opacity = WindowBackdrop::clamp_opacity(ws.settings.backdrop_opacity);
                    let backdrop_note: SharedString = if matches!(
                        current_backdrop,
                        WindowBackdrop::Mica | WindowBackdrop::MicaAlt
                    ) && !supports_native_mica()
                    {
                        "Windows 10 detected: using Acrylic blur fallback for Mica.".into()
                    } else {
                        current_backdrop.description().into()
                    };

                    v_flex()
                        .p_3()
                        .gap_2p5()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label_shared(
                            i18n::tr("settings.window_backdrop"),
                            backdrop_note,
                            p,
                        ))
                        .child(h_flex().flex_wrap().gap_1p5().children(
                            WindowBackdrop::ALL.into_iter().map(|mode| {
                                let id: &'static str = match mode {
                                    WindowBackdrop::None => "backdrop-none",
                                    WindowBackdrop::Acrylic => "backdrop-acrylic",
                                    WindowBackdrop::Mica => "backdrop-mica",
                                    WindowBackdrop::MicaAlt => "backdrop-mica-alt",
                                    WindowBackdrop::Transparent => "backdrop-transparent",
                                };
                                choice_pill(
                                    id,
                                    i18n::backdrop_label(mode),
                                    current_backdrop == mode,
                                    p,
                                    cx.listener(move |this, _, window, cx| {
                                        this.set_window_backdrop(mode, window, cx);
                                    }),
                                )
                            }),
                        ))
                        .when(current_backdrop.is_translucent(), |el| {
                            let min_op = f32::from(WindowBackdrop::MIN_OPACITY);
                            let max_op = f32::from(WindowBackdrop::MAX_OPACITY);
                            let progress = ((f32::from(current_opacity) - min_op)
                                / (max_op - min_op).max(1.0))
                            .clamp(0.0, 1.0);
                            let opacity_label: SharedString = format!("{current_opacity}%").into();
                            let slider_bounds = ws.backdrop_slider_bounds.clone();

                            el.child(
                                h_flex()
                                    .pt_1()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(setting_label(
                                        "Surface Opacity",
                                        "Drag or scroll to tune glass clarity vs. text contrast.",
                                        p,
                                    ))
                                    .child(
                                        h_flex()
                                            .id("backdrop-opacity-slider-wrap")
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap_2p5()
                                            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                                                cx.stop_propagation();
                                                let dy = match ev.delta {
                                                    ScrollDelta::Lines(pt) => pt.y,
                                                    ScrollDelta::Pixels(pt) => {
                                                        f32::from(pt.y) / 20.0
                                                    }
                                                };
                                                if dy.abs() > 0.001 {
                                                    let step = if dy > 0.0 { 2 } else { -2 };
                                                    this.nudge_backdrop_opacity(step, cx);
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .id("backdrop-opacity-slider")
                                                    .w(px(164.))
                                                    .h(px(24.))
                                                    .relative()
                                                    .flex()
                                                    .items_center()
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(
                                                            |this,
                                                             ev: &MouseDownEvent,
                                                             _,
                                                             cx| {
                                                                this.set_backdrop_opacity_from_position(
                                                                    ev.position.x,
                                                                    true,
                                                                    cx,
                                                                );
                                                            },
                                                        ),
                                                    )
                                                    .on_drag(
                                                        DragBackdropOpacity,
                                                        |_, _, _, cx| {
                                                            cx.stop_propagation();
                                                            cx.new(|_| EmptySliderDragView)
                                                        },
                                                    )
                                                    .on_drag_move::<DragBackdropOpacity>(
                                                        cx.listener(
                                                            |this,
                                                             ev: &DragMoveEvent<DragBackdropOpacity>,
                                                             _,
                                                             cx| {
                                                                this.set_backdrop_opacity_from_position(
                                                                    ev.event.position.x,
                                                                    true,
                                                                    cx,
                                                                );
                                                            },
                                                        ),
                                                    )
                                                    .on_mouse_up(
                                                        MouseButton::Left,
                                                        cx.listener(
                                                            |this, _: &MouseUpEvent, _, cx| {
                                                                this.finish_backdrop_opacity_drag(
                                                                    cx,
                                                                );
                                                            },
                                                        ),
                                                    )
                                                    .on_mouse_up_out(
                                                        MouseButton::Left,
                                                        cx.listener(
                                                            |this, _: &MouseUpEvent, _, cx| {
                                                                this.finish_backdrop_opacity_drag(
                                                                    cx,
                                                                );
                                                            },
                                                        ),
                                                    )
                                                    .child(
                                                        div()
                                                            .w_full()
                                                            .h(px(4.))
                                                            .rounded(px(999.))
                                                            .bg(solid(p.border))
                                                            .overflow_hidden()
                                                            .child(
                                                                div()
                                                                    .h_full()
                                                                    .w(relative(progress))
                                                                    .bg(solid(p.accent_primary)),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .top(px(6.))
                                                            .left(relative(progress))
                                                            .ml(px(-6.))
                                                            .w(px(12.))
                                                            .h(px(12.))
                                                            .rounded(px(999.))
                                                            .bg(solid(p.accent_primary))
                                                            .border_2()
                                                            .border_color(solid(p.bg_base)),
                                                    )
                                                    .child(
                                                        canvas(
                                                            move |bounds, _, _| {
                                                                slider_bounds.set(Some(bounds));
                                                            },
                                                            |_, _, _, _| {},
                                                        )
                                                        .absolute()
                                                        .inset_0(),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .w(px(40.))
                                                    .flex_shrink_0()
                                                    .text_right()
                                                    .font_family("Consolas")
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(solid(p.text_primary))
                                                    .child(opacity_label),
                                            ),
                                    ),
                            )
                        })
                }))
                // File & Folder Icon Style selector (Windows Shell icons / Linux Freedesktop icon themes)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.icon_style"),
                            match ws.settings.icon_style {
                                IconStyle::SystemFiles => {
                                    if is_windows {
                                        i18n::tr("settings.icon_system_files_desc_win")
                                    } else {
                                        i18n::tr("settings.icon_system_files_desc_unix")
                                    }
                                }
                                IconStyle::SystemAll => {
                                    if is_windows {
                                        i18n::tr("settings.icon_system_all_desc_win")
                                    } else {
                                        i18n::tr("settings.icon_system_all_desc_unix")
                                    }
                                }
                                IconStyle::Minimal => {
                                    i18n::tr("settings.icon_minimal_desc")
                                }
                            },
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .child(choice_pill(
                                    "icon-style-sys-files",
                                    i18n::tr("settings.icon_system_files"),
                                    ws.settings.icon_style == IconStyle::SystemFiles,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_icon_style(IconStyle::SystemFiles, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "icon-style-sys-all",
                                    if is_windows {
                                        i18n::tr("settings.icon_system_all_win")
                                    } else {
                                        i18n::tr("settings.icon_system_all_unix")
                                    },
                                    ws.settings.icon_style == IconStyle::SystemAll,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_icon_style(IconStyle::SystemAll, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "icon-style-minimal",
                                    i18n::tr("settings.icon_minimal"),
                                    ws.settings.icon_style == IconStyle::Minimal,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_icon_style(IconStyle::Minimal, cx);
                                    }),
                                )),
                        ),
                )
                // Size unit
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.size_unit"),
                            i18n::tr("settings.size_unit_desc"),
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .gap_1()
                                .child(choice_pill(
                                    "unit-bin",
                                    i18n::tr("settings.size_binary_short"),
                                    ws.settings.size_unit == SizeUnit::Binary,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_size_unit(SizeUnit::Binary, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "unit-dec",
                                    i18n::tr("settings.size_decimal_short"),
                                    ws.settings.size_unit == SizeUnit::Decimal,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_size_unit(SizeUnit::Decimal, cx);
                                    }),
                                )),
                        ),
                )
                // Date format
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label_shared(
                            i18n::tr("settings.date_format"),
                            if ws.settings.date_format == DateFormat::Auto {
                                let resolved_lbl = match resolve_date_format(DateFormat::Auto) {
                                    DateFormat::Dmy => i18n::tr("settings.date_format_dmy"),
                                    DateFormat::Mdy => i18n::tr("settings.date_format_mdy"),
                                    DateFormat::Iso | DateFormat::Auto => {
                                        i18n::tr("settings.date_format_iso")
                                    }
                                };
                                rust_i18n::t!(
                                    "settings.date_format_auto_desc",
                                    resolved = resolved_lbl
                                )
                                .to_string()
                                .into()
                            } else {
                                i18n::tr("settings.date_format_desc").into()
                            },
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .child(choice_pill(
                                    "date-fmt-auto",
                                    i18n::tr("settings.date_format_auto"),
                                    ws.settings.date_format == DateFormat::Auto,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_date_format(DateFormat::Auto, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "date-fmt-iso",
                                    i18n::tr("settings.date_format_iso"),
                                    ws.settings.date_format == DateFormat::Iso,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_date_format(DateFormat::Iso, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "date-fmt-dmy",
                                    i18n::tr("settings.date_format_dmy"),
                                    ws.settings.date_format == DateFormat::Dmy,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_date_format(DateFormat::Dmy, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "date-fmt-mdy",
                                    i18n::tr("settings.date_format_mdy"),
                                    ws.settings.date_format == DateFormat::Mdy,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_date_format(DateFormat::Mdy, cx);
                                    }),
                                )),
                        ),
                )
                // Default view mode
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(setting_label(
                            i18n::tr("settings.default_view_mode"),
                            i18n::tr("settings.default_view_mode"),
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .gap_1()
                                .child(choice_pill(
                                    "dvm-details",
                                    i18n::tr("view.details"),
                                    ws.settings.default_view_mode == ViewMode::Details,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_default_view_mode(ViewMode::Details, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "dvm-grid",
                                    i18n::tr("view.grid"),
                                    ws.settings.default_view_mode == ViewMode::Grid,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_default_view_mode(ViewMode::Grid, cx);
                                    }),
                                ))
                                .child(choice_pill(
                                    "dvm-compact",
                                    i18n::tr("view.compact"),
                                    ws.settings.default_view_mode == ViewMode::Compact,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_default_view_mode(ViewMode::Compact, cx);
                                    }),
                                )),
                        ),
                ),
        );

    let saved_folder_sort_count = ws.folder_sorts.len();
    let interface_section = v_flex()
        .gap_2()
        .child(section_heading(i18n::tr("settings.cat_interface").to_uppercase(), p))
        .child(
            v_flex()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .overflow_hidden()
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            "Top Tab Bar",
                            "Show or hide browser tabs in the window header.",
                            p,
                        ))
                        .child(choice_pill(
                            "ui-show-tabs",
                            if ws.settings.show_tabs { "Visible" } else { "Hidden" },
                            ws.settings.show_tabs,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_show_tabs(cx);
                            }),
                        )),
                )
                .when(is_windows && ws.settings.show_tabs, |el| {
                    el.child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .border_b_1()
                            .border_color(solid(p.border_subtle))
                            .child(setting_label(
                                "Win+E When Already Open",
                                "Open a separate TExplorer window or add a new tab when pressing Win+E.",
                                p,
                            ))
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .child(choice_pill(
                                        "ui-win-e-new-window",
                                        "New Window",
                                        ws.settings.win_e_new_window,
                                        p,
                                        cx.listener(|this, _, _, cx| {
                                            this.set_win_e_new_window(true, cx);
                                        }),
                                    ))
                                    .child(choice_pill(
                                        "ui-win-e-new-tab",
                                        "New Tab",
                                        !ws.settings.win_e_new_window,
                                        p,
                                        cx.listener(|this, _, _, cx| {
                                            this.set_win_e_new_window(false, cx);
                                        }),
                                    )),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            "Header Title (TExplorer)",
                            "Show or hide the TExplorer title text at the top-left.",
                            p,
                        ))
                        .child(choice_pill(
                            "ui-show-brand",
                            if ws.settings.show_brand_title {
                                "Visible"
                            } else {
                                "Hidden"
                            },
                            ws.settings.show_brand_title,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_show_brand_title(cx);
                            }),
                        )),
                )
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            "Restore Tabs & Window on Startup",
                            "Automatically reopen your previous tabs, Dual-Pane splits, and window size.",
                            p,
                        ))
                        .child(choice_pill(
                            "set-restore-session",
                            if ws.settings.restore_tabs_on_startup {
                                "Enabled"
                            } else {
                                "Disabled"
                            },
                            ws.settings.restore_tabs_on_startup,
                            p,
                            cx.listener(|this, _, window, cx| {
                                this.toggle_restore_tabs_on_startup(window, cx);
                            }),
                        )),
                )
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.file_list_scrollbar"),
                            i18n::tr("settings.file_list_scrollbar_desc"),
                            p,
                        ))
                        .child(choice_pill(
                            "ui-file-list-scrollbar",
                            if ws.settings.show_file_list_scrollbar {
                                i18n::tr("common.visible")
                            } else {
                                i18n::tr("common.hidden")
                            },
                            ws.settings.show_file_list_scrollbar,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_file_list_scrollbar(cx);
                            }),
                        )),
                )
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            i18n::tr("settings.show_file_extensions"),
                            i18n::tr("settings.show_file_extensions_desc"),
                            p,
                        ))
                        .child(choice_pill(
                            "ui-show-file-extensions",
                            if ws.settings.show_file_extensions {
                                i18n::tr("common.visible")
                            } else {
                                i18n::tr("common.hidden")
                            },
                            ws.settings.show_file_extensions,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_show_file_extensions(cx);
                            }),
                        )),
                )
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(setting_label(
                                    i18n::tr("settings.remember_folder_sort"),
                                    i18n::tr("settings.remember_folder_sort_desc"),
                                    p,
                                ))
                                .child(choice_pill(
                                    "ui-remember-folder-sort",
                                    if ws.settings.remember_folder_sort {
                                        i18n::tr("common.enabled")
                                    } else {
                                        i18n::tr("common.disabled")
                                    },
                                    ws.settings.remember_folder_sort,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.toggle_remember_folder_sort(cx);
                                    }),
                                )),
                        )
                        .when(saved_folder_sort_count > 0, |el| {
                            let count_label: SharedString = i18n::tr1(
                                "settings.saved_folder_sorts_count",
                                "count",
                                saved_folder_sort_count,
                            )
                            .into();
                            el.child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(solid(p.text_muted))
                                            .child(count_label),
                                    )
                                    .child(
                                        Button::new("ui-reset-all-folder-sorts")
                                            .with_size(Size::XSmall)
                                            .ghost()
                                            .label(i18n::tr("settings.reset_saved_folder_sorts"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_all_folder_sorts(cx);
                                            })),
                                    ),
                            )
                        }),
                )
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(setting_label(
                                    "Sidebar Categories",
                                    "Drag categories to reorder them, or toggle visibility. You can also drag category headers directly in the sidebar.",
                                    p,
                                ))
                                .when(ws.settings.has_custom_sidebar_sections(), |el| {
                                    el.child(
                                        Button::new("sb-sec-reset")
                                            .with_size(Size::XSmall)
                                            .ghost()
                                            .label(i18n::tr("common.reset"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_sidebar_sections(cx);
                                            })),
                                    )
                                }),
                        )
                        .child({
                            let ordered = ws.settings.normalized_sidebar_order();
                            v_flex().gap_1p5().children(
                                ordered
                                    .into_iter()
                                    .filter(|section| is_windows || *section != SidebarSection::LinuxWsl)
                                    .enumerate()
                                    .map(|(idx, section)| {
                                    let visible = ws.settings.is_sidebar_section_visible(section);
                                    let collapsed =
                                        ws.settings.is_sidebar_section_collapsed(section);
                                    let icon = match section {
                                        SidebarSection::QuickAccess => LucideIcon::Folder,
                                        SidebarSection::Pinned => LucideIcon::Pin,
                                        SidebarSection::Drives => LucideIcon::HardDrive,
                                        SidebarSection::Network => LucideIcon::Network,
                                        SidebarSection::LinuxWsl => LucideIcon::Terminal,
                                    };
                                    let drag_payload = DraggedSidebarSection {
                                        section,
                                        label: section.label().into(),
                                    };

                                    h_flex()
                                        .id(("sb-sec-row", idx))
                                        .w_full()
                                        .px_2p5()
                                        .py_1p5()
                                        .gap_2()
                                        .items_center()
                                        .justify_between()
                                        .rounded(px(RADIUS_CONTROL))
                                        .cursor_grab()
                                        .bg(solid(p.bg_surface))
                                        .border_1()
                                        .border_color(solid(p.border_subtle))
                                        .hover(move |s| s.border_color(solid(p.border)))
                                        .on_drag(drag_payload, move |drag, cursor_offset, _, cx| {
                                            cx.new(|_| SidebarDragGhost {
                                                label: drag.label.clone(),
                                                palette: p,
                                                cursor_offset,
                                            })
                                        })
                                        .drag_over::<DraggedSidebarSection>(
                                            move |style, drag, _, _| {
                                                if drag.section != section {
                                                    style
                                                        .bg(soft_tint(p.accent_primary, 0.14))
                                                        .border_color(solid(p.accent_primary))
                                                } else {
                                                    style
                                                }
                                            },
                                        )
                                        .on_drop(cx.listener(
                                            move |this, drag: &DraggedSidebarSection, _, cx| {
                                                cx.stop_propagation();
                                                this.reorder_sidebar_section(
                                                    drag.section,
                                                    section,
                                                    cx,
                                                );
                                            },
                                        ))
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap_2()
                                                .child(drag_grip_handle(p))
                                                .child(Icon::new(icon).xsmall().text_color(
                                                    if visible {
                                                        solid(p.accent_primary)
                                                    } else {
                                                        solid(p.text_muted)
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(if visible {
                                                            solid(p.text_primary)
                                                        } else {
                                                            solid(p.text_muted)
                                                        })
                                                        .child(section.label()),
                                                )
                                                .when(visible && collapsed, |el| {
                                                    el.child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .text_color(solid(p.text_muted))
                                                            .child("(Collapsed)"),
                                                    )
                                                }),
                                        )
                                        .child(choice_pill(
                                            ("sb-sec-vis", idx),
                                            if visible { "Visible" } else { "Hidden" },
                                            visible,
                                            p,
                                            cx.listener(move |this, _, _, cx| {
                                                this.toggle_sidebar_section_visible(section, cx);
                                            }),
                                        ))
                                },
                            ))
                        }),
                )
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(setting_label(
                                    "Quick Access",
                                    "Drag any folder, pinned folder, or Recycle Bin / Trash to reorder freely, or toggle visibility.",
                                    p,
                                ))
                                .when(
                                    ws.settings.has_custom_quick_access(&ws.known_folders),
                                    |el| {
                                        el.child(
                                            Button::new("qa-reset")
                                                .with_size(Size::XSmall)
                                                .ghost()
                                                .label(i18n::tr("common.reset"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.reset_quick_access(cx);
                                                })),
                                        )
                                    },
                                ),
                        )
                        .child({
                            let unified_qa = ws
                                .settings
                                .ordered_quick_access_items(&ws.known_folders, true);
                            v_flex().gap_1p5().children(
                                unified_qa.into_iter().enumerate().filter_map(|(idx, item)| {
                                    let (icon, label, visible, is_pinned, known_kind, pinned_path) =
                                        match &item {
                                            QuickAccessItem::Known(kind) => {
                                                let folder = ws
                                                    .known_folders
                                                    .iter()
                                                    .find(|f| f.kind == *kind)?;
                                                (
                                                    known_folder_icon(*kind),
                                                    SharedString::from(folder.name.clone()),
                                                    ws.settings.is_quick_access_visible(*kind),
                                                    false,
                                                    Some(*kind),
                                                    None,
                                                )
                                            }
                                            QuickAccessItem::Pinned(path) => {
                                                let name = path
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().into_owned())
                                                    .unwrap_or_else(|| path.display().to_string());
                                                (
                                                    LucideIcon::Pin,
                                                    SharedString::from(name),
                                                    true,
                                                    true,
                                                    None,
                                                    Some(path.clone()),
                                                )
                                            }
                                            QuickAccessItem::Trash => (
                                                LucideIcon::Trash,
                                                SharedString::from(if cfg!(target_os = "windows") {
                                                    "Recycle Bin"
                                                } else {
                                                    "Trash"
                                                }),
                                                ws.settings.show_trash_in_quick_access,
                                                false,
                                                None,
                                                None,
                                            ),
                                        };
                                    let item_over = item.clone();
                                    let item_drop = item.clone();
                                    let drag_payload = DraggedQuickAccessItem {
                                        item,
                                        label: label.clone(),
                                    };

                                    Some(
                                        h_flex()
                                            .id(("qa-row", idx))
                                            .w_full()
                                            .px_2p5()
                                            .py_1p5()
                                            .gap_2()
                                            .items_center()
                                            .justify_between()
                                            .rounded(px(RADIUS_CONTROL))
                                            .cursor_grab()
                                            .bg(solid(p.bg_surface))
                                            .border_1()
                                            .border_color(solid(p.border_subtle))
                                            .hover(move |s| s.border_color(solid(p.border)))
                                            .on_drag(
                                                drag_payload,
                                                move |drag, cursor_offset, _, cx| {
                                                    cx.new(|_| SidebarDragGhost {
                                                        label: drag.label.clone(),
                                                        palette: p,
                                                        cursor_offset,
                                                    })
                                                },
                                            )
                                            .drag_over::<DraggedQuickAccessItem>(
                                                move |style, drag, _, _| {
                                                    if !drag.item.matches(&item_over) {
                                                        style
                                                            .bg(soft_tint(p.accent_primary, 0.14))
                                                            .border_color(solid(p.accent_primary))
                                                    } else {
                                                        style
                                                    }
                                                },
                                            )
                                            .on_drop(cx.listener(
                                                move |this,
                                                      drag: &DraggedQuickAccessItem,
                                                      _,
                                                      cx| {
                                                    cx.stop_propagation();
                                                    this.reorder_quick_access_item(
                                                        drag.item.clone(),
                                                        item_drop.clone(),
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .child(
                                                h_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(drag_grip_handle(p))
                                                    .child(Icon::new(icon).xsmall().text_color(
                                                        if visible {
                                                            solid(p.accent_primary)
                                                        } else {
                                                            solid(p.text_muted)
                                                        },
                                                    ))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .truncate()
                                                            .text_xs()
                                                            .font_medium()
                                                            .text_color(if visible {
                                                                solid(p.text_primary)
                                                            } else {
                                                                solid(p.text_muted)
                                                            })
                                                            .child(label),
                                                    )
                                                    .when(is_pinned, |el| {
                                                        el.child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(3.))
                                                                .bg(solid(p.bg_elevated))
                                                                .text_size(px(10.5))
                                                                .text_color(solid(p.text_muted))
                                                                .child(i18n::tr("nav.pinned")),
                                                        )
                                                    }),
                                            )
                                            .child(if let Some(kind) = known_kind {
                                                choice_pill(
                                                    ("qa-vis", idx),
                                                    if visible { "Visible" } else { "Hidden" },
                                                    visible,
                                                    p,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.toggle_quick_access(kind, cx);
                                                    }),
                                                )
                                                .into_any_element()
                                            } else if let Some(path_unpin) = pinned_path {
                                                Button::new(("qa-unpin", idx))
                                                    .with_size(Size::XSmall)
                                                    .ghost()
                                                    .icon(LucideIcon::X)
                                                    .tooltip(i18n::tr("settings.unpin_quick_access"))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.unpin_folder(&path_unpin, cx);
                                                    }))
                                                    .into_any_element()
                                            } else {
                                                choice_pill(
                                                    "qa-trash-vis",
                                                    if visible { "Visible" } else { "Hidden" },
                                                    visible,
                                                    p,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.toggle_trash_in_quick_access(cx);
                                                    }),
                                                )
                                                .into_any_element()
                                            }),
                                    )
                                }),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_t_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            "P2P Transfer Row in Network",
                            "Show the text \"P2P Transfer\" entry inside the Network sidebar section (disabled by default; the Network header button & Home Tools card stay available).",
                            p,
                        ))
                        .child(choice_pill(
                            "sb-p2p-row-vis",
                            if ws.settings.show_sidebar_p2p_row {
                                "Visible"
                            } else {
                                "Hidden"
                            },
                            ws.settings.show_sidebar_p2p_row,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_sidebar_p2p_row(cx);
                            }),
                        )),
                ),
        );

    let search_section = v_flex()
        .gap_2()
        .child(section_heading("SEARCH & INDEXING", p))
        .child(
            v_flex()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .overflow_hidden()
                .when(is_windows, |el| {
                    el.child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .border_b_1()
                            .border_color(solid(p.border_subtle))
                            .child(setting_label(
                                "NTFS MFT + USN Index Service",
                                "Read-only background service for <10 ms global search (Ctrl+K) and instant folder sizes without UAC.",
                                p,
                            ))
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded(px(RADIUS_CONTROL))
                                            .bg(soft_tint(svc_badge_hex, 0.14))
                                            .text_size(px(13.))
                                            .font_medium()
                                            .text_color(solid(svc_badge_hex))
                                            .child(svc_badge_label),
                                    )
                                    .when(svc_supported && svc_not_installed, |el| {
                                        el.child(
                                            Button::new("svc-install")
                                                .with_size(Size::XSmall)
                                                .primary()
                                                .disabled(svc_busy)
                                                .label(i18n::tr("settings.install_start"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.install_mft_service(cx);
                                                })),
                                        )
                                    })
                                    .when(svc_supported && svc_stopped, |el| {
                                        el.child(
                                            Button::new("svc-start")
                                                .with_size(Size::XSmall)
                                                .primary()
                                                .disabled(svc_busy)
                                                .label(i18n::tr("settings.start"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.start_mft_service(cx);
                                                })),
                                        )
                                    })
                                    .when(svc_supported && svc_running, |el| {
                                        el.child(
                                            Button::new("svc-rebuild")
                                                .with_size(Size::XSmall)
                                                .disabled(svc_busy)
                                                .label(i18n::tr("settings.rebuild"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rebuild_mft_index(cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("svc-uninstall")
                                                .with_size(Size::XSmall)
                                                .danger()
                                                .disabled(svc_busy)
                                                .label(i18n::tr("settings.uninstall"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.uninstall_mft_service(cx);
                                                })),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .border_b_1()
                            .border_color(solid(p.border_subtle))
                            .child(setting_label(
                                "Use MFT Index Service",
                                "Prefer the background NTFS index service over multi-threaded fallback walk when available.",
                                p,
                            ))
                            .child(choice_pill(
                                "set-use-mft",
                                if ws.settings.use_mft_service {
                                    "Enabled"
                                } else {
                                    "Disabled"
                                },
                                ws.settings.use_mft_service,
                                p,
                                cx.listener(|this, _, _, cx| {
                                    this.toggle_use_mft_service(cx);
                                }),
                            )),
                    )
                })
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(setting_label(
                            "Calculate Folder Sizes",
                            if is_windows {
                                "Resolve recursive folder byte totals in Details view (instant via MFT Service or background walk)."
                            } else {
                                "Resolve recursive folder byte totals in Details view via multi-threaded background walk."
                            },
                            p,
                        ))
                        .child(choice_pill(
                            "set-folder-sizes",
                            if ws.settings.calculate_folder_sizes {
                                "Enabled"
                            } else {
                                "Disabled"
                            },
                            ws.settings.calculate_folder_sizes,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_calculate_folder_sizes(cx);
                            }),
                        )),
                ),
        );

    let windows_section = v_flex()
        .gap_2()
        .child(section_heading("WINDOWS INTEGRATION", p))
        .child(
            v_flex()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .overflow_hidden()
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(setting_label(
                            "Set TExplorer as Default File Manager",
                            "Registers per-user HKCU folder handlers (no UAC). Keeps taskbar, desktop, and Control Panel untouched.",
                            p,
                        ))
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(RADIUS_CONTROL))
                                        .bg(soft_tint(status_hex, 0.14))
                                        .text_size(px(13.))
                                        .font_medium()
                                        .text_color(solid(status_hex))
                                        .child(status_label),
                                )
                                .when(is_windows && !is_enabled, |el| {
                                    el.child(
                                        Button::new("win-enable-default")
                                            .with_size(Size::XSmall)
                                            .primary()
                                            .label(i18n::tr("common.enabled"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.enable_default_file_manager(cx);
                                            })),
                                    )
                                })
                                .when(is_windows && is_enabled, |el| {
                                    el.child(
                                        Button::new("win-restore-default")
                                            .with_size(Size::XSmall)
                                            .danger()
                                            .label(i18n::tr("settings.restore_windows_explorer"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.restore_default_file_manager(cx);
                                            })),
                                    )
                                }),
                        ),
                )
                .when(is_windows, |el| {
                    let daemon_running = texplorer_platform::is_win_e_daemon_running();
                    el.child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .border_b_1()
                            .border_color(solid(p.border_subtle))
                            .child(setting_label(
                                "Intercept Win+E Shortcut",
                                "Opens TExplorer on Win+E across all Windows 10 & Windows 11 versions (including 26H2) via HKCU Shell routing and a tiny background shortcut listener (no reboot or UAC).",
                                p,
                            ))
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_2()
                                    .when(daemon_running, |row| {
                                        row.child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(RADIUS_CONTROL))
                                                .bg(soft_tint(p.status_success, 0.14))
                                                .text_size(px(13.))
                                                .font_medium()
                                                .text_color(solid(p.status_success))
                                                .child(i18n::tr("settings.lang_active_badge")),
                                        )
                                    })
                                    .child(choice_pill(
                                        "win-e-toggle",
                                        if ws.settings.intercept_win_e {
                                            "Enabled"
                                        } else {
                                            "Disabled"
                                        },
                                        ws.settings.intercept_win_e,
                                        p,
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_intercept_win_e(cx);
                                        }),
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .border_b_1()
                            .border_color(solid(p.border_subtle))
                            .child(setting_label(
                                "Native Windows Context Menu by Default",
                                "Swaps Right-click and Shift + Right-click on local files and folders: Right-click opens the native Windows Shell menu directly, and Shift + Right-click opens TExplorer's menu.",
                                p,
                            ))
                            .child(choice_pill(
                                "win-native-ctx-toggle",
                                if ws.settings.native_context_menu_default {
                                    "Enabled"
                                } else {
                                    "Disabled"
                                },
                                ws.settings.native_context_menu_default,
                                p,
                                cx.listener(|this, _, _, cx| {
                                    this.toggle_native_context_menu_default(cx);
                                }),
                            )),
                    )
                    .child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .border_b_1()
                            .border_color(solid(p.border_subtle))
                            .child(setting_label(
                                "Instant Launch (Keep Running in System Tray)",
                                "Closing the last window hides TExplorer in the System Tray (0% idle CPU/GPU) so Win+E and relaunches open instantaneously (~15 ms). Right-click the tray icon or press Ctrl+Q to exit.",
                                p,
                            ))
                            .child(choice_pill(
                                "win-bg-prewarm-toggle",
                                if ws.settings.keep_running_in_background {
                                    "Enabled"
                                } else {
                                    "Disabled"
                                },
                                ws.settings.keep_running_in_background,
                                p,
                                cx.listener(|this, _, _, cx| {
                                    this.toggle_keep_running_in_background(cx);
                                }),
                            )),
                    )
                    .child(
                        h_flex()
                            .p_3()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(setting_label(
                                "Pre-warm TExplorer at Windows Sign-in",
                                "Starts TExplorer silently hidden in the System Tray when you sign in to Windows so even your very first Win+E opens instantly.",
                                p,
                            ))
                            .child(choice_pill(
                                "win-startup-prewarm-toggle",
                                if ws.settings.start_minimized_with_windows {
                                    "Enabled"
                                } else {
                                    "Disabled"
                                },
                                ws.settings.start_minimized_with_windows,
                                p,
                                cx.listener(|this, _, window, cx| {
                                    this.toggle_start_minimized_with_windows(window, cx);
                                }),
                            )),
                    )
                }),
        );

    let updates_section = v_flex()
        .gap_2()
        .child(section_heading(i18n::tr("settings.cat_updates").to_uppercase(), p))
        .child(
            v_flex()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .overflow_hidden()
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(solid(p.text_primary))
                                        .child(format!("TExplorer v{CURRENT_VERSION}")),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .when(update_busy, |el| {
                                            el.child(animate_spinner(
                                                "upd-status-spinner",
                                                solid(update_hex),
                                                Size::XSmall,
                                                update_anim,
                                            ))
                                        })
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(solid(update_hex))
                                                .child(update_summary),
                                        ),
                                )
                                .when_some(update_download_frac, |el, frac| {
                                    el.child(
                                        div()
                                            .mt_1()
                                            .w_full()
                                            .max_w(px(280.))
                                            .h(px(4.))
                                            .rounded(px(2.))
                                            .bg(solid(p.border_subtle))
                                            .overflow_hidden()
                                            .child(animate_live_progress(
                                                div().h_full().bg(solid(p.accent_primary)),
                                                "upd-download-bar-anim",
                                                frac,
                                                update_anim,
                                            )),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_1p5()
                                .when_some(install_action_label, |el, lbl| {
                                    el.child(
                                        Button::new("upd-install")
                                            .with_size(Size::XSmall)
                                            .primary()
                                            .label(lbl)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.start_update_install(cx);
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("upd-check")
                                        .with_size(Size::XSmall)
                                        .disabled(update_busy)
                                        .label(if update_busy {
                                            i18n::tr("settings.checking_updates")
                                        } else {
                                            i18n::tr("settings.check_updates_now")
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.check_for_updates(true, cx);
                                        })),
                                )
                                .child(
                                    Button::new("upd-releases")
                                        .with_size(Size::XSmall)
                                        .ghost()
                                        .icon(LucideIcon::ExternalLink)
                                        .tooltip(i18n::tr("settings.open_github_releases"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_releases_page(cx);
                                        })),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .p_3()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(setting_label(
                            "Automatic Update Check",
                            "Check GitHub Releases quietly when TExplorer starts.",
                            p,
                        ))
                        .child(choice_pill(
                            "upd-auto-toggle",
                            if ws.settings.auto_check_updates {
                                "Enabled"
                            } else {
                                "Disabled"
                            },
                            ws.settings.auto_check_updates,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_auto_check_updates(cx);
                            }),
                        )),
                ),
        );

    let active_content = match active_category {
        SettingsCategory::Appearance => appearance_section.into_any_element(),
        SettingsCategory::Language => render_language_section(ws, p, cx),
        SettingsCategory::Interface => interface_section.into_any_element(),
        SettingsCategory::Shortcuts => render_shortcuts_section(ws, p, cx),
        SettingsCategory::Search => search_section.into_any_element(),
        SettingsCategory::Windows => windows_section.into_any_element(),
        SettingsCategory::Updates => updates_section.into_any_element(),
    };

    v_flex()
        .id("settings-modal-card")
        .w(px(860.))
        .h(px(590.))
        .bg(solid(p.bg_surface))
        .border_1()
        .border_color(solid(p.border))
        .rounded(px(RADIUS_ROW))
        .overflow_hidden()
        .occlude()
        // Header
        .child(
            h_flex()
                .w_full()
                .h(px(44.))
                .px_4()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .bg(solid(p.bg_elevated))
                .border_b_1()
                .border_color(solid(p.border_subtle))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Icon::new(LucideIcon::Settings)
                                .small()
                                .text_color(solid(p.accent_primary)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(solid(p.text_primary))
                                .child(i18n::tr("settings.title")),
                        ),
                )
                .child(
                    Button::new("settings-close")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(LucideIcon::X)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_modal(cx);
                        })),
                ),
        )
        // Two-column split body: left category rail + right scrollable section content
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                // Left Category Sidebar
                .child(
                    v_flex()
                        .id("settings-category-rail")
                        .w(px(214.))
                        .h_full()
                        .flex_shrink_0()
                        .p_2p5()
                        .gap_1()
                        .bg(solid(p.bg_base))
                        .border_r_1()
                        .border_color(solid(p.border_subtle))
                        .children(SettingsCategory::ALL.iter().copied().map(|cat| {
                            let selected = active_category == cat;
                            let dot_color: Option<u32> = match cat {
                                SettingsCategory::Updates if has_update_badge => {
                                    Some(p.accent_primary)
                                }
                                _ => None,
                            };

                            h_flex()
                                .id(cat.id())
                                .w_full()
                                .h(px(36.))
                                .px_2p5()
                                .gap_2()
                                .items_center()
                                .justify_between()
                                .rounded(px(RADIUS_CONTROL))
                                .cursor_pointer()
                                .bg(if selected {
                                    soft_tint(p.accent_primary, if p.is_dark { 0.16 } else { 0.12 })
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .border_1()
                                .border_color(if selected {
                                    soft_tint(p.accent_primary, 0.35)
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .hover(move |s| {
                                    if selected {
                                        s
                                    } else {
                                        s.bg(solid(p.bg_hover))
                                    }
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_settings_category(cat, cx);
                                }))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            Icon::new(cat.icon()).xsmall().text_color(if selected {
                                                solid(p.accent_primary)
                                            } else {
                                                solid(p.text_secondary)
                                            }),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(if selected {
                                                    solid(p.text_primary)
                                                } else {
                                                    solid(p.text_secondary)
                                                })
                                                .child(cat.label()),
                                        ),
                                )
                                .when_some(dot_color, |el, hex| {
                                    el.child(
                                        div()
                                            .w(px(6.))
                                            .h(px(6.))
                                            .flex_shrink_0()
                                            .rounded(px(999.))
                                            .bg(solid(hex)),
                                    )
                                })
                        })),
                )
                // Right Scrollable Settings Content Pane
                .child(
                    v_flex()
                        .id("settings-content-pane")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scrollbar()
                        .p_4()
                        .gap_4()
                        .bg(solid(p.bg_surface))
                        .child(active_content),
                ),
        )
}

fn render_language_section(
    ws: &Workspace,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> gpui_kit::AnyElement {
    let configured = ws.settings.language.trim();
    let is_auto = configured.eq_ignore_ascii_case("auto");
    let effective_code = i18n::resolve_effective_locale(configured);
    let system_resolved = i18n::resolve_effective_locale("auto");
    let system_resolved_name = i18n::language_info(system_resolved).native_name;

    v_flex()
        .w_full()
        .gap_3()
        .child(
            v_flex()
                .gap_1()
                .child(section_heading(i18n::tr("settings.lang_title").to_uppercase(), p))
                .child(
                    div()
                        .text_xs()
                        .text_color(solid(p.text_muted))
                        .child(i18n::tr("settings.lang_subtitle")),
                ),
        )
        .child(
            v_flex()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .overflow_hidden()
                .children(i18n::SUPPORTED_LANGUAGES.iter().enumerate().map(|(idx, lang)| {
                    let selected = !is_auto && effective_code == lang.code;
                    let is_default = lang.code == "en";
                    let code_owned = lang.code.to_string();
                    let code_badge: SharedString = lang.code.into();
                    let sub_name: SharedString = if lang.native_name == lang.english_name {
                        lang.code.into()
                    } else {
                        format!("{}  ·  {}", lang.english_name, lang.code).into()
                    };

                    h_flex()
                        .id(("lang-option", idx))
                        .w_full()
                        .px_3()
                        .py_2p5()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .cursor_pointer()
                        .border_b_1()
                        .border_color(solid(p.border_subtle))
                        .bg(if selected {
                            soft_tint(p.accent_primary, if p.is_dark { 0.14 } else { 0.10 })
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .hover(move |s| {
                            if selected {
                                s
                            } else {
                                s.bg(solid(p.bg_hover))
                            }
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_language(code_owned.clone(), cx);
                        }))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(solid(p.text_primary))
                                                .child(lang.native_name),
                                        )
                                        .when(is_default, |el| {
                                            el.child(
                                                div()
                                                    .px_1p5()
                                                    .py(px(1.))
                                                    .rounded(px(4.))
                                                    .bg(solid(p.bg_elevated))
                                                    .border_1()
                                                    .border_color(solid(p.border_subtle))
                                                    .text_size(px(10.))
                                                    .font_medium()
                                                    .text_color(solid(p.text_secondary))
                                                    .child(i18n::tr("settings.lang_default_badge")),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(solid(p.text_muted))
                                        .child(sub_name),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_2()
                                .when(selected, |el| {
                                    el.child(
                                        div()
                                            .px_2()
                                            .py(px(2.))
                                            .rounded(px(RADIUS_CONTROL))
                                            .bg(soft_tint(p.accent_primary, 0.18))
                                            .text_size(px(11.))
                                            .font_medium()
                                            .text_color(solid(p.accent_primary))
                                            .child(i18n::tr("settings.lang_active_badge")),
                                    )
                                    .child(
                                        Icon::new(LucideIcon::Check)
                                            .xsmall()
                                            .text_color(solid(p.accent_primary)),
                                    )
                                })
                                .when(!selected, |el| {
                                    el.child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(11.))
                                            .text_color(solid(p.text_muted))
                                            .child(code_badge),
                                    )
                                }),
                        )
                }))
                // Optional System Auto-Detect entry at bottom (opt-in; English remains default)
                .child(
                    h_flex()
                        .id("lang-option-auto")
                        .w_full()
                        .px_3()
                        .py_2p5()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .cursor_pointer()
                        .bg(if is_auto {
                            soft_tint(p.accent_primary, if p.is_dark { 0.14 } else { 0.10 })
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .hover(move |s| {
                            if is_auto {
                                s
                            } else {
                                s.bg(solid(p.bg_hover))
                            }
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_language("auto".to_string(), cx);
                        }))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(solid(p.text_primary))
                                        .child(i18n::tr("settings.lang_system_option")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(solid(p.text_muted))
                                        .child(i18n::tr1(
                                            "settings.lang_system_desc",
                                            "resolved",
                                            system_resolved_name,
                                        )),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_2()
                                .when(is_auto, |el| {
                                    el.child(
                                        div()
                                            .px_2()
                                            .py(px(2.))
                                            .rounded(px(RADIUS_CONTROL))
                                            .bg(soft_tint(p.accent_primary, 0.18))
                                            .text_size(px(11.))
                                            .font_medium()
                                            .text_color(solid(p.accent_primary))
                                            .child(i18n::tr("settings.lang_active_badge")),
                                    )
                                    .child(
                                        Icon::new(LucideIcon::Check)
                                            .xsmall()
                                            .text_color(solid(p.accent_primary)),
                                    )
                                })
                                .when(!is_auto, |el| {
                                    el.child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(11.))
                                            .text_color(solid(p.text_muted))
                                            .child("auto"),
                                    )
                                }),
                        ),
                ),
        )
        .child(
            div()
                .px_3()
                .py_2()
                .rounded(px(RADIUS_CONTROL))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .text_size(px(12.))
                .text_color(solid(p.text_muted))
                .child(i18n::tr("settings.lang_config_hint")),
        )
        .into_any_element()
}

fn render_shortcuts_section(
    ws: &Workspace,
    p: Palette,
    cx: &mut Context<Workspace>,
) -> gpui_kit::AnyElement {
    let active_tab = ws.shortcuts_tab;
    let recording = ws.recording_shortcut;
    let custom_count = ws.settings.keybindings.len();
    let active_preset = ws.settings.active_shortcut_preset();
    let query_terms: Vec<String> = ws
        .shortcuts_filter_query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();

    let matches_query = |action: ShortcutAction| -> bool {
        if query_terms.is_empty() {
            return true;
        }
        let bindings_text = ws
            .settings
            .effective_shortcuts(action)
            .into_iter()
            .map(|b| format_shortcut_display(&b))
            .collect::<Vec<_>>()
            .join(" ");
        let hay = format!(
            "{} {} {} {}",
            action.group().label(),
            action.name(),
            action.description(),
            bindings_text
        )
        .to_ascii_lowercase();
        query_terms.iter().all(|term| hay.contains(term.as_str()))
    };

    let tab_button = |id: &'static str,
                      label: SharedString,
                      icon: LucideIcon,
                      tab: ShortcutsSubTab,
                      selected: bool| {
        h_flex()
            .id(id)
            .h(px(30.))
            .px_3()
            .gap_1p5()
            .items_center()
            .rounded(px(RADIUS_CONTROL))
            .cursor_pointer()
            .bg(if selected {
                soft_tint(p.accent_primary, if p.is_dark { 0.18 } else { 0.14 })
            } else {
                gpui_kit::transparent_black()
            })
            .border_1()
            .border_color(if selected {
                soft_tint(p.accent_primary, 0.45)
            } else {
                gpui_kit::transparent_black()
            })
            .hover(move |s| {
                if selected {
                    s
                } else {
                    s.bg(solid(p.bg_hover))
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_shortcuts_tab(tab, cx);
            }))
            .child(Icon::new(icon).xsmall().text_color(solid(if selected {
                p.accent_primary
            } else {
                p.text_secondary
            })))
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(solid(if selected {
                        p.text_primary
                    } else {
                        p.text_secondary
                    }))
                    .child(label),
            )
    };

    let customize_label: SharedString = if custom_count > 0 {
        format!("{} ({custom_count})", i18n::tr("settings.shortcuts_tab_customize")).into()
    } else {
        i18n::tr("settings.shortcuts_tab_customize").into()
    };

    let mut root = v_flex()
        .w_full()
        .gap_3p5()
        // Section header + two sub-tabs
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(section_heading(i18n::tr("settings.cat_shortcuts").to_uppercase(), p))
                        .child(
                            div()
                                .text_xs()
                                .text_color(solid(p.text_muted))
                                .child(i18n::tr("settings.changes_apply_immediately")),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .p_0p5()
                        .gap_1()
                        .rounded(px(RADIUS_ROW))
                        .bg(solid(p.bg_base))
                        .border_1()
                        .border_color(solid(p.border_subtle))
                        .child(tab_button(
                            "sc-tab-all",
                            i18n::tr("settings.shortcuts_tab_all").into(),
                            LucideIcon::List,
                            ShortcutsSubTab::All,
                            active_tab == ShortcutsSubTab::All,
                        ))
                        .child(tab_button(
                            "sc-tab-customize",
                            customize_label,
                            LucideIcon::Keyboard,
                            ShortcutsSubTab::Customize,
                            active_tab == ShortcutsSubTab::Customize,
                        )),
                ),
        )
        // Shared search/filter bar
        .child(
            h_flex()
                .w_full()
                .h(px(34.))
                .px_2p5()
                .gap_2()
                .items_center()
                .rounded(px(RADIUS_CONTROL))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .child(
                    Icon::new(LucideIcon::Search)
                        .xsmall()
                        .text_color(solid(p.text_muted)),
                )
                .child(
                    full_hit_input(
                        "sc-filter-input-hit",
                        &ws.shortcuts_filter_input,
                        Input::new(&ws.shortcuts_filter_input)
                            .with_size(Size::XSmall)
                            .appearance(false),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .when(!ws.shortcuts_filter_query.is_empty(), |el| {
                    el.child(
                        Button::new("sc-filter-clear")
                            .with_size(Size::XSmall)
                            .ghost()
                            .icon(LucideIcon::X)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.shortcuts_filter_query.clear();
                                this.shortcuts_filter_input.update(cx, |st, cx| {
                                    st.set_value("", window, cx);
                                });
                                cx.notify();
                            })),
                    )
                }),
        );

    // Live recording banner or last assignment/conflict notice
    if let Some(target_action) = recording {
        let prompt: SharedString = format!(
            "Press the new shortcut for \"{}\" now — or press Esc to cancel.",
            target_action.name()
        )
        .into();
        root = root.child(
            h_flex()
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .justify_between()
                .rounded(px(RADIUS_CONTROL))
                .bg(soft_tint(p.accent_primary, if p.is_dark { 0.16 } else { 0.11 }))
                .border_1()
                .border_color(solid(p.accent_primary))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .items_center()
                        .child(
                            Icon::new(LucideIcon::Keyboard)
                                .xsmall()
                                .text_color(solid(p.accent_primary)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .font_medium()
                                .text_color(solid(p.text_primary))
                                .child(prompt),
                        ),
                )
                .child(
                    div()
                        .id("sc-cancel-recording")
                        .flex_shrink_0()
                        .px_2()
                        .py_0p5()
                        .rounded(px(RADIUS_CONTROL))
                        .cursor_pointer()
                        .bg(solid(p.bg_surface))
                        .border_1()
                        .border_color(solid(p.border_subtle))
                        .text_xs()
                        .text_color(solid(p.text_secondary))
                        .hover(move |s| {
                            s.bg(solid(p.bg_hover)).text_color(solid(p.text_primary))
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_recording_shortcut(cx);
                        }))
                        .child(i18n::tr("common.cancel")),
                ),
        );
    } else if let Some((ref msg, is_err)) = ws.shortcut_notice {
        let tint_hex = if is_err {
            p.status_error
        } else {
            p.accent_primary
        };
        let msg_clone = msg.clone();
        root = root.child(
            h_flex()
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .justify_between()
                .rounded(px(RADIUS_CONTROL))
                .bg(soft_tint(tint_hex, if p.is_dark { 0.14 } else { 0.10 }))
                .border_1()
                .border_color(soft_tint(tint_hex, 0.40))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .items_center()
                        .child(
                            Icon::new(if is_err {
                                LucideIcon::TriangleAlert
                            } else {
                                LucideIcon::Check
                            })
                            .xsmall()
                            .text_color(solid(tint_hex)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(solid(p.text_primary))
                                .child(msg_clone),
                        ),
                )
                .child(
                    Button::new("sc-dismiss-notice")
                        .with_size(Size::XSmall)
                        .ghost()
                        .icon(LucideIcon::X)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shortcut_notice = None;
                            cx.notify();
                        })),
                ),
        );
    }

    // Presets card (shown on Customize tab)
    if active_tab == ShortcutsSubTab::Customize {
        let preset_subtitle: SharedString = match active_preset {
            Some(preset) => preset.description().into(),
            None => format!(
                "{custom_count} customized binding(s). Pick a preset or edit individual rows below."
            )
            .into(),
        };
        root = root.child(
            v_flex()
                .w_full()
                .p_3()
                .gap_2p5()
                .rounded(px(RADIUS_ROW))
                .bg(solid(p.bg_base))
                .border_1()
                .border_color(solid(p.border_subtle))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(setting_label_shared(i18n::tr("settings.keymap_presets"), preset_subtitle, p))
                        .when(custom_count > 0, |el| {
                            el.child(
                                div()
                                    .id("sc-reset-all")
                                    .flex_shrink_0()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(RADIUS_CONTROL))
                                    .cursor_pointer()
                                    .bg(solid(p.bg_surface))
                                    .border_1()
                                    .border_color(solid(p.border_subtle))
                                    .text_xs()
                                    .font_medium()
                                    .text_color(solid(p.text_secondary))
                                    .hover(move |s| {
                                        s.bg(solid(p.bg_hover)).text_color(solid(p.text_primary))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.reset_all_shortcuts(cx);
                                    }))
                                    .child(i18n::tr("settings.shortcuts_reset_all")),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_2()
                        .children(ShortcutPreset::ALL.into_iter().map(|preset| {
                            let id = match preset {
                                ShortcutPreset::WindowsDefault => "sc-preset-win",
                                ShortcutPreset::Commander => "sc-preset-commander",
                            };
                            choice_pill(
                                id,
                                preset.label(),
                                active_preset == Some(preset),
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.apply_shortcut_preset(preset, cx);
                                }),
                            )
                        })),
                ),
        );
    }

    let mut rendered_any_group = false;
    for group in ShortcutGroup::ALL {
        let actions: Vec<ShortcutAction> = ShortcutAction::ALL
            .into_iter()
            .filter(|&a| a.group() == group && matches_query(a))
            .collect();
        if actions.is_empty() {
            continue;
        }
        rendered_any_group = true;

        let mut group_card = v_flex()
            .w_full()
            .rounded(px(RADIUS_ROW))
            .bg(solid(p.bg_base))
            .border_1()
            .border_color(solid(p.border_subtle))
            .overflow_hidden()
            // Group header strip
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .items_center()
                    .justify_between()
                    .bg(solid(p.bg_elevated))
                    .border_b_1()
                    .border_color(solid(p.border_subtle))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(solid(p.text_primary))
                            .child(group.label()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(solid(p.text_muted))
                            .child(format!("{} actions", actions.len())),
                    ),
            );

        // Column headers tailored to the active sub-tab
        group_card = match active_tab {
            ShortcutsSubTab::All => group_card.child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .gap_2p5()
                    .items_center()
                    .border_b_1()
                    .border_color(solid(p.border_subtle))
                    .child(
                        div()
                            .w(px(164.))
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("settings.shortcuts_col_action")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("settings.shortcuts_col_description")),
                    )
                    .child(
                        div()
                            .w(px(148.))
                            .flex_shrink_0()
                            .text_right()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("settings.shortcuts_col_shortcut")),
                    ),
            ),
            ShortcutsSubTab::Customize => group_card.child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .gap_2p5()
                    .items_center()
                    .border_b_1()
                    .border_color(solid(p.border_subtle))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("settings.shortcuts_col_action")),
                    )
                    .child(
                        div()
                            .w(px(152.))
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("settings.shortcuts_col_shortcut")),
                    )
                    .child(
                        div()
                            .w(px(186.))
                            .flex_shrink_0()
                            .text_right()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(solid(p.text_muted))
                            .child(i18n::tr("settings.shortcuts_col_custom")),
                    ),
            ),
        };

        let row_count = actions.len();
        for (idx, action) in actions.into_iter().enumerate() {
            let is_last = idx + 1 == row_count;
            let bindings = ws.settings.effective_shortcuts(action);
            let is_custom = ws.settings.is_shortcut_customized(action);
            let is_recording = recording == Some(action);

            let row = match active_tab {
                ShortcutsSubTab::All => h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2p5()
                    .items_center()
                    .when(!is_last, |el| {
                        el.border_b_1().border_color(solid(p.border_subtle))
                    })
                    .child(
                        h_flex()
                            .w(px(164.))
                            .flex_shrink_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(solid(p.text_primary))
                                    .child(action.name()),
                            )
                            .when(is_custom, |el| {
                                el.child(
                                    div()
                                        .w(px(5.))
                                        .h(px(5.))
                                        .flex_shrink_0()
                                        .rounded(px(999.))
                                        .bg(solid(p.accent_primary)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(solid(p.text_muted))
                            .child(action.description()),
                    )
                    .child(
                        h_flex()
                            .w(px(148.))
                            .flex_shrink_0()
                            .flex_wrap()
                            .justify_end()
                            .gap_1()
                            .child(render_shortcut_badges(&bindings, p)),
                    ),
                ShortcutsSubTab::Customize => {
                    let row_id = action as usize;
                    let has_bindings = !bindings.is_empty();
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_2p5()
                        .items_center()
                        .bg(if is_recording {
                            soft_tint(p.accent_primary, if p.is_dark { 0.10 } else { 0.08 })
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .when(!is_last, |el| {
                            el.border_b_1().border_color(solid(p.border_subtle))
                        })
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1p5()
                                .items_center()
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(solid(p.text_primary))
                                        .child(action.name()),
                                )
                                .when(is_custom, |el| {
                                    el.child(
                                        div()
                                            .flex_shrink_0()
                                            .px_1p5()
                                            .py(px(1.))
                                            .rounded(px(3.))
                                            .bg(soft_tint(
                                                p.accent_primary,
                                                if p.is_dark { 0.16 } else { 0.12 },
                                            ))
                                            .text_size(px(10.))
                                            .font_medium()
                                            .text_color(solid(p.accent_primary))
                                            .child(i18n::tr("settings.shortcuts_custom_badge")),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .w(px(152.))
                                .flex_shrink_0()
                                .flex_wrap()
                                .gap_1()
                                .child(render_shortcut_badges(&bindings, p)),
                        )
                        .child(
                            h_flex()
                                .w(px(186.))
                                .flex_shrink_0()
                                .justify_end()
                                .items_center()
                                .gap_1()
                                .when(!action.is_customizable(), |el| {
                                    el.child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded(px(RADIUS_CONTROL))
                                            .bg(solid(p.bg_surface))
                                            .border_1()
                                            .border_color(solid(p.border_subtle))
                                            .text_size(px(11.))
                                            .text_color(solid(p.text_muted))
                                            .child(i18n::tr("settings.shortcuts_reserved_badge")),
                                    )
                                })
                                .when(action.is_customizable(), |el| {
                                    el.child(
                                        div()
                                            .id(("sc-assign", row_id))
                                            .h(px(26.))
                                            .px_2p5()
                                            .flex()
                                            .items_center()
                                            .rounded(px(RADIUS_CONTROL))
                                            .cursor_pointer()
                                            .bg(if is_recording {
                                                soft_tint(p.accent_primary, 0.22)
                                            } else {
                                                solid(p.bg_surface)
                                            })
                                            .border_1()
                                            .border_color(if is_recording {
                                                solid(p.accent_primary)
                                            } else {
                                                solid(p.border_subtle)
                                            })
                                            .text_xs()
                                            .font_medium()
                                            .text_color(if is_recording {
                                                solid(p.accent_primary)
                                            } else {
                                                solid(p.text_primary)
                                            })
                                            .hover(move |s| {
                                                if is_recording {
                                                    s
                                                } else {
                                                    s.bg(solid(p.bg_hover))
                                                        .border_color(solid(p.border))
                                                }
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.begin_recording_shortcut(action, window, cx);
                                            }))
                                            .child(if is_recording {
                                                "Press keys..."
                                            } else {
                                                "Assign"
                                            }),
                                    )
                                    .when(has_bindings && !is_recording, |el| {
                                        el.child(
                                            div()
                                                .id(("sc-clear", row_id))
                                                .w(px(26.))
                                                .h(px(26.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(RADIUS_CONTROL))
                                                .cursor_pointer()
                                                .bg(solid(p.bg_surface))
                                                .border_1()
                                                .border_color(solid(p.border_subtle))
                                                .hover(move |s| {
                                                    s.bg(soft_tint(p.status_error, 0.14))
                                                        .border_color(soft_tint(
                                                            p.status_error,
                                                            0.45,
                                                        ))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.clear_shortcut_action(action, cx);
                                                }))
                                                .child(
                                                    Icon::new(LucideIcon::X)
                                                        .xsmall()
                                                        .text_color(solid(p.text_secondary)),
                                                ),
                                        )
                                    })
                                    .when(is_custom && !is_recording, |el| {
                                        el.child(
                                            div()
                                                .id(("sc-reset", row_id))
                                                .w(px(26.))
                                                .h(px(26.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(RADIUS_CONTROL))
                                                .cursor_pointer()
                                                .bg(solid(p.bg_surface))
                                                .border_1()
                                                .border_color(solid(p.border_subtle))
                                                .hover(move |s| {
                                                    s.bg(solid(p.bg_hover))
                                                        .border_color(solid(p.border))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.reset_shortcut_action(action, cx);
                                                }))
                                                .child(
                                                    Icon::new(LucideIcon::Undo2)
                                                        .xsmall()
                                                        .text_color(solid(p.text_secondary)),
                                                ),
                                        )
                                    })
                                }),
                        )
                }
            };

            group_card = group_card.child(row);
        }

        root = root.child(group_card);
    }

    if !rendered_any_group {
        root = root.child(
            div()
                .w_full()
                .py_8()
                .text_center()
                .text_xs()
                .text_color(solid(p.text_muted))
                .child(i18n::tr("settings.shortcuts_no_match")),
        );
    }

    root.into_any_element()
}

fn render_shortcut_badges(bindings: &[String], p: Palette) -> impl IntoElement {
    if bindings.is_empty() {
        return div()
            .text_xs()
            .text_color(solid(p.text_muted))
            .child(i18n::tr("settings.shortcuts_unassigned"))
            .into_any_element();
    }
    h_flex()
        .flex_wrap()
        .gap_1()
        .children(bindings.iter().map(|raw| {
            let label: SharedString = format_shortcut_display(raw).into();
            div()
                .px_1p5()
                .py(px(2.))
                .rounded(px(RADIUS_CONTROL))
                .bg(solid(p.bg_elevated))
                .border_1()
                .border_color(solid(p.border_subtle))
                .text_size(px(11.))
                .font_medium()
                .text_color(solid(p.text_primary))
                .child(label)
        }))
        .into_any_element()
}

fn section_heading(text: impl Into<SharedString>, p: Palette) -> impl IntoElement {
    div()
        .text_size(px(13.))
        .font_semibold()
        .text_color(solid(p.text_muted))
        .child(text.into())
}

fn setting_label(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    p: Palette,
) -> impl IntoElement {
    setting_label_shared(title, subtitle.into(), p)
}

fn setting_label_shared(
    title: impl Into<SharedString>,
    subtitle: SharedString,
    p: Palette,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(solid(p.text_primary))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(solid(p.text_muted))
                .child(subtitle),
        )
}

/// Minimalist 6-dot drag handle grip rendered inside drag-reorderable Settings rows.
fn drag_grip_handle(p: Palette) -> impl IntoElement {
    let dot = || {
        div()
            .w(px(2.5))
            .h(px(2.5))
            .rounded(px(999.))
            .bg(solid(p.text_muted))
    };
    h_flex()
        .flex_shrink_0()
        .gap(px(2.5))
        .px_0p5()
        .items_center()
        .child(v_flex().gap(px(2.5)).child(dot()).child(dot()).child(dot()))
        .child(v_flex().gap(px(2.5)).child(dot()).child(dot()).child(dot()))
}

fn choice_pill(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    p: Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_2p5()
        .py_1()
        .rounded(px(RADIUS_CONTROL))
        .cursor_pointer()
        .bg(if active {
            soft_tint(p.accent_primary, 0.16)
        } else {
            solid(p.bg_surface)
        })
        .border_1()
        .border_color(if active {
            solid(p.accent_primary)
        } else {
            solid(p.border_subtle)
        })
        .text_xs()
        .font_medium()
        .text_color(if active {
            solid(p.accent_primary)
        } else {
            solid(p.text_secondary)
        })
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(solid(p.bg_hover)).text_color(solid(p.text_primary))
            }
        })
        .on_click(on_click)
        .child(label.into())
}
