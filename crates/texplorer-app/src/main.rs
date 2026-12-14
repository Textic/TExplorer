#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en");

pub mod i18n;
mod preview;
mod theme;
mod ui;
mod updater;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt as _;
use gpui_kit::{
    assets::{Assets, icon_assets},
    *,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use texplorer_core::{
    AppSession, AppSettings, ConfigLoadResult, DisplayArea, ShortcutAction, WindowBackdrop,
    WindowGeometry, is_recent_self_save, resolve_window_restore,
};
use texplorer_platform::{
    DefaultExplorerStatus, DirectoryWatcher, LaunchIntent, TrayCommand, TrayIconGuard,
    delegate_to_windows_explorer, enable_default_explorer, ensure_win_e_daemon_running,
    hide_window_hwnd, is_app_instance_running, is_window_maximized_hwnd, is_window_visible_hwnd,
    parse_cli_args, query_default_explorer_status, restore_windows_explorer, run_win_e_daemon,
    show_and_focus_window_hwnd, start_single_instance_server, start_system_tray, stop_win_e_daemon,
    system_prefers_dark_mode, try_forward_to_running_instance,
    try_navigate_foreground_windows_explorer, wait_for_process_exit,
};

use crate::ui::workspace::{
    AppCommand, AppCommandBus, CancelOrDismiss, CloseTab, CopySelected, CopyToOppositePane,
    CreateNewFolder, CutSelected, DeletePermanent, DeleteToTrash, FocusAddressBar, FocusFilter,
    GoBack, GoForward, GoUp, MoveToOppositePane, NewTab, NextTab, OpenBulkRename,
    OpenCommandPalette, OpenGlobalSearch, OpenInEditor, OpenSettings, PasteItems, PrevTab, Quit,
    RedoActionCmd, RefreshPane, RenameSelected, SelectAllItems, SwitchActivePane,
    ToggleHiddenFiles, ToggleInspector, ToggleQuickLook, ToggleSidebar, ToggleSplitPane,
    UndoActionCmd, Workspace,
};

icon_assets!(
    ExtraIcons,
    [
        ArrowLeft,
        ArrowLeftRight,
        ArrowRight,
        ArrowUp,
        Check,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        ChevronUp,
        Clipboard,
        Code,
        Columns2,
        Copy,
        Disc,
        Download,
        ExternalLink,
        Eye,
        EyeOff,
        File,
        FileArchive,
        FileCode,
        FileImage,
        FilePlus,
        FileText,
        Film,
        Folder,
        FolderOpen,
        FolderPlus,
        Globe,
        HardDrive,
        House,
        Image,
        Key,
        Keyboard,
        Laptop,
        LayoutGrid,
        LayoutList,
        Link,
        List,
        Lock,
        Monitor,
        Music,
        Network,
        Package,
        Pause,
        Pencil,
        Pin,
        PinOff,
        Play,
        Plus,
        Radio,
        Redo2,
        RefreshCw,
        Scissors,
        Search,
        Send,
        Server,
        Settings,
        Share,
        ShieldCheck,
        Terminal,
        Trash,
        TriangleAlert,
        Undo2,
        Unplug,
        Upload,
        Usb,
        Volume1,
        Volume2,
        VolumeX,
        Wifi,
        X,
    ]
);

struct TExplorerAssets;

impl AssetSource for TExplorerAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == "icons/texplorer.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../assets/texplorer.png"
            ))));
        }
        if path == "icons/texplorer-64.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../assets/texplorer-64.png"
            ))));
        }
        if let Some(asset) = ExtraIcons.load(path)? {
            return Ok(Some(asset));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut items = Assets.list(path)?;
        items.extend(ExtraIcons.list(path)?);
        Ok(items)
    }
}

struct BaseKitKeyBindings(Vec<KeyBinding>);
impl Global for BaseKitKeyBindings {}

fn boxed_action_for(action: ShortcutAction) -> Box<dyn Action> {
    match action {
        ShortcutAction::NewTab => Box::new(NewTab),
        ShortcutAction::CloseTab => Box::new(CloseTab),
        ShortcutAction::NextTab => Box::new(NextTab),
        ShortcutAction::PrevTab => Box::new(PrevTab),
        ShortcutAction::ToggleSplitPane => Box::new(ToggleSplitPane),
        ShortcutAction::SwitchActivePane => Box::new(SwitchActivePane),
        ShortcutAction::FocusAddressBar => Box::new(FocusAddressBar),
        ShortcutAction::GoBack => Box::new(GoBack),
        ShortcutAction::GoForward => Box::new(GoForward),
        ShortcutAction::GoUp => Box::new(GoUp),
        ShortcutAction::RefreshPane => Box::new(RefreshPane),
        ShortcutAction::SelectAllItems => Box::new(SelectAllItems),
        ShortcutAction::CopySelected => Box::new(CopySelected),
        ShortcutAction::CutSelected => Box::new(CutSelected),
        ShortcutAction::PasteItems => Box::new(PasteItems),
        ShortcutAction::CopyToOppositePane => Box::new(CopyToOppositePane),
        ShortcutAction::MoveToOppositePane => Box::new(MoveToOppositePane),
        ShortcutAction::CreateNewFolder => Box::new(CreateNewFolder),
        ShortcutAction::RenameSelected => Box::new(RenameSelected),
        ShortcutAction::DeleteToTrash => Box::new(DeleteToTrash),
        ShortcutAction::DeletePermanent => Box::new(DeletePermanent),
        ShortcutAction::UndoActionCmd => Box::new(UndoActionCmd),
        ShortcutAction::RedoActionCmd => Box::new(RedoActionCmd),
        ShortcutAction::FocusFilter => Box::new(FocusFilter),
        ShortcutAction::OpenGlobalSearch => Box::new(OpenGlobalSearch),
        ShortcutAction::OpenCommandPalette => Box::new(OpenCommandPalette),
        ShortcutAction::OpenBulkRename => Box::new(OpenBulkRename),
        ShortcutAction::OpenInEditor => Box::new(OpenInEditor),
        ShortcutAction::ToggleSidebar => Box::new(ToggleSidebar),
        ShortcutAction::ToggleInspector => Box::new(ToggleInspector),
        ShortcutAction::ToggleQuickLook => Box::new(ToggleQuickLook),
        ShortcutAction::ToggleHiddenFiles => Box::new(ToggleHiddenFiles),
        ShortcutAction::OpenSettings => Box::new(OpenSettings),
        ShortcutAction::CancelOrDismiss => Box::new(CancelOrDismiss),
        ShortcutAction::Quit => Box::new(Quit),
    }
}

