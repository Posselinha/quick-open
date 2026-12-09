//! Estado do widget, geometria e desenho (sem nada de Win32).
//! Coordenadas em pontos lógicos, relativas ao canto superior esquerdo da janela.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use crate::config::{ARC_SLOTS, Config, MAX_FOLDERS, is_workspace};
use crate::render::{Align, Canvas, Fonts, Rgba, measure};

/// Janela no modo mínimo (só o círculo grande).
pub const ICON_SIZE: f32 = 56.0;
const BIG_R: f32 = 25.0;

/// Janela no modo expandido: círculo grande à esquerda, bolinhas em arco à direita
/// e espaço para o nome da pasta.
const EXP_W: f32 = 300.0;
const EXP_H: f32 = 170.0;
/// Quanto a janela sobe ao expandir, para o círculo grande não sair do lugar.
const EXP_SHIFT_Y: f32 = EXP_H / 2.0 - ICON_SIZE / 2.0;

const SMALL_R: f32 = 15.0;
const ORBIT: f32 = BIG_R + 12.0 + SMALL_R;
const STEP_DEG: f32 = 30.0;
/// Até onde o arco pode girar para cima/baixo (ângulo da bolinha mais extrema).
const MAX_ARC_DEG: f32 = 110.0;
/// Espaço à direita do centro que basta para abrir para a direita (bolinhas + rótulo).
const ROOM_FOR_RIGHT: f32 = ORBIT + SMALL_R + 120.0;
/// Folga entre as bolinhas e a borda da área de trabalho.
const EDGE_MARGIN: f32 = 4.0;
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

/// Para que lado do círculo grande o arco abre.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Right,
    Left,
}

/// Disposição do arco, calculada ao expandir conforme o espaço na tela.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    pub side: Side,
    /// Rotação do arco em graus (positivo = para baixo), para não sair da tela
    /// quando o ícone está perto do topo ou da base.
    pub base_deg: f32,
    /// Faixa horizontal visível na tela, em coordenadas da janela (limita o rótulo).
    pub visible_x: (f32, f32),
}

impl Default for Layout {
    fn default() -> Self {
        Self { side: Side::Right, base_deg: 0.0, visible_x: (0.0, EXP_W) }
    }
}

