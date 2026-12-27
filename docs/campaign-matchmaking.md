# Campaign matchmaking

Crosswinds opens on mode select with a top-right account bar. **Bot Match** expands via its chevron to launch **Campaign** or **Arena** bot matches offline (going straight to hero select without an account). Online modes — **Campaign**, **Arena**, **Join private room**, **Friends & Party**, and **Leaderboard** — are locked while logged out (hovering displays `Please log in`). Log in from the top-right **Log in** button to unlock them. When signed in, **Campaign** opens the public queue. When all ten players accept, the game opens Campaign hero select with the assigned teams and roles. Pick a hero and ready up there to start loading Gale Reach.

Choose a primary and optionally a secondary role, or leave both open to queue as Flex. The role order is Top, Jungler, Mid, Support, and ADC. Set a ping limit before searching. **Join private room** opens the invitation flow.

To queue together, select a party size, create and copy the invite, and share it. Everyone pastes the same invite, sets their own roles and ping limit, and presses **Find match**. The search begins once the party is full. If a ready check fails, only the players who declined or missed the check leave the queue. Their teammates keep searching together with their original queue time.

## Run the queue locally

```sh
cargo build --locked -p crosswinds-server -p crosswinds-matchmaker -p crosswinds-client
```

Start the local PostgreSQL service with `docker compose up -d --wait postgres`. It listens on `127.0.0.1:55432`. The matchmaker applies its migrations on startup. Save this sample region configuration as `regions.json`.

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
crosswinds-matchmaker serve --database-url postgres://crosswinds:crosswinds-local@127.0.0.1:55432/crosswinds --regions regions.json --server /path/to/crosswinds-server --room-dir /path/to/rooms
```

Set `CROSSWINDS_MATCHMAKER=http://127.0.0.1:5808` for the desktop client and launch it. On Windows use the `.exe` binaries. Log in with a distinct Crosswinds account for each seat. During the legacy compatibility window, clients using installation credentials can set `CROSSWINDS_QUEUE_IDENTITY` to a distinct file path for each process on the same OS account.

For a shared deployment, point `DATABASE_URL` at a dedicated PostgreSQL database with permission to create its schema. Put HTTPS in front of the matchmaking API and set `CROSSWINDS_MATCHMAKER` to its HTTPS URL. Players need UDP access to the configured room ports. Each probe URL should terminate in its room's region. The client measures HTTP round-trip times to the probes as an estimate of game latency. The matchmaker enforces each player's cap against those measurements. The worker launches Campaign servers on local interfaces. Keep the database and the room directory across restarts, and limit write access to the matchmaker and its Campaign server processes.

The Campaign process writes the authoritative result to its room directory. The worker records it by reservation UUID and updates each player's hidden overall rating and assigned-role rating in the same transaction. The matchmaker uses assigned-role ratings for team win odds and opposing-role skill gaps. An unfamiliar role inherits the player's overall rating with higher uncertainty. With more games in that role, its own history has more influence.

The matchmaker also learns shared performance for pairs and recurring five-player lineups using the player IDs on each team. This applies to all Campaign teammates, including players who queued solo. The shared adjustment applies only when those players are on the same candidate team, and individual rating updates have less weight when players repeatedly play alongside the same teammates.

At startup after migration, the matchmaker replays existing results in chronological order using the recorded team and role seat order to rebuild role and teammate history. It preserves live overall ratings and logs both models' pre-match Brier scores (mean squared probability error) if there was history to replay. Lower scores indicate better historical predictions. This measures predictions for games already played.

The default `--pairing-mode role` reserves role-aware matches. Use `--pairing-mode shadow` (or `CROSSWINDS_PAIRING_MODE=shadow`) to reserve matches using overall ratings while evaluating both policies against the same queue snapshot. The matchmaking dashboard shows candidate availability, role skill gaps, teammate rating gaps, predicted win odds, preference fulfillment, and elapsed wait for each policy. Use `overall` to run the overall-rating policy alone. All modes keep collecting role history.

The role-aware search anchors on the oldest viable ticket and prioritizes candidate tickets that add role coverage, share a low-ping region, or fit with the anchor's party size. It prunes combinations that cannot fill two teams of five with the parties intact. Final scoring favors similar numbers of provisional players and matching involuntary autofills by side and role. Players are provisional for their first eight rated games or while their overall uncertainty remains high. Completing an off-role game gives extra weight to the player's primary preference in future searches. Completing a preferred role clears that protection. Flex games and canceled queues leave it in place.

Quality limits calibrate automatically from the most recent 500 completed matches with established ratings in all ten assigned roles. Calibration starts after at least 100 such matches involving at least 40 distinct players. It uses the 90th percentile of pre-match win-odds and worst opposing-role gaps, bounded to avoid extreme limits. Until then, extra limits remain disabled. The team limit applies only when all ten assigned roles have established ratings, and the role limit applies only where both opposing roles have established ratings. Both limits relax as the oldest ticket waits and stop restricting the search at three minutes. Player ping caps and party integrity still apply. Operators can override either automatic limit with `CROSSWINDS_MAX_WIN_ODDS_GAP` or `CROSSWINDS_MAX_ROLE_RATING_GAP`.

