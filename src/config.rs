use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// Total de pastas. Até `ARC_SLOTS` aparecem no arco; além disso, as outras ficam
/// no menu da bolinha "…".
pub const MAX_FOLDERS: usize = 20;
/// Posições de pasta no arco. Com mais pastas, a última vira a bolinha "…".
pub const ARC_SLOTS: usize = 5;

/// Uma pasta do arco, com cor e ícone opcionais.
///
/// No JSON, uma pasta sem extras continua sendo só o caminho (`"C:\\proj"`), como no
/// formato antigo. Com extras vira um objeto:
/// `{ "path": "C:\\proj", "color": "#e8a33d", "icon": "🚀" }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "FolderRepr", into = "FolderRepr")]
pub struct Folder {
    pub path: PathBuf,
    /// Cor do contorno da bolinha, em `#RRGGBB` ou `#RGB`. Inválida é ignorada.
    pub color: Option<String>,
    /// Texto curto (até 2 caracteres, emoji vale) no lugar das iniciais.
    pub icon: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum FolderRepr {
    Path(PathBuf),
    Full {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
    },
}

impl From<FolderRepr> for Folder {
    fn from(r: FolderRepr) -> Self {
        match r {
            FolderRepr::Path(path) => Folder::new(path),
            FolderRepr::Full { path, color, icon } => {
                // Campos vazios contam como ausentes.
                let clean = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
                Folder { path, color: clean(color), icon: clean(icon) }
            }
        }
    }
}

impl From<Folder> for FolderRepr {
    fn from(f: Folder) -> Self {
        if f.color.is_none() && f.icon.is_none() {
            FolderRepr::Path(f.path)
        } else {
            FolderRepr::Full { path: f.path, color: f.color, icon: f.icon }
        }
    }
}

impl Folder {
    pub fn new(path: PathBuf) -> Self {
        Self { path, color: None, icon: None }
    }

    /// A cor como RGB, se for um `#RRGGBB` ou `#RGB` válido (o `#` é opcional).
    pub fn rgb(&self) -> Option<(u8, u8, u8)> {
        parse_hex(self.color.as_deref()?)
    }
}

/// É um arquivo de workspace do VS Code (`.code-workspace`), e não uma pasta?
pub fn is_workspace(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("code-workspace"))
}

fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let nibble = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
    match h.len() {
        6 => Some((byte(0)?, byte(2)?, byte(4)?)),
        3 => Some((nibble(0)?, nibble(1)?, nibble(2)?)),
        _ => None,
    }
}

/// Explicação do formato, gravada no topo do config.json. JSON não tem comentários,
/// e o programa regrava o arquivo inteiro, então a ajuda vai como uma chave comum.
#[derive(Serialize)]
struct HelpDoc {
    pastas: &'static str,
    exemplo: Folder,
    color: &'static str,
    icon: &'static str,
    reuse_window: &'static str,
    obs: &'static str,
}

fn help_doc() -> HelpDoc {
    HelpDoc {
        pastas: "Cada item em \"folders\" é uma pasta ou um arquivo .code-workspace, e pode ser só o caminho ou um objeto com cor e ícone opcionais, como o exemplo abaixo.",
        exemplo: Folder {
            path: PathBuf::from(r"C:\projetos\app"),
            color: Some("#e8a33d".into()),
            icon: Some("★".into()),
        },
        color: "Cor do contorno da bolinha, em #RRGGBB ou #RGB. Exemplos: #3ec46d verde, #e8a33d laranja, #c678dd roxo, #e06c75 vermelho, #56b6c2 ciano, #fff branco.",
        icon: "Até 2 caracteres no lugar das iniciais. Letras (QO; API vira AP), símbolos (★ ♥ ⚙ ✓ ☕ ⚡ ♫ ✎) ou emoji (🚀 🌱 🔥, desenhados em uma cor só).",
        reuse_window: "true abre a pasta na última janela ativa do VS Code (code -r); false abre uma janela nova (code -n). Também muda pelo menu do botão direito no círculo azul.",
        obs: "Nos caminhos, cada barra vai dobrada, como no exemplo. Esta ajuda é regravada pelo programa: editá-la ou apagá-la não muda nada.",
    }
}

