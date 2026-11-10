use actix_web::web;

mod asm_cache;
mod dcr_attempt;
mod jwks_cache;
mod mcp_client;
mod session;

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg
        // --- mcpClient ---
        .route("/api/mcpClient/{client_id}", web::get().to(mcp_client::get))
        .route(
            "/api/mcpClient/{client_id}",
            web::put().to(mcp_client::upsert),
        )
        // --- mcpDcrAttempt ---
        .route(
            "/api/mcpDcrAttempt/recordAndCheck",
            web::post().to(dcr_attempt::record_and_check),
        )
        // --- mcpJwksCache ---
        .route(
            "/api/mcpJwksCache/byAuthServer",
            web::get().to(jwks_cache::get),
        )
        .route(
            "/api/mcpJwksCache/byAuthServer",
            web::put().to(jwks_cache::upsert),
        )
        // --- mcpAsmCache ---
        .route("/api/mcpAsmCache/byUri", web::get().to(asm_cache::get))
        .route("/api/mcpAsmCache/byUri", web::put().to(asm_cache::upsert))
        // --- mcpSession ---
        .route("/api/mcpSession/{id}", web::get().to(session::get))
        .route("/api/mcpSession/{id}", web::put().to(session::upsert))
        .route("/api/mcpSession/{id}", web::delete().to(session::delete));
}
