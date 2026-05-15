//! Конфиг приложения: JSON в %APPDATA%/volume-toggle/config.json

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("IO: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Каталог конфигурации: AppData\Roaming\volume-toggle
pub fn config_dir() -> PathBuf {
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("volume-toggle")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub hotkey: String,
    #[serde(default)]
    pub permissive_hotkeys: bool,
    pub selected: Vec<String>,
    #[serde(default = "default_level_a")]
    pub level_a: f32,
    #[serde(default = "default_level_b")]
    pub level_b: f32,
}

fn default_level_a() -> f32 {
    1.0
}

fn default_level_b() -> f32 {
    0.1
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Alt+S".to_string(),
            permissive_hotkeys: false,
            selected: Vec::new(),
            level_a: 1.0,
            level_b: 0.1,
        }
    }
}

pub fn load_config() -> Result<AppConfig, ConfigError> {
    let path = config_path();
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let text = fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn save_config(cfg: &AppConfig) -> Result<(), ConfigError> {
    fs::create_dir_all(config_dir())?;
    fs::write(config_path(), serde_json::to_string_pretty(cfg)?)?;
    Ok(())
}
