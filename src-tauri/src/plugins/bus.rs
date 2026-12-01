//! Main-process side of the plug-in helper: starts and supervises it, sends
//! commands, and exposes the wait-free block exchange to the audio thread.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};

use super::helper::{Command as HelperCommand, InsertSpec};
use super::shm::Exchange;

/// A running helper with its exchange.
pub struct PluginBus {
    exchange: Exchange,
    alive: Arc<AtomicBool>,
    stdin: Mutex<ChildStdin>,
    replies: Mutex<Receiver<serde_json::Value>>,
    child: Mutex<Child>,
    path: PathBuf,
}

/// How to start the helper: this executable in helper mode.
pub fn helper_command() -> Result<Command> {
    // Tests run from a test binary; they point this at the app binary.
    if let Some(exe) = std::env::var_os("CUED_HELPER_EXE") {
        return Ok(Command::new(exe));
    }
    let exe = std::env::current_exe()?;
    Ok(Command::new(exe))
}

impl PluginBus {
    /// Start a helper using `program` (normally [`helper_command`]).
    pub fn start(
        mut program: Command,
        channels: usize,
        max_frames: usize,
        sample_rate: u32,
    ) -> Result<Arc<Self>> {
        let path = std::env::temp_dir().join(format!(
            "cued-plugins-{}-{}.shm",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let exchange = Exchange::create(&path, channels, max_frames)?;
        let mut child = program
            .arg("--cued-plugin-host")
            .arg(&path)
            .arg(sample_rate.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not start the plug-in helper")?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow!("helper stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("helper stdout"))?;
        let alive = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        {
            let alive = Arc::clone(&alive);
            std::thread::Builder::new()
                .name("cued-plugin-replies".into())
                .spawn(move || {
                    for line in BufReader::new(stdout).lines() {
                        let Ok(line) = line else { break };
                        if let Ok(v) = serde_json::from_str(&line) {
                            let _ = tx.send(v);
                        }
                    }
                    // stdout closed: the helper exited or crashed.
                    alive.store(false, Ordering::SeqCst);
                })?;
        }
        Ok(Arc::new(Self {
            exchange,
            alive,
            stdin: Mutex::new(stdin),
            replies: Mutex::new(rx),
            child: Mutex::new(child),
            path,
        }))
    }

    /// Whether the helper is running.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Blocks played dry because the helper was late or gone.
    pub fn late_blocks(&self) -> u64 {
        self.exchange.late_blocks()
    }

    /// Audio thread: swap one interleaved block (see [`Exchange::exchange`]).
    pub fn process(&self, buf: &mut [f32], channels: usize) -> bool {
        self.exchange.exchange(buf, channels, self.is_alive())
    }

    fn request(&self, cmd: &HelperCommand) -> Result<serde_json::Value> {
        if !self.is_alive() {
            return Err(anyhow!("the plug-in helper has stopped"));
        }
        let line = serde_json::to_string(cmd)?;
        {
            let mut s = self.stdin.lock().map_err(|_| anyhow!("poisoned"))?;
            writeln!(s, "{line}")?;
            s.flush()?;
        }
        let rx = self.replies.lock().map_err(|_| anyhow!("poisoned"))?;
        let v = rx
            .recv_timeout(Duration::from_secs(20))
            .map_err(|_| anyhow!("the plug-in helper did not answer"))?;
        if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
            return Err(anyhow!(e.to_string()));
        }
        Ok(v)
    }

    /// Load a chain; returns each insert's parameters and load error.
    pub fn set_chain(&self, chain: &[InsertSpec]) -> Result<serde_json::Value> {
        self.request(&HelperCommand::SetChain {
            chain: chain.to_vec(),
        })
    }

    pub fn set_param(&self, slot: usize, id: u32, value: f64) -> Result<()> {
        self.request(&HelperCommand::SetParam { slot, id, value })
            .map(|_| ())
    }

    /// Open insert `slot`'s own editor window (in the helper).
    pub fn open_editor(&self, slot: usize) -> Result<()> {
        self.request(&HelperCommand::OpenEditor { slot })
            .map(|_| ())
    }

    pub fn close_editor(&self, slot: usize) -> Result<()> {
        self.request(&HelperCommand::CloseEditor { slot })
            .map(|_| ())
    }

    pub fn set_bypass(&self, slot: usize, on: bool) -> Result<()> {
        self.request(&HelperCommand::Bypass { slot, on })
            .map(|_| ())
    }
}

impl PluginBus {
    /// Kill the helper abruptly, as a crashing plug-in would (tests).
    #[doc(hidden)]
    pub fn kill_helper(&self) {
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for PluginBus {
    fn drop(&mut self) {
        if let Ok(mut s) = self.stdin.lock() {
            let _ = writeln!(s, "{}", serde_json::json!({ "cmd": "quit" }));
        }
        if let Ok(mut c) = self.child.lock() {
            std::thread::sleep(Duration::from_millis(50));
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Scan plug-in files, each in its own short-lived helper (a crash skips
/// that file). Returns the plug-ins found and per-file problems.
pub fn scan(files: &[PathBuf]) -> (Vec<super::clap::PluginInfo>, Vec<(PathBuf, String)>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for f in files {
        let out = helper_command().and_then(|mut c| {
            c.arg("--cued-plugin-scan")
                .arg(f)
                .stderr(Stdio::null())
                .output()
                .context("scan helper")
        });
        match out {
            Ok(o) if o.status.success() => {
                match serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                    Ok(v) => {
                        if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
                            problems.push((f.clone(), e.to_string()));
                        } else if let Ok(list) = serde_json::from_value::<
                            Vec<super::clap::PluginInfo>,
                        >(v["plugins"].clone())
                        {
                            found.extend(list);
                        }
                    }
                    Err(_) => problems.push((f.clone(), "unreadable scan output".into())),
                }
            }
            Ok(_) => problems.push((f.clone(), "crashed while loading".into())),
            Err(e) => problems.push((f.clone(), e.to_string())),
        }
    }
    (found, problems)
}
