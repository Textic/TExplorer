use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt as _;
use gpui_kit::{
    Bounds, ClipboardItem, Context, DragMoveEvent, Entity, FocusHandle, Focusable, Global,
    KeyDownEvent, Keystroke, KeystrokeEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, NavigationDirection, Pixels, Point, RenderImage, ScrollEvent, ScrollHandle,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, WindowBounds,
    base::PresencePhase,
    component::{
        Sizable as _, Size, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        resizable::{ResizableState, h_resizable, resizable_panel},
        v_flex,
    },
    div, prelude::*, px,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use texplorer_core::{
    AccentPreset, AnimationMode, AppSession, AppSettings, ColorOverrides, ConfigLoadResult,
    CustomScript, DetailsDisplayRow, DriveKind, FileEntry, FileKind, FolderSortStore, GroupBy, IconStyle,
    KnownFolder, KnownFolderKind, Location, NetworkConnection, NetworkProtocol, PaneSide,
    ParsedNetworkUri, QuickAccessItem, SavedPaneState, SavedTabState, SearchScope, ShortcutAction,
    ShortcutPreset, SidebarSection, SizeUnit, DateFormat, SortColumn, SortSpec, SshAuthMode, TabModel,
    ThemePreset, ViewMode, VolumeInfo, WindowBackdrop, WindowGeometry, format_shortcut_display,
    join_remote_path, location_sort_key, normalize_live_keystroke, normalize_remote_path,
    normalize_smb_share_path, parse_network_uri, smb_path_matches_share, smb_server_host,
    smb_share_root, sort_entries,
};
use texplorer_disk::{
    DiskScanEvent, DiskScanTarget, DiskSortColumn, NodeId, spawn_disk_scan,
};
use texplorer_mft::{
    IndexServiceInstallState, IndexServiceStatus, install_service_elevated,
    query_live_service_status, query_service_install_state, rebuild_index_via_service,
    start_service_elevated, uninstall_service_elevated,
};
use texplorer_net::{
    ActiveP2pShare, IncomingP2pOffer, NearbyPeer, P2pDirection, P2pEvent, P2pService,
    RemoteClientPool, RemoteCredentials, decode_ticket, detect_default_ssh_key,
};
use texplorer_ops::{
    BulkRenameSpec, ConflictDecision, ConflictPrompt, ConflictResolution, RenameCasing,
    TransferControl, TransferEvent, TransferKind, TransferSnapshot, TransferStatus, UndoAction,
    UndoHistory, execute_bulk_rename, preview_bulk_rename, spawn_transfer_job,
    unique_keep_both_path,
};
use texplorer_platform::{
    DefaultExplorerStatus, DesktopAppEntry, DirectoryWatcher, EjectOutcome, FileLockStatus,
    FilePickerOptions, FormatVolumeOutcome, LaunchIntent, LockedLuksVolume, NativeDragOutcome,
    NativeDropEvent, ShellWorker, TrashEntry, TrashedItem, VideoNotify, VideoPlayerHandle,
    VideoStartOptions, bring_current_process_window_to_front, connect_smb_share, create_hardlink,
    create_symlink, cursor_screen_pos, resolve_smb_local_path, delete_network_password,
    delete_permanently_batch, disconnect_smb_share, discover_directory_scripts, eject_volume,
    elevated_new_item, elevated_rename_item, empty_trash, enable_default_explorer, format_volume,
    get_clipboard_files, inspect_file_lock, install_native_drop_target, is_access_denied_message,
    is_elevated, is_startup_prewarm_enabled, launch_with_desktop_app, list_connected_smb_shares,
    list_gtk_bookmarks, list_known_folders, list_locked_luks_volumes, list_open_with_apps,
    list_trash_items, list_volumes, list_wsl_distros, load_network_password, move_to_trash_tracked,
    open_in_editor, open_item, open_terminal_here, path_is_within_volume, pick_files_dialog,
    pick_folder_dialog, purge_trash_items, query_default_explorer_status, restore_all_trash_items,
    restore_trash_items, restore_windows_explorer, reveal_in_windows_explorer, run_custom_script,
    run_script_file, save_network_password, set_clipboard_files, set_linux_icon_theme,
    set_startup_prewarm, set_win_e_interception, spawn_as_desktop_user, spawn_video_player,
    start_native_file_drag, system_prefers_dark_mode, unlock_and_mount_luks,
    watch_file_associations,
};
use texplorer_vfs::archive::{
    compress_to_zip, extract_archive_all, extract_archive_entries, is_archive_password_error,
    is_supported_archive, set_archive_password, strip_archive_password_prefix,
};
use texplorer_vfs::folder_size::resolve_folder_sizes;
use texplorer_vfs::hash::{FileHashes, compute_file_hashes};
use texplorer_vfs::search::{SearchOutcome, execute_search};
use uuid::Uuid;

use crate::i18n;
use crate::preview::{
    PDF_PREVIEW_MAX_DIM, PreviewPayload, SystemIconCache, SystemIconKey, ThumbnailCache,
    ThumbnailKey, decode_pdf_page_from_bytes, decode_pdf_page_from_path,
    load_archive_entry_preview_blocking, load_preview_blocking, preview_from_remote_bytes,
    raw_bgra_to_render_image, resolve_system_icon_target,
};
use crate::theme::{
    Palette, RADIUS_ROW, apply_backdrop_to_window, apply_theme, crisp_resize_handle_appearance,
    effective_rem_size, resolve_palette_with_overrides, solid,
};
use crate::ui::bulk_rename::{BulkRenameState, render_bulk_rename_modal};
use crate::ui::command_palette::{
    CommandPaletteState, execute_palette_command, filtered_palette_items,
    render_command_palette_modal,
};
use crate::ui::context_menu::{ContextMenuState, ContextMenuTarget, render_context_menu};
use crate::ui::disk_analyzer::{
    DiskAnalyzerState, DiskAnalyzerTab, DiskTrashConfirm, is_deletable_disk_path,
};
use crate::ui::global_search::{GlobalSearchState, render_global_search_modal};
use crate::ui::header::render_header;
use crate::ui::inspector::{HashInspectState, render_inspector};
use crate::ui::modals::{
    ActiveModal, ArchivePasswordRetry, SettingsCategory, ShortcutsSubTab, TextPromptKind,
    render_active_modal,
};
use crate::ui::motion::{
    animate_slide_up_fade, animate_spring_bottom, resolve_mode, sample_panel_presence,
};
use crate::ui::network::{
    ActiveP2pTransferUi, NetworkConnectModalState, P2pModalState, P2pModalTab, render_p2p_overlays,
};
use crate::ui::pane::render_pane;
use crate::ui::quicklook::render_quicklook_modal;
use crate::ui::sidebar::render_sidebar;
use crate::ui::transfers::{render_conflict_modal, render_transfer_drawer};
use crate::ui::views::{
    DETAILS_DRAG_MIN_NAME_PX, DraggedArchiveEntries, DraggedEntries, FILE_LIST_SCROLLBAR_STRIP_PX,
    LIST_MARQUEE_GUTTER_PX, compute_details_column_layout,
};
use crate::updater::{
    self, REPO_URL, StagedUpdate, UpdateInfo, UpdateState, open_url_in_browser,
    spawn_detached_updater,
};

gpui_kit::actions!(
    texplorer,
    [
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        ToggleSplitPane,
        SwitchActivePane,
        FocusAddressBar,
        GoBack,
        GoForward,
        GoUp,
        RefreshPane,
        FocusFilter,
        OpenGlobalSearch,
        OpenCommandPalette,
        OpenBulkRename,
        OpenInEditor,
        ToggleSidebar,
        ToggleInspector,
        ToggleQuickLook,
        ToggleHiddenFiles,
        SelectAllItems,
        CopySelected,
        CutSelected,
        PasteItems,
        CopyToOppositePane,
        MoveToOppositePane,
        UndoActionCmd,
        RedoActionCmd,
        CreateNewFolder,
        RenameSelected,
        DeleteToTrash,
        DeletePermanent,
        OpenSettings,
        CancelOrDismiss,
        Quit,
    ]
);

static TOKIO_RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static SHARED_P2P_SERVICE: OnceLock<P2pService> = OnceLock::new();

fn tokio_runtime() -> &'static tokio::runtime::Runtime {
    TOKIO_RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("failed to initialize Tokio runtime")
    })
}

/// Process-wide lifecycle commands sent from any `Workspace` window to `main.rs`.
#[derive(Debug, Clone)]
pub enum AppCommand {
    /// Dynamically enables or disables the System Tray icon when the Instant Launch toggle changes.
    SyncTrayEnabled(bool),
    /// Synchronizes theme, accent, and window backdrop across all live windows in this process.
    SyncAppearance {
        theme: ThemePreset,
        accent: AccentPreset,
        backdrop: WindowBackdrop,
        backdrop_opacity: u8,
    },
    /// Synchronizes UI scale percentage across all open windows.
    SyncUiScale(u16),
    /// Synchronizes Grid tile size across all open windows.
    SyncGridItemSize(u16),
    /// Synchronizes UI animation mode across all open windows.
    SyncAnimations(AnimationMode),
    /// Synchronizes draggable file list scrollbar visibility across all open windows.
    SyncFileListScrollbar(bool),
    /// Synchronizes per-folder sorting preference across all open windows.
    SyncRememberFolderSort(bool),
    /// Synchronizes active UI language across all open windows.
    SyncLanguage(String),
    /// Synchronizes custom keyboard shortcuts across all open windows.
    SyncKeybindings(BTreeMap<String, Vec<String>>),
    /// Triggers a full reload of `config.toml` + `theme_file` across all open windows.
    ReloadConfigFromDisk,
    /// Forces a clean exit (bypassing hide-to-tray on `on_window_should_close`).
    ForceQuit,
}

/// Shared process-level control state stored as a GPUI `Global`.
pub struct AppCommandBus {
    pub tx: UnboundedSender<AppCommand>,
    pub force_quit: Arc<AtomicBool>,
    pub keep_in_background: Arc<AtomicBool>,
}

impl Global for AppCommandBus {}

/// Background events sent from worker tasks onto the GPUI UI thread.
enum BgEvent {
    StartupFastDataReady {
        known_folders: Vec<KnownFolder>,
        wsl_distros: Vec<(String, PathBuf)>,
        gtk_bookmarks: Vec<(String, PathBuf)>,
        discovered_scripts: Vec<CustomScript>,
        default_explorer_status: DefaultExplorerStatus,
        service_install_state: IndexServiceInstallState,
        startup_prewarm_enabled: bool,
    },
    StartupVolumesReady(Vec<VolumeInfo>, Vec<LockedLuksVolume>),
    OpenWithAppsLoaded {
        path: PathBuf,
        apps: Vec<DesktopAppEntry>,
    },
    LuksUnlockFinished {
        device: String,
        result: Result<Option<PathBuf>, String>,
    },
    VolumeEjectFinished {
        label: String,
        result: Result<EjectOutcome, String>,
    },
    VolumeFormatFinished {
        label: String,
        result: Result<FormatVolumeOutcome, String>,
    },
    TrashLoaded(Result<Vec<TrashEntry>, String>),
    TrashActionDone {
        result: Result<String, String>,
    },
    InitDeferredP2p,
    DirectoryLoaded {
        tab_id: Uuid,
        side: PaneSide,
        generation: u64,
        sort: SortSpec,
        result: Result<Vec<FileEntry>, String>,
    },
    DirectoryChanged {
        tab_id: Uuid,
        side: PaneSide,
        directory: PathBuf,
    },
    WatcherReady {
        tab_id: Uuid,
        side: PaneSide,
        generation: u64,
        watcher: DirectoryWatcher,
    },
    UpdateCheckFinished {
        manual: bool,
        result: Result<Option<UpdateInfo>, String>,
    },
    UpdateDownloadProgress {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    UpdateDownloadFinished {
        info: UpdateInfo,
        result: Result<StagedUpdate, String>,
    },
    UpdateInstallFinished {
        result: Result<(), String>,
    },
    ThumbnailReady {
        generation: u64,
        key: ThumbnailKey,
        image: Option<Arc<RenderImage>>,
    },
    SystemIconReady {
        generation: u64,
        key: SystemIconKey,
        image: Option<Arc<RenderImage>>,
    },
    FileAssociationsChanged,
    PreviewReady {
        generation: u64,
        location: Location,
        payload: PreviewPayload,
    },
    PdfPageReady {
        generation: u64,
        location: Location,
        page_index: u32,
        result: Result<PreviewPayload, String>,
    },
    VideoNotify {
        generation: u64,
        notify: VideoNotify,
    },
    HashesReady {
        generation: u64,
        path: PathBuf,
        result: Result<FileHashes, String>,
    },
    LockChecked {
        generation: u64,
        path: PathBuf,
        status: FileLockStatus,
    },
    ArchiveOpFinished {
        result: Result<(String, PathBuf), String>,
        retry_extract: Option<(PathBuf, Vec<String>, PathBuf)>,
    },
    Transfer(TransferEvent),
    NativeShellMenuDone(Result<(), String>),
    ShellOpFinished {
        result: Result<Option<String>, String>,
        refresh_side: Option<PaneSide>,
    },
    ElevatedTextOpFinished {
        side: PaneSide,
        result: Result<(PathBuf, UndoAction), String>,
    },
    DismissToast(u64),
    FolderSizesReady {
        tab_id: Uuid,
        side: PaneSide,
        generation: u64,
        sizes: Vec<(PathBuf, u64)>,
    },
    GlobalSearchReady {
        generation: u64,
        outcome: Result<SearchOutcome, String>,
    },
    ServiceStatusReady {
        install_state: IndexServiceInstallState,
        live_status: Option<IndexServiceStatus>,
    },
    ServiceActionFinished {
        result: Result<String, String>,
        install_state: IndexServiceInstallState,
        live_status: Option<IndexServiceStatus>,
    },
    NetworkTestFinished {
        result: Result<String, String>,
    },
    SmbSessionsProbed(Vec<String>),
    AutoConnectReady {
        conn_id: Uuid,
        smb_host: Option<String>,
    },
    SmbConnectFinished {
        conn_id: Option<Uuid>,
        unc: String,
        tab_id: Uuid,
        side: PaneSide,
        generation: u64,
        sort: SortSpec,
        result: Result<(String, Vec<FileEntry>), String>,
    },
    RemoteOpFinished {
        result: Result<Option<String>, String>,
        refresh_side: Option<PaneSide>,
    },
    RemoteFileOpened {
        result: Result<PathBuf, String>,
    },
    P2pShareCreated {
        result: Result<ActiveP2pShare, String>,
    },
    P2pPickedSendPaths(Result<Vec<PathBuf>, String>),
    P2pPickedDestDir(Result<Option<PathBuf>, String>),
    NetworkPickedKeyPath(Result<Vec<PathBuf>, String>),
    DiskScan {
        generation: u64,
        event: DiskScanEvent,
    },
    DiskPickedFolder(Result<Option<PathBuf>, String>),
    DiskTrashFinished {
        node_id: NodeId,
        path: PathBuf,
        name: String,
        permanent: bool,
        result: Result<Vec<TrashedItem>, String>,
    },
    TrashDeleteFinished {
        side: PaneSide,
        count: usize,
        result: Result<Vec<TrashedItem>, String>,
    },
    UndoRedoFinished {
        is_undo: bool,
        action: UndoAction,
        result: Result<Option<UndoAction>, String>,
    },
    P2p(P2pEvent),
    NativeDrop(NativeDropEvent),
}

#[derive(Clone, Copy)]
enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone)]
struct ToastBanner {
    message: SharedString,
    kind: ToastKind,
    id: u64,
}

/// Live video playback session active inside the QuickLook modal.
pub struct VideoPlaybackState {
    pub generation: u64,
    pub path: PathBuf,
    pub handle: VideoPlayerHandle,
    pub frame: Option<Arc<RenderImage>>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub playing: bool,
    pub muted: bool,
    pub volume: u8,
    pub native_width: u32,
    pub native_height: u32,
    pub ready: bool,
    pub error: Option<String>,
    pub scrubbing: bool,
    pub dragging_volume: bool,
    pub seek_bar_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub volume_bar_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Active or recently finished background transfer job tracked by the UI drawer.
pub struct TransferJobState {
    pub snapshot: TransferSnapshot,
    pub control: Arc<TransferControl>,
    pub sources: Vec<PathBuf>,
    pub cleanup_stage_dir: Option<PathBuf>,
}

/// UI-bound state for a single explorer pane.
pub struct PaneUiState {
    pub scroll_handle: UniformListScrollHandle,
    pub crumb_scroll: ScrollHandle,
    pub crumb_pin_end: Cell<bool>,
    pub crumb_last_path: RefCell<String>,
    pub address_input: Entity<InputState>,
    pub filter_input: Entity<InputState>,
    pub editing_address: bool,
    watcher: Option<DirectoryWatcher>,
    _subs: Vec<Subscription>,
}

/// Combined domain model and GPUI controls for one top-level tab.
pub struct TabUiState {
    pub model: TabModel,
    pub left_ui: PaneUiState,
    pub right_ui: Option<PaneUiState>,
}

impl TabUiState {
    pub fn pane_ui(&self, side: PaneSide) -> &PaneUiState {
        match side {
            PaneSide::Left => &self.left_ui,
            PaneSide::Right => self.right_ui.as_ref().unwrap_or(&self.left_ui),
        }
    }

    pub fn pane_ui_mut(&mut self, side: PaneSide) -> &mut PaneUiState {
        match side {
            PaneSide::Left => &mut self.left_ui,
            PaneSide::Right => self.right_ui.as_mut().unwrap_or(&mut self.left_ui),
        }
    }
}

/// Active column whose right-edge divider is being drag-resized in Details view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnDivider {
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Debug, Clone)]
pub struct ColumnResizeState {
    pub side: PaneSide,
    pub divider: ColumnDivider,
    pub start_x: f32,
    pub pane_avail_cols: f32,
    pub start_name: f32,
    pub start_modified: f32,
    pub start_type: f32,
    pub start_size: f32,
    pub show_modified: bool,
    pub show_type: bool,
    pub show_size: bool,
    pub moved: bool,
}

/// Live rubber-band / marquee drag selection state (click empty pane space + drag).
#[derive(Debug, Clone)]
pub struct MarqueeSelection {
    pub tab_id: Uuid,
    pub side: PaneSide,
    pub origin_x: f32,
    pub origin_y: f32,
    pub origin_content_y: f32,
    pub current_x: f32,
    pub current_y: f32,
    pub active: bool,
    pub additive: bool,
    pub initial_selection: Vec<usize>,
}

/// Tracks the last single-clicked target so rapid clicks after opening or navigating into a folder
/// (where GPUI reports `click_count >= 3` at the same screen coordinates within Windows' double-click
/// interval) never activate a newly revealed item on its first click, while still allowing fast
/// consecutive double-clicks through nested folders without pausing.
#[derive(Debug, Clone)]
struct DoubleClickGuard<T> {
    armed: Option<T>,
}

impl<T> Default for DoubleClickGuard<T> {
    fn default() -> Self {
        Self { armed: None }
    }
}

impl<T: PartialEq> DoubleClickGuard<T> {
    fn reset(&mut self) {
        self.armed = None;
    }

    fn register_click(
        &mut self,
        target: T,
        click_count: usize,
        has_selection_modifiers: bool,
    ) -> bool {
        if has_selection_modifiers {
            self.armed = None;
            return false;
        }
        if click_count >= 2 && self.armed.as_ref() == Some(&target) {
            self.armed = None;
            true
        } else {
            self.armed = Some(target);
            false
        }
    }
}

/// Active state when T Explorer is launched as an external Open/Save File Picker dialog.
pub struct FilePickerState {
    pub options: FilePickerOptions,
    pub save_input: Option<Entity<InputState>>,
    _subs: Vec<Subscription>,
}

/// Root GPUI view coordinating tabs, dual-pane splits, transfers, preview/QuickLook, and OS shell.
pub struct Workspace {
    focus_handle: FocusHandle,
    pub settings: AppSettings,
    pub effective_colors: ColorOverrides,
    pub theme_mode_override: Option<bool>,
    pub active_theme_name: Option<String>,
    pub config_error: Option<String>,
    pub system_is_dark: bool,
    pub volumes: Vec<VolumeInfo>,
    pub locked_luks_volumes: Vec<LockedLuksVolume>,
    pub file_picker: Option<FilePickerState>,
    pub known_folders: Vec<KnownFolder>,
    pub wsl_distros: Vec<(String, PathBuf)>,
    pub gtk_bookmarks: Vec<(String, PathBuf)>,
    pub discovered_scripts: Vec<CustomScript>,
    pub trash_items: Vec<TrashEntry>,
    pub trash_loading: bool,
    pub trash_error: Option<String>,
    pub default_explorer_status: DefaultExplorerStatus,
    pub service_install_state: IndexServiceInstallState,
    pub service_live_status: Option<IndexServiceStatus>,
    pub service_busy: bool,
    pub update_state: UpdateState,
    pub folder_sorts: FolderSortStore,
    pub tabs: Vec<TabUiState>,
    pub active_tab_index: usize,
    pub context_menu: Option<ContextMenuState>,
    pub active_modal: Option<ActiveModal>,
    pub settings_category: SettingsCategory,
    pub shortcuts_tab: ShortcutsSubTab,
    pub shortcuts_filter_input: Entity<InputState>,
    pub shortcuts_filter_query: String,
    pub recording_shortcut: Option<ShortcutAction>,
    pub shortcut_notice: Option<(SharedString, bool)>,
    _shortcuts_filter_sub: Subscription,
    _shortcut_record_sub: Subscription,
    sidebar_width_px: f32,
    inspector_width_px: f32,
    sidebar_ever_toggled: bool,
    inspector_ever_toggled: bool,
    pub sidebar_sections_toggled: HashSet<SidebarSection>,
    pub sidebar_scroll_handle: ScrollHandle,
    pub backdrop_slider_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    backdrop_slider_dragging: bool,
    pub(crate) titlebar_drag_armed: bool,
    modal_subs: Vec<Subscription>,
    pub global_search: Option<GlobalSearchState>,
    global_search_subs: Vec<Subscription>,
    pub bulk_rename: Option<BulkRenameState>,
    bulk_rename_subs: Vec<Subscription>,
    pub command_palette: Option<CommandPaletteState>,
    command_palette_subs: Vec<Subscription>,
    folder_size_cache: HashMap<PathBuf, u64>,
    folder_size_cancels: HashMap<(Uuid, PaneSide), Arc<AtomicBool>>,
    fresh_disk_size_dirs: HashMap<PathBuf, Instant>,
    pub native_drop_hover_side: Option<PaneSide>,
    pub quicklook_open: bool,
    pub preview_location: Option<Location>,
    pub preview_payload: PreviewPayload,
    pub preview_generation: u64,
    pub pdf_zoom: f32,
    pdf_page_cache: HashMap<u32, (Arc<RenderImage>, u32, u32)>,
    pub video_playback: Option<VideoPlaybackState>,
    video_generation: u64,
    stale_gpu_images: Vec<Arc<RenderImage>>,
    external_ole_drag_active: bool,
    pub hash_target: Option<PathBuf>,
    pub hash_state: HashInspectState,
    hash_generation: u64,
    hash_cancel: Arc<AtomicBool>,
    pub hash_verify_input: Entity<InputState>,
    pub hash_verify_text: String,
    _hash_verify_sub: Subscription,
    _window_bounds_sub: Subscription,
    pub lock_target: Option<PathBuf>,
    pub lock_status: FileLockStatus,
    lock_generation: u64,
    pub transfers: Vec<TransferJobState>,
    pub conflict_queue: VecDeque<ConflictPrompt>,
    pub conflict_apply_to_all: bool,
    undo_history: UndoHistory,
    undo_busy: bool,
    cut_paths: HashSet<PathBuf>,
    shell_worker: ShellWorker,
    thumbnails: ThumbnailCache,
    system_icons: SystemIconCache,
    system_icon_generation: u64,
    toast: Option<ToastBanner>,
    toast_seq: u64,
    type_ahead_buf: String,
    type_ahead_at: Instant,
    last_window_geometry: Option<WindowGeometry>,
    last_window_title: String,
    pub marquee: Option<MarqueeSelection>,
    pub column_resize: Option<ColumnResizeState>,
    entry_claimed_mouse_down: bool,
    pending_collapse_selection: Option<(Uuid, PaneSide, usize)>,
    entry_double_click: DoubleClickGuard<(PaneSide, Location)>,
    disk_double_click: DoubleClickGuard<NodeId>,
    remote_pool: RemoteClientPool,
    connected_smb_ids: HashSet<Uuid>,
    session_passwords: HashMap<Uuid, String>,
    session_sudo_passwords: HashMap<Uuid, String>,
    p2p_service: Option<P2pService>,
    pub p2p_device_name: String,
    pub p2p_nearby_peers: Vec<NearbyPeer>,
    pub active_p2p_share: Option<ActiveP2pShare>,
    pub incoming_p2p_offers: Vec<IncomingP2pOffer>,
    pub active_p2p_transfers: Vec<ActiveP2pTransferUi>,
    pub disk_analyzer: DiskAnalyzerState,
    deferred_panes: HashSet<(Uuid, PaneSide)>,
    bg_tx: UnboundedSender<BgEvent>,
}

impl Workspace {
    pub fn new(
        config_load: ConfigLoadResult,
        system_is_dark: bool,
        initial_intent: LaunchIntent,
        initial_session: Option<AppSession>,
        start_hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ConfigLoadResult {
            settings,
            effective_colors,
            theme_mode_override,
            theme_name: active_theme_name,
            error: config_error,
            ..
        } = config_load;
        i18n::apply_language_setting(&settings.language);
        let folder_sorts = FolderSortStore::load();
        set_linux_icon_theme(&settings.icon_theme);
        let (bg_tx, mut bg_rx) = unbounded::<BgEvent>();

        // Offload all filesystem/registry discovery off the UI thread so the first frame paints
        // immediately (<1 ms) even when network drives or sleeping HDDs are slow to respond.
        let fast_tx = bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-startup-probe".to_string())
            .spawn(move || {
                let known_folders = list_known_folders();
                let wsl_distros = list_wsl_distros();
                let gtk_bookmarks = list_gtk_bookmarks();
                let discovered_scripts = discover_directory_scripts(&AppSettings::scripts_dir());
                let default_explorer_status = query_default_explorer_status();
                let service_install_state = query_service_install_state();
                let startup_prewarm_enabled = is_startup_prewarm_enabled();
                let _ = fast_tx.unbounded_send(BgEvent::StartupFastDataReady {
                    known_folders,
                    wsl_distros,
                    gtk_bookmarks,
                    discovered_scripts,
                    default_explorer_status,
                    service_install_state,
                    startup_prewarm_enabled,
                });
                let volumes = list_volumes();
                let locked_luks = list_locked_luks_volumes();
                let _ = fast_tx.unbounded_send(BgEvent::StartupVolumesReady(volumes, locked_luks));
            })
            .ok();

        let shell_worker = ShellWorker::spawn();
        let p2p_device_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "TExplorer-PC".to_string());

        // Defer QUIC P2P endpoint boot until after the first frames have painted (also initialized
        // immediately on-demand if the user opens P2P before the timer fires).
        let p2p_init_tx = bg_tx.clone();
        tokio_runtime().spawn(async move {
            tokio::time::sleep(Duration::from_millis(750)).await;
            let _ = p2p_init_tx.unbounded_send(BgEvent::InitDeferredP2p);
        });

        let mut file_picker: Option<FilePickerState> = None;
        let explicit_launch = match initial_intent {
            LaunchIntent::OpenLocation(path) => Some((Location::local(path), None)),
            LaunchIntent::SelectFile(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                let parent = path
                    .parent()
                    .map(Location::local)
                    .unwrap_or(Location::Home);
                Some((parent, name))
            }
            LaunchIntent::OpenNewWindow {
                location: Some(path),
                ..
            } => Some((Location::local(path), None)),
            LaunchIntent::OpenNewWindow {
                select_file: Some(path),
                ..
            } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                let parent = path
                    .parent()
                    .map(Location::local)
                    .unwrap_or(Location::Home);
                Some((parent, name))
            }
            LaunchIntent::FilePicker(opts) => {
                let start_dir = opts
                    .initial_dir
                    .clone()
                    .filter(|p| p.is_dir())
                    .or_else(dirs::home_dir)
                    .map(Location::local)
                    .unwrap_or(Location::Home);
                let (save_input, subs) = if opts.save {
                    let initial_name = opts
                        .initial_name
                        .clone()
                        .unwrap_or_else(|| "untitled".to_string());
                    let input = cx.new(|cx| {
                        let mut st = InputState::new(window, cx).placeholder(i18n::tr("input.file_name_placeholder"));
                        st.set_value(initial_name, window, cx);
                        st
                    });
                    let sub =
                        cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
                            if matches!(ev, InputEvent::PressEnter { .. }) {
                                this.confirm_file_picker(window, cx);
                            }
                        });
                    (Some(input), vec![sub])
                } else {
                    (None, Vec::new())
                };
                file_picker = Some(FilePickerState {
                    options: opts,
                    save_input,
                    _subs: subs,
                });
                Some((start_dir, None))
            }
            _ => None,
        };
        let initial_window_geom = initial_session.as_ref().and_then(|s| s.window);

        let hash_verify_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr("input.hash_verify_placeholder"))
        });
        let hash_verify_sub = cx.subscribe_in(
            &hash_verify_input,
            window,
            |this, state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.hash_verify_text = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );

        let shortcuts_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr("input.filter_shortcuts_placeholder"))
        });
        let shortcuts_filter_sub = cx.subscribe_in(
            &shortcuts_filter_input,
            window,
            |this, state, ev: &InputEvent, _window, cx| match ev {
                InputEvent::Change => {
                    this.shortcuts_filter_query = state.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::Focus if this.recording_shortcut.take().is_some() => {
                    cx.notify();
                }
                _ => {}
            },
        );
        let target_window = Window::window_handle(window);
        let weak_ws = cx.entity().downgrade();
        let shortcut_record_sub = cx.intercept_keystrokes(move |ev: &KeystrokeEvent, win, cx| {
            if Window::window_handle(win) != target_window {
                return;
            }
            let is_recording = weak_ws
                .read_with(cx, |ws, _| ws.recording_shortcut.is_some())
                .unwrap_or(false);
            if !is_recording {
                return;
            }
            cx.stop_propagation();
            let key = ev.keystroke.key.as_str();
            if matches!(
                key,
                "shift"
                    | "control"
                    | "alt"
                    | "platform"
                    | "function"
                    | "ctrl"
                    | "cmd"
                    | "super"
                    | "meta"
            ) {
                return;
            }
            let keystroke = ev.keystroke.clone();
            let _ = weak_ws.update(cx, |this, cx| {
                this.handle_recorded_keystroke(&keystroke, cx);
            });
        });

        let window_bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            this.capture_window_geometry(window, Some(cx));
        });
        let disk_analyzer = DiskAnalyzerState::new(window, cx);

        let mut ws = Self {
            focus_handle: cx.focus_handle(),
            settings,
            effective_colors,
            theme_mode_override,
            active_theme_name,
            config_error,
            system_is_dark,
            volumes: Vec::new(),
            locked_luks_volumes: Vec::new(),
            file_picker,
            known_folders: Vec::new(),
            wsl_distros: Vec::new(),
            gtk_bookmarks: Vec::new(),
            discovered_scripts: Vec::new(),
            trash_items: Vec::new(),
            trash_loading: false,
            trash_error: None,
            default_explorer_status: DefaultExplorerStatus::Disabled,
            service_install_state: IndexServiceInstallState::NotInstalled,
            service_live_status: None,
            service_busy: false,
            update_state: UpdateState::Idle,
            folder_sorts,
            tabs: Vec::new(),
            active_tab_index: 0,
            context_menu: None,
            active_modal: None,
            settings_category: SettingsCategory::Appearance,
            shortcuts_tab: ShortcutsSubTab::All,
            shortcuts_filter_input,
            shortcuts_filter_query: String::new(),
            recording_shortcut: None,
            shortcut_notice: None,
            _shortcuts_filter_sub: shortcuts_filter_sub,
            _shortcut_record_sub: shortcut_record_sub,
            sidebar_width_px: 256.0,
            inspector_width_px: 328.0,
            sidebar_ever_toggled: false,
            inspector_ever_toggled: false,
            sidebar_sections_toggled: HashSet::new(),
            sidebar_scroll_handle: ScrollHandle::new(),
            backdrop_slider_bounds: Rc::new(Cell::new(None)),
            backdrop_slider_dragging: false,
            titlebar_drag_armed: false,
            modal_subs: Vec::new(),
            global_search: None,
            global_search_subs: Vec::new(),
            bulk_rename: None,
            bulk_rename_subs: Vec::new(),
            command_palette: None,
            command_palette_subs: Vec::new(),
            folder_size_cache: HashMap::new(),
            folder_size_cancels: HashMap::new(),
            fresh_disk_size_dirs: HashMap::new(),
            native_drop_hover_side: None,
            quicklook_open: false,
            preview_location: None,
            preview_payload: PreviewPayload::Loading,
            preview_generation: 0,
            pdf_zoom: 1.0,
            pdf_page_cache: HashMap::new(),
            video_playback: None,
            video_generation: 0,
            stale_gpu_images: Vec::new(),
            external_ole_drag_active: false,
            hash_target: None,
            hash_state: HashInspectState::Idle,
            hash_generation: 0,
            hash_cancel: Arc::new(AtomicBool::new(false)),
            hash_verify_input,
            hash_verify_text: String::new(),
            _hash_verify_sub: hash_verify_sub,
            _window_bounds_sub: window_bounds_sub,
            lock_target: None,
            lock_status: FileLockStatus::NotChecked,
            lock_generation: 0,
            transfers: Vec::new(),
            conflict_queue: VecDeque::new(),
            conflict_apply_to_all: false,
            undo_history: UndoHistory::default(),
            undo_busy: false,
            cut_paths: HashSet::new(),
            shell_worker,
            thumbnails: ThumbnailCache::default(),
            system_icons: SystemIconCache::default(),
            system_icon_generation: 0,
            toast: None,
            toast_seq: 0,
            type_ahead_buf: String::new(),
            type_ahead_at: Instant::now() - Duration::from_secs(5),
            last_window_geometry: initial_window_geom,
            last_window_title: "TExplorer".to_string(),
            marquee: None,
            column_resize: None,
            entry_claimed_mouse_down: false,
            pending_collapse_selection: None,
            entry_double_click: DoubleClickGuard::default(),
            disk_double_click: DoubleClickGuard::default(),
            remote_pool: RemoteClientPool::new(),
            connected_smb_ids: HashSet::new(),
            session_passwords: HashMap::new(),
            session_sudo_passwords: HashMap::new(),
            p2p_service: None,
            p2p_device_name,
            p2p_nearby_peers: Vec::new(),
            active_p2p_share: None,
            incoming_p2p_offers: Vec::new(),
            active_p2p_transfers: Vec::new(),
            disk_analyzer,
            deferred_panes: HashSet::new(),
            bg_tx,
        };

        cx.spawn_in(window, async move |weak, cx| {
            while let Some(event) = bg_rx.next().await {
                let alive = weak.update_in(cx, |this, window, cx| {
                    this.handle_bg_event(event, window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let restored = if ws.settings.restore_tabs_on_startup
            && let Some(session) = initial_session
            && !session.tabs.is_empty()
        {
            ws.restore_tabs_from_session(session, window, cx);
            true
        } else {
            false
        };

        if let Some((loc, pending_select)) = explicit_launch {
            ws.open_tab_with_selection(loc, pending_select, window, cx);
        } else if !restored {
            ws.open_tab_with_selection(Location::Home, None, window, cx);
        }
        if let Ok(wh) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = wh.as_raw()
        {
            let drop_tx = ws.bg_tx.clone();
            let _ = install_native_drop_target(win32.hwnd.get(), move |ev| {
                let _ = drop_tx.unbounded_send(BgEvent::NativeDrop(ev));
            });
        }

        ws.refresh_service_status(cx);
        ws.startup_probe_and_autoconnect_network();
        let assoc_tx = ws.bg_tx.clone();
        watch_file_associations(move || {
            let _ = assoc_tx.unbounded_send(BgEvent::FileAssociationsChanged);
        });
        if ws.settings.auto_check_updates && !start_hidden {
            ws.check_for_updates(false, cx);
        }
        if !start_hidden {
            ws.focus_handle.focus(window, cx);
        }
        ws
    }

    fn ensure_p2p_service(&mut self) -> P2pService {
        if let Some(svc) = &self.p2p_service {
            return svc.clone();
        }
        let svc = SHARED_P2P_SERVICE
            .get_or_init(|| {
                let _rt_guard = tokio_runtime().enter();
                P2pService::start(self.p2p_device_name.clone(), |_| true)
            })
            .clone();
        let p2p_tx = self.bg_tx.clone();
        svc.subscribe(move |ev| p2p_tx.unbounded_send(BgEvent::P2p(ev)).is_ok());
        self.p2p_service = Some(svc.clone());
        svc
    }

    fn refresh_volumes_async(&self) {
        let tx = self.bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-vol-refresh".to_string())
            .spawn(move || {
                let volumes = list_volumes();
                let locked_luks = list_locked_luks_volumes();
                let _ = tx.unbounded_send(BgEvent::StartupVolumesReady(volumes, locked_luks));
            })
            .ok();
    }

    /// Saves state and releases transient preview/thumbnail memory before hiding the pre-warmed
    /// window to the System Tray so idle background RAM/VRAM stays minimal.
    pub fn prepare_for_background_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_session(Some(window));
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.preview_location = None;
        let prev_payload = std::mem::replace(&mut self.preview_payload, PreviewPayload::Loading);
        match prev_payload {
            PreviewPayload::Image { image, .. }
            | PreviewPayload::Pdf { image, .. }
            | PreviewPayload::ShellThumbnail { image, .. } => {
                let _ = window.drop_image(image);
            }
            _ => {}
        }
        for (_, (img, _, _)) in self.pdf_page_cache.drain() {
            let _ = window.drop_image(img);
        }
        for img in self.thumbnails.clear_and_drain_images() {
            let _ = window.drop_image(img);
        }
        for img in self.stale_gpu_images.drain(..) {
            let _ = window.drop_image(img);
        }
        cx.notify();
    }

    /// Refreshes state and applies any incoming launch target immediately when waking a hidden
    /// pre-warmed window from the System Tray or `Win+E`.
    pub fn on_revealed_from_background(
        &mut self,
        intent: Option<LaunchIntent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.system_is_dark = system_prefers_dark_mode();
        let palette = self.palette();
        apply_backdrop_to_window(window, self.settings.window_backdrop, palette.is_dark);
        self.refresh_volumes_async();
        match intent {
            Some(LaunchIntent::OpenLocation(path))
            | Some(LaunchIntent::OpenNewWindow {
                location: Some(path),
                ..
            }) => {
                self.handle_external_intent(LaunchIntent::OpenLocation(path), window, cx);
            }
            Some(LaunchIntent::SelectFile(path))
            | Some(LaunchIntent::OpenNewWindow {
                select_file: Some(path),
                ..
            }) => {
                self.handle_external_intent(LaunchIntent::SelectFile(path), window, cx);
            }
            Some(LaunchIntent::DelegateToWindowsExplorer(raw)) => {
                let _ = texplorer_platform::delegate_to_windows_explorer(&raw);
            }
            Some(LaunchIntent::EnableDefaultExplorer { intercept_win_e }) => {
                self.settings.intercept_win_e = intercept_win_e;
                self.enable_default_file_manager(cx);
            }
            Some(LaunchIntent::RestoreDefaultExplorer) => {
                self.restore_default_file_manager(cx);
            }
            _ => {
                if !self.settings.restore_tabs_on_startup {
                    self.tabs.truncate(1);
                    self.active_tab_index = 0;
                    self.navigate_active_pane(Location::Home, window, cx);
                } else {
                    self.ensure_active_tab_loaded(cx);
                    self.refresh_visible_panes(cx);
                }
            }
        }
        if self.settings.auto_check_updates && matches!(self.update_state, UpdateState::Idle) {
            self.check_for_updates(false, cx);
        }
        self.sync_preview_for_selection(cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Requests a true application exit (bypassing hide-to-tray in `on_window_should_close`).
    pub fn request_app_quit(&mut self, window: Option<&Window>, cx: &mut Context<Self>) {
        self.save_session(window);
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            bus.force_quit.store(true, Ordering::Release);
            let _ = bus.tx.unbounded_send(AppCommand::ForceQuit);
        } else {
            cx.quit();
        }
    }

    /// Handles an external launch intent forwarded over the single-instance Named Pipe.
    pub fn handle_external_intent(
        &mut self,
        intent: LaunchIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        bring_current_process_window_to_front();
        let open_in_tab = self.settings.show_tabs;
        match intent {
            LaunchIntent::OpenLocation(path)
            | LaunchIntent::OpenNewWindow {
                location: Some(path),
                ..
            } => {
                let target = Location::local(path);
                if open_in_tab {
                    self.open_new_tab(target, window, cx);
                } else {
                    self.navigate_active_pane(target, window, cx);
                }
            }
            LaunchIntent::SelectFile(path)
            | LaunchIntent::OpenNewWindow {
                select_file: Some(path),
                ..
            } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                let parent = path
                    .parent()
                    .map(Location::local)
                    .unwrap_or(Location::Home);
                if open_in_tab {
                    self.open_tab_with_selection(parent, name, window, cx);
                } else {
                    if let Some(tab) = self.active_tab_mut() {
                        tab.model.active_pane_mut().pending_select_name = name;
                    }
                    self.navigate_active_pane(parent, window, cx);
                }
            }
            LaunchIntent::OpenDefault
            | LaunchIntent::OpenNewWindow {
                location: None,
                select_file: None,
            } => {
                if open_in_tab {
                    self.open_new_tab(Location::Home, window, cx);
                } else {
                    self.navigate_active_pane(Location::Home, window, cx);
                }
            }
            LaunchIntent::DelegateToWindowsExplorer(raw) => {
                let _ = texplorer_platform::delegate_to_windows_explorer(&raw);
            }
            LaunchIntent::EnableDefaultExplorer { intercept_win_e } => {
                self.settings.intercept_win_e = intercept_win_e;
                self.enable_default_file_manager(cx);
            }
            LaunchIntent::RestoreDefaultExplorer => {
                self.restore_default_file_manager(cx);
            }
            LaunchIntent::StartBackground
            | LaunchIntent::RunWinEDaemon
            | LaunchIntent::StopWinEDaemon
            | LaunchIntent::FilePicker(_) => {}
        }
    }

    pub fn active_tab(&self) -> Option<&TabUiState> {
        self.tabs.get(self.active_tab_index)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut TabUiState> {
        self.tabs.get_mut(self.active_tab_index)
    }

    /// Returns the most recently observed window geometry (size, position, monitor, maximized).
    pub fn current_window_geometry(&self) -> Option<WindowGeometry> {
        self.last_window_geometry
    }

    /// Resolves the active dynamic surface, text, accent, syntax, and backdrop palette.
    pub fn palette(&self) -> Palette {
        resolve_palette_with_overrides(
            &self.settings,
            &self.effective_colors,
            self.theme_mode_override,
            self.system_is_dark,
        )
    }

    pub fn is_path_cut(&self, path: &Path) -> bool {
        self.cut_paths.contains(path)
    }

    /// Returns a cached native Shell thumbnail or queues a deduplicated COM STA lookup.
    pub fn get_or_request_thumbnail(
        &mut self,
        path: &Path,
        modified_secs: i64,
        size_px: i32,
        icon_fallback: bool,
    ) -> Option<Arc<RenderImage>> {
        let key = ThumbnailKey {
            path: path.to_path_buf(),
            modified_secs,
            size_px,
            icon_fallback,
        };
        if let Some(cached) = self.thumbnails.get(&key) {
            return cached.clone();
        }
        if self.thumbnails.try_mark_in_flight(key.clone()) {
            let tx = self.bg_tx.clone();
            let generation = self.system_icon_generation;
            let path_owned = path.to_path_buf();
            self.shell_worker.request_thumbnail(
                path_owned,
                size_px,
                icon_fallback,
                move |raw| {
                    let image = raw.and_then(raw_bgra_to_render_image);
                    let _ = tx.unbounded_send(BgEvent::ThumbnailReady {
                        generation,
                        key,
                        image,
                    });
                },
            );
        }
        None
    }

    /// Returns a cached native Windows system icon for `entry` (respecting `settings.icon_style`)
    /// or queues a deduplicated COM STA lookup, returning `None` when TExplorer's built-in vector
    /// icon should be rendered (or while the first lookup is in flight).
    pub fn get_or_request_entry_icon(
        &mut self,
        entry: &FileEntry,
        size_px: i32,
    ) -> Option<Arc<RenderImage>> {
        let (key, req) = resolve_system_icon_target(entry, self.settings.icon_style, size_px)?;
        if let Some(cached) = self.system_icons.get(&key) {
            return cached.clone();
        }
        if self.system_icons.try_mark_in_flight(key.clone()) {
            let tx = self.bg_tx.clone();
            let generation = self.system_icon_generation;
            self.shell_worker.request_system_icon(req, size_px, move |raw| {
                let image = raw.and_then(raw_bgra_to_render_image);
                let _ = tx.unbounded_send(BgEvent::SystemIconReady {
                    generation,
                    key,
                    image,
                });
            });
        }
        None
    }

    /// Invalidates all cached Windows system icons (and icon-fallback Grid thumbnails) and
    /// refreshes the process Shell icon list so default-app association changes (e.g.
    /// "Open With -> Always") appear live without restart.
    pub fn invalidate_system_icons(&mut self, cx: &mut Context<Self>) {
        self.system_icon_generation = self.system_icon_generation.wrapping_add(1);
        self.stale_gpu_images
            .extend(self.system_icons.clear_and_drain_images());
        self.stale_gpu_images
            .extend(self.thumbnails.clear_icon_fallbacks_and_drain_images());
        self.shell_worker.refresh_icon_cache();
        cx.notify();
    }

    fn create_pane_ui(
        &self,
        tab_id: Uuid,
        side: PaneSide,
        initial_location: &Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneUiState {
        let initial_path = initial_location.display_path();
        let address_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(i18n::tr("nav.address_placeholder"));
            state.set_value(initial_path, window, cx);
            state
        });
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("nav.filter_placeholder")));

        let sub_addr = cx.subscribe_in(
            &address_input,
            window,
            move |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let raw = state.read(cx).value().to_string();
                    this.commit_address_input(tab_id, side, &raw, window, cx);
                }
                InputEvent::Blur => {
                    this.cancel_address_edit(tab_id, side, window, cx);
                }
                _ => {}
            },
        );

        let sub_filter = cx.subscribe_in(
            &filter_input,
            window,
            move |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let val = state.read(cx).value().to_string();
                    this.update_pane_filter(tab_id, side, val, cx);
                }
            },
        );

        PaneUiState {
            scroll_handle: UniformListScrollHandle::new(),
            crumb_scroll: ScrollHandle::new(),
            crumb_pin_end: Cell::new(true),
            crumb_last_path: RefCell::new(String::new()),
            address_input,
            filter_input,
            editing_address: false,
            watcher: None,
            _subs: vec![sub_addr, sub_filter],
        }
    }

    fn handle_bg_event(
        &mut self,
        event: BgEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BgEvent::DirectoryLoaded {
                tab_id,
                side,
                generation,
                sort,
                result,
            } => {
                let mut uncached_folders: Vec<PathBuf> = Vec::new();
                let mut loaded_local_path: Option<PathBuf> = None;
                let mut archive_password_needed: Option<PathBuf> = None;
                let calc_folders = self.settings.calculate_folder_sizes;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
                    let pane = tab.model.pane_mut(side);
                    if pane.load_generation != generation {
                        return;
                    }
                    let is_local_dir = matches!(pane.location, Location::Local(_));
                    match result {
                        Ok(mut entries) => {
                            if let Some(local) = pane.location.as_local_path() {
                                loaded_local_path = Some(local.to_path_buf());
                            }
                            let mut patched_cached_sizes = false;
                            if calc_folders && is_local_dir {
                                for entry in &mut entries {
                                    if entry.is_dir()
                                        && entry.size.is_none()
                                        && let Some(local) = entry.location.as_local_path()
                                    {
                                        if let Some(&cached) = self.folder_size_cache.get(local) {
                                            entry.size = Some(cached);
                                            patched_cached_sizes = true;
                                        } else {
                                            uncached_folders.push(local.to_path_buf());
                                        }
                                    }
                                }
                            }
                            let had_pending = pane.pending_select_name.is_some();
                            if pane.sort == sort
                                && !(patched_cached_sizes && pane.sort.column == SortColumn::Size)
                            {
                                pane.set_presorted_entries(entries);
                            } else {
                                pane.set_entries(entries);
                            }
                            if had_pending && let Some(idx) = pane.selection.cursor {
                                let scroll_idx = match pane.view_mode {
                                    ViewMode::Grid => {
                                        let cols = if tab.model.split_enabled { 4 } else { 6 };
                                        idx / cols
                                    }
                                    _ => idx,
                                };
                                tab.pane_ui(side)
                                    .scroll_handle
                                    .scroll_to_item(scroll_idx, ScrollStrategy::Center);
                            }
                        }
                        Err(err) => {
                            pane.loading = false;
                            pane.entries.clear();
                            pane.filtered_indices.clear();
                            pane.selection.clear();
                            pane.selected_bytes = 0;
                            if is_archive_password_error(&err)
                                && let Location::Archive { archive_path, .. } = &pane.location
                            {
                                archive_password_needed = Some(archive_path.clone());
                                pane.error = Some(strip_archive_password_prefix(&err).to_string());
                            } else {
                                pane.error = Some(err);
                            }
                        }
                    }
                    if let Some(local_path) = loaded_local_path {
                        self.mark_smb_path_connected(&local_path);
                    }
                    self.sync_preview_for_selection(cx);
                    if !uncached_folders.is_empty() {
                        self.spawn_folder_size_calculation(
                            tab_id,
                            side,
                            generation,
                            uncached_folders,
                        );
                    }
                    if let Some(archive_path) = archive_password_needed {
                        self.open_archive_password_prompt(
                            archive_path,
                            ArchivePasswordRetry::BrowsePane(side),
                            window,
                            cx,
                        );
                    }
                    cx.notify();
                }
            }
            BgEvent::DirectoryChanged {
                tab_id,
                side,
                directory,
            } => {
                self.invalidate_folder_sizes_under(&directory);
                let should_reload = self
                    .tabs
                    .iter()
                    .find(|t| t.model.id == tab_id)
                    .is_some_and(|tab| {
                        tab.model.pane(side).location.as_local_path() == Some(directory.as_path())
                    });
                if should_reload {
                    self.reload_pane_by_id(tab_id, side, cx);
                }
            }
            BgEvent::StartupFastDataReady {
                known_folders,
                wsl_distros,
                gtk_bookmarks,
                discovered_scripts,
                default_explorer_status,
                service_install_state,
                startup_prewarm_enabled,
            } => {
                self.known_folders = known_folders;
                self.wsl_distros = wsl_distros;
                self.gtk_bookmarks = gtk_bookmarks;
                self.discovered_scripts = discovered_scripts;
                self.default_explorer_status = default_explorer_status;
                self.service_install_state = service_install_state;
                self.settings.start_minimized_with_windows = startup_prewarm_enabled;
                cx.notify();
            }
            BgEvent::StartupVolumesReady(volumes, locked_luks) => {
                self.volumes = volumes;
                self.locked_luks_volumes = locked_luks;
                cx.notify();
            }
            BgEvent::OpenWithAppsLoaded { path, apps } => {
                self.active_modal = Some(ActiveModal::OpenWithPicker { path, apps });
                cx.notify();
            }
            BgEvent::LuksUnlockFinished { device, result } => match result {
                Ok(mountpoint) => {
                    self.refresh_volumes_async();
                    if let Some(path) = mountpoint {
                        self.show_toast(
                            format!("Unlocked and mounted {}", path.display()),
                            ToastKind::Success,
                            window,
                            cx,
                        );
                        self.navigate_active_pane(Location::local(path), window, cx);
                    } else {
                        self.show_toast(
                            format!("Unlocked {device}"),
                            ToastKind::Success,
                            window,
                            cx,
                        );
                    }
                }
                Err(err) => {
                    self.show_toast(err, ToastKind::Error, window, cx);
                }
            },
            BgEvent::VolumeEjectFinished { label, result } => {
                self.refresh_volumes_async();
                match result {
                    Ok(EjectOutcome::Ejected) => {
                        self.show_toast(
                            i18n::tr1("toast.drive_ejected", "drive", label),
                            ToastKind::Success,
                            window,
                            cx,
                        );
                    }
                    Ok(EjectOutcome::Unmounted) => {
                        self.show_toast(
                            i18n::tr1("toast.drive_unmounted", "drive", label),
                            ToastKind::Success,
                            window,
                            cx,
                        );
                    }
                    Err(err) => {
                        self.show_toast(
                            i18n::tr2("toast.eject_failed", "drive", label, "error", err),
                            ToastKind::Error,
                            window,
                            cx,
                        );
                    }
                }
            }
            BgEvent::VolumeFormatFinished { label, result } => match result {
                Ok(FormatVolumeOutcome::Formatted) => {
                    self.refresh_volumes_async();
                    self.show_toast(
                        i18n::tr1("toast.drive_formatted", "drive", label),
                        ToastKind::Success,
                        window,
                        cx,
                    );
                }
                Ok(FormatVolumeOutcome::Cancelled) => {
                    self.refresh_volumes_async();
                }
                Ok(FormatVolumeOutcome::LaunchedTool(tool)) => {
                    self.show_toast(
                        i18n::tr1("toast.format_tool_opened", "tool", tool),
                        ToastKind::Info,
                        window,
                        cx,
                    );
                }
                Err(err) => {
                    self.refresh_volumes_async();
                    self.show_toast(
                        i18n::tr2("toast.format_failed", "drive", label, "error", err),
                        ToastKind::Error,
                        window,
                        cx,
                    );
                }
            },
            BgEvent::TrashLoaded(res) => {
                self.trash_loading = false;
                match res {
                    Ok(items) => {
                        self.trash_items = items;
                        self.trash_error = None;
                    }
                    Err(err) => {
                        self.trash_error = Some(err);
                    }
                }
                cx.notify();
            }
            BgEvent::TrashActionDone { result } => {
                match result {
                    Ok(msg) => self.set_toast_simple(msg, ToastKind::Info, cx),
                    Err(err) => self.set_toast_simple(err, ToastKind::Error, cx),
                }
                self.refresh_trash_items(cx);
            }
            BgEvent::InitDeferredP2p => {
                let _ = self.ensure_p2p_service();
            }
            BgEvent::DismissToast(id) => {
                if self.toast.as_ref().is_some_and(|t| t.id == id) {
                    self.toast = None;
                    cx.notify();
                }
            }
            BgEvent::UpdateCheckFinished { manual, result } => {
                if matches!(
                    self.update_state,
                    UpdateState::Downloading { .. } | UpdateState::Installing(_)
                ) {
                    return;
                }
                self.update_state = match result {
                    Ok(Some(info)) => UpdateState::Available(info),
                    Ok(None) => {
                        if manual {
                            UpdateState::UpToDate
                        } else {
                            UpdateState::Idle
                        }
                    }
                    Err(err) => {
                        if manual {
                            UpdateState::Failed(err)
                        } else {
                            UpdateState::Idle
                        }
                    }
                };
                cx.notify();
            }
            BgEvent::UpdateDownloadProgress {
                downloaded_bytes,
                total_bytes,
            } => {
                if let UpdateState::Downloading {
                    downloaded_bytes: cur,
                    total_bytes: total,
                    ..
                } = &mut self.update_state
                {
                    *cur = downloaded_bytes;
                    *total = total_bytes;
                    cx.notify();
                }
            }
            BgEvent::UpdateDownloadFinished { info, result } => match result {
                Ok(staged) => {
                    self.update_state = UpdateState::Installing(info);
                    self.save_session(Some(window));
                    cx.notify();
                    let tx = self.bg_tx.clone();
                    tokio_runtime().spawn_blocking(move || {
                        let install_result = spawn_detached_updater(&staged);
                        let _ = tx.unbounded_send(BgEvent::UpdateInstallFinished {
                            result: install_result,
                        });
                    });
                }
                Err(err) => {
                    self.update_state = UpdateState::Failed(err);
                    cx.notify();
                }
            },
            BgEvent::UpdateInstallFinished { result } => match result {
                Ok(()) => {
                    self.save_session(Some(window));
                    self.request_app_quit(Some(window), cx);
                }
                Err(err) => {
                    self.update_state = UpdateState::Failed(err);
                    cx.notify();
                }
            },
            BgEvent::ThumbnailReady {
                generation,
                key,
                image,
            } => {
                if key.icon_fallback && generation != self.system_icon_generation {
                    if let Some(stale) = image {
                        let _ = window.drop_image(stale);
                    }
                    return;
                }
                self.thumbnails.insert(key, image);
                cx.notify();
            }
            BgEvent::SystemIconReady {
                generation,
                key,
                image,
            } => {
                if generation != self.system_icon_generation {
                    if let Some(stale) = image {
                        let _ = window.drop_image(stale);
                    }
                    return;
                }
                if let Some(evicted) = self.system_icons.insert(key, image) {
                    let _ = window.drop_image(evicted);
                }
                cx.notify();
            }
            BgEvent::FileAssociationsChanged => {
                self.invalidate_system_icons(cx);
            }
            BgEvent::PreviewReady {
                generation,
                location,
                mut payload,
            } => {
                if generation == self.preview_generation {
                    let mut unlock_archive: Option<PathBuf> = None;
                    if let PreviewPayload::Unsupported { ref mut reason } = payload
                        && is_archive_password_error(reason)
                    {
                        let clean = strip_archive_password_prefix(reason).to_string();
                        *reason = format!("Encrypted archive — {clean}");
                        if self.quicklook_open
                            && let Location::Archive { archive_path, .. } = &location
                        {
                            unlock_archive = Some(archive_path.clone());
                        }
                    }
                    if let PreviewPayload::Pdf {
                        ref image,
                        page_index,
                        page_width,
                        page_height,
                        ..
                    } = payload
                    {
                        self.pdf_page_cache
                            .insert(page_index, (image.clone(), page_width, page_height));
                    }
                    self.preview_location = Some(location);
                    self.preview_payload = payload;
                    if let Some(archive_path) = unlock_archive {
                        self.open_archive_password_prompt(
                            archive_path,
                            ArchivePasswordRetry::Preview,
                            window,
                            cx,
                        );
                    }
                    cx.notify();
                }
            }
            BgEvent::PdfPageReady {
                generation,
                location,
                page_index,
                result,
            } => {
                if generation == self.preview_generation
                    && self.preview_location.as_ref() == Some(&location)
                {
                    match result {
                        Ok(PreviewPayload::Pdf {
                            image,
                            page_index: rendered_idx,
                            page_count,
                            page_width,
                            page_height,
                            ..
                        }) => {
                            if self.pdf_page_cache.len() >= 16 {
                                self.pdf_page_cache.clear();
                            }
                            self.pdf_page_cache
                                .insert(rendered_idx, (image.clone(), page_width, page_height));
                            self.preview_payload = PreviewPayload::Pdf {
                                image,
                                page_index: rendered_idx,
                                page_count,
                                page_width,
                                page_height,
                                loading_page: None,
                            };
                        }
                        Ok(_) => {}
                        Err(err) => {
                            if let PreviewPayload::Pdf {
                                ref mut loading_page,
                                ..
                            } = self.preview_payload
                                && *loading_page == Some(page_index)
                            {
                                *loading_page = None;
                            }
                            self.show_toast(err, ToastKind::Error, window, cx);
                        }
                    }
                    cx.notify();
                }
            }
            BgEvent::VideoNotify { generation, notify } => {
                let Some(video) = self.video_playback.as_mut() else {
                    return;
                };
                if video.generation != generation {
                    return;
                }
                match notify {
                    VideoNotify::Ready => {
                        video.ready = true;
                        cx.notify();
                    }
                    VideoNotify::FrameReady => {
                        if let Some(snap) = video.handle.take_latest_frame() {
                            if let Some(new_img) = raw_bgra_to_render_image(snap.image)
                                && let Some(old) = video.frame.replace(new_img)
                            {
                                let _ = window.drop_image(old);
                            }
                            if !video.scrubbing {
                                video.position_secs = snap.position_secs;
                            }
                            video.duration_secs = snap.duration_secs;
                            video.playing = snap.playing;
                            video.native_width = snap.native_width;
                            video.native_height = snap.native_height;
                            video.ready = true;
                            cx.notify();
                        }
                    }
                    VideoNotify::StatusChanged(st) => {
                        if !video.scrubbing {
                            video.position_secs = st.position_secs;
                        }
                        video.duration_secs = st.duration_secs;
                        video.playing = st.playing;
                        if st.native_width > 0 {
                            video.native_width = st.native_width;
                            video.native_height = st.native_height;
                        }
                        cx.notify();
                    }
                    VideoNotify::Error(err) => {
                        video.error = Some(err);
                        video.playing = false;
                        cx.notify();
                    }
                }
            }
            BgEvent::HashesReady {
                generation,
                path,
                result,
            } => {
                if generation == self.hash_generation && self.hash_target.as_ref() == Some(&path) {
                    self.hash_state = match result {
                        Ok(hashes) => HashInspectState::Ready(hashes),
                        Err(err) => HashInspectState::Error(err),
                    };
                    cx.notify();
                }
            }
            BgEvent::LockChecked {
                generation,
                path,
                status,
            } => {
                if generation == self.lock_generation && self.lock_target.as_ref() == Some(&path) {
                    self.lock_status = status;
                    cx.notify();
                }
            }
            BgEvent::ArchiveOpFinished {
                result,
                retry_extract,
            } => match result {
                Ok((msg, target_dir)) => {
                    self.invalidate_folder_sizes_under(&target_dir);
                    self.refresh_panes_showing(&target_dir, cx);
                    if let Some(parent) = target_dir.parent() {
                        self.invalidate_folder_sizes_under(parent);
                        self.refresh_panes_showing(parent, cx);
                    }
                    self.show_toast(msg, ToastKind::Success, window, cx);
                }
                Err(err) => {
                    if is_archive_password_error(&err)
                        && let Some((archive_path, inner_paths, dest_dir)) = retry_extract
                    {
                        let clean = strip_archive_password_prefix(&err).to_string();
                        self.show_toast(clean, ToastKind::Info, window, cx);
                        self.open_archive_password_prompt(
                            archive_path.clone(),
                            ArchivePasswordRetry::Extract {
                                archive_path,
                                inner_paths,
                                dest_dir,
                            },
                            window,
                            cx,
                        );
                    } else {
                        self.show_toast(
                            strip_archive_password_prefix(&err).to_string(),
                            ToastKind::Error,
                            window,
                            cx,
                        );
                    }
                }
            },
            BgEvent::Transfer(xfer_ev) => match xfer_ev {
                TransferEvent::Progress(snap) => {
                    if let Some(job) = self
                        .transfers
                        .iter_mut()
                        .find(|j| j.snapshot.job_id == snap.job_id)
                    {
                        job.snapshot = snap;
                        cx.notify();
                    }
                }
                TransferEvent::Conflict(prompt) => {
                    self.conflict_apply_to_all = false;
                    self.conflict_queue.push_back(prompt);
                    cx.notify();
                }
                TransferEvent::Finished {
                    snapshot,
                    undo_action,
                } => {
                    let job_id = snapshot.job_id;
                    let target_dir = snapshot.target_dir.clone();
                    let status = snapshot.status.clone();
                    let kind = snapshot.kind;
                    let auto_dismiss = matches!(
                        status,
                        TransferStatus::Completed | TransferStatus::Cancelled
                    );
                    let mut job_sources: Vec<PathBuf> = Vec::new();
                    let mut stage_to_clean: Option<PathBuf> = None;
                    if let Some(job) = self
                        .transfers
                        .iter_mut()
                        .find(|j| j.snapshot.job_id == job_id)
                    {
                        job.snapshot = snapshot;
                        job_sources = job.sources.clone();
                        stage_to_clean = job.cleanup_stage_dir.take();
                    }
                    if let Some(stage_dir) = stage_to_clean {
                        tokio_runtime().spawn(async move {
                            let _ = tokio::task::spawn_blocking(move || {
                                let _ = std::fs::remove_dir_all(&stage_dir);
                            })
                            .await;
                        });
                    }
                    if let Some(undo) = undo_action {
                        self.undo_history.push(undo);
                    }
                    if kind == TransferKind::Move && matches!(status, TransferStatus::Completed) {
                        self.cut_paths.clear();
                    }
                    let mut dirs_to_refresh: Vec<PathBuf> = vec![target_dir.clone()];
                    if let Some(parent) = target_dir.parent() {
                        dirs_to_refresh.push(parent.to_path_buf());
                    }
                    self.mark_fresh_disk_sizes(&target_dir);
                    if let Some(parent) = target_dir.parent() {
                        self.mark_fresh_disk_sizes(parent);
                    }
                    for src in &job_sources {
                        if let Some(name) = src.file_name() {
                            let dest_item = target_dir.join(name);
                            self.mark_fresh_disk_sizes(&dest_item);
                            self.invalidate_folder_sizes_under(&dest_item);
                        }
                        if let Some(src_parent) = src.parent() {
                            self.mark_fresh_disk_sizes(src_parent);
                            if !dirs_to_refresh.iter().any(|d| paths_same(d, src_parent)) {
                                dirs_to_refresh.push(src_parent.to_path_buf());
                            }
                        }
                    }
                    for dir in &dirs_to_refresh {
                        self.invalidate_folder_sizes_under(dir);
                        self.refresh_panes_showing(dir, cx);
                    }
                    if let TransferStatus::Failed(err) = status {
                        self.show_toast(err, ToastKind::Error, window, cx);
                    }
                    if auto_dismiss {
                        cx.spawn_in(window, async move |weak, cx| {
                            smol_sleep(Duration::from_secs(3)).await;
                            let _ = weak.update_in(cx, |this, _window, cx| {
                                let before = this.transfers.len();
                                this.transfers.retain(|j| j.snapshot.job_id != job_id);
                                if this.transfers.len() != before {
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                    cx.notify();
                }
            },
            BgEvent::NativeShellMenuDone(res) => {
                if let Err(err) = res {
                    self.show_toast(err, ToastKind::Error, window, cx);
                } else {
                    self.refresh_visible_panes(cx);
                }
            }
            BgEvent::ShellOpFinished {
                result,
                refresh_side,
            } => {
                if let Some(side) = refresh_side {
                    self.refresh_pane(side, window, cx);
                }
                match result {
                    Ok(Some(msg)) => self.show_toast(msg, ToastKind::Success, window, cx),
                    Ok(None) => {}
                    Err(err) => self.show_toast(err, ToastKind::Error, window, cx),
                }
            }
            BgEvent::ElevatedTextOpFinished { side, result } => match result {
                Ok((created_path, undo_action)) => {
                    self.undo_history.push(undo_action);
                    let name = created_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned());
                    if let Some(tab) = self.active_tab_mut() {
                        tab.model.pane_mut(side).pending_select_name = name;
                    }
                    self.refresh_pane(side, window, cx);
                    self.focus_handle.focus(window, cx);
                }
                Err(err) => {
                    self.show_toast(err, ToastKind::Error, window, cx);
                }
            },
            BgEvent::FolderSizesReady {
                tab_id,
                side,
                generation,
                sizes,
            } => {
                if self.folder_size_cache.len() > 20_000 {
                    self.folder_size_cache.clear();
                }
                for (path, bytes) in &sizes {
                    if !self.is_path_under_active_transfer(path) {
                        self.folder_size_cache.insert(path.clone(), *bytes);
                    }
                }
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
                    let pane = tab.model.pane_mut(side);
                    if pane.load_generation == generation {
                        let size_map: HashMap<&Path, u64> =
                            sizes.iter().map(|(p, b)| (p.as_path(), *b)).collect();
                        let mut changed = false;
                        for entry in &mut pane.entries {
                            if entry.is_dir()
                                && let Some(local) = entry.location.as_local_path()
                                && let Some(&bytes) = size_map.get(local)
                            {
                                entry.size = Some(bytes);
                                changed = true;
                            }
                        }
                        if changed {
                            if pane.sort.column == SortColumn::Size {
                                pane.resort();
                            } else {
                                pane.recompute_selection_bytes();
                            }
                            cx.notify();
                        }
                    }
                }
            }
            BgEvent::GlobalSearchReady {
                generation,
                outcome,
            } => {
                if let Some(gs) = self.global_search.as_mut()
                    && gs.generation == generation
                {
                    gs.searching = false;
                    match outcome {
                        Ok(res) => {
                            gs.results = res.entries;
                            gs.total_matches = res.total_matches;
                            gs.elapsed_ms = res.elapsed_ms;
                            gs.from_mft = res.from_mft;
                            gs.truncated = res.truncated;
                            gs.selected_idx = 0;
                        }
                        Err(err) => {
                            gs.results.clear();
                            gs.total_matches = 0;
                            self.show_toast(err, ToastKind::Error, window, cx);
                        }
                    }
                    cx.notify();
                }
            }
            BgEvent::ServiceStatusReady {
                install_state,
                live_status,
            } => {
                self.service_install_state = install_state;
                self.service_live_status = live_status;
                cx.notify();
            }
            BgEvent::ServiceActionFinished {
                result,
                install_state,
                live_status,
            } => {
                self.service_busy = false;
                self.service_install_state = install_state;
                self.service_live_status = live_status;
                match result {
                    Ok(msg) => self.show_toast(msg, ToastKind::Success, window, cx),
                    Err(err) => self.show_toast(err, ToastKind::Error, window, cx),
                }
                cx.notify();
            }
            BgEvent::NetworkTestFinished { result } => {
                if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
                    form.busy = false;
                    match result {
                        Ok(msg) => {
                            form.status_message = Some(msg);
                            form.status_is_error = false;
                        }
                        Err(err) => {
                            form.status_message = Some(err);
                            form.status_is_error = true;
                        }
                    }
                    cx.notify();
                }
            }
            BgEvent::WatcherReady {
                tab_id,
                side,
                generation,
                watcher,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id)
                    && tab.model.pane(side).load_generation == generation
                {
                    tab.pane_ui_mut(side).watcher = Some(watcher);
                }
            }
            BgEvent::SmbSessionsProbed(shares) => {
                let mut changed = false;
                for share in &shares {
                    if self.mark_smb_path_connected(Path::new(share)) {
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            }
            BgEvent::AutoConnectReady { conn_id, smb_host } => {
                if let Some(ref host) = smb_host {
                    self.connected_smb_ids.insert(conn_id);
                    self.mark_smb_path_connected(Path::new(host));
                    let panes_to_retry: Vec<(Uuid, PaneSide)> = self
                        .tabs
                        .iter()
                        .flat_map(|tab| {
                            let tid = tab.model.id;
                            let mut matches = Vec::new();
                            if tab.model.left.error.is_some()
                                && tab
                                    .model
                                    .left
                                    .location
                                    .as_local_path()
                                    .is_some_and(|p| smb_path_matches_share(p, host))
                            {
                                matches.push((tid, PaneSide::Left));
                            }
                            if let Some(ref right) = tab.model.right
                                && right.error.is_some()
                                && right
                                    .location
                                    .as_local_path()
                                    .is_some_and(|p| smb_path_matches_share(p, host))
                            {
                                matches.push((tid, PaneSide::Right));
                            }
                            matches
                        })
                        .collect();
                    for (tid, side) in panes_to_retry {
                        self.reload_pane_by_id(tid, side, cx);
                    }
                }
                cx.notify();
            }
            BgEvent::SmbConnectFinished {
                conn_id,
                unc,
                tab_id,
                side,
                generation,
                sort,
                result,
            } => match result {
                Ok((connected_unc, entries)) => {
                    if let Some(id) = conn_id {
                        self.connected_smb_ids.insert(id);
                    }
                    self.mark_smb_path_connected(Path::new(&connected_unc));
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
                        let pane = tab.model.pane_mut(side);
                        if pane.load_generation == generation {
                            let connected_path = PathBuf::from(&connected_unc);
                            if pane.location.as_local_path() != Some(connected_path.as_path()) {
                                pane.location = Location::local(connected_path);
                            }
                            if pane.sort == sort {
                                pane.set_presorted_entries(entries);
                            } else {
                                pane.set_entries(entries);
                            }
                            self.sync_preview_for_selection(cx);
                            self.rebind_watcher(tab_id, side);
                        }
                    }
                    cx.notify();
                }
                Err(err) => {
                    if let Some(id) = conn_id {
                        self.connected_smb_ids.remove(&id);
                    }
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
                        let pane = tab.model.pane_mut(side);
                        if pane.load_generation == generation {
                            pane.loading = false;
                            pane.entries.clear();
                            pane.filtered_indices.clear();
                            pane.selection.clear();
                            pane.selected_bytes = 0;
                            pane.error = Some(err.clone());
                        }
                    }
                    self.show_toast(format!("{unc}: {err}"), ToastKind::Error, window, cx);
                    cx.notify();
                }
            },
            BgEvent::RemoteOpFinished {
                result,
                refresh_side,
            } => {
                match result {
                    Ok(Some(msg)) => self.show_toast(msg, ToastKind::Success, window, cx),
                    Ok(None) => {}
                    Err(err) => self.show_toast(err, ToastKind::Error, window, cx),
                }
                if let Some(side) = refresh_side {
                    self.refresh_pane(side, window, cx);
                }
                cx.notify();
            }
            BgEvent::RemoteFileOpened { result } => match result {
                Ok(local_cache_path) => {
                    let tx = self.bg_tx.clone();
                    tokio_runtime().spawn(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            open_item(&local_cache_path).map(|()| None)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Failed opening downloaded file: {e}")));
                        let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                            result: res,
                            refresh_side: None,
                        });
                    });
                }
                Err(err) => self.show_toast(err, ToastKind::Error, window, cx),
            },
            BgEvent::P2pShareCreated { result } => {
                if let Some(ActiveModal::P2p(ref mut modal)) = self.active_modal {
                    modal.generating_share = false;
                    match result {
                        Ok(share) => {
                            modal.error = None;
                            self.active_p2p_share = Some(share);
                        }
                        Err(err) => {
                            modal.error = Some(err);
                        }
                    }
                    cx.notify();
                } else if let Ok(share) = result {
                    self.active_p2p_share = Some(share);
                    cx.notify();
                }
            }
            BgEvent::P2p(ev) => match ev {
                P2pEvent::EndpointReady { .. } => {
                    cx.notify();
                }
                P2pEvent::EndpointError(err) => {
                    self.show_toast(err, ToastKind::Error, window, cx);
                }
                P2pEvent::PeersUpdated(peers) => {
                    self.p2p_nearby_peers = peers;
                    cx.notify();
                }
                P2pEvent::IncomingOffer(offer) => {
                    self.incoming_p2p_offers.push(offer);
                    cx.notify();
                }
                P2pEvent::TransferProgress {
                    transfer_id,
                    direction,
                    peer_name,
                    summary,
                    current_file,
                    bytes_transferred,
                    total_bytes,
                    speed_bytes_per_sec,
                } => {
                    if let Some(existing) = self
                        .active_p2p_transfers
                        .iter_mut()
                        .find(|t| t.transfer_id == transfer_id)
                    {
                        existing.current_file = current_file;
                        existing.bytes_transferred = bytes_transferred;
                        existing.total_bytes = total_bytes;
                        existing.speed_bytes_per_sec = speed_bytes_per_sec;
                    } else {
                        self.active_p2p_transfers.push(ActiveP2pTransferUi {
                            transfer_id,
                            direction,
                            peer_name,
                            summary,
                            current_file,
                            bytes_transferred,
                            total_bytes,
                            speed_bytes_per_sec,
                        });
                    }
                    cx.notify();
                }
                P2pEvent::TransferFinished {
                    transfer_id,
                    direction,
                    peer_name,
                    summary,
                    dest_dir,
                    result,
                } => {
                    self.active_p2p_transfers
                        .retain(|t| t.transfer_id != transfer_id);
                    match result {
                        Ok(_) => {
                            let msg = match direction {
                                P2pDirection::Send => {
                                    format!("Sent {summary} to {peer_name} via P2P")
                                }
                                P2pDirection::Receive => {
                                    format!("Received {summary} from {peer_name}")
                                }
                            };
                            self.show_toast(msg, ToastKind::Success, window, cx);
                            if let Some(dest) = dest_dir {
                                self.mark_fresh_disk_sizes(&dest);
                                self.invalidate_folder_sizes_under(&dest);
                                self.refresh_panes_showing(&dest, cx);
                            }
                        }
                        Err(err) => {
                            self.show_toast(
                                format!("P2P transfer failed: {err}"),
                                ToastKind::Error,
                                window,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                }
            },
            BgEvent::NativeDrop(drop_ev) => {
                self.handle_native_drop_event(drop_ev, window, cx);
            }
            BgEvent::P2pPickedSendPaths(res) => match res {
                Ok(paths) if !paths.is_empty() => {
                    if let Some(share) = self.active_p2p_share.take()
                        && let Some(svc) = self.p2p_service.clone()
                    {
                        tokio_runtime().spawn(async move {
                            svc.cancel_share_offer(share.transfer_id).await;
                        });
                    }
                    if let Some(ActiveModal::P2p(ref mut m)) = self.active_modal {
                        m.selected_paths = paths;
                        m.generating_share = false;
                        m.error = None;
                        cx.notify();
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(ActiveModal::P2p(ref mut m)) = self.active_modal {
                        m.error = Some(err);
                        cx.notify();
                    }
                }
            },
            BgEvent::P2pPickedDestDir(res) => match res {
                Ok(Some(dir)) => {
                    if let Some(ActiveModal::P2p(ref mut m)) = self.active_modal {
                        m.dest_dir = dir;
                        m.error = None;
                        cx.notify();
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    if let Some(ActiveModal::P2p(ref mut m)) = self.active_modal {
                        m.error = Some(err);
                        cx.notify();
                    }
                }
            },
            BgEvent::NetworkPickedKeyPath(res) => match res {
                Ok(paths) => {
                    if let Some(first) = paths.first()
                        && let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal
                    {
                        let key_str = first.display().to_string();
                        let input = form.key_path_input.clone();
                        form.status_message = None;
                        input.update(cx, |s, cx| s.set_value(key_str, window, cx));
                        cx.notify();
                    }
                }
                Err(err) => {
                    if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
                        form.status_message = Some(err);
                        form.status_is_error = true;
                        cx.notify();
                    }
                }
            },
            BgEvent::DiskScan { generation, event } => {
                if generation != self.disk_analyzer.scan_generation {
                    return;
                }
                match event {
                    DiskScanEvent::Progress(prog) => {
                        self.disk_analyzer.progress = Some(prog);
                        cx.notify();
                    }
                    DiskScanEvent::Finished { tree, elapsed_ms } => {
                        let root_id = tree.root;
                        self.disk_analyzer.scanning = false;
                        self.disk_analyzer.progress = None;
                        self.disk_analyzer.error = None;
                        self.disk_analyzer.elapsed_ms = elapsed_ms;
                        self.disk_analyzer.tree = Some(tree);
                        self.disk_analyzer.tree_version =
                            self.disk_analyzer.tree_version.wrapping_add(1);
                        self.disk_analyzer.expanded.clear();
                        self.disk_analyzer.expanded.insert(root_id);
                        self.disk_analyzer.selected_node = Some(root_id);
                        self.disk_analyzer.treemap_root = Some(root_id);
                        self.disk_analyzer.treemap_hovered = None;
                        self.disk_analyzer.list_hovered = None;
                        self.disk_analyzer.confirm_trash = None;
                        let show_hidden = self.settings.show_hidden_files;
                        self.disk_analyzer.rebuild_views(show_hidden);
                        cx.notify();
                    }
                    DiskScanEvent::Cancelled => {
                        self.disk_analyzer.scanning = false;
                        self.disk_analyzer.progress = None;
                        cx.notify();
                    }
                    DiskScanEvent::Failed(err) => {
                        self.disk_analyzer.scanning = false;
                        self.disk_analyzer.progress = None;
                        self.disk_analyzer.error = Some(err.clone());
                        self.show_toast(err, ToastKind::Error, window, cx);
                        cx.notify();
                    }
                }
            }
            BgEvent::DiskPickedFolder(res) => match res {
                Ok(Some(folder)) => {
                    self.start_disk_scan(DiskScanTarget::Folder(folder), cx);
                }
                Ok(None) => {}
                Err(err) => {
                    self.show_toast(err, ToastKind::Error, window, cx);
                }
            },
            BgEvent::DiskTrashFinished {
                node_id,
                path,
                name,
                permanent,
                result,
            } => {
                self.disk_analyzer.trashing = false;
                self.disk_analyzer.confirm_trash = None;
                let trash_dest = if cfg!(target_os = "windows") {
                    "Recycle Bin"
                } else {
                    "Trash"
                };
                match result {
                    Ok(records) => {
                        if !permanent && !records.is_empty() {
                            self.undo_history.push(UndoAction::Trash { items: records });
                        }
                        if let Some(ref mut tree_arc) = self.disk_analyzer.tree {
                            let tree_mut = Arc::make_mut(tree_arc);
                            tree_mut.remove_subtree_soft(node_id);
                            self.disk_analyzer.tree_version =
                                self.disk_analyzer.tree_version.wrapping_add(1);
                            if self.disk_analyzer.selected_node == Some(node_id) {
                                self.disk_analyzer.selected_node = Some(tree_mut.root);
                            }
                            if self.disk_analyzer.treemap_root == Some(node_id) {
                                self.disk_analyzer.treemap_root = Some(tree_mut.root);
                            }
                        }
                        self.disk_analyzer.treemap_hovered = None;
                        self.disk_analyzer.list_hovered = None;
                        let show_hidden = self.settings.show_hidden_files;
                        self.disk_analyzer.rebuild_views(show_hidden);
                        if let Some(parent) = path.parent() {
                            self.mark_fresh_disk_sizes(parent);
                            self.invalidate_folder_sizes_under(parent);
                            self.refresh_panes_showing(parent, cx);
                        }
                        let msg = if permanent {
                            format!("Permanently deleted \"{name}\"")
                        } else {
                            format!("Moved \"{name}\" to {trash_dest} (Ctrl+Z to undo)")
                        };
                        self.show_toast(msg, ToastKind::Success, window, cx);
                    }
                    Err(err) => {
                        let msg = if permanent {
                            format!("Failed permanently deleting \"{name}\": {err}")
                        } else {
                            format!("Failed moving \"{name}\" to {trash_dest}: {err}")
                        };
                        self.show_toast(msg, ToastKind::Error, window, cx);
                    }
                }
                cx.notify();
            }
            BgEvent::TrashDeleteFinished {
                side,
                count,
                result,
            } => {
                let trash_dest = if cfg!(target_os = "windows") {
                    "Recycle Bin"
                } else {
                    "Trash"
                };
                match result {
                    Ok(records) => {
                        let undoable = !records.is_empty();
                        if undoable {
                            self.undo_history.push(UndoAction::Trash { items: records });
                        }
                        self.refresh_visible_panes(cx);
                        let suffix = if undoable { " (Ctrl+Z to undo)" } else { "" };
                        let msg = if count == 1 {
                            format!("Moved item to {trash_dest}{suffix}")
                        } else {
                            format!("Moved {count} items to {trash_dest}{suffix}")
                        };
                        self.show_toast(msg, ToastKind::Success, window, cx);
                    }
                    Err(err) => {
                        self.refresh_pane(side, window, cx);
                        self.show_toast(err, ToastKind::Error, window, cx);
                    }
                }
            }
            BgEvent::UndoRedoFinished {
                is_undo,
                action,
                result,
            } => {
                self.undo_busy = false;
                let label = action.label();
                match result {
                    Ok(next_action) => {
                        if is_undo {
                            if let Some(redo_action) = next_action {
                                self.undo_history.push_redo(redo_action);
                            }
                            if let Some(focus_path) = action.undo_focus_path()
                                && let Some(parent) = focus_path.parent()
                                && let Some(name) = focus_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                && let Some(tab) = self.active_tab_mut()
                            {
                                let sides: &[PaneSide] = if tab.model.split_enabled {
                                    &[PaneSide::Left, PaneSide::Right]
                                } else {
                                    &[PaneSide::Left]
                                };
                                for &side in sides {
                                    let pane = tab.model.pane_mut(side);
                                    if pane
                                        .location
                                        .as_local_path()
                                        .is_some_and(|loc| loc == parent)
                                    {
                                        pane.pending_select_name = Some(name.clone());
                                    }
                                }
                            }
                            self.refresh_visible_panes(cx);
                            self.show_toast(format!("Undid {label}"), ToastKind::Info, window, cx);
                        } else {
                            if let Some(undo_action) = next_action {
                                self.undo_history.push_undo_preserve_redo(undo_action);
                            }
                            self.refresh_visible_panes(cx);
                            self.show_toast(format!("Redid {label}"), ToastKind::Info, window, cx);
                        }
                    }
                    Err(err) => {
                        // Restore onto stack on recoverable errors (e.g. destination conflict)
                        // while dropping dead Trash entries whose files were already purged.
                        let permanently_gone = err.contains("no longer in the")
                            || err.contains("no longer exist");
                        if !permanently_gone {
                            if is_undo {
                                self.undo_history.push_undo_preserve_redo(action);
                            } else {
                                self.undo_history.push_redo(action);
                            }
                        }
                        self.show_toast(err, ToastKind::Error, window, cx);
                    }
                }
            }
        }
    }

    fn cleanup_stage_dir_async(stage_dir: Option<PathBuf>) {
        if let Some(dir) = stage_dir {
            tokio_runtime().spawn(async move {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = std::fs::remove_dir_all(&dir);
                })
                .await;
            });
        }
    }

    fn hit_test_native_drop_pane(
        &self,
        client_x: f32,
        client_y: f32,
        window: &Window,
    ) -> Option<(PaneSide, Option<PathBuf>)> {
        let tab = self.active_tab()?;
        let scale = window.scale_factor().max(1.0);
        let lx = client_x / scale;
        let ly = client_y / scale;

        let sides: &[PaneSide] = if tab.model.split_enabled {
            &[PaneSide::Left, PaneSide::Right]
        } else {
            &[PaneSide::Left]
        };

        let mut chosen_side: Option<PaneSide> = None;
        for &side in sides {
            let b = tab.pane_ui(side).scroll_handle.0.borrow().base_handle.bounds();
            let bx: f32 = b.origin.x.into();
            let by: f32 = b.origin.y.into();
            let bw: f32 = b.size.width.into();
            let bh: f32 = b.size.height.into();
            if bw > 1.0 && bh > 1.0 && lx >= bx && lx <= bx + bw && ly >= by && ly <= by + bh {
                chosen_side = Some(side);
                break;
            }
        }

        if chosen_side.is_none() && tab.model.split_enabled {
            let left_b = tab
                .pane_ui(PaneSide::Left)
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .bounds();
            let right_b = tab
                .pane_ui(PaneSide::Right)
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .bounds();
            let rx: f32 = right_b.origin.x.into();
            let rw: f32 = right_b.size.width.into();
            let lx_b: f32 = left_b.origin.x.into();
            let lw: f32 = left_b.size.width.into();
            if rw > 1.0 && lx >= rx {
                chosen_side = Some(PaneSide::Right);
            } else if lw > 1.0 && lx >= lx_b {
                chosen_side = Some(PaneSide::Left);
            } else {
                let win_w = self
                    .last_window_geometry
                    .as_ref()
                    .map(|g| g.width)
                    .unwrap_or(1280.0);
                let sidebar_w = if self.settings.show_sidebar { 256.0 } else { 0.0 };
                let inspector_w = if self.settings.show_inspector { 328.0 } else { 0.0 };
                let mid_x = sidebar_w + ((win_w - sidebar_w - inspector_w).max(200.0) * 0.5);
                chosen_side = Some(if lx >= mid_x {
                    PaneSide::Right
                } else {
                    PaneSide::Left
                });
            }
        }
        let side = chosen_side.unwrap_or(tab.model.active_pane);

        // If dropped directly over a local folder row in Details/Compact view, target that subfolder.
        let mut hovered_folder: Option<PathBuf> = None;
        let pane = tab.model.pane(side);
        if matches!(pane.view_mode, ViewMode::Details | ViewMode::Compact) {
            let state = tab.pane_ui(side).scroll_handle.0.borrow();
            let b = state.base_handle.bounds();
            let bx: f32 = b.origin.x.into();
            let by: f32 = b.origin.y.into();
            let bw: f32 = b.size.width.into();
            let bh: f32 = b.size.height.into();
            let scroll_y: f32 = state.base_handle.offset().y.into();
            if bw > 1.0 && bh > 1.0 && lx >= bx && lx <= bx + bw && ly >= by && ly <= by + bh {
                let row_h = if pane.view_mode == ViewMode::Details {
                    32.0
                } else {
                    28.0
                };
                let content_y = ly - by - scroll_y;
                if content_y >= 0.0 {
                    let row_idx = (content_y / row_h).floor() as usize;
                    if let Some(entry) = pane.visible_entry(row_idx)
                        && entry.is_dir()
                        && let Some(local) = entry.location.as_local_path()
                    {
                        hovered_folder = Some(local.to_path_buf());
                    }
                }
            }
        }

        Some((side, hovered_folder))
    }

    fn handle_native_drop_event(
        &mut self,
        event: NativeDropEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NativeDropEvent::Entered { client_x, client_y }
            | NativeDropEvent::Over { client_x, client_y } => {
                let next = self
                    .hit_test_native_drop_pane(client_x, client_y, window)
                    .map(|(side, _)| side);
                if self.native_drop_hover_side != next {
                    self.native_drop_hover_side = next;
                    cx.notify();
                }
            }
            NativeDropEvent::Left => {
                if self.native_drop_hover_side.take().is_some() {
                    cx.notify();
                }
            }
            NativeDropEvent::Dropped {
                client_x,
                client_y,
                paths,
                stage_dir,
                from_self_drag,
                ctrl_held,
            } => {
                self.native_drop_hover_side = None;
                cx.notify();
                if paths.is_empty() {
                    Self::cleanup_stage_dir_async(stage_dir);
                    return;
                }
                let Some((side, hovered_folder)) =
                    self.hit_test_native_drop_pane(client_x, client_y, window)
                else {
                    Self::cleanup_stage_dir_async(stage_dir);
                    return;
                };
                let pane_loc = self
                    .active_tab()
                    .map(|t| t.model.pane(side).location.clone());
                match pane_loc {
                    Some(Location::Local(pane_dir)) => {
                        let dest_dir = hovered_folder.unwrap_or(pane_dir);
                        if !dest_dir.is_dir() {
                            Self::cleanup_stage_dir_async(stage_dir);
                            return;
                        }
                        let Some((kind, effective)) = resolve_native_drop_transfer(
                            paths,
                            &dest_dir,
                            from_self_drag,
                            ctrl_held,
                            stage_dir.is_some(),
                        ) else {
                            Self::cleanup_stage_dir_async(stage_dir);
                            return;
                        };
                        self.enqueue_transfer_with_cleanup(
                            kind, effective, dest_dir, stage_dir, cx,
                        );
                    }
                    Some(Location::Remote { .. }) => {
                        self.handle_dropped_paths_into_pane_with_cleanup(
                            side, paths, stage_dir, window, cx,
                        );
                    }
                    _ => {
                        Self::cleanup_stage_dir_async(stage_dir);
                        self.show_toast(
                            "Open a folder pane to drop items into it.",
                            ToastKind::Info,
                            window,
                            cx,
                        );
                    }
                }
            }
        }
    }

    fn refresh_panes_showing(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let mut to_reload = Vec::new();
        for tab in &self.tabs {
            for side in [PaneSide::Left, PaneSide::Right] {
                if side == PaneSide::Right && !tab.model.split_enabled {
                    continue;
                }
                if tab
                    .model
                    .pane(side)
                    .location
                    .as_local_path()
                    .is_some_and(|p| paths_same(p, dir))
                {
                    to_reload.push((tab.model.id, side));
                }
            }
        }
        for (tab_id, side) in to_reload {
            self.reload_pane_by_id(tab_id, side, cx);
        }
    }

    fn refresh_visible_panes(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let tab_id = tab.model.id;
        let is_split = tab.model.split_enabled;
        self.reload_pane_by_id(tab_id, PaneSide::Left, cx);
        if is_split {
            self.reload_pane_by_id(tab_id, PaneSide::Right, cx);
        }
    }

    /// Triggers an asynchronous preview load whenever Inspector or QuickLook is visible
    /// (supporting both local filesystem items and virtual archive entries).
    fn sync_preview_for_selection(&mut self, cx: &mut Context<Self>) {
        self.sync_video_playback_for_quicklook();

        if !self.settings.show_inspector && !self.quicklook_open {
            return;
        }
        let target = self
            .active_tab()
            .and_then(|t| t.model.active_pane_ref().primary_selected_entry())
            .filter(|e| {
                matches!(
                    e.location,
                    Location::Local(_) | Location::Archive { .. } | Location::Remote { .. }
                )
            })
            .map(|e| (e.location.clone(), e.kind));

        let Some((location, kind)) = target else {
            self.preview_location = None;
            self.preview_payload = PreviewPayload::Loading;
            self.pdf_page_cache.clear();
            self.pdf_zoom = 1.0;
            return;
        };

        if self.preview_location.as_ref() == Some(&location)
            && !matches!(self.preview_payload, PreviewPayload::Loading)
        {
            return;
        }

        self.preview_generation = self.preview_generation.wrapping_add(1);
        let generation = self.preview_generation;
        self.preview_location = Some(location.clone());
        self.preview_payload = PreviewPayload::Loading;
        self.pdf_page_cache.clear();
        self.pdf_zoom = 1.0;

        let worker = self.shell_worker.clone();
        let palette = self.palette();
        let tx = self.bg_tx.clone();
        if let Location::Remote {
            connection_id,
            ref remote_path,
            ..
        } = location
        {
            if kind == FileKind::Folder {
                self.preview_payload = PreviewPayload::Unsupported {
                    reason: "Remote folder — open to browse its contents.".to_string(),
                };
                cx.notify();
                return;
            }
            let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
                self.preview_payload = PreviewPayload::Unsupported {
                    reason: "Network connection not found.".to_string(),
                };
                cx.notify();
                return;
            };
            let creds = self.resolve_remote_credentials(connection_id);
            let pool = self.remote_pool.clone();
            let rpath = remote_path.clone();
            let is_pdf = rpath.to_ascii_lowercase().ends_with(".pdf");
            let max_bytes = if is_pdf {
                12 * 1024 * 1024
            } else if matches!(kind, FileKind::Image) {
                8 * 1024 * 1024
            } else {
                192 * 1024
            };
            tokio_runtime().spawn(async move {
                let payload = match pool.read_file_bytes(&conn, &creds, &rpath, max_bytes).await {
                    Ok((bytes, truncated)) => tokio::task::spawn_blocking(move || {
                        preview_from_remote_bytes(&rpath, bytes, truncated, palette)
                    })
                    .await
                    .unwrap_or_else(|_| PreviewPayload::Unsupported {
                        reason: "Preview decoder failed.".to_string(),
                    }),
                    Err(err) => PreviewPayload::Unsupported { reason: err },
                };
                let _ = tx.unbounded_send(BgEvent::PreviewReady {
                    generation,
                    location,
                    payload,
                });
            });
            cx.notify();
            return;
        }

        tokio_runtime().spawn(async move {
            let loc_clone = location.clone();
            let payload = tokio::task::spawn_blocking(move || match loc_clone {
                Location::Local(path) => load_preview_blocking(path, kind, worker, palette),
                Location::Archive {
                    archive_path,
                    inner_path,
                } => load_archive_entry_preview_blocking(archive_path, inner_path, kind, palette),
                _ => PreviewPayload::Unsupported {
                    reason: "Preview is not available for this location.".to_string(),
                },
            })
            .await
            .unwrap_or_else(|_| PreviewPayload::Unsupported {
                reason: "Preview worker failed.".to_string(),
            });
            let _ = tx.unbounded_send(BgEvent::PreviewReady {
                generation,
                location,
                payload,
            });
        });
        cx.notify();
    }

    pub fn open_new_tab(
        &mut self,
        location: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab_with_selection(location, None, window, cx);
    }

    fn open_tab_with_selection(
        &mut self,
        location: Location,
        pending_select: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut model = TabModel::new(
            location.clone(),
            self.settings.default_view_mode,
            self.settings.show_hidden_files,
        );
        model.left.group_by = self.settings.default_group_by;
        model.left.sort = self.resolve_sort_for_location(&location, SortSpec::default());
        model.left.pending_select_name = pending_select;
        let tab_id = model.id;
        let left_ui = self.create_pane_ui(tab_id, PaneSide::Left, &location, window, cx);
        self.tabs.push(TabUiState {
            model,
            left_ui,
            right_ui: None,
        });
        self.active_tab_index = self.tabs.len() - 1;
        self.reload_pane_by_id(tab_id, PaneSide::Left, cx);
        self.rebind_watcher(tab_id, PaneSide::Left);
        self.save_session(Some(window));
        cx.notify();
    }

    fn sanitize_restored_location(&self, loc: Location) -> Location {
        match &loc {
            Location::Remote { connection_id, .. } => {
                let allow_auto = self
                    .settings
                    .network_connection(*connection_id)
                    .is_some_and(|c| c.auto_connect);
                if allow_auto { loc } else { Location::Home }
            }
            Location::Local(path) => {
                let blocked_manual_smb = self.settings.network_connections.iter().any(|c| {
                    c.protocol == NetworkProtocol::Smb
                        && !c.auto_connect
                        && smb_path_matches_share(path, &c.host)
                });
                if blocked_manual_smb {
                    Location::Home
                } else {
                    loc
                }
            }
            _ => loc,
        }
    }

    fn restore_tabs_from_session(
        &mut self,
        session: AppSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut panes_to_load: Vec<(Uuid, PaneSide)> = Vec::new();
        for saved in session.tabs {
            let left_loc = self.sanitize_restored_location(saved.left.location);
            let mut model = TabModel::new(
                left_loc.clone(),
                saved.left.view_mode,
                saved.left.show_hidden,
            );
            model.left.sort = if self.settings.remember_folder_sort {
                self.folder_sorts.get(&left_loc).unwrap_or(saved.left.sort)
            } else {
                saved.left.sort
            };
            let tab_id = model.id;
            let left_ui =
                self.create_pane_ui(tab_id, PaneSide::Left, &left_loc, window, cx);
            panes_to_load.push((tab_id, PaneSide::Left));

            let right_ui = if let Some(saved_right) = saved.right {
                let right_loc = self.sanitize_restored_location(saved_right.location);
                let mut r_model = texplorer_core::PaneModel::new(
                    right_loc.clone(),
                    saved_right.view_mode,
                    saved_right.show_hidden,
                );
                r_model.sort = if self.settings.remember_folder_sort {
                    self.folder_sorts
                        .get(&right_loc)
                        .unwrap_or(saved_right.sort)
                } else {
                    saved_right.sort
                };
                model.right = Some(r_model);
                model.split_enabled = saved.split_enabled;
                model.active_pane = if saved.split_enabled {
                    saved.active_pane
                } else {
                    PaneSide::Left
                };
                let ui = self.create_pane_ui(
                    tab_id,
                    PaneSide::Right,
                    &right_loc,
                    window,
                    cx,
                );
                if saved.split_enabled {
                    panes_to_load.push((tab_id, PaneSide::Right));
                }
                Some(ui)
            } else {
                None
            };

            self.tabs.push(TabUiState {
                model,
                left_ui,
                right_ui,
            });
        }

        if !self.tabs.is_empty() {
            self.active_tab_index = session.active_tab_index.min(self.tabs.len() - 1);
            let active_tab_id = self.tabs[self.active_tab_index].model.id;
            // Load ONLY the active tab immediately; defer inactive restored tabs until clicked
            // so restoring 10 tabs is just as fast as opening 1.
            for (tab_id, side) in panes_to_load {
                if tab_id == active_tab_id {
                    self.reload_pane_by_id(tab_id, side, cx);
                    self.rebind_watcher(tab_id, side);
                } else {
                    self.deferred_panes.insert((tab_id, side));
                }
            }
        }
    }

    fn ensure_active_tab_loaded(&mut self, cx: &mut Context<Self>) {
        let Some((tab_id, split_enabled)) = self
            .active_tab()
            .map(|t| (t.model.id, t.model.split_enabled))
        else {
            return;
        };
        let sides: &[PaneSide] = if split_enabled {
            &[PaneSide::Left, PaneSide::Right]
        } else {
            &[PaneSide::Left]
        };
        for &side in sides {
            if self.deferred_panes.remove(&(tab_id, side)) {
                self.reload_pane_by_id(tab_id, side, cx);
                self.rebind_watcher(tab_id, side);
            }
        }
    }

    fn capture_window_geometry(&mut self, window: &Window, cx: Option<&Context<Self>>) {
        let (rect, maximized) = match window.window_bounds() {
            WindowBounds::Windowed(r) => (r, false),
            WindowBounds::Maximized(r) | WindowBounds::Fullscreen(r) => (r, true),
        };
        let display_uuid = cx
            .and_then(|cx| window.display(cx))
            .and_then(|d| d.uuid().ok())
            .or_else(|| self.last_window_geometry.and_then(|g| g.display_uuid));
        let geom = WindowGeometry {
            x: f32::from(rect.origin.x),
            y: f32::from(rect.origin.y),
            width: f32::from(rect.size.width),
            height: f32::from(rect.size.height),
            maximized,
            display_uuid,
        };
        if geom.is_valid() {
            self.last_window_geometry = Some(geom);
        }
    }

    fn sync_window_title(&mut self, window: &mut Window) {
        let app_name = if cfg!(debug_assertions) {
            "TExplorer (Dev)"
        } else {
            "TExplorer"
        };
        let desired = match self.active_tab().map(|t| t.model.active_pane_ref().location.clone()) {
            Some(Location::Home) | None => app_name.to_string(),
            Some(loc) => {
                let tab_title = loc.tab_title();
                if tab_title.is_empty() || tab_title.eq_ignore_ascii_case("Home") {
                    app_name.to_string()
                } else {
                    format!("{app_name} - {tab_title}")
                }
            }
        };
        if self.last_window_title != desired {
            window.set_window_title(&desired);
            self.last_window_title = desired;
        }
    }

    pub fn save_session(&mut self, window: Option<&Window>) {
        if let Some(w) = window {
            self.capture_window_geometry(w, None);
        }
        self.persist_session_snapshot();
    }

    fn persist_session_snapshot(&self) {
        if !self.settings.restore_tabs_on_startup || self.tabs.is_empty() {
            return;
        }
        let tabs: Vec<SavedTabState> = self
            .tabs
            .iter()
            .map(|t| SavedTabState {
                split_enabled: t.model.split_enabled,
                active_pane: t.model.active_pane,
                left: SavedPaneState {
                    location: t.model.left.location.clone(),
                    view_mode: t.model.left.view_mode,
                    sort: t.model.left.sort,
                    show_hidden: t.model.left.show_hidden,
                },
                right: t.model.right.as_ref().map(|r| SavedPaneState {
                    location: r.location.clone(),
                    view_mode: r.view_mode,
                    sort: r.sort,
                    show_hidden: r.show_hidden,
                }),
            })
            .collect();
        let session = AppSession {
            version: 1,
            active_tab_index: self.active_tab_index.min(tabs.len().saturating_sub(1)),
            tabs,
            window: self.last_window_geometry,
        };
        let _ = session.save();
    }

    pub fn toggle_restore_tabs_on_startup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.restore_tabs_on_startup = !self.settings.restore_tabs_on_startup;
        let _ = self.settings.save();
        if self.settings.restore_tabs_on_startup {
            self.save_session(Some(window));
        } else {
            AppSession::clear();
        }
        cx.notify();
    }

    pub fn select_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.tabs.len() {
            self.active_tab_index = index;
            self.context_menu = None;
            self.ensure_active_tab_loaded(cx);
            self.sync_preview_for_selection(cx);
            self.save_session(Some(window));
            cx.notify();
        }
    }

    pub fn close_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            self.navigate_active_pane(Location::Home, window, cx);
            return;
        }
        if index < self.tabs.len() {
            let removed_id = self.tabs.remove(index).model.id;
            self.deferred_panes.remove(&(removed_id, PaneSide::Left));
            self.deferred_panes.remove(&(removed_id, PaneSide::Right));
            if self.active_tab_index >= self.tabs.len() {
                self.active_tab_index = self.tabs.len() - 1;
            }
            self.context_menu = None;
            self.ensure_active_tab_loaded(cx);
            self.sync_preview_for_selection(cx);
            self.save_session(Some(window));
            cx.notify();
        }
    }

    pub fn toggle_split_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active_tab_index) else {
            return;
        };
        let tab_id = tab.model.id;
        let enabled = tab.model.toggle_split();
        if enabled && tab.right_ui.is_none() {
            let loc = tab.model.pane(PaneSide::Right).location.clone();
            let ui = self.create_pane_ui(tab_id, PaneSide::Right, &loc, window, cx);
            if let Some(tab_mut) = self.tabs.get_mut(self.active_tab_index) {
                tab_mut.right_ui = Some(ui);
            }
            self.reload_pane_by_id(tab_id, PaneSide::Right, cx);
            self.rebind_watcher(tab_id, PaneSide::Right);
        } else if enabled {
            self.ensure_active_tab_loaded(cx);
        }
        self.save_session(Some(window));
        cx.notify();
    }

    pub fn open_in_opposite_pane(
        &mut self,
        location: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(self.active_tab_index) else {
            return;
        };
        let was_split = tab.model.split_enabled;
        let target_side = if was_split {
            tab.model.active_pane.opposite()
        } else {
            PaneSide::Right
        };
        if !was_split {
            self.toggle_split_active_tab(window, cx);
        }
        self.navigate_pane(target_side, location, window, cx);
        self.set_active_pane(target_side, cx);
    }

    pub fn set_active_pane(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab_mut() {
            let effective = if tab.model.split_enabled {
                side
            } else {
                PaneSide::Left
            };
            if tab.model.active_pane != effective {
                tab.model.active_pane = effective;
                self.sync_preview_for_selection(cx);
                cx.notify();
            }
        }
    }

    pub fn navigate_active_pane(
        &mut self,
        target: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = self
            .active_tab()
            .map(|t| t.model.active_pane)
            .unwrap_or(PaneSide::Left);
        self.navigate_pane(side, target, window, cx);
    }

    pub fn navigate_pane(
        &mut self,
        side: PaneSide,
        target: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_collapse_selection = None;
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let tab_id = tab.model.id;
        tab.model.active_pane = side;
        let current_sort = tab.model.pane(side).sort;
        let next_sort = self.resolve_sort_for_location(&target, current_sort);
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let pane = tab.model.pane_mut(side);
        let changed = pane.navigate_to(target.clone());
        if changed {
            pane.sort = next_sort;
        }
        let ui = tab.pane_ui_mut(side);
        ui.editing_address = false;
        let display = target.display_path();
        ui.address_input
            .update(cx, |s, cx| s.set_value(display, window, cx));
        ui.filter_input
            .update(cx, |s, cx| s.set_value("", window, cx));

        if changed {
            self.reload_pane_by_id(tab_id, side, cx);
            self.rebind_watcher(tab_id, side);
            self.save_session(Some(window));
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn go_back(&mut self, side: PaneSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let tab_id = tab.model.id;
        let prev_sort = tab.model.pane(side).sort;
        if let Some(loc) = tab.model.pane_mut(side).go_back() {
            let next_sort = self.resolve_sort_for_location(&loc, prev_sort);
            if let Some(tab) = self.active_tab_mut() {
                tab.model.pane_mut(side).sort = next_sort;
                let display = loc.display_path();
                let ui = tab.pane_ui_mut(side);
                ui.editing_address = false;
                ui.address_input
                    .update(cx, |s, cx| s.set_value(display, window, cx));
                ui.filter_input
                    .update(cx, |s, cx| s.set_value("", window, cx));
            }
            self.reload_pane_by_id(tab_id, side, cx);
            self.rebind_watcher(tab_id, side);
            self.save_session(Some(window));
            cx.notify();
        }
    }

    pub fn go_forward(&mut self, side: PaneSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let tab_id = tab.model.id;
        let prev_sort = tab.model.pane(side).sort;
        if let Some(loc) = tab.model.pane_mut(side).go_forward() {
            let next_sort = self.resolve_sort_for_location(&loc, prev_sort);
            if let Some(tab) = self.active_tab_mut() {
                tab.model.pane_mut(side).sort = next_sort;
                let display = loc.display_path();
                let ui = tab.pane_ui_mut(side);
                ui.editing_address = false;
                ui.address_input
                    .update(cx, |s, cx| s.set_value(display, window, cx));
                ui.filter_input
                    .update(cx, |s, cx| s.set_value("", window, cx));
            }
            self.reload_pane_by_id(tab_id, side, cx);
            self.rebind_watcher(tab_id, side);
            self.save_session(Some(window));
            cx.notify();
        }
    }

    pub fn go_up(&mut self, side: PaneSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let tab_id = tab.model.id;
        let prev_sort = tab.model.pane(side).sort;
        if let Some(loc) = tab.model.pane_mut(side).go_up() {
            let next_sort = self.resolve_sort_for_location(&loc, prev_sort);
            if let Some(tab) = self.active_tab_mut() {
                tab.model.pane_mut(side).sort = next_sort;
                let display = loc.display_path();
                let ui = tab.pane_ui_mut(side);
                ui.editing_address = false;
                ui.address_input
                    .update(cx, |s, cx| s.set_value(display, window, cx));
                ui.filter_input
                    .update(cx, |s, cx| s.set_value("", window, cx));
            }
            self.reload_pane_by_id(tab_id, side, cx);
            self.rebind_watcher(tab_id, side);
            self.save_session(Some(window));
            cx.notify();
        }
    }

    pub fn refresh_pane(&mut self, side: PaneSide, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_tab().map(|t| t.model.id) else {
            return;
        };
        let loc = self.active_tab().map(|t| t.model.pane(side).location.clone());
        self.invalidate_system_icons(cx);
        match loc {
            Some(Location::Home) => self.refresh_volumes(cx),
            Some(Location::DiskAnalyzer) => self.rescan_disk_analyzer(cx),
            Some(Location::Trash) => self.refresh_trash_items(cx),
            _ => self.reload_pane_by_id(tab_id, side, cx),
        }
    }

    fn reload_pane_by_id(&mut self, tab_id: Uuid, side: PaneSide, cx: &mut Context<Self>) {
        self.entry_double_click.reset();
        if let Some(prev_cancel) = self.folder_size_cancels.remove(&(tab_id, side)) {
            prev_cancel.store(true, Ordering::Relaxed);
        }
        let use_mft = self.settings.use_mft_service;
        let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) else {
            return;
        };
        let pane = tab.model.pane_mut(side);
        pane.load_generation = pane.load_generation.wrapping_add(1);
        let generation = pane.load_generation;
        let location = pane.location.clone();
        let sort = pane.sort;

        if matches!(
            location,
            Location::Home | Location::DiskAnalyzer | Location::Trash
        ) {
            pane.entries.clear();
            pane.filtered_indices.clear();
            pane.details_rows.clear();
            pane.selection.clear();
            pane.selected_bytes = 0;
            pane.loading = false;
            pane.error = None;
            if location == Location::Trash {
                self.refresh_trash_items(cx);
            } else {
                cx.notify();
            }
            return;
        }

        pane.loading = true;
        pane.error = None;
        let tx = self.bg_tx.clone();
        if let Location::Remote {
            connection_id,
            ref remote_path,
            ..
        } = location
        {
            let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
                    let p = tab.model.pane_mut(side);
                    p.loading = false;
                    p.error = Some("Saved network connection no longer exists.".to_string());
                }
                cx.notify();
                return;
            };
            let creds = self.resolve_remote_credentials(connection_id);
            let pool = self.remote_pool.clone();
            let rpath = remote_path.clone();
            tokio_runtime().spawn(async move {
                let result = pool.list_dir(&conn, &creds, &rpath).await.map(|mut entries| {
                    sort_entries(&mut entries, sort);
                    entries
                });
                let _ = tx.unbounded_send(BgEvent::DirectoryLoaded {
                    tab_id,
                    side,
                    generation,
                    sort,
                    result,
                });
            });
            cx.notify();
            return;
        }

        tokio_runtime().spawn(async move {
            let loc_clone = location.clone();
            let result = tokio::task::spawn_blocking(move || {
                let mut entries = match &loc_clone {
                    Location::Search { query, scope } => {
                        let cancel = AtomicBool::new(false);
                        execute_search(query, scope, use_mft, 1_000, &cancel).map(|r| r.entries)?
                    }
                    _ => texplorer_vfs::list_location(&loc_clone)?,
                };
                sort_entries(&mut entries, sort);
                Ok(entries)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Directory task panicked: {e}")));
            let _ = tx.unbounded_send(BgEvent::DirectoryLoaded {
                tab_id,
                side,
                generation,
                sort,
                result,
            });
        });
        cx.notify();
    }

    fn mark_fresh_disk_sizes(&mut self, path: &Path) {
        let expiry = Instant::now() + Duration::from_secs(5);
        self.fresh_disk_size_dirs.insert(path.to_path_buf(), expiry);
    }

    fn is_path_under_active_transfer(&self, path: &Path) -> bool {
        self.transfers.iter().any(|job| {
            !job.snapshot.status.is_terminal()
                && (is_same_or_descendant_path(path, &job.snapshot.target_dir)
                    || is_same_or_descendant_path(&job.snapshot.target_dir, path))
        })
    }

    fn spawn_folder_size_calculation(
        &mut self,
        tab_id: Uuid,
        side: PaneSide,
        generation: u64,
        folders: Vec<PathBuf>,
    ) {
        if let Some(prev) = self.folder_size_cancels.remove(&(tab_id, side)) {
            prev.store(true, Ordering::Relaxed);
        }
        let now = Instant::now();
        self.fresh_disk_size_dirs.retain(|_, exp| *exp > now);
        let force_disk = folders.iter().any(|folder| {
            self.is_path_under_active_transfer(folder)
                || self.fresh_disk_size_dirs.keys().any(|fresh| {
                    is_same_or_descendant_path(folder, fresh)
                        || is_same_or_descendant_path(fresh, folder)
                })
        });

        let cancel = Arc::new(AtomicBool::new(false));
        self.folder_size_cancels
            .insert((tab_id, side), Arc::clone(&cancel));
        let use_mft = self.settings.use_mft_service && !force_disk;
        let tx = self.bg_tx.clone();

        tokio_runtime().spawn(async move {
            let sizes = tokio::task::spawn_blocking(move || {
                resolve_folder_sizes(&folders, use_mft, &cancel)
            })
            .await
            .unwrap_or_default();
            if !sizes.is_empty() {
                let _ = tx.unbounded_send(BgEvent::FolderSizesReady {
                    tab_id,
                    side,
                    generation,
                    sizes,
                });
            }
        });
    }

    fn invalidate_folder_sizes_under(&mut self, dir: &Path) {
        self.folder_size_cache.retain(|k, _| {
            !is_same_or_descendant_path(k, dir) && !is_same_or_descendant_path(dir, k)
        });
    }

    fn rebind_watcher(&mut self, tab_id: Uuid, side: PaneSide) {
        let tx = self.bg_tx.clone();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) else {
            return;
        };
        let pane = tab.model.pane(side);
        let generation = pane.load_generation;
        let dir_opt = pane.location.as_local_path().map(|p| p.to_path_buf());
        let ui = tab.pane_ui_mut(side);
        ui.watcher = None;
        let Some(dir) = dir_opt else {
            return;
        };
        // Never block the GPUI main thread with synchronous SMB `is_dir()` / `CreateFileW`
        // network round-trips when attaching a directory watcher to a UNC share.
        if smb_share_root(&dir).is_some() {
            tokio_runtime().spawn(async move {
                let tx_ev = tx.clone();
                let watcher_opt = tokio::task::spawn_blocking(move || {
                    if !dir.is_dir() {
                        return None;
                    }
                    DirectoryWatcher::start(dir, move |ev| {
                        let _ = tx_ev.unbounded_send(BgEvent::DirectoryChanged {
                            tab_id,
                            side,
                            directory: ev.directory,
                        });
                    })
                    .ok()
                })
                .await
                .ok()
                .flatten();
                if let Some(watcher) = watcher_opt {
                    let _ = tx.unbounded_send(BgEvent::WatcherReady {
                        tab_id,
                        side,
                        generation,
                        watcher,
                    });
                }
            });
            return;
        }
        if dir.is_dir()
            && let Ok(watcher) = DirectoryWatcher::start(dir, move |ev| {
                let _ = tx.unbounded_send(BgEvent::DirectoryChanged {
                    tab_id,
                    side,
                    directory: ev.directory,
                });
            })
        {
            ui.watcher = Some(watcher);
        }
    }

    /// Updates `crumb_pin_end` after GPUI's native horizontal scroll listener moves the
    /// breadcrumb viewport so user scrolling leftward isn't overwritten on repaint while returning
    /// to the rightmost end automatically re-pins it for future resizes.
    pub fn unpin_pane_breadcrumbs(&mut self, side: PaneSide) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let ui = tab.pane_ui(side);
        let max_x: f32 = ui.crumb_scroll.max_offset().x.into();
        let curr_x: f32 = ui.crumb_scroll.offset().x.into();
        ui.crumb_pin_end
            .set(max_x <= 0.5 || curr_x <= -max_x + 0.5);
    }

    /// Scrolls a pane's breadcrumb viewport horizontally when wheel-scrolling over the empty
    /// right-side click zone of the address bar.
    pub fn scroll_pane_breadcrumbs(
        &mut self,
        side: PaneSide,
        ev: &ScrollEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let ui = tab.pane_ui(side);
        let max_x: f32 = ui.crumb_scroll.max_offset().x.into();
        if max_x <= 0.5 {
            return;
        }
        let delta = ev.delta.pixel_delta(window.line_height());
        let raw_x: f32 = delta.x.into();
        let raw_y: f32 = delta.y.into();
        let dx = if raw_x.abs() > 0.01 { raw_x } else { raw_y };
        if dx.abs() <= 0.01 {
            return;
        }
        let curr_x: f32 = ui.crumb_scroll.offset().x.into();
        let (next_x, pinned_end) = compute_breadcrumb_scroll_offset(curr_x, max_x, dx);
        ui.crumb_pin_end.set(pinned_end);
        ui.crumb_scroll.set_offset(Point {
            x: px(next_x),
            y: px(0.),
        });
        cx.stop_propagation();
        cx.notify();
    }

    pub fn begin_edit_address(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.model.active_pane = side;
        let display = tab.model.pane(side).location.display_path();
        let ui = tab.pane_ui_mut(side);
        ui.editing_address = true;
        let input = ui.address_input.clone();
        input.update(cx, |s, cx| {
            s.set_value(display, window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    fn commit_address_input(
        &mut self,
        tab_id: Uuid,
        side: PaneSide,
        raw: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
            tab.pane_ui_mut(side).editing_address = false;
        }
        if let Some(parsed) = parse_network_uri(raw) {
            if parsed.protocol == NetworkProtocol::Smb {
                self.navigate_pane(
                    side,
                    Location::local(resolve_smb_local_path(&parsed.host)),
                    window,
                    cx,
                );
                return;
            }
            if let Some(existing) = self
                .settings
                .network_connections
                .iter()
                .find(|c| {
                    c.protocol == parsed.protocol
                        && c.host.eq_ignore_ascii_case(&parsed.host)
                        && c.port == parsed.port
                        && (parsed.username.is_empty()
                            || c.username.eq_ignore_ascii_case(&parsed.username))
                })
                .cloned()
            {
                let loc = Location::remote(
                    existing.id,
                    existing.display_name(),
                    existing.protocol,
                    parsed.remote_path,
                );
                self.navigate_pane(side, loc, window, cx);
                return;
            }
            self.open_network_connect_modal(None, Some(parsed), window, cx);
            return;
        }
        if let Some(mut target) = Location::parse_user_input(raw) {
            if let Some(local) = target.as_local_path() {
                // Skip synchronous `exists()` / `is_file()` on SMB UNC shares so the UI thread
                // switches immediately into the loading canvas without stalling on network I/O.
                if smb_share_root(local).is_none() {
                    if !local.exists() {
                        self.show_toast(
                            format!("Path not found: {}", local.display()),
                            ToastKind::Error,
                            window,
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                    if local.is_file() && is_supported_archive(local) {
                        target = Location::archive(local, "");
                    }
                }
            }
            self.navigate_pane(side, target, window, cx);
        } else {
            cx.notify();
        }
    }

    fn cancel_address_edit(
        &mut self,
        tab_id: Uuid,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
            let display = tab.model.pane(side).location.display_path();
            let ui = tab.pane_ui_mut(side);
            if ui.editing_address {
                ui.editing_address = false;
                ui.address_input
                    .update(cx, |s, cx| s.set_value(display, window, cx));
                cx.notify();
            }
        }
    }

    fn update_pane_filter(
        &mut self,
        tab_id: Uuid,
        side: PaneSide,
        query: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.model.id == tab_id) {
            let pane = tab.model.pane_mut(side);
            if pane.quick_filter != query {
                pane.quick_filter = query;
                pane.rebuild_filter();
                cx.notify();
            }
        }
    }

    pub fn clear_pane_filter(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.model.pane_mut(side).quick_filter.clear();
        tab.model.pane_mut(side).rebuild_filter();
        tab.pane_ui_mut(side)
            .filter_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    pub fn set_pane_view_mode(&mut self, side: PaneSide, mode: ViewMode, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab_mut() {
            tab.model.pane_mut(side).view_mode = mode;
            self.save_session(None);
            cx.notify();
        }
    }

    pub fn toggle_hidden_for_pane(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab_mut() {
            let pane = tab.model.pane_mut(side);
            pane.show_hidden = !pane.show_hidden;
            pane.rebuild_filter();
            self.save_session(None);
            cx.notify();
        }
    }

    pub fn resolve_sort_for_location(&self, loc: &Location, current_sort: SortSpec) -> SortSpec {
        if self.settings.remember_folder_sort && location_sort_key(loc).is_some() {
            self.folder_sorts.resolve(loc)
        } else {
            current_sort
        }
    }

    pub fn current_folder_has_custom_sort(&self, side: PaneSide) -> bool {
        if !self.settings.remember_folder_sort {
            return false;
        }
        self.active_tab()
            .is_some_and(|tab| self.folder_sorts.has_override(&tab.model.pane(side).location))
    }

    fn sync_sort_across_matching_panes(&mut self, loc: &Location, sort: SortSpec) {
        let Some(target_key) = location_sort_key(loc) else {
            return;
        };
        for tab in &mut self.tabs {
            if location_sort_key(&tab.model.left.location).as_deref() == Some(target_key.as_str())
                && tab.model.left.sort != sort
            {
                tab.model.left.sort = sort;
                tab.model.left.resort();
            }
            if let Some(right) = tab.model.right.as_mut()
                && location_sort_key(&right.location).as_deref() == Some(target_key.as_str())
                && right.sort != sort
            {
                right.sort = sort;
                right.resort();
            }
        }
    }

    pub fn toggle_sort_column(
        &mut self,
        side: PaneSide,
        column: SortColumn,
        cx: &mut Context<Self>,
    ) {
        let updated = if let Some(tab) = self.active_tab_mut() {
            let pane = tab.model.pane_mut(side);
            pane.sort.toggle_column(column);
            pane.resort();
            Some((pane.location.clone(), pane.sort))
        } else {
            None
        };
        if let Some((loc, new_sort)) = updated {
            if self.settings.remember_folder_sort {
                self.folder_sorts.set(&loc, new_sort);
                let _ = self.folder_sorts.save();
                self.sync_sort_across_matching_panes(&loc, new_sort);
            }
            self.save_session(None);
            cx.notify();
        }
    }

    pub fn toggle_sort_folders_first(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let updated = if let Some(tab) = self.active_tab_mut() {
            let pane = tab.model.pane_mut(side);
            pane.sort.folders_first = !pane.sort.folders_first;
            pane.resort();
            Some((pane.location.clone(), pane.sort))
        } else {
            None
        };
        if let Some((loc, new_sort)) = updated {
            if self.settings.remember_folder_sort {
                self.folder_sorts.set(&loc, new_sort);
                let _ = self.folder_sorts.save();
                self.sync_sort_across_matching_panes(&loc, new_sort);
            }
            self.save_session(None);
            cx.notify();
        }
    }

    pub fn reset_current_folder_sort(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let loc = self
            .active_tab()
            .map(|t| t.model.pane(side).location.clone());
        if let Some(loc) = loc {
            self.folder_sorts.reset(&loc);
            let _ = self.folder_sorts.save();
            if let Some(tab) = self.active_tab_mut() {
                let pane = tab.model.pane_mut(side);
                pane.sort = SortSpec::default();
                pane.resort();
            }
            self.sync_sort_across_matching_panes(&loc, SortSpec::default());
            self.save_session(None);
            self.set_toast_simple(i18n::tr("sort.folder_sort_reset_toast"), ToastKind::Info, cx);
            cx.notify();
        }
    }

    pub fn reset_all_folder_sorts(&mut self, cx: &mut Context<Self>) {
        self.folder_sorts.clear();
        let _ = self.folder_sorts.save();
        for tab in &mut self.tabs {
            if location_sort_key(&tab.model.left.location).is_some()
                && tab.model.left.sort != SortSpec::default()
            {
                tab.model.left.sort = SortSpec::default();
                tab.model.left.resort();
            }
            if let Some(right) = tab.model.right.as_mut()
                && location_sort_key(&right.location).is_some()
                && right.sort != SortSpec::default()
            {
                right.sort = SortSpec::default();
                right.resort();
            }
        }
        self.save_session(None);
        self.set_toast_simple(
            i18n::tr("sort.folder_sorts_cleared_toast"),
            ToastKind::Info,
            cx,
        );
        cx.notify();
    }

    pub fn toggle_remember_folder_sort(&mut self, cx: &mut Context<Self>) {
        self.settings.remember_folder_sort = !self.settings.remember_folder_sort;
        let _ = self.settings.save();
        if self.settings.remember_folder_sort {
            for tab in &mut self.tabs {
                if location_sort_key(&tab.model.left.location).is_some() {
                    let target_sort = self.folder_sorts.resolve(&tab.model.left.location);
                    if tab.model.left.sort != target_sort {
                        tab.model.left.sort = target_sort;
                        tab.model.left.resort();
                    }
                }
                if let Some(right) = tab.model.right.as_mut()
                    && location_sort_key(&right.location).is_some()
                {
                    let target_sort = self.folder_sorts.resolve(&right.location);
                    if right.sort != target_sort {
                        right.sort = target_sort;
                        right.resort();
                    }
                }
            }
        }
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus
                .tx
                .unbounded_send(AppCommand::SyncRememberFolderSort(
                    self.settings.remember_folder_sort,
                ));
        }
        cx.notify();
    }

    pub fn set_language(&mut self, language: String, cx: &mut Context<Self>) {
        let normalized = if language.trim().eq_ignore_ascii_case("auto") {
            "auto".to_string()
        } else {
            i18n::match_supported_locale(&language).to_string()
        };
        self.settings.language = normalized.clone();
        let resolved = i18n::apply_language_setting(&normalized);
        let _ = self.settings.save();
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus
                .tx
                .unbounded_send(AppCommand::SyncLanguage(normalized.clone()));
        }
        let display_name = if normalized == "auto" {
            i18n::tr("settings.lang_system_option")
        } else {
            i18n::language_info(resolved).native_name.to_string()
        };
        self.set_toast_simple(
            i18n::tr1("settings.lang_changed_toast", "name", display_name),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub fn handle_entry_left_click(
        &mut self,
        side: PaneSide,
        vis_idx: usize,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entry_claimed_mouse_down = true;
        self.marquee = None;
        self.context_menu = None;
        let has_selection_modifiers = ev.modifiers.shift || ev.modifiers.control;
        let clicked_entry = self
            .active_tab()
            .and_then(|tab| tab.model.pane(side).visible_entry(vis_idx))
            .map(|e| (e.location.clone(), e.is_dir()));
        let is_double_click = clicked_entry.as_ref().is_some_and(|(loc, _)| {
            self.entry_double_click.register_click(
                (side, loc.clone()),
                ev.click_count,
                has_selection_modifiers,
            )
        });
        if clicked_entry.is_none() {
            self.entry_double_click.reset();
        }
        let (open_target, next_pending_collapse) = {
            let Some(tab) = self.active_tab_mut() else {
                return;
            };
            let tab_id = tab.model.id;
            tab.model.active_pane = side;
            let pane = tab.model.pane_mut(side);
            if is_double_click {
                pane.selection.select_only(vis_idx);
                pane.recompute_selection_bytes();
                (clicked_entry, None)
            } else {
                let defer_collapse = apply_entry_left_mouse_down_selection(
                    &mut pane.selection,
                    vis_idx,
                    ev.modifiers.shift,
                    ev.modifiers.control,
                );
                pane.recompute_selection_bytes();
                (None, defer_collapse.then_some((tab_id, side, vis_idx)))
            }
        };
        self.pending_collapse_selection = next_pending_collapse;

        self.focus_handle.focus(window, cx);
        if let Some((loc, is_dir)) = open_target {
            self.open_location_or_file(loc, is_dir, window, cx);
        } else {
            self.sync_preview_for_selection(cx);
            cx.notify();
        }
    }

    /// Estimates the available inner width (in logical px) of a single explorer pane for
    /// responsive Home and Grid column counts.
    pub fn estimated_pane_width(&self, split_enabled: bool) -> f32 {
        let mut width = self
            .last_window_geometry
            .as_ref()
            .map(|g| g.width)
            .unwrap_or(1280.0)
            .max(640.0);
        if self.settings.show_sidebar {
            width -= 256.0;
        }
        if self.settings.show_inspector {
            width -= 320.0;
        }
        if split_enabled {
            width *= 0.5;
        }
        width.max(260.0)
    }

    /// Active UI scale multiplier derived from `settings.ui_scale_pct` (`0.75..=1.50`).
    #[inline]
    pub fn ui_scale_factor(&self) -> f32 {
        f32::from(self.settings.ui_scale_pct.clamp(75, 150)) / 100.0
    }

    /// Scaled Details row height in logical pixels (matches `views.rs` & marquee hit-testing).
    #[inline]
    pub fn details_row_height(&self) -> f32 {
        (32.0 * self.ui_scale_factor()).round().clamp(26.0, 48.0)
    }

    /// Scaled Compact row height in logical pixels (matches `views.rs` & marquee hit-testing).
    #[inline]
    pub fn compact_row_height(&self) -> f32 {
        (28.0 * self.ui_scale_factor()).round().clamp(22.0, 42.0)
    }

    /// Grid row height in logical pixels derived from `settings.grid_item_size`.
    #[inline]
    pub fn grid_row_height(&self) -> f32 {
        (f32::from(self.settings.grid_item_size.clamp(80, 180)) + 28.0).round()
    }

    /// Computes responsive column count for Grid view based on window & split layout.
    pub fn grid_view_columns(&self, split_enabled: bool) -> usize {
        let inner = (self.estimated_pane_width(split_enabled) - 24.0).max(160.0);
        let cell = f32::from(self.settings.grid_item_size.clamp(80, 180)) + 26.0;
        ((inner / cell).floor() as usize).clamp(2, 12)
    }

    /// Starts rubber-band drag selection when left-clicking empty background inside a file list.
    pub fn begin_marquee_selection(
        &mut self,
        side: PaneSide,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if std::mem::take(&mut self.entry_claimed_mouse_down) {
            return;
        }
        self.pending_collapse_selection = None;
        self.entry_double_click.reset();
        self.context_menu = None;
        self.focus_handle.focus(window, cx);

        let show_scrollbar = self.settings.show_file_list_scrollbar;
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.model.active_pane = side;
        let tab_id = tab.model.id;
        let additive = ev.modifiers.control;

        let (bounds_y, scroll_y) = {
            let state = tab.pane_ui(side).scroll_handle.0.borrow();
            let bounds = state.base_handle.bounds();
            let max_y = state.base_handle.max_offset().y;
            if show_scrollbar
                && max_y > px(0.)
                && f32::from(ev.position.x) >= f32::from(bounds.right()) - FILE_LIST_SCROLLBAR_STRIP_PX
            {
                return;
            }
            let by: f32 = bounds.origin.y.into();
            let sy: f32 = state.base_handle.offset().y.into();
            (by, sy)
        };

        let pane = tab.model.pane_mut(side);
        let initial_selection: Vec<usize> = if additive {
            pane.selection.selected.iter().copied().collect()
        } else {
            pane.selection.clear();
            pane.recompute_selection_bytes();
            Vec::new()
        };

        let origin_x: f32 = ev.position.x.into();
        let origin_y: f32 = ev.position.y.into();

        self.marquee = Some(MarqueeSelection {
            tab_id,
            side,
            origin_x,
            origin_y,
            origin_content_y: origin_y - bounds_y - scroll_y,
            current_x: origin_x,
            current_y: origin_y,
            active: false,
            additive,
            initial_selection,
        });

        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    /// Returns the live measured width (in logical px) of `side`, falling back to
    /// `estimated_pane_width` before the list's first layout pass.
    pub fn measured_pane_width(&self, side: PaneSide) -> f32 {
        let Some(tab) = self.active_tab() else {
            return self.estimated_pane_width(false);
        };
        let measured_w: f32 = tab
            .pane_ui(side)
            .scroll_handle
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .width
            .into();
        if measured_w > 60.0 {
            measured_w
        } else {
            self.estimated_pane_width(tab.model.split_enabled)
        }
    }

    /// Returns the clamped `(name, modified, type, size)` column widths for Details view.
    /// `name` is `None` when `details_col_name == 0` (auto-fit to remaining pane width).
    pub fn details_column_widths(&self) -> (Option<f32>, f32, f32, f32) {
        let name = (self.settings.details_col_name > 0).then(|| {
            f32::from(self.settings.details_col_name).clamp(DETAILS_DRAG_MIN_NAME_PX, 2000.0)
        });
        (
            name,
            f32::from(self.settings.details_col_modified).clamp(96.0, 420.0),
            f32::from(self.settings.details_col_type).clamp(76.0, 420.0),
            f32::from(self.settings.details_col_size).clamp(68.0, 300.0),
        )
    }

    /// Starts drag-resizing a Details view column divider (double-click resets all widths).
    pub fn begin_column_resize(
        &mut self,
        side: PaneSide,
        divider: ColumnDivider,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        if ev.click_count >= 2 {
            self.column_resize = None;
            self.settings.details_col_name = 0;
            self.settings.details_col_modified = 164;
            self.settings.details_col_type = 144;
            self.settings.details_col_size = 106;
            let _ = self.settings.save();
            cx.notify();
            return;
        }
        let (pref_name, pref_mod, pref_type, pref_size) = self.details_column_widths();
        let pane_w = self.measured_pane_width(side);
        let layout =
            compute_details_column_layout(pane_w, pref_name, pref_mod, pref_type, pref_size);
        let pane_avail_cols = (layout.avail_w - layout.min_gutter_w).max(DETAILS_DRAG_MIN_NAME_PX);
        self.column_resize = Some(ColumnResizeState {
            side,
            divider,
            start_x: ev.position.x.into(),
            pane_avail_cols,
            start_name: layout.name_w,
            start_modified: if layout.show_modified {
                layout.mod_w
            } else {
                pref_mod
            },
            start_type: if layout.show_type {
                layout.type_w
            } else {
                pref_type
            },
            start_size: if layout.show_size {
                layout.size_w
            } else {
                pref_size
            },
            show_modified: layout.show_modified,
            show_type: layout.show_type,
            show_size: layout.show_size,
            moved: false,
        });
        cx.notify();
    }

    /// Hands off an active local file drag to Windows native OLE (`SHDoDragDrop`) the moment
    /// the pointer crosses outside TExplorer's window bounds. Uses `on_drag_move` (capture phase,
    /// unbounded by element hitbox) so fast mouse movements out of the window into Chrome, Discord,
    /// Desktop, or Explorer ALWAYS trigger reliably.
    fn handle_entries_drag_move(
        &mut self,
        ev: &DragMoveEvent<DraggedEntries>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An internal or external drag has started; preserve the multi-selection instead of
        // collapsing to the clicked row on mouse-up.
        self.pending_collapse_selection = None;

        // On Linux (Wayland), GPUI handles native external file drags directly via
        // `external_drag_payload`; only Windows hands off to Win32 OLE `SHDoDragDrop` here.
        if !cfg!(target_os = "windows") {
            return;
        }
        if self.external_ole_drag_active || !ev.event.dragging() {
            return;
        }
        let vp = window.viewport_size();
        let x: f32 = ev.event.position.x.into();
        let y: f32 = ev.event.position.y.into();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        let outside_window = x <= 2.0 || y <= 2.0 || x >= vw - 2.0 || y >= vh - 2.0;
        if !outside_window {
            return;
        }
        let paths = ev.drag(cx).paths.clone();
        if paths.is_empty() {
            return;
        }

        cx.stop_active_drag(window);
        let hwnd_raw = HasWindowHandle::window_handle(window)
            .ok()
            .and_then(|wh| match wh.as_raw() {
                RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);
        self.external_ole_drag_active = true;
        cx.spawn(async move |weak, cx| {
            let outcome = start_native_file_drag(hwnd_raw, &paths);
            let _ = weak.update(cx, |this, cx| {
                this.external_ole_drag_active = false;
                this.entry_claimed_mouse_down = false;
                if matches!(outcome, Ok(NativeDragOutcome::Moved)) {
                    this.refresh_visible_panes(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Tracks rubber-band drag motion and Details column resize drag.
    fn handle_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backdrop_slider_dragging {
            if !ev.dragging() {
                self.backdrop_slider_dragging = false;
                let _ = self.settings.save();
                self.broadcast_appearance_sync(cx);
                cx.notify();
                return;
            }
            self.set_backdrop_opacity_from_position(ev.position.x, false, cx);
            return;
        }

        if self
            .video_playback
            .as_ref()
            .is_some_and(|v| v.dragging_volume)
        {
            if !ev.dragging() {
                if let Some(video) = self.video_playback.as_mut() {
                    video.dragging_volume = false;
                }
                let _ = self.settings.save();
                cx.notify();
                return;
            }
            self.video_set_volume_from_position(ev.position.x, false, cx);
            return;
        }

        if self.video_playback.as_ref().is_some_and(|v| v.scrubbing) {
            if !ev.dragging() {
                if let Some(video) = self.video_playback.as_mut() {
                    video.scrubbing = false;
                }
                cx.notify();
                return;
            }
            self.video_seek_to_position(ev.position.x, false, cx);
            return;
        }

        if let Some(resize) = self.column_resize.clone() {
            if !ev.dragging() {
                self.finish_column_resize(cx);
                return;
            }
            let curr_x: f32 = ev.position.x.into();
            let dx = curr_x - resize.start_x;
            if !resize.moved && dx.abs() < 1.0 {
                return;
            }
            if let Some(state) = self.column_resize.as_mut() {
                state.moved = true;
            }
            let (next_name, next_mod, next_type, next_size) =
                compute_column_resize_drag(&resize, dx);
            self.settings.details_col_name = next_name;
            self.settings.details_col_modified = next_mod;
            self.settings.details_col_type = next_type;
            self.settings.details_col_size = next_size;
            cx.notify();
            return;
        }
        if self.marquee.is_none() {
            return;
        }
        if !ev.dragging() {
            self.finish_marquee_selection(cx);
            return;
        }

        let curr_x: f32 = ev.position.x.into();
        let curr_y: f32 = ev.position.y.into();

        let (tab_id, side, origin_x, origin_content_y, additive, initial_selection) = {
            let Some(m) = self.marquee.as_mut() else {
                return;
            };
            m.current_x = curr_x;
            m.current_y = curr_y;
            if !m.active {
                if (curr_x - m.origin_x).abs() < 4.0 && (curr_y - m.origin_y).abs() < 4.0 {
                    return;
                }
                m.active = true;
            }
            (
                m.tab_id,
                m.side,
                m.origin_x,
                m.origin_content_y,
                m.additive,
                m.initial_selection.clone(),
            )
        };

        let split_enabled = self.active_tab().is_some_and(|t| t.model.split_enabled);
        let grid_cols = self.grid_view_columns(split_enabled);
        let details_row_h = self.details_row_height();
        let compact_row_h = self.compact_row_height();
        let grid_row_h = self.grid_row_height();
        let (col_name_w, col_mod_w, col_type_w, col_size_w) = self.details_column_widths();
        let details_pane_w = self.measured_pane_width(side);

        let Some(tab) = self.active_tab_mut() else {
            self.marquee = None;
            return;
        };
        if tab.model.id != tab_id {
            self.marquee = None;
            return;
        }

        let view_mode = tab.model.pane(side).view_mode;
        let total = tab.model.pane(side).filtered_indices.len();

        let (bounds_x, bounds_y, bounds_w, bounds_h, mut scroll_y) = {
            let state = tab.pane_ui(side).scroll_handle.0.borrow();
            let b = state.base_handle.bounds();
            let bx: f32 = b.origin.x.into();
            let by: f32 = b.origin.y.into();
            let bw: f32 = b.size.width.into();
            let bh: f32 = b.size.height.into();
            let sy: f32 = state.base_handle.offset().y.into();
            (bx, by, bw, bh, sy)
        };

        // Note: `UniformListScrollState::last_item_size.item` is the viewport size, NOT a single
        // row's height. Use the exact fixed `px(...)` row heights rendered by `views.rs`.
        let row_h = match view_mode {
            ViewMode::Details => details_row_h,
            ViewMode::Compact => compact_row_h,
            ViewMode::Grid => grid_row_h,
        };

        // Smooth edge auto-scroll when dragging above or below the list viewport.
        let details_row_total = tab.model.pane(side).details_rows.len();
        let total_rows = match view_mode {
            ViewMode::Grid => total.div_ceil(grid_cols.max(1)),
            ViewMode::Details => details_row_total,
            ViewMode::Compact => total,
        };
        let max_scroll = ((total_rows as f32) * row_h - bounds_h).max(0.0);
        if curr_y < bounds_y && scroll_y < 0.0 {
            scroll_y = (scroll_y + 18.0).min(0.0);
            let off = tab.pane_ui(side).scroll_handle.0.borrow().base_handle.offset();
            tab.pane_ui(side)
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(Point {
                    x: off.x,
                    y: px(scroll_y),
                });
        } else if curr_y > bounds_y + bounds_h && -scroll_y < max_scroll {
            scroll_y = (scroll_y - 18.0).max(-max_scroll);
            let off = tab.pane_ui(side).scroll_handle.0.borrow().base_handle.offset();
            tab.pane_ui(side)
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(Point {
                    x: off.x,
                    y: px(scroll_y),
                });
        }

        let start_local_x = origin_x - bounds_x;
        let curr_local_x = curr_x - bounds_x;
        let curr_content_y = curr_y - bounds_y - scroll_y;

        let rect_left = start_local_x.min(curr_local_x);
        let rect_right = start_local_x.max(curr_local_x);
        let rect_top = origin_content_y.min(curr_content_y);
        let rect_bottom = origin_content_y.max(curr_content_y);

        let row_x_bounds = match view_mode {
            ViewMode::Details => {
                let pane_w = if bounds_w > 60.0 {
                    bounds_w
                } else {
                    details_pane_w
                };
                let layout = compute_details_column_layout(
                    pane_w,
                    col_name_w,
                    col_mod_w,
                    col_type_w,
                    col_size_w,
                );
                (6.0, (6.0 + layout.total_cols_w + 20.0).min(bounds_w))
            }
            ViewMode::Compact => (6.0, (bounds_w - LIST_MARQUEE_GUTTER_PX).max(6.0)),
            ViewMode::Grid => (0.0, bounds_w),
        };

        let raw_hits = compute_marquee_hits(
            view_mode,
            if view_mode == ViewMode::Details {
                details_row_total
            } else {
                total
            },
            grid_cols,
            row_h,
            bounds_w,
            row_x_bounds,
            rect_left,
            rect_top,
            rect_right,
            rect_bottom,
        );

        let pane = tab.model.pane_mut(side);
        let hits: Vec<usize> = if view_mode == ViewMode::Details {
            raw_hits
                .into_iter()
                .filter_map(|display_row| match pane.details_rows.get(display_row).copied() {
                    Some(DetailsDisplayRow::Entry(vis_idx)) => Some(vis_idx),
                    _ => None,
                })
                .collect()
        } else {
            raw_hits
        };
        pane.selection.selected.clear();
        if additive {
            for idx in initial_selection {
                if idx < total {
                    pane.selection.selected.insert(idx);
                }
            }
        }
        for idx in &hits {
            pane.selection.selected.insert(*idx);
        }
        pane.selection.anchor = pane.selection.selected.iter().next().copied();
        pane.selection.cursor = hits.last().copied().or(pane.selection.anchor);
        pane.recompute_selection_bytes();
        cx.notify();
    }

    fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entry_claimed_mouse_down = false;
        if let Some((col_tab_id, col_side, col_idx)) = self.pending_collapse_selection.take()
            && !cx.has_active_drag()
            && !self.external_ole_drag_active
        {
            let collapsed = if let Some(tab) = self.active_tab_mut()
                && tab.model.id == col_tab_id
            {
                let pane = tab.model.pane_mut(col_side);
                if pane.visible_entry(col_idx).is_some() {
                    pane.selection.select_only(col_idx);
                    pane.recompute_selection_bytes();
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if collapsed {
                self.sync_preview_for_selection(cx);
                cx.notify();
            }
        }
        if self.backdrop_slider_dragging {
            self.backdrop_slider_dragging = false;
            let _ = self.settings.save();
            self.broadcast_appearance_sync(cx);
            cx.notify();
        }
        let mut save_video_prefs = false;
        if let Some(video) = self.video_playback.as_mut() {
            if video.scrubbing {
                video.scrubbing = false;
                cx.notify();
            }
            if video.dragging_volume {
                video.dragging_volume = false;
                save_video_prefs = true;
                cx.notify();
            }
        }
        if save_video_prefs {
            let _ = self.settings.save();
        }
        self.finish_column_resize(cx);
        self.finish_marquee_selection(cx);
    }

    fn finish_column_resize(&mut self, cx: &mut Context<Self>) {
        if let Some(resize) = self.column_resize.take() {
            if resize.moved {
                let _ = self.settings.save();
            }
            cx.notify();
        }
    }

    fn finish_marquee_selection(&mut self, cx: &mut Context<Self>) {
        if self.marquee.take().is_some() {
            self.sync_preview_for_selection(cx);
            cx.notify();
        }
    }

    /// Returns `(left, top, width, height)` in viewport-local pixels when a rubber-band selection
    /// box is actively being dragged inside `side`.
    pub fn active_marquee_rect(&self, side: PaneSide) -> Option<(f32, f32, f32, f32)> {
        let m = self.marquee.as_ref()?;
        if !m.active || m.side != side {
            return None;
        }
        let tab = self.active_tab()?;
        if tab.model.id != m.tab_id {
            return None;
        }
        let state = tab.pane_ui(side).scroll_handle.0.borrow();
        let b = state.base_handle.bounds();
        let bx: f32 = b.origin.x.into();
        let by: f32 = b.origin.y.into();
        let bw: f32 = b.size.width.into();
        let bh: f32 = b.size.height.into();
        if bw <= 0.0 || bh <= 0.0 {
            return None;
        }
        let scroll_y: f32 = state.base_handle.offset().y.into();

        let x1 = m.origin_x - bx;
        let x2 = m.current_x - bx;
        let y1 = m.origin_content_y + scroll_y;
        let y2 = m.current_y - by;

        let left = x1.min(x2).clamp(0.0, bw);
        let right = x1.max(x2).clamp(0.0, bw);
        let top = y1.min(y2).clamp(0.0, bh);
        let bottom = y1.max(y2).clamp(0.0, bh);
        if right <= left || bottom <= top {
            return None;
        }
        Some((left, top, right - left, bottom - top))
    }

    pub fn handle_entry_right_click(
        &mut self,
        side: PaneSide,
        vis_idx: usize,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.pending_collapse_selection = None;
        self.entry_double_click.reset();
        let entry_opt = {
            let Some(tab) = self.active_tab_mut() else {
                return;
            };
            tab.model.active_pane = side;
            let pane = tab.model.pane_mut(side);
            if !pane.selection.contains(vis_idx) {
                pane.selection.select_only(vis_idx);
                pane.recompute_selection_bytes();
            }
            pane.visible_entry(vis_idx).cloned()
        };

        self.sync_preview_for_selection(cx);

        // By default Shift + Right Click invokes the native Windows Shell menu directly.
        // When `native_context_menu_default` is enabled, Right Click and Shift + Right Click swap.
        if ev.modifiers.shift ^ self.settings.native_context_menu_default {
            let paths = self.selected_local_paths(side);
            if !paths.is_empty() {
                self.show_native_windows_menu(paths, cx);
                return;
            }
        }

        if let Some(entry) = entry_opt {
            self.open_context_menu(ev.position, ContextMenuTarget::Entry { side, entry }, cx);
        }
    }

    pub fn open_pane_bg_context_menu(
        &mut self,
        side: PaneSide,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let loc_opt = self
            .active_tab()
            .map(|t| t.model.pane(side).location.clone());
        match loc_opt {
            Some(Location::Local(directory)) => {
                self.set_active_pane(side, cx);
                if ev.modifiers.shift ^ self.settings.native_context_menu_default {
                    self.context_menu = None;
                    self.show_native_windows_bg_menu(directory, cx);
                    return;
                }
                self.open_context_menu(
                    ev.position,
                    ContextMenuTarget::PaneBackground { side, directory },
                    cx,
                );
            }
            Some(Location::Remote {
                connection_id,
                remote_path,
                ..
            }) => {
                self.set_active_pane(side, cx);
                self.open_context_menu(
                    ev.position,
                    ContextMenuTarget::RemotePaneBackground {
                        side,
                        connection_id,
                        remote_path,
                    },
                    cx,
                );
            }
            _ => {}
        }
    }

    pub fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        target: ContextMenuTarget,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = Some(ContextMenuState { position, target });
        cx.notify();
    }

    pub fn dismiss_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn open_location_or_file(
        &mut self,
        location: Location,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_dir || matches!(location, Location::Home) {
            self.navigate_active_pane(location, window, cx);
        } else if let Some(path) = location.as_local_path() {
            if let Some(ref picker) = self.file_picker {
                if !picker.options.directory && !picker.options.save {
                    self.emit_file_picker_result(vec![path.to_path_buf()]);
                    return;
                }
                if picker.options.save
                    && let Some(ref input) = picker.save_input
                    && let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned())
                {
                    input.update(cx, |s, cx| s.set_value(name, window, cx));
                    cx.notify();
                    return;
                }
            }
            if is_supported_archive(path) {
                self.navigate_active_pane(Location::archive(path, ""), window, cx);
            } else {
                // Run ShellExecuteW off the GPUI UI thread so Win32 COM never pumps nested
                // messages while GPUI holds a mutable App borrow.
                let path_owned = path.to_path_buf();
                let tx = self.bg_tx.clone();
                tokio_runtime().spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        open_item(&path_owned).map(|()| None)
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("Failed opening item: {e}")));
                    let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                        result,
                        refresh_side: None,
                    });
                });
            }
        } else if let Location::Archive { archive_path, .. } = location {
            self.toggle_quicklook(cx);
            if self.quicklook_open
                && matches!(
                    &self.preview_payload,
                    PreviewPayload::Unsupported { reason } if reason.starts_with("Encrypted archive")
                )
            {
                self.open_archive_password_prompt(
                    archive_path,
                    ArchivePasswordRetry::Preview,
                    window,
                    cx,
                );
            }
        } else if let Location::Remote {
            connection_id,
            remote_path,
            ..
        } = location
        {
            self.open_remote_file_cached(connection_id, remote_path, window, cx);
        }
    }

    // --- Phase 2: Clipboard (CF_HDROP), Drag & Drop, Transfer Queue, Conflicts, Undo/Redo, QuickLook ---

    pub fn copy_or_cut_selected(
        &mut self,
        side: PaneSide,
        is_cut: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selected_local_paths(side);
        if paths.is_empty() {
            return;
        }
        match set_clipboard_files(&paths, is_cut) {
            Ok(()) => {
                self.cut_paths.clear();
                if is_cut {
                    self.cut_paths.extend(paths.iter().cloned());
                }
                let verb = if is_cut { "Cut" } else { "Copied" };
                let msg = if paths.len() == 1 {
                    format!("{verb} 1 item to clipboard")
                } else {
                    format!("{verb} {} items to clipboard", paths.len())
                };
                self.show_toast(msg, ToastKind::Success, window, cx);
            }
            Err(err) => self.show_toast(err, ToastKind::Error, window, cx),
        }
    }

    pub fn paste_clipboard_into(
        &mut self,
        dest_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match get_clipboard_files() {
            Ok(Some(clip)) => {
                let kind = if clip.is_cut {
                    TransferKind::Move
                } else {
                    TransferKind::Copy
                };
                let effective = filter_effective_transfer_sources(kind, clip.paths, &dest_dir, false);
                if effective.is_empty() {
                    if clip.is_cut && !self.cut_paths.is_empty() {
                        self.cut_paths.clear();
                        cx.notify();
                    }
                    return;
                }
                self.enqueue_transfer(kind, effective, dest_dir, cx);
            }
            Ok(None) => {
                self.show_toast("Clipboard does not contain files.", ToastKind::Info, window, cx);
            }
            Err(err) => self.show_toast(err, ToastKind::Error, window, cx),
        }
    }

    pub fn copy_or_move_to_opposite_pane(
        &mut self,
        side: PaneSide,
        is_move: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((split_enabled, dest_loc)) = self.active_tab().map(|tab| {
            let opposite = side.opposite();
            (
                tab.model.split_enabled,
                tab.model.pane(opposite).location.clone(),
            )
        }) else {
            return;
        };

        if !split_enabled {
            let split_key = self
                .settings
                .primary_shortcut_display(ShortcutAction::ToggleSplitPane)
                .unwrap_or_else(|| "Ctrl+\\".to_string());
            self.show_toast(
                format!("Open Dual Pane ({split_key}) to copy or move to the opposite pane."),
                ToastKind::Info,
                window,
                cx,
            );
            return;
        }

        let paths = self.selected_local_paths(side);
        if paths.is_empty() {
            self.show_toast(
                "Select one or more local files or folders first.",
                ToastKind::Info,
                window,
                cx,
            );
            return;
        }

        let opposite = side.opposite();
        match dest_loc {
            Location::Local(dest_dir) => {
                let kind = if is_move {
                    TransferKind::Move
                } else {
                    TransferKind::Copy
                };
                let effective = filter_effective_transfer_sources(kind, paths, &dest_dir, true);
                if effective.is_empty() {
                    let msg = if is_move {
                        "Selected items are already in the opposite folder (or cannot be moved into themselves)."
                    } else {
                        "Cannot copy a folder into itself."
                    };
                    self.show_toast(msg, ToastKind::Info, window, cx);
                    return;
                }
                self.enqueue_transfer(kind, effective, dest_dir, cx);
            }
            Location::Remote { .. } if !is_move => {
                self.handle_dropped_paths_into_pane(opposite, paths, window, cx);
            }
            Location::Remote { .. } => {
                self.show_toast(
                    "Moving directly to a remote server is not supported yet — use Copy to Opposite Pane to upload.",
                    ToastKind::Info,
                    window,
                    cx,
                );
            }
            _ => {
                self.show_toast(
                    "Open a local folder in the opposite pane as the destination.",
                    ToastKind::Info,
                    window,
                    cx,
                );
            }
        }
    }

    pub fn handle_dropped_paths_into_pane(
        &mut self,
        side: PaneSide,
        sources: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_dropped_paths_into_pane_with_cleanup(side, sources, None, window, cx);
    }

    fn handle_dropped_paths_into_pane_with_cleanup(
        &mut self,
        side: PaneSide,
        sources: Vec<PathBuf>,
        stage_dir: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            Self::cleanup_stage_dir_async(stage_dir);
            return;
        }
        let Some(Location::Remote {
            connection_id,
            remote_path,
            ..
        }) = self.active_tab().map(|t| t.model.pane(side).location.clone())
        else {
            Self::cleanup_stage_dir_async(stage_dir);
            return;
        };
        let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
            Self::cleanup_stage_dir_async(stage_dir);
            return;
        };
        let files: Vec<PathBuf> = sources.into_iter().filter(|p| p.is_file()).collect();
        if files.is_empty() {
            Self::cleanup_stage_dir_async(stage_dir);
            self.show_toast(
                "Drop files to upload to the remote server.",
                ToastKind::Info,
                window,
                cx,
            );
            return;
        }
        let count = files.len();
        self.show_toast(
            format!("Uploading {count} file(s) to {}...", conn.display_name()),
            ToastKind::Info,
            window,
            cx,
        );
        let creds = self.resolve_remote_credentials(connection_id);
        let pool = self.remote_pool.clone();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let mut uploaded = 0usize;
            let mut first_err: Option<String> = None;
            for src in files {
                let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                    continue;
                };
                let target_remote = join_remote_path(&remote_path, &name);
                match pool.upload_file(&conn, &creds, &src, &target_remote).await {
                    Ok(_) => uploaded += 1,
                    Err(err) if first_err.is_none() => first_err = Some(err),
                    Err(_) => {}
                }
            }
            if let Some(dir) = stage_dir {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = std::fs::remove_dir_all(&dir);
                })
                .await;
            }
            let result = if let Some(err) = first_err {
                Err(err)
            } else {
                Ok(Some(format!("Uploaded {uploaded} file(s)")))
            };
            let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                result,
                refresh_side: Some(side),
            });
        });
    }

    pub fn handle_dropped_paths(
        &mut self,
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        force_copy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() || !dest_dir.is_dir() {
            return;
        }
        let kind = if force_copy || !same_volume(&sources[0], &dest_dir) {
            TransferKind::Copy
        } else {
            TransferKind::Move
        };
        let effective = filter_effective_transfer_sources(kind, sources, &dest_dir, true);
        if effective.is_empty() {
            return;
        }
        self.enqueue_transfer(kind, effective, dest_dir, cx);
        let _ = window;
    }

    fn enqueue_transfer(
        &mut self,
        kind: TransferKind,
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_transfer_with_cleanup(kind, sources, dest_dir, None, cx);
    }

    fn enqueue_transfer_with_cleanup(
        &mut self,
        kind: TransferKind,
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        cleanup_stage_dir: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let sources = filter_effective_transfer_sources(kind, sources, &dest_dir, false);
        if sources.is_empty() {
            Self::cleanup_stage_dir_async(cleanup_stage_dir);
            return;
        }
        let (xfer_tx, mut xfer_rx) = unbounded::<TransferEvent>();
        let (job_id, control) = spawn_transfer_job(kind, sources.clone(), dest_dir.clone(), xfer_tx);

        let title = if sources.len() == 1 {
            let name = sources[0]
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{} \"{name}\"", kind.verb_present())
        } else {
            format!("{} {} items", kind.verb_present(), sources.len())
        };

        self.transfers.push(TransferJobState {
            snapshot: TransferSnapshot {
                job_id,
                kind,
                title,
                target_dir: dest_dir,
                status: TransferStatus::Queued,
                files_done: 0,
                files_total: sources.len() as u64,
                bytes_done: 0,
                bytes_total: 0,
                speed_bytes_per_sec: 0.0,
                current_item: String::new(),
            },
            control,
            sources,
            cleanup_stage_dir,
        });

        let bg_tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            while let Some(ev) = xfer_rx.next().await {
                if bg_tx.unbounded_send(BgEvent::Transfer(ev)).is_err() {
                    break;
                }
            }
        });
        cx.notify();
    }

    pub fn toggle_pause_transfer(&mut self, job_id: Uuid, cx: &mut Context<Self>) {
        if let Some(job) = self.transfers.iter().find(|j| j.snapshot.job_id == job_id) {
            job.control.toggle_pause();
            cx.notify();
        }
    }

    pub fn cancel_transfer(&mut self, job_id: Uuid, cx: &mut Context<Self>) {
        if let Some(job) = self.transfers.iter().find(|j| j.snapshot.job_id == job_id) {
            job.control.cancel();
            cx.notify();
        }
    }

    pub fn dismiss_transfer(&mut self, job_id: Uuid, cx: &mut Context<Self>) {
        self.transfers.retain(|j| j.snapshot.job_id != job_id);
        cx.notify();
    }

    pub fn clear_finished_transfers(&mut self, cx: &mut Context<Self>) {
        self.transfers.retain(|j| !j.snapshot.status.is_terminal());
        cx.notify();
    }

    pub fn toggle_conflict_apply_all(&mut self, cx: &mut Context<Self>) {
        self.conflict_apply_to_all = !self.conflict_apply_to_all;
        cx.notify();
    }

    pub fn resolve_active_conflict(
        &mut self,
        resolution: ConflictResolution,
        cx: &mut Context<Self>,
    ) {
        if let Some(mut prompt) = self.conflict_queue.pop_front() {
            prompt.respond(ConflictDecision {
                resolution,
                apply_to_all: self.conflict_apply_to_all,
            });
            self.conflict_apply_to_all = false;
            cx.notify();
        }
    }

    pub fn undo_last_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.undo_busy {
            return;
        }
        let Some(action) = self.undo_history.pop_undo() else {
            self.show_toast("Nothing to undo.", ToastKind::Error, window, cx);
            return;
        };
        self.undo_busy = true;
        let tx = self.bg_tx.clone();
        // Run filesystem/Recycle Bin undo on a fresh OS thread so Win32 COM STA (`trash`)
        // never collides with an MTA apartment on a reused Tokio worker thread.
        if let Err(err) = std::thread::Builder::new()
            .name("texplorer-undo".to_string())
            .spawn(move || {
                let result = action.execute_undo();
                let _ = tx.unbounded_send(BgEvent::UndoRedoFinished {
                    is_undo: true,
                    action,
                    result,
                });
            })
        {
            self.undo_busy = false;
            self.show_toast(format!("Undo worker failed: {err}"), ToastKind::Error, window, cx);
        }
    }

    pub fn redo_last_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.undo_busy {
            return;
        }
        let Some(action) = self.undo_history.pop_redo() else {
            self.show_toast("Nothing to redo.", ToastKind::Error, window, cx);
            return;
        };
        self.undo_busy = true;
        let tx = self.bg_tx.clone();
        if let Err(err) = std::thread::Builder::new()
            .name("texplorer-redo".to_string())
            .spawn(move || {
                let result = action.execute_redo().map(Some);
                let _ = tx.unbounded_send(BgEvent::UndoRedoFinished {
                    is_undo: false,
                    action,
                    result,
                });
            })
        {
            self.undo_busy = false;
            self.show_toast(format!("Redo worker failed: {err}"), ToastKind::Error, window, cx);
        }
    }

    pub fn show_native_windows_menu(&mut self, paths: Vec<PathBuf>, _cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let (x, y) = cursor_screen_pos();
        let tx = self.bg_tx.clone();
        self.shell_worker
            .show_native_context_menu(paths, x, y, move |res| {
                let _ = tx.unbounded_send(BgEvent::NativeShellMenuDone(res));
            });
    }

    pub fn show_native_windows_bg_menu(&mut self, directory: PathBuf, _cx: &mut Context<Self>) {
        let (x, y) = cursor_screen_pos();
        let tx = self.bg_tx.clone();
        self.shell_worker
            .show_native_background_context_menu(directory, x, y, move |res| {
                let _ = tx.unbounded_send(BgEvent::NativeShellMenuDone(res));
            });
    }

    fn stop_video_playback(&mut self) {
        self.video_generation = self.video_generation.wrapping_add(1);
        if let Some(mut video) = self.video_playback.take() {
            video.handle.stop();
            if let Some(frame) = video.frame.take() {
                self.stale_gpu_images.push(frame);
            }
        }
    }

    fn sync_video_playback_for_quicklook(&mut self) {
        if !self.quicklook_open {
            self.stop_video_playback();
            return;
        }
        let target_video = self
            .active_tab()
            .and_then(|t| t.model.active_pane_ref().primary_selected_entry())
            .filter(|e| e.kind == FileKind::Video)
            .and_then(|e| e.location.as_local_path())
            .map(|p| p.to_path_buf());

        let Some(path) = target_video else {
            self.stop_video_playback();
            return;
        };

        if self
            .video_playback
            .as_ref()
            .is_some_and(|v| v.path == path)
        {
            return;
        }

        self.stop_video_playback();
        let generation = self.video_generation;
        let initial_vol = self.settings.quicklook_video_volume.min(100);
        let initial_muted = self.settings.quicklook_video_muted || initial_vol == 0;
        let options = VideoStartOptions {
            initial_muted,
            initial_volume: initial_vol as f64 / 100.0,
            loop_playback: true,
        };
        let tx = self.bg_tx.clone();
        match spawn_video_player(path.clone(), options, move |notify| {
            let _ = tx.unbounded_send(BgEvent::VideoNotify { generation, notify });
        }) {
            Ok(handle) => {
                self.video_playback = Some(VideoPlaybackState {
                    generation,
                    path,
                    handle,
                    frame: None,
                    position_secs: 0.0,
                    duration_secs: 0.0,
                    playing: false,
                    muted: initial_muted,
                    volume: initial_vol,
                    native_width: 0,
                    native_height: 0,
                    ready: false,
                    error: None,
                    scrubbing: false,
                    dragging_volume: false,
                    seek_bar_bounds: Rc::new(Cell::new(None)),
                    volume_bar_bounds: Rc::new(Cell::new(None)),
                });
            }
            Err(err) => {
                let _ = err;
            }
        }
    }

    pub fn video_toggle_play(&mut self, cx: &mut Context<Self>) {
        if let Some(video) = self.video_playback.as_mut() {
            video.handle.toggle_play();
            cx.notify();
        }
    }

    pub fn video_toggle_mute(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video_playback.as_mut() else {
            return;
        };
        if video.muted {
            let restored = if video.volume > 0 {
                video.volume.min(100)
            } else if self.settings.quicklook_video_volume > 0 {
                self.settings.quicklook_video_volume.min(100)
            } else {
                70
            };
            video.volume = restored;
            video.muted = false;
            video.handle.set_volume(restored as f64 / 100.0);
            video.handle.set_muted(false);
            self.settings.quicklook_video_volume = restored;
            self.settings.quicklook_video_muted = false;
        } else {
            video.muted = true;
            video.handle.set_muted(true);
            self.settings.quicklook_video_muted = true;
        }
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn video_set_volume_percent(
        &mut self,
        percent: u8,
        persist: bool,
        cx: &mut Context<Self>,
    ) {
        let vol = percent.min(100);
        let muted = vol == 0;
        if let Some(video) = self.video_playback.as_mut() {
            video.volume = vol;
            video.muted = muted;
            video.handle.set_volume(vol as f64 / 100.0);
            video.handle.set_muted(muted);
        }
        self.settings.quicklook_video_muted = muted;
        if vol > 0 {
            self.settings.quicklook_video_volume = vol;
        }
        if persist {
            let _ = self.settings.save();
        }
        cx.notify();
    }

    pub fn video_set_volume_from_position(
        &mut self,
        mouse_x: Pixels,
        start_drag: bool,
        cx: &mut Context<Self>,
    ) {
        let bounds = {
            let Some(video) = self.video_playback.as_mut() else {
                return;
            };
            if start_drag {
                video.dragging_volume = true;
            }
            video.volume_bar_bounds.get()
        };
        let Some(bounds) = bounds else {
            return;
        };
        let width: f32 = bounds.size.width.into();
        if width <= 1.0 {
            return;
        }
        let left: f32 = bounds.origin.x.into();
        let curr: f32 = mouse_x.into();
        let frac = ((curr - left) / width).clamp(0.0, 1.0);
        let percent = (frac * 100.0).round() as u8;
        self.video_set_volume_percent(percent, false, cx);
    }

    pub fn video_adjust_volume_step(&mut self, delta: i16, cx: &mut Context<Self>) {
        let Some(video) = self.video_playback.as_ref() else {
            return;
        };
        let effective = if video.muted { 0 } else { video.volume.min(100) };
        let next = (effective as i16 + delta).clamp(0, 100) as u8;
        self.video_set_volume_percent(next, true, cx);
    }

    pub fn video_seek_relative(&mut self, delta_secs: f64, cx: &mut Context<Self>) {
        if let Some(video) = self.video_playback.as_mut() {
            let max_t = video.duration_secs.max(0.0);
            let next = if max_t > 0.0 {
                (video.position_secs + delta_secs).clamp(0.0, max_t)
            } else {
                (video.position_secs + delta_secs).max(0.0)
            };
            video.position_secs = next;
            video.handle.seek(next);
            cx.notify();
        }
    }

    pub fn video_seek_to_position(
        &mut self,
        mouse_x: Pixels,
        start_scrub: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(video) = self.video_playback.as_mut() {
            if start_scrub {
                video.scrubbing = true;
            }
            let Some(bounds) = video.seek_bar_bounds.get() else {
                return;
            };
            let width: f32 = bounds.size.width.into();
            if width <= 1.0 || video.duration_secs <= 0.0 {
                return;
            }
            let left: f32 = bounds.origin.x.into();
            let curr: f32 = mouse_x.into();
            let frac = ((curr - left) / width).clamp(0.0, 1.0) as f64;
            let target = frac * video.duration_secs;
            video.position_secs = target;
            video.handle.seek(target);
            cx.notify();
        }
    }

    pub fn pdf_step_page(&mut self, delta: i32, cx: &mut Context<Self>) {
        let Some((current, page_count)) = (match &self.preview_payload {
            PreviewPayload::Pdf {
                page_index,
                page_count,
                loading_page,
                ..
            } => Some((loading_page.unwrap_or(*page_index), *page_count)),
            _ => None,
        }) else {
            return;
        };
        if page_count <= 1 {
            return;
        }
        let target = if delta >= 0 {
            current.saturating_add(delta as u32).min(page_count - 1)
        } else {
            current.saturating_sub(delta.unsigned_abs())
        };
        self.pdf_goto_page(target, cx);
    }

    pub fn pdf_goto_page(&mut self, target_page: u32, cx: &mut Context<Self>) {
        let Some(location) = self.preview_location.clone() else {
            return;
        };
        let (page_count, already_showing) = match &self.preview_payload {
            PreviewPayload::Pdf {
                page_index,
                page_count,
                loading_page,
                ..
            } => (
                *page_count,
                *page_index == target_page && loading_page.is_none(),
            ),
            _ => return,
        };
        if page_count == 0 || target_page >= page_count || already_showing {
            return;
        }

        if let Some((cached_img, w, h)) = self.pdf_page_cache.get(&target_page).cloned() {
            self.preview_payload = PreviewPayload::Pdf {
                image: cached_img,
                page_index: target_page,
                page_count,
                page_width: w,
                page_height: h,
                loading_page: None,
            };
            cx.notify();
            return;
        }

        if let PreviewPayload::Pdf {
            ref mut loading_page,
            ..
        } = self.preview_payload
        {
            if *loading_page == Some(target_page) {
                return;
            }
            *loading_page = Some(target_page);
        }
        cx.notify();

        let generation = self.preview_generation;
        let tx = self.bg_tx.clone();
        match location.clone() {
            Location::Local(path) => {
                tokio_runtime().spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        decode_pdf_page_from_path(&path, target_page, PDF_PREVIEW_MAX_DIM)
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("PDF render task failed: {e}")));
                    let _ = tx.unbounded_send(BgEvent::PdfPageReady {
                        generation,
                        location,
                        page_index: target_page,
                        result,
                    });
                });
            }
            Location::Archive {
                archive_path,
                inner_path,
            } => {
                tokio_runtime().spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        let (bytes, truncated) = texplorer_vfs::archive::read_archive_entry_bytes(
                            &archive_path,
                            &inner_path,
                            16 * 1024 * 1024,
                        )?;
                        if truncated {
                            return Err("Archived PDF exceeds 16 MiB inline limit.".to_string());
                        }
                        decode_pdf_page_from_bytes(&bytes, target_page, PDF_PREVIEW_MAX_DIM)
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("PDF render task failed: {e}")));
                    let _ = tx.unbounded_send(BgEvent::PdfPageReady {
                        generation,
                        location,
                        page_index: target_page,
                        result,
                    });
                });
            }
            Location::Remote {
                connection_id,
                remote_path,
                ..
            } => {
                let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
                    return;
                };
                let creds = self.resolve_remote_credentials(connection_id);
                let pool = self.remote_pool.clone();
                tokio_runtime().spawn(async move {
                    let result = match pool
                        .read_file_bytes(&conn, &creds, &remote_path, 12 * 1024 * 1024)
                        .await
                    {
                        Ok((bytes, false)) => tokio::task::spawn_blocking(move || {
                            decode_pdf_page_from_bytes(&bytes, target_page, PDF_PREVIEW_MAX_DIM)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("PDF render task failed: {e}"))),
                        Ok((_, true)) => Err("Remote PDF exceeds 12 MiB inline limit.".to_string()),
                        Err(err) => Err(err),
                    };
                    let _ = tx.unbounded_send(BgEvent::PdfPageReady {
                        generation,
                        location,
                        page_index: target_page,
                        result,
                    });
                });
            }
            _ => {}
        }
    }

    pub fn pdf_set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let clamped = zoom.clamp(1.0, 2.0);
        if (self.pdf_zoom - clamped).abs() > 0.001 {
            self.pdf_zoom = clamped;
            cx.notify();
        }
    }

    pub fn pdf_adjust_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.pdf_set_zoom(self.pdf_zoom + delta, cx);
    }

    pub fn toggle_quicklook(&mut self, cx: &mut Context<Self>) {
        if self.quicklook_open {
            self.quicklook_open = false;
            self.stop_video_playback();
            cx.notify();
            return;
        }
        let has_selection = self
            .active_tab()
            .and_then(|t| t.model.active_pane_ref().primary_selected_entry())
            .is_some();
        if has_selection {
            self.quicklook_open = true;
            self.context_menu = None;
            self.sync_preview_for_selection(cx);
            cx.notify();
        }
    }

    pub fn close_quicklook(&mut self, cx: &mut Context<Self>) {
        if self.quicklook_open {
            self.quicklook_open = false;
            self.stop_video_playback();
            cx.notify();
        }
    }

    pub fn copy_text_to_clipboard(&mut self, text: &str, notice: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        self.set_toast_simple(notice, ToastKind::Success, cx);
    }

    /// Copies a single path wrapped in double quotes (`"C:\path\file.ext"`), matching Windows Explorer's "Copy as path".
    pub fn copy_path_to_clipboard(&mut self, raw_path: &str, cx: &mut Context<Self>) {
        let quoted = quote_path_for_clipboard(raw_path);
        self.copy_text_to_clipboard(&quoted, "Path copied", cx);
    }

    /// Copies one or more local paths wrapped in double quotes (newline-separated for multi-select).
    pub fn copy_paths_to_clipboard(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let joined = format_quoted_paths_for_clipboard(paths);
        let notice = if paths.len() > 1 {
            format!("{} paths copied", paths.len())
        } else {
            "Path copied".to_string()
        };
        self.copy_text_to_clipboard(&joined, &notice, cx);
    }

    pub fn open_terminal_at(&mut self, path: &Path, _cx: &mut Context<Self>) {
        let path_owned = path.to_path_buf();
        let cmd = self.settings.terminal_command.clone();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                open_terminal_here(&path_owned, &cmd).map(|()| None)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Failed launching terminal: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
    }

    pub fn open_editor_at(&mut self, path: &Path, _cx: &mut Context<Self>) {
        let path_owned = path.to_path_buf();
        let cmd = self.settings.editor_command.clone();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                open_in_editor(&path_owned, &cmd).map(|()| None)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Failed launching editor: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
    }

    pub fn run_script_at(&mut self, path: &Path, elevated: bool, _cx: &mut Context<Self>) {
        let path_owned = path.to_path_buf();
        let terminal_cmd = self.settings.terminal_command.clone();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                run_script_file(&path_owned, elevated, &terminal_cmd).map(|()| None)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Failed running script: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
    }

    pub fn reveal_in_windows_explorer(&mut self, path: &Path, _cx: &mut Context<Self>) {
        let path_owned = path.to_path_buf();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                reveal_in_windows_explorer(&path_owned).map(|()| None)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Failed launching Windows Explorer: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
    }

    pub fn show_properties_for(&mut self, path: &Path, _cx: &mut Context<Self>) {
        let tx = self.bg_tx.clone();
        self.shell_worker.show_properties(path.to_path_buf(), move |res| {
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result: res.map(|()| None),
                refresh_side: None,
            });
        });
    }

    pub fn open_item_local(&self, path: PathBuf) {
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || open_item(&path).map(|()| None))
                .await
                .unwrap_or_else(|e| Err(format!("Failed opening item: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
    }

    pub fn open_with_for(&mut self, path: &Path, _cx: &mut Context<Self>) {
        if cfg!(target_os = "linux") {
            let path_owned = path.to_path_buf();
            let tx = self.bg_tx.clone();
            tokio_runtime().spawn(async move {
                let apps = tokio::task::spawn_blocking({
                    let p = path_owned.clone();
                    move || list_open_with_apps(&p)
                })
                .await
                .unwrap_or_default();
                let _ = tx.unbounded_send(BgEvent::OpenWithAppsLoaded {
                    path: path_owned,
                    apps,
                });
            });
            return;
        }
        let tx = self.bg_tx.clone();
        self.shell_worker.open_with(path.to_path_buf(), move |res| {
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result: res.map(|()| None),
                refresh_side: None,
            });
        });
    }

    pub fn launch_open_with_app(
        &mut self,
        app: DesktopAppEntry,
        path: PathBuf,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_modal(cx);
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                launch_with_desktop_app(&app, &path).map(|()| None)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Failed launching app: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
    }

    pub fn open_luks_unlock_prompt(
        &mut self,
        vol: LockedLuksVolume,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = vol.display_title();
        self.open_text_prompt(
            "Unlock Encrypted Volume",
            "Unlock & Mount",
            "",
            TextPromptKind::LuksUnlock {
                device: vol.device,
                label,
            },
            window,
            cx,
        );
    }

    pub fn confirm_file_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ref picker) = self.file_picker else {
            return;
        };
        let opts = picker.options.clone();
        let active_dir = self.active_tab().and_then(|t| {
            t.model
                .active_pane_ref()
                .location
                .as_local_path()
                .map(|p| p.to_path_buf())
        });
        let selected_entries: Vec<(PathBuf, bool)> = self
            .active_tab()
            .map(|t| {
                let pane = t.model.active_pane_ref();
                pane.selected_entries()
                    .into_iter()
                    .filter_map(|e| {
                        e.location
                            .as_local_path()
                            .map(|p| (p.to_path_buf(), e.is_dir()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        if opts.save {
            let Some(dir) = active_dir else {
                self.show_toast(
                    "Navigate to a local folder to save.",
                    ToastKind::Error,
                    window,
                    cx,
                );
                return;
            };
            let raw_name = picker
                .save_input
                .as_ref()
                .map(|inp| inp.read(cx).value().to_string())
                .unwrap_or_default();
            let trimmed = raw_name.trim();
            if trimmed.is_empty() {
                self.show_toast("Enter a file name to save.", ToastKind::Error, window, cx);
                return;
            }
            self.emit_file_picker_result(vec![dir.join(trimmed)]);
            return;
        }

        if opts.directory {
            let dirs: Vec<PathBuf> = selected_entries
                .iter()
                .filter(|(_, is_dir)| *is_dir)
                .map(|(p, _)| p.clone())
                .collect();
            if !dirs.is_empty() {
                let chosen = if opts.multiple {
                    dirs
                } else {
                    vec![dirs[0].clone()]
                };
                self.emit_file_picker_result(chosen);
            } else if let Some(dir) = active_dir {
                self.emit_file_picker_result(vec![dir]);
            } else {
                self.show_toast("Select a local folder.", ToastKind::Error, window, cx);
            }
            return;
        }

        let files: Vec<PathBuf> = selected_entries
            .into_iter()
            .filter(|(_, is_dir)| !*is_dir)
            .map(|(p, _)| p)
            .collect();
        if files.is_empty() {
            self.show_toast("Select one or more files.", ToastKind::Error, window, cx);
            return;
        }
        let chosen = if opts.multiple {
            files
        } else {
            vec![files[0].clone()]
        };
        self.emit_file_picker_result(chosen);
    }

    fn emit_file_picker_result(&self, paths: Vec<PathBuf>) {
        let output = paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(ref out_file) = self
            .file_picker
            .as_ref()
            .and_then(|p| p.options.output_file.clone())
        {
            let _ = std::fs::write(out_file, format!("{output}\n"));
        } else {
            println!("{output}");
        }
        std::process::exit(0);
    }

    pub fn cancel_file_picker(&self) {
        std::process::exit(1);
    }

    pub fn pin_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.settings.pin_folder(path) {
            let _ = self.settings.save();
            self.set_toast_simple("Pinned folder to sidebar", ToastKind::Success, cx);
        }
    }

    pub fn unpin_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.settings.unpin_folder(path) {
            let _ = self.settings.save();
            cx.notify();
        }
    }

    pub fn refresh_volumes(&mut self, cx: &mut Context<Self>) {
        self.volumes = list_volumes();
        self.locked_luks_volumes = list_locked_luks_volumes();
        self.known_folders = list_known_folders();
        self.wsl_distros = list_wsl_distros();
        cx.notify();
    }

    pub fn eject_removable_volume(
        &mut self,
        vol: VolumeInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if vol.kind != DriveKind::Removable {
            return;
        }
        let label = vol.display_name();
        let root = vol.root_path.clone();
        let root_match = root.clone();
        // Navigate all open tabs/panes off the volume and drop directory watchers before ejecting.
        self.leave_panes_matching(
            |loc| {
                loc.as_local_path()
                    .is_some_and(|p| path_is_within_volume(p, &root_match))
            },
            window,
            cx,
        );
        self.show_toast(
            i18n::tr1("toast.ejecting_drive", "drive", &label),
            ToastKind::Info,
            window,
            cx,
        );
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || eject_volume(&root))
                .await
                .unwrap_or_else(|e| Err(format!("Eject task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::VolumeEjectFinished { label, result });
        });
    }

    pub fn format_removable_volume(
        &mut self,
        vol: VolumeInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if vol.kind != DriveKind::Removable {
            return;
        }
        let label = vol.display_name();
        let root = vol.root_path.clone();
        let root_match = root.clone();
        // Release open watchers/panes on the volume so the OS formatter is not blocked by TExplorer.
        self.leave_panes_matching(
            |loc| {
                loc.as_local_path()
                    .is_some_and(|p| path_is_within_volume(p, &root_match))
            },
            window,
            cx,
        );
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || format_volume(&root))
                .await
                .unwrap_or_else(|e| Err(format!("Format task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::VolumeFormatFinished { label, result });
        });
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_ever_toggled = true;
        self.settings.show_sidebar = !self.settings.show_sidebar;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.inspector_ever_toggled = true;
        self.settings.show_inspector = !self.settings.show_inspector;
        let _ = self.settings.save();
        if self.settings.show_inspector {
            self.sync_preview_for_selection(cx);
        }
        cx.notify();
    }

    pub fn set_settings_category(&mut self, category: SettingsCategory, cx: &mut Context<Self>) {
        if self.settings_category != category {
            self.settings_category = category;
            self.recording_shortcut = None;
            self.shortcut_notice = None;
            cx.notify();
        }
    }

    fn commit_keybindings_change(&mut self, cx: &mut Context<Self>) {
        let _ = self.settings.save();
        crate::apply_workspace_keybindings(&self.settings, cx);
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus
                .tx
                .unbounded_send(AppCommand::SyncKeybindings(self.settings.keybindings.clone()));
        }
        cx.notify();
    }

    pub fn set_shortcuts_tab(&mut self, tab: ShortcutsSubTab, cx: &mut Context<Self>) {
        if self.shortcuts_tab != tab {
            self.shortcuts_tab = tab;
            self.recording_shortcut = None;
            self.shortcut_notice = None;
            cx.notify();
        }
    }

    pub fn begin_recording_shortcut(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !action.is_customizable() {
            return;
        }
        if self.recording_shortcut == Some(action) {
            self.recording_shortcut = None;
            self.shortcut_notice = None;
        } else {
            self.recording_shortcut = Some(action);
            self.shortcut_notice = None;
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub fn cancel_recording_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.recording_shortcut.take().is_some() {
            cx.notify();
        }
    }

    pub fn handle_recorded_keystroke(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(action) = self.recording_shortcut else {
            return;
        };
        let mods = keystroke.modifiers;
        let key_lower = keystroke.key.trim().to_ascii_lowercase();

        if key_lower == "escape" && !mods.control && !mods.alt && !mods.shift && !mods.platform {
            self.recording_shortcut = None;
            self.shortcut_notice = None;
            cx.notify();
            return;
        }

        let normalized = match normalize_live_keystroke(
            &keystroke.key,
            mods.control,
            mods.alt,
            mods.shift,
            mods.platform,
        ) {
            Ok(s) => s,
            Err(err) => {
                self.shortcut_notice = Some((SharedString::from(err), true));
                cx.notify();
                return;
            }
        };

        if !crate::is_valid_gpui_keystroke(&normalized, cx) {
            self.shortcut_notice = Some((
                SharedString::from(format!(
                    "Key \"{}\" is not supported as a shortcut.",
                    format_shortcut_display(&normalized)
                )),
                true,
            ));
            cx.notify();
            return;
        }

        match self.settings.assign_shortcut(action, &normalized) {
            Ok(conflict) => {
                self.recording_shortcut = None;
                let pretty = format_shortcut_display(&normalized);
                let msg = if let Some(prev_action) = conflict {
                    format!(
                        "Assigned {pretty} to {} (removed from {}).",
                        action.name(),
                        prev_action.name()
                    )
                } else {
                    format!("Assigned {pretty} to {}.", action.name())
                };
                self.shortcut_notice = Some((SharedString::from(msg), false));
                self.commit_keybindings_change(cx);
            }
            Err(err) => {
                self.shortcut_notice = Some((SharedString::from(err), true));
                cx.notify();
            }
        }
    }

    pub fn clear_shortcut_action(&mut self, action: ShortcutAction, cx: &mut Context<Self>) {
        if !action.is_customizable() {
            return;
        }
        self.recording_shortcut = None;
        self.settings.clear_shortcut(action);
        self.shortcut_notice = Some((
            SharedString::from(format!("Cleared shortcut for {}.", action.name())),
            false,
        ));
        self.commit_keybindings_change(cx);
    }

    pub fn reset_shortcut_action(&mut self, action: ShortcutAction, cx: &mut Context<Self>) {
        self.recording_shortcut = None;
        self.settings.reset_shortcut(action);
        self.shortcut_notice = Some((
            SharedString::from(format!(
                "Restored default shortcut for {}.",
                action.name()
            )),
            false,
        ));
        self.commit_keybindings_change(cx);
    }

    pub fn reset_all_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.recording_shortcut = None;
        self.settings.reset_all_shortcuts();
        self.shortcut_notice = Some((
            SharedString::from("Restored all shortcuts to Windows Default."),
            false,
        ));
        self.commit_keybindings_change(cx);
    }

    pub fn apply_shortcut_preset(&mut self, preset: ShortcutPreset, cx: &mut Context<Self>) {
        self.recording_shortcut = None;
        self.settings.apply_shortcut_preset(preset);
        self.shortcut_notice = Some((
            SharedString::from(format!("Applied \"{}\" shortcut preset.", preset.label())),
            false,
        ));
        self.commit_keybindings_change(cx);
    }

    pub fn open_settings_category(
        &mut self,
        category: SettingsCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_category = category;
        self.open_settings_modal(window, cx);
    }

    pub fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.system_is_dark = system_prefers_dark_mode();
        if self.settings.theme == ThemePreset::FilesSystem {
            let p = self.palette();
            apply_theme(p, &self.settings, cx);
            apply_backdrop_to_window(window, self.settings.window_backdrop, p.is_dark);
        }
        self.default_explorer_status = query_default_explorer_status();
        self.settings.start_minimized_with_windows = is_startup_prewarm_enabled();
        self.refresh_service_status(cx);
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.global_search = None;
        self.global_search_subs.clear();
        self.bulk_rename = None;
        self.bulk_rename_subs.clear();
        self.command_palette = None;
        self.command_palette_subs.clear();
        self.recording_shortcut = None;
        self.shortcut_notice = None;
        self.active_modal = Some(ActiveModal::Settings);
        cx.notify();
    }

    // --- Phase 3: Global Search (Ctrl+K), Background Folder Sizes & MFT Service Controls ---

    pub fn open_global_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.active_modal = None;
        self.recording_shortcut = None;
        self.shortcut_notice = None;
        self.modal_subs.clear();
        self.bulk_rename = None;
        self.bulk_rename_subs.clear();
        self.command_palette = None;
        self.command_palette_subs.clear();
        self.refresh_service_status(cx);

        let active_folder = self
            .active_tab()
            .and_then(|t| t.model.active_pane_ref().location.as_local_path())
            .map(|p| p.to_path_buf());
        let initial_scope = if self.service_install_state == IndexServiceInstallState::Running
            && self.settings.use_mft_service
        {
            SearchScope::Global
        } else if let Some(ref dir) = active_folder {
            SearchScope::Folder(dir.clone())
        } else {
            SearchScope::Global
        };

        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr("input.global_search_placeholder"))
        });
        input.update(cx, |s, cx| s.focus(window, cx));

        let sub = cx.subscribe_in(&input, window, |this, state, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::Change => {
                    let query = state.read(cx).value().to_string();
                    this.schedule_global_search(query, window, cx);
                }
                InputEvent::PressEnter { secondary, shift } => {
                    if *shift || *secondary {
                        this.open_global_search_in_tab(window, cx);
                    } else {
                        this.open_global_search_selected(window, cx);
                    }
                }
                _ => {}
            }
        });

        self.global_search_subs = vec![sub];
        self.global_search = Some(GlobalSearchState {
            input,
            scroll_handle: UniformListScrollHandle::new(),
            scope: initial_scope,
            active_folder,
            query_text: String::new(),
            results: Vec::new(),
            total_matches: 0,
            elapsed_ms: 0,
            from_mft: false,
            truncated: false,
            searching: false,
            selected_idx: 0,
            generation: 0,
            cancel_flag: Arc::new(AtomicBool::new(false)),
        });
        cx.notify();
    }

    pub fn close_global_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(gs) = self.global_search.take() {
            gs.cancel_flag.store(true, Ordering::Relaxed);
            self.global_search_subs.clear();
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub fn set_global_search_scope(&mut self, scope: SearchScope, cx: &mut Context<Self>) {
        let query = {
            let Some(gs) = self.global_search.as_mut() else {
                return;
            };
            if gs.scope == scope {
                return;
            }
            gs.scope = scope;
            gs.query_text.clone()
        };
        self.dispatch_global_search_now(query, cx);
    }

    fn schedule_global_search(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = {
            let Some(gs) = self.global_search.as_mut() else {
                return;
            };
            gs.cancel_flag.store(true, Ordering::Relaxed);
            gs.generation = gs.generation.wrapping_add(1);
            gs.query_text = query.clone();
            if query.trim().is_empty() {
                gs.results.clear();
                gs.total_matches = 0;
                gs.searching = false;
                cx.notify();
                return;
            }
            gs.searching = true;
            gs.generation
        };
        cx.notify();

        let delay_ms = if self.service_install_state == IndexServiceInstallState::Running
            && self.settings.use_mft_service
        {
            35
        } else {
            140
        };
        cx.spawn_in(window, async move |weak, cx| {
            smol_sleep(Duration::from_millis(delay_ms)).await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                let matches_gen = this
                    .global_search
                    .as_ref()
                    .is_some_and(|gs| gs.generation == generation);
                if matches_gen {
                    this.dispatch_global_search_now(query, cx);
                }
            });
        })
        .detach();
    }

    fn dispatch_global_search_now(&mut self, query: String, cx: &mut Context<Self>) {
        let (scope, generation, cancel) = {
            let Some(gs) = self.global_search.as_mut() else {
                return;
            };
            gs.cancel_flag.store(true, Ordering::Relaxed);
            if query.trim().is_empty() {
                gs.results.clear();
                gs.total_matches = 0;
                gs.searching = false;
                cx.notify();
                return;
            }
            gs.generation = gs.generation.wrapping_add(1);
            let cancel = Arc::new(AtomicBool::new(false));
            gs.cancel_flag = Arc::clone(&cancel);
            gs.searching = true;
            (gs.scope.clone(), gs.generation, cancel)
        };
        let use_mft = self.settings.use_mft_service;
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let outcome = tokio::task::spawn_blocking(move || {
                execute_search(&query, &scope, use_mft, 400, &cancel)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Search worker failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::GlobalSearchReady {
                generation,
                outcome,
            });
        });
        cx.notify();
    }

    pub fn move_global_search_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(gs) = self.global_search.as_mut() else {
            return;
        };
        let total = gs.results.len();
        if total == 0 {
            return;
        }
        let next = gs
            .selected_idx
            .saturating_add_signed(delta)
            .min(total.saturating_sub(1));
        if next != gs.selected_idx {
            gs.selected_idx = next;
            gs.scroll_handle
                .scroll_to_item(next, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub fn open_global_search_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.global_search.as_ref().and_then(|gs| {
            let entry = gs.results.get(gs.selected_idx)?;
            Some((entry.location.clone(), entry.is_dir()))
        });
        if let Some((loc, is_dir)) = target {
            self.close_global_search(window, cx);
            self.open_location_or_file(loc, is_dir, window, cx);
        }
    }

    pub fn open_global_search_in_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let req = self.global_search.as_ref().and_then(|gs| {
            let q = gs.query_text.trim();
            if q.is_empty() {
                None
            } else {
                Some(Location::Search {
                    query: q.to_string(),
                    scope: gs.scope.clone(),
                })
            }
        });
        if let Some(loc) = req {
            self.close_global_search(window, cx);
            if self.settings.show_tabs {
                self.open_new_tab(loc, window, cx);
            } else {
                self.navigate_active_pane(loc, window, cx);
            }
        }
    }

    pub fn reveal_search_hit_in_pane(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = path
            .parent()
            .map(Location::local)
            .unwrap_or(Location::Home);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        self.close_global_search(window, cx);
        if let Some(tab) = self.active_tab_mut() {
            tab.model.active_pane_mut().pending_select_name = name;
        }
        self.navigate_active_pane(parent, window, cx);
    }

    pub fn refresh_service_status(&mut self, _cx: &mut Context<Self>) {
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let (install_state, live_status) = tokio::task::spawn_blocking(|| {
                let install = query_service_install_state();
                let live = if install == IndexServiceInstallState::Running {
                    query_live_service_status()
                } else {
                    None
                };
                (install, live)
            })
            .await
            .unwrap_or((IndexServiceInstallState::Unavailable, None));
            let _ = tx.unbounded_send(BgEvent::ServiceStatusReady {
                install_state,
                live_status,
            });
        });
    }

    fn run_service_action<F>(&mut self, action: F, cx: &mut Context<Self>)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.service_busy {
            return;
        }
        self.service_busy = true;
        cx.notify();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let (result, install_state, live_status) = tokio::task::spawn_blocking(move || {
                let res = action();
                let install = query_service_install_state();
                let live = if install == IndexServiceInstallState::Running {
                    query_live_service_status()
                } else {
                    None
                };
                (res, install, live)
            })
            .await
            .unwrap_or_else(|e| {
                (
                    Err(format!("Service worker failed: {e}")),
                    query_service_install_state(),
                    None,
                )
            });
            let _ = tx.unbounded_send(BgEvent::ServiceActionFinished {
                result,
                install_state,
                live_status,
            });
        });
    }

    pub fn install_mft_service(&mut self, cx: &mut Context<Self>) {
        self.run_service_action(
            || {
                install_service_elevated()?;
                Ok("Installed and started TExplorer NTFS MFT Index Service".to_string())
            },
            cx,
        );
    }

    pub fn start_mft_service(&mut self, cx: &mut Context<Self>) {
        self.run_service_action(
            || {
                start_service_elevated()?;
                Ok("Started TExplorer NTFS MFT Index Service".to_string())
            },
            cx,
        );
    }

    pub fn uninstall_mft_service(&mut self, cx: &mut Context<Self>) {
        self.run_service_action(
            || {
                uninstall_service_elevated()?;
                Ok("Uninstalled TExplorer NTFS MFT Index Service".to_string())
            },
            cx,
        );
    }

    pub fn rebuild_mft_index(&mut self, cx: &mut Context<Self>) {
        self.folder_size_cache.clear();
        self.run_service_action(
            || {
                rebuild_index_via_service()?;
                Ok("Rebuilding NTFS $MFT index in background...".to_string())
            },
            cx,
        );
    }

    pub fn toggle_use_mft_service(&mut self, cx: &mut Context<Self>) {
        self.settings.use_mft_service = !self.settings.use_mft_service;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_calculate_folder_sizes(&mut self, cx: &mut Context<Self>) {
        self.settings.calculate_folder_sizes = !self.settings.calculate_folder_sizes;
        let _ = self.settings.save();
        if self.settings.calculate_folder_sizes {
            self.refresh_visible_panes(cx);
        }
        cx.notify();
    }

    // --- Phase 4: Bulk Rename, Command Palette, Checksums, File Locks & Transparent Archives ---

    pub fn open_bulk_rename_for_pane(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut sources = self.selected_local_paths(side);
        if sources.is_empty()
            && let Some(tab) = self.active_tab()
        {
            let pane = tab.model.pane(side);
            sources = pane
                .filtered_indices
                .iter()
                .filter_map(|&idx| {
                    pane.entries
                        .get(idx)?
                        .location
                        .as_local_path()
                        .map(|p| p.to_path_buf())
                })
                .collect();
        }
        if sources.is_empty() {
            self.show_toast(
                "Select local files or folders to bulk rename.",
                ToastKind::Info,
                window,
                cx,
            );
            return;
        }

        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.active_modal = None;
        self.recording_shortcut = None;
        self.shortcut_notice = None;
        self.modal_subs.clear();
        self.global_search = None;
        self.global_search_subs.clear();
        self.command_palette = None;
        self.command_palette_subs.clear();

        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("input.bulk_pattern_placeholder")));
        let replace_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr("input.bulk_replace_placeholder"))
        });
        let template_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr("input.bulk_template_placeholder"))
        });
        let ext_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("input.keep_original_placeholder")));
        find_input.update(cx, |s, cx| s.focus(window, cx));

        let mut subs = Vec::with_capacity(4);
        for input in [&find_input, &replace_input, &template_input, &ext_input] {
            let sub = cx.subscribe_in(input, window, |this, _, ev: &InputEvent, window, cx| {
                match ev {
                    InputEvent::Change => this.sync_bulk_rename_inputs(cx),
                    InputEvent::PressEnter { .. } => this.apply_bulk_rename(window, cx),
                    _ => {}
                }
            });
            subs.push(sub);
        }

        let spec = BulkRenameSpec::default();
        let preview_rows = preview_bulk_rename(&sources, &spec).unwrap_or_default();

        self.bulk_rename_subs = subs;
        self.bulk_rename = Some(BulkRenameState {
            side,
            sources,
            find_input,
            replace_input,
            template_input,
            ext_input,
            spec,
            preview_rows,
            regex_error: None,
            scroll_handle: UniformListScrollHandle::new(),
        });
        cx.notify();
    }

    pub fn close_bulk_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bulk_rename.take().is_some() {
            self.bulk_rename_subs.clear();
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    fn sync_bulk_rename_inputs(&mut self, cx: &mut Context<Self>) {
        let Some((find_e, repl_e, tmpl_e, ext_e)) = self.bulk_rename.as_ref().map(|br| {
            (
                br.find_input.clone(),
                br.replace_input.clone(),
                br.template_input.clone(),
                br.ext_input.clone(),
            )
        }) else {
            return;
        };
        let find = find_e.read(cx).value().to_string();
        let replace = repl_e.read(cx).value().to_string();
        let template = tmpl_e.read(cx).value().to_string();
        let ext = ext_e.read(cx).value().to_string();

        if let Some(br) = self.bulk_rename.as_mut() {
            br.spec.find = find;
            br.spec.replace = replace;
            br.spec.template = template;
            br.spec.extension_override = ext;
        }
        self.recompute_bulk_rename_preview(cx);
    }

    fn recompute_bulk_rename_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(br) = self.bulk_rename.as_mut() {
            match preview_bulk_rename(&br.sources, &br.spec) {
                Ok(rows) => {
                    br.preview_rows = rows;
                    br.regex_error = None;
                }
                Err(err) => {
                    br.regex_error = Some(err);
                }
            }
            cx.notify();
        }
    }

    pub fn toggle_bulk_rename_regex(&mut self, cx: &mut Context<Self>) {
        if let Some(br) = self.bulk_rename.as_mut() {
            br.spec.use_regex = !br.spec.use_regex;
        }
        self.recompute_bulk_rename_preview(cx);
    }

    pub fn toggle_bulk_rename_case(&mut self, cx: &mut Context<Self>) {
        if let Some(br) = self.bulk_rename.as_mut() {
            br.spec.case_sensitive = !br.spec.case_sensitive;
        }
        self.recompute_bulk_rename_preview(cx);
    }

    pub fn set_bulk_rename_casing(&mut self, casing: RenameCasing, cx: &mut Context<Self>) {
        if let Some(br) = self.bulk_rename.as_mut() {
            br.spec.casing = casing;
        }
        self.recompute_bulk_rename_preview(cx);
    }

    pub fn apply_bulk_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((side, rows, has_regex_err)) = self
            .bulk_rename
            .as_ref()
            .map(|br| (br.side, br.preview_rows.clone(), br.regex_error.is_some()))
        else {
            return;
        };
        if has_regex_err {
            return;
        }
        match execute_bulk_rename(&rows) {
            Ok(undo_action) => {
                let renamed_count = match &undo_action {
                    UndoAction::BulkRename { pairs } => pairs.len(),
                    _ => 0,
                };
                self.undo_history.push(undo_action);
                self.close_bulk_rename(window, cx);
                self.refresh_pane(side, window, cx);
                self.show_toast(
                    format!("Renamed {renamed_count} item(s) (Ctrl+Z to undo)"),
                    ToastKind::Success,
                    window,
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(err, ToastKind::Error, window, cx);
            }
        }
    }

    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.active_modal = None;
        self.recording_shortcut = None;
        self.shortcut_notice = None;
        self.modal_subs.clear();
        self.global_search = None;
        self.global_search_subs.clear();
        self.bulk_rename = None;
        self.bulk_rename_subs.clear();

        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr("modal.command_palette_placeholder"))
        });
        input.update(cx, |s, cx| s.focus(window, cx));

        let sub = cx.subscribe_in(&input, window, |this, state, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::Change => {
                    let q = state.read(cx).value().to_string();
                    if let Some(cp) = this.command_palette.as_mut() {
                        cp.query = q;
                        cp.selected_idx = 0;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    this.execute_selected_palette_command(window, cx);
                }
                _ => {}
            }
        });

        self.command_palette_subs = vec![sub];
        self.command_palette = Some(CommandPaletteState {
            input,
            query: String::new(),
            selected_idx: 0,
        });
        cx.notify();
    }

    pub fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.take().is_some() {
            self.command_palette_subs.clear();
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub fn move_command_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(cp) = self.command_palette.as_mut() else {
            return;
        };
        let total = filtered_palette_items(&cp.query).len();
        if total == 0 {
            return;
        }
        let next = cp
            .selected_idx
            .saturating_add_signed(delta)
            .min(total.saturating_sub(1));
        if next != cp.selected_idx {
            cp.selected_idx = next;
            cx.notify();
        }
    }

    fn execute_selected_palette_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cmd_opt = self.command_palette.as_ref().and_then(|cp| {
            let items = filtered_palette_items(&cp.query);
            let idx = cp.selected_idx.min(items.len().saturating_sub(1));
            items.get(idx).map(|i| i.cmd)
        });
        self.close_command_palette(window, cx);
        if let Some(cmd) = cmd_opt {
            execute_palette_command(self, cmd, window, cx);
        }
    }

    pub fn compute_checksums_for_selection(&mut self, cx: &mut Context<Self>) {
        let file_path = self.active_tab().and_then(|t| {
            let entry = t.model.active_pane_ref().primary_selected_entry()?;
            if entry.is_dir() {
                return None;
            }
            entry.location.as_local_path().map(|p| p.to_path_buf())
        });
        let Some(path) = file_path else {
            self.set_toast_simple(
                "Select a local file to compute SHA-256 & MD5 checksums.",
                ToastKind::Info,
                cx,
            );
            return;
        };

        if !self.settings.show_inspector {
            self.settings.show_inspector = true;
            let _ = self.settings.save();
            self.sync_preview_for_selection(cx);
        }

        self.hash_cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.hash_cancel = Arc::clone(&cancel);
        self.hash_generation = self.hash_generation.wrapping_add(1);
        let generation = self.hash_generation;
        self.hash_target = Some(path.clone());
        self.hash_state = HashInspectState::Computing;

        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let p_clone = path.clone();
            let result =
                tokio::task::spawn_blocking(move || compute_file_hashes(&p_clone, &cancel))
                    .await
                    .unwrap_or_else(|e| Err(format!("Checksum worker panicked: {e}")));
            let _ = tx.unbounded_send(BgEvent::HashesReady {
                generation,
                path,
                result,
            });
        });
        cx.notify();
    }

    pub fn check_locks_for_selection(&mut self, cx: &mut Context<Self>) {
        let file_path = self.active_tab().and_then(|t| {
            let entry = t.model.active_pane_ref().primary_selected_entry()?;
            if entry.is_dir() {
                return None;
            }
            entry.location.as_local_path().map(|p| p.to_path_buf())
        });
        let Some(path) = file_path else {
            self.set_toast_simple(
                "Select a local file to inspect Windows file locks.",
                ToastKind::Info,
                cx,
            );
            return;
        };

        if !self.settings.show_inspector {
            self.settings.show_inspector = true;
            let _ = self.settings.save();
            self.sync_preview_for_selection(cx);
        }

        self.lock_generation = self.lock_generation.wrapping_add(1);
        let generation = self.lock_generation;
        self.lock_target = Some(path.clone());
        self.lock_status = FileLockStatus::Checking;

        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let p_clone = path.clone();
            let status = tokio::task::spawn_blocking(move || inspect_file_lock(&p_clone))
                .await
                .unwrap_or_else(|e| FileLockStatus::Error(format!("Lock probe failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::LockChecked {
                generation,
                path,
                status,
            });
        });
        cx.notify();
    }

    pub fn selected_archive_inner_paths(&self, side: PaneSide, archive_path: &Path) -> Vec<String> {
        let Some(tab) = self.active_tab() else {
            return Vec::new();
        };
        tab.model
            .pane(side)
            .selected_entries()
            .into_iter()
            .filter_map(|e| match &e.location {
                Location::Archive {
                    archive_path: ap,
                    inner_path,
                } if ap == archive_path => Some(inner_path.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn compress_selected_to_zip(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sources = self.selected_local_paths(side);
        if sources.is_empty() {
            self.show_toast(
                "Select local files or folders to compress.",
                ToastKind::Info,
                window,
                cx,
            );
            return;
        }
        let Some(dest_dir) = sources[0].parent().map(|p| p.to_path_buf()) else {
            return;
        };
        let base_name = if sources.len() == 1 {
            let stem = sources[0]
                .file_stem()
                .or_else(|| sources[0].file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Archive".to_string());
            format!("{stem}.zip")
        } else {
            "Archive.zip".to_string()
        };
        let output_zip = unique_keep_both_path(&dest_dir.join(base_name));
        let zip_label = output_zip
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Archive.zip".to_string());

        self.show_toast(
            format!("Compressing to \"{zip_label}\"..."),
            ToastKind::Info,
            window,
            cx,
        );

        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let count = compress_to_zip(&sources, &output_zip)?;
                Ok((format!("Created \"{zip_label}\" ({count} file(s))"), dest_dir))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Compression task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::ArchiveOpFinished {
                result,
                retry_extract: None,
            });
        });
    }

    pub fn extract_selected_archive_here(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let archive_opt = self.active_tab().and_then(|t| {
            let pane = t.model.pane(side);
            if let Some(entry) = pane.primary_selected_entry()
                && !entry.is_dir()
                && let Some(local) = entry.location.as_local_path()
                && is_supported_archive(local)
            {
                return Some(local.to_path_buf());
            }
            if let Location::Archive { archive_path, .. } = &pane.location {
                return Some(archive_path.clone());
            }
            None
        });
        if let Some(archive_path) = archive_opt {
            self.extract_archive_here(archive_path, window, cx);
        } else {
            self.show_toast(
                "Select a .zip, .7z, .tar, or .tar.gz archive to extract.",
                ToastKind::Info,
                window,
                cx,
            );
        }
    }

    pub fn extract_archive_here(
        &mut self,
        archive_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = archive_path.parent() else {
            return;
        };
        let dest_dir = parent.join(archive_stem_name(&archive_path));
        self.extract_archive_entries_into(archive_path, Vec::new(), dest_dir, window, cx);
    }

    pub fn extract_archive_item_to_target(
        &mut self,
        archive_path: PathBuf,
        inner_paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // When Dual-Pane is open and the opposite pane points to a local folder, extract straight into it;
        // otherwise extract into a clean sibling folder next to the archive.
        let dest_dir = self
            .active_tab()
            .filter(|t| t.model.split_enabled)
            .and_then(|t| {
                let opp = t.model.active_pane.opposite();
                t.model
                    .pane(opp)
                    .location
                    .as_local_path()
                    .map(|p| p.to_path_buf())
            })
            .unwrap_or_else(|| {
                archive_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(archive_stem_name(&archive_path))
            });

        self.extract_archive_entries_into(archive_path, inner_paths, dest_dir, window, cx);
    }

    pub fn extract_archive_entries_into(
        &mut self,
        archive_path: PathBuf,
        inner_paths: Vec<String>,
        dest_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dest_label = dest_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| dest_dir.display().to_string());
        self.show_toast(
            format!("Extracting to \"{dest_label}\"..."),
            ToastKind::Info,
            window,
            cx,
        );

        let tx = self.bg_tx.clone();
        let retry_archive = archive_path.clone();
        let retry_inner = inner_paths.clone();
        let retry_dest = dest_dir.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let count = if inner_paths.is_empty() {
                    extract_archive_all(&archive_path, &dest_dir)?
                } else {
                    extract_archive_entries(&archive_path, &inner_paths, &dest_dir)?
                };
                Ok((
                    format!("Extracted {count} file(s) into \"{dest_label}\""),
                    dest_dir,
                ))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Extraction task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::ArchiveOpFinished {
                result,
                retry_extract: Some((retry_archive, retry_inner, retry_dest)),
            });
        });
    }

    pub fn open_new_folder_prompt(
        &mut self,
        side: PaneSide,
        parent: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            "New Folder",
            "Create",
            "New folder",
            TextPromptKind::NewFolder { side, parent },
            window,
            cx,
        );
    }

    pub fn open_group_into_new_folder_prompt(
        &mut self,
        side: PaneSide,
        parent: PathBuf,
        sources: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        self.open_text_prompt(
            "New Folder with Selection",
            "Create & Move",
            "New folder",
            TextPromptKind::GroupIntoNewFolder {
                side,
                parent,
                sources,
            },
            window,
            cx,
        );
    }

    pub fn open_new_file_prompt(
        &mut self,
        side: PaneSide,
        parent: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            "New File",
            "Create",
            "untitled.txt",
            TextPromptKind::NewFile { side, parent },
            window,
            cx,
        );
    }

    pub fn open_rename_prompt(
        &mut self,
        side: PaneSide,
        target: PathBuf,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            "Rename Item",
            "Rename",
            &current_name,
            TextPromptKind::Rename { side, target },
            window,
            cx,
        );
    }

    pub fn open_archive_password_prompt(
        &mut self,
        archive_path: PathBuf,
        retry: ArchivePasswordRetry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            "Archive Password",
            "Unlock",
            "",
            TextPromptKind::ArchivePassword {
                archive_path,
                retry,
            },
            window,
            cx,
        );
    }

    fn open_text_prompt(
        &mut self,
        title: &'static str,
        confirm_label: &'static str,
        initial: &str,
        kind: TextPromptKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let initial_owned = initial.to_string();
        let masked = kind.is_masked();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            if masked {
                state = state.masked(true);
            }
            state.set_value(initial_owned, window, cx);
            state
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.submit_text_prompt(window, cx);
            }
        });
        self.modal_subs = vec![sub];
        self.active_modal = Some(ActiveModal::TextPrompt {
            title,
            confirm_label,
            kind,
            input,
        });
        cx.notify();
    }

    pub fn submit_text_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ActiveModal::TextPrompt { kind, input, .. }) = self.active_modal.clone() else {
            return;
        };
        let value = input.read(cx).value().to_string();
        match kind {
            TextPromptKind::RemoteNewFolder {
                side,
                connection_id,
                parent_remote_path,
            } => {
                let trimmed = value.trim().trim_matches(['/', '\\']);
                if trimmed.is_empty() {
                    self.show_toast("Folder name cannot be empty.", ToastKind::Error, window, cx);
                    return;
                }
                let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
                    self.close_modal(cx);
                    return;
                };
                let target = join_remote_path(&parent_remote_path, trimmed);
                let creds = self.resolve_remote_credentials(connection_id);
                let pool = self.remote_pool.clone();
                let tx = self.bg_tx.clone();
                let name_owned = trimmed.to_string();
                self.close_modal(cx);
                tokio_runtime().spawn(async move {
                    let res = pool
                        .create_dir(&conn, &creds, &target)
                        .await
                        .map(|()| Some(format!("Created remote folder \"{name_owned}\"")));
                    let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                        result: res,
                        refresh_side: Some(side),
                    });
                });
                return;
            }
            TextPromptKind::RemoteRename {
                side,
                connection_id,
                remote_path,
            } => {
                let trimmed = value.trim().trim_matches(['/', '\\']);
                if trimmed.is_empty() {
                    self.show_toast("Name cannot be empty.", ToastKind::Error, window, cx);
                    return;
                }
                let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
                    self.close_modal(cx);
                    return;
                };
                let parent = match remote_path.rsplit_once('/') {
                    Some(("", _)) | None => "/",
                    Some((head, _)) => head,
                };
                let new_remote = join_remote_path(parent, trimmed);
                let creds = self.resolve_remote_credentials(connection_id);
                let pool = self.remote_pool.clone();
                let tx = self.bg_tx.clone();
                let name_owned = trimmed.to_string();
                self.close_modal(cx);
                tokio_runtime().spawn(async move {
                    let res = pool
                        .rename(&conn, &creds, &remote_path, &new_remote)
                        .await
                        .map(|()| Some(format!("Renamed to \"{name_owned}\"")));
                    let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                        result: res,
                        refresh_side: Some(side),
                    });
                });
                return;
            }
            TextPromptKind::ArchivePassword {
                archive_path,
                retry,
            } => {
                if value.is_empty() {
                    self.show_toast("Password cannot be empty.", ToastKind::Error, window, cx);
                    return;
                }
                set_archive_password(&archive_path, value);
                self.close_modal(cx);
                match retry {
                    ArchivePasswordRetry::BrowsePane(side) => {
                        self.refresh_pane(side, window, cx);
                    }
                    ArchivePasswordRetry::Extract {
                        archive_path,
                        inner_paths,
                        dest_dir,
                    } => {
                        self.extract_archive_entries_into(
                            archive_path,
                            inner_paths,
                            dest_dir,
                            window,
                            cx,
                        );
                    }
                    ArchivePasswordRetry::Preview => {
                        self.preview_location = None;
                        self.sync_preview_for_selection(cx);
                    }
                }
                self.focus_handle.focus(window, cx);
                return;
            }
            TextPromptKind::LuksUnlock { device, label } => {
                if value.is_empty() {
                    self.show_toast("Passphrase cannot be empty.", ToastKind::Error, window, cx);
                    return;
                }
                self.close_modal(cx);
                self.show_toast(
                    format!("Unlocking \"{label}\"..."),
                    ToastKind::Info,
                    window,
                    cx,
                );
                let tx = self.bg_tx.clone();
                let dev_for_ev = device.clone();
                tokio_runtime().spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        unlock_and_mount_luks(&device, &value)
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("LUKS unlock task failed: {e}")));
                    let _ = tx.unbounded_send(BgEvent::LuksUnlockFinished {
                        device: dev_for_ev,
                        result,
                    });
                });
                self.focus_handle.focus(window, cx);
                return;
            }
            _ => {}
        }

        let kind_for_elev = kind.clone();
        let outcome = match kind {
            TextPromptKind::NewFolder { side, parent } => {
                texplorer_vfs::create_folder(&parent, &value)
                    .map(|p| (side, p.clone(), UndoAction::CreateDir { path: p }, None))
            }
            TextPromptKind::GroupIntoNewFolder {
                side,
                parent,
                sources,
            } => group_paths_into_new_folder(&parent, &value, &sources).map(|(folder, pairs)| {
                let count = pairs.len();
                let folder_name = folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| value.trim().to_string());
                (
                    side,
                    folder.clone(),
                    UndoAction::GroupIntoFolder { folder, pairs },
                    Some(format!("Moved {count} item(s) into \"{folder_name}\"")),
                )
            }),
            TextPromptKind::NewFile { side, parent } => {
                texplorer_vfs::create_file(&parent, &value)
                    .map(|p| (side, p.clone(), UndoAction::CreateFile { path: p }, None))
            }
            TextPromptKind::Rename { side, target } => {
                texplorer_vfs::rename_item(&target, &value).map(|new_p| {
                    (
                        side,
                        new_p.clone(),
                        UndoAction::Rename {
                            from: target,
                            to: new_p,
                        },
                        None,
                    )
                })
            }
            TextPromptKind::RemoteNewFolder { .. }
            | TextPromptKind::RemoteRename { .. }
            | TextPromptKind::ArchivePassword { .. }
            | TextPromptKind::LuksUnlock { .. } => {
                unreachable!()
            }
        };

        match outcome {
            Ok((side, created_path, undo_action, success_toast)) => {
                self.undo_history.push(undo_action);
                let name = created_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                if let Some(tab) = self.active_tab_mut() {
                    tab.model.pane_mut(side).pending_select_name = name;
                }
                self.close_modal(cx);
                self.refresh_pane(side, window, cx);
                if let Some(msg) = success_toast {
                    self.show_toast(msg, ToastKind::Success, window, cx);
                }
                self.focus_handle.focus(window, cx);
            }
            Err(err) => {
                if !is_elevated() && is_access_denied_message(&err) {
                    let trimmed = match texplorer_vfs::validate_entry_name(&value) {
                        Ok(t) => t.to_string(),
                        Err(v_err) => {
                            self.show_toast(v_err, ToastKind::Error, window, cx);
                            return;
                        }
                    };
                    let tx = self.bg_tx.clone();
                    match kind_for_elev {
                        TextPromptKind::NewFolder { side, parent } => {
                            self.close_modal(cx);
                            tokio_runtime().spawn(async move {
                                let res = tokio::task::spawn_blocking(move || {
                                    elevated_new_item(&parent, &trimmed, true)
                                        .map(|p| (p.clone(), UndoAction::CreateDir { path: p }))
                                        .map_err(|e| e.into_message())
                                })
                                .await
                                .unwrap_or_else(|e| Err(format!("Elevated folder worker failed: {e}")));
                                let _ = tx.unbounded_send(BgEvent::ElevatedTextOpFinished {
                                    side,
                                    result: res,
                                });
                            });
                            return;
                        }
                        TextPromptKind::GroupIntoNewFolder {
                            side,
                            parent,
                            sources,
                        } => {
                            self.close_modal(cx);
                            tokio_runtime().spawn(async move {
                                let res = tokio::task::spawn_blocking(move || {
                                    let folder = elevated_new_item(&parent, &trimmed, true)
                                        .map_err(|e| e.into_message())?;
                                    let mut pairs = Vec::with_capacity(sources.len());
                                    for src in &sources {
                                        if let Some(file_name) = src.file_name() {
                                            let dest = folder.join(file_name);
                                            if src != &folder && src != &dest {
                                                pairs.push((src.clone(), dest));
                                            }
                                        }
                                    }
                                    if !pairs.is_empty() {
                                        texplorer_platform::elevated_transfer_paths(true, &pairs)
                                            .map_err(|e| e.into_message())?;
                                    }
                                    Ok((
                                        folder.clone(),
                                        UndoAction::GroupIntoFolder { folder, pairs },
                                    ))
                                })
                                .await
                                .unwrap_or_else(|e| {
                                    Err(format!("Elevated folder grouping worker failed: {e}"))
                                });
                                let _ = tx.unbounded_send(BgEvent::ElevatedTextOpFinished {
                                    side,
                                    result: res,
                                });
                            });
                            return;
                        }
                        TextPromptKind::NewFile { side, parent } => {
                            self.close_modal(cx);
                            tokio_runtime().spawn(async move {
                                let res = tokio::task::spawn_blocking(move || {
                                    elevated_new_item(&parent, &trimmed, false)
                                        .map(|p| (p.clone(), UndoAction::CreateFile { path: p }))
                                        .map_err(|e| e.into_message())
                                })
                                .await
                                .unwrap_or_else(|e| Err(format!("Elevated file worker failed: {e}")));
                                let _ = tx.unbounded_send(BgEvent::ElevatedTextOpFinished {
                                    side,
                                    result: res,
                                });
                            });
                            return;
                        }
                        TextPromptKind::Rename { side, target } => {
                            self.close_modal(cx);
                            tokio_runtime().spawn(async move {
                                let res = tokio::task::spawn_blocking(move || {
                                    elevated_rename_item(&target, &trimmed)
                                        .map(|new_p| {
                                            (
                                                new_p.clone(),
                                                UndoAction::Rename {
                                                    from: target,
                                                    to: new_p,
                                                },
                                            )
                                        })
                                        .map_err(|e| e.into_message())
                                })
                                .await
                                .unwrap_or_else(|e| Err(format!("Elevated rename worker failed: {e}")));
                                let _ = tx.unbounded_send(BgEvent::ElevatedTextOpFinished {
                                    side,
                                    result: res,
                                });
                            });
                            return;
                        }
                        TextPromptKind::RemoteNewFolder { .. }
                        | TextPromptKind::RemoteRename { .. }
                        | TextPromptKind::ArchivePassword { .. }
                        | TextPromptKind::LuksUnlock { .. } => {}
                    }
                }
                self.show_toast(err, ToastKind::Error, window, cx);
            }
        }
    }

    pub fn trash_selected(&mut self, side: PaneSide, _window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_local_paths(side);
        if paths.is_empty() {
            return;
        }
        // Clear selection immediately so rapid Del presses never delete neighboring rows that shift up.
        if let Some(tab) = self.active_tab_mut() {
            let pane = tab.model.pane_mut(side);
            pane.selection.clear();
            pane.selected_bytes = 0;
        }
        self.sync_preview_for_selection(cx);
        cx.notify();

        let count = paths.len();
        let tx = self.bg_tx.clone();
        // Run COM IFileOperation (Recycle Bin) on a fresh OS thread to prevent Win32 message
        // re-entrancy and avoid COM apartment conflicts on reused Tokio blocking threads.
        if let Err(err) = std::thread::Builder::new()
            .name("texplorer-trash-delete".to_string())
            .spawn(move || {
                let result = move_to_trash_tracked(&paths);
                let _ = tx.unbounded_send(BgEvent::TrashDeleteFinished {
                    side,
                    count,
                    result,
                });
            })
        {
            let _ = self.bg_tx.unbounded_send(BgEvent::TrashDeleteFinished {
                side,
                count,
                result: Err(format!("Recycle Bin worker failed: {err}")),
            });
        }
    }

    pub fn prompt_permanent_delete(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let paths = self.selected_local_paths(side);
        if paths.is_empty() {
            return;
        }
        self.active_modal = Some(ActiveModal::ConfirmPermanentDelete { side, paths });
        cx.notify();
    }

    pub fn confirm_permanent_delete(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(ActiveModal::ConfirmPermanentDelete { side, paths }) = self.active_modal.take()
        else {
            return;
        };
        if let Some(tab) = self.active_tab_mut() {
            let pane = tab.model.pane_mut(side);
            pane.selection.clear();
            pane.selected_bytes = 0;
        }
        self.sync_preview_for_selection(cx);
        cx.notify();
        let total = paths.len();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                delete_permanently_batch(&paths)
                    .map(|()| Some(format!("Permanently deleted {total} item(s)")))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Delete worker failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: Some(side),
            });
        });
    }

    pub fn selected_local_paths(&self, side: PaneSide) -> Vec<PathBuf> {
        let Some(tab) = self.active_tab() else {
            return Vec::new();
        };
        tab.model
            .pane(side)
            .selected_entries()
            .into_iter()
            .filter_map(|e| e.location.as_local_path().map(|p| p.to_path_buf()))
            .collect()
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        if self.backdrop_slider_dragging {
            self.backdrop_slider_dragging = false;
            let _ = self.settings.save();
            self.broadcast_appearance_sync(cx);
        }
        self.active_modal = None;
        self.recording_shortcut = None;
        self.shortcut_notice = None;
        self.modal_subs.clear();
        cx.notify();
    }

    fn broadcast_appearance_sync(&self, cx: &Context<Self>) {
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus.tx.unbounded_send(AppCommand::SyncAppearance {
                theme: self.settings.theme,
                accent: self.settings.accent,
                backdrop: self.settings.window_backdrop,
                backdrop_opacity: self.settings.backdrop_opacity,
            });
        }
    }

    pub fn sync_appearance_from_sibling(
        &mut self,
        theme: ThemePreset,
        accent: AccentPreset,
        backdrop: WindowBackdrop,
        backdrop_opacity: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped_opacity = WindowBackdrop::clamp_opacity(backdrop_opacity);
        let changed = self.settings.theme != theme
            || self.settings.accent != accent
            || self.settings.window_backdrop != backdrop
            || self.settings.backdrop_opacity != clamped_opacity;
        if !changed {
            return;
        }
        self.system_is_dark = system_prefers_dark_mode();
        self.settings.theme = theme;
        self.settings.accent = accent;
        self.settings.window_backdrop = backdrop;
        self.settings.backdrop_opacity = clamped_opacity;
        let p = self.palette();
        apply_backdrop_to_window(window, backdrop, p.is_dark);
        cx.notify();
    }

    pub fn set_theme(&mut self, preset: ThemePreset, window: &mut Window, cx: &mut Context<Self>) {
        self.system_is_dark = system_prefers_dark_mode();
        self.settings.theme = preset;
        let _ = self.settings.save();
        let p = self.palette();
        apply_theme(p, &self.settings, cx);
        apply_backdrop_to_window(window, self.settings.window_backdrop, p.is_dark);
        self.broadcast_appearance_sync(cx);
        if self.settings.show_inspector || self.quicklook_open {
            self.preview_location = None;
            self.sync_preview_for_selection(cx);
        }
        cx.notify();
    }

    pub fn set_accent(&mut self, preset: AccentPreset, cx: &mut Context<Self>) {
        self.settings.accent = preset;
        let _ = self.settings.save();
        apply_theme(self.palette(), &self.settings, cx);
        self.broadcast_appearance_sync(cx);
        cx.notify();
    }

    pub fn set_window_backdrop(
        &mut self,
        backdrop: WindowBackdrop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.window_backdrop == backdrop {
            return;
        }
        self.settings.window_backdrop = backdrop;
        let _ = self.settings.save();
        let p = self.palette();
        apply_theme(p, &self.settings, cx);
        apply_backdrop_to_window(window, backdrop, p.is_dark);
        self.broadcast_appearance_sync(cx);
        cx.notify();
    }

    pub fn set_ui_scale_pct(
        &mut self,
        scale_pct: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = scale_pct.clamp(75, 150);
        if self.settings.ui_scale_pct == clamped {
            return;
        }
        self.settings.ui_scale_pct = clamped;
        let _ = self.settings.save();
        let p = self.palette();
        apply_theme(p, &self.settings, cx);
        window.set_rem_size(px(effective_rem_size(&self.settings)));
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus.tx.unbounded_send(AppCommand::SyncUiScale(clamped));
        }
        cx.notify();
    }

    pub fn set_grid_item_size(&mut self, tile_px: u16, cx: &mut Context<Self>) {
        let clamped = tile_px.clamp(80, 180);
        if self.settings.grid_item_size == clamped {
            return;
        }
        self.settings.grid_item_size = clamped;
        let _ = self.settings.save();
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus.tx.unbounded_send(AppCommand::SyncGridItemSize(clamped));
        }
        cx.notify();
    }

    pub fn set_animation_mode(&mut self, mode: AnimationMode, cx: &mut Context<Self>) {
        if self.settings.animations == mode {
            return;
        }
        self.settings.animations = mode;
        let _ = self.settings.save();
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus.tx.unbounded_send(AppCommand::SyncAnimations(mode));
        }
        cx.notify();
    }

    #[inline]
    pub fn animation_mode(&self, cx: &gpui_kit::App) -> AnimationMode {
        resolve_mode(self.settings.animations, cx)
    }

    pub fn clear_custom_color_overrides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme_file = None;
        self.settings.colors = ColorOverrides::default();
        self.effective_colors = ColorOverrides::default();
        self.theme_mode_override = None;
        self.active_theme_name = None;
        self.config_error = None;
        let _ = self.settings.save();
        let p = self.palette();
        apply_theme(p, &self.settings, cx);
        apply_backdrop_to_window(window, self.settings.window_backdrop, p.is_dark);
        self.request_config_reload(window, cx);
        self.set_toast_simple("Cleared custom [colors] / theme_file", ToastKind::Info, cx);
        cx.notify();
    }

    pub fn open_config_file(&mut self, cx: &mut Context<Self>) {
        match self.settings.ensure_config_file_exists() {
            Ok(path) => {
                let editor = self.settings.editor_command.clone();
                if open_in_editor(&path, &editor).is_err() && let Err(err) = open_item(&path) {
                    self.set_toast_simple(
                        format!("Failed to open config.toml: {err}"),
                        ToastKind::Error,
                        cx,
                    );
                }
            }
            Err(err) => {
                self.set_toast_simple(err, ToastKind::Error, cx);
            }
        }
    }

    pub fn open_config_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = AppSettings::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        self.close_modal(cx);
        self.open_new_tab(Location::local(dir), window, cx);
    }

    pub fn request_config_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus.tx.unbounded_send(AppCommand::ReloadConfigFromDisk);
        } else {
            let loaded = AppSettings::load_with_diagnostics();
            self.apply_reloaded_config(loaded, window, cx);
        }
    }

    /// Applies a live-reloaded `config.toml` + `theme_file` snapshot without disrupting open tabs.
    /// If `config.toml` has a syntax error, retains the previous valid settings and shows a warning.
    pub fn apply_reloaded_config(
        &mut self,
        loaded: ConfigLoadResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref err) = loaded.error
            && err.starts_with("config.toml:")
        {
            self.config_error = Some(err.clone());
            self.set_toast_simple(
                format!("Config syntax error (previous settings kept): {err}"),
                ToastKind::Error,
                cx,
            );
            cx.notify();
            return;
        }

        let prev_icon_theme = self.settings.icon_theme.clone();
        let prev_icon_style = self.settings.icon_style;
        self.system_is_dark = system_prefers_dark_mode();
        self.settings = loaded.settings;
        i18n::apply_language_setting(&self.settings.language);
        self.effective_colors = loaded.effective_colors;
        self.theme_mode_override = loaded.theme_mode_override;
        self.active_theme_name = loaded.theme_name;
        self.config_error = loaded.error.clone();

        let p = self.palette();
        apply_theme(p, &self.settings, cx);
        window.set_rem_size(px(effective_rem_size(&self.settings)));
        apply_backdrop_to_window(window, self.settings.window_backdrop, p.is_dark);

        if prev_icon_theme != self.settings.icon_theme || prev_icon_style != self.settings.icon_style
        {
            set_linux_icon_theme(&self.settings.icon_theme);
            self.system_icon_generation = self.system_icon_generation.wrapping_add(1);
            self.stale_gpu_images
                .extend(self.system_icons.clear_and_drain_images());
        }
        self.discovered_scripts = discover_directory_scripts(&AppSettings::scripts_dir());
        self.gtk_bookmarks = list_gtk_bookmarks();
        if self.settings.show_inspector || self.quicklook_open {
            self.preview_location = None;
            self.sync_preview_for_selection(cx);
        }
        if let Some(err) = loaded.error {
            self.set_toast_simple(err, ToastKind::Error, cx);
        } else {
            self.set_toast_simple("Reloaded config.toml", ToastKind::Info, cx);
        }
        cx.notify();
    }

    pub fn set_backdrop_opacity_from_position(
        &mut self,
        mouse_x: Pixels,
        start_drag: bool,
        cx: &mut Context<Self>,
    ) {
        if start_drag {
            self.backdrop_slider_dragging = true;
        }
        let Some(bounds) = self.backdrop_slider_bounds.get() else {
            return;
        };
        let width = f32::from(bounds.size.width).max(1.0);
        let rel = ((f32::from(mouse_x) - f32::from(bounds.origin.x)) / width).clamp(0.0, 1.0);
        let min = f32::from(WindowBackdrop::MIN_OPACITY);
        let max = f32::from(WindowBackdrop::MAX_OPACITY);
        let next = WindowBackdrop::clamp_opacity((min + rel * (max - min)).round() as u8);
        if self.settings.backdrop_opacity != next {
            self.settings.backdrop_opacity = next;
            apply_theme(self.palette(), &self.settings, cx);
            cx.notify();
        }
    }

    pub fn finish_backdrop_opacity_drag(&mut self, cx: &mut Context<Self>) {
        if self.backdrop_slider_dragging {
            self.backdrop_slider_dragging = false;
            let _ = self.settings.save();
            self.broadcast_appearance_sync(cx);
            cx.notify();
        }
    }

    pub fn nudge_backdrop_opacity(&mut self, delta: i16, cx: &mut Context<Self>) {
        let cur = i16::from(WindowBackdrop::clamp_opacity(self.settings.backdrop_opacity));
        let next = WindowBackdrop::clamp_opacity(
            (cur + delta).clamp(
                i16::from(WindowBackdrop::MIN_OPACITY),
                i16::from(WindowBackdrop::MAX_OPACITY),
            ) as u8,
        );
        if self.settings.backdrop_opacity != next {
            self.settings.backdrop_opacity = next;
            let _ = self.settings.save();
            apply_theme(self.palette(), &self.settings, cx);
            self.broadcast_appearance_sync(cx);
            cx.notify();
        }
    }

    pub fn all_custom_scripts(&self) -> Vec<CustomScript> {
        let mut out = self.settings.scripts.clone();
        for discovered in &self.discovered_scripts {
            if !out
                .iter()
                .any(|existing| existing.command == discovered.command)
            {
                out.push(discovered.clone());
            }
        }
        out
    }

    pub fn run_custom_script_action(
        &mut self,
        script: CustomScript,
        working_dir: PathBuf,
        selected_paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let term = self.settings.terminal_command.clone();
        match run_custom_script(&script, &working_dir, &selected_paths, &term) {
            Ok(()) => {
                self.set_toast_simple(
                    format!("Launched script \"{}\"", script.name),
                    ToastKind::Info,
                    cx,
                );
            }
            Err(err) => {
                self.set_toast_simple(err, ToastKind::Error, cx);
            }
        }
    }

    pub fn refresh_trash_items(&mut self, cx: &mut Context<Self>) {
        self.trash_loading = true;
        self.trash_error = None;
        let tx = self.bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-trash-list".to_string())
            .spawn(move || {
                let res = list_trash_items();
                let _ = tx.unbounded_send(BgEvent::TrashLoaded(res));
            })
            .ok();
        cx.notify();
    }

    pub fn restore_trash_item(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        let tx = self.bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-trash-restore".to_string())
            .spawn(move || {
                let result = restore_trash_items(&[id]).map(|_| format!("Restored \"{name}\""));
                let _ = tx.unbounded_send(BgEvent::TrashActionDone { result });
            })
            .ok();
        cx.notify();
    }

    pub fn restore_all_trash_action(&mut self, cx: &mut Context<Self>) {
        let tx = self.bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-trash-restore-all".to_string())
            .spawn(move || {
                let result = restore_all_trash_items()
                    .map(|n| format!("Restored {n} item(s) from Trash"));
                let _ = tx.unbounded_send(BgEvent::TrashActionDone { result });
            })
            .ok();
        cx.notify();
    }

    pub fn purge_trash_item(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        let tx = self.bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-trash-purge".to_string())
            .spawn(move || {
                let result =
                    purge_trash_items(&[id]).map(|_| format!("Permanently deleted \"{name}\""));
                let _ = tx.unbounded_send(BgEvent::TrashActionDone { result });
            })
            .ok();
        cx.notify();
    }

    pub fn empty_trash_action(&mut self, cx: &mut Context<Self>) {
        let tx = self.bg_tx.clone();
        std::thread::Builder::new()
            .name("texplorer-trash-empty".to_string())
            .spawn(move || {
                let result = empty_trash().map(|n| format!("Emptied Trash ({n} item(s) deleted)"));
                let _ = tx.unbounded_send(BgEvent::TrashActionDone { result });
            })
            .ok();
        cx.notify();
    }

    pub fn set_pane_group_by(&mut self, side: PaneSide, group_by: GroupBy, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab_mut() {
            tab.model.pane_mut(side).set_group_by(group_by);
            cx.notify();
        }
    }

    pub fn cycle_pane_group_by(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let next = self
            .active_tab()
            .map(|t| match t.model.pane(side).group_by {
                GroupBy::None => GroupBy::Type,
                GroupBy::Type => GroupBy::DateModified,
                GroupBy::DateModified => GroupBy::None,
            })
            .unwrap_or(GroupBy::None);
        self.set_pane_group_by(side, next, cx);
    }

    pub fn create_link_beside(
        &mut self,
        side: PaneSide,
        target: PathBuf,
        hardlink: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = target.parent() else {
            return;
        };
        let suffix = if hardlink { "hardlink" } else { "symlink" };
        let stem = target
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("link");
        let ext = target.extension().and_then(|e| e.to_str());
        let candidate_name = match ext {
            Some(e) if !target.is_dir() => format!("{stem} - {suffix}.{e}"),
            _ => format!("{stem} - {suffix}"),
        };
        let dest = unique_keep_both_path(&parent.join(candidate_name));
        let res = if hardlink {
            create_hardlink(&target, &dest)
        } else {
            create_symlink(&target, &dest)
        };
        match res {
            Ok(()) => {
                let kind_label = if hardlink { "Hardlink" } else { "Symlink" };
                self.set_toast_simple(
                    format!("Created {kind_label} \"{}\"", dest.file_name().unwrap_or_default().to_string_lossy()),
                    ToastKind::Info,
                    cx,
                );
                self.refresh_pane(side, window, cx);
            }
            Err(err) => {
                self.set_toast_simple(err, ToastKind::Error, cx);
            }
        }
    }

    pub fn paste_clipboard_as_links(
        &mut self,
        side: PaneSide,
        dest_dir: PathBuf,
        hardlink: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(Some(clip)) = get_clipboard_files() else {
            self.set_toast_simple("Clipboard does not contain local files.", ToastKind::Error, cx);
            return;
        };
        let mut created = 0usize;
        let mut first_err = None;
        for src in clip.paths {
            let Some(name) = src.file_name() else {
                continue;
            };
            let dest = unique_keep_both_path(&dest_dir.join(name));
            let res = if hardlink {
                create_hardlink(&src, &dest)
            } else {
                create_symlink(&src, &dest)
            };
            match res {
                Ok(()) => created += 1,
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
        if created > 0 {
            let label = if hardlink { "hardlink" } else { "symlink" };
            self.set_toast_simple(
                format!("Created {created} {label}(s)"),
                ToastKind::Info,
                cx,
            );
            self.refresh_pane(side, window, cx);
        } else if let Some(err) = first_err {
            self.set_toast_simple(err, ToastKind::Error, cx);
        }
    }

    pub fn set_size_unit(&mut self, unit: SizeUnit, cx: &mut Context<Self>) {
        self.settings.size_unit = unit;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn set_date_format(&mut self, fmt: DateFormat, cx: &mut Context<Self>) {
        self.settings.date_format = fmt;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn set_icon_style(&mut self, style: IconStyle, cx: &mut Context<Self>) {
        if self.settings.icon_style == style {
            return;
        }
        self.settings.icon_style = style;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn set_default_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        self.settings.default_view_mode = mode;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn enable_default_file_manager(&mut self, cx: &mut Context<Self>) {
        match enable_default_explorer(self.settings.intercept_win_e) {
            Ok(()) => {
                self.settings.replace_default_explorer = true;
                let _ = self.settings.save();
                self.default_explorer_status = query_default_explorer_status();
                self.set_toast_simple(
                    "TExplorer is now your default Windows file manager",
                    ToastKind::Success,
                    cx,
                );
            }
            Err(err) => self.set_toast_simple(err, ToastKind::Error, cx),
        }
    }

    pub fn restore_default_file_manager(&mut self, cx: &mut Context<Self>) {
        match restore_windows_explorer() {
            Ok(()) => {
                self.settings.replace_default_explorer = false;
                let _ = self.settings.save();
                self.default_explorer_status = query_default_explorer_status();
                self.set_toast_simple("Restored original Windows Explorer", ToastKind::Info, cx);
            }
            Err(err) => self.set_toast_simple(err, ToastKind::Error, cx),
        }
    }

    pub fn toggle_intercept_win_e(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.intercept_win_e;
        match set_win_e_interception(next) {
            Ok(()) => {
                self.settings.intercept_win_e = next;
                let _ = self.settings.save();
                self.default_explorer_status = query_default_explorer_status();
                self.set_toast_simple(
                    if next {
                        "Win+E shortcut now opens TExplorer"
                    } else {
                        "Restored Windows Win+E shortcut"
                    },
                    if next {
                        ToastKind::Success
                    } else {
                        ToastKind::Info
                    },
                    cx,
                );
            }
            Err(err) => self.set_toast_simple(err, ToastKind::Error, cx),
        }
    }

    pub fn toggle_show_tabs(&mut self, cx: &mut Context<Self>) {
        self.settings.show_tabs = !self.settings.show_tabs;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn set_win_e_new_window(&mut self, new_window: bool, cx: &mut Context<Self>) {
        if self.settings.win_e_new_window != new_window {
            self.settings.win_e_new_window = new_window;
            let _ = self.settings.save();
            cx.notify();
        }
    }

    pub fn toggle_show_brand_title(&mut self, cx: &mut Context<Self>) {
        self.settings.show_brand_title = !self.settings.show_brand_title;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_file_list_scrollbar(&mut self, cx: &mut Context<Self>) {
        self.settings.show_file_list_scrollbar = !self.settings.show_file_list_scrollbar;
        let _ = self.settings.save();
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            let _ = bus
                .tx
                .unbounded_send(AppCommand::SyncFileListScrollbar(
                    self.settings.show_file_list_scrollbar,
                ));
        }
        cx.notify();
    }

    pub fn toggle_show_file_extensions(&mut self, cx: &mut Context<Self>) {
        self.settings.show_file_extensions = !self.settings.show_file_extensions;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_auto_check_updates(&mut self, cx: &mut Context<Self>) {
        self.settings.auto_check_updates = !self.settings.auto_check_updates;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn hide_quick_access(&mut self, kind: KnownFolderKind, cx: &mut Context<Self>) {
        if self.settings.hide_quick_access(kind) {
            let _ = self.settings.save();
            self.set_toast_simple(
                "Removed from Quick Access (restore anytime in Settings)",
                ToastKind::Info,
                cx,
            );
        }
    }

    pub fn toggle_quick_access(&mut self, kind: KnownFolderKind, cx: &mut Context<Self>) {
        self.settings.toggle_quick_access(kind);
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_trash_in_quick_access(&mut self, cx: &mut Context<Self>) {
        self.settings.show_trash_in_quick_access = !self.settings.show_trash_in_quick_access;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn hide_trash_in_quick_access(&mut self, cx: &mut Context<Self>) {
        if self.settings.show_trash_in_quick_access {
            self.settings.show_trash_in_quick_access = false;
            let _ = self.settings.save();
            self.set_toast_simple(
                if cfg!(target_os = "windows") {
                    "Removed Recycle Bin from Quick Access (restore anytime in Settings)"
                } else {
                    "Removed Trash from Quick Access (restore anytime in Settings)"
                },
                ToastKind::Info,
                cx,
            );
            cx.notify();
        }
    }

    pub fn reorder_quick_access_item(
        &mut self,
        from: QuickAccessItem,
        to: QuickAccessItem,
        cx: &mut Context<Self>,
    ) {
        if self
            .settings
            .reorder_quick_access_item(&from, &to, &self.known_folders)
        {
            let _ = self.settings.save();
            cx.notify();
        }
    }

    pub fn reset_quick_access(&mut self, cx: &mut Context<Self>) {
        self.settings.reset_quick_access();
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_sidebar_section_collapsed(
        &mut self,
        section: SidebarSection,
        cx: &mut Context<Self>,
    ) {
        self.sidebar_sections_toggled.insert(section);
        self.settings.toggle_sidebar_section_collapsed(section);
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_sidebar_section_visible(
        &mut self,
        section: SidebarSection,
        cx: &mut Context<Self>,
    ) {
        self.settings.toggle_sidebar_section_visible(section);
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_sidebar_p2p_row(&mut self, cx: &mut Context<Self>) {
        self.settings.show_sidebar_p2p_row = !self.settings.show_sidebar_p2p_row;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_native_context_menu_default(&mut self, cx: &mut Context<Self>) {
        self.settings.native_context_menu_default = !self.settings.native_context_menu_default;
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn toggle_keep_running_in_background(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.keep_running_in_background;
        self.settings.keep_running_in_background = next;
        let _ = self.settings.save();
        if let Some(bus) = cx.try_global::<AppCommandBus>() {
            bus.keep_in_background.store(next, Ordering::Release);
            let _ = bus.tx.unbounded_send(AppCommand::SyncTrayEnabled(next));
        }
        cx.notify();
    }

    pub fn toggle_start_minimized_with_windows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = !self.settings.start_minimized_with_windows;
        match set_startup_prewarm(next) {
            Ok(()) => {
                self.settings.start_minimized_with_windows = next;
                if next && !self.settings.keep_running_in_background {
                    self.settings.keep_running_in_background = true;
                    if let Some(bus) = cx.try_global::<AppCommandBus>() {
                        bus.keep_in_background.store(true, Ordering::Release);
                        let _ = bus.tx.unbounded_send(AppCommand::SyncTrayEnabled(true));
                    }
                }
                let _ = self.settings.save();
                self.show_toast(
                    if next {
                        "TExplorer will pre-warm silently in the System Tray at Windows sign-in."
                    } else {
                        "Removed TExplorer sign-in pre-warm entry."
                    },
                    ToastKind::Success,
                    window,
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(err, ToastKind::Error, window, cx);
            }
        }
        cx.notify();
    }

    pub fn reorder_sidebar_section(
        &mut self,
        from: SidebarSection,
        to: SidebarSection,
        cx: &mut Context<Self>,
    ) {
        if self.settings.reorder_sidebar_section(from, to) {
            let _ = self.settings.save();
            cx.notify();
        }
    }

    pub fn reset_sidebar_sections(&mut self, cx: &mut Context<Self>) {
        self.settings.reset_sidebar_sections();
        let _ = self.settings.save();
        cx.notify();
    }

    pub fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_state.is_busy() {
            return;
        }
        if manual {
            self.update_state = UpdateState::Checking;
            cx.notify();
        }
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = updater::check_for_updates().await;
            let _ = tx.unbounded_send(BgEvent::UpdateCheckFinished { manual, result });
        });
    }

    pub fn start_update_install(&mut self, cx: &mut Context<Self>) {
        if self.update_state.is_busy() {
            return;
        }
        let UpdateState::Available(info) = self.update_state.clone() else {
            return;
        };
        if !info.supports_in_app_install() {
            if let Err(err) = open_url_in_browser(&info.release_url) {
                self.update_state = UpdateState::Failed(err);
                cx.notify();
            }
            return;
        }

        self.update_state = UpdateState::Downloading {
            info: info.clone(),
            downloaded_bytes: 0,
            total_bytes: None,
        };
        cx.notify();

        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let progress_tx = tx.clone();
            let result = updater::download_and_stage_update(&info, move |downloaded, total| {
                let _ = progress_tx.unbounded_send(BgEvent::UpdateDownloadProgress {
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                });
            })
            .await;
            let _ = tx.unbounded_send(BgEvent::UpdateDownloadFinished { info, result });
        });
    }

    pub fn open_releases_page(&mut self, cx: &mut Context<Self>) {
        let url = format!("{REPO_URL}/releases");
        if let Err(err) = open_url_in_browser(&url) {
            self.set_toast_simple(err, ToastKind::Error, cx);
        }
    }

    // --- Network Connections (SMB, SSH/SFTP, FTP/FTPS) & Encrypted P2P Transfers ---

    pub fn is_network_connected(&self, id: Uuid) -> bool {
        self.remote_pool.is_connected(id) || self.connected_smb_ids.contains(&id)
    }

    fn startup_probe_and_autoconnect_network(&self) {
        let has_smb = self
            .settings
            .network_connections
            .iter()
            .any(|c| c.protocol == NetworkProtocol::Smb);
        let run_auto_connect = !STARTUP_AUTO_CONNECT_RAN.swap(true, Ordering::AcqRel);
        let auto_conns: Vec<NetworkConnection> = if run_auto_connect {
            self.settings
                .network_connections
                .iter()
                .filter(|c| c.auto_connect)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        if !has_smb && auto_conns.is_empty() {
            return;
        }

        let tx = self.bg_tx.clone();
        let pool = self.remote_pool.clone();
        tokio_runtime().spawn(async move {
            let existing_shares = if has_smb {
                let shares = tokio::task::spawn_blocking(list_connected_smb_shares)
                    .await
                    .unwrap_or_default();
                if !shares.is_empty() {
                    let _ = tx.unbounded_send(BgEvent::SmbSessionsProbed(shares.clone()));
                }
                shares
            } else {
                Vec::new()
            };

            for conn in auto_conns {
                if !should_auto_connect_on_startup(&conn, &existing_shares) {
                    continue;
                }
                let tx_item = tx.clone();
                let pool_item = pool.clone();
                tokio::spawn(async move {
                    match conn.protocol {
                        NetworkProtocol::Smb => {
                            let conn_id = conn.id;
                            let host = conn.host.clone();
                            let user = conn.username.clone();
                            let save_pass = conn.save_password;
                            let ok = tokio::task::spawn_blocking(move || {
                                let pass = save_pass
                                    .then(|| load_network_password(&conn_id.to_string()))
                                    .flatten()
                                    .unwrap_or_default();
                                connect_smb_share(
                                    &host,
                                    (!user.is_empty()).then_some(user.as_str()),
                                    (!pass.is_empty()).then_some(pass.as_str()),
                                )
                                .is_ok()
                            })
                            .await
                            .unwrap_or(false);
                            if ok {
                                let _ = tx_item.unbounded_send(BgEvent::AutoConnectReady {
                                    conn_id,
                                    smb_host: Some(conn.host),
                                });
                            }
                        }
                        NetworkProtocol::Sftp
                        | NetworkProtocol::Ftp
                        | NetworkProtocol::Ftps
                        | NetworkProtocol::WebDav => {
                            if pool_item.is_connected(conn.id) {
                                return;
                            }
                            let conn_id = conn.id;
                            let save_pass = conn.save_password;
                            let creds = tokio::task::spawn_blocking(move || {
                                let password = save_pass
                                    .then(|| load_network_password(&conn_id.to_string()))
                                    .flatten();
                                let sudo_password = save_pass
                                    .then(|| load_network_password(&format!("{conn_id}:sudo")))
                                    .flatten();
                                RemoteCredentials {
                                    password,
                                    sudo_password,
                                }
                            })
                            .await
                            .unwrap_or_default();
                            if pool_item.test_connection(&conn, &creds).await.is_ok() {
                                let _ = tx_item.unbounded_send(BgEvent::AutoConnectReady {
                                    conn_id,
                                    smb_host: None,
                                });
                            }
                        }
                    }
                });
            }
        });
    }

    fn mark_smb_path_connected(&mut self, path: &Path) -> bool {
        let mut changed = false;
        for conn in &self.settings.network_connections {
            if conn.protocol == NetworkProtocol::Smb
                && smb_path_matches_share(path, &conn.host)
                && self.connected_smb_ids.insert(conn.id)
            {
                changed = true;
            }
        }
        changed
    }

    fn resolve_remote_credentials(&self, id: Uuid) -> RemoteCredentials {
        let allow_saved = self
            .settings
            .network_connection(id)
            .map(|c| c.save_password)
            .unwrap_or(true);
        let password = self
            .session_passwords
            .get(&id)
            .cloned()
            .or_else(|| allow_saved.then(|| load_network_password(&id.to_string())).flatten());
        let sudo_password = self
            .session_sudo_passwords
            .get(&id)
            .cloned()
            .or_else(|| {
                allow_saved
                    .then(|| load_network_password(&format!("{id}:sudo")))
                    .flatten()
            });
        RemoteCredentials {
            password,
            sudo_password,
        }
    }

    pub fn open_network_connect_modal(
        &mut self,
        editing: Option<NetworkConnection>,
        prefill: Option<ParsedNetworkUri>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_network_connect_modal_inner(editing, None, prefill, window, cx);
    }

    pub fn clone_network_connect_modal(
        &mut self,
        source: NetworkConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_network_connect_modal_inner(None, Some(source), None, window, cx);
    }

    fn open_network_connect_modal_inner(
        &mut self,
        editing: Option<NetworkConnection>,
        cloning: Option<NetworkConnection>,
        prefill: Option<ParsedNetworkUri>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.modal_subs.clear();

        let is_clone = cloning.is_some();
        let (
            editing_id,
            protocol,
            auth_mode,
            sftp_sudo,
            auto_connect,
            save_password,
            init_name,
            init_host,
            init_port,
            init_rpath,
            init_user,
            init_key,
            init_pass,
            init_sudo_pass,
        ) = if let Some((conn, keep_id)) = editing
            .map(|c| (c, true))
            .or_else(|| cloning.map(|c| (c, false)))
        {
            let stored_pass = self
                .session_passwords
                .get(&conn.id)
                .cloned()
                .or_else(|| {
                    conn.save_password
                        .then(|| load_network_password(&conn.id.to_string()))
                        .flatten()
                })
                .unwrap_or_default();
            let stored_sudo_pass = self
                .session_sudo_passwords
                .get(&conn.id)
                .cloned()
                .or_else(|| {
                    conn.save_password
                        .then(|| load_network_password(&format!("{}:sudo", conn.id)))
                        .flatten()
                })
                .unwrap_or_default();
            let key_str = conn
                .private_key_path
                .as_ref()
                .map(|p| p.display().to_string())
                .or_else(|| {
                    detect_default_ssh_key(Some(&conn.host)).map(|p| p.display().to_string())
                })
                .unwrap_or_default();
            let initial_name = if keep_id {
                conn.name
            } else {
                let base = conn.name.trim();
                if base.is_empty() {
                    String::new()
                } else {
                    i18n::tr1("modal.network_clone_name_fmt", "name", base)
                }
            };
            (
                keep_id.then_some(conn.id),
                conn.protocol,
                conn.auth_mode,
                conn.sftp_sudo,
                conn.auto_connect,
                conn.save_password,
                initial_name,
                conn.host,
                conn.port.to_string(),
                conn.remote_path,
                conn.username,
                key_str,
                stored_pass,
                stored_sudo_pass,
            )
        } else if let Some(uri) = prefill {
            let name_guess = uri.host.clone();
            let key_str = detect_default_ssh_key(Some(&uri.host))
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            (
                None,
                uri.protocol,
                SshAuthMode::Password,
                false,
                true,
                true,
                name_guess,
                uri.host,
                uri.port.to_string(),
                uri.remote_path,
                uri.username,
                key_str,
                String::new(),
                String::new(),
            )
        } else {
            let key_str = detect_default_ssh_key(None)
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            (
                None,
                NetworkProtocol::Smb,
                SshAuthMode::Password,
                false,
                true,
                true,
                String::new(),
                String::new(),
                NetworkProtocol::Smb.default_port().to_string(),
                "/".to_string(),
                String::new(),
                key_str,
                String::new(),
                String::new(),
            )
        };

        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("input.network_name_placeholder")));
        let host_placeholder = match protocol {
            NetworkProtocol::Smb => r"\\192.168.1.50\Shared",
            NetworkProtocol::WebDav => "https://cloud.example.com/dav",
            _ => "192.168.1.50 or server.example.com",
        };
        let host_input = cx.new(|cx| InputState::new(window, cx).placeholder(host_placeholder));
        let port_input = cx.new(|cx| InputState::new(window, cx).placeholder("22"));
        let remote_path_input = cx.new(|cx| InputState::new(window, cx).placeholder("/"));
        let username_input = cx.new(|cx| InputState::new(window, cx).placeholder("root / admin"));
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr("input.password_placeholder"))
                .masked(true)
        });
        let sudo_password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr("input.sudo_password_placeholder"))
                .masked(true)
        });
        let key_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr("input.ssh_key_placeholder"))
        });

        let focus_password = editing_id.is_some() && !save_password && !init_host.is_empty();
        name_input.update(cx, |s, cx| s.set_value(init_name, window, cx));
        host_input.update(cx, |s, cx| s.set_value(init_host, window, cx));
        port_input.update(cx, |s, cx| s.set_value(init_port, window, cx));
        remote_path_input.update(cx, |s, cx| s.set_value(init_rpath, window, cx));
        username_input.update(cx, |s, cx| s.set_value(init_user, window, cx));
        password_input.update(cx, |s, cx| s.set_value(init_pass, window, cx));
        sudo_password_input.update(cx, |s, cx| s.set_value(init_sudo_pass, window, cx));
        key_path_input.update(cx, |s, cx| s.set_value(init_key, window, cx));
        if focus_password {
            password_input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            host_input.update(cx, |s, cx| s.focus(window, cx));
        }

        self.active_modal = Some(ActiveModal::NetworkConnect(NetworkConnectModalState {
            editing_id,
            is_clone,
            protocol,
            auth_mode,
            sftp_sudo,
            auto_connect,
            save_password,
            name_input,
            host_input,
            port_input,
            remote_path_input,
            username_input,
            password_input,
            sudo_password_input,
            key_path_input,
            busy: false,
            status_message: None,
            status_is_error: false,
        }));
        cx.notify();
    }

    pub fn set_network_modal_protocol(
        &mut self,
        protocol: NetworkProtocol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal else {
            return;
        };
        let prev_default = form.protocol.default_port().to_string();
        form.protocol = protocol;
        let port_input = form.port_input.clone();
        let current_port = port_input.read(cx).value().trim().to_string();
        if current_port.is_empty() || current_port == prev_default {
            let next_port = protocol.default_port().to_string();
            port_input.update(cx, |s, cx| s.set_value(next_port, window, cx));
        }
        form.status_message = None;
        cx.notify();
    }

    pub fn set_network_modal_auth_mode(
        &mut self,
        mode: SshAuthMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal else {
            return;
        };
        form.auth_mode = mode;
        form.status_message = None;
        if mode == SshAuthMode::PrivateKey {
            let host = form.host_input.read(cx).value().trim().to_string();
            let key_input = form.key_path_input.clone();
            let current_key = key_input.read(cx).value().trim().to_string();
            let generic_default = detect_default_ssh_key(None)
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            if (current_key.is_empty() || current_key == generic_default)
                && let Some(detected) =
                    detect_default_ssh_key((!host.is_empty()).then_some(host.as_str()))
            {
                let detected_str = detected.display().to_string();
                key_input.update(cx, |s, cx| s.set_value(detected_str, window, cx));
            }
        }
        cx.notify();
    }

    pub fn toggle_network_modal_sftp_sudo(&mut self, cx: &mut Context<Self>) {
        if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
            form.sftp_sudo = !form.sftp_sudo;
            form.status_message = None;
            cx.notify();
        }
    }

    pub fn toggle_network_modal_auto_connect(&mut self, cx: &mut Context<Self>) {
        if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
            form.auto_connect = !form.auto_connect;
            form.status_message = None;
            cx.notify();
        }
    }

    pub fn toggle_network_modal_save_password(&mut self, cx: &mut Context<Self>) {
        if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
            form.save_password = !form.save_password;
            form.status_message = None;
            cx.notify();
        }
    }

    pub fn network_pick_ssh_key_file(&mut self, _cx: &mut Context<Self>) {
        let ssh_dir = dirs::home_dir()
            .map(|h| h.join(".ssh"))
            .filter(|p| p.is_dir())
            .or_else(dirs::home_dir);
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                pick_files_dialog("Select SSH Private Key File", ssh_dir.as_deref())
            })
            .await
            .unwrap_or_else(|e| Err(format!("SSH key picker failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::NetworkPickedKeyPath(res));
        });
    }

    fn build_network_conn_from_modal(
        &self,
        cx: &Context<Self>,
    ) -> Result<(NetworkConnection, String, String), String> {
        let Some(ActiveModal::NetworkConnect(ref form)) = self.active_modal else {
            return Err("No active network form.".to_string());
        };
        let raw_host = form.host_input.read(cx).value().trim().to_string();
        if raw_host.is_empty() {
            return Err(if form.protocol == NetworkProtocol::Smb {
                "Enter a shared folder path (e.g. \\\\server\\share).".to_string()
            } else {
                "Enter a host name or IP address.".to_string()
            });
        }

        let host = if form.protocol == NetworkProtocol::Smb {
            normalize_smb_share_path(&raw_host)
                .ok_or_else(|| "Invalid SMB path (expected \\\\server\\share).".to_string())?
        } else {
            raw_host
        };

        let port = form
            .port_input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .unwrap_or_else(|_| form.protocol.default_port());
        let name = form.name_input.read(cx).value().trim().to_string();
        let username = form.username_input.read(cx).value().trim().to_string();
        let password = form.password_input.read(cx).value().to_string();
        let sudo_password = form.sudo_password_input.read(cx).value().to_string();
        let remote_path = normalize_remote_path(form.remote_path_input.read(cx).value().trim());
        let key_str = form.key_path_input.read(cx).value().trim().to_string();
        let private_key_path = if form.protocol == NetworkProtocol::Sftp
            && form.auth_mode == SshAuthMode::PrivateKey
            && !key_str.is_empty()
        {
            Some(PathBuf::from(key_str))
        } else {
            None
        };
        let sftp_sudo = form.protocol == NetworkProtocol::Sftp && form.sftp_sudo;

        let conn = NetworkConnection {
            id: form.editing_id.unwrap_or_else(Uuid::new_v4),
            name,
            protocol: form.protocol,
            host,
            port,
            username,
            remote_path,
            auth_mode: form.auth_mode,
            private_key_path,
            sftp_sudo,
            save_password: form.save_password,
            auto_connect: form.auto_connect,
        };
        Ok((conn, password, sudo_password))
    }

    pub fn test_network_modal_connection(&mut self, cx: &mut Context<Self>) {
        let (conn, password, sudo_password) = match self.build_network_conn_from_modal(cx) {
            Ok(v) => v,
            Err(err) => {
                if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
                    form.status_message = Some(err);
                    form.status_is_error = true;
                }
                cx.notify();
                return;
            }
        };
        if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
            form.busy = true;
            form.status_message = Some("Testing connection...".to_string());
            form.status_is_error = false;
        }
        cx.notify();

        let tx = self.bg_tx.clone();
        let pool = self.remote_pool.clone();
        tokio_runtime().spawn(async move {
            let result = match conn.protocol {
                NetworkProtocol::Smb => {
                    let unc = conn.host.clone();
                    let user = conn.username.clone();
                    let pass = password.clone();
                    tokio::task::spawn_blocking(move || {
                        let connected = connect_smb_share(
                            &unc,
                            (!user.is_empty()).then_some(user.as_str()),
                            (!pass.is_empty()).then_some(pass.as_str()),
                        )?;
                        let count = std::fs::read_dir(&connected)
                            .map(|rd| rd.count())
                            .map_err(|e| format!("Share connected, but folder read failed: {e}"))?;
                        Ok(format!("Connected to {connected} ({count} items)"))
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("SMB test failed: {e}")))
                }
                _ => {
                    let creds = RemoteCredentials {
                        password: (!password.is_empty()).then_some(password),
                        sudo_password: (!sudo_password.is_empty()).then_some(sudo_password),
                    };
                    pool.test_connection(&conn, &creds).await
                }
            };
            let _ = tx.unbounded_send(BgEvent::NetworkTestFinished { result });
        });
    }

    pub fn save_and_connect_network_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (conn, password, sudo_password) = match self.build_network_conn_from_modal(cx) {
            Ok(v) => v,
            Err(err) => {
                if let Some(ActiveModal::NetworkConnect(ref mut form)) = self.active_modal {
                    form.status_message = Some(err);
                    form.status_is_error = true;
                }
                cx.notify();
                return;
            }
        };

        if !password.is_empty() {
            self.session_passwords.insert(conn.id, password.clone());
            if conn.save_password {
                if let Err(err) =
                    save_network_password(&conn.id.to_string(), &conn.username, &password)
                {
                    self.show_toast(err, ToastKind::Error, window, cx);
                }
            } else {
                let _ = delete_network_password(&conn.id.to_string());
            }
        } else if !conn.save_password {
            self.session_passwords.remove(&conn.id);
            let _ = delete_network_password(&conn.id.to_string());
        }

        let sudo_cred_key = format!("{}:sudo", conn.id);
        if conn.sftp_sudo && !sudo_password.is_empty() {
            self.session_sudo_passwords
                .insert(conn.id, sudo_password.clone());
            if conn.save_password {
                if let Err(err) =
                    save_network_password(&sudo_cred_key, &conn.username, &sudo_password)
                {
                    self.show_toast(err, ToastKind::Error, window, cx);
                }
            } else {
                let _ = delete_network_password(&sudo_cred_key);
            }
        } else {
            self.session_sudo_passwords.remove(&conn.id);
            let _ = delete_network_password(&sudo_cred_key);
        }

        self.settings.upsert_network_connection(conn.clone());
        let _ = self.settings.save();
        self.close_modal(cx);
        self.open_network_connection_target(conn, false, false, true, window, cx);
    }

    pub fn open_network_connection(
        &mut self,
        conn: NetworkConnection,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_network_connection_target(conn, new_tab, false, false, window, cx);
    }

    pub fn open_network_connection_in_split(
        &mut self,
        conn: NetworkConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_network_connection_target(conn, false, true, false, window, cx);
    }

    /// Immediately switches (or opens) the target pane to `target` in an empty loading state
    /// without firing a directory list yet, so SMB connections switch views in <1 ms before the
    /// background connect + list worker finishes.
    fn prepare_pending_smb_pane(
        &mut self,
        target: Location,
        new_tab: bool,
        in_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Uuid, PaneSide, u64, SortSpec)> {
        if in_split {
            let was_split = self.tabs.get(self.active_tab_index)?.model.split_enabled;
            let target_side = if was_split {
                self.tabs[self.active_tab_index]
                    .model
                    .active_pane
                    .opposite()
            } else {
                PaneSide::Right
            };
            if !was_split {
                self.toggle_split_active_tab(window, cx);
            }
            let prev_sort = self
                .active_tab()
                .map(|t| t.model.pane(target_side).sort)
                .unwrap_or_default();
            let resolved_sort = self.resolve_sort_for_location(&target, prev_sort);
            let tab = self.active_tab_mut()?;
            let tab_id = tab.model.id;
            tab.model.active_pane = target_side;
            let pane = tab.model.pane_mut(target_side);
            pane.navigate_to(target.clone());
            pane.sort = resolved_sort;
            pane.entries.clear();
            pane.filtered_indices.clear();
            pane.loading = true;
            pane.error = None;
            pane.load_generation = pane.load_generation.wrapping_add(1);
            let generation = pane.load_generation;
            let sort = pane.sort;
            let ui = tab.pane_ui_mut(target_side);
            ui.watcher = None;
            ui.editing_address = false;
            let display = target.display_path();
            ui.address_input
                .update(cx, |s, cx| s.set_value(display, window, cx));
            ui.filter_input
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.save_session(Some(window));
            self.focus_handle.focus(window, cx);
            cx.notify();
            return Some((tab_id, target_side, generation, sort));
        }

        if new_tab && self.settings.show_tabs {
            let mut model = TabModel::new(
                target.clone(),
                self.settings.default_view_mode,
                self.settings.show_hidden_files,
            );
            model.left.sort = self.resolve_sort_for_location(&target, SortSpec::default());
            model.left.loading = true;
            model.left.load_generation = model.left.load_generation.wrapping_add(1);
            let tab_id = model.id;
            let generation = model.left.load_generation;
            let sort = model.left.sort;
            let left_ui = self.create_pane_ui(tab_id, PaneSide::Left, &target, window, cx);
            self.tabs.push(TabUiState {
                model,
                left_ui,
                right_ui: None,
            });
            self.active_tab_index = self.tabs.len() - 1;
            self.save_session(Some(window));
            self.focus_handle.focus(window, cx);
            cx.notify();
            return Some((tab_id, PaneSide::Left, generation, sort));
        }

        let side = self
            .active_tab()
            .map(|t| t.model.active_pane)
            .unwrap_or(PaneSide::Left);
        let prev_sort = self
            .active_tab()
            .map(|t| t.model.pane(side).sort)
            .unwrap_or_default();
        let resolved_sort = self.resolve_sort_for_location(&target, prev_sort);
        let tab = self.active_tab_mut()?;
        let tab_id = tab.model.id;
        let pane = tab.model.pane_mut(side);
        pane.navigate_to(target.clone());
        pane.sort = resolved_sort;
        pane.entries.clear();
        pane.filtered_indices.clear();
        pane.loading = true;
        pane.error = None;
        pane.load_generation = pane.load_generation.wrapping_add(1);
        let generation = pane.load_generation;
        let sort = pane.sort;
        let ui = tab.pane_ui_mut(side);
        ui.watcher = None;
        ui.editing_address = false;
        let display = target.display_path();
        ui.address_input
            .update(cx, |s, cx| s.set_value(display, window, cx));
        ui.filter_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.save_session(Some(window));
        self.focus_handle.focus(window, cx);
        cx.notify();
        Some((tab_id, side, generation, sort))
    }

    fn open_network_connection_target(
        &mut self,
        conn: NetworkConnection,
        new_tab: bool,
        in_split: bool,
        explicit_connect: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let already_connected = self.is_network_connected(conn.id);

        match conn.protocol {
            NetworkProtocol::Smb => {
                if already_connected && !explicit_connect {
                    let target = Location::local(resolve_smb_local_path(&conn.host));
                    if in_split {
                        self.open_in_opposite_pane(target, window, cx);
                    } else if new_tab && self.settings.show_tabs {
                        self.open_new_tab(target, window, cx);
                    } else {
                        self.navigate_active_pane(target, window, cx);
                    }
                    return;
                }
                let conn_id = conn.id;
                let unc = conn.host.clone();
                let Some((tab_id, side, generation, sort)) = self.prepare_pending_smb_pane(
                    Location::local(&unc),
                    new_tab,
                    in_split,
                    window,
                    cx,
                ) else {
                    return;
                };
                let user = conn.username.clone();
                let pass = self
                    .resolve_remote_credentials(conn.id)
                    .password
                    .unwrap_or_default();
                let tx = self.bg_tx.clone();
                tokio_runtime().spawn(async move {
                    let unc_for_event = unc.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        let connected = if user.is_empty() && pass.is_empty() && Path::new(&unc).is_dir() {
                            unc
                        } else {
                            connect_smb_share(
                                &unc,
                                (!user.is_empty()).then_some(user.as_str()),
                                (!pass.is_empty()).then_some(pass.as_str()),
                            )?
                        };
                        let mut entries = texplorer_vfs::list_location(&Location::local(&connected))?;
                        sort_entries(&mut entries, sort);
                        Ok((connected, entries))
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("SMB connection worker failed: {e}")));
                    let _ = tx.unbounded_send(BgEvent::SmbConnectFinished {
                        conn_id: Some(conn_id),
                        unc: unc_for_event,
                        tab_id,
                        side,
                        generation,
                        sort,
                        result,
                    });
                });
            }
            NetworkProtocol::Sftp
            | NetworkProtocol::Ftp
            | NetworkProtocol::Ftps
            | NetworkProtocol::WebDav => {
                let target = Location::remote(
                    conn.id,
                    conn.display_name(),
                    conn.protocol,
                    conn.normalized_remote_path(),
                );
                if in_split {
                    self.open_in_opposite_pane(target, window, cx);
                } else if new_tab && self.settings.show_tabs {
                    self.open_new_tab(target, window, cx);
                } else {
                    self.navigate_active_pane(target, window, cx);
                }
            }
        }
    }

    pub fn open_ssh_terminal(&mut self, conn: &NetworkConnection, cx: &mut Context<Self>) {
        let host = conn.host.trim();
        if host.is_empty() {
            return;
        }
        let target = if conn.username.trim().is_empty() {
            host.to_string()
        } else {
            format!("{}@{host}", conn.username.trim())
        };
        let port = if conn.port == 0 { 22 } else { conn.port };
        let term = self.settings.terminal_command.clone();
        let key_arg = conn
            .private_key_path
            .as_ref()
            .filter(|_| conn.auth_mode == SshAuthMode::PrivateKey)
            .map(|p| p.display().to_string());
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let mut ssh_args = vec!["ssh".to_string(), target, "-p".to_string(), port.to_string()];
                if let Some(k) = key_arg {
                    ssh_args.push("-i".to_string());
                    ssh_args.push(k);
                }
                let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
                if is_elevated() {
                    let arg_line = ssh_args
                        .iter()
                        .map(|a| {
                            if a.contains(' ') {
                                format!("\"{}\"", a.replace('"', "\\\""))
                            } else {
                                a.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    let (exe, full_args) = if term.to_ascii_lowercase().contains("wt") {
                        (term.as_str(), arg_line)
                    } else {
                        ("cmd.exe", format!("/K {arg_line}"))
                    };
                    if spawn_as_desktop_user(exe, &full_args, &home).is_ok() {
                        return Ok(None);
                    }
                }
                let spawn_res = if term.to_ascii_lowercase().contains("wt") {
                    std::process::Command::new(&term).args(&ssh_args).spawn()
                } else {
                    std::process::Command::new("cmd.exe")
                        .arg("/K")
                        .args(&ssh_args)
                        .spawn()
                };
                spawn_res
                    .map(|_| None)
                    .map_err(|e| format!("Failed launching SSH terminal: {e}"))
            })
            .await
            .unwrap_or_else(|e| Err(format!("SSH terminal launch failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::ShellOpFinished {
                result,
                refresh_side: None,
            });
        });
        self.set_toast_simple("Opening SSH terminal...", ToastKind::Info, cx);
    }

    fn leave_panes_matching<F>(
        &mut self,
        predicate: F,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: Fn(&Location) -> bool,
    {
        let mut panes_to_reload: Vec<(Uuid, PaneSide)> = Vec::new();
        for tab in &mut self.tabs {
            let tab_id = tab.model.id;
            let mut sides = vec![PaneSide::Left];
            if tab.model.right.is_some() {
                sides.push(PaneSide::Right);
            }
            for side in sides {
                if predicate(&tab.model.pane(side).location) {
                    let home = Location::Home;
                    let display = home.display_path();
                    tab.model.pane_mut(side).navigate_to(home);
                    // Drop the directory watcher first so Windows releases open handles on SMB shares.
                    let ui = tab.pane_ui_mut(side);
                    ui.watcher = None;
                    ui.editing_address = false;
                    ui.address_input
                        .update(cx, |s, cx| s.set_value(display, window, cx));
                    ui.filter_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    panes_to_reload.push((tab_id, side));
                }
            }
        }
        if !panes_to_reload.is_empty() {
            self.stop_video_playback();
            for (tab_id, side) in panes_to_reload {
                self.reload_pane_by_id(tab_id, side, cx);
                self.rebind_watcher(tab_id, side);
            }
            self.save_session(Some(window));
        }
    }

    fn should_cancel_smb_ipc(&self, unc: &str) -> bool {
        let Some(target_host) = smb_server_host(unc) else {
            return false;
        };
        !self.settings.network_connections.iter().any(|c| {
            c.protocol == NetworkProtocol::Smb
                && self.connected_smb_ids.contains(&c.id)
                && smb_server_host(&c.host).as_deref() == Some(target_host.as_str())
        })
    }

    pub fn disconnect_network_connection(
        &mut self,
        conn: NetworkConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = conn.id;
        let name = conn.display_name();
        let pool = self.remote_pool.clone();
        let tx = self.bg_tx.clone();
        if !conn.save_password {
            self.session_passwords.remove(&id);
            self.session_sudo_passwords.remove(&id);
        }
        if conn.protocol == NetworkProtocol::Smb {
            let unc = conn.host.clone();
            let unc_match = unc.clone();
            self.leave_panes_matching(
                |loc| {
                    loc.as_local_path()
                        .is_some_and(|p| smb_path_matches_share(p, &unc_match))
                },
                window,
                cx,
            );
            self.connected_smb_ids.remove(&id);
            let same_unc_ids: Vec<Uuid> = self
                .settings
                .network_connections
                .iter()
                .filter(|c| {
                    c.protocol == NetworkProtocol::Smb
                        && smb_path_matches_share(Path::new(&c.host), &unc)
                })
                .map(|c| c.id)
                .collect();
            for cid in same_unc_ids {
                self.connected_smb_ids.remove(&cid);
            }
            let cancel_ipc = self.should_cancel_smb_ipc(&unc);
            tokio_runtime().spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    disconnect_smb_share(&unc, cancel_ipc)
                        .map(|()| Some(format!("Disconnected {name}")))
                })
                .await
                .unwrap_or_else(|e| Err(format!("Disconnect failed: {e}")));
                let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                    result: res,
                    refresh_side: None,
                });
            });
        } else {
            self.leave_panes_matching(
                |loc| matches!(loc, Location::Remote { connection_id, .. } if *connection_id == id),
                window,
                cx,
            );
            tokio_runtime().spawn(async move {
                pool.disconnect(id).await;
                let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                    result: Ok(Some(format!("Disconnected {name}"))),
                    refresh_side: None,
                });
            });
        }
        cx.notify();
    }

    pub fn disconnect_smb_unc(
        &mut self,
        unc: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let display = smb_share_root(Path::new(&unc)).unwrap_or_else(|| unc.clone());
        let match_unc = display.clone();
        self.leave_panes_matching(
            |loc| {
                loc.as_local_path()
                    .is_some_and(|p| smb_path_matches_share(p, &match_unc))
            },
            window,
            cx,
        );
        let matching_ids: Vec<Uuid> = self
            .settings
            .network_connections
            .iter()
            .filter(|c| {
                c.protocol == NetworkProtocol::Smb
                    && smb_path_matches_share(Path::new(&c.host), &display)
            })
            .map(|c| c.id)
            .collect();
        for cid in matching_ids {
            self.connected_smb_ids.remove(&cid);
        }
        let cancel_ipc = self.should_cancel_smb_ipc(&display);
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let label = display.clone();
            let res = tokio::task::spawn_blocking(move || {
                disconnect_smb_share(&display, cancel_ipc)
                    .map(|()| Some(format!("Disconnected {label}")))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Disconnect failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                result: res,
                refresh_side: None,
            });
        });
        cx.notify();
    }

    pub fn reorder_network_connection(
        &mut self,
        from_id: Uuid,
        to_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        if self.settings.reorder_network_connection(from_id, to_id) {
            let _ = self.settings.save();
            cx.notify();
        }
    }

    pub fn move_network_connection(&mut self, id: Uuid, delta: isize, cx: &mut Context<Self>) {
        if self.settings.move_network_connection(id, delta) {
            let _ = self.settings.save();
            cx.notify();
        }
    }

    pub fn prompt_remove_network_connection(
        &mut self,
        conn: NetworkConnection,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.active_modal = Some(ActiveModal::ConfirmRemoveNetwork {
            id: conn.id,
            name: conn.display_name(),
            host: conn.host,
            protocol_badge: conn.protocol.short_badge(),
        });
        cx.notify();
    }

    pub fn confirm_remove_network_connection(&mut self, cx: &mut Context<Self>) {
        let Some(ActiveModal::ConfirmRemoveNetwork { id, .. }) = self.active_modal.take() else {
            return;
        };
        self.remove_network_connection(id, cx);
        cx.notify();
    }

    pub fn remove_network_connection(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.settings.remove_network_connection(id) {
            let _ = self.settings.save();
            self.connected_smb_ids.remove(&id);
            self.session_passwords.remove(&id);
            self.session_sudo_passwords.remove(&id);
            let _ = delete_network_password(&id.to_string());
            let _ = delete_network_password(&format!("{id}:sudo"));
            let pool = self.remote_pool.clone();
            tokio_runtime().spawn(async move {
                pool.disconnect(id).await;
            });
            self.set_toast_simple("Removed network connection", ToastKind::Info, cx);
        }
    }

    fn open_remote_file_cached(
        &mut self,
        connection_id: Uuid,
        remote_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
            return;
        };
        let filename = remote_path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("remote_file")
            .to_string();
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("TExplorer")
            .join("remote-cache")
            .join(connection_id.to_string());
        let local_dest = cache_dir.join(&filename);
        self.show_toast(
            format!("Downloading {filename}..."),
            ToastKind::Info,
            window,
            cx,
        );
        let creds = self.resolve_remote_credentials(connection_id);
        let pool = self.remote_pool.clone();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = pool
                .download_file(&conn, &creds, &remote_path, &local_dest)
                .await
                .map(|_| local_dest);
            let _ = tx.unbounded_send(BgEvent::RemoteFileOpened { result });
        });
    }

    pub fn download_remote_file_to_local(
        &mut self,
        side: PaneSide,
        connection_id: Uuid,
        remote_path: String,
        filename: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
            return;
        };
        let dest_dir = self
            .active_tab()
            .filter(|t| t.model.split_enabled)
            .and_then(|t| {
                t.model
                    .pane(side.opposite())
                    .location
                    .as_local_path()
                    .map(|p| p.to_path_buf())
            })
            .or_else(dirs::download_dir)
            .unwrap_or_else(std::env::temp_dir);
        let dest_file = unique_keep_both_path(&dest_dir.join(&filename));
        let refresh_opposite = self
            .active_tab()
            .filter(|t| t.model.split_enabled)
            .and_then(|t| {
                t.model
                    .pane(side.opposite())
                    .location
                    .as_local_path()
                    .map(|_| side.opposite())
            });
        self.show_toast(
            format!("Downloading {filename} to {}...", dest_dir.display()),
            ToastKind::Info,
            window,
            cx,
        );
        let creds = self.resolve_remote_credentials(connection_id);
        let pool = self.remote_pool.clone();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = pool
                .download_file(&conn, &creds, &remote_path, &dest_file)
                .await
                .map(|_| Some(format!("Downloaded {filename}")));
            let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                result,
                refresh_side: refresh_opposite,
            });
        });
    }

    pub fn open_remote_new_folder_prompt(
        &mut self,
        side: PaneSide,
        connection_id: Uuid,
        parent_remote_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            "New Remote Folder",
            "Create",
            "new-folder",
            TextPromptKind::RemoteNewFolder {
                side,
                connection_id,
                parent_remote_path,
            },
            window,
            cx,
        );
    }

    pub fn open_remote_rename_prompt(
        &mut self,
        side: PaneSide,
        connection_id: Uuid,
        remote_path: String,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            "Rename Remote Item",
            "Rename",
            &current_name,
            TextPromptKind::RemoteRename {
                side,
                connection_id,
                remote_path,
            },
            window,
            cx,
        );
    }

    pub fn delete_remote_entry(
        &mut self,
        side: PaneSide,
        connection_id: Uuid,
        remote_path: String,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self.settings.network_connection(connection_id).cloned() else {
            return;
        };
        let creds = self.resolve_remote_credentials(connection_id);
        let pool = self.remote_pool.clone();
        let tx = self.bg_tx.clone();
        let name = remote_path
            .rsplit('/')
            .next()
            .unwrap_or(&remote_path)
            .to_string();
        tokio_runtime().spawn(async move {
            let result = pool
                .delete_entry(&conn, &creds, &remote_path, is_dir)
                .await
                .map(|()| Some(format!("Deleted remote item \"{name}\"")));
            let _ = tx.unbounded_send(BgEvent::RemoteOpFinished {
                result,
                refresh_side: Some(side),
            });
        });
        cx.notify();
    }

    fn default_p2p_dest_dir(&self) -> PathBuf {
        self.active_tab()
            .and_then(|t| t.model.active_pane_ref().location.as_local_path())
            .filter(|p| p.is_dir())
            .map(|p| p.to_path_buf())
            .or_else(dirs::download_dir)
            .unwrap_or_else(std::env::temp_dir)
    }

    pub fn open_p2p_modal_from_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self
            .active_tab()
            .map(|t| t.model.active_pane)
            .unwrap_or(PaneSide::Left);
        let selected = self.selected_local_paths(side);
        let tab = if selected.is_empty() && self.active_p2p_share.is_none() {
            P2pModalTab::Receive
        } else {
            P2pModalTab::Send
        };
        self.open_p2p_modal(tab, selected, window, cx);
    }

    pub fn open_p2p_send_modal(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_p2p_modal(P2pModalTab::Send, paths, window, cx);
    }

    pub fn open_p2p_send_to_peer(
        &mut self,
        peer: NearbyPeer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = self
            .active_tab()
            .map(|t| t.model.active_pane)
            .unwrap_or(PaneSide::Left);
        let selected = self.selected_local_paths(side);
        if selected.is_empty() {
            self.open_p2p_modal(P2pModalTab::Send, Vec::new(), window, cx);
            self.show_toast(
                format!(
                    "Select files in a folder first to send directly to {}.",
                    peer.device_name
                ),
                ToastKind::Info,
                window,
                cx,
            );
            return;
        }
        let svc = self.ensure_p2p_service();
        let peer_name = peer.device_name.clone();
        self.show_toast(
            format!("Sending P2P request to {peer_name}..."),
            ToastKind::Info,
            window,
            cx,
        );
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            if let Err(err) = svc.send_to_peer(peer, selected).await {
                let _ = tx.unbounded_send(BgEvent::P2p(P2pEvent::EndpointError(err)));
            }
        });
    }

    fn open_p2p_modal(
        &mut self,
        tab: P2pModalTab,
        selected_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.quicklook_open = false;
        self.stop_video_playback();
        self.modal_subs.clear();
        let _ = self.ensure_p2p_service();

        let dest_dir = self.default_p2p_dest_dir();
        let ticket_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("input.p2p_code_placeholder")));
        let sub = cx.subscribe_in(
            &ticket_input,
            window,
            |this, state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Some(ActiveModal::P2p(ref mut m)) = this.active_modal
                {
                    m.ticket_text = state.read(cx).value().to_string();
                    m.error = None;
                    cx.notify();
                }
            },
        );
        self.modal_subs.push(sub);
        if tab == P2pModalTab::Receive {
            ticket_input.update(cx, |s, cx| s.focus(window, cx));
        }

        self.active_modal = Some(ActiveModal::P2p(P2pModalState {
            tab,
            selected_paths,
            ticket_input,
            ticket_text: String::new(),
            dest_dir,
            generating_share: false,
            error: None,
        }));
        cx.notify();
    }

    pub fn set_p2p_modal_tab(
        &mut self,
        tab: P2pModalTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ActiveModal::P2p(ref mut m)) = self.active_modal {
            m.tab = tab;
            m.error = None;
            if tab == P2pModalTab::Receive {
                let input = m.ticket_input.clone();
                input.update(cx, |s, cx| s.focus(window, cx));
            }
            cx.notify();
        }
    }

    pub fn p2p_pick_send_files(&mut self, _cx: &mut Context<Self>) {
        let initial = self.default_p2p_dest_dir();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                pick_files_dialog("Select files to send via P2P", Some(&initial))
            })
            .await
            .unwrap_or_else(|e| Err(format!("File picker task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::P2pPickedSendPaths(res));
        });
    }

    pub fn p2p_pick_send_folder(&mut self, _cx: &mut Context<Self>) {
        let initial = self.default_p2p_dest_dir();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                pick_folder_dialog("Select folder to send via P2P", Some(&initial))
                    .map(|opt| opt.into_iter().collect())
            })
            .await
            .unwrap_or_else(|e| Err(format!("Folder picker task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::P2pPickedSendPaths(res));
        });
    }

    pub fn p2p_pick_dest_folder(&mut self, _cx: &mut Context<Self>) {
        let initial = match &self.active_modal {
            Some(ActiveModal::P2p(m)) if m.dest_dir.is_dir() => m.dest_dir.clone(),
            _ => self.default_p2p_dest_dir(),
        };
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                pick_folder_dialog("Choose P2P receive destination folder", Some(&initial))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Folder picker task failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::P2pPickedDestDir(res));
        });
    }

    pub fn generate_p2p_share_code(&mut self, cx: &mut Context<Self>) {
        let paths = match &mut self.active_modal {
            Some(ActiveModal::P2p(m)) if !m.selected_paths.is_empty() => {
                m.generating_share = true;
                m.error = None;
                m.selected_paths.clone()
            }
            _ => return,
        };
        let svc = self.ensure_p2p_service();
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let result = svc.create_share_offer(paths).await;
            let _ = tx.unbounded_send(BgEvent::P2pShareCreated { result });
        });
        cx.notify();
    }

    /// Returns `true` while a P2P share server is hosting files or any P2P transfer is active.
    pub fn is_p2p_active(&self) -> bool {
        self.active_p2p_share.is_some() || !self.active_p2p_transfers.is_empty()
    }

    pub fn stop_active_p2p_share(&mut self, cx: &mut Context<Self>) {
        if let Some(share) = self.active_p2p_share.take() {
            if let Some(svc) = self.p2p_service.clone() {
                tokio_runtime().spawn(async move {
                    svc.cancel_share_offer(share.transfer_id).await;
                });
            }
            self.set_toast_simple("Stopped P2P share", ToastKind::Info, cx);
        }
    }

    pub fn send_p2p_to_peer(&mut self, peer: NearbyPeer, cx: &mut Context<Self>) {
        let paths = match &self.active_modal {
            Some(ActiveModal::P2p(m)) if !m.selected_paths.is_empty() => m.selected_paths.clone(),
            _ => return,
        };
        let peer_name = peer.device_name.clone();
        let svc = self.ensure_p2p_service();
        let tx = self.bg_tx.clone();
        self.set_toast_simple(
            format!("Waiting for {peer_name} to accept P2P transfer..."),
            ToastKind::Info,
            cx,
        );
        tokio_runtime().spawn(async move {
            if let Err(err) = svc.send_to_peer(peer, paths).await {
                let _ = tx.unbounded_send(BgEvent::P2p(P2pEvent::EndpointError(err)));
            }
        });
    }

    pub fn start_p2p_receive_from_modal(&mut self, cx: &mut Context<Self>) {
        let (ticket_code, dest_dir) = match &self.active_modal {
            Some(ActiveModal::P2p(m)) => (m.ticket_text.trim().to_string(), m.dest_dir.clone()),
            _ => return,
        };
        if let Err(err) = decode_ticket(&ticket_code) {
            if let Some(ActiveModal::P2p(ref mut m)) = self.active_modal {
                m.error = Some(err);
            }
            cx.notify();
            return;
        }
        let svc = self.ensure_p2p_service();
        let tx = self.bg_tx.clone();
        self.set_toast_simple("Connecting to P2P sender...", ToastKind::Info, cx);
        tokio_runtime().spawn(async move {
            if let Err(err) = svc.receive_from_ticket(&ticket_code, dest_dir).await {
                let _ = tx.unbounded_send(BgEvent::P2p(P2pEvent::EndpointError(err)));
            }
        });
    }

    pub fn respond_incoming_p2p(
        &mut self,
        transfer_id: Uuid,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.incoming_p2p_offers
            .retain(|o| o.transfer_id != transfer_id);
        let dest = if accept {
            let chosen = match &self.active_modal {
                Some(ActiveModal::P2p(m)) => m.dest_dir.clone(),
                _ => self.default_p2p_dest_dir(),
            };
            if !matches!(self.active_modal, Some(ActiveModal::P2p(_))) {
                self.open_p2p_modal(P2pModalTab::Receive, Vec::new(), window, cx);
            }
            Some(chosen)
        } else {
            None
        };
        let svc = self.ensure_p2p_service();
        tokio_runtime().spawn(async move {
            svc.respond_to_incoming(transfer_id, dest).await;
        });
        cx.notify();
    }

    fn set_toast_simple(
        &mut self,
        message: impl Into<SharedString>,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let id = self.toast_seq;
        self.toast = Some(ToastBanner {
            message: message.into(),
            kind,
            id,
        });
        let bg_tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            tokio::time::sleep(Duration::from_millis(3200)).await;
            let _ = bg_tx.unbounded_send(BgEvent::DismissToast(id));
        });
        cx.notify();
    }

    fn show_toast(
        &mut self,
        message: impl Into<SharedString>,
        kind: ToastKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let id = self.toast_seq;
        self.toast = Some(ToastBanner {
            message: message.into(),
            kind,
            id,
        });
        cx.spawn_in(window, async move |weak, cx| {
            smol_sleep(Duration::from_millis(3200)).await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                if this.toast.as_ref().is_some_and(|t| t.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn is_modal_blocking(&self) -> bool {
        self.active_modal.is_some()
            || self.global_search.is_some()
            || self.bulk_rename.is_some()
            || self.command_palette.is_some()
            || !self.conflict_queue.is_empty()
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || !self.focus_handle.is_focused(window) {
            return;
        }
        self.pending_collapse_selection = None;
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;

        let Some(side) = self.active_tab().map(|t| t.model.active_pane) else {
            return;
        };

        // Ctrl+Shift+Up / Ctrl+Shift+Down: select all items from current selection to top/bottom.
        if mods.control
            && mods.shift
            && !mods.alt
            && !mods.platform
            && !self.quicklook_open
            && matches!(key, "up" | "down")
        {
            let to_end = key == "down";
            let moved = if let Some(tab) = self.active_tab_mut() {
                let pane = tab.model.pane_mut(side);
                let total = pane.filtered_indices.len();
                if let Some(idx) = pane.selection.select_to_boundary(to_end, total, true) {
                    pane.recompute_selection_bytes();
                    let scroll_idx = match pane.view_mode {
                        ViewMode::Grid => {
                            let cols = if tab.model.split_enabled { 4 } else { 6 };
                            idx / cols
                        }
                        _ => idx,
                    };
                    tab.pane_ui(side)
                        .scroll_handle
                        .scroll_to_item(scroll_idx, ScrollStrategy::Nearest);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if moved {
                self.sync_preview_for_selection(cx);
                cx.notify();
            }
            return;
        }

        if mods.control || mods.alt || mods.platform {
            return;
        }

        match key {
            "up" | "down" => {
                let delta = if key == "up" { -1 } else { 1 };
                let extend = mods.shift && !self.quicklook_open;
                let moved = if let Some(tab) = self.active_tab_mut() {
                    let pane = tab.model.pane_mut(side);
                    let total = pane.filtered_indices.len();
                    if let Some(idx) = pane.selection.move_cursor(delta, total, extend) {
                        pane.recompute_selection_bytes();
                        let scroll_idx = match pane.view_mode {
                            ViewMode::Grid => {
                                let cols = if tab.model.split_enabled { 4 } else { 6 };
                                idx / cols
                            }
                            _ => idx,
                        };
                        tab.pane_ui(side)
                            .scroll_handle
                            .scroll_to_item(scroll_idx, ScrollStrategy::Nearest);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if moved {
                    self.sync_preview_for_selection(cx);
                    cx.notify();
                }
            }
            "home" | "end" if !self.quicklook_open => {
                let to_end = key == "end";
                let extend = mods.shift;
                let moved = if let Some(tab) = self.active_tab_mut() {
                    let pane = tab.model.pane_mut(side);
                    let total = pane.filtered_indices.len();
                    if let Some(idx) = pane.selection.select_to_boundary(to_end, total, extend) {
                        pane.recompute_selection_bytes();
                        let scroll_idx = match pane.view_mode {
                            ViewMode::Grid => {
                                let cols = if tab.model.split_enabled { 4 } else { 6 };
                                idx / cols
                            }
                            _ => idx,
                        };
                        tab.pane_ui(side)
                            .scroll_handle
                            .scroll_to_item(scroll_idx, ScrollStrategy::Nearest);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if moved {
                    self.sync_preview_for_selection(cx);
                    cx.notify();
                }
            }
            "pageup" | "pagedown" => {
                let delta = if key == "pageup" { -1 } else { 1 };
                if self.quicklook_open {
                    if matches!(
                        self.preview_payload,
                        PreviewPayload::Pdf { page_count, .. } if page_count > 1
                    ) {
                        self.pdf_step_page(delta, cx);
                    }
                } else {
                    let extend = mods.shift;
                    let moved = if let Some(tab) = self.active_tab_mut() {
                        let pane = tab.model.pane_mut(side);
                        let total = pane.filtered_indices.len();
                        if let Some(idx) =
                            pane.selection
                                .move_cursor((delta as isize) * 15, total, extend)
                        {
                            pane.recompute_selection_bytes();
                            let scroll_idx = match pane.view_mode {
                                ViewMode::Grid => {
                                    let cols = if tab.model.split_enabled { 4 } else { 6 };
                                    idx / cols
                                }
                                _ => idx,
                            };
                            tab.pane_ui(side)
                                .scroll_handle
                                .scroll_to_item(scroll_idx, ScrollStrategy::Nearest);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if moved {
                        self.sync_preview_for_selection(cx);
                        cx.notify();
                    }
                }
            }
            "enter" => {
                let target = self.active_tab().and_then(|t| {
                    t.model
                        .pane(side)
                        .primary_selected_entry()
                        .map(|e| (e.location.clone(), e.is_dir()))
                });
                if let Some((loc, is_dir)) = target {
                    self.quicklook_open = false;
                    self.stop_video_playback();
                    self.open_location_or_file(loc, is_dir, window, cx);
                }
            }
            "k" | "p" if self.quicklook_open && self.video_playback.is_some() => {
                self.video_toggle_play(cx);
            }
            "m" if self.quicklook_open && self.video_playback.is_some() => {
                self.video_toggle_mute(cx);
            }
            "left" if self.quicklook_open => {
                if self.video_playback.is_some() {
                    self.video_seek_relative(-5.0, cx);
                } else if matches!(
                    self.preview_payload,
                    PreviewPayload::Pdf { page_count, .. } if page_count > 1
                ) {
                    self.pdf_step_page(-1, cx);
                }
            }
            "right" if self.quicklook_open => {
                if self.video_playback.is_some() {
                    self.video_seek_relative(5.0, cx);
                } else if matches!(
                    self.preview_payload,
                    PreviewPayload::Pdf { page_count, .. } if page_count > 1
                ) {
                    self.pdf_step_page(1, cx);
                }
            }
            "left" if !self.quicklook_open => {
                let can_back = self
                    .active_tab()
                    .is_some_and(|t| t.model.pane(side).can_go_back());
                if can_back {
                    self.go_back(side, window, cx);
                } else {
                    self.go_up(side, window, cx);
                }
            }
            "right" if !self.quicklook_open => {
                let target = self.active_tab().and_then(|t| {
                    let pane = t.model.pane(side);
                    pane.primary_selected_entry().map(|e| {
                        let is_navigable = e.is_dir()
                            || e.location
                                .as_local_path()
                                .is_some_and(is_supported_archive);
                        (e.location.clone(), e.is_dir(), is_navigable)
                    })
                });
                match target {
                    Some((loc, is_dir, true)) => {
                        self.open_location_or_file(loc, is_dir, window, cx);
                    }
                    None => {
                        let can_fwd = self
                            .active_tab()
                            .is_some_and(|t| t.model.pane(side).can_go_forward());
                        if can_fwd {
                            self.go_forward(side, window, cx);
                        }
                    }
                    _ => {}
                }
            }
            "backspace" if !self.quicklook_open => {
                self.go_up(side, window, cx);
            }
            "tab" if !self.quicklook_open => {
                if let Some(tab) = self.active_tab_mut()
                    && tab.model.split_enabled
                {
                    tab.model.active_pane = tab.model.active_pane.opposite();
                    self.sync_preview_for_selection(cx);
                    cx.notify();
                }
            }
            _ if !self.quicklook_open => {
                if let Some(ch) = ev.keystroke.key_char.as_deref()
                    && ch.len() == 1
                    && !ch.chars().all(|c| c.is_control())
                {
                    if self.type_ahead_at.elapsed() > Duration::from_millis(750) {
                        self.type_ahead_buf.clear();
                    }
                    self.type_ahead_at = Instant::now();
                    self.type_ahead_buf.push_str(ch);
                    let prefix = self.type_ahead_buf.clone();

                    let jumped = if let Some(tab) = self.active_tab_mut() {
                        let pane = tab.model.pane_mut(side);
                        if let Some(vis_idx) = pane.find_type_ahead(&prefix) {
                            pane.selection.select_only(vis_idx);
                            pane.recompute_selection_bytes();
                            let scroll_idx = match pane.view_mode {
                                ViewMode::Grid => {
                                    let cols = if tab.model.split_enabled { 4 } else { 6 };
                                    vis_idx / cols
                                }
                                _ => vis_idx,
                            };
                            tab.pane_ui(side)
                                .scroll_handle
                                .scroll_to_item(scroll_idx, ScrollStrategy::Center);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if jumped {
                        self.sync_preview_for_selection(cx);
                        cx.notify();
                    }
                }
            }
            _ => {}
        }
    }
}

fn archive_stem_name(path: &Path) -> String {
    let raw = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Extracted".to_string());
    let lower = raw.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") && raw.len() > 7 {
        return raw[..raw.len() - 7].to_string();
    }
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Extracted".to_string())
}

fn same_volume(a: &Path, b: &Path) -> bool {
    use std::path::Component;
    match (a.components().next(), b.components().next()) {
        (Some(Component::Prefix(pa)), Some(Component::Prefix(pb))) => pa
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&pb.as_os_str().to_string_lossy()),
        _ => true,
    }
}

fn normalize_path_key(path: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        let s = path.to_string_lossy().replace('/', "\\");
        let trimmed = if s.len() > 3 {
            s.trim_end_matches('\\')
        } else {
            s.as_str()
        };
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let s = path.to_string_lossy();
        if s.len() > 1 {
            s.trim_end_matches('/').to_string()
        } else {
            s.into_owned()
        }
    }
}

fn paths_same(a: &Path, b: &Path) -> bool {
    normalize_path_key(a) == normalize_path_key(b)
}

fn is_same_or_descendant_path(candidate: &Path, ancestor: &Path) -> bool {
    let c = normalize_path_key(candidate);
    let a = normalize_path_key(ancestor);
    if c == a {
        return true;
    }
    #[cfg(target_os = "windows")]
    let sep = '\\';
    #[cfg(not(target_os = "windows"))]
    let sep = '/';

    if a.ends_with(sep) {
        c.starts_with(&a)
    } else {
        c.starts_with(&format!("{a}{sep}"))
    }
}

fn filter_effective_transfer_sources(
    kind: TransferKind,
    sources: Vec<PathBuf>,
    dest_dir: &Path,
    ignore_self_nesting: bool,
) -> Vec<PathBuf> {
    sources
        .into_iter()
        .filter(|src| {
            let Some(name) = src.file_name() else {
                return false;
            };
            if kind == TransferKind::Move && paths_same(src, &dest_dir.join(name)) {
                return false;
            }
            if ignore_self_nesting && is_same_or_descendant_path(dest_dir, src) {
                return false;
            }
            true
        })
        .collect()
}

/// Resolves the transfer kind and effective source paths for an incoming native OLE drop.
///
/// Guarantees that dragging a file out of TExplorer (e.g. over Chrome) and bringing it back to
/// drop onto its own folder never duplicates the file unless `Ctrl` is explicitly held, while
/// still allowing drops into subfolders, the opposite split pane, and WinRAR/7-Zip extracts.
fn resolve_native_drop_transfer(
    sources: Vec<PathBuf>,
    dest_dir: &Path,
    from_self_drag: bool,
    ctrl_held: bool,
    has_stage_dir: bool,
) -> Option<(TransferKind, Vec<PathBuf>)> {
    if sources.is_empty() {
        return None;
    }
    let kind = if from_self_drag && !has_stage_dir {
        if ctrl_held || !same_volume(&sources[0], dest_dir) {
            TransferKind::Copy
        } else {
            TransferKind::Move
        }
    } else {
        TransferKind::Copy
    };

    let filtered: Vec<PathBuf> = if !has_stage_dir && !ctrl_held {
        sources
            .into_iter()
            .filter(|src| {
                let Some(name) = src.file_name() else {
                    return false;
                };
                !paths_same(src, &dest_dir.join(name))
            })
            .collect()
    } else {
        sources
    };

    let effective = filter_effective_transfer_sources(kind, filtered, dest_dir, true);
    if effective.is_empty() {
        None
    } else {
        Some((kind, effective))
    }
}

/// Returns `true` when dropping `sources` into `dest_dir` via internal drag-and-drop
/// would actually move or copy at least one item.
pub fn is_valid_internal_drop_target(sources: &[PathBuf], dest_dir: &Path) -> bool {
    if sources.is_empty() {
        return false;
    }
    let kind = if !same_volume(&sources[0], dest_dir) {
        TransferKind::Copy
    } else {
        TransferKind::Move
    };
    !filter_effective_transfer_sources(kind, sources.to_vec(), dest_dir, true).is_empty()
}

async fn smol_sleep(duration: Duration) {
    let (tx, rx) = futures_channel::oneshot::channel::<()>();
    tokio_runtime().spawn(async move {
        tokio::time::sleep(duration).await;
        let _ = tx.send(());
    });
    let _ = rx.await;
}

impl Workspace {
    /// Opens the built-in Disk Space Analyzer view and optionally starts scanning `target`.
    pub fn open_disk_analyzer(
        &mut self,
        target: Option<DiskScanTarget>,
        open_in_new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing_idx) = self.tabs.iter().position(|t| {
            t.model.left.location == Location::DiskAnalyzer
                || t.model
                    .right
                    .as_ref()
                    .is_some_and(|r| r.location == Location::DiskAnalyzer)
        }) {
            self.select_tab(existing_idx, window, cx);
            if let Some(tab) = self.tabs.get_mut(existing_idx) {
                if tab.model.left.location == Location::DiskAnalyzer {
                    tab.model.active_pane = PaneSide::Left;
                } else if tab.model.split_enabled
                    && tab
                        .model
                        .right
                        .as_ref()
                        .is_some_and(|r| r.location == Location::DiskAnalyzer)
                {
                    tab.model.active_pane = PaneSide::Right;
                }
            }
        } else if open_in_new_tab && self.settings.show_tabs {
            self.open_new_tab(Location::DiskAnalyzer, window, cx);
        } else {
            self.navigate_active_pane(Location::DiskAnalyzer, window, cx);
        }

        if let Some(scan_target) = target {
            self.start_disk_scan(scan_target, cx);
        }
        cx.notify();
    }

    /// Opens Disk Space Analyzer targeting the currently active local folder (or volume root).
    pub fn open_disk_analyzer_for_active_folder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let local_path = self
            .active_tab()
            .and_then(|t| t.model.active_pane_ref().location.as_local_path())
            .map(Path::to_path_buf);

        let target = local_path.map(|path| {
            if let Some(vol) = self.volumes.iter().find(|v| v.root_path == path) {
                DiskScanTarget::Volume(vol.clone())
            } else {
                DiskScanTarget::Folder(path)
            }
        });
        self.open_disk_analyzer(target, self.settings.show_tabs, window, cx);
    }

    /// Starts (or restarts) a background disk space analysis for `target`.
    pub fn start_disk_scan(&mut self, target: DiskScanTarget, cx: &mut Context<Self>) {
        self.disk_analyzer.cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.disk_analyzer.cancel = Arc::clone(&cancel);
        self.disk_analyzer.scan_generation = self.disk_analyzer.scan_generation.wrapping_add(1);
        let generation = self.disk_analyzer.scan_generation;

        self.disk_analyzer.target = Some(target.clone());
        self.disk_analyzer.scanning = true;
        self.disk_analyzer.progress = None;
        self.disk_analyzer.error = None;
        self.disk_analyzer.confirm_trash = None;

        let volumes = self.volumes.clone();
        let tx = self.bg_tx.clone();
        spawn_disk_scan(target, volumes, cancel, move |event| {
            let _ = tx.unbounded_send(BgEvent::DiskScan { generation, event });
        });
        cx.notify();
    }

    pub fn rescan_disk_analyzer(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.disk_analyzer.target.clone() {
            self.start_disk_scan(target, cx);
        }
    }

    pub fn cancel_disk_scan(&mut self, cx: &mut Context<Self>) {
        self.disk_analyzer.cancel.store(true, Ordering::Relaxed);
        self.disk_analyzer.scanning = false;
        self.disk_analyzer.progress = None;
        cx.notify();
    }

    pub fn pick_disk_analyzer_folder(&mut self, cx: &mut Context<Self>) {
        let initial_dir = match &self.disk_analyzer.target {
            Some(DiskScanTarget::Folder(p)) => Some(p.clone()),
            Some(DiskScanTarget::Volume(v)) => Some(v.root_path.clone()),
            _ => None,
        };
        let tx = self.bg_tx.clone();
        tokio_runtime().spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                pick_folder_dialog("Select Folder to Analyze", initial_dir.as_deref())
            })
            .await
            .unwrap_or_else(|e| Err(format!("Folder picker failed: {e}")));
            let _ = tx.unbounded_send(BgEvent::DiskPickedFolder(res));
        });
        cx.notify();
    }

    pub fn set_disk_analyzer_tab(&mut self, tab: DiskAnalyzerTab, cx: &mut Context<Self>) {
        if self.disk_analyzer.active_tab != tab {
            self.disk_analyzer.active_tab = tab;
            cx.notify();
        }
    }

    pub fn set_disk_sort_column(&mut self, col: DiskSortColumn, cx: &mut Context<Self>) {
        if self.disk_analyzer.sort.column == col {
            self.disk_analyzer.sort.descending = !self.disk_analyzer.sort.descending;
        } else {
            self.disk_analyzer.sort.column = col;
            self.disk_analyzer.sort.descending = col != DiskSortColumn::Name;
        }
        let show_hidden = self.settings.show_hidden_files;
        self.disk_analyzer.rebuild_views(show_hidden);
        cx.notify();
    }

    pub fn toggle_disk_treemap(&mut self, cx: &mut Context<Self>) {
        self.disk_analyzer.show_treemap = !self.disk_analyzer.show_treemap;
        cx.notify();
    }

    pub fn toggle_disk_denied_only(&mut self, cx: &mut Context<Self>) {
        self.disk_analyzer.denied_only = !self.disk_analyzer.denied_only;
        let show_hidden = self.settings.show_hidden_files;
        self.disk_analyzer.rebuild_views(show_hidden);
        cx.notify();
    }

    pub fn set_disk_ext_filter(
        &mut self,
        ext: Option<String>,
        switch_to_files: bool,
        cx: &mut Context<Self>,
    ) {
        self.disk_analyzer.ext_filter = ext;
        if switch_to_files {
            self.disk_analyzer.active_tab = DiskAnalyzerTab::TopFiles;
        }
        let show_hidden = self.settings.show_hidden_files;
        self.disk_analyzer.rebuild_views(show_hidden);
        cx.notify();
    }

    pub fn clear_disk_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.disk_analyzer.filter_query.clear();
        let input = self.disk_analyzer.filter_input.clone();
        input.update(cx, |s, cx| s.set_value("", window, cx));
        let show_hidden = self.settings.show_hidden_files;
        self.disk_analyzer.rebuild_views(show_hidden);
        cx.notify();
    }

    pub fn toggle_disk_node_expand(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if !self.disk_analyzer.expanded.remove(&id) {
            self.disk_analyzer.expanded.insert(id);
        }
        let show_hidden = self.settings.show_hidden_files;
        self.disk_analyzer.rebuild_views(show_hidden);
        cx.notify();
    }

    pub fn select_disk_node(
        &mut self,
        id: NodeId,
        reveal_in_tree: bool,
        cx: &mut Context<Self>,
    ) {
        self.disk_analyzer.selected_node = Some(id);
        self.disk_analyzer.confirm_trash = None;
        if reveal_in_tree {
            self.disk_analyzer.expand_ancestors_of(id);
            let show_hidden = self.settings.show_hidden_files;
            self.disk_analyzer.rebuild_views(show_hidden);
            if let Some(pos) = self
                .disk_analyzer
                .visible_rows
                .iter()
                .position(|r| r.id == id)
            {
                self.disk_analyzer
                    .tree_scroll
                    .scroll_to_item(pos, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    pub fn set_disk_list_hovered(&mut self, id: Option<NodeId>, cx: &mut Context<Self>) {
        if self.disk_analyzer.list_hovered != id {
            self.disk_analyzer.list_hovered = id;
            cx.notify();
        }
    }

    pub fn set_disk_treemap_root(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.disk_double_click.reset();
        let Some(tree) = &self.disk_analyzer.tree else {
            return;
        };
        let target_dir = match tree.get(id) {
            Some(n) if n.is_dir() => id,
            Some(n) => n.parent.unwrap_or(tree.root),
            None => tree.root,
        };
        self.disk_analyzer.treemap_root = Some(target_dir);
        self.disk_analyzer.treemap_hovered = None;
        cx.notify();
    }

    pub fn disk_treemap_zoom_up(&mut self, cx: &mut Context<Self>) {
        self.disk_double_click.reset();
        let Some(tree) = &self.disk_analyzer.tree else {
            return;
        };
        let cur = self.disk_analyzer.treemap_root.unwrap_or(tree.root);
        if cur != tree.root
            && let Some(parent) = tree.get(cur).and_then(|n| n.parent)
        {
            self.disk_analyzer.treemap_root = Some(parent);
            self.disk_analyzer.treemap_hovered = None;
            cx.notify();
        }
    }

    pub fn register_disk_node_click(&mut self, node_id: NodeId, click_count: usize) -> bool {
        self.disk_double_click
            .register_click(node_id, click_count, false)
    }

    pub fn handle_disk_treemap_hover(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let hit = {
            let cache = self.disk_analyzer.treemap_cache.borrow();
            let lx = f32::from(pos.x) - f32::from(cache.origin.x);
            let ly = f32::from(pos.y) - f32::from(cache.origin.y);
            cache.layout.hit_test(lx, ly)
        };
        if self.disk_analyzer.treemap_hovered != hit {
            self.disk_analyzer.treemap_hovered = hit;
            cx.notify();
        }
    }

    pub fn clear_disk_treemap_hover(&mut self, cx: &mut Context<Self>) {
        if self.disk_analyzer.treemap_hovered.is_some() {
            self.disk_analyzer.treemap_hovered = None;
            cx.notify();
        }
    }

    pub fn handle_disk_treemap_click(
        &mut self,
        pos: Point<Pixels>,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        let hit = {
            let cache = self.disk_analyzer.treemap_cache.borrow();
            let lx = f32::from(pos.x) - f32::from(cache.origin.x);
            let ly = f32::from(pos.y) - f32::from(cache.origin.y);
            cache.layout.hit_test(lx, ly)
        };
        let Some(nid) = hit else {
            self.disk_double_click.reset();
            return;
        };
        if self.register_disk_node_click(nid, click_count) {
            self.set_disk_treemap_root(nid, cx);
            self.select_disk_node(nid, true, cx);
        } else {
            self.select_disk_node(nid, true, cx);
        }
    }

    pub fn handle_disk_treemap_right_click(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let hit = {
            let cache = self.disk_analyzer.treemap_cache.borrow();
            let lx = f32::from(pos.x) - f32::from(cache.origin.x);
            let ly = f32::from(pos.y) - f32::from(cache.origin.y);
            cache.layout.hit_test(lx, ly)
        };
        if let Some(nid) = hit {
            self.open_disk_node_context_menu(nid, pos, cx);
        } else {
            self.disk_treemap_zoom_up(cx);
        }
    }

    pub fn open_disk_node_context_menu(
        &mut self,
        node_id: NodeId,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = &self.disk_analyzer.tree else {
            return;
        };
        let Some(node) = tree.get(node_id) else {
            return;
        };
        let is_dir = node.is_dir();
        let path = tree.full_path(node_id);
        let root_id = tree.root;
        let current_tm_root = self.disk_analyzer.treemap_root.unwrap_or(root_id);
        let can_zoom_in = is_dir && node_id != current_tm_root;
        let can_zoom_out = current_tm_root != root_id;
        let can_delete =
            node_id != root_id && path.as_deref().is_some_and(is_deletable_disk_path);

        self.disk_analyzer.selected_node = Some(node_id);
        self.open_context_menu(
            pos,
            ContextMenuTarget::DiskNode {
                node_id,
                path,
                is_dir,
                can_zoom_in,
                can_zoom_out,
                can_delete,
            },
            cx,
        );
    }

    pub fn reveal_disk_node_in_explorer(
        &mut self,
        id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = &self.disk_analyzer.tree else {
            return;
        };
        let Some(path) = tree.full_path(id) else {
            return;
        };
        let is_dir = tree.get(id).is_some_and(|n| n.is_dir());

        if is_dir {
            let target = Location::local(path);
            if self.settings.show_tabs {
                self.open_new_tab(target, window, cx);
            } else {
                self.navigate_active_pane(target, window, cx);
            }
        } else {
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            let parent = path
                .parent()
                .map(Location::local)
                .unwrap_or(Location::Home);
            if self.settings.show_tabs {
                self.open_tab_with_selection(parent, file_name, window, cx);
            } else {
                if let Some(tab) = self.active_tab_mut() {
                    tab.model.active_pane_mut().pending_select_name = file_name;
                }
                self.navigate_active_pane(parent, window, cx);
            }
        }
    }

    pub fn open_disk_node_item(
        &mut self,
        id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = &self.disk_analyzer.tree else {
            return;
        };
        let Some(path) = tree.full_path(id) else {
            return;
        };
        let is_dir = tree.get(id).is_some_and(|n| n.is_dir());
        if is_dir {
            self.reveal_disk_node_in_explorer(id, window, cx);
        } else if let Err(err) = open_item(&path) {
            self.show_toast(err, ToastKind::Error, window, cx);
        }
    }

    pub fn copy_disk_node_path(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let Some(path) = self
            .disk_analyzer
            .tree
            .as_ref()
            .and_then(|t| t.full_path(id))
        else {
            return;
        };
        self.copy_path_to_clipboard(&path.display().to_string(), cx);
    }

    pub fn prompt_trash_disk_node(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.prompt_delete_disk_node(id, false, cx);
    }

    pub fn prompt_permanent_delete_disk_node(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.prompt_delete_disk_node(id, true, cx);
    }

    fn prompt_delete_disk_node(&mut self, id: NodeId, permanent: bool, cx: &mut Context<Self>) {
        let Some(tree) = &self.disk_analyzer.tree else {
            return;
        };
        if id == tree.root {
            return;
        }
        let Some(node) = tree.get(id) else {
            return;
        };
        let Some(path) = tree.full_path(id) else {
            return;
        };
        if !is_deletable_disk_path(&path) {
            return;
        }
        self.disk_analyzer.confirm_trash = Some(DiskTrashConfirm {
            node_id: id,
            path,
            name: node.name.to_string(),
            is_dir: node.is_dir(),
            size_bytes: node.logical_size,
            permanent,
        });
        cx.notify();
    }

    pub fn cancel_trash_disk_node(&mut self, cx: &mut Context<Self>) {
        if !self.disk_analyzer.trashing {
            self.disk_analyzer.confirm_trash = None;
            cx.notify();
        }
    }

    pub fn confirm_trash_disk_node(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.disk_analyzer.confirm_trash.clone() else {
            return;
        };
        if self.disk_analyzer.trashing || !is_deletable_disk_path(&confirm.path) {
            return;
        }
        self.disk_analyzer.trashing = true;
        let tx = self.bg_tx.clone();
        let node_id = confirm.node_id;
        let path = confirm.path.clone();
        let name = confirm.name.clone();
        let permanent = confirm.permanent;
        let path_for_op = path.clone();
        if let Err(err) = std::thread::Builder::new()
            .name("texplorer-disk-trash".to_string())
            .spawn(move || {
                let result = if permanent {
                    delete_permanently_batch(&[path_for_op]).map(|()| Vec::new())
                } else {
                    move_to_trash_tracked(&[path_for_op])
                };
                let _ = tx.unbounded_send(BgEvent::DiskTrashFinished {
                    node_id,
                    path,
                    name,
                    permanent,
                    result,
                });
            })
        {
            let _ = self.bg_tx.unbounded_send(BgEvent::DiskTrashFinished {
                node_id,
                path: confirm.path,
                name: confirm.name,
                permanent,
                result: Err(format!("Delete worker failed: {err}")),
            });
        }
        cx.notify();
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.disk_analyzer.cancel.store(true, Ordering::Relaxed);
        self.persist_session_snapshot();
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for stale in self.stale_gpu_images.drain(..) {
            let _ = window.drop_image(stale);
        }
        self.capture_window_geometry(window, Some(cx));
        self.sync_window_title(window);
        let p = self.palette();
        let anim = self.animation_mode(cx);
        let is_split = self.active_tab().is_some_and(|t| t.model.split_enabled);

        let main_panes = if is_split {
            h_resizable("dual-pane-split")
                .with_handle_appearance(crisp_resize_handle_appearance(p))
                .child(resizable_panel().child(render_pane(self, PaneSide::Left, true, cx)))
                .child(resizable_panel().child(render_pane(self, PaneSide::Right, true, cx)))
                .into_any_element()
        } else {
            render_pane(self, PaneSide::Left, false, cx).into_any_element()
        };

        let inspector_presence = sample_panel_presence(
            "inspector-panel-presence",
            self.settings.show_inspector,
            self.inspector_ever_toggled,
            anim,
            window,
            cx,
        );
        let sidebar_presence = sample_panel_presence(
            "sidebar-panel-presence",
            self.settings.show_sidebar,
            self.sidebar_ever_toggled,
            anim,
            window,
            cx,
        );

        let inspector_w = self.inspector_width_px.clamp(260.0, 500.0);
        let center_and_inspector = match inspector_presence.phase {
            PresencePhase::Absent => main_panes,
            PresencePhase::Present => h_resizable("center-inspector-split")
                .with_handle_appearance(crisp_resize_handle_appearance(p))
                .on_resize(cx.listener(|this, state: &Entity<ResizableState>, _, cx| {
                    if let Some(&w) = state.read(cx).sizes().get(1) {
                        let w_px = f32::from(w);
                        if w_px >= 200.0 {
                            this.inspector_width_px = w_px.clamp(260.0, 500.0);
                        }
                    }
                }))
                .child(resizable_panel().child(main_panes))
                .child(
                    resizable_panel()
                        .size(px(inspector_w))
                        .size_range(px(260.)..px(500.))
                        .fixed()
                        .child(render_inspector(self, cx)),
                )
                .into_any_element(),
            PresencePhase::Entering | PresencePhase::Exiting => {
                let t = inspector_presence.progress.clamp(0.0, 1.0);
                let (panel_w, alpha) = if anim == AnimationMode::Full {
                    ((inspector_w * t).max(0.0), 0.35 + 0.65 * t)
                } else {
                    (inspector_w, t)
                };
                h_flex()
                    .size_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(main_panes),
                    )
                    .child(
                        div()
                            .w(px(panel_w))
                            .h_full()
                            .flex_shrink_0()
                            .overflow_hidden()
                            .border_l_1()
                            .border_color(p.border_cut())
                            .opacity(alpha)
                            .child(
                                div()
                                    .w(px(inspector_w))
                                    .min_w(px(inspector_w))
                                    .h_full()
                                    .child(render_inspector(self, cx)),
                            ),
                    )
                    .into_any_element()
            }
        };

        let sidebar_w = self.sidebar_width_px.clamp(200.0, 380.0);
        let body = match sidebar_presence.phase {
            PresencePhase::Absent => center_and_inspector,
            PresencePhase::Present => h_resizable("sidebar-main-split")
                .with_handle_appearance(crisp_resize_handle_appearance(p))
                .on_resize(cx.listener(|this, state: &Entity<ResizableState>, _, cx| {
                    if let Some(&w) = state.read(cx).sizes().first() {
                        let w_px = f32::from(w);
                        if w_px >= 160.0 {
                            this.sidebar_width_px = w_px.clamp(200.0, 380.0);
                        }
                    }
                }))
                .child(
                    resizable_panel()
                        .size(px(sidebar_w))
                        .size_range(px(200.)..px(380.))
                        .fixed()
                        .child(render_sidebar(self, window, cx)),
                )
                .child(resizable_panel().child(center_and_inspector))
                .into_any_element(),
            PresencePhase::Entering | PresencePhase::Exiting => {
                let t = sidebar_presence.progress.clamp(0.0, 1.0);
                let (panel_w, alpha) = if anim == AnimationMode::Full {
                    ((sidebar_w * t).max(0.0), 0.35 + 0.65 * t)
                } else {
                    (sidebar_w, t)
                };
                h_flex()
                    .size_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(panel_w))
                            .h_full()
                            .flex_shrink_0()
                            .overflow_hidden()
                            .border_r_1()
                            .border_color(p.border_cut())
                            .opacity(alpha)
                            .child(
                                div()
                                    .w(px(sidebar_w))
                                    .min_w(px(sidebar_w))
                                    .h_full()
                                    .child(render_sidebar(self, window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(center_and_inspector),
                    )
                    .into_any_element()
            }
        };

        let quicklook_entry = if self.quicklook_open {
            self.active_tab()
                .and_then(|t| t.model.active_pane_ref().primary_selected_entry())
                .cloned()
        } else {
            None
        };
        let quicklook_payload = self.preview_payload.clone();
        let has_transfers = !self.transfers.is_empty();

        v_flex()
            .id("texplorer-workspace")
            .key_context("TExplorerWorkspace")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(p.window_bg())
            .text_color(solid(p.text_primary))
            .when_some(
                self.settings
                    .font_family
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                |el, font| el.font_family(SharedString::from(font.to_string())),
            )
            .overflow_hidden()
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_drag_move::<DraggedEntries>(cx.listener(Self::handle_entries_drag_move))
            .on_drag_move::<DraggedArchiveEntries>(cx.listener(|this, _, _, _| {
                this.pending_collapse_selection = None;
            }))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if !window.default_prevented()
                        && !this.is_modal_blocking()
                        && let Some(side) = this.active_tab().map(|t| t.model.active_pane)
                    {
                        this.go_back(side, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if !window.default_prevented()
                        && !this.is_modal_blocking()
                        && let Some(side) = this.active_tab().map(|t| t.model.active_pane)
                    {
                        this.go_forward(side, window, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                if !this.settings.show_tabs {
                    this.settings.show_tabs = true;
                    let _ = this.settings.save();
                }
                this.open_new_tab(Location::Home, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let idx = this.active_tab_index;
                this.close_tab_at(idx, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                if !this.tabs.is_empty() {
                    let next = (this.active_tab_index + 1) % this.tabs.len();
                    this.select_tab(next, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                if !this.tabs.is_empty() {
                    let prev = if this.active_tab_index == 0 {
                        this.tabs.len() - 1
                    } else {
                        this.active_tab_index - 1
                    };
                    this.select_tab(prev, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSplitPane, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                this.toggle_split_active_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchActivePane, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                if let Some(tab) = this.active_tab_mut()
                    && tab.model.split_enabled
                {
                    tab.model.active_pane = tab.model.active_pane.opposite();
                    this.sync_preview_for_selection(cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &FocusAddressBar, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.begin_edit_address(side, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.go_back(side, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.go_forward(side, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoUp, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.go_up(side, window, cx);
            }))
            .on_action(cx.listener(|this, _: &RefreshPane, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.refresh_pane(side, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusFilter, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                if let Some(tab) = this.active_tab() {
                    let side = tab.model.active_pane;
                    let input = tab.pane_ui(side).filter_input.clone();
                    input.update(cx, |s, cx| s.focus(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &OpenGlobalSearch, window, cx| {
                if this.active_modal.is_some() || !this.conflict_queue.is_empty() {
                    return;
                }
                if this.global_search.is_some() {
                    this.close_global_search(window, cx);
                } else {
                    this.open_global_search(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                if this.active_modal.is_some() || !this.conflict_queue.is_empty() {
                    return;
                }
                if this.command_palette.is_some() {
                    this.close_command_palette(window, cx);
                } else {
                    this.open_command_palette(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenBulkRename, window, cx| {
                if this.active_modal.is_some() || !this.conflict_queue.is_empty() {
                    return;
                }
                if this.bulk_rename.is_some() {
                    this.close_bulk_rename(window, cx);
                } else {
                    let side = this
                        .active_tab()
                        .map(|t| t.model.active_pane)
                        .unwrap_or(PaneSide::Left);
                    this.open_bulk_rename_for_pane(side, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                this.toggle_sidebar(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                this.toggle_inspector(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleQuickLook, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                this.toggle_quicklook(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenInEditor, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let target = this.active_tab().and_then(|t| {
                    let pane = t.model.active_pane_ref();
                    pane.primary_selected_entry()
                        .and_then(|e| e.location.as_local_path())
                        .or_else(|| pane.location.as_local_path())
                        .map(|p| p.to_path_buf())
                });
                if let Some(path) = target {
                    this.open_editor_at(&path, cx);
                } else {
                    this.show_toast(
                        "Open in Editor requires a local file or folder.",
                        ToastKind::Info,
                        window,
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleHiddenFiles, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.toggle_hidden_for_pane(side, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAllItems, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                if let Some(tab) = this.active_tab_mut() {
                    let pane = tab.model.active_pane_mut();
                    let total = pane.filtered_indices.len();
                    pane.selection.select_all(total);
                    pane.recompute_selection_bytes();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &CopySelected, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.copy_or_cut_selected(side, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CutSelected, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.copy_or_cut_selected(side, true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PasteItems, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let dir = this.active_tab().and_then(|t| {
                    t.model
                        .active_pane_ref()
                        .location
                        .as_local_path()
                        .map(|p| p.to_path_buf())
                });
                if let Some(dest) = dir {
                    this.paste_clipboard_into(dest, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CopyToOppositePane, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.copy_or_move_to_opposite_pane(side, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveToOppositePane, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                this.copy_or_move_to_opposite_pane(side, true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &UndoActionCmd, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                this.undo_last_action(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RedoActionCmd, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                this.redo_last_action(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CreateNewFolder, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let loc_info = this.active_tab().map(|t| {
                    let side = t.model.active_pane;
                    (side, t.model.pane(side).location.clone())
                });
                match loc_info {
                    Some((side, Location::Local(dir))) => {
                        this.open_new_folder_prompt(side, dir, window, cx);
                    }
                    Some((
                        side,
                        Location::Remote {
                            connection_id,
                            remote_path,
                            ..
                        },
                    )) => {
                        this.open_remote_new_folder_prompt(
                            side,
                            connection_id,
                            remote_path,
                            window,
                            cx,
                        );
                    }
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &RenameSelected, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let info = this.active_tab().and_then(|t| {
                    let side = t.model.active_pane;
                    let entry = t.model.pane(side).primary_selected_entry()?;
                    Some((side, entry.location.clone(), entry.name.clone()))
                });
                match info {
                    Some((side, Location::Local(path), name)) => {
                        this.open_rename_prompt(side, path, name, window, cx);
                    }
                    Some((
                        side,
                        Location::Remote {
                            connection_id,
                            remote_path,
                            ..
                        },
                        name,
                    )) => {
                        this.open_remote_rename_prompt(
                            side,
                            connection_id,
                            remote_path,
                            name,
                            window,
                            cx,
                        );
                    }
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &DeleteToTrash, window, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                if this
                    .active_tab()
                    .is_some_and(|t| t.model.pane(side).location == Location::DiskAnalyzer)
                {
                    if let Some(nid) = this.disk_analyzer.selected_node {
                        this.prompt_trash_disk_node(nid, cx);
                    }
                    return;
                }
                let remote_target = this.active_tab().and_then(|t| {
                    let entry = t.model.pane(side).primary_selected_entry()?;
                    let (conn_id, _, rpath) = entry.location.as_remote()?;
                    Some((conn_id, rpath.to_string(), entry.is_dir()))
                });
                if let Some((conn_id, rpath, is_dir)) = remote_target {
                    this.delete_remote_entry(side, conn_id, rpath, is_dir, cx);
                } else {
                    this.trash_selected(side, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DeletePermanent, _, cx| {
                if this.is_modal_blocking() {
                    return;
                }
                let side = this
                    .active_tab()
                    .map(|t| t.model.active_pane)
                    .unwrap_or(PaneSide::Left);
                if this
                    .active_tab()
                    .is_some_and(|t| t.model.pane(side).location == Location::DiskAnalyzer)
                {
                    if let Some(nid) = this.disk_analyzer.selected_node {
                        this.prompt_permanent_delete_disk_node(nid, cx);
                    }
                    return;
                }
                this.prompt_permanent_delete(side, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelOrDismiss, window, cx| {
                if this.recording_shortcut.is_some() {
                    this.cancel_recording_shortcut(cx);
                } else if this.context_menu.is_some() {
                    this.dismiss_context_menu(cx);
                } else if this.disk_analyzer.confirm_trash.is_some() {
                    this.cancel_trash_disk_node(cx);
                } else if this.command_palette.is_some() {
                    this.close_command_palette(window, cx);
                } else if this.bulk_rename.is_some() {
                    this.close_bulk_rename(window, cx);
                } else if this.global_search.is_some() {
                    this.close_global_search(window, cx);
                } else if this.quicklook_open {
                    this.close_quicklook(cx);
                    this.focus_handle.focus(window, cx);
                } else if this.active_modal.is_some() {
                    this.close_modal(cx);
                    this.focus_handle.focus(window, cx);
                } else if let Some(tab) = this.active_tab() {
                    let tab_id = tab.model.id;
                    let side = tab.model.active_pane;
                    if tab.pane_ui(side).editing_address {
                        this.cancel_address_edit(tab_id, side, window, cx);
                        this.focus_handle.focus(window, cx);
                    } else if !tab.model.pane(side).quick_filter.is_empty() {
                        this.clear_pane_filter(side, window, cx);
                        this.focus_handle.focus(window, cx);
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.request_app_quit(Some(window), cx);
            }))
            // Top 40px frameless header
            .child(render_header(self, window, cx))
            // Edge-to-edge split body
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(body))
            // Optional XDG File Picker action bar (--file-picker / --save-picker / --directory)
            .when_some(self.file_picker.as_ref(), |el, picker| {
                let confirm_label: &'static str = if picker.options.save {
                    "Save"
                } else if picker.options.directory {
                    "Select Folder"
                } else {
                    "Open"
                };
                let title_hint: SharedString = picker
                    .options
                    .title
                    .clone()
                    .unwrap_or_else(|| {
                        if picker.options.save {
                            "Save File".to_string()
                        } else if picker.options.directory {
                            "Choose Folder".to_string()
                        } else if picker.options.multiple {
                            "Choose Files".to_string()
                        } else {
                            "Choose File".to_string()
                        }
                    })
                    .into();
                el.child(animate_slide_up_fade(
                    h_flex()
                        .id("file-picker-bar")
                        .w_full()
                        .h(px(46.))
                        .px_3p5()
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .bg(solid(p.bg_elevated))
                        .border_t_1()
                        .border_color(solid(p.border))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(solid(p.text_primary))
                                .child(title_hint),
                        )
                        .when_some(picker.save_input.as_ref(), |bar, inp| {
                            bar.child(
                                div()
                                    .flex_1()
                                    .max_w(px(420.))
                                    .h(px(30.))
                                    .px_2()
                                    .rounded(px(RADIUS_ROW))
                                    .bg(solid(p.bg_base))
                                    .border_1()
                                    .border_color(solid(p.border))
                                    .child(
                                        Input::new(inp)
                                            .with_size(Size::Small)
                                            .appearance(false),
                                    ),
                            )
                        })
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Button::new("picker-cancel")
                                        .with_size(Size::Small)
                                        .label(i18n::tr("common.cancel"))
                                        .on_click(cx.listener(|this, _, _, _| {
                                            this.cancel_file_picker();
                                        })),
                                )
                                .child(
                                    Button::new("picker-confirm")
                                        .with_size(Size::Small)
                                        .primary()
                                        .label(confirm_label)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.confirm_file_picker(window, cx);
                                        })),
                                ),
                        ),
                    "file-picker-bar-anim",
                    10.0,
                    anim,
                ))
            })
            // Bottom-right floating transfer queue drawer
            .when(has_transfers, |el| el.child(render_transfer_drawer(self, cx)))
            // Floating P2P incoming confirmations and live P2P transfer progress
            .when(
                !self.incoming_p2p_offers.is_empty()
                    && !matches!(self.active_modal, Some(ActiveModal::P2p(_))),
                |el| el.child(render_p2p_overlays(self, cx)),
            )
            // Subtle bottom-right toast banner (glides smoothly when transfer drawer appears)
            .when_some(self.toast.clone(), |el, toast| {
                let dot_hex = match toast.kind {
                    ToastKind::Info => p.status_info,
                    ToastKind::Success => p.status_success,
                    ToastKind::Error => p.status_error,
                };
                let toast_bottom = if has_transfers { 16.0 } else { 34.0 };
                el.child(animate_spring_bottom(
                    div()
                        .id("toast-banner-slot")
                        .absolute()
                        .right(px(16.))
                        .child(animate_slide_up_fade(
                            h_flex()
                                .id(("toast-banner", toast.id))
                                .px_3()
                                .py_2()
                                .gap_2()
                                .items_center()
                                .rounded(px(RADIUS_ROW))
                                .cursor_pointer()
                                .bg(solid(p.bg_elevated))
                                .border_1()
                                .border_color(solid(p.border))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toast = None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded(px(999.))
                                        .bg(solid(dot_hex)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(solid(p.text_primary))
                                        .child(toast.message),
                                ),
                            ("toast-enter", toast.id),
                            10.0,
                            anim,
                        )),
                    "toast-bottom-spring",
                    toast_bottom,
                    anim,
                ))
            })
            // Floating context menu overlay
            .when_some(self.context_menu.clone(), |el, menu| {
                el.child(render_context_menu(self, &menu, window, cx))
            })
            // QuickLook Spacebar modal overlay
            .when_some(quicklook_entry, |el, entry| {
                el.child(render_quicklook_modal(self, &entry, &quicklook_payload, cx))
            })
            // Global Search overlay (Ctrl+K)
            .when_some(self.global_search.as_ref(), |el, gs| {
                el.child(render_global_search_modal(self, gs, cx))
            })
            // Bulk Rename overlay (Ctrl+Shift+R)
            .when_some(self.bulk_rename.as_ref(), |el, br| {
                el.child(render_bulk_rename_modal(self, br, cx))
            })
            // Command Palette overlay (Ctrl+Shift+P)
            .when_some(self.command_palette.as_ref(), |el, cp| {
                el.child(render_command_palette_modal(self, cp, cx))
            })
            // Active modal overlay (Settings / Prompts / Confirmations)
            .when_some(self.active_modal.clone(), |el, modal| {
                el.child(render_active_modal(self, &modal, cx))
            })
            // Highest-priority Conflict Resolution modal
            .when_some(self.conflict_queue.front(), |el, prompt| {
                el.child(render_conflict_modal(self, prompt, cx))
            })
    }
}

/// Computes which visible item indices intersect a marquee selection rectangle in list-content
/// coordinates (supports dragging in any direction across Details, Compact, and Grid views).
#[allow(clippy::too_many_arguments)]
fn compute_marquee_hits(
    view_mode: ViewMode,
    total: usize,
    grid_cols: usize,
    row_h: f32,
    bounds_w: f32,
    row_x_bounds: (f32, f32),
    rect_left: f32,
    rect_top: f32,
    rect_right: f32,
    rect_bottom: f32,
) -> Vec<usize> {
    if total == 0 || row_h <= 0.0 || bounds_w <= 0.0 || rect_right <= 0.0 || rect_left >= bounds_w {
        return Vec::new();
    }
    match view_mode {
        ViewMode::Details | ViewMode::Compact => {
            let (row_left, row_right) = row_x_bounds;
            if rect_right <= row_left || rect_left >= row_right {
                return Vec::new();
            }
            let max_y = (total as f32) * row_h;
            if rect_bottom <= 0.0 || rect_top >= max_y {
                return Vec::new();
            }
            let first = (rect_top.max(0.0) / row_h).floor() as usize;
            let last = ((rect_bottom - 0.01).max(0.0) / row_h).floor() as usize;
            (first..=last.min(total - 1)).collect()
        }
        ViewMode::Grid => {
            let cols = grid_cols.max(1);
            let total_rows = total.div_ceil(cols);
            let max_y = (total_rows as f32) * row_h;
            if rect_bottom <= 0.0 || rect_top >= max_y {
                return Vec::new();
            }
            let pad_x = 12.0_f32.min(bounds_w * 0.1);
            let inner_w = (bounds_w - pad_x * 2.0).max(1.0);
            let cell_w = inner_w / (cols as f32);
            let first_row = (rect_top.max(0.0) / row_h).floor() as usize;
            let last_row = ((rect_bottom - 0.01).max(0.0) / row_h)
                .floor()
                .min((total_rows - 1) as f32) as usize;

            let mut hits = Vec::new();
            for row in first_row..=last_row {
                let card_top = (row as f32) * row_h + 4.0;
                let card_bottom = ((row + 1) as f32) * row_h - 4.0;
                if rect_bottom <= card_top || rect_top >= card_bottom {
                    continue;
                }
                for col in 0..cols {
                    let vis_idx = row * cols + col;
                    if vis_idx >= total {
                        break;
                    }
                    let card_left = pad_x + (col as f32) * cell_w + 4.0;
                    let card_right = pad_x + ((col + 1) as f32) * cell_w - 4.0;
                    if rect_right > card_left && rect_left < card_right {
                        hits.push(vis_idx);
                    }
                }
            }
            hits
        }
    }
}

/// Computes updated `(name, modified, type, size)` Details column widths during a Windows
/// Explorer–style right-edge divider drag.
///
/// Shrinking any column narrows only that column (shifting trailing columns leftward and opening
/// more empty space on the right). Widening a column consumes available extra right-side space
/// first up to `resize.pane_avail_cols` (preserving the minimum right gutter), and when widening a
/// secondary column while already flush with the minimum right gutter, yields width from `Name`
/// down to `DETAILS_DRAG_MIN_NAME_PX`.
fn compute_column_resize_drag(resize: &ColumnResizeState, dx: f32) -> (u16, u16, u16, u16) {
    let vis_mod = if resize.show_modified {
        resize.start_modified
    } else {
        0.0
    };
    let vis_type = if resize.show_type {
        resize.start_type
    } else {
        0.0
    };
    let vis_size = if resize.show_size {
        resize.start_size
    } else {
        0.0
    };

    let (next_name, next_mod, next_type, next_size) = match resize.divider {
        ColumnDivider::Name => {
            let max_name = (resize.pane_avail_cols - vis_mod - vis_type - vis_size)
                .clamp(DETAILS_DRAG_MIN_NAME_PX, 2000.0);
            let next_name = (resize.start_name + dx).clamp(DETAILS_DRAG_MIN_NAME_PX, max_name);
            (
                next_name,
                resize.start_modified,
                resize.start_type,
                resize.start_size,
            )
        }
        ColumnDivider::Modified => {
            let other_sec = vis_type + vis_size;
            let max_mod =
                (resize.pane_avail_cols - DETAILS_DRAG_MIN_NAME_PX - other_sec).clamp(96.0, 420.0);
            let next_mod = (resize.start_modified + dx).clamp(96.0, max_mod);
            let overflow =
                (resize.start_name + next_mod + other_sec - resize.pane_avail_cols).max(0.0);
            let next_name = (resize.start_name - overflow).max(DETAILS_DRAG_MIN_NAME_PX);
            (next_name, next_mod, resize.start_type, resize.start_size)
        }
        ColumnDivider::Type => {
            let other_sec = vis_mod + vis_size;
            let max_type =
                (resize.pane_avail_cols - DETAILS_DRAG_MIN_NAME_PX - other_sec).clamp(76.0, 420.0);
            let next_type = (resize.start_type + dx).clamp(76.0, max_type);
            let overflow =
                (resize.start_name + next_type + other_sec - resize.pane_avail_cols).max(0.0);
            let next_name = (resize.start_name - overflow).max(DETAILS_DRAG_MIN_NAME_PX);
            (
                next_name,
                resize.start_modified,
                next_type,
                resize.start_size,
            )
        }
        ColumnDivider::Size => {
            let other_sec = vis_mod + vis_type;
            let max_size =
                (resize.pane_avail_cols - DETAILS_DRAG_MIN_NAME_PX - other_sec).clamp(68.0, 300.0);
            let next_size = (resize.start_size + dx).clamp(68.0, max_size);
            let overflow =
                (resize.start_name + next_size + other_sec - resize.pane_avail_cols).max(0.0);
            let next_name = (resize.start_name - overflow).max(DETAILS_DRAG_MIN_NAME_PX);
            (
                next_name,
                resize.start_modified,
                resize.start_type,
                next_size,
            )
        }
    };

    (
        next_name.round() as u16,
        next_mod.round() as u16,
        next_type.round() as u16,
        next_size.round() as u16,
    )
}

/// Computes the next clamped horizontal scroll offset (`-max_x..=0.0`) and whether the
/// breadcrumb bar remains pinned to the rightmost (current folder) end.
fn compute_breadcrumb_scroll_offset(curr_x: f32, max_x: f32, dx: f32) -> (f32, bool) {
    if max_x <= 0.5 {
        return (0.0, true);
    }
    let next_x = (curr_x + dx).clamp(-max_x, 0.0);
    (next_x, next_x <= -max_x + 0.5)
}

/// Wraps a path string in double quotes (`"..."`) matching Windows Explorer's "Copy as path".
fn quote_path_for_clipboard(raw: &str) -> String {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        raw.to_string()
    } else {
        format!("\"{raw}\"")
    }
}

/// Formats one or more local paths wrapped in double quotes (CRLF-separated on Windows).
fn format_quoted_paths_for_clipboard(paths: &[PathBuf]) -> String {
    let sep = if cfg!(target_os = "windows") { "\r\n" } else { "\n" };
    paths
        .iter()
        .map(|p| quote_path_for_clipboard(&p.display().to_string()))
        .collect::<Vec<_>>()
        .join(sep)
}

/// Creates a new folder named `folder_name` inside `parent` and atomically moves every item in
/// `sources` into it. Rolls back already-moved items and removes the empty folder if any rename
/// fails so partial/broken states are never left behind.
fn group_paths_into_new_folder(
    parent: &Path,
    folder_name: &str,
    sources: &[PathBuf],
) -> Result<(PathBuf, Vec<(PathBuf, PathBuf)>), String> {
    if sources.is_empty() {
        return Err("No items selected to group.".to_string());
    }
    let folder = texplorer_vfs::create_folder(parent, folder_name)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(sources.len());

    for src in sources {
        if src == &folder || !src.exists() {
            continue;
        }
        let Some(file_name) = src.file_name() else {
            continue;
        };
        let dest = folder.join(file_name);
        if let Err(err) = std::fs::rename(src, &dest) {
            // Roll back any items already moved so the operation stays clean on failure.
            for (orig, placed) in moved.iter().rev() {
                let _ = std::fs::rename(placed, orig);
            }
            let _ = std::fs::remove_dir(&folder);
            return Err(format!(
                "Failed moving \"{}\" into \"{}\": {err}",
                file_name.to_string_lossy(),
                folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ));
        }
        moved.push((src.clone(), dest));
    }

    if moved.is_empty() {
        let _ = std::fs::remove_dir(&folder);
        return Err("No selected items could be moved into the new folder.".to_string());
    }

    Ok((folder, moved))
}

/// Updates a pane's `SelectionSet` on primary mouse-down over `vis_idx`.
///
/// Returns `true` when `vis_idx` was already part of a multi-selection (`len() > 1`) with no
/// modifier keys held, meaning the collapse to `select_only(vis_idx)` must be deferred until
/// mouse-up so dragging any selected item carries the entire selection instead of collapsing it.
fn apply_entry_left_mouse_down_selection(
    selection: &mut texplorer_core::SelectionSet,
    vis_idx: usize,
    shift: bool,
    control: bool,
) -> bool {
    if shift {
        selection.select_range(vis_idx, control);
        false
    } else if control {
        selection.toggle(vis_idx);
        false
    } else if selection.contains(vis_idx) && selection.len() > 1 {
        true
    } else {
        selection.select_only(vis_idx);
        false
    }
}

static STARTUP_AUTO_CONNECT_RAN: AtomicBool = AtomicBool::new(false);

fn should_auto_connect_on_startup(
    conn: &NetworkConnection,
    existing_smb_shares: &[String],
) -> bool {
    if !conn.auto_connect {
        return false;
    }
    if conn.protocol == NetworkProtocol::Smb
        && existing_smb_shares
            .iter()
            .any(|s| smb_path_matches_share(Path::new(s), &conn.host))
    {
        return false;
    }
    true
}

#[cfg(test)]
mod transfer_drop_tests {
    use super::*;

    #[test]
    fn native_drop_never_duplicates_file_dragged_back_into_same_folder() {
        #[cfg(target_os = "windows")]
        let dir = PathBuf::from(r"C:\Photos");
        #[cfg(not(target_os = "windows"))]
        let dir = PathBuf::from("/home/demo/Photos");
        let img = dir.join("20260912_175648.jpg");
        let sub = dir.join("Subfolder");

        // Dragged out of TExplorer (e.g. toward Chrome) and dropped back into the same folder:
        // must be a complete no-op instead of creating `... (2).jpg`.
        assert_eq!(
            resolve_native_drop_transfer(vec![img.clone()], &dir, true, false, false),
            None
        );
        // Same-folder drop from another window without Ctrl: also a no-op.
        assert_eq!(
            resolve_native_drop_transfer(vec![img.clone()], &dir, false, false, false),
            None
        );
        // Explicit Ctrl+Drag copy into same folder is allowed.
        assert_eq!(
            resolve_native_drop_transfer(vec![img.clone()], &dir, true, true, false),
            Some((TransferKind::Copy, vec![img.clone()]))
        );
        // Dropping self-drag into a subfolder on the same drive moves it.
        assert_eq!(
            resolve_native_drop_transfer(vec![img.clone()], &sub, true, false, false),
            Some((TransferKind::Move, vec![img.clone()]))
        );
        // Dropping self-drag onto another Windows drive copies it.
        #[cfg(target_os = "windows")]
        {
            let other_drive = PathBuf::from(r"D:\Backup");
            assert_eq!(
                resolve_native_drop_transfer(vec![img.clone()], &other_drive, true, false, false),
                Some((TransferKind::Copy, vec![img]))
            );
        }
    }

    #[test]
    fn marquee_selects_items_dragging_upward_in_details_and_grid() {
        // Dragging upward from empty area below 5 Details rows (32px each, total 160px) up to row 2 (y=70).
        let hits = compute_marquee_hits(
            ViewMode::Details,
            5,
            4,
            32.0,
            600.0,
            (6.0, 520.0),
            100.0,
            70.0,
            300.0,
            280.0,
        );
        assert_eq!(hits, vec![2, 3, 4]);

        // Dragging strictly in empty space below all rows must select nothing.
        let empty_hits = compute_marquee_hits(
            ViewMode::Details,
            5,
            4,
            32.0,
            600.0,
            (6.0, 520.0),
            100.0,
            200.0,
            300.0,
            360.0,
        );
        assert!(empty_hits.is_empty());

        // Dragging strictly in the empty right space past the last Details column must NOT select rows.
        let right_empty_hits = compute_marquee_hits(
            ViewMode::Details,
            5,
            4,
            32.0,
            1000.0,
            (6.0, 680.0),
            740.0,
            20.0,
            880.0,
            140.0,
        );
        assert!(right_empty_hits.is_empty());

        // Dragging from the empty right space leftward so the box overlaps the rows DOES select them.
        let cross_hits = compute_marquee_hits(
            ViewMode::Details,
            5,
            4,
            32.0,
            1000.0,
            (6.0, 680.0),
            650.0,
            34.0,
            880.0,
            120.0,
        );
        assert_eq!(cross_hits, vec![1, 2, 3]);

        // Grid 2D intersection across 3 columns (6 items, 2 rows of 136px).
        let grid_hits = compute_marquee_hits(
            ViewMode::Grid,
            6,
            3,
            136.0,
            624.0,
            (0.0, 624.0),
            230.0,
            10.0,
            580.0,
            200.0,
        );
        assert_eq!(grid_hits, vec![1, 2, 4, 5]);
    }

    #[test]
    fn ignores_dropping_items_back_into_same_directory_or_self() {
        let desktop = PathBuf::from(r"C:\Users\danie\Desktop");
        let file = desktop.join("Roblox Studio.lnk");
        let folder = desktop.join("Projects");
        let subfolder = folder.join("Sub");
        let sibling_prefix = desktop.join("Projects2");

        // Same-folder drop is a no-op.
        assert!(!is_valid_internal_drop_target(std::slice::from_ref(&file), &desktop));
        // Dropping into a subfolder inside the same directory IS valid.
        assert!(is_valid_internal_drop_target(std::slice::from_ref(&file), &folder));
        // Dropping a folder onto itself or inside a descendant is ignored.
        assert!(!is_valid_internal_drop_target(std::slice::from_ref(&folder), &folder));
        assert!(!is_valid_internal_drop_target(std::slice::from_ref(&folder), &subfolder));
        // Dropping a folder onto a sibling with shared prefix is valid.
        assert!(is_valid_internal_drop_target(std::slice::from_ref(&folder), &sibling_prefix));
        // Copy (Ctrl+C -> Ctrl+V) inside the same folder still duplicates.
        assert_eq!(
            filter_effective_transfer_sources(
                TransferKind::Copy,
                vec![file.clone()],
                &desktop,
                false,
            ),
            vec![file]
        );
    }

    #[test]
    fn quotes_single_and_multiple_paths_like_windows_copy_as_path() {
        assert_eq!(
            quote_path_for_clipboard(r"C:\Program Files\TExplorer\texplorer.exe"),
            "\"C:\\Program Files\\TExplorer\\texplorer.exe\""
        );
        assert_eq!(
            quote_path_for_clipboard("\"C:\\Already\\Quoted\""),
            "\"C:\\Already\\Quoted\""
        );
        let multi = format_quoted_paths_for_clipboard(&[
            PathBuf::from(r"C:\Dir\a.txt"),
            PathBuf::from(r"C:\Dir\b c.txt"),
        ]);
        let expected_sep = if cfg!(target_os = "windows") { "\r\n" } else { "\n" };
        assert_eq!(
            multi,
            format!("\"C:\\Dir\\a.txt\"{expected_sep}\"C:\\Dir\\b c.txt\"")
        );
    }

    #[test]
    fn double_click_guard_requires_two_clicks_on_same_item_after_navigation() {
        let mut guard = DoubleClickGuard::<(PaneSide, Location)>::default();
        let folder_a = (PaneSide::Left, Location::local(r"C:\FolderA"));
        let folder_b = (PaneSide::Left, Location::local(r"C:\FolderA\FolderB"));
        let file_c = (PaneSide::Left, Location::local(r"C:\FolderA\FolderB\notes.txt"));

        // Click 1 & 2 on FolderA -> opens FolderA on click 2.
        assert!(!guard.register_click(folder_a.clone(), 1, false));
        assert!(guard.register_click(folder_a.clone(), 2, false));

        // Rapid click 3 at the exact same row position now hits FolderB (GPUI emits click_count=3).
        // Must ONLY select FolderB, NOT open it on one click.
        assert!(!guard.register_click(folder_b.clone(), 3, false));
        // Rapid click 4 on FolderB (second click on FolderB) DOES open FolderB cleanly.
        assert!(guard.register_click(folder_b.clone(), 4, false));

        // Slow single clicks (click_count=1 after OS double-click interval) never activate.
        assert!(!guard.register_click(file_c.clone(), 1, false));
        assert!(!guard.register_click(file_c.clone(), 1, false));

        // Triple-clicking a file must not launch it a second time on click 3.
        assert!(guard.register_click(file_c.clone(), 2, false));
        assert!(!guard.register_click(file_c.clone(), 3, false));

        // Holding Ctrl/Shift while clicking rapidly never activates.
        assert!(!guard.register_click(file_c.clone(), 1, true));
        assert!(!guard.register_click(file_c, 2, true));
    }

    #[test]
    fn groups_selected_items_into_new_folder_and_rejects_name_collisions() {
        let root = std::env::temp_dir().join(format!(
            "texplorer_group_into_folder_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let file_a = root.join("alpha.txt");
        let file_b = root.join("beta.txt");
        let sub = root.join("Sub");
        std::fs::write(&file_a, b"a").unwrap();
        std::fs::write(&file_b, b"b").unwrap();
        std::fs::create_dir(&sub).unwrap();

        // Colliding with an existing selected folder name must fail without moving items.
        let collision = group_paths_into_new_folder(
            &root,
            "Sub",
            &[file_a.clone(), file_b.clone(), sub.clone()],
        );
        assert!(collision.is_err());
        assert!(file_a.exists() && file_b.exists() && sub.is_dir());

        // Grouping into a brand new folder moves all items cleanly.
        let (folder, pairs) = group_paths_into_new_folder(
            &root,
            "Bundle",
            &[file_a.clone(), file_b.clone(), sub.clone()],
        )
        .unwrap();
        assert_eq!(folder, root.join("Bundle"));
        assert_eq!(pairs.len(), 3);
        assert!(!file_a.exists() && !file_b.exists() && !sub.exists());
        assert!(folder.join("alpha.txt").is_file());
        assert!(folder.join("beta.txt").is_file());
        assert!(folder.join("Sub").is_dir());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn multi_select_mouse_down_preserves_selection_for_drag_and_defers_collapse() {
        let mut sel = texplorer_core::SelectionSet::default();
        sel.select_only(0);
        sel.toggle(2);
        sel.toggle(4);
        assert_eq!(sel.len(), 3);

        // Plain MouseDown on an already-selected item inside a multi-selection must keep all 3
        // selected and request deferred collapse on MouseUp (if no drag begins).
        let defer = apply_entry_left_mouse_down_selection(&mut sel, 2, false, false);
        assert!(defer);
        assert_eq!(sel.len(), 3);
        assert!(sel.contains(0) && sel.contains(2) && sel.contains(4));

        // Plain MouseDown on an unselected item collapses immediately without deferring.
        let defer_unselected = apply_entry_left_mouse_down_selection(&mut sel, 1, false, false);
        assert!(!defer_unselected);
        assert_eq!(sel.len(), 1);
        assert!(sel.contains(1));

        // Plain MouseDown on the sole selected item does not need deferred collapse.
        let defer_single = apply_entry_left_mouse_down_selection(&mut sel, 1, false, false);
        assert!(!defer_single);
        assert_eq!(sel.len(), 1);

        // Shift/Ctrl modifiers still update immediately and never defer collapse.
        assert!(!apply_entry_left_mouse_down_selection(&mut sel, 3, true, false));
        assert_eq!(sel.len(), 3);
        assert!(!apply_entry_left_mouse_down_selection(&mut sel, 2, false, true));
        assert_eq!(sel.len(), 2);
        assert!(!sel.contains(2));
    }

    #[test]
    fn windows_style_column_resize_drag_shifts_columns_and_preserves_right_gutter() {
        // 1000px pane -> avail = 974, min_gutter = 44 -> pane_avail_cols = 930.
        // Initial auto-fit: Name=516, Mod=164, Type=144, Size=106 (total = 930).
        let base = ColumnResizeState {
            side: PaneSide::Left,
            divider: ColumnDivider::Name,
            start_x: 526.0,
            pane_avail_cols: 930.0,
            start_name: 516.0,
            start_modified: 164.0,
            start_type: 144.0,
            start_size: 106.0,
            show_modified: true,
            show_type: true,
            show_size: true,
            moved: true,
        };

        // Dragging Name left by 200px shrinks ONLY Name; Date Modified/Type/Size stay unchanged!
        let (n, m, t, s) = compute_column_resize_drag(&base, -200.0);
        assert_eq!((n, m, t, s), (316, 164, 144, 106));

        // Dragging Name right past pane_avail_cols clamps at 516 (preserving >= 44px right gutter).
        let (n2, m2, t2, s2) = compute_column_resize_drag(&base, 150.0);
        assert_eq!((n2, m2, t2, s2), (516, 164, 144, 106));

        // Dragging Date Modified left shrinks ONLY Date Modified, keeping Name anchored.
        let mod_drag = ColumnResizeState {
            divider: ColumnDivider::Modified,
            start_name: 316.0,
            ..base.clone()
        };
        assert_eq!(
            compute_column_resize_drag(&mod_drag, -40.0),
            (316, 124, 144, 106)
        );
        // Dragging Date Modified right into extra right space grows Date Modified without changing Name.
        assert_eq!(
            compute_column_resize_drag(&mod_drag, 60.0),
            (316, 224, 144, 106)
        );

        // Dragging Date Modified right while flush against the right gutter gently yields from Name.
        let mod_flush = ColumnResizeState {
            divider: ColumnDivider::Modified,
            ..base.clone()
        };
        assert_eq!(
            compute_column_resize_drag(&mod_flush, 40.0),
            (476, 204, 144, 106)
        );

        // Dragging Size left shrinks ONLY Size, opening more empty space on the right.
        let size_drag = ColumnResizeState {
            divider: ColumnDivider::Size,
            ..base
        };
        assert_eq!(
            compute_column_resize_drag(&size_drag, -30.0),
            (516, 164, 144, 76)
        );
    }

    #[test]
    fn breadcrumb_wheel_scroll_unpins_left_and_repins_at_right_end() {
        // Starting pinned at right end (-280px), wheel-up (+80px) scrolls left and unpins.
        let (x1, pinned1) = compute_breadcrumb_scroll_offset(-280.0, 280.0, 80.0);
        assert_eq!(x1, -200.0);
        assert!(!pinned1);

        // Scrolling past left start clamps cleanly at 0.0 and stays unpinned.
        let (x2, pinned2) = compute_breadcrumb_scroll_offset(x1, 280.0, 500.0);
        assert_eq!(x2, 0.0);
        assert!(!pinned2);

        // Scrolling back all the way right clamps at -280.0 and automatically re-pins to end.
        let (x3, pinned3) = compute_breadcrumb_scroll_offset(x2, 280.0, -400.0);
        assert_eq!(x3, -280.0);
        assert!(pinned3);

        // Short paths with no horizontal overflow stay at 0.0 and pinned.
        assert_eq!(compute_breadcrumb_scroll_offset(0.0, 0.0, 40.0), (0.0, true));
    }

    #[test]
    fn auto_connect_only_triggers_for_enabled_and_unconnected_entries() {
        let smb_auto = NetworkConnection {
            name: "NAS Media".into(),
            protocol: NetworkProtocol::Smb,
            host: r"\\192.168.1.10\media".into(),
            auto_connect: true,
            ..Default::default()
        };
        let smb_manual = NetworkConnection {
            name: "Work Share".into(),
            protocol: NetworkProtocol::Smb,
            host: r"\\192.168.1.20\docs".into(),
            auto_connect: false,
            ..Default::default()
        };
        let sftp_auto = NetworkConnection {
            name: "Prod VPS".into(),
            protocol: NetworkProtocol::Sftp,
            host: "10.0.0.5".into(),
            auto_connect: true,
            ..Default::default()
        };

        assert!(should_auto_connect_on_startup(&smb_auto, &[]));
        assert!(!should_auto_connect_on_startup(
            &smb_auto,
            &[r"\\192.168.1.10\media".to_string()]
        ));
        assert!(!should_auto_connect_on_startup(&smb_manual, &[]));
        assert!(should_auto_connect_on_startup(
            &sftp_auto,
            &[r"\\192.168.1.10\media".to_string()]
        ));
    }
}
