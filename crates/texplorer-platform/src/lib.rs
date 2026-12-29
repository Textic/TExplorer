//! Platform abstraction and native Windows integration for T Explorer.

pub mod backdrop;
pub mod clipboard;
pub mod com_shell;
pub mod credentials;
pub mod default_explorer;
pub mod dialogs;
pub mod elevated_fs;
pub mod elevation;
pub mod launch;
pub mod linux_desktop;
pub mod locks;
pub mod network_share;
pub mod ole_drag;
pub mod ole_drop;
pub mod pdf_render;
pub mod scripts;
pub mod single_instance;
pub mod theme_detect;
pub mod trash_bin;
pub mod tray;
pub mod video_player;
pub mod volumes;
pub mod watcher;
pub mod win_e_hook;

pub use backdrop::{apply_window_backdrop, supports_native_mica};
pub use clipboard::{ClipboardFiles, get_clipboard_files, set_clipboard_files};
pub use com_shell::{
    RawBgraImage, ShellWorker, SystemIconRequest, cursor_screen_pos, watch_file_associations,
};
pub use credentials::{delete_network_password, load_network_password, save_network_password};
pub use default_explorer::{
    DefaultExplorerStatus, delegate_to_windows_explorer, enable_default_explorer,
    is_startup_prewarm_enabled, query_default_explorer_status, restore_windows_explorer,
    set_startup_prewarm, set_win_e_interception, should_delegate_to_windows_explorer,
    try_navigate_foreground_windows_explorer,
};
pub use dialogs::{pick_files_dialog, pick_folder_dialog};
pub use elevated_fs::{
    ElevatedOpError, elevated_delete_paths, elevated_new_item, elevated_rename_item,
    elevated_transfer_paths, is_access_denied_message,
};
pub use elevation::is_elevated;
pub use launch::{
    create_hardlink, create_symlink, delete_permanently, delete_permanently_batch,
    launch_executable_elevated, move_to_trash, open_in_editor, open_item, open_terminal_here,
    open_with_dialog, reveal_in_windows_explorer, run_script_file, show_properties_dialog,
    spawn_as_desktop_user, wait_for_process_exit,
};
pub use linux_desktop::{
    DesktopAppEntry, launch_with_desktop_app, list_gtk_bookmarks, list_open_with_apps,
    set_linux_icon_theme,
};
pub use locks::{FileLockStatus, LockingProcess, inspect_file_lock};
pub use network_share::{
    connect_smb_share, disconnect_smb_share, list_connected_smb_shares, resolve_smb_local_path,
};
pub use ole_drag::{NativeDragOutcome, start_native_file_drag};
pub use ole_drop::{NativeDropEvent, install_native_drop_target};
pub use pdf_render::{
    RenderedPdfPage, fit_pdf_dimensions, render_pdf_page_from_bytes, render_pdf_page_from_path,
};
pub use scripts::{discover_directory_scripts, run_custom_script};
pub use single_instance::{
    FilePickerOptions, LaunchIntent, SingleInstanceGuard, is_app_instance_running, parse_cli_args,
    start_single_instance_server, try_forward_to_running_instance,
};
pub use theme_detect::system_prefers_dark_mode;
pub use trash_bin::{
    TrashEntry, TrashedItem, empty_trash, list_trash_items, move_to_trash_tracked,
    purge_trash_items, restore_all_trash_items, restore_trash_items,
};
pub use tray::{TrayCommand, TrayIconGuard, start_system_tray};
pub use video_player::{
    VideoFrameSnapshot, VideoNotify, VideoPlaybackStatus, VideoPlayerHandle, VideoStartOptions,
    fit_video_dimensions, spawn_video_player,
};
pub use volumes::{
    EjectOutcome, FormatVolumeOutcome, LockedLuksVolume, available_format_tool, eject_volume,
    format_volume, list_known_folders, list_locked_luks_volumes, list_volumes, list_wsl_distros,
    path_is_within_volume, supports_volume_format, unlock_and_mount_luks,
};
pub use watcher::{DirectoryWatcher, WatchEvent};
pub use win_e_hook::{
    bring_current_process_window_to_front, ensure_win_e_daemon_running, hide_window_hwnd,
    is_win_e_daemon_running, is_window_maximized_hwnd, is_window_visible_hwnd, run_win_e_daemon,
    show_and_focus_window_hwnd, start_win_e_daemon, stop_win_e_daemon,
};
