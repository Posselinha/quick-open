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
        fs::read_to_string(path)
            .ok()
            .and_then(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    /// Lê o JSON, aceitando o BOM UTF-8 que o Bloco de Notas e o PowerShell 5 gravam.
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut cfg: Config = serde_json::from_str(text).ok()?;
        cfg.folders.truncate(MAX_FOLDERS);
        Some(cfg)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_json_com_e_sem_bom() {
        let json = r#"{"folders":["C:\\a","C:\\b"],"pos":[10.0,20.0]}"#;
        for text in [json.to_string(), format!("\u{feff}{json}")] {
            let cfg = Config::parse(&text).expect("deveria ler");
            assert_eq!(cfg.folders, vec![PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b")]);
            assert_eq!(cfg.pos, Some([10.0, 20.0]));
        }
    }

    #[test]
    fn campos_ausentes_usam_padrao() {
        let cfg = Config::parse("{}").unwrap();
        assert!(cfg.folders.is_empty());
        assert_eq!(cfg.pos, None);
    }

    #[test]
    fn json_invalido_nao_e_lido() {
        assert!(Config::parse("isso não é json").is_none());
    }

    #[test]
    fn limita_a_cinco_pastas() {
        let json = r#"{"folders":["1","2","3","4","5","6","7"]}"#;
        assert_eq!(Config::parse(json).unwrap().folders.len(), MAX_FOLDERS);
    }

    #[test]
    fn add_folder_ignora_duplicada_e_respeita_limite() {
        let mut cfg = Config::default();
        assert!(cfg.add_folder(PathBuf::from("a")));
        assert!(!cfg.add_folder(PathBuf::from("a")));
        for n in ["b", "c", "d", "e"] {
            assert!(cfg.add_folder(PathBuf::from(n)));
        }
        assert!(!cfg.add_folder(PathBuf::from("f")));
        assert_eq!(cfg.folders.len(), MAX_FOLDERS);
    }
}
