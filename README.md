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

Set `fullscreen: true` in `assets/settings.ron` and restart the client to use exclusive fullscreen on the primary display. Set `window_width` and `window_height` in physical pixels. The client selects an exact display mode at the highest available refresh rate and renders to the window at that resolution. If the display does not expose an exact mode, the client logs a warning and opens in windowed mode.

Set `fullscreen_windowed: true` to start maximized with the title bar and native window borders. The OS sets the maximized size and the client renders at the resulting physical client-area resolution. This takes precedence if both fullscreen settings are enabled. Set both to `false` for a decorated window at the configured size.

The `crosswinds-sim` crate is intentionally window-free and owns match state, vitals, combat commands, XP, cores, waves, and the anchor clock. The Bevy client is a presentation shell over that model, leaving a clean seam for a future authoritative `crosswinds-server`.

The game is written in stable Rust with the latest compatible Bevy/Avian pair: Bevy 0.19 and Avian 0.7.0. Bevy 0.20 is newer, but Avian 0.7 is currently the latest Avian release and targets Bevy 0.19; keeping the pair aligned avoids silently losing the physics API required by the match. Bevy’s wgpu renderer gives us Vulkan on Linux, Direct3D 12 and Vulkan on Windows, and Metal on macOS. Cargo builds the game and runs the tests.

This repository starts with the design. [Issue #1](https://github.com/zfogg/crosswinds/issues/1) describes the playable V2 and the groundwork for multiplayer in V3.
