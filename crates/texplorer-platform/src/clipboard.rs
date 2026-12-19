//! Native file clipboard interoperability:
//! - Windows: `CF_HDROP` + `Preferred DropEffect`
//! - Linux: Freedesktop `x-special/gnome-copied-files` / `text/uri-list` via `wl-copy`/`wl-paste` (Wayland) or `xclip` (X11), with in-process fallback.

use std::path::PathBuf;

/// File paths currently held on the OS clipboard together with Cut vs. Copy intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardFiles {
    pub paths: Vec<PathBuf>,
    pub is_cut: bool,
}

#[cfg(target_os = "windows")]
const CF_HDROP_FORMAT: u32 = 15;
#[cfg(target_os = "windows")]
const DROPEFFECT_COPY: u32 = 1;
#[cfg(target_os = "windows")]
const DROPEFFECT_MOVE: u32 = 2;

#[cfg(target_os = "windows")]
#[repr(C)]
struct DropFilesHeader {
    p_files: u32,
    pt_x: i32,
    pt_y: i32,
    f_nc: i32,
    f_wide: i32,
}

/// Writes `paths` to the Windows clipboard as `CF_HDROP` plus `Preferred DropEffect`,
/// making Cut/Copy fully interoperable with Windows Explorer and all Windows apps.
#[cfg(target_os = "windows")]
pub fn set_clipboard_files(paths: &[PathBuf], is_cut: bool) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};

    if paths.is_empty() {
        return Ok(());
    }

    let mut wide_paths: Vec<u16> = Vec::new();
    for p in paths {
        wide_paths.extend(p.as_os_str().encode_wide());
        wide_paths.push(0);
    }
    wide_paths.push(0); // Double-NUL terminator required by DROPFILES

    let header_size = std::mem::size_of::<DropFilesHeader>();
    let total_bytes = header_size + wide_paths.len() * 2;

    let hdrop_mem = unsafe { GlobalAlloc(GHND, total_bytes) };
    if hdrop_mem.is_null() {
        return Err("Failed allocating clipboard memory for CF_HDROP.".to_string());
    }

    unsafe {
        let ptr = GlobalLock(hdrop_mem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hdrop_mem);
            return Err("Failed locking CF_HDROP clipboard buffer.".to_string());
        }
        let header = DropFilesHeader {
            p_files: header_size as u32,
            pt_x: 0,
            pt_y: 0,
            f_nc: 0,
            f_wide: 1,
        };
        std::ptr::copy_nonoverlapping(
            &header as *const DropFilesHeader as *const u8,
            ptr,
            header_size,
        );
        std::ptr::copy_nonoverlapping(
            wide_paths.as_ptr() as *const u8,
            ptr.add(header_size),
            wide_paths.len() * 2,
        );
        GlobalUnlock(hdrop_mem);
    }

    let effect_mem = unsafe { GlobalAlloc(GHND, 4) };
    if effect_mem.is_null() {
        unsafe {
            GlobalFree(hdrop_mem);
        }
        return Err("Failed allocating clipboard memory for DropEffect.".to_string());
    }
    unsafe {
        let ptr = GlobalLock(effect_mem) as *mut u32;
        if !ptr.is_null() {
            *ptr = if is_cut {
                DROPEFFECT_MOVE
            } else {
                DROPEFFECT_COPY
            };
            GlobalUnlock(effect_mem);
        }
    }

    let opened = unsafe { OpenClipboard(std::ptr::null_mut()) };
    if opened == 0 {
        unsafe {
            GlobalFree(hdrop_mem);
            GlobalFree(effect_mem);
        }
        return Err("Could not open Windows clipboard (in use by another application).".to_string());
    }

    unsafe {
        EmptyClipboard();
        let set_drop = SetClipboardData(CF_HDROP_FORMAT, hdrop_mem);
        if set_drop.is_null() {
            GlobalFree(hdrop_mem);
            GlobalFree(effect_mem);
            CloseClipboard();
            return Err("Failed writing CF_HDROP data to Windows clipboard.".to_string());
        }

        let fmt_name: Vec<u16> = "Preferred DropEffect\0".encode_utf16().collect();
        let fmt_id = RegisterClipboardFormatW(fmt_name.as_ptr());
        if fmt_id != 0 {
            let set_eff = SetClipboardData(fmt_id, effect_mem);
            if set_eff.is_null() {
                GlobalFree(effect_mem);
            }
        } else {
            GlobalFree(effect_mem);
        }

        CloseClipboard();
    }

    Ok(())
}

