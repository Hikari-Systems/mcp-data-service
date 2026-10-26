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

Modeled directly on `oauth2-data-service`: actix-web 4, sqlx 0.8 / Postgres,
`hs-utils` v0.2.7. No S3, no external HTTP, no file I/O beyond config and the
DB. Authentication is `X-Api-Key` via `hs_utils::middleware::ApiKey`,
exempted from `/healthcheck`.

---

## Codebase map

```
src/
  main.rs                         — startup: config, pool, migrations, server bind
                                    ApiKey middleware wraps a scope("") so /healthcheck
                                    stays open
  config.rs                       — AppConfig { server, log, auth { apiKey }, db }
  models/
    mcp_client.rs                 — get(uuid), upsert(uuid, payload)
    dcr_attempt.rs                — record_and_check(ip, window_ms, max)
    jwks_cache.rs                 — get(auth_server_url), upsert(...)
    asm_cache.rs                  — get(asm_uri), upsert(...)
  routes/
    mod.rs                        — registers all routes on ServiceConfig
    mcp_client.rs                 — GET/PUT /api/mcpClient/{client_id}
    dcr_attempt.rs                — POST /api/mcpDcrAttempt/recordAndCheck
    jwks_cache.rs                 — GET/PUT /api/mcpJwksCache/byAuthServer
    asm_cache.rs                  — GET/PUT /api/mcpAsmCache/byUri (server-side TTL filter)
migrations/
  0001_initial.sql                — single migration; IF NOT EXISTS throughout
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
inserting if `count >= max`, otherwise inserts and returns `true`. Don't be
tempted to `INSERT … RETURNING (SELECT count …)` — that records the rejected
attempt and lets a busy IP keep itself rate-limited indefinitely.

### ASM cache TTL is server-side
`GET /api/mcpAsmCache/byUri` accepts an optional `ttlMs` query param. When
present, entries older than `now() - ttlMs` are returned as `204 No Content`.
This avoids timezone-of-`fetched_at` ambiguity on the consumer (Postgres
`TIMESTAMP WITHOUT TIME ZONE` columns serialize without a `Z` suffix and
`Date.parse` would treat that as local time on the JS side).

### JSONB columns
`redirect_uris`, `grant_types`, `response_types`, `jwks_document`, and
`asm_cache.body` are all `JSONB`. Models use `serde_json::Value` and bind
with `.bind(&value)`. No `#[sqlx(json)]` is needed because the columns are
already JSONB at the DB level.

### Timestamps — NaiveDateTime, not DateTime<Utc>
`TIMESTAMP WITHOUT TIME ZONE` columns map to `NaiveDateTime`, matching the
sibling services. The DCR sliding window passes a `cutoff: NaiveDateTime`
computed from `chrono::Utc::now().naive_utc()`.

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

All migrations are `IF NOT EXISTS` so the file can be re-run safely.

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
