//! The attribute radar: a spider chart of a character's attributes, drawn
//! with the painter.
//!
//! Each axis is scaled to its own metatype maximum, so the outer ring (the
//! maximum) is a regular polygon and the gap between the shape and the
//! ring is "room left" on every axis alike, a troll's 10 Strength and an
//! elf's 6 the same distance out. The filled shape is the natural values;
//! a lighter outline the augmented ones (ware and powers push it out past
//! the ring, up to the augmented maximum); a dashed outline what they were
//! before, while a purchase is previewed. In creation a vertex can be
//! dragged out or in (snapping to whole values); the page turns that into
//! the same commands as the steppers.

use chummer_core::calc::Sheet;
use chummer_core::character::Character;
use eframe::egui::{self, Pos2, Sense, Shape, Stroke, Ui, Vec2};

use crate::theme;

/// The axes, around from the top: body, agility, reaction, strength
/// (physical), then willpower, logic, intuition, charisma (mental), and the
/// special attribute the character has. Edge is left out: it is luck, not
/// a capability, and its small range would read as a dent.
pub const ORDER: [&str; 8] = ["BOD", "AGI", "REA", "STR", "WIL", "LOG", "INT", "CHA"];

/// One axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    pub name: String,
    pub natural: i32,
    pub augmented: i32,
    pub min: i32,
    pub max: i32,
    pub aug_max: i32,
    /// The values before the previewed purchase (natural, augmented).
    pub before: Option<(i32, i32)>,
    /// The maximum before the previewed purchase, when it changes (a
    /// quality that raises a maximum): the old ring, dashed.
    pub before_max: Option<i32>,
    /// Dragging may go from .. to (inclusive); `None`: not draggable.
    pub drag: Option<(i32, i32)>,
    /// What the next point costs ("14 karma", "1 point"), for the hover.
    pub next: String,
    /// The long name, for the hover.
    pub long: String,
    /// Shown instead of the number by the axis name (a priority letter).
    pub text: Option<String>,
}

/// The axes of a character from its sheet (`before`: an earlier sheet,
/// shown as the dashed outline).
pub fn axes(ch: &Character, sheet: &Sheet, before: Option<&Sheet>) -> Vec<Axis> {
    let special = ["MAG", "RES", "DEP"].into_iter().filter(|n| chummer_core::attributes::shown(ch, n, false));
    ORDER
        .into_iter()
        .chain(special)
        .filter_map(|n| {
            let v = sheet.attr_values(n)?;
            if v.total_max <= 0 {
                return None;
            }
            let was = before.and_then(|s| s.attr_values(n));
            let b = was.map(|b| (b.value, b.total)).filter(|b| *b != (v.value, v.total));
            let before_max = was.map(|b| b.total_max).filter(|m| *m != v.total_max && *m > 0);
            Some(Axis { name: n.to_owned(), natural: v.value, augmented: v.total, min: v.total_min, max: v.total_max, aug_max: v.total_aug_max.max(v.total_max), before: b, before_max, drag: None, next: String::new(), long: n.to_owned(), text: None })
        })
        .collect()
}

/// The axes from saved totals: (name, total, metatype maximum), as a
/// roster entry or a saved character has them (no sheet worked out); the
/// special attributes when the character has a value in them.
pub fn saved_axes(saved: &[(String, i32, i32)]) -> Vec<Axis> {
    let find = |n: &str| saved.iter().find(|(name, _, _)| name == n);
    ORDER
        .iter()
        .filter_map(|n| find(n))
        .chain(["MAG", "RES", "DEP"].iter().filter_map(|n| find(n)).filter(|(_, v, _)| *v > 0))
        .filter(|(_, _, max)| *max > 0)
        .map(|(name, v, max)| Axis { name: name.clone(), natural: *v, augmented: *v, min: 1, max: *max, aug_max: *max, before: None, before_max: None, drag: None, next: String::new(), long: name.clone(), text: None })
        .collect()
}

/// The priorities as a pentagon: a letter's weight (A 5 … E 1) per
/// category, read only, labelled with the letters.
pub fn priority_axes(rows: &[(String, char)]) -> Vec<Axis> {
    rows.iter()
        .map(|(label, l)| {
            let v = 5 - (*l as i32 - 'A' as i32).clamp(0, 4);
            Axis { name: label.clone(), natural: v, augmented: v, min: 1, max: 5, aug_max: 5, before: None, before_max: None, drag: None, next: String::new(), long: label.clone(), text: Some(l.to_string()) }
        })
        .collect()
}