#[cfg(target_os = "linux")]
pub fn set_clipboard_files(paths: &[PathBuf], is_cut: bool) -> Result<(), String> {
    linux_impl::set_clipboard_files(paths, is_cut)
}

#[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
pub fn set_clipboard_files(_paths: &[PathBuf], _is_cut: bool) -> Result<(), String> {
    Err("Native file clipboard is not yet supported on this platform.".to_string())
}

/// Reads file paths and Cut/Copy intent currently placed on the Windows clipboard.
#[cfg(target_os = "windows")]
pub fn get_clipboard_files() -> Result<Option<ClipboardFiles>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;

    if unsafe { IsClipboardFormatAvailable(CF_HDROP_FORMAT) } == 0 {
        return Ok(None);
    }

    if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
        return Err("Could not open Windows clipboard.".to_string());
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let _guard = ClipboardGuard;

    let hdrop = unsafe { GetClipboardData(CF_HDROP_FORMAT) };
    if hdrop.is_null() {
        return Ok(None);
    }

    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
    let mut paths = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let needed = unsafe { DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0) };
        if needed == 0 {
            continue;
        }
        let mut buf = vec![0u16; needed as usize + 1];
        let written = unsafe { DragQueryFileW(hdrop, idx, buf.as_mut_ptr(), buf.len() as u32) };
        if written > 0 {
            paths.push(PathBuf::from(OsString::from_wide(&buf[..written as usize])));
        }
    }

    if paths.is_empty() {
        return Ok(None);
    }

    let fmt_name: Vec<u16> = "Preferred DropEffect\0".encode_utf16().collect();
    let fmt_id = unsafe { RegisterClipboardFormatW(fmt_name.as_ptr()) };
    let mut is_cut = false;
    if fmt_id != 0 {
        let heff = unsafe { GetClipboardData(fmt_id) };
        if !heff.is_null() {
            unsafe {
                let ptr = GlobalLock(heff) as *const u32;
                if !ptr.is_null() {
                    is_cut = (*ptr & DROPEFFECT_MOVE) != 0;
                    GlobalUnlock(heff);
                }
            }
        }
    }

    Ok(Some(ClipboardFiles { paths, is_cut }))
}

#[cfg(target_os = "linux")]
pub fn get_clipboard_files() -> Result<Option<ClipboardFiles>, String> {
    linux_impl::get_clipboard_files()
}

