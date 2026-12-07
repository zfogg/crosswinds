# Arena at The Bellring

Choose **Arena** from the title screen and pick a hero to practice against bots.
The Bellring is a 114-meter circular platform. Rotate freely through either
side of the arena, using the stone cover to approach the central fight.

Ten of the twenty cover blocks start raised, with more cover on some sides
than others. The remaining caps sit flush with the floor. Roughly once a minute,
one block rises or sinks. If a block rises beneath you, it carries you briefly
and slides you off its nearest edge.

Each team starts with 250 tickets. A hero defeat costs their team five, an
opposing hero's minion kill costs one, and a hostile minion at the scoring gate
costs two. The escorted barge costs 18 when it reaches the gate. A tie at zero
keeps the match live until a tick with decisive events against only one team.
Hero defeats and gate scores can decide that tick. Minion kills alone cannot.

Minions travel between the scoring gates through the center. The bell sounds
when the anchor barge becomes available. Hold the center uncontested to launch
it, then stay alongside to tow it. Opposing heroes can stall the tow or destroy
the hull with attacks.

## Private online rooms

Use the existing seat invitation flow for a ten-player Arena room.

```sh
crosswinds-server --bind 127.0.0.1:5000 --invites ./bellring-seats --mode arena
crosswinds-client --invite ./bellring-seats/seat-01.token
```

Give each player their own invitation file. Players can also choose **Join
private room** from the title screen and drop their invitation into the window.
The server selects The Bellring
for Arena and Gale Reach for Campaign. It rejects mismatched mode and map
settings. Pass `--arena-tickets 18` to start a shorter private playtest. Arena rooms are private and unrated.

## Scripting and checks

Start a local script with `new game: arena`.

```sh
cargo test -p crosswinds-sim --test arena_scoring
cargo test -p crosswinds-server --test arena_5v5
```

To capture a reproducible lift, run the fixture with the rendered client.

```sh
crosswinds-client --script-file tests/fixture/bellring-moving-cover.crosswinds-script --screenshot-dir ./captures
```

The fixture uses `new game: arena seed=24` so the same block rises at the same
time on each run. Omit the seed for a new cover layout each match.
