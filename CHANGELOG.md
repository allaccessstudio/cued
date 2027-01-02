# Changelog

Cued's changes relative to Inkue 1.4.1 are described in detail in
CHANGES-CUED.md; the upstream history is in PROGRESS.md.

## 1.5.76 (2027-01-02)

### New
- QLab import brings over MIDI fades (a fading Control Change, pressure or
  pitch bend message keeps its fade, end value and time).
- Ready-made network devices for L-ISA Controller (fire snapshots, master
  gain, source pan) and Ontime (start, pause, stop, load next/previous…).

## 1.5.75 (2027-01-02)

### Fixed
- A wipe or iris running at the same time as another crossfade on the same
  screen now keeps its shape, instead of turning into a plain dissolve.

### Maintenance
- Updated thiserror and plist (minor versions).

## 1.5.74 (2027-01-02)

### New
- MIDI fades, as in QLab: a Control Change, pressure or pitch bend message
  can fade its value to an end value over a time you set (linear or S-curve).
  The MIDI Cue runs for the fade; pausing holds the value, stopping keeps the
  value it reached.

### Fixed
- A Text cue showing a live clock inside a paused Group kept showing the
  time it was paused at; its clock now keeps running, as it already did
  outside a Group.

## 1.5.73 (2027-01-02)

### New (QLab 5.6)
- The Mixer's meter for a muted or soloed-away patch turns grey and keeps
  showing what the patch would play, instead of going blank.
- File → Open Recent has a Reveal in Finder / Show in File Explorer / Show in
  File Manager submenu, and right-clicking a cue with a media file can show
  that file too.
- MIDI trigger fields: leaving a note, value or channel field empty (or typing
  something that isn't a number) now means "any", instead of 0.
- More ready-made network devices: WATCHOUT 7 (OSC), RME TotalMix FX, Hog 4
  and Meyer Sound GALAXY.

## 1.5.72 (2027-01-01)

### Maintenance
- Updated dependencies: rustls 0.23.49, uuid 1.30, thiserror 2.0.24,
  ringbuf 0.6.1, plist 1.11, libc 0.2.192, the time library jiff 1.2, and the
  interface's build tools. The pin on iana-time-zone is gone (nothing needs it
  now that chrono is out).

## 1.5.71 (2026-12-28)

### Added
- **More video effects** (Layer tab): Sepia, Posterize, Pixelate and
  Vignette, alongside brightness, contrast, saturation, hue, gamma, blur,
  invert and keying.
- **Fade cues fade video effects**: turn on "Fade video effects" in a Fade
  cue and each target picture fades from the effects it has to the ones you
  set — blur a picture out of focus, drain its colour, close a vignette in.
  Switches (Invert, key on or off) change at the start of the fade; a key
  that turns on fades in from keying nothing.

## 1.5.70 (2026-12-28)

### Fixed
- **Long Auto-Continue chains run to the end**: a GO stopped after 1,000
  chained cues, taking them for a loop. Cued now stops a chain only when it
  really loops (comes back to a cue it already fired this GO), so a list of
  thousands of Auto-Continue cues runs through, and a real loop still stops
  at once.
- **More pictures at once**: each output now holds up to 16 pictures at
  the same time (was 8). If a show goes past that, the oldest picture is
  still taken off to make room, but now a banner says so instead of it
  vanishing silently.

## 1.5.69 (2026-12-28)

### Improved
- **Busy network ports recover by themselves**: if the phone remote's port
  is taken when Cued starts (another app, or an older Cued still quitting),
  Cued now keeps trying every 5 seconds instead of leaving the remote off
  until you restart. OSC already did this.
- **Port status in Preferences → Network**: OSC shows whether it's listening
  and, when another app has the port, why, with a **Retry now** button. The
  phone remote shows the same. A banner also says when a port is in use.

## 1.5.68 (2026-12-28)

### Improved
- **Large workspaces are much faster**: a 2,000-cue show opens about 8×
  faster, and GO, playback and scrolling no longer slow the interface down.
  The cue list now draws only the rows near the view, waveform thumbnails
  are read once per file and only when their row is on screen, and the
  window no longer redraws itself for every meter and timer update. Show
  mode also skips the cards out of view.

### Fixed
- **A paused Text cue's clock keeps running** (its countdown still holds).

## 1.5.67 (2026-12-27)

### Added
- **Start on the beat** (Triggers tab): give the cue list a tempo (BPM and
  beats a bar) and pick the music cue whose start is beat 1. A cue set to
  start on the next beat or bar then waits for it when GO lands on it, so a
  sting or a lighting hit falls on the music however early GO is pressed.
  While the music isn't playing, GO starts the cue at once.

### Fixed
- **Show Log**: cues that finish at once (Memo, Network…) fired by a
  trigger or Auto-Continue are now logged.

## 1.5.66 (2026-12-27)

### Added
- **Wipes and transitions for crossfades**: a Fade cue that crossfades into
  a picture can now wipe (left, right, up or down), open an iris from the
  centre, or open barn doors, as well as dissolve. Set the edge softness to
  taste.

### Fixed
- **Crossfades no longer dip**: the outgoing picture sometimes faded twice
  during a crossfade (its own fade on top of the dissolve), so the middle of
  the crossfade looked darker than either picture. It depended on timing;
  a cue set to act could be acted on a second time by the show's clock.

## 1.5.65 (2026-12-27)

### Added
- **Sound level trigger** (Triggers tab): start a cue when an input gets
  loud — a door slam, a clap, a drum hit. Pick an Input Patch (one channel or
  any), set the level with the slider while watching the live meter, and
  set how long it must be quiet before it can fire again, so one ringing
  sound fires the cue once.

## 1.5.64 (2026-12-27)

### Added
- **Video speed**: a Video cue's Time tab has a Speed setting (0.1–4×). The
  picture and its sound change speed together; the sound changes pitch,
  like tape. The cue's duration follows, so Auto-Follow and the remaining
  time are right.

## 1.5.63 (2026-12-27)

### Added
- **Show Log** (Window → Show Log): a timestamped record of every cue that
  started, ended, paused or resumed, and every Stop All and Panic, in this
  workspace since it opened. Save it as a CSV file for show reports.

## 1.5.62 (2026-12-27)

### Added
- **Live clocks and countdowns in Text cues**: put `{time}`, `{time:hm}`,
  `{time12}`, `{date}`, `{countdown:5:00}`, `{until:19:30}`, `{remaining}`
  or `{elapsed}` in the text and it updates while the cue shows. The Text
  tab has an "Insert live clock or countdown" menu. Countdowns stop at 0:00
  and hold while the cue is paused.

### Fixed
- **Braces in Text cues** now show as typed. Before, text in `{ }` vanished
  from the output.

## 1.5.61 (2026-12-27)

