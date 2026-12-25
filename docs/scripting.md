# Scripted play

You can replay a route, exercise an ability, or take screenshots while a match runs. A script starts after the game loads. At the title screen, start with `new game: bot-match` for Gale Reach or `new game: arena` for The Bellring. Both start an offline match as Sable.

To choose another hero, use `new game: bot-match hero=brann` or `new game: arena hero=ione`. The names `brann`, `sable`, `ione`, and `pip` work in either mode. Arena also accepts a seed, for example `new game: arena hero=ione seed=42`.

The game renders the initial gameplay view before starting the simulation. In-match script commands resume after the first tick, so an opening screenshot includes the scene, hero, and HUD.

## Open the scripting console

Type `help` and press Enter for a command table with examples. Use Page Up and Page Down to read the full table.

Press **Ctrl + Backtick** in gameplay or a menu to open the scripting console in a release or debug client. Enter submits the command. Up and Down recall earlier commands, and Page Up, Page Down, or the wheel scrolls the output. Press Ctrl + Backtick again to close the panel and leave playback running.

Type regular script commands such as `new game: bot-match`, `key: w down`, `mouse click: left`, and `quit: game`. A console key or mouse button held with `down` stays held until `up` or until you leave the match. You can chain commands with a single pipe and use `||` inside assertions.

The console shows each file command as it runs and displays a red border during playback. You can submit console commands while a file waits for navigation, combat, or a timer. Navigation owns movement for the hero it is steering. Aim and attacks can run alongside it. A new navigation command for the same hero replaces the previous route.

| Console directive                         | What it does                                                                                                                                                              |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start C:\Scripts\walk.crosswinds-script` | Starts a file against the current screen. Quote paths with spaces, as in `start "C:\My Scripts\walk.crosswinds-script"`. One file or local batch can be active at a time. |
| `pause`                                   | Suspends the file's input, navigation, and timers while the match and console keep running. For a recorded tape, pauses exact playback.                                   |
| `resume`                                  | Continues the paused file or tape.                                                                                                                                        |
| `takeover`                                | Stops exact tape playback and gives you control at the current frame.                                                                                                     |

These directives are accepted from the console. In a script, use `sleep` for a timed delay. Use the debug dashboard for pausing the local simulation and stepping it one tick at a time.

In an online match, the console can send normal keyboard and mouse actions for your own seat. Use a debug client and debug host to start and control a hosted gameplay script. Its commands appear in the submitting client's console, and the submitting player can aim and attack while hosted navigation continues. Hosted commands and match-wide playback controls run on the server.

## Run a script

For a quick check, pass a single quoted value to `--script`. Use `|` between commands. Quoting the value keeps the shell from treating the pipes as pipelines.

```sh
cargo run -p crosswinds-client -- --script "new game: bot-match|key: w down|sleep: 2.5|key: w up|screenshot"
```

For anything you plan to keep or edit, use a UTF-8 file with one command per line. Crosswinds names its examples and exported recordings with the `.crosswinds-script` extension. The debug script picker uses that extension to find saved scripts. Both `--script-file` and `--script-file-for-player` open the path you give them first. If it is missing, they try appending `.crosswinds-script` once.

```sh
cargo run -p crosswinds-client -- --script-file share/scripts/examples/kill-minions.crosswinds-script
```

Blank lines and comments starting with `#` are allowed. Parse errors identify the file line or the numbered segment of an inline script.

Ability keys follow the player's casting setting. Quick casting is the default. Hold a skill key to preview its target and release it to start the windup. A left click confirms the target while the key is held, and a right click cancels it. Regular casting keeps the targeter open until a left click or right click. Instant casting starts the windup on key down. Mouse movement can change aim during the windup, and the authoritative match uses the aim supplied for the release tick. The 3D arrow and floor-line reticles, their color, and their opacity can be changed in Aim and audio settings.

Choose one script source per launch.

| Flag                    | Input                                                                    |
| ----------------------- | ------------------------------------------------------------------------ |
| `--script TEXT`         | Inline commands separated by `\|`. Quote the whole value.                |
| `--script-file PATH`    | A UTF-8 file with one command per line.                                  |
| `--script-builtin NAME` | A scenario bundled with the game. Use the name without a file extension. |

```sh
crosswinds-client --script-list-builtins
crosswinds-client --script-builtin walk-down-mid-lane-and-shoot-minions
crosswinds-client --headless --script-builtin destroy-outer-mid-tower
```

