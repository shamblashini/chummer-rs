//! Painting a scene's objects in screen space: text stays sharp at every
//! zoom, and outlines stay one pixel wide.

use std::sync::Arc;

use chummer_core::campaign::scene::{Kind, Object, Rgba, ShapeKind};
use eframe::egui::{self, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use super::camera::Camera;
use super::images::{Images, Shown};
use crate::theme::WsPalette;
use crate::workspace::icons;

/// The text size of a note, in world units.
pub const NOTE_TEXT: f64 = 18.0;
/// A note's inner margin, in world units.
pub const NOTE_PAD: f64 = 14.0;
/// Text smaller than this many points is drawn as grey bars.
const MIN_TEXT_PX: f32 = 4.0;

pub fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0[0], c.0[1], c.0[2], c.0[3])
}

/// A colour, the theme's text colour for "automatic" (transparent) ink.
pub fn ink(c: Rgba, ws: &WsPalette) -> Color32 {
    if c.0[3] == 0 {
        ws.text
    } else {
        color(c)
    }
}

pub fn rgba(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba([r, g, b, a])
}

/// What painting needs.
pub struct Cx<'a> {
    pub painter: &'a Painter,
    pub ctx: &'a egui::Context,
    pub cam: Camera,
    pub view: Rect,
    pub images: &'a mut Images,
    pub ws: &'a WsPalette,
    /// World units per board unit ([`super::unit`]).
    pub unit: f64,
}

/// The text size on screen: in half points (galleys are cached per size).
fn px(size: f64, cam: &Camera) -> f32 {
    ((cam.len(size) * 2.0).round() / 2.0).min(400.0)
}

/// Lay out `text` to `wrap` points wide.
pub fn galley(painter: &Painter, text: &str, px: f32, color: Color32, wrap: f32) -> Arc<egui::Galley> {
    painter.layout(text.to_owned(), FontId::proportional(px), color, wrap.max(1.0))
}

/// Paint `o`, moved by `offset` (a drag not yet made).
pub fn object(cx: &mut Cx<'_>, o: &Object, offset: [f64; 2], editing: bool) {
    let b = o.bounds();
    let b = [b[0] + offset[0], b[1] + offset[1], b[2] + offset[0], b[3] + offset[1]];
    let r = cx.cam.rect_to_screen(cx.view, b);
    if !r.intersects(cx.view) {
        return;
    }
    let fade = |c: Color32| if o.hidden { c.gamma_multiply(0.45) } else { c };
    let center = cx.cam.to_screen(cx.view, [o.x + offset[0], o.y + offset[1]]);
    match &o.kind {
        Kind::Note { text, color: c } => {
            let round = CornerRadius::same(cx.cam.len(4.0).clamp(0.0, 8.0) as u8);
            // A soft shadow under the card.
            let sh = cx.cam.len(4.0).clamp(1.0, 8.0);
            cx.painter.rect_filled(r.translate(Vec2::splat(sh * 0.6)), round, Color32::from_black_alpha(if o.hidden { 20 } else { 50 }));
            cx.painter.rect_filled(r, round, fade(color(*c)));
            if !editing {
                let pad = cx.cam.len(NOTE_PAD * cx.unit);
                text_block(cx, text, NOTE_TEXT * cx.unit, fade(Color32::from_gray(30)), r.shrink(pad));
            }
        }
        Kind::Text { text, size, color: c } => {
            if !editing {
                text_block(cx, text, *size, fade(ink(*c, cx.ws)), r);
            }
        }
        Kind::Image { image } => match cx.images.get(cx.ctx, image) {
            Shown::Ready(t) => {
                cx.painter.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), fade(Color32::WHITE));
            }
            other => {
                cx.painter.rect_filled(r, 2.0, cx.ws.well);
                let glyph = match other {
                    Shown::Loading => icons::IMAGE,
                    Shown::Missing => icons::CLOUD_ARROW_DOWN,
                    _ => icons::WARNING,
                };
                let s = (r.height().min(r.width()) * 0.3).clamp(8.0, 48.0);
                icons::paint(cx.painter, r, glyph, s, cx.ws.muted);
            }
        },
        Kind::Shape { shape, stroke, fill, width } => {
            let sw = cx.cam.len(*width).max(if *width > 0.0 { 1.0 } else { 0.0 });
            let st = Stroke::new(sw, fade(ink(*stroke, cx.ws)));
            match shape {
                ShapeKind::Rect => {
                    cx.painter.rect(r, 2.0, fade(color(*fill)), st, StrokeKind::Middle);
                }
                ShapeKind::Ellipse => {
                    cx.painter.add(Shape::ellipse_filled(r.center(), r.size() / 2.0, fade(color(*fill))));
                    if sw > 0.0 {
                        cx.painter.add(Shape::ellipse_stroke(r.center(), r.size() / 2.0, st));
                    }
                }
            }
        }
        Kind::Line { points, color: c, width, arrow } => {
            let pts: Vec<Pos2> = points.iter().map(|p| cx.cam.to_screen(cx.view, [o.x + offset[0] + p[0], o.y + offset[1] + p[1]])).collect();
            let sw = cx.cam.len(*width).max(1.0);
            let st = Stroke::new(sw, fade(ink(*c, cx.ws)));
            if pts.len() >= 2 {
                cx.painter.add(Shape::line(pts.clone(), st));
                if *arrow {
                    arrow_head(cx.painter, pts[pts.len() - 2], pts[pts.len() - 1], sw, st.color);
                }
            }
        }
        Kind::Token { label, color: c, image, .. } => {
            let rad = r.width().min(r.height()) / 2.0;
            let ring = (rad * 0.12).clamp(1.5, 4.0);
            cx.painter.circle_filled(center, rad, fade(color(*c)));
            let mut drew = false;
            if let Some(img) = image {
                if let Shown::Ready(t) = cx.images.get(cx.ctx, img) {
                    circle_image(cx.painter, t.id(), center, rad - ring, fade(Color32::WHITE));
                    drew = true;
                }
            }
            if !drew && rad > 8.0 {
                let initials: String = label.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
                cx.painter.text(center, egui::Align2::CENTER_CENTER, initials, FontId::proportional((rad * 0.8).min(40.0)), Color32::WHITE);
            }
            cx.painter.circle_stroke(center, rad, Stroke::new(ring, fade(Color32::from_black_alpha(140))));
            if rad > 6.0 && !label.is_empty() {
                let g = galley(cx.painter, label, 12.0, cx.ws.text, 200.0);
                let at = Pos2::new(center.x - g.size().x / 2.0, center.y + rad + 3.0);
                cx.painter.rect_filled(Rect::from_min_size(at, g.size()).expand(2.0), 3.0, cx.ws.chrome.gamma_multiply(0.85));
                cx.painter.galley(at, g, cx.ws.text);
            }
        }
    }
    if o.hidden {
        let at = Rect::from_min_size(r.right_top() + Vec2::new(-16.0, 2.0), Vec2::splat(14.0));
        icons::paint(cx.painter, at, icons::EYE_SLASH, 12.0, cx.ws.muted);
    }
}

