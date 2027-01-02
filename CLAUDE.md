# CLAUDE.md — mcp-data-service

Guidance for AI assistants working on this codebase.

---

## What this service does

Persists shared state for the MCP OAuth 2.1 resource-server middleware in
`@hikari-systems/hs.utils` (added in commit `2a74bcb`):

1. RFC 7591 dynamic client registrations
2. DCR rate-limit attempts (sliding window)
3. JWKS document cache per authorization-server URL
4. Authorization-server metadata cache (RFC 8414 §2 fields, with TTL filter)
5. MCP sessions, by session id, until they expire

Built on actix-web 4, sqlx 0.9 / Postgres,
`hs-utils` v0.54.0. No S3, no external HTTP, no file I/O beyond config and the
DB. Authentication is `X-Api-Key` via `hs_utils::middleware::ApiKey`,
exempted from `/healthcheck`.

---

## Codebase map

```
src/
  main.rs                         — startup: config, pool, migrations, server bind
                                    ApiKey middleware wraps a scope("") so /healthcheck
                                    stays open
  config.rs                       — AppConfig { server { port, apiKey }, log, db, otel }
  models/
    mcp_client.rs                 — get(uuid), upsert(uuid, payload)
    cutoff.rs                     — cutoff(ms): "now minus ms" that clamps instead of overflowing
    dcr_attempt.rs                — record_and_check(ip, window_ms, max); purges old attempts
    jwks_cache.rs                 — get(auth_server_url), upsert(...)
    asm_cache.rs                  — get(asm_uri), upsert(...)
  routes/
    mod.rs                        — registers all routes on ServiceConfig
    mcp_client.rs                 — GET/PUT /api/mcpClient/{client_id}
    dcr_attempt.rs                — POST /api/mcpDcrAttempt/recordAndCheck
    jwks_cache.rs                 — GET/PUT /api/mcpJwksCache/byAuthServer
    asm_cache.rs                  — GET/PUT /api/mcpAsmCache/byUri (server-side TTL filter)
migrations/
  0001_initial.sql                — clients, DCR attempts, JWKS and ASM caches
  0002_mcp_session.sql            — stored MCP sessions
  0003_timestamptz.sql            — converts every timestamp to TIMESTAMPTZ
config.json                       — defaults baked into the image
```

---

## Critical implementation decisions

### ApiKey middleware vs healthcheck
`/healthcheck` is registered on the bare `App` **before** entering the
`web::scope("").wrap(ApiKey(...))` group. That keeps probes able to reach the
healthcheck without a key while every `/api/*` route requires one. Pattern
from `hs-utils-rs/src/middleware.rs:103`.

