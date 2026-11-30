# Release checklist

Never publish a platform that skipped its manual pass.

## Every release
- [ ] CI green: build, Vitest, `cargo test`, clippy `-D warnings`, audit, deny
- [ ] Versions match in package.json / Cargo.toml / tauri.conf.json; CHANGELOG updated
- [ ] `cargo audit`: no new unassessed advisory
- [ ] Corresponding source attached (SOURCE_OFFER.md) and repository/source link public

## Windows (on real Windows 10 1809+ and 11)
- [ ] Fresh install (installer and MSIX), app starts
- [ ] Audio cue (WASAPI; ASIO if available), video cue (libmpv), MIDI + OSC send
- [ ] Mic and Camera cues prompt / work
- [ ] Upgrade over previous version keeps preferences; uninstall removes app
- [ ] MSIX: Windows App Certification Kit passes; About box shows "Updates are
      delivered by the Microsoft Store"; the DSEG7 timer font renders
- [ ] Starts with no audio device and with no second display

## macOS (on a clean Apple silicon Mac and an Intel Mac)
- [ ] `spctl --assess` → Notarized Developer ID; `stapler validate` OK
- [ ] Opens without Gatekeeper warning; audio, video, camera, mic, OSC prompts work
- [ ] Script cue with `osascript` asks for Automation permission

## Linux
- [ ] .deb installs and starts on Ubuntu 22.04/24.04; AppImage starts with libmpv installed

## Functional smoke test (every platform)
- [ ] New workspace → audio, video, fade, stop cues → GO through
- [ ] Save, reopen, Collect and Save
- [ ] Import a real QLab 5 workspace: report reviewed, cues play
- [ ] Open a workspace with a Script cue → trust prompt appears
- [ ] Hotkey trigger, MIDI trigger, Target cue
