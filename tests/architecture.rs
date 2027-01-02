//! Architecture guards for mcp-data-service, enforced with ArchUnitRust
//! (`archunit`). HIK-757.
//!
//! **Archetype: data service.** It owns the schema for the MCP resource-server
//! middleware's shared state (DCR client registrations, DCR rate-limit
//! attempts, JWKS and AS-metadata caches, MCP sessions; migrations applied at
//! startup) and presents it as REST operations on entities. actix-web lives in
//! `routes/**`, all SQL in `models/**`. A leaf backing service: API-key auth
//! only, no GraphQL, no outbound calls.
//!
//! Variant: it *stores* MCP sessions as entities for other containers (the
//! hs-utils `DbSessionStore` client reads and writes them over REST). Those
//! session rows are ordinary entities; it never resolves identity itself. See
//! `no_sessions_auth_or_graphql`. Controllers and MCP servers enforce different
//! rules; see the `hs-rust-archunit` skill.
//!
//! Two kinds of rule:
//! * dependency rules on archunit's file graph (`depend_on_files`,
//!   `depend_on_external_modules`, layers, cycles). These see `use`, qualified
//!   paths, macros and derives;
//! * source scans via `adhere_to`, for things inside `std` the graph can't
//!   separate (env access, fs writes, println!) and for idioms (spans). The
//!   scans skip `//` comment lines and everything from the first
//!   `#[cfg(test)] mod` on.
//!
//! A selector that matches no files fails its rule, so a renamed module
//! surfaces here instead of silently disabling a guard.

use archunit::{
    assert_passes, pattern, project_files, project_layers, FileInfo, ImportKind, PatternSpec,
};

/// `#[cfg(test)]` modules that live as files under `src/`: none here (tests are
/// inline `#[cfg(test)] mod tests`, cut by `production_source`).
const TEST_ONLY: [&str; 0] = [];

/// `p` without the test-only files.
fn prod(p: &str) -> PatternSpec {
    pattern(p).except_all(TEST_ONLY)
}

/// `p` without the test-only files and `extra`.
fn prod_except(p: &str, extra: &[&str]) -> PatternSpec {
    pattern(p).except_all(TEST_ONLY.iter().chain(extra.iter()).copied())
}

/// The production part of a file: everything before its first inline
/// `#[cfg(test)] mod … {`, without `//` comment lines. (A lone `#[cfg(test)]` on an
/// item, such as a test-only enum variant, doesn't end production code.)
fn production_source(file: &FileInfo) -> String {
    let c = &file.content;
    let mut end = c.len();
    let mut from = 0;
    while let Some(i) = c[from..].find("#[cfg(test)]") {
        let at = from + i;
        let next = c[at + "#[cfg(test)]".len()..]
            .trim_start()
            .lines()
            .next()
            .unwrap_or("");
        let is_mod = next.starts_with("mod ")
            || next.starts_with("pub mod ")
            || next.starts_with("pub(crate) mod ");
        // An inline test module (`mod tests {`), not a `mod x_tests;` declaration.
        if is_mod && next.trim_end().ends_with('{') {
            end = at;
            break;
        }
        from = at + 1;
    }
    c[..end]
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Like `contains_none`, but a needle only matches at a path boundary: the char
/// before it is not part of an identifier. So `fs::read` matches `fs::read(` and
/// `tokio::fs::read`, but not `notif_prefs::read_all`.
fn contains_no_path(file: &FileInfo, needles: &[&str]) -> bool {
    let src = production_source(file);
    needles.iter().all(|n| {
        src.match_indices(n).all(|(i, _)| {
            src[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    })
}

fn contains_none(file: &FileInfo, needles: &[&str]) -> bool {
    let src = production_source(file);
    needles.iter().all(|n| !src.contains(n))
}

/// The composition root: wires config, pool, migrations, routes and server.
const ROOT: &str = "src/main.rs";
/// The config loader: the only place env/files are read.
const CONFIG: &str = "src/config.rs";
/// The REST surface: actix-web handlers.
const SURFACE: &str = "src/routes/**";
/// The DB layer: entities and their SQL.
const MODELS: &str = "src/models/**";

// ─── A. Layering ──────────────────────────────────────────────────────────────
mod layering {
    use super::*;

    /// 12-factor III: config is read once at the root and injected as values.
    #[test]
    fn only_the_composition_root_reads_config() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT, CONFIG]))
            .should_not()
            .depend_on_files()
            .in_path(CONFIG);
        assert_passes!(rule);
    }

    /// No cycles between production modules. main.rs is the composition root
    /// (routes name its `AppState`), so it sits outside the check.
    #[test]
    fn no_dependency_cycles() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT]))
            .should()
            .have_no_cycles()
            .excluding_dependency_kinds([ImportKind::Mod, ImportKind::PubUse]);
        assert_passes!(rule);
    }
}

