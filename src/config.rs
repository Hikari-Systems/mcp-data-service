use anyhow::{Context, Result};
use hs_utils::config::{apply_env_overrides, prepare_config};
use hs_utils::db::DbConfig;
use serde::Deserialize;
use serde_json::Value;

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

pub fn load() -> Result<AppConfig> {
    let path = std::env::var("CONFIG_PATH").unwrap_or_else(|_| "config.json".to_string());
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("Failed to read config file: {}", path))?;
    let mut root: Value = serde_json::from_str(&text).context("Failed to parse config.json")?;
    prepare_config(&mut root);
    apply_env_overrides(&mut root);
    serde_json::from_value(root).context("Failed to deserialize config")
}