### `record_and_check` semantics
Mirror the in-memory `recordAndCheckRate` in `hs.utils/lib/mcp-auth/dcr.ts`:
**count first, insert only when allowed**. The function opens a transaction,
counts rows where `attempted_at > now() - windowMs`, returns `false` without
inserting if `count >= max`, otherwise inserts and returns `true`. An advisory lock
on the ip, taken first, keeps concurrent requests from all counting before any
inserts. A recorded attempt then deletes up to 1000 attempts older than 30 days
(`RETENTION_MS`; callers' window is 60 s). Don't be
tempted to `INSERT … RETURNING (SELECT count …)` — that records the rejected
attempt and lets a busy IP keep itself rate-limited indefinitely.

### ASM cache TTL is server-side
`GET /api/mcpAsmCache/byUri` accepts an optional `ttlMs` query param. When
present, entries older than `now() - ttlMs` are returned as `204 No Content`.
The consumer never compares clocks. `ttlMs` and `windowMs` come from the caller, so
both go through `cutoff(ms)`, which clamps values chrono would panic on.

### JSONB columns
`redirect_uris`, `grant_types`, `response_types`, `jwks_document`, and
`asm_cache.body` are all `JSONB`. Models use `serde_json::Value` and bind
with `.bind(&value)`. No `#[sqlx(json)]` is needed because the columns are
already JSONB at the DB level.

### Timestamps — DateTime<Utc>
`0003` converted every timestamp column to `TIMESTAMPTZ`, which maps to
`DateTime<Utc>`. sqlx will not decode one into a `NaiveDateTime`.

### sqlx queries
Runtime queries (`query_as::<_, Row>(sql).bind(value)`), not the compile-time
macros. The macros require `DATABASE_URL` at compile time, which would break
Docker builds.

### TLS / OpenSSL
`runtime-tokio-rustls` everywhere — no `openssl`/`pkg-config` in the build.

---

## Database schema

| Logical | Postgres table | Notes |
|---|---|---|
| ClientRegistration | `mcp_client` | `client_id UUID PK`, `client_id_issued_at BIGINT`, JSONB arrays |
| DCR rate-limit attempt | `mcp_dcr_attempt` | `BIGSERIAL` id, `ip TEXT`, indexed on `(ip, attempted_at DESC)` |
| JWKS document | `mcp_jwks_cache` | `auth_server_url TEXT PK` |
| ASM metadata | `mcp_asm_cache` | `asm_uri TEXT PK` |
| MCP session | `mcp_session` | `session_id` PK, `expires_at`; a read ignores expired rows |


---

## Response codes

- `200` — found / upserted
- `204 No Content` — not found, or stale (ASM cache + ttlMs)
- `401` — missing or wrong `X-Api-Key`
- `500` — internal error

`POST /api/mcpDcrAttempt/recordAndCheck` always returns `200` with a body of
`{ "allowed": true | false }`; the caller decides what to do with it.

---

## Adding new endpoints

1. Add the DB function to the relevant `models/` file.
2. Add the handler to the relevant `routes/` file (`pub(crate)` visibility on
   handlers and request structs).
3. Register the route in `routes/mod.rs`. Place static paths before wildcard
   paths (e.g. `/byAuthServer` before `/{id}` if both ever co-exist).

---

## Local sanity check

```bash
docker compose up -d mcp-data-service-db
db__host=localhost cargo run
```

Then from another shell:

```bash
ID=$(uuidgen)

# Upsert a registration
curl -X PUT -H 'X-Api-Key: test' -H 'Content-Type: application/json' \
  "http://localhost:3000/api/mcpClient/$ID" \
  -d '{
    "client_id_issued_at": 1700000000,
    "redirect_uris": ["https://client.example/cb"],
    "grant_types": ["authorization_code"],
    "response_types": ["code"],
    "token_endpoint_auth_method": "none"
  }'

# Read it back
curl -H 'X-Api-Key: test' "http://localhost:3000/api/mcpClient/$ID"

# Rate limit: first 5 allowed, 6th blocked
for i in 1 2 3 4 5 6; do
  curl -s -X POST -H 'X-Api-Key: test' -H 'Content-Type: application/json' \
    http://localhost:3000/api/mcpDcrAttempt/recordAndCheck \
    -d '{"ip":"203.0.113.5","windowMs":60000,"max":5}'
  echo
done
```

---

## Running tests

```bash
cargo test
TEST_DATABASE_URL=postgres://... cargo test   # also runs the db_tests in main.rs; use a throwaway database
cargo test --test architecture   # architecture guards only (no database)
cargo clippy --all-targets --all-features -- -D warnings
```

---

## Architecture guards

**Archetype: data service.** It owns the schema for the MCP resource-server
middleware's shared state and presents it as REST operations on entities. A
leaf backing service: API-key auth only, no GraphQL, no outbound calls.
Controllers and MCP servers enforce different rules; see the `hs-rust-archunit`
skill.

`tests/architecture.rs` uses ArchUnitRust (`archunit` dev-dependency). The
Dockerfile runs it, so a violation fails the image build. It enforces:

- **Layers:** `routes/**` (REST) → `models/**` (entities and SQL), never the
  reverse. `config.rs` is a leaf that only `main.rs` uses. No cycles (`main.rs`,
  which holds `AppState`, is the composition root).
- **SQL confinement:** sqlx only in `models/**` and `main.rs` (pool, `migrate!`,
  health probe). Route handlers hold no SQL text and never touch the driver.
- **Crate confinement:** actix-web only in `routes/**` and `main.rs`. tokio and
  hs-utils only in `main.rs` (and hs-utils in `config.rs`). No axum,
  async-graphql, rmcp, reqwest or other HTTP stacks.
- **Variant: stored MCP sessions.** It *stores* MCP sessions as entities for
  other containers (`/api/mcpSession/{id}`, read and written by the hs-utils
  `DbSessionStore` client). The session-store vocabulary is allowed only in the
  session entity files (`models/session.rs`, `routes/session.rs`);
  identity-provider idioms (Kratos, Hydra, web login, userinfo) are banned
  everywhere. It never resolves identity itself.
- **12-factor:** env access only in `config.rs` and `main.rs`. No hard-coded
  URLs in models or routes. No cache or other DB crates (the JWKS/AS-metadata
  "caches" are Postgres tables). No filesystem writes (reads only in
  `config.rs`). No shared mutable statics. Only `main.rs` binds a port. actix's
  graceful shutdown, with the OTel guard held for the whole of `main`. No
  `println!` outside `main.rs`.
- **Observability contract:** OTel is default, by-design behaviour. `main.rs`
  calls `hs_utils::otel::init` and wraps the app in `actix_trace()` (a server
  span per request). Every `pub async fn` in `models/**` is
  `#[tracing::instrument(skip_all, name = "db.<entity>.<op>", fields(db.system.name = "postgresql"))]`.
  Every spawn carries its own `.instrument(..)`/`.in_current_span()`, no bare `.send().await`, no untraced non-HTTP
  backends, `config.json` declares `otel.serviceName`. Export is switched on by
  `otel__enabled`.

If a change trips a guard, fix the design rather than the test. Loosen a rule only
as a deliberate, reviewed decision.

## Opengrep rules

`.github/workflows/opengrep.yml` scans pull requests and builds; a finding, warning or error, stops the image being
tagged. `tests/architecture.rs` covers which module may use what. The Opengrep rules cover what it can't see: the shape
of an expression, statement order, and where a value flows.

- The shared rules come from hs-utils' `opengrep/`, at the tag of the version in `Cargo.lock`, so bumping hs-utils can
  bring new ones: read its migration note.
- `.opengrep/classes`: the hs-utils rule classes this service opts into. Don't copy one of their rules here.
  - `api`: the API-key scope, `skip_all` on spans, capped limits
  - `postgres`: locks, claims, column types, whole-table writes and migration safety
  - `missing-row-204`: 204 for a missing row
  - `closed-errors`: no error text in a 500
  - `private-paths`: the path redactor installed before serving
- `.opengrep/rules/mcp-data-service.yml`: rules for this service only, with `ruleid:` / `ok:` fixtures in the `.rs`
  beside it. They guard session ids (bearers) in logs and in paths the redactor misses, expired sessions, the registration rate limit's
  lock and count-then-insert order, chrono durations built from callers' values, and cache upserts that must refresh `fetched_at`.
- `.opengrep/applied-migrations`: migrations that have run, which the scan skips. Never edit one, not even to add a
  comment: sqlx checks its checksum at startup. Leave a new migration off the list until it has been scanned.

With a clone of hs-utils-rs at that tag:

```bash
<hs-utils-rs>/opengrep/run.sh scan
```

For a false positive, put `// nosemgrep: <rule-id>` on the line or the line above, with the reason.

## Supply chain and coverage

`.github/workflows/guardrails.yml` also gates the image tag. It fetches every crate in `Cargo.lock` through
Socket Firewall, and runs the tests with a line-coverage floor
(`.coverage-floor`). Raise the floor when coverage rises; never lower it to pass.

## Local traces

`docker compose up -d --build` runs the service with a collector and Jaeger (<http://localhost:16686>, query API
`/api/traces?service=mcp-data-service`). Spans, metrics and logs also go to `dev/out/*.jsonl`. Check a change there.
If another stack holds the ports: `OTLP_PORT=14318 JAEGER_PORT=46686 docker compose up -d`.

---

## Design constraint: no `SELECT *` / `RETURNING *`

Every query names its columns. sqlx caches each prepared statement per pooled connection
with the table's shape at that moment; when a migration adds or drops a column, an
instance still running the old code (mid rolling deploy) fails every `*` query with
`cached plan must not change result type` (hs-deploy, HIK-667, 2026-10-26).

- Each table's full-row column list is one `*_COLUMNS` constant beside its model struct,
  used via `format!` in every query that returns that row.
- Every query that replaced a `SELECT *` / `RETURNING *` carries a comment saying why it is
  not `*` and that its column list must stay in sync with the table's full column list.
  Keep that comment on new queries too.
- **When a migration adds a column, add it to that table's `*_COLUMNS` constant (and any
  inline column list commented as above) and to the struct in the same change.**

