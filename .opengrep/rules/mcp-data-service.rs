// Fixtures for mcp-data-service.yml. Never compiled: only the rules read this file.

async fn sessions(pool: &PgPool) {
    // ruleid: expired-session-returned
    sqlx::query_as("SELECT initialize_params FROM mcp_session WHERE session_id = $1");
    // ok: expired-session-returned
    sqlx::query_as(
        "SELECT initialize_params FROM mcp_session
         WHERE session_id = $1 AND expires_at > now()",
    );
}

fn logs(id: &str, body: UpsertSession, e: Error) {
    // ruleid: session-id-logged
    error!("Error getting session {id}: {e}");
    // ruleid: session-id-logged
    error!("Error getting session {}: {e}", id);
    // ruleid: session-id-logged
    error!(session = %id, "Error getting session");
    // ruleid: session-id-logged
    info!(params = ?body.initialize_params, "stored");
    // ok: session-id-logged
    error!("Error getting session: {e}");
}

// ruleid: session-id-logged
#[tracing::instrument(skip_all, name = "db.session.get", fields(db.system.name = "postgresql", session_id))]
pub async fn traced(pool: &PgPool, session_id: &str) {}

// ok: session-id-logged
#[tracing::instrument(skip_all, name = "db.session.get", fields(db.system.name = "postgresql"))]
pub async fn untraced(pool: &PgPool, session_id: &str) {}

async fn starts_without_redactor() {
    let _otel = hs_utils::otel::init(&cfg.log.level, &cfg.otel)?;
    // ruleid: server-started-without-path-redactor
    hs_utils::server::run(port, move || App::new()).await
}

async fn starts_with_redactor() {
    hs_utils::otel::set_path_redactor(redact_path);
    let pool = build_pool(&cfg.db).await?;
    // ok: server-started-without-path-redactor
    hs_utils::server::run(port, move || App::new()).await
}

fn paths(cfg: &mut web::ServiceConfig) {
    // ruleid: session-id-in-unredacted-path
    cfg.route("/api/mcpEvents/{session_id}", web::get().to(events::get));
    // ok: session-id-in-unredacted-path
    cfg.route("/api/mcpSession/{session_id}", web::get().to(session::get));
}

async fn records_refused(pool: &PgPool) -> Result<bool> {
    // ruleid: dcr-attempt-recorded-when-refused
    sqlx::query("INSERT INTO mcp_dcr_attempt (ip) VALUES ($1)").execute(&mut *tx).await?;
    if count >= max {
        return Ok(false);
    }
    Ok(true)
}

async fn records_allowed(pool: &PgPool) -> Result<bool> {
    if count >= max {
        tx.commit().await?;
        return Ok(false);
    }
    // ok: dcr-attempt-recorded-when-refused
    sqlx::query("INSERT INTO mcp_dcr_attempt (ip) VALUES ($1)").execute(&mut *tx).await?;
    Ok(true)
}

fn counts() {
    // ruleid: dcr-count-without-window
    let sql = ("SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1");
    // ruleid: dcr-count-without-window
    let sql = ("SELECT COUNT(*) FROM mcp_dcr_attempt WHERE attempted_at > $1");
    // ok: dcr-count-without-window
    let sql = ("SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1 AND attempted_at > $2");
}

fn upserts() {
    // ruleid: insert-without-on-conflict
    sqlx::query("INSERT INTO mcp_jwks_cache (auth_server_url, jwks_document) VALUES ($1, $2)");
    // ruleid: upsert-keeps-old-time
    sqlx::query("INSERT INTO mcp_asm_cache (asm_uri, body) VALUES ($1, $2) ON CONFLICT (asm_uri) DO UPDATE SET body = EXCLUDED.body");
    // ruleid: upsert-keeps-old-time
    sqlx::query("INSERT INTO mcp_session (session_id, expires_at) VALUES ($1, $2) ON CONFLICT (session_id) DO UPDATE SET initialize_params = EXCLUDED.initialize_params");
    // ok: upsert-keeps-old-time, insert-without-on-conflict
    sqlx::query("INSERT INTO mcp_asm_cache (asm_uri, body) VALUES ($1, $2) ON CONFLICT (asm_uri) DO UPDATE SET body = EXCLUDED.body, fetched_at = now()");
    // ok: upsert-keeps-old-time, insert-without-on-conflict
    sqlx::query("INSERT INTO mcp_session (session_id, expires_at) VALUES ($1, $2) ON CONFLICT (session_id) DO UPDATE SET expires_at = EXCLUDED.expires_at");
}

fn mounts() {
    // ruleid: routes-outside-api-key-scope
    App::new().configure(routes::configure);
    // ruleid: routes-outside-api-key-scope
    App::new().service(web::scope("").configure(routes::configure));
    // ok: routes-outside-api-key-scope, route-after-empty-scope
    App::new().route("/healthcheck", web::get().to(healthcheck)).service(
        web::scope("")
            .wrap(hs_utils::middleware::ApiKey(api_key.clone()))
            .configure(routes::configure),
    );
    // ruleid: route-after-empty-scope
    App::new()
        .service(
            web::scope("")
                .wrap(hs_utils::middleware::ApiKey(api_key.clone()))
                .configure(routes::configure),
        )
        .route("/healthcheck", web::get().to(healthcheck));
}

fn answers(e: anyhow::Error) -> HttpResponse {
    // ruleid: not-found-status
    HttpResponse::NotFound().finish();
    // ok: not-found-status
    HttpResponse::NoContent().body("No session");
    // ruleid: raw-error-in-response
    HttpResponse::InternalServerError().body(e.to_string());
    // ruleid: raw-error-in-response
    rows.map_err(actix_web::error::ErrorInternalServerError)?;
    // ok: raw-error-in-response
    HttpResponse::InternalServerError().finish()
}

// ruleid: naive-timestamp-in-row
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NaiveEntry {
    pub asm_uri: String,
    pub fetched_at: NaiveDateTime,
}

// ok: naive-timestamp-in-row
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct UtcEntry {
    pub asm_uri: String,
    pub fetched_at: DateTime<Utc>,
}

async fn counts_without_lock(pool: &PgPool) -> Result<i64> {
    let mut tx = pool.begin().await?;
    // ruleid: dcr-count-without-lock
    sqlx::query_scalar("SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1 AND attempted_at > $2").fetch_one(&mut *tx).await
}

async fn counts_under_lock(pool: &PgPool) -> Result<i64> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))").bind(ip).execute(&mut *tx).await?;
    // ok: dcr-count-without-lock
    sqlx::query_scalar("SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1 AND attempted_at > $2").fetch_one(&mut *tx).await
}

fn durations(window_ms: i64) {
    // ruleid: caller-duration-can-panic
    Utc::now() - Duration::milliseconds(window_ms);
    // ok: caller-duration-can-panic
    Duration::try_milliseconds(window_ms);
    // ok: caller-duration-can-panic
    Duration::seconds(60);
}
