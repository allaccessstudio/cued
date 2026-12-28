# CLAUDE.md — Cued

Show control app (QLab-inspired), **cross-platform Windows / macOS / Linux**. Tauri v2 + Rust backend + React/TS frontend.
**Read `PROGRESS.md` before any implementation work** — it is the ground truth for what is done and what is broken. `ARCHITECTURE.md` documents engine internals (output window, timer, audio pipeline); `PORTAGE.md` is the ground truth for the cross-platform architecture and its per-OS pitfalls.

## Stack

- Rust: audio (cpal — WASAPI/ASIO on Windows, CoreAudio on macOS, ALSA/PipeWire on Linux — + symphonia), video/image (libmpv via OpenGL Render API window), show logic
- UI: Tauri v2, React, TypeScript, Zustand
- Build: `pnpm tauri dev` / `cargo test` / `cargo clippy` (from `src-tauri/`)
- Runtime dep: libmpv (~113 MB, not versioned) — `vendor/mpv/libmpv-2.dll` bundled on Windows; Homebrew `libmpv.dylib` (macOS) / system `libmpv.so` (Linux) in dev. Resolution detail in `PORTAGE.md`.

## Architecture rules — DO NOT VIOLATE

**Cross-platform**: Cued runs on Windows, macOS and Linux. Every feature must compile and work on all three — design for this from the start, never bolt it on. No per-OS API without `#[cfg(target_os)]` and a working path for the other OSes. Known pitfalls (full detail in `PORTAGE.md`): touch WebView/windows only via `AppHandle::run_on_main_thread` (off-main-thread GTK calls crash on Linux); resolve config/data paths via per-OS dirs (`~/.config`, `~/Library/Application Support`, `%APPDATA%`) — never hardcode `%APPDATA%`; audio via generic `cpal` (no direct WASAPI-specific calls); no winit on macOS (its `EventLoop` needs the AppKit main run loop Tauri already owns).

**Cue extensibility**: every cue type implements `Cue` trait (`cue/traits.rs`). Adding a new cue type must **never** require touching `show/transport.rs`, `show/cue_list.rs`, or `components/CueList/`.

**Audio thread** (`engine/audio_engine.rs` cpal callback): zero allocations, zero locks, zero I/O. All comms via lock-free ring buffers (ringbuf).

**Three layers, never mix**:
1. `engine/` — AudioEngine, OutputEngine. Know nothing about cues or shows.
2. `cue/` — cue lifecycle, timing, serialization. Talks to engines, not transport.
3. `show/` — cue list, playhead, GO logic. Does not know engine internals.

**Frontend ↔ backend**: `invoke()` commands in → `emit()` events out. Never poll from the frontend.

**QLab import** (`qlab_import/`): native Rust, **never shell out to Python**. The
standalone converter at `C:\qlab2inkue` is the reference implementation and test
bed (it decodes an unknown `.qlab5` offline; `test_mapping.py` guards the mapping
against a fixture holding one cue of every QLab 5 type) — decode a real file
there before assuming a QLab property name, and **keep the two mappings in sync**.
Reading the format is interoperability: no QLab code is used, the container is
Apple's `NSKeyedArchiver`. Keep the trademark disclaimer in About.

## Coding standards

**Rust**: `cargo fmt --all` (CI-enforced, rustfmt defaults), `thiserror` for errors, no `.unwrap()` without a safety comment, `///` on all public items, fix all clippy warnings, `Duration` in public API (ms only for JSON serialization).

**TypeScript/React**: functional components, Zustand stores, all commands via `lib/commands.ts`, all shared types in `lib/types.ts`, event listeners via `useTauriEvents` hook.

## QLab terminology (use these exact terms)

**Workspace** (not project) · **Cue List** · **Playhead** (next GO target) · **GO** (not play) · **Pre-Wait** / **Post-Wait** (post-wait starts at the same time as the action) · **Auto-Continue** / **Auto-Follow** · **Output Patch** (not bus/output) · **Cue Number** (string — "1", "1.5", "Intro" are all valid)

## Menus

The menus are native (`commands/menu_cmds.rs`): the macOS menu bar, the main
window's menu bar on Windows / Linux (the main window gets the OS frame there).
App.tsx describes them (`useNativeMenu`); Edit and Action items come from their
components via `MenuBarMenu` → `nativeMenuStore`. Native items carry **no
accelerators** except keys nothing else handles (⌘Q): shortcuts are handled in
`useKeyboardShortcuts`, and a native accelerator would fire them twice. On
macOS the Edit menu keeps the predefined text items so ⌘C/⌘V work in fields.