/// Chave `_ajuda`: sempre gravada com `help_doc()` e ignorada na leitura.
#[derive(Debug, Default, Clone)]
struct Help;

impl Serialize for Help {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        help_doc().serialize(s)
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(rename = "_ajuda", skip_deserializing)]
    help: Help,
    #[serde(default)]
    pub folders: Vec<Folder>,
    /// Abrir no VS Code reaproveitando a última janela ativa (`code -r`) em vez de
    /// abrir uma janela nova (`code -n`). Marcado pelo menu do botão direito.
    #[serde(default)]
    pub reuse_window: bool,
    /// Widget escondido pelo ícone da bandeja. Só é gravado quando é `true`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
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

/// Data de modificação do config.json, para perceber edições feitas à mão.
pub fn modified() -> Option<SystemTime> {
    fs::metadata(config_path()?).and_then(|m| m.modified()).ok()
}

/// Resultado de ler o config.json do disco.
pub enum Loaded {
    Missing,
    Ok(Config),
    /// O arquivo existe mas não é um JSON válido; uma cópia foi salva ao lado.
    Invalid { backup: Option<PathBuf> },
}

/// Guarda uma cópia do arquivo inválido em `config.json.bak`, antes que o próximo
/// salvamento grave por cima dele e a edição se perca.
fn backup_invalid(path: &Path) -> Option<PathBuf> {
    let bak = path.with_extension("json.bak");
    fs::copy(path, &bak).ok().map(|_| bak)
}

/// Texto do aviso de config.json inválido. `running`: o widget já estava aberto e
/// manteve as pastas que tinha; senão, abriu sem nenhuma.
pub fn invalid_message(backup: Option<&Path>, running: bool) -> String {
    let what = if running {
        "As pastas que já estavam no widget foram mantidas, e o arquivo será regravado com elas."
    } else {
        "O widget abriu sem pastas, e o arquivo será regravado no próximo salvamento."
    };
    let copy = match backup {
        Some(b) => format!("\n\nA versão com erro foi copiada para:\n{}", b.display()),
        None => String::new(),
    };
    format!("O config.json tem um erro de JSON e não foi lido.\n\n{what}{copy}")
}

impl Config {
    /// Lê o config.json do disco.
    pub fn read() -> Loaded {
        let Some(path) = config_path() else { return Loaded::Missing };
        let Ok(text) = fs::read_to_string(&path) else { return Loaded::Missing };
        match Self::parse(&text) {
            Some(cfg) => Loaded::Ok(cfg),
            None => Loaded::Invalid { backup: backup_invalid(&path) },
        }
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
        if self.folders.len() >= MAX_FOLDERS || self.folders.iter().any(|f| f.path == folder) {
            return false;
        }
        self.folders.push(Folder::new(folder));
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
            assert_eq!(cfg.folders, vec![Folder::new(r"C:\a".into()), Folder::new(r"C:\b".into())]);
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
        assert!(!cfg.reuse_window);
        assert!(!cfg.hidden);
    }

    #[test]
    fn hidden_so_e_gravado_quando_ligado() {
        let mut cfg = Config::default();
        assert!(!serde_json::to_string(&cfg).unwrap().contains("hidden"));
        cfg.hidden = true;
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""hidden":true"#), "{json}");
        assert!(Config::parse(&json).unwrap().hidden);
    }

