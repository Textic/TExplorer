use std::path::PathBuf;

use gpui_kit::{
    Context, MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window,
    assets::IconName as LucideIcon,
    component::{Icon, IconName, Sizable as _, h_flex, v_flex},
    div, prelude::*, px,
};
use texplorer_core::{
    CustomScript, DriveKind, FileEntry, GroupBy, KnownFolder, KnownFolderKind, Location,
    NetworkConnection, NetworkProtocol, PaneSide, ShortcutAction, SidebarSection, SortColumn,
    VolumeInfo, smb_path_matches_share, smb_share_root,
};
use texplorer_disk::{DiskScanTarget, NodeId};
use texplorer_platform::supports_volume_format;
use uuid::Uuid;

use crate::i18n;
use crate::theme::{RADIUS_CONTROL, RADIUS_ROW, soft_tint, solid};
use crate::ui::modals::SettingsCategory;
use crate::ui::motion::animate_context_menu;
use crate::ui::workspace::Workspace;

#[derive(Debug, Clone)]
pub enum ContextMenuTarget {
    Entry {
        side: PaneSide,
        entry: FileEntry,
    },
    PaneBackground {
        side: PaneSide,
        directory: PathBuf,
    },
    RemotePaneBackground {
        side: PaneSide,
        connection_id: Uuid,
        remote_path: String,
    },
    KnownFolder(KnownFolder),
    PinnedFolder(PathBuf),
    Trash,
    Volume(VolumeInfo),
    NetworkConnection(NetworkConnection),
    SidebarSection(SidebarSection),
    SidebarBackground,
    DiskNode {
        node_id: NodeId,
        path: Option<PathBuf>,
        is_dir: bool,
        can_zoom_in: bool,
        can_zoom_out: bool,
        can_delete: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub position: Point<Pixels>,
    pub target: ContextMenuTarget,
}

enum MenuRow {
    Separator,
    Item {
        id: &'static str,
        label: SharedString,
        shortcut: Option<SharedString>,
        icon: MenuIcon,
        danger: bool,
        action: MenuAction,
    },
}

fn sc(ws: &Workspace, action: ShortcutAction) -> Option<SharedString> {
    ws.settings
        .primary_shortcut_display(action)
        .map(SharedString::from)
}

enum MenuIcon {
    Lucide(LucideIcon),
    Kit(IconName),
}

#[derive(Clone)]
enum MenuAction {
    OpenEntry(Location, bool),
    OpenWith(PathBuf),
    QuickLook,
    OpenNewTab(Location),
    OpenOppositePane(Location),
    CutSelected(PaneSide),
    CopySelected(PaneSide),
    CopyToOppositePane(PaneSide),
    MoveToOppositePane(PaneSide),
    PasteInto(PathBuf),
    PasteAsSymlink(PaneSide, PathBuf),
    PasteAsHardlink(PaneSide, PathBuf),
    CreateSymlinkHere(PaneSide, PathBuf),
    CreateHardlinkHere(PaneSide, PathBuf),
    SetGroupBy(PaneSide, GroupBy),
    ToggleSortColumn(PaneSide, SortColumn),
    ToggleSortFoldersFirst(PaneSide),
    ResetFolderSort(PaneSide),
    RenameEntry(PaneSide, PathBuf, String),
    BulkRename(PaneSide),
    CompressToZip(PaneSide),
    ExtractArchiveHere(PathBuf),
    ExtractArchiveSelection(PaneSide, PathBuf, String),
    ComputeChecksums,
    CheckFileLocks,
    NewFolder(PaneSide, PathBuf),
    GroupIntoNewFolder(PaneSide, PathBuf, Vec<PathBuf>),
    NewFile(PaneSide, PathBuf),
    CopyPath(String),
    CopyPaths(Vec<PathBuf>),
    OpenTerminal(PathBuf),
    OpenEditor(PathBuf),
    RunScript(PathBuf, bool),
    RunCustomScript(Box<CustomScript>, PathBuf, Vec<PathBuf>),
    PinFolder(PathBuf),
    UnpinFolder(PathBuf),
    ShowWindowsMenu(Vec<PathBuf>),
    ShowWindowsBgMenu(PathBuf),
    RevealInWindowsExplorer(PathBuf),
    ShowProperties(PathBuf),
    TrashSelected(PaneSide),
    PermanentDeleteSelected(PaneSide),
    RefreshPane(PaneSide),
    HideQuickAccess(KnownFolderKind),
    HideTrashInQuickAccess,
    EmptyTrash,
    ToggleSidebarSectionCollapsed(SidebarSection),
    HideSidebarSection(SidebarSection),
    OpenSidebarSettings,
    SendViaP2p(Vec<PathBuf>),
    AnalyzeDiskTarget(DiskScanTarget),
    DiskRevealInExplorer(NodeId),
    DiskOpenItem(NodeId),
    DiskZoomIn(NodeId),
    DiskZoomOut,
    DiskPromptTrash(NodeId),
    DiskPromptPermanentDelete(NodeId),
    OpenNetworkConn(Box<NetworkConnection>, bool),
    OpenNetworkConnSplit(Box<NetworkConnection>),
    OpenSshTerminal(Box<NetworkConnection>),
    EditNetworkConn(Box<NetworkConnection>),
    CloneNetworkConn(Box<NetworkConnection>),
    MoveNetworkConn(Uuid, isize),
    DisconnectNetworkConn(Box<NetworkConnection>),
    DisconnectSmbUnc(String),
    RemoveNetworkConn(Box<NetworkConnection>),
    DownloadRemoteEntry(PaneSide, Uuid, String, String),
    RemoteNewFolder(PaneSide, Uuid, String),
    RemoteRenameEntry(PaneSide, Uuid, String, String),
    RemoteDeleteEntry(PaneSide, Uuid, String, bool),
    EjectVolume(VolumeInfo),
    FormatVolume(VolumeInfo),
}

/// Renders the flat floating context menu clamped cleanly inside the viewport.
pub fn render_context_menu(
    ws: &Workspace,
    menu: &ContextMenuState,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let p = ws.palette();
    let anim = ws.animation_mode(cx);
    let rows = build_rows(ws, &menu.target);
    if rows.is_empty() {
        return div().into_any_element();
    }

    const MENU_W: f32 = 286.0;
    const ITEM_H: f32 = 31.0;
    const SEP_H: f32 = 9.0;
    let est_h: f32 = 10.0
        + rows
            .iter()
            .map(|r| match r {
                MenuRow::Separator => SEP_H,
                MenuRow::Item { .. } => ITEM_H,
            })
            .sum::<f32>();

    let vp = window.viewport_size();
    let max_x = (f32::from(vp.width) - MENU_W - 8.0).max(8.0);
    let max_y = (f32::from(vp.height) - est_h - 8.0).max(8.0);
    let left = f32::from(menu.position.x).clamp(8.0, max_x);
    let top = f32::from(menu.position.y).clamp(8.0, max_y);

    div()
        .id("ctx-menu-overlay")
        .absolute()
        .inset_0()
        .occlude()
        .child(
            div()
                .id("ctx-menu-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.dismiss_context_menu(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.dismiss_context_menu(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.dismiss_context_menu(cx);
                    }),
                ),
        )
        .child(animate_context_menu(
            v_flex()
                .id("ctx-menu-card")
                .absolute()
                .left(px(left))
                .w(px(MENU_W))
                .p_1()
                .bg(solid(p.bg_elevated))
                .border_1()
                .border_color(solid(p.border))
                .rounded(px(RADIUS_ROW))
                .occlude()
                .children(rows.into_iter().enumerate().map(|(row_idx, row)| match row {
                    MenuRow::Separator => div()
                        .w_full()
                        .h(px(1.))
                        .my_1()
                        .bg(solid(p.border_subtle))
                        .into_any_element(),
                    MenuRow::Item {
                        id,
                        label,
                        shortcut,
                        icon,
                        danger,
                        action,
                    } => {
                        let text_hex = if danger {
                            p.status_error
                        } else {
                            p.text_primary
                        };
                        let icon_hex = if danger {
                            p.status_error
                        } else {
                            p.text_secondary
                        };
                        let icon_el = match icon {
                            MenuIcon::Lucide(i) => {
                                Icon::new(i).xsmall().text_color(solid(icon_hex))
                            }
                            MenuIcon::Kit(i) => Icon::new(i).xsmall().text_color(solid(icon_hex)),
                        };

                        h_flex()
                            .id((id, row_idx))
                            .w_full()
                            .h(px(ITEM_H))
                            .px_2()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .rounded(px(RADIUS_CONTROL))
                            .cursor_pointer()
                            .hover(move |s| {
                                if danger {
                                    s.bg(soft_tint(p.status_error, 0.14))
                                } else {
                                    s.bg(solid(p.bg_hover))
                                }
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    this.dismiss_context_menu(cx);
                                    execute_action(this, action.clone(), window, cx);
                                }),
                            )
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .items_center()
                                    .child(icon_el)
                                    .child(
                                        div()
                                            .truncate()
                                            .text_xs()
                                            .text_color(solid(text_hex))
                                            .child(label),
                                    ),
                            )
                            .when_some(shortcut, |el, sc| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.))
                                        .text_color(solid(p.text_muted))
                                        .child(sc),
                                )
                            })
                            .into_any_element()
                    }
                })),
            (
                "ctx-menu-anim",
                ((left.round() as i32 as u32) as u64)
                    | (((top.round() as i32 as u32) as u64) << 32),
            ),
            top,
            anim,
        ))
        .into_any_element()
}

