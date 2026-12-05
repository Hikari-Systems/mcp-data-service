use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sqlx::PgPool;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct AsmCacheEntry {
    pub asm_uri: String,
    pub body: Json,
    pub fetched_at: DateTime<Utc>,
}

/// Every column `AsmCacheEntry` reads, in place of `SELECT *` / `RETURNING *` (a `*` statement's
/// cached plan breaks on old instances mid-deploy when a migration changes the table).
/// When a migration adds a column to `mcp_asm_cache`, add it here and to `AsmCacheEntry` in the same change.
pub const MCP_ASM_CACHE_COLUMNS: &str = "asm_uri, body, fetched_at";

#[derive(Debug, Deserialize)]
pub struct UpsertAsmCacheEntry {
    pub asm_uri: String,
    pub body: Json,
}

#[tracing::instrument(skip_all, name = "db.asm_cache.get", fields(db.system.name = "postgresql"))]
pub async fn get(pool: &PgPool, asm_uri: &str) -> Result<Option<AsmCacheEntry>> {
    // Not SELECT *: MCP_ASM_CACHE_COLUMNS must stay in sync with mcp_asm_cache's full column list (cached-plan breakage mid-deploy).
    let row = sqlx::query_as::<_, AsmCacheEntry>(sqlx::AssertSqlSafe(format!(
        "SELECT {MCP_ASM_CACHE_COLUMNS} FROM mcp_asm_cache WHERE asm_uri = $1"
    )))
    .bind(asm_uri)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

#[tracing::instrument(skip_all, name = "db.asm_cache.upsert", fields(db.system.name = "postgresql"))]
pub async fn upsert(pool: &PgPool, input: UpsertAsmCacheEntry) -> Result<AsmCacheEntry> {
    // Not RETURNING *: MCP_ASM_CACHE_COLUMNS must stay in sync with mcp_asm_cache's full column list (cached-plan breakage mid-deploy).
    let row = sqlx::query_as::<_, AsmCacheEntry>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_asm_cache (asm_uri, body)
         VALUES ($1, $2)
         ON CONFLICT (asm_uri) DO UPDATE SET
             body       = EXCLUDED.body,
             fetched_at = now()
         RETURNING {MCP_ASM_CACHE_COLUMNS}"
    )))
    .bind(&input.asm_uri)
    .bind(&input.body)
    .fetch_one(pool)
    .await?;
    Ok(row)
}
