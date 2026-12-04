//! Microsoft PowerPoint integration.
//!
//! * **Live control** ([`send`]): the PowerPoint cue tells a running
//!   PowerPoint to go to the next / previous / a given slide, or to start or
//!   end the slide show. Animations and transitions are PowerPoint's own, on
//!   PowerPoint's own fullscreen window.
//! * **Import** ([`import_deck`]): PowerPoint renders every slide — with its
//!   transition out of the previous slide and its animations — to a video,
//!   which becomes a Video cue on Cued's own outputs.
//!
//! Both need PowerPoint installed on the machine: Windows drives it through
//! COM (Windows PowerShell 5.1 ships with Windows 10/11), macOS through
//! AppleScript. Other systems get a clear error.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

/// What a PowerPoint cue does to the running slide show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PptAction {
    /// Next build or slide (like pressing → in PowerPoint).
    #[default]
    Next,
    /// Previous build or slide.
    Previous,
    /// Jump to the slide number in the cue.
    GoToSlide,
    /// First slide.
    First,
    /// Last slide.
    Last,
    /// Start the slide show of the open presentation.
    StartShow,
    /// End the slide show.
    EndShow,
}

impl PptAction {
    /// Short label for the cue list ("Next slide", "Go to slide 4").
    pub fn label(self, slide: u32) -> String {
        match self {
            PptAction::Next => "Next".into(),
            PptAction::Previous => "Previous".into(),
            PptAction::GoToSlide => format!("Go to slide {slide}"),
            PptAction::First => "First slide".into(),
            PptAction::Last => "Last slide".into(),
            PptAction::StartShow => "Start slide show".into(),
            PptAction::EndShow => "End slide show".into(),
        }
    }
}

/// One line of Windows PowerShell that performs `action` on the running
/// PowerPoint (errors go to stderr; the line never throws).
pub fn powershell_line(action: PptAction, slide: u32) -> String {
    let view = "$pp.SlideShowWindows.Item(1).View";
    let op = match action {
        PptAction::Next => format!("{view}.Next()"),
        PptAction::Previous => format!("{view}.Previous()"),
        PptAction::GoToSlide => format!("{view}.GotoSlide({})", slide.max(1)),
        PptAction::First => format!("{view}.First()"),
        PptAction::Last => format!("{view}.Last()"),
        PptAction::StartShow => "[void]$pp.ActivePresentation.SlideShowSettings.Run()".into(),
        PptAction::EndShow => format!("{view}.Exit()"),
    };
    format!(
        "try {{ $pp=[Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application'); {op} }} \
         catch {{ [Console]::Error.WriteLine('PowerPoint: ' + $_.Exception.Message) }}"
    )
}

/// AppleScript for PowerPoint for Mac that performs `action`.
pub fn applescript(action: PptAction, slide: u32) -> String {
    let view = "slide show view of slide show window 1";
    let op = match action {
        PptAction::Next => format!("go to next slide {view}"),
        PptAction::Previous => format!("go to previous slide {view}"),
        PptAction::GoToSlide => format!("go to slide {view} number {}", slide.max(1)),
        PptAction::First => format!("go to first slide {view}"),
        PptAction::Last => format!("go to last slide {view}"),
        PptAction::StartShow => "run slide show slide show settings of active presentation".into(),
        PptAction::EndShow => format!("exit slide show {view}"),
    };
    format!("tell application \"Microsoft PowerPoint\" to {op}")
}

// ---------------------------------------------------------------------------
// Live control
// ---------------------------------------------------------------------------

/// A persistent Windows PowerShell reading commands from stdin: starting
/// PowerShell takes ~0.5 s, far too slow for a GO.
struct PsHost {
    child: Child,
    stdin: ChildStdin,
}

impl PsHost {
    fn spawn() -> Result<Self> {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().context("starting Windows PowerShell")?;
        let stdin = child.stdin.take().context("PowerShell stdin")?;
        if let Some(err) = child.stderr.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    log::warn!("[powerpoint] {line}");
                }
            });
        }
        Ok(Self { child, stdin })
    }
}

fn worker() -> &'static Mutex<Sender<(PptAction, u32)>> {
    static W: OnceLock<Mutex<Sender<(PptAction, u32)>>> = OnceLock::new();
    W.get_or_init(|| {
        let (tx, rx) = channel::<(PptAction, u32)>();
        std::thread::Builder::new()
            .name("cued-powerpoint".into())
            .spawn(move || {
                let mut host: Option<PsHost> = None;
                for (action, slide) in rx {
                    let result = run_live(&mut host, action, slide);
                    if result.is_ok() {
                        crate::health::clear("powerpoint");
                    }
                    if let Err(e) = result {
                        log::warn!("[powerpoint] {}: {e:#}", action.label(slide));
                        crate::health::set(crate::health::HealthAlert::new(
                            "powerpoint",
                            crate::health::HealthLevel::Warning,
                            format!("PowerPoint cue failed: {e}"),
                        ));
                    }
                }
            })
            .ok();
        Mutex::new(tx)
    })
}