`--script-list-builtins` prints one name per line and exits without opening a window. The bundled scenarios run on the Gale Reach Campaign map in a local Bot Match. They cover all three lanes, a fight with the bot, mana spent on Sidestep, and a push against the outer middle tower.

Add `--headless` to any script source to run the same input and match systems without opening a window or waiting for wall-clock time. The runner skips in-script screenshot markers. It returns a nonzero exit code on script failures. Use `--screenshot-dir ./captures` with a rendered run to save the checkpoints.

## Start and leave matches

`new game: bot-match` works only from the title screen. It waits for the first simulation tick before running the next command. The client checks the script's screen transitions before opening a window and checks the actual screen again at runtime. Use `quit: game` to return to the title screen. If a menu click makes the next screen uncertain, `quit: game` gives the script a known starting point again.

`quit: crosswinds` closes the application and must be the last command. It gives pending script screenshots up to five seconds to finish and hides the window after pending frames are captured and lets requested recordings finish encoding. If screenshots remain, Crosswinds exits with an error. Closing the window manually cancels unfinished recordings instead of waiting for them.

Clients started by a script or a Codex agent start without taking focus where the window system supports it. They limit their worker pools and, on Windows, run at below-normal priority when launched at normal priority, leaving more capacity for other desktop work.

```text
new game: bot-match
screenshot
quit: game
screenshot
new game: bot-match
screenshot
quit: crosswinds
```

The middle PNG in this example shows the title screen. The `campaign` and `arena` arguments are reserved for future modes.

## Keys, mouse, and timing

| Command                                          | What it does                                                                                                                                                                                                 |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `x`, `X`, `Enter`, `PageUp`, `Spacebar`, `F12`   | Tap a key. A tap presses on one update and releases on the next.                                                                                                                                             |
| `key: w down`, `key: w up`                       | Hold a physical key until its release. The client uses your current bindings.                                                                                                                                |
| `mouse move: x=587 y=612`                        | Move the virtual pointer. In menus the numbers are logical window pixels from the top left. During gameplay the offset from the window center turns the camera. The move does not warp your desktop pointer. |
| `mouse delta: x=32.5 y=-4`                       | Send relative mouse motion through the normal shoulder-camera controls.                                                                                                                                      |
| `scroll: x=0 y=-3`                               | Scroll three wheel lines down. Use a positive `y` to scroll up.                                                                                                                                              |
| `mouse click: left`                              | Press and release a mouse button. You can also use `right`, `middle`, `back`, or `forward`.                                                                                                                  |
| `mouse click: left down`, `mouse click: left up` | Control when a mouse button is released.                                                                                                                                                                     |
| `sleep: 5.2`                                     | Pause the script for 5.2 game seconds during Bot Match gameplay. On menus this uses real time. The match and any background navigation keep running.                                                         |

A letter name is case-insensitive. `X` and `x` both tap the X key. To hold two keys together, use two `down` commands and release each explicitly. The script releases its remaining held inputs when it ends, and the game stays open.

`key down: w`, `key up: w`, and `sleep 5` also work.

## Run a Bot Match faster

`speed: 8x` runs the match at eight times real time. Use a multiplier from `0.1x` to `32x`, or use `speed: uncapped` to run ticks in batches without waiting for real time. `speed: 0` also selects uncapped playback. Use `speed: 1` to return to normal speed.

```text
new game: bot-match
speed: uncapped
navigate: x=-161.256 y=-58.189
speed: 1
screenshot
```

A speed change keeps the match at 60 simulation ticks per game second. Gameplay input, navigation, sleeps, and wait timeouts use those ticks at every speed. A three-second gameplay sleep still covers 180 simulation ticks. Screenshots hold the checkpoint for the renderer, even during uncapped playback. Menus use wall-clock timing. The client restores normal speed when the script finishes or leaves the match. Debug online matches also support timed speed changes through the host.

## Script several seats

Debug builds accept repeatable `--script-for-player SIDE ROLE SCRIPT` and `--script-file-for-player SIDE ROLE FILE`. The side is `friend` or `foe`. Use role numbers 1 through 5 or names such as `top`, `jungler`, `mid`, `support`, and `adc`. Use `--script` or `--script-file` for your own seat. For example, this starts a local Bot Match and scripts both mid seats alongside the local Top player.

```powershell
crosswinds-client --script 'speed: 8x|navigate: x=-161.256 y=-58.189' `
  --script-for-player friend mid 'key: w down|sleep: 2|key: w up' `
  --script-for-player foe mid 'key: w down|sleep: 2|key: w up'
```

