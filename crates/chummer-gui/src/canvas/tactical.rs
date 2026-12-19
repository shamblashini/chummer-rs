//! The battle map's tactical primitives, in the map style (flat, the
//! colour on the edges, no glow): token symbols (the side is the colour,
//! the domain the frame, the icon what it is), area templates (one shape,
//! a radius ruler and a label; stripes when it hurts), rulers and routes.
//! Sizes are metres, so they fit any grid; text keeps a readable size.

use chummer_core::campaign::scene::{Domain, Icon, Side, TemplateKind, TemplateShape};
use chummer_map::style::{self as st, Rgb};
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::camera::Camera;

pub fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The map in the app's theme: its ground, text and accent; the style's
/// meaningful colours (sides, explosives, trams...) made readable on it.
#[derive(Debug, Clone, Copy)]
pub struct MapTheme {
    pub ground: Color32,
    pub text: Color32,
    pub accent: Color32,
    pub light: bool,
}

/// Mix `a` towards `b` by `t` (sRGB, keeping `b`'s alpha when `t` is 1).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

impl MapTheme {
    pub fn of(ctx: &egui::Context) -> MapTheme {
        MapTheme::from_ws(&crate::theme::current(ctx).ws)
    }

    pub fn from_ws(ws: &crate::theme::WsPalette) -> MapTheme {
        let g = ws.ground;
        let light = (g.r() as u32 + g.g() as u32 + g.b() as u32) > 3 * 128;
        MapTheme { ground: ws.ground, text: ws.text, accent: ws.accent, light }
    }

    /// A meaningful colour, readable on the ground (darker on light themes).
    pub fn sem(&self, c: Color32) -> Color32 {
        if self.light {
            let d = mix(c, Color32::from_rgba_unmultiplied(0, 0, 0, c.a()), 0.38);
            Color32::from_rgba_unmultiplied(d.r(), d.g(), d.b(), c.a())
        } else {
            c
        }
    }

    /// A faint fill of `hue` over the ground.
    pub fn tint(&self, hue: Color32, t: f32) -> Color32 {
        mix(self.ground, hue, t)
    }
}

/// A token's side: its own, or (tokens saved before sides, all "unknown")
/// the one its old colour stood for.
pub fn effective_side(side: Side, color: chummer_core::campaign::scene::Rgba) -> Side {
    if side != Side::Unknown {
        return side;
    }
    match color.0 {
        [70, 130, 230, _] => Side::Friend,
        [210, 60, 60, _] | [150, 90, 210, _] => Side::Hostile,
        [220, 170, 60, _] => Side::Neutral,
        _ => Side::Unknown,
    }
}

/// A side's colour (the style's; drawn through [`MapTheme::sem`]).
pub fn side_color(s: Side) -> Color32 {
    rgb(match s {
        Side::Friend => st::CYAN,
        Side::Hostile => st::RED,
        Side::Neutral => st::GREEN,
        Side::Unknown => st::GOLD,
    })
}

/// Text with a halo of the map's background, so it reads on any fill.
pub fn label(p: &Painter, at: Pos2, align: egui::Align2, text: &str, size: f32, color: Color32, bold: bool) -> Rect {
    let font = FontId::monospace(size);
    let g = MapTheme::of(p.ctx()).ground;
    let bg = Color32::from_rgba_unmultiplied(g.r(), g.g(), g.b(), color.a());
    let r = p.text(at, align, text, font.clone(), Color32::TRANSPARENT);
    for d in [Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0)] {
        p.text(at + d, align, text, font.clone(), bg);
    }
    // (No fake bold: doubled strokes fill small letters in.)
    let _ = bold;
    p.text(at, align, text, font, color);
    r
}

/// A token's name: bold, on a pill of the ground colour, readable over a
/// map picture and in the light theme. A name that would cover one drawn
/// before it this frame is left out, unless the pointer is near it (a
/// hover still shows every name).
pub fn name_label(p: &Painter, at: Pos2, align: egui::Align2, text: &str, size: f32, color: Color32) {
    let ctx = p.ctx();
    let g = MapTheme::of(ctx).ground;
    let galley = p.layout_no_wrap(text.to_owned(), crate::workspace::widgets::bold(size), color);
    let rect = align.anchor_size(at, galley.size());
    let pill = rect.expand2(Vec2::new(4.0, 1.0));
    let id = egui::Id::new("map name labels");
    let pass = ctx.cumulative_pass_nr();
    let near = ctx.pointer_hover_pos().is_some_and(|q| pill.expand(24.0).contains(q));
    let free = ctx.data_mut(|d| {
        let (at_pass, drawn) = d.get_temp_mut_or_default::<(u64, Vec<Rect>)>(id);
        if *at_pass != pass {
            *at_pass = pass;
            drawn.clear();
        }
        let free = !drawn.iter().any(|r| r.intersects(pill));
        if free || near {
            drawn.push(pill);
        }
        free
    });
    if !free && !near {
        return;
    }
    let a = f32::from(color.a()) / 255.0;
    p.rect_filled(pill, egui::CornerRadius::same(4), Color32::from_rgba_unmultiplied(g.r(), g.g(), g.b(), (215.0 * a) as u8));
    p.galley(rect.min, galley, color);
}

/// A stroke `m` metres wide, at least `min` points.
fn width(cam: &Camera, m: f64, min: f32) -> f32 {
    cam.len(m).max(min)
}

/// Text `m` metres tall, kept between 9 and 15 points.
fn text_px(cam: &Camera, m: f64) -> f32 {
    cam.len(m).clamp(9.0, 15.0)
}

// ---------------------------------------------------------------- symbols

/// The frame of a symbol in its unit box (about 1 × 1, centred): closed
/// for ground, astral and matrix, open at the bottom for air.
fn frame(domain: Domain) -> (Vec<[f32; 2]>, bool) {
    match domain {
        Domain::Air => (vec![[-0.48, 0.3], [-0.48, -0.14], [-0.26, -0.4], [0.26, -0.4], [0.48, -0.14], [0.48, 0.3]], false),
        _ => (vec![[-0.37, -0.32], [0.37, -0.32], [0.48, -0.21], [0.48, 0.21], [0.37, 0.32], [-0.37, 0.32], [-0.48, 0.21], [-0.48, -0.21]], true),
    }
}

