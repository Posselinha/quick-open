use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

pub const MAX_FOLDERS: usize = 5;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub folders: Vec<PathBuf>,
    /// Formato antigo: canto do ícone em pontos lógicos. Só é lido (para migrar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<[f32; 2]>,
    /// Canto do ícone em pixels da tela virtual. Em pixels, e não em pontos, porque
    /// com monitores de escalas diferentes os pontos lógicos não identificam um lugar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_px: Option<[i32; 2]>,
}

pub fn config_path() -> Option<PathBuf> {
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

    /// Posição salva do ícone em pixels. `legacy_scale` converte o formato antigo
    /// (pontos lógicos), que era salvo com a escala do monitor principal.
    pub fn icon_pos_px(&self, legacy_scale: f32) -> Option<(i32, i32)> {
        self.pos_px.map(|[x, y]| (x, y)).or_else(|| {
            self.pos.map(|[x, y]| ((x * legacy_scale).round() as i32, (y * legacy_scale).round() as i32))
        })
    }

    pub fn set_icon_pos_px(&mut self, pos: (i32, i32)) {
        self.pos_px = Some([pos.0, pos.1]);
        self.pos = None;
    }

    /// Adiciona uma pasta, ignorando duplicadas e respeitando o limite.
    pub fn add_folder(&mut self, folder: PathBuf) -> bool {
        if self.folders.len() >= MAX_FOLDERS || self.folders.contains(&folder) {
            return false;
        }
        self.folders.push(folder);
        true
    }

    /// Move a pasta da posição `from` para `to`, empurrando as do meio.
    /// Retorna `false` se nada mudou (mesma posição ou índice inválido).
    pub fn move_folder(&mut self, from: usize, to: usize) -> bool {
        let n = self.folders.len();
        if from == to || from >= n || to >= n {
            return false;
        }
        let folder = self.folders.remove(from);
        self.folders.insert(to, folder);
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
    fn posicao_em_pixels_tem_prioridade_e_migra_a_antiga() {
        let antiga = Config::parse(r#"{"pos":[100.0,200.0]}"#).unwrap();
        assert_eq!(antiga.icon_pos_px(1.25), Some((125, 250)));

        let nova = Config::parse(r#"{"pos":[100.0,200.0],"pos_px":[2500,300]}"#).unwrap();
        assert_eq!(nova.icon_pos_px(1.25), Some((2500, 300)));

        let mut cfg = antiga;
        cfg.set_icon_pos_px((-1800, 40));
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""pos_px":[-1800,40]"#));
        assert!(!json.contains(r#""pos":"#), "o formato antigo não deve ser gravado: {json}");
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

    #[test]
    fn move_folder_reordena() {
        let mut cfg = Config::default();
        for n in ["a", "b", "c", "d"] {
            cfg.add_folder(PathBuf::from(n));
        }
        let nomes = |cfg: &Config| cfg.folders.iter().map(|p| p.display().to_string()).collect::<String>();
        assert!(cfg.move_folder(0, 2));
        assert_eq!(nomes(&cfg), "bcad");
        assert!(cfg.move_folder(3, 0));
        assert_eq!(nomes(&cfg), "dbca");
        assert!(!cfg.move_folder(1, 1));
        assert!(!cfg.move_folder(0, 9));
        assert_eq!(nomes(&cfg), "dbca");
    }
}