fn run_live(host: &mut Option<PsHost>, action: PptAction, slide: u32) -> Result<()> {
    if cfg!(windows) {
        // (Re)start the PowerShell host if it is gone.
        let alive = host
            .as_mut()
            .is_some_and(|h| matches!(h.child.try_wait(), Ok(None)));
        if !alive {
            *host = Some(PsHost::spawn()?);
        }
        let h = host.as_mut().context("PowerShell host")?;
        writeln!(h.stdin, "{}", powershell_line(action, slide)).context("sending to PowerShell")?;
        h.stdin.flush()?;
        Ok(())
    } else if cfg!(target_os = "macos") {
        let out = Command::new("osascript")
            .args(["-e", &applescript(action, slide)])
            .output()
            .context("running osascript")?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    } else {
        bail!("controlling PowerPoint needs Windows or macOS")
    }
}

/// Queue `action` for the running PowerPoint. Returns at once — the work
/// happens on a background thread, so GO never waits on PowerPoint.
pub fn send(action: PptAction, slide: u32) {
    if let Ok(tx) = worker().lock() {
        let _ = tx.send((action, slide));
    }
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

/// Rendering options for [`import_deck`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ImportOptions {
    /// Video height in pixels (width follows the slide size).
    pub height: u32,
    /// Frames per second.
    pub fps: u32,
    /// Seconds between animations that were "on click" in the deck.
    pub click_gap_s: f64,
    /// Seconds the finished slide is held before the video ends.
    pub tail_s: f64,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            height: 1080,
            fps: 30,
            click_gap_s: 1.0,
            tail_s: 0.5,
        }
    }
}

/// One rendered slide.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RenderedSlide {
    /// 1-based slide number.
    pub index: u32,
    /// Slide title, or empty.
    pub title: String,
    /// The rendered video.
    pub file: PathBuf,
}

/// Progress line from the exporter (Windows script / our macOS loop).
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum ExportEvent {
    Start {
        slides: u32,
    },
    Slide {
        index: u32,
        #[allow(dead_code)]
        of: u32,
        #[serde(default)]
        title: String,
        file: PathBuf,
    },
    Done,
}

/// Folder the slide videos go in: next to the deck, "<deck> (Cued slides)".
pub fn output_dir_for(deck: &Path) -> PathBuf {
    let stem = deck
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Slides".into());
    deck.with_file_name(format!("{stem} (Cued slides)"))
}

/// `true` for .ppt / .pptx / .pps / .ppsx / .pptm.
pub fn is_powerpoint_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|e| matches!(e.as_str(), "ppt" | "pptx" | "pptm" | "pps" | "ppsx"))
}

/// Render every slide of `deck` to a video with PowerPoint. `progress(done,
/// total)` is called after each slide. Blocking — run it off the UI thread.
pub fn import_deck(
    deck: &Path,
    opts: ImportOptions,
    mut progress: impl FnMut(u32, u32),
) -> Result<Vec<RenderedSlide>> {
    if !is_powerpoint_file(deck) {
        bail!("not a PowerPoint file: {}", deck.display());
    }
    let out_dir = output_dir_for(deck);
    std::fs::create_dir_all(&out_dir).with_context(|| format!("creating {}", out_dir.display()))?;
    if cfg!(windows) {
        import_windows(deck, &out_dir, opts, &mut progress)
    } else if cfg!(target_os = "macos") {
        import_macos(deck, &out_dir, opts, &mut progress)
    } else {
        bail!(
            "Importing PowerPoint with animations needs Microsoft PowerPoint, which runs on \
             Windows and macOS. On this system, export the slides as images or video from \
             PowerPoint or LibreOffice and add them as cues."
        )
    }
}

