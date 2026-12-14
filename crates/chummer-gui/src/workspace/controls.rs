//! The app's toolbar controls: one family with one height, gap and corner
//! radius, so rows of them line up wherever they are used. The rules for
//! cards, type and text (R1–R14) are in docs/design/ui-guidelines.md; their
//! primitives are in `widgets` (`Role`, `status_pill`, `card_meta`).
//!
//! Which control for what:
//! - [`tabs`]: switch between views of a panel (an underline marks the
//!   view shown). Views, not values.
//! - `widgets::segmented`: pick one value of a small setting (dark/light,
//!   a mode) where every choice is worth seeing at once.
//! - [`filter_menu`]: narrow a list. Filters are changed now and then, so
//!   they sit behind one button; the button shows when a filter is on.
//! - [`search_toggle`]: a search that is an icon until clicked (or while
//!   it holds text); it opens to the right over the free room.
//! - [`tool_button`]: an icon action; its tooltip says what it does.
//! - [`toolbar`]: a row of these, exactly [`H`] tall.
//! - [`submenu`]: a menu inside a menu; long ones scroll, so they open on
//!   whichever side has room instead of covering their parent.
//! - [`tip`]: a tooltip for a row or card that holds other controls: it
//!   shows only when no control inside the row is under the pointer, so
//!   two tooltips never stack on each other.

use eframe::egui::{self, Color32, CornerRadius, FontId, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::icons;
use crate::theme;

/// Height of every toolbar control.
pub const H: f32 = 26.0;
/// Room between controls in a row.
pub const GAP: f32 = 6.0;
/// Corner radius of control frames.
pub const RADIUS: u8 = 6;

/// An animated switch between 0 and 1 (`on`) over `secs`: settled at
/// once while animations are off (tests, screenshots).
pub fn animate(ctx: &egui::Context, id: impl std::hash::Hash, on: bool, secs: f32) -> f32 {
    if crate::dice_anim::still() {
        return if on { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time(egui::Id::new(id), on, secs)
}

/// A row of controls, exactly [`H`] tall, centred vertically.
pub fn toolbar<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(egui::vec2(width, H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_height(H);
        ui.spacing_mut().item_spacing = egui::vec2(GAP, 0.0);
        add(ui)
    })
    .inner
}

/// An icon action, [`H`] square, with its tooltip.
pub fn tool_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    super::widgets::icon_button(ui, glyph, H).on_hover_text(tip)
}

/// Tabs: the labels in a row, the one shown underlined, a rule across the
/// whole width under them. Returns the tab clicked.
pub fn tabs(ui: &mut Ui, items: &[&str], selected: usize) -> Option<usize> {
    let ws = theme::ws(ui);
    let font = FontId::proportional(12.5);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, H + 2.0), Sense::hover());
    let painter = ui.painter_at(rect.expand(1.0));
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, ws.divider));
    let mut x = rect.left();
    let mut clicked = None;
    for (i, label) in items.iter().enumerate() {
        let on = i == selected;
        let galley = ui.painter().layout_no_wrap((*label).to_owned(), if on { super::widgets::bold(12.5) } else { font.clone() }, Color32::PLACEHOLDER);
        let w = galley.size().x + 16.0;
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, H));
        let resp = ui.interact(r, ui.id().with(("tabs", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let color = if on || resp.hovered() { ws.text } else { ws.muted };
        painter.galley(r.center() - galley.size() / 2.0, galley, color);
        if on {
            let bar = egui::Rect::from_min_max(egui::pos2(r.left() + 6.0, rect.bottom() - 2.0), egui::pos2(r.right() - 6.0, rect.bottom()));
            painter.rect_filled(bar, CornerRadius::same(1), ws.primary);
        } else if resp.hovered() {
            painter.hline((r.left() + 6.0)..=(r.right() - 6.0), rect.bottom() - 1.0, Stroke::new(2.0_f32, ws.divider));
        }
        if resp.clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    clicked
}

/// A search that is a magnifier button until clicked; it then opens to
/// the right (up to `max_width`) as a field. It stays open while it
/// holds text; Escape clears and closes it. Returns the field's response
/// when open (`changed` when the text changed).
pub fn search_toggle(ui: &mut Ui, id: impl std::hash::Hash, text: &mut String, hint: &str, max_width: f32) -> Option<Response> {
    let ws = theme::ws(ui);
    let id = egui::Id::new(id);
    let field_id = id.with("field");
    let focused = ui.memory(|m| m.has_focus(field_id));
    // Open while it holds text or has the focus; a click opens it (the
    // focus arrives a frame later).
    let now = ui.input(|i| i.time);
    let clicked_at = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(f64::NEG_INFINITY);
    let open = !text.is_empty() || focused || now - clicked_at < 0.3;
    let t = animate(ui.ctx(), id.with("anim"), open, 0.14);
    if t <= 0.01 && !open {
        if tool_button(ui, icons::MAGNIFYING_GLASS, hint).clicked() {
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.memory_mut(|m| m.request_focus(field_id));
        }
        return None;
    }
    let w = H + (max_width.max(H) - H) * t;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, H), Sense::hover());
    let border = if focused { ws.primary } else { ws.control };
    ui.painter().rect(rect, CornerRadius::same(RADIUS), ws.well, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let glass = egui::Rect::from_min_size(rect.min, Vec2::splat(H));
    icons::paint(ui.painter(), glass, icons::MAGNIFYING_GLASS, 14.0, ws.muted);
    let clear_w = if text.is_empty() { 0.0 } else { H - 4.0 };
    let field = egui::Rect::from_min_max(egui::pos2(glass.right() - 4.0, rect.top()), egui::pos2(rect.right() - clear_w - 2.0, rect.bottom()));
    let resp = ui
        .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
            ui.add_sized(field.size(), egui::TextEdit::singleline(text).id(field_id).hint_text(hint).frame(false).margin(egui::Margin::symmetric(2, 5)).vertical_align(egui::Align::Center))
        })
        .inner;
    if clear_w > 0.0 {
        let x = egui::Rect::from_min_size(egui::pos2(rect.right() - clear_w - 2.0, rect.top() + 2.0), Vec2::splat(H - 4.0));
        let r = ui.interact(x, id.with("clear"), Sense::click()).on_hover_text("Clear (Esc)");
        icons::paint(ui.painter(), x, icons::X, 12.0, if r.hovered() { ws.text } else { ws.muted });
        if r.clicked() {
            text.clear();
            ui.memory_mut(|m| m.request_focus(field_id));
        }
    }
    if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        text.clear();
        ui.memory_mut(|m| m.surrender_focus(field_id));
    }
    if !open {
        ui.ctx().request_repaint();
    }
    Some(resp)
}

