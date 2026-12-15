//! Painting a scene's objects in screen space: text stays sharp at every
//! zoom, and outlines stay one pixel wide.

use std::sync::Arc;

use chummer_core::campaign::scene::{Kind, Object, Rgba, Scene, ShapeKind, TemplateShape};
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
}

/// The colour templates take when none is set.
pub const TEMPLATE: Color32 = Color32::from_rgb(240, 140, 60);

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
        Kind::Measure { points } => {
            let at = |p: [f64; 2]| [o.x + offset[0] + p[0], o.y + offset[1] + p[1]];
            measure(cx.painter, &cx.cam, cx.view, cx.grid, at(points[0]), at(points[1]), o.hidden);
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
                let g = galley(cx.painter, label, 12.0, Color32::WHITE, 220.0);
                let at = Pos2::new(tip.x + 10.0, head.y - g.size().y / 2.0);
                cx.painter.rect_filled(Rect::from_min_size(at, g.size()).expand(3.0), 3.0, Color32::from_black_alpha(170));
                cx.painter.galley(at, g, Color32::WHITE);
            }
        }
        Kind::Token { label, color: c, image, .. } => {
            let rad = r.width().min(r.height()) / 2.0;
            let ring = (rad * 0.12).clamp(1.5, 4.0);
            cx.painter.circle_filled(center, rad, fade(color(*c)));
            let mut drew = false;
            if let Some(img) = image {
                if let Shown::Ready(tiles) = cx.images.get(cx.ctx, img) {
                    if let [(t, _)] = &tiles.0[..] {
                        circle_image(cx.painter, t.id(), center, rad - ring, fade(Color32::WHITE));
                        drew = true;
                    }
                }
            }
            if !drew && rad > 8.0 {
                let initials: String = label.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
                cx.painter.text(center, egui::Align2::CENTER_CENTER, initials, FontId::proportional((rad * 0.8).min(40.0)), Color32::WHITE);
            }
            let ring_color = if info.is_some_and(|i| i.acting) { cx.ws.success } else { Color32::from_black_alpha(140) };
            cx.painter.circle_stroke(center, rad, Stroke::new(if info.is_some_and(|i| i.acting) { ring * 1.8 } else { ring }, fade(ring_color)));
            if let Some(i) = info {
                token_bars(cx, center, rad, i);
            }
            if rad > 6.0 && !label.is_empty() {
                let g = galley(cx.painter, label, 12.0, cx.ws.text, 200.0);
                let at = Pos2::new(center.x - g.size().x / 2.0, center.y + rad + 3.0);
                cx.painter.rect_filled(Rect::from_min_size(at, g.size()).expand(2.0), 3.0, cx.ws.chrome.gamma_multiply(0.85));
                cx.painter.galley(at, g, cx.ws.text);
            }
        }
    }
    if let Kind::Template { shape, points, color: c, blast } = &o.kind {
        let col = if c.0[3] == 0 { TEMPLATE } else { color(*c) };
        match blast {
            Some(b) => blast_rings(cx, [o.x + offset[0] + points[0][0], o.y + offset[1] + points[0][1]], b, col),
            None => template(cx, [o.x + offset[0], o.y + offset[1]], *shape, points, col),
        }
    }
    if let Kind::Path { points, color: c } = &o.kind {
        route(cx, [o.x + offset[0], o.y + offset[1]], points, if c.0[3] == 0 { cx.ws.accent } else { color(*c) });
    }
    if o.hidden {
        hidden_mark(cx, o, r, center);
    }
}