/// A token's symbol centred at `c`, one grid square (`cell` points) wide.
/// Returns the frame's screen rectangle.
#[allow(clippy::too_many_arguments)]
pub fn symbol(p: &Painter, c: Pos2, cell: f32, side: Side, domain: Domain, icon: Icon, label_text: &str, faint: bool) -> Rect {
    let th = MapTheme::of(p.ctx());
    let k = if faint { 0.45 } else { 1.0 };
    let col = th.sem(side_color(side)).gamma_multiply(k);
    let at = |q: [f32; 2]| c + Vec2::new(q[0], q[1]) * cell;
    let sw = (0.06 * cell).max(1.3);
    let (pts, closed) = frame(domain);
    let screen: Vec<Pos2> = pts.iter().map(|q| at(*q)).collect();
    // The fill: the side's colour, faint.
    let fill = col.gamma_multiply(if closed { 0.16 } else { 0.12 });
    p.add(Shape::convex_polygon(screen.clone(), th.ground.gamma_multiply(k), Stroke::NONE));
    p.add(Shape::convex_polygon(screen.clone(), fill, Stroke::NONE));
    let mut outline = screen.clone();
    if closed {
        outline.push(screen[0]);
    }
    let stroke = Stroke::new(sw, col);
    match domain {
        Domain::Astral => p.extend(Shape::dashed_line(&outline, stroke, 0.12 * cell, 0.08 * cell)),
        Domain::Matrix => p.extend(Shape::dashed_line(&outline, stroke, (0.03 * cell).max(1.5), 0.07 * cell)),
        _ => {
            p.add(Shape::line(outline, stroke));
        }
    }
    let line = |a: [f32; 2], b: [f32; 2]| p.line_segment([at(a), at(b)], stroke);
    let poly = |q: &[[f32; 2]], close: bool| {
        let mut v: Vec<Pos2> = q.iter().map(|x| at(*x)).collect();
        if close {
            v.push(v[0]);
        }
        p.add(Shape::line(v, stroke));
    };
    let ring = |x: f32, y: f32, r: f32| p.circle_stroke(at([x, y]), r * cell, stroke);
    match icon {
        Icon::Contact => {}
        Icon::Armed => {
            if domain == Domain::Air {
                line([-0.4, -0.2], [0.4, 0.28]);
                line([0.4, -0.2], [-0.4, 0.28]);
            } else {
                line([-0.42, -0.28], [0.42, 0.28]);
                line([0.42, -0.28], [-0.42, 0.28]);
            }
        }
        Icon::Security => {
            // A helmet with a visor slit.
            let mut dome = vec![[-0.2, 0.16], [-0.2, 0.0]];
            for i in 0..=8 {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 8.0);
                dome.push([0.2 * a.cos(), -0.21 * a.sin().abs() + 0.0]);
            }
            dome.push([0.2, 0.16]);
            poly(&dome, true);
            poly(&[[-0.2, -0.01], [0.2, -0.01], [0.2, 0.06], [-0.2, 0.06]], true);
        }
        Icon::Awakened => poly(&[[0.0, -0.22], [0.04, -0.04], [0.22, 0.0], [0.04, 0.04], [0.0, 0.22], [-0.04, 0.04], [-0.22, 0.0], [-0.04, -0.04]], true),
        Icon::Decker => {
            poly(&[[-0.08, -0.13], [-0.21, 0.0], [-0.08, 0.13]], false);
            poly(&[[0.08, -0.13], [0.21, 0.0], [0.08, 0.13]], false);
        }
        Icon::Vehicle => {
            poly(&[[-0.24, 0.04], [-0.17, -0.1], [0.17, -0.1], [0.24, 0.04]], true);
            ring(-0.13, 0.13, 0.05);
            ring(0.13, 0.13, 0.05);
        }
        Icon::Drone => {
            line([-0.15, -0.15], [0.15, 0.15]);
            line([0.15, -0.15], [-0.15, 0.15]);
            for (x, y) in [(-0.17, -0.17), (0.17, -0.17), (-0.17, 0.17), (0.17, 0.17)] {
                ring(x, y, 0.065);
            }
        }
        Icon::Spirit => {
            let s = 1.15;
            let flame: Vec<[f32; 2]> = [[0.0, -0.24], [0.08, -0.12], [0.17, 0.0], [0.17, 0.09], [0.11, 0.18], [0.0, 0.21], [-0.11, 0.18], [-0.17, 0.09], [-0.15, -0.02], [-0.06, -0.11], [-0.03, -0.17]].iter().map(|q| [q[0] * s, q[1] * s]).collect();
            poly(&flame, true);
            ring(0.0, 0.07, 0.055);
        }
        Icon::Critter => {
            line([-0.18, -0.16], [-0.08, 0.18]);
            line([-0.04, -0.2], [0.06, 0.16]);
            line([0.1, -0.16], [0.2, 0.16]);
        }
    }
    let r = Rect::from_min_max(at([-0.48, -0.4]), at([0.48, 0.32]));
    if !label_text.is_empty() && cell >= 10.0 {
        name_label(p, at([0.58, 0.0]), egui::Align2::LEFT_CENTER, label_text, (0.22 * cell).clamp(10.0, 14.0), col);
    }
    r
}

// ---------------------------------------------------------------- rulers

