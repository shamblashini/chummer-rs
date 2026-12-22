//! Help with the rules where play happens: a rule chip on a roll or an
//! exchange that unfolds the rule, "?" hints beside actions and pool
//! modifiers, game terms underlined in rule texts, and the "Learning"
//! switch that turns the hints and underlines on.
//!
//! The rules' texts come from the knowledge base (the user's own, or the
//! campaign's); only which rule is meant is known to the app
//! ([`chummer_core::knowledge::concepts`]). A rule the base lacks shows
//! its book and page.

use std::sync::atomic::{AtomicU8, Ordering};

use chummer_core::knowledge::concepts::{self, Concept, GLOSSARY};
use chummer_core::lang::Language;
use eframe::egui::{self, RichText};

use crate::knowledge_ui;
use crate::workspace::{icons, widgets};

const LEARNING_KEY: &str = "learning";

/// The Learning switch: 0 not read yet, 1 off, 2 on, 3 never set (the
/// GM's suggestion, else off).
#[cfg(not(test))]
static LEARNING: AtomicU8 = AtomicU8::new(0);
/// The GM's suggestion (a campaign's member setting): 0 none, 1 off, 2 on.
#[cfg(not(test))]
static SUGGESTED: AtomicU8 = AtomicU8::new(0);

// (Tests run side by side, each on a thread: each its own switch.)
#[cfg(test)]
thread_local! {
    static LEARNING: AtomicU8 = const { AtomicU8::new(0) };
    static SUGGESTED: AtomicU8 = const { AtomicU8::new(0) };
}

#[cfg(not(test))]
fn switch<R>(f: impl FnOnce(&AtomicU8) -> R) -> R {
    f(&LEARNING)
}

#[cfg(test)]
fn switch<R>(f: impl FnOnce(&AtomicU8) -> R) -> R {
    LEARNING.with(f)
}

#[cfg(not(test))]
fn suggested<R>(f: impl FnOnce(&AtomicU8) -> R) -> R {
    f(&SUGGESTED)
}

#[cfg(test)]
fn suggested<R>(f: impl FnOnce(&AtomicU8) -> R) -> R {
    SUGGESTED.with(f)
}

/// The GM's suggestion, from the campaigns this app plays in (the first
/// that has one): the default until the user flips the switch.
pub fn suggest_from(joined: &[crate::online::JoinedCampaign]) {
    let s = joined
        .iter()
        .filter(|j| !j.gm)
        .find_map(|j| j.session.try_replica().and_then(|r| r.membership().and_then(|m| m.members.iter().find(|x| x.id == m.you).and_then(|x| x.learning))));
    suggested(|l| l.store(match s { None => 0, Some(false) => 1, Some(true) => 2 }, Ordering::Relaxed));
}

/// Set the GM's suggestion directly (tests).
#[cfg(test)]
pub fn suggest(on: Option<bool>) {
    suggested(|l| l.store(match on { None => 0, Some(false) => 1, Some(true) => 2 }, Ordering::Relaxed));
}

