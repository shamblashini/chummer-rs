//! Painting a scene's objects in screen space: text stays sharp at every
//! zoom, and outlines stay one pixel wide.

use std::sync::Arc;

use chummer_core::campaign::scene::{Kind, Object, Rgba, Scene, ShapeKind, Side, TokenLook};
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
    /// A battle map's square, for measurements' square counts.
    pub grid: Option<f64>,
    pub lang: &'a chummer_core::lang::Language,
}

/// The text size on screen: in half points (galleys are cached per size).
fn px(size: f64, cam: &Camera) -> f32 {
    ((cam.len(size) * 2.0).round() / 2.0).min(400.0)
}

/// Lay out `text` to `wrap` points wide.
pub fn galley(painter: &Painter, text: &str, px: f32, color: Color32, wrap: f32) -> Arc<egui::Galley> {
    painter.layout(text.to_owned(), FontId::proportional(px), color, wrap.max(1.0))
}

/// What a token shows besides itself: its character's condition and
/// place in the initiative.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TokenInfo {
    /// (filled, boxes)
    pub physical: (i32, i32),
    pub stun: (i32, i32),
    pub initiative: Option<i32>,
    /// Its turn now.
    pub acting: bool,
    /// Its Agility (for walk and run rings).
    pub agility: Option<i32>,
    /// Its character has a portrait (a mugshot) to use as its picture.
    pub portrait: bool,
}