fn write_temp_script(name: &str, body: &str) -> Result<PathBuf> {
    // A fresh, unguessable folder: never run a script from a path someone
    // else could have prepared in the shared temp directory.
    let dir = std::env::temp_dir().join(format!(
        "cued-ppt-scripts-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir(&dir)?;
    let p = dir.join(name);
    std::fs::write(&p, body)?;
    Ok(p)
}

/// Parse the exporter's stdout lines into slides, calling `progress`.
fn collect_events(
    lines: impl Iterator<Item = String>,
    progress: &mut impl FnMut(u32, u32),
) -> Result<Vec<RenderedSlide>> {
    let mut total = 0;
    let mut slides = Vec::new();
    let mut done = false;
    for line in lines {
        let Ok(ev) = serde_json::from_str::<ExportEvent>(line.trim()) else {
            continue; // stray output from PowerPoint/PowerShell
        };
        match ev {
            ExportEvent::Start { slides: n } => {
                total = n;
                progress(0, total);
            }
            ExportEvent::Slide {
                index, title, file, ..
            } => {
                slides.push(RenderedSlide { index, title, file });
                progress(slides.len() as u32, total);
            }
            ExportEvent::Done => done = true,
        }
    }
    if !done {
        bail!("PowerPoint stopped before all slides were rendered");
    }
    Ok(slides)
}

fn import_windows(
    deck: &Path,
    out_dir: &Path,
    opts: ImportOptions,
    progress: &mut impl FnMut(u32, u32),
) -> Result<Vec<RenderedSlide>> {
    let script = write_temp_script("export.ps1", include_str!("export.ps1"))?;
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&script)
    .arg("-Src")
    .arg(deck)
    .arg("-OutDir")
    .arg(out_dir)
    .args(["-Height", &opts.height.to_string()])
    .args(["-Fps", &opts.fps.to_string()])
    .args(["-ClickGap", &opts.click_gap_s.to_string()])
    .args(["-Tail", &opts.tail_s.to_string()])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().context("starting Windows PowerShell")?;
    let stdout = child.stdout.take().context("stdout")?;
    let stderr = child.stderr.take().context("stderr")?;
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut BufReader::new(stderr), &mut s);
        s
    });
    let result = collect_events(
        BufReader::new(stdout).lines().map_while(Result::ok),
        progress,
    );
    let status = child.wait()?;
    let err = err_thread.join().unwrap_or_default();
    if !status.success() {
        bail!("{}", first_line_or(&err, "PowerPoint export failed"));
    }
    result
}

