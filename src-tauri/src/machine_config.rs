//! Persistence for machine-level configs in `%APPDATA%\Cued\`.
//!
//! These files are intentionally separate from the workspace (`.cued`)
//! because hardware settings are machine-specific — the workspace travels
//! with the show while these stay on the machine.

use std::path::PathBuf;

use crate::{
    engine::timecode_receiver::TcReceiverConfig,
    preferences::{MachineAudioConfig, NetworkInterfaceConfig, OscReceiveConfig},
};

/// Per-OS base directory for machine-level config files.
///
/// Falls back to the current directory only if the platform's expected
/// environment variable is unset — this must never resolve into the source
/// tree (`src-tauri/`), or writes during `tauri dev` retrigger its file
/// watcher and restart the whole app.
pub(crate) fn config_base_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
            .unwrap_or_else(|_| PathBuf::from("."))
    }
    #[cfg(target_os = "linux")]
    {
        std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|_| PathBuf::from("."))
    }
}

/// Write a machine config file atomically (temp file + rename, so a crash
/// mid-write never leaves a truncated config) and, on Unix, readable only by
/// this user — several of these files hold passcodes (OSC, sync, remote).
fn write_private(path: &std::path::Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let res = (|| {
        let mut f = opts.open(&tmp)?;
        f.write_all(contents.as_ref())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Absolute path to the machine audio config file.
fn config_path() -> PathBuf {
    config_base_dir().join("Cued").join("audio.json")
}

/// Load the machine audio config from disk.  Returns [`MachineAudioConfig::default`]
/// on first run or if the file cannot be read/parsed.
pub fn load() -> MachineAudioConfig {
    let path = config_path();
    let mut config: MachineAudioConfig = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // Normalise here, not in the Preferences command: the engine reads this
    // same function at startup, and a backend from another OS would otherwise
    // reach the audio log and the stream builder unchanged.
    config.backend = config.backend.for_this_platform();
    config
}

/// Persist the machine audio config to disk, creating `%APPDATA%\Cued\` if needed.
pub fn save(config: &MachineAudioConfig) -> anyhow::Result<()> {
    let path = config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    write_private(&path, json)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// OSC receive config
// ---------------------------------------------------------------------------

fn osc_config_path() -> PathBuf {
    config_base_dir().join("Cued").join("osc.json")
}

/// Load the OSC receive config from disk.  Returns the default config on first
/// run or when the file cannot be read/parsed.
pub fn load_osc() -> OscReceiveConfig {
    let path = osc_config_path();
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Persist the OSC receive config to disk, creating `%APPDATA%\Cued\` if needed.
pub fn save_osc(config: &OscReceiveConfig) -> anyhow::Result<()> {
    let path = osc_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    write_private(&path, json)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Network interface config
// ---------------------------------------------------------------------------

fn network_config_path() -> PathBuf {
    config_base_dir().join("Cued").join("network.json")
}

/// Load the network interface config from disk.  Returns the default
/// (Automatic — all interfaces) on first run or when the file cannot be
/// read/parsed.
pub fn load_network() -> NetworkInterfaceConfig {
    let path = network_config_path();
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Persist the network interface config to disk.
pub fn save_network(config: &NetworkInterfaceConfig) -> anyhow::Result<()> {
    let path = network_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    write_private(&path, json)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// TC machine config
// ---------------------------------------------------------------------------

/// Persisted TC machine config (receiver enabled/disabled + source/port).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct TcMachineConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub receiver_config: TcReceiverConfig,
}

// ---------------------------------------------------------------------------
// MIDI trigger machine config
// ---------------------------------------------------------------------------

/// Which MIDI input drives per-cue triggers on **this machine**.
///
/// Machine config, not workspace config: the port name belongs to the hardware
/// in front of the operator, so a show file carried to another rig keeps its
/// triggers but picks up that rig's input.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct MidiTriggerMachineConfig {
    #[serde(default)]
    pub enabled: bool,
    /// MIDI input port name. `None` = the first available port.
    #[serde(default)]
    pub port: Option<String>,
    /// Obey MIDI Machine Control Play / Stop / Pause on that port (off by
    /// default: a DAW sending MMC would otherwise drive the show).
    #[serde(default)]
    pub mmc_transport: bool,
    /// MMC device ID (0–126) to obey; messages to 127 ("all") are always
    /// accepted while MMC is on.
    #[serde(default)]
    pub mmc_device_id: u8,
}

impl MidiTriggerMachineConfig {
    /// The MMC device ID to obey, if MMC transport is on.
    pub fn mmc_device(&self) -> Option<u8> {
        self.mmc_transport.then_some(self.mmc_device_id.min(126))
    }
}

fn midi_trigger_config_path() -> std::path::PathBuf {
    config_base_dir().join("Cued").join("midi_triggers.json")
}

pub fn load_midi_trigger_config() -> MidiTriggerMachineConfig {
    std::fs::read_to_string(midi_trigger_config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_midi_trigger_config(config: &MidiTriggerMachineConfig) -> anyhow::Result<()> {
    let path = midi_trigger_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(&path, serde_json::to_string_pretty(config)?)?;
    Ok(())
}

fn tc_config_path() -> std::path::PathBuf {
    config_base_dir().join("Cued").join("timecode.json")
}

pub fn load_tc_config() -> TcMachineConfig {
    let path = tc_config_path();
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_tc_config(config: &TcMachineConfig) -> anyhow::Result<()> {
    let path = tc_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    write_private(&path, json)?;
    Ok(())
}

fn sync_config_path() -> PathBuf {
    config_base_dir().join("Cued").join("sync.json")
}

/// Load the Main/Backup sync settings (default: off).
pub fn load_sync() -> crate::sync::SyncConfig {
    std::fs::read_to_string(sync_config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Persist the Main/Backup sync settings.
pub fn save_sync(config: &crate::sync::SyncConfig) -> anyhow::Result<()> {
    let path = sync_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(&path, serde_json::to_string_pretty(config)?)?;
    Ok(())
}

fn remote_config_path() -> PathBuf {
    config_base_dir().join("Cued").join("remote.json")
}

/// Load the phone/tablet remote settings (default: off).
pub fn load_remote() -> crate::remote::RemoteConfig {
    std::fs::read_to_string(remote_config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Persist the phone/tablet remote settings.
pub fn save_remote(config: &crate::remote::RemoteConfig) -> anyhow::Result<()> {
    let path = remote_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(&path, serde_json::to_string_pretty(config)?)?;
    Ok(())
}

/// Audition output: where right-click → Audition plays (machine-level).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuditionConfig {
    /// Output device id (never the main show output). `None` = not set up.
    #[serde(default)]
    pub device_id: Option<String>,
    /// Extra level for auditions, dB.
    #[serde(default)]
    pub level_db: f64,
}

fn audition_config_path() -> PathBuf {
    config_base_dir().join("Cued").join("audition.json")
}

/// Load the audition output settings.
pub fn load_audition() -> AuditionConfig {
    std::fs::read_to_string(audition_config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Persist the audition output settings.
pub fn save_audition(config: &AuditionConfig) -> anyhow::Result<()> {
    let path = audition_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(&path, serde_json::to_string_pretty(config)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_files_are_written_whole_and_private() {
        let dir = std::env::temp_dir().join(format!("cued-mc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("remote.json");
        std::fs::write(&path, "old").unwrap();
        write_private(&path, "{\"passcode\":\"x\"}").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"passcode\":\"x\"}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "passcode files are private");
        }
        // No temp file left behind.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
