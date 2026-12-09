use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const LEGACY_CONFIG_FILE_NAME: &str = "last_vault.txt";
const CONFIG_JSON_NAME: &str = "config.json";
const MAX_RECENT_VAULTS: usize = 10;

pub const R2_ACCESS_KEY_ID_SECRET: &str = "cottonmd-r2-access-key-id";
pub const R2_SECRET_ACCESS_KEY_SECRET: &str = "cottonmd-r2-secret-access-key";
pub const DEFAULT_R2_ENDPOINT: &str = "https://7549369c294204cde753f6437a05ecbb.r2.cloudflarestorage.com";
pub const DEFAULT_R2_BUCKET: &str = "cottonmd-sync";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SyncMode {
    #[default]
    CloudflareR2,
    LocalFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DefaultNoteMode {
    Edit,
    Split,
    Preview,
    #[default]
    LivePreview,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub dark_mode: bool,
    pub last_vault: Option<PathBuf>,
    pub recent_vaults: Vec<PathBuf>,
    pub font_size: f32,
    pub readable_line_length: bool,
    pub auto_save_on_switch: bool,
    pub auto_save_enabled: bool,
    pub auto_save_delay_ms: u64,
    pub vim_mode: bool,
    pub default_note_mode: DefaultNoteMode,
    pub show_left_sidebar: bool,
    pub show_right_sidebar: bool,
    pub daily_notes_folder: String,
    pub daily_notes_format: String,
    pub templates_folder: String,
    pub attachments_folder: String,
    pub hotkeys: BTreeMap<String, String>,
    pub open_tabs: BTreeMap<String, Vec<String>>,
    pub bookmarks: BTreeMap<String, Vec<String>>,
    pub saved_workspaces: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub active_custom_theme: Option<String>,
    pub secret_keys: Vec<String>,
    pub sync_mode: SyncMode,
    pub r2_endpoint: String,
    pub r2_bucket: String,
    pub r2_region: String,
    pub r2_prefix: String,
    pub r2_auto_sync_on_save: bool,
    pub sync_remote_dir: Option<PathBuf>,
    pub sync_passphrase_key: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            last_vault: None,
            recent_vaults: Vec::new(),
            font_size: 15.5,
            readable_line_length: true,
            auto_save_on_switch: true,
            auto_save_enabled: true,
            auto_save_delay_ms: 1500,
            vim_mode: false,
            default_note_mode: DefaultNoteMode::LivePreview,
            show_left_sidebar: true,
            show_right_sidebar: true,
            daily_notes_folder: "Daily".to_string(),
            daily_notes_format: "%Y-%m-%d".to_string(),
            templates_folder: "Templates".to_string(),
            attachments_folder: "attachments".to_string(),
            hotkeys: BTreeMap::new(),
            open_tabs: BTreeMap::new(),
            bookmarks: BTreeMap::new(),
            saved_workspaces: BTreeMap::new(),
            active_custom_theme: None,
            secret_keys: Vec::new(),
            sync_mode: SyncMode::CloudflareR2,
            r2_endpoint: DEFAULT_R2_ENDPOINT.to_string(),
            r2_bucket: DEFAULT_R2_BUCKET.to_string(),
            r2_region: "auto".to_string(),
            r2_prefix: "CottonMD".to_string(),
            r2_auto_sync_on_save: false,
            sync_remote_dir: None,
            sync_passphrase_key: "cottonmd-sync-passphrase".to_string(),
        }
    }
}

impl AppConfig {
    pub fn record_vault(&mut self, vault_root: &Path) {
        let canonical = vault_root.to_path_buf();
        self.last_vault = Some(canonical.clone());
        self.recent_vaults.retain(|p| p != &canonical);
        self.recent_vaults.insert(0, canonical);
        self.recent_vaults.truncate(MAX_RECENT_VAULTS);
    }
}

#[cfg(target_os = "windows")]
fn config_dir_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(|home| PathBuf::from(home).join("AppData").join("Roaming"))
    })?;
    Some(base.join("CottonMD"))
}

#[cfg(target_os = "macos")]
fn config_dir_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("CottonMD"),
    )
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn config_dir_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("cottonmd"))
}

pub fn load_app_config() -> AppConfig {
    let Some(dir) = config_dir_path() else {
        return AppConfig::default();
    };
    let json_path = dir.join(CONFIG_JSON_NAME);
    if let Ok(raw) = fs::read_to_string(&json_path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            cfg.font_size = cfg.font_size.clamp(11.0, 22.0);
            cfg.recent_vaults.retain(|p| p.is_dir());
            if cfg.last_vault.as_ref().is_some_and(|p| !p.is_dir()) {
                cfg.last_vault = cfg.recent_vaults.first().cloned();
            }
            return cfg;
        }
    }
    let mut cfg = AppConfig::default();
    if let Some(legacy) = load_legacy_vault_path(&dir) {
        cfg.record_vault(&legacy);
    }
    cfg
}

pub fn save_app_config(config: &AppConfig) -> io::Result<()> {
    let Some(dir) = config_dir_path() else {
        return Ok(());
    };
    fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(config).map_err(io::Error::other)?;
    fs::write(dir.join(CONFIG_JSON_NAME), json)
}

fn load_legacy_vault_path(dir: &Path) -> Option<PathBuf> {
    let raw = fs::read_to_string(dir.join(LEGACY_CONFIG_FILE_NAME)).ok()?;
    let vault_path = PathBuf::from(raw.trim());
    vault_path.is_dir().then_some(vault_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_vault_deduplicates_and_moves_to_front() {
        let mut cfg = AppConfig::default();
        cfg.record_vault(Path::new("/tmp/a"));
        cfg.record_vault(Path::new("/tmp/b"));
        cfg.record_vault(Path::new("/tmp/a"));
        assert_eq!(cfg.recent_vaults, vec![PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b")]);
        assert_eq!(cfg.last_vault, Some(PathBuf::from("/tmp/a")));
    }
}
