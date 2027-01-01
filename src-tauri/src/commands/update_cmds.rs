//! Check for and install new Cued releases from GitHub.
//!
//! This is the update path for builds without Cued's own updater signing key
//! (see RELEASE.md). It asks the GitHub API for the latest published release,
//! picks the download that matches how this copy was installed, downloads it
//! to the Downloads folder, checks it against the release's `SHA256SUMS.txt`,
//! then installs it:
//!
//! - AppImage: the running AppImage file is replaced in place and restarted.
//! - Windows installer (.exe / .msi): the installer is started and Cued quits
//!   so it can replace the program files.
//! - .deb / .rpm / .dmg: the file is opened with the system's installer,
//!   which asks for an administrator password; Cued keeps running.
//!
//! Downloads are only accepted from this repository's release downloads, and
//! only files Cued itself downloaded into the Downloads folder are installed.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};

const REPO: &str = "allaccessstudio/cued";
const LATEST_API: &str = "https://api.github.com/repos/allaccessstudio/cued/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/allaccessstudio/cued/releases/download/";

/// What kind of package an asset is, which decides how it is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageKind {
    AppImage,
    Deb,
    Rpm,
    Nsis,
    Msi,
    Dmg,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub kind: PackageKind,
    /// Expected SHA-256 (hex) from the release's SHA256SUMS.txt.
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LatestRelease {
    pub version: String,
    pub current: String,
    pub newer: bool,
    pub notes: Option<String>,
    pub page_url: String,
    /// The download for this computer, if the release has one.
    pub asset: Option<UpdateAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// `1.5.39` / `v1.5.39` → `[1, 5, 39]`. Anything after `-` or `+` is dropped;
/// missing parts count as 0.
fn parse_version(v: &str) -> Option<[u64; 3]> {
    let core = v.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next()?;
    let mut out = [0u64; 3];
    let mut parts = core.split('.');
    for slot in out.iter_mut() {
        match parts.next() {
            Some(p) => *slot = p.parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(out)
}

/// True when `latest` is a higher version than `current`.
fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// How this copy of Cued was installed, as far as it can tell.
fn installed_kind() -> Option<PackageKind> {
    if cfg!(target_os = "windows") {
        // Both installers put Cued in the same place; the NSIS one is what
        // the website offers, and it upgrades either.
        Some(PackageKind::Nsis)
    } else if cfg!(target_os = "macos") {
        Some(PackageKind::Dmg)
    } else if std::env::var_os("APPIMAGE").is_some() {
        Some(PackageKind::AppImage)
    } else if Path::new("/etc/debian_version").exists() {
        Some(PackageKind::Deb)
    } else if Path::new("/etc/redhat-release").exists() || Path::new("/etc/fedora-release").exists()
    {
        Some(PackageKind::Rpm)
    } else {
        // Unknown distribution: the AppImage runs anywhere.
        Some(PackageKind::AppImage)
    }
}

fn kind_of(name: &str) -> Option<PackageKind> {
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("cued") {
        return None;
    }
    let arch_ok = |n: &str| {
        let x86 = n.contains("x86_64") || n.contains("amd64") || n.contains("x64");
        let arm = n.contains("aarch64") || n.contains("arm64");
        match std::env::consts::ARCH {
            "x86_64" => x86 || !arm,
            "aarch64" => arm || n.contains("universal"),
            _ => true,
        }
    };
    if !arch_ok(&lower) {
        return None;
    }
    if lower.ends_with(".appimage") {
        Some(PackageKind::AppImage)
    } else if lower.ends_with(".deb") {
        Some(PackageKind::Deb)
    } else if lower.ends_with(".rpm") {
        Some(PackageKind::Rpm)
    } else if lower.ends_with("-setup.exe") {
        Some(PackageKind::Nsis)
    } else if lower.ends_with(".msi") {
        Some(PackageKind::Msi)
    } else if lower.ends_with(".dmg") {
        Some(PackageKind::Dmg)
    } else {
        None
    }
}

/// `<hex>  <name>` lines → hash for `name`.
fn sha_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut it = line.split_whitespace();
        let hash = it.next()?;
        let file = it.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

fn pick_asset(assets: &[GhAsset], want: PackageKind) -> Option<&GhAsset> {
    assets.iter().find(|a| kind_of(&a.name) == Some(want))
}

fn client() -> Result<reqwest::Client, String> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // rustls 0.23.48 deprecates the *ring* provider only because it has no
        // post-quantum key exchange; it is still supported and secure. The
        // post-quantum one (aws-lc-rs) needs a C/CMake toolchain on every
        // build machine, which isn't worth it for a public update check.
        // Revisit when rustls 0.24 settles the providers.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
    }
    reqwest::Client::builder()
        .user_agent(concat!("Cued/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

/// Ask GitHub for the latest published release.
#[tauri::command]
pub async fn check_latest_release() -> Result<LatestRelease, String> {
    let http = client()?;
    let resp = http
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("couldn't reach GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub answered {}", resp.status()));
    }
    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    if rel.draft || rel.prerelease {
        return Err("GitHub's latest release is not a published release".into());
    }
    let current = env!("CARGO_PKG_VERSION").to_string();
    let version = rel.tag_name.trim_start_matches('v').to_string();
    let newer = is_newer(&version, &current);

    let mut asset = None;
    if newer {
        if let Some(a) = installed_kind().and_then(|k| pick_asset(&rel.assets, k)) {
            let kind = kind_of(&a.name).expect("picked by kind");
            let sha256 = match rel.assets.iter().find(|x| x.name == "SHA256SUMS.txt") {
                Some(s) => match http.get(&s.browser_download_url).send().await {
                    Ok(r) if r.status().is_success() => {
                        r.text().await.ok().and_then(|t| sha_for(&t, &a.name))
                    }
                    _ => None,
                },
                None => None,
            };
            asset = Some(UpdateAsset {
                name: a.name.clone(),
                url: a.browser_download_url.clone(),
                size: a.size,
                kind,
                sha256,
            });
        }
    }
    Ok(LatestRelease {
        version,
        current,
        newer,
        notes: rel.body.filter(|b| !b.trim().is_empty()),
        page_url: rel.html_url,
        asset,
    })
}

fn download_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .download_dir()
        .or_else(|_| app.path().temp_dir())
        .map_err(|e| e.to_string())
}

/// A plain file name this module would have downloaded (no paths).
fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', '\0'])
        && !name.starts_with('.')
        && kind_of(name).is_some()
}