/// Escolhe o lado e a rotação do arco.
/// `center`: centro do círculo grande na tela; `work`: área de trabalho
/// (left, top, right, bottom). Tudo em pontos lógicos.
pub fn choose_layout(bubbles: usize, center: (f32, f32), work: (f32, f32, f32, f32)) -> Layout {
    let room_right = work.2 - center.0;
    let room_left = center.0 - work.0;
    let side = if room_right >= ROOM_FOR_RIGHT || room_right >= room_left {
        Side::Right
    } else {
        Side::Left
    };

    // Rotação: a bolinha de cima e a de baixo precisam caber na vertical.
    let half = (bubbles.max(1) as f32 - 1.0) / 2.0 * STEP_DEG;
    let top_lim = work.1 + EDGE_MARGIN + SMALL_R;
    let bottom_lim = work.3 - EDGE_MARGIN - SMALL_R;
    // sin(base - half) >= a  e  sin(base + half) <= b. Fora de [-1, 1] o limite
    // está longe demais para importar, então a restrição deixa de existir.
    let a = (top_lim - center.1) / ORBIT;
    let b = (bottom_lim - center.1) / ORBIT;
    let min_base = if a <= -1.0 { f32::NEG_INFINITY } else { half + a.min(1.0).asin().to_degrees() };
    let max_base = if b >= 1.0 { f32::INFINITY } else { b.max(-1.0).asin().to_degrees() - half };
    let mut base = if min_base <= max_base {
        0.0f32.clamp(min_base, max_base)
    } else {
        (min_base + max_base) / 2.0
    };
    let limit = (MAX_ARC_DEG - half).max(0.0);
    base = base.clamp(-limit, limit);

    Layout { side, base_deg: base, visible_x: (0.0, EXP_W) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BubbleKind {
    Folder(usize),
    /// Abre o menu com as pastas que não cabem no arco.
    More,
    Add,
}

struct BubbleGeo {
    kind: BubbleKind,
    c: (f32, f32),
    side: Side,
}

impl BubbleGeo {
    /// Selo de remover, no canto de cima do lado de fora do arco.
    fn badge(&self) -> (f32, f32) {
        let dx = match self.side {
            Side::Right => SMALL_R * 0.75,
            Side::Left => -SMALL_R * 0.75,
        };
        (self.c.0 + dx, self.c.1 - SMALL_R * 0.75)
    }
}

/// Reordenação em andamento: uma pasta sendo arrastada pelo arco.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Reorder {
    /// Índice da pasta arrastada em `config.folders`.
    pub from: usize,
    /// Posição no arco onde ela vai cair ao soltar.
    pub to: usize,
    /// Centro da bolinha arrastada, que segue o cursor.
    pub pos: (f32, f32),
    /// Do cursor ao centro da bolinha, para ela não pular quando o arrasto começa.
    grab: (f32, f32),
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
    /// Disposição do arco no modo expandido.
    pub layout: Layout,
    /// Pasta sendo arrastada para outra posição do arco.
    pub reorder: Option<Reorder>,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            expanded: false,
            errors: HashMap::new(),
            picking: false,
            hover: None,
            layout: Layout::default(),
            reorder: None,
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
        let (w, h) = self.size();
        match (self.expanded, self.layout.side) {
            (true, Side::Left) => (w - ICON_SIZE / 2.0, h / 2.0),
            _ => (ICON_SIZE / 2.0, h / 2.0),
        }
    }

    /// Onde fica o canto do ícone (a janela do modo mínimo) dentro da janela atual.
    /// Serve para o círculo grande não sair do lugar ao expandir e recolher.
    pub fn icon_offset(&self) -> (f32, f32) {
        match (self.expanded, self.layout.side) {
            (false, _) => (0.0, 0.0),
            (true, Side::Right) => (0.0, EXP_SHIFT_Y),
            (true, Side::Left) => (EXP_W - ICON_SIZE, EXP_SHIFT_Y),
        }
    }

    /// Pastas que aparecem como bolinha no arco. Com mais de `ARC_SLOTS`, a última
    /// posição fica para o "…" e as demais pastas vão para o menu dele.
    pub fn arc_folders(&self) -> usize {
        let n = self.config.folders.len();
        if n <= ARC_SLOTS { n } else { ARC_SLOTS - 1 }
    }

    /// Índices em `config.folders` das pastas que ficam no menu do "…".
    pub fn overflow(&self) -> std::ops::Range<usize> {
        self.arc_folders()..self.config.folders.len()
    }

    /// Quantidade de bolinhas no arco: pastas, o "…" (se houver) e o "+" (se couber mais uma).
    pub fn bubble_count(&self) -> usize {
        let n = self.config.folders.len();
        let more = usize::from(!self.overflow().is_empty());
        let add = usize::from(n < MAX_FOLDERS);
        self.arc_folders() + more + add
    }

    /// Centro da posição `i` de um arco com `n` bolinhas.
    fn arc_point(&self, i: usize, n: usize) -> (f32, f32) {
        let center = self.center();
        let dir = if self.layout.side == Side::Right { 1.0 } else { -1.0 };
        let deg = self.layout.base_deg + (i as f32 - (n as f32 - 1.0) / 2.0) * STEP_DEG;
        let angle = deg * PI / 180.0;
        (center.0 + dir * angle.cos() * ORBIT, center.1 + angle.sin() * ORBIT)
    }

    fn bubbles(&self) -> Vec<BubbleGeo> {
        if !self.expanded {
            return Vec::new();
        }
        // Durante a reordenação, as outras pastas já abrem espaço onde ela vai cair.
        let mut order: Vec<usize> = (0..self.arc_folders()).collect();
        if let Some(r) = self.reorder {
            let f = order.remove(r.from);
            order.insert(r.to, f);
        }
        let mut kinds: Vec<BubbleKind> = order.into_iter().map(BubbleKind::Folder).collect();
        if !self.overflow().is_empty() {
            kinds.push(BubbleKind::More);
        }
        if self.config.folders.len() < MAX_FOLDERS {
            kinds.push(BubbleKind::Add);
        }
        let n = kinds.len();
        let side = self.layout.side;
        kinds
            .into_iter()
            .enumerate()
            .map(|(i, kind)| {
                let c = match self.reorder {
                    Some(r) if kind == BubbleKind::Folder(r.from) => r.pos,
                    _ => self.arc_point(i, n),
                };
                BubbleGeo { kind, c, side }
            })
            .collect()
    }

    /// Começa a arrastar a bolinha `i` (só pastas), pega no ponto `p`.
    pub fn start_reorder(&mut self, i: usize, p: (f32, f32)) -> bool {
        if self.reorder.is_some() || self.arc_folders() < 2 {
            return false;
        }
        let geos = self.bubbles();
        let Some(g) = geos.get(i) else { return false };
        let BubbleKind::Folder(from) = g.kind else { return false };
        self.reorder = Some(Reorder {
            from,
            to: from,
            pos: g.c,
            grab: (g.c.0 - p.0, g.c.1 - p.1),
        });
        true
    }

    /// Leva a bolinha arrastada para o cursor e escolhe a posição mais próxima no arco.
    pub fn move_reorder(&mut self, p: (f32, f32)) {
        let Some(mut r) = self.reorder else { return };
        let (w, h) = self.size();
        let m = SMALL_R + 2.0;
        r.pos = ((p.0 + r.grab.0).clamp(m, w - m), (p.1 + r.grab.1).clamp(m, h - m));
        let n = self.bubble_count();
        r.to = (0..self.arc_folders())
            .min_by(|&a, &b| {
                dist(r.pos, self.arc_point(a, n)).total_cmp(&dist(r.pos, self.arc_point(b, n)))
            })
            .unwrap_or(r.from);
        self.reorder = Some(r);
    }

    /// Solta a bolinha arrastada. Retorna `true` se a ordem das pastas mudou.
    pub fn finish_reorder(&mut self) -> bool {
        match self.reorder.take() {
            Some(r) => self.config.move_folder(r.from, r.to),
            None => false,
        }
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
        // Durante a reordenação o hover não vale: só a bolinha arrastada se destaca.
        let hover = if self.reorder.is_some() { None } else { self.hover };
        let hovered = hover.and_then(|p| self.hit(p));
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
        let near = hover.and_then(|p| self.near_bubble(&geos, p));
        let mut label: Option<((f32, f32), String, bool)> = None;

        // A bolinha arrastada é desenhada por último, por cima das outras.
        let dragged = |g: &BubbleGeo| matches!(self.reorder, Some(r) if g.kind == BubbleKind::Folder(r.from));
        let mut idxs: Vec<usize> = (0..geos.len()).collect();
        idxs.sort_by_key(|&i| dragged(&geos[i]));

        for i in idxs {
            let g = &geos[i];
            let is_dragged = dragged(g);
            let is_near = near == Some(i) || is_dragged;
            let fill = if is_near { BUBBLE_BG_HOVER } else { BUBBLE_BG };
            if is_dragged {
                canvas.circle((g.c.0, g.c.1 + 3.0), SMALL_R + 3.0, SHADOW);
            }
            canvas.circle((g.c.0, g.c.1 + 1.0), SMALL_R + 1.0, SHADOW);
            canvas.circle(g.c, SMALL_R, fill);

            match g.kind {
                BubbleKind::Folder(idx) => {
                    let entry = &self.config.folders[idx];
                    let folder = &entry.path;
                    let error = self.errors.get(folder);
                    let ring = match (error, entry.rgb()) {
                        (Some(_), _) => ERROR_RED,
                        (None, Some((r, g, b))) => Rgba::rgb(r, g, b),
                        (None, None) => VSCODE_BLUE,
                    };
                    canvas.circle_stroke(g.c, SMALL_R - 1.0, ring, 2.0);
                    // Ícone próprio (se alguma fonte do sistema o desenha) ou as iniciais.
                    let icon = entry
                        .icon
                        .as_deref()
                        .map(icon_text)
                        .and_then(|t| fonts.covering(&t).map(|f| (t, f)));
                    match icon {
                        Some((text, font)) => {
                            let size = if text.chars().count() == 1 { 19.0 } else { 12.0 };
                            canvas.text(Some(font), &text, size, g.c, Align::Center, WHITE);
                        }
                        None => {
                            canvas.text(fonts.ui.as_ref(), &initials(folder), 12.0, g.c, Align::Center, WHITE)
                        }
                    }

                    if is_near {
                        let text = match error {
                            Some(e) => format!("{}: {e}", display_name(folder)),
                            None => display_name(folder),
                        };
                        label = Some((g.c, text, error.is_some()));
                    }

                    if is_near && !is_dragged {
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
                BubbleKind::More => {
                    canvas.circle_stroke(g.c, SMALL_R - 1.0, Rgba::rgb(150, 150, 158), 2.0);
                    for dx in [-5.0, 0.0, 5.0] {
                        canvas.circle((g.c.0 + dx, g.c.1), 1.8, WHITE);
                    }
                    if is_near {
                        let n = self.overflow().len();
                        let text = if n == 1 { "Mais 1 pasta".to_owned() } else { format!("Mais {n} pastas") };
                        label = Some((g.c, text, false));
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
            // O rótulo fica do lado de fora do arco e não passa da borda da tela.
            let pad = (8.0, 5.0);
            let (lo, hi) = (
                self.layout.visible_x.0.max(2.0),
                self.layout.visible_x.1.min(EXP_W - 2.0),
            );
            let gap = SMALL_R + 10.0;
            let max_w = match self.layout.side {
                Side::Right => hi - (c.0 + gap),
                Side::Left => (c.0 - gap) - lo,
            } - pad.0 * 2.0;
            let text = truncate(font, &text, LABEL_SIZE, max_w.max(0.0));
            let w = measure(font, &text, LABEL_SIZE);
            let x = match self.layout.side {
                Side::Right => c.0 + gap,
                Side::Left => c.0 - gap - w - pad.0 * 2.0,
            };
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

/// Nome curto: o da pasta, ou o do workspace sem o ".code-workspace".
/// Lado, em pontos, do ícone da bandeja: o `Canvas` usa a escala `pixels / TRAY_ICON`.
pub const TRAY_ICON: f32 = 16.0;

/// Ícone da bandeja: o mesmo círculo azul com "</>" do widget, no quadrado de
/// `TRAY_ICON` pontos.
pub fn draw_tray_icon(canvas: &mut Canvas, fonts: &Fonts) {
    let c = TRAY_ICON / 2.0;
    canvas.circle((c, c), c - 0.25, VSCODE_BLUE);
    canvas.text(fonts.mono.as_ref().or(fonts.ui.as_ref()), "</>", 6.5, (c, c), Align::Center, WHITE);
}

pub fn folder_name(path: &Path) -> String {
    let name = if is_workspace(path) { path.file_stem() } else { path.file_name() };
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Nome para o rótulo e os menus: workspaces ganham "(workspace)".
pub fn display_name(path: &Path) -> String {
    let name = folder_name(path);
    if is_workspace(path) { format!("{name} (workspace)") } else { name }
}

/// O ícone configurado, limitado a 2 caracteres visíveis. Seletores de variação
/// (U+FE0F) e o "zero width joiner" não contam nem são desenhados.
fn icon_text(icon: &str) -> String {
    icon.chars()
        .filter(|&c| c != '\u{FE0F}' && c != '\u{FE0E}' && c != '\u{200D}')
        .take(2)
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: (f32, f32, f32, f32) = (0.0, 0.0, 1536.0, 824.0);

    #[test]
    fn no_meio_da_tela_abre_para_a_direita_sem_girar() {
        let l = choose_layout(5, (700.0, 400.0), WORK);
        assert_eq!(l.side, Side::Right);
        assert_eq!(l.base_deg, 0.0);
    }

    #[test]
    fn perto_da_borda_direita_abre_para_a_esquerda() {
        let l = choose_layout(3, (1536.0 - 40.0, 400.0), WORK);
        assert_eq!(l.side, Side::Left);
    }

    #[test]
    fn perto_da_borda_esquerda_continua_para_a_direita() {
        let l = choose_layout(3, (30.0, 400.0), WORK);
        assert_eq!(l.side, Side::Right);
    }

    #[test]
    fn perto_do_topo_gira_para_baixo_e_cabe() {
        let center = (700.0, 30.0);
        let l = choose_layout(5, center, WORK);
        assert!(l.base_deg > 0.0);
        let top = l.base_deg - 60.0;
        let y = center.1 + top.to_radians().sin() * ORBIT - SMALL_R;
        assert!(y >= WORK.1, "bolinha de cima em y={y}");
    }

    #[test]
    fn perto_da_base_gira_para_cima_e_cabe() {
        let center = (700.0, 824.0 - 30.0);
        let l = choose_layout(5, center, WORK);
        assert!(l.base_deg < 0.0);
        let bottom = l.base_deg + 60.0;
        let y = center.1 + bottom.to_radians().sin() * ORBIT + SMALL_R;
        assert!(y <= WORK.3, "bolinha de baixo em y={y}");
    }

    #[test]
    fn giro_respeita_o_limite() {
        // Tela minúscula: não dá para caber tudo, mas o giro fica limitado.
        let l = choose_layout(5, (100.0, 10.0), (0.0, 0.0, 400.0, 40.0));
        assert!(l.base_deg.abs() <= MAX_ARC_DEG - 60.0 + 0.001);
    }

    fn app_com(pastas: usize, layout: Layout) -> App {
        let mut cfg = Config::default();
        for i in 0..pastas {
            cfg.add_folder(PathBuf::from(format!("C:\\p{i}")));
        }
        let mut app = App::new(cfg);
        app.expanded = true;
        app.layout = layout;
        app
    }

    #[test]
    fn bolinhas_ficam_do_lado_escolhido() {
        for side in [Side::Right, Side::Left] {
            let app = app_com(3, Layout { side, ..Layout::default() });
            let center = app.center();
            for g in app.bubbles() {
                match side {
                    Side::Right => assert!(g.c.0 > center.0),
                    Side::Left => assert!(g.c.0 < center.0),
                }
            }
        }
    }

    #[test]
    fn hit_acerta_circulo_bolinha_e_selo() {
        let app = app_com(2, Layout { side: Side::Left, ..Layout::default() });
        assert_eq!(app.hit(app.center()), Some(Target::Big));
        let geos = app.bubbles();
        assert_eq!(app.hit(geos[0].c), Some(Target::Bubble(0)));
        assert_eq!(app.hit(geos[0].badge()), Some(Target::Badge(0)));
        // O "+" (último) não tem selo.
        assert_eq!(app.bubble_kind(2), Some(BubbleKind::Add));
        assert_eq!(app.hit((1.0, 1.0)), None);
    }

    #[test]
    fn deslocamento_do_icone_mantem_o_circulo_no_lugar() {
        for side in [Side::Right, Side::Left] {
            let mut app = app_com(1, Layout { side, ..Layout::default() });
            let off = app.icon_offset();
            let c_exp = app.center();
            app.expanded = false;
            let c_min = app.center();
            assert_eq!((c_exp.0 - off.0, c_exp.1 - off.1), c_min);
        }
    }

    #[test]
    fn arrastar_pasta_para_outra_posicao_reordena() {
        let mut app = app_com(3, Layout::default());
        let n = app.bubble_count();
        let start = app.bubbles()[0].c;
        assert!(app.start_reorder(0, start));
        // Leva a primeira pasta até a posição da terceira.
        app.move_reorder(app.arc_point(2, n));
        assert_eq!(app.reorder.unwrap().to, 2);
        // As outras já abrem espaço: a pasta 1 ocupa a posição 0.
        let geos = app.bubbles();
        assert_eq!(geos[0].kind, BubbleKind::Folder(1));
        assert_eq!(geos[0].c, app.arc_point(0, n));
        assert!(app.finish_reorder());
        let paths: Vec<&Path> = app.config.folders.iter().map(|f| f.path.as_path()).collect();
        assert_eq!(paths, ["C:\\p1", "C:\\p2", "C:\\p0"].map(Path::new));
        assert!(app.reorder.is_none());
    }

    #[test]
    fn soltar_no_mesmo_lugar_nao_muda_e_o_mais_nao_se_arrasta() {
        let mut app = app_com(2, Layout::default());
        let p = app.bubbles()[1].c;
        assert!(app.start_reorder(1, p));
        app.move_reorder((p.0 + 3.0, p.1 + 3.0));
        assert!(!app.finish_reorder());
        // O "+" (índice 2) não entra na reordenação.
        assert!(!app.start_reorder(2, app.bubbles()[2].c));
        // Nem com uma pasta só.
        let mut uma = app_com(1, Layout::default());
        assert!(!uma.start_reorder(0, uma.bubbles()[0].c));
    }

    fn tipos(app: &App) -> Vec<BubbleKind> {
        (0..app.bubble_count()).map(|i| app.bubble_kind(i).unwrap()).collect()
    }

    #[test]
    fn ate_cinco_pastas_todas_no_arco() {
        let app = app_com(ARC_SLOTS, Layout::default());
        let mut esperado: Vec<BubbleKind> = (0..ARC_SLOTS).map(BubbleKind::Folder).collect();
        esperado.push(BubbleKind::Add);
        assert_eq!(tipos(&app), esperado);
        assert!(app.overflow().is_empty());
    }

    #[test]
    fn mais_de_cinco_pastas_usam_o_mais() {
        let app = app_com(7, Layout::default());
        let mut esperado: Vec<BubbleKind> = (0..ARC_SLOTS - 1).map(BubbleKind::Folder).collect();
        esperado.extend([BubbleKind::More, BubbleKind::Add]);
        assert_eq!(tipos(&app), esperado);
        assert_eq!(app.overflow(), ARC_SLOTS - 1..7);
        assert_eq!(app.bubble_count(), esperado.len());
    }

    #[test]
    fn no_limite_o_mais_some() {
        let app = app_com(MAX_FOLDERS, Layout::default());
        assert_eq!(tipos(&app).last(), Some(&BubbleKind::More));
        assert_eq!(app.overflow().len(), MAX_FOLDERS - (ARC_SLOTS - 1));
    }

    #[test]
    fn reordenar_fica_dentro_do_arco() {
        let mut app = app_com(8, Layout::default());
        let n = app.bubble_count();
        assert!(app.start_reorder(0, app.bubbles()[0].c));
        // Levar até a posição do "…" ou do "+" cai na última pasta do arco.
        app.move_reorder(app.arc_point(n - 1, n));
        assert_eq!(app.reorder.unwrap().to, app.arc_folders() - 1);
        assert!(app.finish_reorder());
        assert_eq!(app.config.folders[ARC_SLOTS - 2].path, PathBuf::from("C:\\p0"));
        // O "…" não se arrasta.
        let mais = tipos(&app).iter().position(|k| *k == BubbleKind::More).unwrap();
        assert!(!app.start_reorder(mais, app.bubbles()[mais].c));
    }

    #[test]
    fn simbolos_sugeridos_na_ajuda_tem_fonte() {
        // Lê as fontes do Windows: só passa numa máquina Windows, como o resto.
        let fonts = Fonts::load();
        for s in ["★", "♥", "⚙", "✓", "☕", "⚡", "♫", "✎", "🚀", "🌱", "🔥", "QO"] {
            assert!(fonts.covering(&icon_text(s)).is_some(), "sem fonte para {s}");
        }
    }

    #[test]
    fn icone_limitado_a_dois_caracteres() {
        assert_eq!(icon_text("🚀"), "🚀");
        assert_eq!(icon_text("❤️"), "❤");
        assert_eq!(icon_text("API"), "AP");
        assert_eq!(icon_text("👨‍💻"), "👨💻");
    }

    #[test]
    fn nome_de_workspace_sem_extensao() {
        let ws = Path::new(r"C:\proj\Meu App.code-workspace");
        assert_eq!(folder_name(ws), "Meu App");
        assert_eq!(display_name(ws), "Meu App (workspace)");
        assert_eq!(initials(ws), "MA");
        let pasta = Path::new(r"C:\proj\meu.app");
        assert_eq!(display_name(pasta), "meu.app");
    }

    #[test]
    fn iniciais() {
        assert_eq!(initials(Path::new("quick-open")), "QO");
        assert_eq!(initials(Path::new("projetos")), "PR");
        assert_eq!(initials(Path::new("ERP Instituto G10 Bio")), "EI");
    }
}