Supply one script per seat for up to ten running together. Crosswinds checks every `player select` before starting the batch. A script can switch to an unclaimed ally, and a seat selected by another script is already claimed. Shared speed changes apply to the whole match. If several scripts issue speed on the same tick, the submitting player's script takes priority, followed by seat order.

For a local debug batch, use `--batch-hero pip` to select the hero controlled by the primary script. The accepted names are `brann`, `sable`, `ione`, and `pip`; Sable is the default. Combine this with `--batch-arena` to use the Arena map.

Add `--batch-arena` to run a local scripted batch on The Bellring instead of Gale Reach. This debug-only option starts an Arena practice match with the usual starting levels and passive experience. It uses cover seed zero so repeated runs start with the same layout.

For local visual tests, a debug build also accepts `--director-script` alongside one or more `--script-for-player` flags. This script starts when the match is ready and controls only the camera and captures; the player scripts still run the match. It accepts camera selection and reset, Left Ctrl and Left Shift, mouse movement, scrolling, sleep, screenshots, and recording commands. Hold both modifiers while moving the mouse so the movement stays in orbit mode. For example:

You can also supply `--script` or `--script-file` for your own player in the same batch. The director keeps control of the camera while that player script controls movement and combat.

```powershell
crosswinds-client --director-script 'camera select: 2|key: ControlLeft down|key: LeftShift down|mouse move: x=1800 y=300|sleep: 5|gif start: brann.gif|sleep: 4|gif stop|key: LeftShift up|key: ControlLeft up' `
  --script-for-player friend jungler 'sleep: 6|1|sleep: 3'
