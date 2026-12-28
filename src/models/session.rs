use anyhow::Result;
use serde_json::Value as Json;
use sqlx::PgPool;

/// Return the stored `initialize_params` for a session, or `None` if it does
/// not exist or has expired.
#[tracing::instrument(skip_all, name = "db.session.get", fields(db.system.name = "postgresql"))]
pub async fn get(pool: &PgPool, session_id: &str) -> Result<Option<Json>> {
    let row: Option<(Json,)> = sqlx::query_as(
        "SELECT initialize_params FROM mcp_session
         WHERE session_id = $1 AND expires_at > now()",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(params,)| params))
}

/// Longest session lifetime stored, 10 years: callers ask for 24 hours, and a value past what
/// Postgres can add to a timestamp would fail the write.
const MAX_TTL_MS: i64 = 10 * 365 * 24 * 60 * 60 * 1000;

/// Upsert a session's `initialize_params`, (re)setting its expiry `ttl_ms`
/// milliseconds into the future.
#[tracing::instrument(skip_all, name = "db.session.upsert", fields(db.system.name = "postgresql"))]
pub async fn upsert(
    pool: &PgPool,
    session_id: &str,
    initialize_params: &Json,
    ttl_ms: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO mcp_session (session_id, initialize_params, expires_at)
         VALUES ($1, $2, now() + (($3::double precision) * interval '1 millisecond'))
         ON CONFLICT (session_id) DO UPDATE SET
             initialize_params = EXCLUDED.initialize_params,
             expires_at        = EXCLUDED.expires_at",
    )
    .bind(session_id)
    .bind(initialize_params)
    .bind(ttl_ms.clamp(0, MAX_TTL_MS))
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete a session row (idempotent) and opportunistically sweep expired rows.
#[tracing::instrument(skip_all, name = "db.session.delete", fields(db.system.name = "postgresql"))]
pub async fn delete(pool: &PgPool, session_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM mcp_session WHERE session_id = $1")
        .bind(session_id)
        .execute(pool)
        .await?;
    // Best-effort cleanup of expired sessions; ignore errors.
    let _ = sqlx::query("DELETE FROM mcp_session WHERE expires_at < now()")
        .execute(pool)
        .await;
    Ok(())
}