fn build_rows(ws: &Workspace, target: &ContextMenuTarget) -> Vec<MenuRow> {
    match target {
        ContextMenuTarget::Entry { side, entry } => {
            let mut rows = Vec::new();
            let is_dir = entry.is_dir();
            let is_archive_file = !is_dir
                && entry
                    .location
                    .as_local_path()
                    .is_some_and(texplorer_vfs::archive::is_supported_archive);
            rows.push(MenuRow::Item {
                id: "ctx-open",
                label: if is_archive_file {
                    i18n::tr("ctx.browse_archive").into()
                } else {
                    i18n::tr("ctx.open").into()
                },
                shortcut: Some("Enter".into()),
                icon: MenuIcon::Lucide(if is_archive_file {
                    LucideIcon::FileArchive
                } else if is_dir {
                    LucideIcon::FolderOpen
                } else {
                    LucideIcon::ExternalLink
                }),
                danger: false,
                action: MenuAction::OpenEntry(entry.location.clone(), is_dir),
            });
            if !is_dir
                && let Some(local_path) = entry.location.as_local_path()
            {
                let ext = entry.extension.to_ascii_lowercase();
                let is_ps1 = ext == "ps1";
                let is_win_batch = matches!(ext.as_str(), "bat" | "cmd");
                let is_unix_shell = matches!(ext.as_str(), "sh" | "bash" | "zsh");
                let is_win_exe = matches!(ext.as_str(), "exe" | "msi");

                if is_ps1 {
                    rows.push(MenuRow::Item {
                        id: "ctx-run-ps1",
                        label: i18n::tr("ctx.run_powershell").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Play),
                        danger: false,
                        action: MenuAction::RunScript(local_path.to_path_buf(), false),
                    });
                } else if (cfg!(target_os = "windows") && is_win_batch)
                    || (!cfg!(target_os = "windows") && is_unix_shell)
                {
                    rows.push(MenuRow::Item {
                        id: "ctx-run-script",
                        label: i18n::tr("ctx.run_script").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Play),
                        danger: false,
                        action: MenuAction::RunScript(local_path.to_path_buf(), false),
                    });
                }
                if cfg!(target_os = "windows") && (is_ps1 || is_win_batch || is_win_exe) {
                    rows.push(MenuRow::Item {
                        id: "ctx-run-admin",
                        label: i18n::tr("ctx.run_as_admin").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::ShieldCheck),
                        danger: false,
                        action: MenuAction::RunScript(local_path.to_path_buf(), true),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-open-with",
                    label: i18n::tr("ctx.open_with").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::LayoutGrid),
                    danger: false,
                    action: MenuAction::OpenWith(local_path.to_path_buf()),
                });
            }
            rows.push(MenuRow::Item {
                id: "ctx-quicklook",
                label: i18n::tr("ctx.quicklook").into(),
                shortcut: sc(ws, ShortcutAction::ToggleQuickLook),
                icon: MenuIcon::Lucide(LucideIcon::Eye),
                danger: false,
                action: MenuAction::QuickLook,
            });

            if is_dir || is_archive_file {
                let nav_target = if is_archive_file
                    && let Some(path) = entry.location.as_local_path()
                {
                    Location::archive(path, "")
                } else {
                    entry.location.clone()
                };
                if ws.settings.show_tabs {
                    rows.push(MenuRow::Item {
                        id: "ctx-open-tab",
                        label: i18n::tr("ctx.open_new_tab").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Plus),
                        danger: false,
                        action: MenuAction::OpenNewTab(nav_target.clone()),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-open-split",
                    label: i18n::tr("ctx.open_split_pane").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Columns2),
                    danger: false,
                    action: MenuAction::OpenOppositePane(nav_target),
                });
            }

            if let Some(path) = entry.location.as_local_path() {
                let path_buf = path.to_path_buf();
                let mut selected_paths = ws.selected_local_paths(*side);
                if selected_paths.is_empty() {
                    selected_paths.push(path_buf.clone());
                }

                if is_archive_file {
                    rows.push(MenuRow::Item {
                        id: "ctx-extract-here",
                        label: "Extract Archive Here".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Download),
                        danger: false,
                        action: MenuAction::ExtractArchiveHere(path_buf.clone()),
                    });
                }

                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-cut",
                    label: i18n::tr("ctx.cut").into(),
                    shortcut: sc(ws, ShortcutAction::CutSelected),
                    icon: MenuIcon::Lucide(LucideIcon::Scissors),
                    danger: false,
                    action: MenuAction::CutSelected(*side),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-copy",
                    label: i18n::tr("ctx.copy").into(),
                    shortcut: sc(ws, ShortcutAction::CopySelected),
                    icon: MenuIcon::Lucide(LucideIcon::Copy),
                    danger: false,
                    action: MenuAction::CopySelected(*side),
                });
                if ws.active_tab().is_some_and(|t| t.model.split_enabled) {
                    rows.push(MenuRow::Item {
                        id: "ctx-copy-opposite",
                        label: i18n::tr("ctx.copy_to_opposite").into(),
                        shortcut: sc(ws, ShortcutAction::CopyToOppositePane),
                        icon: MenuIcon::Lucide(LucideIcon::Copy),
                        danger: false,
                        action: MenuAction::CopyToOppositePane(*side),
                    });
                    rows.push(MenuRow::Item {
                        id: "ctx-move-opposite",
                        label: i18n::tr("ctx.move_to_opposite").into(),
                        shortcut: sc(ws, ShortcutAction::MoveToOppositePane),
                        icon: MenuIcon::Lucide(LucideIcon::ArrowLeftRight),
                        danger: false,
                        action: MenuAction::MoveToOppositePane(*side),
                    });
                }
                if is_dir {
                    rows.push(MenuRow::Item {
                        id: "ctx-paste-into",
                        label: "Paste Into Folder".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Clipboard),
                        danger: false,
                        action: MenuAction::PasteInto(path_buf.clone()),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-rename",
                    label: i18n::tr("ctx.rename").into(),
                    shortcut: sc(ws, ShortcutAction::RenameSelected),
                    icon: MenuIcon::Lucide(LucideIcon::Pencil),
                    danger: false,
                    action: MenuAction::RenameEntry(*side, path_buf.clone(), entry.name.clone()),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-bulk-rename",
                    label: i18n::tr("ctx.bulk_rename").into(),
                    shortcut: sc(ws, ShortcutAction::OpenBulkRename),
                    icon: MenuIcon::Lucide(LucideIcon::Pencil),
                    danger: false,
                    action: MenuAction::BulkRename(*side),
                });
                let common_parent = selected_paths
                    .first()
                    .and_then(|p| p.parent())
                    .filter(|parent| {
                        selected_paths
                            .iter()
                            .all(|p| p.parent().is_some_and(|other| other == *parent))
                    })
                    .map(std::path::Path::to_path_buf);
                if let Some(parent_dir) = common_parent {
                    rows.push(MenuRow::Item {
                        id: "ctx-group-new-folder",
                        label: if selected_paths.len() > 1 {
                            format!("New Folder with Selection ({})", selected_paths.len()).into()
                        } else {
                            "New Folder with Selection".into()
                        },
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::FolderPlus),
                        danger: false,
                        action: MenuAction::GroupIntoNewFolder(
                            *side,
                            parent_dir,
                            selected_paths.clone(),
                        ),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-compress-zip",
                    label: "Compress to ZIP".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::FileArchive),
                    danger: false,
                    action: MenuAction::CompressToZip(*side),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-send-p2p",
                    label: "Send via P2P...".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Send),
                    danger: false,
                    action: MenuAction::SendViaP2p(selected_paths.clone()),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-copy-path",
                    label: if selected_paths.len() > 1 {
                        format!("Copy Paths ({})", selected_paths.len()).into()
                    } else {
                        "Copy Path".into()
                    },
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Link),
                    danger: false,
                    action: MenuAction::CopyPaths(selected_paths.clone()),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-create-symlink",
                    label: "Create Symlink Here".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Link),
                    danger: false,
                    action: MenuAction::CreateSymlinkHere(*side, path_buf.clone()),
                });
                if !is_dir {
                    rows.push(MenuRow::Item {
                        id: "ctx-create-hardlink",
                        label: "Create Hardlink Here".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Link),
                        danger: false,
                        action: MenuAction::CreateHardlinkHere(*side, path_buf.clone()),
                    });
                }

                if !is_dir {
                    rows.push(MenuRow::Separator);
                    rows.push(MenuRow::Item {
                        id: "ctx-checksums",
                        label: "Compute Checksums".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::ShieldCheck),
                        danger: false,
                        action: MenuAction::ComputeChecksums,
                    });
                    rows.push(MenuRow::Item {
                        id: "ctx-file-locks",
                        label: "Check File Locks".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::TriangleAlert),
                        danger: false,
                        action: MenuAction::CheckFileLocks,
                    });
                }

                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-terminal",
                    label: i18n::tr("ctx.open_terminal").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenTerminal(path_buf.clone()),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-editor",
                    label: i18n::tr("ctx.open_editor").into(),
                    shortcut: sc(ws, ShortcutAction::OpenInEditor),
                    icon: MenuIcon::Lucide(LucideIcon::Code),
                    danger: false,
                    action: MenuAction::OpenEditor(path_buf.clone()),
                });
                if is_dir {
                    rows.push(MenuRow::Item {
                        id: "ctx-analyze-folder",
                        label: "Analyze Folder Space".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                        danger: false,
                        action: MenuAction::AnalyzeDiskTarget(DiskScanTarget::Folder(
                            path_buf.clone(),
                        )),
                    });
                    rows.push(MenuRow::Item {
                        id: "ctx-pin",
                        label: "Pin to Sidebar".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Pin),
                        danger: false,
                        action: MenuAction::PinFolder(path_buf.clone()),
                    });
                }

                // Matching custom user scripts (`[[scripts]]` in config.toml + `<config_dir>/scripts/`).
                let has_files = selected_paths.iter().any(|p| p.is_file());
                let has_folders = selected_paths.iter().any(|p| p.is_dir());
                let selected_exts: Vec<String> = selected_paths
                    .iter()
                    .filter_map(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(str::to_ascii_lowercase)
                    })
                    .collect();
                let script_cwd = if is_dir {
                    path_buf.clone()
                } else {
                    path_buf
                        .parent()
                        .map(std::path::Path::to_path_buf)
                        .unwrap_or_else(|| path_buf.clone())
                };
                let matching_scripts: Vec<CustomScript> = ws
                    .all_custom_scripts()
                    .into_iter()
                    .filter(|s| {
                        s.matches_selection(false, has_files, has_folders, &selected_exts)
                    })
                    .collect();
                if !matching_scripts.is_empty() {
                    rows.push(MenuRow::Separator);
                    for script in matching_scripts {
                        let label: SharedString = format!("Script: {}", script.name).into();
                        rows.push(MenuRow::Item {
                            id: "ctx-custom-script",
                            label,
                            shortcut: None,
                            icon: MenuIcon::Lucide(LucideIcon::Terminal),
                            danger: false,
                            action: MenuAction::RunCustomScript(
                                Box::new(script),
                                script_cwd.clone(),
                                selected_paths.clone(),
                            ),
                        });
                    }
                }

                rows.push(MenuRow::Separator);
                if cfg!(target_os = "windows") {
                    rows.push(MenuRow::Item {
                        id: "ctx-win-shell-menu",
                        label: "Show Windows Menu".into(),
                        shortcut: Some(
                            if ws.settings.native_context_menu_default {
                                "Right Click"
                            } else {
                                "Shift+RClick"
                            }
                            .into(),
                        ),
                        icon: MenuIcon::Lucide(LucideIcon::ExternalLink),
                        danger: false,
                        action: MenuAction::ShowWindowsMenu(selected_paths),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-win-explorer",
                    label: if cfg!(target_os = "windows") {
                        "Reveal in Windows Explorer"
                    } else {
                        "Reveal in File Manager"
                    }
                    .into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Folder),
                    danger: false,
                    action: MenuAction::RevealInWindowsExplorer(path_buf.clone()),
                });
                if cfg!(target_os = "windows") {
                    rows.push(MenuRow::Item {
                        id: "ctx-props",
                        label: "Properties".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Settings),
                        danger: false,
                        action: MenuAction::ShowProperties(path_buf),
                    });
                }

                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-trash",
                    label: if cfg!(target_os = "windows") {
                        "Move to Recycle Bin"
                    } else {
                        "Move to Trash"
                    }
                    .into(),
                    shortcut: sc(ws, ShortcutAction::DeleteToTrash),
                    icon: MenuIcon::Kit(IconName::Delete),
                    danger: true,
                    action: MenuAction::TrashSelected(*side),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-perm-del",
                    label: "Delete Permanently...".into(),
                    shortcut: sc(ws, ShortcutAction::DeletePermanent),
                    icon: MenuIcon::Kit(IconName::Delete),
                    danger: true,
                    action: MenuAction::PermanentDeleteSelected(*side),
                });
            } else if let Location::Archive {
                archive_path,
                inner_path,
            } = &entry.location
            {
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-arch-extract",
                    label: "Extract Item(s)".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Download),
                    danger: false,
                    action: MenuAction::ExtractArchiveSelection(
                        *side,
                        archive_path.clone(),
                        inner_path.clone(),
                    ),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-arch-copy-path",
                    label: "Copy Path".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Link),
                    danger: false,
                    action: MenuAction::CopyPath(entry.location.display_path()),
                });
            } else if let Location::Remote {
                connection_id,
                remote_path,
                ..
            } = &entry.location
            {
                rows.push(MenuRow::Separator);
                if !is_dir {
                    rows.push(MenuRow::Item {
                        id: "ctx-rem-download",
                        label: "Download to Local".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Download),
                        danger: false,
                        action: MenuAction::DownloadRemoteEntry(
                            *side,
                            *connection_id,
                            remote_path.clone(),
                            entry.name.clone(),
                        ),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-rem-rename",
                    label: "Rename".into(),
                    shortcut: sc(ws, ShortcutAction::RenameSelected),
                    icon: MenuIcon::Lucide(LucideIcon::Pencil),
                    danger: false,
                    action: MenuAction::RemoteRenameEntry(
                        *side,
                        *connection_id,
                        remote_path.clone(),
                        entry.name.clone(),
                    ),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-rem-copy-path",
                    label: "Copy Remote Path".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Link),
                    danger: false,
                    action: MenuAction::CopyPath(remote_path.clone()),
                });
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-rem-delete",
                    label: if is_dir {
                        "Delete Empty Folder"
                    } else {
                        "Delete Remote File"
                    }
                    .into(),
                    shortcut: sc(ws, ShortcutAction::DeleteToTrash),
                    icon: MenuIcon::Kit(IconName::Delete),
                    danger: true,
                    action: MenuAction::RemoteDeleteEntry(
                        *side,
                        *connection_id,
                        remote_path.clone(),
                        is_dir,
                    ),
                });
            }
            rows
        }
        ContextMenuTarget::RemotePaneBackground {
            side,
            connection_id,
            remote_path,
        } => {
            let mut rows = vec![
                MenuRow::Item {
                    id: "ctx-rem-bg-mkdir",
                    label: i18n::tr("ctx.new_remote_folder").into(),
                    shortcut: sc(ws, ShortcutAction::CreateNewFolder),
                    icon: MenuIcon::Lucide(LucideIcon::FolderPlus),
                    danger: false,
                    action: MenuAction::RemoteNewFolder(*side, *connection_id, remote_path.clone()),
                },
                MenuRow::Item {
                    id: "ctx-rem-bg-refresh",
                    label: i18n::tr("common.refresh").into(),
                    shortcut: sc(ws, ShortcutAction::RefreshPane),
                    icon: MenuIcon::Lucide(LucideIcon::RefreshCw),
                    danger: false,
                    action: MenuAction::RefreshPane(*side),
                },
                MenuRow::Item {
                    id: "ctx-rem-bg-copy",
                    label: i18n::tr("ctx.copy_remote_path").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Copy),
                    danger: false,
                    action: MenuAction::CopyPath(remote_path.clone()),
                },
            ];
            push_sort_rows(ws, *side, &mut rows);
            if let Some(conn) = ws.settings.network_connection(*connection_id).cloned() {
                rows.push(MenuRow::Separator);
                if conn.protocol == NetworkProtocol::Sftp {
                    rows.push(MenuRow::Item {
                        id: "ctx-rem-bg-ssh",
                        label: "Open SSH Terminal".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Terminal),
                        danger: false,
                        action: MenuAction::OpenSshTerminal(Box::new(conn.clone())),
                    });
                }
                rows.push(MenuRow::Item {
                    id: "ctx-rem-bg-disconnect",
                    label: "Disconnect".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Unplug),
                    danger: false,
                    action: MenuAction::DisconnectNetworkConn(Box::new(conn)),
                });
            }
            rows
        }
        ContextMenuTarget::PaneBackground { side, directory } => {
            let mut rows = vec![
                MenuRow::Item {
                    id: "ctx-bg-paste",
                    label: i18n::tr("ctx.paste").into(),
                    shortcut: sc(ws, ShortcutAction::PasteItems),
                    icon: MenuIcon::Lucide(LucideIcon::Clipboard),
                    danger: false,
                    action: MenuAction::PasteInto(directory.clone()),
                },
                MenuRow::Item {
                    id: "ctx-bg-paste-symlink",
                    label: i18n::tr("ctx.paste_symlink").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Link),
                    danger: false,
                    action: MenuAction::PasteAsSymlink(*side, directory.clone()),
                },
                MenuRow::Item {
                    id: "ctx-bg-paste-hardlink",
                    label: i18n::tr("ctx.paste_hardlink").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Link),
                    danger: false,
                    action: MenuAction::PasteAsHardlink(*side, directory.clone()),
                },
            ];
            push_sort_rows(ws, *side, &mut rows);
            rows.extend([
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-bg-group-cycle",
                    label: match ws
                        .active_tab()
                        .map(|t| t.model.pane(*side).group_by)
                        .unwrap_or(GroupBy::None)
                    {
                        GroupBy::None => i18n::tr("ctx.group_by_type"),
                        GroupBy::Type => i18n::tr("ctx.group_by_date"),
                        GroupBy::DateModified => i18n::tr("ctx.group_by_none"),
                    }
                    .into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::List),
                    danger: false,
                    action: MenuAction::SetGroupBy(
                        *side,
                        match ws
                            .active_tab()
                            .map(|t| t.model.pane(*side).group_by)
                            .unwrap_or(GroupBy::None)
                        {
                            GroupBy::None => GroupBy::Type,
                            GroupBy::Type => GroupBy::DateModified,
                            GroupBy::DateModified => GroupBy::None,
                        },
                    ),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-bg-new-folder",
                    label: i18n::tr("ctx.new_folder").into(),
                    shortcut: sc(ws, ShortcutAction::CreateNewFolder),
                    icon: MenuIcon::Lucide(LucideIcon::FolderPlus),
                    danger: false,
                    action: MenuAction::NewFolder(*side, directory.clone()),
                },
                MenuRow::Item {
                    id: "ctx-bg-new-file",
                    label: i18n::tr("ctx.new_file").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::FilePlus),
                    danger: false,
                    action: MenuAction::NewFile(*side, directory.clone()),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-bg-refresh",
                    label: i18n::tr("common.refresh").into(),
                    shortcut: sc(ws, ShortcutAction::RefreshPane),
                    icon: MenuIcon::Lucide(LucideIcon::RefreshCw),
                    danger: false,
                    action: MenuAction::RefreshPane(*side),
                },
                MenuRow::Item {
                    id: "ctx-bg-copy-path",
                    label: i18n::tr("ctx.copy_folder_path").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Copy),
                    danger: false,
                    action: MenuAction::CopyPath(directory.display().to_string()),
                },
                MenuRow::Item {
                    id: "ctx-bg-terminal",
                    label: i18n::tr("ctx.open_terminal").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenTerminal(directory.clone()),
                },
                MenuRow::Item {
                    id: "ctx-bg-analyze",
                    label: i18n::tr("ctx.analyze_disk_space").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                    danger: false,
                    action: MenuAction::AnalyzeDiskTarget(DiskScanTarget::Folder(
                        directory.clone(),
                    )),
                },
                MenuRow::Item {
                    id: "ctx-bg-pin",
                    label: i18n::tr("ctx.pin_quick_access").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Pin),
                    danger: false,
                    action: MenuAction::PinFolder(directory.clone()),
                },
            ]);
            let bg_scripts: Vec<CustomScript> = ws
                .all_custom_scripts()
                .into_iter()
                .filter(|s| s.matches_selection(true, false, false, &[]))
                .collect();
            if !bg_scripts.is_empty() {
                rows.push(MenuRow::Separator);
                for script in bg_scripts {
                    let label: SharedString = format!("Script: {}", script.name).into();
                    rows.push(MenuRow::Item {
                        id: "ctx-bg-custom-script",
                        label,
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Terminal),
                        danger: false,
                        action: MenuAction::RunCustomScript(
                            Box::new(script),
                            directory.clone(),
                            vec![directory.clone()],
                        ),
                    });
                }
            }
            if let Some(share_root) = smb_share_root(directory) {
                rows.push(MenuRow::Separator);
                if let Some(saved) = ws
                    .settings
                    .network_connections
                    .iter()
                    .find(|c| {
                        c.protocol == NetworkProtocol::Smb
                            && smb_path_matches_share(directory, &c.host)
                    })
                    .cloned()
                {
                    rows.push(MenuRow::Item {
                        id: "ctx-bg-smb-disconnect",
                        label: format!("Disconnect \"{}\"", saved.display_name()).into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Unplug),
                        danger: false,
                        action: MenuAction::DisconnectNetworkConn(Box::new(saved)),
                    });
                } else {
                    rows.push(MenuRow::Item {
                        id: "ctx-bg-smb-disconnect",
                        label: "Disconnect SMB Share".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Unplug),
                        danger: false,
                        action: MenuAction::DisconnectSmbUnc(share_root),
                    });
                }
            }
            if cfg!(target_os = "windows") {
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-bg-win-menu",
                    label: "Show Windows Menu".into(),
                    shortcut: Some(
                        if ws.settings.native_context_menu_default {
                            "Right Click"
                        } else {
                            "Shift+RClick"
                        }
                        .into(),
                    ),
                    icon: MenuIcon::Lucide(LucideIcon::ExternalLink),
                    danger: false,
                    action: MenuAction::ShowWindowsBgMenu(directory.clone()),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-bg-props",
                    label: "Folder Properties".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::ShowProperties(directory.clone()),
                });
            }
            rows
        }
        ContextMenuTarget::KnownFolder(folder) => {
            let loc = Location::local(&folder.path);
            let mut rows = vec![MenuRow::Item {
                id: "ctx-qa-open",
                label: "Open".into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::FolderOpen),
                danger: false,
                action: MenuAction::OpenEntry(loc.clone(), true),
            }];
            if ws.settings.show_tabs {
                rows.push(MenuRow::Item {
                    id: "ctx-qa-tab",
                    label: "Open in New Tab".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Plus),
                    danger: false,
                    action: MenuAction::OpenNewTab(loc.clone()),
                });
            }
            rows.extend([
                MenuRow::Item {
                    id: "ctx-qa-split",
                    label: "Open in Split Pane".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Columns2),
                    danger: false,
                    action: MenuAction::OpenOppositePane(loc),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-qa-analyze",
                    label: "Analyze Folder Space".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                    danger: false,
                    action: MenuAction::AnalyzeDiskTarget(DiskScanTarget::Folder(
                        folder.path.clone(),
                    )),
                },
                MenuRow::Item {
                    id: "ctx-qa-copy-path",
                    label: "Copy Path".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Copy),
                    danger: false,
                    action: MenuAction::CopyPath(folder.path.display().to_string()),
                },
                MenuRow::Item {
                    id: "ctx-qa-terminal",
                    label: "Open Terminal Here".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenTerminal(folder.path.clone()),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-qa-hide",
                    label: "Remove from Quick Access".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::EyeOff),
                    danger: true,
                    action: MenuAction::HideQuickAccess(folder.kind),
                },
                MenuRow::Item {
                    id: "ctx-qa-customize",
                    label: "Customize Sidebar...".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::OpenSidebarSettings,
                },
            ]);
            rows
        }
        ContextMenuTarget::PinnedFolder(path) => {
            let loc = Location::local(path);
            let mut rows = vec![MenuRow::Item {
                id: "ctx-pin-open",
                label: "Open".into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::FolderOpen),
                danger: false,
                action: MenuAction::OpenEntry(loc.clone(), true),
            }];
            if ws.settings.show_tabs {
                rows.push(MenuRow::Item {
                    id: "ctx-pin-tab",
                    label: "Open in New Tab".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Plus),
                    danger: false,
                    action: MenuAction::OpenNewTab(loc.clone()),
                });
            }
            rows.extend([
                MenuRow::Item {
                    id: "ctx-pin-split",
                    label: "Open in Split Pane".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Columns2),
                    danger: false,
                    action: MenuAction::OpenOppositePane(loc),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-pin-analyze",
                    label: "Analyze Folder Space".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                    danger: false,
                    action: MenuAction::AnalyzeDiskTarget(DiskScanTarget::Folder(path.clone())),
                },
                MenuRow::Item {
                    id: "ctx-pin-copy-path",
                    label: "Copy Path".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Copy),
                    danger: false,
                    action: MenuAction::CopyPath(path.display().to_string()),
                },
                MenuRow::Item {
                    id: "ctx-pin-terminal",
                    label: "Open Terminal Here".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenTerminal(path.clone()),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-pin-unpin",
                    label: "Unpin from Quick Access".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::PinOff),
                    danger: true,
                    action: MenuAction::UnpinFolder(path.clone()),
                },
                MenuRow::Item {
                    id: "ctx-pin-customize",
                    label: "Customize Sidebar...".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::OpenSidebarSettings,
                },
            ]);
            rows
        }
        ContextMenuTarget::Trash => {
            let loc = Location::Trash;
            let mut rows = vec![MenuRow::Item {
                id: "ctx-trash-open",
                label: if cfg!(target_os = "windows") {
                    "Open Recycle Bin".into()
                } else {
                    "Open Trash".into()
                },
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::Trash),
                danger: false,
                action: MenuAction::OpenEntry(loc.clone(), true),
            }];
            if ws.settings.show_tabs {
                rows.push(MenuRow::Item {
                    id: "ctx-trash-tab",
                    label: "Open in New Tab".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Plus),
                    danger: false,
                    action: MenuAction::OpenNewTab(loc.clone()),
                });
            }
            rows.extend([
                MenuRow::Item {
                    id: "ctx-trash-split",
                    label: "Open in Split Pane".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Columns2),
                    danger: false,
                    action: MenuAction::OpenOppositePane(loc),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-trash-empty",
                    label: if cfg!(target_os = "windows") {
                        "Empty Recycle Bin".into()
                    } else {
                        "Empty Trash".into()
                    },
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Trash),
                    danger: true,
                    action: MenuAction::EmptyTrash,
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-trash-hide",
                    label: "Remove from Quick Access".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::EyeOff),
                    danger: true,
                    action: MenuAction::HideTrashInQuickAccess,
                },
                MenuRow::Item {
                    id: "ctx-trash-customize",
                    label: "Customize Sidebar...".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::OpenSidebarSettings,
                },
            ]);
            rows
        }
        ContextMenuTarget::Volume(vol) => {
            let loc = Location::local(&vol.root_path);
            let mut rows = vec![MenuRow::Item {
                id: "ctx-vol-open",
                label: "Open Drive".into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                danger: false,
                action: MenuAction::OpenEntry(loc.clone(), true),
            }];
            if ws.settings.show_tabs {
                rows.push(MenuRow::Item {
                    id: "ctx-vol-tab",
                    label: "Open in New Tab".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Plus),
                    danger: false,
                    action: MenuAction::OpenNewTab(loc.clone()),
                });
            }
            rows.extend([
                MenuRow::Item {
                    id: "ctx-vol-split",
                    label: "Open in Split Pane".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Columns2),
                    danger: false,
                    action: MenuAction::OpenOppositePane(loc),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-vol-analyze",
                    label: "Analyze Disk Space".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                    danger: false,
                    action: MenuAction::AnalyzeDiskTarget(DiskScanTarget::Volume(vol.clone())),
                },
                MenuRow::Item {
                    id: "ctx-vol-terminal",
                    label: "Open Terminal Here".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenTerminal(vol.root_path.clone()),
                },
            ]);
            if vol.kind == DriveKind::Removable {
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-vol-eject",
                    label: i18n::tr("ctx.eject_drive").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Unplug),
                    danger: false,
                    action: MenuAction::EjectVolume(vol.clone()),
                });
                if supports_volume_format() {
                    rows.push(MenuRow::Item {
                        id: "ctx-vol-format",
                        label: i18n::tr("ctx.format_drive").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                        danger: true,
                        action: MenuAction::FormatVolume(vol.clone()),
                    });
                }
            }
            if cfg!(target_os = "windows") {
                rows.push(MenuRow::Item {
                    id: "ctx-vol-props",
                    label: "Drive Properties".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::ShowProperties(vol.root_path.clone()),
                });
            }
            rows.extend([
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-vol-customize",
                    label: "Customize Sidebar...".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::OpenSidebarSettings,
                },
            ]);
            rows
        }
        ContextMenuTarget::NetworkConnection(conn) => {
            let connected = ws.is_network_connected(conn.id);
            let open_label: SharedString = if connected {
                i18n::tr("ctx.open").into()
            } else {
                i18n::tr("ctx.connect_open").into()
            };
            let mut rows = vec![MenuRow::Item {
                id: "ctx-net-open",
                label: open_label,
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::FolderOpen),
                danger: false,
                action: MenuAction::OpenNetworkConn(Box::new(conn.clone()), false),
            }];
            if ws.settings.show_tabs {
                rows.push(MenuRow::Item {
                    id: "ctx-net-tab",
                    label: i18n::tr("ctx.open_new_tab").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Plus),
                    danger: false,
                    action: MenuAction::OpenNetworkConn(Box::new(conn.clone()), true),
                });
            }
            rows.push(MenuRow::Item {
                id: "ctx-net-split",
                label: i18n::tr("ctx.open_split_pane").into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::Columns2),
                danger: false,
                action: MenuAction::OpenNetworkConnSplit(Box::new(conn.clone())),
            });
            if conn.protocol == NetworkProtocol::Sftp {
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    id: "ctx-net-ssh-term",
                    label: i18n::tr("ctx.open_ssh_terminal").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenSshTerminal(Box::new(conn.clone())),
                });
            }
            if let Some(pos) = ws
                .settings
                .network_connections
                .iter()
                .position(|c| c.id == conn.id)
                && ws.settings.network_connections.len() > 1
            {
                rows.push(MenuRow::Separator);
                if pos > 0 {
                    rows.push(MenuRow::Item {
                        id: "ctx-net-move-up",
                        label: i18n::tr("ctx.move_up").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::ChevronUp),
                        danger: false,
                        action: MenuAction::MoveNetworkConn(conn.id, -1),
                    });
                }
                if pos + 1 < ws.settings.network_connections.len() {
                    rows.push(MenuRow::Item {
                        id: "ctx-net-move-down",
                        label: i18n::tr("ctx.move_down").into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::ChevronDown),
                        danger: false,
                        action: MenuAction::MoveNetworkConn(conn.id, 1),
                    });
                }
            }
            rows.push(MenuRow::Separator);
            rows.push(MenuRow::Item {
                id: "ctx-net-edit",
                label: i18n::tr("ctx.edit_connection").into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::Pencil),
                danger: false,
                action: MenuAction::EditNetworkConn(Box::new(conn.clone())),
            });
            rows.push(MenuRow::Item {
                id: "ctx-net-clone",
                label: i18n::tr("ctx.clone_connection").into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::Copy),
                danger: false,
                action: MenuAction::CloneNetworkConn(Box::new(conn.clone())),
            });
            if connected {
                rows.push(MenuRow::Item {
                    id: "ctx-net-disconnect",
                    label: i18n::tr("ctx.disconnect").into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Unplug),
                    danger: false,
                    action: MenuAction::DisconnectNetworkConn(Box::new(conn.clone())),
                });
            }
            rows.push(MenuRow::Item {
                id: "ctx-net-remove",
                label: i18n::tr("ctx.remove_connection").into(),
                shortcut: None,
                icon: MenuIcon::Kit(IconName::Delete),
                danger: true,
                action: MenuAction::RemoveNetworkConn(Box::new(conn.clone())),
            });
            rows.push(MenuRow::Separator);
            rows.push(MenuRow::Item {
                id: "ctx-net-customize",
                label: i18n::tr("ctx.customize_sidebar").into(),
                shortcut: None,
                icon: MenuIcon::Lucide(LucideIcon::Settings),
                danger: false,
                action: MenuAction::OpenSidebarSettings,
            });
            rows
        }
        ContextMenuTarget::SidebarSection(section) => {
            let collapsed = ws.settings.is_sidebar_section_collapsed(*section);
            vec![
                MenuRow::Item {
                    id: "ctx-sb-toggle-collapse",
                    label: if collapsed {
                        format!("Expand {}", section.label()).into()
                    } else {
                        format!("Collapse {}", section.label()).into()
                    },
                    shortcut: None,
                    icon: MenuIcon::Lucide(if collapsed {
                        LucideIcon::ChevronDown
                    } else {
                        LucideIcon::ChevronRight
                    }),
                    danger: false,
                    action: MenuAction::ToggleSidebarSectionCollapsed(*section),
                },
                MenuRow::Item {
                    id: "ctx-sb-hide-sec",
                    label: format!("Hide {}", section.label()).into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::EyeOff),
                    danger: false,
                    action: MenuAction::HideSidebarSection(*section),
                },
                MenuRow::Separator,
                MenuRow::Item {
                    id: "ctx-sb-customize",
                    label: "Customize Sidebar...".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Settings),
                    danger: false,
                    action: MenuAction::OpenSidebarSettings,
                },
            ]
        }
        ContextMenuTarget::SidebarBackground => vec![MenuRow::Item {
            id: "ctx-sb-bg-customize",
            label: "Customize Sidebar...".into(),
            shortcut: None,
            icon: MenuIcon::Lucide(LucideIcon::Settings),
            danger: false,
            action: MenuAction::OpenSidebarSettings,
        }],
        ContextMenuTarget::DiskNode {
            node_id,
            path,
            is_dir,
            can_zoom_in,
            can_zoom_out,
            can_delete,
        } => {
            let mut rows = Vec::new();
            if path.is_some() {
                rows.push(MenuRow::Item {
                    id: "ctx-da-reveal",
                    label: "Open in TExplorer".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::FolderOpen),
                    danger: false,
                    action: MenuAction::DiskRevealInExplorer(*node_id),
                });
                if !*is_dir {
                    rows.push(MenuRow::Item {
                        id: "ctx-da-open",
                        label: "Open File".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::ExternalLink),
                        danger: false,
                        action: MenuAction::DiskOpenItem(*node_id),
                    });
                    if let Some(local_path) = path {
                        rows.push(MenuRow::Item {
                            id: "ctx-da-open-with",
                            label: "Open With...".into(),
                            shortcut: None,
                            icon: MenuIcon::Lucide(LucideIcon::LayoutGrid),
                            danger: false,
                            action: MenuAction::OpenWith(local_path.clone()),
                        });
                    }
                }
            }
            if *can_zoom_in {
                rows.push(MenuRow::Item {
                    id: "ctx-da-zoom-in",
                    label: "Zoom In Treemap".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::LayoutGrid),
                    danger: false,
                    action: MenuAction::DiskZoomIn(*node_id),
                });
            }
            if *can_zoom_out {
                rows.push(MenuRow::Item {
                    id: "ctx-da-zoom-out",
                    label: "Zoom Out Treemap".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::ArrowUp),
                    danger: false,
                    action: MenuAction::DiskZoomOut,
                });
            }
            if *is_dir
                && let Some(dir_path) = path
            {
                rows.push(MenuRow::Item {
                    id: "ctx-da-scan-folder",
                    label: "Scan This Folder Only".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::HardDrive),
                    danger: false,
                    action: MenuAction::AnalyzeDiskTarget(DiskScanTarget::Folder(dir_path.clone())),
                });
            }
            if let Some(local_path) = path {
                if !rows.is_empty() {
                    rows.push(MenuRow::Separator);
                }
                rows.push(MenuRow::Item {
                    id: "ctx-da-copy-path",
                    label: "Copy Path".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Copy),
                    danger: false,
                    action: MenuAction::CopyPath(local_path.display().to_string()),
                });
                let term_dir = if *is_dir {
                    local_path.clone()
                } else {
                    local_path
                        .parent()
                        .map(std::path::Path::to_path_buf)
                        .unwrap_or_else(|| local_path.clone())
                };
                rows.push(MenuRow::Item {
                    id: "ctx-da-terminal",
                    label: "Open Terminal Here".into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Terminal),
                    danger: false,
                    action: MenuAction::OpenTerminal(term_dir),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-da-win-explorer",
                    label: if cfg!(target_os = "windows") {
                        "Reveal in Windows Explorer"
                    } else {
                        "Reveal in File Manager"
                    }
                    .into(),
                    shortcut: None,
                    icon: MenuIcon::Lucide(LucideIcon::Folder),
                    danger: false,
                    action: MenuAction::RevealInWindowsExplorer(local_path.clone()),
                });
                if cfg!(target_os = "windows") {
                    rows.push(MenuRow::Item {
                        id: "ctx-da-props",
                        label: "Properties".into(),
                        shortcut: None,
                        icon: MenuIcon::Lucide(LucideIcon::Settings),
                        danger: false,
                        action: MenuAction::ShowProperties(local_path.clone()),
                    });
                }
            }
            if *can_delete {
                if !rows.is_empty() {
                    rows.push(MenuRow::Separator);
                }
                rows.push(MenuRow::Item {
                    id: "ctx-da-trash",
                    label: if cfg!(target_os = "windows") {
                        "Move to Recycle Bin"
                    } else {
                        "Move to Trash"
                    }
                    .into(),
                    shortcut: sc(ws, ShortcutAction::DeleteToTrash),
                    icon: MenuIcon::Kit(IconName::Delete),
                    danger: true,
                    action: MenuAction::DiskPromptTrash(*node_id),
                });
                rows.push(MenuRow::Item {
                    id: "ctx-da-perm-delete",
                    label: "Delete Permanently...".into(),
                    shortcut: sc(ws, ShortcutAction::DeletePermanent),
                    icon: MenuIcon::Lucide(LucideIcon::TriangleAlert),
                    danger: true,
                    action: MenuAction::DiskPromptPermanentDelete(*node_id),
                });
            }
            rows
        }
    }
}