## Several workspaces open at once (QLab)

Each open workspace is a `WorkspaceSlot` (`state/workspaces.rs`): its own
`Workspace`, undo history, GO debounce and window (`main`, then
`workspace-N`). Engines are shared. Rules:

- **A command acts on its window's workspace**: take `window: tauri::WebviewWindow`
  and `let slot = state.slot(&window);` — never a single "the workspace".
  Windows that show no workspace (Preferences, Mixer…) get the **front** one
  (focused last). Show control with no workspace of its own (OSC without a
  `/workspace/{id}` prefix, MIDI, timecode) uses `state.front()`, and calls commands with `workspaces::front_window(app)`.
  OSC with a prefix resolves it with `Workspaces::find` (uid, number or name).
  The phone remote sends `X-Cued-Workspace` (a uid; empty = front) and gets
  409 if that workspace closed — never fall back to another show for a GO.
  OSC feedback describes `feedback_target` (Preferences name, else front).
- **Main/Backup sync mirrors the primary workspace** (`state.primary()`, the
  first open one), never the front one — focus changes must not send another
  show to the backup. Transport events go through `sync::publish_for`, which
  drops those from other workspaces (Panic always goes).
- **Workspace updates go to their own window**: `emit_to_slot` /
  `emit_to_label`, and the frontend listens with `listenHere`
  (`lib/windowEvents.ts`) — a plain `listen()` hears every window's updates.
- **The event loop reads machine inputs once per tick** (`gather_inputs`:
  timecode, MIDI, engine reports, the audio-freeze edge, the action queue)
  and ticks each workspace (`tick_workspace`). Never drain a shared queue per
  workspace: the first one would swallow everyone's.
- The engines hold **one** output layout, built from **every** open workspace:
  `workspace_window_cmds::sync_video_outputs` / `sync_dmx_outputs` (extras and
  DMX universes merged; the main output and timer from the first workspace
  with a show). Never call `sync_outputs_config` / `dmx_engine.set_outputs`
  with one workspace's config — it would drop the others' outputs. Panic is machine-wide (it cuts the engines), so it stops
  every workspace's cues; Stop All is per workspace.
- Crash recovery: one snapshot per workspace (`recovery.cued`,
  `recovery-N.cued`); restoring reopens each in its own window.

## NDI input

A Camera cue with an NDI source plays `cuedndi://<name>`
(`output_engine/ndi_stream.rs`): every video slot registers that protocol
with mpv (`mpv_stream_cb_add_ro`), and opening it starts an `NdiReceiver`
thread whose frames become a Y4M stream (UYVY copied into 4:2:2 planes;
BGRA converted with the matrix mpv assumes for the size). Only the newest
frame is kept. Never connect the receiver on the GO path — mpv's demux
thread opens the stream. `cancel_fn` is written only for client API ≥ 1.106
(older structs are shorter); without it a lost source ends the stream after
10 s instead of waiting.

## Key behavioral rules

- Stop on audio cue = short fade-out (default 0.5 s). Hard Stop = immediate cut.
- Double-Escape = Hard Stop All.
- File paths in `.cued` are always relative to the workspace file.
- Cue Number is a `String`, not an integer.
- **Cue numbers are stable** (QLab-style): reordering/add/remove does NOT renumber.
  Auto-renumber is an opt-in preference (`general.auto_renumber_on_reorder`);
  resequencing is otherwise an explicit action (Action → Renumber All Cues). Never
  reintroduce automatic renumbering as the default.
- Selection (inspector) is independent from Playhead (GO target).
- **Group modes** (`GroupMode`, `cue/types.rs`): Simultaneous, Sequential, Playlist
  (exclusive one-at-a-time + optional loop), StartRandom (one random child/GO,
  shuffle-bag). Simultaneous/Sequential must stay behaviour-identical when extending.
- **Slices & Devamp** (QLab model): Audio/Video cues carry a `SliceList`
  (markers + per-segment play counts, `u32::MAX` = vamp); when present,
  `loop_count` is ignored. Audio slices run in the RT callback
  (`SliceProgram`, zero-alloc); video slices run via mpv ab-loop + `time-pos`
  observation, with the paired audio voice on the same program. A Devamp Cue
  releases the current pass (continue or stop-at-slice-end) — resolved by the
  transport like Stop/Fade (`devamp_specification()`).