/// The GM's suggestion, if any.
pub fn suggestion() -> Option<bool> {
    match suggested(|l| l.load(Ordering::Relaxed)) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Whether the user set the switch themselves.
pub fn learning_chosen() -> bool {
    learning();
    switch(|l| l.load(Ordering::Relaxed)) != 3
}

/// Whether the user wants the learning aids: the "?" hints, the game
/// terms underlined, and rule chips open on the newest roll. Their own
/// choice (gui.ini), else the GM's suggestion, else off.
pub fn learning() -> bool {
    let v = match switch(|l| l.load(Ordering::Relaxed)) {
        0 => {
            // (Tests start unset: gui.ini is shared.)
            let saved = if cfg!(test) { None } else { crate::theme::load_value(LEARNING_KEY) };
            let v = match saved.as_deref() {
                Some("on") => 2,
                Some("off") => 1,
                _ => 3,
            };
            switch(|l| l.store(v, Ordering::Relaxed));
            v
        }
        v => v,
    };
    match v {
        3 => suggested(|l| l.load(Ordering::Relaxed)) == 2,
        v => v == 2,
    }
}

/// Turn the learning aids on or off (kept in gui.ini).
pub fn set_learning(on: bool) {
    switch(|l| l.store(if on { 2 } else { 1 }, Ordering::Relaxed));
    // (Tests share one gui.ini: their switch stays on their thread.)
    if cfg!(test) {
        return;
    }
    let _ = crate::theme::save_value(LEARNING_KEY, if on { "on" } else { "off" });
}

/// The rule's entry, if a knowledge base has it.
fn found(c: &Concept) -> Option<knowledge_ui::Found> {
    knowledge_ui::get(&c.key())
}

/// A rule's text: a house rule (the GM's edit of the book's text) first,
/// labelled, the book text folded under it; else the text.
pub fn rule_body(ui: &mut egui::Ui, lang: &Language, f: &knowledge_ui::Found, size: f32) {
    let ws = crate::theme::ws(ui);
    let v = &f.view;
    if v.changed() {
        widgets::small_chip(ui, &format!("{} {}", icons::GAVEL, lang.tr("House rule")), ws.accent);
        knowledge_ui::entry_text(ui, v.text(), v.title(), size, ws.text);
        let original = v.entry.original.clone().unwrap_or_default();
        egui::CollapsingHeader::new(RichText::new(lang.tr("Book text")).size(size - 1.0).color(ws.muted)).id_salt(("rule_book_text", &v.entry.key)).default_open(false).show(ui, |ui| {
            knowledge_ui::entry_text(ui, &original, v.title(), size - 0.5, ws.muted);
        });
    } else {
        knowledge_ui::entry_text(ui, v.text(), v.title(), size, ws.text);
    }
}

/// When the rule is not in any knowledge base: where it is in the book.
fn missing(ui: &mut egui::Ui, lang: &Language, c: &Concept) {
    let ws = crate::theme::ws(ui);
    ui.label(RichText::new(lang.tr_fmt("{0}. Import your PDFs in the Knowledge base to read it here.", &[&c.source().to_string()])).size(11.5).color(ws.muted));
}

/// A rule chip: the rule's name on a small pill; a click unfolds the
/// rule under it (and folds it again). `open`: unfolded at first.
pub fn chip(ui: &mut egui::Ui, lang: &Language, c: &Concept, salt: impl std::hash::Hash, open: bool) {
    let ws = crate::theme::ws(ui);
    let id = ui.make_persistent_id(("rule_chip", c.id, salt));
    let mut shown = ui.data_mut(|d| *d.get_temp_mut_or(id, open));
    let caret = if shown { icons::CARET_DOWN } else { icons::CARET_RIGHT };
    let text = format!("{} {}  {caret}", icons::SCALES, lang.tr(c.title));
    let g = ui.painter().layout_no_wrap(text, egui::FontId::proportional(11.5), ws.accent);
    let (r, resp) = ui.allocate_exact_size(g.size() + egui::vec2(14.0, 4.0), egui::Sense::click());
    let fill = if resp.hovered() { ws.hover } else { ws.well };
    ui.painter().rect(r, egui::CornerRadius::same(9), fill, egui::Stroke::new(1.0_f32, if shown { ws.accent } else { ws.divider }), egui::StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, ws.accent);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if shown { lang.tr("Fold the rule") } else { lang.tr("Read the rule") });
    if resp.clicked() {
        shown = !shown;
        ui.data_mut(|d| d.insert_temp(id, shown));
    }
    if shown {
        rule_panel(ui, lang, c, id);
    }
}

