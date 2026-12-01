//! The plug-in helper process: `cued --cued-plugin-host <exchange> <rate>`.
//!
//! Plug-ins load here, never in the show process. The main process talks to
//! the helper with JSON lines on stdin/stdout (load chain, set parameter,
//! bypass) and swaps audio through the shared-memory [`Exchange`]. If a
//! plug-in crashes, only this process dies; the show plays on dry.
//!
//! `cued --cued-plugin-scan <file>` lists one plug-in file and exits, so a
//! plug-in that crashes while being scanned can't take down the scan either.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::clap::{ClapInstance, ClapLibrary, ParamInfo};
use super::shm::Exchange;
use super::vst3::{Vst3Instance, Vst3Library};

/// One insert in a chain (persisted with the show).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InsertSpec {
    /// The `.clap` file or bundle.
    pub path: PathBuf,
    /// CLAP plug-in id inside it.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Parameter values by parameter id.
    #[serde(default)]
    pub params: std::collections::BTreeMap<u32, f64>,
    #[serde(default)]
    pub bypass: bool,
}

/// Commands from the main process.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    SetChain { chain: Vec<InsertSpec> },
    SetParam { slot: usize, id: u32, value: f64 },
    Bypass { slot: usize, on: bool },
    Quit,
}

/// A loaded effect of either format.
enum Effect {
    Clap(ClapInstance),
    Vst3(Vst3Instance),
}

impl Effect {
    fn params(&self) -> Vec<ParamInfo> {
        match self {
            Effect::Clap(i) => i.params(),
            Effect::Vst3(i) => i.params(),
        }
    }
    fn set_param(&mut self, id: u32, v: f64) {
        match self {
            Effect::Clap(i) => i.set_param(id, v),
            Effect::Vst3(i) => i.set_param(id, v),
        }
    }
    fn process(
        &mut self,
        input: &mut [&mut [f32]],
        output: &mut [&mut [f32]],
        frames: usize,
    ) -> bool {
        match self {
            Effect::Clap(i) => i.process(input, output, frames),
            Effect::Vst3(i) => i.process(input, output, frames),
        }
    }
}

/// Loaded libraries, reused across chain reloads.
#[derive(Default)]
struct Libraries {
    clap: Vec<(PathBuf, Arc<ClapLibrary>)>,
    vst3: Vec<(PathBuf, Arc<Vst3Library>)>,
}

impl Libraries {
    fn instantiate(&mut self, spec: &InsertSpec, rate: f64, max: u32) -> anyhow::Result<Effect> {
        if super::is_vst3(&spec.path) {
            let lib = match self.vst3.iter().find(|(p, _)| *p == spec.path) {
                Some((_, l)) => Arc::clone(l),
                None => {
                    let l = Vst3Library::open(&spec.path)?;
                    self.vst3.push((spec.path.clone(), Arc::clone(&l)));
                    l
                }
            };
            Ok(Effect::Vst3(Vst3Instance::new(
                &lib, &spec.id, rate, max, 2,
            )?))
        } else {
            let lib = match self.clap.iter().find(|(p, _)| *p == spec.path) {
                Some((_, l)) => Arc::clone(l),
                None => {
                    let l = ClapLibrary::open(&spec.path)?;
                    self.clap.push((spec.path.clone(), Arc::clone(&l)));
                    l
                }
            };
            Ok(Effect::Clap(ClapInstance::new(
                &lib, &spec.id, rate, max, 2,
            )?))
        }
    }
}

struct Slot {
    inst: Effect,
    bypass: bool,
}

/// Entry point for the helper modes; returns the process exit code, or
/// `None` when `args` isn't a helper invocation.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("--cued-plugin-scan") => Some(scan_one(Path::new(args.get(2)?))),
        Some("--cued-plugin-host") => {
            let exchange = PathBuf::from(args.get(2)?);
            let rate: f64 = args.get(3)?.parse().ok()?;
            Some(host(&exchange, rate))
        }
        _ => None,
    }
}

fn scan_one(path: &Path) -> i32 {
    let listed = if super::is_vst3(path) {
        Vst3Library::open(path).map(|l| l.plugins())
    } else {
        ClapLibrary::open(path).map(|l| l.plugins())
    };
    let out = match listed {
        Ok(plugins) => json!({ "plugins": plugins }),
        Err(e) => json!({ "error": e.to_string() }),
    };
    println!("{out}");
    0
}

