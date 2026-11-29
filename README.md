# Crosswinds

The bell on the far island rings just before the bridge comes in. You can see the other team running for it through the rain. Your wave is almost at their tower, and you have enough mana for one more cast. Stay with the wave or take the crossing while it’s there?

Crosswinds is a third-person 3D MOBA set on islands held up by a dying storm. You fight from behind your hero, aiming attacks and spells across the same ground you’re trying to hold. Storm anchors can pull a crossing into place between two islands. For a little while, both teams have a new way through.

The first playable build will be an offline match on one map. Pick a hero, fight a bot and its minion waves, level up your skills, and see what happens when a bridge opens behind the enemy tower. The starting roster includes a close-range anchor keeper, a ranged scout, and a storm caster.

## Development

```text
cargo run -p crosswinds-client
cargo run -p crosswinds-server
cargo test --workspace
```

Set `window_mode` in `assets/settings.ron` for startup, or switch live with F9, F10, and F11. The shortcuts apply for the current session.

- F9 selects `Windowed`, a regular decorated window.
- F10 selects `FullscreenWindowed`, a maximized window with a native title bar and borders. The client renders at the resulting physical client-area size.
- F11 selects `Fullscreen`, exclusive fullscreen on the primary display without a title bar or borders. The client requests an exact match for `window_width` and `window_height` in physical pixels. If that size is unavailable, it logs a warning and keeps the current display mode.

Rendering has no game-imposed FPS cap. Set `vsync: true` to sync presentation to your display. By default the client requests unsynced presentation, with a synchronized fallback on backends that require it. The simulation runs at 60 Hz, and the actor and camera positions are interpolated between ticks.

Choose Play offline, then pick Brann, Sable, or Ione. In the arena, click to capture the mouse and aim with the centered reticle. Escape pauses or resumes the match. Move with WASD relative to the shoulder camera. Left-click or press Space to start a basic attack. Direction locks when the windup starts. Brann's swing checks reach at the end of the windup, while ranged attacks release a bolt that takes time to reach the target. Shots start at the hero and stop at cover. When either core falls, use R to rematch or H to return to hero select.

Stand inside Gale Reach’s storm anchor ring for two seconds without an enemy hero to open the middle shortcut. Both teams can cross for 18 seconds. When it closes, units on the crossing can finish, and approaching minions reroute via the bypass. The anchor takes 12 seconds to recharge.

Use 1–4 to cast abilities and F1–F4 to spend a skill point on the matching slot. Basic abilities start at rank 1. Ultimate abilities can first be learned at level 6. Each slot has its own cooldown and shows its rank in the HUD.

The `crosswinds-sim` crate is intentionally window-free and owns match state, vitals, combat commands, XP, cores, waves, and the anchor clock. The Bevy client is a presentation shell over that model, leaving a clean seam for a future authoritative `crosswinds-server`.

The game is written in stable Rust with the latest compatible Bevy/Avian pair: Bevy 0.19 and Avian 0.7.0. Bevy 0.20 is newer, but Avian 0.7 is currently the latest Avian release and targets Bevy 0.19; keeping the pair aligned avoids silently losing the physics API required by the match. Bevy’s wgpu renderer gives us Vulkan on Linux, Direct3D 12 and Vulkan on Windows, and Metal on macOS. Cargo builds the game and runs the tests.

This repository starts with the design. [Issue #1](https://github.com/zfogg/crosswinds/issues/1) describes the playable V2 and the groundwork for multiplayer in V3.