fn execute_action(
    ws: &mut Workspace,
    action: MenuAction,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    match action {
        MenuAction::OpenEntry(loc, is_dir) => ws.open_location_or_file(loc, is_dir, window, cx),
        MenuAction::OpenWith(path) => ws.open_with_for(&path, cx),
        MenuAction::QuickLook => ws.toggle_quicklook(cx),
        MenuAction::OpenNewTab(loc) => ws.open_new_tab(loc, window, cx),
        MenuAction::OpenOppositePane(loc) => ws.open_in_opposite_pane(loc, window, cx),
        MenuAction::CutSelected(side) => ws.copy_or_cut_selected(side, true, window, cx),
        MenuAction::CopySelected(side) => ws.copy_or_cut_selected(side, false, window, cx),
        MenuAction::CopyToOppositePane(side) => {
            ws.copy_or_move_to_opposite_pane(side, false, window, cx);
        }
        MenuAction::MoveToOppositePane(side) => {
            ws.copy_or_move_to_opposite_pane(side, true, window, cx);
        }
        MenuAction::PasteInto(dir) => ws.paste_clipboard_into(dir, window, cx),
        MenuAction::PasteAsSymlink(side, dir) => {
            ws.paste_clipboard_as_links(side, dir, false, window, cx);
        }
        MenuAction::PasteAsHardlink(side, dir) => {
            ws.paste_clipboard_as_links(side, dir, true, window, cx);
        }
        MenuAction::CreateSymlinkHere(side, target) => {
            ws.create_link_beside(side, target, false, window, cx);
        }
        MenuAction::CreateHardlinkHere(side, target) => {
            ws.create_link_beside(side, target, true, window, cx);
        }
        MenuAction::SetGroupBy(side, group_by) => ws.set_pane_group_by(side, group_by, cx),
        MenuAction::ToggleSortColumn(side, column) => ws.toggle_sort_column(side, column, cx),
        MenuAction::ToggleSortFoldersFirst(side) => ws.toggle_sort_folders_first(side, cx),
        MenuAction::ResetFolderSort(side) => ws.reset_current_folder_sort(side, cx),
        MenuAction::RenameEntry(side, path, current) => {
            ws.open_rename_prompt(side, path, current, window, cx);
        }
        MenuAction::BulkRename(side) => ws.open_bulk_rename_for_pane(side, window, cx),
        MenuAction::CompressToZip(side) => ws.compress_selected_to_zip(side, window, cx),
        MenuAction::ExtractArchiveHere(archive_path) => {
            ws.extract_archive_here(archive_path, window, cx);
        }
        MenuAction::ExtractArchiveSelection(side, archive_path, inner_path) => {
            let mut inner_paths = ws.selected_archive_inner_paths(side, &archive_path);
            if !inner_paths.iter().any(|p| p == &inner_path) {
                inner_paths = vec![inner_path];
            }
            ws.extract_archive_item_to_target(archive_path, inner_paths, window, cx);
        }
        MenuAction::ComputeChecksums => ws.compute_checksums_for_selection(cx),
        MenuAction::CheckFileLocks => ws.check_locks_for_selection(cx),
        MenuAction::NewFolder(side, dir) => ws.open_new_folder_prompt(side, dir, window, cx),
        MenuAction::GroupIntoNewFolder(side, parent, sources) => {
            ws.open_group_into_new_folder_prompt(side, parent, sources, window, cx);
        }
        MenuAction::NewFile(side, dir) => ws.open_new_file_prompt(side, dir, window, cx),
        MenuAction::CopyPath(text) => ws.copy_path_to_clipboard(&text, cx),
        MenuAction::CopyPaths(paths) => ws.copy_paths_to_clipboard(&paths, cx),
        MenuAction::OpenTerminal(path) => ws.open_terminal_at(&path, cx),
        MenuAction::OpenEditor(path) => ws.open_editor_at(&path, cx),
        MenuAction::RunScript(path, elevated) => ws.run_script_at(&path, elevated, cx),
        MenuAction::RunCustomScript(script, cwd, selected) => {
            ws.run_custom_script_action(*script, cwd, selected, cx);
        }
        MenuAction::PinFolder(path) => ws.pin_folder(path, cx),
        MenuAction::UnpinFolder(path) => ws.unpin_folder(&path, cx),
        MenuAction::ShowWindowsMenu(paths) => ws.show_native_windows_menu(paths, cx),
        MenuAction::ShowWindowsBgMenu(dir) => ws.show_native_windows_bg_menu(dir, cx),
        MenuAction::RevealInWindowsExplorer(path) => ws.reveal_in_windows_explorer(&path, cx),
        MenuAction::ShowProperties(path) => ws.show_properties_for(&path, cx),
        MenuAction::TrashSelected(side) => ws.trash_selected(side, window, cx),
        MenuAction::PermanentDeleteSelected(side) => ws.prompt_permanent_delete(side, cx),
        MenuAction::RefreshPane(side) => ws.refresh_pane(side, window, cx),
        MenuAction::HideQuickAccess(kind) => ws.hide_quick_access(kind, cx),
        MenuAction::HideTrashInQuickAccess => ws.hide_trash_in_quick_access(cx),
        MenuAction::EmptyTrash => ws.empty_trash_action(cx),
        MenuAction::ToggleSidebarSectionCollapsed(sec) => {
            ws.toggle_sidebar_section_collapsed(sec, cx);
        }
        MenuAction::HideSidebarSection(sec) => ws.toggle_sidebar_section_visible(sec, cx),
        MenuAction::OpenSidebarSettings => {
            ws.open_settings_category(SettingsCategory::Interface, window, cx);
        }
        MenuAction::SendViaP2p(paths) => {
            ws.open_p2p_send_modal(paths, window, cx);
        }
        MenuAction::AnalyzeDiskTarget(target) => {
            ws.open_disk_analyzer(Some(target), ws.settings.show_tabs, window, cx);
        }
        MenuAction::DiskRevealInExplorer(nid) => {
            ws.reveal_disk_node_in_explorer(nid, window, cx);
        }
        MenuAction::DiskOpenItem(nid) => {
            ws.open_disk_node_item(nid, window, cx);
        }
        MenuAction::DiskZoomIn(nid) => {
            ws.set_disk_treemap_root(nid, cx);
            ws.select_disk_node(nid, true, cx);
        }
        MenuAction::DiskZoomOut => {
            ws.disk_treemap_zoom_up(cx);
        }
        MenuAction::DiskPromptTrash(nid) => {
            ws.prompt_trash_disk_node(nid, cx);
        }
        MenuAction::DiskPromptPermanentDelete(nid) => {
            ws.prompt_permanent_delete_disk_node(nid, cx);
        }
        MenuAction::OpenNetworkConn(conn, new_tab) => {
            ws.open_network_connection(*conn, new_tab, window, cx);
        }
        MenuAction::OpenNetworkConnSplit(conn) => {
            ws.open_network_connection_in_split(*conn, window, cx);
        }
        MenuAction::OpenSshTerminal(conn) => {
            ws.open_ssh_terminal(&conn, cx);
        }
        MenuAction::EditNetworkConn(conn) => {
            ws.open_network_connect_modal(Some(*conn), None, window, cx);
        }
        MenuAction::CloneNetworkConn(conn) => {
            ws.clone_network_connect_modal(*conn, window, cx);
        }
        MenuAction::MoveNetworkConn(id, delta) => {
            ws.move_network_connection(id, delta, cx);
        }
        MenuAction::DisconnectNetworkConn(conn) => {
            ws.disconnect_network_connection(*conn, window, cx);
        }
        MenuAction::DisconnectSmbUnc(unc) => {
            ws.disconnect_smb_unc(unc, window, cx);
        }
        MenuAction::RemoveNetworkConn(conn) => {
            ws.prompt_remove_network_connection(*conn, cx);
        }
        MenuAction::DownloadRemoteEntry(side, conn_id, remote_path, name) => {
            ws.download_remote_file_to_local(side, conn_id, remote_path, name, window, cx);
        }
        MenuAction::RemoteNewFolder(side, conn_id, parent_remote) => {
            ws.open_remote_new_folder_prompt(side, conn_id, parent_remote, window, cx);
        }
        MenuAction::RemoteRenameEntry(side, conn_id, remote_path, current_name) => {
            ws.open_remote_rename_prompt(side, conn_id, remote_path, current_name, window, cx);
        }
        MenuAction::RemoteDeleteEntry(side, conn_id, remote_path, is_dir) => {
            ws.delete_remote_entry(side, conn_id, remote_path, is_dir, cx);
        }
        MenuAction::EjectVolume(vol) => {
            ws.eject_removable_volume(vol, window, cx);
        }
        MenuAction::FormatVolume(vol) => {
            ws.format_removable_volume(vol, window, cx);
        }
    }
}

