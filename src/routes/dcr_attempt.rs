use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use tracing::error;

use crate::models::dcr_attempt;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub(crate) struct RecordAndCheckBody {
    pub ip: String,
    #[serde(rename = "windowMs")]
    pub window_ms: i64,
    pub max: i64,
}

#[derive(Debug, Serialize)]
pub(crate) struct RecordAndCheckResponse {
    pub allowed: bool,
}

pub(crate) async fn record_and_check(
    state: web::Data<AppState>,
    body: web::Json<RecordAndCheckBody>,
) -> HttpResponse {
    let RecordAndCheckBody { ip, window_ms, max } = body.into_inner();
    match dcr_attempt::record_and_check(&state.pool, &ip, window_ms, max).await {
        Ok(allowed) => HttpResponse::Ok().json(RecordAndCheckResponse { allowed }),
        Err(e) => {
            error!("Error recording dcr attempt for {ip}: {e}");
            HttpResponse::InternalServerError().finish()
        }
    }
}
