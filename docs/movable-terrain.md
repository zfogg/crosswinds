# Movable terrain

Gale Reach has a heavy one-way gate on the jungle approach to Low Docks. Walk into it from the jungle side to push it toward the lane. The gate takes sustained pressure and stops at the end of its travel. It blocks movement and projectiles, and cannot be pushed back from the lane side.

The Bellring has a movable stone block. Players can push it in any horizontal direction to change the cover in a fight. Fixed cover, towers, and cores remain solid.

Map authors define movable pieces in the map's `pushables` list. `bounds` gives the initial box; `transfer` is the fraction of a push transferred to it, from greater than zero through one. For a one-way gate, specify both a horizontal `direction` and a positive `distance`. Omitting both makes the piece movable in any direction. Each match owns its own positions; the server sends those positions with its snapshots.

The movement rules are shared by offline and server matches. Clients render the server's latest positions, smoothing the visible motion. The `terrain.pushes` counter and `game.terrain_push` span distinguish free-moving pieces from one-way gates without recording player identities.

## Ideas to explore

A future terrain specialist could place a temporary movable screen or push an existing block with an ability. A limited-time map could test more pieces and different resistance values before changing the regular maps. Either needs playtesting: a wall that traps players or blocks the only route can make a fight frustrating.