fn import_macos(
    deck: &Path,
    out_dir: &Path,
    opts: ImportOptions,
    progress: &mut impl FnMut(u32, u32),
) -> Result<Vec<RenderedSlide>> {
    // Work on a private copy: the export script edits the deck in memory.
    let work = std::env::temp_dir().join(format!("cued-ppt-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&work)?;
    let ext = deck.extension().and_then(|e| e.to_str()).unwrap_or("pptx");
    let copy = work.join(format!("deck.{ext}"));
    std::fs::copy(deck, &copy).context("copying the deck")?;

    let probe = write_temp_script("probe.applescript", include_str!("probe.applescript"))?;
    let export = write_temp_script(
        "export_slide.applescript",
        include_str!("export_slide.applescript"),
    )?;
    let run = |args: &[&std::ffi::OsStr]| -> Result<String> {
        let out = Command::new("osascript")
            .args(args)
            .output()
            .context("running osascript")?;
        if !out.status.success() {
            bail!(
                "{}",
                first_line_or(
                    &String::from_utf8_lossy(&out.stderr),
                    "PowerPoint for Mac failed"
                )
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    };

    let listing = run(&[probe.as_os_str(), copy.as_os_str()])?;
    let titles: Vec<String> = listing
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let total = titles.len() as u32;
    if total == 0 {
        bail!("the presentation has no slides");
    }
    progress(0, total);
    let mut slides = Vec::new();
    for i in 1..=total {
        let file = out_dir.join(format!("slide-{i:03}.mov"));
        let _ = std::fs::remove_file(&file);
        run(&[
            export.as_os_str(),
            copy.as_os_str(),
            std::ffi::OsStr::new(&i.to_string()),
            file.as_os_str(),
            std::ffi::OsStr::new(&opts.click_gap_s.to_string()),
            std::ffi::OsStr::new(&opts.tail_s.to_string()),
        ])?;
        slides.push(RenderedSlide {
            index: i,
            title: titles[(i - 1) as usize].clone(),
            file,
        });
        progress(i, total);
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(slides)
}

fn first_line_or(s: &str, fallback: &str) -> String {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// Cue JSON for an imported deck, ready for the registry: per slide a Group
/// "Slide N — title" holding the slide's Video cue (holds its last frame) and,
/// from slide 2 on, a Stop cue that removes the previous slide's video half a
/// second later — once the new video, which opens on the previous picture,
/// is covering it. Slides therefore never pile up as layers.
pub fn cue_json_for(deck_name: &str, slides: &[RenderedSlide]) -> Vec<serde_json::Value> {
    use serde_json::json;
    let mut out = Vec::new();
    let mut prev_video: Option<uuid::Uuid> = None;
    for s in slides {
        let video_id = uuid::Uuid::new_v4();
        let label = if s.title.is_empty() {
            format!("Slide {}", s.index)
        } else {
            format!("Slide {} — {}", s.index, s.title)
        };
        let mut children = vec![json!({
            "type": "video", "cue_type": "video",
            "id": video_id,
            "name": label,
            "file_path": s.file.to_string_lossy(),
            "hold_last_frame": true,
            "volume_db": 0.0,
        })];
        if let Some(prev) = prev_video {
            children.push(json!({
                "type": "stop", "cue_type": "stop",
                "id": uuid::Uuid::new_v4(),
                "name": format!("Clear slide {}", s.index - 1),
                "pre_wait_ms": 500,
                "target_cue_ids": [prev.to_string()],
                "hard_stop_mode": true,
            }));
        }
        out.push(json!({
            "type": "group", "cue_type": "group",
            "id": uuid::Uuid::new_v4(),
            "name": label,
            "notes": format!("From {deck_name}"),
            "group_mode": "simultaneous",
            "children": children,
        }));
        prev_video = Some(video_id);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_commands_are_one_line_and_name_the_action() {
        for a in [
            PptAction::Next,
            PptAction::Previous,
            PptAction::GoToSlide,
            PptAction::First,
            PptAction::Last,
            PptAction::StartShow,
            PptAction::EndShow,
        ] {
            let ps = powershell_line(a, 4);
            assert!(!ps.contains('\n'), "{a:?} must be a single PowerShell line");
            assert!(ps.starts_with("try {"), "{a:?} must not throw");
            let osa = applescript(a, 4);
            assert!(osa.starts_with("tell application \"Microsoft PowerPoint\""));
        }
        assert!(powershell_line(PptAction::GoToSlide, 4).contains("GotoSlide(4)"));
        assert!(applescript(PptAction::GoToSlide, 4).ends_with("number 4"));
        // Slide 0 is not a slide.
        assert!(powershell_line(PptAction::GoToSlide, 0).contains("GotoSlide(1)"));
    }

    #[test]
    fn recognises_powerpoint_files() {
        assert!(is_powerpoint_file(Path::new("/x/Deck.PPTX")));
        assert!(is_powerpoint_file(Path::new("a.ppt")));
        assert!(is_powerpoint_file(Path::new("a.ppsx")));
        assert!(!is_powerpoint_file(Path::new("a.key")));
        assert!(!is_powerpoint_file(Path::new("pptx")));
    }

    #[test]
    fn output_folder_sits_next_to_the_deck() {
        assert_eq!(
            output_dir_for(Path::new("/shows/Gala.pptx")),
            Path::new("/shows/Gala (Cued slides)")
        );
    }

    #[test]
    fn exporter_events_are_collected_and_stray_lines_ignored() {
        let lines = [
            "WARNING: something from PowerShell",
            r#"{"event":"start","slides":2}"#,
            r#"{"event":"slide","index":1,"of":2,"title":"Welcome","file":"C:\\o\\slide-001.mp4"}"#,
            r#"{"event":"slide","index":2,"of":2,"title":"","file":"C:\\o\\slide-002.mp4"}"#,
            r#"{"event":"done"}"#,
        ];
        let mut seen = Vec::new();
        let slides = collect_events(lines.iter().map(|s| s.to_string()), &mut |d, t| {
            seen.push((d, t))
        })
        .unwrap();
        assert_eq!(slides.len(), 2);
        assert_eq!(slides[0].title, "Welcome");
        assert_eq!(seen, vec![(0, 2), (1, 2), (2, 2)]);
    }

    #[test]
    fn an_interrupted_export_is_an_error() {
        let lines = [r#"{"event":"start","slides":3}"#];
        assert!(collect_events(lines.iter().map(|s| s.to_string()), &mut |_, _| {}).is_err());
    }

    #[test]
    fn imported_cues_hold_each_slide_and_clear_the_previous_one() {
        let slides = vec![
            RenderedSlide {
                index: 1,
                title: "Welcome".into(),
                file: "/o/slide-001.mp4".into(),
            },
            RenderedSlide {
                index: 2,
                title: String::new(),
                file: "/o/slide-002.mp4".into(),
            },
        ];
        let cues = cue_json_for("Gala.pptx", &slides);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0]["name"], "Slide 1 — Welcome");
        assert_eq!(cues[1]["name"], "Slide 2");
        let first = cues[0]["children"].as_array().unwrap();
        assert_eq!(first.len(), 1, "slide 1 has nothing to clear");
        assert_eq!(first[0]["hold_last_frame"], true);
        let second = cues[1]["children"].as_array().unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(second[1]["cue_type"], "stop");
        assert_eq!(second[1]["target_cue_ids"][0], first[0]["id"]);
    }
}