/// A straight ruler from `a` (world) along `dir` (a unit vector in the
/// world) for `len` metres: a tick every metre (or more when they would
/// crowd), numbered every 1, 2, 5, 10... so numbers never collide, and
/// `end` at its end.
#[allow(clippy::too_many_arguments)]
pub fn tick_ruler(p: &Painter, cam: &Camera, view: Rect, a: [f64; 2], dir: [f64; 2], len: f64, col: Color32, end: Option<&str>) {
    let to = |m: f64| cam.to_screen(view, [a[0] + dir[0] * m, a[1] + dir[1] * m]);
    let (sa, sb) = (to(0.0), to(len));
    p.line_segment([sa, sb], Stroke::new(width(cam, 0.07, 1.2), col));
    let px_per_m = cam.len(1.0);
    let every = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0].into_iter().find(|e| px_per_m * *e as f32 >= 5.0).unwrap_or(100.0);
    let numbers = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|e| px_per_m * *e as f32 >= 26.0 && *e >= every).unwrap_or(500.0);
    let n = Vec2::new(-(dir[1] as f32), dir[0] as f32);
    let tick = Stroke::new(width(cam, 0.06, 1.0), col);
    let small = cam.len(0.2).clamp(3.0, 6.0);
    let font = text_px(cam, 0.45) - 1.0;
    let mut m = every;
    let mut count = 0;
    while m <= len + 1e-6 && count < 400 {
        let big = ((m / numbers) - (m / numbers).round()).abs() < 1e-6;
        let at = to(m);
        p.line_segment([at, at + n * if big { small * 2.0 } else { small }], tick);
        if big && m < len - numbers * 0.6 {
            label(p, at + n * (small * 2.0 + font * 0.8), egui::Align2::CENTER_CENTER, &format!("{m}"), font, col, false);
        }
        m += every;
        count += 1;
    }
    if let Some(e) = end {
        let at = sb + n * (small * 2.0 + font);
        label(p, at, egui::Align2::CENTER_CENTER, e, font + 1.0, col, true);
    }
}

/// A distance: "6 m", "18.4 m", "1.25 km".
pub fn metres(m: f64) -> String {
    if m >= 1000.0 {
        format!("{:.2} km", m / 1000.0)
    } else if (m - m.round()).abs() < 0.05 && m >= 1.0 {
        format!("{} m", m.round())
    } else {
        format!("{m:.1} m")
    }
}

/// A measured path (two or more points, world): the line, a tick every
/// metre, numbers every 5 m and the total at the end (with squares on a
/// battle map, `grid` its square).
pub fn ruler(p: &Painter, cam: &Camera, view: Rect, pts: &[[f64; 2]], grid: Option<f64>, faint: bool) {
    if pts.len() < 2 {
        return;
    }
    let k = if faint { 0.45 } else { 1.0 };
    let col = MapTheme::of(p.ctx()).text.gamma_multiply(k);
    let scr: Vec<Pos2> = pts.iter().map(|q| cam.to_screen(view, *q)).collect();
    p.add(Shape::line(scr.clone(), Stroke::new(width(cam, 0.08, 1.5), col)));
    let px_per_m = cam.len(1.0);
    let every = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0].into_iter().find(|e| px_per_m * *e as f32 >= 5.0).unwrap_or(100.0);
    let numbers = [5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|e| px_per_m * *e as f32 >= 30.0 && *e >= every).unwrap_or(1000.0);
    let tick = Stroke::new(width(cam, 0.06, 1.0), col);
    let small = cam.len(0.2).clamp(3.0, 6.0);
    let font = text_px(cam, 0.45) - 1.0;
    let (mut total, mut next) = (0.0, every);
    let mut count = 0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        if l <= 0.0 {
            continue;
        }
        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let n = Vec2::new(-(u[1] as f32), u[0] as f32);
        while next <= total + l + 1e-9 && count < 600 {
            let t = next - total;
            let at = cam.to_screen(view, [a[0] + u[0] * t, a[1] + u[1] * t]);
            let big = ((next / numbers) - (next / numbers).round()).abs() < 1e-6;
            p.line_segment([at, at + n * if big { small * 2.0 } else { small }], tick);
            if big {
                label(p, at + n * (small * 2.0 + font * 0.8), egui::Align2::CENTER_CENTER, &format!("{next}"), font, col, false);
            }
            next += every;
            count += 1;
        }
        total += l;
    }
    let last = *scr.last().expect("two or more");
    p.circle_filled(last, width(cam, 0.2, 3.0), col);
    let mut text = metres(total);
    if let (Some(s), [a, .., b]) = (grid.filter(|s| *s > 0.0), pts) {
        // Squares the way the table counts them (straight: the longer side).
        let n = if pts.len() == 2 { ((b[0] - a[0]).abs() / s).round().max(((b[1] - a[1]).abs() / s).round()) } else { (total / s).round() };
        text = format!("{text} · {n} sq");
    }
    let at = super::draw::keep_in(view, last + Vec2::new(10.0, -22.0), Vec2::new(text.len() as f32 * (font + 2.0) * 0.62, font + 4.0), 6.0);
    label(p, at, egui::Align2::LEFT_TOP, &text, font + 2.0, col, true);
}

/// Waypoints: a dashed path, numbered discs after the start, the total.
pub fn waypoints(p: &Painter, cam: &Camera, view: Rect, pts: &[[f64; 2]], col: Color32) {
    let th = MapTheme::of(p.ctx());
    let col = th.sem(col);
    let scr: Vec<Pos2> = pts.iter().map(|q| cam.to_screen(view, *q)).collect();
    if scr.len() < 2 {
        return;
    }
    let sw = width(cam, 0.07, 1.6);
    p.extend(Shape::dashed_line(&scr, Stroke::new(sw, col), cam.len(0.4).max(6.0), cam.len(0.3).max(4.0)));
    p.circle_filled(scr[0], sw * 1.5, col);
    let r = cam.len(0.5).clamp(7.0, 14.0);
    for (i, q) in scr.iter().enumerate().skip(1) {
        p.circle_filled(*q, r, th.ground);
        p.circle_stroke(*q, r, Stroke::new(sw, col));
        p.text(*q, egui::Align2::CENTER_CENTER, i.to_string(), FontId::monospace(r * 1.1), col);
    }
    let total: f64 = pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    let last = *scr.last().expect("two or more");
    label(p, last + Vec2::new(r + 6.0, 0.0), egui::Align2::LEFT_CENTER, &metres(total), 12.0, col, true);
}

// ---------------------------------------------------------------- templates

/// A template kind's colour (`custom`, when set, wins).
pub fn template_color(kind: TemplateKind, custom: Option<Color32>) -> Color32 {
    use TemplateKind::*;
    custom.unwrap_or_else(|| {
        rgb(match kind {
            Area | Blast | Sensor | Fire | Flamer | Wire => st::AMBER,
            Strike | Cone | Camera | Zone | Laser => st::RED,
            Spell | Ward => st::VIOLET,
            Smoke => st::SMOKE,
            ThermalSmoke => st::TEAL,
            Gas => st::GREEN,
            Noise => st::CYAN,
        })
    })
}

