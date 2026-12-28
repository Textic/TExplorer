<div align="center">

<img src="assets/texplorer.png" alt="TExplorer Logo" width="92" height="92" />

# TExplorer

**Fast, GPU-accelerated Windows & Linux file explorer with built-in Disk Space Analyzer, instant search & encrypted P2P/SFTP/SMB transfers**  
Built natively in **Rust (Edition 2024)** and **GPUI (`gpui-kit`)** — zero Electron, zero WebView.

[![Latest Release](https://img.shields.io/github/v/release/Textic/TExplorer?style=flat-square&color=34d399)](https://github.com/Textic/TExplorer/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/Textic/TExplorer/ci.yml?style=flat-square&label=CI)](https://github.com/Textic/TExplorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20%7C%20Linux%20x64-0078D7?style=flat-square)](#installation)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-orange?style=flat-square)](#building-from-source)
[![Downloads](https://img.shields.io/github/downloads/Textic/TExplorer/total?style=flat-square&color=50c0ff)](https://github.com/Textic/TExplorer/releases)
[![License: MIT](https://img.shields.io/github/license/Textic/TExplorer?style=flat-square)](LICENSE)

[Download Latest Release](https://github.com/Textic/TExplorer/releases/latest) ·
[Why TExplorer?](#why-texplorer) ·
[Features](#features) ·
[Configuration (`config.toml`)](#configuration-configtoml) ·
[Installation](#installation) ·
[Shortcuts](#keyboard-shortcuts) ·
[Architecture](#architecture) ·
[Building from Source](#building-from-source)

</div>

---

<div align="center">
  <img src="assets/screenshots/demo.webp" alt="TExplorer Demo — Home, Details Column Resize, QuickLook, Disk Space Analyzer, MFT Search, Dual-Pane &amp; P2P Transfer" width="100%" />
  <br />
  <sub><em>Live demo (24s loop) — Home &amp; Drives, Windows-style resizable Details columns, Spacebar QuickLook, built-in Disk Space Analyzer + GPU Treemap (0.07s via $MFT), Ctrl+K instant search, Dual-Pane + Live Inspector, and encrypted P2P file transfer.</em></sub>
</div>

<br />
<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/disk-analyzer.png" alt="Disk Space Analyzer with GPU Treemap" width="100%" />
      <br />
      <sub><em>Built-in Disk Space Analyzer — hybrid $MFT/parallel scan, GPU squarified treemap, real physical allocated size, Free Space &amp; Capacity.</em></sub>
    </td>
    <td width="50%">
      <img src="assets/screenshots/p2p-transfer.png" alt="Encrypted P2P File Transfer" width="100%" />
      <br />
      <sub><em>End-to-end encrypted P2P file &amp; folder transfer over LAN auto-discovery or Internet share tickets (iroh QUIC).</em></sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/quicklook.png" alt="Universal QuickLook Preview" width="100%" />
      <br />
      <sub><em>Instant Spacebar QuickLook — syntax-highlighted code, native WinRT PDF viewer, hardware video playback, GIF/WebP &amp; archive preview.</em></sub>
    </td>
    <td width="50%">
      <img src="assets/screenshots/dual-pane.png" alt="Dual-Pane Split View" width="100%" />
      <br />
      <sub><em>Dual-Pane split view (Ctrl+\ or F3), tabs, resizable Details columns, and live Inspector diagnostics.</em></sub>
    </td>
  </tr>
</table>

---

## Why TExplorer?

Instead of juggling your default file manager, a separate FTP/SFTP client, a LAN/Internet transfer app, an Everything-style search tool, and a WizTree-style disk analyzer, **TExplorer brings all three workflows into one fast, native Rust binary for Windows and Linux**:

| What you want to do | How TExplorer handles it |
| :--- | :--- |
| **1. Replace your file manager with something fast & modern** | GPU-rendered **GPUI (DirectX 12 on Windows, Vulkan on Linux)** at 60–144 FPS with configurable motion (`Full` / `Reduced` / `Off`), **multi-language UI** (`Settings → Language` with 6 bundled languages and English default), tabs & dual-pane split (`Ctrl+\` / `F3`) with **opposite-pane copy/move**, customizable **Keyboard Shortcuts** (including a 1-click **Commander `F3–F8 / Tab`** preset), 100k+ item virtualization with **independent per-folder sorting** and a configurable draggable scrollbar, **Type / Date Modified grouping**, unified drag-reorderable **Quick Access** & in-app **Trash / Recycle Bin**, **QuickLook** (`Space`), live-reloaded **`config.toml`** + custom color palettes, and native OS integration on both Windows and Linux. |
| **2. Transfer files across PCs, LAN, Internet, or servers** | Built-in **end-to-end encrypted P2P** (`iroh` QUIC) with automatic LAN peer discovery + Internet share tickets (live speed & ETA), native **SMB** (Win32 WNet on Windows, GVFS `gio mount` on Linux), **SFTP** (auto `~/.ssh` keys + optional `sudo` root elevation), **FTP / FTPS**, and **WebDAV** (Nextcloud, OwnCloud, Apache/Nginx), plus a `1 MiB` streaming async copy/move queue with conflict resolution and Undo/Redo. |
| **3. Find huge files & reclaim disk space fast** | Built-in **Disk Space Analyzer** (hybrid `$MFT`/Win32 scanner on Windows, parallel `statvfs`/`st_blocks` scanner on Linux, interactive GPU **Treemap**, `Tree` / `Top Files` / `Extensions` views, real physical `Allocated` size, `Free Space` & `Capacity` columns) paired with **Global Search** (`Ctrl+K`, e.g. `size:>500mb ext:mp4;iso`). |

---

## Features

### 1. Fast, Modern Cross-Platform File Explorer (Windows & Linux)
- **GPU-Accelerated GPUI Renderer & Motion System:** Smooth 60–144 FPS rendering (DirectX 12 on Windows, Vulkan on Linux Wayland/X11) with `1px` surface dividers, custom frameless titlebar, subtle spring/ease UI motion (`Full`, `Reduced`, or `Off` in Settings), and zero Electron/WebView overhead.
- **Instant Launch & Single-Process Multi-Window:** Reuses a single warm process via Named Pipes (Windows) or Unix Domain Sockets (Linux); on Windows, optional hide-to-tray (`Keep running in background`) and logon pre-warm (`--background`) make `Win+E` open in milliseconds while freeing GPU textures when hidden.
- **Themes, Accents, Live-Reload `config.toml` & Optional Windows Backdrops:** Automatic **System (Files)**, **Files Dark**, **Files Light**, and **Obsidian Dark** themes, full 29-token **`[colors]`** hex overrides, external **`theme_file`** palettes (Catppuccin, Gruvbox, Rose Pine, `pywal`, `matugen`), configurable fonts/radii/UI scale/grid tile size with instant live reload, plus optional **Acrylic**, **Mica**, **Mica Alt**, and **Transparent** window backdrops on Windows with a smooth **0%–100% Surface Opacity** drag slider.
- **Virtualized High-Scale Lists, Per-Folder Sorting, Grouping & Draggable Scrollbar:** Engineered for **100,000+ items** with off-thread sorting, **independent per-folder sort memory** (e.g. `Downloads` by Date Modified, `Documents` by Name, persisted atomically across restarts with 1-click reset & context-menu sort controls), zero-allocation live filtering, `O(1)` status bar totals, resizable/responsive Details columns, rubber-band marquee selection, a configurable **draggable vertical scrollbar** across **Details / Grid / Compact / Trash** views (on by default, toggleable in Settings), and **Type / Date Modified grouping** across Details and Grid views.
- **Multi-Language Interface (`Settings → Language`):** Instant live-switched localization powered by `rust-i18n` with **English (`en`)** as the universal default and bundled translations for **Spanish (`es`)**, **Brazilian Portuguese (`pt-BR`)**, **French (`fr`)**, **German (`de`)**, and **Simplified Chinese (`zh-CN`)**, plus opt-in `auto` OS detection and live-reloaded `language = "en"` in `config.toml`.
- **Unified Quick Access, In-App Trash / Recycle Bin & Links:** Known folders, pinned folders, and **Trash / Recycle Bin** live together in one drag-and-drop reorderable **Quick Access** section (with a clean scrollbar-less sidebar that still scrolls via wheel/trackpad); inspect deleted items, restore individual or all items, purge selectively, or empty trash — plus native **Symlink** and **Hardlink** creation (`Create Symlink`, `Create Hardlink`, `Paste as Symlink/Hardlink`).
- **Tabs, Dual-Pane Split, Opposite-Pane Copy/Move & Session Restore:** Scrollable tabs (`Ctrl+T` / `Ctrl+W`), independent per-tab Dual-Pane split (`Ctrl+\` or `F3`), direct **Copy / Move to Opposite Pane** (`Alt+F5` / `Alt+F6`, or `F5` / `F6` with the Commander preset), live window-size inheritance for new windows, and automatic restoration of tabs, splits, and multi-monitor window bounds on startup.
- **Customizable Keyboard Shortcuts & Commander Preset (`Settings → Shortcuts`):** Inspect every shortcut in **All Shortcuts** or rebind any action live in **Customize** (automatic conflict resolution, instant hot-apply across open windows, persisted in `[keybindings]` in `config.toml`), plus 1-click **Windows Default** and full **Commander (`F3–F8 / Tab`)** presets.
- **Native OS Integration (Windows & Linux):**
  - **Windows:** Real Windows shell icons (or **Minimal** vector icons), direct context-menu **Run with PowerShell** (`.ps1`), **Run Script** (`.bat`/`.cmd`), and **Run as Administrator** (`.ps1`/`.bat`/`.cmd`/`.exe`/`.msi`) actions, configurable **Show File Extensions** toggle, bidirectional Windows OLE drag-and-drop (WinRAR, 7-Zip, Explorer, Chrome, Discord, VS Code), native `CF_HDROP` clipboard, COM STA thumbnails, automatic UAC elevation fallback (`IFileOperation`), on-demand Windows context menu (`Shift+Right Click`), WSL distro detection, and reversible per-user `HKCU` Default File Manager & `Win+E` registration.
  - **Linux (`x86_64`):** Native Wayland & X11 Vulkan rendering, native Freedesktop file clipboard (`Ctrl+C`/`Ctrl+X`/`Ctrl+V` via `wl-copy`/`wl-paste` on Wayland or `xclip` on X11, with in-process fallback), Freedesktop **icon theme** support (`Papirus`, `Tela`, `Adwaita`, `Breeze`, `index.theme` inheritance) & `~/.cache/thumbnails`, shared **GTK3/GTK4 bookmarks**, `.desktop` + `mimeapps.list` **Open With** picker, `/proc/mounts` + `statvfs` volume discovery, **LUKS encrypted volume unlock & mount** (`lsblk` + `udisksctl`), **SMB** via GVFS (`gio mount`), `inotify` live directory watching, **Secret Service** keyring credential storage, Unix domain socket single-instance IPC, `/proc/<pid>/fd` open-file lock inspection, and **XDG Desktop Portal File Picker** mode (`--file-picker` / `--save-picker` / `--directory`, see [`packaging/linux/README-portal.md`](packaging/linux/README-portal.md)).
- **Universal QuickLook (`Space`) & Live Inspector (`Alt+P`):**
  - **Code, Images, Archives & Diagnostics:** Syntax-highlighted source code, rendered Markdown, live preview of files inside `.zip`/`.7z`/`.tar`/`.tar.gz` archives (with password unlock prompts for encrypted archives), multi-frame **GIF & WebP** animations, open-file lock detection (Windows Restart Manager / Linux `/proc/<pid>/fd`), and streaming **SHA-256 & MD5** checksum verification.
  - **Native PDF & Video (Windows & Linux):** Multi-page PDF viewer (`←`/`→`, zoom `Fit`–`200%`) and inline video playback (`K` / `M`, scrubbing) powered by WinRT `Windows.Data.Pdf` + Media Foundation on Windows, and `pdftoppm`/`mutool` + `ffmpeg`/`ffprobe` on Linux.

### 2. File Transfers: Encrypted P2P (`LAN` + `Internet`), Network Drives & Async Queue
- **End-to-End Encrypted P2P (`iroh` QUIC):** Send and receive files or entire folders over **LAN (automatic local peer discovery)** or **Internet (encrypted share tickets)** directly from TExplorer — with real-time transfer throughput, ETA, and native file/folder pickers.
- **SMB, SFTP, FTP, FTPS & WebDAV Clients:**
  - Save, drag-and-drop reorder (or `Move Up` / `Move Down`), clone (`Clone Connection...` pre-filled with host focused), edit, and safely remove (with confirmation dialog) remote servers and Windows shared folders directly from the `Network` sidebar with a **live green connected status dot** across every protocol (including passive local SMB session detection via `WNetOpenEnumW`).
  - **Instant `<1 ms` view switching** into SMB/remote folders (directory watchers and network I/O run strictly off the UI thread).
  - **Clean Force Disconnect:** Right-click any active connection in `Network` — or the folder background inside any SMB share — to release watchers, leave open share tabs, and flush both `\\server\share` and `\\server\IPC$`.
  - **Independent `Auto-connect` & `Save password` Toggles:** Enabled by default so saved shares auto-connect in the background on startup (just like Windows mapped folders); switch `Auto-connect` to **Manual** to stay disconnected at startup while still connecting on 1 left-click, and toggle `Save password` independently between **Windows Credential Manager / Linux Secret Service** and RAM-only session credentials.
  - **SSH / SFTP Power Features:** Automatic `~/.ssh/config` + `~/.ssh/id_*` key detection, custom key picker, SSH terminal launcher, and optional **SFTP `sudo` root elevation** (`NOPASSWD` and `sudo -S`).
- **Async File Operations Queue (`texplorer-ops`):** `1 MiB` streaming copy/move queue with real-time EMA throughput, interactive conflict resolution (*Overwrite*, *Skip*, *Keep Both*, *Apply to all*), atomic same-volume moves, and full **Undo/Redo**.

### 3. Disk Space Analyzer & Instant `$MFT` Global Search
- **Built-In Disk Space Analyzer (`texplorer-disk`):**
  - **Hybrid High-Speed Scanner:** Streams trees directly from the in-RAM **`$MFT` Index Service**, reads raw NTFS `$MFT` directly when elevated, or falls back to multi-threaded Win32 `FileFullDirectoryInfo` parallel traversal — scanning individual drives, arbitrary folders, or **All Drives (`This PC`)**.
  - **Interactive GPU Squarified Treemap:** Dynamically themed treemap with extension color legend, synchronized hover/selection with the tree, double-click zoom-in, and breadcrumb zoom-out.
  - **Three Dedicated Views (`Tree` · `Top Files` · `Extensions`):** Virtualized tree table showing real OS disk usage percentages (traffic-light bars on `This PC` & drives, `% of Parent` on subfolders/files), `Total Size`, **true physical `Allocated` bytes on disk** (accurately handling sparse files, NTFS compression, WOF/CompactOS streams, resident small files, and OneDrive cloud placeholders), plus dedicated **`Free Space`** and **`Capacity`** columns when scanning drives or `This PC`.
  - **Instant Cleanup Actions:** Move to Recycle Bin/Trash (`Del`) or **Delete Permanently** (`Shift+Del`, bypassing the Recycle Bin with confirmation and automatic UAC fallback on Windows), reveal items in TExplorer, live name/extension filter, and an **Access Denied** filter pill.
- **Instant Global Search (`Ctrl+K`) & Live Folder Sizes:**
  - **Read-Only NTFS `$MFT` + USN Journal Service (`texplorer-mft` / `texplorer-service`):** Optional read-only Windows service (`GENERIC_READ`, zero disk writes, index stored purely in RAM) for **`<10 ms` Everything-style queries** (`ext:rs;toml`, `size:>10mb`, `dir:`, `file:`, `!exclude`, `/regex/`) and instant recursive folder sizes.
  - **Zero-Config Parallel Fallback:** Automatically switches to multi-threaded `rayon` traversal when the service is not installed or on non-NTFS / network drives.

### 4. Power-User Toolkit
- **Transparent Archive VFS (with Encrypted Archive Unlock):** Browse `.zip`, `.7z`, `.tar`, and `.tar.gz`/`.tgz` as normal folders, preview or drag items out to extract, compress selections to `.zip`, and unlock password-protected AES `.zip` / `.7z` archives via an in-memory password prompt.
- **Custom Context-Menu Scripts:** Define `[[scripts]]` in `config.toml` (with `{dir}`, `{first}`, `{files}` placeholders, extension/target filters, and `TEXPLORER_DIR`/`TEXPLORER_SELECTED` env vars) or drop executable scripts into `<config_dir>/scripts/`.
- **Bulk Rename (`Ctrl+Shift+R`):** Literal or Regex (`$1`, `$2`) replacement, templates (`{name}`, `{ext}`, `{n:03}`, `{date}`), casing rules, collision detection, and atomic execution with full **Undo/Redo**.
- **Group into New Folder:** Select multiple files/folders and wrap them cleanly into a new directory with full **Undo/Redo** support.
- **Command Palette (`Ctrl+Shift+P`):** Keyboard launcher for navigation, Disk Space Analyzer, layouts, archives, themes, services, and tools.

---

## Configuration (`config.toml`)

TExplorer stores all settings in a human-friendly, comment-preserving **TOML** file with **instant live reload** — edit it in Neovim/VS Code or regenerate a palette with `pywal` / `matugen` and every open TExplorer window updates immediately without restarting:

- **Linux:** `~/.config/texplorer/config.toml` (respects `$XDG_CONFIG_HOME`)
- **Windows:** `%APPDATA%\TExplorer\config.toml`
- **External Themes:** `<config_dir>/themes/<name>.toml` (or any absolute path via `theme_file`)
- **Auto-discovered Scripts:** `<config_dir>/scripts/`

*(Existing `settings.json` installations migrate automatically on first launch.)*

```toml
[appearance]
theme = "files_dark"              # system | files_dark | files_light | obsidian_dark
accent = "files_blue"             # files_blue | files_cobalt | files_mint | obsidian_emerald | obsidian_violet | obsidian_mono
theme_file = "catppuccin-mocha.toml"  # Optional external theme in themes/ or absolute path (pywal/matugen compatible)
icon_style = "system"             # system | minimal
icon_theme = "Papirus-Dark"       # Linux Freedesktop icon theme ("auto" reads GTK/KDE settings)
font_family = "Inter"
mono_font_family = "JetBrains Mono"
font_size_px = 14
ui_scale_pct = 100                # 75..150
grid_item_size = 112              # 80..180
animations = "full"               # full | reduced | off
radius = 6
row_radius = 6

[colors]
# Override any of the 29 semantic UI color tokens directly with hex values:
bg_base = "#1e1e2e"
bg_surface = "#181825"
bg_elevated = "#313244"
accent = "#89b4fa"
text_primary = "#cdd6f4"

[layout]
date_format = "iso"               # iso | dmy | mdy | auto
default_view_mode = "details"     # details | grid | compact
default_group_by = "none"         # none | type | date_modified
show_file_extensions = true
show_sidebar = true
show_inspector = true
show_file_list_scrollbar = true   # Draggable vertical scrollbar in Details/Grid/Compact/Trash
show_trash_in_quick_access = true

[keybindings]
# Customize any shortcut live (or switch to the Commander F3–F8 / Tab preset in Settings → Shortcuts):
copy_to_opposite_pane = "F5"
move_to_opposite_pane = "F6"
refresh_pane = "Ctrl+R"

[behavior]
sync_gtk_bookmarks = true         # Show GTK3/GTK4 bookmarks in Pinned sidebar (Linux)

[tools]
terminal_command = "kitty"
editor_command = "nvim"

[[scripts]]
name = "Convert to WebP"
command = "cwebp"
args = ["-q", "85", "{first}", "-o", "{first}.webp"]
extensions = ["png", "jpg", "jpeg"]
target = "files"
```

Open **Settings → Appearance → Open `config.toml`** at any time to edit your configuration or reload it on demand.

---

## Installation

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/Textic/TExplorer/main/install.ps1 | iex
```

[`install.ps1`](install.ps1) fetches the latest GitHub Release, **verifies its SHA-256 checksum against `SHA256SUMS.txt`**, and launches the Windows installer.

<details>
<summary><strong>Windows installer options (silent install, portable binary, specific version)</strong></summary>

```powershell
# Silent install (auto-launches TExplorer when done)
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/Textic/TExplorer/main/install.ps1))) -Silent

# Download & verify the portable binary into %LOCALAPPDATA%\TExplorer\texplorer.exe
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/Textic/TExplorer/main/install.ps1))) -Portable

# Pin a specific release tag
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/Textic/TExplorer/main/install.ps1))) -Version v1.0.0
```

</details>

### Linux (`x86_64`)

**Debian / Ubuntu / Docker** *(Recommended — installs the `.deb` package along with required X11/Wayland runtime libraries & Mesa Vulkan driver)*:

```bash
curl -fsSL https://raw.githubusercontent.com/Textic/TExplorer/main/install.sh | sh -s -- --deb
```

**Universal Linux tarball** *(any `x86_64` distro — installs to `~/.local/bin/texplorer` + desktop entry & icons)*:

```bash
curl -fsSL https://raw.githubusercontent.com/Textic/TExplorer/main/install.sh | sh
```

[`install.sh`](install.sh) fetches the latest GitHub Release, **verifies its SHA-256 checksum against `SHA256SUMS.txt`**, and installs TExplorer cleanly.

<details>
<summary><strong>Linux installer options (system-wide install, specific version, verify-only)</strong></summary>

```bash
# Install tarball system-wide into /usr/local/bin (requires root/sudo)
curl -fsSL https://raw.githubusercontent.com/Textic/TExplorer/main/install.sh | sh -s -- --system

# Pin a specific release tag
curl -fsSL https://raw.githubusercontent.com/Textic/TExplorer/main/install.sh | sh -s -- --deb --version v1.0.0

# Download & verify SHA-256 checksum without installing
curl -fsSL https://raw.githubusercontent.com/Textic/TExplorer/main/install.sh | sh -s -- --verify-only
```

</details>

### Manual Download

Download directly from [**GitHub Releases**](https://github.com/Textic/TExplorer/releases/latest):

| Platform | Package | File | Best For |
| :--- | :--- | :--- | :--- |
| **Windows** | **Installer** *(Recommended)* | `texplorer-vX.Y.Z-windows-x86_64-setup.exe` | Full setup with optional Default Explorer, `Win+E`, Instant Launch pre-warm, `$MFT` Service, and Start Menu shortcuts |
| **Windows** | **Portable Binary** | `texplorer-vX.Y.Z-windows-x86_64.exe` | Standalone single executable with zero installation |
| **Linux** | **`.deb` Package** *(Debian / Ubuntu)* | `texplorer-vX.Y.Z-linux-x86_64.deb` | System package (`/usr/bin/texplorer`, desktop entry, icons, automatic runtime + Vulkan dependencies) |
| **Linux** | **Portable Archive** | `texplorer-vX.Y.Z-linux-x86_64.tar.gz` | Standalone binary + `.desktop` launcher & icons for any `x86_64` Linux distribution |

> **Pure-Rust Native Auto-Updater (Windows & Linux):** TExplorer checks GitHub Releases automatically, verifies downloads against `SHA256SUMS.txt` plus PE / ELF / `.deb` headers, and updates natively in-app (Windows installer or portable swap, Linux `.deb` via `dpkg`/`pkexec`/`sudo` or portable `.tar.gz` binary swap), automatically reopening with your previous tabs intact.
>
> **Safe & Reversible *(Windows)*:** Setting TExplorer as your default file manager modifies only per-user `HKCU\Software\Classes` keys. Restore original Windows Explorer anytime from **Settings**, via `texplorer.exe --restore-explorer`, or automatically on uninstall.

---

## Keyboard Shortcuts

Every shortcut below can be inspected or customized live in **Settings → Shortcuts** (`Ctrl+,`) or under `[keybindings]` in `config.toml`. You can also switch in one click between **Windows Default** and the **Commander (`F3–F8 / Tab`)** preset (`F3` QuickLook, `F4` Open in Editor, `F5` Copy to Opposite Pane, `F6` Move to Opposite Pane, `Shift+F6` Rename, `F7` New Folder, `F8` Trash, `Tab` Switch Pane, `Ctrl+R` Refresh).

<details open>
<summary><strong>Navigation & Layout</strong></summary>

| Shortcut | Action |
| :--- | :--- |
| `↑` / `↓` | Move selection up / down |
| `→` / `Enter` | Enter selected folder or archive (`Enter` also opens files) |
| `←` | Go back in history (or up to parent folder) |
| `Backspace` / `Alt+Up` | Go up to parent directory |
| `Alt+Left` / `Alt+Right` | Navigate Back / Forward (also supported on mouse side buttons) |
| `Ctrl+T` / `Ctrl+W` | New tab / Close tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / Previous tab |
| `Ctrl+\` or `F3` | Toggle Dual-Pane split view |
| `Tab` / `Ctrl+Shift+S` | Switch active split pane |
| `Ctrl+L` / `Alt+D` | Focus & edit address bar |
| `Ctrl+F` | Focus inline folder filter |
| `Ctrl+B` / `Alt+P` | Toggle Sidebar / Preview & Inspector |
| `Ctrl+H` | Toggle hidden files |
| `F5` / `Ctrl+R` | Refresh active pane (or rescan Disk Space Analyzer) |
| `Ctrl+,` | Open Settings |
| `Ctrl+Q` | Quit TExplorer (even when Hide to Tray is enabled) |

</details>

<details>
<summary><strong>Selection & QuickLook</strong></summary>

| Shortcut | Action |
| :--- | :--- |
| `Shift+↑` / `Shift+↓` | Extend selection one item up / down |
| `Ctrl+Shift+↓` / `Shift+End` | Select everything from current item to the bottom |
| `Ctrl+Shift+↑` / `Shift+Home` | Select everything from current item to the top |
| `Home` / `End` / `PgUp` / `PgDn` | Jump to top, bottom, or page up/down |
| `Ctrl+A` | Select all items in active pane |
| `Space` | Toggle QuickLook preview (`↑`/`↓` steps between files) |
| `←` / `→` / `PgUp` / `PgDn` *(QuickLook PDF)* | Previous / Next PDF page |
| `K` / `M` / `←` / `→` *(QuickLook Video)* | Play/Pause, Mute, Seek `-5s` / `+5s` |

</details>

<details>
<summary><strong>Search, Disk Space & File Operations</strong></summary>

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` | Global File Search (Instant `$MFT` or parallel fallback — supports `size:>10mb`, `ext:`, `dir:`, `file:`, `/regex/`) |
| `Ctrl+Shift+P` | Open Command Palette (launch Disk Space Analyzer, P2P Transfer, themes, and tools) |
| `Ctrl+Shift+R` | Bulk Rename selected items |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste (`CF_HDROP` interoperable) |
| `Alt+F5` / `Alt+F6` *(Commander: `F5` / `F6`)* | Copy / Move selected items directly to the opposite Dual-Pane folder |
| `Alt+E` *(Commander: `F4`)* | Open selected file or active folder in configured code editor |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo file operations, Group into Folder & Bulk Rename |
| `Ctrl+Shift+N` / `F2` | New folder / Rename selected item |
| `Del` / `Shift+Del` | Move to Recycle Bin / Delete permanently |
| `Shift+Right Click` | Open native Windows Shell context menu |

</details>

---

## Architecture

TExplorer is organized as a modular **9-crate Rust workspace**:

| Crate | Responsibility |
| :--- | :--- |
| [`texplorer-app`](crates/texplorer-app) | GPUI desktop UI, themes/backdrops, Disk Space Analyzer view, QuickLook/Inspector decoders, and pure-Rust GitHub self-updater |
| [`texplorer-core`](crates/texplorer-core) | Domain models (`FileEntry`, `Location`, `PaneModel`, `SelectionSet`), sorting, network profiles, settings, and multi-monitor session persistence |
| [`texplorer-disk`](crates/texplorer-disk) | Arena-backed `DiskTree` with instant bottom-up rollups, GPU squarified `TreemapLayout`, and hybrid `$MFT`/Win32 (Windows) + parallel `statvfs`/`st_blocks` (Linux) scanner |
| [`texplorer-platform`](crates/texplorer-platform) | Cross-platform OS layer — **Windows:** Acrylic/Mica backdrops, Win32 System Tray, WinRT PDF, Media Foundation video, OLE drag & drop, COM thumbnails, SMB WNet, Credential Manager, Restart Manager locks, Named Pipe IPC, `Win+E` hook; **Linux:** `/proc/mounts` + `statvfs` drives, `inotify` watcher, XDG Portal dialogs, Secret Service keyring, Unix domain socket IPC, `/proc/<pid>/fd` locks, FreeDesktop launch/reveal |
| [`texplorer-vfs`](crates/texplorer-vfs) | Local & archive virtual filesystem (`.zip`, `.7z`, `.tar`, `.tar.gz`), parallel search fallback, recursive folder sizes, and streaming `SHA-256`/`MD5` hashing |
| [`texplorer-net`](crates/texplorer-net) | SFTP (`russh-sftp` + `~/.ssh/config`), FTP/FTPS (`suppaftp`), WebDAV (`reqwest`), and end-to-end encrypted LAN/Internet P2P (`iroh` QUIC) |
| [`texplorer-ops`](crates/texplorer-ops) | Async streaming copy/move transfer queue, conflict resolution, atomic Bulk Rename, and Undo/Redo history |
| [`texplorer-mft`](crates/texplorer-mft) | Read-only NTFS `$MFT` parser (with real physical allocated/sparse/compressed/WOF sizes), USN Change Journal live watcher, Everything-style query engine, and Named Pipe IPC protocol |
| [`texplorer-service`](crates/texplorer-service) | Optional read-only Windows background service hosting the live in-RAM NTFS `$MFT` index |

---

## Command-Line Flags

| Flag | Behavior |
| :--- | :--- |
| `texplorer <path>` | Open folder in running instance (or start a new window) |
| `texplorer --select <file>` | Open parent folder and highlight `<file>` |
| `texplorer --new-window` (`-n`) | Open a new window (reuses the running process) |
| `texplorer --file-picker [--multiple] [--directory] [--output-file <path>] [dir]` | Open as an isolated Open File / Folder Picker dialog (for XDG Desktop Portal / CLI integration) |
| `texplorer --save-picker [--initial-name <name>] [--output-file <path>] [dir]` | Open as an isolated Save File Picker dialog |
| `texplorer --background` | *(Windows)* Start pre-warmed in the System Tray with zero visible window (Instant Launch) |
| `texplorer --enable-default-explorer` | *(Windows)* Register TExplorer as default per-user file manager (`HKCU`) |
| `texplorer --enable-default-explorer-win-e` | *(Windows)* Register as default file manager and intercept `Win+E` |
| `texplorer --restore-explorer` | *(Windows)* Restore original Windows Explorer associations immediately |

---

## Building from Source

### Prerequisites

- **Rust toolchain** (Edition 2024)
- **Windows 10 / 11 (`x86_64`):** MSVC toolchain (`x86_64-pc-windows-msvc`), plus optional **Inno Setup 6** for building the `.exe` installer
- **Linux (`x86_64`):** System development libraries (Debian / Ubuntu):

```bash
sudo apt-get update && sudo apt-get install -y \
  pkg-config clang libdbus-1-dev libfontconfig1-dev libssl-dev \
  libvulkan-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

### Commands

```bash
# Fast CI-profile lint & test verification
cargo clippy --workspace --all-targets --locked --profile ci -- -D warnings
cargo test --workspace --locked --profile ci

# Run the desktop application in development mode
cargo run -p texplorer-app

# Build optimized release binaries
# Windows:
cargo build --release -p texplorer-app -p texplorer-service --locked
# Linux:
cargo build --release -p texplorer-app --locked
```

---

## Contributing

Bug reports, feature requests, and pull requests are welcome! Before opening a PR, please ensure `cargo clippy --workspace --all-targets --locked --profile ci -- -D warnings` and `cargo test --workspace --locked --profile ci` pass cleanly.

## License

Licensed under the **MIT License** — see [LICENSE](LICENSE) for details.
