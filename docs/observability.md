# Crosswinds observability

## Local Spaniel

```sh
docker compose up -d --wait spaniel
```

The UI is at [127.0.0.1:28086](http://127.0.0.1:28086), Codex uses
`http://127.0.0.1:28086/mcp`, and the OTLP/HTTP base endpoint for host processes is
`http://127.0.0.1:28087`. The dedicated database volume survives a restart. In a trusted
Crosswinds checkout, a new local Codex session loads the project MCP configuration.
Use `get_server_info` followed by `list_dashboards` to verify the connection.
Create or activate a Spaniel recording session before a repro so its dashboards can scope
the run and it can be compared with a known-good capture.

For a slow queue, open **Crosswinds matchmaking and PostgreSQL** and compare queue age,
route latency and database operations. For a match that never became playable, start at
**Crosswinds room and client lifecycle** and follow the first failed milestone's trace.
For in-match hitching, compare tick overruns, snapshot age and frame time in **Crosswinds
live match health**. The error and anomaly tables return trace IDs for the corresponding
MCP trace lookup.

For a matchmaking rejection, cancellation, or expired ready check, use **Queue decisions
and failure reasons**. It shows the matchmaker's decision alongside client request
failures. **Recent queue state changes** shows when the client observed each transition.
Use **Crosswinds gameplay and scripts** to compare selected game types, anchor
milestones, tower destruction, and match results. Script rows distinguish accepted starts, completed
runs, execution failures, and interruptions. Trace links lead to the run and its
correlated structured error without exposing script contents.

Dashboard and alert sources live in `dev/spaniel/`. Run `docker compose restart spaniel`
after edits. Startup copies definitions into writable container storage because Spaniel
can canonicalize SQL on import. Keep the file IDs stable to preserve dashboard and alert
identity across edits. Every dashboard follows the selected recording and shows the
final 30 minutes of its Crosswinds signals. Alerts use recent data across the collector
so loading a historical capture does not fire a current alert.

## Gotel Rust support

The shared runtime, context propagation and windowed metrics live in `gotel`.
Each executable supplies its service identity and uses the same OTLP environment.
Development builds send OTLP/HTTP to local Spaniel at `http://127.0.0.1:28087`
by default. Release builds use `https://telemtry.crosswinds.game`.
Set `OTEL_EXPORTER_OTLP_ENDPOINT` to use a different collector for all signals,
or set a signal-specific endpoint to reroute that signal. Set `OTEL_SDK_DISABLED=true`
to turn off all telemetry, or set `OTEL_TRACES_EXPORTER`, `OTEL_METRICS_EXPORTER`,
or `OTEL_LOGS_EXPORTER` to `none` to disable one signal.

The runtime waits up to three seconds for a final flush.
The matchmaker handles Ctrl+C and Unix termination. Managed rooms flush on normal
exit after writing a result. Safe operational errors export correlated structured
records without copying console messages or driver errors.

The pinned [gotel Rust changes](https://github.com/zfogg/gotel/pull/25) add composable tracing/log layers, ureq 3
HTTP instrumentation and propagation, and a SQLx 0.9 adapter that sees the same
query handed to the driver. The SQLx 0.8 adapter remains available under its
existing feature. Crosswinds uses unprefixed span names, metric names and custom attributes.
The `service.name` resource identifies the executable.

## Crosswinds integration

Set `service.name` in each executable to `crosswinds-client`,
`crosswinds-matchmaker` or `crosswinds-server`. Add the build revision as
`service.version`, a deployment environment, a unique `service.instance.id` per process
start, and a bounded region where known. Each executable starts gotel with the
shared Crosswinds configuration. The deployment environment defaults to
`production` in release builds and `development` in development builds.
Override it with `CROSSWINDS_TELEMETRY_ENVIRONMENT`. Preserve existing console
logging and `--profile`.

To test a release build with local Spaniel, set
`OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:28087`. Set
`OTEL_METRIC_EXPORT_INTERVAL=10000` for a 10-second periodic metrics export.
Managed rooms inherit OTLP environment settings from the matchmaker and have
their own service and instance identity. Exporters and query analysis stay off
the ECS and network hot paths.

| Question                                                       | Instrumentation and code boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Is it the UI, HTTP, or database?                               | In `campaign_api.rs`, capture the action context before the thread spawn. Record dispatch-to-completion and response-application lag separately. At the Axum router in matchmaker `main.rs`, use matched route templates and HTTP status/method. In `storage.rs`, distinguish pool acquisition, sanitized SQL operation latency, and transaction duration. Track the 12-connection pool, with its worker advisory-lock connection accounted for. Mark expected 4xx, an empty queue and declined readiness as bounded outcomes.                                                                                                 |
| Why hasn't the queue matched?                                  | In the once-per-second `worker` and `match_waiting`, measure iteration lag and duration, pairing search effort, compatibility outcomes and reserve conflicts. Emit per-cycle queue gauges from rows already read when possible, including a healthy zero for an empty queue. Record `queue.wait` with its elapsed time from the persisted enqueue instant through assignment, cancellation or expiry, plus bounded `outcome`. Report candidate shortage separately from role/region incompatibility. Link to persisted admission context on delayed work, using bounded links for multiple admissions.                         |
| Where did the room launch get stuck?                           | In `room_process.rs`, measure reservation to invite publication with `room.provision`. Keep stage timings for port lease, spawn, child heartbeat, ready file and publish. Put the context in the child environment, then retain it with the room's orchestration state if it needs to survive a worker restart. Treat an exhausted region port pool as pending while the lease can still recover. Emit terminal errors once per attempt and use bounded causes such as `spawn_failed`, `ready_timeout`, `heartbeat_stale` and `publish_failed`.                                                                                |
| Could the player connect and get into the game?                | In `net/connect.rs`, record `client.connect`, `client.load`, `client.first_baseline` and `client.reconnect`. Distinguish transport connection, baseline receipt, first usable baseline and return to play. On the room side, emit `room.load`, `room.round`, and `room.reconnect` at real state transitions. Correlate the client and room with one opaque per-assignment diagnostic ID on spans/logs. Keep the first slice wire-compatible and let the server trace its own transport separately. A versioned authenticated message can carry trace context later if direct transport parentage is worth the protocol change. |
| Is lag from simulation, send pressure, delivery, or rendering? | In server `transport.rs` and `metrics.rs`, measure tick runtime, scheduler lateness and catch-up work separately. Profile simulation and snapshot construction independently, then use the existing Lightyear receive/send boundaries for aggregate traffic. On the client, `net/playback.rs` can distinguish rejected snapshots, arrival gaps and interpolation starvation. Measure client frame time independently. Record exceptions such as a sustained starvation interval or a late tick burst as rate-limited diagnostic spans with `reason`; retain the normal hot path as numeric samples.                            |
| Did we save the outcome?                                       | Record `result.write` around the managed room's atomic terminal result write. In `room_process.rs` and `storage.rs`, record `result.persist` for a real persistence attempt, with outcomes for committed, already applied and failed. Track time from room completion to durable commit so fast matches and slow persistence are visible separately.                                                                                                                                                                                                                                                                           |

Campaign standings, profiles, and match results use client `ladder.request` and
matchmaker `ladder.read` spans. The client propagates trace context and records
`cancelled` when the UI discards an in-flight response. The matchmaker counts
`ladder.requests` by view and outcome, including `pending`, `published`, and
`unavailable` for results. The room lifecycle dashboard shows request latency and
outcomes. Look at `bridge.openings` on `result.write` and `result.persist` to
check whether the server's story reached persistence. The persistence span
also distinguishes legacy and versioned payloads through `result.format`.

For one-to-one handoffs, propagate W3C Trace Context and keep the original trace. For
fan-in and work resumed by a later poll, use links to the relevant earlier traces rather
than keeping requests open through a queue wait. Use bounded static operation names.
The YAML contract uses the exact, unprefixed span names in this document. Route
charts use standard HTTP attributes independent of span naming.

## Metrics, alerts and collection policy

| Dashboard gauge                                                          | Value and scope                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `queue.players`, `queue.oldest_wait`                                     | Number of waiting players and age in seconds of the oldest waiting ticket; oldest age is absent when empty.                                                                                                                                                                                                                                                 |
| `server.tick.p95`, `server.tick.overrun_ratio`                           | Active-play tick execution time in ms and fraction above the effective period. Normal play is 60 Hz, about 16.67 ms. Publish one point per complete 10-second playing window with at least 300 tick samples, tagged `region`, `room_mode` and `rate_mode`. Reset windows on phase or rate changes. Do not re-publish an old window when the room goes idle. |
| `server.link.tx_bytes.p95`                                               | Largest per-connected-seat p95 of outbound bytes in a nonempty Lightyear send batch. This includes traffic beyond snapshots.                                                                                                                                                                                                                                |
| `client.snapshot_gap.p95`, `client.snapshot_age.p95`, `client.frame.p95` | During network play, use monotonic time for gaps between accepted snapshots, time since the latest accepted snapshot and frame duration. Publish p95 by process window in ms. Snapshot age here measures local staleness, not one-way network latency.                                                                                                      |

Completed gameplay windows request a metrics export from a background worker. This
keeps the tick alert useful even when the SDK's periodic interval is longer than the
gameplay window. If an exporter stalls, publication coalesces pending updates and
retains the latest window so gameplay can continue with bounded memory.

Also record histograms for individual tick and frame durations with boundaries around
their budgets, plus counters for misses, input rejection by reason, reconnect outcome
and snapshot acceptance. The dashboards display the worst reported window per chart
bucket. These gauge rollups are useful for finding an outlier. Use merged histogram
bucket counts for a fleet-wide percentile. Never average process p95s. Compare transport
RTT, scheduler delay, snapshot age and frame stalls on the same capture to distinguish
network issues from work left on the main thread.

The alerts use a five-minute cooldown. They cover terminal provisioning
failure, repeated result-persistence failure, repeated worker cycle failure
(`queue.cycle_failure`), repeated 5xx for queue mutations, and sustained
authoritative tick overruns. The client FPS alert fires on a recent `client.fps_below_target`
error span. In visible gameplay after warmup, the client samples update FPS once per
second against the effective cap, including the background cap and known VSync
refresh. Uncapped foreground play has no target. `client.fps.target_ratio` records
the actual rate divided by the target. Below 90% of target, a client reports an error
span at most once per 10 seconds. Three consecutive seconds within 5% of target
or better rearm reporting immediately.

Emit the worker failure once per failed cycle, including an
advisory-lock query failure before the worker exits. Give operational errors OTel
`ERROR` status. The tick rule requires over 5% misses in at least three recent reporting
windows from one managed, normal-rate instance. The first thresholds are development
starting points. The alert engine looks at the dedicated collector's recent data across
sessions, while dashboards use the selected session and its final 30 minutes of captured data. Avoid a
queue-age page until the system can distinguish compatible demand from an empty or
unmatchable local queue. If a deployed worker is expected to run continuously, add an
externally monitored heartbeat with that deployment's schedule.

Keep local milestone traces. The Axum middleware records request metrics for queue
traffic and differentiates polling and health routes from mutations. For heavier captures,
use an explicit sampling policy and retain actionable failures.
If errors must survive lower production sampling, keep independently emitted
error counters or use a collector with tail sampling. Span-count alerts require the
corresponding spans to be retained. Mark routine poll/probe and health spans distinctly
so they do not drown the useful path. Never emit a trace span per packet, frame, tick,
entity, or player input.

Allowlist bounded fields across all signals. Keep diagnostic room IDs in traces/logs
only, with no player identity attached. Exclude bearer headers, invitation payloads,
reconnect secrets, authorization query strings, SQL binds, file contents, raw endpoints,
and unsanitized driver or OS errors. Mark expected outcomes such as rejected input or a
player declining ready separately from infrastructure failures. Capture enough context
to explain the outcome without copying payloads.

## Acceptance for the instrumentation change

1. Run an isolated local Campaign capture through queue admission, ready, launch, load,
   first baseline, live play, reconnect and durable result. Use the existing PostgreSQL
   tests and transport fixtures as the starting point. The ignored
   \`transport::tests::desktop_smoke_peers\` fixture can enable a live reconnect with
   \`CROSSWINDS_SMOKE_RECONNECT=1\` and finish the match with \`CROSSWINDS_SMOKE_FINISH=1\`.
   With separate branches applying different migrations, use a clean Compose-equivalent
   \`crosswinds_test\` database and point the PostgreSQL test harness at its mapped port
   with \`CROSSWINDS_TEST_POSTGRES_PORT\`.
2. Use Spaniel's `traceassert` or the live trace API to assert HTTP parentage, queue links,
   parentage across worker-to-room spawn, correlated logs and stable labels. Assert that
   sensitive fields and seeded secret values are absent and that metrics from two rooms
   remain distinct. Check healthy, empty and triggering states in alert previews.
3. Run the same scripted match with telemetry off, on, and with OTLP unreachable. Compare
   p95/p99 authoritative tick and frame cost, memory and telemetry volume. Start with an
   overhead target below 0.5 ms added to normal p95 tick cost on the same machine and a
   bounded memory footprint under exporter backpressure. Verify gameplay still progresses
   with a stopped collector and that normal exit flushes terminal spans.