/// Paint `o`, moved by `offset` (a drag not yet made).
pub fn object(cx: &mut Cx<'_>, o: &Object, offset: [f64; 2], editing: bool, info: Option<&TokenInfo>) {
    let b = o.bounds();
    let b = [b[0] + offset[0], b[1] + offset[1], b[2] + offset[0], b[3] + offset[1]];
    let r = cx.cam.rect_to_screen(cx.view, b);
    // A pin is drawn at a size of its own around its point.
    let culled = if matches!(o.kind, Kind::Pin { .. }) { r.expand(220.0) } else { r };
    if !culled.intersects(cx.view) {
        return;
    }
    let fade = |c: Color32| if o.hidden { c.gamma_multiply(0.45) } else { c };
    let center = cx.cam.to_screen(cx.view, [o.x + offset[0], o.y + offset[1]]);
    match &o.kind {
        Kind::Note { text, color: c } => {
            // Text in a frame: the page's own surface, a thin border (its
            // colour, else the theme's).
            let round = CornerRadius::same(cx.cam.len(6.0 * cx.unit).clamp(0.0, 8.0) as u8);
            let border = if c.0[3] == 0 { cx.ws.divider } else { color(*c) };
            let bw = cx.cam.len(2.0 * cx.unit).clamp(1.0, 2.5);
            cx.painter.rect(r, round, fade(cx.ws.chrome), Stroke::new(bw, fade(border)), StrokeKind::Inside);
            if !editing {
                let pad = cx.cam.len(NOTE_PAD * cx.unit);
                text_block(cx, text, NOTE_TEXT * cx.unit, fade(cx.ws.text), r.shrink(pad));
            }
        }
        Kind::Card { title, stats, text, link } => {
            // A card: the page's surface, an accent edge; its title, key
            // facts, text, and where it came from at the foot.
            let round = CornerRadius::same(cx.cam.len(8.0 * cx.unit).clamp(0.0, 10.0) as u8);
            let bw = cx.cam.len(2.0 * cx.unit).clamp(1.0, 2.5);
            cx.painter.rect(r, round, fade(cx.ws.raised), Stroke::new(bw, fade(cx.ws.divider)), StrokeKind::Inside);
            let edge = Rect::from_min_size(r.min, Vec2::new(cx.cam.len(4.0 * cx.unit).clamp(2.0, 5.0), r.height()));
            cx.painter.rect_filled(edge, round, fade(cx.ws.accent));
            let pad = cx.cam.len(NOTE_PAD * cx.unit);
            let inner = r.shrink(pad);
            let mut top = inner.top();
            let mut part = |s: &str, size: f64, color: Color32| {
                if s.is_empty() || top >= inner.bottom() {
                    return;
                }
                let block = Rect::from_min_max(Pos2::new(inner.left(), top), inner.max);
                text_block(cx, s, size * cx.unit, color, block);
                let h = galley(cx.painter, s, px(size * cx.unit, &cx.cam), color, inner.width()).size().y;
                top += h + cx.cam.len(6.0 * cx.unit);
            };
            part(title, NOTE_TEXT * 1.25, fade(cx.ws.text));
            part(&stats.join(" \u{b7} "), NOTE_TEXT * 0.8, fade(cx.ws.muted));
            part(text, NOTE_TEXT, fade(cx.ws.text));
            let from = match link.split_once(':') {
                Some(("kb", _)) => "Knowledge base",
                Some(("item", _)) => "Item",
                _ => "",
            };
            if !from.is_empty() && px(NOTE_TEXT * 0.7 * cx.unit, &cx.cam) >= MIN_TEXT_PX {
                let g = galley(cx.painter, &cx.lang.tr_fmt("From: {0}", &[&cx.lang.tr(from)]), px(NOTE_TEXT * 0.7 * cx.unit, &cx.cam), fade(cx.ws.muted), inner.width());
                let at = Pos2::new(inner.left(), inner.bottom() - g.size().y);
                cx.painter.with_clip_rect(r.intersect(cx.view)).galley(at, g, fade(cx.ws.muted));
            }
        }
        Kind::Text { text, size, color: c } => {
            if !editing {
                text_block(cx, text, *size, fade(ink(*c, cx.ws)), r);
            }
        }
        Kind::Image { image } => match cx.images.get(cx.ctx, image) {
            Shown::Ready(tiles) => {
                // Each tile where its part of the picture goes.
                for (t, uv) in &tiles.0 {
                    let part = Rect::from_min_max(r.min + uv.min.to_vec2() * r.size(), r.min + uv.max.to_vec2() * r.size());
                    if part.intersects(cx.view) {
                        cx.painter.image(t.id(), part, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), fade(Color32::WHITE));
                    }
                }
            }
            other => {
                cx.painter.rect(r, 2.0, cx.ws.well, Stroke::new(1.0_f32, cx.ws.divider), StrokeKind::Inside);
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
        Kind::Template { .. } | Kind::Path { .. } => {}
        Kind::Building { points, floors } => {
            let pts: Vec<[f64; 2]> = points.iter().map(|q| [o.x + offset[0] + q[0], o.y + offset[1] + q[1]]).collect();
            super::tactical::building(cx.painter, &cx.cam, cx.view, &pts, *floors, o.hidden);
        }
        Kind::Barrier { points, kind, thick, .. } => {
            let pts: Vec<[f64; 2]> = points.iter().map(|q| [o.x + offset[0] + q[0], o.y + offset[1] + q[1]]).collect();
            super::tactical::barrier(cx.painter, &cx.cam, cx.view, &pts, *kind, *thick, o.hidden);
        }
        Kind::Opening { kind } => super::tactical::opening(cx.painter, &cx.cam, cx.view, [o.x + offset[0], o.y + offset[1]], o.w, o.rot, *kind, o.hidden),
        Kind::Tree { bush } => super::tactical::tree(cx.painter, &cx.cam, cx.view, [o.x + offset[0], o.y + offset[1]], o.w.max(o.h) / 2.0, *bush, o.hidden),
        Kind::Area { points, surface } => {
            let pts: Vec<[f64; 2]> = points.iter().map(|q| [o.x + offset[0] + q[0], o.y + offset[1] + q[1]]).collect();
            super::tactical::area(cx.painter, &cx.cam, cx.view, &pts, *surface, o.hidden);
        }
        Kind::Link { points } => super::tactical::link(cx.painter, &cx.cam, cx.view, [o.x + offset[0] + points[0][0], o.y + offset[1] + points[0][1]], [o.x + offset[0] + points[1][0], o.y + offset[1] + points[1][1]], o.hidden),
        Kind::Measure { points } => {
            let at = |p: [f64; 2]| [o.x + offset[0] + p[0], o.y + offset[1] + p[1]];
            super::tactical::ruler(cx.painter, &cx.cam, cx.view, &[at(points[0]), at(points[1])], cx.grid, o.hidden);
        }
        Kind::Pin { label, color: c } => {
            // A marker standing on the point, and its label.
            let col = fade(if c.0[3] == 0 { cx.ws.accent } else { color(*c) });
            let tip = center;
            let head = tip - Vec2::new(0.0, 16.0);
            cx.painter.add(Shape::convex_polygon(vec![tip, head + Vec2::new(-6.0, 3.0), head + Vec2::new(6.0, 3.0)], col, Stroke::NONE));
            cx.painter.circle_filled(head, 8.0, col);
            cx.painter.circle_filled(head, 3.0, Color32::from_black_alpha(150));
            if !label.is_empty() {
                // The theme's text with a halo of its ground (no box).
                super::tactical::label(cx.painter, Pos2::new(tip.x + 10.0, head.y), egui::Align2::LEFT_CENTER, label, 12.0, fade(cx.ws.text), false);
            }
        }
        Kind::Token { label, side, domain, icon, color: c, look, image, .. } => {
            // The tactical symbol, or its picture, one square wide.
            // Its own width and height (a 2×3 car), turned as it is.
            let half = Vec2::new(cx.cam.len(o.w.abs()), cx.cam.len(o.h.abs())) / 2.0;
            let rot = o.rot as f32;
            let square = (half.x - half.y).abs() < 0.5;
            let cell = half.x.min(half.y) * 2.0 / 0.92;
            let side = super::tactical::effective_side(*side, *c);
            let frame = match look {
                TokenLook::Symbol if square => super::tactical::symbol(cx.painter, center, cell, side, *domain, *icon, label, o.hidden),
                // Longer than wide: its outline over the squares it takes,
                // the symbol in the middle.
                TokenLook::Symbol => {
                    let th = super::tactical::MapTheme::of(cx.ctx);
                    let col = th.sem(super::tactical::side_color(side)).gamma_multiply(if o.hidden { 0.45 } else { 1.0 });
                    let pts = rounded_box(half, 0.12 * half.x.min(half.y), rot).into_iter().map(|q| center + q).collect::<Vec<_>>();
                    cx.painter.add(Shape::convex_polygon(pts.clone(), col.gamma_multiply(0.12), Stroke::new((cell * 0.05).clamp(1.2, 3.0), col)));
                    let inner = super::tactical::symbol(cx.painter, center, cell * 0.8, side, *domain, *icon, "", o.hidden);
                    let all = pts.iter().fold(inner, |r, p| r.union(Rect::from_min_max(*p, *p)));
                    // Its name beyond the outline, not over it.
                    if !label.is_empty() {
                        super::tactical::name_label(cx.painter, Pos2::new(all.right() + 6.0, center.y), egui::Align2::LEFT_CENTER, label, (0.22 * cell).clamp(10.0, 14.0), col);
                    }
                    all
                }
                _ => picture_token(cx, center, half, rot, *look == TokenLook::Round, side, image.as_ref(), label, o.hidden),
            };
            if let Some(i) = info {
                if i.acting {
                    // Its turn: a light outline (not a side's colour).
                    cx.painter.rect_stroke(frame.expand(cell * 0.08), 3.0, Stroke::new(2.0_f32, cx.ws.text), StrokeKind::Outside);
                }
                token_bars(cx, frame, i);
            }
        }
    }
    if let Kind::Template { shape, points, color: c, blast, kind, label } = &o.kind {
        let kind = if blast.is_some() && *kind == chummer_core::campaign::scene::TemplateKind::Area { chummer_core::campaign::scene::TemplateKind::Blast } else { *kind };
        let base = [o.x + offset[0], o.y + offset[1]];
        let text = super::tactical::template_label(kind, label, blast.as_ref(), cx.lang);
        let t = super::tactical::TemplateDraw {
            kind,
            shape: *shape,
            a: [base[0] + points[0][0], base[1] + points[0][1]],
            b: [base[0] + points[1][0], base[1] + points[1][1]],
            color: super::tactical::template_color(kind, (c.0[3] > 0).then(|| color(*c))),
            label: &text,
            faint: o.hidden,
        };
        super::tactical::template(cx.painter, &cx.cam, cx.view, &t);
    }
    if let Kind::Path { points, color: c } = &o.kind {
        let pts: Vec<[f64; 2]> = points.iter().map(|p| [o.x + offset[0] + p[0], o.y + offset[1] + p[1]]).collect();
        let col = if c.0[3] == 0 { super::tactical::rgb(chummer_map::style::AMBER) } else { color(*c) };
        super::tactical::waypoints(cx.painter, &cx.cam, cx.view, &pts, fade(col));
    }
    if o.hidden {
        hidden_mark(cx, o, r, center);
    }
}

/// A rectangle `half` wide and high each way from its middle, corners
/// rounded by `r`, turned by `rot`: its outline (relative to the middle).
fn rounded_box(half: Vec2, r: f32, rot: f32) -> Vec<Vec2> {
    let (s, c) = rot.sin_cos();
    let mut v = Vec::new();
    for (sx, sy, a0) in [(1.0_f32, 1.0_f32, 0.0_f32), (-1.0, 1.0, 90.0), (-1.0, -1.0, 180.0), (1.0, -1.0, 270.0)] {
        for j in 0..=4 {
            let a = (a0 + j as f32 * 22.5).to_radians();
            let q = Vec2::new(sx * (half.x - r) + r * a.cos(), sy * (half.y - r) + r * a.sin());
            v.push(Vec2::new(q.x * c - q.y * s, q.x * s + q.y * c));
        }
    }
    v
}

/// A token as its picture: cropped to fill an ellipse (`round`; a circle
/// when square) or a rounded box, `half` wide and high each way from `c`
/// and turned by `rot` (the picture turns with it), ringed in its side's
/// colour; its initials until the picture is there. Returns the rectangle
/// it covers.
#[allow(clippy::too_many_arguments)]
pub fn picture_token(cx: &mut Cx<'_>, c: Pos2, half: Vec2, rot: f32, round: bool, side: Side, image: Option<&chummer_core::blob::BlobRef>, label: &str, faint: bool) -> Rect {
    let th = super::tactical::MapTheme::of(cx.ctx);
    let k = if faint { 0.45 } else { 1.0 };
    let col = th.sem(super::tactical::side_color(side)).gamma_multiply(k);
    let size = half.x.min(half.y) * 2.0;
    let (hx, hy) = (half.x.max(0.5), half.y.max(0.5));
    let (rs, rc) = rot.sin_cos();
    let turn = |q: Vec2| Vec2::new(q.x * rc - q.y * rs, q.x * rs + q.y * rc);
    // The outline, in token space (-1..1 each way): an ellipse, or a box
    // with slightly rounded corners.
    let n = 48;
    let shape: Vec<[f32; 2]> = if round {
        (0..n).map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [a.cos(), a.sin()]
        }).collect()
    } else {
        rounded_box(Vec2::new(hx, hy), 0.16 * hx.min(hy), 0.0).into_iter().map(|q| [q.x / hx, q.y / hy]).collect()
    };
    let at = |q: [f32; 2]| c + turn(Vec2::new(q[0] * hx, q[1] * hy));
    let screen: Vec<Pos2> = shape.iter().map(|q| at(*q)).collect();
    let rect = screen.iter().fold(Rect::from_center_size(c, Vec2::ZERO), |r, p| r.union(Rect::from_min_max(*p, *p)));
    cx.painter.add(Shape::convex_polygon(screen.clone(), th.ground, Stroke::NONE));
    let shown = image.map(|i| (cx.images.get(cx.ctx, i), i.width.max(1) as f32, i.height.max(1) as f32));
    match shown {
        Some((Shown::Ready(tiles), w, h)) => {
            // Cover: the middle of the picture, as wide for its height as
            // the token.
            let (want, have) = (hx / hy, w / h);
            let (hu, hv) = if have > want { (0.5 * want / have, 0.5) } else { (0.5, 0.5 * have / want) };
            let uv_of = |q: [f32; 2]| [0.5 + q[0] * hu, 0.5 + q[1] * hv];
            let poly: Vec<[f32; 2]> = shape.iter().map(|q| uv_of(*q)).collect();
            let tint = Color32::WHITE.gamma_multiply(k);
            for (t, part) in &tiles.0 {
                // The outline cut to this tile, as a fan.
                let cut = clip_to(&poly, [part.min.x, part.min.y, part.max.x, part.max.y]);
                if cut.len() < 3 {
                    continue;
                }
                let mut mesh = egui::Mesh::with_texture(t.id());
                for q in &cut {
                    let tok = [(q[0] - 0.5) / hu, (q[1] - 0.5) / hv];
                    let local = Pos2::new((q[0] - part.min.x) / part.width().max(1e-6), (q[1] - part.min.y) / part.height().max(1e-6));
                    mesh.vertices.push(egui::epaint::Vertex { pos: at(tok), uv: local, color: tint });
                }
                for i in 1..cut.len() as u32 - 1 {
                    mesh.add_triangle(0, i, i + 1);
                }
                cx.painter.add(Shape::mesh(mesh));
            }
        }
        _ => {
            cx.painter.add(Shape::convex_polygon(screen.clone(), col.gamma_multiply(0.18), Stroke::NONE));
            let initials: String = label.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            if !initials.is_empty() && size >= 12.0 {
                cx.painter.text(c, egui::Align2::CENTER_CENTER, initials, FontId::proportional((size * 0.36).max(6.0)), col);
            }
        }
    }
    let mut ring = screen;
    ring.push(ring[0]);
    cx.painter.add(Shape::line(ring, Stroke::new((size * 0.06).clamp(1.5, 3.5), col)));
    if !label.is_empty() && size >= 10.0 {
        super::tactical::name_label(cx.painter, Pos2::new(rect.right() + 6.0, c.y), egui::Align2::LEFT_CENTER, label, (0.22 * size).clamp(10.0, 14.0), col);
    }
    rect
}

