# mcp-data-service

Postgres-backed shared state for the MCP OAuth 2.1 resource-server middleware in
[`@hikari-systems/hs.utils`](https://github.com/Hikari-Systems/hs-utils). MCP
servers call this service via the `createDb*`
factories in `hs.utils/lib/mcp-auth/dbStores.ts` so that registrations, DCR
rate limits, JWKS documents and authorization-server metadata are visible
across replicas instead of living in per-process Maps.

Rust / actix-web 4 / sqlx 0.8.

---

## What it stores

| Table | Purpose | Backing TS Map (now retired) |
|---|---|---|
| `mcp_client` | RFC 7591 dynamic client registrations | `createClientStore()` |
| `mcp_dcr_attempt` | One row per DCR `POST /register` attempt; sliding-window rate limit | `dcrRateLimit` |
| `mcp_jwks_cache` | Cached JWKS document per authorization-server URL | `jwksUriCache` + `jwksCache` |
| `mcp_asm_cache` | Sanitised authorization-server metadata (RFC 8414 §2 fields) with TTL filter | `asmCache` |

All endpoints require `X-Api-Key` (configurable, see below). `/healthcheck`
does not.

---

## API

### `GET /healthcheck`
Returns `200 OK` with body `OK`. No auth.

```bash
curl http://localhost:3013/healthcheck
```

---

### `GET /api/mcpClient/:client_id`
Look up a registered MCP client. `204 No Content` if not found.

```bash
curl -H 'X-Api-Key: test' http://localhost:3013/api/mcpClient/<uuid>
```

**Response `200 OK`**
```json
{
  "client_id": "550e8400-e29b-41d4-a716-446655440000",
  "client_id_issued_at": 1700000000,
  "redirect_uris": ["https://client.example/cb"],
  "grant_types": ["authorization_code"],
  "response_types": ["code"],
  "token_endpoint_auth_method": "none",
  "created_at": "2026-04-29T12:00:00",
  "updated_at": "2026-04-29T12:00:00"
}
```

---

### `PUT /api/mcpClient/:client_id`
Insert or upsert a client registration. The `client_id` in the path is the
canonical key — the body must not include it.

```bash
curl -X PUT -H 'X-Api-Key: test' -H 'Content-Type: application/json' \
  http://localhost:3013/api/mcpClient/$(uuidgen) \
  -d '{
    "client_id_issued_at": 1700000000,
    "redirect_uris": ["https://client.example/cb"],
    "grant_types": ["authorization_code"],
    "response_types": ["code"],
    "token_endpoint_auth_method": "none"
  }'
```

**Response `200 OK`** — full row.

---

### `POST /api/mcpDcrAttempt/recordAndCheck`
Atomically counts attempts from `ip` newer than `windowMs` ago (concurrent calls for
one `ip` take turns). If under
`max`, records a new attempt and returns `{"allowed": true}`. Otherwise leaves
the table untouched and returns `{"allowed": false}`. Attempts older than 30 days are
deleted.

```bash
curl -X POST -H 'X-Api-Key: test' -H 'Content-Type: application/json' \
  http://localhost:3013/api/mcpDcrAttempt/recordAndCheck \
  -d '{"ip":"203.0.113.5","windowMs":60000,"max":5}'
```

**Response `200 OK`**
```json
{ "allowed": true }
```

---

### `GET /api/mcpJwksCache/byAuthServer?authServerUrl=…`
Returns the cached JWKS document for an authorization server, or `204` if
absent.

```bash
curl -H 'X-Api-Key: test' \
  "http://localhost:3013/api/mcpJwksCache/byAuthServer?authServerUrl=https%3A%2F%2Fas.example"
```

---

### `PUT /api/mcpJwksCache/byAuthServer`
Upserts the cached JWKS for an authorization server.

```bash
curl -X PUT -H 'X-Api-Key: test' -H 'Content-Type: application/json' \
  http://localhost:3013/api/mcpJwksCache/byAuthServer \
  -d '{
    "auth_server_url": "https://as.example",
    "jwks_uri": "https://as.example/.well-known/jwks.json",
    "jwks_document": { "keys": [ ... ] }
  }'
```

---

### `GET /api/mcpAsmCache/byUri?asmUri=…&ttlMs=300000`
Returns the cached authorization-server metadata for the given URI. The
optional `ttlMs` query param makes the server treat entries older than that
many milliseconds as missing (`204`), so the caller refreshes from upstream.

```bash
curl -H 'X-Api-Key: test' \
  "http://localhost:3013/api/mcpAsmCache/byUri?asmUri=https%3A%2F%2Fas.example%2F.well-known%2Foauth-authorization-server&ttlMs=300000"
```

---

### `PUT /api/mcpAsmCache/byUri`
Upserts the cached metadata.

```bash
curl -X PUT -H 'X-Api-Key: test' -H 'Content-Type: application/json' \
  http://localhost:3013/api/mcpAsmCache/byUri \
  -d '{
    "asm_uri": "https://as.example/.well-known/oauth-authorization-server",
    "body": { "issuer": "https://as.example", "code_challenge_methods_supported": ["S256"] }
  }'
```

---

## Configuration

`config.json` holds the defaults. `${CONFIG_PATH:-/sandbox}/config.json` is
merged over it when present, then env vars override using `__` as the path
separator with exact camelCase segments. `[SECRET]:/path` values are read last.

```json
{
  "server":  { "port": 3000, "apiKey": "" },
  "log":     { "level": "debug" },
  "db": {
    "database": "mcp-data-service",
    "host":     "mcp-data-service-db",
    "port":     "5432",
    "username": "mcp-data-service",
    "password": "mcp-data-service"
  }
}
```

Common overrides:

```bash
server__apiKey=...real-secret...
db__host=postgres
db__password=...
log__level=info
server__port=3000
```

When `server.apiKey` is the empty string, the service runs **without auth** and
logs a warning on every request — useful for local dev only.

---

## Docker / Deployment

```bash
docker compose up --build
```

Listens on host port `3013` (mapped to container `3000`). The accompanying
Postgres container is exposed on a random host port.

Two-stage Dockerfile mirrors the other services: cache deps with a stub
`main.rs`, then build the real binary; runtime layer is `debian:bookworm-slim`
running as `appuser` (UID 1000). Cold builds take ~25–35 min; subsequent
builds hit the dep-cache layer in ~2 min.

---

## Wiring it up from `hs.utils`

The middleware-side helpers default to talking to this service. From an MCP
server's `config.json`:

```json
{
  "mcpDataService": {
    "url":    "http://mcp-data-service:3000",
    "apiKey": "..."
  }
}
```

Then in your MCP server's express setup:

```ts
import { applyMcpAuth, loadAuthConfig } from '@hikari-systems/hs.utils';
applyMcpAuth(app, loadAuthConfig());
```

That registers `/.well-known/oauth-protected-resource`,
`/.well-known/oauth-authorization-server`,
`/.well-known/client-metadata/:client_id`, optional `POST /register`, and the
bearer-token middleware — all backed by this service.

---

## Development

Requires a running Postgres. The simplest path is to start just the database
container:

```bash
docker compose up -d mcp-data-service-db
db__host=localhost cargo run
```

Compile check without a database:

```bash
cargo check
```

---

## Licence

Copyright 2026 Hikari Systems. Apache License 2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
