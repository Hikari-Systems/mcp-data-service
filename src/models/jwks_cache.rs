use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sqlx::PgPool;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct JwksCacheEntry {
    pub auth_server_url: String,
    pub jwks_uri: String,
    pub jwks_document: Json,
    pub fetched_at: DateTime<Utc>,
}

/// Every column `JwksCacheEntry` reads, in place of `SELECT *` / `RETURNING *` (a `*` statement's
/// cached plan breaks on old instances mid-deploy when a migration changes the table).
/// When a migration adds a column to `mcp_jwks_cache`, add it here and to `JwksCacheEntry` in the same change.
pub const MCP_JWKS_CACHE_COLUMNS: &str = "auth_server_url, jwks_uri, jwks_document, fetched_at";

#[derive(Debug, Deserialize)]
pub struct UpsertJwksCacheEntry {
    pub auth_server_url: String,
    pub jwks_uri: String,
    pub jwks_document: Json,
}

#[tracing::instrument(skip_all, name = "db.jwks_cache.get", fields(db.system.name = "postgresql"))]
pub async fn get(pool: &PgPool, auth_server_url: &str) -> Result<Option<JwksCacheEntry>> {
    // Not SELECT *: MCP_JWKS_CACHE_COLUMNS must stay in sync with mcp_jwks_cache's full column list (cached-plan breakage mid-deploy).
    let row = sqlx::query_as::<_, JwksCacheEntry>(sqlx::AssertSqlSafe(format!(
        "SELECT {MCP_JWKS_CACHE_COLUMNS} FROM mcp_jwks_cache WHERE auth_server_url = $1"
    )))
    .bind(auth_server_url)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

#[tracing::instrument(skip_all, name = "db.jwks_cache.upsert", fields(db.system.name = "postgresql"))]
pub async fn upsert(pool: &PgPool, input: UpsertJwksCacheEntry) -> Result<JwksCacheEntry> {
    // Not RETURNING *: MCP_JWKS_CACHE_COLUMNS must stay in sync with mcp_jwks_cache's full column list (cached-plan breakage mid-deploy).
    let row = sqlx::query_as::<_, JwksCacheEntry>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_jwks_cache (auth_server_url, jwks_uri, jwks_document)
         VALUES ($1, $2, $3)
         ON CONFLICT (auth_server_url) DO UPDATE SET
             jwks_uri      = EXCLUDED.jwks_uri,
             jwks_document = EXCLUDED.jwks_document,
             fetched_at    = now()
         RETURNING {MCP_JWKS_CACHE_COLUMNS}"
    )))
    .bind(&input.auth_server_url)
    .bind(&input.jwks_uri)
    .bind(&input.jwks_document)
    .fetch_one(pool)
    .await?;
    Ok(row)
}
