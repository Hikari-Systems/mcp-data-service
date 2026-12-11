use actix_web::{web, App};
use anyhow::Result;
use sqlx::PgPool;
use tracing::info;

use hs_utils::db::build_pool;

mod config;
mod models;
mod routes;

pub struct AppState {
    pub pool: PgPool,
}

#[derive(serde::Deserialize)]
struct HealthQuery {
    deps: Option<String>,
}

/// `GET /healthcheck` → `OK` (cheap liveness probe the Docker HEALTHCHECK
/// subcommand hits). `?deps=true` additionally runs `SELECT 1` against the
/// database, returning 503 when the pool is unhealthy.
async fn healthcheck(
    state: actix_web::web::Data<AppState>,
    q: actix_web::web::Query<HealthQuery>,
) -> actix_web::HttpResponse {
    let want_deps = matches!(q.deps.as_deref(), Some("true") | Some("1"));
    if !want_deps {
        return actix_web::HttpResponse::Ok().body("OK");
    }
    match sqlx::query("SELECT 1").fetch_one(&state.pool).await {
        Ok(_) => actix_web::HttpResponse::Ok().body("OK"),
        Err(e) => {
            tracing::error!("healthcheck db query failed: {e}");
            actix_web::HttpResponse::ServiceUnavailable().body("db down")
        }
    }
}

/// The session id in `/api/mcpSession/{id}` is the MCP session's bearer: keep it off the server
/// span's `url.path`.
fn redact_path(path: &str) -> String {
    match path.strip_prefix("/api/mcpSession/") {
        Some(rest) if !rest.is_empty() => "/api/mcpSession/{id}".to_string(),
        _ => path.to_string(),
    }
}

#[actix_web::main]
async fn main() -> Result<()> {
    hs_utils::healthcheck::check_subcommand(config::load().map(|c| c.server.port).unwrap_or(3000));

    let cfg = config::load()?;

    let _otel = hs_utils::otel::init(&cfg.log.level, &cfg.otel)?;
    hs_utils::otel::set_path_redactor(redact_path);

    info!("Starting mcp-data-service");

    let pool = build_pool(&cfg.db).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    info!("Migrations applied");

    let state = web::Data::new(AppState { pool });
    let port = cfg.server.port;
    let api_key = cfg.server.api_key.clone();

    hs_utils::server::run(port, move || {
        App::new()
            .app_data(state.clone())
            .wrap(hs_utils::otel::actix_trace())
            .route("/healthcheck", web::get().to(healthcheck))
            .service(
                web::scope("")
                    .wrap(hs_utils::middleware::ApiKey(api_key.clone()))
                    .configure(routes::configure),
            )
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::redact_path;

    #[test]
    fn session_id_is_redacted() {
        assert_eq!(
            redact_path("/api/mcpSession/abc-123"),
            "/api/mcpSession/{id}"
        );
        assert_eq!(redact_path("/api/mcpSession/"), "/api/mcpSession/");
        assert_eq!(redact_path("/api/mcpClient/x"), "/api/mcpClient/x");
    }
}