---

## Instrumented calls (hs-utils otel)

Traces and metrics come from hs-utils' `otel` module, v0.37.1 and later (this repo is on v0.54.0). All of it is inert until `otel.enabled` is set, so it can land before
a Collector or Honeycomb key exists. The full reference is hs-utils' `CLAUDE.md` (v0.37.0).

**Startup.**
- `let _otel = hs_utils::otel::init(&log_level, &cfg.otel)?;` replaces `logging::init`, with the same level
  string. Call it inside the runtime and hold `_otel` for the whole of `main`; dropping it flushes the
  exporters.
- Add `#[serde(default)] pub otel: hs_utils::otel::OtelConfig` to the config, and ship
  `"otel": { "enabled": "false", "serviceName": "mcp-data-service" }` in `config.json`.
- `.wrap(hs_utils::otel::actix_trace())` on the `App`, in place of `.wrap(hs_utils::middleware::timing())`
  (feature `otel-actix`). It names spans by route template and adopts the caller's `traceparent`.
- **A path segment that is a credential** (`/hooks/{token}`, a magic-link token): install a redactor before
  serving, `hs_utils::otel::set_path_redactor(redact_fn)`. The layer records the concrete `url.path` otherwise.
  Here `main.rs`'s `redact_path` replaces the session id in `/api/mcpSession/{id}`.
  Replacing a hand-rolled `TraceLayer` that redacted paths means moving its redaction here.

