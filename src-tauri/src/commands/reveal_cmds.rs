//! Reveal a file in the OS file manager (QLab 5.6: "Reveal in Finder" for
//! recent workspaces; also a cue's media file).
//!
//! Only shows the file — nothing is opened or run: macOS `open -R`, Windows
//! `explorer /select,`, Linux the freedesktop `FileManager1.ShowItems` D-Bus
//! call (Nautilus, Dolphin, Nemo, Caja…), falling back to opening the parent
//! folder with `xdg-open` when no file manager answers it.

use std::path::{Path, PathBuf};

/// Why a file couldn't be revealed.
#[derive(Debug, thiserror::Error)]
pub enum RevealError {
    /// Neither the file nor its folder exists any more.
    #[error("{0} no longer exists")]
    Missing(String),
    /// The file manager couldn't be started.
    #[error("couldn't open the file manager: {0}")]
    Spawn(#[from] std::io::Error),
}

/// What to show: the file itself when it exists, else its folder (a recent
/// workspace that was moved still leads somewhere useful), else nothing.
fn target(path: &Path) -> Result<(PathBuf, bool), RevealError> {
    if path.exists() {
        return Ok((path.to_path_buf(), true));
    }
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() && dir.is_dir() => Ok((dir.to_path_buf(), false)),
        _ => Err(RevealError::Missing(path.display().to_string())),
    }
}

/// `file://` URI of an absolute path, percent-encoding everything outside
/// the unreserved set (as the FileManager1 interface expects).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn file_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn reveal(path: &Path) -> Result<(), RevealError> {
    let (path, is_item) = target(path)?;
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if is_item {
            cmd.arg("-R");
        }
        cmd.arg(&path).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        if is_item {
            // One argument: explorer parses "/select,<path>" itself.
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(path.as_os_str());
            cmd.arg(arg);
        } else {
            cmd.arg(&path);
        }
        cmd.spawn()?;
    }
    #[cfg(target_os = "linux")]
    {
        let shown = is_item
            && std::process::Command::new("dbus-send")
                .args([
                    "--session",
                    "--print-reply",
                    "--dest=org.freedesktop.FileManager1",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                ])
                .arg(format!("array:string:{}", file_uri(&path)))
                .arg("string:")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
        if !shown {
            let dir = if is_item {
                path.parent().map(Path::to_path_buf).unwrap_or(path)
            } else {
                path
            };
            std::process::Command::new("xdg-open").arg(dir).spawn()?;
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = (path, is_item);
    Ok(())
}

/// Show `path` selected in Finder / File Explorer / the file manager (its
/// folder if the file itself is gone).
#[tauri::command]
pub fn reveal_in_file_manager(path: String) -> Result<(), String> {
    reveal(Path::new(&path)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveals_the_file_then_its_folder_then_nothing() {
        let dir = std::env::temp_dir().join(format!("cued-reveal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap(); // test setup
        let file = dir.join("show.cued");
        std::fs::write(&file, b"{}").unwrap(); // test setup
        assert_eq!(target(&file).unwrap(), (file.clone(), true));
        std::fs::remove_file(&file).unwrap(); // test setup
        assert_eq!(target(&file).unwrap(), (dir.clone(), false));
        std::fs::remove_dir(&dir).unwrap(); // test setup
        assert!(matches!(target(&file), Err(RevealError::Missing(_))));
    }

    #[test]
    fn file_uri_escapes_spaces_and_unicode() {
        assert_eq!(
            file_uri(Path::new("/home/a/My Show/é#1.cued")),
            "file:///home/a/My%20Show/%C3%A9%231.cued"
        );
    }
}
