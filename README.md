# Crosswinds

The bell on the far island rings just before the bridge comes in. You can see the other team running for it through the rain. Your wave is almost at their tower, and you have enough mana for one more cast. Stay with the wave or take the crossing while it’s there?

Crosswinds is a third-person 3D MOBA set on islands held up by a dying storm. You fight from behind your hero, aiming attacks and spells across the same ground you’re trying to hold. Storm anchors can pull a crossing into place between two islands. For a little while, both teams have a new way through.

Play 5v5 **Campaign** on Gale Reach through public matchmaking or a private room, brawl in 5v5 **Arena** at The Bellring, practice offline in **Bot Match** (or team up in **Co-op Bot Match**), or tune into live and delayed matches in **Spectator Mode**. Fight for the lanes across three tower lines, two core guards, shifting cover, and one-way jungle gates.

The roster features five heroes:

- **Brann, Anchor Keeper** — close-range vanguard with heavy anchor sweeps and shockwaves
- **Sable, Rigging Scout** — ranged marksman with piercing shots, snares, and twin-shot rhythm
- **Ione, Storm Caller** — storm mage with arcing orbs, ground slows, shields, and static detonations
- **Pip, the Waymaker** — courier utility specialist with deployable folding screens, wind ribbons, and delivery banners
- **Kestral, the Rig-Dancer** — agile melee skirmisher with 3-beat scimitar chains, wall-sparking cross-cuts, belay lines, and mooring rings

See the guides in `docs/` for details:

- [Campaign matchmaking](docs/campaign-matchmaking.md) and [Campaign leaderboard & Bridge Stories](docs/campaign-ladder.md)
- [Private Campaign rooms](docs/private-campaign.md) and [Arena at The Bellring](docs/arena.md)
- [Movable terrain & one-way jungle gates](docs/movable-terrain.md)
- [Scripting & capture](docs/scripting.md) and [Observability (Spaniel)](docs/observability.md)

## Development

- Install the development tools with `scripts/install.ps1` on Windows or `scripts/install.sh` on Linux, macOS, and WSL.
- Run `make setup` to initialize and install the shared dprint hook.

```text
cargo run -p crosswinds-client
cargo test --workspace
```

Pass `--screenshot` to save a PNG as soon as the first match tick has rendered. Start an offline match from the title screen to begin the screenshot timer. Pass distinct delays in seconds to capture additional frames.

```text
cargo run -p crosswinds-client -- --screenshot --screenshot 1.5 --screenshot 5 --screenshot-dir "../captures"
```

A bare `--screenshot` and `--screenshot 0` count as the same delay. Without `--screenshot-dir`, captures go into `crosswinds` inside the system Pictures folder. Relative paths start at the working directory. Quote `~/...` or `$HOME/...` to let Crosswinds expand the home directory itself.

See the [scripting guide](docs/scripting.md) for recorded inputs, async routes, combat, and screenshots.

Open Settings from the title or Esc menu to choose a display mode, monitor, resolution, DPI scale, VSync, speakers, and microphone. Resolution presets are 16:9, start at 960 × 540, and depend on the monitor and display mode. `window_width` and `window_height` are physical pixels, with a maximum of 7680 × 4320, `window_position` remembers the windowed desktop position on platforms that expose window coordinates, `monitor`, `speakers`, and `microphone` remember the chosen devices (falling back to the OS default if disconnected), and `window_maximized` remembers whether `Windowed` mode is maximized. Moving the window to another monitor, resizing, maximizing, unmaximizing, or switching display modes updates `settings.ron` so the client starts with those settings next time (scripted and capture runs do not overwrite `settings.ron`). Pass `--list-monitors`, `--list-speakers`, or `--list-microphones` to inspect available devices (`<index>: <name> (default)`), and `--monitor`, `--speakers`, or `--microphone` (`<index>` or case-insensitive name/substring) to override for a session. Set `dpi_scale: None` to follow your monitor up to 4×, or use an override such as `dpi_scale: Some(1.5)`. Overrides must be between 0.5× and 4×. F9, F10, and F11 switch modes live. The Controls tab rebinds movement, the keyboard attack, and the keys for casting and ranking abilities. Aim and audio includes mouse sensitivity, invert-Y, camera shake, and master volume.

- F9 selects `Windowed`, a regular decorated window.
- F10 selects `FullscreenWindowed`, a maximized window with a native title bar and borders. The client renders at the resulting physical client-area size.
- F11 selects `Fullscreen`, exclusive fullscreen on the current monitor without a title bar or borders. The shortcut selects the closest supported preset to the configured size. A fullscreen resolution set directly in the file must match an available video mode or the client uses a regular window and shows a warning in Display settings.

If the current screen needs more room, the game shows its minimum size in pixels. Resize the window or press F9 to restore a usable size. An active match keeps running while this message is open.

By default, development builds render at up to 60 FPS and release builds follow the monitor's refresh rate. The limit can be changed in settings; background windows render at up to 30 FPS, and loading renders at up to 15 FPS to leave capacity for other applications. Set `vsync: true` to sync presentation to your display. By default the client requests unsynced presentation, with a synchronized fallback on backends that require it. The simulation runs at 60 Hz, and the actor and camera positions are interpolated between ticks.

