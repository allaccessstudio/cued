## Cued

Control [Cued](https://github.com/allaccessstudio/cued) from a Stream Deck or any Companion surface.

**Set up Cued:** Preferences → Network → OSC input: turn it on and note the port (53001 unless you changed it). If you set an OSC passcode there, enter the same one here.

**Actions:** GO, GO from a cue, Stop all, Hard stop all, Pause all, Resume all, Playhead next / previous / to a cue, and Start, Stop, Hard stop, Pause, Resume or Pause/Resume a cue by number. *Send any OSC command* reaches the rest of Cued's OSC (it understands QLab's OSC dictionary).

**Variables:** `$(cued:playhead_number)`, `$(cued:playhead_name)` (the standby cue), `$(cued:running_count)`, `$(cued:running_names)`, `$(cued:running_first)`, `$(cued:connected)`, `$(cued:version)`.

**Feedbacks:** connected; something running; a given cue running; a given cue standing by.

**Presets:** a GO button that shows the standby cue, Stop all, Hard stop, Pause (lights up while something runs), Resume, Next / Previous, and status buttons.