#[derive(Clone, Serialize)]
struct Progress {
    received: u64,
    total: Option<u64>,
}

/// Download a release file to the Downloads folder and check its SHA-256.
/// Emits `update-download-progress` while it runs; returns the saved path.
#[tauri::command]
pub async fn download_update(
    app: AppHandle,
    url: String,
    name: String,
    sha256: Option<String>,
) -> Result<String, String> {
    if !url.starts_with(DOWNLOAD_PREFIX) || url.contains("..") {
        return Err(format!("not a {REPO} release download: {url}"));
    }
    if !safe_file_name(&name) || !url.ends_with(&format!("/{name}")) {
        return Err(format!("unexpected file name: {name}"));
    }
    let expected = sha256
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or(
            "the release has no checksum for this file, so it won't be installed automatically",
        )?;

    let dir = download_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&name);
    let part = dir.join(format!("{name}.part"));

    let mut resp = client()?
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "download failed: GitHub answered {}",
            resp.status()
        ));
    }
    let total = resp.content_length();
    let mut file = std::fs::File::create(&part)
        .map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let mut last_emit = 0u64;
    let result: Result<(), String> = async {
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("download failed: {e}"))?
        {
            file.write_all(&chunk).map_err(|e| e.to_string())?;
            hasher.update(&chunk);
            received += chunk.len() as u64;
            if received - last_emit >= 256 * 1024 || Some(received) == total {
                last_emit = received;
                let _ = app.emit("update-download-progress", Progress { received, total });
            }
        }
        file.flush().map_err(|e| e.to_string())
    }
    .await;
    drop(file);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    let got: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if got != expected {
        let _ = std::fs::remove_file(&part);
        return Err("the download doesn't match the release checksum, so it was deleted".into());
    }
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    log::info!("Update downloaded and verified: {}", dest.display());
    Ok(dest.to_string_lossy().into_owned())
}

/// What `install_update` did, so the UI can say what happens next.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallOutcome {
    /// Cued is restarting (AppImage replaced) or quitting for the installer.
    Restarting,
    /// The system installer was opened; Cued keeps running.
    Opened,
}