/// The width [`filter_menu`] takes with `label` on (`None`: off).
pub fn filter_menu_width(ui: &Ui, label: Option<&str>) -> f32 {
    match label {
        None => H,
        Some(l) => ui.painter().layout_no_wrap(l.to_owned(), FontId::proportional(12.0), Color32::PLACEHOLDER).size().x + H + 6.0,
    }
}

/// A filter button with a menu of `options` (value, label). Plain while
/// `current` is `default`; with another filter on it shows that filter's
/// name in the accent colour. Returns true when the filter changed.
pub fn filter_menu<T: Copy + PartialEq>(ui: &mut Ui, current: &mut T, default: T, options: &[(T, String)], tip: &str) -> bool {
    let ws = theme::ws(ui);
    let on = *current != default;
    let label = options.iter().find(|(v, _)| v == current).map(|(_, l)| l.clone()).unwrap_or_default();
    let resp = if on {
        let galley = ui.painter().layout_no_wrap(label, FontId::proportional(12.0), ws.on_primary);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(galley.size().x + H + 6.0, H), Sense::click());
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), if resp.hovered() { ws.primary.gamma_multiply(0.85) } else { ws.primary });
        icons::paint(ui.painter(), egui::Rect::from_min_size(rect.min, Vec2::splat(H)), icons::FUNNEL_SIMPLE, 14.0, ws.on_primary);
        ui.painter().galley(egui::pos2(rect.left() + H - 2.0, rect.center().y - galley.size().y / 2.0), galley, ws.on_primary);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
    } else {
        tool_button(ui, icons::FUNNEL_SIMPLE, tip)
    };
    let mut changed = false;
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(140.0);
        for (v, l) in options {
            let checked = *v == *current;
            let text = RichText::new(format!("{}  {l}", if checked { icons::CHECK } else { "    " })).color(if checked { ws.text } else { ws.muted });
            if ui.add(egui::Button::new(text).frame(false).min_size(egui::vec2(ui.available_width(), 22.0))).clicked() {
                *current = *v;
                changed = true;
                ui.close();
            }
        }
    });
    changed
}