/// Wrapped text inside `r` (clipped to it), at `size` world units.
fn text_block(cx: &Cx<'_>, text: &str, size: f64, color: Color32, r: Rect) {
    let p = px(size, &cx.cam);
    if p < MIN_TEXT_PX {
        // Too small to read: a hint of lines.
        let lines = text.lines().filter(|l| !l.trim().is_empty()).count().clamp(1, 8);
        let lh = (r.height() / 8.0).min(cx.cam.len(size * 1.3)).max(1.0);
        for i in 0..lines {
            let y = r.top() + lh * (i as f32 + 0.5);
            if y > r.bottom() {
                break;
            }
            cx.painter.line_segment([Pos2::new(r.left(), y), Pos2::new(r.left() + r.width() * 0.8, y)], Stroke::new((lh * 0.5).max(1.0), color.gamma_multiply(0.35)));
        }
        return;
    }
    let g = galley(cx.painter, text, p, color, r.width());
    cx.painter.with_clip_rect(r.intersect(cx.view)).galley(r.min, g, color);
}

pub fn arrow_head(p: &Painter, from: Pos2, to: Pos2, width: f32, color: Color32) {
    let d = (to - from).normalized();
    if !d.is_finite() {
        return;
    }
    let len = (width * 4.0).max(10.0);
    let n = Vec2::new(-d.y, d.x);
    let base = to - d * len;
    p.add(Shape::convex_polygon(vec![to + d * (width * 0.5), base + n * len * 0.5, base - n * len * 0.5], color, Stroke::NONE));
}

/// A texture drawn as a disc.
fn circle_image(p: &Painter, tex: egui::TextureId, c: Pos2, r: f32, tint: Color32) {
    let n = 40;
    let mut m = egui::Mesh::with_texture(tex);
    m.vertices.push(egui::epaint::Vertex { pos: c, uv: Pos2::new(0.5, 0.5), color: tint });
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (s, co) = a.sin_cos();
        m.vertices.push(egui::epaint::Vertex { pos: c + Vec2::new(co, s) * r, uv: Pos2::new(0.5 + co * 0.5, 0.5 + s * 0.5), color: tint });
    }
    for i in 1..=n as u32 {
        m.indices.extend([0, i, i + 1]);
    }
    p.add(Shape::mesh(m));
}

/// A dotted background (a board) or grid lines (a battle map), only where
/// the spacing is wide enough to read.
pub fn dots(p: &Painter, cam: &Camera, view: Rect, step: f64, color: Color32) {
    let mut s = step;
    while cam.len(s) < 14.0 {
        s *= 4.0;
    }
    let v = cam.visible(view);
    let (x0, y0) = ((v[0] / s).floor() as i64, (v[1] / s).floor() as i64);
    let (x1, y1) = ((v[2] / s).ceil() as i64, (v[3] / s).ceil() as i64);
    if (x1 - x0) * (y1 - y0) > 40_000 {
        return;
    }
    let r = 1.1;
    for gx in x0..=x1 {
        for gy in y0..=y1 {
            p.circle_filled(cam.to_screen(view, [gx as f64 * s, gy as f64 * s]), r, color);
        }
    }
}

/// Square grid lines, `size` world units apart from `origin`.
pub fn grid_lines(p: &Painter, cam: &Camera, view: Rect, size: f64, origin: [f64; 2], color: Color32) {
    if cam.len(size) < 6.0 {
        return;
    }
    let v = cam.visible(view);
    let x0 = ((v[0] - origin[0]) / size).floor() as i64;
    let x1 = ((v[2] - origin[0]) / size).ceil() as i64;
    let y0 = ((v[1] - origin[1]) / size).floor() as i64;
    let y1 = ((v[3] - origin[1]) / size).ceil() as i64;
    let st = Stroke::new(1.0_f32, color);
    for gx in x0..=x1 {
        let x = cam.to_screen(view, [origin[0] + gx as f64 * size, 0.0]).x;
        p.line_segment([Pos2::new(x, view.top()), Pos2::new(x, view.bottom())], st);
    }
    for gy in y0..=y1 {
        let y = cam.to_screen(view, [0.0, origin[1] + gy as f64 * size]).y;
        p.line_segment([Pos2::new(view.left(), y), Pos2::new(view.right(), y)], st);
    }
}
