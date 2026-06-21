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

#[derive(Debug, Deserialize)]
pub struct UpsertAsmCacheEntry {
    pub asm_uri: String,
    pub body: Json,
}

pub async fn get(pool: &PgPool, asm_uri: &str) -> Result<Option<AsmCacheEntry>> {
    let row = sqlx::query_as::<_, AsmCacheEntry>(
        "SELECT * FROM mcp_asm_cache WHERE asm_uri = $1",
    )
    .bind(asm_uri)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn upsert(pool: &PgPool, input: UpsertAsmCacheEntry) -> Result<AsmCacheEntry> {
    let row = sqlx::query_as::<_, AsmCacheEntry>(
        "INSERT INTO mcp_asm_cache (asm_uri, body)
         VALUES ($1, $2)
         ON CONFLICT (asm_uri) DO UPDATE SET
             body       = EXCLUDED.body,
             fetched_at = now()
         RETURNING *",
    )
    .bind(&input.asm_uri)
    .bind(&input.body)
    .fetch_one(pool)
    .await?;
    Ok(row)
}