    #[test]
    fn reuse_window_e_lido_e_gravado() {
        let cfg = Config::parse(r#"{"reuse_window": true}"#).unwrap();
        assert!(cfg.reuse_window);
        let json = serde_json::to_string(&Config::default()).unwrap();
        assert!(json.contains(r#""reuse_window":false"#), "{json}");
    }

    #[test]
    fn json_invalido_nao_e_lido() {
        assert!(Config::parse("isso não é json").is_none());
    }

    #[test]
    fn limita_o_total_de_pastas() {
        let pastas: Vec<String> = (0..MAX_FOLDERS + 3).map(|i| format!("\"p{i}\"")).collect();
        let json = format!(r#"{{"folders":[{}]}}"#, pastas.join(","));
        assert_eq!(Config::parse(&json).unwrap().folders.len(), MAX_FOLDERS);
    }

    #[test]
    fn add_folder_ignora_duplicada_e_respeita_limite() {
        let mut cfg = Config::default();
        assert!(cfg.add_folder(PathBuf::from("a")));
        assert!(!cfg.add_folder(PathBuf::from("a")));
        for i in 1..MAX_FOLDERS {
            assert!(cfg.add_folder(PathBuf::from(format!("p{i}"))));
        }
        assert!(!cfg.add_folder(PathBuf::from("mais uma")));
        assert_eq!(cfg.folders.len(), MAX_FOLDERS);
    }

    #[test]
    fn move_folder_reordena() {
        let mut cfg = Config::default();
        for n in ["a", "b", "c", "d"] {
            cfg.add_folder(PathBuf::from(n));
        }
        let nomes = |cfg: &Config| cfg.folders.iter().map(|f| f.path.display().to_string()).collect::<String>();
        assert!(cfg.move_folder(0, 2));
        assert_eq!(nomes(&cfg), "bcad");
        assert!(cfg.move_folder(3, 0));
        assert_eq!(nomes(&cfg), "dbca");
        assert!(!cfg.move_folder(1, 1));
        assert!(!cfg.move_folder(0, 9));
        assert_eq!(nomes(&cfg), "dbca");
    }

    #[test]
    fn pasta_com_cor_e_icone_e_formato_antigo_convivem() {
        let json = r##"{"folders":["C:\\a",{"path":"C:\\b","color":"#e8a33d","icon":"🚀"},{"path":"C:\\c","color":" "}]}"##;
        let cfg = Config::parse(json).unwrap();
        assert_eq!(cfg.folders[0], Folder::new(r"C:\a".into()));
        assert_eq!(cfg.folders[1].rgb(), Some((0xe8, 0xa3, 0x3d)));
        assert_eq!(cfg.folders[1].icon.as_deref(), Some("🚀"));
        // Campo vazio conta como ausente, e a pasta volta a ser gravada como texto.
        assert_eq!(cfg.folders[2], Folder::new(r"C:\c".into()));

        let out = serde_json::to_string(&cfg).unwrap();
        assert!(out.contains(r##""folders":["C:\\a",{"path":"C:\\b","color":"#e8a33d","icon":"🚀"},"C:\\c"]"##), "{out}");
    }

    #[test]
    fn objeto_sem_path_e_invalido() {
        assert!(Config::parse(r##"{"folders":[{"color":"#fff"}]}"##).is_none());
    }

    #[test]
    fn cores_aceitas() {
        assert_eq!(parse_hex("#1E90FF"), Some((0x1e, 0x90, 0xff)));
        assert_eq!(parse_hex("1e90ff"), Some((0x1e, 0x90, 0xff)));
        assert_eq!(parse_hex("#f80"), Some((0xff, 0x88, 0x00)));
        assert_eq!(parse_hex("azul"), None);
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#ééé"), None);
    }

    #[test]
    fn ajuda_vai_no_topo_e_e_ignorada_na_leitura() {
        let mut cfg = Config::default();
        cfg.add_folder(PathBuf::from(r"C:\a"));
        let json = serde_json::to_string_pretty(&cfg).unwrap();
        assert!(json.trim_start().starts_with("{\n  \"_ajuda\": {"), "{json}");
        // Lida de volta, inclusive editada pelo usuário, não atrapalha.
        let editada = json.replace("#e8a33d laranja", "qualquer coisa");
        assert_eq!(Config::parse(&editada).unwrap().folders, cfg.folders);
        assert!(Config::parse(r#"{"_ajuda": 42, "folders": ["C:\\b"]}"#).is_some());
    }

    #[test]
    fn exemplos_da_ajuda_sao_validos() {
        for cor in ["#3ec46d", "#e8a33d", "#c678dd", "#e06c75", "#56b6c2", "#fff"] {
            assert!(parse_hex(cor).is_some(), "{cor}");
        }
        // O exemplo, copiado da ajuda para "folders", é uma pasta válida.
        let doc = serde_json::to_value(help_doc()).unwrap();
        let exemplo: Folder = serde_json::from_value(doc["exemplo"].clone()).unwrap();
        assert_eq!(exemplo.rgb(), Some((0xe8, 0xa3, 0x3d)));
        assert_eq!(exemplo.path, PathBuf::from(r"C:\projetos\app"));
    }
}
