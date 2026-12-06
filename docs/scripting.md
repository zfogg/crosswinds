# Scripted play

You can replay a route, exercise an ability, or take screenshots while a match runs. A script starts after Gale Reach loads. When launched from the title screen, it must begin with `new game: bot-match`, which starts an offline match as Sable.

The game renders the initial gameplay view before starting the simulation. In-match script commands resume after the first tick, so an opening screenshot includes the scene, hero, and HUD.

## Run a script

For a quick check, pass a single quoted value to `--script`. Use `|` between commands. Quoting the value keeps the shell from treating the pipes as pipelines.

```sh
cargo run -p crosswinds-client -- --script "new game: bot-match|key: w down|sleep: 2.5|key: w up|screenshot"
```

For anything you plan to keep or edit, use a UTF-8 file with one command per line.

```sh
cargo run -p crosswinds-client -- --script-file share/scripts/examples/kill-minions.script
```

Choose one flag per launch. The client rejects a command line with both. Blank lines and comments starting with `#` are allowed. Parse errors identify the file line or the numbered segment of an inline script.

## Start and leave matches

`new game: bot-match` works only from the title screen. It waits for the first simulation tick before running the next command. The client checks the script's screen transitions before opening a window and checks the actual screen again at runtime. Use `quit: game` to return to the title screen. If a menu click makes the next screen uncertain, `quit: game` gives the script a known starting point again.

`quit: crosswinds` closes the application and must be the last command. It gives pending script screenshots up to five seconds to finish. If any remain, Crosswinds exits with an error.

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

| Command | What it does |
| --- | --- |
| `x`, `X`, `Enter`, `PageUp`, `Spacebar`, `F12` | Tap a key. A tap presses on one update and releases on the next. |
| `key: w down`, `key: w up` | Hold a physical key until its release. The client uses your current bindings. |
| `mouse move: x=587 y=612` | Move the virtual pointer. In menus the numbers are logical window pixels from the top left. During gameplay the offset from the window center turns the camera. The move does not warp your desktop pointer. |
| `mouse delta: x=32.5 y=-4` | Send relative mouse motion through the normal shoulder-camera controls. |
| `scroll: x=0 y=-3` | Scroll three wheel lines down. Use a positive `y` to scroll up. |
| `mouse click: left` | Press and release a mouse button. You can also use `right`, `middle`, `back`, or `forward`. |
| `mouse click: left down`, `mouse click: left up` | Control when a mouse button is released. |
| `sleep: 5.2` | Pause the script for 5.2 real-time seconds. The match and any background navigation keep running. |

A letter name is case-insensitive. `X` and `x` both tap the X key. To hold two keys together, use two `down` commands and release each explicitly. The script releases its remaining held inputs when it ends, and the game stays open.

`key down: w`, `key up: w`, and `sleep 5` also work.

## Control and view teammates

Use the same seat numbers for `player select` and `camera select`. Both count from the start of your own team's lineup.

| Seat | Role |
| --- | --- |
| 1 | Top |
| 2 | Jungler |
| 3 | Mid |
| 4 | Support |
| 5 | ADC |

`player select: 3` sends movement, mouse aim, attacks, and ability commands to Mid while the camera keeps following its current hero. A key held on the previous player is released when you switch. If that player has an asynchronous route running, they continue along it. `navigate: wait` still waits for that route. `camera select: 3` makes the camera follow Mid without changing who receives input.

`camera reset: player` returns the camera to the original hero. Follow it with `camera reset: view` to clear the original hero's orbit and restore their usual shoulder view. On its own, `camera reset: view` resets the hero currently being watched. Neither command changes which player the script controls.

~~~text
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
~~~

The first screenshot is from the original hero. The second is from Mid. A script that selects seats 2–5 starts squad practice so those seats are present from the first tick. These commands are for offline scripts. When the script ends, keyboard and mouse control return to the original hero.

Hold Tab during active play to show the scoreboard over the HUD. Tide is above Gale, with roles in the order shown above. Each row shows kills, deaths, assists, minions defeated, and current HP and mana. Damaging an enemy hero within 10 seconds of a teammate landing the killing blow earns an assist. Enemy HP and mana appear while a living teammate is within 24 meters. Tab is inactive in the Esc and Settings menus.