/// 45° stripes inside a convex polygon (screen points), 0.45 m wide
/// every 1.2 m: what hurts. False when too small to draw.
fn stripes(p: &Painter, cam: &Camera, poly: &[Pos2], col: Color32) -> bool {
    let gap = cam.len(1.2);
    if gap < 5.0 || poly.len() < 3 {
        return false;
    }
    let st = Stroke::new(cam.len(0.45), col.gamma_multiply(0.28));
    let b = Rect::from_points(poly);
    // Lines x + y = k, every gap·√2 along the diagonal.
    let step = gap * std::f32::consts::SQRT_2;
    let (lo, hi) = (b.min.x + b.min.y, b.max.x + b.max.y);
    let mut k = (lo / step).floor() * step;
    let mut n = 0;
    while k <= hi && n < 2000 {
        // Clip the line (t, k − t) to the polygon (Cyrus–Beck, convex).
        let (o, d) = (Pos2::new(0.0, k), Vec2::new(1.0, -1.0));
        let (mut t0, mut t1) = (b.min.x - 1.0, b.max.x + 1.0);
        let area: f32 = poly.iter().zip(poly.iter().cycle().skip(1)).map(|(a, c)| a.x * c.y - c.x * a.y).sum();
        let sign = if area >= 0.0 { 1.0 } else { -1.0 };
        let mut ok = true;
        for (a, c) in poly.iter().zip(poly.iter().cycle().skip(1)) {
            let e = *c - *a;
            // Inward normal.
            let nrm = Vec2::new(-e.y, e.x) * sign;
            let num = nrm.dot(*a - o);
            let den = nrm.dot(d);
            if den.abs() < 1e-6 {
                if num > 0.0 {
                    ok = false;
                    break;
                }
                continue;
            }
            let t = num / den;
            if den > 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
        if ok && t1 > t0 {
            p.line_segment([o + d * t0, o + d * t1], st);
        }
        k += step;
        n += 1;
    }
    true
}

/// A circle as a polygon (screen).
fn circle_poly(c: Pos2, r: f32) -> Vec<Pos2> {
    let n = (r / 3.0).clamp(24.0, 96.0) as usize;
    (0..n).map(|i| c + Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU) * r).collect()
}

/// What to draw a template with.
pub struct TemplateDraw<'a> {
    pub kind: TemplateKind,
    pub shape: TemplateShape,
    /// Origin and reach (world).
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub color: Color32,
    pub label: &'a str,
    pub faint: bool,
}

