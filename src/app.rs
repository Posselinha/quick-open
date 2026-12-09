//! Estado do widget, geometria e desenho (sem nada de Win32).
//! Coordenadas em pontos lógicos, relativas ao canto superior esquerdo da janela.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use crate::config::{Config, MAX_FOLDERS};
use crate::render::{Align, Canvas, Fonts, Rgba, measure};

/// Janela no modo mínimo (só o círculo grande).
pub const ICON_SIZE: f32 = 56.0;
const BIG_R: f32 = 25.0;

/// Janela no modo expandido: círculo grande à esquerda, bolinhas em arco à direita
/// e espaço para o nome da pasta.
const EXP_W: f32 = 300.0;
const EXP_H: f32 = 170.0;
/// Quanto a janela sobe ao expandir, para o círculo grande não sair do lugar.
pub const EXP_SHIFT_Y: f32 = EXP_H / 2.0 - ICON_SIZE / 2.0;

const SMALL_R: f32 = 15.0;
const ORBIT: f32 = BIG_R + 12.0 + SMALL_R;
const STEP_DEG: f32 = 30.0;
const BADGE_R: f32 = 7.0;
const LABEL_SIZE: f32 = 13.0;

const VSCODE_BLUE: Rgba = Rgba::rgb(0, 122, 204);
const VSCODE_BLUE_HOVER: Rgba = Rgba::rgb(30, 150, 235);
const BUBBLE_BG: Rgba = Rgba::rgb(37, 37, 42);
const BUBBLE_BG_HOVER: Rgba = Rgba::rgb(58, 58, 66);
const ERROR_RED: Rgba = Rgba::rgb(230, 80, 80);
const LABEL_BG: Rgba = Rgba(20, 20, 24, 240);
const SHADOW: Rgba = Rgba(0, 0, 0, 60);
const WHITE: Rgba = Rgba::rgb(255, 255, 255);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Big,
    /// Índice na lista de bolinhas (pastas e depois o "+").
    Bubble(usize),
    /// Selo "×" de remover da bolinha de índice dado.
    Badge(usize),
}

#[derive(Clone, Copy, PartialEq)]
pub enum BubbleKind {
    Folder(usize),
    Add,
}

struct BubbleGeo {
    kind: BubbleKind,
    c: (f32, f32),
}

impl BubbleGeo {
    fn badge(&self) -> (f32, f32) {
        (self.c.0 + SMALL_R * 0.75, self.c.1 - SMALL_R * 0.75)
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

pub struct App {
    pub config: Config,
    pub expanded: bool,
    /// Erros por pasta (pasta inexistente, falha ao iniciar o VS Code).
    pub errors: HashMap<PathBuf, String>,
    /// Diálogo de escolher pasta aberto.
    pub picking: bool,
    /// Posição do mouse sobre a janela.
    pub hover: Option<(f32, f32)>,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            expanded: false,
            errors: HashMap::new(),
            picking: false,
            hover: None,
        }
    }

    /// Tamanho da janela em pontos lógicos.
    pub fn size(&self) -> (f32, f32) {
        if self.expanded {
            (EXP_W, EXP_H)
        } else {
            (ICON_SIZE, ICON_SIZE)
        }
    }

    fn center(&self) -> (f32, f32) {
        let h = self.size().1;
        (ICON_SIZE / 2.0, h / 2.0)
    }

    fn bubbles(&self) -> Vec<BubbleGeo> {
        if !self.expanded {
            return Vec::new();
        }
        let mut kinds: Vec<BubbleKind> =
            (0..self.config.folders.len()).map(BubbleKind::Folder).collect();
        if self.config.folders.len() < MAX_FOLDERS {
            kinds.push(BubbleKind::Add);
        }
        let n = kinds.len() as f32;
        let center = self.center();
        kinds
            .into_iter()
            .enumerate()
            .map(|(i, kind)| {
                let angle = (i as f32 - (n - 1.0) / 2.0) * STEP_DEG * PI / 180.0;
                let c = (center.0 + angle.cos() * ORBIT, center.1 + angle.sin() * ORBIT);
                BubbleGeo { kind, c }
            })
            .collect()
    }

    pub fn bubble_kind(&self, i: usize) -> Option<BubbleKind> {
        self.bubbles().get(i).map(|b| b.kind)
    }

    /// Bolinha "em foco" no ponto (inclui o selo de remover, que sai um pouco dela).
    fn near_bubble(&self, geos: &[BubbleGeo], p: (f32, f32)) -> Option<usize> {
        geos.iter().position(|g| {
            dist(p, g.c) <= SMALL_R + 1.0
                || (matches!(g.kind, BubbleKind::Folder(_)) && dist(p, g.badge()) <= BADGE_R + 1.0)
        })
    }

    pub fn hit(&self, p: (f32, f32)) -> Option<Target> {
        let geos = self.bubbles();
        if let Some(i) = self.near_bubble(&geos, p) {
            let g = &geos[i];
            if matches!(g.kind, BubbleKind::Folder(_)) && dist(p, g.badge()) <= BADGE_R + 1.0 {
                return Some(Target::Badge(i));
            }
            return Some(Target::Bubble(i));
        }
        (dist(p, self.center()) <= BIG_R + 1.0).then_some(Target::Big)
    }