**Outbound HTTP: `.send_traced()`, never `.send()`.**
```rust
use hs_utils::http_client::SendTraced as _;
let resp = state.http.get(&url).header("X-Api-Key", &key).send_traced().await?;
```
- It records the call as a client span with status and duration, with query values redacted.
- With `otel`, it sends `traceparent`, so the service on the other end continues this trace. A bare `.send()` is
  a call no trace can see, and starts an unconnected trace on the far side.
- **A URL that is its own credential** uses `.send_traced_opaque()`, which records only `scheme://host:port`.
  That covers Slack and Discord webhooks, a user-supplied target, and an MCP server URL with a key in it.
- Needs the hs-utils feature `http-client`.
- Once every call is converted, add a `clippy.toml` so new code can't drop out of the trace:
```toml
disallowed-methods = [
    { path = "reqwest::RequestBuilder::send", reason = "use .send_traced() (hs_utils::http_client::SendTraced) so the call is traced and carries traceparent" },
]
```

**Queries.**
- sqlx already logs each statement (target `sqlx::query`, SQL text without bind values).
- For a span per repository call, use `#[tracing::instrument(skip_all, name = "db.<operation>",
  fields(db.system.name = "postgresql"))]`.
- `db.slowqueryms` sets the slow-statement warning (default 1000).

**Name operations, never data.**
- Span names, `client_span`'s system and operation, and metric labels are constants from code.
- No ids, emails, keys, tokens or SQL literals: spans go to a third-party store, and every distinct value is a
  new series there.
- If you need a value, record it as a field in the handler, where a reviewer can see it.

**Metrics need no extra code.** `otel::init` and the layers above report:
- request durations and in-flight requests, by route;
- outbound latency, by host;
- DB pool use;
- process and container CPU, memory, I/O and pressure stall (the container's iowait).

Set `otel__metricsEnabled: "false"` to keep traces only.