/// A submenu that scrolls when it is long (at most `max_rows` rows of
/// 22 points shown), so it fits beside its parent on one side or the
/// other and never covers it.
pub fn submenu<R>(ui: &mut Ui, label: impl Into<egui::WidgetText>, max_rows: usize, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let screen = ui.ctx().content_rect().height();
    let max_h = (max_rows as f32 * 22.0).min(screen * 0.7).max(120.0);
    ui.menu_button(label, |ui| egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, add).inner).inner
}

/// The tooltip of a row or card that holds other controls: shown only
/// while none of the controls inside it is under the pointer.
pub fn tip(resp: Response, text: impl Into<egui::WidgetText>) -> Response {
    let inner_hovered = resp.ctx.interaction_snapshot(|s| s.hovered.iter().chain(s.contains_pointer.iter()).copied().collect::<Vec<_>>());
    let covered = inner_hovered.into_iter().filter(|id| *id != resp.id).any(|id| resp.ctx.read_response(id).is_some_and(|r| r.sense.senses_click() && r.rect != resp.rect && resp.rect.contains_rect(r.rect)));
    if covered {
        resp
    } else {
        resp.on_hover_text(text)
    }
}

/// Width of a folded [`fold_picker`] list.
pub const STRIP: f32 = 30.0;

/// A list and what is picked in it, side by side, in `height`. Until
/// something is picked the list is `list_width` wide. Once picked it
/// folds into a strip (the choice written down it) and the detail takes
/// the room; hovering or clicking the strip slides the list out over the
/// detail again, and picking folds it. `list` draws the choices and
/// returns true when one was picked; `detail` gets the room left.
pub fn fold_picker(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    height: f32,
    picked: Option<&str>,
    list_width: f32,
    list: impl FnOnce(&mut Ui) -> bool,
    detail: impl FnOnce(&mut Ui),
) {
    let ws = theme::ws(ui);
    let id = egui::Id::new(id);
    let ctx = ui.ctx().clone();
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let mut peek = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let folded = picked.is_some() && !peek;
    let t_pick = animate(&ctx, id.with("picked"), picked.is_some(), 0.2);
    let t_fold = animate(&ctx, id.with("fold"), folded, 0.2);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    // The detail moves only when something is picked; a peek covers it.
    let detail_left = rect.left() + lerp(list_width, STRIP, t_pick) + GAP * 1.5;
    let detail_rect = egui::Rect::from_min_max(egui::pos2(detail_left, rect.top()), rect.max);
    // Child uis that do not grow the parent: the picker took its room.
    {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(detail_rect).id_salt(id.with("detail")));
        ui.set_clip_rect(detail_rect.intersect(ui.clip_rect()));
        detail(&mut ui);
    }
    let list_rect = egui::Rect::from_min_size(
        rect.min,
        egui::vec2(lerp(list_width, STRIP, t_fold), height),
    );
    // Drawn after the detail: on top of it while it slides out.
    let painter = ui.painter_at(list_rect.expand(8.0));
    if t_pick > 0.0 && t_fold < 1.0 && picked.is_some() {
        painter.rect_filled(
            list_rect.translate(egui::vec2(0.0, 4.0)).expand(2.0),
            CornerRadius::same(RADIUS),
            Color32::from_black_alpha((60.0 * (1.0 - t_fold)) as u8),
        );
    }
    painter.rect(
        list_rect,
        CornerRadius::same(RADIUS),
        ws.well,
        Stroke::new(1.0_f32, ws.divider),
        StrokeKind::Inside,
    );
    let block = ui.interact(list_rect, id.with("block"), Sense::hover());
    let mut chose = false;
    if t_fold > 0.6 {
        // The strip: the choice written top to bottom.
        let hover = block.hovered();
        if hover {
            painter.rect_filled(list_rect.shrink(1.0), CornerRadius::same(RADIUS), ws.hover);
        }
        icons::paint(
            &painter,
            egui::Rect::from_min_size(list_rect.min, Vec2::splat(STRIP)),
            icons::CARET_DOUBLE_RIGHT,
            13.0,
            ws.muted,
        );
        if let Some(p) = picked {
            let galley = painter.layout_no_wrap(p.to_owned(), super::widgets::bold(12.5), ws.text);
            // Turned a quarter clockwise: it runs down, its height to the left.
            let pos = egui::pos2(
                list_rect.center().x + galley.size().y / 2.0,
                list_rect.top() + STRIP + 4.0,
            );
            let clip = painter.with_clip_rect(list_rect.shrink(2.0));
            clip.add(
                egui::epaint::TextShape::new(pos, galley, ws.text)
                    .with_angle(std::f32::consts::FRAC_PI_2),
            );
        }
        let hovered_long = hover && ui.input(|i| i.pointer.time_since_last_movement()) > 0.15;
        if block.clone().interact(Sense::click()).clicked() || hovered_long {
            peek = true;
        }
        if hover {
            ctx.request_repaint_after(std::time::Duration::from_millis(160));
        }
        block.on_hover_cursor(egui::CursorIcon::PointingHand);
    } else {
        {
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect.shrink(4.0)).id_salt(id.with("list")));
            ui.set_clip_rect(list_rect.shrink(1.0).intersect(ui.clip_rect()));
            egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink(false).show(&mut ui, |ui| chose = list(ui));
        }
        // A peek ends when the pointer leaves the list (or on a pick).
        let inside = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| list_rect.expand(6.0).contains(p));
        if peek && (chose || (!inside && t_fold < 0.05)) {
            peek = false;
        }
    }
    if chose {
        peek = false;
    }
    ui.data_mut(|d| d.insert_temp(id, peek));
}