Mouse-look depends on the window size, sensitivity, and invert-Y setting. If you share a script that uses pixel offsets for precise aiming, include the settings you used. For a route across the map, use world coordinates instead.

### Look at your hero

Hold Left Alt and Left Shift together to orbit the hero with the mouse. The camera stays pointed at the character and returns smoothly behind them when you release the keys. Mouse input and scripted turns share the same limits, so give a large camera move time to finish before taking a picture.

```text
new game: bot-match
key: LeftAlt down
key: LeftShift down
mouse move: x=1737 y=300
sleep: 0.65
screenshot
key: LeftShift up
key: LeftAlt up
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

When you pick coordinates, start with a known landmark on a lane. A point over open water or inside a wall may be unreachable. The bundled [walk.script](../share/scripts/examples/walk.script) includes a loop near the Tide base and a longer run between two lanes.

## Combat and respawns

`engage: bot`, `engage: minion`, and `engage: tower` approach and attack a target using the hero's usual range, windup, damage, and cooldowns. The script advances only when the player is credited with the kill. Navigate to the fight first and use `engage` to finish it.

- [bot-combat.script](../share/scripts/examples/bot-combat.script) meets the enemy hero on Stormway and takes a screenshot after the kill.
- [kill-minions.script](../share/scripts/examples/kill-minions.script) last-hits three enemy minions, then destroys the outer tower.
- Use `wait for: death` to wait until the player is down. Follow it with `screenshot` to capture the death state, or with `wait for: respawn` to continue from base.

## Save screenshots

Put `screenshot` after the action you want to see. For a projectile in flight, add a short sleep after the attack input so the windup has time to finish. For arrival, take the screenshot after a blocking `navigate` or `navigate: wait`.

`PrintScreen` is an alias for `screenshot` in a script. Both save a PNG through the same capture queue and leave the clipboard alone. Pressing PrintScreen during play also copies the capture and shows the destination folder.

You can use scheduled captures in the same run. In this example, one PNG comes from the first rendered match tick, another comes 2.5 seconds later, and the script saves its own numbered PNGs.

```sh
cargo run -p crosswinds-client -- --script-file share/scripts/examples/walk.script --screenshot --screenshot 2.5 --screenshot-dir "./captures"
```

All captures use `--screenshot-dir`. Relative paths are based on the launch directory and quoted `~/...` and `$HOME/...` are expanded by the client. The default is `crosswinds` inside the system Pictures folder. Each filename includes a UTC timestamp like `2026-12-05T09-40-38.369Z` and a random hex ID. Script captures end in `-script-001.png`, `-script-002.png`, and so on. Timed captures have their delay in the filename.

## Troubleshooting

If a script seems stuck, first check whether it is still loading, waiting for a route, or waiting for a combat result. Set `RUST_LOG=info` to log completed goals, kills, and screenshot paths. The “Game script failed” message includes the goal and the hero's position. A route failure prevents later commands from running, so a post-arrival screenshot only appears when the route actually finishes.

## Record and replay a match

Start a Bot Match in a debug build and play normally. Press Backtick to open Debug, then choose **Action History**. The list starts with your hero's newest actions. Use the player arrows to switch heroes and the wheel or Page Up and Page Down to browse older entries. Each row includes its UTC timestamp and simulation tick. Campaign history shows your local input and the other players' visible actions reported by the room.

**Export match** saves a playable Bot Match recording in `crosswinds/scripts/` under your OS app-data directory. Debug stays available from the results screen. In **Run Script**, paste a script or select a saved file from the newest-first list. Run closes the panel and starts the script. Exported recordings also work with `--script-file`.

An exported script begins with `record: sable` (or the hero you played). Each numbered `tick:` block contains any raw input events and a `frame:` line with the camera and commands the engine consumed. Empty input intervals still advance every tick. Playback starts a fresh Bot Match and applies each frame at its original tick, regardless of rendering frame rate. The final state stays on screen until you press a key or click.
