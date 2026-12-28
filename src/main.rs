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

/// Against a real Postgres, given as TEST_DATABASE_URL; skipped without it.
#[cfg(test)]
mod db_tests {
    use super::{routes, AppState};
    use hs_utils::middleware::ApiKey;
    use crate::models::{dcr_attempt, session};
    use actix_web::{http::StatusCode, test, web, App};
    use serde_json::json;
    use sqlx::PgPool;

    async fn pool() -> Option<PgPool> {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("skipped: TEST_DATABASE_URL is not set");
            return None;
        };
        let pool = PgPool::connect(&url).await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        Some(pool)
    }

    fn unique(prefix: &str) -> String {
        format!("{prefix}-{}", uuid::Uuid::new_v4())
    }

    #[actix_web::test]
    async fn concurrent_attempts_never_exceed_max() {
        let Some(pool) = pool().await else { return };
        let ip = unique("ip");
        let checks = (0..10).map(|_| {
            let (pool, ip) = (pool.clone(), ip.clone());
            actix_web::rt::spawn(async move {
                dcr_attempt::record_and_check(&pool, &ip, 60_000, 3).await
            })
        });
        let mut allowed = 0;
        for check in checks.collect::<Vec<_>>() {
            allowed += i32::from(check.await.unwrap().unwrap());
        }
        assert_eq!(allowed, 3);
    }

    #[actix_web::test]
    async fn an_attempt_waits_for_the_one_before_it() {
        let Some(pool) = pool().await else { return };
        let ip = unique("ip");
        let mut first = pool.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mcp_dcr_attempt:' || $1, 0))")
            .bind(&ip)
            .execute(&mut *first)
            .await
            .unwrap();
        let second = {
            let (pool, ip) = (pool.clone(), ip.clone());
            actix_web::rt::spawn(async move {
                dcr_attempt::record_and_check(&pool, &ip, 60_000, 1).await
            })
        };
        actix_web::rt::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!second.is_finished());
        sqlx::query("INSERT INTO mcp_dcr_attempt (ip) VALUES ($1)")
            .bind(&ip)
            .execute(&mut *first)
            .await
            .unwrap();
        first.commit().await.unwrap();
        assert!(!second.await.unwrap().unwrap());
    }

    #[actix_web::test]
    async fn old_attempts_are_purged_and_recent_ones_kept() {
        let Some(pool) = pool().await else { return };
        let ip = unique("ip");
        for age in ["31 days", "29 days"] {
            sqlx::query("INSERT INTO mcp_dcr_attempt (ip, attempted_at) VALUES ($1, now() - $2::interval)")
                .bind(&ip)
                .bind(age)
                .execute(&pool)
                .await
                .unwrap();
        }
        // A window longer than the retention still counts what is kept.
        assert!(dcr_attempt::record_and_check(&pool, &ip, i64::MAX, 10).await.unwrap());
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mcp_dcr_attempt WHERE ip = $1")
            .bind(&ip)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 2);
    }

    #[actix_web::test]
    async fn sessions_store_any_ttl_and_expire() {
        let Some(pool) = pool().await else { return };
        let params = json!({"clientInfo": {"name": "t"}});
        let id = unique("session");
        session::upsert(&pool, &id, &params, i64::MAX).await.unwrap();
        assert_eq!(session::get(&pool, &id).await.unwrap(), Some(params.clone()));
        session::upsert(&pool, &id, &params, -1).await.unwrap();
        assert_eq!(session::get(&pool, &id).await.unwrap(), None);
        session::delete(&pool, &id).await.unwrap();
    }

    #[actix_web::test]
    async fn every_route_answers_with_extreme_values() {
        let Some(pool) = pool().await else { return };
        let state = web::Data::new(AppState { pool });
        let app = test::init_service(
            App::new().app_data(state).service(
                web::scope("")
                    .wrap(ApiKey(String::new()))
                    .configure(routes::configure),
            ),
        )
        .await;
        let uri = unique("https://as.example");
        let id = uuid::Uuid::new_v4();
        let ok = StatusCode::OK;
        let put = |path: String, body| test::TestRequest::put().uri(&path).set_json(body);
        let get = |path: String| test::TestRequest::get().uri(&path);
        for (req, want) in [
            (put("/api/mcpAsmCache/byUri".into(), json!({"asm_uri": uri, "body": {}})), ok),
            (get(format!("/api/mcpAsmCache/byUri?asmUri={uri}")), ok),
            (get(format!("/api/mcpAsmCache/byUri?asmUri={uri}&ttlMs={}", i64::MAX)), ok),
            (
                get(format!("/api/mcpAsmCache/byUri?asmUri={uri}&ttlMs={}", i64::MIN)),
                StatusCode::NO_CONTENT,
            ),
            (
                put(
                    "/api/mcpJwksCache/byAuthServer".into(),
                    json!({"auth_server_url": uri, "jwks_uri": uri, "jwks_document": {"keys": []}}),
                ),
                ok,
            ),
            (get(format!("/api/mcpJwksCache/byAuthServer?authServerUrl={uri}")), ok),
            (
                put(
                    format!("/api/mcpClient/{id}"),
                    json!({"client_id_issued_at": 1, "redirect_uris": [], "grant_types": [],
                           "response_types": [], "token_endpoint_auth_method": "none"}),
                ),
                ok,
            ),
            (get(format!("/api/mcpClient/{id}")), ok),
            (
                test::TestRequest::post()
                    .uri("/api/mcpDcrAttempt/recordAndCheck")
                    .set_json(json!({"ip": uri, "windowMs": i64::MIN, "max": 1})),
                ok,
            ),
        ] {
            let resp = test::call_service(&app, req.to_request()).await;
            assert_eq!(resp.status(), want, "{:?}", resp.request().uri());
        }
    }
}
