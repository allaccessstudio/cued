//! Global application state shared across Tauri command handlers.
//!
//! All mutable state is wrapped in `Arc<Mutex<...>>` so it can be safely
//! accessed from multiple Tauri command handler threads.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::{
    cue::{
        audio_cue::AudioCueFactory, decoded_audio::DecodedAudioMap, fade_cue::FadeCueFactory,
        group_cue::GroupCueFactory, image_cue::ImageCueFactory, light_cue::LightCueFactory,
        memo_cue::MemoCueFactory, midi_cue::MidiCueFactory, osc_cue::OscCueFactory,
        registry::CueRegistry, stop_cue::StopCueFactory, types::CueType,
        video_cue::VideoCueFactory, wait_cue::WaitCueFactory,
    },
    engine::{
        timecode_receiver::TimecodeReceiver, AudioEngine, DmxEngine, OscServer, OutputEngine,
    },
    show::Workspace,
    state::workspaces::{WorkspaceSlot, Workspaces},
};

/// A cue copied to the in-app clipboard.
pub struct ClipboardCue {
    /// Serialised cue (a Group carries its children).
    pub json: serde_json::Value,
    /// Decoded audio of the cue and its descendants at copy time.
    pub audio: DecodedAudioMap,
}

/// The Tauri managed state object.
pub struct AppState {
    /// The open workspaces, each in its own window (see [`Workspaces`]).
    /// A command finds its own with [`AppState::slot`].
    pub workspaces: Arc<Workspaces>,
    /// The audio engine (shared; owns its own real-time thread internally).
    pub audio_engine: Arc<AudioEngine>,
    /// The unified output engine (video + image via libmpv Win32 window).
    pub output_engine: Arc<OutputEngine>,
    /// OSC receive server (background UDP listener thread).
    pub osc_server: Arc<OscServer>,
    /// DMX-over-IP lighting engine (owns its own ~40Hz output thread).
    pub dmx_engine: Arc<DmxEngine>,
    /// The cue type registry used for workspace de/serialisation.
    pub registry: Arc<Mutex<CueRegistry>>,
    /// Set of cue IDs whose audio files are currently being decoded in the
    /// background.  Used to show a "Loading…" indicator in the UI.
    pub loading_cues: Arc<Mutex<HashSet<Uuid>>>,
    /// In-app clipboard: the last cue copied via Ctrl+C, with the decoded audio it
    /// carried so a paste into another list is playable immediately.
    pub clipboard: Arc<Mutex<Option<ClipboardCue>>>,
    /// Timecode receiver (MTC / LTC) — `None` until the first `set_tc_config`.
    pub tc_receiver: Arc<Mutex<Option<Arc<TimecodeReceiver>>>>,
    /// MIDI input listener driving per-cue MIDI triggers — `None` while
    /// triggers are disabled for this machine.
    pub midi_listener: Arc<Mutex<Option<Arc<crate::engine::midi_trigger::MidiTriggerListener>>>>,
}

impl AppState {
    /// Build the initial application state from already-constructed engines.
    pub fn new(
        audio_engine: Arc<AudioEngine>,
        output_engine: Arc<OutputEngine>,
        osc_server: Arc<OscServer>,
        dmx_engine: Arc<DmxEngine>,
        tc_receiver: Option<Arc<TimecodeReceiver>>,
    ) -> Self {
        let workspace = Workspace::new("Untitled");

        let registry = default_registry();

        Self {
            workspaces: Arc::new(Workspaces::new(workspace)),
            audio_engine,
            output_engine,
            osc_server,
            dmx_engine,
            registry: Arc::new(Mutex::new(registry)),
            loading_cues: Arc::new(Mutex::new(HashSet::new())),
            clipboard: Arc::new(Mutex::new(None)),
            tc_receiver: Arc::new(Mutex::new(tc_receiver)),
            midi_listener: Arc::new(Mutex::new(None)),
        }
    }
}

impl AppState {
    /// The workspace a command from `window` acts on: the window's own, or
    /// the front workspace for a window that shows none (Preferences…).
    pub fn slot(&self, window: &tauri::WebviewWindow) -> Arc<WorkspaceSlot> {
        self.workspaces.for_window(window.label())
    }

    /// The front workspace (show control with no workspace of its own: OSC,
    /// MIDI, timecode, the phone remote).
    pub fn front(&self) -> Arc<WorkspaceSlot> {
        self.workspaces.front()
    }

    /// The workspace Main/Backup sync mirrors: the first open one.
    pub fn primary(&self) -> Arc<WorkspaceSlot> {
        self.workspaces.primary()
    }
}

/// Every cue type Cued knows, registered with its factory.
pub fn default_registry() -> CueRegistry {
    let mut registry = CueRegistry::new();
    registry.register(CueType::Audio, Box::new(AudioCueFactory));
    registry.register(CueType::Fade, Box::new(FadeCueFactory));
    registry.register(CueType::Midi, Box::new(MidiCueFactory));
    registry.register(
        CueType::MidiFile,
        Box::new(crate::cue::midi_file_cue::MidiFileCueFactory),
    );
    registry.register(CueType::Group, Box::new(GroupCueFactory));
    registry.register(CueType::Light, Box::new(LightCueFactory));
    registry.register(CueType::Memo, Box::new(MemoCueFactory));
    registry.register(CueType::Osc, Box::new(OscCueFactory));
    registry.register(CueType::Stop, Box::new(StopCueFactory));
    registry.register(
        CueType::Devamp,
        Box::new(crate::cue::devamp_cue::DevampCueFactory),
    );
    registry.register(CueType::Video, Box::new(VideoCueFactory));
    registry.register(CueType::Image, Box::new(ImageCueFactory));
    registry.register(CueType::Mic, Box::new(crate::cue::mic_cue::MicCueFactory));
    registry.register(
        CueType::Timecode,
        Box::new(crate::cue::timecode_cue::TimecodeCueFactory),
    );
    registry.register(
        CueType::Text,
        Box::new(crate::cue::text_cue::TextCueFactory),
    );
    registry.register(
        CueType::Camera,
        Box::new(crate::cue::camera_cue::CameraCueFactory),
    );
    registry.register(CueType::Wait, Box::new(WaitCueFactory));
    registry.register(
        CueType::Script,
        Box::new(crate::cue::script_cue::ScriptCueFactory),
    );
    registry.register(
        CueType::PowerPoint,
        Box::new(crate::cue::powerpoint_cue::PowerPointCueFactory),
    );
    // Command cues: eight distinct types over one shared implementation.
    for action in crate::cue::control_cue::ALL_CONTROL_ACTIONS {
        registry.register(
            action.cue_type(),
            Box::new(crate::cue::control_cue::ControlCueFactory(action)),
        );
    }
    registry
}