/// Sections (a heading and its lines) flowed into as many columns of at
/// least `min_col` as fit, top to bottom then left to right, each
/// section kept whole.
pub fn flow_sections(ui: &mut Ui, sections: &[(String, Vec<String>)], min_col: f32) {
    let ws = theme::ws(ui);
    let width = ui.available_width();
    let cols = ((width + GAP * 2.0) / (min_col + GAP * 2.0))
        .floor()
        .max(1.0) as usize;
    let total: usize = sections.iter().map(|(_, l)| l.len() + 1).sum();
    let per = total.div_ceil(cols).max(1);
    let mut columns: Vec<Vec<&(String, Vec<String>)>> = vec![Vec::new(); cols];
    let (mut c, mut used) = (0, 0);
    for s in sections {
        let n = s.1.len() + 1;
        if used > 0 && used + n > per && c + 1 < cols {
            c += 1;
            used = 0;
        }
        columns[c].push(s);
        used += n;
    }
    // A little short of the room, so the columns never widen the window.
    let col_w = ((width - 2.0 - GAP * 2.0 * (cols as f32 - 1.0)) / cols as f32).floor();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP * 2.0;
        for col in columns {
            ui.allocate_ui_with_layout(
                egui::vec2(col_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (head, lines) in col {
                        ui.label(super::widgets::overline(head, &ws));
                        for l in lines {
                            ui.add(
                                egui::Label::new(RichText::new(l).size(12.5).color(ws.text)).wrap(),
                            );
                        }
                        ui.add_space(6.0);
                    }
                },
            );
        }
    });
}

/// A folded panel: a strip `rect` with an icon and `label` written down
/// it. Click it to open the panel again (`tip` says so).
pub fn strip(ui: &mut Ui, rect: egui::Rect, id: impl std::hash::Hash, glyph: &str, label: &str, tip: &str) -> Response {
    let ws = theme::ws(ui);
    let resp = ui.interact(rect, egui::Id::new(id), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(rect);
    p.rect(rect, CornerRadius::same(RADIUS), if resp.hovered() { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
    let top = egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 6.0), egui::vec2(rect.width(), STRIP));
    icons::paint(&p, top, glyph, 15.0, ws.accent);
    icons::paint(&p, top.translate(egui::vec2(0.0, STRIP - 6.0)), icons::CARET_DOUBLE_RIGHT, 12.0, ws.muted);
    let galley = p.layout_no_wrap(label.to_owned(), super::widgets::bold(12.5), ws.text);
    let pos = egui::pos2(rect.center().x + galley.size().y / 2.0, rect.top() + 2.0 * STRIP + 6.0);
    p.add(egui::epaint::TextShape::new(pos, galley, ws.text).with_angle(std::f32::consts::FRAC_PI_2));
    resp
}

/// The content of a resizable panel, laid out in exactly the room the
/// panel has: what is inside can never widen it. (A resizable egui panel
/// keeps the width its content took, so a row a fraction of a pixel too
/// wide on a scaled display grows the panel frame after frame.)
pub fn contain<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let r = add(&mut child);
    ui.allocate_rect(rect, Sense::hover());
    r
}
