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

#[derive(Debug, Deserialize)]
pub struct UpsertJwksCacheEntry {
    pub auth_server_url: String,
    pub jwks_uri: String,
    pub jwks_document: Json,
}

pub async fn get(pool: &PgPool, auth_server_url: &str) -> Result<Option<JwksCacheEntry>> {
    let row = sqlx::query_as::<_, JwksCacheEntry>(
        "SELECT * FROM mcp_jwks_cache WHERE auth_server_url = $1",
    )
    .bind(auth_server_url)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn upsert(pool: &PgPool, input: UpsertJwksCacheEntry) -> Result<JwksCacheEntry> {
    let row = sqlx::query_as::<_, JwksCacheEntry>(
        "INSERT INTO mcp_jwks_cache (auth_server_url, jwks_uri, jwks_document)
         VALUES ($1, $2, $3)
         ON CONFLICT (auth_server_url) DO UPDATE SET
             jwks_uri      = EXCLUDED.jwks_uri,
             jwks_document = EXCLUDED.jwks_document,
             fetched_at    = now()
         RETURNING *",
    )
    .bind(&input.auth_server_url)
    .bind(&input.jwks_uri)
    .bind(&input.jwks_document)
    .fetch_one(pool)
    .await?;
    Ok(row)
}
