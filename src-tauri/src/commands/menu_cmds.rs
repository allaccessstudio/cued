//! The native menu bar: the macOS menu bar at the top of the screen, and the
//! window's own menu bar on Windows and Linux.
//!
//! The frontend owns what is in the menus (it knows the cue types, the
//! recent files and the state of each toggle) and sends a description with
//! `menu_install`; this module builds the native menus from it and reports
//! every click back as a `menu-action` event carrying the item's id. Ticks
//! and enabled states change in place with `menu_update`, so an open menu is
//! never rebuilt under the pointer.
//!
//! Items carry no keyboard accelerators, except where nothing else handles the
//! keys (Quit's ⌘Q): every other shortcut is handled by the frontend's
//! keyboard handling, and a native accelerator for the same keys would fire
//! the action a second time.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Deserialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Runtime, State};

/// One entry of a menu, as the frontend describes it.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MenuEntry {
    /// A command.
    Item {
        id: String,
        label: String,
        #[serde(default = "yes")]
        enabled: bool,
        /// Only for keys nothing else handles (Quit's ⌘Q): see the module docs.
        #[serde(default)]
        accelerator: Option<String>,
    },
    /// A toggle with a tick.
    Check {
        id: String,
        label: String,
        checked: bool,
        #[serde(default = "yes")]
        enabled: bool,
    },
    /// A line between groups.
    Separator,
    /// A nested menu.
    Submenu {
        label: String,
        items: Vec<MenuEntry>,
    },
    /// A standard OS item: about, services, hide, hide_others, show_all,
    /// minimize, maximize, fullscreen, close_window, bring_all_to_front, and
    /// the text-editing undo, redo, cut, copy, paste, select_all.
    Predefined { name: String },
}

fn yes() -> bool {
    true
}

/// A top-level menu ("File", "Edit", …). On macOS the first one is the
/// application menu, titled with the app's name whatever `label` says.
#[derive(Debug, Deserialize)]
pub struct TopMenu {
    pub label: String,
    pub items: Vec<MenuEntry>,
}

/// Items that can change after the menu is built, by id.
#[derive(Default)]
pub struct MenuRegistry(Mutex<HashMap<String, HashMap<String, MenuItemKind<tauri::Wry>>>>);

/// Separates the window label from the item id in a native menu item's id:
/// each workspace window installs its own items (Windows / Linux: its own
/// menu bar; macOS: the shared bar while it is in front), and a click must
/// reach that window only.
const ID_SEP: &str = "::";

/// Native id of item `id` in window `label`'s menu.
fn native_id(label: &str, id: &str) -> String {
    format!("{label}{ID_SEP}{id}")
}

fn predefined<R: Runtime>(
    app: &AppHandle<R>,
    name: &str,
) -> tauri::Result<Option<PredefinedMenuItem<R>>> {
    Ok(Some(match name {
        "about" => PredefinedMenuItem::about(app, None, None)?,
        "services" => PredefinedMenuItem::services(app, None)?,
        "hide" => PredefinedMenuItem::hide(app, None)?,
        "hide_others" => PredefinedMenuItem::hide_others(app, None)?,
        "show_all" => PredefinedMenuItem::show_all(app, None)?,
        "minimize" => PredefinedMenuItem::minimize(app, None)?,
        "maximize" => PredefinedMenuItem::maximize(app, None)?,
        "fullscreen" => PredefinedMenuItem::fullscreen(app, None)?,
        "close_window" => PredefinedMenuItem::close_window(app, None)?,
        "bring_all_to_front" => PredefinedMenuItem::bring_all_to_front(app, None)?,
        // Text editing in fields (macOS routes these to the focused field).
        "undo" => PredefinedMenuItem::undo(app, None)?,
        "redo" => PredefinedMenuItem::redo(app, None)?,
        "cut" => PredefinedMenuItem::cut(app, None)?,
        "copy" => PredefinedMenuItem::copy(app, None)?,
        "paste" => PredefinedMenuItem::paste(app, None)?,
        "select_all" => PredefinedMenuItem::select_all(app, None)?,
        _ => return Ok(None),
    }))
}

fn build_entries(
    app: &AppHandle,
    win: &str,
    entries: &[MenuEntry],
    registry: &mut HashMap<String, MenuItemKind<tauri::Wry>>,
) -> tauri::Result<Vec<MenuItemKind<tauri::Wry>>> {
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        match e {
            MenuEntry::Item {
                id,
                label,
                enabled,
                accelerator,
            } => {
                let item = MenuItem::with_id(
                    app,
                    native_id(win, id),
                    label,
                    *enabled,
                    accelerator.as_deref(),
                )?;
                let kind = MenuItemKind::MenuItem(item);
                registry.insert(id.clone(), kind.clone());
                out.push(kind);
            }
            MenuEntry::Check {
                id,
                label,
                checked,
                enabled,
            } => {
                let item = CheckMenuItem::with_id(
                    app,
                    native_id(win, id),
                    label,
                    *enabled,
                    *checked,
                    None::<&str>,
                )?;
                let kind = MenuItemKind::Check(item);
                registry.insert(id.clone(), kind.clone());
                out.push(kind);
            }
            MenuEntry::Separator => {
                out.push(MenuItemKind::Predefined(PredefinedMenuItem::separator(
                    app,
                )?));
            }
            MenuEntry::Submenu { label, items } => {
                let sub = Submenu::new(app, label, true)?;
                for child in build_entries(app, win, items, registry)? {
                    sub.append(&child)?;
                }
                out.push(MenuItemKind::Submenu(sub));
            }
            MenuEntry::Predefined { name } => {
                if let Some(p) = predefined(app, name)? {
                    out.push(MenuItemKind::Predefined(p));
                }
            }
        }
    }
    Ok(out)
}

