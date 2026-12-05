# Campaign matchmaking

Crosswinds opens on mode select. **Bot Match** goes straight to hero select. **Campaign** opens the public queue. When all ten players accept, the game opens Campaign hero select with the assigned teams and roles. Pick a hero and ready up there to start loading Gale Reach.

Choose a primary and optionally a secondary role, or leave both open to queue as Flex. The role order is Top, Jungler, Mid, Support, and ADC. Set a ping limit before searching. **Join a private room** opens the invitation flow.

To queue together, select a party size, create and copy the invite, and share it. Everyone pastes the same invite, sets their own roles and ping limit, and presses **Find match**. The search begins once the party is full. If a ready check fails, the party that declined or missed the check leaves the queue. Other players keep their place.

## Run the queue locally

```sh
cargo build --locked -p crosswinds-server -p crosswinds-matchmaker -p crosswinds-client
```

Set `DATABASE_URL` for the matchmaker process. Use a dedicated PostgreSQL database and give the service account permission to create its schema. The service runs its migrations on startup. Save this sample region configuration as `regions.json`.

```json
[
  {
    "name": "local",
    "probe": "http://127.0.0.1:5808/v1/ping",
    "bind_ip": "127.0.0.1",
    "public_ip": "127.0.0.1",
    "first_port": 5900,
    "last_port": 5910
  }
]
```

```sh
crosswinds-matchmaker serve --regions regions.json --server /path/to/crosswinds-server --room-dir /path/to/rooms
```

Set `CROSSWINDS_MATCHMAKER=http://127.0.0.1:5808` for the desktop client and launch it. On Windows use the `.exe` binaries. For a local playtest with multiple clients under one OS account, give each process a different `CROSSWINDS_QUEUE_IDENTITY` file path. In regular play the client creates a credential in its Crosswinds app-data directory.

For a shared deployment, put HTTPS in front of the matchmaking API and set `CROSSWINDS_MATCHMAKER` to its HTTPS URL. Players need UDP access to the configured room ports. Each probe URL should terminate in its room's region. The client measures HTTP round-trip times to the probes as an estimate of game latency. The matchmaker enforces each player's cap against those measurements. The worker launches Campaign servers on local interfaces. Keep the database and the room directory across restarts, and limit write access to the matchmaker and its Campaign server processes.

The Campaign process writes the authoritative result to its room directory. The worker records it by reservation UUID and updates both teams' hidden ratings in the same transaction.

## Replay queue arrivals

`crosswinds-matchmaker replay arrivals.json` accepts an array of tickets. Each ticket has an `id` UUID, a `queued_at` timestamp in seconds, and a `players` array. A single player is a solo ticket. Two to five players in one ticket are a party.

Each player has an `id` UUID, a Weng–Lin `rating` and `uncertainty` (new profiles start at 25 and 25/3), and an `entry` containing their preferences. This player prefers Mid, has Support as a fallback, and accepts regions within 80 ms.

```json
{
  "primary": 3,
  "secondary": 4,
  "max_ping_ms": 80,
  "region_ping_ms": {"east": 42, "west": 76},
  "party": null
}
```

Each match line gives the wait for every seat, worst player ping, primary and secondary role counts, region, seats in team and role order, and Tide's predicted win odds. The last line counts players still unmatched.

To run the PostgreSQL tests, point `DATABASE_URL` at a disposable instance with permission to create test databases and run `cargo test --locked -p crosswinds-matchmaker --test campaign -- --include-ignored`.