```

A script that calls `quit: game` or `quit: crosswinds` ends its part of the batch. Crosswinds waits for the other scripts to finish. If any called `quit: crosswinds`, the submitting client's application exits. Otherwise a `quit: game` returns that client to the title screen. The match keeps running if neither command was used.

## Run scripts in an online match

Use a debug client and debug host. The debug **Run Script** menu submits a gameplay script for your seat. To start a batch from the command line, add `--invite` and the same script flags when joining a Campaign room. The client submits the entire batch once gameplay begins. The host validates the scripts against the authenticated seat, holds them in match memory, and dispatches gameplay commands at fixed ticks. Other players can continue playing on seats the scripts are not controlling.

Online scripts support gameplay keys with default bindings, mouse movement, scroll zoom and left clicks, navigation, engagement, waits, assertions, and timed speeds from `0.1x` to `32x`. Uncapped speed is available in local play. Menus, camera spectator selection, and starting a new match stay local. Use the client `--screenshot` option for online captures. Online script exit requests affect the submitting client only.

## Control and view teammates

In a local match, `level: up` and `level: down` change the controlled hero by one level and reset progress toward the next level. You control your own hero by default. Try `player select: 3 | level: up` to level Mid. Camera selection has no effect. Requests outside levels 1 through 30 do nothing. Losing a level removes a skill point or a spent rank and refunds any additional ranks that become unavailable.

Use the same seat numbers for `player select` and `camera select`. Both count from the start of your own team's lineup.

| Seat | Role    |
| ---- | ------- |
| 1    | Top     |
| 2    | Jungler |
| 3    | Mid     |
| 4    | Support |
| 5    | ADC     |

`player select: 3` sends movement, mouse aim, attacks, and ability commands to Mid while the camera keeps following its current hero. A key held on the previous player is released when you switch. If that player has an asynchronous route running, they continue along it. `navigate: wait` still waits for that route. `camera select: 3` makes the camera follow Mid without changing who receives input.

`camera reset: player` returns the camera to the original hero. Follow it with `camera reset: view` to clear the original hero's orbit and restore their usual shoulder view. On its own, `camera reset: view` resets the hero currently being watched. Neither command changes which player the script controls.

```text
new game: bot-match
player select: 3
key: w down
sleep: 2
key: w up
screenshot
camera select: 3
mouse move: x=350 y=300
sleep: 1
screenshot
camera reset: player
camera reset: view
```

The first screenshot is from the original hero. The second is from Mid. A script that selects seats 2–5 starts squad practice so those seats are present from the first tick. These commands are for offline scripts. When the script ends, keyboard and mouse control return to the original hero.

During play, hold Ctrl with F1 for Top, F2 for Jungler, F3 for Mid, F4 for Support, or F5 for ADC to view that teammate. Release either key to return to your own camera. Your own role's shortcut leaves the view alone. The [role camera script](../share/scripts/examples/role-camera-shortcuts.crosswinds-script) captures each shortcut and the return to the local camera.

Hold Tab during active play to show the scoreboard over the HUD. Tide is above Gale, with roles in the order shown above. Each row shows kills, deaths, assists, minions defeated, and current HP and mana. Damaging an enemy hero within 10 seconds of a teammate landing the killing blow earns an assist. Enemy HP and mana appear while a living teammate is within 24 meters. Tab is inactive in the Esc and Settings menus.

Mouse-look depends on the window size, sensitivity, and invert-Y setting. If you share a script that uses pixel offsets for precise aiming, include the settings you used. For a route across the map, use world coordinates instead.

### Look at your hero

Hold Left Shift with Left Ctrl to orbit the hero with the mouse. The camera stays pointed at the character and returns smoothly behind them when you release the keys. Mouse input and scripted turns share the same limits, so give a large camera move time to finish before taking a picture.

Hold Left Alt during combat to free the cursor and freeze the camera. Hover an ability to see its effect, mana cost, and cooldown. Over the minimap, click to ping a location, scroll to zoom around the pointer, or middle-drag to pan. Zoom in over your marker to center it in the closest view, which reaches roughly eight seconds of walking from center to corner. Hold Z, X, or V while clicking for Contest, Cross, or Retreat. Right Alt with those keys sends the corresponding anchor or bridge preset. Tab gives the scoreboard cursor priority even during respawn. Match menus keep their normal pointer behavior.

With Left Alt or Tab held, `mouse move` uses logical window coordinates during a rendered local script. Run the combat HUD screenshot regression manually with a graphical desktop:

```sh
cargo test -p crosswinds-client --test combat_hud -- --ignored --nocapture
```

The test runs `share/scripts/features/combat-hud.crosswinds-script` with a temporary 1280 × 720 settings file, checks the PNGs, and prints the capture directory. Set `CROSSWINDS_HUD_TEST_OUTPUT` to place the captures under a different directory.

Scroll up to zoom in and down to zoom out, including while orbiting. Each match starts at the widest view. Six wheel lines reach the closest view, where the hero appears about 2.5 times larger.

```text
new game: bot-match
key: ControlLeft down
key: LeftShift down
mouse move: x=1737 y=300
sleep: 0.65
screenshot
key: LeftShift up
key: ControlLeft up
```

This move turns the camera about 180° in a 960 × 600 window with the default sensitivity. Change the X coordinate if you use a different window width or sensitivity.

## Navigate the map

`navigate: x=-161.256 y=-58.189` walks to a point on the map. The two coordinates are world X and world Z, as seen from above. They are independent of the window resolution. This example leaves Tide's approach and heads to the Stormway junction.

A plain `navigate` waits for the hero to arrive before the next command runs. The client follows the same A* navigation graph as the bot and steers with the normal movement rules. It samples progress every 0.6 simulation seconds and replans if the hero stalls or is displaced. Opening or closing the storm shortcut invalidates routes that depend on its previous state. If the hero dies en route or repeated replans fail, the script stops at that step.

Add `async` when you want other commands to run while walking. Use `navigate: wait` where the next step needs the hero to be at the destination.

```text
new game: bot-match
screenshot
navigate: x=-161.256 y=-58.189 async
sleep: 3
screenshot
navigate: wait
screenshot
navigate: x=-178.533 y=-219.822
screenshot
```

The second capture is taken during the walk. The third marks arrival at Stormway, and the last shows the route into High Road. If navigation has already arrived, `navigate: wait` continues immediately. A new `navigate` replaces the current destination. While an async route is active, the route controls movement and you can still move the camera or fire. Even if you omit the final wait, the route keeps running after the last command.

When you pick coordinates, start with a known landmark on a lane. A point over open water or inside a wall may be unreachable. The bundled [walk.crosswinds-script](../share/scripts/examples/walk.crosswinds-script) includes a loop near the Tide base and a longer run between two lanes.

## Combat and respawns

`engage: bot`, `engage: minion`, and `engage: tower` approach and attack a target using the hero's usual range, windup, damage, and cooldowns. The script advances only when the player is credited with the kill. Navigate to the fight first and use `engage` to finish it.

- [bot-combat.crosswinds-script](../share/scripts/examples/bot-combat.crosswinds-script) meets the enemy hero on Stormway and takes a screenshot after the kill.
- [kill-minions.crosswinds-script](../share/scripts/examples/kill-minions.crosswinds-script) last-hits three enemy minions, then destroys the outer tower.
- Use `wait for: death` to wait until the player is down. Follow it with `screenshot` to capture the death state, or with `wait for: respawn` to continue from base.

## Check minion waves

Run the wave fixtures with a graphical desktop to verify the assertions and save screenshots. Use separate screenshot directories to keep each run's checkpoint numbers together.

```sh
crosswinds-client --script-file share/scripts/features/minion-wave-composition.crosswinds-script --screenshot-dir ./captures/minion-composition
crosswinds-client --script-file share/scripts/features/minion-wave-clash.crosswinds-script --screenshot-dir ./captures/minion-clash
```

The composition fixture checks the alternating mage and archer lineups. The clash fixture checks the front and back rows as they approach on High Road and captures the engagement.

## Save screenshots

Put `screenshot` after the action you want to see. For a projectile in flight, add a short sleep after the attack input so the windup has time to finish. For arrival, take the screenshot after a blocking `navigate` or `navigate: wait`.

`PrintScreen` is an alias for `screenshot` in a script. Both save a PNG through the same capture queue and leave the clipboard alone. Pressing PrintScreen during play also copies the capture and shows the destination folder.

You can use scheduled captures in the same run. In this example, one PNG comes from the first rendered match tick, another comes 2.5 seconds later, and the script saves its own numbered PNGs.

```sh
cargo run -p crosswinds-client -- --script-file share/scripts/examples/walk.crosswinds-script --screenshot --screenshot 2.5 --screenshot-dir "./captures"
```

All screenshots use `--screenshot-dir`. Relative paths are based on the launch directory and quoted `~/...` and `$HOME/...` are expanded by the client. The default is `crosswinds` inside the system Pictures folder. Each filename includes a UTC timestamp like `2026-12-05T09-40-38.369Z` and a random hex ID. Script captures end in `-script-001.png`, `-script-002.png`, and so on. Timed captures have their delay in the filename.

## Record GIFs and MP4s

Use `--record FILE [START [STOP]]` to record the rendered camera and HUD in a local match. The flag works with a script or when you start a Bot Match from the menu.

```sh
crosswinds-client --record match.mp4
crosswinds-client --script-file demo.crosswinds-script --record fight.gif 8.5 13.5
crosswinds-client --script-file demo.crosswinds-script --record opening.gif 0 3 --record fight.mp4 3 8
crosswinds-client --script-file demo.crosswinds-script --gif opening.gif 0 3 --mp4 fight.mp4 3 8
```

Both times are game seconds from the first rendered gameplay tick. Start defaults to zero. The client samples frames at or after START and before STOP, rounding each boundary up to a simulation tick. With no stop time, the clip ends when the script completes, the match ends, or you quit. The example records a five-second GIF regardless of script speed. A relative CLI output path is relative to the launch directory.

Repeat `--record`, `--gif`, or `--mp4` to schedule multiple clips, including clips whose times overlap. Give each clip a different filename. Up to four clips can be capturing or finishing their encoding at once.
`--gif` and `--mp4` accept the same arguments and check the filename extension. You can also write `gif start: opening.gif`, `gif stop`, `mp4 start: fight.mp4`, and `mp4 stop` in a script; the existing `record start` and `record stop` commands work for both formats.

Use `record start` and `record stop` inside a script to choose the clip boundaries by gameplay action.

```text
new game: bot-match
navigate: x=-161.256 y=-58.189
record start: stormway.mp4 fps=30
engage: bot
sleep: 1
record stop
quit: crosswinds
```

Script filenames are relative to the screenshot directory unless they are absolute. Use `--screenshot-dir` to choose that directory and double quotes around script filenames with spaces. A script can have one active clip at a time, and that clip can overlap timed recordings. Recording commands work in single-player scripts and local director scripts. Timed flags also work alongside a local seat batch. Recording needs a renderer and is available in local matches.

GIFs loop at 20 FPS by default. MP4s use silent H.264 at 30 FPS by default. A script can override the FPS with a divisor of 60, up to 30 for GIF or 60 for MP4. A clip's duration is rounded to whole output frames. Keep the window resolution fixed during capture. MP4 supports up to 3840 × 2160 and crops the right or bottom edge by one pixel when needed for even dimensions. The client queues GPU readbacks and encodes on a background thread. Gameplay continues while the encoder drains its queue, including after `record stop`. A normal application exit waits for the clips to finish. The client encodes both formats directly and publishes the file once it has finished writing it. Choose a fresh filename for each clip.

The frame buffer grows as needed. It can use up to 16 GiB across recordings, subject to available physical memory, available commit on Windows, and the frame count for a timed clip. Long clips stream to disk and can exceed the buffer in total size. If the buffer fills, the client stops that clip and saves the frames it already captured.

## Troubleshooting

If a script seems stuck, first check whether it is still loading, waiting for a route, or waiting for a combat result. Set `RUST_LOG=info` to log completed goals, kills, and screenshot paths. The “Game script failed” message includes the goal and the hero's position. A route failure prevents later commands from running, so a post-arrival screenshot only appears when the route actually finishes.

## Record and replay a match

Start a Bot Match in a debug build and play normally. Press Backtick to open Debug, then choose **Action History**. The list starts with your hero's newest actions. Use the player arrows to switch heroes and the wheel or Page Up and Page Down to browse older entries. Each row includes its UTC timestamp and simulation tick. Campaign history shows your local input and the other players' visible actions reported by the room.

**Export match** saves a playable Bot Match recording in `crosswinds/scripts/` under your OS app-data directory. Debug stays available from the results screen. In **Run Script**, paste a script or select a saved file from the newest-first list. Run closes the panel and starts the script. Exported recordings also work with `--script-file`.

An exported script begins with `record: sable` (or the hero you played). Each numbered `tick:` block contains any raw input events and a `frame:` line with the camera and commands the engine consumed. Empty input intervals still advance every tick. Playback starts a fresh Bot Match and applies each frame at its original tick, regardless of rendering frame rate. The final state stays on screen until you press a key or click.

## Wait for events and check the match

`assert` checks the current tick. `wait` lets the match continue until the same condition is true.

```text
assert: player=3: mana: <= 800 && >= 400
assert: player=adc: health: == 0 || > 100
assert: player=self: position: x=500 y=543
assert: tower=Left3: dead
assert: minion=last-killed: dead
wait: player death timeout=80
wait: player=self: alive timeout=80
wait: minion=nearest: dead timeout=15
```

A failure reports the script line, match tick, and observed value. A wait defaults to 30 seconds of simulation time. Append `timeout=5.2` to change it. If the target has yet to appear, the wait keeps looking. Once it finds a body, it follows that ID. `wait: player death` is short for `wait: player=self: dead`.

| Target | Selectors                                                                                                                                                                                                                                            |
| ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Player | `self` follows the player you control. `1` to `5` and `top`, `jungler`, `mid`, `support`, `adc` select seats on your team. `enemy/mid` selects the opposing mid player.                                                                              |
| Tower  | `Left1` through `Left3` are High Road, `Mid1` through `Mid3` are Stormway, and `Right1` through `Right3` are Low Docks. Each lane is numbered from the base out. `BaseLeft` and `BaseRight` are the two core guards as seen from their owner's base. |
| Minion | `last-killed` is the latest kill credited to the controlled player during the script. A bare numeric ID also works.                                                                                                                                  |

All three accept `id=12`, `nearest`, `nth=2` for second nearest, and `x=18 y=30` for the body closest to that point. Ties go to the lower ID. Towers and minions default to the enemy team. A player lookup by nearest or by coordinates checks both teams and can find the controlled player. Prefix a selector with `ally/`, `enemy/`, or `any/` to choose a side explicitly. A minion's ID remains usable after its death during the script. Use a kind check such as `assert: minion=ally/id=20: kind: mage` on a live minion. The available kinds are `warrior`, `mage`, and `archer`.

Use `alive`, `dead`, `health: COMPARISON`, or `position: x=X y=Y` for any body. Players also support `mana: COMPARISON`. The six operators are `==`, `!=`, `<`, `<=`, `>`, and `>=`. Each comparison reads the same stat, and `&&` binds more tightly than `||`. Both operators work in quoted inline scripts. Position uses world X and Z like `navigate`. The default tolerance is 0.45 world units. Append `within=1.5` to change it.

## Follow a script while it runs

In debug builds, the translucent playback panel shows the current command, its timer, and total playback time. While navigating, it shows the destination and whether it is replanning. Use **Settings > Script overlay** to hide it.

In a Bot Match, **Pause** or the Pause key freezes the script and simulation and frees the cursor. While playback is running, hold Tab to use the cursor. **Step tick** or Scroll Lock advances one tick and leaves the match paused. **Stop** ends playback and releases its held inputs. Online matches keep running at live speed, and Stop is still available.
