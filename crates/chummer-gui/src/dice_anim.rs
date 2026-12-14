//! Dice, drawn and animated: Shadowrun d6 with pips (hits filled, sixes
//! glowing, ones burn red), other dice as numbered polygons, a result that
//! pops in and a glitch banner that shakes.
//!
//! A Shadowrun pool folds once it settled: the misses (2 to 4) shrink
//! away and only the hits and the ones stay, sixes first, with a ghost
//! die counting the misses. Hovering the dice unfolds them.
//!
//! A roll animates once, when it first shows within a few seconds of
//! being made: the dice tumble in (spinning, bouncing, faces flicking),
//! one after the other, then settle; the hits flash. Older rolls (a log
//! loaded from disk) are drawn settled. Tests and screenshots draw every
//! roll settled ([`set_still`]).

use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};

use crate::theme;

/// How long one die tumbles (seconds).
const TUMBLE: f64 = 0.7;
/// The delay between one die and the next.
const STAGGER: f64 = 0.045;
/// A roll older than this (ms) when first drawn does not animate.
const FRESH_MS: i64 = 6_000;

static STILL: AtomicBool = AtomicBool::new(false);

/// Draw every roll settled (tests, screenshots).
#[cfg_attr(not(test), allow(dead_code))]
pub fn set_still(still: bool) {
    STILL.store(still, Ordering::Relaxed);
}

fn now_ms() -> i64 {
    chummer_core::campaign::now_ms()
}

/// Seconds since the roll `key` started animating, or `None` when it
/// does not (any more). Asks for repaints while it does.
fn elapsed(ctx: &egui::Context, key: egui::Id, at_ms: i64, total: f64) -> Option<f64> {
    if STILL.load(Ordering::Relaxed) {
        return None;
    }
    let now = ctx.input(|i| i.time);
    let start = ctx.data_mut(|d| {
        *d.get_temp_mut_or_insert_with(key, || {
            // Fresh: from now. Old (loaded from disk): already done.
            if now_ms() - at_ms < FRESH_MS {
                now
            } else {
                f64::NEG_INFINITY
            }
        })
    });
    let t = now - start;
    if t < total {
        ctx.request_repaint();
        Some(t.max(0.0))
    } else {
        None
    }
}

/// How long a roll of `n` dice animates.
fn total(n: usize) -> f64 {
    TUMBLE + STAGGER * n.min(30) as f64 + 0.5
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// A small, stable pseudo-random number from a seed.
fn hash(seed: u64) -> u64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 29)
}

/// The colours of a die by what it rolled.
struct Paint {
    fill: Color32,
    edge: Color32,
    ink: Color32,
    glow: Option<Color32>,
}

fn sr_paint(ws: &theme::WsPalette, value: u8, settled: bool) -> Paint {
    if !settled {
        return Paint { fill: ws.raised, edge: ws.control, ink: ws.text, glow: None };
    }
    match value {
        // A six: the best face (and with Edge, one more die).
        6 => Paint { fill: ws.primary, edge: ws.on_primary.gamma_multiply(0.85), ink: ws.on_primary, glow: Some(ws.primary) },
        5 => Paint { fill: ws.primary.gamma_multiply(0.82), edge: ws.primary, ink: ws.on_primary, glow: None },
        1 => Paint { fill: ws.error.gamma_multiply(0.16), edge: ws.error, ink: ws.error, glow: None },
        _ => Paint { fill: ws.raised, edge: ws.control, ink: ws.muted, glow: None },
    }
}

/// The corners of a rounded square of half-size `h`, turned by `angle`
/// around `c` (a polygon, so it can rotate).
fn rounded_square(c: Pos2, h: f32, r: f32, angle: f32) -> Vec<Pos2> {
    let (s, co) = angle.sin_cos();
    let rot = |v: Vec2| c + Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co);
    let mut pts = Vec::with_capacity(24);
    for (cx, cy, a0) in [(h - r, h - r, 0.0f32), (-(h - r), h - r, 90.0), (-(h - r), -(h - r), 180.0), (h - r, -(h - r), 270.0)] {
        for k in 0..=5 {
            let a = (a0 + k as f32 * 18.0).to_radians();
            pts.push(rot(Vec2::new(cx + r * a.cos(), cy + r * a.sin())));
        }
    }
    pts
}

