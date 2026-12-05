use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct McpClient {
    pub client_id: Uuid,
    pub client_id_issued_at: i64,
    pub redirect_uris: Json,
    pub grant_types: Json,
    pub response_types: Json,
    pub token_endpoint_auth_method: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Every column `McpClient` reads, in place of `SELECT *` / `RETURNING *` (a `*` statement's
/// cached plan breaks on old instances mid-deploy when a migration changes the table).
/// When a migration adds a column to `mcp_client`, add it here and to `McpClient` in the same change.
pub const MCP_CLIENT_COLUMNS: &str = "client_id, client_id_issued_at, redirect_uris, grant_types, response_types, token_endpoint_auth_method, created_at, updated_at";

/// Body shape posted by the hs.utils createDbClientStore — matches the
/// RFC 7591 ClientRegistration response in dcr.ts.
#[derive(Debug, Deserialize)]
pub struct UpsertMcpClient {
    pub client_id_issued_at: i64,
    pub redirect_uris: Json,
    pub grant_types: Json,
    pub response_types: Json,
    pub token_endpoint_auth_method: String,
}

#[tracing::instrument(skip_all, name = "db.mcp_client.get", fields(db.system.name = "postgresql"))]
pub async fn get(pool: &PgPool, client_id: Uuid) -> Result<Option<McpClient>> {
    // Not SELECT *: MCP_CLIENT_COLUMNS must stay in sync with mcp_client's full column list (cached-plan breakage mid-deploy).
    let row = sqlx::query_as::<_, McpClient>(sqlx::AssertSqlSafe(format!(
        "SELECT {MCP_CLIENT_COLUMNS} FROM mcp_client WHERE client_id = $1"
    )))
    .bind(client_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

#[tracing::instrument(skip_all, name = "db.mcp_client.upsert", fields(db.system.name = "postgresql"))]
pub async fn upsert(pool: &PgPool, client_id: Uuid, input: UpsertMcpClient) -> Result<McpClient> {
    // Not RETURNING *: MCP_CLIENT_COLUMNS must stay in sync with mcp_client's full column list (cached-plan breakage mid-deploy).
    let row = sqlx::query_as::<_, McpClient>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_client
             (client_id, client_id_issued_at, redirect_uris, grant_types,
              response_types, token_endpoint_auth_method)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (client_id) DO UPDATE SET
             client_id_issued_at        = EXCLUDED.client_id_issued_at,
             redirect_uris              = EXCLUDED.redirect_uris,
             grant_types                = EXCLUDED.grant_types,
             response_types             = EXCLUDED.response_types,
             token_endpoint_auth_method = EXCLUDED.token_endpoint_auth_method,
             updated_at                 = now()
         RETURNING {MCP_CLIENT_COLUMNS}"
    )))
    .bind(client_id)
    .bind(input.client_id_issued_at)
    .bind(&input.redirect_uris)
    .bind(&input.grant_types)
    .bind(&input.response_types)
    .bind(&input.token_endpoint_auth_method)
    .fetch_one(pool)
    .await?;
    Ok(row)
}
