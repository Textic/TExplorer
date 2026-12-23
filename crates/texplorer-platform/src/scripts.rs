//! User custom script discovery (`<config_dir>/scripts/`) and execution engine.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use texplorer_core::{CustomScript, ScriptTarget};

/// Auto-discovers runnable user scripts inside `<config_dir>/scripts/`.
///
/// - On Linux/Unix: any executable file (`mode & 0o111 != 0`) or `.sh`/`.py` file.
/// - On Windows: any `.ps1`, `.bat`, `.cmd`, `.exe`, or `.py` file.
pub fn discover_directory_scripts(scripts_dir: &Path) -> Vec<CustomScript> {
    let Ok(entries) = std::fs::read_dir(scripts_dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        if !is_runnable_script_file(&path) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name)
            .replace(['_', '-'], " ");
        found.push(CustomScript {
            name: stem,
            command: path.to_string_lossy().into_owned(),
            args: Vec::new(),
            extensions: Vec::new(),
            target: ScriptTarget::Any,
            terminal: false,
            confirm: false,
        });
    }
    found.sort_by_key(|a| a.name.to_lowercase());
    found
}

fn is_runnable_script_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    #[cfg(target_os = "windows")]
    {
        matches!(ext.as_str(), "ps1" | "bat" | "cmd" | "exe" | "py")
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && (meta.permissions().mode() & 0o111) != 0
        {
            return true;
        }
        matches!(ext.as_str(), "sh" | "bash" | "zsh" | "py")
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        matches!(ext.as_str(), "sh" | "py")
    }
}

/// Expands placeholders (`{dir}`, `{first}`, `{files}`) in `script.args`.
/// If no placeholder references selection paths, appends `selected_paths` as trailing args.
pub fn build_script_args(
    template_args: &[String],
    working_dir: &Path,
    selected_paths: &[PathBuf],
) -> Vec<String> {
    let dir_str = working_dir.to_string_lossy().into_owned();
    let first_str = selected_paths
        .first()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut out = Vec::new();
    let mut used_selection_placeholder = false;

    for raw in template_args {
        if raw == "{files}" {
            used_selection_placeholder = true;
            for p in selected_paths {
                out.push(p.to_string_lossy().into_owned());
            }
        } else {
            if raw.contains("{first}") || raw.contains("{files}") {
                used_selection_placeholder = true;
            }
            let replaced = raw
                .replace("{dir}", &dir_str)
                .replace("{first}", &first_str);
            out.push(replaced);
        }
    }

    if !used_selection_placeholder {
        for p in selected_paths {
            out.push(p.to_string_lossy().into_owned());
        }
    }

    out
}

/// Spawns a user `CustomScript` against `working_dir` and `selected_paths`.
/// Exposes `TEXPLORER_DIR`, `TEXPLORER_COUNT`, and `TEXPLORER_SELECTED` environment variables.
pub fn run_custom_script(
    script: &CustomScript,
    working_dir: &Path,
    selected_paths: &[PathBuf],
    terminal_command: &str,
) -> Result<(), String> {
    let cmd_str = script.command.trim();
    if cmd_str.is_empty() {
        return Err("Custom script has an empty command.".to_string());
    }

    let resolved_dir = if working_dir.is_dir() {
        working_dir.to_path_buf()
    } else {
        working_dir
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };

    let args = build_script_args(&script.args, &resolved_dir, selected_paths);
    let selected_env: String = selected_paths
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n");

    let mut cmd = build_os_script_command(cmd_str, &args, &resolved_dir, script.terminal, terminal_command);
    cmd.current_dir(&resolved_dir)
        .env("TEXPLORER_DIR", &resolved_dir)
        .env("TEXPLORER_COUNT", selected_paths.len().to_string())
        .env("TEXPLORER_SELECTED", selected_env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed launching script \"{}\": {e}", script.name))
}