/// A regular polygon of `n` corners, radius `r`, turned by `angle`.
fn polygon(c: Pos2, n: usize, r: f32, angle: f32) -> Vec<Pos2> {
    (0..n).map(|k| {
        let a = angle - std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / n as f32;
        c + Vec2::new(r * a.cos(), r * a.sin())
    }).collect()
}

/// Where the pips of `value` sit on a die of half-size `h` (unturned).
fn pips(value: u8, h: f32) -> Vec<Vec2> {
    let d = h * 0.5;
    let (l, m, r) = (-d, 0.0, d);
    let at = |x: f32, y: f32| Vec2::new(x, y);
    match value {
        1 => vec![at(m, m)],
        2 => vec![at(l, l), at(r, r)],
        3 => vec![at(l, l), at(m, m), at(r, r)],
        4 => vec![at(l, l), at(r, l), at(l, r), at(r, r)],
        5 => vec![at(l, l), at(r, l), at(m, m), at(l, r), at(r, r)],
        _ => vec![at(l, l), at(r, l), at(l, m), at(r, m), at(l, r), at(r, r)],
    }
}

/// One die's pose at time `t` (seconds since its own start; `None`:
/// settled): offset, turn, scale and the face shown.
struct Pose {
    offset: Vec2,
    angle: f32,
    scale: f32,
    face: Option<u32>,
    settled: bool,
    /// 0..1 right after settling (for the flash).
    flash: f32,
}

fn pose(t: Option<f64>, i: usize, size: f32, seed: u64, sides: u32) -> Pose {
    let Some(t) = t else { return Pose { offset: Vec2::ZERO, angle: 0.0, scale: 1.0, face: None, settled: true, flash: 0.0 } };
    let local = t - STAGGER * i as f64;
    if local < 0.0 {
        // Not thrown yet: hidden (drawn as a faint outline).
        return Pose { offset: Vec2::new(0.0, -size * 0.8), angle: 0.0, scale: 0.0, face: None, settled: false, flash: 0.0 };
    }
    if local >= TUMBLE {
        let after = ((local - TUMBLE) / 0.45).clamp(0.0, 1.0) as f32;
        return Pose { offset: Vec2::ZERO, angle: 0.0, scale: 1.0 + 0.12 * (1.0 - after) * (after * std::f32::consts::PI).sin(), face: None, settled: true, flash: 1.0 - after };
    }
    let p = (local / TUMBLE) as f32;
    let e = ease_out_cubic(p);
    let dir = if hash(seed ^ i as u64) & 1 == 0 { 1.0 } else { -1.0 };
    let spin = (1.0 + (hash(seed.wrapping_add(i as u64 * 7)) % 3) as f32) * std::f32::consts::TAU;
    let angle = dir * spin * (1.0 - e);
    // Thrown in from above and the side, bouncing twice.
    let bounce = ((p * std::f32::consts::PI * 2.2).sin()).abs() * (1.0 - e) * size * 0.9;
    let drift = dir * (1.0 - e) * size * 1.4;
    let frame = (local * 18.0) as u64;
    let face = Some((hash(seed ^ (i as u64) << 8 ^ frame) % u64::from(sides.max(2))) as u32 + 1);
    Pose { offset: Vec2::new(drift, -bounce), angle, scale: 0.75 + 0.25 * e, face, settled: false, flash: 0.0 }
}

