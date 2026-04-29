-- mcp-data-service initial schema.
-- Backs the MCP OAuth 2.1 resource-server middleware in @hikari-systems/hs.utils.

CREATE TABLE IF NOT EXISTS mcp_client (
    client_id                  UUID         PRIMARY KEY,
    client_id_issued_at        BIGINT       NOT NULL,
    redirect_uris              JSONB        NOT NULL,
    grant_types                JSONB        NOT NULL,
    response_types             JSONB        NOT NULL,
    token_endpoint_auth_method TEXT         NOT NULL,
    created_at                 TIMESTAMP    NOT NULL DEFAULT now(),
    updated_at                 TIMESTAMP    NOT NULL DEFAULT now()
);

-- One row per DCR registration attempt; sliding-window count at read time.
CREATE TABLE IF NOT EXISTS mcp_dcr_attempt (
    id           BIGSERIAL    PRIMARY KEY,
    ip           TEXT         NOT NULL,
    attempted_at TIMESTAMP    NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS mcp_dcr_attempt_ip_time
    ON mcp_dcr_attempt (ip, attempted_at DESC);

CREATE TABLE IF NOT EXISTS mcp_jwks_cache (
    auth_server_url TEXT      PRIMARY KEY,
    jwks_uri        TEXT      NOT NULL,
    jwks_document   JSONB     NOT NULL,
    fetched_at      TIMESTAMP NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS mcp_asm_cache (
    asm_uri    TEXT      PRIMARY KEY,
    body       JSONB     NOT NULL,
    fetched_at TIMESTAMP NOT NULL DEFAULT now()
);
