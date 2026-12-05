use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextTheme {
    FrostLight,
    InkDark,
    AmberWarm,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub blur_enabled: bool,
    pub blur_strength: f32, // 0.0 to 1.0
    pub font_size: f32,     // 20.0 to 44.0
    pub always_on_top: bool,
    pub theme: TextTheme,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            blur_enabled: true,
            blur_strength: 0.68,
            font_size: 28.0,
            always_on_top: false,
            theme: TextTheme::FrostLight,
            window_x: None,
            window_y: None,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Keyflow").join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&data) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
