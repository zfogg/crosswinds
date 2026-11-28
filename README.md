# Crosswind

The bell on the far island rings just before the bridge comes in. You can see the other team running for it through the rain. Your wave is almost at their tower, and you have enough mana for one more cast. Stay with the wave or take the crossing while it’s there?

Crosswind is a third-person 3D MOBA set on islands held up by a dying storm. You fight from behind your hero, aiming attacks and spells across the same ground you’re trying to hold. Storm anchors can pull a crossing into place between two islands. For a little while, both teams have a new way through.

The first playable build will be an offline match on one map. Pick a hero, fight a bot and its minion waves, level up your skills, and see what happens when a bridge opens behind the enemy tower. The starting roster includes a close-range anchor keeper, a ranged scout, and a storm caster.

## Development

```text
cargo run -p crosswinds-client
cargo test --workspace
```

The `crosswinds-sim` crate is intentionally window-free and owns match state, vitals, combat commands, XP, cores, waves, and the anchor clock. The Bevy client is a presentation shell over that model, leaving a clean seam for a future authoritative `crosswinds-server`.

The game will be written in Rust with Bevy and Avian. Bevy’s wgpu renderer gives us Vulkan on Linux, Direct3D 12 and Vulkan on Windows, and Metal on macOS. Cargo builds the game and runs the tests.

This repository starts with the design. [Issue #1](https://github.com/zfogg/crosswinds/issues/1) describes the playable V2 and the groundwork for multiplayer in V3.
