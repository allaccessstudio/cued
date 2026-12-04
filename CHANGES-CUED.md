# Cued — changes from Inkue

Cued is a fork of [Inkue](https://github.com/FonograF/Inkue) 1.4.1 (GPL-3.0-or-later).
This file lists what Cued changes. The upstream development history is kept in git
and in `PROGRESS.md`.

## Rebrand

- The product is now **Cued**: app name, window titles, bundle identifier
  (`com.cued.app`), crate (`cued` / `cued_lib`), env vars (`CUED_*`), OSC namespace
  (`/cued/...`), and workspace extension (`.cued`).
- **Backward compatible:**
  - **Open…** still accepts `.inkue` (and the older `.wincue`) workspaces.
  - Incoming OSC on `/inkue/...` is treated as an alias of `/cued/...`, so existing
    controllers and Stream Deck profiles keep working.
- **Auto-update** points at this repository's releases, and updater artifacts are
  turned off. The bundled public key is still upstream's, so to ship signed
  updates you need to run `pnpm tauri signer generate`, put the new public key in
  `tauri.conf.json`, add the private key as the `TAURI_SIGNING_PRIVATE_KEY`
  secret, and set `createUpdaterArtifacts` back to `true`.
- Note on settings: the identifier and config folder changed, so preferences and
  machine config from an existing Inkue install are not picked up. Workspaces are
  unaffected.

## QLab import — fixes

- **Drop-frame timecode:** a Timecode cue at 29.97 DF was labelled as if it were
  non-drop, which put its start about 3.6 s late per hour. It now goes through the
  real DF mapping.
- **MSC / SysEx MIDI cues** were imported by their leftover default voice
  `status`, so they arrived as stray **Note On** messages. The importer now checks
  `messageType` first and imports MSC and SysEx properly (see below).
- **Media paths:** percent-encoded NSURL paths (`Cue%201.aif`) are decoded, and
  absolute `file://` URLs are handled. Media that lives *outside* the QLab bundle
  (common in QLab 4 shows that were never bundled) is now found through its
  absolute path when the bundle-relative guess doesn't exist.
- **Deep nesting:** the archive resolver cached half-resolved objects when it hit
  its depth limit, so a deeply nested group could silently lose its children. The
  limit is now 256, and truncated results are never cached.
- **Video cue level:** this was always imported at 0 dB, so a muted QLab video
  played at full volume. It now reads the level matrix.
- **Audio pan/trim from the cue's own matrix:** lowering one output column now
  pans the cue, and lowering both trims its level. Before, only a following pan
  fade was honoured.
- **OSC strings with quotes:** `/say "hello world"` now produces one string
  argument instead of two. A quoted `"42"` stays a string.
- **UDP text / hex Network cues** are imported as real UDP messages instead of a
  note saying they were dropped.
- **MIDI patch fallback:** a MIDI cue with no explicit patch uses the workspace's
  first MIDI patch, the same way OSC already did.
- **Pitch bend, key pressure and channel pressure** are imported (QLab status 6, 2
  and 5) instead of being rejected.

## New features (closing QLab gaps)

- **MIDI cue:** adds MIDI Show Control (GO, STOP, RESUME, LOAD, SET, FIRE,
  ALL_OFF, RESTORE, RESET, GO_OFF, with device ID, command format and Q
  number/list/path), raw SysEx (hex, validated, F0/F7 framing added
  automatically), Pitch Bend (14-bit), Key Pressure and Channel Pressure. The
  Inspector has an editor and a **Test** button for every type.
- **Network cue:** each message can be **OSC**, **UDP text** (with `\r \n \t \0 \\
  \xHH` escapes) or **UDP hex**. This covers projectors, media servers and
  consoles that speak plain-text protocols. Preflight validation flags payloads
  that can't be sent.
- **UI zoom (upstream issue #9):** Ctrl/Cmd + mouse wheel and Ctrl/Cmd + `+` / `-`
  / `0` scale the interface on every OS, with the level remembered per window.
  Timeline and waveform canvases keep their own wheel zoom.

## Verification

- `cargo test`: 585 unit tests plus every integration suite pass. New tests cover
  each item above.
- `cargo clippy --all-targets`: zero warnings.
- `tsc`, `vitest` (84 tests) and `vite build` all pass.

## Round 2 — the remaining QLab gaps

- **Target cue** (new Command cue type). When it runs, its target cue (a Fade,
  Stop, Devamp or other Command cue) gets a new cue target, as in QLab. The
  Inspector has a "Cue to retarget" picker and a "New target" picker. Cues
  without a cue target (Audio, Video, …) are left alone. **Import:** the cue
  being retargeted comes from `cueTargetUniqueID`, and the new target comes from
  QLab's *assigned number*. A new target that turns out to be the retargeted cue
  itself is rejected.
- **QLab Light cues are translated.** The command text (`name = 50`,
  `name.param = 40`, `name.color = #ff8000` or a colour name, `all = out`,
  `// comments`) is parsed in order, with the last command winning, as in QLab.
  A fixture patch is built from every instrument the cues mention, with exactly
  the parameters used (a colour becomes R/G/B), and `all` becomes a group.
  Addresses come from the QLab settings when recognisable. Otherwise fixtures
  are laid out from 1/1, and the import report says to re-address them. **No DMX
  output is enabled on import**, so nothing reaches a rig before the patch has
  been checked. Lines that can't be read are listed on the cue.
- **Fade curve shapes.** QLab's `upShape` / `downShape` (with the lock) are
  imported into Cued's up/down fade shapes. Names, parametric amounts and custom
  control points (`{x,y}`, `[x,y]`, NSPoint strings) are all read. An
  undocumented numeric code is imported as S-curve with a note on the cue,
  rather than guessed.
- **Hotkey triggers** (new feature). Inspector → Triggers → Hotkey: click
  Record, then press a key. Pressing that key starts the cue, the same way a
  MIDI trigger does. The hotkey is saved with the Cue List. Cmd/Ctrl combos and
  the transport keys (Space, Escape, S, P, [, ], arrows, Delete, F5, F9) are
  refused, so a cue can never take over GO or Panic.
- **MIDI triggers** gain Key Pressure and Channel Pressure.
- **QLab trigger import:** MIDI triggers (enable flag, command, byte one, byte
  two, channel, where −1 or 0 means any) and hotkeys (including function keys and
  Shift/Option) are imported onto the Cue List. A QLab hotkey that uses Cmd/Ctrl
  or a Cued transport key is reported instead of imported.
- **New end-to-end test** (`tests/qlab_import_synthetic.rs`). It writes a real
  NSKeyedArchiver workspace, imports it, and loads it into a Cued workspace.

### How sure the QLab key names are

QLab doesn't document its file format. These names come from QLab's published
OSC dictionary: `messageType` (1 voice / 2 MSC / 3 SysEx), the `status` values,
`byteCombo`, `cueTargetID`, `lightCommandText`, and the light command syntax.
These come from the AppleScript dictionary: *assigned number*, *midi trigger /
midi command / midi byte one / two / midi trigger channel*, *hotkey trigger*.
The archive's own spellings are inferred from those, and several candidates
are tried for each. Everything the importer can't read is reported, never
silently dropped. **Importing a real QLab workspace is still the definitive
test.**

## Merged from upstream pull requests

- **Inkue PR #17 — geometry and path fades** (by dowd). Fade cues can move,
  scale and rotate a picture along curve shapes, or along a drawn 2D path
  (QLab Path mode), with QLab 5 import. Merged into Cued. Conflicts with Cued's
  importer were resolved, the PR's renames updated, and its `pnpm-workspace.yaml`
  change (newer pnpm syntax, unrelated to the feature) left out. It passes the
  full test suite and clippy, and its modified compositing shader compiles on
  Linux (Mesa). The author tested on macOS only; Windows is untested.

## Upstream Inkue issues — status in Cued (checked 30 Nov 2026)

### Open upstream issues

| # | Issue | Status in Cued |
|---|---|---|
| 20 | Excessive RAM when adding large audio files (Linux) | **Fixed.** (1) A shared decode cache: cues using the same file hold one buffer, freed when the last cue lets go. (2) **Disk streaming:** a decode past 256 MB of f32 (~23 min stereo 48 kHz; `CUED_PCM_SPILL_MB` overrides) is written to a private cache file *while decoding* and played through a read-only memory map. A prefetch thread keeps the 10 s ahead of each playing voice (and 2 s after its loop start) resident, so the audio callback never waits on the disk. Cache files are unlinked as soon as mapped (Unix) or opened delete-on-close (Windows), so they vanish even after a crash. Measured: a 25-min file (549 MB decoded) peaks at **261 MB RSS** (`long_audio_stream_tests`). |
| 19 | Video window black on Linux Mint | **Fixed.** mpv 0.38 changed `loadfile` to take an extra *index* argument; Cued always sent it, so libmpv ≤ 0.37 (Mint, Ubuntu 24.04) rejected every video load and the test pattern. Reproduced on libmpv 0.37 (`invalid parameter`). `MpvLib::loadfile` now picks the form from the client API version, retries the other form once, and remembers it. Regression test loads a file with options on the installed libmpv. |
| 18 | Spout / NDI output & input | Not done (feature request). |
| 16 | Looping video ignores the In point | **Fixed** for video *and* audio. Measured: mpv `loop-file` with `start=` wraps to 0:00. A looping video with an In point now plays as one A–B segment (In → Out or end of file), and the paired audio follows sample-accurately. Looping audio cues now restart at the In point in the real-time engine (`loop_start_frame`). Tests for both. |
| 15 | Video doesn't cut to black after toggling "Hold last frame" | **Not reproduced.** Tested at the libmpv level: switching `keep-open` back off restores the end-of-file event correctly. Needs the reporter's exact steps on a desktop with video output. |
| 14 | Blackmagic DeckLink / UltraStudio output | Not done (feature request). |
| 12 | OSC input box small | Fixed upstream in 1.4.1 (Select wrapper), present in Cued. |
| 11 | m4a files crash the app | Fixed upstream in 1.4.1 (mono AAC speed, PipeWire env race). Cued adds: the libmpv-fallback segfault fix (unloading libmpv while its threads ran), and native **ALAC** decoding (symphonia `alac`), so Apple Lossless `.m4a` no longer takes the fallback path at all. |
| 9 | Ctrl + wheel UI zoom | Fixed in Cued (round 1). |
| 8 | White window / headless video on Linux NVIDIA X11; Intel macOS 10.13 | Fixed upstream in 1.3.4 (alpha-less GL config fallback, `WEBKIT_DISABLE_DMABUF_RENDERER`, universal libmpv, minimum macOS 12), present in Cued. |

### Closed upstream issues — fixes verified present in Cued

#1 Preferences "Loading…" freeze / Space needing admin (1.1.5) · #2 visual
transitions, projector output, clip editing, camera input (1.2–1.3) · #3 media
preview / clip editor dock (1.3.0) · #4 fade-out at natural end (1.3.2) · #5
green tint with D3D11 hwdec, software-decode fallback (1.3.2) · #7 megathread
(1.3.4) · #10 PipeWire stutter and channel width (1.4.1) · #13 WebView CPU
(closed by reporter; the continuous-repaint fixes are present).

## Upstream pull requests

- **#17 Geometry and path fades** (dowd): **merged** (see above).
- **#6 MMC/MTC sync for an Akai MPC** (open since Aug 2026): **not merged.**
  Review findings:
  1. It changes behaviour for everyone: any MIDI trigger on CC30 stops firing
     its cue and becomes an MPC "group select".
  2. The MMC Locate decoder doesn't mask the SMPTE rate bits out of the hours
     byte, so at 25/30 fps the hours come out as 32+. The PR's own
     `locate_carries_rate_bits_in_hours` test expects the masked value.
  3. It vendors an unmodified copy of `coremidi` (~4,000 lines) via
     `[patch.crates-io]` for no functional change.

  **Ported in a safer form:** an opt-in *Obey MIDI Machine Control* setting
  (Preferences → MIDI Triggers, with a device ID) maps MMC Play / Deferred
  Play → GO, Stop → Stop All, Pause → Pause All, through the same path as the
  OSC commands. No CC is taken over, SysEx is only read when the setting is
  on, and Locate is ignored rather than half-implemented (seeking a whole
  show from MTC is a bigger design question).

## Round 4 — hardening

- **Script cues blocked in the engine until trusted.** Opening a workspace
  (or importing a QLab one) locks every Script cue *before* the file loads;
  the lock lifts only when the operator answers the trust prompt (or there's
  nothing to ask). A MIDI, timecode, OSC or hotkey trigger firing while the
  dialog is up now runs nothing and raises a health warning. Test:
  `script_lock_tests`.
- **OSC passcode** (Preferences → OSC). When set, a sender's commands are
  ignored until it sends `/connect <passcode>`; Cued answers
  `/reply/connect` with `ok` or `badpass` like QLab, compares in constant
  time, and forgets a sender after an hour of silence or `/disconnect`.
- **Website** (`site/`, deployed by the *Website* workflow to GitHub Pages):
  landing and download page, plus `privacy.html` rendered from PRIVACY.md at
  build time so the two can't drift. No external fonts, scripts or trackers.

## Round 5 — wall-clock triggers

- **Wall clock trigger** (Inspector → Triggers): start a cue at a time of
  day (24-hour `HH:MM:SS`, this computer's clock) on chosen weekdays. Matched
  in the backend event loop, so it works whatever window has focus. It fires
  on the crossing of the time; a time missed while the computer slept or
  skipped by a clock change (gap > 60 s, or time going backwards) is not
  fired late. Saved with the Cue List like the other triggers.
  Verified in the running app under Xvfb: a trigger set for 07:19:55 fired
  at 07:19:55.02. Tests: `show::wallclock`, `cue_list` roundtrip, UI time
  parsing.
- The time is a text field, not the native time picker: WebView2, WKWebView
  and WebKitGTK disagree on 12/24-hour display, and the native picker saved
  half-typed times.

- **OSC sessions survive Preferences → Apply.** Apply re-sent the OSC
  settings even when unchanged, and the server rebound its socket — dropping
  every passcode session mid-show. It now rebinds only when the port, the
  network interface or the on/off state changes; allow-list and passcode
  edits apply in place (a new passcode logs everyone out). Verified in the
  running app: connected, pressed Apply, the controller's next command was
  still accepted.

- **No audio dropout on Preferences → Apply.** Apply always reopened the
  audio stream, even when no audio setting changed. Running cues survived,
  but the output went silent for the reopen. The engine now keeps a healthy
  stream that is already on the applied config; a failed, fallen-back or
  silent engine is still reopened, so Apply still retries the device.
  *Not measured* — the build machine has no audio device; worth a listen on
  real hardware.

## Round 6 — PowerPoint

- **File → Import PowerPoint…** (.pptx, .ppt, .pptm, .ppsx, .pps): Cued asks
  the PowerPoint installed on the machine to render every slide, with its
  **transition and animations**, to a video, then appends one Group per
  slide: the slide's Video cue (holds its last frame) plus a Stop cue that
  removes the previous slide half a second later. Each slide's video opens on
  the previous slide's picture, so the transition plays out of the real
  previous slide, not from black. Click-triggered animations play in
  sequence, 1 s apart. Videos go in "<deck> (Cued slides)" next to the deck;
  the original file is never modified.
  Windows drives PowerPoint through COM (Windows PowerShell 5.1), macOS
  through AppleScript; other systems get a clear message.
- **PowerPoint cue** (Add cue → PowerPoint): Next, Previous, Go to slide N,
  First, Last, Start/End slide show, on a running PowerPoint (its own
  window, so animations are exactly PowerPoint's). Commands go through one
  persistent PowerShell (Windows) so GO never waits ~0.5 s for PowerShell
  to start; failures raise a health warning.
- **Not yet tested with real PowerPoint** — the build machine is Linux.
  Verified: command generation, exporter-output parsing, cue building
  through the real registry, the cue's Inspector, and the Linux error path in
  the running app. The macOS AppleScript side is the least certain (the
  PowerPoint for Mac dictionary is thinly documented).
- Also: the error toast said "Failed to load audio file" for every error
  (QLab import, Collect and Save…); it now shows what actually failed. The
  Script cue was missing from the new Add cue palette.

## Round 7 — Main / Backup redundancy

- **Preferences → Network → Backup machine**: one computer is the main,
  another a backup (same passcode on both; TCP port 53110 by default).
- **Edits** on the main reach the backup as a full snapshot within ~150 ms
  of any change (cues, triggers, patches, settings). Cues *playing* on the
  backup keep running through a snapshot; decoded audio is reused, so an edit
  never re-decodes the show.
- **Where we are**: GO (including go-to-cue and every trigger: timecode,
  MIDI, wall clock), Stop / Hard Stop / Pause / Resume, the Playhead and the
  active Cue List are mirrored as they happen. The backup's own GO and
  triggers are off while it follows (Stop still works), so nothing fires
  twice.
- **Media**: files the backup lacks or has an older copy of (size + mtime)
  are copied on a second connection, so a big video never delays a GO; they
  go to a local mirror folder and the cues are re-pointed. Only files the
  main's current show references can be requested.
- **Failover**: if the main is silent for 2.5 s the backup raises "Lost the
  main — this backup is now running the show on its own" and keeps going;
  it follows again when the main returns. A header pill shows the state
  (Main · backup connected / Backup · in sync / copying N files / main lost /
  in control) with **Take control** and **Follow the main again**.
- **Verified in the app** with two instances on one machine (main + backup
  over 127.0.0.1): added cues appeared on the backup immediately; GO on the
  main started the same cue on the backup at the same moment and moved both
  playheads; an audio file assigned on the main was copied to the backup
  byte-identical and its cue lost the missing-file warning; GO on the
  following backup was ignored; killing the main raised the takeover banner
  and re-enabled GO; Take control / Follow again worked. Found and fixed on
  the way: a startup panic (sync started before app state existed) and a
  race where a blocked network thread overwrote "In control".
- Not encrypted (plain TCP + passcode) — meant for a private show network.
  Both machines should run the same Cued version (checked) and ideally the
  same hardware (audio patches are mirrored as-is).

## Round 8 — show-control layout

- **Standby panel at the top**: a large GO, the standing-by cue's number and
  name in large type with its notes underneath, what is running, then Stop
  all / Pause all, the OSC / Lighting / Mixer buttons and the meters. Visible
  in Show Mode too. Replaces the bottom transport bar.
- **Inspector docked under the cue list** by default, wide and short: title
  and tabs on one row, sections flowing into side-by-side columns (never
  split). Height is draggable; View → "Inspector on the Right" restores the
  side panel.
- **Graphite dark theme** is now the default for new users: neutral greys so
  cue colours read true in a dark booth. Light, Navy and System remain.
- Conventions of show-control software (GO + standby at the top, list in the
  middle, inspector below); Cued keeps its own icons, colours and name.

## Round 9 — workspace polish (from QLab's documented layout)

Compared against QLab 5's documented workspace (masthead with GO, standby,
notes and toolbar; list columns status/type/number/name/target/pre-wait/
duration/post-wait/continue; inspector below; footer with Edit/Show, cue
count, warnings, inspector toggle). Same conventions, Cued's own visuals:

- One 16-px line icon set for every cue type (no more emoji), coloured by
  cue type, used in the list, inspector, palette, toolbar, active cues, cart
  and clip editor.
- Columns in that order; Name fills the spare width; status glyphs (green
  triangle playing, yellow bars paused, red X broken, warning triangle) and
  continue-mode glyphs; group disclosure triangle moved into the Name cell.
- Masthead row 2: grouped one-click cue toolbar (drag-to-insert kept) and
  "All cue types" search.
- Footer: Edit / Show, cue count, problems button, Preferences, Inspector.
  The header is now menus, title and sync status only.
- Room for the list: search bar hidden until Ctrl+F; inspector 290 px so the
  tallest section sits whole.

## Round 10 — matching QLab 5.6 features

New: **flagged cues** (yellow flag in the status column, Inspector checkbox,
right-click Flag/Unflag, "N flagged" in the footer; saved per Cue List);
**notes editable in the masthead** (click, type, Enter — focus is forced so
Space can never fall through to GO); **Edit → Paste Cue Properties…**
(Ctrl+Alt+V: timing, colour, notes, levels, fades, time/loops, output, picture
— only keys the target type has); **Edit → Find and Replace…** (Ctrl+H, names
and/or notes, one undo); **PJLink** in the Network cue (power, shutter, picture
mute, input, custom; MD5 password auth verified against the PJLink spec
example; Test send shows the projector's reply; failures raise a warning).

### Feature comparison with QLab 5.6 (Dec 2026)

| Area | QLab 5.6 | Cued |
|---|---|---|
| Cue types | 25 | All QLab types except Light dashboard-only features, plus PowerPoint |
| Audio | patches, level matrix, fades, slices/devamp, AU effects, Object Audio | patches, level matrix, fades + curves, slices/devamp, disk streaming; **no plug-in effects, no object/spatial audio** |
| Video | stages, geometry, path fades, Core Image effects, NDI, Syphon | outputs, layers + blend modes, geometry, path fades, camera, text; **no video effects, no NDI/Syphon** |
| Lighting | patch + large instrument library, dashboard | Art-Net/sACN, fixtures, groups, Light cues; **smaller library, no full dashboard** |
| Network | OSC/UDP/TCP, device definitions, PJLink, fadeable values | OSC, UDP text/hex, PJLink, MIDI/MSC/SysEx; **no TCP strings, no device library, no network fades** |
| Triggers | GO, hotkey, MIDI, timecode, wall clock | same, plus MMC transport |
| Workflow | flags, paste properties, find, renumber, templates, audition, load-to-time | flags, paste properties, find & replace, renumber; **no cue templates, audition or load-to-time yet** |
| Multi-machine | live collaboration, QLab Remote (iOS) | Main/Backup mirroring with failover; **no multi-editor collaboration, no phone remote** |
| Platforms | macOS only | Windows, macOS, Linux; free and open source |

## Known gaps vs QLab (not done yet)

- **QLab Target cues in *patch* mode**, which retarget an audio patch rather
  than a cue. Not supported.
- **MSC TIMED_GO** imports as GO, with a note.
- **QLab wall-clock triggers** aren't imported (the archive's key names
  aren't documented and no sample has been decoded). Cued now has its own
  wall-clock trigger, and the import report flags each QLab cue that had one
  so it can be set again.
- The new UI has been clicked through only on Linux (virtual display, no
  audio device); Windows and macOS still need a hands-on pass.

## Matching QLab 5 — round 2

- **Network cue over TCP** (text or hex bytes), sent off the GO path with a 3 s
  timeout, like QLab's TCP network messages.
- **Cue templates:** right-click a cue → *Use as Template for New … Cues*. New cues
  of that type start with its settings; name, number, notes, media file and
  targets are never copied. Templates are saved in the workspace.
- **Load to Time…:** park an audio, video or MIDI file cue paused at a point
  (`83`, `1:23.5`, `0:01:23`), then Resume plays from there.
- **Phone / tablet remote** (Preferences → Network → Phone remote): a small web
  page served by Cued itself, with no app to install. Passcode required; five
  wrong guesses lock an address out for 30 s. It is plain HTTP, so use it on the
  show network only.
- **Video colour effects:** brightness, contrast, saturation and hue per visual
  cue (Layer tab), applied in the compositor's GPU pass and live while playing.
  Checked against a CPU reference on a real output window.
- **Network fades:** tick "Fade the numbers to end values" on an OSC message and
  its int/float arguments ramp to the end values (linear or S-curve, 1–60 messages
  a second). The cue runs for the longest fade, pauses with Pause and holds the
  reached value on Stop. Checked on the wire: a 2 s Eos submaster fade arrived as
  62 messages going from 1.0 to exactly 0.0.
- **Device library:** Preferences → Network → OSC Patches → *Add from device
  library* creates a patch with the vendor's documented default port and a setup
  note; the message's *presets* menu then fills in common commands for that device.
- **Audition:** choose an audition output and level in Preferences → Audio; then
  right-click an audio cue → *Audition*. It plays on that device only, and the
  cue's state and the playhead are untouched. Unlike output patches, it never
  falls back to the main output: if the device is missing it stays silent and
  says why. Tested: the refusal paths and the no-fallback rule (with a control);
  real playback to a second device couldn't be heard in the build sandbox, which
  has no sound card.
- **Object audio:** Levels tab → *Object audio*. Drag the sound on a plan of the
  patch's speakers, with spread and (for stereo files) width. Cued computes the
  cue's level matrix by distance-based amplitude panning (DBAP), which works for
  any speaker arrangement and keeps total power constant, so moving it while the
  cue plays updates live. Speaker positions are saved on the output patch (*Move
  speakers* / *Reset layout*); without placed positions a patch uses stereo
  L/R or an even ring. Editing the matrix by hand turns the object off.
- **Spout / Syphon output:** Preferences → Outputs → *Send to other apps*. Each
  shared output appears in other software as "Cued – <output name>": the picture
  after overlays and before keystone, with the master fade. Frames are read back
  from the GPU through two pixel buffers, so the projector output doesn't wait.
  On Windows, Cued registers a Spout sender exactly as the Spout 2 SDK does
  (D3D11 shared texture, sender list, info map, access mutex, frame counter).
  On macOS it publishes through Syphon's own framework, built from a pinned
  upstream commit and bundled (and signed) in release builds.
  Tested: the tap on Linux (exact colour and orientation, projector unaffected).
  On the Windows CI runner, a receiver-side test opens the shared texture and
  gets the exact pixels back. On the macOS CI runner, a real Syphon client gets
  the exact pixels. Not yet tested with third-party apps (Resolume, OBS…) or on
  a GPU machine. NDI isn't built in, for GPL licensing reasons; NDI bridge apps
  can turn a Spout/Syphon source into NDI.
- **Audio plug-ins (CLAP):** Preferences → Audio → *Output Plug-ins*. Scan the
  system CLAP folders, add effects to the main output (outputs 1–2, before the
  master fader), reorder, bypass and adjust parameters live; the chain is saved
  with the show. Plug-ins run in a helper copy of Cued, not in the show process.
  The audio thread swaps blocks with it through shared memory and never waits
  (one buffer of delay). If a plug-in crashes or is too slow, the output plays
  dry, Cued says so, and *Restart plug-ins* brings the chain back. Scanning runs
  each file in its own helper. For safety, a show only loads plug-ins from the
  system plug-in folders; a show moved between machines finds them there by file
  name. Tested with a purpose-built test plug-in: processing, live parameters,
  bypass, a killed helper (audio continues dry, no waiting), scan isolation, and
  in the app (load, crash banner, restart). Not yet tried with commercial
  plug-ins, and real audio devices weren't available in the build sandbox. Per-cue/per-patch inserts are next.
- **VST3 plug-ins:** the same output inserts now take VST3 effects as well as
  CLAP. They live in the same crash-safe helper, and a chain can mix both
  formats. Covers single-component and separate-controller plug-ins (connected,
  with state passed to the controller), stereo buses and parameter changes
  (VST3's normalised 0–1 values). Scanning covers the standard VST3 folders.
  Tested with the test plug-in's VST3 class, directly and in a CLAP→VST3 chain
  inside the real helper (0.8 × 0.5 × 0.5 = 0.2), and in the app. Not yet tried
  with commercial VST3s; plug-in windows aren't shown yet.
- **Plug-in editors:** *Open editor* on an output insert shows the plug-in's own
  interface (CLAP and VST3) in a window owned by the helper process, so an
  editor crash can't take the show down either. The helper now runs plug-in
  main-thread work (loading, editors, parameters) on its own main thread, with
  audio on a separate thread that never takes a lock the editor holds. Tested
  under X11 with the test plug-in: real windows at the size each plug-in
  requests, handed to the plug-in, and closed cleanly; also from the app. On
  Linux, editors need X11 and `libxkbcommon-x11` (host timers and
  file-descriptor callbacks: added later, see below). Not yet
  tried with commercial plug-ins on Windows or macOS.
- **Effects on output patches and cues:** each output patch has an *Effects*
  button (Preferences → Audio → Output Patches) and audio cues have an
  *Effects* tab. A cue's effects come after its level and pan and feed its
  patch's effects (if any) and then the patch's channels. Patch effects work on
  the patch's first two channels. Effects buses keep running when nothing is
  playing, so tails ring out after a cue stops. (The first version's limits —
  one helper per chain, crosspoints and object audio bypassed, main device
  only — were lifted later, see below.) Tested: the mixer routes voices through a bus to the
  patch's channels (exact ×2 check), a real helper as a patch bus, and in the
  app (adding effects to a cue and a patch, a live parameter change saved on the
  cue, crash recovery bringing the chain back).
- **Fixed:** plug-in parameter values didn't load back from a saved or
  recovered show (JSON keys are strings; they're now read as numbers too).
- **Live collaboration:** Preferences → Network → *Backup and collaboration*
  has a new role, *Editing with the main*. Editors use the main's address and
  passcode (the same link as backups, protocol version 2: update every machine
  together). How it works:
  - An editor opens the main's show and copies its media (like a backup).
  - Each change on an editor is sent as only what changed: whole cues that
    changed, ids of removed cues, a cue list's order only when it was
    reordered, and settings per section. The main merges it into its running
    show without reloading it (undo history, playheads, playing cues and decoded
    audio are kept), and every machine gets the result.
  - Different cues edited at the same time both survive; the same cue edited at
    the same time: the later change wins. Cues someone else added keep their
    place.
  - A cue that is playing takes in other people's changes when it stops.
  - Files an editor adds are uploaded to the main into *Collaborator
    media/<editor>* beside the show (or Cued's settings folder for an unsaved
    show).
  - Editors play on their own; the main's GOs are not mirrored to them, and an
    editor's GO never plays on the main.
  - If the link drops, the editor keeps working; its changes are sent when the
    main is back. If the main comes back with another show (it restarted), the
    changes wait until it opens that show again (crash recovery).
  - The status pill shows who is editing.
  - Limits: a
    deleted cue list that is playing on the main is removed after it stops with
    the next edit; undo on an editor undoes its list as it was, including
    others' changes made since; video output screen settings are part of the
    show's preferences, so they travel too.
  - Tested: merge rules (unit tests: edits to different cues, same cue,
    concurrent adds and reorders, removal, skipped playing cues, settings and
    lists, path mapping, wire format, upload paths, kept changes); two Cued
    instances on one machine (main and editor): edits both ways, a cue added
    with the editor's own file (uploaded, hard-linked into the editor's mirror,
    not downloaded back), edits while the main was down (sent after it
    recovered its show), and a change to a running Wait cue held until it
    stopped. Not tested: separate computers over a real network, Windows and
    macOS.
- **Fixed:** an audio cue's "could not decode" warning now clears when the file
  later decodes (relinked, or copied in by sync).
- **Collaboration, refined:**
  - Same cue, different properties: both changes survive. Each changed cue,
    list setting and settings section travels with the version it was changed
    from, and the main merges property by property (Group children by id).
    Only the same property changed at once is decided by the later change.
  - Editors get the whole show once, then only what changed; an editor that
    misses a version asks for the whole show again.
  - Everyone's selected cue appears as a coloured name tag on that cue row, on
    the main and on every editor.
  - Tested: merge unit tests (different properties of one cue, Group
    children, settings), a delta that rebuilds the show exactly and is a small
    fraction of its size, and two instances (name tags both ways, an edit
    arriving through a delta).
- **Effects, refined:**
  - Cue effects sit between the cue and its routing: crosspoints and object
    audio apply after the effects. Patch effects process the patch's first
    two channels after everything is routed there (another patch sharing those
    channels goes through them too).
  - One helper process hosts every chain in the show (it restarts after a
    crash or a sample-rate change); each chain keeps its own exchange and
    audio thread.
  - Effects work on patches that play on other audio devices: each device's
    stream runs only its own buses. This also fixes a race: a second device's
    stream used to run the main device's buses and the main output's inserts.
  - Plug-in editors get host timers, file-descriptor watches (Unix) and
    main-thread callbacks (CLAP `timer-support`, `posix-fd-support`,
    `request_callback`; VST3 `IRunLoop` through the editor's frame), serviced
    by the helper's event loop.
  - Tested: the mixer with crosspoints through a cue bus, a patch bus in place,
    per-device bus lists, two chains in one helper, and the test plug-in's
    editors using a timer, a watched pipe and a callback (all fire; timers
    stop when the editor closes); in the app, a cue and a patch chain in one
    helper with the editor opening. Not tested: real second audio devices,
    commercial plug-ins' GUIs.
- **NDI® output (through the user's own NDI Runtime):** Preferences →
  Outputs → Send to other apps → *Also send as NDI®* (on Linux, *Send as
  NDI®*). Shared outputs then also go out as NDI sources named like the
  Spout/Syphon senders. Cued ships no NDI code or binaries: it loads the free
  NDI Runtime at run time if the user installed it (NDI Tools include it),
  which is NDI's documented route for open-source projects; the few C
  declarations are written in Cued (NDI's headers are MIT-licensed). Without
  the runtime the option explains where to get it. This also brings output
  sharing to Linux. About and the Outputs page carry NDI's trademark notice.
  Tested: a stand-in runtime library (test fixture) that records every call —
  names, frame size, byte order, stride, frame pixels — in a unit test and in
  the app (a white test pattern on the main output arrived as 1920×1080 RGBA
  frames). Not tested: the real NDI Runtime and NDI receivers.

## Security and robustness review (December 2026)

A full pass over every network listener, the Tauri command boundary, the
plug-in host, the file parsers and the unsafe code. Fixed:

- **Script cues from other machines.** A collaborator's edit or a sync
  snapshot that adds or changes a Script cue's command now blocks every Script
  cue and asks the operator, with the same "Allow Script cues?" dialog as
  opening a file. Before, anyone with the sync passcode could make the main
  run a program.
- **Files on the main's disk.** An editor can only point cues at files the show
  already uses or files it uploaded. Before, an editor could set a cue's path to
  any file on the main and then download it through the sync file channel.
- **Uploads** from an editor are capped (32 GB per file, 128 GB per session),
  and a failed upload no longer leaves a partial file behind.
- **Sync handshake:** before the passcode is checked only a small frame (16 KB)
  is read, and announced frame lengths are no longer allocated up front. Five
  wrong passcodes from an address lock it out for 60 s; at most 64 sync
  connections at once.
- **Phone remote:** request and header lines are bounded (8 KB), at most 32
  requests at once, the lockout table is bounded, and responses carry a strict
  Content-Security-Policy, `frame-ancestors 'none'` and `X-Frame-Options: DENY`.
- **OSC:** wrong `/connect` passcodes are rate-limited (10 per 10 s across all
  senders — UDP addresses can be forged, so not per address). Connected senders
  are unaffected.
- **Passcode comparison** no longer reveals the passcode's length through timing.
- **Plug-in output** is sanitised: NaN and infinity become silence and samples
  are limited to +18 dBFS, so a crashing plug-in cannot send a spike to the
  amplifiers. The audio exchange file is created fresh and private (0600).
- **Temp files:** the PCM cache folder is per user and checked to be a private
  folder this user owns before anything is written or swept there (on Linux the
  temp folder is shared between accounts); PowerPoint export scripts go in a
  fresh, unguessable folder.
- **MIDI files:** a file with an invalid SMPTE frame rate crashed the parser
  (found by the new fuzz tests); it is now rejected, and any other parser panic
  becomes an error.
- **Webview permissions:** the unused file-system plug-in permissions are gone
  from the app's capabilities (the frontend never used them).
- **Dependencies:** vite 7.3.8 and vitest 4.1.12 (`pnpm audit` clean); two
  yanked crates updated.

New tests: mutation fuzzing (`tests/robustness_fuzz_tests.rs`, deterministic,
`CUED_FUZZ_ITERS` to run longer) over show files with every cue type, garbled
show text, MIDI files, QLab files, the collaboration merge and the remote's
HTTP parser — 60,000 iterations each found only the MIDI crash above. Plus unit
tests for the lockouts, connection caps, bounded reads, pre-auth frame size,
plug-in output sanitising and the Script cue prompt rule.

**Sync mutual authentication (protocol version 3).** The passcode is no
longer sent at all: both sides exchange random nonces, the connecting machine
proves it knows the passcode with an HMAC-SHA-256 over both nonces and the
channel, and only then does the main prove the same back. A machine pretending
to be the main is refused ("the main could not prove it knows the passcode"),
and a listener never hands proofs to strangers. Every machine must run the
same Cued version (version 2 peers get a clear "version mismatch" message).

Still open: traffic after the handshake is not encrypted, and a weak passcode
can still be guessed offline by someone who records a handshake — use a long
passcode and keep sync on the show network. OSC over UDP trusts the sender's
address once it has connected, as QLab does.

**Files.** Show saves and the crash-recovery snapshot are flushed to disk
before they replace the previous file, so a power cut can't leave an empty
file. Machine settings (audio, OSC, sync, remote…) are written the same way,
and on Linux and macOS only your user account can read them — several hold
passcodes. The phone remote page was checked in a real browser (Chrome) with
its new security policy: sign-in, wrong passcode and the GO screen all work.
