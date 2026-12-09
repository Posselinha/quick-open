use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

pub const MAX_FOLDERS: usize = 5;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub folders: Vec<PathBuf>,
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
}

fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "quick-open").map(|d| d.config_dir().join("config.json"))
}

impl Config {
    /// Carrega a configuração; se não existir ou estiver inválida, retorna o padrão.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        let mut cfg: Config = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        cfg.folders.truncate(MAX_FOLDERS);
        cfg
    }

    pub fn save(&self) {
        let Some(path) = config_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    /// Adiciona uma pasta, ignorando duplicadas e respeitando o limite.
    pub fn add_folder(&mut self, folder: PathBuf) -> bool {
        if self.folders.len() >= MAX_FOLDERS || self.folders.contains(&folder) {
            return false;
        }
        self.folders.push(folder);
        true
    }
}
