# Movable terrain

Gale Reach has a heavy one-way gate on the jungle approach to Low Docks. Walk into it from the jungle side to push it toward the lane. A partially opened gate slowly springs shut when released and can be pushed again immediately. Push it all the way open to latch it for 90 seconds: it changes color and clicks for nearby players, then returns quickly. Once fully closed after a full opening, it turns red and cannot be opened for three minutes. The returning gate nudges bodies out of its way when possible and waits if they cannot move safely. It blocks movement and projectiles, and cannot be pushed back from the lane side. Fixed walls and the surrounding terrain prevent a short bypass, while the main lane remains open.

The Bellring has a movable stone block. Players can push it in any horizontal direction to change the cover in a fight. Fixed cover, towers, and cores remain solid.

Map authors define movable pieces in the map's `pushables` list. `bounds` gives the initial box; `transfer` is the fraction of a push transferred to it, from greater than zero through one. For a one-way gate, specify both a horizontal `direction` and a positive `distance`. Omitting both makes the piece movable in any direction. Each match owns its own positions; the server sends those positions with its snapshots.

The optional `surface` field selects the movement sound: `Stone` (the default), `Dirt`, or `Wood`. The client fades the matching sound in while the object moves and out when it stops; effects and master volume settings apply.

The movement rules are shared by offline and server matches. Clients render the server's latest positions, smoothing the visible motion. The `terrain.pushes` counter and `game.terrain_push` span distinguish free-moving pieces from one-way gates without recording player identities.

## Ideas to explore

One kit to prototype is **Pip, the Waymaker**, a small courier who carries a folding stone screen. The screen would stand for a few seconds, give away its placement with a wind-up, and have enough resistance for an enemy to shove it aside. A second ability could send a short gust that pushes an existing movable piece; it would not move fixed walls, towers, or cores. Her ultimate could briefly reduce resistance on nearby movable pieces for both teams, creating a scramble over the shape of the fight rather than a guaranteed lockdown. Placement would need to reject occupied space and preserve a route out for every player. These are design candidates, not a playable hero yet.

For a private playtest, the `bellring-push-event` map adds three more movable blocks. Start a private Arena server with `--mode arena --map bellring-push-event --invites <directory>` and distribute its seat invitations as described in [Private rooms](private-campaign.md). This is an event prototype; selecting its public availability and dates is separate from hosting a private match.
