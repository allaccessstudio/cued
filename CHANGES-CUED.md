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

## Known gaps vs QLab (not done yet)

- **QLab Target cues in *patch* mode**, which retarget an audio patch rather
  than a cue. Not supported.
- **MSC TIMED_GO** imports as GO, with a note.
- **QLab wall-clock triggers** aren't imported (Cued has no wall-clock trigger).
- The new UI hasn't been clicked through in a running desktop build yet.