/// Draws one Shadowrun die (pips) in `rect`.
fn paint_d6(painter: &egui::Painter, ws: &theme::WsPalette, rect: Rect, value: u8, pose: &Pose) {
    let h = rect.width() * 0.5 * pose.scale;
    if h <= 0.5 {
        painter.rect_stroke(rect.shrink(rect.width() * 0.2), 3.0, Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        return;
    }
    let c = rect.center() + pose.offset;
    let shown = pose.face.map_or(value, |f| f.clamp(1, 6) as u8);
    let paint = sr_paint(ws, value, pose.settled);
    let radius = h * 0.32;
    // Shadow, body, top light.
    let shadow = rounded_square(c + Vec2::new(0.0, h * 0.18), h, radius, pose.angle);
    painter.add(Shape::convex_polygon(shadow, Color32::from_black_alpha(46), Stroke::NONE));
    if let Some(glow) = paint.glow {
        let g = 0.25 + 0.75 * pose.flash;
        painter.add(Shape::convex_polygon(rounded_square(c, h + 2.5 + 3.0 * pose.flash, radius + 2.0, pose.angle), glow.gamma_multiply(0.22 * g), Stroke::NONE));
    }
    painter.add(Shape::convex_polygon(rounded_square(c, h, radius, pose.angle), paint.fill, Stroke::new(1.2_f32, paint.edge)));
    let shine = rounded_square(c - Vec2::new(0.0, h * 0.42), h * 0.62, radius * 0.6, pose.angle);
    let shine: Vec<Pos2> = shine.into_iter().map(|p| Pos2::new(p.x, p.y.min(c.y - h * 0.35))).collect();
    painter.add(Shape::convex_polygon(shine, Color32::from_white_alpha(if pose.settled { 18 } else { 28 }), Stroke::NONE));
    let (s, co) = pose.angle.sin_cos();
    let pip_r = (h * 0.17).max(1.2);
    for v in pips(shown, h) {
        let p = c + Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co);
        painter.circle_filled(p, pip_r, paint.ink);
    }
}

/// Draws one numbered die of `sides` in `rect`; `kept` false dims it.
fn paint_dn(painter: &egui::Painter, ws: &theme::WsPalette, rect: Rect, value: u32, sides: u32, kept: bool, pose: &Pose) {
    let r = rect.width() * 0.52 * pose.scale;
    if r <= 0.5 {
        return;
    }
    let c = rect.center() + pose.offset;
    let n = match sides {
        4 => 3,
        6 => 4,
        8 => 4,
        10 | 100 => 5,
        12 => 5,
        _ => 6,
    };
    let turn = if sides == 8 { 0.0 } else if n == 4 { std::f32::consts::FRAC_PI_4 } else { 0.0 } + pose.angle;
    let shown = pose.face.map_or(value, |f| f.min(sides.max(1)));
    let top = pose.settled && shown == sides && kept;
    let low = pose.settled && shown == 1 && kept;
    let (fill, edge, ink) = if !kept {
        (Color32::TRANSPARENT, ws.divider, ws.muted)
    } else if top {
        (ws.primary, ws.primary, ws.on_primary)
    } else if low {
        (ws.error.gamma_multiply(0.16), ws.error, ws.error)
    } else {
        (ws.raised, ws.accent.gamma_multiply(0.7), ws.text)
    };
    painter.add(Shape::convex_polygon(polygon(c + Vec2::new(0.0, r * 0.16), n, r, turn), Color32::from_black_alpha(if kept { 40 } else { 0 }), Stroke::NONE));
    if top {
        painter.add(Shape::convex_polygon(polygon(c, n, r + 3.0 + 3.0 * pose.flash, turn), ws.primary.gamma_multiply(0.22 * (0.3 + 0.7 * pose.flash)), Stroke::NONE));
    }
    painter.add(Shape::convex_polygon(polygon(c, n, r, turn), fill, Stroke::new(1.2_f32, edge)));
    let size = if shown >= 100 { r * 0.62 } else if shown >= 10 { r * 0.78 } else { r * 0.95 };
    painter.text(c, egui::Align2::CENTER_CENTER, shown.to_string(), egui::FontId::monospace(size), ink);
}

/// When a pool starts folding, after its dice settled (seconds).
const FOLD_AFTER: f64 = 0.55;
/// How long the fold takes.
const FOLD: f64 = 0.35;

/// The order a folded pool shows its dice in: sixes, fives, then ones
/// (indexes into `dice`); misses are left out.
fn folded_order(dice: &[u8]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..dice.len()).filter(|&i| dice[i] >= 5 || dice[i] == 1).collect();
    idx.sort_by_key(|&i| match dice[i] {
        6 => 0,
        5 => 1,
        _ => 2,
    });
    idx
}

