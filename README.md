# Crosswinds

The bell on the far island rings just before the bridge comes in. You can see the other team running for it through the rain. Your wave is almost at their tower, and you have enough mana for one more cast. Stay with the wave or take the crossing while it’s there?

Crosswinds is a third-person 3D MOBA set on islands held up by a dying storm. You fight from behind your hero, aiming attacks and spells across the same ground you’re trying to hold. Storm anchors can pull a crossing into place between two islands. For a little while, both teams have a new way through.

The first playable build is an offline match on Gale Reach. Pick a hero, fight a bot and its minion waves, and push through three tower lines and two core guards. The roster includes a close-range anchor keeper, a ranged scout, and a storm caster.

## Development

```text
cargo run -p crosswinds-client
cargo test --workspace
```

Pass `--screenshot` to save a PNG as soon as the first match tick has rendered. Start an offline match from the title screen to begin the screenshot timer. Pass distinct delays in seconds to capture additional frames.

```text
cargo run -p crosswinds-client -- --screenshot --screenshot 1.5 --screenshot 5 --screenshot-dir "../captures"
```

A bare `--screenshot` and `--screenshot 0` count as the same delay. Without `--screenshot-dir`, captures go into `crosswinds` inside the system Pictures folder. Relative paths start at the working directory. Quote `~/...` or `$HOME/...` to let Crosswinds expand the home directory itself.

### Scripted play

Use `--script` for a quoted string with `|` between commands, or `--script-file` for a UTF-8 file with one command per line. The flags are mutually exclusive. Blank lines and `#` comments are allowed. Scripts start after loading and use the current bindings.

```text
cargo run -p crosswinds-client -- --script "Enter|2|key: w down|sleep: 2.5|key: w up|screenshot"
cargo run -p crosswinds-client -- --script-file share/scripts/examples/kill-minions.script --screenshot 0 --screenshot-dir "./captures"
```

| Command | Behavior |
| --- | --- |
| `Enter`, `PageUp`, `Spacebar`, `F12` | Tap a key. Letter names are case-insensitive. |
| `key: w down`, `key: w up` | Hold or release a key. |
| `mouse move: x=587 y=612` | Move the virtual pointer in window coordinates. During mouse-look, each move turns the camera by the offset from the window center. |
| `mouse click: left`, `mouse click: right down`, `mouse click: right up` | Tap, hold, or release a mouse button. |
| `sleep: 5.2` | Wait 5.2 wall-clock seconds. |
| `screenshot` | Save a numbered PNG at this point in the script. Shares the directory with timed CLI captures. |
| `navigate: x=-161.256 y=-58.189` | Navigate to a map coordinate. The second coordinate is world Z. The script waits for arrival and replans if progress stalls, the hero is knocked off course, or a bridge changes state. An unreachable destination stops the script. |
| `engage: bot`, `engage: minion`, `engage: tower` | Approach and attack a target until your hero gets the kill. Waypoint into the lane first. |
| `wait for: death`, `wait for: respawn` | Continue when the player dies or is alive again. |

Open Settings from the title or pause menu to choose a display mode, resolution, and VSync. F9, F10, and F11 switch modes live. The Controls tab rebinds movement, the keyboard attack, and the keys for casting and ranking abilities. Aim and audio includes mouse sensitivity, invert-Y, camera shake, and master volume.

- F9 selects `Windowed`, a regular decorated window.
- F10 selects `FullscreenWindowed`, a maximized window with a native title bar and borders. The client renders at the resulting physical client-area size.
- F11 selects `Fullscreen`, exclusive fullscreen on the primary display without a title bar or borders. The client requests an exact match for `window_width` and `window_height` in physical pixels. If that size is unavailable, it logs a warning and keeps the current display mode.

Rendering has no game-imposed FPS cap. Set `vsync: true` to sync presentation to your display. By default the client requests unsynced presentation, with a synchronized fallback on backends that require it. The simulation runs at 60 Hz, and the actor and camera positions are interpolated between ticks.

Settings are saved in your user configuration directory, under `Crosswinds/settings.ron`. Set `CROSSWINDS_SETTINGS` to use a different file for a playtest. The client reads `assets/settings.ron` for its starting defaults if there is no saved configuration.

Choose Play offline, then pick Brann, Sable, or Ione. The game captures and centers the mouse on match entry. Escape pauses or resumes the match. Move with WASD relative to the shoulder camera. Left-click or press Space to start a basic attack. Direction locks when the windup starts. Brann's swing checks reach at the end of the windup, while ranged attacks release a bolt that takes time to reach the target. Shots start at the hero and stop at cover. When either core falls, use R to rematch or H to return to hero select.

Use the minimap to find the marked junctions between High Road, Stormway, and Low Docks. Cliffs and gaps separate the lanes between junctions. The storm anchor sits just off the central bell court. Stand inside its ring for two seconds without an enemy hero to open the crossing from High Road to Low Docks for 34 seconds. The crossing flashes amber in its final three seconds. Heroes already crossing can finish when it closes. The anchor takes 12 seconds to recharge.

Minions march their permanent lanes and trade blows with enemy waves. Damage an enemy hero near their wave and those minions turn on you. Leave their chase range and they return to the lane.

Mana regenerates while you’re alive. Return to your team’s core to recover health.

Use 1–4 to cast abilities. Hold Ione's ground-targeted ability keys (1, 2, or 4) to preview the placement, then release to cast. F1–F4 spend a skill point on the matching slot by default. Hold Tab to free the cursor and click a rank button on the HUD. Basic abilities start at rank 1. Ultimate abilities can first be learned at level 6.

Casts lock the aim direction or ground target when their windup starts. You can move while casting. A cast spends mana and starts its cooldown when it releases. Dying or losing a valid ground target during the windup cancels the cast for free. Recovery briefly blocks another attack or cast.

The `crosswinds-sim` crate is window-free and owns match state, combat, waves, terrain collision, and the anchor clock. Avian spatial queries run in the simulation for capsule sweeps, terrain hits, and anchor capture. The client renders the simulation's positions and outcomes.

In a match, F6 shows combat hitboxes, F7 shows the camera and attack aim rays, and F8 shows lane paths, junctions, and the bot's planned route.

Gale Reach's static environment is embedded from `assets/maps/gale_reach.glb`. Regenerate it after editing the terrain or cover in `gale_reach.ron`. The exporter uses Blender's Python module.

```text
uv run --python 3.13 --with bpy==5.3.0 python assets/maps/build_gale_reach.py
```

The storm sky is baked into a cubemap. Regenerate it with `python assets/maps/build_storm_sky.py`.

The hero models share their body dimensions with the hitboxes in `assets/heroes/roster.ron`. Regenerate the articulated models with the same Blender module.

```text
uv run --python 3.13 --with bpy==5.3.0 python assets/heroes/build_heroes.py
```

Gale Reach's coastal ambience is an embedded stereo loop. Regenerate it with Python and FFmpeg.

```text
python assets/audio/build_gale_ambience.py
```

The game uses stable Rust, Bevy 0.20 and Avian 0.8. Cargo builds the game and runs the tests.

Crosswinds defaults to DX12 on Windows, Vulkan on Linux and Steam Deck, and Metal on macOS. Windows uses Vulkan when no hardware DX12 adapter is found. Set `WGPU_BACKEND=vulkan` in the game's environment to select Vulkan explicitly, including when a listed DX12 adapter fails to start. Bevy logs the selected adapter and backend at info level.

This repository starts with the design. [Issue #1](https://github.com/zfogg/crosswinds/issues/1) describes the playable V2 and the groundwork for multiplayer in V3.