Use shadow mode before enabling calibrated limits in the reserving policy. Compare worst role gap, win odds, search-budget hits, rejected candidate assignments, autofill gap, provisional gap, and wait in Spaniel. The dashboard reports gaps for established role matchups separately so that low-data games do not determine a limit. A shadow evaluation compares proposed matches on the same queue snapshot. Completed matches are needed to measure actual outcome quality.

## Campaign accounts

Set `CROSSWINDS_PLAYFAB_TITLE_ID` on both the client and the matchmaker (or bake defaults into release builds via `CROSSWINDS_DEFAULT_PLAYFAB_TITLE_ID` and `CROSSWINDS_DEFAULT_MATCHMAKER`). Set
`CROSSWINDS_PLAYFAB_SECRET_KEY` only on the matchmaker. From the main menu, click the top-right **Log in** button to open the tabbed account modal (**Log in**, **Register**, and **Recover**) backed by PlayFab. Use
**Keep existing Campaign progress** on the first sign-in to claim the profile on
that installation. A claimed profile keeps its rating and match history. Once signed in, click your player handle in the top-right header to change your display name (the numeric part of the handle stays the same), or click **Log out** to confirm and sign out locally immediately while revoking the session in the background.

Crosswinds persists the session token in the OS credential store (macOS Keychain, Windows Credential Manager, or Linux Secret Service) scoped per matchmaker endpoint. On launch, the client automatically validates the saved token via `GET /v1/me` (displaying **Checking session…** while restoring, or **Offline** with a **Retry** button if the matchmaker is unreachable). Sessions last 30 days and slide forward by another 30 days whenever authenticated activity occurs with fewer than 15 days remaining. If the OS credential store is unavailable, sign-in still works for the current run and the account panel notes that you may need to log in again after restarting. If a session expires (`401`) while in use, the client clears the saved token and returns online screens to the title menu.

If you keep the key in 1Password, run `scripts/update-dotenv.sh --title-id YOUR_TITLE_ID`
to save both settings to the checkout's ignored `.env`. The updater defaults to
**PlayFab → Secret Keys → Default Key**. Run it with `--help` for a different
item, vault, secret reference, or output file. Load the key into the matchmaker
process environment when you start it.

The matchmaker requires both PlayFab settings at startup by default. During a
staged deployment, run it with `--allow-legacy-credentials` to let older clients
into the queue while players move to accounts. Turn the flag off at cutover.
Players can still claim their original profile after cutover while its
installation credential is retained. Offline **Bot Match** (both **Campaign** and **Arena**) works without a Campaign account; in release builds, online modes — including **Campaign**, **Arena**, **Join private room** (and CLI `--invite`), **Friends & Party**, and **Leaderboard** — require logging in first. In debug builds and automated scripts, CLI `--invite` remains usable without logging in for local LAN testing.

Ship the default client build for standalone PlayFab sign-in. Steam support is
opt-in through the `steam` Cargo feature and needs a Crosswinds Steam App ID
and the PlayFab Steam add-on before distribution. See [the Steam follow-up][steam].

The matchmaker uses the same Crosswinds player UUID for both sign-in methods.
Campaign invite codes, ready checks, room seats, and ratings use that identity
regardless of the client build. [Friends & Party][social] will use the same UUID
for mutual friendships and private party membership so those relationships
survive a rename or a switch to a linked sign-in method.

[steam]: https://github.com/zfogg/crosswinds/issues/15
[social]: https://github.com/zfogg/crosswinds/issues/9

For local Campaign development without PlayFab or Steam, build the matchmaker
without `--release` and pass `--allow-legacy-credentials` to `serve`. Leave
both PlayFab variables unset in the matchmaker process and leave
`CROSSWINDS_PLAYFAB_TITLE_ID` unset in the desktop client. The client queues
with its installation credential. A release matchmaker always requires the
PlayFab settings, even with the flag.

### Standalone sign-in smoke test

Use a disposable player in a PlayFab test title. Put its registration and email
sign-in session tickets in `CROSSWINDS_PLAYFAB_TEST_REGISTRATION_TICKET` and
`CROSSWINDS_PLAYFAB_TEST_SIGN_IN_TICKET` in the test process environment. Set
the title ID and server key for that title, and run this against the Compose test
database:

```sh
CROSSWINDS_DATABASE_NAME=crosswinds_test cargo test -p crosswinds-matchmaker --test accounts postgres_live_playfab_tickets_issue_sessions_for_one_profile -- --ignored
```