/// A row (wrapping) of Shadowrun dice, `size` points each. `key` names
/// the roll (its animation runs once); `at_ms` is when it was made.
/// `fold`: a pool (hits count), which folds to its hits and ones; an
/// initiative roll (the dice add up) keeps every die.
pub fn sr_dice(ui: &mut egui::Ui, key: impl Hash, dice: &[u8], size: f32, at_ms: i64, fold: bool) -> egui::Response {
    let id = egui::Id::new(("dice-anim", key));
    let settle = total(dice.len());
    let t = elapsed(ui.ctx(), id, at_ms, if fold { settle + FOLD_AFTER + FOLD } else { settle });
    let ws = theme::ws(ui);
    let gap = (size * 0.28).max(3.0);
    let per_row = (((ui.available_width() + gap) / (size + gap)).floor() as usize).max(1);
    // How folded: 0 every die, 1 only the hits and ones.
    let order = folded_order(dice);
    let misses = dice.len() - order.len();
    let folding = fold && misses > 0;
    let mut f = match t {
        _ if !folding => 0.0,
        None => 1.0,
        Some(t) => (((t - settle - FOLD_AFTER) / FOLD).clamp(0.0, 1.0)) as f32,
    };
    let hover_id = id.with("unfold");
    let hovered = ui.ctx().data(|d| d.get_temp::<bool>(hover_id).unwrap_or(false));
    if folding {
        let open = ui.ctx().animate_bool_with_time(hover_id, hovered, 0.2);
        f *= 1.0 - open;
    }
    let f = ease_out_cubic(f);
    // Slots: every die, or the kept ones and a ghost for the misses.
    let shown_n = if folding { order.len() + 1 } else { dice.len() };
    let slots_n = ((dice.len() as f32) + (shown_n as f32 - dice.len() as f32) * f).round().max(1.0) as usize;
    let rows = slots_n.div_ceil(per_row).max(1);
    let width = (slots_n.min(per_row) as f32) * (size + gap) - gap;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width.max(size), rows as f32 * (size + gap) - gap), egui::Sense::hover());
    if folding {
        ui.ctx().data_mut(|d| d.insert_temp(hover_id, resp.hovered()));
    }
    if ui.is_rect_visible(rect) {
        // While tumbling the dice may leave their slot a little.
        let painter = ui.painter().with_clip_rect(rect.expand2(egui::vec2(size * 2.0, size)));
        let seed = hash(id.value());
        let slot = |k: usize| rect.min + egui::vec2((k % per_row) as f32 * (size + gap), (k / per_row) as f32 * (size + gap));
        for (i, d) in dice.iter().enumerate() {
            let from = slot(i);
            let kept_at = order.iter().position(|&o| o == i);
            let mut p = pose(t.filter(|t| *t < settle), i, size, seed, 6);
            let to = match kept_at {
                Some(k) => slot(k),
                // A miss shrinks away into the ghost's slot.
                None => {
                    p.scale *= 1.0 - f;
                    slot(order.len())
                }
            };
            let at = from + (to - from) * f;
            if p.scale > 0.02 {
                paint_d6(&painter, &ws, Rect::from_min_size(at, egui::vec2(size, size)), *d, &p);
            }
        }
        if folding && f > 0.0 {
            // The ghost: how many dice missed.
            let r = Rect::from_min_size(slot(order.len()), egui::vec2(size, size)).shrink(1.0);
            let a = f;
            painter.rect_stroke(r, egui::CornerRadius::same((size * 0.22) as u8), Stroke::new(1.0_f32, ws.control.gamma_multiply(a)), egui::StrokeKind::Inside);
            painter.text(r.center(), egui::Align2::CENTER_CENTER, format!("+{misses}"), egui::FontId::proportional(size * 0.42), ws.muted.gamma_multiply(a));
        }
    }
    if folding && f > 0.5 {
        resp.on_hover_text(format!("{misses} more dice missed (2 to 4); hover to see every die"))
    } else {
        resp
    }
}

/// A row of numbered dice: `(value, sides, kept)`.
pub fn sum_dice(ui: &mut egui::Ui, key: impl Hash, dice: &[(u32, u32, bool)], size: f32, at_ms: i64) -> egui::Response {
    let id = egui::Id::new(("dice-anim", key));
    let t = elapsed(ui.ctx(), id, at_ms, total(dice.len()));
    let ws = theme::ws(ui);
    let gap = (size * 0.3).max(3.0);
    let per_row = (((ui.available_width() + gap) / (size + gap)).floor() as usize).max(1);
    let rows = dice.len().div_ceil(per_row).max(1);
    let width = (dice.len().min(per_row) as f32) * (size + gap) - gap;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width.max(size), rows as f32 * (size + gap) - gap), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().with_clip_rect(rect.expand2(egui::vec2(size * 2.0, size)));
        let seed = hash(id.value());
        for (i, (v, sides, kept)) in dice.iter().enumerate() {
            let (row, col) = (i / per_row, i % per_row);
            let r = Rect::from_min_size(rect.min + egui::vec2(col as f32 * (size + gap), row as f32 * (size + gap)), egui::vec2(size, size));
            paint_dn(&painter, &ws, r, *v, *sides, *kept, &pose(t, i, size, seed, *sides));
        }
    }
    resp
}