Settings are saved as you change them. Set `CROSSWINDS_SETTINGS` to use a different file for a playtest. On first launch, the client uses the defaults in `assets/settings.ron`.

- Windows — `%LOCALAPPDATA%\crosswinds\settings.ron`
- macOS — `~/Library/Application Support/crosswinds/settings.ron`
- Linux — `$XDG_CONFIG_HOME/crosswinds/settings.ron`, usually `~/.config/crosswinds/settings.ron`

Choose **Bot Match** or **Arena**, then pick Brann, Sable, Ione, Pip, or Kestral. You can also browse the **Leaderboard**, manage **Friends & Party**, or watch a friend's match in **Spectator Mode** from the title screen. The game captures and centers the mouse on match entry. Esc opens the match menu, where you can return to play, open Settings, exit the match, or quit Crosswinds. The match keeps running behind both menus while they have control of the mouse and keyboard. PrintScreen saves the current view, copies the image to the clipboard, and shows the destination folder.

Move with WASD relative to the shoulder camera. Left-click or press Space to start a basic attack. Direction locks when the windup starts. Brann's swing checks reach at the end of the windup, while ranged attacks release a bolt that takes time to reach the target. Shots start at the hero and stop at cover. When either core falls, use R to rematch or H to return to hero select.

Use the minimap to find the marked junctions between High Road, Stormway, and Low Docks. Cliffs and gaps separate the lanes between junctions. The storm anchor sits just off the central bell court. Stand inside its ring for two seconds without an enemy hero to open the crossing from High Road to Low Docks for 34 seconds. The crossing flashes amber in its final three seconds. Heroes already crossing can finish when it closes. The anchor takes 12 seconds to recharge.

Minion waves leave each base every 32 seconds. Hitting minions alone won't pull an engaged wave off its targets. Damage an enemy hero near their wave and the minions prioritize you for two seconds after the latest hit, even behind your own minions. Leaving chase range ends pursuit early.

Mana regenerates while you’re alive. Return to your team’s core to recover health.

Use 1–4 to cast abilities. Hold ground-targeted ability keys (such as Ione's 1, 2, or 4, Pip's 1 or 4, or Kestral's 4) to preview the placement, then release to cast. F1–F4 spend a skill point on the matching slot by default. Hold Tab to free the cursor and click a rank button on the HUD. Basic abilities start at rank 1. Ultimate abilities can first be learned at level 6.

Casts lock the aim direction or ground target when their windup starts. You can move while casting. A cast spends mana and starts its cooldown when it releases. Dying or losing a valid ground target during the windup cancels the cast for free. Recovery briefly blocks another attack or cast.

The `crosswinds-sim` crate is window-free and owns match state, combat, waves, terrain collision, and the anchor clock. Avian spatial queries run in the simulation for capsule sweeps, terrain hits, and anchor capture. The client renders the simulation's positions and outcomes.

In a match, F6 shows combat hitboxes, F7 shows the camera and attack aim rays, and F8 shows lane paths, junctions, and the bot's planned route.

The Gale Reach and Bellring environments are embedded from the GLBs in `assets/maps/`. Regenerate the affected mesh after editing its layout. Gale Reach's exporter uses Blender's Python module.

```text
uv run --python 3.13 --with bpy==5.3.0 python assets/maps/build_gale_reach.py
uv run --python 3.13 python assets/maps/build_the_bellring.py
```

The storm sky is baked into a cubemap. Regenerate it with `python assets/maps/build_storm_sky.py`.

The hero models share their body dimensions with the hitboxes in `assets/heroes/roster.ron`. Regenerate the articulated models with the same Blender module.

```text
uv run --python 3.13 --with bpy==5.3.0 python assets/heroes/build_heroes.py
```

After exporting terrain or heroes, bake the painted materials back into the models. The baker also refreshes the tower and core textures. Render the hero portraits after changing hero models.

```text
uv run --python 3.13 --with pillow python assets/bake_sprite_textures.py
uv run --python 3.13 --with bpy==5.3.0 python assets/heroes/build_portraits.py
```

Gale Reach's coastal ambience is an embedded stereo loop. Regenerate it with Python and FFmpeg.

```text
python assets/audio/build_gale_ambience.py
```

The game uses stable Rust, Bevy 0.20 and Avian 0.8. Cargo builds the game and runs the tests.

Crosswinds defaults to Vulkan on Windows, Linux, and Steam Deck, and Metal on macOS. Windows falls back to DX12 when it cannot find a hardware Vulkan adapter. Set `WGPU_BACKEND=dx12` to select DX12 explicitly. Bevy logs the selected adapter and backend at info level.

The client keeps disposable cached coastline geometry, decoded prop textures and their mipmaps, and, on supported Vulkan devices, driver pipeline data under `crosswinds/cache` in the local application data directory (`%LOCALAPPDATA%` on Windows). Deleting this directory is safe; the client rebuilds it. The driver checks pipeline cache compatibility after GPU or driver changes. The local `bevy_render` patch passes this cache into Bevy pipeline creation; review the patch when updating Bevy.

This repository starts with the design. [Issue #1](https://github.com/zfogg/crosswinds/issues/1) describes the playable V2 and the groundwork for multiplayer in V3.