/// The rule unfolded under a chip: its text in a sunken box.
fn rule_panel(ui: &mut egui::Ui, lang: &Language, c: &Concept, id: egui::Id) {
    let ws = crate::theme::ws(ui);
    egui::Frame::new().fill(ws.well).stroke(egui::Stroke::new(1.0_f32, ws.divider)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match found(c) {
            Some(f) => {
                ui.label(RichText::new(format!("{} ({})", f.view.title(), c.source())).size(11.0).color(ws.muted));
                egui::ScrollArea::vertical().id_salt(id.with("text")).max_height(240.0).show(ui, |ui| rule_body(ui, lang, &f, 12.0));
            }
            None => missing(ui, lang, c),
        }
    });
}

/// The rule chips of a roll (its label and Edge), in a row, and `foot`
/// after them.
pub fn roll_chips(ui: &mut egui::Ui, lang: &Language, label: &str, edge: bool, salt: impl std::hash::Hash + Copy, open: bool, foot: Option<&mut dyn FnMut(&mut egui::Ui)>) {
    let cs = concepts::for_roll(label, edge, |s| lang.tr(s));
    if cs.is_empty() && foot.is_none() {
        return;
    }
    // (Beside buttons: a row as high as they are, the chips in its middle.)
    let pad = if foot.is_some() { 2.0 } else { 0.0 };
    let own = ui.spacing().interact_size.y;
    ui.spacing_mut().interact_size.y = if foot.is_some() { 22.0 } else { own };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        for c in &cs {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(pad);
                chip(ui, lang, c, salt, open);
            });
        }
        if let Some(foot) = foot {
            foot(ui);
        }
    });
    ui.spacing_mut().interact_size.y = own;
}

/// A "?" beside an action or a modifier: hover shows the rule, a click
/// opens it in the Knowledge base. Only with the learning aids on.
pub fn hint(ui: &mut egui::Ui, lang: &Language, id: &str) {
    if !learning() {
        return;
    }
    let Some(c) = concepts::concept(id) else { return };
    let ws = crate::theme::ws(ui);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::click());
    let color = if resp.hovered() { ws.accent } else { ws.muted };
    ui.painter().circle_stroke(r.center(), 6.5, egui::Stroke::new(1.0_f32, color));
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(10.0), color);
    let resp = resp.on_hover_cursor(egui::CursorIcon::Help).on_hover_ui(|ui| tip_body(ui, lang, c));
    if resp.clicked() && found(c).is_some() {
        knowledge_ui::request(ui.ctx(), knowledge_ui::Request::Show(c.key()));
    }
}

/// A rule in a tooltip: its name, where it is, the start of its text.
fn tip_body(ui: &mut egui::Ui, lang: &Language, c: &Concept) {
    let ws = crate::theme::ws(ui);
    ui.set_max_width(380.0);
    ui.label(RichText::new(lang.tr(c.title)).font(widgets::bold(13.0)).color(ws.text));
    match found(c) {
        Some(f) => {
            ui.label(RichText::new(c.source().to_string()).size(11.0).color(ws.muted));
            egui::ScrollArea::vertical().id_salt(("rule_tip", c.id)).max_height(220.0).show(ui, |ui| rule_body(ui, lang, &f, 12.0));
        }
        None => missing(ui, lang, c),
    }
}

/// Hover help for an action whose tip says what it does in the app: with
/// the learning aids on, the rule follows the tip.
pub fn tip_with_rule(resp: egui::Response, lang: &Language, tip: &str, id: Option<&str>) -> egui::Response {
    match id.and_then(concepts::concept).filter(|_| learning()) {
        Some(c) => resp.on_hover_ui(|ui| {
            ui.label(tip);
            ui.separator();
            tip_body(ui, lang, c);
        }),
        None => resp.on_hover_text(tip),
    }
}

/// The rule of an action of the battle map's action ring, by its label.
pub fn action_rule(label: &str, lang: &Language) -> Option<&'static str> {
    [("Take aim", "take_aim"), ("Full defense", "full_defense"), ("Cover", "cover"), ("Reload", "reload")].iter().find(|(en, _)| lang.tr(en) == label).map(|(_, id)| *id)
}