/// The result: `text` popping in once the dice of the roll `key` settled
/// (`n` dice), in `color`, `size` points.
pub fn result(ui: &mut egui::Ui, key: impl Hash, n: usize, text: &str, size: f32, color: Color32, at_ms: i64) -> egui::Response {
    let id = egui::Id::new(("dice-anim", key));
    let t = elapsed(ui.ctx(), id, at_ms, total(n));
    let land = TUMBLE + STAGGER * n.min(30) as f64;
    let (scale, alpha) = match t {
        None => (1.0, 1.0),
        Some(t) if t < land - 0.1 => (0.6, 0.0),
        Some(t) => {
            let p = (((t - (land - 0.1)) / 0.35).clamp(0.0, 1.0)) as f32;
            (0.6 + 0.4 * ease_out_back(p), p)
        }
    };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::monospace(size), color);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + egui::vec2(4.0, 0.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) && alpha > 0.0 {
        let g = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::monospace(size * scale), color.gamma_multiply(alpha));
        ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    }
    resp
}

/// A banner ("GLITCH", "CRITICAL GLITCH") that shakes in after the dice
/// of `key` settled.
pub fn banner(ui: &mut egui::Ui, key: impl Hash, n: usize, text: &str, fill: Color32, ink: Color32, at_ms: i64) -> egui::Response {
    let id = egui::Id::new(("dice-anim", key));
    let t = elapsed(ui.ctx(), id, at_ms, total(n) + 0.3);
    let land = TUMBLE + STAGGER * n.min(30) as f64;
    let (dx, alpha) = match t {
        None => (0.0, 1.0),
        Some(t) if t < land => (0.0, 0.0),
        Some(t) => {
            let p = ((t - land) / 0.6).clamp(0.0, 1.0) as f32;
            (((t - land) as f32 * 46.0).sin() * 5.0 * (1.0 - p), p.min(1.0))
        }
    };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), crate::workspace::widgets::bold(11.5), ink);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(galley.size().x + 16.0, 20.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) && alpha > 0.0 {
        let r = rect.translate(egui::vec2(dx, 0.0));
        ui.painter().rect_filled(r, egui::CornerRadius::same(10), fill.gamma_multiply(alpha));
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, ink.gamma_multiply(alpha));
    }
    resp
}

/// Whether the roll `key` is still animating (its result not shown yet).
pub fn rolling(ctx: &egui::Context, key: impl Hash, n: usize) -> bool {
    if STILL.load(Ordering::Relaxed) {
        return false;
    }
    let id = egui::Id::new(("dice-anim", key));
    let now = ctx.input(|i| i.time);
    ctx.data(|d| d.get_temp::<f64>(id)).is_some_and(|start| now - start < TUMBLE + STAGGER * n.min(30) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poses_settle_and_pips_count() {
        for v in 1..=6u8 {
            assert_eq!(pips(v, 10.0).len(), v as usize);
        }
        let p = pose(None, 0, 20.0, 1, 6);
        assert!(p.settled && p.face.is_none() && p.scale == 1.0);
        let early = pose(Some(0.1), 0, 20.0, 1, 6);
        assert!(!early.settled && early.face.is_some_and(|f| (1..=6).contains(&f)));
        let waiting = pose(Some(0.01), 5, 20.0, 1, 6);
        assert_eq!(waiting.scale, 0.0, "the sixth die is not thrown yet");
        let landed = pose(Some(TUMBLE + 0.1), 0, 20.0, 1, 6);
        assert!(landed.settled && landed.flash > 0.0);
        assert!(polygon(Pos2::ZERO, 6, 10.0, 0.0).len() == 6 && rounded_square(Pos2::ZERO, 10.0, 3.0, 1.0).len() == 24);
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-5 && ease_out_cubic(1.0) == 1.0);
    }
}