/// A template: one shape, a ruler and a label.
pub fn template(p: &Painter, cam: &Camera, view: Rect, t: &TemplateDraw<'_>) {
    use TemplateKind::*;
    let k = if t.faint { 0.5 } else { 1.0 };
    let col = MapTheme::of(p.ctx()).sem(t.color).gamma_multiply(k);
    let (a, b) = (t.a, t.b);
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let dir = if len > 0.0 { [(b[0] - a[0]) / len, (b[1] - a[1]) / len] } else { [1.0, 0.0] };
    let sa = cam.to_screen(view, a);
    let sw = width(cam, 0.1, 1.5);
    let font = text_px(cam, 0.6);
    match t.shape {
        TemplateShape::Circle => {
            let r = cam.len(len);
            let dashed = matches!(t.kind, Sensor | Smoke | ThermalSmoke | Fire | Gas);
            let dotted = t.kind == Noise;
            let fill = match t.kind {
                Smoke | ThermalSmoke => 0.22,
                Spell => 0.1,
                Noise => 0.05,
                Sensor => 0.0,
                _ => 0.08,
            };
            let poly = circle_poly(sa, r);
            let striped = t.kind.hurts() && stripes(p, cam, &poly, col);
            if !striped && fill > 0.0 {
                p.circle_filled(sa, r, col.gamma_multiply(fill));
            }
            let mut ring = poly.clone();
            ring.push(poly[0]);
            let stroke = Stroke::new(sw, col);
            if dotted {
                p.extend(Shape::dashed_line(&ring, stroke, cam.len(0.1).max(1.5), cam.len(0.25).max(4.0)));
            } else if dashed {
                p.extend(Shape::dashed_line(&ring, stroke, cam.len(0.8).max(6.0), cam.len(0.5).max(4.0)));
            } else {
                p.circle_stroke(sa, r, stroke);
            }
            // The centre cross.
            let c = cam.len(0.35).max(4.0);
            p.line_segment([sa - Vec2::new(c, 0.0), sa + Vec2::new(c, 0.0)], Stroke::new(width(cam, 0.07, 1.2), col));
            p.line_segment([sa - Vec2::new(0.0, c), sa + Vec2::new(0.0, c)], Stroke::new(width(cam, 0.07, 1.2), col));
            if t.kind == Strike {
                // The scatter: where a d6 sends it (1 = north, clockwise).
                let sc = r * 1.75;
                let mut sring = circle_poly(sa, sc);
                sring.push(sring[0]);
                p.extend(Shape::dashed_line(&sring, Stroke::new(width(cam, 0.06, 1.2), col), cam.len(0.4).max(5.0), cam.len(0.4).max(5.0)));
                for i in 0..6 {
                    let ang = (i as f32 * 60.0 - 90.0).to_radians();
                    label(p, sa + Vec2::angled(ang) * (sc + font), egui::Align2::CENTER_CENTER, &(i + 1).to_string(), font, col, true);
                }
            }
            // Sensors read their ruler at 135° (out of the way of the label).
            let rdir = if t.kind == Sensor { [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2] } else { dir };
            tick_ruler(p, cam, view, a, rdir, len, col, Some(&metres(len)));
            label(p, sa - Vec2::new(0.0, r + font), egui::Align2::CENTER_BOTTOM, t.label, font, col, true);
        }
        TemplateShape::Cone { angle } => {
            let half = (angle / 2.0).to_radians();
            let base = dir[1].atan2(dir[0]);
            let n = 24;
            let mut wedge = vec![sa];
            for i in 0..=n {
                let th = base - half + 2.0 * half * i as f64 / n as f64;
                wedge.push(cam.to_screen(view, [a[0] + len * th.cos(), a[1] + len * th.sin()]));
            }
            let striped = t.kind.hurts() && stripes(p, cam, &wedge, col);
            if !striped {
                p.add(Shape::convex_polygon(wedge.clone(), col.gamma_multiply(0.1), Stroke::NONE));
            }
            let mut edge = wedge.clone();
            edge.push(sa);
            p.add(Shape::line(edge, Stroke::new(width(cam, 0.08, 1.5), col)));
            if t.kind == Camera {
                // The camera: a small box at the apex.
                let s = cam.len(0.5).clamp(6.0, 14.0);
                p.rect_stroke(Rect::from_center_size(sa, Vec2::new(s * 1.4, s)), 2.0, Stroke::new(1.5_f32, col), egui::StrokeKind::Middle);
            } else {
                tick_ruler(p, cam, view, a, dir, len, col, None);
            }
            let tip = cam.to_screen(view, [a[0] + dir[0] * (len + 1.1), a[1] + dir[1] * (len + 1.1)]);
            label(p, tip, egui::Align2::CENTER_CENTER, &format!("{} {}°", t.label, angle.round()), font, col, true);
        }
        TemplateShape::Line { width: w } => {
            let sb = cam.to_screen(view, b);
            if t.kind.is_line() {
                let (lw, dash) = match t.kind {
                    Ward => (0.14, None),
                    Laser => (0.07, Some((0.3, 0.15))),
                    _ => (0.04, None),
                };
                let stroke = Stroke::new(width(cam, lw, 1.5), col);
                match dash {
                    Some((on, off)) => p.extend(Shape::dashed_line(&[sa, sb], stroke, cam.len(on).max(5.0), cam.len(off).max(3.0))),
                    None => {
                        p.line_segment([sa, sb], stroke);
                    }
                }
                let dot = cam.len(0.2).max(3.0);
                p.circle_filled(sa, dot, col);
                p.circle_filled(sb, dot, col);
                label(p, sa + (sb - sa) / 2.0 - Vec2::new(0.0, font), egui::Align2::CENTER_BOTTOM, t.label, font * 0.85, col, true);
            } else {
                // A zone: a strip `w` wide along a→b, rulers on two sides.
                let nrm = [-dir[1] * w / 2.0, dir[0] * w / 2.0];
                let corners = [[a[0] + nrm[0], a[1] + nrm[1]], [b[0] + nrm[0], b[1] + nrm[1]], [b[0] - nrm[0], b[1] - nrm[1]], [a[0] - nrm[0], a[1] - nrm[1]]];
                let quad: Vec<Pos2> = corners.iter().map(|q| cam.to_screen(view, *q)).collect();
                let striped = t.kind.hurts() && stripes(p, cam, &quad, col);
                if !striped {
                    p.add(Shape::convex_polygon(quad.clone(), col.gamma_multiply(0.08), Stroke::NONE));
                }
                let mut edge = quad.clone();
                edge.push(quad[0]);
                p.add(Shape::line(edge, Stroke::new(sw, col)));
                // Rulers 0.6 m outside: along one long side, and across at the far end.
                let off = 0.6;
                let side_dir = [nrm[0] / (w / 2.0).max(1e-9), nrm[1] / (w / 2.0).max(1e-9)];
                let o1 = [corners[3][0] - side_dir[0] * off, corners[3][1] - side_dir[1] * off];
                tick_ruler(p, cam, view, o1, dir, len, col, Some(&metres(len)));
                let o2 = [corners[2][0] + dir[0] * off, corners[2][1] + dir[1] * off];
                tick_ruler(p, cam, view, o2, side_dir, w, col, Some(&metres(w)));
                let top = cam.to_screen(view, [(a[0] + b[0]) / 2.0 + nrm[0] + side_dir[0] * 0.7, (a[1] + b[1]) / 2.0 + nrm[1] + side_dir[1] * 0.7]);
                label(p, top, egui::Align2::CENTER_CENTER, t.label, font, col, true);
            }
        }
    }
}

/// A template's label: its own, or the kind's name (a blast's "FRAG 8P −1/m").
pub fn template_label(kind: TemplateKind, own: &str, blast: Option<&chummer_core::campaign::scene::Blast>, lang: &chummer_core::lang::Language) -> String {
    if !own.is_empty() {
        return own.to_uppercase();
    }
    if let Some(b) = blast {
        let per = if b.radius.is_some() { String::new() } else { format!(" −{}/m", b.per_m) };
        let name = b.name.rsplit(':').next().unwrap_or(&b.name).trim().to_uppercase();
        return format!("{name} {}{}{per}", b.dv, b.kind);
    }
    lang.tr(kind.noun()).to_uppercase()
}

// ---------------------------------------------------------------- drawn map features

/// Fill any simple polygon (screen points), concave too.
pub fn fill_poly(p: &Painter, pts: &[Pos2], color: Color32) {
    if pts.len() < 3 {
        return;
    }
    let flat: Vec<f64> = pts.iter().flat_map(|q| [q.x as f64, q.y as f64]).collect();
    let Ok(tris) = earcutr::earcut(&flat, &[], 2) else { return };
    let mut m = egui::Mesh::default();
    for q in pts {
        m.colored_vertex(*q, color);
    }
    m.indices.extend(tris.into_iter().map(|i| i as u32));
    p.add(Shape::mesh(m));
}

fn closed(pts: &[Pos2]) -> Vec<Pos2> {
    let mut v = pts.to_vec();
    if let Some(f) = pts.first() {
        v.push(*f);
    }
    v
}

