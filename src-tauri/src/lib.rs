//! Cued library root.  All modules are declared here and re-exported as needed.

pub mod bundled_fonts;
pub mod commands;
pub mod cue;
pub mod engine;
pub mod health;
pub mod logger;
pub mod machine_config;
pub mod net_guard;
pub mod plugins;
pub mod powerpoint;
pub mod preferences;
pub mod qlab_import;
pub mod recovery;
pub mod remote;
pub mod show;
pub mod state;
pub mod sync;

use crate::engine::osc_query::set_osc_selection;
use commands::always_audition_cmds::{get_always_audition, set_always_audition};
use commands::blackout_cmds::set_desktop_blackout;
use commands::link_cmds::open_external_url;
use commands::live_fade_cmds::live_fade_preview;
use commands::menu_cmds::{menu_install, menu_update};
use commands::meter_cmds::cue_meters;
use commands::override_cmds::{get_overrides, set_override};
use commands::update_cmds::{check_latest_release, download_update, install_update};
use commands::workspace_window_cmds::{
    close_all_workspace_windows, focus_workspace_window, list_open_workspaces,
    new_workspace_window, open_workspace_in_new_window, take_window_open_request,
};
use std::sync::Arc;

use commands::device_cmds::{object_audio_matrix, object_audio_plan, set_output_patch_speakers};
use commands::output_cmds::{set_output_shared, set_share_ndi, video_share_status};
use commands::plugin_cmds::{
    get_inserts, open_insert_editor, restart_plugins, scan_plugins, set_insert_bypass,
    set_insert_param, set_inserts,
};
use commands::remote_cmds::{get_remote_config, get_remote_status, remote_urls, set_remote_config};
use commands::{
    batch_edit_cmds::{add_targeting_cue, update_cues},
    cue_cmds::{
        add_cue, add_cue_to_group, audition_cue, clear_cue_numbers, clear_cue_template,
        clear_selected_cue_numbers, cue_translation, duplicate_cue, duplicate_cues, get_all_cues,
        get_audition_config, get_cue, get_media_thumbnail, get_normalize_db,
        get_output_window_visible, get_playhead, get_video_filmstrip, get_video_filmstrip_range,
        get_waveform_peaks, group_cues, identify_output_screen, list_camera_devices,
        list_cue_templates, list_ndi_sources, list_video_screens, move_cue, move_cues,
        move_to_top_level, preview_cue, remove_cue, remove_cue_from_group, remove_cues,
        renumber_cues, renumber_selected_cues, set_audio_file, set_audition_config,
        set_cue_template_from, set_group_mode, set_image_file, set_live_crosspoint, set_live_level,
        set_live_opacity, set_live_output_trim, set_live_rate, set_live_scale, set_midi_file,
        set_playhead, set_playlist_loop, set_video_file, stop_preview, toggle_output_window,
        ungroup, update_cue, workspace_hook_cue,
    },
    cue_list_cmds::{
        add_cue_list, get_cue_lists, remove_cue_list, rename_cue_list, set_active_cue_list,
        set_cue_list_mode,
    },
    device_cmds::{
        get_output_patches, list_input_devices, list_output_devices, open_mixer_window,
        refresh_devices, remove_output_patch, set_default_output_patch, set_output_patch,
        set_output_patch_gain, set_output_patch_mix,
    },
    health_cmds::{get_health_alerts, restore_audio_device},
    input_cmds::{add_input_patch, list_input_patches, remove_input_patch, update_input_patch},
    light_cmds::{
        add_fixture, add_fixture_group, capture_live_targets, dmx_clear_fixtures, dmx_get_blackout,
        dmx_get_outputs, dmx_get_snapshot, dmx_set_blackout, dmx_set_channel,
        dmx_set_fixture_param, dmx_set_outputs, dmx_test_fixture, get_fixture_conflicts,
        import_fixture_file, list_builtin_fixture_types, list_fixture_groups, list_fixtures,
        remove_fixture, remove_fixture_group, update_fixture, update_fixture_group,
    },
    log_cmds::{clear_logs, get_recent_logs, open_logs_folder},
    midi_cmds::{
        clear_midi_learn, get_cue_beat_settings, get_cue_hotkey, get_cue_level_trigger,
        get_cue_midi_trigger, get_cue_wallclock_trigger, get_midi_trigger_config,
        learn_midi_trigger, level_trigger_input_unavailable, list_flagged_cues,
        list_hotkey_triggers, list_midi_input_ports, list_midi_output_ports,
        send_midi_message_test, send_midi_test, set_cue_hotkey, set_cue_level_trigger,
        set_cue_list_tempo, set_cue_midi_trigger, set_cue_quantize, set_cue_wallclock_trigger,
        set_cues_flagged, set_midi_trigger_config,
    },
    network_cmds::{get_network_config, list_network_interfaces, set_network_config},
    osc_cmds::{
        add_osc_patch, get_osc_config, get_osc_port_status, list_osc_patches, remove_osc_patch,
        retry_osc_port, send_osc_test, set_osc_config, update_osc_patch,
    },
    output_cmds::{
        add_video_output, delete_video_output, list_video_outputs, rename_video_output,
        set_video_output_screen,
    },
    powerpoint_cmds::{import_powerpoint, powerpoint_supported},
    preferences_cmds::{
        clear_test_pattern, get_asio_output_pairs, get_available_backends,
        get_machine_audio_config, get_output_screen, get_output_transform, get_preferences,
        list_audio_devices, list_system_fonts, open_preferences_window, preview_output_timer,
        set_output_screen, set_output_transform, show_test_pattern, test_audio_device,
        update_audio_preferences, update_display_preferences, update_general_preferences,
        update_machine_audio_config,
    },
    preflight_cmds::{check_workspace, relink_media},
    recovery_cmds::{check_recovery, discard_recovery, restore_recovery},
    reveal_cmds::reveal_in_file_manager,
    show_log_cmds::{clear_show_log, get_show_log, save_show_log},
    sync_cmds::{
        collab_select, get_sync_config, get_sync_status, set_sync_config, sync_follow_again,
        sync_take_control,
    },
    timecode_cmds::{
        get_cue_tc_trigger, get_cuelist_tc_config, get_tc_config, get_tc_position,
        list_tc_midi_input_ports, set_cue_tc_trigger, set_cuelist_tc_config, set_tc_config,
    },
    transport_cmds::{
        go, go_cue, hard_stop_all, hard_stop_cue, load_cue_to_time, pause_cue, resume_cue,
        seek_cue, set_master_volume, start_cue, start_sequence_recording, stop_all, stop_cue,
        stop_sequence_recording,
    },
    undo_cmds::{can_redo, can_undo, copy_cue, paste_cue, redo, undo},
    workspace_cmds::{
        allow_script_cues, collect_and_save_workspace, disarm_script_cues, get_workspace_info,
        import_qlab_workspace, list_armed_script_cues, load_workspace, new_workspace,
        save_workspace,
    },
};
use engine::{AudioEngine, DmxEngine, OscServer, OutputEngine};
use state::AppState;
use tauri::Manager;

