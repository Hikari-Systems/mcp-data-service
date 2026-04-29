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

#[actix_web::main]
async fn main() -> Result<()> {
    hs_utils::healthcheck::check_subcommand(
        config::load().map(|c| c.server.port).unwrap_or(3000),
    );

    let cfg = config::load()?;

    hs_utils::logging::init(&cfg.log.level);

    info!("Starting mcp-data-service");

    let pool = build_pool(&cfg.db).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    info!("Migrations applied");

    let state = web::Data::new(AppState { pool });
    let port = cfg.server.port;
    let api_key = cfg.auth.api_key.clone();

    hs_utils::server::run(port, move || {
        App::new()
            .app_data(state.clone())
            .wrap(hs_utils::middleware::timing())
            .route("/healthcheck", web::get().to(|| async { "OK" }))
            .service(
                web::scope("")
                    .wrap(hs_utils::middleware::ApiKey(api_key.clone()))
                    .configure(routes::configure),
            )
    })
    .await
}
