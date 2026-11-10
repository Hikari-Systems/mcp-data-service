use anyhow::Result;
use chrono::Duration;
use sqlx::PgPool;

/// Sliding-window rate-limit check.
///
/// Counts attempts from `ip` newer than `window_ms` ago. If the count is below
/// `max`, records a new attempt and returns `Ok(true)`. Otherwise leaves the
/// table untouched and returns `Ok(false)`. Mirrors the in-memory
/// `recordAndCheckRate` in `hs.utils/lib/mcp-auth/dcr.ts`.
#[tracing::instrument(skip_all, name = "db.dcr_attempt.record_and_check", fields(db.system.name = "postgresql"))]
pub async fn record_and_check(pool: &PgPool, ip: &str, window_ms: i64, max: i64) -> Result<bool> {
    let mut tx = pool.begin().await?;

    let cutoff = chrono::Utc::now() - Duration::milliseconds(window_ms);
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1 AND attempted_at > $2",
    )
    .bind(ip)
    .bind(cutoff)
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
    Ok(true)
}
