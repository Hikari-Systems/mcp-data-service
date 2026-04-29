use actix_web::{web, HttpResponse};
use tracing::error;
use uuid::Uuid;

use crate::models::mcp_client::{self, UpsertMcpClient};
use crate::AppState;

pub(crate) async fn get(
    state: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> HttpResponse {
    let id = path.into_inner();
    match mcp_client::get(&state.pool, id).await {
        Ok(Some(c)) => HttpResponse::Ok().json(c),
        Ok(None) => HttpResponse::NoContent().body("No MCP client found"),
        Err(e) => {
            error!("Error getting mcp client {id}: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}

pub(crate) async fn upsert(
    state: web::Data<AppState>,
    path: web::Path<Uuid>,
    body: web::Json<UpsertMcpClient>,
) -> HttpResponse {
    let id = path.into_inner();
    match mcp_client::upsert(&state.pool, id, body.into_inner()).await {
        Ok(c) => HttpResponse::Ok().json(c),
        Err(e) => {
            error!("Error upserting mcp client {id}: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}