/// Build and run the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Custom logger: stderr + rotating file in the config dir + in-memory ring
    // buffer for the in-app log viewer.  RUST_LOG=debug/trace still bumps the level.
    crate::logger::init();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init());
    // Microsoft Store builds (`--features store`) are updated by the Store,
    // which forbids self-updating apps: the updater is compiled out there.
    #[cfg(not(feature = "store"))]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    builder
        .on_window_event(|window, event| {
            let label = window.label();
            if !crate::state::workspaces::is_workspace_window(label) {
                return;
            }
            match event {
                // The front workspace is the one focused last: OSC, MIDI,
                // timecode, the phone remote and the macOS menu bar act on it.
                tauri::WindowEvent::Focused(true) => {
                    if let Some(state) = window.app_handle().try_state::<AppState>() {
                        state.workspaces.focused(label);
                    }
                    crate::state::workspaces::announce(window.app_handle());
                }
                tauri::WindowEvent::Destroyed => {
                    let app = window.app_handle();
                    let Some(state) = app.try_state::<AppState>() else {
                        std::process::exit(0);
                    };
                    match state.workspaces.close(label) {
                        // Another workspace is still open: stop this one's
                        // cues (they would otherwise play on with no window)
                        // and drop its crash-recovery snapshot — closing was
                        // deliberate, whatever the save / discard choice.
                        Some(slot) => {
                            crate::commands::workspace_window_cmds::stop_everything(&state, &slot);
                            crate::recovery::delete_n(slot.number);
                            // Its DMX universes go with it (video outputs
                            // follow on the event loop's next tick).
                            crate::commands::workspace_window_cmds::sync_dmx_outputs(&state);
                            log::info!("[workspaces] closed workspace {}", slot.number);
                            crate::state::workspaces::announce(app);
                        }
                        // The last workspace window: quit. The output-window
                        // thread and the audio / event-loop threads would keep
                        // the process alive indefinitely, so force-exit and let
                        // the OS clean up. Deliberate close: no recovery offer.
                        None => {
                            crate::recovery::delete_all();
                            std::process::exit(0);
                        }
                    }
                }
                _ => {}
            }
        })
        .on_menu_event(|app, event| {
            crate::commands::menu_cmds::on_menu_event(app, event.id().as_ref());
        })
        .manage(crate::commands::menu_cmds::MenuRegistry::default())
        .setup(|app| {
            crate::engine::net_log::install(app.handle().clone());
            // The menus live in the system menu bar. On macOS that is the bar at
            // the top of the screen (the window keeps its own title strip); on
            // Windows and Linux it sits in the window frame, so the main window
            // gets the standard OS frame there.
            #[cfg(not(target_os = "macos"))]
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.set_decorations(true);
            }
            // ----------------------------------------------------------------
            // Initialise engines and managed state.
            // OutputEngine creates the persistent Win32 window + libmpv context
            // at startup (window is shown immediately — no first-GO freeze).
            // ----------------------------------------------------------------
            crate::bundled_fonts::ensure_installed();
            // Leftover PCM cache files (long-audio disk cache) from an abnormal exit.
            std::thread::spawn(crate::engine::sample_store::sweep_stale_cache);
            let machine_config = crate::machine_config::load();
            // Inject the machine's buffer size into the workspace AudioPreferences
            // so CueContext can pass it to ensure_input_feed for Mic Cues.
            {
                // AppState is not yet created; we stash it into a global so the
                // .setup() callback can read it.  Simpler: just store it and apply
                // it after app.manage() below.
            }
            let startup_buffer_size = machine_config.buffer_size;

            // Neither engine failing is fatal.  A `setup()` that returns Err
            // tears the process down after the window is already on screen —
            // the app "flashes and disappears" with the reason going only to
            // stderr, which nobody sees when launching from a desktop icon or
            // an AppImage.  Both engines degrade instead, and the reason lands
            // in the health banner where the operator can act on it.
            let audio_engine = match AudioEngine::new(&machine_config) {
                Ok(engine) => engine,
                Err(e) => {
                    log::error!("[startup] no audio output device ({e}) — running silent");
                    AudioEngine::new_silent(&machine_config)
                }
            };
            let output_engine =
                match OutputEngine::new(Arc::clone(&audio_engine), app.handle().clone()) {
                    Ok(engine) => engine,
                    Err(e) => {
                        log::error!("[startup] video output unavailable ({e}) — running headless");
                        // The banner is one line: it carries the fix, not the
                        // diagnosis — the full error (searched paths, GL/window
                        // failure) is in the log the operator can open.
                        crate::health::set(crate::health::HealthAlert::new(
                            "video-output",
                            crate::health::HealthLevel::Error,
                            format!("Video output unavailable — {}", install_libmpv_hint()),
                        ));
                        OutputEngine::new_headless(
                            Arc::clone(&audio_engine),
                            app.handle().clone(),
                        )
                    }
                };

            // Pin all network traffic to the configured interface (must run
            // before the OSC server and any DMX sink binds a socket).
            crate::engine::net_interface::apply(&crate::machine_config::load_network());

            let osc_config = crate::machine_config::load_osc();
            crate::engine::osc_feedback::apply(
                osc_config.feedback_enabled,
                osc_config.feedback_host.clone(),
                osc_config.feedback_port,
                osc_config.feedback_progress_hz,
            );
            crate::engine::osc_feedback::set_workspace(&osc_config.feedback_workspace);
            let app_handle_osc = app.handle().clone();
            let osc_server = Arc::new(OscServer::start(osc_config, app_handle_osc));

            // DMX lighting engine — owns its own ~40Hz output thread.
            let dmx_engine = Arc::new(DmxEngine::new());

            // Timecode receiver — start with no config (MTC, default port).
            // The operator configures it via Preferences.
            let tc_config = crate::machine_config::load_tc_config();
            let tc_receiver = if tc_config.enabled {
                Some(crate::engine::timecode_receiver::TimecodeReceiver::new(
                    tc_config.receiver_config.clone(),
                ))
            } else {
                None
            };

            crate::commands::plugin_cmds::set_audio_engine(Arc::clone(&audio_engine));
            let app_state = AppState::new(
                audio_engine,
                Arc::clone(&output_engine),
                Arc::clone(&osc_server),
                Arc::clone(&dmx_engine),
                tc_receiver,
            );
            app.manage(app_state);
            {
                // Effects follow their patch's device when the main output changes.
                let handle = app.handle().clone();
                crate::engine::audio_engine::set_on_restart(Box::new(move || {
                    let handle = handle.clone();
                    std::thread::spawn(move || {
                        if let Some(state) = handle.try_state::<AppState>() {
                            if let Ok(ws) = state.front().workspace.lock() {
                                crate::commands::plugin_cmds::rebuild_insert_buses(&ws);
                            }
                        }
                    });
                }));
            }
            // Main/Backup redundancy, as configured on this machine (needs the
            // managed AppState, so it starts only now).
            crate::sync::configure(app.handle(), crate::machine_config::load_sync());
            crate::remote::configure_retrying(app.handle(), crate::machine_config::load_remote());
            // Inject the machine buffer size into the runtime audio prefs so that
            // the CueContext can forward it to ensure_input_feed for Mic Cues.
            {
                if let Ok(mut ws) = app.state::<AppState>().front().workspace.lock() {
                    ws.preferences.audio.audio_buffer_size = startup_buffer_size;
                }
            }

            // DMX monitor: push live universe values to the UI (event, not poll),
            // ~20 fps and only when the values actually change.
            {
                let monitor_handle = app.handle().clone();
                let dmx = Arc::clone(&dmx_engine);
                std::thread::Builder::new()
                    .name("cued-dmx-monitor".to_string())
                    .spawn(move || {
                        use tauri::Emitter;
                        let mut last: Vec<commands::light_cmds::DmxUniverseSnapshot> = Vec::new();
                        loop {
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            let snap = commands::light_cmds::snapshot_dto(&dmx);
                            if snap != last {
                                let _ = monitor_handle.emit("dmx-monitor", &snap);
                                last = snap;
                            }
                        }
                    })
                    .expect("Failed to spawn DMX monitor thread");
            }

            // ----------------------------------------------------------------
            // Start the 30 fps event loop on a dedicated thread.
            // ----------------------------------------------------------------
            let handle = app.handle().clone();
            let a_engine = app.state::<AppState>().audio_engine.clone();
            let o_engine = Arc::clone(&output_engine);
            let d_engine = Arc::clone(&dmx_engine);
            let workspaces = Arc::clone(&app.state::<AppState>().workspaces);
            // Subscribe to TC events for the dispatcher in the event loop.
            let tc_event_rx = app.state::<AppState>()
                .tc_receiver.lock().ok()
                .and_then(|opt| opt.as_ref().map(|r| r.subscribe()));

            // Start the per-cue MIDI trigger listener if this machine has it on.
            let midi_listener = app.state::<AppState>().midi_listener.clone();
            {
                let config = crate::machine_config::load_midi_trigger_config();
                if config.enabled {
                    if let Ok(mut slot) = midi_listener.lock() {
                        *slot = Some(Arc::new(
                            crate::engine::midi_trigger::MidiTriggerListener::with_mmc(
                                config.port.clone(),
                                config.mmc_device(),
                            ),
                        ));
                    }
                }
            }
            let midi_listener_for_loop = midi_listener.clone();

            std::thread::Builder::new()
                .name("cued-event-loop".to_string())
                .spawn(move || {
                    crate::show::event_loop::run(
                        handle, a_engine, o_engine, d_engine, workspaces, tc_event_rx,
                        midi_listener_for_loop,
                    );
                })
                .expect("Failed to spawn event loop thread");

            // ----------------------------------------------------------------
            // Crash-recovery autosave: snapshot unsaved work every few seconds.
            // ----------------------------------------------------------------
            {
                let workspaces = Arc::clone(&app.state::<AppState>().workspaces);
                std::thread::Builder::new()
                    .name("cued-autosave".to_string())
                    .spawn(move || {
                        enum Action { Write(u64, String), Clear, Idle }
                        // Per workspace number: (last revision on disk, whether
                        // this session wrote its snapshot). u64::MAX forces a
                        // first evaluation; a pristine "Untitled" workspace
                        // (is_modified == false) yields Clear.
                        //
                        // The revision only advances once the write it
                        // represents has actually landed on disk, so a
                        // transient failure (disk full, antivirus lock, a
                        // removable drive momentarily gone) is retried next
                        // round instead of leaving a stale snapshot.
                        //
                        // Only files written by THIS session are deleted here:
                        // a pre-existing snapshot belongs to the previous
                        // session and waits for the recovery prompt
                        // (discard_recovery() or a clean exit removes it).
                        let mut seen: std::collections::HashMap<u32, (u64, bool)> =
                            std::collections::HashMap::new();
                        loop {
                            std::thread::sleep(std::time::Duration::from_secs(3));
                            let slots = workspaces.all();
                            seen.retain(|n, _| slots.iter().any(|s| s.number == *n));
                            for slot in slots {
                                let (last_rev, on_disk) =
                                    seen.entry(slot.number).or_insert((u64::MAX, false));
                                let action = match slot.workspace.lock() {
                                    Ok(w) => {
                                        if !w.is_modified {
                                            *last_rev = w.revision;
                                            Action::Clear
                                        } else if w.revision != *last_rev {
                                            match w.to_recovery_json() {
                                                Ok(json) => Action::Write(w.revision, json),
                                                Err(e) => {
                                                    log::warn!("[autosave] serialize failed: {e}");
                                                    Action::Idle
                                                }
                                            }
                                        } else {
                                            Action::Idle
                                        }
                                    }
                                    Err(_) => Action::Idle,
                                };
                                match action {
                                    Action::Write(rev, json) => {
                                        match crate::recovery::write_n(slot.number, &json) {
                                            Ok(()) => {
                                                *on_disk = true;
                                                *last_rev = rev;
                                            }
                                            Err(e) => log::warn!("[autosave] write failed: {e}"),
                                        }
                                    }
                                    Action::Clear => {
                                        if *on_disk {
                                            crate::recovery::delete_n(slot.number);
                                            *on_disk = false;
                                        }
                                    }
                                    Action::Idle => {}
                                }
                            }
                        }
                    })
                    .expect("Failed to spawn autosave thread");
            }

            // ----------------------------------------------------------------
            // Log viewer feed: tell the UI when new log lines are available so
            // the in-app viewer can live-tail without polling.  Fires at most
            // ~2×/s and only when the log sequence actually advanced.
            // ----------------------------------------------------------------
            {
                let handle = app.handle().clone();
                std::thread::Builder::new()
                    .name("cued-log-emitter".to_string())
                    .spawn(move || {
                        use std::sync::atomic::Ordering;
                        use tauri::Emitter;
                        let mut last = 0u64;
                        loop {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            let seq = crate::logger::SEQ.load(Ordering::Relaxed);
                            if seq != last {
                                last = seq;
                                let _ = handle.emit("logs-updated", ());
                            }
                        }
                    })
                    .expect("Failed to spawn log-emitter thread");
            }

            // ----------------------------------------------------------------
            // Device watchdog: detect a lost audio output device mid-show, fall
            // back to the system default to keep the show audible, and surface a
            // non-blocking banner (with a "restore" action when the device
            // returns).  In the healthy steady state this is just an atomic read.
            // ----------------------------------------------------------------
            {
                let handle = app.handle().clone();
                let engine = app.state::<AppState>().audio_engine.clone();
                std::thread::Builder::new()
                    .name("cued-device-watchdog".to_string())
                    .spawn(move || {
                        use std::sync::atomic::Ordering;
                        use tauri::Emitter;
                        use crate::health::{self, HealthAlert, HealthLevel};

                        /// Watchdog ticks between two retries when the machine
                        /// has no usable output device at all (2 s per tick).
                        const RETRY_EVERY_TICKS: u32 = 5;

                        let mut last_seq = 0u64;
                        let mut last_count = engine.callback_count();
                        let mut ticks_since_retry = 0u32;
                        loop {
                            std::thread::sleep(std::time::Duration::from_secs(2));

                            // Heartbeat: if the output callback stopped firing over
                            // the last tick, the stream is dead even if cpal raised
                            // no error (device-loss detection, kind-agnostic).
                            let count = engine.callback_count();
                            let stalled = count == last_count;
                            last_count = count;

                            let h = engine.audio_health();
                            let failed = h.failed || stalled;
                            if failed && !h.in_fallback {
                                // Recover on first detection — a device lost
                                // mid-show must switch over now, not in 10 s —
                                // then only every RETRY_EVERY_TICKS, so a
                                // machine with no usable device at all does not
                                // re-enumerate (and log) on every tick.
                                let attempt =
                                    ticks_since_retry == 0 || ticks_since_retry >= RETRY_EVERY_TICKS;
                                ticks_since_retry = if attempt { 1 } else { ticks_since_retry + 1 };

                                match h.desired_device.clone() {
                                    Some(dev) => {
                                        let took_over =
                                            attempt && engine.fall_back_to_default().is_some();
                                        if took_over {
                                            last_count = engine.callback_count();
                                        }
                                        health::set(HealthAlert::new(
                                            "audio-device",
                                            HealthLevel::Error,
                                            if took_over {
                                                format!("Audio device \"{dev}\" lost — switched to the default device")
                                            } else {
                                                format!("Audio device \"{dev}\" unavailable — no audio output")
                                            },
                                        ));
                                    }
                                    // Nothing to fall back to: the machine has no
                                    // usable output device (silent startup, or the
                                    // last one was unplugged).  Audio returns by
                                    // itself once an interface is plugged in.
                                    None => {
                                        if attempt && engine.retry_output_stream() {
                                            last_count = engine.callback_count();
                                            health::clear("audio-device");
                                        } else {
                                            health::set(HealthAlert::new(
                                                "audio-device",
                                                HealthLevel::Error,
                                                "No audio output device available",
                                            ));
                                        }
                                    }
                                }
                            } else if h.in_fallback {
                                let dev = h.desired_device.clone().unwrap_or_default();
                                if h.desired_present {
                                    health::set(
                                        HealthAlert::new(
                                            "audio-device",
                                            HealthLevel::Warning,
                                            format!("Audio device \"{dev}\" is back"),
                                        )
                                        .with_action("restore_audio_device", "Switch back"),
                                    );
                                } else {
                                    health::set(HealthAlert::new(
                                        "audio-device",
                                        HealthLevel::Error,
                                        format!(
                                            "Audio device \"{dev}\" lost — playing on the default device"
                                        ),
                                    ));
                                }
                            } else {
                                // Healthy: arm an immediate recovery attempt
                                // for the next failure.
                                ticks_since_retry = 0;
                                health::clear("audio-device");
                            }

                            let seq = health::SEQ.load(Ordering::Relaxed);
                            if seq != last_seq {
                                last_seq = seq;
                                let _ = handle.emit("health-changed", ());
                            }
                        }
                    })
                    .expect("Failed to spawn device-watchdog thread");
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Transport
            go,
            go_cue,
            stop_all,
            hard_stop_all,
            stop_cue,
            hard_stop_cue,
            start_cue,
            set_osc_selection,
            open_external_url,
            check_latest_release,
            start_sequence_recording,
            stop_sequence_recording,
            get_overrides,
            set_desktop_blackout,
            list_open_workspaces,
            focus_workspace_window,
            new_workspace_window,
            open_workspace_in_new_window,
            take_window_open_request,
            close_all_workspace_windows,
            get_always_audition,
            set_always_audition,
            live_fade_preview,
            cue_meters,
            menu_install,
            menu_update,
            set_override,
            download_update,
            install_update,
            pause_cue,
            resume_cue,
            seek_cue,
            set_master_volume,
            // Cues
            get_all_cues,
            get_cue,
            add_cue,
            remove_cue,
            remove_cues,
            move_cue,
            move_cues,
            renumber_cues,
            renumber_selected_cues,
            clear_selected_cue_numbers,
            workspace_hook_cue,
            clear_cue_numbers,
            duplicate_cue,
            duplicate_cues,
            group_cues,
            ungroup,
            set_group_mode,
            set_playlist_loop,
            add_cue_to_group,
            remove_cue_from_group,
            move_to_top_level,
            update_cue,
            update_cues,
            add_targeting_cue,
            set_playhead,
            get_playhead,
            set_audio_file,
            set_video_file,
            set_image_file,
            set_midi_file,
            get_waveform_peaks,
            get_normalize_db,
            set_live_level,
            set_live_rate,
            set_live_opacity,
            set_live_scale,
            cue_translation,
            set_live_output_trim,
            set_live_crosspoint,
            list_video_screens,
            identify_output_screen,
            list_video_outputs,
            add_video_output,
            rename_video_output,
            set_video_output_screen,
            delete_video_output,
            list_camera_devices,
            list_ndi_sources,
            preview_cue,
            audition_cue,
            get_audition_config,
            set_audition_config,
            stop_preview,
            toggle_output_window,
            get_output_window_visible,
            get_media_thumbnail,
            get_video_filmstrip,
            get_video_filmstrip_range,
            // Undo / Redo / Copy / Paste
            undo,
            redo,
            can_undo,
            can_redo,
            copy_cue,
            paste_cue,
            // Workspace
            new_workspace,
            save_workspace,
            load_workspace,
            import_qlab_workspace,
            list_armed_script_cues,
            disarm_script_cues,
            allow_script_cues,
            get_workspace_info,
            collect_and_save_workspace,
            check_recovery,
            restore_recovery,
            discard_recovery,
            check_workspace,
            relink_media,
            get_recent_logs,
            clear_logs,
            open_logs_folder,
            reveal_in_file_manager,
            get_health_alerts,
            restore_audio_device,
            // Cue Lists
            get_cue_lists,
            add_cue_list,
            remove_cue_list,
            rename_cue_list,
            set_active_cue_list,
            set_cue_list_mode,
            // Timecode
            get_tc_config,
            set_tc_config,
            get_tc_position,
            list_tc_midi_input_ports,
            get_cue_tc_trigger,
            set_cue_tc_trigger,
            get_cuelist_tc_config,
            set_cuelist_tc_config,
            // Devices
            list_output_devices,
            list_input_devices,
            list_input_patches,
            add_input_patch,
            update_input_patch,
            remove_input_patch,
            get_output_patches,
            set_output_patch,
            remove_output_patch,
            set_default_output_patch,
            set_output_patch_gain,
            set_output_patch_mix,
            get_show_log,
            clear_show_log,
            save_show_log,
            open_mixer_window,
            refresh_devices,
            // Preferences
            get_preferences,
            get_machine_audio_config,
            update_machine_audio_config,
            open_preferences_window,
            update_audio_preferences,
            update_general_preferences,
            update_display_preferences,
            list_audio_devices,
            list_system_fonts,
            preview_output_timer,
            test_audio_device,
            get_available_backends,
            get_asio_output_pairs,
            get_output_screen,
            set_output_screen,
            get_output_transform,
            set_output_transform,
            show_test_pattern,
            clear_test_pattern,
            // MIDI
            list_midi_output_ports,
            send_midi_test,
            send_midi_message_test,
            get_cue_hotkey,
            get_cue_wallclock_trigger,
            set_cue_wallclock_trigger,
            get_cue_level_trigger,
            set_cue_level_trigger,
            level_trigger_input_unavailable,
            get_cue_beat_settings,
            set_cue_quantize,
            set_cue_list_tempo,
            list_flagged_cues,
            set_cue_template_from,
            clear_cue_template,
            list_cue_templates,
            set_cues_flagged,
            import_powerpoint,
            powerpoint_supported,
            get_sync_config,
            scan_plugins,
            get_inserts,
            set_inserts,
            set_insert_param,
            set_insert_bypass,
            restart_plugins,
            open_insert_editor,
            video_share_status,
            set_output_shared,
            set_share_ndi,
            object_audio_plan,
            object_audio_matrix,
            set_output_patch_speakers,
            get_remote_config,
            get_remote_status,
            set_remote_config,
            remote_urls,
            set_sync_config,
            get_sync_status,
            collab_select,
            sync_take_control,
            sync_follow_again,
            load_cue_to_time,
            set_cue_hotkey,
            list_hotkey_triggers,
            list_midi_input_ports,
            get_midi_trigger_config,
            set_midi_trigger_config,
            get_cue_midi_trigger,
            set_cue_midi_trigger,
            learn_midi_trigger,
            clear_midi_learn,
            // Network
            list_network_interfaces,
            get_network_config,
            set_network_config,
            // OSC
            list_osc_patches,
            add_osc_patch,
            update_osc_patch,
            remove_osc_patch,
            get_osc_config,
            set_osc_config,
            get_osc_port_status,
            retry_osc_port,
            send_osc_test,
            // DMX / Lighting
            dmx_set_outputs,
            dmx_get_outputs,
            dmx_set_channel,
            dmx_set_blackout,
            dmx_get_blackout,
            dmx_get_snapshot,
            dmx_test_fixture,
            dmx_set_fixture_param,
            dmx_clear_fixtures,
            capture_live_targets,
            list_builtin_fixture_types,
            import_fixture_file,
            list_fixtures,
            add_fixture,
            update_fixture,
            remove_fixture,
            get_fixture_conflicts,
            list_fixture_groups,
            add_fixture_group,
            update_fixture_group,
            remove_fixture_group,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Cued");
}

/// Per-OS instruction for restoring video output, appended to the health banner.
///
/// libmpv is bundled on Windows and inside the macOS `.app`, so there it points
/// at a broken install.  On Linux it is a system dependency the `.deb` pulls in
/// but the AppImage cannot declare — the one case where the operator genuinely
/// has to install something.
fn install_libmpv_hint() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        "install libmpv (Arch: mpv · Debian/Ubuntu: libmpv2 · Fedora: mpv-libs) and restart"
    }
    #[cfg(not(target_os = "linux"))]
    {
        "reinstall Cued to restore the bundled libmpv"
    }
}
