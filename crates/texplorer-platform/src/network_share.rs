//! Native Windows SMB / UNC shared folder authentication, session enumeration, and teardown
//! via Win32 `WNet*` APIs.

use std::path::Path;

use texplorer_core::{normalize_smb_share_path, smb_server_ipc_path, smb_share_root};

/// Converts a normalized UNC share path (`\\server\share[\sub]`) into `(smb_uri, optional_subpath)`
/// for Linux `gio mount` / GVFS integration.
pub fn smb_unc_to_uri(unc: &str, username: Option<&str>) -> Option<(String, Option<String>)> {
    let norm = normalize_smb_share_path(unc)?;
    let trimmed = norm.trim_start_matches('\\');
    let mut parts = trimmed.split('\\').filter(|s| !s.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let user_prefix = username
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|u| format!("{u}@"))
        .unwrap_or_default();
    let uri = format!("smb://{user_prefix}{server}/{share}");
    let subpath = if rest.is_empty() {
        None
    } else {
        Some(rest.join("/"))
    };
    Some((uri, subpath))
}

/// Parses a Linux GVFS directory name like `smb-share:server=192.168.1.50,share=media`
/// back into a normalized UNC string (`\\192.168.1.50\media`).
pub fn parse_gvfs_smb_dir_name(dir_name: &str) -> Option<String> {
    let rest = dir_name.strip_prefix("smb-share:")?;
    let mut server = None;
    let mut share = None;
    for pair in rest.split(',') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        match k {
            "server" => server = Some(v),
            "share" => share = Some(v),
            _ => {}
        }
    }
    Some(format!(r"\\{}\{}", server?, share?))
}

/// Authenticates and connects a Windows SMB/UNC shared folder (e.g. `\\192.168.1.10\Share`),
/// or mounts it via Linux GVFS (`gio mount smb://...`) and returns the navigable local path.
pub fn connect_smb_share(
    raw_path: &str,
    username: Option<&str>,
    password: Option<&str>,
) -> Result<String, String> {
    let unc = normalize_smb_share_path(raw_path)
        .ok_or_else(|| "Invalid SMB share path (expected \\\\server\\share).".to_string())?;

    #[cfg(target_os = "windows")]
    {
        windows_impl::wnet_connect(&unc, username, password)?;
        Ok(unc)
    }
    #[cfg(target_os = "linux")]
    {
        linux_impl::gvfs_connect(&unc, username, password)
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        let _ = (username, password);
        Ok(unc)
    }
}

/// Force-disconnects an active Windows SMB/UNC share session or Linux GVFS SMB mount.
///
/// When `cancel_ipc` is `true`, also tears down `\\server\IPC$` (ignoring `ERROR_NOT_CONNECTED`)
/// so Windows flushes cached SMB credentials for that server instead of silently keeping the
/// logon session alive.
pub fn disconnect_smb_share(raw_path: &str, cancel_ipc: bool) -> Result<(), String> {
    let unc = normalize_smb_share_path(raw_path)
        .ok_or_else(|| "Invalid SMB share path.".to_string())?;
    let share_root = smb_share_root(Path::new(&unc));
    let ipc = if cancel_ipc {
        smb_server_ipc_path(&unc)
    } else {
        None
    };

    #[cfg(target_os = "windows")]
    {
        windows_impl::wnet_disconnect(&unc, share_root.as_deref(), ipc.as_deref())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = (share_root, ipc);
        linux_impl::gvfs_disconnect(&unc)
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        let _ = (unc, share_root, ipc);
        Ok(())
    }
}

/// Resolves an already-connected SMB UNC path (`\\server\share[\sub]`) to a navigable
/// local filesystem path (on Linux, the GVFS mount path under `/run/user/$UID/gvfs`).
pub fn resolve_smb_local_path(raw_path: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        if let Some(unc) = normalize_smb_share_path(raw_path) {
            if let Some(mut mounted) = linux_impl::find_gvfs_mount_for_unc(&unc) {
                if let Some((_, Some(sub))) = smb_unc_to_uri(&unc, None) {
                    mounted = mounted.join(sub);
                }
                return mounted.to_string_lossy().into_owned();
            }
        }
    }
    raw_path.to_string()
}