### Added
- **Mute and solo in the Mixer**: each Output Patch strip has M and S
  buttons. While any patch is soloed, only soloed patches are heard. Changes
  fade over 40 ms, so a mute doesn't click. Mute and solo are listening
  controls, so they are not saved: a show always opens with every patch on.
- **The Mixer by OSC**: `/cued/patch/{name}/mute`, `/solo` (1, 0, or no
  argument to toggle) and `/level {dB}`, for TouchOSC fader banks and
  remote main-volume control.

## 1.5.60 (2026-12-27)

### Fixed
- **Long videos stay in sync with their sound**: the picture and the sound
  run on different clocks, so over a long video they slowly drifted apart.
  Cued now watches the gap and speeds the picture up or slows it down by a
  tiny fraction of a percent, too small to see, so it keeps pace with the
  sound for the whole video. Loops, seeks and pauses are not mistaken for
  drift.

## 1.5.59 (2026-12-27)

### Fixed
- **Patch meters with several workspaces open**: each Output Patch now has a
  meter of its own across the whole machine. Before, the first patch of two
  open shows shared one meter (and the second, and so on), so the Mixer and
  Preferences could show one show's sound on the other's patch.
- **Meters can no longer crowd out a cue finishing**: if the show's event
  loop fell behind, level updates could fill the audio engine's message
  queue and drop the message that a cue had ended, leaving it shown as
  running. Levels now stop at half the queue; a meter skips a frame instead.

## 1.5.58 (2026-12-27)

### Added
- **Motion paths can scale and rotate** (as in QLab): a Fade cue's path axes
  can now drive Scale (a factor) and Rotation (degrees) as well as position —
  for example grow a picture while turning it. Switching what an axis drives
  keeps the drawn shape; the path editor shows a plain graph for those axes.

### Fixed
- **Letterbox and pillarbox bars hid the layers below.** A picture that
  doesn't fill the output (a 4:3 video on a 16:9 screen, a portrait photo)
  now shows the layers underneath in its bars, on every libmpv version: Cued
  reads where mpv put the picture and treats the rest as transparent, also
  while the layer moves, scales or turns.

## 1.5.57 (2026-12-27)

