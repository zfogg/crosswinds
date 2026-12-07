# Arena at The Bellring

Choose **Arena** from the title screen and pick a hero to practice against bots.
Choose **Play with the bridge only** in hero select to run the same rules without
the anchor barge.

Each team starts with 250 tickets. A hero defeat costs their team five, an
opposing hero's minion kill costs one, and a hostile minion at the scoring gate
costs two. The escorted barge costs 18 when it reaches the gate. A tie at zero
keeps the match live until a tick with decisive events against only one team.
Hero defeats and gate scores can decide that tick. Minion kills alone cannot.

The north bridge opens on its own timer. The bell and minimap mark its opening
in advance. Heroes already on the deck can finish crossing after it closes.
Minions stay on Bell Way. To launch the barge, hold the center without an enemy
hero present. Stay alongside it to keep it moving. An opposing hero can stop
the tow by moving in or destroy the hull with attacks.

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
settings. Pass `--bridge-only` to disable the barge or `--arena-tickets 18` to
start a shorter private playtest. Arena rooms are private and unrated.

## Scripting and checks

Start a local script with `new game: arena`, or use
`new game: arena-bridge-only` for a bridge-only session.

```sh
cargo test -p crosswinds-sim --test arena_scoring
cargo test -p crosswinds-server --test arena_5v5
```