// ─── B1. External-crate confinement ───────────────────────────────────────────
mod crates {
    use super::*;

    /// The HTTP server stack is actix-web (governed by
    /// `data_service::rest_confined_to_routes`); no other server crates.
    #[test]
    fn no_other_http_server_stack() {
        let rule = project_files()
            .in_path(prod("src/**"))
            .should_not()
            .depend_on_external_modules()
            .matching("tower_http")
            .matching("hyper")
            .matching("warp");
        assert_passes!(rule);
    }

    /// The tokio runtime belongs to the composition root; entities and handlers
    /// are runtime-agnostic.
    #[test]
    fn runtime_only_in_root() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT]))
            .should_not()
            .depend_on_external_modules()
            .matching("tokio");
        assert_passes!(rule);
    }

    /// hs-utils (config, pool, server, OTel, API-key middleware) is wiring for
    /// the composition root and config loader; entities and handlers don't
    /// reach for it.
    #[test]
    fn hs_utils_only_in_root_and_config() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT, CONFIG]))
            .should_not()
            .depend_on_external_modules()
            .matching("hs_utils");
        assert_passes!(rule);
    }
}

// ─── B2/C. Twelve-factor (universal) ─────────────────────────────────────────────
mod twelve_factor {
    use super::*;

    /// III Config: runtime env access only in config + root.
    #[test]
    fn env_access_only_in_config_and_root() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT, CONFIG]))
            .should()
            .adhere_to(
                |f: &FileInfo| {
                    contains_no_path(f, &["env::var", "env::vars", "env::var_os", "env::set_var"])
                },
                "read the process environment only in the config loader or composition root",
            );
        assert_passes!(rule);
    }

    /// III/IV: no backend locations as literals in the DB layer or REST surface.
    #[test]
    fn no_hardcoded_urls_in_models_or_routes() {
        for p in [MODELS, SURFACE] {
            let rule = project_files().in_path(p).should().adhere_to(
                |f: &FileInfo| contains_none(f, &["\"http://", "\"https://"]),
                "not hard-code http(s) URLs: backend locations must come from config",
            );
            assert_passes!(rule);
        }
    }

    /// VI: stateless processes. No in-process caches or embedded stores. sqlx
    /// is this service's own driver and is governed by
    /// `data_service::sql_confined_to_models` instead.
    #[test]
    fn no_embedded_state_or_cache_crates() {
        let rule = project_files()
            .in_path(prod("src/**"))
            .should_not()
            .depend_on_external_modules()
            .matching("diesel")
            .matching("sea_orm")
            .matching("postgres")
            .matching("tokio_postgres")
            .matching("rusqlite")
            .matching("sled")
            .matching("redis")
            .matching("moka")
            .matching("lru")
            .matching("cached")
            .matching("lazy_static")
            .matching("once_cell");
        assert_passes!(rule);
    }

    /// VI: no local filesystem writes.
    #[test]
    fn no_filesystem_writes() {
        let rule = project_files().in_path(prod("src/**")).should().adhere_to(
            |f: &FileInfo| {
                contains_none(
                    f,
                    &[
                        "fs::write",
                        "File::create",
                        "OpenOptions",
                        "create_dir",
                        "fs::remove",
                        "fs::rename",
                    ],
                )
            },
            "not write to the local filesystem (processes must be stateless)",
        );
        assert_passes!(rule);
    }

    /// VI: file reads only while loading config.
    #[test]
    fn filesystem_reads_only_in_config() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[CONFIG]))
            .should()
            .adhere_to(
                |f: &FileInfo| contains_no_path(f, &["std::fs", "fs::read", "File::open"]),
                "read files only in the config loader",
            );
        assert_passes!(rule);
    }

    /// VI: no shared mutable globals (atomic counters are fine).
    #[test]
    fn no_shared_mutable_globals() {
        let rule = project_files().in_path(prod("src/**")).should().adhere_to(
            |f: &FileInfo| {
                let src = production_source(f);
                if src.contains("static mut") || src.contains("thread_local!") {
                    return false;
                }
                !src.lines().any(|l| {
                    let l = l.trim_start();
                    (l.starts_with("static ") || l.starts_with("pub static "))
                        && [
                            "Mutex", "RwLock", "OnceLock", "LazyLock", "HashMap", "RefCell",
                        ]
                        .iter()
                        .any(|t| l.contains(t))
                })
            },
            "not hold shared mutable global state",
        );
        assert_passes!(rule);
    }

    /// VII: only the root binds a port.
    #[test]
    fn only_root_binds_a_port() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT]))
            .should()
            .adhere_to(
                |f: &FileInfo| {
                    contains_none(
                        f,
                        &[
                            "TcpListener::bind",
                            "HttpServer::new",
                            "server::run(",
                            "UdpSocket::bind",
                        ],
                    )
                },
                "bind network listeners only in the composition root",
            );
        assert_passes!(rule);
    }

    /// IX Disposability: actix-web's HttpServer (via `hs_utils::server::run`)
    /// drains in-flight requests on SIGTERM/SIGINT, and the OTel guard is held
    /// in a named binding for the whole of `main`, so its Drop flushes the span
    /// and metric exporters on the way out (`let _ = ` would drop it at once).
    #[test]
    fn server_shuts_down_gracefully() {
        let rule = project_files().in_file(ROOT).should().adhere_to(
            |f: &FileInfo| {
                let src = production_source(f);
                let serves =
                    src.contains("hs_utils::server::run(") || src.contains("HttpServer::new(");
                let guard_held = src.lines().any(|l| {
                    let l = l.trim_start();
                    l.contains("otel::init(") && l.starts_with("let ") && !l.starts_with("let _ =")
                });
                serves && guard_held
            },
            "serve with actix's graceful shutdown and hold the OTel guard for the whole of main",
        );
        assert_passes!(rule);
    }

    /// XI Logs: logs are an event stream via `tracing`.
    #[test]
    fn logs_go_to_tracing_not_stdout() {
        let rule = project_files()
            .in_path(prod_except("src/**", &[ROOT]))
            .should()
            .adhere_to(
                |f: &FileInfo| {
                    contains_none(
                        f,
                        &["println!", "eprintln!", "print!(", "eprint!(", "dbg!("],
                    )
                },
                "log via tracing, not println!/eprintln!/dbg!",
            );
        assert_passes!(rule);
    }

    /// XI: no file-writing log backends.
    #[test]
    fn no_file_logging_crates() {
        let rule = project_files()
            .in_path(prod("src/**"))
            .should_not()
            .depend_on_external_modules()
            .matching("tracing_appender")
            .matching("log4rs")
            .matching("fern")
            .matching("simplelog")
            .matching("flexi_logger");
        assert_passes!(rule);
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// DATA SERVICE: manages a database and abstracts the SQL to present REST APIs
// of operations on the entities in it. A leaf backing service: no sessions,
// no user auth (API key only), no GraphQL, no outbound calls.
// ═════════════════════════════════════════════════════════════════════════════
mod data_service {
    use super::*;

    /// Files allowed to use sqlx: the entity models and the composition root
    /// (pool, `migrate!`, the `?deps=true` health probe). Route handlers are
    /// never on this list.
    const DB: &[&str] = &["src/main.rs", "src/models/**"];

    /// routes/** (REST) → models/** (entities and SQL). Never the reverse.
    #[test]
    fn data_service_layers() {
        let rule = project_layers()
            .layer("routes")
            .defined_by(SURFACE)
            .layer("models")
            .defined_by(MODELS)
            .where_layer("routes")
            .may_only_depend_on_layers(&["models"])
            .where_layer("models")
            .may_only_depend_on_layers(&[]);
        assert_passes!(rule);
    }

    /// The database is abstracted in the DB layer. Only models/** and main.rs
    /// (pool and `migrate!`) use the driver.
    #[test]
    fn sql_confined_to_models() {
        let rule = project_files()
            .in_path(prod_except("src/**", DB))
            .should_not()
            .depend_on_external_modules()
            .matching("sqlx");
        assert_passes!(rule);
    }

    /// Route handlers hold no SQL text and never touch the driver. They call
    /// entity operations.
    #[test]
    fn no_sql_in_rest() {
        const SQL: [&str; 6] = [
            "SELECT ",
            "INSERT INTO",
            "UPDATE ",
            "DELETE FROM",
            "query_as",
            "query_scalar",
        ];
        let rule = project_files().in_path(SURFACE).should().adhere_to(
            |f: &FileInfo| contains_none(f, &SQL) && contains_none(f, &["sqlx::"]),
            "keep SQL in the DB layer; routes call entity operations",
        );
        assert_passes!(rule);
    }

    /// Entities and operations are HTTP-agnostic. REST lives in routes/** and main.rs.
    #[test]
    fn rest_confined_to_routes() {
        let rule = project_files()
            .in_path(prod_except("src/**", &["src/main.rs", "src/routes/**"]))
            .should_not()
            .depend_on_external_modules()
            .matching("actix_web");
        assert_passes!(rule);
    }

    /// No GraphQL, no user identity, no login sessions it resolves itself:
    /// that's the controller's job.
    ///
    /// mcp-data-service variant: it STORES MCP sessions as entities for other
    /// containers (`mcp_session` rows behind `/api/mcpSession/{id}`; the
    /// hs-utils `DbSessionStore` client is the caller). The session-store
    /// vocabulary is allowed in those session ENTITY files only, never
    /// elsewhere; identity-provider idioms (Kratos, Hydra, web login) stay
    /// banned everywhere, so it can never resolve identity itself.
    #[test]
    fn no_sessions_auth_or_graphql() {
        assert_passes!(project_files()
            .in_path(prod("src/**"))
            .should_not()
            .depend_on_external_modules()
            .matching("async_graphql")
            .matching("axum")
            .matching("rmcp"));
        // Session entity files (relaxed for the session-store words only).
        const SESSION_ENTITY: [&str; 2] = ["src/models/session.rs", "src/routes/session.rs"];
        assert_passes!(project_files().in_path(prod_except("src/**", &SESSION_ENTITY)).should().adhere_to(
            |f: &FileInfo| contains_none(f, &["session_store", "SessionStore"]),
            "not manage sessions outside the session entity (models/session.rs, routes/session.rs)",
        ));
        assert_passes!(project_files().in_path(prod("src/**")).should().adhere_to(
            |f: &FileInfo| contains_none(
                f,
                &[
                    "kratos",
                    "Kratos",
                    "hydra",
                    "Hydra",
                    "web_login",
                    "userinfo"
                ]
            ),
            "not resolve user identity (API-key auth only; sessions are stored, never resolved)",
        ));
    }

    /// A data service is a leaf. It never calls other services.
    #[test]
    fn no_outbound_http() {
        let rule = project_files()
            .in_path(prod("src/**"))
            .should_not()
            .depend_on_external_modules()
            .matching("reqwest")
            .matching("hyper")
            .matching("ureq");
        assert_passes!(rule);
    }

    /// The service owns its schema: migrations are applied at startup.
    #[test]
    fn owns_its_schema() {
        let rule = project_files().in_file(ROOT).should().adhere_to(
            |f: &FileInfo| production_source(f).contains("migrate!(\"./migrations\")"),
            "apply its own migrations at startup",
        );
        assert_passes!(rule);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Observability contract: OpenTelemetry emission is DEFAULT, BY-DESIGN behaviour
// of every container, enforced at build time. Whether spans are EXPORTED is
// config (`otel__enabled`); the instrumentation is always compiled in.
// ─────────────────────────────────────────────────────────────────────────────

/// For each function definition matched by `is_fn` in `src`, the attribute block
/// directly above it (attributes + doc comments, possibly multi-line). Returns
/// the signatures whose block does not satisfy `ok`.
fn fns_missing_attr(
    src: &str,
    is_fn: impl Fn(&str) -> bool,
    ok: impl Fn(&str) -> bool,
) -> Vec<String> {
    let lines: Vec<&str> = src.lines().collect();
    let mut missing = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if !is_fn(t) {
            continue;
        }
        let mut block = String::new();
        let mut j = i;
        while j > 0 {
            j -= 1;
            let p = lines[j].trim();
            if p.is_empty()
                || p == "}"
                || p.ends_with(';')
                || p.ends_with('{') && !p.starts_with("#[")
            {
                break;
            }
            block.insert_str(0, p);
            block.insert(0, '\n');
        }
        // Test-only helpers (`#[cfg(test)] pub async fn`) aren't production operations.
        if !block.contains("#[cfg(test)]") && !ok(&block) {
            missing.push(t.chars().take(90).collect());
        }
    }
    missing
}

fn is_pub_async_fn(t: &str) -> bool {
    t.starts_with("pub async fn ") || t.starts_with("pub(crate) async fn ")
}

// ─── D. Test separation (universal) ─────────────────────────────────────────────
// Paste under the twelve_factor module in tests/architecture.rs.
mod test_separation {
    use super::*;

    /// Test modules are compiled only for tests, so fakes and fixtures never ship.
    #[test]
    fn test_modules_are_cfg_test() {
        let rule = project_files().in_path("src/**").should().adhere_to(
            |f: &FileInfo| {
                let mut gated = false;
                for l in f.content.lines().map(str::trim) {
                    if l.starts_with("#[cfg(") && l.contains("test") {
                        gated = true;
                    } else if l.starts_with("#[") || l.starts_with("//") || l.is_empty() {
                        // Other attributes and comments may sit between the two.
                    } else {
                        let name = l
                            .trim_start_matches("pub(crate) ")
                            .trim_start_matches("pub ")
                            .strip_prefix("mod ")
                            .map(|r| r.trim_end_matches(['{', ';', ' ']));
                        if !gated && name.is_some_and(|n| n == "tests" || n.ends_with("_tests")) {
                            return false;
                        }
                        gated = false;
                    }
                }
                true
            },
            "put #[cfg(test)] on every test module",
        );
        assert_passes!(rule);
    }

    /// The shipped code is the tested code: nothing switches on "am I under test".
    #[test]
    fn production_code_has_no_test_switches() {
        let rule = project_files().in_path("src/**").should().adhere_to(
            |f: &FileInfo| contains_none(f, &["cfg!(test)"]),
            "not behave differently under test: inject the difference instead",
        );
        assert_passes!(rule);
    }

    /// A skipped test says why, so it isn't forgotten.
    #[test]
    fn ignored_tests_say_why() {
        let rule = project_files().in_path("src/**").should().adhere_to(
            |f: &FileInfo| !f.content.lines().any(|l| l.trim() == "#[ignore]"),
            "give a reason: #[ignore = \"needs a live database\"]",
        );
        assert_passes!(rule);
    }
}

/// An instrument attribute whose span name starts with `prefix`.
fn has_named_span(block: &str, prefix: &str) -> bool {
    (block.contains("#[tracing::instrument(") || block.contains("#[instrument("))
        && block.contains(&format!("name = \"{prefix}"))
}

mod observability {
    use super::*;

    /// Observability: the composition root initialises the hs-utils OTel pipeline
    /// (subscriber + exporters) before building anything that emits spans.
    #[test]
    fn otel_initialised_at_startup() {
        let rule = project_files().in_file(ROOT).should().adhere_to(
            |f: &FileInfo| production_source(f).contains("otel::init("),
            "initialise OpenTelemetry at startup via hs_utils::otel::init",
        );
        assert_passes!(rule);
    }

    /// Observability: every inbound HTTP request gets a server span with the
    /// caller's trace context extracted (`.wrap(hs_utils::otel::actix_trace())`).
    #[test]
    fn inbound_requests_are_traced() {
        let rule = project_files().in_file(ROOT).should().adhere_to(
            |f: &FileInfo| production_source(f).contains("actix_trace()"),
            "install hs_utils::otel::actix_trace() on the server",
        );
        assert_passes!(rule);
    }

    /// Observability: outbound HTTP would go through hs-utils' traced send. This
    /// service makes none (`no_outbound_http`), so the whole crate is scanned:
    /// a future client can't arrive with a bare `.send().await`.
    #[test]
    fn outbound_http_is_traced() {
        let rule = project_files().in_path(prod("src/**")).should().adhere_to(
            |f: &FileInfo| !production_source(f).contains(".send().await"),
            "send outbound requests with hs-utils traced send (.send_traced() / otel::send), not .send()",
        );
        assert_passes!(rule);
    }

    /// Observability: there are no non-HTTP backends (SMTP, AWS SDK, queues,
    /// Redis). Adding one means wrapping its calls in
    /// `hs_utils::telemetry::client_span(..)` and extending this contract.
    #[test]
    fn no_untraced_non_http_backends() {
        let rule = project_files()
            .in_path(prod("src/**"))
            .should_not()
            .depend_on_external_modules()
            .matching("aws_sdk_*")
            .matching("aws_config")
            .matching("lettre")
            .matching("lapin")
            .matching("rdkafka");
        assert_passes!(rule);
    }

    /// Observability: spawned background work keeps its trace. Per file, there
    /// is at least one `.instrument(..)` / `.in_current_span()` per
    /// `tokio::spawn(` / `task::spawn(` (on the spawned future). An
    /// `#[instrument]` attribute elsewhere in the file does NOT count: it would
    /// let any unrelated span excuse a bare spawn.
    #[test]
    fn background_tasks_are_instrumented() {
        let rule = project_files().in_path(prod("src/**")).should().adhere_to(
            |f: &FileInfo| {
                let s = production_source(f);
                let spawns = s.matches("tokio::spawn(").count() + s.matches("task::spawn(").count();
                s.matches(".instrument(").count() + s.matches(".in_current_span()").count() >= spawns
            },
            "instrument each spawned task (.instrument(span) / .in_current_span() on the spawned future)",
        );
        assert_passes!(rule);
    }

    /// Observability: config.json declares the OTel block with a service name, so
    /// the env overlay (`otel__enabled`, endpoint) only has to switch export on.
    #[test]
    fn otel_config_is_declared() {
        let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/config.json"))
            .expect("config.json");
        let cfg: serde_json::Value = serde_json::from_str(&raw).expect("config.json parses");
        let otel = cfg.get("otel").expect("config.json has an `otel` block");
        assert!(
            otel.get("serviceName")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty()),
            "config.json otel.serviceName must be set"
        );
    }

    /// Observability (data service): every entity operation is a span named
    /// `db.<entity>.<op>` carrying `db.system.name = "postgresql"`, so a slow
    /// query or a failing operation is visible per entity in the trace.
    #[test]
    fn every_entity_operation_is_a_db_span() {
        let rule = project_files().in_path(MODELS).should().adhere_to(
            |f: &FileInfo| {
                let s = production_source(f);
                fns_missing_attr(&s, is_pub_async_fn, |b| {
                    has_named_span(b, "db.") && b.contains("db.system.name = \"postgresql\"") && b.contains("skip_all")
                })
                .is_empty()
            },
            "give every pub async entity operation #[tracing::instrument(skip_all, name = \"db.<entity>.<op>\", fields(db.system.name = \"postgresql\"))]",
        );
        assert_passes!(rule);
    }
}
