//! Desenho em software com transparência por pixel (tiny-skia + ab_glyph).
//!
//! Todas as coordenadas são lógicas (pontos a 96 DPI); o `Canvas` aplica a escala do monitor.

use std::cell::OnceCell;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use tiny_skia::{
    Color, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8, Stroke,
    Transform,
};

#[derive(Clone, Copy, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b, 255)
    }
}

/// Fontes do sistema (Segoe UI e Consolas), com alternativas.
pub struct Fonts {
    pub ui: Option<FontVec>,
    pub mono: Option<FontVec>,
    /// Segoe UI Symbol e Segoe UI Emoji, para os ícones das pastas. Carregadas só
    /// quando um ícone pede, para não ocupar memória à toa.
    extra: OnceCell<Vec<FontVec>>,
}

fn load_font(names: &[&str]) -> Option<FontVec> {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    names.iter().find_map(|n| {
        std::fs::read(format!(r"{dir}\Fonts\{n}"))
            .ok()
            .and_then(|b| FontVec::try_from_vec(b).ok())
    })
}

impl Fonts {
    pub fn load() -> Self {
        Self {
            ui: load_font(&["segoeui.ttf", "arial.ttf"]),
            mono: load_font(&["consolab.ttf", "consola.ttf", "cour.ttf"]),
            extra: OnceCell::new(),
        }
    }

    /// Primeira fonte que tem todos os caracteres do texto: a Segoe UI e, se ela
    /// não servir, a Segoe UI Symbol e a Segoe UI Emoji (desenhada em uma cor só).
    pub fn covering(&self, text: &str) -> Option<&FontVec> {
        let has_all = |f: &FontVec| text.chars().all(|c| f.glyph_id(c).0 != 0);
        if let Some(ui) = self.ui.as_ref().filter(|f| has_all(f)) {
            return Some(ui);
        }
        self.extra
            .get_or_init(|| {
                ["seguisym.ttf", "seguiemj.ttf"].iter().filter_map(|n| load_font(&[n])).collect()
            })
            .iter()
            .find(|f| has_all(f))
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Center,
    Left,
}

/// Largura do texto em pontos lógicos.
pub fn measure(font: &FontVec, text: &str, size: f32) -> f32 {
    let sf = font.as_scaled(PxScale::from(size));
    let mut w = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        let id = sf.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    w
}

pub struct Canvas {
    pixmap: Pixmap,
    scale: f32,
}

impl Canvas {
    pub fn new(width: u32, height: u32, scale: f32) -> Option<Self> {
        Some(Self {
            pixmap: Pixmap::new(width.max(1), height.max(1))?,
            scale,
        })
    }

    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    fn paint(c: Rgba) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(c.0, c.1, c.2, c.3));
        p.anti_alias = true;
        p
    }

    fn fill(&mut self, path: &Path, c: Rgba) {
        let t = self.transform();
        self.pixmap.fill_path(path, &Self::paint(c), FillRule::Winding, t, None);
    }

    fn stroke(&mut self, path: &Path, c: Rgba, width: f32) {
        let t = self.transform();
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Default::default()
        };
        self.pixmap.stroke_path(path, &Self::paint(c), &stroke, t, None);
    }

    pub fn circle(&mut self, c: (f32, f32), r: f32, fill: Rgba) {
        if let Some(p) = PathBuilder::from_circle(c.0, c.1, r) {
            self.fill(&p, fill);
        }
    }

    pub fn circle_stroke(&mut self, c: (f32, f32), r: f32, color: Rgba, width: f32) {
        if let Some(p) = PathBuilder::from_circle(c.0, c.1, r) {
            self.stroke(&p, color, width);
        }
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Rgba, width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        if let Some(p) = pb.finish() {
            self.stroke(&p, color, width);
        }
    }

    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Rgba) {
        let r = r.min(w / 2.0).min(h / 2.0);
        let k = 0.5523 * r;
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        pb.close();
        if let Some(p) = pb.finish() {
            self.fill(&p, fill);
        }
    }

    /// Desenha texto com o centro vertical em `anchor.1`.
    pub fn text(
        &mut self,
        font: Option<&FontVec>,
        text: &str,
        size: f32,
        anchor: (f32, f32),
        align: Align,
        color: Rgba,
    ) {
        let Some(font) = font else { return };
        let s = self.scale;
        let px = PxScale::from(size * s);
        let sf = font.as_scaled(px);
        let width = measure(font, text, size * s);
        let mut x = match align {
            Align::Center => anchor.0 * s - width / 2.0,
            Align::Left => anchor.0 * s,
        };
        let baseline = anchor.1 * s + (sf.ascent() + sf.descent()) / 2.0;
        let (w, h) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let pixels = self.pixmap.pixels_mut();
        let mut prev = None;
        for ch in text.chars() {
            let id = sf.glyph_id(ch);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            let glyph = id.with_scale_and_position(px, point(x, baseline));
            x += sf.h_advance(id);
            prev = Some(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= w || py >= h {
                    return;
                }
                blend(&mut pixels[(py * w + px) as usize], color, cov);
            });
        }
    }

    /// Pixels em BGRA pré-multiplicado, o formato do `UpdateLayeredWindow`.
    pub fn to_bgra(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixmap.data().len());
        for px in self.pixmap.pixels() {
            out.extend_from_slice(&[px.blue(), px.green(), px.red(), px.alpha()]);
        }
        out
    }

    /// Pixels em BGRA com alpha comum (não pré-multiplicado), o formato dos ícones.
    pub fn to_bgra_straight(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixmap.data().len());
        for px in self.pixmap.pixels() {
            let c = px.demultiply();
            out.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
        }
        out
    }

    pub fn size(&self) -> (u32, u32) {
        (self.pixmap.width(), self.pixmap.height())
    }
}

/// Mistura "source over" de uma cor com cobertura `cov` num pixel pré-multiplicado.
fn blend(dst: &mut PremultipliedColorU8, c: Rgba, cov: f32) {
    let a = (c.3 as f32 / 255.0) * cov.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    let na = (255.0 * a + dst.alpha() as f32 * inv).round().min(255.0);
    let ch = |src: u8, d: u8| (src as f32 * a + d as f32 * inv).round().min(na) as u8;
    let r = ch(c.0, dst.red());
    let g = ch(c.1, dst.green());
    let b = ch(c.2, dst.blue());
    if let Some(p) = PremultipliedColorU8::from_rgba(r, g, b, na as u8) {
        *dst = p;
    }
}