### Added
- **NDI sound**: a Camera cue with an NDI® source can play the source's
  sound too (Camera tab → *Play the source's sound*), through an Output
  Patch of your choice at its own volume, with a live meter. It is resampled
  to the audio device's rate when the source's differs.

### Fixed
- **Mic cues now play on their Output Patch's device.** They used to stay
  on the main audio device whatever the patch said; a second device now
  captures the input it needs. If the patch's device can't be opened the mic
  plays on the main output and a warning says so, as for other cues.
- **Mic cues in the mixer and meters**: the patch's fader and meter now
  include Mic cues, and the Mic tab has a live meter.
- **Timecode cues (LTC) play on their Output Patch's device** too.

## 1.5.56 (2026-12-27)

### Added
- **NDI® input on Camera cues** (as in QLab): Camera tab → Source → *NDI®*
  lists the NDI sources on the network (↺ looks again), or takes a source's
  name. The feed is a layer like any other camera — fades, geometry, blend
  modes and outputs all work. It uses the free NDI Runtime, which Cued finds
  if it is installed (the same one NDI output uses); without it the tab says
  so and links to the download.
  - If the source drops out, the last picture stays up and the feed carries
    on when the source comes back (NDI reconnects by itself). Stop works at
    once, even while waiting for a source.
  - Video only: a source's sound isn't played, and a source with
    transparency is shown without it.

## 1.5.55 (2026-12-26)

### Added
- **Live meters** (as in QLab 5.6): an audio cue's Levels tab and Time tab
  show its own output level while it plays — left and right, with peak hold
  and a clip light; grey when it isn't playing. Every output patch in
  Preferences → Audio has a meter too.
- **Import lighting fixtures from the Open Fixture Library**: Lighting →
  *Import fixture file…* reads any fixture downloaded from
  open-fixture-library.org (its "OFL JSON" file) — thousands of real
  instruments from Ayrton, Chauvet, ETC, Martin, Robe and others — and offers
  each of its modes to patch. Intensity, colour, pan and tilt channels are
  recognised; a fine channel straight after its coarse one makes a 16-bit
  parameter; LED bars and other pixel fixtures are expanded pixel by pixel.
  Checked against 125 real library files: every mode named like "24ch" came
  out exactly that many channels wide.
- **Eight more devices in the network device library**: grandMA3, ChamSys
  MagicQ, disguise, Bitfocus Companion, Ableton Live (AbletonOSC), REAPER,
  Ardour and Q-SYS (External Control Protocol over TCP), each with its
  documented default port and ready-made messages.

### Fixed
- **Lighting panel: Groups and the Dashboard didn't show a fixture you had
  just patched** until the panel was closed and reopened.

## 1.5.54 (2026-12-26)

Several workspaces, stage 3.

### Added
- **The phone remote can pick a workspace.** With more than one show open,
  the page shows a row of workspaces: *In front* (follows the window used
  last on the computer) or a particular show, which it then controls
  whatever is in front. If that show is closed, the page says so and goes
  back to *In front* — a GO is never sent to a different show.
- **OSC feedback can describe a particular workspace**: Preferences → OSC →
  Feedback → *Describes*. It is chosen by name, so it holds the next time the
  show is opened; while that show isn't open, feedback describes the one in
  front. Switching sends the new show's cue list, playhead and running cues
  straight away.

## 1.5.53 (2026-12-26)

Several workspaces, stage 2.

### Added
- **Every open workspace's outputs at once**: each show's extra video outputs
  and DMX universes are live together, and come and go as shows open and
  close. The main output's screen and alignment still come from the first
  open workspace with a show in it.
- **OSC to a particular workspace** (as in QLab): `/workspace/{id}/…` where
  `{id}` is the workspace's unique ID, its number or its name
  (`/workspace/Preshow/go`). `/workspaces` lists the open ones. Replies carry
  the full address asked and a `workspace_id`, as QLab's do; an unknown
  workspace gets an error reply.

### Fixed
- **Main/Backup sync could send the wrong show**: it followed the workspace in
  front, so clicking into a second show on the main machine would mirror that
  show onto the backup. Sync now always mirrors the first open workspace, and
  GO / Stop / Stop All from other workspaces are no longer sent to the backup
  (Panic still is).

## 1.5.52 (2026-12-26)

### Added
- **Several workspaces open at once, each in its own window** (as in QLab).
  Each has its own cue lists, Playhead, GO, undo and unsaved state; they all
  play through the same audio, video and lighting outputs.
  - **File → New** opens a new workspace in a new window ("Untitled 2"…).
  - **File → Open** / **Open Recent** opens the show in a new window — or in
    this one if it holds an empty, untouched workspace. A show that is already
    open just comes to the front.
  - **File → Close Workspace** closes this window (asking about unsaved
    changes first) and stops its cues; the other workspaces carry on. Quit
    closes every window, each with its own prompt.
  - **Window** menu lists the open workspaces; pick one to bring it forward.
  - Keyboard GO, Stop and the rest act on the window you are in. OSC without
    a workspace address, MIDI and timecode triggers, the phone remote and
    Main/Backup sync act on the workspace in front (the one used last).
  - **Panic** (Esc Esc) stops every open workspace — it cuts the outputs they
    share. **Stop All** stops only this workspace.
  - **Crash recovery** covers every open workspace: after a crash, Recover
    reopens each one with its unsaved work, the extra ones in their own
    windows.
  - Window titles show the workspace name (Windows / Linux).

### Known limits (next stages)
- Video outputs, screens and DMX outputs follow one workspace: the first
  open workspace with a show in it.
- OSC `/workspace/{id}/…` addressing of a particular workspace, and
  Main/Backup sync of more than the front workspace, are not in yet.

## 1.5.51 (2026-12-26)

### Added
- **2D paths on Network cues** (QLab 5.4), with **looping** (QLab 5.6). Under
  a message's fade, *Move two numbers along a 2D path*: pick the two
  arguments and their range, draw the path (click adds a point, drag moves,
  Alt-click inserts, Delete removes), and choose a smooth curve or straight
  lines. The two values start on the first point and end on the last, at
  constant speed, over the fade time. Other numbers in the message still
  ramp to their end values. With **Loop**, the path repeats until the cue is
  stopped (the cue then has no fixed length). It is the same path maths as a
  Fade cue's Path mode.
- **Bitfocus Companion module** (`integrations/companion-module-cued`) for
  Stream Deck and other surfaces. It has GO, GO from a cue, Stop / Hard stop
  / Pause / Resume all, Playhead next, previous and to a cue, per-cue start,
  stop, pause and resume, and any OSC command. Buttons can show the standby
  cue and what's running, and light up while cues run. It works over the
  network with Cued's OSC input (and its passcode). For Companion 4.3 or
  newer; load it as a developer module until it is in Companion's store.

## 1.5.50 (2026-12-26)

### Added
- **Window → Workspace Status**: one place that says whether the show is
  ready to run. It lists cues with problems, each Output Patch and whether
  its audio device is connected, each video output and whether its screen
  is there, OSC and MIDI inputs, Override Controls that are off, Always
  Audition, and Main / Backup sync. Click a line to go to the cue or the
  setting. It refreshes when devices change.
- **View → Black Out Desktop Backgrounds**: every screen except the one
  Cued's window is on shows black, so the audience never sees a desktop,
  icons or a notification between video cues. The black screens sit below
  the video outputs and ignore the mouse, so Space stays GO. Remembered on
  this computer.
- **Live fade preview** (Fade cue → Fade → Live preview): while a target is
  playing, it takes the level, pan and brightness you set as you change
  them. The fade still starts from wherever the target is when you GO.
- **Tools → Always Audition**: run the show with every cue's sound on the
  audition output (Preferences → Audio → Audition Output), not the show
  outputs. If the audition output can't be used the cue stays silent rather
  than play in the house. Pictures, lights and network still go out. It is
  always off when Cued starts, and a banner shows while it's on.

### Fixed
- **Preferences → Apply threw everything away if one part failed.** With an
  audio device unplugged, changing the theme (or anything else) did
  nothing. Each part now applies on its own, errors name the part, and the
  audio device is only re-sent when it changed, so Apply no longer restarts
  the audio engine for a theme change.
- **Light theme with the modern layout**: the standby card stayed dark, and
  pale cue-type icons (Text, Memo, Image, Group) were hard to see.
- Show Mode dims played cues once the Playhead has gone past the end.
- MIDI cues' type pill was drawn solid instead of tinted.

### Changed
- `windows-sys` 0.101 and `windows` 0.101 (Dependabot #61, #63).

## 1.5.49 (2026-12-26)

### Fixed
- **"1 problem" now says what the problem is.** Clicking it lists each cue
  that needs attention with the reason ("Group is empty", "Media file
  missing: intro.wav"); click one to select it. It opens any collapsed
  Group it sits in, scrolls to it and shows the Inspector. The flagged
  button does the same.
- The Inspector shows the selected cue's problem.
- **Show Mode: click any cue to stand it by**, including ones already
  played, then GO again. ↑ / ↓ move the Playhead there too.
- Show Mode lists empty Groups (they were left out) and writes each cue's
  problem on its card.
- **Back to the first cue** in the standby panel once the Playhead has
  passed the end of the list.
- A cue that finished straight after GO (an empty Group, for example) could
  stay "Running" for good, with a Stop button in Active cues. The reload
  after GO overwrote the newer "finished" state; it no longer does, and
  state changes now also reach cues inside Groups.
- ⌘↑ from the end of the list went to the first cue; it now goes to the
  last. Moving the Playhead also works when it sits inside a Group.

## 1.5.48 (2026-12-26)

### Changed
- **Menus are now the system's own.** On macOS they're in the menu bar at
  the top of the screen; on Windows and Linux they're in the window's menu
  bar (the main window now has the standard OS frame there). The File /
  Edit / View / Action buttons are gone from Cued's header.
- The menus are laid out like QLab's, with more in them:
  - **Cued** (macOS): About, Check for Updates, Settings, Services, Hide,
    Quit (⌘Q).
  - **File**: New, Open, **Open Recent** (submenu, with Clear Menu), Save,
    Save As, Collect and Save, Import QLab / PowerPoint, Check Workspace,
    Logs.
  - **Edit**: Undo / Redo, Copy, Paste, Paste Cue Properties, Duplicate,
    Delete, Select All, Find and Replace, Find, Move Up / Down, Group /
    Ungroup. On macOS the standard text items stay at the top so ⌘C / ⌘V
    work in text fields.
  - **Cues**: a New … Cue item for every cue type, grouped as in the Add
    palette.
  - **Tools**: Load to Time, Renumber, Delete Numbers, Clear All Numbers,
    Set Playhead to Selected, Record Cue Sequence, Jump to Targets,
    Highlight Related Cues.
  - **View**: Edit / Show Mode, Inspector (and on the right), Cue List Tabs,
    Active Cues strip, Search Bar, Classic Layout, Move Playhead to Next /
    Previous / Selected Cue, Output Surface.
  - **Window**: Minimize, Zoom, Full Screen (macOS), Mixer, OSC Monitor,
    Lighting, Override Controls, Logs.
  - **Help**: Cued Help, **Keyboard Shortcuts** (a new list of every key),
    Release Notes, Report a Problem.

### Fixed
- ⌘F (macOS) didn't open the cue search; only Ctrl+F did.

## 1.5.47 (2026-12-26)

### Added
- **Waveform column** in the cue list: every Audio Cue with a file shows its
  waveform, drawn from the real audio as soon as the file is decoded — when
  you add a file, change it, or open a workspace. While the cue plays, the
  part already heard is drawn brighter. Missing files show nothing. The
  column sits next to Name (right-click the header to hide it).
- OSC `/cue/{n}/fileTarget` (QLab): read a media cue's file, or send a path
  to point Audio, Video, Image and MIDI File cues at another file (needs
  "Allow editing" in OSC preferences).
- OSC reads: `percentActionElapsed`, `cueTargetNumber`, `hasFileTargets`,
  `hasCueTargets` and `flagged`.

### Fixed
- **File → Open Recent** replaced the open show without asking to save
  unsaved changes (and skipped the "before workspace closes" cue).
- OSC `isBroken` always answered false; it now reports a missing file.
- OSC cue dictionaries (`/cueLists`, `children`) always said
  `flagged: false`.

## 1.5.46 (2026-12-26)

### Changed — a modern main window
- **Standby sidebar:** GO, the cue standing by (with its notes, editable in
  place), Stop all / Pause all, the active cues as cards with time left and a
  progress bar (click the bar to seek, the square to stop), then the OSC /
  Lighting / Mixer buttons and the meters — all down the left, in Edit and
  Show Mode.
- The add-cue toolbar has its own row under the header; the header gains a
  wall clock and a **Panic** button (a fade like Esc; press twice quickly to
  cut instantly).
- New default dark palette: layered blue-black panels, the GO green as the
  one strong accent, and blue for selection so "selected" never reads as
  "standing by". The standby row is tinted green with an edge.
- Cue types show as tinted pills in the list; cell text is centred against
  them.
- The previous dark theme is still there as **Graphite** (Preferences →
  Display), and **View → Classic Layout** brings back the Standby panel
  across the top.

## 1.5.45 (2026-12-26)

### Added
- **Action → Record Cue Sequence** (QLab's Tools menu): run the show with GO
  — from the GO button, the keyboard, OSC, MIDI or a hotkey — and Cued notes
  each GO's cue and timing. **Finish** (in the red banner, or the Action menu)
  adds a Group of Start Cues with Pre-Waits matching your timing, so one GO
  replays the sequence; **Cancel** throws it away. Cues your GOs chained by
  Auto-Continue / Auto-Follow chain again on replay.

### Fixed
- Stop, Devamp, Fade and Command cues (Start, Pause, Resume, Load, Reset,
  Goto, Arm, Disarm, Target) did nothing inside a Group — they only acted
  when a GO landed on them directly. They now act wherever they are started.
- Stop, Devamp and Command cues ignored their Pre-Wait and acted at once.
  They now wait it out (showing as running), as Fade cues already did.

## 1.5.44 (2026-12-26)

### Added
- **View → Override Controls** (QLab's Override Controls window): switch
  off MIDI input, OSC input, timecode input, MIDI output, Network output,
  Light output or Timecode output without editing a cue — for a desk that's
  misbehaving, or to stop Cued driving the lights during a focus. Every
  switch is back on when Cued starts, and a banner names whatever is off,
  with a button back to the panel.
  - Light output off sends no DMX, so the rig holds its last look.
  - Timecode input off still follows the clock, so nothing fires in a burst
    when it comes back on.
  - MIDI output off still sends note-offs and all-notes-off, so a note
    can't hang.
  - LTC output off sends silence, so receivers drop lock instead of
    chasing a stale time.
- **View → Highlight Related Cues** (QLab's Tools menu): with a cue
  selected, the cues it acts on and the Fade / Stop / Devamp cues that act on
  it are outlined.

## 1.5.43 (2026-12-26)

### Added (QLab 5 General settings and Tools menu)
- **Preferences → General**, saved with the workspace like QLab's:
  - **Require Key Up Before Next GO** (on): holding the space bar fires one
    GO instead of one per key repeat.
  - **When Workspace Opens, Start Cue** / **Before Workspace Closes, Start
    Cue**: a cue number, searched in every cue list. The close cue runs when
    you open another workspace, start a new one or quit, after any save
    prompt, with half a second for its OSC / MIDI / DMX to go out.
  - **Auto-Number New Cues with increment** (on, 1): a new cue takes the
    highest number plus the increment (10 → 20, 1 → 1.1 with 0.1); off
    leaves new cues unnumbered.
  - **Lock Playhead to Selection** (on, as before): turn it off to click and
    edit cues without moving the Playhead.
- **Action → Delete Numbers of Selected Cues** and **Action → Jump to
  Selected Cues' Targets** (selects what the selected Fade / Stop / Devamp
  cues act on).

### Fixed
- The Preferences window and the main window kept the previous workspace's
  settings after you opened another workspace or started a new one, so
  Apply could write the old show's settings into the new one. They now
  reload whenever the workspace changes.
- The Inspector kept showing a cue's old number after Renumber or Clear
  Numbers from the Action menu (and could save it back).

## 1.5.42 (2026-12-25)

### Changed
- First release signed with Cued's updater key: from this version, Cued
  installs updates through the signed updater and checks each download's
  signature before installing (falling back to the GitHub checksum update
  where the signed feed doesn't cover how Cued was installed).

## 1.5.41 (2026-12-25)

### Changed
- Cued now has its own updater signing key. Once the key is added to the
  release workflow, releases are signed and Cued installs them through the
  signed updater, checking each download's signature before installing.
  Until then, or when a release has no signed feed, updates come from
  GitHub releases as in 1.5.40.

## 1.5.40 (2026-12-25)

### Added
- Check for and install updates from inside Cued: **File → Check for
  Updates…** (and the button in About) asks GitHub for the latest release.
  When there is a newer one, Cued shows its notes and **Install & Restart**
  downloads the right file for this computer to Downloads, checks it against
  the release's SHA-256 checksums, and installs it: an AppImage is replaced
  and restarted, the Windows installer runs and Cued closes, and a .deb or
  .rpm opens in your system's installer. macOS has no published build yet,
  so there it links to the release page.
- Cued checks once when it starts (production builds, 5 s after launch,
  silently if there's no network). Turn this off in About with **Check for
  updates when Cued starts**.

## 1.5.39 (2026-12-25)

### Added
- Output faders for Audio and Video cues: a new **Out** row under the Level
  Matrix sets a level for each patch output, added to every crosspoint in
  that column (−60 dB crosspoints stay silent; results cap at +12 dB).
  Saved with the cue and applied at GO and live while the cue plays.
- OSC `/cue/{number}/sliderLevel {n} {dB}` (and `sliderLevel/{n}`) for
  n ≥ 1 sets output fader n, as in QLab; `-inf` is silent. Add `/live` to
  change only the playing cue. These need the cue to use a Level Matrix.

## 1.5.38 (2026-12-25)

### Added
- OSC `/cue/{number}/translation {x} {y}` (and `translation/x`,
  `translation/y`) moves a Video, Image or Camera cue's picture, in output
  pixels from the centre with y up, as in QLab. Add `/live` to move the
  playing picture without editing the cue. While the cue is on the output,
  pixels are measured against the picture as drawn; otherwise against the
  main output's size × the cue's scale.

### Fixed
- After an OSC `rate/live` change, an Audio cue's elapsed and remaining
  time now follow the new speed (they kept counting at the saved rate).
- PROGRESS.md listed hotkey and wall-clock triggers as missing; both exist.

## 1.5.37 (2026-12-23)

### Added
- OSC `/cue/{number}/scale {x} {y}` sets a Video, Image or Camera cue's
  scale (1 = 100 %), and `/cue/{number}/scale/live {x} {y}` changes it on
  a playing cue without editing it, using QLab's addresses. Cued scales
  uniformly, so these apply when x and y are equal (or one value is
  given); different x and y are ignored.

## 1.5.36 (2026-12-23)

### Fixed
- Typing a negative or decimal number into a number field (level-matrix
  cells, levels, offsets…) no longer loses the minus sign or the decimal
  point. Fields that save as you type used to turn a half-typed "-" or "1."
  into 0 straight away, so "-6" came out as 6. The field now keeps what
  you type until it's a complete number, and still shows the corrected
  value when a field clamps it (e.g. 200 in a 0–127 field).

## 1.5.35 (2026-12-23)

### Changed
- No unmaintained crates left: `cargo audit` is now clean, with no
  warnings at all.
  - Links (About box, NDI download page) open through the `open` crate
    in a small built-in command that only accepts `http`/`https` URLs,
    instead of tauri-plugin-opener. On Linux that plugin pulled in zbus
    5, whose `zvariant`, `zvariant_derive` and `zbus_names` are
    unmaintained (RUSTSEC-2026-0370/0371/0372); about 400 lines leave
    Cargo.lock.
  - winit no longer draws Wayland title-bar text with ab_glyph, which
    used the unmaintained `ttf-parser` (RUSTSEC-2026-0192). Wayland
    windows keep their decorations, without the title text; output
    windows are normally fullscreen and undecorated anyway. X11, Windows
    and macOS are unaffected.
- THIRD_PARTY_NOTICES.md: the Rust crate list is regenerated from the
  current lockfile.

## 1.5.34 (2026-12-23)

### Changed
- Dates and times now use `jiff` instead of `chrono`, which RustSec marks
  unmaintained (RUSTSEC-2026-0543); `chrono` is gone from the build
  entirely. Workspace files are unchanged: dates written by older
  versions load as before (tested), and new ones are written in the same
  RFC 3339 form. Wall-clock triggers and log timestamps behave the same.

## 1.5.33 (2026-12-23)

### Added
- OSC `/cue/{number}/rate/live {0.03–33}` changes a playing Audio cue's
  speed on the fly, and `/cue/{number}/opacity/live {0–1}` a playing
  Video, Image or Camera cue's opacity — like QLab, without editing the
  cue (no undo step, not saved). Both count as running the show for OSC
  permissions. While the rate is changed live, the cue's elapsed/remaining
  display still counts at the saved rate.

## 1.5.32 (2026-12-23)

### Added
- OSC `/cue/{number}/sliderLevel/live 0 {dB}` (or `sliderLevel/0/live
  {dB}`) changes a playing cue's main level on the fly without editing the
  cue — no undo step, not saved — as in QLab. It counts as running the
  show for OSC permissions. It reuses the inspector's live-slider path;
  it hasn't been heard on real audio hardware yet.

## 1.5.31 (2026-12-22)

### Added
- More QLab OSC cue edits (need "Edit cues" permission):
  `/cue/{number}/sliderLevel 0 {dB}` (or `sliderLevel/0`, `level 0 0`,
  `level/0/0`; `-inf` allowed) for the main level, `rate {0.03–33}`,
  `playCount {n}`, `infiniteLoop {0/1}`, `startTime {s}`, `endTime {s}`,
  `duration {s}` (Fade and Wait cues) and `opacity {0–1}`. Per-output
  slider levels aren't mapped yet; those messages are ignored.

## 1.5.30 (2026-12-22)

### Added
- OSC permissions (Preferences → OSC → "OSC may"), like QLab's passcode
  permissions: allow or refuse **running the show** (GO, stop, start a
  cue…) and **editing cues** (name, waits, arm, colour…) over OSC.
  Reading is always allowed. A refused message gets a `denied` reply and
  is logged. Both are on by default, so existing setups behave as before.
- OSC reads of `/cue/selected/...` now answer for the cues selected in
  the window (an array when several are selected).

## 1.5.29 (2026-12-22)

### Added
- OSC can edit cues the QLab way: `/cue/{number}/name {text}`, `number`,
  `notes`, `preWait {seconds}`, `postWait {seconds}`,
  `continueMode {0/1/2}` and `colorName {red…}`. `{number}` can also be
  `selected`, `playhead` or `active`. Each edit is undoable like one made
  in the inspector.

## 1.5.28 (2026-12-22)

### Added
- QLab-style OSC reads, so controllers and remote apps can show what Cued
  is doing. Send the address with no argument and Cued answers
  `/reply/...` with JSON (`status: "error"` for an unknown cue):
  - `/cue/{number}/name`, `number`, `displayName`, `notes`, `uniqueID`,
    `type`, `colorName`, `armed`, `isRunning`, `isPaused`, `preWait`,
    `postWait`, `duration`, `actionElapsed`, `continueMode`, `pathLoop`,
    `pathSmooth`, `children` — `{number}` can also be `playhead` or
    `active` (one value per running or paused cue).
  - `/cueLists`, `/runningCues`, `/runningOrPausedCues`, `/playhead`.

## 1.5.27 (2026-12-22)

### Added
- OSC `/cue/{number}/pathLoop {0/1}` and `/cue/{number}/pathSmooth {0/1}`
  set a Fade cue's path Loop and Smooth checkboxes, with QLab 5.6's
  addresses. They apply to Fade cues in Path mode and are ignored
  otherwise.

### Internal
- The intermittent macOS CI crash (SIGSEGV as the test process exited)
  came right after the one test that opens a real MIDI client. That test
  now runs on Linux and Windows only.

## 1.5.26 (2026-12-22)

### Fixed
- Starting one specific Network or Light cue — OSC `/cue/{n}/start` or
  `/go {n}`, the phone remote, or GO from a chosen cue — sent nothing,
  because the cue couldn't see the workspace's network patches or
  fixtures. Plain GO was not affected. Resume, seek and load-to-time had
  the same gap and are fixed too.

### Added
- Output masks (Preferences → Display / each output → Mask): a PNG
  stretched over the output after the corner pin and edge blend; white
  shows the picture, black or transparent hides it, greys feather.
- Everything Network cues send now goes to the log file and appears in
  the OSC Monitor in blue with its destination (QLab 5.5 "log all OSC
  output"). Fades log their first and last values, not every frame.
- MIDI triggers can fire on **any** note / controller / program number
  (QLab 5.6's "any" byte), still filtered by type and channel.
- Paste Cue Properties: fade paths between Fade cues (QLab 5.6), Text
  cue font/colour/outline/shadow, and level-matrix gangs. Picture
  geometry no longer pastes between a Fade cue and a Video cue, where it
  means different things.

## 1.5.25 (2026-12-22)

### Changed
- OSC `/cue/{number}/start` (and `/cue/start {number}`) now starts the cue
  without moving the playhead, as in QLab. `/go {number}` still GOes from
  that cue and moves the playhead on.

## 1.5.24 (2026-12-22)

### Added
- Network/OSC cues show where they send in the Target column — the
  patch name and address (e.g. "QLab  /go"), with "+N" for more messages.
- The phone remote can switch cue lists: when a workspace has more than
  one, they appear as buttons above the standby cue.

## 1.5.23 (2026-12-21)

### Added
- Edge blending for overlapping projectors (Preferences → Display, and
  each extra output's settings → Edge Blend): a soft edge on the left,
  right, top and/or bottom of the picture with adjustable width and gamma,
  drawn after the corner-pin warp on the projector's own raster. Two
  projectors blended over the same overlap add up to even light. Saved
  with the workspace; existing shows are unchanged.

## 1.5.22 (2026-12-21)

### Added
- Ganged level-matrix columns (Levels tab → Level Matrix → Gang row), as
  in QLab: give output columns the same letter and changing one crosspoint
  moves the others in that row by the same number of dB, live while the
  cue plays. Silent crosspoints stay silent. Saved with the cue.

## 1.5.21 (2026-12-21)

### Added
- Timeline for Simultaneous groups (Group tab → Timeline). Each child is a
  bar that starts at its pre-wait and runs for its length; drag a bar to
  move when it starts (snaps to 0.1 s, Shift for fine moves), double-click
  to select that cue. Like QLab's timeline groups.

## 1.5.20 (2026-12-21)

### Added
- Video effects for Video, Image and Camera cues (Layer tab → Effects),
  on top of the existing brightness / contrast / saturation / hue:
  gamma, invert, blur, and a chroma key (green/blue screen, any key
  colour) or luma key (cuts dark areas — white graphics on black), each
  with threshold and softness. All are drawn on the GPU and change live.
- Text cues: adjustable outline (width, colour) and drop shadow (colour,
  opacity, offset, blur), as in QLab 5.5. Existing Text cues keep their
  current look.
- If the OSC port is taken by another app (often QLab itself, on 53000),
  a banner now says so; Cued keeps retrying every 5 seconds and the banner
  clears once it's listening (like QLab 5.6's "Network Port In Use").

## 1.5.19 (2026-12-21)

### Added
- QLab-compatible OSC. Controllers and apps built for QLab 5 can drive
  Cued without changes (set Cued's OSC port to 53000 if they can't be
  pointed elsewhere). The `/workspace/{id}` prefix is optional.
  - Workspace: `/go`, `/go {number}`, `/stop`, `/panic`, `/hardStop`,
    `/pause`, `/resume`, `/playhead/next|previous|{number}`,
    `/select/...`.
  - Per cue: `/cue/{number}/start|stop|hardStop|pause|resume|togglePause`,
    `loadAt {seconds}` and `armed {0/1}`. The number can also be
    `selected`, `playhead` or `active`, and cues inside groups are found.
  - `/thump` and `/version` answer with QLab-style `/reply/...` JSON, and
    `/version` works before the passcode is given, as in QLab.
- Running Playlist groups mark the child they will play next (QLab 5.5).
- Move cues up or down one place with Alt+↑ / Alt+↓, also in the Edit
  menu (QLab 5.5).

## 1.5.18 (2026-12-20)

### Changed
- glow (the OpenGL wrapper behind the video outputs) updated from 0.13 to
  0.18. It had been held back after a black-video test result that turned
  out to be the software-OpenGL problem fixed in 1.5.17; with that fix,
  video played in 8 of 8 test runs on glow 0.18.

## 1.5.17 (2026-12-20)

### Fixed
- On computers drawing with software OpenGL (no graphics driver — virtual
  machines, remote desktops, Mesa llvmpipe), the first video cue after
  opening a show often played as a black picture. Cued now detects a
  software renderer and uses simpler (bilinear) video scaling there, which
  also uses far less CPU. Machines with a real graphics card are unchanged.

## 1.5.16 (2026-12-19)

### Fixed
- Art-Net could not reach a node's first universe. Art-Net counts universes
  from 0 (QLab and most nodes default to 0), but Cued sent universe N to
  Art-Net universe N and universes start at 1, so universe 0 was
  unreachable. Each Art-Net output now has an Art-Net universe ("→ AN") in
  the Lighting panel; switching an output to Art-Net sets it to the Cued
  universe minus one. Outputs saved before keep sending where they did.
- The universe number in the Lighting panel's outputs row was squeezed to
  nothing and unreadable.

## 1.5.15 (2026-12-19)

### Changed
- Phone/tablet remote: disabled cues are shown struck through (GO skips
  them), so the list matches what will actually happen.

### Fixed
- Counts read "0 error", "1 cue need attention" and similar. Check
  Workspace, the problems badge, the Logs window, the cue target search and
  the ASIO pair count now use the right singular/plural.

## 1.5.14 (2026-12-18)

### Security
- Windows: the bundled video engine (libmpv) is updated from the 12 April
  2026 build to the 8 November 2026 build (mpv 0.42.0, FFmpeg commit
  1ddef7d76 of 7 November). The old build's FFmpeg predates the fixes for
  several crafted-media-file vulnerabilities, including CVE-2026-8461
  (MagicYUV heap overflow, possible code execution, CVSS 8.8),
  CVE-2026-125267 (APAC heap overflow), CVE-2026-30997 (AV1 out-of-bounds
  read), CVE-2026-125251 (VVC reference-list overflow) and CVE-2026-145314
  (MPEG-1/2 decoder heap overflow), plus the Musepack SV7 and CamStudio
  read fixes. FFmpeg fixes made after 7 November are not in any Windows
  build yet; the pin will move when a newer one is published. Linux uses the
  system's libmpv, so keep the distribution's packages updated.
- The GPL source attached to each release now names the exact FFmpeg commit
  inside the bundled DLL (it was approximated by build date).
- owned_ttf_parser 0.25.1 was yanked; updated to 0.25.3 (with ab_glyph 0.2.33).

### Changed
- Dependency updates: tauri 2.13.1 and its crates, the Rust minor group, vite
  8.4.3, @tauri-apps/cli 2.13.1, @types/react.

## 1.5.13 (2026-12-18)

### Changed
- Dependency updates: serde, chrono and socket2 (minor), if-addrs 0.16,
  vite and the Space Grotesk font package.
- glow (the OpenGL wrapper used by the video outputs) stays on 0.13 for now:
  0.18 built, but video layers went black in one hidden-then-shown output
  test on Linux.

## 1.5.12 (2026-12-17)

### Changed
- Show mode has cue list tabs when the workspace has more than one list, so
  you can move from Act 1 to Act 2 without going back to Edit mode. They
  only switch lists; adding, renaming and removing stay in Edit mode.
- Opening a show that was saved with the playhead past the end (after a
  run) now stands by on the first cue instead of "End of the cue list".
  Crash recovery and sync still keep the exact playhead.

## 1.5.11 (2026-12-12)

### Fixed
- Auto-Continue with a post-wait did nothing when the cue finished before
  its post-wait ran out — every Memo, OSC, Stop or other instant cue, and
  any short cue with a longer post-wait. The chain silently stopped there.
  The post-wait now counts from GO, as in QLab, whether or not the cue is
  still playing.
- Stop All (and stopping the cue) now cancels a chain that is still
  counting down a post-wait. Before, an Auto-Follow with a post-wait could
  fire the next cue after Stop All.
- A Memo or other instant cue fired by an Auto-Continue/Auto-Follow chain
  stayed stuck on "RUNNING" in Active Cues.
- When a chain ran to the end of the list, the GO panel kept showing the
  last cue as next.

## 1.5.10 (2026-12-12)

### Fixed
- Undo or redo while cues were playing reset those cues to standby while
  their sound and pictures carried on, so they vanished from Active Cues and
  could no longer be stopped or faded. Playing cues now keep running through
  undo/redo (their own settings change back once they stop); a playing cue
  whose creation is undone is stopped.
- Media in a folder next to the workspace's folder (for example
  `Show/Workspace/show.cued` with `Show/Audio/`) was saved with absolute
  paths, so the show broke when the folder was copied to another machine.
  It is now saved as `../Audio/…`. Media further away still saves absolute.

### Changed
- After a QLab import, Save As starts in the QLab workspace's folder.

## 1.5.9 (2026-12-12)

### Fixed
- Clicking a disabled cue's cart tile (or firing a disabled cue from a
  hotkey, MIDI or OSC trigger) started the cue after it. A disabled cue
  now does nothing when fired directly.
- The Active Cues panel's stop and pause buttons did nothing for a cue
  inside a group. They now work on grouped cues too.
- Stopping a group could leave its running child stuck on "RUNNING 0:00"
  in the Active Cues panel.
- The Inspector could show the previous cue's fields under the new cue's
  name when you clicked quickly between cues.

### Changed
- The Target column shows what Fade, Stop, Devamp and Command cues act on
  (the target's cue number, or its name), as QLab does. It follows
  renumbering.
- Cart tiles: firing a tile also selects it, so the Inspector shows it;
  right-click selects a tile without firing it. Selected, disabled and
  broken (missing media) tiles are now marked.

## 1.5.8 (2026-12-11)

### Fixed
- Linux: a plug-in's editor window showed leftover screen contents until the
  plug-in drew (or for good, where it never fills the window). It now has a
  plain dark background. Checked in a running build with a test plug-in.

## 1.5.7 (2026-12-11)

### Fixed
- Preferences no longer throws away unapplied changes without asking:
  Close, ✕, Escape or a click outside now ask "Discard changes?" when
  something was changed (and close straight away when nothing was).
- Escape in Preferences now also clears the output-timer preview, as Close
  does (it could stay on the output).
- Buttons standing on their own in panels (Scan for plug-ins, Open editor,
  plug-in Remove / Move, Reset colour, speaker layout) have an outline, so
  they no longer look like plain text; disabled ones look disabled.

## 1.5.6 (2026-12-11)

### Added
- NDI / Spout / Syphon without a window: a shared output now sends its
  picture even while the output window is hidden, so NDI-only setups need no
  projector or screen. A newly shared output sends a frame straight away so
  other apps list it before anything plays.

### Fixed
- An idle output window redrew nonstop (over 100 % CPU with software
  graphics): the on-output timer re-flagged the overlay on every tick even
  while off, and the static blackout curtain forced a redraw each pass. An
  idle output now uses no CPU.
- Other apps could be shown a stale picture: a shared output hands each frame
  over one pass late, so the last change (e.g. clearing a test pattern) never
  arrived. One extra pass now delivers it. Checked with a stand-in NDI
  runtime: white test pattern → white, cleared → black, idle → no frames.

### Changed
- actions/cache 6 and @vitejs/plugin-react 6.

## 1.5.5 (2026-12-10)

### Changed
- Tauri 2.13 and updated libraries (vite 8, vitest 5, sha2 0.11,
  libloading 0.9, base64 0.23).
- Preferences → Outputs: a shared output that isn't sending yet now says how
  to start it ("Starts when the output is shown (View → Output Surface)").

### Tested
- Audio plug-ins in a running build (Linux, test CLAP plug-in): scanning
  finds it, it can be added to the main output with its parameter slider,
  and its editor window opens.
- NDI in a running build (with a stand-in NDI runtime): with "Send as NDI"
  and the main output shared, frames are sent as soon as the output is shown.

## 1.5.4 (2026-12-08)

### Security
- serde_json 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650: stack overflow
  parsing untrusted JSON — Cued parses JSON from sync peers and the phone
  remote).

### Fixed
- Live collaboration: when an editor deleted the cue the main was standing
  by on, the main jumped to "End of the cue list" with cues still to run. It
  now moves to the next cue, as a local delete does. Cues an editor adds to
  an empty show (or after the end) put the main's playhead on them, as
  adding them locally does.
- The "Allow Script cues?" question for a Script cue added by another
  computer now says so (it talked about "this workspace"), shows "(no
  program set yet)" for an empty command, and reads correctly for one cue.

### Tested
- Live collaboration checked with two Cued instances (Linux): edits flow
  both ways, the editor's name tag shows on the cue it selected, and a Script
  cue added by the editor is blocked on the main until allowed.

## 1.5.3 (2026-12-07)

### Fixed
- A backup or editor with the wrong passcode showed "connecting…" forever
  once the main started ignoring it. It now shows why ("too many wrong
  passcodes — check the passcode"), and keeps showing a refusal through the
  retries until a connection works.

### Tested
- Main / backup sync checked end to end with two Cued instances (Linux):
  the backup follows edits and GO, a wrong passcode is refused with a clear
  message, and the backup takes over when the main is killed.

## 1.5.2 (2026-12-07)

### Fixed
- The "still loading — press GO again" notice covered the Stop All button.
  It now appears low in the window, clear of GO, Stop All and Pause All.
  (Checked in a running build with a 20-minute audio file still loading.)

## 1.5.1 (2026-12-04)

The first published Cued release. It contains everything under 1.5.0 and the
1.5.0 betas below; the highlights since Inkue 1.4.1:

### Highlights since Inkue 1.4.1
- **Live collaboration:** several computers edit the same show at once, with
  name tags showing who is on which cue.
- **Main / backup:** a backup mirrors every edit, GO and media file and takes
  over if the main stops responding. Sync never sends its passcode.
- **Audio plug-ins** (CLAP and VST3) on the main output, output patches and
  cues, hosted in a separate process so a crashing plug-in can't stop the show.
- **Send video to other apps:** Spout (Windows) and NDI® (every platform, with
  the free NDI Runtime installed).
- **Phone / tablet remote** with GO, Stop and the cue list.
- **More from QLab:** Target cues, hotkey and wall-clock triggers, MSC / SysEx,
  network cues, PJLink projector control, a broader QLab import.
- **PowerPoint** decks import as video cues; a cue drives a live slide show.
- Large shows stay responsive; saves are power-cut safe; a full security
  review (see CHANGES-CUED.md).

### Fixed
- GO never fails silently: if the cue at the playhead is still loading, or
  GO / Stop All returns an error, a short notice under the transport bar
  says what happened.

### Security
- OSC packets with bundles nested more than 16 deep are dropped before
  decoding (deep nesting can overflow the decoder's stack; today's 4 KB
  receive buffer already prevents it, this keeps it so).

## 1.5.0 (2026-12-04)

First stable Cued release: the 1.5.0 betas below, unchanged. Windows builds
are not code-signed yet and there is no macOS build until Apple signing is set
up; see the release notes for what has and hasn't been tested.

## 1.5.0-beta.2 (2026-12-04)

### Security
- Sync never sends the passcode: both machines prove they know it with a
  challenge-response, so a computer pretending to be the main is refused
  (sync protocol version 3 — update every machine).
- Settings files holding passcodes are readable only by your user account
  (Linux / macOS).

### Changed
- Dependency updates: windows-sys 0.61, md-5 0.11, tauri-action v1 and
  newer GitHub Pages actions.
- CI and release jobs have time limits and retry package downloads.

### Fixed
- Large shows: with 3,000 cues the standby display lagged up to a second
  after GO; unchanged rows are no longer re-rendered or re-laid-out
  (now about 0.2 s on a slow virtual display).
- A show whose saved playhead names a missing cue opened at "End of the cue
  list"; it now stands by on the first cue.
- Keyboard focus is visible on every button and control.
- Long File-menu entries were cut off ("Import QLab Workspace… (").
- Saves and the crash-recovery snapshot are flushed to disk before replacing
  the old file, so a power cut can't leave an empty show file.

## 1.5.0-beta.1 (2026-12-03)

### Added
- Target cue; hotkey triggers; MIDI cue MSC / SysEx / pitch bend / pressure;
  Network cue UDP text / hex; Ctrl/Cmd+wheel UI zoom.
- QLab import: Light cues → fixtures + Light cues, Target cues, fade curve
  shapes, MIDI and hotkey triggers, MSC/SysEx, UDP network cues.
- Microsoft Store (MSIX) build without self-updater; macOS hardened runtime +
  entitlements + dylib signing for notarization.
- Script-cue trust prompt when opening a workspace; Script cues are blocked
  in the engine until it is answered.
- Long audio files stream from a memory-mapped disk cache instead of RAM.
- OSC passcode (`/connect <passcode>`, QLab-compatible).
- Opt-in MIDI Machine Control transport (Play / Stop / Pause).
- Wall clock trigger: start a cue at a time of day on chosen weekdays.
- Network cue TCP text / hex; PJLink projector control.
- Cue templates per cue type (right-click → Use as Template for New … Cues).
- Load to Time… for audio, video and MIDI file cues.
- Phone / tablet remote: a passcode-protected web page with GO, Stop, Pause,
  the standby cue and its notes, and the cue list.
- Audio plug-ins (CLAP and VST3) on the main output, output patches (on any audio device) and cues, with the plug-ins' own editor windows; cue effects keep crosspoints and object audio; all plug-ins run in one separate process so a
  crashing plug-in can't stop the show (Preferences → Audio → Output Plug-ins).
- Send outputs to other apps: Spout on Windows, Syphon on macOS
  (Preferences → Outputs → Send to other apps), and NDI® on every platform
  when the free NDI Runtime is installed.
- Object audio: drag an audio cue's sound around a plan of the speakers
  (distance-based panning for any layout); moves live while playing.
- Audition: right-click an audio cue → Audition plays it on a separate
  audition output (e.g. headphones), never the show output.
- Network fades: an OSC message ramps its numbers to end values over a time
  (linear or S-curve, 1–60 messages a second); the cue runs for the fade.
- Network device library: patches and ready-made messages for QLab, ETC Eos,
  X32/M32, Resolume, Millumin, WATCHOUT and PJLink projectors.
- Video colour effects per layer: brightness, contrast, saturation, hue
  (GPU, live).
- PowerPoint: import a deck as video cues with transitions and animations
  (rendered by PowerPoint), and a PowerPoint cue that drives a live slide show.
- Flagged cues, notes editable in the standby area, Paste Cue Properties,
  Find and Replace, and PJLink projector control in Network cues.
- Main / Backup redundancy: a backup mirrors every edit, GO, the playhead and
  the media files live, and takes over if the main goes silent.
- Live collaboration: other computers can edit the main's show at the same
  time ("Editing with the main" in Preferences → Network). Changes from anyone
  reach everyone within a moment, cue by cue; media added by an editor is
  copied to the main. Editors play on their own. Edits merge property by
  property, and name tags show who is on which cue.
- Cleaner interface: one-row header with an Add cue palette, "Next on GO" in
  the transport, sentence-case labels.
- Project website with download links and the privacy policy.

### Changed
- Renamed to Cued (`.inkue` files and `/inkue/` OSC still accepted).
- UI font bundled instead of loaded from Google Fonts.
- Content-Security-Policy enabled for the interface.
- Dependency updates clearing 16 RustSec advisories; ringbuf 0.5.

### Fixed
- QLab import: drop-frame timecode, MSC/SysEx imported as Note On, percent-
  encoded and out-of-bundle media paths, deep groups losing children, muted
  videos at unity, audio pan/trim, quoted OSC arguments, MIDI patch fallback.
- QLab archive reader bounded against oversized and exponential files.
- Collect and Save with a workspace named `..` escaped the target folder.
- Unsafe pointer cast removed from `CueList::get_mut_recursive`.
- A malformed MIDI file (invalid SMPTE frame rate) crashed the app.
- Video output no longer stops working for the rest of the session if one of
  its threads panics.

### Security
- Script cues added or changed by another machine (a collaborator or the main
  a backup mirrors) are blocked until the operator allows them.
- An editor can only point cues at files the show uses or that it uploaded,
  and uploads are size-limited.
- Sync, phone remote and OSC: bounded reads before the passcode, passcode
  lockouts / rate limits, connection caps; remote pages send a strict CSP.
- Plug-in output is sanitised (no NaN, infinity or spikes reach the outputs).
- Private, per-user temp folders; the unused file-system plug-in removed.
- See CHANGES-CUED.md for the full list.