#[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
pub fn get_clipboard_files() -> Result<Option<ClipboardFiles>, String> {
    Ok(None)
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::io::Write;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, OnceLock};

    use super::ClipboardFiles;

    const MIME_GNOME_COPIED_FILES: &str = "x-special/gnome-copied-files";
    const MIME_URI_LIST: &str = "text/uri-list";

    fn fallback_store() -> &'static Mutex<Option<ClipboardFiles>> {
        static STORE: OnceLock<Mutex<Option<ClipboardFiles>>> = OnceLock::new();
        STORE.get_or_init(|| Mutex::new(None))
    }

    fn is_wayland_session() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }

    pub(super) fn path_to_file_uri(path: &Path) -> String {
        let mut out = String::from("file://");
        for &b in path.as_os_str().as_bytes() {
            let unreserved = b.is_ascii_alphanumeric()
                || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
            if unreserved {
                out.push(b as char);
            } else {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
        out
    }

    pub(super) fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
        let trimmed = uri.trim();
        let rest = trimmed
            .strip_prefix("file://localhost")
            .or_else(|| trimmed.strip_prefix("file://"))?;
        if !rest.starts_with('/') {
            return None;
        }
        let bytes = rest.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    decoded.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
            }
            decoded.push(bytes[i]);
            i += 1;
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
    }

    fn hex_val(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }

    pub(super) fn format_gnome_copied_files(paths: &[PathBuf], is_cut: bool) -> String {
        let mut out = String::from(if is_cut { "cut" } else { "copy" });
        for p in paths {
            out.push('\n');
            out.push_str(&path_to_file_uri(p));
        }
        out
    }

    pub(super) fn parse_gnome_copied_files(raw: &str) -> Option<ClipboardFiles> {
        let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
        let header = lines.next()?;
        let is_cut = match header {
            "cut" => true,
            "copy" => false,
            _ => return None,
        };
        let paths: Vec<PathBuf> = lines.filter_map(file_uri_to_path).collect();
        if paths.is_empty() {
            return None;
        }
        Some(ClipboardFiles { paths, is_cut })
    }

    pub(super) fn parse_uri_list(raw: &str) -> Option<ClipboardFiles> {
        let paths: Vec<PathBuf> = raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(file_uri_to_path)
            .collect();
        if paths.is_empty() {
            return None;
        }
        Some(ClipboardFiles {
            paths,
            is_cut: false,
        })
    }

    fn run_clipboard_write(cmd: &str, args: &[&str], payload: &[u8]) -> Result<(), String> {
        let mut child = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{cmd} unavailable: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload)
                .map_err(|e| format!("Failed writing to {cmd}: {e}"))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("Failed waiting for {cmd}: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(format!("{cmd} failed: {}", err.trim()))
        }
    }

    fn run_clipboard_read(cmd: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(cmd)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() || out.stdout.is_empty() {
            return None;
        }
        String::from_utf8(out.stdout).ok()
    }

    pub fn set_clipboard_files(paths: &[PathBuf], is_cut: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }

        if let Ok(mut guard) = fallback_store().lock() {
            *guard = Some(ClipboardFiles {
                paths: paths.to_vec(),
                is_cut,
            });
        }

        let payload = format_gnome_copied_files(paths, is_cut);
        let bytes = payload.as_bytes();

        if is_wayland_session() {
            if run_clipboard_write("wl-copy", &["--type", MIME_GNOME_COPIED_FILES], bytes).is_ok() {
                return Ok(());
            }
        }

        if run_clipboard_write(
            "xclip",
            &["-selection", "clipboard", "-t", MIME_GNOME_COPIED_FILES, "-i"],
            bytes,
        )
        .is_ok()
        {
            return Ok(());
        }

        // Fall back gracefully to in-process clipboard when neither wl-copy nor xclip is installed.
        Ok(())
    }

    pub fn get_clipboard_files() -> Result<Option<ClipboardFiles>, String> {
        if is_wayland_session() {
            if let Some(raw) = run_clipboard_read(
                "wl-paste",
                &["--no-newline", "--type", MIME_GNOME_COPIED_FILES],
            ) {
                if let Some(files) = parse_gnome_copied_files(&raw) {
                    return Ok(Some(files));
                }
            }
            if let Some(raw) =
                run_clipboard_read("wl-paste", &["--no-newline", "--type", MIME_URI_LIST])
            {
                if let Some(files) = parse_uri_list(&raw) {
                    return Ok(Some(files));
                }
            }
        }

        if let Some(raw) = run_clipboard_read(
            "xclip",
            &["-selection", "clipboard", "-t", MIME_GNOME_COPIED_FILES, "-o"],
        ) {
            if let Some(files) = parse_gnome_copied_files(&raw) {
                return Ok(Some(files));
            }
        }
        if let Some(raw) = run_clipboard_read(
            "xclip",
            &["-selection", "clipboard", "-t", MIME_URI_LIST, "-o"],
        ) {
            if let Some(files) = parse_uri_list(&raw) {
                return Ok(Some(files));
            }
        }

        if let Ok(guard) = fallback_store().lock() {
            return Ok(guard.clone());
        }
        Ok(None)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn formats_and_parses_gnome_copied_files_copy_and_cut() {
            let paths = vec![
                PathBuf::from("/home/user/My Documents/relatório #1 (100%).pdf"),
                PathBuf::from("/mnt/storage/foto_ação.png"),
            ];

            let copied = format_gnome_copied_files(&paths, false);
            assert!(copied.starts_with("copy\nfile:///home/user/My%20Documents/"));
            let parsed_copy = parse_gnome_copied_files(&copied).expect("should parse copy");
            assert!(!parsed_copy.is_cut);
            assert_eq!(parsed_copy.paths, paths);

            let cut = format_gnome_copied_files(&paths, true);
            assert!(cut.starts_with("cut\nfile:///home/user/My%20Documents/"));
            let parsed_cut = parse_gnome_copied_files(&cut).expect("should parse cut");
            assert!(parsed_cut.is_cut);
            assert_eq!(parsed_cut.paths, paths);
        }

        #[test]
        fn parses_uri_list_with_comments_and_crlf() {
            let raw = "# comment line\r\nfile:///tmp/hello%20world.txt\r\nhttps://example.com/ignored\r\nfile://localhost/var/log/syslog\r\n";
            let parsed = parse_uri_list(raw).expect("should parse uri list");
            assert!(!parsed.is_cut);
            assert_eq!(
                parsed.paths,
                vec![
                    PathBuf::from("/tmp/hello world.txt"),
                    PathBuf::from("/var/log/syslog"),
                ]
            );
        }
    }
}