/// Validates that GPUI's keymap parser accepts `keystroke` without allocating `'static` strings.
pub fn is_valid_gpui_keystroke(keystroke: &str, cx: &App) -> bool {
    KeyBinding::load(keystroke, Box::new(CancelOrDismiss), None, false, None, cx).is_ok()
}

fn binding_needs_non_input_context(binding: &str) -> bool {
    matches!(
        binding,
        "space"
            | "tab"
            | "shift-tab"
            | "backspace"
            | "delete"
            | "shift-delete"
            | "insert"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
    )
}

/// Hot-applies all workspace keyboard shortcuts from `settings` while preserving
/// `gpui-kit`'s internal widget keybindings (text inputs, lists, etc.).
pub fn apply_workspace_keybindings(settings: &AppSettings, cx: &mut App) {
    let base = cx
        .try_global::<BaseKitKeyBindings>()
        .map(|g| g.0.clone())
        .unwrap_or_default();
    let workspace_ctx = KeyBindingContextPredicate::parse("TExplorerWorkspace")
        .ok()
        .map(Rc::new);
    let non_input_ctx = KeyBindingContextPredicate::parse("TExplorerWorkspace && !Input")
        .ok()
        .map(Rc::new);
    let mut all = Vec::with_capacity(base.len() + 56);
    all.extend(base);
    for action in ShortcutAction::ALL {
        for binding in settings.effective_shortcuts(action) {
            let ctx = if binding_needs_non_input_context(&binding) {
                non_input_ctx.clone()
            } else {
                workspace_ctx.clone()
            };
            if let Ok(kb) = KeyBinding::load(
                &binding,
                boxed_action_for(action),
                ctx,
                false,
                None,
                cx,
            ) {
                all.push(kb);
            }
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(all);
}

enum AppEvent {
    ExternalIntent(LaunchIntent),
    Tray(TrayCommand),
    Command(AppCommand),
    ConfigFileChanged,
}

type FileStamp = (std::time::SystemTime, u64);
type ConfigFileStamps = (
    Option<FileStamp>,
    Option<(std::path::PathBuf, Option<FileStamp>)>,
);

fn read_file_stamp(path: &std::path::Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    Some((modified, meta.len()))
}

struct ManagedWindow {
    handle: AnyWindowHandle,
    workspace: Entity<Workspace>,
    hwnd: isize,
    was_maximized: Rc<Cell<bool>>,
}

fn collect_display_areas(cx: &App) -> (Vec<Rc<dyn PlatformDisplay>>, Vec<DisplayArea>) {
    let displays = cx.displays();
    let primary_id = cx.primary_display().map(|d| d.id());
    let display_areas = displays
        .iter()
        .map(|d| {
            let b = d.bounds();
            let vb = d.visible_bounds();
            DisplayArea {
                uuid: d.uuid().ok(),
                is_primary: Some(d.id()) == primary_id,
                x: f32::from(b.origin.x),
                y: f32::from(b.origin.y),
                width: f32::from(b.size.width),
                height: f32::from(b.size.height),
                visible_x: f32::from(vb.origin.x),
                visible_y: f32::from(vb.origin.y),
                visible_width: f32::from(vb.size.width),
                visible_height: f32::from(vb.size.height),
            }
        })
        .collect();
    (displays, display_areas)
}

fn latest_window_geometry(
    windows: &RefCell<Vec<ManagedWindow>>,
    cx: &App,
) -> Option<WindowGeometry> {
    let list = windows.borrow();
    // Prefer the most recently opened visible window's live resized dimensions so opening a
    // second window immediately matches the current window size without requiring a restart.
    for w in list.iter().rev() {
        if is_window_visible_hwnd(w.hwnd)
            && let Some(geom) = w.workspace.read(cx).current_window_geometry()
        {
            return Some(geom);
        }
    }
    for w in list.iter().rev() {
        if let Some(geom) = w.workspace.read(cx).current_window_geometry() {
            return Some(geom);
        }
    }
    drop(list);
    AppSession::load().and_then(|s| s.window)
}

fn resolve_window_options(
    saved_geometry: Option<WindowGeometry>,
    backdrop: WindowBackdrop,
    start_hidden: bool,
    cascade_offset: f32,
    cx: &App,
) -> (WindowOptions, bool) {
    let (displays, display_areas) = collect_display_areas(cx);
    let mut saved_maximized = false;
    let (display_id, bounds) = saved_geometry
        .and_then(|saved| resolve_window_restore(saved, &display_areas))
        .map(|(idx, g)| {
            let area = &display_areas[idx];
            let max_x = area.visible_x + (area.visible_width - g.width).max(0.0);
            let max_y = area.visible_y + (area.visible_height - g.height).max(0.0);
            let x = (g.x + cascade_offset).clamp(area.visible_x, max_x);
            let y = (g.y + cascade_offset).clamp(area.visible_y, max_y);
            let rect = Bounds::new(point(px(x), px(y)), size(px(g.width), px(g.height)));
            saved_maximized = g.maximized && cascade_offset == 0.0;
            let wb = if saved_maximized {
                WindowBounds::Maximized(rect)
            } else {
                WindowBounds::Windowed(rect)
            };
            (Some(displays[idx].id()), wb)
        })
        .unwrap_or_else(|| {
            let mut b = WindowBounds::centered(size(px(1440.), px(900.)), cx);
            if cascade_offset > 0.0
                && let WindowBounds::Windowed(mut r) = b
            {
                r.origin.x += px(cascade_offset);
                r.origin.y += px(cascade_offset);
                b = WindowBounds::Windowed(r);
            }
            (None, b)
        });

    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id,
        window_background: theme::gpui_window_background(backdrop),
        show: !start_hidden,
        focus: !start_hidden,
        titlebar: Some(TitlebarOptions {
            title: Some(
                if cfg!(debug_assertions) {
                    "TExplorer (Dev)"
                } else {
                    "TExplorer"
                }
                .into(),
            ),
            appears_transparent: true,
            traffic_light_position: Some(point(px(9.), px(9.))),
        }),
        window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
        app_id: Some("texplorer".into()),
        app_owns_titlebar_drag: true,
        ..Default::default()
    };
    (options, saved_maximized)
}

#[allow(clippy::too_many_arguments)]
fn open_workspace_window(
    config_load: ConfigLoadResult,
    system_is_dark: bool,
    intent: LaunchIntent,
    session: Option<AppSession>,
    saved_geometry: Option<WindowGeometry>,
    start_hidden: bool,
    cascade_offset: f32,
    windows: Rc<RefCell<Vec<ManagedWindow>>>,
    tray_guard: Rc<RefCell<Option<TrayIconGuard>>>,
    force_quit: Arc<AtomicBool>,
    keep_in_background: Arc<AtomicBool>,
    cx: &mut App,
) {
    let initial_backdrop = config_load.settings.window_backdrop;
    let initial_rem = theme::effective_rem_size(&config_load.settings);
    let initial_palette = theme::resolve_palette_with_overrides(
        &config_load.settings,
        &config_load.effective_colors,
        config_load.theme_mode_override,
        system_is_dark,
    );
    let initial_is_dark = initial_palette.is_dark;
    let resolved_geom = saved_geometry.or_else(|| session.as_ref().and_then(|s| s.window));
    let (options, saved_maximized) = resolve_window_options(
        resolved_geom,
        initial_backdrop,
        start_hidden,
        cascade_offset,
        cx,
    );
    let was_maximized = Rc::new(Cell::new(saved_maximized));
    let hwnd_cell = Rc::new(Cell::new(0isize));
    let hwnd_capture = hwnd_cell.clone();

    let Ok((handle, workspace)) = gpui_kit::open_window(options, cx, move |window, cx| {
        window.set_rem_size(px(initial_rem));
        if let Ok(wh) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = wh.as_raw()
        {
            hwnd_capture.set(win32.hwnd.get());
        }
        theme::apply_backdrop_to_window(window, initial_backdrop, initial_is_dark);
        cx.new(|cx| {
            Workspace::new(
                config_load,
                system_is_dark,
                intent,
                session,
                start_hidden,
                window,
                cx,
            )
        })
    }) else {
        return;
    };

    let hwnd = hwnd_cell.get();
    windows.borrow_mut().push(ManagedWindow {
        handle,
        workspace: workspace.clone(),
        hwnd,
        was_maximized: was_maximized.clone(),
    });

    let windows_for_close = windows.clone();
    let tray_for_close = tray_guard.clone();
    let ws_for_close = workspace.clone();
    let was_max_for_close = was_maximized.clone();
    let _ = handle.update(cx, move |_root, window, cx| {
        window.on_window_should_close(cx, move |window, cx| {
            if force_quit.load(Ordering::Acquire) {
                ws_for_close.update(cx, |ws, _| ws.save_session(Some(window)));
                windows_for_close
                    .borrow_mut()
                    .retain(|w| w.handle != handle);
                return true;
            }

            let visible_count = windows_for_close
                .borrow()
                .iter()
                .filter(|w| is_window_visible_hwnd(w.hwnd))
                .count();

            // Multi-window: closing any non-last window destroys just that window normally.
            if visible_count > 1 {
                ws_for_close.update(cx, |ws, _| ws.save_session(Some(window)));
                windows_for_close
                    .borrow_mut()
                    .retain(|w| w.handle != handle);
                return true;
            }

            // Instant Launch: hide the last window in the System Tray (0% CPU/GPU) instead of
            // destroying the DX12 GPU context so Win+E / relaunch opens in ~15 ms.
            if keep_in_background.load(Ordering::Acquire) {
                was_max_for_close.set(is_window_maximized_hwnd(hwnd));
                ws_for_close.update(cx, |ws, cx| {
                    ws.prepare_for_background_hide(window, cx);
                });
                hide_window_hwnd(hwnd);
                return false;
            }

            ws_for_close.update(cx, |ws, _| ws.save_session(Some(window)));
            windows_for_close
                .borrow_mut()
                .retain(|w| w.handle != handle);
            *tray_for_close.borrow_mut() = None;
            cx.quit();
            true
        });
    });
}

fn spawn_tray_if_needed(
    tray_guard: &Rc<RefCell<Option<TrayIconGuard>>>,
    app_ev_tx: &UnboundedSender<AppEvent>,
) {
    if tray_guard.borrow().is_some() {
        return;
    }
    let tx = app_ev_tx.clone();
    if let Some(guard) = start_system_tray(move |cmd| {
        let _ = tx.unbounded_send(AppEvent::Tray(cmd));
    }) {
        *tray_guard.borrow_mut() = Some(guard);
    }
}

fn wake_managed_window(
    handle: AnyWindowHandle,
    workspace: Entity<Workspace>,
    hwnd: isize,
    was_maximized: bool,
    intent: Option<LaunchIntent>,
    cx: &mut App,
) -> bool {
    handle
        .update(cx, move |_root, window, cx| {
            window.activate_window();
            show_and_focus_window_hwnd(hwnd, was_maximized);
            // Re-sync GPUI's cached mouse_position against the live Win32 cursor so no button
            // (such as Close `×`) remains visibly stuck in hover state from before SW_HIDE.
            window.bounds_changed(cx);
            workspace.update(cx, |ws, cx| {
                ws.on_revealed_from_background(intent, window, cx);
            });
        })
        .is_ok()
}

fn take_standalone_arg(args: &mut Vec<String>) -> bool {
    let mut found = false;
    args.retain(|arg| {
        if arg.eq_ignore_ascii_case("--standalone") || arg.eq_ignore_ascii_case("--no-single-instance") {
            found = true;
            false
        } else {
            true
        }
    });
    found
}

/// Returns the single positional path or shell namespace argument when Windows Shell invokes
/// `"texplorer.exe" "%1"` from a folder/drive verb without explicit TExplorer CLI flags.
fn extract_shell_folder_open_arg(args: &[String]) -> Option<&str> {
    if args.len() != 1 {
        return None;
    }
    let arg = args[0].trim();
    if arg.is_empty() || arg.starts_with('-') || arg.starts_with('/') {
        return None;
    }
    Some(arg)
}

fn main() {
    let mut raw_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(wait_pid) = updater::take_wait_pid_arg(&mut raw_args) {
        wait_for_process_exit(wait_pid, std::time::Duration::from_secs(12));
    }
    let mut standalone = take_standalone_arg(&mut raw_args);
    let mut is_dev_or_standalone = cfg!(debug_assertions) || standalone;

    // If the user explicitly opened native Windows File Explorer (`CabinetWClass`) and
    // double-clicked a subfolder or drive inside it while TExplorer is registered as the default
    // file manager, navigate that active Windows Explorer tab in-place instead of hijacking into
    // TExplorer. Desktop (`Progman`/`WorkerW`), Win+E, browsers, and other apps still open TExplorer.
    if !standalone
        && let Some(shell_target) = extract_shell_folder_open_arg(&raw_args)
        && try_navigate_foreground_windows_explorer(shell_target)
    {
        return;
    }

    let (launch_intent, force_new_window) = parse_cli_args(&raw_args);
    if matches!(launch_intent, LaunchIntent::FilePicker(_)) {
        // File Picker mode runs as an isolated dialog process so portal/CLI callers block
        // until the user selects path(s) or cancels, without touching session or tray state.
        standalone = true;
        is_dev_or_standalone = true;
    }

    match &launch_intent {
        LaunchIntent::RunWinEDaemon => {
            if let Err(err) = run_win_e_daemon() {
                eprintln!("Win+E daemon failed: {err}");
                std::process::exit(1);
            }
            return;
        }
        LaunchIntent::StopWinEDaemon => {
            stop_win_e_daemon();
            return;
        }
        LaunchIntent::RestoreDefaultExplorer => {
            if let Err(err) = restore_windows_explorer() {
                eprintln!("Failed to restore Windows Explorer: {err}");
                std::process::exit(1);
            }
            let mut settings = AppSettings::load();
            settings.replace_default_explorer = false;
            let _ = settings.save();
            return;
        }
        LaunchIntent::EnableDefaultExplorer { intercept_win_e } => {
            if let Err(err) = enable_default_explorer(*intercept_win_e) {
                eprintln!("Failed to enable TExplorer as default file manager: {err}");
                std::process::exit(1);
            }
            let mut settings = AppSettings::load();
            settings.replace_default_explorer = true;
            settings.intercept_win_e = *intercept_win_e;
            let _ = settings.save();
            return;
        }
        LaunchIntent::DelegateToWindowsExplorer(target) => {
            let _ = delegate_to_windows_explorer(target);
            return;
        }
        LaunchIntent::StartBackground => {
            // Never launch a duplicate pre-warmed background instance.
            if is_app_instance_running() {
                return;
            }
        }
        _ => {}
    }

    let initial_config = AppSettings::load_with_diagnostics();
    let initial_settings = initial_config.settings.clone();
    let start_hidden = matches!(launch_intent, LaunchIntent::StartBackground);
    let open_new_window_for_default = !standalone
        && matches!(launch_intent, LaunchIntent::OpenDefault)
        && initial_settings.should_win_e_open_new_window()
        && is_app_instance_running();
    let effective_new_window = force_new_window || open_new_window_for_default;

    // Always try forwarding to an already-running (or pre-warmed tray) TExplorer GPUI process
    // over Named Pipe (<1 ms) — even for new windows — so we reuse its warm DX12 GPU context.
    // Skipped under `--standalone`; debug (`cargo run`) uses its own isolated dev pipe so it never
    // accidentally wakes up an installed release TExplorer.
    if !start_hidden && !standalone {
        let forward_intent = if effective_new_window {
            launch_intent.clone().into_new_window()
        } else {
            launch_intent.clone()
        };
        if try_forward_to_running_instance(&forward_intent) {
            return;
        }
    }

    let (app_ev_tx, mut app_ev_rx) = unbounded::<AppEvent>();
    let ipc_ev_tx = app_ev_tx.clone();
    let _single_instance_guard = if standalone {
        None
    } else {
        Some(start_single_instance_server(move |intent| {
            let _ = ipc_ev_tx.unbounded_send(AppEvent::ExternalIntent(intent));
        }))
    };

    // Clean up any leftover `.old` portable backups or staged installers off the UI thread.
    if !is_dev_or_standalone {
        std::thread::Builder::new()
            .name("texplorer-update-cleanup".to_string())
            .spawn(updater::cleanup_previous_update_artifacts)
            .ok();
    }

    // Ensure the Win+E daemon in the background so it adds 0 ms to cold start.
    // Never touch the installed Win+E daemon from a `cargo run` dev build or `--standalone` test.
    if initial_settings.intercept_win_e && !is_dev_or_standalone {
        let replace_default = initial_settings.replace_default_explorer;
        std::thread::Builder::new()
            .name("texplorer-win-e-ensure".to_string())
            .spawn(move || {
                if (replace_default
                    || query_default_explorer_status() == DefaultExplorerStatus::Enabled)
                    && let Ok(exe) = std::env::current_exe()
                {
                    let _ = ensure_win_e_daemon_running(&exe);
                }
            })
            .ok();
    }

    let saved_session = AppSession::load();
    let initial_window_geom = saved_session.as_ref().and_then(|s| s.window);
    let initial_session = if initial_settings.restore_tabs_on_startup && !effective_new_window {
        saved_session
    } else {
        None
    };
    let system_is_dark = system_prefers_dark_mode();

    gpui_kit::application()
        .with_assets(TExplorerAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let base_bindings: Vec<KeyBinding> =
                cx.key_bindings().borrow().bindings().cloned().collect();
            cx.set_global(BaseKitKeyBindings(base_bindings));
            let initial_palette = theme::resolve_palette_with_overrides(
                &initial_config.settings,
                &initial_config.effective_colors,
                initial_config.theme_mode_override,
                system_is_dark,
            );
            theme::apply_theme(initial_palette, &initial_config.settings, cx);

            // Live-reload watcher on `<config_dir>` (and optional external `theme_file` dir)
            // so editing `config.toml` or running pywal/matugen updates every open window live.
            let mut config_watchers: Vec<DirectoryWatcher> = Vec::new();
            let config_dir = AppSettings::config_dir();
            let _ = std::fs::create_dir_all(&config_dir);
            let cfg_tx = app_ev_tx.clone();
            if let Ok(w) = DirectoryWatcher::start(config_dir.clone(), move |_| {
                if !is_recent_self_save(700) {
                    let _ = cfg_tx.unbounded_send(AppEvent::ConfigFileChanged);
                }
            }) {
                config_watchers.push(w);
            }
            let themes_dir = AppSettings::themes_dir();
            let mut themes_dir_watched = false;
            if themes_dir.is_dir() {
                let theme_tx = app_ev_tx.clone();
                if let Ok(w) = DirectoryWatcher::start(themes_dir.clone(), move |_| {
                    let _ = theme_tx.unbounded_send(AppEvent::ConfigFileChanged);
                }) {
                    config_watchers.push(w);
                    themes_dir_watched = true;
                }
            }
            let extra_theme_watcher: Rc<RefCell<Option<(std::path::PathBuf, DirectoryWatcher)>>> =
                Rc::new(RefCell::new(None));
            if let Some(ref theme_path) = initial_config.resolved_theme_path
                && let Some(parent) = theme_path.parent()
                && parent != config_dir
                && (!themes_dir_watched || parent != themes_dir)
                && parent.is_dir()
            {
                let ext_tx = app_ev_tx.clone();
                if let Ok(w) = DirectoryWatcher::start(parent.to_path_buf(), move |_| {
                    let _ = ext_tx.unbounded_send(AppEvent::ConfigFileChanged);
                }) {
                    *extra_theme_watcher.borrow_mut() = Some((parent.to_path_buf(), w));
                }
            }
            let last_config_stamps: Rc<RefCell<ConfigFileStamps>> = Rc::new(RefCell::new((
                read_file_stamp(&AppSettings::config_path()),
                initial_config
                    .resolved_theme_path
                    .as_ref()
                    .map(|p| (p.clone(), read_file_stamp(p))),
            )));
            let _config_watchers_guard = config_watchers;

            let (cmd_tx, mut cmd_rx) = unbounded::<AppCommand>();
            let force_quit = Arc::new(AtomicBool::new(false));
            let keep_in_background = Arc::new(AtomicBool::new(
                initial_settings.keep_running_in_background && !is_dev_or_standalone,
            ));
            cx.set_global(AppCommandBus {
                tx: cmd_tx,
                force_quit: force_quit.clone(),
                keep_in_background: keep_in_background.clone(),
            });

            let cmd_forward_tx = app_ev_tx.clone();
            cx.spawn(async move |_| {
                while let Some(cmd) = cmd_rx.next().await {
                    if cmd_forward_tx.unbounded_send(AppEvent::Command(cmd)).is_err() {
                        break;
                    }
                }
            })
            .detach();

            apply_workspace_keybindings(&initial_settings, cx);
            i18n::apply_language_setting(&initial_settings.language);

            let windows: Rc<RefCell<Vec<ManagedWindow>>> = Rc::new(RefCell::new(Vec::new()));
            let tray_guard: Rc<RefCell<Option<TrayIconGuard>>> = Rc::new(RefCell::new(None));

            if (initial_settings.keep_running_in_background || start_hidden)
                && !is_dev_or_standalone
            {
                spawn_tray_if_needed(&tray_guard, &app_ev_tx);
            }

            open_workspace_window(
                initial_config,
                system_is_dark,
                launch_intent,
                initial_session,
                initial_window_geom,
                start_hidden,
                0.0,
                windows.clone(),
                tray_guard.clone(),
                force_quit.clone(),
                keep_in_background.clone(),
                cx,
            );

            // Process-wide event loop handling IPC wakeups (Win+E / Explorer), System Tray actions,
            // and multi-window creation inside this single warm GPUI process.
            let ev_windows = windows.clone();
            let ev_tray = tray_guard.clone();
            let ev_tx = app_ev_tx.clone();
            let ev_force_quit = force_quit.clone();
            let ev_keep_bg = keep_in_background.clone();
            let ev_extra_theme_watcher = extra_theme_watcher.clone();
            let ev_last_config_stamps = last_config_stamps.clone();
            cx.spawn(async move |cx| {
                while let Some(event) = app_ev_rx.next().await {
                    cx.update(|cx| {
                        // Drop any closed window handles before routing events.
                        let live_windows = cx.windows();
                        ev_windows
                            .borrow_mut()
                            .retain(|w| live_windows.contains(&w.handle));

                        match event {
                            AppEvent::ConfigFileChanged
                            | AppEvent::Command(AppCommand::ReloadConfigFromDisk) => {
                                let manual = matches!(
                                    event,
                                    AppEvent::Command(AppCommand::ReloadConfigFromDisk)
                                );
                                let cfg_path = AppSettings::config_path();
                                let cur_cfg_stamp = read_file_stamp(&cfg_path);
                                if !manual {
                                    let prev = ev_last_config_stamps.borrow();
                                    let theme_unchanged = match &prev.1 {
                                        Some((p, stamp)) => read_file_stamp(p) == *stamp,
                                        None => true,
                                    };
                                    // Skip directory notifications caused by unrelated files
                                    // such as `session.json` or temp files in `~/.cache/wal/`.
                                    if cur_cfg_stamp == prev.0 && theme_unchanged {
                                        return;
                                    }
                                }

                                let loaded = AppSettings::load_with_diagnostics();
                                *ev_last_config_stamps.borrow_mut() = (
                                    cur_cfg_stamp,
                                    loaded
                                        .resolved_theme_path
                                        .as_ref()
                                        .map(|p| (p.clone(), read_file_stamp(p))),
                                );
                                let sys_dark = system_prefers_dark_mode();
                                // Keep external `theme_file` parent directory watched if changed.
                                let cfg_dir = AppSettings::config_dir();
                                let themes_dir = AppSettings::themes_dir();
                                if let Some(ref theme_path) = loaded.resolved_theme_path
                                    && let Some(parent) = theme_path.parent()
                                    && parent != cfg_dir
                                    && (!themes_dir_watched || parent != themes_dir)
                                    && parent.is_dir()
                                {
                                    let needs_new = ev_extra_theme_watcher
                                        .borrow()
                                        .as_ref()
                                        .is_none_or(|(p, _)| p != parent);
                                    if needs_new {
                                        let ext_tx = ev_tx.clone();
                                        if let Ok(w) =
                                            DirectoryWatcher::start(parent.to_path_buf(), move |_| {
                                                let _ = ext_tx
                                                    .unbounded_send(AppEvent::ConfigFileChanged);
                                            })
                                        {
                                            *ev_extra_theme_watcher.borrow_mut() =
                                                Some((parent.to_path_buf(), w));
                                        }
                                    }
                                }

                                let is_config_syntax_err = loaded
                                    .error
                                    .as_deref()
                                    .is_some_and(|e| e.starts_with("config.toml:"));
                                if !is_config_syntax_err {
                                    let p = theme::resolve_palette_with_overrides(
                                        &loaded.settings,
                                        &loaded.effective_colors,
                                        loaded.theme_mode_override,
                                        sys_dark,
                                    );
                                    theme::apply_theme(p, &loaded.settings, cx);
                                    apply_workspace_keybindings(&loaded.settings, cx);
                                    i18n::apply_language_setting(&loaded.settings.language);
                                }
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let loaded_clone = loaded.clone();
                                    let _ = handle.update(cx, |_, window, cx| {
                                        if !is_config_syntax_err {
                                            window.set_rem_size(px(theme::effective_rem_size(
                                                &loaded_clone.settings,
                                            )));
                                        }
                                        ws.update(cx, |ws, cx| {
                                            ws.apply_reloaded_config(loaded_clone, window, cx);
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncUiScale(scale_pct)) => {
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let _ = handle.update(cx, |_, window, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.ui_scale_pct = scale_pct;
                                            let p = ws.palette();
                                            theme::apply_theme(p, &ws.settings, cx);
                                            window.set_rem_size(px(theme::effective_rem_size(
                                                &ws.settings,
                                            )));
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncGridItemSize(tile_px)) => {
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let _ = handle.update(cx, |_, _, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.grid_item_size = tile_px;
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncAnimations(mode)) => {
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let _ = handle.update(cx, |_, _, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.animations = mode;
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncFileListScrollbar(visible)) => {
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let _ = handle.update(cx, |_, _, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.show_file_list_scrollbar = visible;
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncRememberFolderSort(enabled)) => {
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let _ = handle.update(cx, |_, _, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.remember_folder_sort = enabled;
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncLanguage(language)) => {
                                i18n::apply_language_setting(&language);
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let lang = language.clone();
                                    let _ = handle.update(cx, |_, _, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.language = lang;
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncKeybindings(keybindings)) => {
                                let tmp = AppSettings {
                                    keybindings: keybindings.clone(),
                                    ..AppSettings::default()
                                };
                                apply_workspace_keybindings(&tmp, cx);
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let kb = keybindings.clone();
                                    let _ = handle.update(cx, |_, _, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.settings.keybindings = kb;
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::SyncTrayEnabled(enabled)) => {
                                ev_keep_bg.store(enabled, Ordering::Release);
                                if enabled {
                                    spawn_tray_if_needed(&ev_tray, &ev_tx);
                                } else {
                                    *ev_tray.borrow_mut() = None;
                                }
                            }
                            AppEvent::Command(AppCommand::SyncAppearance {
                                theme,
                                accent,
                                backdrop,
                                backdrop_opacity,
                            }) => {
                                let targets: Vec<(AnyWindowHandle, Entity<Workspace>)> = ev_windows
                                    .borrow()
                                    .iter()
                                    .map(|w| (w.handle, w.workspace.clone()))
                                    .collect();
                                for (handle, ws) in targets {
                                    let _ = handle.update(cx, |_, window, cx| {
                                        ws.update(cx, |ws, cx| {
                                            ws.sync_appearance_from_sibling(
                                                theme,
                                                accent,
                                                backdrop,
                                                backdrop_opacity,
                                                window,
                                                cx,
                                            );
                                        });
                                    });
                                }
                            }
                            AppEvent::Command(AppCommand::ForceQuit)
                            | AppEvent::Tray(TrayCommand::Quit) => {
                                ev_force_quit.store(true, Ordering::Release);
                                let first = ev_windows
                                    .borrow()
                                    .first()
                                    .map(|w| (w.handle, w.workspace.clone()));
                                if let Some((handle, ws)) = first {
                                    let _ = handle.update(cx, |_, window, cx| {
                                        ws.update(cx, |ws, _| ws.save_session(Some(window)));
                                    });
                                }
                                *ev_tray.borrow_mut() = None;
                                cx.quit();
                            }
                            AppEvent::Tray(TrayCommand::ShowOrFocus) => {
                                let hidden = ev_windows
                                    .borrow()
                                    .iter()
                                    .find(|w| !is_window_visible_hwnd(w.hwnd))
                                    .map(|w| (w.handle, w.workspace.clone(), w.hwnd, w.was_maximized.get()));
                                if let Some((handle, ws, hwnd, was_max)) = hidden {
                                    let _ = wake_managed_window(handle, ws, hwnd, was_max, None, cx);
                                } else if let Some((handle, hwnd, was_max)) = ev_windows
                                    .borrow()
                                    .last()
                                    .map(|w| (w.handle, w.hwnd, w.was_maximized.get()))
                                {
                                    let _ = handle.update(cx, |_, window, _| {
                                        window.activate_window();
                                        show_and_focus_window_hwnd(hwnd, was_max);
                                    });
                                } else {
                                    let loaded = AppSettings::load_with_diagnostics();
                                    let saved = AppSession::load();
                                    let geom = saved.as_ref().and_then(|s| s.window);
                                    let session = if loaded.settings.restore_tabs_on_startup {
                                        saved
                                    } else {
                                        None
                                    };
                                    open_workspace_window(
                                        loaded,
                                        system_prefers_dark_mode(),
                                        LaunchIntent::OpenDefault,
                                        session,
                                        geom,
                                        false,
                                        0.0,
                                        ev_windows.clone(),
                                        ev_tray.clone(),
                                        ev_force_quit.clone(),
                                        ev_keep_bg.clone(),
                                        cx,
                                    );
                                }
                            }
                            AppEvent::Tray(TrayCommand::NewWindow) => {
                                let (hidden, visible_count) = {
                                    let list = ev_windows.borrow();
                                    let hidden = list
                                        .iter()
                                        .find(|w| !is_window_visible_hwnd(w.hwnd))
                                        .map(|w| {
                                            (
                                                w.handle,
                                                w.workspace.clone(),
                                                w.hwnd,
                                                w.was_maximized.get(),
                                            )
                                        });
                                    let vis = list
                                        .iter()
                                        .filter(|w| is_window_visible_hwnd(w.hwnd))
                                        .count();
                                    (hidden, vis)
                                };
                                if visible_count == 0
                                    && let Some((handle, ws, hwnd, was_max)) = hidden
                                {
                                    let _ = wake_managed_window(handle, ws, hwnd, was_max, None, cx);
                                } else {
                                    let loaded = AppSettings::load_with_diagnostics();
                                    let offset = (visible_count as f32).min(6.0) * 28.0;
                                    let geom = latest_window_geometry(&ev_windows, cx);
                                    open_workspace_window(
                                        loaded,
                                        system_prefers_dark_mode(),
                                        LaunchIntent::OpenDefault,
                                        None,
                                        geom,
                                        false,
                                        offset,
                                        ev_windows.clone(),
                                        ev_tray.clone(),
                                        ev_force_quit.clone(),
                                        ev_keep_bg.clone(),
                                        cx,
                                    );
                                }
                            }
                            AppEvent::ExternalIntent(intent) => {
                                if matches!(intent, LaunchIntent::StartBackground) {
                                    return;
                                }
                                let (hidden, visible_count) = {
                                    let list = ev_windows.borrow();
                                    let hidden = list
                                        .iter()
                                        .find(|w| !is_window_visible_hwnd(w.hwnd))
                                        .map(|w| {
                                            (
                                                w.handle,
                                                w.workspace.clone(),
                                                w.hwnd,
                                                w.was_maximized.get(),
                                            )
                                        });
                                    let vis = list
                                        .iter()
                                        .filter(|w| is_window_visible_hwnd(w.hwnd))
                                        .count();
                                    (hidden, vis)
                                };

                                // Fast path #1: wake an existing pre-warmed hidden window (~15 ms).
                                if let Some((handle, ws, hwnd, was_max)) = hidden
                                    && (visible_count == 0
                                        || matches!(intent, LaunchIntent::OpenNewWindow { .. }))
                                    && wake_managed_window(
                                        handle,
                                        ws,
                                        hwnd,
                                        was_max,
                                        Some(intent.clone()),
                                        cx,
                                    )
                                {
                                    return;
                                }

                                // Fast path #2: open an additional window inside this same warm
                                // GPUI process (~30 ms, sharing DX12 GPU & DirectWrite fonts).
                                if matches!(intent, LaunchIntent::OpenNewWindow { .. }) {
                                    let loaded = AppSettings::load_with_diagnostics();
                                    let offset = (visible_count as f32).min(6.0) * 28.0;
                                    let geom = latest_window_geometry(&ev_windows, cx);
                                    open_workspace_window(
                                        loaded,
                                        system_prefers_dark_mode(),
                                        intent,
                                        None,
                                        geom,
                                        false,
                                        offset,
                                        ev_windows.clone(),
                                        ev_tray.clone(),
                                        ev_force_quit.clone(),
                                        ev_keep_bg.clone(),
                                        cx,
                                    );
                                    return;
                                }

                                // Fast path #3: forward into the active visible window as a tab/navigation.
                                let target = ev_windows
                                    .borrow()
                                    .iter()
                                    .rev()
                                    .find(|w| is_window_visible_hwnd(w.hwnd))
                                    .map(|w| (w.handle, w.workspace.clone(), w.hwnd, w.was_maximized.get()));
                                if let Some((handle, ws, hwnd, was_max)) = target {
                                    let _ = handle.update(cx, |_, window, cx| {
                                        window.activate_window();
                                        show_and_focus_window_hwnd(hwnd, was_max);
                                        ws.update(cx, |ws, cx| {
                                            ws.handle_external_intent(intent, window, cx);
                                        });
                                    });
                                } else {
                                    let loaded = AppSettings::load_with_diagnostics();
                                    let saved = AppSession::load();
                                    let geom = saved.as_ref().and_then(|s| s.window);
                                    let session = if loaded.settings.restore_tabs_on_startup {
                                        saved
                                    } else {
                                        None
                                    };
                                    open_workspace_window(
                                        loaded,
                                        system_prefers_dark_mode(),
                                        intent,
                                        session,
                                        geom,
                                        false,
                                        0.0,
                                        ev_windows.clone(),
                                        ev_tray.clone(),
                                        ev_force_quit.clone(),
                                        ev_keep_bg.clone(),
                                        cx,
                                    );
                                }
                            }
                        }
                    });
                }
            })
            .detach();
        });
}

#[cfg(test)]
mod tests {
    use super::extract_shell_folder_open_arg;

    #[test]
    fn extracts_only_plain_single_shell_folder_open_arg() {
        assert_eq!(
            extract_shell_folder_open_arg(&[r"C:\Users\Demo\Downloads\Work".to_string()]),
            Some(r"C:\Users\Demo\Downloads\Work")
        );
        assert_eq!(extract_shell_folder_open_arg(&[]), None);
        assert_eq!(
            extract_shell_folder_open_arg(&["--new-window".to_string()]),
            None
        );
        assert_eq!(
            extract_shell_folder_open_arg(&[
                "--new-window".to_string(),
                r"C:\Users\Demo\Downloads".to_string(),
            ]),
            None
        );
        assert_eq!(
            extract_shell_folder_open_arg(&[r"/select,C:\Users\Demo\file.txt".to_string()]),
            None
        );
    }
}
