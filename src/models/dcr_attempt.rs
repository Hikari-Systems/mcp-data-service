use anyhow::Result;
use sqlx::PgPool;

use super::cutoff::cutoff;

/// How long attempts are kept. The callers' window is 60 s, so nothing this old is ever counted.
const RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// Sliding-window rate-limit check.
///
/// Counts attempts from `ip` newer than `window_ms` ago. If the count is below
/// `max`, records a new attempt and returns `Ok(true)`. Otherwise records
/// nothing and returns `Ok(false)`. Mirrors the in-memory
/// `recordAndCheckRate` in `hs.utils/lib/mcp-auth/dcr.ts`.
#[tracing::instrument(skip_all, name = "db.dcr_attempt.record_and_check", fields(db.system.name = "postgresql"))]
pub async fn record_and_check(pool: &PgPool, ip: &str, window_ms: i64, max: i64) -> Result<bool> {
    let mut tx = pool.begin().await?;

    // One check per ip at a time, or concurrent requests all count before any of them inserts.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mcp_dcr_attempt:' || $1, 0))")
        .bind(ip)
        .execute(&mut *tx)
        .await?;

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1 AND attempted_at > $2",
    )
    .bind(ip)
    .bind(cutoff(window_ms))
    .fetch_one(&mut *tx)
    .await?;

    if count >= max {
        tx.commit().await?;
        return Ok(false);
    }

    sqlx::query("INSERT INTO mcp_dcr_attempt (ip) VALUES ($1)")
        .bind(ip)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    // The attempt is recorded either way: a failed purge is retried by the next one.
    if let Err(e) = purge_old(pool).await {
        tracing::warn!("purging old dcr attempts failed: {e}");
    }
    Ok(true)
}

/// Delete up to 1000 attempts older than [`RETENTION_MS`], skipping any another purge has locked.
async fn purge_old(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query(
        "DELETE FROM mcp_dcr_attempt WHERE id IN (
             SELECT id FROM mcp_dcr_attempt WHERE attempted_at < $1
             ORDER BY id LIMIT 1000 FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(cutoff(RETENTION_MS))
    .execute(pool)
    .await?;
    Ok(())
}