- **Visual cues are layers** (QLab model): every Video/Image/Camera cue gets
  its own mpv slot (`output_engine/slot.rs`, lazy pool cap 16 per output) and is
  composited in layer order with per-cue opacity + blend mode (`LayerStyle`).
  Visual cues always **stack** — launching one never stops another (a Stop/Fade
  cue does that explicitly). Fades drive the target's **own layer opacity**
  (`set_voice_opacity`), never a global overlay; the master fade quad is only a
  blackout curtain (idle/panic).
- **Never trust mpv's alpha output for the overlay context.** On some libmpv
  builds (0.41-dev, Windows) the idle render clears the FBO to **opaque black**
  even with `background=none` — the overlay must only be composited while it
  actually shows something (timer OSD / Text Cue / test pattern), and OSD text
  needs the transparent lavfi dummy loaded to render at all (see
  `ensure_overlay_surface` in `output_engine/mod.rs`).

## Cross-cutting invariants (learned the hard way)

- **A cue can own more than one voice.** A Fade/Stop targeting a **Group** must
  collect voices via `Cue::all_voice_ids()` (recursive; Group flattens children) and
  look up targets with `cue_list.get_recursive()` — never assume "one cue = one voice
  at the top level". This is the trap that made fade-on-group silently do nothing.
  Pictures likewise: `Cue::visual_voice_ids()` (a Group holding a video is a visual
  target — crossfades and visual fades go through it).
- **A crossfade is a mix of whole-stack composites** (`output_engine/crossfade.rs`),
  never two crossing opacity fades (they dip to black) nor "fade the upper layer only"
  (wrong wherever the lower layer is transparent — letterbox bars).
- **Never wait for the main thread while holding a lock.** On Linux/macOS Tauri's
  `available_monitors()` and building an `NSWindow` both wait for it, and the event
  loop holds the workspace lock: monitors come from the cache (`screens.rs`), output
  windows are built on the main thread or in the background
  (`window::can_create_window_here`), and outputs are destroyed in libmpv/GL order
  (`lifecycle.rs`).
- **Group children complete themselves via the group, not the event loop.** The
  top-level completion detector does not descend into groups; a Group reaps its own
  finished children in `tick()`, and the event loop reaps group children whose *voice*
  completed (`reap_voice_completed_children`). Leaf audio cues never self-complete.
- **Acting cues work anywhere, through the action queue.** Fade, Stop, Devamp
  and Command cues (Start, Goto…) act on other cues, which needs the cue list.
  Their `go()` (or `tick()`, once a Pre-Wait has elapsed — `acts_later()`)
  queues them in `cue::action_queue`; the transport acts at once for the cue a
  GO lands on (`Transport::run_actions`, then `forget`), and the event loop
  drains the rest each tick — those a Group started. Never execute these
  specs only in `Transport::go`: that was why they did nothing inside Groups.
- **State changes outside the normal completion flow must still notify the UI.** The
  frontend only updates a cue's state from `cue-state-changed`; any code that
  stops/resets cues out-of-band (e.g. Fade "Stop at End") must emit it (+ a
  `cue-list-refresh` for nested/green-highlight resync), or the UI freezes on RUNNING.

## Tests

Run `cargo test` from `src-tauri/` (current count in `PROGRESS.md`). Must cover: CueNumber parsing, CueRegistry, AudioCue serialization roundtrip, dB↔linear, FadeSpec curves, CueList operations (incl. stable-numbering: reorder preserves numbers, explicit `renumber_all`), audio SR conversion, Stop/Fade specs, **Fade pan + fade-targeting-a-group + Stop-at-End queueing**, **Group modes (Playlist exclusivity/loop, StartRandom shuffle-bag, completion/is_complete per mode)**, **layer compositor (blend formulas as executable spec of the GLSL, layer-key ordering, opacity-anim math, LayerStyle serde + legacy-JSON compat)**, **layer motion (`output_engine/motion.rs`: path constant speed in pixels, spline through the points, merge from rest, loop restart, pause, the `u_layer_xform` sample matrix)**, OSC types/server/dedup, DMX engine/sink/fixtures/Light Cue, **MIDI file tempo map
+ playback scheduler** (`engine/midi_file.rs` — the parser is byte-driven and the
player sends through a `MidiSink` trait, so neither needs a MIDI port). Dev server holds `cued.exe`/`libmpv-2.dll` — close it before `cargo test` (or validate with `CARGO_TARGET_DIR=target-check`), and **never force-kill `cargo` mid-build** (corrupts the incremental cache → `LNK anon.*.llvm.*`).
