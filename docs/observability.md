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

Dashboard and alert sources live in `dev/spaniel/`. Run `docker compose restart spaniel`
after edits. Startup copies definitions into writable container storage because Spaniel
can canonicalize SQL on import. Keep the file IDs stable to preserve dashboard and alert
identity across edits. The collector and definitions work now. Crosswinds still needs
the Rust emitter described below before a gameplay run can populate them.

## First implementation in gotel

The local `~/src/gotel` checkout at v0.14.4 already has owned Rust SDK providers,
OTLP/HTTP traces, metrics and logs, cancellation-aware operations, W3C propagation in the
Axum and reqwest adapters, and SQL diagnostics through Sequel. Reuse those pieces.
Pin the reviewed gotel release and commit Cargo.lock after the compatibility work.

1. Add optional `tracing-subscriber` layers for trace spans and structured OTLP logs,
   comparable to Go's slog and Python's logging integrations. Support caller-owned filters,
   console fan-out and Bevy's existing log subscriber. Provide explicit context handoff
   between gotel-native spans and tracing spans in both directions. Verify log trace/span
   IDs under interleaved tasks, nested spans, blocking workers and cancellation. Install a
   subscriber once per executable. Exclude exporter diagnostics from the OTLP layer to
   avoid feedback loops, and escape or omit targets and fields that are unsafe to export.
2. Add a synchronous ureq 3 adapter or shared HTTP carrier API with a ureq example.
   Its call takes a declared method/route template and a parent context, injects
   `traceparent` and `tracestate`, and preserves response and error semantics. Add HTTP
   duration/count metrics with consistent labels across Axum and client adapters, covering
   response-body failure or cancellation where the API observes it. Crosswinds already
   uses ureq 3.6 in a worker thread. This work does not require a client runtime migration.
3. Upgrade or separately feature-gate the native SQLx adapter for 0.9 and test with real
   PostgreSQL. Crosswinds uses SQLx 0.9.1 and the v0.14.4 gotel adapter uses 0.8.6, so its
   executor trait cannot wrap the matchmaker's pool or transactions. The first Crosswinds
   slice can call gotel's driver-independent `query_async` around selected operations.
   Exercise pool acquire time, a successful transaction, cancellation, and safe failure
   classification. Preserve affected-row and empty-result behavior and check sanitized
   SQL shapes and stable query names.
4. Add an opt-in SDK startup/shutdown helper for Tokio and synchronous apps, with per-signal
   controls, `OTEL_SDK_DISABLED` parity, configurable timeout and resource defaults.
   Preserve owned providers and caller control over globals. Gotel's current blocking
   reqwest exporter must be constructed and dropped outside a Tokio task or through a
   blocking boundary. Bound and test shutdown across all three signals. Add examples and
   CI for a synchronous client, an Axum app and a Bevy app on Windows and Linux, including
   the native Sequel dependency. Test initialization and shutdown with the collector down.

## Crosswinds integration

Set `service.name` in each executable to `crosswinds-client`,
`crosswinds-matchmaker` or `crosswinds-server`. Add the build revision as
`service.version`, a deployment environment, a unique `service.instance.id` per process
start, and a bounded region where known. Use a shared Crosswinds telemetry crate for
gotel bootstrap and context handling. Leave telemetry off unless the process is
explicitly configured. Gate independent client rollout behind opt-in, and export only
to the configured destination. Preserve existing console logging and `--profile`.

For a local host run after instrumentation lands, set
`OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:28087`,
`OTEL_EXPORTER_OTLP_PROTOCOL=http/protobuf` and `OTEL_METRIC_EXPORT_INTERVAL=10000`
in the environment of the client, matchmaker and any standalone room. Managed rooms
inherit the endpoint and export interval from the matchmaker. Give them their own service
name and instance identity. Keep exporters and query analysis off the ECS and network
hot paths. Use graceful shutdown and a bounded final flush on normal exit.

| Question                                                       | Instrumentation and code boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Is it the UI, HTTP, or database?                               | In `campaign_api.rs`, capture the action context before the thread spawn. Record dispatch-to-completion and response-application lag separately. At the Axum router in matchmaker `main.rs`, use matched route templates and HTTP status/method. In `storage.rs`, distinguish pool acquisition, sanitized SQL operation latency, and transaction duration. Track the 12-connection pool, with its worker advisory-lock connection accounted for. Mark expected 4xx, an empty queue and declined readiness as bounded outcomes.                                                                                                                                                                              |
| Why hasn't the queue matched?                                  | In the once-per-second `worker` and `match_waiting`, measure iteration lag and duration, pairing search effort, compatibility outcomes and reserve conflicts. Emit per-cycle queue gauges from rows already read when possible, including a healthy zero for an empty queue. Record `crosswinds.queue.wait` with its elapsed time from the persisted enqueue instant through assignment, cancellation or expiry, plus bounded `crosswinds.outcome`. Report candidate shortage separately from role/region incompatibility. Link to persisted admission context on delayed work, using bounded links for multiple admissions.                                                                                |
| Where did the room launch get stuck?                           | In `room_process.rs`, measure reservation to invite publication with `crosswinds.room.provision`. Keep stage timings for port lease, spawn, child heartbeat, ready file and publish. Put the context in the child environment, then retain it with the room's orchestration state if it needs to survive a worker restart. Treat an exhausted region port pool as pending while the lease can still recover. Emit terminal errors once per attempt and use bounded causes such as `spawn_failed`, `ready_timeout`, `heartbeat_stale` and `publish_failed`.                                                                                                                                                  |
| Could the player connect and get into the game?                | In `net/connect.rs`, record `crosswinds.client.connect`, `crosswinds.client.load`, `crosswinds.client.first_baseline` and `crosswinds.client.reconnect`. Distinguish transport connection, baseline receipt, first usable baseline and return to play. On the room side, emit `crosswinds.room.load`, `crosswinds.room.round`, and `crosswinds.room.reconnect` at real state transitions. Correlate the client and room with one opaque per-assignment diagnostic ID on spans/logs. Keep the first slice wire-compatible and let the server trace its own transport separately. A versioned authenticated message can carry trace context later if direct transport parentage is worth the protocol change. |
| Is lag from simulation, send pressure, delivery, or rendering? | In server `transport.rs` and `metrics.rs`, measure tick runtime, scheduler lateness and catch-up work separately. Profile simulation and snapshot construction independently, then use the existing Lightyear receive/send boundaries for aggregate traffic. On the client, `net/playback.rs` can distinguish rejected snapshots, arrival gaps and interpolation starvation. Measure client frame time independently. Record exceptions such as a sustained starvation interval or a late tick burst as rate-limited diagnostic spans with `crosswinds.reason`; retain the normal hot path as numeric samples.                                                                                              |
| Did we save the outcome?                                       | Record `crosswinds.result.write` around the managed room's atomic terminal result write. In `room_process.rs` and `storage.rs`, record `crosswinds.result.persist` for a real persistence attempt, with outcomes for committed, already applied and failed. Track time from room completion to durable commit so fast matches and slow persistence are visible separately.                                                                                                                                                                                                                                                                                                                                  |

