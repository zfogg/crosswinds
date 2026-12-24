# Movable terrain

Gale Reach has a heavy one-way gate on the jungle approach to Low Docks. Walk into it from the jungle side to push it toward the lane. A partially opened gate slowly springs shut when released and can be pushed again immediately. Push it all the way open to latch it for 90 seconds: it changes color and clicks for nearby players, then returns quickly. Once fully closed after a full opening, it turns red and cannot be opened for three minutes. The returning gate nudges bodies out of its way when possible and waits if they cannot move safely. It blocks movement and projectiles, and cannot be pushed back from the lane side. Fixed walls and the surrounding terrain prevent a short bypass, while the main lane remains open.

The Bellring has a movable stone block, a planter, a courier cart, and a hollow log. Players can push them in any horizontal direction to change the cover in a fight. Fixed cover, towers, and cores remain solid.

Map authors define movable pieces in the map's `pushables` list. `bounds` gives the initial box; `transfer` is the fraction of a push transferred to it, from greater than zero through one. For a one-way gate, specify both a horizontal `direction` and a positive `distance`. Omitting both makes the piece movable in any direction. Each match owns its own positions; the server sends those positions with its snapshots.

## Adding an interaction

`PhysicalBody` describes the collision shape used to query contact with a movable. Grounded heroes, minions, towers and scenery use their movement footprints; projectiles use their airborne shape. Implement `MovableInteraction` to choose whether a body blocks, pushes continuously, or requests an impulse. Hero walking, minion walking and parcel impacts use these policies with the shared collision rules.

For a body that shoves an object, use `contact_movable` and the body's `movable_response` after determining the first unobstructed contact, then pass the contact normal and response to `MatchState::request_movable_response`. Area effects that already know their target and direction can use `request_movable_impulse`. Both paths check whether the object is active and whether a one-way gate permits the direction. The simulation applies the impulse over subsequent ticks, checking terrain, bodies and other cover as it moves. Use `TerrainImpulseSource::BodyInteraction` for a new general-purpose body interaction; an unowned effect can pass `None` for the team.

Minions normally treat movable scenery as solid. A match mode can call `set_minions_can_push_movables(true)` on the authoritative simulation to opt them into continuous pushes. The same solver then handles gate rails, other bodies, cover and push events. This is a mode hook; it does not turn on a seasonal mode or change existing matches by default.

The optional `surface` field selects the movement sound: `Stone` (the default), `Dirt`, or `Wood`. The client fades the matching sound in while the object moves and out when it stops; effects and master volume settings apply.

The movement rules are shared by offline and server matches. Clients render the server's latest positions, smoothing the visible motion. The `terrain.pushes` counter and `game.terrain_push` span distinguish free-moving pieces from one-way gates without recording player identities.

When a match creates cover at runtime, snapshots include its stable ID and shape as well as its position. Clients validate the complete update before replacing their local geometry; an invalid update leaves the previous cover intact. The `terrain.dynamic_cover` span records presentation changes, and `terrain.snapshot_rejected` identifies invalid updates.

## Ideas to explore

**Pip, the Waymaker**, is a planned courier hero who can deploy a folding screen and use movable scenery to help her team. Her approved kit, screen animations, and contested-push rules are described in [issue #28](https://github.com/zfogg/crosswinds/issues/28). Pip is not playable yet.

The screen simulation unfolds over 0.4 seconds, becomes solid only after its clearance is checked again, stays open for seven seconds, and folds on expiry, recall, or destruction. Placement conservatively requires clear, supported ground around the screen so a player can walk around it. Either team's attacks can damage it; an opponent actively pushing it prevents recall. A team receives screen geometry only while a living teammate has nearby line of sight. Foldaway uses the shared tick-driven casting path, but Pip is not yet available to select while the rest of her kit is under construction.

Express Route's dash moves over simulation ticks, passes through the owner's screen, and stops to give contacted movable scenery a short, collision-checked shove. It leaves a two-second wind ribbon: the first other allied hero to cross it gets a brief speed boost. Crossings are swept across the tick, and the server sends the ribbon only to teams with nearby sight. Express Route is not yet selectable until Pip's kit is complete.

For a private playtest, the `bellring-push-event` map adds three more movable blocks. Start a private Arena server with `--mode arena --map bellring-push-event --invites <directory>` and distribute its seat invitations as described in [Private rooms](private-campaign.md). This is an event prototype; selecting its public availability and dates is separate from hosting a private match.
