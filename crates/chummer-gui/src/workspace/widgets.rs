//! Workspace widgets, drawn as in the owner's approved mockups:
//! buttons, badges, the sidebar entry, cards, budget chips, the
//! dark/light switch, a check box, and the condition monitor and Edge
//! boxes of the Play screen. Colours come from [`crate::theme::ws`].
//!
//! Poppable panels (a card or inspector section with a pop-out button)
//! are in [`super::popout`].

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::icons;
use crate::theme::{self, Badge, WsPalette};

/// Who sees an item: the one chip (see [`super::share`]).
pub use super::share::{self, visibility_chip, Share, Words};

/// The semibold face at `size`.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(theme::BOLD.into()))
}

/// Run `add` and clip what it paints on this layer to `rect`. Classic
/// pages put panels inside the page, and a panel clips to its own rect:
/// a row too wide for the page would otherwise paint over the inspector.
pub fn clip_to<R>(ui: &mut Ui, rect: egui::Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layer = ui.layer_id();
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    let r = add(ui);
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx();
        for i in start.0..end.0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| s.clip_rect = s.clip_rect.intersect(rect));
        }
    });
    r
}

/// Small uppercase caption ("BUILD", "ATTRIBUTE PTS").
pub fn overline(text: &str, ws: &WsPalette) -> RichText {
    RichText::new(text.to_uppercase()).font(font(Role::Overline)).color(ws.muted)
}

/// Monospace value text.
pub fn mono(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::monospace(size)).color(color)
}

/// The height of a control on a page or in a card: text field, stepper,
/// drop-down, button (R48). A toolbar's are [`super::controls::H`].
pub const CONTROL_H: f32 = 24.0;

/// Mark this `ui`'s left and right edges as the content's: a frameless
/// button that starts (or, from the right, ends) there puts its ink on the
/// edge, as the text and cards above and below it do, and only its hover
/// fill goes past it (R48). [`heading`] and [`cell`] mark theirs.
pub fn flush(ui: &Ui) {
    let edges = ui.max_rect().x_range();
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("ws_flush"), (pass, edges)));
}

/// Take `size` for a frameless button whose ink is `pad` inside it: at a
/// [`flush`] edge the room taken is the ink's.
fn allocate_flush(ui: &mut Ui, size: Vec2, pad: f32) -> (egui::Rect, Response) {
    let from_right = ui.layout().prefer_right_to_left();
    let at = if from_right { ui.cursor().right() } else { ui.cursor().left() };
    let now = ui.ctx().cumulative_pass_nr();
    // (Laid out from the right, the first thing of a row is on the edge.)
    let first = from_right && (ui.max_rect().right() - at).abs() < 0.5;
    let flush = first || ui.ctx().data(|d| d.get_temp::<(u64, egui::Rangef)>(egui::Id::new("ws_flush"))).is_some_and(|(pass, e)| pass == now && (if from_right { e.max } else { e.min } - at).abs() < 0.5);
    if !flush {
        return ui.allocate_exact_size(size, Sense::click());
    }
    let (ink, own) = ui.allocate_exact_size(egui::vec2(size.x - pad, size.y), Sense::hover());
    let rect = if from_right { egui::Rect::from_min_size(ink.min, size) } else { egui::Rect::from_min_size(ink.min - egui::vec2(pad, 0.0), size) };
    // (Its own id: a second, unfocusable widget with it takes the keys away.)
    let resp = ui.interact(rect, own.id.with("ink"), Sense::click());
    (rect, resp)
}