The test sends both tickets through the matchmaker's account API and confirms
they map to the same profile. It also checks that revoking one Crosswinds
session leaves the other usable. The database schema is temporary.

### Managed room smoke test

Once the matchmaker assigns a room, its directory contains `invites/` and
`profiles.json`. The UDP smoke test checks the roster delivered to its clients
against that profile snapshot. It plays through a core defeat so the matchmaker
can record the result. Substitute the actual room address and paths below.

```sh
CROSSWINDS_SMOKE_ADDRESS=127.0.0.1:6000 \
	CROSSWINDS_SMOKE_INVITES=/path/to/room/invites \
	CROSSWINDS_SMOKE_PROFILES=/path/to/room/profiles.json \
	CROSSWINDS_SMOKE_SEATS=1,2,3,4,5,6,7,8,9,10 \
	CROSSWINDS_SMOKE_FINISH=1 \
	cargo test --locked -p crosswinds-server desktop_smoke_peers -- --ignored --nocapture
```

### Steam test build

Build the client with `cargo build --release -p crosswinds-client --features steam`.
Bundle the Steam API redistributable from the `steamworks-sys` build output
with the executable. On 64-bit Windows, put `steam_api64.dll` beside
`crosswinds-client.exe`. On Linux or macOS, make `libsteam_api.so` or
`libsteam_api.dylib` available on the launcher's library search path.
Configure the Steam add-on for the same PlayFab title with the game's Steam App
ID and publisher key, and launch the build through Steam. The Steam client and
PlayFab configuration must both refer to the same app. The publisher key
belongs in PlayFab's configuration.

Before enabling Steam sign-in for players, run through these flows with test
accounts and a test matchmaker:

1. Choose **Sign in with Steam** on an unlinked account. Confirm the client asks
   whether to link or create. Create a profile, add an email sign-in from the
   account panel, then sign out and verify the email retrieves the same handle.
2. Use a second unlinked Steam account to link an existing standalone profile.
   Sign out and back in first with Steam and then with email. Check that both
   methods show the same handle, rating, and history. To test a conflict, get
   the link prompt in two test clients with the same unlinked Steam user. Link
   to one email account in the first client, then try a different email account
   in the second. The first link and both Crosswinds profiles should survive.
3. Join the same Campaign party from a standalone client and a Steam client
   with identical display names. Check that the handles differ in hero select
   and on the scoreboard. Accept, reconnect to the same seat, and finish the
   match. Verify one result was recorded and that two sessions for one account
   cannot claim separate seats.

## Replay queue arrivals

`crosswinds-matchmaker replay arrivals.json` accepts an array of tickets. Each ticket has an `id` UUID, a `queued_at` timestamp in seconds, and a `players` array. A single player is a solo ticket. Two to five players in one ticket are a party.

Each player has an `id` UUID, a Weng–Lin `rating` and `uncertainty` (new profiles start at 25 and 25/3), and an `entry` containing their preferences. Optional `role_ratings` is an array of five entries in role order, each either `null` or an object with `rating`, `uncertainty`, and `games`. This player prefers Mid, has Support as a fallback, and accepts regions within 80 ms.

```json
{
  "primary": 3,
  "secondary": 4,
  "max_ping_ms": 80,
  "region_ping_ms": { "east": 42, "west": 76 },
  "party": null
}
```

Each match line gives the wait for every seat, worst player ping, primary and secondary role counts, region, seats in team and role order, and Tide's predicted win odds. The last line counts players still unmatched.

With Compose PostgreSQL running, use `cargo test --locked -p crosswinds-matchmaker`. The tests select the persistent `crosswinds_test` database, apply migrations automatically, and isolate each test in its own schema. See [AGENTS.md](../AGENTS.md) for the configuration checks.

## Friends & Party

Log in from the title menu to unlock **Friends & Party** and live online status in the title screen's **Online friends** card. Add a friend using their full Crosswinds handle, accept their request, then invite them to a party. Pick an open role or move through **Unassigned** to swap. The party leader picks **Find Campaign match** or **Play Co-op Bot Match**, waits for the active lineup to ready up, then starts it.

Co-op puts your party on Tide and fills the vacant seats on both teams with bots. It uses the same hero select and Gale Reach map as Campaign. Co-op does not change matchmaking ratings or appear in public results. Solo **Bot Match** (**Campaign** and **Arena**) remains available offline via the title screen's **Bot Match** chevron.

**Party chat** accepts messages from the current party. Select **Join voice**, then hold **B** to transmit from the party screen or during a match while the game window is focused. Voice continues through a match until you leave voice, leave the party, or lose your session. It uses the system default microphone and output device. Mute is local. Block hides text and voice in both directions, and a message report saves that message for moderation. Voice audio is relayed in memory and is not recorded.

Deployments that terminate TLS at a reverse proxy must forward WebSocket upgrades on `/v1/social/voice`. Voice uses the same Crosswinds session as the party panel and requires no separate chat service.