/// What a frame of the radar asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// A vertex dragged to this natural value (snapped; once per change).
    Drag { axis: usize, value: i32 },
    /// The drag ended.
    Release { axis: usize },
}

/// The ring's share of the radius (augmented values reach past it).
const RING: f32 = 0.7;

/// Draw the radar in a square of `size`. `labels`: the axis names and
/// values around it (off for thumbnails). Returns what a drag asked.
pub fn show(ui: &mut Ui, id: impl std::hash::Hash, axes: &[Axis], size: f32, labels: bool) -> Option<Event> {
    let ws = theme::ws(ui);
    let id = ui.id().with(("radar", id));
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let n = axes.len();
    if n < 3 || !ui.is_rect_visible(rect) {
        return None;
    }
    let c = rect.center();
    let radius = size / 2.0 - if labels { 36.0 } else { 3.0 };
    let ring = radius * RING;
    let dir = |i: usize| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / n as f32;
        Vec2::new(a.cos(), a.sin())
    };
    // A value's distance out (augmented ones past the ring, up to the edge).
    let at = |i: usize, v: f32| -> Pos2 {
        let ax = &axes[i];
        let t = (v / ax.max.max(1) as f32).clamp(0.0, 1.0 / RING);
        c + dir(i) * ring * t
    };
    if labels {
        // Where the interactive one is (the tests drag its vertices).
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("radar_geometry"), (c, ring, n)));
    }
    // Labels may reach a little past the square ("5 (7)").
    let painter = ui.painter().with_clip_rect(rect.expand(24.0).intersect(ui.clip_rect()));
    // Grid: the quarter rings, the spokes, the maximum ring.
    for k in 1..=3 {
        let f = k as f32 / 4.0;
        let pts: Vec<Pos2> = (0..n).map(|i| c + dir(i) * ring * f).collect();
        painter.add(Shape::closed_line(pts, Stroke::new(1.0_f32, ws.divider.gamma_multiply(0.7))));
    }
    for i in 0..n {
        painter.line_segment([c, c + dir(i) * ring], Stroke::new(1.0_f32, ws.divider.gamma_multiply(0.7)));
    }
    let max_ring: Vec<Pos2> = (0..n).map(|i| c + dir(i) * ring).collect();
    painter.add(Shape::closed_line(max_ring, Stroke::new(1.5_f32, ws.control)));

    // The values, eased toward their new numbers.
    let ease = |key: (&str, usize), v: i32| ui.ctx().animate_value_with_time(id.with(key), v as f32, 0.18);
    let natural: Vec<f32> = (0..n).map(|i| ease(("n", i), axes[i].natural)).collect();
    let augmented: Vec<f32> = (0..n).map(|i| ease(("a", i), axes[i].augmented)).collect();
    // Before the previewed purchase: dashed.
    // The maximum before the previewed purchase (it raised one): the old
    // ring, dashed, inside the new one.
    if axes.iter().any(|a| a.before_max.is_some()) {
        let pts: Vec<Pos2> = (0..n).map(|i| at(i, axes[i].before_max.unwrap_or(axes[i].max) as f32)).collect();
        let mut closed = pts.clone();
        closed.push(pts[0]);
        painter.extend(Shape::dashed_line(&closed, Stroke::new(1.4_f32, ws.muted), 4.0, 4.0));
    }
    if axes.iter().any(|a| a.before.is_some()) {
        let pts: Vec<Pos2> = (0..n).map(|i| at(i, axes[i].before.map_or(axes[i].augmented, |b| b.1) as f32)).collect();
        let mut closed = pts.clone();
        closed.push(pts[0]);
        painter.extend(Shape::dashed_line(&closed, Stroke::new(1.5_f32, ws.muted), 5.0, 4.0));
    }
    let nat_pts: Vec<Pos2> = (0..n).map(|i| at(i, natural[i])).collect();
    // Filled as a fan from the centre (the shape is not always convex).
    let fill = ws.primary.gamma_multiply(0.28);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, fill);
    for p in &nat_pts {
        mesh.colored_vertex(*p, fill);
    }
    for i in 0..n as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(nat_pts.clone(), Stroke::new(1.8_f32, ws.primary)));
    if (0..n).any(|i| axes[i].augmented != axes[i].natural) {
        let aug_pts: Vec<Pos2> = (0..n).map(|i| at(i, augmented[i])).collect();
        painter.add(Shape::closed_line(aug_pts, Stroke::new(1.5_f32, ws.accent.gamma_multiply(0.85))));
    }

    // Vertices: hover says what it is; a drag moves it (snapping).
    let drag_id = id.with("drag");
    let mut dragging: Option<usize> = ui.ctx().data(|d| d.get_temp(drag_id));
    let mut out = None;
    for i in 0..n {
        let ax = &axes[i];
        let p = nat_pts[i];
        let hit = egui::Rect::from_center_size(p, Vec2::splat(if labels { 18.0 } else { 0.0 }));
        let sense = if ax.drag.is_some() && labels { Sense::click_and_drag() } else { Sense::hover() };
        let r = ui.interact(hit, id.with(("v", i)), sense);
        let active = r.hovered() || r.dragged() || dragging == Some(i);
        // The snap pulse: a ring that grows and fades after each step.
        let pulse_id = id.with(("pulse", i));
        let since = ui.ctx().input(|inp| inp.time) - ui.ctx().data(|d| d.get_temp::<f64>(pulse_id)).unwrap_or(-10.0);
        if since < 0.3 {
            let f = (since / 0.3) as f32;
            painter.circle_stroke(p, 5.0 + 10.0 * f, Stroke::new(1.5_f32, ws.primary.gamma_multiply(1.0 - f)));
            ui.ctx().request_repaint();
        }
        if labels {
            painter.circle(p, if active { 6.0 } else { 3.5 }, if ax.drag.is_some() { ws.primary } else { ws.muted }, Stroke::new(1.5_f32, ws.ground));
        }
        if labels && r.hovered() && !r.dragged() {
            let mut tip = format!("{}\n{} natural · {} augmented · {} maximum", ax.long, ax.natural, ax.augmented, ax.max);
            if !ax.next.is_empty() {
                tip.push_str(&format!("\nNext point: {}", ax.next));
            }
            if ax.drag.is_some() {
                tip.push_str("\nDrag out or in to change it");
            }
            r.clone().on_hover_text(tip);
        }
        if let (Some((lo, hi)), true) = (ax.drag, r.dragged()) {
            dragging = Some(i);
            if let Some(pos) = r.interact_pointer_pos() {
                let along = (pos - c).dot(dir(i)) / ring * ax.max as f32;
                let v = (along.round() as i32).clamp(lo, hi);
                if v != ax.natural {
                    let now = ui.ctx().input(|inp| inp.time);
                    ui.ctx().data_mut(|d| d.insert_temp(pulse_id, now));
                    out = Some(Event::Drag { axis: i, value: v });
                }
            }
            r.on_hover_cursor(egui::CursorIcon::Grabbing);
        } else if r.drag_stopped() {
            dragging = None;
            out = Some(Event::Release { axis: i });
        } else if ax.drag.is_some() && r.hovered() {
            r.on_hover_cursor(egui::CursorIcon::Grab);
        }
        // The name and value, outside the ring.
        if labels {
            let lp = c + dir(i) * (radius + 18.0);
            let color = if active { ws.text } else { ws.muted };
            let value = match &ax.text {
                Some(t) => t.clone(),
                None if ax.augmented != ax.natural => format!("{} ({})", ax.natural, ax.augmented),
                None => ax.natural.to_string(),
            };
            painter.text(lp - Vec2::new(0.0, 6.0), egui::Align2::CENTER_CENTER, &ax.name, egui::FontId::proportional(10.5), color);
            painter.text(lp + Vec2::new(0.0, 6.0), egui::Align2::CENTER_CENTER, value, egui::FontId::monospace(11.0), if ax.augmented > ax.natural { ws.accent } else { ws.text });
        }
    }
    ui.ctx().data_mut(|d| match dragging {
        Some(i) => d.insert_temp(drag_id, i),
        None => {
            d.remove_temp::<usize>(drag_id);
        }
    });
    out
}
