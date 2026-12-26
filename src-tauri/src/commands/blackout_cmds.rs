//! View → Black Out Desktop Backgrounds (QLab's video setting of the same
//! name): a plain black window on every screen except the one Cued's main
//! window is on, so the audience sees black — never a desktop, icons or a
//! notification — wherever no video output is showing.
//!
//! The black windows sit *below* everything (always-on-bottom), so output
//! windows, which are built separately, stay on top of them. They ignore the
//! mouse and never take focus: a stray click on a black screen must not steal
//! the keyboard from the main window, or Space would stop being GO.
//!
//! Runs as an async command, off the main thread, holding no lock: listing
//! monitors and building windows both wait for the main thread on Linux and
//! macOS (see CLAUDE.md, "Never wait for the main thread while holding a
//! lock"), and a synchronous command that builds a window deadlocks on
//! Windows.

use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

/// Window labels start with this, followed by the screen's position.
const PREFIX: &str = "blackout-";

/// Label for the black window on the screen whose top-left corner is (x, y).
fn label_for(x: i32, y: i32) -> String {
    // Labels allow only alphanumerics and `-/:_`, so encode negative
    // coordinates (screens left of / above the primary) with an `m`.
    let enc = |v: i32| {
        if v < 0 {
            format!("m{}", -(v as i64))
        } else {
            v.to_string()
        }
    };
    format!("{PREFIX}{}_{}", enc(x), enc(y))
}

/// Black out every screen but the main window's (`enabled`), or remove the
/// black windows. Returns how many screens are blacked out.
#[tauri::command]
pub async fn set_desktop_blackout(app: tauri::AppHandle, enabled: bool) -> Result<u32, String> {
    let monitors = app.available_monitors().map_err(|e| e.to_string())?;
    // The operator's screen: the front workspace's window.
    let main_monitor = crate::state::workspaces::front_window(&app)
        .ok()
        .and_then(|w| w.current_monitor().ok().flatten())
        .map(|m| *m.position());

    let mut wanted: Vec<(String, PhysicalPosition<i32>, PhysicalSize<u32>)> = Vec::new();
    if enabled {
        for m in &monitors {
            if Some(*m.position()) == main_monitor {
                continue;
            }
            let pos = *m.position();
            wanted.push((label_for(pos.x, pos.y), pos, *m.size()));
        }
    }

    // Remove black windows no longer wanted (turned off, screen unplugged, or
    // the main window moved onto that screen).
    for (label, w) in app.webview_windows() {
        if label.starts_with(PREFIX) && !wanted.iter().any(|(l, _, _)| *l == label) {
            let _ = w.destroy();
        }
    }

    let mut created = 0u32;
    for (label, pos, size) in &wanted {
        let w = match app.get_webview_window(label) {
            Some(w) => w,
            None => {
                created += 1;
                WebviewWindowBuilder::new(&app, label, WebviewUrl::App("blackout.html".into()))
                    .title("Cued Blackout")
                    .decorations(false)
                    .resizable(false)
                    .focused(false)
                    .skip_taskbar(true)
                    .shadow(false)
                    .always_on_bottom(true)
                    .visible(false)
                    .background_color(tauri::window::Color(0, 0, 0, 255))
                    .build()
                    .map_err(|e| e.to_string())?
            }
        };
        let _ = w.set_position(*pos);
        let _ = w.set_size(*size);
        // Show first: on Linux, ignoring the cursor needs the window realised
        // (tao unwraps its GdkWindow), and a window that isn't shown yet has
        // none — the panic kills tao's request loop, after which no window
        // in the app can be shown. Requests run in order, so this is safe.
        let _ = w.show();
        let _ = w.set_ignore_cursor_events(true);
    }

    // Showing a new window can pull focus on some window managers: hand it
    // back. Only for new ones — the frontend re-runs this on focus, and
    // focusing every time would loop.
    if created > 0 {
        if let Ok(main) = crate::state::workspaces::front_window(&app) {
            let _ = main.set_focus();
        }
    }
    Ok(wanted.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::label_for;

    #[test]
    fn labels_are_valid_for_negative_positions() {
        assert_eq!(label_for(1920, 0), "blackout-1920_0");
        assert_eq!(label_for(-1280, -200), "blackout-m1280_m200");
        assert!(label_for(-1, 5)
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-/:_".contains(c)));
    }
}