    /// Resumo do que muda o desenho, para só redesenhar quando necessário.
    pub fn visual_key(&self) -> (Option<Target>, Option<usize>) {
        let Some(p) = self.hover else { return (None, None) };
        (self.hit(p), self.near_bubble(&self.bubbles(), p))
    }

    pub fn draw(&self, canvas: &mut Canvas, fonts: &Fonts) {
        let hovered = self.hover.and_then(|p| self.hit(p));
        let center = self.center();

        // Círculo grande.
        canvas.circle((center.0, center.1 + 1.5), BIG_R + 1.0, SHADOW);
        let big_fill = if hovered == Some(Target::Big) { VSCODE_BLUE_HOVER } else { VSCODE_BLUE };
        canvas.circle(center, BIG_R, big_fill);
        canvas.text(
            fonts.mono.as_ref().or(fonts.ui.as_ref()),
            "</>",
            15.0,
            center,
            Align::Center,
            WHITE,
        );

        if !self.expanded {
            return;
        }

        let geos = self.bubbles();
        let near = self.hover.and_then(|p| self.near_bubble(&geos, p));
        let mut label: Option<((f32, f32), String, bool)> = None;

        for (i, g) in geos.iter().enumerate() {
            let is_near = near == Some(i);
            let fill = if is_near { BUBBLE_BG_HOVER } else { BUBBLE_BG };
            canvas.circle((g.c.0, g.c.1 + 1.0), SMALL_R + 1.0, SHADOW);
            canvas.circle(g.c, SMALL_R, fill);

            match g.kind {
                BubbleKind::Folder(idx) => {
                    let folder = &self.config.folders[idx];
                    let error = self.errors.get(folder);
                    let ring = if error.is_some() { ERROR_RED } else { VSCODE_BLUE };
                    canvas.circle_stroke(g.c, SMALL_R - 1.0, ring, 2.0);
                    canvas.text(fonts.ui.as_ref(), &initials(folder), 12.0, g.c, Align::Center, WHITE);

                    if is_near {
                        let text = match error {
                            Some(e) => format!("{}: {e}", folder_name(folder)),
                            None => folder_name(folder),
                        };
                        label = Some((g.c, text, error.is_some()));

                        // Selo "×" para remover.
                        let b = g.badge();
                        let badge_fill = if hovered == Some(Target::Badge(i)) {
                            ERROR_RED
                        } else {
                            Rgba::rgb(75, 75, 82)
                        };
                        canvas.circle(b, BADGE_R + 1.0, Rgba(20, 20, 24, 255));
                        canvas.circle(b, BADGE_R, badge_fill);
                        let d = 2.6;
                        canvas.line((b.0 - d, b.1 - d), (b.0 + d, b.1 + d), WHITE, 1.4);
                        canvas.line((b.0 - d, b.1 + d), (b.0 + d, b.1 - d), WHITE, 1.4);
                    }
                }
                BubbleKind::Add => {
                    canvas.circle_stroke(g.c, SMALL_R - 0.75, Rgba::rgb(150, 150, 158), 1.5);
                    let gray = Rgba::rgb(220, 220, 225);
                    if self.picking {
                        for dx in [-5.0, 0.0, 5.0] {
                            canvas.circle((g.c.0 + dx, g.c.1), 1.5, gray);
                        }
                    } else {
                        let d = 5.5;
                        canvas.line((g.c.0 - d, g.c.1), (g.c.0 + d, g.c.1), gray, 1.8);
                        canvas.line((g.c.0, g.c.1 - d), (g.c.0, g.c.1 + d), gray, 1.8);
                    }
                    if is_near {
                        let text = if self.picking { "Escolhendo pasta…" } else { "Adicionar pasta" };
                        label = Some((g.c, text.to_owned(), false));
                    }
                }
            }
        }

        if let (Some((c, text, is_error)), Some(font)) = (label, fonts.ui.as_ref()) {
            let x = c.0 + SMALL_R + 10.0;
            let pad = (8.0, 5.0);
            let max_w = EXP_W - x - pad.0 * 2.0 - 2.0;
            let text = truncate(font, &text, LABEL_SIZE, max_w);
            let w = measure(font, &text, LABEL_SIZE);
            let h = LABEL_SIZE + pad.1 * 2.0;
            canvas.round_rect(x, c.1 - h / 2.0, w + pad.0 * 2.0, h, 6.0, LABEL_BG);
            let color = if is_error { ERROR_RED } else { WHITE };
            canvas.text(Some(font), &text, LABEL_SIZE, (x + pad.0, c.1), Align::Left, color);
        }
    }
}

/// Corta o texto com "…" para caber em `max_w`.
fn truncate(font: &ab_glyph::FontVec, text: &str, size: f32, max_w: f32) -> String {
    if measure(font, text, size) <= max_w {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let s: String = chars.iter().collect::<String>() + "…";
        if measure(font, &s, size) <= max_w {
            return s;
        }
    }
    "…".into()
}

pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Iniciais da pasta: "quick-open" → "QO", "projetos" → "PR".
fn initials(path: &Path) -> String {
    let name = folder_name(path);
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let s: String = match words.as_slice() {
        [] => name.chars().take(2).collect(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    s.to_uppercase()
}