/// Planar scratch for the chain (stereo: inserts run on channels 1–2).
struct Scratch {
    a: [Vec<f32>; 2],
    b: [Vec<f32>; 2],
}

fn host(exchange: &Path, rate: f64) -> i32 {
    let ex = match Exchange::open(exchange) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("plug-in host: {e}");
            return 2;
        }
    };
    let max = ex.max_frames();
    let chain: Arc<Mutex<Vec<Slot>>> = Arc::default();

    // Control: stdin JSON lines → replies on stdout.
    {
        let chain = Arc::clone(&chain);
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut out = std::io::stdout();
            let mut libs = Libraries::default();
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                let reply = match serde_json::from_str::<Command>(&line) {
                    Ok(Command::Quit) => std::process::exit(0),
                    Ok(Command::SetChain { chain: specs }) => {
                        let mut built = Vec::new();
                        let mut params: Vec<Vec<ParamInfo>> = Vec::new();
                        let mut errors: Vec<Option<String>> = Vec::new();
                        for s in &specs {
                            match libs.instantiate(s, rate, max as u32) {
                                Ok(mut inst) => {
                                    for (id, v) in &s.params {
                                        inst.set_param(*id, *v);
                                    }
                                    let mut p = inst.params();
                                    for pi in &mut p {
                                        if let Some(v) = s.params.get(&pi.id) {
                                            pi.value = *v;
                                        }
                                    }
                                    params.push(p);
                                    errors.push(None);
                                    built.push(Slot {
                                        inst,
                                        bypass: s.bypass,
                                    });
                                }
                                Err(e) => {
                                    params.push(vec![]);
                                    errors.push(Some(e.to_string()));
                                }
                            }
                        }
                        if let Ok(mut c) = chain.lock() {
                            *c = built;
                        }
                        json!({ "ok": true, "params": params, "errors": errors })
                    }
                    Ok(Command::SetParam { slot, id, value }) => {
                        if let Ok(mut c) = chain.lock() {
                            if let Some(s) = c.get_mut(slot) {
                                s.inst.set_param(id, value);
                            }
                        }
                        json!({ "ok": true })
                    }
                    Ok(Command::Bypass { slot, on }) => {
                        if let Ok(mut c) = chain.lock() {
                            if let Some(s) = c.get_mut(slot) {
                                s.bypass = on;
                            }
                        }
                        json!({ "ok": true })
                    }
                    Err(e) => json!({ "error": e.to_string() }),
                };
                let _ = writeln!(out, "{reply}");
                let _ = out.flush();
            }
            // Main process went away: leave.
            std::process::exit(0);
        });
    }

    // Audio: serve blocks as they arrive.
    let mut scratch = Scratch {
        a: [vec![0.0; max], vec![0.0; max]],
        b: [vec![0.0; max], vec![0.0; max]],
    };
    let channels = ex.channels();
    let mut idle_spins = 0u32;
    loop {
        let served = ex.serve(&mut |input: &[f32], output: &mut [f32], frames: usize| {
            output.copy_from_slice(input);
            if channels < 2 {
                return;
            }
            let Ok(mut c) = chain.try_lock() else { return };
            if c.iter().all(|s| s.bypass) {
                return;
            }
            for f in 0..frames {
                scratch.a[0][f] = input[f * channels];
                scratch.a[1][f] = input[f * channels + 1];
            }
            for slot in c.iter_mut().filter(|s| !s.bypass) {
                let [a0, a1] = &mut scratch.a;
                let [b0, b1] = &mut scratch.b;
                if slot.inst.process(
                    &mut [&mut a0[..frames], &mut a1[..frames]],
                    &mut [&mut b0[..frames], &mut b1[..frames]],
                    frames,
                ) {
                    std::mem::swap(&mut scratch.a, &mut scratch.b);
                }
            }
            for f in 0..frames {
                output[f * channels] = scratch.a[0][f];
                output[f * channels + 1] = scratch.a[1][f];
            }
        });
        if served {
            idle_spins = 0;
        } else {
            idle_spins = idle_spins.saturating_add(1);
            if idle_spins < 200 {
                std::hint::spin_loop();
            } else {
                std::thread::sleep(Duration::from_micros(250));
            }
        }
    }
}