thread_local! {
    /// Inside a glossary tooltip: its text has no underlines of its own.
    static IN_GLOSSARY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A paragraph of a rule's text. With the learning aids on, the game
/// terms in it (Limit, glitch, Drain …) are underlined, and hovering one
/// shows its rule. `title`: the entry's own name (not underlined in it).
pub fn prose(ui: &mut egui::Ui, text: &str, title: &str, size: f32, color: egui::Color32) {
    if !learning() || IN_GLOSSARY.with(|g| g.get()) || text.len() > 2500 {
        ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap().selectable(true));
        return;
    }
    let parts = glossary_parts(text, title);
    if parts.iter().all(|(_, c)| c.is_none()) {
        ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap().selectable(true));
        return;
    }
    // (The rules' names are the game data's: in English.)
    let lang = Language::default();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 2.0);
        for (piece, concept) in &parts {
            match concept {
                Some(c) => {
                    let r = ui.add(egui::Label::new(RichText::new(*piece).size(size).color(color).underline()).sense(egui::Sense::hover()));
                    r.on_hover_cursor(egui::CursorIcon::Help).on_hover_ui(|ui| {
                        IN_GLOSSARY.with(|g| g.set(true));
                        tip_body(ui, &lang, c);
                        IN_GLOSSARY.with(|g| g.set(false));
                    });
                }
                None => {
                    // Word by word, so the line wraps as text does.
                    for w in piece.split_inclusive(' ') {
                        ui.label(RichText::new(w).size(size).color(color));
                    }
                }
            }
        }
    });
}

/// `text` cut into plain pieces and game terms (with their rule), the
/// terms found whole-word, case ignored, longest first.
fn glossary_parts<'a>(text: &'a str, title: &str) -> Vec<(&'a str, Option<&'static Concept>)> {
    let lower = text.to_lowercase();
    let own = title.to_lowercase();
    let mut out: Vec<(&str, Option<&Concept>)> = Vec::new();
    let mut at = 0;
    let mut plain = 0;
    let bytes = lower.as_bytes();
    while at < lower.len() {
        let word_start = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        let hit = word_start.then(|| GLOSSARY.iter().find(|(t, _)| lower[at..].starts_with(t) && !own.contains(*t) && lower.as_bytes().get(at + t.len()).is_none_or(|b| !b.is_ascii_alphanumeric()))).flatten();
        match hit.and_then(|(t, id)| concepts::concept(id).map(|c| (t.len(), c))) {
            Some((len, c)) if text.is_char_boundary(at) && text.is_char_boundary(at + len) => {
                if plain < at {
                    out.push((&text[plain..at], None));
                }
                out.push((&text[at..at + len], Some(c)));
                at += len;
                plain = at;
            }
            _ => {
                at += lower[at..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    if plain < text.len() {
        out.push((&text[plain..], None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_terms_are_found_whole() {
        let parts = glossary_parts("Roll against the limit; a critical glitch ends it. Limitless edges.", "");
        let terms: Vec<(&str, &str)> = parts.iter().filter_map(|(p, c)| c.map(|c| (*p, c.id))).collect();
        assert_eq!(terms, [("limit", "limits"), ("critical glitch", "glitches")], "not inside a longer word");
        assert_eq!(parts.iter().map(|(p, _)| *p).collect::<String>(), "Roll against the limit; a critical glitch ends it. Limitless edges.");
        assert!(glossary_parts("The limit of the Limit.", "Tests and Limits").iter().all(|(_, c)| c.is_none()), "not the entry's own term");
    }
}

#[cfg(test)]
mod learning_tests {
    use super::*;

    #[test]
    fn the_gms_suggestion_until_the_player_chooses() {
        assert!(!learning(), "off by default");
        suggest(Some(true));
        assert!(learning() && !learning_chosen(), "the GM's suggestion");
        set_learning(false);
        assert!(!learning() && learning_chosen(), "the player's own choice wins");
        suggest(None);
    }
}