/// A building: the roof coloured by floors (the city map's
/// ramp over the ground), its edge, a wall line inside, and "4F".
pub fn building(p: &Painter, cam: &Camera, view: Rect, pts: &[[f64; 2]], floors: f64, faint: bool) {
    let th = MapTheme::of(p.ctx());
    let k = if faint { 0.5 } else { 1.0 };
    let scr: Vec<Pos2> = pts.iter().map(|q| cam.to_screen(view, *q)).collect();
    // As the made maps' roofs (the battle ramp over the ground).
    let roof = mix(th.ground, rgb(st::battle_roof(floors)), 0.78);
    fill_poly(p, &scr, roof.gamma_multiply(k));
    let edge = th.sem(rgb(st::BUILDING_EDGE)).gamma_multiply(k);
    p.add(Shape::line(closed(&scr), Stroke::new(1.5_f32, edge)));
    if cam.len(0.9) >= 3.0 {
        let inner: Vec<Pos2> = chummer_map::battle::inset_ring(pts, 0.9).iter().map(|q| cam.to_screen(view, *q)).collect();
        p.add(Shape::line(closed(&inner), Stroke::new(0.8_f32, edge.gamma_multiply(0.45))));
    }
    let area = {
        let mut a = 0.0;
        for i in 0..pts.len() {
            let (x, y) = (pts[i], pts[(i + 1) % pts.len()]);
            a += x[0] * y[1] - y[0] * x[1];
        }
        (a / 2.0).abs()
    };
    if area > 60.0 && cam.len(3.0) >= 18.0 {
        let c = pts.iter().fold([0.0, 0.0], |s, q| [s[0] + q[0], s[1] + q[1]]);
        let c = [c[0] / pts.len() as f64, c[1] / pts.len() as f64];
        let light = Color32::from_rgb(200, 251, 255).gamma_multiply(0.8 * k);
        p.text(cam.to_screen(view, c), egui::Align2::CENTER_CENTER, format!("{}F", floors.max(1.0).round()), FontId::monospace(11.0), light);
    }
}

/// A wall (hard cover), fence or hedge along `pts`, `thick` metres.
#[allow(clippy::too_many_arguments)]
pub fn barrier(p: &Painter, cam: &Camera, view: Rect, pts: &[[f64; 2]], kind: chummer_core::campaign::scene::BarrierKind, thick: f64, faint: bool) {
    use chummer_core::campaign::scene::BarrierKind;
    let th = MapTheme::of(p.ctx());
    let k = if faint { 0.5 } else { 1.0 };
    let scr: Vec<Pos2> = pts.iter().map(|q| cam.to_screen(view, *q)).collect();
    let w = cam.len(thick).max(2.0);
    match kind {
        BarrierKind::Wall => {
            p.add(Shape::line(scr.clone(), Stroke::new(w + 2.0, th.text.gamma_multiply(0.9 * k))));
            p.add(Shape::line(scr, Stroke::new(w, th.sem(rgb(st::DIM)).gamma_multiply(k))));
        }
        BarrierKind::Fence => {
            p.extend(Shape::dashed_line(&scr, Stroke::new(1.5_f32, th.sem(rgb(st::RAIL)).gamma_multiply(k)), 6.0, 3.0));
        }
        BarrierKind::Hedge => {
            let g = th.sem(rgb(st::CANOPY_EDGE));
            p.add(Shape::line(scr.clone(), Stroke::new(w + 2.0, g.gamma_multiply(0.8 * k))));
            p.add(Shape::line(scr, Stroke::new(w, th.tint(g, 0.35).gamma_multiply(k))));
        }
    }
}

/// A door or window `width` metres wide at `c`, along `rot` (radians).
#[allow(clippy::too_many_arguments)]
pub fn opening(p: &Painter, cam: &Camera, view: Rect, c: [f64; 2], width: f64, rot: f64, kind: chummer_core::campaign::scene::OpeningKind, faint: bool) {
    use chummer_core::campaign::scene::OpeningKind;
    let th = MapTheme::of(p.ctx());
    let k = if faint { 0.5 } else { 1.0 };
    let (s, co) = rot.sin_cos();
    let along = |d: f64, across: f64| cam.to_screen(view, [c[0] + co * d - s * across, c[1] + s * d + co * across]);
    let h = width / 2.0;
    let gap = [along(-h, -0.35), along(h, -0.35), along(h, 0.35), along(-h, 0.35)];
    // The gap in the wall: the ground showing through.
    p.add(Shape::convex_polygon(gap.to_vec(), th.ground, Stroke::NONE));
    let col = th.text.gamma_multiply(k);
    let st = Stroke::new(1.5_f32, col);
    match kind {
        OpeningKind::Door => {
            // The leaf, open 90°, and its swing.
            let hinge = along(-h, 0.0);
            p.line_segment([hinge, along(-h, width)], st);
            let n = 16;
            let arc: Vec<Pos2> = (0..=n)
                .map(|i| {
                    let a = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
                    along(-h + width * a.cos(), width * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, Stroke::new(1.0_f32, col.gamma_multiply(0.6))));
            p.line_segment([along(-h, -0.35), along(-h, 0.35)], st);
            p.line_segment([along(h, -0.35), along(h, 0.35)], st);
        }
        OpeningKind::Window => {
            let glass = th.sem(rgb(st::WATER_EDGE)).gamma_multiply(k);
            p.line_segment([along(-h, -0.12), along(h, -0.12)], Stroke::new(1.2_f32, glass));
            p.line_segment([along(-h, 0.12), along(h, 0.12)], Stroke::new(1.2_f32, glass));
            p.line_segment([along(-h, -0.35), along(-h, 0.35)], st);
            p.line_segment([along(h, -0.35), along(h, 0.35)], st);
        }
    }
}

/// A tree or bush: an irregular crown (lobes from its place, so it keeps
/// its shape) and a spot in its middle.
pub fn tree(p: &Painter, cam: &Camera, view: Rect, c: [f64; 2], r: f64, bush: bool, faint: bool) {
    let th = MapTheme::of(p.ctx());
    let k = if faint { 0.5 } else { 1.0 };
    let mut seed = (c[0] * 1000.0) as i64 as u64 ^ ((c[1] * 1000.0) as i64 as u64).rotate_left(29) | 1;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut parts = vec![(c, r * 0.8)];
    for _ in 0..(3 + (rnd() * 3.0) as usize) {
        let a = rnd() * std::f64::consts::TAU;
        let d = r * (0.25 + 0.25 * rnd());
        parts.push(([c[0] + a.cos() * d, c[1] + a.sin() * d], r * (0.45 + 0.2 * rnd())));
    }
    let edge = th.sem(rgb(if bush { [42, 143, 85] } else { st::CANOPY_EDGE }));
    let body = th.tint(edge, if th.light { 0.35 } else { 0.45 });
    for (q, rr) in &parts {
        p.circle_filled(cam.to_screen(view, *q), cam.len(*rr) + 1.2, edge.gamma_multiply(k));
    }
    for (q, rr) in &parts {
        p.circle_filled(cam.to_screen(view, *q), cam.len(*rr), body.gamma_multiply(k));
    }
    // Its trunk's place: a spot in the middle.
    p.circle_filled(cam.to_screen(view, c), cam.len(r * 0.3), edge.gamma_multiply(0.3 * k));
}

/// A surface: a tint of its hue with an edge; loose ones dotted.
pub fn area(p: &Painter, cam: &Camera, view: Rect, pts: &[[f64; 2]], surface: chummer_core::campaign::scene::Surface, faint: bool) {
    use chummer_core::campaign::scene::Surface;
    let th = MapTheme::of(p.ctx());
    let k = if faint { 0.5 } else { 1.0 };
    let hue = th.sem(rgb(match surface {
        Surface::Paved => st::DIM,
        Surface::Grass => st::CANOPY_EDGE,
        Surface::Gravel | Surface::Rubble => [150, 125, 90],
        Surface::Water => st::WATER_EDGE,
    }));
    let scr: Vec<Pos2> = pts.iter().map(|q| cam.to_screen(view, *q)).collect();
    fill_poly(p, &scr, th.tint(hue, if surface == Surface::Water { 0.22 } else { 0.14 }).gamma_multiply(k));
    p.add(Shape::line(closed(&scr), Stroke::new(1.2_f32, hue.gamma_multiply(0.6 * k))));
    if matches!(surface, Surface::Gravel | Surface::Rubble) && cam.len(1.0) >= 4.0 {
        // Dots (rubble: chunks), the same each frame.
        let b = pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, q| [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]);
        let step = if surface == Surface::Rubble { 1.4 } else { 0.8 };
        let mut y = (b[1] / step).floor() * step;
        while y < b[3] {
            let mut x = (b[0] / step).floor() * step;
            while x < b[2] {
                let jx = ((x * 12.9898 + y * 78.233).sin() * 43_758.545).fract() * step;
                let jy = ((x * 39.346 + y * 11.135).sin() * 24_634.634).fract() * step;
                let q = [x + jx, y + jy];
                if point_in(q, pts) {
                    let r = if surface == Surface::Rubble { cam.len(0.35) } else { cam.len(0.08).max(1.0) };
                    p.circle_filled(cam.to_screen(view, q), r, hue.gamma_multiply(0.6 * k));
                }
                x += step;
            }
            y += step;
        }
    }
}

