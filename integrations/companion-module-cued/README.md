# Cued module for Bitfocus Companion

Control Cued from a Stream Deck (or any surface [Bitfocus Companion](https://bitfocus.io/companion) drives): GO, Stop, Pause, Playhead moves and per-cue control, with the standby cue and what's running shown on the buttons. What it does in Companion is in [`companion/HELP.md`](companion/HELP.md).

It talks to Cued over OSC, so it works across the network as well as on the same computer.

## Set up Cued

Preferences → Network → **OSC input**: turn it on and note the port (53001 unless you changed it). If you set an OSC passcode, enter the same one in the module's settings.

## Use it in Companion (4.3 or newer)

Until the module is in Companion's module store, load it as a developer module:

1. Copy this folder to your computer and run `npm install` in it (Node 22).
2. In Companion: Settings → Developer → **Developer modules path**: choose the folder that *contains* this one.
3. Add a connection: search for **Cued**, enter the Cued computer's address and port.
4. Drag buttons from **Presets** (Transport, Playhead, Status) onto your surface.

## Develop

- `npm test` — OSC encoding tests.
- `node test/smoke-live.mjs 53001` — runs the real module against a running Cued, with a stand-in for Companion, and prints what it saw (status, variables, feedbacks after GO and Stop).

Built on `@companion-module/base` 2.x (Companion's API 2.0). Licensed GPL-3.0-or-later, like Cued.
