use actix_web::{web, HttpResponse};
use chrono::Duration;
use serde::Deserialize;
use tracing::error;

use crate::models::asm_cache::{self, UpsertAsmCacheEntry};
use crate::AppState;

#[derive(Debug, Deserialize)]
pub(crate) struct ByUriQuery {
    #[serde(rename = "asmUri")]
    pub asm_uri: String,
    /// Optional TTL filter in milliseconds. When set, entries older than this
    /// are treated as missing (204) so the caller refreshes from upstream.
    #[serde(rename = "ttlMs")]
    pub ttl_ms: Option<i64>,
}

pub(crate) async fn get(
    state: web::Data<AppState>,
    query: web::Query<ByUriQuery>,
) -> HttpResponse {
    match asm_cache::get(&state.pool, &query.asm_uri).await {
        Ok(Some(entry)) => {
            if let Some(ttl_ms) = query.ttl_ms {
                let cutoff = chrono::Utc::now().naive_utc() - Duration::milliseconds(ttl_ms);
                if entry.fetched_at < cutoff {
                    return HttpResponse::NoContent().body("Stale ASM cache entry");
                }
            }
            HttpResponse::Ok().json(entry)
        }
        Ok(None) => HttpResponse::NoContent().body("No ASM cache entry"),
        Err(e) => {
            error!("Error getting asm cache entry: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}

pub(crate) async fn upsert(
    state: web::Data<AppState>,
    body: web::Json<UpsertAsmCacheEntry>,
) -> HttpResponse {
    match asm_cache::upsert(&state.pool, body.into_inner()).await {
        Ok(entry) => HttpResponse::Ok().json(entry),
        Err(e) => {
            error!("Error upserting asm cache entry: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}
