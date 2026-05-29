use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tracing::error;

use crate::models::session;
use crate::AppState;

/// GET response body: `{ "initializeParams": {…} }` (matches the Rust
/// `DbSessionStore` and the TS session-store client wire contract).
#[derive(Serialize)]
struct SessionResponse {
    #[serde(rename = "initializeParams")]
    initialize_params: Json,
}

/// PUT body: `{ "initializeParams": {…}, "ttlMs": <number> }`.
#[derive(Deserialize)]
pub(crate) struct UpsertSession {
    #[serde(rename = "initializeParams")]
    initialize_params: Json,
    #[serde(rename = "ttlMs")]
    ttl_ms: i64,
}

pub(crate) async fn get(state: web::Data<AppState>, path: web::Path<String>) -> HttpResponse {
    let id = path.into_inner();
    match session::get(&state.pool, &id).await {
        Ok(Some(initialize_params)) => {
            HttpResponse::Ok().json(SessionResponse { initialize_params })
        }
        Ok(None) => HttpResponse::NoContent().body("No session"),
        Err(e) => {
            error!("Error getting session {id}: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}

pub(crate) async fn upsert(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<UpsertSession>,
) -> HttpResponse {
    let id = path.into_inner();
    let body = body.into_inner();
    match session::upsert(&state.pool, &id, &body.initialize_params, body.ttl_ms).await {
        Ok(()) => HttpResponse::Ok().finish(),
        Err(e) => {
            error!("Error upserting session {id}: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}

pub(crate) async fn delete(state: web::Data<AppState>, path: web::Path<String>) -> HttpResponse {
    let id = path.into_inner();
    match session::delete(&state.pool, &id).await {
        Ok(()) => HttpResponse::Ok().finish(),
        Err(e) => {
            error!("Error deleting session {id}: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}
