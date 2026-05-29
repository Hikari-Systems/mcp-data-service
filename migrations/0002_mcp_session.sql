-- Shared MCP streamable-HTTP transport sessions, so any replica behind the
-- load balancer can serve a session another replica created. Stores only the
-- client's original `initialize` params (raw MCP InitializeRequestParams,
-- camelCase JSON); a replica that doesn't hold the live session loads this and
-- replays initialize locally. Keyed by Mcp-Session-Id (arbitrary string).
CREATE TABLE IF NOT EXISTS mcp_session (
    session_id        TEXT      PRIMARY KEY,
    initialize_params JSONB     NOT NULL,
    created_at        TIMESTAMP NOT NULL DEFAULT now(),
    expires_at        TIMESTAMP NOT NULL
);

CREATE INDEX IF NOT EXISTS mcp_session_expires ON mcp_session (expires_at);