For one-to-one handoffs, propagate W3C Trace Context and keep the original trace. For
fan-in and work resumed by a later poll, use links to the relevant earlier traces rather
than keeping requests open through a queue wait. Use bounded static operation names.
The YAML contract uses the exact span names in this proposal. With gotel v0.14.4,
`Application::operation` prepends its service name, so use a small source-owned tracer
wrapper for these names or add a configurable prefix policy to gotel before using its
operation helper. Route charts use standard HTTP attributes independent of span naming.

## Metrics, alerts and collection policy

| Dashboard gauge                                                                                           | Value and scope                                                                                                                                                                                                                                                                                                                                                                            |
| --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `crosswinds.queue.players`, `crosswinds.queue.oldest_wait`                                                | Number of waiting players and age in seconds of the oldest waiting ticket; oldest age is absent when empty.                                                                                                                                                                                                                                                                                |
| `crosswinds.server.tick.p95`, `crosswinds.server.tick.overrun_ratio`                                      | Active-play tick CPU duration in ms and fraction above the effective period. Normal play is 60 Hz, about 16.67 ms. Publish one point per complete 10-second playing window with at least 300 tick samples, tagged `crosswinds.region`, `crosswinds.room_mode` and `crosswinds.rate_mode`. Reset windows on phase or rate changes. Do not re-publish an old window when the room goes idle. |
| `crosswinds.server.snapshot.bytes.p95`                                                                    | Largest per-connected-seat p95 of snapshot payload sizes for one process window, in bytes. Record actual encoded bytes at the boundary and keep UDP link bytes separate.                                                                                                                                                                                                                   |
| `crosswinds.client.snapshot_gap.p95`, `crosswinds.client.snapshot_age.p95`, `crosswinds.client.frame.p95` | During network play, use monotonic time for gaps between accepted snapshots, time since the latest accepted snapshot and frame duration. Publish p95 by process window in ms. Snapshot age here measures local staleness, not one-way network latency.                                                                                                                                     |

Also record histograms for individual tick and frame durations with boundaries around
their budgets, plus counters for misses, input rejection by reason, reconnect outcome
and snapshot acceptance. The dashboards display the worst reported window per chart
bucket. These gauge rollups are useful for finding an outlier. Use merged histogram
bucket counts for a fleet-wide percentile. Never average process p95s. Compare transport
RTT, scheduler delay, snapshot age and frame stalls on the same capture to distinguish
network issues from work left on the main thread.

The five initial alerts use a five-minute cooldown. They cover terminal provisioning
failure, repeated result-persistence failure, repeated worker cycle failure
(`crosswinds.queue.cycle_failure`), repeated 5xx for queue mutations, and sustained
authoritative tick overruns. Emit the worker failure once per failed cycle, including an
advisory-lock query failure before the worker exits. Give operational errors OTel
`ERROR` status. The tick rule requires over 5% misses in at least three recent reporting
windows from one managed, normal-rate instance. The first thresholds are development
starting points. The alert engine looks at the dedicated collector's recent data across
sessions, while dashboards use the selected session and the last 30 minutes. Avoid a
queue-age page until the system can distinguish compatible demand from an empty or
unmatchable local queue. If a deployed worker is expected to run continuously, add an
externally monitored heartbeat with that deployment's schedule.

Keep local milestone traces and use a separate policy for repetitive traffic. Count all
polls/probes in metrics, throttle routine success traces and retain actionable failures.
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
   tests and transport fixtures as the starting point. Add fixtures for a no-compatible-
   cohort queue, launch failure, a missed tick budget and a transient database failure.
2. Use Spaniel's `traceassert` or the live trace API to assert HTTP parentage, queue links,
   parentage across worker-to-room spawn, correlated logs and stable labels. Assert that
   sensitive fields and seeded secret values are absent and that metrics from two rooms
   remain distinct. Check healthy, empty and triggering states in alert previews.
3. Run the same scripted match with telemetry off, on, and with OTLP unreachable. Compare
   p95/p99 authoritative tick and frame cost, memory and telemetry volume. Start with an
   overhead target below 0.5 ms added to normal p95 tick cost on the same machine and a
   bounded memory footprint under exporter backpressure. Verify gameplay still progresses
   with a stopped collector and that normal exit flushes terminal spans.
