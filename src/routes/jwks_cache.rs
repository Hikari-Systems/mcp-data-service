use actix_web::{web, HttpResponse};
use serde::Deserialize;
use tracing::error;

use crate::models::jwks_cache::{self, UpsertJwksCacheEntry};
use crate::AppState;

#[derive(Debug, Deserialize)]
pub(crate) struct ByAuthServerQuery {
    #[serde(rename = "authServerUrl")]
    pub auth_server_url: String,
}

pub(crate) async fn get(
    state: web::Data<AppState>,
    query: web::Query<ByAuthServerQuery>,
) -> HttpResponse {
    match jwks_cache::get(&state.pool, &query.auth_server_url).await {
        Ok(Some(entry)) => HttpResponse::Ok().json(entry),
        Ok(None) => HttpResponse::NoContent().body("No JWKS cache entry"),
        Err(e) => {
            error!("Error getting jwks cache entry: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}

pub(crate) async fn upsert(
    state: web::Data<AppState>,
    body: web::Json<UpsertJwksCacheEntry>,
) -> HttpResponse {
    match jwks_cache::upsert(&state.pool, body.into_inner()).await {
        Ok(entry) => HttpResponse::Ok().json(entry),
        Err(e) => {
            error!("Error upserting jwks cache entry: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}