/// A square, frameless icon button (`size` 22, 24 or 26). Add the tooltip
/// with `on_hover_text` (`on_disabled_hover_text` when disabled).
pub fn icon_button(ui: &mut Ui, glyph: &str, size: f32) -> Response {
    let ws = theme::ws(ui);
    let ink = (size * 0.58).round();
    // (A row of icons starts where it did: only its end is on the edge.)
    let (rect, resp) = if ui.layout().prefer_right_to_left() { allocate_flush(ui, Vec2::splat(size), ((size - ink) / 2.0).round()) } else { ui.allocate_exact_size(Vec2::splat(size), Sense::click()) };
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hovered = enabled && resp.hovered();
        if hovered {
            ui.painter().rect_filled(rect, CornerRadius::same(5), ws.hover);
        }
        let color = if !enabled { ws.muted.gamma_multiply(0.45) } else if hovered { ws.text } else { ws.muted };
        icons::paint(ui.painter(), rect, glyph, ink, color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An [`icon_button`] that shows whether what it opens is shown (the
/// selection colour behind it, the accent on the glyph).
pub fn icon_toggle(ui: &mut Ui, glyph: &str, on: bool, size: f32) -> Response {
    let ws = theme::ws(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        if on {
            ui.painter().rect_filled(rect, CornerRadius::same(5), ws.selection);
        } else if hovered {
            ui.painter().rect_filled(rect, CornerRadius::same(5), ws.hover);
        }
        let color = if on { ws.accent } else if hovered { ws.text } else { ws.muted };
        icons::paint(ui.painter(), rect, glyph, (size * 0.58).round(), color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Looks of [`button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Filled with `primary`: the main action.
    Primary,
    /// A raised button with a divider border.
    Secondary,
    /// Text only until hovered.
    Ghost,
    /// Accent text and a primary outline ("Next: Qualities").
    Outline,
    /// Text only, in the error colour: a destructive action (Delete).
    Danger,
}

/// The width [`button`] takes: reserve it before laying out the rest.
pub fn button_width(ui: &Ui, glyph: Option<&str>, text: &str, height: f32) -> f32 {
    let icon_w = if glyph.is_some() { 20.0 } else { 0.0 };
    (20.0 + icon_w + text_width(ui, text, &FontId::proportional(if height <= 22.0 { 11.5 } else { 12.0 }))).ceil()
}

/// The width of `text` on one line.
pub fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER).size().x
}

/// `text` as far as it fits in `width`, ending in "…" when it is cut
/// (show it whole on hover then, R30).
pub fn fit_text(ui: &Ui, text: &str, font: &FontId, width: f32) -> String {
    if text_width(ui, text, font) <= width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let t = format!("{}…", chars.iter().collect::<String>().trim_end());
        if text_width(ui, &t, font) <= width {
            return t;
        }
    }
    "…".to_owned()
}

/// A text button with an optional leading icon, `height` 22–28.
pub fn button(ui: &mut Ui, glyph: Option<&str>, text: &str, look: Look, height: f32) -> Response {
    let ws = theme::ws(ui);
    let size = if height <= 22.0 { 11.5 } else { 12.0 };
    let font = if look == Look::Primary { bold(size) } else { FontId::proportional(size) };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let icon_w = if glyph.is_some() { 14.0 + 6.0 } else { 0.0 };
    let pad = 10.0;
    let size = egui::vec2((pad * 2.0 + icon_w + galley.size().x).ceil(), height);
    let (rect, resp) = if matches!(look, Look::Ghost | Look::Danger) { allocate_flush(ui, size, pad) } else { ui.allocate_exact_size(size, Sense::click()) };
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hovered = enabled && resp.hovered();
        // Disabled: a flat button with muted text, readable (a faded
        // primary fill hides its own label).
        let (fill, stroke, color) = match look {
            _ if !enabled => (if look == Look::Ghost { Color32::TRANSPARENT } else { ws.raised }, if look == Look::Ghost { Stroke::NONE } else { Stroke::new(1.0_f32, ws.divider) }, ws.muted),
            Look::Primary => (if hovered { ws.primary.gamma_multiply(0.9) } else { ws.primary }, Stroke::new(1.0_f32, ws.primary), ws.on_primary),
            Look::Secondary => (if hovered { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, if hovered { ws.control } else { ws.divider }), ws.text),
            Look::Ghost => (if hovered { ws.hover } else { Color32::TRANSPARENT }, Stroke::NONE, if hovered { ws.text } else { ws.muted }),
            Look::Outline => (if hovered { ws.selection } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, ws.primary), ws.accent),
            Look::Danger => (if hovered { ws.error.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::NONE, ws.error),
        };
        let alpha = 1.0;
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(5), fill.gamma_multiply(alpha), Stroke::new(stroke.width, stroke.color.gamma_multiply(alpha)), StrokeKind::Inside);
        let mut x = rect.left() + pad;
        if let Some(g) = glyph {
            icons::paint(painter, egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), Vec2::splat(14.0)), g, 14.0, color.gamma_multiply(alpha));
            x += icon_w;
        }
        painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, color.gamma_multiply(alpha));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An inbuilt button switch: an icon-only on/off part joined to the side
/// of a button or a field (Free and Ignore availability by Add, the fit
/// filters by the catalog search). On: the selection fill, the accent
/// icon and a primary border; `usable` false greys it out.
pub struct InbuiltSwitch<'a> {
    pub on: &'a mut bool,
    pub glyph: &'static str,
    pub tip: String,
    pub usable: bool,
}

/// A primary button with inbuilt switches on its right, as one control:
/// the switches set how the action is done before it is clicked (they
/// stay usable while the action is disabled). Returns the action's
/// response.
pub fn split_button(ui: &mut Ui, glyph: &str, text: &str, enabled: bool, parts: &mut [InbuiltSwitch<'_>], height: f32) -> Response {
    split_button_as(ui, Look::Primary, glyph, text, enabled, parts, height)
}

/// The width of a [`split_button_as`] with `n` switches.
pub fn split_button_width(ui: &Ui, look: Look, text: &str, n: usize, height: f32) -> f32 {
    let font = if look == Look::Primary { bold(12.0) } else { FontId::proportional(12.0) };
    (10.0 * 2.0 + 20.0 + text_width(ui, text, &font)).ceil() + (height + 2.0) * n as f32
}

/// [`split_button`] as a primary or a secondary button.
pub fn split_button_as(ui: &mut Ui, look: Look, glyph: &str, text: &str, enabled: bool, parts: &mut [InbuiltSwitch<'_>], height: f32) -> Response {
    let ws = theme::ws(ui);
    let r = 5;
    let primary = look == Look::Primary;
    let font = if primary { bold(12.0) } else { FontId::proportional(12.0) };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let width = split_button_width(ui, look, text, 0, height);
    let part_w = height + 2.0;
    // The whole control in one piece, laid out left to right inside it
    // (in a right-to-left row, separate pieces would land reversed).
    let (whole, own) = ui.allocate_exact_size(egui::vec2(width + part_w * parts.len() as f32, height), Sense::hover());
    let rect = egui::Rect::from_min_size(whole.min, egui::vec2(width, height));
    let resp = ui.interact(rect, own.id.with("split_main"), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let (fill, edge, color) = match (enabled, primary) {
        (false, _) => (ws.raised, ws.divider, ws.muted),
        (true, true) => (if hovered { ws.primary.gamma_multiply(0.9) } else { ws.primary }, ws.primary, ws.on_primary),
        (true, false) => (if hovered { ws.hover } else { ws.raised }, if hovered { ws.control } else { ws.divider }, ws.text),
    };
    let left = if parts.is_empty() { CornerRadius::same(r) } else { CornerRadius { nw: r, sw: r, ne: 0, se: 0 } };
    let p = ui.painter();
    p.rect(rect, left, fill, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    icons::paint(p, egui::Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.center().y - 7.0), Vec2::splat(14.0)), glyph, 14.0, color);
    p.galley(egui::pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0), galley, color);
    let strip = egui::Rect::from_min_max(egui::pos2(rect.right(), rect.top()), whole.max);
    switch_strip(ui, &even(strip, parts.len()), own.id, parts, &[], false);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Inbuilt switches on the right of a field or button that has square
/// right corners; `height` is the field's. They take `height + 2` each.
pub fn inbuilt_switches(ui: &mut Ui, parts: &mut [InbuiltSwitch<'_>], height: f32) {
    let (rect, own) = ui.allocate_exact_size(egui::vec2((height + 2.0) * parts.len() as f32, height), Sense::hover());
    switch_strip(ui, &even(rect, parts.len()), own.id, parts, &[], false);
}

/// `rect` cut into `n` equal parts, left to right.
fn even(rect: egui::Rect, n: usize) -> Vec<egui::Rect> {
    let w = rect.width() / n.max(1) as f32;
    (0..n).map(|k| egui::Rect::from_min_size(egui::pos2(rect.left() + w * k as f32, rect.top()), egui::vec2(w, rect.height()))).collect()
}

/// Inbuilt switches chained on their own, as one rounded control, each
/// with its icon and `labels` word (the catalog's legality: one switch
/// per option). A chain has a row to itself, so it has room for words.
pub fn switch_chain(ui: &mut Ui, parts: &mut [InbuiltSwitch<'_>], labels: &[String], height: f32) {
    let widths: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.clone(), FontId::proportional(12.0), Color32::PLACEHOLDER).size().x + 14.0 + 6.0 + 22.0).collect();
    let (rect, own) = ui.allocate_exact_size(egui::vec2(widths.iter().sum(), height), Sense::hover());
    let mut x = rect.left();
    let rects: Vec<egui::Rect> = widths
        .iter()
        .map(|w| {
            let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(*w, height));
            x += w;
            r
        })
        .collect();
    switch_strip(ui, &rects, own.id, parts, labels, true);
}

/// The "All" of a pick list, beside its heading: lit while nothing is
/// picked (all shown); a click picks nothing again.
pub fn all_pill(ui: &mut Ui, text: &str, on: bool) -> Response {
    choice_box(ui, on, text)
}

/// The switches side by side in `rect`, left to right; the last one has
/// the rounded right corners, and the first the left ones when
/// `round_left`.
fn switch_strip(ui: &mut Ui, rects: &[egui::Rect], id: egui::Id, parts: &mut [InbuiltSwitch<'_>], labels: &[String], round_left: bool) {
    let ws = theme::ws(ui);
    let r = 5;
    let n = parts.len();
    for (k, t) in parts.iter_mut().enumerate() {
        let pr = rects[k];
        let presp = ui.interact(pr, id.with(("switch", k)), if t.usable { Sense::click() } else { Sense::hover() });
        let ph = t.usable && presp.hovered();
        let on = *t.on && t.usable;
        let fill = if on { ws.selection } else if ph { ws.hover } else { ws.raised };
        let stroke = if on { ws.primary } else { ws.divider };
        let left = if round_left && k == 0 { r } else { 0 };
        let right = if k + 1 == n { r } else { 0 };
        let corner = CornerRadius { nw: left, sw: left, ne: right, se: right };
        let p = ui.painter();
        p.rect(pr, corner, fill, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
        let ic = if !t.usable { ws.divider } else if on { ws.accent } else if ph { ws.text } else { ws.muted };
        match labels.get(k) {
            Some(l) => {
                let ink = if !t.usable { ws.divider } else if on || ph { ws.text } else { ws.muted };
                icons::paint(p, egui::Rect::from_min_size(egui::pos2(pr.left() + 11.0, pr.center().y - 7.0), Vec2::splat(14.0)), t.glyph, 14.0, ic);
                p.text(egui::pos2(pr.left() + 31.0, pr.center().y), Align2::LEFT_CENTER, l, FontId::proportional(12.0), ink);
            }
            None => icons::paint(p, pr, t.glyph, 14.0, ic),
        }
        let presp = presp.on_hover_text(&t.tip);
        if presp.clicked() {
            *t.on = !*t.on;
        }
        if t.usable {
            presp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
}

/// An issue count pill: warning or error colour.
pub fn badge(ui: &mut Ui, b: Badge) -> Response {
    let ws = theme::ws(ui);
    let fill = if b.error { ws.error } else { ws.warning };
    count_pill(ui, &b.count.to_string(), fill, ws.on_badge)
}

/// A small filled pill with `text` (badges, counts).
pub fn count_pill(ui: &mut Ui, text: &str, fill: Color32, ink: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), bold(10.5), ink);
    let w = (galley.size().x + 8.0).max(16.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 16.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    }
    resp
}

/// A rounded outline tag ("Low-light vision", "Wound modifier −1").
pub fn tag(ui: &mut Ui, text: &str, color: Color32, border: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(11.5), color);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(galley.size().x + 14.0, 18.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0_f32, border), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    resp
}

/// A keyboard key ("Ctrl K", "Esc", "↑").
pub fn kbd(ui: &mut Ui, text: &str) -> Response {
    let ws = theme::ws(ui);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::monospace(10.5), ws.muted);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(galley.size().x + 8.0, 16.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(rect, CornerRadius::same(3), ws.well, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ws.muted);
    }
    resp
}

/// One sidebar entry: icon, label, an issue badge; the current one is
/// highlighted with a bar on the left.
pub fn nav_item(ui: &mut Ui, selected: bool, glyph: &str, label: &str, badge: Option<Badge>) -> Response {
    let ws = theme::ws(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = resp.hovered();
        if selected {
            painter.rect_filled(rect, CornerRadius::same(5), ws.selection);
            let bar = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 5.0), egui::pos2(rect.left() + 2.0, rect.bottom() - 5.0));
            painter.rect_filled(bar, CornerRadius::same(1), ws.primary);
        } else if hovered {
            painter.rect_filled(rect, CornerRadius::same(5), ws.hover);
        }
        let icon_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + 12.0, rect.center().y - 7.0), Vec2::splat(14.0));
        icons::paint(painter, icon_rect, glyph, 14.0, if selected { ws.accent } else { ws.muted });
        let mut right = rect.right() - 8.0;
        if let Some(b) = badge {
            let text = b.count.to_string();
            let g = painter.layout_no_wrap(text, bold(10.5), ws.on_badge);
            let w = (g.size().x + 8.0).max(16.0);
            let pill = egui::Rect::from_min_size(egui::pos2(right - w, rect.center().y - 8.0), egui::vec2(w, 16.0));
            painter.rect_filled(pill, CornerRadius::same(8), if b.error { ws.error } else { ws.warning });
            painter.galley(pill.center() - g.size() / 2.0, g, ws.on_badge);
            right = pill.left() - 6.0;
        }
        let text_left = icon_rect.right() + 9.0;
        let font = FontId::proportional(12.5);
        let shown = fit_text(ui, label, &font, (right - text_left).max(10.0));
        let galley = painter.layout_no_wrap(shown.clone(), font, ws.text);
        painter.galley(egui::pos2(text_left, rect.center().y - galley.size().y / 2.0), galley, ws.text);
        if shown != label {
            return resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A group heading in the sidebar.
pub fn nav_heading(ui: &mut Ui, text: &str) {
    let ws = theme::ws(ui);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(overline(text, &ws));
    });
    ui.add_space(1.0);
}

/// A raised card (sections of a page).
pub fn card_frame(ws: &WsPalette) -> egui::Frame {
    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::same(12))
}

/// A card's title in the 13px semibold face.
pub fn title(text: &str, ws: &WsPalette) -> RichText {
    RichText::new(text).font(bold(13.0)).color(ws.text)
}

/// Tone of a [`budget_chip`] value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    /// Points left to spend.
    Warning,
    /// Over budget.
    Error,
}

/// One budget in the strip above the page: caption, value and, with
/// `fill`, a 2px bar (`fill` 0–1).
pub fn budget_chip(ui: &mut Ui, label: &str, value: &str, fill: Option<f32>, tone: Tone) -> Response {
    let ws = theme::ws(ui);
    let color = match tone {
        Tone::Normal => ws.text,
        Tone::Warning => ws.warning,
        Tone::Error => ws.error,
    };
    ui.allocate_ui_with_layout(egui::vec2(78.0, 36.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_width(78.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(overline(label, &ws)).extend());
        ui.add(egui::Label::new(mono(value, 12.5, color)).extend());
        if let Some(f) = fill {
            let w = ui.min_rect().width().max(78.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 2.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(1), ws.divider);
            let bar = match tone {
                Tone::Normal => ws.primary,
                Tone::Warning => ws.warning,
                Tone::Error => ws.error,
            };
            let mut r = rect;
            r.set_width(rect.width() * f.clamp(0.0, 1.0));
            ui.painter().rect_filled(r, CornerRadius::same(1), bar);
        }
    })
    .response
}

/// The width a [`budget_chip`] (or [`budget_chip_after`] with `after`)
/// takes.
pub fn budget_chip_width(ui: &Ui, label: &str, value: &str, after: Option<&str>) -> f32 {
    let p = ui.painter();
    let w = |t: String, f: FontId| p.layout_no_wrap(t, f, Color32::PLACEHOLDER).size().x;
    let cap = w(label.to_uppercase(), FontId::proportional(10.5));
    let val = match after {
        Some(a) => w(value.to_owned(), FontId::monospace(12.5)) + 4.0 + w(icons::ARROW_RIGHT.to_owned(), FontId::proportional(10.0)) + 4.0 + w(a.to_owned(), FontId::monospace(12.5)),
        None => w(value.to_owned(), FontId::monospace(12.5)),
    };
    cap.max(val).max(78.0)
}

/// Which chips of the budget strip show in `room` points: all when they
/// fit; else the lowest `prio` ones go first (later ones first among
/// equals) until the rest and a "+N" button of `more` points fit, with
/// `gap` between them. The order is kept.
pub fn fit_chips(widths: &[f32], prio: &[u8], room: f32, gap: f32, more: f32) -> Vec<bool> {
    let total = |on: &[bool], extra: f32| -> f32 {
        let n = on.iter().filter(|o| **o).count();
        widths.iter().zip(on).filter(|(_, o)| **o).map(|(w, _)| *w).sum::<f32>() + gap * n.saturating_sub(1) as f32 + extra
    };
    let mut on = vec![true; widths.len()];
    if total(&on, 0.0) <= room {
        return on;
    }
    while on.iter().any(|o| *o) && total(&on, gap + more) > room {
        let victim = (0..widths.len()).filter(|i| on[*i]).min_by_key(|i| (prio.get(*i).copied().unwrap_or(0), std::cmp::Reverse(*i)));
        match victim {
            Some(i) => on[i] = false,
            None => break,
        }
    }
    on
}

/// A [`budget_chip`] with the value a purchase would leave: "2.35 → 2.15".
pub fn budget_chip_after(ui: &mut Ui, label: &str, value: &str, after: &str, fill: Option<f32>, tone: Tone) -> Response {
    let ws = theme::ws(ui);
    let mut job = egui::text::LayoutJob::default();
    let fmt = |font: FontId, color: Color32| egui::TextFormat { font_id: font, color, valign: egui::Align::Center, ..Default::default() };
    job.append(value, 0.0, fmt(FontId::monospace(12.5), ws.muted));
    job.append(icons::ARROW_RIGHT, 4.0, fmt(FontId::proportional(10.0), ws.muted));
    job.append(after, 4.0, fmt(FontId::monospace(12.5), ws.accent));
    ui.allocate_ui_with_layout(egui::vec2(78.0, 36.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_width(78.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(overline(label, &ws)).extend());
        ui.add(egui::Label::new(job).extend());
        if let Some(f) = fill {
            let w = ui.min_rect().width().max(78.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 2.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(1), ws.divider);
            let mut r = rect;
            r.set_width(rect.width() * f.clamp(0.0, 1.0));
            let bar = match tone {
                Tone::Normal => ws.primary,
                Tone::Warning => ws.warning,
                Tone::Error => ws.error,
            };
            ui.painter().rect_filled(r, CornerRadius::same(1), bar);
        }
    })
    .response
}

/// A segmented switch (the dark/light toggle, filters): returns the
/// index clicked. Items are text or an icon glyph, with a tooltip.
pub fn segmented(ui: &mut Ui, items: &[(&str, &str)], selected: usize, height: f32) -> Option<usize> {
    let ws = theme::ws(ui);
    let (font, widths) = segmented_layout(ui, items, height);
    let total = segmented_width_of(&widths);
    // Its own id: two switches in one place must not share segments.
    let (rect, own) = ui.allocate_exact_size(egui::vec2(total, height), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(6), ws.well, Stroke::new(1.0_f32, ws.control), StrokeKind::Inside);
    let mut clicked = None;
    // The same inset on every side: the selected segment sits evenly
    // inside the border.
    let mut x = rect.left() + SEG_PAD;
    for (i, (w, (t, tip))) in widths.iter().zip(items).enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top() + SEG_PAD), egui::vec2(*w, height - 2.0 * SEG_PAD));
        let resp = ui.interact(r, own.id.with(("segmented", i)), Sense::click()).on_hover_text(*tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = i == selected;
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(4), ws.primary);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(4), ws.hover);
        }
        let g = ui.painter().layout_no_wrap((*t).to_owned(), font.clone(), if on { ws.on_primary } else { ws.text });
        ui.painter().galley((r.center() - g.size() / 2.0).round(), g, ws.text);
        if resp.clicked() {
            clicked = Some(i);
        }
        x += w + SEG_GAP;
    }
    clicked
}

/// The inset of a segmented switch's segments, on every side.
const SEG_PAD: f32 = 2.0;
/// The room between segments.
const SEG_GAP: f32 = 2.0;

fn segmented_layout(ui: &Ui, items: &[(&str, &str)], height: f32) -> (FontId, Vec<f32>) {
    let inner = height - 2.0 * SEG_PAD;
    let font = FontId::proportional(if height <= 22.0 { 11.0 } else { 12.5 });
    let widths = items.iter().map(|(t, _)| (ui.painter().layout_no_wrap((*t).to_owned(), font.clone(), Color32::PLACEHOLDER).size().x + 14.0).max(inner + 4.0).round()).collect();
    (font, widths)
}

fn segmented_width_of(widths: &[f32]) -> f32 {
    widths.iter().sum::<f32>() + 2.0 * SEG_PAD + SEG_GAP * widths.len().saturating_sub(1) as f32
}

/// The width [`segmented`] takes: reserve it before laying out the rest.
pub fn segmented_width(ui: &Ui, items: &[(&str, &str)], height: f32) -> f32 {
    segmented_width_of(&segmented_layout(ui, items, height).1)
}

/// How tall [`check_box`] and [`choice_box`] are.
pub const CHECK_H: f32 = 20.0;
/// The room beside their words.
const CHECK_PAD: f32 = 6.0;

/// The width [`check_box`] takes (the same on and off).
pub fn check_box_width(ui: &Ui, label: &str) -> f32 {
    CHECK_H + if label.is_empty() { 0.0 } else { text_width(ui, label, &FontId::proportional(12.0)).ceil() + 2.0 * CHECK_PAD }
}

/// The app's on/off option (R40): one small box whose left end is the
/// check square, joined to its name; the square is empty when off, filled
/// with a check when on. Without a name, the square alone. The caller
/// flips the value on a click ([`check`] does it by itself).
pub fn check_box(ui: &mut Ui, on: bool, label: &str) -> Response {
    let ws = theme::ws(ui);
    let g = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.0), ws.text);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(check_box_width(ui, label), CHECK_H), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let line = if on || resp.hovered() { ws.primary } else { ws.control };
        let (square, rest) = rect.split_left_right_at_x(rect.left() + CHECK_H);
        let alone = label.is_empty();
        if !alone {
            let fill = if on { ws.selection } else if resp.hovered() { ws.hover } else { Color32::TRANSPARENT };
            p.rect_filled(rest, CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, fill);
        }
        let left = if alone { CornerRadius::same(4) } else { CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 } };
        p.rect_filled(square, left, if on { ws.primary } else { ws.well });
        if !alone {
            p.vline(square.right() - 0.5, rect.y_range().shrink(1.0), Stroke::new(1.0_f32, line));
            p.galley(egui::pos2(rest.left() + CHECK_PAD, rect.center().y - g.size().y / 2.0), g, ws.text);
        }
        p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, line), StrokeKind::Inside);
        if on {
            icons::paint(p, square, icons::CHECK, 12.0, ws.on_primary);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One of several to pick from, where they wrap or are not known ahead
/// (else [`segmented`]): [`check_box`] without its square, lit when it is
/// the one.
pub fn choice_box(ui: &mut Ui, on: bool, label: &str) -> Response {
    let ws = theme::ws(ui);
    let g = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x.ceil() + 2.0 * CHECK_PAD + 2.0, CHECK_H), Sense::click());
    let (fill, line, ink) = if on { (ws.selection, ws.primary, ws.accent) } else if resp.hovered() { (ws.hover, ws.primary, ws.text) } else { (Color32::TRANSPARENT, ws.control, ws.text) };
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, ink);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// [`check_box`] that flips `on` itself.
pub fn check(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let mut resp = check_box(ui, *on, label);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// A label and a monospace value on one 20px line.
pub fn stat_row(ui: &mut Ui, label: &str, value: &str, accent: bool) {
    let ws = theme::ws(ui);
    stat_row_color(ui, label, value, if accent { ws.accent } else { ws.text });
}

/// [`stat_row`] with the value in `color`.
pub fn stat_row_color(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    let ws = theme::ws(ui);
    ui.horizontal(|ui| {
        ui.set_min_height(20.0);
        ui.label(RichText::new(label).size(12.0).color(ws.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(mono(value, 12.5, color));
        });
    });
}

// ----- condition monitor and Edge -----

/// One damage track of a condition monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub label: String,
    pub color: Color32,
    pub boxes: i32,
    pub filled: i32,
    /// Boxes per wound modifier (the row length too); 0 for none (an
    /// A.I.'s Matrix track).
    pub threshold: i32,
}

/// What a click on the condition monitor asks for: the new number of
/// filled boxes of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmClick {
    Physical(i32),
    Stun(i32),
}

/// Filled boxes after clicking box `n` (1-based): fill up to it, or clear
/// it when it is the last filled one.
pub fn box_click(filled: i32, n: i32) -> i32 {
    if filled == n {
        n - 1
    } else {
        n
    }
}

/// Edge points left after clicking box `n` of the Edge boxes (filled =
/// available): an available box spends it and those after it, a spent one
/// regains up to it.
pub fn edge_click(available: i32, n: i32) -> i32 {
    if n <= available {
        n - 1
    } else {
        n
    }
}

const BOX: f32 = 22.0;
const GAP: f32 = 3.0;

/// One 22px box. `dashed` draws an empty overflow box.
fn damage_box(ui: &mut Ui, on: bool, color: Color32, marker: Option<String>, dashed: bool, tip: String) -> Response {
    let ws = theme::ws(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BOX), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = resp.hovered();
        if on {
            painter.rect(rect, CornerRadius::same(3), color, Stroke::new(1.0_f32, color), StrokeKind::Inside);
        } else if dashed {
            let r = rect.shrink(0.5);
            let edge = if hovered { color } else { ws.control };
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            for w in pts.windows(2) {
                painter.extend(egui::Shape::dashed_line(&[w[0], w[1]], Stroke::new(1.0_f32, edge), 3.0, 2.0));
            }
        } else {
            painter.rect(rect, CornerRadius::same(3), ws.well, Stroke::new(1.0_f32, if hovered { color } else { ws.control }), StrokeKind::Inside);
        }
        if let Some(m) = marker {
            painter.text(rect.center(), Align2::CENTER_CENTER, m, FontId::monospace(10.0), if on { ws.on_badge } else { ws.muted });
        }
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A grid of boxes `first..=last`, `per_row` to a row. `f(n)` gives each
/// box's (on, marker, dashed); returns the box clicked.
fn box_grid(ui: &mut Ui, first: i32, last: i32, per_row: i32, mut f: impl FnMut(i32) -> (bool, Option<String>, bool, String), color: Color32) -> Option<i32> {
    let mut clicked = None;
    let per_row = per_row.max(1);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        let mut n = first;
        while n <= last {
            ui.horizontal(|ui| {
                for k in n..(n + per_row).min(last + 1) {
                    let (on, marker, dashed, tip) = f(k);
                    if damage_box(ui, on, color, marker, dashed, tip).clicked() {
                        clicked = Some(k);
                    }
                }
            });
            n += per_row;
        }
    });
    clicked
}

/// Track header ("Physical 3/10") and its box grid; `overflow` boxes
/// follow under it (physical only).
fn track_column(ui: &mut Ui, t: &Track, overflow: Option<(i32, &str)>) -> Option<i32> {
    let ws = theme::ws(ui);
    let per_row = if t.threshold > 0 { t.threshold } else { 3 };
    let mut out = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(&t.label).font(bold(12.5)).color(t.color));
            ui.label(mono(format!("{}/{}", t.filled.min(t.boxes), t.boxes), 11.5, ws.muted));
        });
        let width = per_row as f32 * (BOX + GAP) - GAP;
        ui.set_min_width(width);
        let label = t.label.clone();
        out = box_grid(
            ui,
            1,
            t.boxes,
            per_row,
            |n| {
                let on = n <= t.filled;
                let marker = (t.threshold > 0 && n % t.threshold == 0).then(|| format!("−{}", n / t.threshold));
                let tip = match &marker {
                    Some(m) => format!("{label} {n} ({m})"),
                    None => format!("{label} {n}"),
                };
                (on, marker, false, tip)
            },
            t.color,
        )
        .map(|n| box_click(t.filled, n));
        if let Some((count, caption)) = overflow.filter(|(c, _)| *c > 0) {
            ui.add_space(2.0);
            ui.label(overline(caption, &ws));
            let base = t.boxes;
            let clicked = box_grid(ui, base + 1, base + count, per_row, |n| (n <= t.filled, None, true, format!("{caption} {}", n - base)), t.color);
            if let Some(n) = clicked {
                out = Some(box_click(t.filled, n));
            }
        }
    });
    out
}

/// The condition monitor of the Play screen: Physical and Stun side by
/// side as clickable boxes in rows of the wound threshold, a wound marker
/// in the last box of each row, and Physical's overflow boxes under it.
pub fn condition_monitor(ui: &mut Ui, id: impl std::hash::Hash, physical: &Track, stun: &Track, overflow: i32, overflow_label: &str) -> Option<CmClick> {
    let mut click = None;
    ui.push_id(id, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            if let Some(n) = track_column(ui, physical, Some((overflow, overflow_label))) {
                click = Some(CmClick::Physical(n));
            }
            if let Some(n) = track_column(ui, stun, None) {
                click = Some(CmClick::Stun(n));
            }
        });
    });
    click
}

/// Edge as square boxes up to the attribute: filled `primary` =
/// available, empty = spent. Returns the new number available.
pub fn edge_boxes(ui: &mut Ui, id: impl std::hash::Hash, total: i32, available: i32, tip: impl Fn(i32, bool) -> String) -> Option<i32> {
    let ws = theme::ws(ui);
    let mut out = None;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for n in 1..=total.max(0) {
                let on = n <= available;
                if damage_box(ui, on, ws.primary, None, false, tip(n, on)).clicked() {
                    out = Some(edge_click(available, n));
                }
            }
        });
    });
    out
}

// ----- the Play screen and the GM screen -----

/// A row of small damage boxes (`size` 14–16: a device's Matrix
/// condition monitor, a vehicle's damage track), `per_row` to a row.
/// `label` names a box in its tooltip. Returns the new number filled.
#[allow(clippy::too_many_arguments)]
pub fn small_track(ui: &mut Ui, id: impl std::hash::Hash, boxes: i32, filled: i32, per_row: i32, size: f32, color: Color32, label: &str) -> Option<i32> {
    let ws = theme::ws(ui);
    let mut out = None;
    ui.push_id(id, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(if size < 16.0 { 2.0 } else if size < TRACK_BOX { GAP } else { TRACK_GAP });
            // (Rows as tall as their boxes: the gap is the same both ways.)
            ui.spacing_mut().interact_size.y = size;
            let per_row = tens(per_row.max(1));
            let mut n = 1;
            while n <= boxes {
                ui.horizontal(|ui| {
                    for k in n..(n + per_row).min(boxes + 1) {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
                        let on = k <= filled;
                        let edge = if on || resp.hovered() { color } else { ws.control };
                        ui.painter().rect(rect, CornerRadius::same(2), if on { color } else { ws.well }, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
                        if resp.on_hover_text(format!("{label} {k}")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            out = Some(box_click(filled, k));
                        }
                    }
                });
                n += per_row;
            }
        });
    });
    out
}

/// A long track's rows hold ten boxes, so they count at a glance (20 are
/// two rows, not 9, 9 and 2): what is about ten is ten.
fn tens(per_row: i32) -> i32 {
    if (8..=12).contains(&per_row) { 10 } else { per_row }
}

/// The size of a [`track`] of `boxes`: two rows, as tall as a tile.
pub fn track_size(boxes: i32) -> Vec2 {
    let per_row = tens((boxes + 1) / 2).max(1).min(boxes.max(1)) as f32;
    egui::vec2(per_row * (TRACK_BOX + TRACK_GAP) - TRACK_GAP, TILE_H)
}

const TRACK_BOX: f32 = 20.0;
const TRACK_GAP: f32 = 4.0;

/// A condition monitor in a block: its boxes in two rows. Returns the
/// new count when a box was clicked.
pub fn track(ui: &mut Ui, id: impl std::hash::Hash, boxes: i32, filled: i32, color: Color32, tip: &str) -> Option<i32> {
    small_track(ui, id, boxes, filled, (boxes + 1) / 2, TRACK_BOX, color, tip)
}

/// Peer facts on one line without separators: each its own slot, with
/// room between them (R5). Wraps when narrow.
pub fn facts(ui: &mut Ui, parts: &[String], size: f32, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(12.0, 2.0);
        for p in parts.iter().filter(|p| !p.is_empty()) {
            ui.label(RichText::new(p).size(size).color(color));
        }
    });
}

/// A small rounded chip of text ("Firewall 4"), its own size, so a
/// wrapped row breaks between chips.
pub fn small_chip(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let ws = theme::ws(ui);
    let g = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(11.5), color);
    let (r, resp) = ui.allocate_exact_size(g.size() + Vec2::new(14.0, 4.0), Sense::hover());
    ui.painter().rect(r, CornerRadius::same(9), ws.well, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
    resp
}

/// A quick-roll tile: the label on the left, the pool in accent
/// monospace on the right; `height` 26 or 28.
pub fn roll_tile(ui: &mut Ui, label: &str, value: &str, width: f32, height: f32) -> Response {
    let ws = theme::ws(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(5), if hovered { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, if hovered { ws.control } else { ws.divider }), StrokeKind::Inside);
        let v = painter.layout_no_wrap(value.to_owned(), FontId::monospace(12.5), ws.accent);
        let vx = rect.right() - 9.0 - v.size().x;
        let font = FontId::proportional(if height <= 26.0 { 12.0 } else { 12.5 });
        let shown = fit_text(ui, label, &font, vx - 4.0 - (rect.left() + 9.0));
        let l = painter.layout_no_wrap(shown.clone(), font, ws.text);
        painter.galley(egui::pos2(rect.left() + 9.0, rect.center().y - l.size().y / 2.0), l, ws.text);
        painter.galley(egui::pos2(vx, rect.center().y - v.size().y / 2.0), v, ws.accent);
        if shown != label {
            return resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Rounds left in a weapon as 4×12 pips (filled = loaded).
pub fn ammo_pips(ui: &mut Ui, left: i32, total: i32) -> Response {
    let ws = theme::ws(ui);
    let n = total.max(0) as f32;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2((n * 6.0 - 2.0).max(0.0), 12.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        for k in 0..total.max(0) {
            let r = egui::Rect::from_min_size(egui::pos2(rect.left() + k as f32 * 6.0, rect.top()), egui::vec2(4.0, 12.0));
            if k < left {
                ui.painter().rect(r, CornerRadius::same(1), ws.primary, Stroke::new(1.0_f32, ws.primary), StrokeKind::Inside);
            } else {
                ui.painter().rect_stroke(r, CornerRadius::same(1), Stroke::new(1.0_f32, ws.control), StrokeKind::Inside);
            }
        }
    }
    resp
}

/// A small filled circle (online state), `size` 6 or 7.
pub fn dot(ui: &mut Ui, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
    resp
}

/// A 1px divider across the `ui` (`vertical`: a line `height` tall).
pub fn divider(ui: &mut Ui, vertical: Option<f32>) {
    let ws = theme::ws(ui);
    let size = match vertical {
        Some(h) => egui::vec2(1.0, h),
        None => egui::vec2(ui.available_width(), 1.0),
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, ws.divider);
}

/// A row of a list: `text` on the left, a muted monospace `value` on the
/// right, a line above (`height` 20–30).
pub fn list_row(ui: &mut Ui, text: &str, value: &str, height: f32, line: bool) -> Response {
    let ws = theme::ws(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let mut cut = false;
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if line {
            painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, ws.divider));
        }
        let v = painter.layout_no_wrap(value.to_owned(), FontId::monospace(11.5), ws.muted);
        let vx = rect.right() - v.size().x;
        let font = FontId::proportional(12.0);
        let shown = fit_text(ui, text, &font, vx - 6.0 - rect.left());
        cut = shown != text;
        let t = painter.layout_no_wrap(shown, font, ws.text);
        painter.galley(egui::pos2(rect.left(), rect.center().y - t.size().y / 2.0), t, ws.text);
        painter.galley(egui::pos2(vx, rect.center().y - v.size().y / 2.0), v, ws.muted);
    }
    if cut { resp.on_hover_text(text) } else { resp }
}

/// A [`button`] as wide as the `ui`, its icon and text centred.
pub fn wide_button(ui: &mut Ui, glyph: Option<&str>, text: &str, look: Look, height: f32) -> Response {
    let ws = theme::ws(ui);
    let size = if height <= 22.0 { 11.5 } else { 12.0 };
    let font = if look == Look::Primary { bold(size) } else { FontId::proportional(size) };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hovered = enabled && resp.hovered();
        // Disabled: flat with muted text, as [`button`].
        let (fill, stroke, color) = match look {
            _ if !enabled => (if look == Look::Ghost { Color32::TRANSPARENT } else { ws.raised }, if look == Look::Ghost { Color32::TRANSPARENT } else { ws.divider }, ws.muted),
            Look::Primary => (if hovered { ws.primary.gamma_multiply(0.9) } else { ws.primary }, ws.primary, ws.on_primary),
            Look::Secondary => (if hovered { ws.hover } else { ws.raised }, if hovered { ws.control } else { ws.divider }, ws.text),
            Look::Ghost => (if hovered { ws.hover } else { Color32::TRANSPARENT }, Color32::TRANSPARENT, if hovered { ws.text } else { ws.muted }),
            Look::Outline => (if hovered { ws.selection } else { Color32::TRANSPARENT }, ws.primary, ws.accent),
            Look::Danger => (if hovered { ws.error.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Color32::TRANSPARENT, ws.error),
        };
        let alpha = 1.0;
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(5), fill.gamma_multiply(alpha), Stroke::new(1.0_f32, stroke.gamma_multiply(alpha)), StrokeKind::Inside);
        let galley = painter.layout_no_wrap(text.to_owned(), font, color.gamma_multiply(alpha));
        let icon_w = if glyph.is_some() { 20.0 } else { 0.0 };
        let mut x = rect.center().x - (icon_w + galley.size().x) / 2.0;
        if let Some(g) = glyph {
            icons::paint(painter, egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), Vec2::splat(14.0)), g, 14.0, color.gamma_multiply(alpha));
            x += icon_w;
        }
        painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, color.gamma_multiply(alpha));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ----- item pages, catalog and home (added for the gear and home screens) -----

/// A number field with − and + buttons (the catalog's Rating): a
/// [`num_stepper`]. Returns the response of the value; `changed` when a
/// button, a drag or typing moved it.
pub fn rating_stepper(ui: &mut Ui, value: &mut i32, min: i32, max: i32, lower_tip: &str, raise_tip: &str) -> Response {
    let id = ui.next_auto_id();
    num_stepper(ui, id, value, min, max, lower_tip, raise_tip)
}

/// A thin horizontal rule in the divider colour.
pub fn rule(ui: &mut Ui) {
    let ws = theme::ws(ui);
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::ZERO, ws.divider);
}

/// An icon and a line of text in `color` (requirement checks, sync
/// states).
pub fn icon_line(ui: &mut Ui, glyph: &str, text: &str, color: Color32, text_color: Color32) -> Response {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(icons::icon(glyph, 13.0, color));
        // Wrap within the space left (a wrapping label in a row would
        // widen a side panel instead).
        let w = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_max_width(w);
            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(text_color)).wrap());
        });
    })
    .response
}

/// A clickable card (Home's Continue and Tools cards): raised, with a
/// divider border that turns `primary` on hover. `add` fills it.
pub fn click_card<R>(ui: &mut Ui, id: impl std::hash::Hash, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
    let ws = theme::ws(ui);
    let id = ui.id().with(id);
    let hovered = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let inner = egui::Frame::new()
        .fill(if hovered { ws.hover } else { ws.raised })
        .stroke(Stroke::new(1.0_f32, if hovered { ws.primary } else { ws.divider }))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width((width - 26.0).max(0.0));
            ui.vertical(|ui| add(ui)).inner
        });
    let resp = ui.interact(inner.response.rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let now = resp.hovered();
    if now != hovered {
        ui.ctx().data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint();
    }
    (resp, inner.inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_fill_and_clear() {
        assert_eq!(box_click(0, 3), 3);
        assert_eq!(box_click(3, 3), 2);
        assert_eq!(box_click(5, 2), 2);
        assert_eq!(box_click(2, 11), 11, "overflow boxes go past the track");
    }

    #[test]
    fn narrow_tables_give_up_columns() {
        let spec = [0.0, 50.0, 100.0];
        assert_eq!(columns_room(400.0, &spec, 10.0, 120.0, &[(2, 0.0), (1, 30.0)]), [230.0, 50.0, 100.0]);
        assert_eq!(columns_room(240.0, &spec, 10.0, 120.0, &[(2, 0.0), (1, 30.0)]), [180.0, 50.0, 0.0]);
        assert_eq!(columns_room(170.0, &spec, 10.0, 120.0, &[(2, 0.0), (1, 30.0)]), [130.0, 30.0, 0.0]);
    }

    #[test]
    fn edge_spends_and_regains() {
        // 3 of 4 available: clicking the 3rd spends it, the 4th regains it.
        assert_eq!(edge_click(3, 3), 2);
        assert_eq!(edge_click(3, 1), 0);
        assert_eq!(edge_click(3, 4), 4);
        assert_eq!(edge_click(0, 2), 2);
    }
}

// ----- build and career pages (tables, steppers, rating pips) -----

/// Widths of a table's columns: `spec` gives fixed widths, with `0.0`
/// for the one column that takes what is left of `total` (at least 80).
/// When that would be little (a narrow page), the wide columns (over
/// 120: text, cut with "…") give it room.
pub fn columns(total: f32, spec: &[f32], gap: f32) -> Vec<f32> {
    const LEAST: f32 = 120.0;
    let fixed: f32 = spec.iter().sum::<f32>() + gap * spec.len().saturating_sub(1) as f32;
    let missing = if spec.contains(&0.0) { (LEAST - (total - fixed)).max(0.0) } else { 0.0 };
    let wide: f32 = spec.iter().filter(|w| **w > LEAST).sum();
    let keep = if wide > 0.0 { 1.0 - (missing / wide).min(0.6) } else { 1.0 };
    let mut out: Vec<f32> = spec.iter().map(|w| if *w > LEAST { (w * keep).floor() } else { *w }).collect();
    let flex = (total - out.iter().sum::<f32>() - gap * spec.len().saturating_sub(1) as f32).max(80.0);
    out.iter_mut().zip(spec).filter(|(_, s)| **s == 0.0).for_each(|(w, _)| *w = flex);
    out
}

/// Gap between table columns.
pub const COL_GAP: f32 = 10.0;
/// Padding at the left and right of a table row.
const ROW_PAD: f32 = 10.0;

/// A table in a card: no inner margin, so rows run edge to edge.
pub fn table_frame(ws: &WsPalette) -> egui::Frame {
    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(6))
}

/// The column widths for a table drawn in `ui` (inside [`table_frame`]).
pub fn table_columns(ui: &Ui, spec: &[f32]) -> Vec<f32> {
    columns(ui.available_width() - 2.0 * ROW_PAD, spec, COL_GAP)
}

/// [`table_columns`] for a page that may be narrow: while the column that
/// takes the rest would get less than `least`, the columns in `give` (index,
/// smaller width) give up room in that order. A column of width 0 is left
/// out (its [`cell`]s take no space).
pub fn table_columns_room(ui: &Ui, spec: &[f32], least: f32, give: &[(usize, f32)]) -> Vec<f32> {
    columns_room(ui.available_width() - 2.0 * ROW_PAD, spec, COL_GAP, least, give)
}

fn columns_room(total: f32, spec: &[f32], gap: f32, least: f32, give: &[(usize, f32)]) -> Vec<f32> {
    let mut out = spec.to_vec();
    let flex = spec.iter().position(|w| *w == 0.0);
    let rest = |out: &[f32]| {
        let shown = out.iter().enumerate().filter(|(i, w)| Some(*i) == flex || **w > 0.0).count();
        total - out.iter().sum::<f32>() - gap * shown.saturating_sub(1) as f32
    };
    for (i, w) in give {
        if rest(&out) >= least {
            break;
        }
        out[*i] = *w;
    }
    if let Some(i) = flex {
        let w = rest(&out).max(80.0);
        out[i] = w;
    }
    out
}

/// One cell `width` wide, its contents centred vertically. Width 0: a
/// column left out ([`table_columns_room`]), nothing shows.
pub fn cell<R>(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    if width <= 0.0 {
        return add(&mut ui.new_child(egui::UiBuilder::new().invisible()));
    }
    ui.allocate_ui_with_layout(egui::vec2(width, height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(egui::vec2(width, height));
        ui.set_max_width(width);
        ui.spacing_mut().item_spacing.x = 6.0;
        flush(ui);
        add(ui)
    })
    .inner
}

/// The label column of a card's or page's form: every field starts at one x.
pub const FORM_LABEL: f32 = 104.0;
/// The gap after it.
pub const FORM_GAP: f32 = 8.0;

/// A line that folds what is under it: its caret at the left edge.
/// Returns whether it is open.
pub fn fold_line(ui: &mut Ui, id: egui::Id, text: &str) -> bool {
    let ws = theme::ws(ui);
    let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
    let hit = egui::Rect::from_min_size(rect.min, Vec2::new(22.0 + text_width(ui, text, &FontId::proportional(12.0)), rect.height()));
    let r = ui.interact(hit, id.with("line"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let ink = if r.hovered() { ws.text } else { ws.muted };
    icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(rect.left() + 6.0, rect.center().y), Vec2::new(12.0, 12.0)), if open { icons::CARET_DOWN } else { icons::CARET_RIGHT }, 12.0, ink);
    ui.painter().text(egui::pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.0), ink);
    open
}

/// A form row's label, `FORM_LABEL` wide (muted; "…" when it is longer);
/// the field follows it in the same row.
pub fn form_label(ui: &mut Ui, text: &str) -> Response {
    let ws = theme::ws(ui);
    ui.spacing_mut().item_spacing.x = FORM_GAP;
    cell(ui, FORM_LABEL, CONTROL_H, |ui| ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ws.muted)).truncate()))
}

/// A table's header row: small uppercase captions, a line under it.
pub fn table_header(ui: &mut Ui, captions: &[&str], widths: &[f32]) {
    table_header_aligned(ui, captions, widths, &[]);
}

/// [`table_header`] with the captions of number columns (`right[i]`)
/// right-aligned over their values.
pub fn table_header_aligned(ui: &mut Ui, captions: &[&str], widths: &[f32], right: &[bool]) {
    let ws = theme::ws(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COL_GAP;
        ui.add_space(ROW_PAD);
        for (i, (c, w)) in captions.iter().zip(widths).enumerate() {
            if right.get(i).copied().unwrap_or(false) {
                cell(ui, *w, 24.0, |ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(overline(c, &ws))));
            } else {
                cell(ui, *w, 24.0, |ui| ui.label(overline(c, &ws)));
            }
        }
    });
    hline(ui, ws.divider);
}

/// In a wrapping row: a new row when `width` does not fit what is left of
/// this one. For what egui does not wrap by itself (a disabled button, a
/// group in its own scope).
pub fn wrap_for(ui: &mut Ui, width: f32) {
    let left = ui.available_size_before_wrap().x;
    if left < width && left < ui.max_rect().width() - 1.0 {
        ui.end_row();
    }
}

/// A 1px line across the `ui`.
pub fn hline(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::ZERO, color);
}

/// One table row `height` high: selected rows are filled, hovered ones
/// lightly. `add` draws the cells (with [`cell`]); buttons in it take
/// their own clicks. Returns the row's response: a click selects it.
pub fn table_row(ui: &mut Ui, id: impl std::hash::Hash, selected: bool, height: f32, add: impl FnOnce(&mut Ui)) -> Response {
    let ws = theme::ws(ui);
    let width = ui.available_width();
    let top = ui.cursor().min;
    let rect = egui::Rect::from_min_size(top, egui::vec2(width, height));
    let resp = ui.interact(rect, ui.id().with(("table row", id)), Sense::click());
    let bg = ui.painter().add(egui::Shape::Noop);
    ui.horizontal(|ui| {
        // (The whole width: a table without a header is as wide as one with.)
        ui.set_min_size(egui::vec2(width, height));
        // A click on the text selects the row, not the text.
        ui.style_mut().interaction.selectable_labels = false;
        ui.spacing_mut().item_spacing.x = COL_GAP;
        ui.add_space(ROW_PAD);
        add(ui);
    });
    let fill = if selected {
        ws.selection
    } else if resp.hovered() {
        ws.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().set(bg, egui::Shape::rect_filled(rect, CornerRadius::ZERO, fill));
    resp
}

/// Rating pips: `max` small bars, the first `value` filled (6px wide, or
/// 5px for 12-step skill ratings).
pub fn pips(ui: &mut Ui, value: i32, max: i32) -> Response {
    let ws = theme::ws(ui);
    let w = if max > 8 { 5.0 } else { 6.0 };
    let n = max.clamp(0, 30);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(n as f32 * (w + 2.0), 10.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        for i in 0..n {
            let r = egui::Rect::from_min_size(egui::pos2(rect.left() + i as f32 * (w + 2.0), rect.top()), egui::vec2(w, 10.0));
            if i < value {
                ui.painter().rect(r, CornerRadius::same(1), ws.primary, Stroke::new(1.0_f32, ws.primary), StrokeKind::Inside);
            } else {
                ui.painter().rect_stroke(r, CornerRadius::same(1), Stroke::new(1.0_f32, ws.control), StrokeKind::Inside);
            }
        }
    }
    resp
}

/// An inline number field with − and + buttons, clamped to
/// `min..=max` (a [`num_stepper`]). Returns true if it changed.
pub fn stepper(ui: &mut Ui, id: impl std::hash::Hash, value: &mut i32, min: i32, max: i32, lower_tip: &str, raise_tip: &str) -> bool {
    num_stepper(ui, id, value, min, max, lower_tip, raise_tip).changed()
}

/// A career advance button: "+1 · 14 k" with an arrow; disabled when
/// the karma is not there (the tooltip says why).
pub fn cost_button(ui: &mut Ui, text: &str, affordable: bool, tip: &str, short_tip: &str) -> Response {
    let r = ui.add_enabled_ui(affordable, |ui| button(ui, Some(icons::ARROW_UP), text, Look::Secondary, 24.0)).inner;
    r.on_hover_text(tip).on_disabled_hover_text(short_tip)
}

/// [`cost_button`] as wide as its table cell (`width`), so the buttons
/// of a column are one width.
pub fn cost_cell(ui: &mut Ui, width: f32, text: &str, affordable: bool, tip: &str, short_tip: &str) -> Response {
    ui.set_max_width(width);
    let r = ui.add_enabled_ui(affordable, |ui| wide_button(ui, Some(icons::ARROW_UP), text, Look::Secondary, CONTROL_H)).inner;
    r.on_hover_text(tip).on_disabled_hover_text(short_tip)
}

/// [`tile`]s in rows that fill the width: as many to a row as fit at
/// `least` wide, at most `most`.
pub fn tile_rows(ui: &mut Ui, tiles: &[(String, String, bool)], least: f32, most: usize, gap: f32) {
    let total = ui.available_width();
    let mut per_row = (((total + gap) / (least + gap)).floor() as usize).clamp(1, most.max(1));
    // No row with a lone tile: 4 go 2 and 2, not 3 and 1.
    while per_row > 2 && tiles.len() > per_row && tiles.len() % per_row == 1 {
        per_row -= 1;
    }
    let widths = even_widths(total, per_row.min(tiles.len().max(1)), gap);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        for row in tiles.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for ((caption, value, accent), w) in row.iter().zip(&widths) {
                    tile(ui, caption, value, *accent, *w);
                }
            });
        }
    });
}

/// An issue mark: a warning (or error) icon with the messages as tooltip.
pub fn issue_mark(ui: &mut Ui, error: bool, tip: &str) -> Response {
    let ws = theme::ws(ui);
    let glyph = if error { icons::WARNING_OCTAGON } else { icons::WARNING };
    ui.label(icons::icon(glyph, 13.0, if error { ws.error } else { ws.warning })).on_hover_text(tip)
}

/// Between a [`heading`] and what is under it.
pub const HEAD_GAP: f32 = 8.0;

/// A page or card heading: the title, a muted note after it, and
/// `right` drawn from the right edge (buttons). The row is [`CONTROL_H`]
/// tall with or without buttons, and what it heads starts [`HEAD_GAP`]
/// under it, whatever the page's spacing.
pub fn heading(ui: &mut Ui, text: &str, note: &str, size: f32, right: impl FnOnce(&mut Ui)) {
    let ws = theme::ws(ui);
    let row = egui::vec2(ui.available_width(), CONTROL_H);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new(text).font(bold(size)).color(ws.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            flush(ui);
            right(ui);
            // The note takes what is left between the title and them.
            if !note.is_empty() && ui.available_width() > 24.0 {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new(note).size(11.5).color(ws.muted)).truncate()));
            }
        });
    });
    ui.add_space(HEAD_GAP - ui.spacing().item_spacing.y);
}

/// A [`mini_cards`] card: its caption and its rows (label, value, accent).
pub type MiniCard = (String, Vec<(String, String, bool)>);

/// The widths of `n` equal columns `gap` apart that fill `total`: whole
/// pixels, the first ones a pixel wider when it does not divide, so the
/// last one ends on the edge.
pub fn even_widths(total: f32, n: usize, gap: f32) -> Vec<f32> {
    let n = n.max(1);
    let room = (total - gap * (n - 1) as f32).max(0.0).floor() as usize;
    (0..n).map(|i| (room / n + usize::from(i < room % n)) as f32).collect()
}

/// [`mini_card`]s side by side, `gap` apart, one for each of `widths`,
/// all as tall as the one with the most rows.
pub fn mini_cards(ui: &mut Ui, cards: &[MiniCard], gap: f32, widths: &[f32]) {
    let rows = cards.iter().map(|c| c.1.len()).max().unwrap_or(0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for ((caption, r), w) in cards.iter().zip(widths) {
            mini_card(ui, caption, r, rows, *w);
        }
    });
}

/// A small card with an uppercase caption and label/value rows (the
/// derived values under the attributes). `rows`: (label, value, accent);
/// it is as tall as with `least` of them.
fn mini_card(ui: &mut Ui, caption: &str, rows: &[(String, String, bool)], least: usize, width: f32) {
    let ws = theme::ws(ui);
    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width((width - 22.0).max(0.0));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(overline(caption, &ws));
            ui.add_space(2.0);
            for (label, value, accent) in rows {
                stat_row(ui, label, value, *accent);
            }
            for _ in rows.len()..least {
                stat_row(ui, "", "", false);
            }
        });
    });
}

/// A tile with a caption over a large value (the career karma summary).
pub fn tile(ui: &mut Ui, caption: &str, value: &str, accent: bool, width: f32) {
    let ws = theme::ws(ui);
    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(5)).inner_margin(egui::Margin::symmetric(9, 7)).show(ui, |ui| {
        ui.set_width((width - 20.0).max(0.0));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(overline(caption, &ws));
            ui.label(mono(value, 14.0, if accent { ws.accent } else { ws.text }));
        });
    });
}

/// A wide button with a title, a muted line under it and a value on the
/// right (career "Other advances"); dimmed when not `enabled`.
pub fn advance_card(ui: &mut Ui, glyph: &str, title: &str, detail: &str, value: &str, enabled: bool, width: f32) -> Response {
    let ws = theme::ws(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 40.0), if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(6), if hovered { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, if hovered { ws.control } else { ws.divider }), StrokeKind::Inside);
        let ink = if enabled { ws.text } else { ws.muted };
        icons::paint(painter, egui::Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.center().y - 7.0), Vec2::splat(14.0)), glyph, 14.0, if enabled { ws.accent } else { ws.muted });
        let v = painter.layout_no_wrap(value.to_owned(), FontId::monospace(12.0), Color32::PLACEHOLDER);
        let right = rect.right() - 10.0 - v.size().x - 8.0;
        let left = rect.left() + 32.0;
        let clip = egui::Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(right, rect.bottom()));
        let t = painter.layout_no_wrap(fit_text(ui, title, &FontId::proportional(12.5), right - left), FontId::proportional(12.5), ink);
        let d = painter.layout_no_wrap(fit_text(ui, detail, &FontId::proportional(11.0), right - left), FontId::proportional(11.0), ws.muted);
        let top = rect.center().y - (t.size().y + d.size().y) / 2.0;
        painter.with_clip_rect(clip).galley(egui::pos2(left, top), t.clone(), ink);
        painter.with_clip_rect(clip).galley(egui::pos2(left, top + t.size().y), d, ws.muted);
        painter.galley(egui::pos2(rect.right() - 10.0 - v.size().x, rect.center().y - v.size().y / 2.0), v, if enabled { ws.accent } else { ws.muted });
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// A text field in the Workspace style (well, control border), as tall as
/// a stepper and a drop-down: 24.
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    text_field_inner(ui, None, text, hint, width)
}

/// [`text_field`] with a stable id (to give it the keys).
pub fn text_field_with_id(ui: &mut Ui, id: egui::Id, text: &mut String, hint: &str, width: f32) -> Response {
    text_field_inner(ui, Some(id), text, hint, width)
}

fn text_field_inner(ui: &mut Ui, id: Option<egui::Id>, text: &mut String, hint: &str, width: f32) -> Response {
    boxed_field(ui, id, None, text, hint, width)
}

/// A one-line text box exactly `width` by [`CONTROL_H`], with `glyph`
/// before the text (a search).
pub(super) fn boxed_field(ui: &mut Ui, id: Option<egui::Id>, glyph: Option<&str>, text: &mut String, hint: &str, width: f32) -> Response {
    let ws = theme::ws(ui);
    let width = width.max(40.0);
    let id = id.unwrap_or_else(|| ui.next_auto_id().with("field"));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, CONTROL_H), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let enabled = ui.is_enabled();
    ui.painter().rect(rect, CornerRadius::same(5), ws.well, Stroke::new(1.0_f32, if focused { ws.primary } else if enabled { ws.control } else { ws.divider }), StrokeKind::Inside);
    let mut inner = rect.shrink2(egui::vec2(7.0, 0.0));
    if let Some(g) = glyph {
        icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(inner.left(), rect.center().y - 7.0), Vec2::splat(14.0)), g, 14.0, ws.muted);
        inner.min.x += 14.0 + 5.0;
    }
    let long = !focused && long_text(ui, text, inner.width());
    let color = if long { Color32::TRANSPARENT } else { ws.text };
    let hint = fit_text(ui, hint, &egui::TextStyle::Body.resolve(ui.style()), inner.width());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let te = egui::TextEdit::singleline(text).id(id).frame(false).margin(egui::Margin::ZERO).desired_width(inner.width()).text_color(color).hint_text(RichText::new(hint).color(ws.muted));
    let resp = child.add(te);
    if long { elide(ui, resp, text, inner, if enabled { ws.text } else { ws.muted }) } else { resp }
}

/// Whether a box's text is wider than its room.
fn long_text(ui: &Ui, text: &str, width: f32) -> bool {
    text_width(ui, text, &egui::TextStyle::Body.resolve(ui.style())) > width + 0.5
}

/// A box without the keys whose text is too long for it: the start of it
/// with "…" in `rect`, all of it on hover (typing in it scrolls as ever).
fn elide(ui: &Ui, resp: Response, text: &str, rect: egui::Rect, color: Color32) -> Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let shown = fit_text(ui, text, &font, rect.width());
    let g = ui.painter().layout_no_wrap(shown, font, color);
    ui.painter().galley(egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, color);
    resp.on_hover_text(text)
}

/// A one-line text field that fills `rect` (in place of the text it
/// edits).
pub fn field_in(ui: &mut Ui, rect: egui::Rect, id: egui::Id, text: &mut String, hint: &str) -> Response {
    let ws = theme::ws(ui);
    ui.painter().rect(rect, CornerRadius::same(5), ws.well, Stroke::new(1.0_f32, ws.primary), StrokeKind::Inside);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(5.0, 1.0))));
    child.centered_and_justified(|ui| ui.add(egui::TextEdit::singleline(text).id(id).frame(false).margin(egui::Margin::ZERO).font(FontId::proportional(13.0)).hint_text(hint).vertical_align(egui::Align::Center).desired_width(f32::INFINITY))).inner
}

/// Give text box `id` the keys with its `chars` characters selected, so
/// typing replaces them.
pub fn focus_select_all(ctx: &egui::Context, id: egui::Id, chars: usize) {
    ctx.memory_mut(|m| m.request_focus(id));
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(chars))));
    state.store(ctx, id);
}

const TYPING_AT_START: &str = "ws_typing_at_frame_start";

/// Call at the start of each frame, before anything is drawn: whether a
/// text box had the keys then ([`keys_free`]).
pub fn note_typing(ctx: &egui::Context) {
    let typing = ctx.wants_keyboard_input();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(TYPING_AT_START), typing));
}

/// Whether a screen's own shortcuts (Enter adds, Del removes) may take the
/// keys: no text box has them, and none had them when the frame began.
/// A box that Enter just let go of (egui drops its focus while drawing
/// it) keeps that Enter: it does not also buy, open or remove what is
/// selected.
pub fn keys_free(ctx: &egui::Context) -> bool {
    !ctx.wants_keyboard_input() && !ctx.data(|d| d.get_temp::<bool>(egui::Id::new(TYPING_AT_START))).unwrap_or(false)
}

// ----- compact number steppers -----

/// Width of a stepper's − and + buttons.
const STEP_BUTTON: f32 = 18.0;
/// Height of a stepper.
const STEP_HEIGHT: f32 = CONTROL_H;

/// Characters a stepper's field is sized for: the widest of the range's
/// ends (at most 4, so a large range does not make a wide field) and the
/// current value (so it always fits).
pub fn stepper_chars(min: &str, max: &str, value: &str) -> usize {
    min.chars().count().max(max.chars().count()).clamp(1, 4).max(value.chars().count())
}

/// Width of a stepper's value field for `chars` characters `char_w` wide.
pub fn stepper_field_width(chars: usize, char_w: f32) -> f32 {
    (chars.max(1) as f32 * char_w + 8.0).ceil()
}

/// The width a stepper takes for its range and value, as text.
pub fn stepper_width(ui: &Ui, min: &str, max: &str, value: &str) -> f32 {
    let char_w = text_width(ui, "0", &FontId::monospace(12.5));
    STEP_BUTTON * 2.0 + stepper_field_width(stepper_chars(min, max, value), char_w) + 2.0
}

/// One of a stepper's − / + buttons: `STEP_BUTTON` wide, `height` tall.
fn step_button(ui: &mut Ui, glyph: &str, height: f32, enabled: bool, tip: &str) -> Response {
    let ws = theme::ws(ui);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(STEP_BUTTON, height), sense);
    if ui.is_rect_visible(rect) {
        let on = enabled && ui.is_enabled();
        let hovered = on && resp.hovered();
        if hovered {
            ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(3), ws.hover);
        }
        let color = if !on { ws.muted.gamma_multiply(0.4) } else if hovered { ws.text } else { ws.muted };
        icons::paint(ui.painter(), rect, glyph, 11.0, color);
    }
    let resp = resp.on_hover_text(tip);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// The body of every stepper: a bordered field with a small − button, the
/// value (drag it, click to type, arrow keys while typing) and a small +
/// button, all inside the border. The field is as wide as the values of
/// the range need, so nothing spills over at any value. `step` is what
/// the buttons add, `speed` the drag speed.
#[allow(clippy::too_many_arguments)]
fn step_field(ui: &mut Ui, id: egui::Id, value: &mut f64, min: f64, max: f64, step: f64, decimals: usize, speed: f64, lower_tip: &str, raise_tip: &str) -> Response {
    let ws = theme::ws(ui);
    let max = max.max(min);
    let old = *value;
    let font = FontId::monospace(12.5);
    let fmt = |v: f64| format!("{v:.decimals$}");
    let char_w = ui.painter().layout_no_wrap("0".to_owned(), font.clone(), Color32::PLACEHOLDER).size().x;
    let field_w = stepper_field_width(stepper_chars(&fmt(min), &fmt(max), &fmt(*value)), char_w);
    let enabled = ui.is_enabled();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(STEP_BUTTON * 2.0 + field_w + 2.0, STEP_HEIGHT), Sense::hover());
    let radius = CornerRadius::same(theme::current(ui.ctx()).widget_radius.min(5));
    ui.painter().rect(rect, radius, ws.well, Stroke::new(1.0_f32, if enabled { ws.control } else { ws.divider }), StrokeKind::Inside);
    let inner = rect.shrink(1.0);
    let resp = clip_to(ui, rect, |ui| {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)).id_salt(("stepper", id)));
        child.spacing_mut().item_spacing.x = 0.0;
        if step_button(&mut child, icons::MINUS, inner.height(), *value > min, lower_tip).clicked() {
            *value -= step;
        }
        {
            let style = child.style_mut();
            style.spacing.interact_size = egui::vec2(field_w, inner.height());
            style.spacing.button_padding = egui::vec2(2.0, 0.0);
            style.drag_value_text_style = egui::TextStyle::Monospace;
            style.text_styles.insert(egui::TextStyle::Monospace, font.clone());
            let v = &mut style.visuals;
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                w.bg_fill = Color32::TRANSPARENT;
                w.weak_bg_fill = Color32::TRANSPARENT;
                w.bg_stroke = Stroke::NONE;
                w.expansion = 0.0;
            }
            v.widgets.hovered.weak_bg_fill = ws.hover;
            v.extreme_bg_color = Color32::TRANSPARENT;
            v.text_edit_bg_color = Some(Color32::TRANSPARENT);
            v.override_text_color = Some(ws.text);
        }
        // A saved value outside the range (a rating above a lowered
        // maximum) is shown as it is; only a user change is clamped.
        let r = child.add(egui::DragValue::new(value).range(min..=max).clamp_existing_to_range(false).speed(speed).max_decimals(decimals));
        if step_button(&mut child, icons::PLUS, inner.height(), *value < max, raise_tip).clicked() {
            *value += step;
        }
        r
    });
    let mut resp = resp;
    if *value != old {
        // Moved by a button, a drag or typing: keep it in range.
        *value = value.clamp(min, max);
        resp.mark_changed();
    }
    resp
}

/// A whole-number stepper (attributes, skills, ratings, months), clamped
/// to `min..=max`. Returns the value's response; `changed` when a button,
/// a drag or typing moved it.
pub fn num_stepper(ui: &mut Ui, id: impl std::hash::Hash, value: &mut i32, min: i32, max: i32, lower_tip: &str, raise_tip: &str) -> Response {
    let mut v = f64::from(*value);
    let id = egui::Id::new(id);
    let r = step_field(ui, id, &mut v, f64::from(min), f64::from(max), 1.0, 0, 0.1, lower_tip, raise_tip);
    *value = v.round() as i32;
    r
}

/// A stepper for a quantity that may have decimals: the buttons add
/// `step`, a drag moves it by `step` per point.
#[allow(clippy::too_many_arguments)]
pub fn qty_stepper(ui: &mut Ui, id: impl std::hash::Hash, value: &mut f64, min: f64, max: f64, step: f64, decimals: usize, lower_tip: &str, raise_tip: &str) -> Response {
    let decimals = if step.fract() == 0.0 && value.fract() == 0.0 { 0 } else { decimals };
    step_field(ui, egui::Id::new(id), value, min, max, step, decimals, step.max(0.01) * 0.1, lower_tip, raise_tip)
}

#[cfg(test)]
mod stepper_tests {
    use super::*;

    /// Drawing a stepper whose saved value is above its maximum must not
    /// change the value (it would mark the file modified on a plain click).
    #[test]
    fn an_out_of_range_value_is_left_alone() {
        let ctx = egui::Context::default();
        let mut v = 7;
        let mut changed = false;
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    changed |= num_stepper(ui, "oor", &mut v, 1, 6, "lower", "raise").changed();
                });
            });
        }
        assert_eq!(v, 7);
        assert!(!changed);
    }

    #[test]
    fn field_fits_the_range_and_the_value() {
        assert_eq!(stepper_chars("0", "6", "3"), 1);
        assert_eq!(stepper_chars("1", "12", "1"), 2);
        assert_eq!(stepper_chars("0", "999", "128"), 3);
        // A huge range does not widen the field past 4 characters...
        assert_eq!(stepper_chars("1", "100000", "1"), 4);
        // ...but a value that needs more gets it.
        assert_eq!(stepper_chars("1", "100000", "25000"), 5);
        assert_eq!(stepper_chars("-12", "12", "0"), 3);
        assert!(stepper_field_width(3, 7.5) >= 3.0 * 7.5 + 8.0);
        assert_eq!(stepper_field_width(0, 7.0), stepper_field_width(1, 7.0));
    }

    /// Steppers drawn headlessly stay inside their border at 1, 12, 128
    /// and 9999, and the buttons move the value.
    #[test]
    fn stays_inside_its_border() {
        let ctx = egui::Context::default();
        for v0 in [1, 12, 128, 9999] {
            let mut v = v0;
            let mut outer = egui::Rect::NOTHING;
            let mut field = egui::Rect::NOTHING;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let before = ui.cursor().min;
                    let r = num_stepper(ui, "t", &mut v, 0, 9999, "-", "+");
                    field = r.rect;
                    outer = egui::Rect::from_min_size(before, egui::vec2(ui.min_rect().right() - before.x, STEP_HEIGHT));
                });
            });
            assert!(field.left() >= outer.left() + STEP_BUTTON && field.right() <= outer.right() - STEP_BUTTON + 0.5, "{v0}: field {field:?} in {outer:?}");
            assert_eq!(v, v0);
        }
    }
}

// ----- text input with presets -----

/// What a [`preset_input`] remembers between frames.
#[derive(Clone, Copy, Default)]
struct PresetState {
    open: bool,
    /// Opened by typing: the list shows the presets matching the text.
    filter: bool,
    /// The entry chosen with the arrow keys (an index into the shown ones).
    highlight: Option<usize>,
}

/// The presets of `presets` (value, label) to show for `text`: all of
/// them, or with `filter` those whose label or value has every word typed
/// (as in [`crate::combo`]'s search).
pub fn preset_matches<'a>(presets: &'a [(String, String)], text: &str, filter: bool) -> Vec<&'a (String, String)> {
    let needle = text.trim().to_lowercase();
    presets.iter().filter(|(v, l)| !filter || needle.is_empty() || crate::combo::matches(&l.to_lowercase(), &needle) || crate::combo::matches(&v.to_lowercase(), &needle)).collect()
}

/// A free-text field with presets: a text input with a small chevron
/// inside its right edge that opens the list of `presets` (value stored,
/// label shown). Typing filters the list; any text is still allowed. Up and
/// Down pick an entry, Enter takes it, Escape closes the list. Returns the
/// text's response, `changed` on typing and on a pick. With no presets it
/// is a plain text field of the same look.
pub fn preset_input(ui: &mut Ui, id: impl std::hash::Hash, text: &mut String, presets: &[(String, String)], hint: &str, width: f32) -> Response {
    preset_input_pick(ui, id, text, presets, hint, width).0
}

/// [`preset_input`], also saying which preset was picked this frame (by a
/// click or by Enter on a highlighted entry), for fields that act on a
/// pick at once.
pub fn preset_input_pick(ui: &mut Ui, id: impl std::hash::Hash, text: &mut String, presets: &[(String, String)], hint: &str, width: f32) -> (Response, Option<String>) {
    let th = theme::current(ui.ctx());
    let ws = th.ws;
    let id = ui.id().with(("preset_input", id));
    let edit_id = id.with("edit");
    let mut state: PresetState = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let enabled = ui.is_enabled();
    let height = 24.0;
    let (rect, frame_resp) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let (fill, stroke, radius) = (ws.well, Stroke::new(1.0_f32, if focused { ws.primary } else if enabled { ws.control } else { ws.divider }), CornerRadius::same(5));
    ui.painter().rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let has_list = !presets.is_empty();
    let chevron_w = if has_list { 18.0 } else { 0.0 };
    let chevron = egui::Rect::from_min_max(egui::pos2(rect.right() - chevron_w - 1.0, rect.top() + 1.0), rect.right_bottom() - egui::vec2(1.0, 1.0));
    let mut pick: Option<String> = None;
    let shown_now = if state.open { preset_matches(presets, text, state.filter) } else { Vec::new() };
    // Keys for the list, before the text field sees them.
    if focused && state.open {
        ui.input_mut(|i| {
            let n = shown_now.len();
            if n > 0 && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                state.highlight = Some(state.highlight.map_or(0, |h| (h + 1).min(n - 1)));
            }
            if n > 0 && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                state.highlight = state.highlight.and_then(|h| h.checked_sub(1));
            }
            if let Some(h) = state.highlight.filter(|h| *h < n) {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                    pick = Some(shown_now[h].0.clone());
                }
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                state.open = false;
            }
        });
    }
    let text_rect = egui::Rect::from_min_max(rect.min + egui::vec2(7.0, 0.0), egui::pos2(chevron.left() - 2.0, rect.bottom()));
    let mut edit = {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)).id_salt(id.with("child")));
        let long = !focused && long_text(&child, text, text_rect.width());
        let mut te = egui::TextEdit::singleline(text).id(edit_id).frame(false).margin(egui::Margin::ZERO).desired_width(text_rect.width());
        let hint = fit_text(&child, hint, &egui::TextStyle::Body.resolve(child.style()), text_rect.width());
        te = te.text_color(if long { Color32::TRANSPARENT } else { ws.text }).hint_text(RichText::new(hint).color(ws.muted));
        let r = child.add(te);
        if long { elide(&child, r, text, text_rect, if enabled { ws.text } else { ws.muted }) } else { r }
    };
    if edit.changed() && has_list {
        state.open = true;
        state.filter = true;
        state.highlight = None;
    }
    if has_list {
        let resp = ui.interact(chevron, id.with("chevron"), if enabled { Sense::click() } else { Sense::hover() });
        let hovered = enabled && resp.hovered();
        if hovered {
            ui.painter().rect_filled(chevron.shrink(1.0), CornerRadius::same(3), ws.hover);
        }
        let ink = if !enabled {
            ws.muted.gamma_multiply(0.45)
        } else if hovered || state.open {
            ws.text
        } else {
            ws.muted
        };
        icons::paint(ui.painter(), chevron, icons::CARET_DOWN, 11.0, ink);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            state.open = !state.open;
            state.filter = false;
            state.highlight = None;
            if state.open {
                ui.memory_mut(|m| m.request_focus(edit_id));
            }
        }
    }
    if state.open && has_list && pick.is_none() {
        let shown = preset_matches(presets, text, state.filter);
        // As wide as the field, or as the longest entry (up to 380px).
        let font = egui::TextStyle::Button.resolve(ui.style());
        let widest = shown.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.clone(), font.clone(), Color32::PLACEHOLDER).size().x).fold(0.0_f32, f32::max);
        let list_w = (widest + 36.0).clamp(width, width.max(380.0));
        let mut open = true;
        let popup = egui::Popup::new(id.with("popup"), ui.ctx().clone(), &frame_resp, ui.layer_id())
            .open_bool(&mut open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(list_w)
            .gap(2.0);
        popup.show(|ui| {
            ui.set_width((list_w - 12.0).max(0.0));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                if shown.is_empty() {
                    ui.weak("—");
                }
                for (k, (value, label)) in shown.iter().enumerate() {
                    let on = state.highlight == Some(k) || *value == *text;
                    let r = ui.add(egui::Button::selectable(on, label.as_str()));
                    if state.highlight == Some(k) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        pick = Some(value.clone());
                    }
                }
            });
        });
        // A click in the text field keeps the list (the field is part of it).
        if !open && !ui.input(|i| i.pointer.interact_pos().is_some_and(|p| rect.contains(p))) {
            state.open = false;
        }
    }
    if let Some(v) = &pick {
        if text != v {
            text.clone_from(v);
            edit.mark_changed();
        }
        state = PresetState::default();
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    (edit, pick)
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn typing_filters_the_presets() {
        let p: Vec<(String, String)> = ["Fixer", "Fence", "Street Doc", "Bartender"].iter().map(|s| (s.to_string(), s.to_string())).collect();
        assert_eq!(preset_matches(&p, "f", true).len(), 2, "Fixer and Fence");
        assert_eq!(preset_matches(&p, "doc street", true)[0].0, "Street Doc");
        assert_eq!(preset_matches(&p, "fixer", false).len(), 4, "opened with the chevron: every preset");
        assert_eq!(preset_matches(&p, "", true).len(), 4);
        assert!(preset_matches(&p, "decker", true).is_empty(), "free text matches nothing");
        // The stored value is searched too ("Troll (Fomori)" shown, "Fomori" stored).
        let m = vec![("Fomori".to_string(), "Troll (Fomori)".to_string())];
        assert_eq!(preset_matches(&m, "fomo", true).len(), 1);
    }
}

#[cfg(test)]
mod build_tests {
    #[test]
    fn columns_share_what_is_left() {
        assert_eq!(super::columns(500.0, &[0.0, 100.0, 50.0], 10.0), vec![330.0, 100.0, 50.0]);
        assert_eq!(super::columns(100.0, &[0.0, 100.0], 10.0)[0], 80.0, "the flexible column keeps a minimum");
    }
}

#[cfg(test)]
mod chip_tests {
    use super::fit_chips;

    #[test]
    fn budget_chips_that_do_not_fit_go_lowest_priority_first() {
        let w = [78.0; 9];
        // 9 × 78 + 8 × 18 = 846.
        assert_eq!(fit_chips(&w, &[1; 9], 846.0, 18.0, 44.0), vec![true; 9], "all fit");
        // Karma, Nuyen, Essence (the last three) stay; later ones of equal
        // priority go first.
        let prio = [9, 8, 7, 6, 5, 4, 255, 255, 255];
        let on = fit_chips(&w, &prio, 600.0, 18.0, 44.0);
        assert_eq!(on, [true, true, false, false, false, false, true, true, true]);
        let used: f32 = w.iter().zip(&on).filter(|(_, o)| **o).map(|(w, _)| w).sum::<f32>() + 18.0 * 6.0 + 18.0 + 44.0;
        assert!(used <= 600.0, "{used}");
        let on = fit_chips(&w, &prio, 200.0, 18.0, 44.0);
        assert_eq!(on.iter().filter(|o| **o).count(), 1, "{on:?}");
        assert!(on[6], "the first of the most important stays");
        assert_eq!(fit_chips(&w, &prio, 10.0, 18.0, 44.0), vec![false; 9], "nothing fits: all behind +N");
    }
}

/// An empty list: an icon, what is missing and what to do about it, in
/// a dashed-looking card the width of the page.
pub fn empty_state(ui: &mut Ui, glyph: &str, title: &str, hint: &str) {
    let ws = theme::ws(ui);
    egui::Frame::new().fill(ws.ground).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(icons::icon(glyph, 20.0, ws.muted));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).font(bold(12.5)).color(ws.text));
                if !hint.is_empty() {
                    ui.add(egui::Label::new(RichText::new(hint).size(12.0).color(ws.muted)).wrap());
                }
            });
        });
    });
}

/// A data name for people: "SkillCategoryKarmaCost" → "Skill category
/// karma cost", "skillgroup" → "Skillgroup", "CMThresholdOffset" → "CM
/// threshold offset" (runs of capitals stay together).
pub fn humanize(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1).copied();
        let boundary = c.is_uppercase() && prev.is_some_and(|p| p.is_lowercase() || (p.is_uppercase() && next.is_some_and(char::is_lowercase)));
        if c == '_' {
            out.push(' ');
            continue;
        }
        if boundary {
            out.push(' ');
        }
        out.push(c);
    }
    // Sentence case, keeping acronyms ("CM", "AP").
    let words: Vec<String> = out
        .split(' ')
        .filter(|w| !w.is_empty())
        .enumerate()
        .map(|(i, w)| {
            let acronym = w.len() > 1 && w.chars().all(|c| c.is_uppercase() || c.is_ascii_digit());
            if acronym {
                w.to_owned()
            } else if i == 0 {
                let mut cs = w.chars();
                cs.next().map(|f| f.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
            } else {
                w.to_lowercase()
            }
        })
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod humanize_tests {
    #[test]
    fn data_names_read_as_words() {
        assert_eq!(super::humanize("SkillCategoryKarmaCostMultiplier"), "Skill category karma cost multiplier");
        assert_eq!(super::humanize("CMThresholdOffset"), "CM threshold offset");
        assert_eq!(super::humanize("skillgroup"), "Skillgroup");
        assert_eq!(super::humanize("MentorSpirit"), "Mentor spirit");
        assert_eq!(super::humanize("bonus_lp"), "Bonus lp");
    }
}

// ----- cards: the type scale, status pills, metadata (docs/design/ui-guidelines.md) -----

/// The type scale's roles (R6): use these, not sizes of your own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The focal number of a card: 28, monospace.
    Display,
    /// Card titles, a roll's label: 14.5, semibold.
    Title,
    /// Chat text, rows, buttons: 13.
    Body,
    /// Metadata, secondary lines, pills: 11.5.
    Caption,
    /// Section captions only (`overline`): 10.5, semibold, upper case.
    Overline,
}

/// The font of a type role.
pub fn font(role: Role) -> FontId {
    match role {
        Role::Display => FontId::monospace(28.0),
        Role::Title => bold(14.5),
        Role::Body => FontId::proportional(13.0),
        Role::Caption => FontId::proportional(11.5),
        Role::Overline => bold(10.5),
    }
}

/// Text in a type role.
pub fn text(s: impl Into<String>, role: Role, color: Color32) -> RichText {
    RichText::new(s).font(font(role)).color(color)
}

/// What a status pill says (R9): each with its colour, icon and fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Success,
    CriticalSuccess,
    Failed,
    Glitch,
    CriticalGlitch,
}

impl Status {
    /// (colour, icon, filled)
    fn look(self, ws: &WsPalette) -> (Color32, &'static str, bool) {
        match self {
            Status::Success => (ws.success, icons::CHECK, false),
            Status::CriticalSuccess => (ws.success, icons::STAR, true),
            Status::Failed => (ws.muted, icons::X, false),
            Status::Glitch => (ws.warning, icons::WARNING, false),
            Status::CriticalGlitch => (ws.error, icons::WARNING, true),
        }
    }

    /// The colour a card's focal number takes with this status.
    pub fn color(self, ws: &WsPalette) -> Color32 {
        self.look(ws).0
    }
}

/// A status pill: icon, the word (semibold) and a detail (regular), 20
/// high. Tinted, filled (critical) or outlined (failed).
pub fn status_pill(ui: &mut Ui, status: Status, word: &str, detail: &str) -> Response {
    let ws = theme::ws(ui);
    let (color, glyph, filled) = status.look(&ws);
    let ink = if filled { ws.on_badge } else { color };
    let word_g = ui.painter().layout_no_wrap(word.to_owned(), bold(11.5), ink);
    let detail_g = (!detail.is_empty()).then(|| ui.painter().layout_no_wrap(detail.to_owned(), FontId::proportional(11.5), ink));
    let w = 8.0 + 13.0 + 4.0 + word_g.size().x + detail_g.as_ref().map_or(0.0, |g| 5.0 + g.size().x) + 9.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let (fill, stroke) = match (filled, status) {
            (true, _) => (color, color),
            (false, Status::Failed) => (Color32::TRANSPARENT, ws.control),
            (false, _) => (color.gamma_multiply(0.14), color.gamma_multiply(0.55)),
        };
        p.rect(rect, CornerRadius::same(10), fill, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
        icons::paint(p, egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 6.5), Vec2::splat(13.0)), glyph, 12.0, ink);
        let mut x = rect.left() + 8.0 + 13.0 + 4.0;
        let y = |h: f32| rect.center().y - h / 2.0;
        let ww = word_g.size().x;
        p.galley(egui::pos2(x, y(word_g.size().y)), word_g, ink);
        x += ww + 5.0;
        if let Some(g) = detail_g {
            p.galley(egui::pos2(x, y(g.size().y)), g, ink);
        }
    }
    resp
}

/// A card's metadata, right-aligned in a right-to-left layout (R12):
/// the time (`clock`, with `when` as its tooltip), the author (`who_tip`
/// on hover), then flag icons with their tooltips. Caption, muted.
pub fn card_meta(ui: &mut Ui, clock: &str, when: &str, who: &str, who_tip: &str, flags: &[(&str, String)]) {
    let ws = theme::ws(ui);
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.label(RichText::new(clock).font(FontId::monospace(11.0)).color(ws.muted)).on_hover_text(when);
    if !who.is_empty() {
        let r = ui.label(text(who, Role::Caption, ws.muted));
        if !who_tip.is_empty() {
            r.on_hover_text(who_tip);
        }
    }
    for (glyph, tip) in flags.iter().rev() {
        ui.label(icons::icon(glyph, 12.0, ws.muted)).on_hover_text(tip);
    }
}

/// A card frame (R7): raised, 1px divider, radius 8, padding 8 × 10.
pub fn card(ws: &WsPalette, tint: Option<Color32>) -> egui::Frame {
    let fill = tint.map_or(ws.raised, |t| t.gamma_multiply(0.10));
    let stroke = tint.map_or(ws.divider, |t| t.gamma_multiply(0.45));
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0_f32, stroke)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 8))
}

/// "1 hit", "3 hits": the noun agrees with the count (R10). `one` and
/// `many` are the two forms ("{0} hit", "{0} hits"), translated.
pub fn count(lang: &chummer_core::lang::Language, n: i64, one: &str, many: &str) -> String {
    lang.tr_fmt(if n == 1 { one } else { many }, &[&n])
}

// ----- a bonus selection's answer -----

/// A choice's prompt as a short caption: "Enter a value for [Model]
/// Stealth Autosoft" → "Model", "Choose a skill for X" → "Skill".
pub fn choice_caption(prompt: &str, item: &str) -> String {
    let base = prompt.split(" for ").next().unwrap_or(prompt).trim();
    if base.eq_ignore_ascii_case("Enter a value") {
        // The item's placeholder names what is asked: "[Model]", "[Weapon]".
        if let (Some(a), Some(b)) = (item.find('['), item.find(']')) {
            if b > a + 1 {
                return item[a + 1..b].to_owned();
            }
        }
        return "Value".into();
    }
    let rest = base.strip_prefix("Choose an ").or_else(|| base.strip_prefix("Choose a ")).or_else(|| base.strip_prefix("Choose ")).unwrap_or(base);
    let rest = if rest.starts_with("Name of the ") { "Name".to_owned() } else { rest.to_owned() };
    let mut cs = rest.chars();
    cs.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + cs.as_str())
}

/// The answer to a bonus selection (a skill, a side, an autosoft's
/// model): a searchable list of its options, or a text field when any
/// text goes. One option is taken at once. `answer` empty = not yet
/// answered (the list then says "Choose…" in the warning colour).
pub fn answer_picker(ui: &mut Ui, id: impl std::hash::Hash, choice: &chummer_core::bonus::Choice, answer: &mut String, hint: &str, width: f32) -> Response {
    let ws = theme::ws(ui);
    if choice.options.is_empty() {
        // A critter's bite: written as the books write it, it is rolled
        // as a weapon.
        let natural = choice.prompt.ends_with(&format!("for {}", chummer_core::items::weapon::NATURAL_POWER));
        let r = text_field(ui, answer, if natural { "Bite: DV (STR+1)P, AP 0, Reach 0" } else { &choice.prompt }, width);
        return if natural { r.on_hover_text("Name, damage, armor penetration, reach. It becomes a weapon rolled with Unarmed Combat.") } else { r };
    }
    if choice.options.len() == 1 && answer.is_empty() {
        answer.clone_from(&choice.options[0]);
    }
    let (shown, ink) = if answer.is_empty() { (hint, Some(ws.warning)) } else { (answer.as_str(), None) };
    let shown = shown.to_owned();
    let mut changed = false;
    let mut r = crate::combo::Combo::from_id_salt(id).selected_text(shown).ink(ink).width(width).show_ui(ui, |ui| {
        for o in &choice.options {
            if crate::combo::selectable_label(ui, *answer == *o, o).clicked() && *answer != *o {
                answer.clone_from(o);
                changed = true;
            }
        }
    });
    if changed {
        r.response.mark_changed();
    }
    r.response.on_hover_text(&choice.prompt)
}

#[cfg(test)]
mod choice_tests {
    #[test]
    fn captions_are_short() {
        use super::choice_caption as c;
        assert_eq!(c("Enter a value for [Model] Stealth Autosoft", "[Model] Stealth Autosoft"), "Model");
        assert_eq!(c("Choose a skill for Aptitude", "Aptitude"), "Skill");
        assert_eq!(c("Choose an attribute for X", "X"), "Attribute");
        assert_eq!(c("Name of the custom item", "Custom Item"), "Name");
        assert_eq!(c("Weapon category for Ammo", "Ammo"), "Weapon category");
    }
}

/// One entry of a [`pick_or_create`] list.
pub struct PickOption<'a> {
    pub label: &'a str,
    pub icon: &'static str,
    /// Muted text on the right ("vehicle", "home").
    pub note: &'a str,
}

/// What [`pick_or_create`] chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Option(usize),
    Create(String),
}

/// A field that picks from a list or makes a new entry: it shows
/// `current`; typing finds in the list under it; the "+" joined to its
/// right (an inbuilt part) is on only when the text names nothing in the
/// list, and makes that. Enter takes the highlighted entry: the first
/// match, or "Create …" when nothing matches (↑/↓ move it); Esc leaves
/// it as it was. `glyph` leads the field.
#[allow(clippy::too_many_arguments)]
pub fn pick_or_create(ui: &mut Ui, id: egui::Id, glyph: &str, current: &str, options: &[PickOption<'_>], create_label: &str, width: f32, height: f32) -> Option<Picked> {
    #[derive(Clone, Default)]
    struct State {
        text: String,
        hi: usize,
    }
    let ws = theme::ws(ui);
    let text_id = id.with("text");
    let list_id = id.with("list");
    let mut st: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let focused = ui.memory(|m| m.has_focus(text_id));
    let open = egui::Popup::is_id_open(ui.ctx(), list_id);
    let needle = st.text.trim().to_lowercase();
    let typing = focused || open;
    let matches: Vec<usize> = (0..options.len()).filter(|i| !typing || needle.is_empty() || options[*i].label.to_lowercase().contains(&needle) || crate::combo::matches(options[*i].label, &needle)).collect();
    let can_create = typing && !needle.is_empty() && !options.iter().any(|o| o.label.trim().eq_ignore_ascii_case(st.text.trim()));
    let rows = matches.len() + usize::from(can_create);
    if focused {
        let (down, up) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)));
        if down && rows > 0 {
            st.hi = (st.hi + 1).min(rows - 1);
        }
        if up {
            st.hi = st.hi.saturating_sub(1);
        }
    }
    st.hi = st.hi.min(rows.saturating_sub(1));
    let mut out = None;
    // Idle it is a drop-down with a caret; typing, its last part is the
    // "+" that makes what is typed.
    let part_w = if typing { height + 2.0 } else { 0.0 };
    let end = if typing { 0 } else { 5 };
    ui.spacing_mut().interact_size.y = height;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let field_w = (width - part_w).max(60.0);
        // (Drawn as a [`dropdown`]: the same icon, text and caret places.)
        let (rect, field) = ui.allocate_exact_size(egui::vec2(field_w, height), Sense::hover());
        ui.painter().rect(rect, CornerRadius { nw: 5, sw: 5, ne: end, se: end }, ws.well, Stroke::new(1.0_f32, if focused { ws.primary } else { ws.control }), StrokeKind::Inside);
        icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 7.0), Vec2::splat(14.0)), glyph, 13.0, ws.muted);
        let slot = egui::Rect::from_min_max(egui::pos2(rect.left() + 27.0, rect.top() + 1.0), egui::pos2(rect.right() - if typing { 6.0 } else { 26.0 }, rect.bottom() - 1.0));
        let font = FontId::proportional(12.5);
        if !typing {
            st.text = fit_text(ui, current, &font, slot.width());
        }
        let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(slot));
        let edit = tu.centered_and_justified(|ui| ui.add(egui::TextEdit::singleline(&mut st.text).id(text_id).frame(false).margin(egui::Margin::ZERO).font(font).hint_text(current).vertical_align(egui::Align::Center).desired_width(f32::INFINITY))).inner;
        let edit = if !typing && st.text != current { edit.on_hover_text(current) } else { edit };
        if edit.gained_focus() {
            // Typing starts from nothing (what it is now is the hint).
            st.text.clear();
            st.hi = 0;
        }
        if ui.interact(egui::Rect::from_min_max(egui::pos2(slot.right(), rect.top()), rect.max), id.with("frame"), Sense::click()).clicked() {
            edit.request_focus();
        }
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        // The "+": on when the text names nothing in the list.
        let mut plus = false;
        if typing {
            let mut parts = [InbuiltSwitch { on: &mut plus, glyph: icons::PLUS, tip: if can_create { format!("{create_label} “{}”", st.text.trim()) } else { create_label.to_owned() }, usable: can_create }];
            inbuilt_switches(ui, &mut parts, height);
        } else {
            icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(field.rect.right() - 14.0, field.rect.center().y), Vec2::splat(14.0)), icons::CARET_DOWN, 11.0, ws.muted);
        }
        if plus && can_create {
            out = Some(Picked::Create(st.text.trim().to_owned()));
        }
        if enter && rows > 0 {
            out = Some(if st.hi < matches.len() { Picked::Option(matches[st.hi]) } else { Picked::Create(st.text.trim().to_owned()) });
        }
        // The list, under the field while typing.
        let open_cmd = focused.then_some(egui::SetOpenCommand::Bool(true));
        let screen = ui.ctx().content_rect();
        // (Above the field when there is more room there.)
        let max_h = ((screen.bottom() - field.rect.bottom()).max(field.rect.top() - screen.top()) - 24.0).clamp(120.0, 320.0);
        egui::Popup::from_response(&field).id(list_id).open_memory(open_cmd).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).width(width.max(220.0)).show(|ui| {
            ui.set_width(width.max(220.0) - 12.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                let row = |ui: &mut Ui, k: usize, icon: &str, label: &str, note: &str, accent: bool| -> bool {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::click());
                    if resp.hovered() || k == st.hi {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), ws.hover);
                    }
                    let ink = if accent { ws.accent } else { ws.text };
                    icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(rect.left() + 6.0, rect.center().y - 7.0), Vec2::splat(14.0)), icon, 13.0, if accent { ws.accent } else { ws.muted });
                    // The note keeps its room; a long name ends in "…" (R30:
                    // whole on hover).
                    let note_w = if note.is_empty() { 0.0 } else { ui.painter().text(egui::pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, note, FontId::proportional(11.0), ws.muted).width() + 10.0 };
                    let mut job = egui::text::LayoutJob::single_section(label.to_owned(), egui::TextFormat::simple(FontId::proportional(12.5), ink));
                    job.wrap = egui::text::TextWrapping { max_width: (rect.width() - 32.0 - note_w).max(20.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                    let g = ui.painter().layout_job(job);
                    let cut = g.elided;
                    ui.painter().galley(egui::pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0), g, ink);
                    let resp = if cut { resp.on_hover_text(label) } else { resp };
                    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                };
                for (k, &i) in matches.iter().enumerate() {
                    let o = &options[i];
                    if row(ui, k, o.icon, o.label, o.note, false) {
                        out = Some(Picked::Option(i));
                    }
                }
                if can_create && row(ui, matches.len(), icons::PLUS, &format!("{create_label} “{}”", st.text.trim()), "", true) {
                    out = Some(Picked::Create(st.text.trim().to_owned()));
                }
                if rows == 0 {
                    ui.label(RichText::new("—").color(ws.muted));
                }
            });
        });
        if out.is_some() || esc {
            egui::Popup::close_id(ui.ctx(), list_id);
            ui.memory_mut(|m| m.surrender_focus(text_id));
            st.text = current.to_owned();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, st));
    out
}

// ----- blocks side by side, and the tiles in them -----

/// The height of a tile, and of a block's content that is not taller:
/// everything in a band of blocks shares it (R8).
pub const TILE_H: f32 = 44.0;
/// The room between tiles.
const TILE_GAP: f32 = 6.0;
/// A name on a tile is cut after this; a value never is (R30).
const TILE_NAME_W: f32 = 200.0;
/// A block's caption, and the room under it.
const CAPTION_H: f32 = 14.0;
const CAPTION_GAP: f32 = 6.0;
/// The room between two blocks, and between two bands of them.
const BLOCK_GAP: f32 = 24.0;
const BAND_GAP: f32 = 12.0;

/// The height of one band whose blocks are no taller than a tile.
pub const BAND_H: f32 = CAPTION_H + CAPTION_GAP + TILE_H;

/// One block of a [`BlockRow`]: a caption over its content.
#[derive(Default)]
pub struct Block {
    pub caption: String,
    /// Beside the caption, muted monospace: a count ("3/12").
    pub note: String,
    /// The caption's hover text.
    pub tip: String,
    /// Its content's size.
    pub size: Vec2,
    /// It takes the width its band has left; `size.x` is the least it
    /// needs. The last block of a row.
    pub grow: bool,
}

/// Blocks side by side in bands: in each band the captions share one
/// line, the contents start on the next, and blocks that do not fit wrap
/// to a band under it. Measured first ([`BlockRow::new`], `height`), so
/// a panel can take exactly the room they need, then drawn.
pub struct BlockRow {
    blocks: Vec<Block>,
    /// Each block's band, left edge and width.
    spots: Vec<(usize, f32, f32)>,
    /// The least a band's content is tall.
    least: f32,
}

impl BlockRow {
    /// Lay `blocks` out in `width`; a band's content is at least `least`
    /// tall ([`TILE_H`] keeps a dock of one band the same height for
    /// everything).
    pub fn new(ui: &Ui, mut blocks: Vec<Block>, width: f32, least: f32) -> BlockRow {
        let width = width.floor();
        let (mut band, mut x) = (0, 0.0);
        let mut spots = Vec::with_capacity(blocks.len());
        for b in &mut blocks {
            // Never narrower than its caption.
            let note = if b.note.is_empty() { 0.0 } else { 8.0 + text_width(ui, &b.note, &FontId::monospace(11.0)) };
            let caption = text_width(ui, &b.caption.to_uppercase(), &font(Role::Overline)) + note;
            b.size = egui::vec2(b.size.x.max(caption).min(width).ceil(), b.size.y.max(least).ceil());
            if x > 0.0 && x + b.size.x > width {
                band += 1;
                x = 0.0;
            }
            let w = if b.grow { width - x } else { b.size.x };
            spots.push((band, x, w));
            x += w + BLOCK_GAP;
        }
        BlockRow { blocks, spots, least }
    }

    /// The width block `i` got.
    pub fn width(&self, i: usize) -> f32 {
        self.spots[i].2
    }

    /// Block `i`'s content is `height` tall at the width it got.
    pub fn set_height(&mut self, i: usize, height: f32) {
        self.blocks[i].size.y = height.max(self.least).ceil();
    }

    /// Each band's content height.
    fn bands(&self) -> Vec<f32> {
        let mut out: Vec<f32> = Vec::new();
        for (b, (band, _, _)) in self.blocks.iter().zip(&self.spots) {
            out.resize(out.len().max(band + 1), self.least);
            out[*band] = out[*band].max(b.size.y);
        }
        out
    }

    /// The height of all bands.
    pub fn height(&self) -> f32 {
        let bands = self.bands();
        bands.iter().map(|h| CAPTION_H + CAPTION_GAP + h).sum::<f32>() + BAND_GAP * bands.len().saturating_sub(1) as f32
    }

    /// Draw them from the top left of `ui`; `add` draws the content of
    /// block `i` in a `ui` of its size.
    pub fn show(&self, ui: &mut Ui, id: impl std::hash::Hash, mut add: impl FnMut(&mut Ui, usize)) {
        let ws = theme::ws(ui);
        let id = egui::Id::new(id);
        let at = ui.cursor().min.round();
        let bands = self.bands();
        let tops: Vec<f32> = bands
            .iter()
            .scan(at.y, |y, h| {
                let top = *y;
                *y += CAPTION_H + CAPTION_GAP + h + BAND_GAP;
                Some(top)
            })
            .collect();
        for (i, (b, (band, x, w))) in self.blocks.iter().zip(&self.spots).enumerate() {
            let min = egui::pos2(at.x + x, tops[*band]);
            let mid = min.y + CAPTION_H / 2.0;
            let p = ui.painter();
            let r = p.text(egui::pos2(min.x, mid), Align2::LEFT_CENTER, b.caption.to_uppercase(), font(Role::Overline), ws.muted);
            if !b.note.is_empty() {
                p.text(egui::pos2(r.right() + 8.0, mid), Align2::LEFT_CENTER, &b.note, FontId::monospace(11.0), ws.muted);
            }
            if !b.tip.is_empty() {
                ui.interact(r, id.with(("caption", i)), Sense::hover()).on_hover_text(&b.tip);
            }
            let rect = egui::Rect::from_min_size(egui::pos2(min.x, min.y + CAPTION_H + CAPTION_GAP), egui::vec2(*w, b.size.y));
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id.with(("block", i))).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            child.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            // (A row is as tall as its controls, so they start at its top.)
            child.spacing_mut().interact_size.y = 24.0;
            add(&mut child, i);
        }
        let width = self.spots.iter().map(|(_, x, w)| x + w).fold(0.0, f32::max);
        ui.allocate_rect(egui::Rect::from_min_size(at, egui::vec2(width, self.height())), Sense::hover());
    }
}

/// A muted line under a control in a block: a control and this are as
/// tall as a tile.
pub fn under_note(ui: &mut Ui, text: &str) -> Response {
    let ws = theme::ws(ui);
    let f = font(Role::Caption);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.0), Sense::hover());
    let shown = fit_text(ui, text, &f, rect.width() + 0.5);
    let r = if shown == text { r } else { r.on_hover_text(text) };
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, shown, f, ws.muted);
    r
}

/// How a [`Tile`] looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileLook {
    /// A fact, or a thing in its place.
    #[default]
    Filled,
    /// Room for a thing: a dashed outline.
    Empty,
    /// A button.
    Action,
}

/// A small box with a label over its content: a fact (DV, 8P), what sits
/// on a weapon's mount, the drone in a rack, a button. All are
/// [`TILE_H`] tall.
#[derive(Default)]
pub struct Tile {
    /// The label; without one the content is centred.
    pub head: String,
    /// The label in the accent colour (a mount an accessory adds).
    pub head_accent: bool,
    pub body: String,
    /// The content is a value: monospace, never cut.
    pub value: bool,
    /// The content's colour (`None`: text, muted when empty).
    pub color: Option<Color32>,
    /// Before the content, with its colour.
    pub glyph: Option<(&'static str, Color32)>,
    pub look: TileLook,
    pub tip: String,
    /// It takes clicks.
    pub click: bool,
    /// A × that takes it out, with this hover text.
    pub remove: Option<String>,
    /// A dragged row may be dropped here.
    pub drop: bool,
}

/// What happened on a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileHit {
    Click,
    Remove,
    Drop,
}

fn tile_width(ui: &Ui, t: &Tile) -> f32 {
    let head = text_width(ui, &t.head, &FontId::proportional(10.5));
    let body = text_width(ui, &t.body, &tile_font(t)) + if t.glyph.is_some() { 18.0 } else { 0.0 };
    let w = head.max(body) + 16.0 + if t.remove.is_some() { 20.0 } else { 0.0 };
    if t.value { w.max(48.0).ceil() } else { w.clamp(56.0, TILE_NAME_W).ceil() }
}

fn tile_font(t: &Tile) -> FontId {
    if t.value { FontId::monospace(12.5) } else { FontId::proportional(12.5) }
}

/// Where each tile goes in `width`, and the size of all.
fn tile_flow(ui: &Ui, tiles: &[Tile], width: f32) -> (Vec<egui::Rect>, Vec2) {
    let (mut x, mut y, mut most) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut out = Vec::with_capacity(tiles.len());
    for t in tiles {
        let w = tile_width(ui, t).min(width);
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += TILE_H + TILE_GAP;
        }
        out.push(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, TILE_H)));
        most = most.max(x + w);
        x += w + TILE_GAP;
    }
    (out, egui::vec2(most, y + TILE_H))
}

/// The size [`tiles`] take in at most `width`.
pub fn tiles_size(ui: &Ui, tiles: &[Tile], width: f32) -> Vec2 {
    tile_flow(ui, tiles, width).1
}

/// Tiles in a row (more rows when they do not fit). Hovering one that
/// takes clicks lifts it. Returns the tile and what happened on it.
pub fn tiles(ui: &mut Ui, id: impl std::hash::Hash, tiles: &[Tile]) -> Option<(usize, TileHit)> {
    let id = egui::Id::new(id);
    let (spots, size) = tile_flow(ui, tiles, ui.available_width().round());
    let at = ui.cursor().min.round().to_vec2();
    let mut out = None;
    for (i, (t, spot)) in tiles.iter().zip(spots).enumerate() {
        let rect = spot.translate(at);
        let r = ui.interact(rect, id.with(i), if t.click { Sense::click() } else { Sense::hover() });
        let shown = draw_tile(ui, rect, t, r.hovered());
        // Its × lies on it (R20).
        if let Some(tip) = &t.remove {
            let x = egui::Rect::from_center_size(egui::pos2(shown.right() - 14.0, shown.center().y), Vec2::splat(20.0));
            let mut xu = ui.new_child(egui::UiBuilder::new().id_salt(id.with(("remove", i))).max_rect(x));
            if icon_button(&mut xu, icons::X, 20.0).on_hover_text(tip).clicked() {
                out = Some((i, TileHit::Remove));
            }
        }
        // (`hovered` is off while something is dragged.)
        if t.drop && ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.any_released()) {
            out = Some((i, TileHit::Drop));
        }
        let cut = !t.value && text_width(ui, &t.body, &tile_font(t)) > shown.width() - 16.0 - if t.glyph.is_some() { 18.0 } else { 0.0 } - if t.remove.is_some() { 20.0 } else { 0.0 };
        let tip = [if cut { t.body.as_str() } else { "" }, t.tip.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
        let r = if t.click { r.on_hover_cursor(egui::CursorIcon::PointingHand) } else { r };
        if r.clicked() {
            out = Some((i, TileHit::Click));
        }
    }
    ui.allocate_rect(egui::Rect::from_min_size(at.to_pos2(), size), Sense::hover());
    out
}

/// Paint a tile in `rect`; returns where it shows (lifted when hovered).
fn draw_tile(ui: &Ui, rect: egui::Rect, t: &Tile, hovered: bool) -> egui::Rect {
    let ws = theme::ws(ui);
    let lit = t.drop && ui.rect_contains_pointer(rect);
    let lift = ui.ctx().animate_bool_with_time(egui::Id::new(("tile_lift", rect.min.x as i32, rect.min.y as i32, t.body.as_str())), (hovered && t.click) || lit, 0.12);
    let rect = rect.translate(egui::vec2(0.0, -(2.0 * lift).round()));
    let p = ui.painter();
    let radius = CornerRadius::same(6);
    match t.look {
        _ if t.drop => {
            p.rect(rect, radius, if lit { ws.accent.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::new(if lit { 2.0_f32 } else { 1.0 }, ws.accent), StrokeKind::Inside);
        }
        TileLook::Empty => {
            let r = rect.shrink(0.5);
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            for s in pts.windows(2) {
                p.add(egui::Shape::dashed_line(&[s[0], s[1]], Stroke::new(1.0_f32, ws.control), 4.0, 3.0));
            }
        }
        TileLook::Filled => {
            p.rect(rect, radius, if t.click { lerp_color(ws.well, ws.hover, lift) } else { ws.well }, Stroke::new(1.0_f32, if t.click { ws.control } else { ws.divider }), StrokeKind::Inside);
        }
        TileLook::Action => {
            p.rect(rect, radius, if hovered { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, if hovered { ws.control } else { ws.divider }), StrokeKind::Inside);
        }
    }
    let ink = t.color.unwrap_or(if t.look == TileLook::Empty { ws.muted } else { ws.text });
    let mut x = rect.left() + 8.0;
    let mid = if t.head.is_empty() { rect.center().y } else { rect.bottom() - 14.0 };
    if !t.head.is_empty() {
        p.text(egui::pos2(x, rect.top() + 12.0), Align2::LEFT_CENTER, &t.head, FontId::proportional(10.5), if t.head_accent { ws.accent } else { ws.muted });
    }
    if let Some((g, c)) = t.glyph {
        icons::paint(p, egui::Rect::from_min_size(egui::pos2(x, mid - 7.0), Vec2::splat(14.0)), g, 12.5, c);
        x += 18.0;
    }
    let room = rect.right() - 8.0 - x - if t.remove.is_some() { 20.0 } else { 0.0 };
    let body = if t.value { t.body.clone() } else { fit_text(ui, &t.body, &tile_font(t), room + 0.5) };
    p.text(egui::pos2(x, mid), Align2::LEFT_CENTER, body, tile_font(t), ink);
    rect
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// The least width of a [`dropdown`] that shows `text` whole.
pub fn dropdown_width(ui: &Ui, glyph: Option<&str>, text: &str) -> f32 {
    (text_width(ui, text, &FontId::proportional(12.5)) + 36.0 + if glyph.is_some() { 19.0 } else { 0.0 }).ceil()
}

/// A field that opens a list: an optional icon, its value (cut with "…"
/// when it does not fit, whole on hover) and a caret. With `head`, a tile
/// with that label over the value. `menu` draws the list; it stays open
/// until an entry closes it (`ui.close()`) or a click beside it.
#[allow(clippy::too_many_arguments)]
pub fn dropdown(ui: &mut Ui, id: impl std::hash::Hash, glyph: Option<&str>, head: &str, text: &str, ink: Option<Color32>, tip: &str, size: Vec2, menu: impl FnOnce(&mut Ui)) -> Response {
    let ws = theme::ws(ui);
    let id = egui::Id::new(id);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let r = ui.interact(rect, id, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), id.with("menu"));
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(if size.y > 30.0 { 6 } else { 5 }), if r.hovered() { ws.hover } else { ws.well }, Stroke::new(1.0_f32, if open { ws.primary } else { ws.control }), StrokeKind::Inside);
    let mut x = rect.left() + 8.0;
    let mid = if head.is_empty() { rect.center().y } else { rect.bottom() - 14.0 };
    if !head.is_empty() {
        p.text(egui::pos2(x, rect.top() + 12.0), Align2::LEFT_CENTER, head, FontId::proportional(10.5), ws.muted);
    }
    if let Some(g) = glyph {
        icons::paint(p, egui::Rect::from_min_size(egui::pos2(x, mid - 7.0), Vec2::splat(14.0)), g, 13.0, ws.muted);
        x += 19.0;
    }
    icons::paint(p, egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(14.0)), icons::CARET_DOWN, 11.0, ws.muted);
    let font = FontId::proportional(12.5);
    let shown = fit_text(ui, text, &font, rect.right() - 27.5 - x);
    let cut = shown != text;
    p.text(egui::pos2(x, mid), Align2::LEFT_CENTER, shown, font, ink.unwrap_or(ws.text));
    let tip = [if cut { text } else { "" }, tip].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = if tip.is_empty() || open { r } else { r.on_hover_text(tip) };
    egui::Popup::menu(&r).id(id.with("menu")).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width((size.x - 12.0).max(180.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        menu(ui);
    });
    r
}

/// An entry of a [`dropdown`]'s list: a check on what is set now (or an
/// icon), its name, a muted note on the right. A click closes the list.
pub fn menu_entry(ui: &mut Ui, on: bool, glyph: Option<&str>, text: &str, note: &str, enabled: bool) -> bool {
    let ws = theme::ws(ui);
    let (font, small) = (FontId::proportional(12.5), FontId::proportional(11.5));
    let need = 26.0 + text_width(ui, text, &font) + if note.is_empty() { 0.0 } else { 16.0 + text_width(ui, note, &small) } + 8.0;
    let w = ui.available_width().max(need).ceil();
    let (rect, r) = ui.allocate_exact_size(egui::vec2(w, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if enabled && r.hovered() {
        p.rect_filled(rect, CornerRadius::same(4), ws.hover);
    }
    if let Some(g) = if on { Some(icons::CHECK) } else { glyph } {
        icons::paint(p, egui::Rect::from_min_size(egui::pos2(rect.left() + 6.0, rect.center().y - 7.0), Vec2::splat(14.0)), g, 12.5, if on { ws.accent } else { ws.muted });
    }
    p.text(egui::pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, text, font, if enabled { ws.text } else { ws.muted });
    if !note.is_empty() {
        p.text(egui::pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, note, small, ws.muted);
    }
    let r = if enabled { r.on_hover_cursor(egui::CursorIcon::PointingHand) } else { r };
    if r.clicked() {
        ui.close();
    }
    r.clicked()
}

const NOTES_FONT: f32 = 12.5;
/// Longer notes scroll inside their field.
const NOTES_MOST: f32 = 172.0;

/// How tall [`notes_field`] is for `text` in `width`: a tile, more when
/// the text has more lines.
pub fn notes_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let g = ui.painter().layout(text.to_owned(), FontId::proportional(NOTES_FONT), Color32::PLACEHOLDER, (width - 18.0).max(40.0));
    (g.size().y + 14.0).clamp(TILE_H, NOTES_MOST).ceil()
}

/// A notes field that fills `ui` (make it [`notes_height`] tall).
pub fn notes_field(ui: &mut Ui, id: impl std::hash::Hash, text: &mut String, hint: &str) -> Response {
    let ws = theme::ws(ui);
    let id = egui::Id::new(id);
    let rect = ui.max_rect();
    let back = ui.interact(rect, id.with("back"), Sense::click()).on_hover_cursor(egui::CursorIcon::Text);
    let on = ui.memory(|m| m.has_focus(id));
    ui.painter().rect(rect, CornerRadius::same(6), ws.well, Stroke::new(1.0_f32, if on { ws.primary } else { ws.control }), StrokeKind::Inside);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(9.0, 7.0))));
    let r = egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, false]).show(&mut child, |ui| {
        ui.add(egui::TextEdit::multiline(text).id(id).frame(false).margin(egui::Margin::ZERO).font(FontId::proportional(NOTES_FONT)).hint_text(hint).desired_rows(1).desired_width(f32::INFINITY))
    });
    if back.clicked() {
        r.inner.request_focus();
    }
    r.inner
}
