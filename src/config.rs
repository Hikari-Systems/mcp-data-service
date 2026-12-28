use anyhow::{Context, Result};
use hs_utils::db::DbConfig;
use serde::Deserialize;

pub use hs_utils::config::{ServerConfig, LogConfig};

#[derive(Debug, Deserialize, Clone)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub log: LogConfig,
    pub db: DbConfig,
    #[serde(default)]
    pub otel: hs_utils::otel::OtelConfig,
}

/// config.json, the /sandbox/config.json overlay, `__` env overrides, then `[SECRET]:` paths, so
/// `server__apiKey=[SECRET]:/run/secrets/...` is resolved rather than kept as the key.
pub fn load() -> Result<AppConfig> {
    let root = hs_utils::config::load_layered_value()?;
    serde_json::from_value(root).context("Failed to deserialize config")
}

#[cfg(test)]
mod tests {
    #[test]
    fn committed_config_parses_with_an_empty_api_key() {
        let root = hs_utils::config::load_layered_from("config.json", "/nonexistent").unwrap();
        let cfg: super::AppConfig = serde_json::from_value(root).unwrap();
        assert_eq!(cfg.server.port, 3000);
        assert_eq!(cfg.server.api_key, "");
    }
}