fn build_os_script_command(
    command: &str,
    args: &[String],
    working_dir: &Path,
    in_terminal: bool,
    terminal_command: &str,
) -> Command {
    let lower = command.to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if in_terminal {
            let term = terminal_command.trim();
            let wants_wt = term.eq_ignore_ascii_case("wt.exe")
                || term.eq_ignore_ascii_case("wt")
                || term.is_empty();
            if wants_wt && crate::launch::windows_terminal_available() {
                let mut wt = Command::new("wt.exe");
                let wt_dir = crate::launch::normalize_terminal_dir(working_dir);
                wt.raw_arg(crate::launch::format_wt_dir_args(&wt_dir));
                wt.args(["--", "cmd.exe", "/K"]);
                if lower.ends_with(".ps1") {
                    wt.args([
                        "powershell.exe",
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                    ]);
                    wt.arg(command.replace(';', "\\;"));
                } else {
                    wt.arg(command.replace(';', "\\;"));
                }
                for arg in args {
                    wt.arg(arg.replace(';', "\\;"));
                }
                return wt;
            }
            let mut c = if wants_wt {
                let mut cmd = Command::new("cmd.exe");
                cmd.arg("/K");
                cmd
            } else {
                Command::new(term)
            };
            if lower.ends_with(".ps1") {
                c.args(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", command]);
            } else {
                c.arg(command);
            }
            c.args(args);
            let _ = working_dir;
            return c;
        }

        let mut c = if lower.ends_with(".ps1") {
            let mut ps = Command::new("powershell.exe");
            ps.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", command]);
            ps
        } else if lower.ends_with(".bat") || lower.ends_with(".cmd") {
            let mut batch = Command::new("cmd.exe");
            batch.args(["/C", command]);
            batch
        } else if lower.ends_with(".py") {
            let mut py = Command::new("python");
            py.arg(command);
            py
        } else {
            Command::new(command)
        };
        c.args(args);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = working_dir;
        if in_terminal {
            let term = terminal_command.trim();
            let chosen = if !term.is_empty() {
                term
            } else {
                "x-terminal-emulator"
            };
            let mut c = Command::new(chosen);
            c.arg("-e");
            if lower.ends_with(".sh") {
                c.args(["sh", command]);
            } else if lower.ends_with(".py") {
                c.args(["python3", command]);
            } else {
                c.arg(command);
            }
            c.args(args);
            return c;
        }

        let mut c = if lower.ends_with(".sh") {
            let mut sh = Command::new("sh");
            sh.arg(command);
            sh
        } else if lower.ends_with(".py") {
            let mut py = Command::new("python3");
            py.arg(command);
            py
        } else {
            Command::new(command)
        };
        c.args(args);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_script_placeholders_and_appends_selection_by_default() {
        let dir = PathBuf::from("/tmp/work");
        let files = vec![PathBuf::from("/tmp/work/a.png"), PathBuf::from("/tmp/work/b.png")];

        let default_args = build_script_args(&["-o".to_string(), "4".to_string()], &dir, &files);
        assert_eq!(default_args, vec!["-o", "4", "/tmp/work/a.png", "/tmp/work/b.png"]);

        let explicit_args = build_script_args(
            &[
                "--cwd={dir}".to_string(),
                "--input".to_string(),
                "{first}".to_string(),
            ],
            &dir,
            &files,
        );
        assert_eq!(
            explicit_args,
            vec!["--cwd=/tmp/work", "--input", "/tmp/work/a.png"]
        );
    }

    #[test]
    fn matches_script_targets_and_extensions() {
        let png_only = CustomScript {
            name: "Optimize PNG".to_string(),
            command: "oxipng".to_string(),
            extensions: vec!["png".to_string()],
            target: ScriptTarget::Files,
            ..Default::default()
        };
        assert!(png_only.matches_selection(false, true, false, &["png".to_string()]));
        assert!(!png_only.matches_selection(false, true, false, &["jpg".to_string()]));
        assert!(!png_only.matches_selection(false, false, true, &[]));
        assert!(!png_only.matches_selection(true, false, false, &[]));
    }
}
