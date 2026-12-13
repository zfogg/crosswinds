# Host a private Campaign

Use the same Crosswinds build on the host and all ten desktops. The server runs without a window or GPU and hosts one room.

```sh
cargo build --locked --release -p crosswinds-server
cargo build --locked --release -p crosswinds-client
```

## Start the room

For players on the same network, use the host’s LAN address and a UDP port. Replace the example address with one the players can reach.

```sh
cargo run --locked --release -p crosswinds-server -- --bind 0.0.0.0:5000 --public-address 192.168.1.25:5000 --invites campaign-invites
```

For a same-machine test, omit both address flags. The room defaults to `127.0.0.1:5000`. If players are connecting from outside your network, use a reachable address and allow the chosen UDP port through the host firewall and any router in the path.

The server creates the invitation directory and writes ten seat files. Give each player one file over a private channel. Seats 01–05 are Tide, and seats 06–10 are Gale. Invitations expire after ten minutes and are spent when the client confirms its reconnect grant. If the connection drops during that exchange, the client can retry with its last credential. Everyone can keep their connection for additional matches. Start the server with a fresh invitation directory for a new room.

## Join and play

Open **Online Campaign** from the title screen. Drop your invitation file into the room window or copy its path and choose **Paste invite path**. You can also open the room directly from the command line.

```sh
cargo run --locked --release -p crosswinds-client -- --invite ./seat-03.token
```

Pick a hero and choose **Ready**. Players on either team can pick the same hero. When the tenth seat is ready, each client loads Gale Reach and the server schedules the start. A stalled or interrupted load sends everyone back to ready-up.

Keep Crosswinds open if your connection drops. It tries to reclaim your seat with the reconnect credential it received from the server. During the grace period your hero and progression stay in the match. A bot takes over when the grace period expires. The host can change the default 45-second load timeout and 90-second reconnect grace with `--load-timeout` and `--reconnect-grace`.

When a core falls, everyone sees the same result. Choose **Return to room** on the results screen to get ready for another round. The room resets after the connected players return.

## Measure a playtest

Pass `--profile` to log the server’s p95 and maximum tick processing time, how many ticks exceeded the 60 Hz budget, the active minion count, and UDP payload bytes per second by seat. The default state update rate is 20 Hz. The host can change it with `--snapshot-hz`.

On a headless host, run the automated ten-seat loopback test with:

```sh
cargo test --locked -p crosswinds-server ten_udp_clients -- --nocapture
```

The loopback test drives join, load, storm bridge opening and closing, a midmatch reconnect, core defeat, and a rematch. Set `CROSSWINDS_PLAYTEST_NETWORK=1` for a real-time run with 50 ms of added latency in each direction, jitter, and 2% packet loss. A real-time run takes several minutes.

To check cast timing against a separately running room without opening game windows, start a fresh room and run the smoke peers with all ten seats:

```sh
CROSSWINDS_SMOKE_INVITES=./campaign-invites \
	CROSSWINDS_SMOKE_ADDRESS=127.0.0.1:5000 \
	CROSSWINDS_SMOKE_SEATS=1,2,3,4,5,6,7,8,9,10 \
	CROSSWINDS_SMOKE_CASTS=1 CROSSWINDS_SMOKE_DURATION=12 \
	cargo test --locked -p crosswinds-server --lib desktop_smoke_peers -- --ignored --nocapture
```

The check sends one ability from seat 1 and verifies that every allied peer receives the same start and release ticks. Use a fresh invitation directory for each run.

In the ten-seat Linux container run with scoreboard and assist tracking enabled, the server handled up to 124 active minions in the reporting windows. The highest logged p95 was 0.43 ms and the maximum was 0.55 ms. None of the 5,721 measured gameplay ticks exceeded the 16.67 ms processing budget. Near the end of the round, encrypted UDP payload averaged 4.5–4.7 kB/s into the server and about 119 kB/s out per seat. The tick timer measures server gameplay and snapshot preparation, and the bandwidth sample measures UDP payload.

For a desktop feel check under the same network conditions, check strafe and dash response, whether the bridge closes on the same tick across clients, and whether reconnecting restores tower, core, and hero state.