/// Build the menu bar from `menus` and put it in place: the application
/// menu bar on macOS (the calling window installs it while it is in front),
/// the calling workspace window's own menu bar elsewhere.
#[tauri::command]
pub fn menu_install(
    menus: Vec<TopMenu>,
    app: AppHandle,
    registry: State<'_, MenuRegistry>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let win = window.label().to_string();
    let mut ids = HashMap::new();
    let bar = Menu::new(&app).map_err(|e| e.to_string())?;
    for top in &menus {
        let sub = Submenu::new(&app, &top.label, true).map_err(|e| e.to_string())?;
        for item in build_entries(&app, &win, &top.items, &mut ids).map_err(|e| e.to_string())? {
            sub.append(&item).map_err(|e| e.to_string())?;
        }
        bar.append(&sub).map_err(|e| e.to_string())?;
    }
    registry
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .insert(win.clone(), ids);

    #[cfg(target_os = "macos")]
    {
        app.set_menu(bar).map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Only workspace windows get a menu bar (not Preferences, the Mixer…).
        if crate::state::workspaces::is_workspace_window(&win) {
            window.set_menu(bar).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// One change to an item already in the menu.
#[derive(Debug, Deserialize)]
pub struct MenuChange {
    pub id: String,
    #[serde(default)]
    pub checked: Option<bool>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub label: Option<String>,
}

/// Tick, enable or relabel items in place. Unknown ids are ignored.
#[tauri::command]
pub fn menu_update(
    changes: Vec<MenuChange>,
    registry: State<'_, MenuRegistry>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    // Clone the handles out so no lock is held while the menu (main thread)
    // is touched.
    let items: Vec<(MenuChange, MenuItemKind<tauri::Wry>)> = {
        let all = registry.0.lock().map_err(|e| e.to_string())?;
        let Some(reg) = all.get(window.label()) else {
            return Ok(());
        };
        changes
            .into_iter()
            .filter_map(|c| reg.get(&c.id).cloned().map(|k| (c, k)))
            .collect()
    };
    for (c, kind) in items {
        match kind {
            MenuItemKind::MenuItem(i) => {
                if let Some(e) = c.enabled {
                    let _ = i.set_enabled(e);
                }
                if let Some(l) = &c.label {
                    let _ = i.set_text(l);
                }
            }
            MenuItemKind::Check(i) => {
                if let Some(v) = c.checked {
                    let _ = i.set_checked(v);
                }
                if let Some(e) = c.enabled {
                    let _ = i.set_enabled(e);
                }
                if let Some(l) = &c.label {
                    let _ = i.set_text(l);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Forward a native menu click to the window whose menu it is.
pub fn on_menu_event(app: &AppHandle, id: &str) {
    if let Some((label, item)) = id.split_once(ID_SEP) {
        crate::state::workspaces::emit_to_label(app, label, "menu-action", item.to_string());
    } else {
        // Not one of ours (predefined items act natively).
        let _ = app.emit("menu-action", id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_ids_carry_their_window() {
        let id = native_id("workspace-2", "file.save");
        assert_eq!(id.split_once(ID_SEP), Some(("workspace-2", "file.save")));
    }

    #[test]
    fn menu_descriptions_parse() {
        let json = serde_json::json!([
            { "label": "File", "items": [
                { "kind": "item", "id": "file.new", "label": "New Workspace" },
                { "kind": "separator" },
                { "kind": "submenu", "label": "Open Recent", "items": [
                    { "kind": "item", "id": "recent.0", "label": "show.cued", "enabled": false }
                ]},
                { "kind": "check", "id": "view.show", "label": "Show Mode", "checked": true },
                { "kind": "predefined", "name": "minimize" }
            ]}
        ]);
        let menus: Vec<TopMenu> = serde_json::from_value(json).unwrap();
        assert_eq!(menus[0].items.len(), 5);
        assert!(matches!(
            &menus[0].items[0],
            MenuEntry::Item { enabled: true, .. }
        ));
        assert!(matches!(
            &menus[0].items[3],
            MenuEntry::Check { checked: true, .. }
        ));
        match &menus[0].items[2] {
            MenuEntry::Submenu { items, .. } => {
                assert!(matches!(&items[0], MenuEntry::Item { enabled: false, .. }))
            }
            other => panic!("expected a submenu, got {other:?}"),
        }
    }
}