/// Install a file returned by `download_update`.
#[tauri::command]
pub fn install_update(app: AppHandle, path: String) -> Result<InstallOutcome, String> {
    let path = PathBuf::from(&path);
    let dir = download_dir(&app)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("not a file")?
        .to_string();
    let same_dir = path
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .zip(dir.canonicalize().ok())
        .is_some_and(|(a, b)| a == b);
    if !same_dir || !safe_file_name(&name) || !path.is_file() {
        return Err("that isn't an update Cued downloaded".into());
    }
    let kind = kind_of(&name).expect("checked by safe_file_name");
    match kind {
        PackageKind::AppImage => {
            let current = std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .ok_or("this copy of Cued isn't running as an AppImage")?;
            replace_appimage(&path, &current)?;
            std::process::Command::new(&current)
                .spawn()
                .map_err(|e| format!("updated, but couldn't restart Cued: {e}"))?;
            app.exit(0);
            Ok(InstallOutcome::Restarting)
        }
        PackageKind::Nsis | PackageKind::Msi => {
            open::that_detached(&path).map_err(|e| format!("couldn't start the installer: {e}"))?;
            app.exit(0);
            Ok(InstallOutcome::Restarting)
        }
        PackageKind::Deb | PackageKind::Rpm | PackageKind::Dmg => {
            open::that_detached(&path).map_err(|e| format!("couldn't open the installer: {e}"))?;
            Ok(InstallOutcome::Opened)
        }
    }
}

/// Copy `new` next to `current`, make it executable and swap it in, so a
/// failure part-way leaves the old AppImage untouched.
fn replace_appimage(new: &Path, current: &Path) -> Result<(), String> {
    let staged = current.with_extension("AppImage.new");
    std::fs::copy(new, &staged)
        .map_err(|e| format!("couldn't write next to {}: {e}", current.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    std::fs::rename(&staged, current).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("couldn't replace {}: {e}", current.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("1.5.40", "1.5.39"));
        assert!(is_newer("v1.10.0", "1.9.99"));
        assert!(is_newer("2.0", "1.99.99"));
        assert!(!is_newer("1.5.39", "1.5.39"));
        assert!(!is_newer("1.5.38", "1.5.39"));
        assert!(!is_newer("1.5.40-beta.1x", "garbage"));
        assert_eq!(parse_version("1.5.39-beta.2"), Some([1, 5, 39]));
        assert_eq!(parse_version("1.2.3.4"), None);
    }

    #[test]
    fn release_files_are_recognised() {
        assert_eq!(
            kind_of("Cued_1.5.39_amd64.AppImage"),
            Some(PackageKind::AppImage)
        );
        assert_eq!(kind_of("Cued_1.5.39_amd64.deb"), Some(PackageKind::Deb));
        assert_eq!(kind_of("Cued-1.5.39-1.x86_64.rpm"), Some(PackageKind::Rpm));
        assert_eq!(
            kind_of("Cued_1.5.39_x64-setup.exe"),
            Some(PackageKind::Nsis)
        );
        assert_eq!(kind_of("Cued_1.5.39_x64_en-US.msi"), Some(PackageKind::Msi));
        assert_eq!(kind_of("SHA256SUMS.txt"), None);
        assert_eq!(kind_of("mpv-55d3feb45c-source.tar.gz"), None);
        assert!(!safe_file_name("../Cued_1.deb"));
        assert!(!safe_file_name(".Cued.deb"));
    }

    #[test]
    fn checksums_are_read_from_sha256sums() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  Cued_1.5.39_amd64.deb\n{}  *Cued_1.5.39_x64-setup.exe\nbad  Cued.rpm\n",
            "B".repeat(64)
        );
        assert_eq!(sha_for(&sums, "Cued_1.5.39_amd64.deb"), Some(h));
        assert_eq!(
            sha_for(&sums, "Cued_1.5.39_x64-setup.exe"),
            Some("b".repeat(64))
        );
        assert_eq!(sha_for(&sums, "Cued.rpm"), None);
        assert_eq!(sha_for(&sums, "missing"), None);
    }

    #[test]
    fn appimage_is_swapped_in_place() {
        let dir = std::env::temp_dir().join(format!("cued-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let current = dir.join("Cued.AppImage");
        let new = dir.join("Cued_9.9.9_amd64.AppImage");
        std::fs::write(&current, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        replace_appimage(&new, &current).unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"new");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&current).unwrap().permissions().mode() & 0o777,
                0o755
            );
        }
        assert!(!dir.join("Cued.AppImage.new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