fn point_in(q: [f64; 2], pts: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = pts.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (pts[i], pts[j]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// A Matrix or PAN link: a dotted line between two points.
pub fn link(p: &Painter, cam: &Camera, view: Rect, a: [f64; 2], b: [f64; 2], faint: bool) {
    let th = MapTheme::of(p.ctx());
    let col = th.sem(rgb(st::CYAN)).gamma_multiply(if faint { 0.5 } else { 1.0 });
    let (sa, sb) = (cam.to_screen(view, a), cam.to_screen(view, b));
    p.extend(Shape::dashed_line(&[sa, sb], Stroke::new(1.6_f32, col), 2.0, 5.0));
    p.circle_filled(sa, 3.0, col);
    p.circle_filled(sb, 3.0, col);
}

/// Line of sight from `a` to `b`: green while clear; green to where it is
/// blocked, a red ✕, red dashed after.
pub fn sight(p: &Painter, cam: &Camera, view: Rect, a: [f64; 2], b: [f64; 2], blocked: Option<[f64; 2]>) {
    let th = MapTheme::of(p.ctx());
    let (g, r) = (th.sem(rgb(st::GREEN)), th.sem(rgb(st::RED)));
    let (sa, sb) = (cam.to_screen(view, a), cam.to_screen(view, b));
    let w = 2.0_f32;
    match blocked {
        None => {
            p.line_segment([sa, sb], Stroke::new(w, g));
        }
        Some(c) => {
            let sc = cam.to_screen(view, c);
            p.line_segment([sa, sc], Stroke::new(w, g));
            p.extend(Shape::dashed_line(&[sc, sb], Stroke::new(w, r), 5.0, 5.0));
            let x = 6.0;
            p.line_segment([sc - Vec2::splat(x), sc + Vec2::splat(x)], Stroke::new(2.5_f32, r));
            p.line_segment([sc + Vec2::new(x, -x), sc + Vec2::new(-x, x)], Stroke::new(2.5_f32, r));
        }
    }
    let d = (b[0] - a[0]).hypot(b[1] - a[1]);
    let text = if blocked.is_some() { format!("{} · blocked", metres(d)) } else { metres(d) };
    label(p, sb + Vec2::new(10.0, -14.0), egui::Align2::LEFT_CENTER, &text, 12.0, if blocked.is_some() { r } else { g }, true);
}

/// Where a line from `a` to `b` first hits a building's outline or a wall
/// or hedge (fences do not block sight).
pub fn sight_blocked(scene: &chummer_core::campaign::scene::Scene, a: [f64; 2], b: [f64; 2]) -> Option<[f64; 2]> {
    barrier_hit(scene, a, b).map(|(p, _)| p)
}

/// The first thing a line from `a` to `b` hits that blocks sight, and
/// what it is made of (a wall's own material, else its kind's; a
/// building's or a city map's walls are brick, SR5 p. 197).
pub fn barrier_hit(scene: &chummer_core::campaign::scene::Scene, a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], chummer_core::combat::tactics::Material)> {
    use chummer_core::campaign::scene::Kind;
    use chummer_core::combat::tactics::Material;
    let mut best: Option<(f64, [f64; 2], Material)> = None;
    let mut hit = |p: [f64; 2], q: [f64; 2], m: Material| {
        let (r, s) = ([b[0] - a[0], b[1] - a[1]], [q[0] - p[0], q[1] - p[1]]);
        let den = r[0] * s[1] - r[1] * s[0];
        if den.abs() < 1e-12 {
            return;
        }
        let t = ((p[0] - a[0]) * s[1] - (p[1] - a[1]) * s[0]) / den;
        let u = ((p[0] - a[0]) * r[1] - (p[1] - a[1]) * r[0]) / den;
        if (1e-6..=1.0).contains(&t) && (0.0..=1.0).contains(&u) && best.is_none_or(|(bt, _, _)| t < bt) {
            best = Some((t, [a[0] + r[0] * t, a[1] + r[1] * t], m));
        }
    };
    // A made map's buildings, walls and hedges.
    for b in &scene.blockers {
        for w in b.points.windows(2) {
            hit(w[0], w[1], Material::Structural);
        }
        if let (true, Some(f), Some(l)) = (b.closed, b.points.first(), b.points.last()) {
            hit(*l, *f, Material::Structural);
        }
    }
    for o in &scene.objects {
        let at = |q: &[f64; 2]| [o.x + q[0], o.y + q[1]];
        match &o.kind {
            Kind::Building { points, .. } => {
                for i in 0..points.len() {
                    hit(at(&points[i]), at(&points[(i + 1) % points.len()]), Material::Structural);
                }
            }
            Kind::Barrier { points, kind, material, .. } if kind.blocks_sight() => {
                for w in points.windows(2) {
                    hit(at(&w[0]), at(&w[1]), material.unwrap_or(kind.material()));
                }
            }
            _ => {}
        }
    }
    // Through a door or a window in it: that is what the shot meets.
    best.map(|(_, p, m)| {
        let m = scene
            .objects
            .iter()
            .find_map(|o| match &o.kind {
                Kind::Opening { kind } if ((o.x - p[0]).powi(2) + (o.y - p[1]).powi(2)).sqrt() <= o.w / 2.0 + 0.2 => Some(match kind {
                    chummer_core::campaign::scene::OpeningKind::Window => Material::Fragile,
                    chummer_core::campaign::scene::OpeningKind::Door => Material::Cheap,
                }),
                _ => None,
            })
            .unwrap_or(m);
        (p, m)
    })
}

/// A token's move as it is dragged: a ghost where it was, the path
/// through its corners, a dot at each, and how far at the end. Green
/// within its walk, amber within its run, red past it (`reach`: its walk
/// and how far it moved this turn already; none: the map's accent).
pub fn move_path(p: &Painter, cam: &Camera, view: Rect, pts: &[[f64; 2]], token_r: f32, reach: Option<(f64, f64)>) {
    let th = MapTheme::of(p.ctx());
    let total: f64 = pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    // Counted with what it moved earlier this turn.
    let (col, how) = match reach {
        Some((walk, moved)) if moved + total <= walk + 1e-6 => (th.sem(rgb(st::GREEN)), "WALK"),
        Some((walk, moved)) if moved + total <= walk * 2.0 + 1e-6 => (th.sem(rgb(st::AMBER)), "RUN"),
        Some(_) => (th.sem(rgb(st::RED)), "TOO FAR"),
        None => (th.accent, ""),
    };
    let screen: Vec<Pos2> = pts.iter().map(|w| cam.to_screen(view, *w)).collect();
    // Where it was.
    p.circle_stroke(screen[0], token_r, Stroke::new(1.5_f32, col.gamma_multiply(0.6)));
    p.circle_filled(screen[0], token_r, col.gamma_multiply(0.08));
    // The path: a dark edge under it so it reads on any ground.
    p.add(Shape::line(screen.clone(), Stroke::new(5.0_f32, Color32::from_black_alpha(90))));
    p.add(Shape::line(screen.clone(), Stroke::new(2.5_f32, col)));
    for s in &screen[1..screen.len() - 1] {
        p.circle_filled(*s, 4.0, col);
    }
    let end = *screen.last().expect("a path");
    p.circle_stroke(end, token_r + 3.0, Stroke::new(2.0_f32, col));
    let text = if how.is_empty() { metres(total) } else { format!("{} · {how}", metres(total)) };
    label(p, end + Vec2::new(0.0, token_r + 14.0), egui::Align2::CENTER_CENTER, &text, 12.0, col, true);
}

/// Movement rings round a token at `c`: how far it walks (`walk`) and
/// runs (twice that) in a combat turn, faint; and, strong, how far it
/// still may this turn after `moved` metres.
pub fn movement(p: &Painter, cam: &Camera, view: Rect, c: [f64; 2], walk: f64, moved: f64) {
    let th = MapTheme::of(p.ctx());
    let (g, a) = (th.sem(rgb(st::GREEN)), th.sem(rgb(st::AMBER)));
    let run = walk * 2.0;
    let sc = cam.to_screen(view, c);
    let ring = |r: f64, col: Color32, w: f32, dashed: bool| {
        let mut pts = circle_poly(sc, cam.len(r));
        pts.push(pts[0]);
        if dashed {
            p.extend(Shape::dashed_line(&pts, Stroke::new(w, col), 8.0, 5.0));
        } else {
            p.add(Shape::line(pts, Stroke::new(w, col)));
        }
    };
    // The whole turn's reach: faint.
    ring(walk, g.gamma_multiply(0.35), 1.0, false);
    ring(run, a.gamma_multiply(0.35), 1.0, true);
    let (wl, rl) = ((walk - moved).max(0.0), (run - moved).max(0.0));
    let left = moved > 0.05;
    if wl > 0.05 {
        p.circle_filled(sc, cam.len(wl), g.gamma_multiply(0.05));
        ring(wl, g, 1.6, false);
        let t = if left { format!("WALK {} LEFT", metres(wl)) } else { format!("WALK {}", metres(walk)) };
        label(p, sc - Vec2::new(0.0, cam.len(wl) - 10.0), egui::Align2::CENTER_CENTER, &t, 11.0, g, true);
    }
    if rl > 0.05 {
        ring(rl, a, 1.6, true);
        let t = if left { format!("RUN {} LEFT", metres(rl)) } else { format!("RUN {}", metres(run)) };
        label(p, sc - Vec2::new(0.0, cam.len(rl) - 10.0), egui::Align2::CENTER_CENTER, &t, 11.0, a, true);
    } else {
        label(p, sc - Vec2::new(0.0, cam.len(run) - 10.0), egui::Align2::CENTER_CENTER, &format!("MOVED {} THIS TURN", metres(moved)), 11.0, th.sem(rgb(st::RED)), true);
    }
}
