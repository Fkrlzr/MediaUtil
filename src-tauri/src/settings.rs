use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_language() -> String {
    "en".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub output_dir: String,
    pub theme: String, // "system" | "light" | "dark"
    pub notify_on_complete: bool,
    #[serde(default = "default_language")]
    pub language: String, // "en" | "id"
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("MediaUtil");
        Self {
            output_dir: default_dir.to_string_lossy().to_string(),
            theme: "system".to_string(),
            notify_on_complete: true,
            language: default_language(),
        }
    }
}

pub fn is_id() -> bool {
    load_settings().language == "id"
}

pub fn app_data_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MediaUtil")
}

pub fn settings_path() -> PathBuf {
    app_data_root().join("settings.json")
}

pub fn load_settings() -> AppSettings {
    let path = settings_path();
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<AppSettings>(&raw) {
            return parsed;
        }
    }
    AppSettings::default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    std::fs::write(&path, json).map_err(|e| format!("Failed to write settings.json: {e}"))
}