fn push_sort_rows(ws: &Workspace, side: PaneSide, rows: &mut Vec<MenuRow>) {
    let sort = ws
        .active_tab()
        .map(|t| t.model.pane(side).sort)
        .unwrap_or_default();
    let dir_indicator = |col: SortColumn| -> Option<SharedString> {
        if sort.column == col {
            Some(if sort.descending { "↓" } else { "↑" }.into())
        } else {
            None
        }
    };
    rows.push(MenuRow::Separator);
    for (id, key, col) in [
        ("ctx-sort-name", "sort.sort_by_name", SortColumn::Name),
        ("ctx-sort-modified", "sort.sort_by_modified", SortColumn::Modified),
        ("ctx-sort-type", "sort.sort_by_type", SortColumn::Type),
        ("ctx-sort-size", "sort.sort_by_size", SortColumn::Size),
    ] {
        rows.push(MenuRow::Item {
            id,
            label: i18n::tr(key).into(),
            shortcut: dir_indicator(col),
            icon: MenuIcon::Lucide(if sort.column == col {
                LucideIcon::Check
            } else {
                LucideIcon::List
            }),
            danger: false,
            action: MenuAction::ToggleSortColumn(side, col),
        });
    }
    rows.push(MenuRow::Item {
        id: "ctx-sort-folders-first",
        label: i18n::tr("sort.folders_first").into(),
        shortcut: Some(
            if sort.folders_first {
                i18n::tr("common.on")
            } else {
                i18n::tr("common.off")
            }
            .into(),
        ),
        icon: MenuIcon::Lucide(if sort.folders_first {
            LucideIcon::Check
        } else {
            LucideIcon::Folder
        }),
        danger: false,
        action: MenuAction::ToggleSortFoldersFirst(side),
    });
    if ws.current_folder_has_custom_sort(side) {
        rows.push(MenuRow::Item {
            id: "ctx-sort-reset-folder",
            label: i18n::tr("sort.reset_folder_sort").into(),
            shortcut: None,
            icon: MenuIcon::Lucide(LucideIcon::RefreshCw),
            danger: false,
            action: MenuAction::ResetFolderSort(side),
        });
    }
}