/// What marks an object the players do not see (only the GM is sent
/// it): a dashed outline and a badge with a crossed-out eye.
fn hidden_mark(cx: &Cx<'_>, o: &Object, r: Rect, center: Pos2) {
    let col = cx.ws.warning;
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

/// Condition bars over a token, and its initiative score.
fn token_bars(cx: &Cx<'_>, center: Pos2, rad: f32, i: &TokenInfo) {
    if rad < 7.0 {
        return;
    }
    let w = (rad * 1.8).max(18.0);
    let h = (rad * 0.16).clamp(2.5, 5.0);
    let mut y = center.y - rad - h * 2.0 - 4.0;
    for ((filled, boxes), col) in [(i.physical, cx.ws.physical), (i.stun, cx.ws.stun)] {
        if boxes <= 0 {
            continue;
        }
        let r = Rect::from_min_size(Pos2::new(center.x - w / 2.0, y), Vec2::new(w, h));
        cx.painter.rect_filled(r.expand(1.0), 2.0, Color32::from_black_alpha(160));
        let left = 1.0 - (filled.clamp(0, boxes) as f32 / boxes as f32);
        cx.painter.rect_filled(Rect::from_min_size(r.min, Vec2::new(w * left, h)), 1.0, col);
        y += h + 2.0;
    }
    if let Some(n) = i.initiative {
        let at = center + Vec2::new(rad * 0.75, rad * 0.75);
        let col = if i.acting { cx.ws.success } else { cx.ws.chrome };
        cx.painter.circle_filled(at, 9.0, col);
        cx.painter.text(at, egui::Align2::CENTER_CENTER, n.to_string(), FontId::monospace(10.0), if i.acting { Color32::BLACK } else { cx.ws.text });
    }
}

/// An area of effect, with its size in metres.
pub fn template(cx: &Cx<'_>, c: [f64; 2], shape: TemplateShape, points: &[[f64; 2]; 2], col: Color32) {
    let a = [c[0] + points[0][0], c[1] + points[0][1]];
    let b = [c[0] + points[1][0], c[1] + points[1][1]];
    let (sa, sb) = (cx.cam.to_screen(cx.view, a), cx.cam.to_screen(cx.view, b));
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let fill = col.gamma_multiply(0.2);
    let st = Stroke::new(2.0_f32, col);
    let label = match shape {
        TemplateShape::Circle => {
            let r = cx.cam.len(len);
            cx.painter.circle_filled(sa, r, fill);
            cx.painter.circle_stroke(sa, r, st);
            cx.painter.line_segment([sa, sb], Stroke::new(1.0_f32, col.gamma_multiply(0.7)));
            format!("r {}", metres(len))
        }
        TemplateShape::Cone { angle } => {
            let dir = (b[1] - a[1]).atan2(b[0] - a[0]);
            let half = angle.to_radians() / 2.0;
            let n = 24;
            let mut pts = vec![sa];
            for k in 0..=n {
                let t = dir - half + (2.0 * half) * k as f64 / n as f64;
                pts.push(cx.cam.to_screen(cx.view, [a[0] + len * t.cos(), a[1] + len * t.sin()]));
            }
            cx.painter.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
            pts.push(sa);
            cx.painter.add(Shape::line(pts, st));
            format!("{} · {}°", metres(len), angle.round())
        }
        TemplateShape::Line { width } => {
            let d = (sb - sa).normalized();
            let n = Vec2::new(-d.y, d.x) * (cx.cam.len(width) / 2.0);
            let quad = vec![sa + n, sb + n, sb - n, sa - n];
            cx.painter.add(Shape::convex_polygon(quad, fill, st));
            format!("{} × {}", metres(len), metres(width))
        }
    };
    let g = galley(cx.painter, &label, 12.0, Color32::WHITE, 300.0);
    let at = keep_in(cx.view, sb + Vec2::new(8.0, -8.0 - g.size().y), g.size(), 6.0);
    cx.painter.rect_filled(Rect::from_min_size(at, g.size()).expand(3.0), 3.0, Color32::from_black_alpha(170));
    cx.painter.galley(at, g, Color32::WHITE);
}

/// Where a label of `size` goes so it stays inside `view` (by `margin`).
pub fn keep_in(view: Rect, at: Pos2, size: Vec2, margin: f32) -> Pos2 {
    let max = view.max - size - Vec2::splat(margin);
    let min = view.min + Vec2::splat(margin);
    Pos2::new(at.x.min(max.x).max(min.x), at.y.min(max.y).max(min.y))
}

/// A distance: "7.5 m" (and its squares, when it fits the grid).
pub fn metres(m: f64) -> String {
    if m >= 1000.0 {
        format!("{:.2} km", m / 1000.0)
    } else if m >= 100.0 {
        format!("{m:.0} m")
    } else {
        format!("{m:.1} m")
    }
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

/// A blast: rings where the Damage Value drops, labelled, and its reach.
pub fn blast_rings(cx: &Cx<'_>, c: [f64; 2], b: &chummer_core::campaign::scene::Blast, col: Color32) {
    let at = cx.cam.to_screen(cx.view, c);
    let reach = b.reach();
    cx.painter.circle_filled(at, cx.cam.len(reach), col.gamma_multiply(0.12));
    // A ring a metre (or more, when they would crowd) apart.
    let step = if b.radius.is_some() { reach.max(0.1) } else { ((reach / 12.0).ceil()).max(1.0) };
    let mut d = step;
    let mut n = 0;
    while d <= reach + 1e-6 && n < 40 {
        let r = cx.cam.len(d);
        let fade = 1.0 - (d / reach.max(0.1)) as f32 * 0.6;
        cx.painter.circle_stroke(at, r, Stroke::new(1.5_f32, col.gamma_multiply(fade)));
        if r > 14.0 {
            let dv = b.dv_at(d - 0.5 * step.min(1.0));
            let p = at + Vec2::new(r * 0.707, -r * 0.707);
            let g = galley(cx.painter, &format!("{dv}{}", b.kind.chars().next().unwrap_or('P')), 10.5, Color32::WHITE, 80.0);
            cx.painter.rect_filled(Rect::from_center_size(p, g.size()).expand(2.0), 3.0, Color32::from_black_alpha(160));
            cx.painter.galley(p - g.size() / 2.0, g, Color32::WHITE);
        }
        d += step;
        n += 1;
    }
    cx.painter.circle_filled(at, 4.0, col);
    let label = format!("{} · {}{} · {}", b.name, b.dv, b.kind, metres(reach));
    let g = galley(cx.painter, &label, 12.0, Color32::WHITE, 320.0);
    let p = keep_in(cx.view, at + Vec2::new(10.0, 8.0), g.size(), 6.0);
    cx.painter.rect_filled(Rect::from_min_size(p, g.size()).expand(3.0), 3.0, Color32::from_black_alpha(180));
    cx.painter.galley(p, g, Color32::WHITE);
}

/// A route: its legs, numbered waypoints, each leg's length and the total.
pub fn route(cx: &Cx<'_>, c: [f64; 2], points: &[[f64; 2]], col: Color32) {
    let pts: Vec<Pos2> = points.iter().map(|p| cx.cam.to_screen(cx.view, [c[0] + p[0], c[1] + p[1]])).collect();
    if pts.len() < 2 {
        return;
    }
    cx.painter.add(Shape::line(pts.clone(), Stroke::new(4.0_f32, Color32::from_black_alpha(120))));
    cx.painter.add(Shape::dashed_line(&pts, Stroke::new(2.5_f32, col), 10.0, 6.0));
    let mut total = 0.0;
    for (i, w) in points.windows(2).enumerate() {
        let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        total += d;
        let mid = pts[i] + (pts[i + 1] - pts[i]) / 2.0;
        if (pts[i + 1] - pts[i]).length() > 50.0 {
            let g = galley(cx.painter, &metres(d), 10.5, Color32::WHITE, 120.0);
            cx.painter.rect_filled(Rect::from_center_size(mid, g.size()).expand(2.0), 3.0, Color32::from_black_alpha(150));
            cx.painter.galley(mid - g.size() / 2.0, g, Color32::WHITE);
        }
    }
    arrow_head(cx.painter, pts[pts.len() - 2], pts[pts.len() - 1], 2.5, col);
    for (n, p) in pts.iter().enumerate() {
        cx.painter.circle_filled(*p, 8.0, col);
        cx.painter.text(*p, egui::Align2::CENTER_CENTER, (n + 1).to_string(), FontId::monospace(9.5), Color32::BLACK);
    }
    let last = *pts.last().expect("two or more");
    let g = galley(cx.painter, &format!("{} total", metres(total)), 11.5, Color32::WHITE, 200.0);
    let p = keep_in(cx.view, last + Vec2::new(12.0, 6.0), g.size(), 6.0);
    cx.painter.rect_filled(Rect::from_min_size(p, g.size()).expand(3.0), 3.0, Color32::from_black_alpha(180));
    cx.painter.galley(p, g, Color32::WHITE);
}

/// Range rings around a token: each band's reach and its dice modifier.
pub fn range_rings(cx: &Cx<'_>, c: [f64; 2], name: &str, bands: &[f64; 4]) {
    let at = cx.cam.to_screen(cx.view, c);
    let names = [("Short", "0"), ("Medium", "-1"), ("Long", "-3"), ("Extreme", "-6")];
    let cols = [Color32::from_rgb(110, 210, 130), Color32::from_rgb(230, 210, 90), Color32::from_rgb(240, 150, 70), Color32::from_rgb(230, 80, 80)];
    for (i, m) in bands.iter().enumerate().rev() {
        if *m <= 0.0 {
            continue;
        }
        let r = cx.cam.len(*m);
        cx.painter.circle_stroke(at, r, Stroke::new(2.0_f32, cols[i].gamma_multiply(0.85)));
        if r > 18.0 {
            let p = at + Vec2::new(0.0, -r);
            let g = galley(cx.painter, &format!("{} {} · {}", names[i].0, names[i].1, metres(*m)), 10.5, Color32::WHITE, 220.0);
            cx.painter.rect_filled(Rect::from_center_size(p, g.size()).expand(2.0), 3.0, Color32::from_black_alpha(170));
            cx.painter.galley(p - g.size() / 2.0, g, Color32::WHITE);
        }
    }
    let g = galley(cx.painter, name, 11.5, Color32::WHITE, 260.0);
    let p = keep_in(cx.view, at + Vec2::new(-g.size().x / 2.0, 28.0), g.size(), 6.0);
    cx.painter.rect_filled(Rect::from_min_size(p, g.size()).expand(3.0), 3.0, Color32::from_black_alpha(170));
    cx.painter.galley(p, g, Color32::WHITE);
}

/// A measurement: the line, its length in metres and, on a battle map
/// (`grid` its square), in squares. `faint`: one hidden from the players.
pub fn measure(p: &Painter, cam: &Camera, view: Rect, grid: Option<f64>, a: [f64; 2], b: [f64; 2], faint: bool) {
    let (sa, sb) = (cam.to_screen(view, a), cam.to_screen(view, b));
    let k = if faint { 0.45 } else { 1.0 };
    let col = Color32::from_rgb(255, 220, 90).gamma_multiply(k);
    p.line_segment([sa, sb], Stroke::new(2.5_f32, Color32::from_black_alpha(160).gamma_multiply(k)));
    p.line_segment([sa, sb], Stroke::new(1.5_f32, col));
    p.circle_filled(sa, 3.5, col);
    p.circle_filled(sb, 3.5, col);
    let d = (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut text = metres(d);
    if let Some(s) = grid.filter(|s| *s > 0.0) {
        // Squares the way the table counts them: the longer side.
        let n = ((b[0] - a[0]).abs() / s).round().max(((b[1] - a[1]).abs() / s).round());
        text = format!("{text} · {n} sq");
    }
    let g = galley(p, &text, 13.0, Color32::WHITE, 300.0);
    let at = keep_in(view, sb + Vec2::new(10.0, -g.size().y - 6.0), g.size(), 6.0);
    p.rect_filled(Rect::from_min_size(at, g.size()).expand(4.0), 4.0, Color32::from_black_alpha(190).gamma_multiply(k));
    p.galley(at, g, Color32::WHITE.gamma_multiply(k));
}
