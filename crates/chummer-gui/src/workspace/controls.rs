//! The app's toolbar controls: one family with one height, gap and corner
//! radius, so rows of them line up wherever they are used.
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
    let mut open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false)) || !text.is_empty() || focused;
    let t = ui.ctx().animate_bool_with_time(id.with("anim"), open, 0.14);
    if t <= 0.01 && !open {
        if tool_button(ui, icons::MAGNIFYING_GLASS, hint).clicked() {
            ui.data_mut(|d| d.insert_temp(id, true));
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
        open = false;
        ui.memory_mut(|m| m.surrender_focus(field_id));
    } else {
        open = !(resp.lost_focus() && text.is_empty());
    }
    ui.data_mut(|d| d.insert_temp(id, open));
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