/// A convex polygon cut to a rectangle (min x, min y, max x, max y).
fn clip_to(poly: &[[f32; 2]], r: [f32; 4]) -> Vec<[f32; 2]> {
    let mut out = poly.to_vec();
    // Each edge: (axis, bound, keep below).
    for (axis, bound, below) in [(0, r[0], false), (0, r[2], true), (1, r[1], false), (1, r[3], true)] {
        let inside = |p: &[f32; 2]| if below { p[axis] <= bound } else { p[axis] >= bound };
        let input = std::mem::take(&mut out);
        for i in 0..input.len() {
            let (a, b) = (input[i], input[(i + 1) % input.len()]);
            let (ia, ib) = (inside(&a), inside(&b));
            if ia {
                out.push(a);
            }
            if ia != ib {
                let t = (bound - a[axis]) / (b[axis] - a[axis]);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

/// What marks an object the players do not see (only the GM is sent
/// it): a dashed outline and a badge with a crossed-out eye.
fn hidden_mark(cx: &Cx<'_>, o: &Object, r: Rect, center: Pos2) {
    // Light, not a side's colour.
    let col = cx.ws.text;
    let dash = |a: Pos2, b: Pos2| cx.painter.add(Shape::dashed_line(&[a, b], Stroke::new(1.5_f32, col), 5.0, 4.0));
    let badge_at = match &o.kind {
        Kind::Token { .. } => {
            // A dashed ring round the token; the badge on its upper right.
            let rad = r.width().min(r.height()) / 2.0 + 3.0;
            let n = ((rad * std::f32::consts::TAU) / 9.0).clamp(12.0, 120.0) as usize;
            let pts: Vec<Pos2> = (0..=n).map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                center + Vec2::angled(a) * rad
            }).collect();
            cx.painter.add(Shape::dashed_line(&pts, Stroke::new(1.5_f32, col), 5.0, 4.0));
            center + Vec2::angled(-std::f32::consts::FRAC_PI_4) * rad
        }
        // A pin: beside its marker's head.
        Kind::Pin { .. } => center + Vec2::new(12.0, -26.0),
        Kind::Measure { points } => cx.cam.to_screen(cx.view, [o.x + points[1][0], o.y + points[1][1]]) + Vec2::new(-12.0, 12.0),
        _ => {
            let b = r.expand(3.0);
            for (a, c) in [(b.left_top(), b.right_top()), (b.right_top(), b.right_bottom()), (b.right_bottom(), b.left_bottom()), (b.left_bottom(), b.left_top())] {
                dash(a, c);
            }
            b.right_top()
        }
    };
    cx.painter.circle_filled(badge_at, 10.0, Color32::from_black_alpha(210));
    cx.painter.circle_stroke(badge_at, 10.0, Stroke::new(1.5_f32, col));
    icons::paint(cx.painter, Rect::from_center_size(badge_at, Vec2::splat(20.0)), icons::EYE_SLASH, 12.0, Color32::WHITE);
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

/// The battle grid: a dot on each square's corner, every fifth (the 10 m
/// blocks) a little stronger. Quiet: the small dots fade in only once
/// squares are big enough on screen to tell apart (zoomed out, only the
/// blocks' dots show). Each dot has a faint dark ring, so it still shows
/// on light ground and map pictures.
pub fn grid_lines(p: &Painter, cam: &Camera, view: Rect, size: f64, origin: [f64; 2], color: Color32) {
    let cell = cam.len(size);
    if cell * 5.0 < 12.0 {
        return;
    }
    // The small dots: none under 16 points a square, full from 40.
    let small = ((cell - 16.0) / 24.0).clamp(0.0, 1.0);
    let step = if small <= 0.0 { 5 } else { 1 };
    let v = cam.visible(view);
    let x0 = ((v[0] - origin[0]) / size).floor() as i64;
    let x1 = ((v[2] - origin[0]) / size).ceil() as i64;
    let y0 = ((v[1] - origin[1]) / size).floor() as i64;
    let y1 = ((v[3] - origin[1]) / size).ceil() as i64;
    if ((x1 - x0) / step) * ((y1 - y0) / step) > 60_000 {
        return;
    }
    let core = super::tactical::mix(color, Color32::WHITE, 0.35);
    for gx in (x0..=x1).filter(|g| g.rem_euclid(step) == 0) {
        let x = cam.to_screen(view, [origin[0] + gx as f64 * size, 0.0]).x;
        for gy in (y0..=y1).filter(|g| g.rem_euclid(step) == 0) {
            let y = cam.to_screen(view, [0.0, origin[1] + gy as f64 * size]).y;
            let big = gx.rem_euclid(5) == 0 && gy.rem_euclid(5) == 0;
            let (r, a) = if big { (1.4, 0.55) } else { (1.0, 0.35 * small) };
            if a <= 0.02 {
                continue;
            }
            let at = Pos2::new(x, y);
            p.circle_filled(at, r + 0.8, Color32::from_black_alpha((a * 120.0) as u8));
            p.circle_filled(at, r, core.gamma_multiply(a));
        }
    }
}

/// Condition bars over a token's frame, and its initiative score.
fn token_bars(cx: &Cx<'_>, frame: Rect, i: &TokenInfo) {
    if frame.width() < 14.0 {
        return;
    }
    let w = frame.width();
    let h = (frame.height() * 0.1).clamp(2.5, 5.0);
    let mut y = frame.top() - h * 2.0 - 5.0;
    for ((filled, boxes), col) in [(i.physical, cx.ws.physical), (i.stun, cx.ws.stun)] {
        if boxes <= 0 {
            continue;
        }
        let r = Rect::from_min_size(Pos2::new(frame.left(), y), Vec2::new(w, h));
        cx.painter.rect_filled(r.expand(1.0), 1.0, cx.ws.ground);
        let left = 1.0 - (filled.clamp(0, boxes) as f32 / boxes as f32);
        cx.painter.rect_filled(Rect::from_min_size(r.min, Vec2::new(w * left, h)), 0.0, col);
        y += h + 2.0;
    }
    if let Some(n) = i.initiative {
        let at = frame.right_bottom() + Vec2::new(-2.0, 2.0);
        let text = cx.ws.text;
        cx.painter.circle_filled(at, 9.0, cx.ws.ground);
        cx.painter.circle_stroke(at, 9.0, Stroke::new(if i.acting { 2.0_f32 } else { 1.0 }, text));
        cx.painter.text(at, egui::Align2::CENTER_CENTER, n.to_string(), FontId::monospace(10.0), text);
    }
}

/// Where a label of `size` goes so it stays inside `view` (by `margin`).
pub fn keep_in(view: Rect, at: Pos2, size: Vec2, margin: f32) -> Pos2 {
    let max = view.max - size - Vec2::splat(margin);
    let min = view.min + Vec2::splat(margin);
    Pos2::new(at.x.min(max.x).max(min.x), at.y.min(max.y).max(min.y))
}

/// The fog over a scene, as a texture of one pixel per grid square.
pub struct FogTexture {
    key: u64,
    tex: egui::TextureHandle,
    /// The square at the texture's top left, and its size in squares.
    origin: [i32; 2],
    size: [usize; 2],
}

fn fog_key(scene: &Scene, extent: [i32; 4], gm: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    scene.id.hash(&mut h);
    extent.hash(&mut h);
    gm.hash(&mut h);
    scene.fog.revealed.len().hash(&mut h);
    for c in scene.fog.revealed.iter().take(4096) {
        c.hash(&mut h);
    }
    scene.fog.revealed.iter().rev().take(64).for_each(|c| c.hash(&mut h));
    ((scene.grid.size * 1000.0) as i64).hash(&mut h);
    h.finish()
}

/// Darken what the players do not see: fully for players, lightly for the
/// GM (who sees through it).
pub fn fog(cx: &Cx<'_>, cache: &mut Option<FogTexture>, scene: &Scene, gm: bool) {
    if !scene.fog.enabled {
        return;
    }
    let dark = if gm { Color32::from_black_alpha(110) } else { Color32::from_rgb(8, 9, 12) };
    // Squares big enough to see: dark runs, row by row (exact, and few).
    let s = scene.grid.size.max(1.0e-6);
    if cx.cam.len(s) >= 4.0 {
        let v = cx.cam.visible(cx.view);
        let a = scene.cell_at([v[0], v[1]]);
        let z = scene.cell_at([v[2], v[3]]);
        let (o0, o1) = (scene.grid.origin[0], scene.grid.origin[1]);
        for y in a[1]..=z[1] {
            let mut x = a[0];
            while x <= z[0] {
                if scene.fog.revealed.contains(&[x, y]) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x <= z[0] && !scene.fog.revealed.contains(&[x, y]) {
                    x += 1;
                }
                let r = cx.cam.rect_to_screen(cx.view, [o0 + start as f64 * s, o1 + y as f64 * s, o0 + x as f64 * s, o1 + (y + 1) as f64 * s]);
                cx.painter.rect_filled(r.intersect(cx.view), 0.0, dark);
            }
        }
        return;
    }
    // The squares the texture covers: the scene's objects and what is revealed, padded.
    let mut b = super::bounds(scene.objects.iter()).unwrap_or([0.0, 0.0, 30.0, 30.0]);
    if let (Some(first), Some(last)) = (scene.fog.revealed.iter().map(|c| c[0]).min(), scene.fog.revealed.iter().map(|c| c[0]).max()) {
        let ys: Vec<i32> = scene.fog.revealed.iter().map(|c| c[1]).collect();
        let s = scene.grid.size;
        let (o0, o1) = (scene.grid.origin[0], scene.grid.origin[1]);
        b = [b[0].min(o0 + first as f64 * s), b[1].min(o1 + *ys.iter().min().unwrap_or(&0) as f64 * s), b[2].max(o0 + (last + 1) as f64 * s), b[3].max(o1 + (*ys.iter().max().unwrap_or(&0) + 1) as f64 * s)];
    }
    let a = scene.cell_at([b[0], b[1]]);
    let z = scene.cell_at([b[2], b[3]]);
    let (a, z) = ([a[0] - 2, a[1] - 2], [z[0] + 2, z[1] + 2]);
    let size = [((z[0] - a[0] + 1).clamp(1, 4096)) as usize, ((z[1] - a[1] + 1).clamp(1, 4096)) as usize];
    let key = fog_key(scene, [a[0], a[1], z[0], z[1]], gm);
    if cache.as_ref().is_none_or(|f| f.key != key) {
        let mut img = egui::ColorImage::new(size, vec![dark; size[0] * size[1]]);
        for c in &scene.fog.revealed {
            let (x, y) = (c[0] - a[0], c[1] - a[1]);
            if x >= 0 && y >= 0 && (x as usize) < size[0] && (y as usize) < size[1] {
                img.pixels[y as usize * size[0] + x as usize] = Color32::TRANSPARENT;
            }
        }
        let opts = egui::TextureOptions { magnification: egui::TextureFilter::Nearest, minification: egui::TextureFilter::Nearest, wrap_mode: egui::TextureWrapMode::ClampToEdge, mipmap_mode: None };
        let tex = cx.ctx.load_texture("scene-fog", img, opts);
        *cache = Some(FogTexture { key, tex, origin: a, size });
    }
    let f = cache.as_ref().expect("made");
    let s = scene.grid.size;
    let (o0, o1) = (scene.grid.origin[0], scene.grid.origin[1]);
    let tr = cx.cam.rect_to_screen(cx.view, [o0 + f.origin[0] as f64 * s, o1 + f.origin[1] as f64 * s, o0 + (f.origin[0] as f64 + f.size[0] as f64) * s, o1 + (f.origin[1] as f64 + f.size[1] as f64) * s]);
    cx.painter.image(f.tex.id(), tr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    // Outside the texture: dark all round.
    let v = cx.view;
    for r in [Rect::from_min_max(v.min, Pos2::new(v.max.x, tr.top())), Rect::from_min_max(Pos2::new(v.min.x, tr.bottom()), v.max), Rect::from_min_max(Pos2::new(v.min.x, tr.top()), Pos2::new(tr.left(), tr.bottom())), Rect::from_min_max(Pos2::new(tr.right(), tr.top()), Pos2::new(v.max.x, tr.bottom()))] {
        let r = r.intersect(v);
        if r.is_positive() {
            cx.painter.rect_filled(r, 0.0, dark);
        }
    }
}