/// Passively enumerates currently connected SMB/UNC disk shares in the local session
/// (`WNetOpenEnumW` on Windows, `/run/user/$UID/gvfs/smb-share:*` on Linux).
pub fn list_connected_smb_shares() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        windows_impl::wnet_list_connected_shares()
    }
    #[cfg(target_os = "linux")]
    {
        linux_impl::gvfs_list_connected_shares()
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::io::Write;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    use super::{parse_gvfs_smb_dir_name, smb_unc_to_uri};

    fn gvfs_dir() -> Option<PathBuf> {
        if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
            && !runtime_dir.is_empty()
        {
            return Some(PathBuf::from(runtime_dir).join("gvfs"));
        }
        let uid = unsafe { libc::geteuid() };
        Some(PathBuf::from(format!("/run/user/{uid}/gvfs")))
    }

    pub(super) fn find_gvfs_mount_for_unc(unc: &str) -> Option<PathBuf> {
        let dir = gvfs_dir()?;
        let root_lower = texplorer_core::smb_share_root(std::path::Path::new(unc))?
            .to_ascii_lowercase();
        let read_dir = std::fs::read_dir(dir).ok()?;
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(mapped_unc) = parse_gvfs_smb_dir_name(&name)
                && mapped_unc.to_ascii_lowercase() == root_lower
            {
                return Some(entry.path());
            }
        }
        None
    }

    pub fn gvfs_connect(
        unc: &str,
        username: Option<&str>,
        password: Option<&str>,
    ) -> Result<String, String> {
        let (uri, subpath) = smb_unc_to_uri(unc, username)
            .ok_or_else(|| format!("Invalid SMB share path: {unc}"))?;

        if let Some(existing) = find_gvfs_mount_for_unc(unc) {
            let full = match subpath {
                Some(sub) => existing.join(sub),
                None => existing,
            };
            return Ok(full.to_string_lossy().into_owned());
        }

        let mut child = Command::new("gio")
            .args(["mount", &uri])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| {
                "Install gvfs-smb (gio) to mount SMB shares on Linux.".to_string()
            })?;

        if let Some(mut stdin) = child.stdin.take() {
            // When `user@` is already embedded in `uri` (`smb://user@server/share`),
            // `gio mount` only prompts for Domain [WORKGROUP] and Password (not User).
            let has_user = username.map(str::trim).is_some_and(|s| !s.is_empty());
            if has_user {
                let _ = writeln!(stdin);
            }
            if let Some(pass) = password.filter(|s| !s.is_empty()) {
                let _ = writeln!(stdin, "{pass}");
            }
        }

        let out = child
            .wait_with_output()
            .map_err(|e| format!("gio mount failed: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let msg = stderr.trim();
            if !msg.to_ascii_lowercase().contains("already mounted") {
                return Err(if msg.is_empty() {
                    format!("Failed mounting {uri} via gio mount.")
                } else {
                    format!("SMB mount failed: {msg}")
                });
            }
        }

        if let Some(mounted) = find_gvfs_mount_for_unc(unc) {
            let full = match subpath {
                Some(sub) => mounted.join(sub),
                None => mounted,
            };
            Ok(full.to_string_lossy().into_owned())
        } else {
            Err(format!(
                "Mounted {uri}, but GVFS mount directory was not found under /run/user/*/gvfs."
            ))
        }
    }

    pub fn gvfs_disconnect(unc: &str) -> Result<(), String> {
        let Some((uri, _)) = smb_unc_to_uri(unc, None) else {
            return Ok(());
        };
        let out = Command::new("gio")
            .args(["mount", "-u", &uri])
            .output()
            .map_err(|e| format!("Failed running gio mount -u: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(format!("Failed unmounting {uri}: {}", stderr.trim()))
        }
    }

    pub fn gvfs_list_connected_shares() -> Vec<String> {
        let Some(dir) = gvfs_dir() else {
            return Vec::new();
        };
        let Ok(read_dir) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(unc) = parse_gvfs_smb_dir_name(&name) {
                out.push(unc);
            }
        }
        out
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::collections::HashSet;
    use std::ffi::{OsStr, OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::ptr;

    use texplorer_core::normalize_smb_share_path;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_ASSIGNED, ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH,
        ERROR_INVALID_PASSWORD, ERROR_LOGON_FAILURE, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS,
        ERROR_NOT_CONNECTED, ERROR_SESSION_CREDENTIAL_CONFLICT, HANDLE, NO_ERROR,
    };
    use windows_sys::Win32::NetworkManagement::WNet::{
        NETRESOURCEW, RESOURCE_CONNECTED, RESOURCETYPE_DISK, WNetAddConnection2W,
        WNetCancelConnection2W, WNetCloseEnum, WNetEnumResourceW, WNetOpenEnumW,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    unsafe fn read_wide_ptr(ptr: *const u16) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while len < 4096 && unsafe { *ptr.add(len) } != 0 {
            len += 1;
        }
        if len == 0 {
            return None;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        Some(OsString::from_wide(slice).to_string_lossy().into_owned())
    }

    pub fn wnet_connect(
        unc: &str,
        username: Option<&str>,
        password: Option<&str>,
    ) -> Result<(), String> {
        let mut remote_w = to_wide(unc);
        let user_w = username
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(to_wide);
        let pass_w = password.filter(|s| !s.is_empty()).map(to_wide);

        let nr = NETRESOURCEW {
            dwScope: 0,
            dwType: RESOURCETYPE_DISK,
            dwDisplayType: 0,
            dwUsage: 0,
            lpLocalName: ptr::null_mut(),
            lpRemoteName: remote_w.as_mut_ptr(),
            lpComment: ptr::null_mut(),
            lpProvider: ptr::null_mut(),
        };

        let user_ptr = user_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
        let pass_ptr = pass_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());

        let mut code = unsafe { WNetAddConnection2W(&nr, pass_ptr, user_ptr, 0) };
        if code == ERROR_SESSION_CREDENTIAL_CONFLICT {
            // If an existing session to the same host exists with different credentials,
            // verify if the share is already reachable; otherwise cancel and retry once.
            if std::fs::read_dir(unc).is_ok() {
                return Ok(());
            }
            let _ = unsafe { WNetCancelConnection2W(remote_w.as_ptr(), 0, 1) };
            code = unsafe { WNetAddConnection2W(&nr, pass_ptr, user_ptr, 0) };
        }

        match code {
            NO_ERROR | ERROR_ALREADY_ASSIGNED => Ok(()),
            ERROR_LOGON_FAILURE | ERROR_INVALID_PASSWORD | ERROR_ACCESS_DENIED => {
                Err(format!("Access denied connecting to {unc} — check username and password."))
            }
            ERROR_BAD_NETPATH | ERROR_BAD_NET_NAME => {
                Err(format!("Network share {unc} was not found or is unreachable."))
            }
            ERROR_SESSION_CREDENTIAL_CONFLICT => Err(format!(
                "Windows already has an active session to this server with different credentials ({unc})."
            )),
            other => Err(format!("Could not connect to {unc} (Win32 error {other}).")),
        }
    }

    pub fn wnet_disconnect(
        unc: &str,
        share_root: Option<&str>,
        ipc: Option<&str>,
    ) -> Result<(), String> {
        let remote_w = to_wide(unc);
        // Force disconnect (`fForce = 1`) so cached redirector/explorer handles do not silently
        // leave the SMB session alive.
        let mut code = unsafe { WNetCancelConnection2W(remote_w.as_ptr(), 0, 1) };
        if code == ERROR_NOT_CONNECTED
            && let Some(root) = share_root
            && !root.eq_ignore_ascii_case(unc)
        {
            let root_w = to_wide(root);
            code = unsafe { WNetCancelConnection2W(root_w.as_ptr(), 0, 1) };
        }
        if let Some(ipc_path) = ipc {
            let ipc_w = to_wide(ipc_path);
            let _ = unsafe { WNetCancelConnection2W(ipc_w.as_ptr(), 0, 1) };
        }
        match code {
            NO_ERROR | ERROR_NOT_CONNECTED => Ok(()),
            other => Err(format!("Failed to disconnect {unc} (Win32 error {other}).")),
        }
    }

    pub fn wnet_list_connected_shares() -> Vec<String> {
        let mut handle: HANDLE = ptr::null_mut();
        let open_res = unsafe {
            WNetOpenEnumW(
                RESOURCE_CONNECTED,
                RESOURCETYPE_DISK,
                0,
                ptr::null(),
                &mut handle,
            )
        };
        if open_res != NO_ERROR || handle.is_null() {
            return Vec::new();
        }

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut buf_u64 = vec![0u64; 2048];

        loop {
            let mut count: u32 = u32::MAX;
            let mut buf_size: u32 = (buf_u64.len() * std::mem::size_of::<u64>()) as u32;
            let res = unsafe {
                WNetEnumResourceW(
                    handle,
                    &mut count,
                    buf_u64.as_mut_ptr() as *mut c_void,
                    &mut buf_size,
                )
            };
            if res == ERROR_NO_MORE_ITEMS {
                break;
            }
            if res != NO_ERROR && res != ERROR_MORE_DATA {
                break;
            }
            let entries = buf_u64.as_ptr() as *const NETRESOURCEW;
            for idx in 0..count as usize {
                let entry = unsafe { &*entries.add(idx) };
                if let Some(remote) = unsafe { read_wide_ptr(entry.lpRemoteName) }
                    && let Some(norm) = normalize_smb_share_path(&remote)
                {
                    let lower = norm.to_ascii_lowercase();
                    if !lower.ends_with(r"\ipc$") && seen.insert(lower) {
                        out.push(norm);
                    }
                }
            }
            if res != ERROR_MORE_DATA {
                break;
            }
        }

        unsafe {
            let _ = WNetCloseEnum(handle);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_smb_unc_to_uri_and_parses_gvfs_mount_names() {
        assert_eq!(
            smb_unc_to_uri(r"\\192.168.1.50\Media\Photos", Some("alice")),
            Some((
                "smb://alice@192.168.1.50/Media".to_string(),
                Some("Photos".to_string())
            ))
        );
        assert_eq!(
            smb_unc_to_uri(r"\\nas\docs", None),
            Some(("smb://nas/docs".to_string(), None))
        );
        assert_eq!(
            parse_gvfs_smb_dir_name("smb-share:server=192.168.1.50,share=media").as_deref(),
            Some(r"\\192.168.1.50\media")
        );
        assert_eq!(parse_gvfs_smb_dir_name("sftp:host=foo"), None);
    }
}
