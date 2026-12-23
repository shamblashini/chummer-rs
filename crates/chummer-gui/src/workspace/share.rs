//! Who sees a thing, said the same way everywhere (docs/design/ui-guidelines.md,
//! R45): one chip per item ([`visibility_chip`]) that opens one popover
//! (GM only, All players, Choose players), and a confirm with a preview
//! when a whole item (a notes page, a board, the knowledge base) becomes
//! visible to more people ([`reveal_dialog`]).
//!
//! The chip is amber (the theme's warning colour) whenever players see the
//! item, muted when only the GM does.

use eframe::egui::{self, Color32, CornerRadius, FontId, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

use chummer_core::campaign::notes::NoteShare;
use chummer_core::campaign::scene::Visibility;
use chummer_core::lang::Language;

use super::{dialog, icons, widgets};
use crate::theme;

/// Who sees an item besides its owner and the GM.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Share {
    /// The GM only (a player's own item: they and the GM).
    #[default]
    Gm,
    /// Every player of the campaign.
    All,
    /// These players (member keys, hex).
    Chosen(Vec<String>),
}

impl Share {
    /// No one chosen is the GM only.
    pub fn normal(&self) -> Share {
        match self {
            Share::Chosen(k) if k.is_empty() => Share::Gm,
            s => s.clone(),
        }
    }

    /// Whether players see it at all.
    pub fn shared(&self) -> bool {
        self.normal() != Share::Gm
    }

    /// The players of `players` (key, name) who see it.
    fn viewers<'a>(&self, players: &'a [(String, String)]) -> Vec<&'a (String, String)> {
        match self.normal() {
            Share::Gm => Vec::new(),
            Share::All => players.iter().collect(),
            Share::Chosen(k) => players.iter().filter(|p| k.contains(&p.0)).collect(),
        }
    }

    /// Whether going from `self` to `new` lets someone see the item who
    /// did not (then it asks first). Hiding or narrowing never does.
    pub fn reveals(&self, new: &Share, players: &[(String, String)]) -> bool {
        match (self.normal(), new.normal()) {
            (_, Share::Gm) | (Share::All, _) => false,
            (Share::Gm, _) => true,
            (Share::Chosen(a), Share::All) => players.is_empty() || players.iter().any(|p| !a.contains(&p.0)),
            (Share::Chosen(a), Share::Chosen(b)) => b.iter().any(|k| !a.contains(k)),
        }
    }
}

impl From<&NoteShare> for Share {
    fn from(s: &NoteShare) -> Share {
        match s {
            NoteShare::Private => Share::Gm,
            NoteShare::Everyone => Share::All,
            NoteShare::Members(m) => Share::Chosen(m.clone()),
        }
    }
}

impl From<Share> for NoteShare {
    fn from(s: Share) -> NoteShare {
        match s.normal() {
            Share::Gm => NoteShare::Private,
            Share::All => NoteShare::Everyone,
            Share::Chosen(m) => NoteShare::Members(m),
        }
    }
}

impl From<&Visibility> for Share {
    fn from(v: &Visibility) -> Share {
        match v {
            Visibility::Gm => Share::Gm,
            Visibility::Players => Share::All,
            Visibility::Members(m) => Share::Chosen(m.clone()),
        }
    }
}

impl From<Share> for Visibility {
    fn from(s: Share) -> Visibility {
        match s.normal() {
            Share::Gm => Visibility::Gm,
            Share::All => Visibility::Players,
            Share::Chosen(m) => Visibility::Members(m),
        }
    }
}

/// The players of an online campaign (member key, name), for the chip;
/// none offline or before the membership came.
pub fn players_of(session: Option<&chummer_sync::PlayerSession>) -> Vec<(String, String)> {
    let Some(r) = session.map(|s| s.replica()) else { return Vec::new() };
    let Some(m) = r.membership() else { return Vec::new() };
    m.members.iter().filter(|x| x.role != chummer_net::invite::Role::Gm).map(|x| (chummer_sync::notes::member_key(&x.id), x.name.clone())).collect()
}

/// How the chip words its choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words {
    /// The GM's item: "GM only", "All players", the names.
    Item,
    /// A player's own item: "You and the GM", "All players", the names.
    Own,
    /// A chat message: "To the GM", "To everyone", "To Anna".
    Chat,
    /// A roll: "Roll for the GM", "Roll for everyone" (no chosen players).
    Roll,
    /// A conversation: "GM only", or the players in it by name (they are
    /// its members: nobody is chosen here).
    Members,
}

/// "Anna", "Anna and Bob", "Anna, Bob and Cleo".
pub fn names(lang: &Language, names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} {} {last}", rest.join(", "), lang.tr("and")),
    }
}

/// The words of the three choices, in the popover's order.
fn choice_words(lang: &Language, words: Words) -> [String; 3] {
    let gm = match words {
        Words::Item | Words::Members => lang.tr("GM only"),
        Words::Own => lang.tr("You and the GM"),
        Words::Chat => lang.tr("To the GM"),
        Words::Roll => lang.tr("Roll for the GM"),
    };
    let all = match words {
        Words::Item | Words::Own => lang.tr("All players"),
        Words::Chat => lang.tr("To everyone"),
        Words::Roll => lang.tr("Roll for everyone"),
        Words::Members => lang.tr("The players in it"),
    };
    [gm, all, lang.tr("Choose players")]
}

/// What the chip says (and its icon), fitting `room` points: the chosen
/// players' names, or their number when the names do not fit.
pub fn chip_text(ui: &Ui, lang: &Language, share: &Share, words: Words, players: &[(String, String)], room: f32) -> (&'static str, String) {
    let [gm, all, _] = choice_words(lang, words);
    match share.normal() {
        Share::Gm => (icons::EYE_SLASH, gm),
        Share::All if words == Words::Members => (icons::USERS, chosen_names(ui, lang, &players.iter().map(|p| p.0.clone()).collect::<Vec<_>>(), players, room)),
        Share::All => (icons::USERS, all),
        Share::Chosen(k) => {
            let text = chosen_names(ui, lang, &k, players, room);
            let text = if words == Words::Chat { lang.tr_fmt("To {0}", &[&text]) } else { text };
            (if k.len() == 1 { icons::USER } else { icons::USERS }, text)
        }
    }
}

/// The chosen players' names ("Anna, Bob"), or their number ("3 players")
/// when the names do not fit `room` points.
fn chosen_names(ui: &Ui, lang: &Language, keys: &[String], players: &[(String, String)], room: f32) -> String {
    let known: Vec<&str> = players.iter().filter(|p| keys.contains(&p.0)).map(|p| p.1.as_str()).collect();
    let list = known.join(", ");
    let wide = ui.painter().layout_no_wrap(list.clone(), FontId::proportional(12.0), Color32::PLACEHOLDER).size().x;
    if known.len() == keys.len() && wide <= room {
        list
    } else {
        widgets::count(lang, keys.len() as i64, "{0} player", "{0} players")
    }
}

/// The width [`visibility_chip`] takes (`compact`: [`visibility_chip_compact`]):
/// reserve it before laying out the rest.
pub fn chip_width(ui: &Ui, lang: &Language, share: &Share, words: Words, players: &[(String, String)], compact: bool) -> f32 {
    if compact {
        return CHIP_COMPACT;
    }
    let (_, text) = chip_text(ui, lang, share, words, players, CHIP_ROOM);
    ui.painter().layout_no_wrap(text, FontId::proportional(12.0), Color32::PLACEHOLDER).size().x + CHIP_EXTRA
}

/// The most room the chosen players' names take in the chip.
const CHIP_ROOM: f32 = 170.0;
/// The chip's icons and margins around its text.
const CHIP_EXTRA: f32 = 50.0;
/// The compact chip's width: its icon and caret.
const CHIP_COMPACT: f32 = 44.0;

/// [`visibility_chip`] as its icon and caret only, for a narrow place (the
/// chat composer): the words show on hover and in the popover.
pub fn visibility_chip_compact(ui: &mut Ui, id: impl std::hash::Hash, share: &Share, words: Words, players: &[(String, String)], tips: [&str; 3], lang: &Language) -> Option<Share> {
    chip(ui, id, share, words, players, tips, lang, true)
}

/// The chip: who sees the item, amber when players do. A click opens the
/// popover; returns the new choice when one was made. `tips` say what
/// each choice means for this kind of item (GM only, All players, Choose
/// players); `players` (key, name) are those one may choose, and with
/// none "Choose players" says there are none yet.
pub fn visibility_chip(ui: &mut Ui, id: impl std::hash::Hash, share: &Share, words: Words, players: &[(String, String)], tips: [&str; 3], lang: &Language) -> Option<Share> {
    chip(ui, id, share, words, players, tips, lang, false)
}

#[allow(clippy::too_many_arguments)]
fn chip(ui: &mut Ui, id: impl std::hash::Hash, share: &Share, words: Words, players: &[(String, String)], tips: [&str; 3], lang: &Language, compact: bool) -> Option<Share> {
    let ws = theme::ws(ui);
    let (glyph, text) = chip_text(ui, lang, share, words, players, CHIP_ROOM);
    let shared = share.shared();
    let ink = if shared { ws.warning } else { ws.muted };
    let font = FontId::proportional(12.0);
    let g = (!compact).then(|| ui.painter().layout_no_wrap(text.clone(), font, ink));
    let w = g.as_ref().map_or(CHIP_COMPACT, |g| g.size().x + CHIP_EXTRA);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let fill = if shared { ws.warning.gamma_multiply(0.14) } else if resp.hovered() { ws.hover } else { Color32::TRANSPARENT };
        let border = if shared { ws.warning.gamma_multiply(0.7) } else { ws.control };
        ui.painter().rect(rect, CornerRadius::same(12), fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 7.0), egui::vec2(14.0, 14.0)), glyph, 13.0, ink);
        if let Some(g) = g {
            ui.painter().galley(egui::pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0), g, ink);
        }
        icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(rect.right() - 20.0, rect.center().y - 6.0), egui::vec2(12.0, 12.0)), icons::CARET_DOWN, 10.0, ink);
    }
    let tip = match share.normal() {
        Share::Gm => tips[0],
        Share::All => tips[1],
        Share::Chosen(_) => tips[2],
    };
    // Compact: the words are on hover.
    let resp = if compact { resp.on_hover_text(format!("{text}: {tip}")) } else { resp.on_hover_text(tip) };
    let mut out = None;
    let choose = !matches!(words, Words::Roll | Words::Members);
    let id = egui::Id::new(("visibility_chip", id));
    // "Choose players" picked while no one is chosen yet: the ticks show.
    let choosing_id = id.with("choosing");
    // The ticks, staged until the button at the bottom takes them.
    let staged_id = id.with("staged");
    if !egui::Popup::is_id_open(ui.ctx(), id) {
        ui.ctx().data_mut(|d| {
            d.remove::<bool>(choosing_id);
            d.remove::<Vec<String>>(staged_id);
        });
    }
    let choosing = ui.ctx().data(|d| d.get_temp::<bool>(choosing_id).unwrap_or(false));
    egui::Popup::menu(&resp).id(id).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(240.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let words_of = choice_words(lang, words);
        let now = share.normal();
        let current = match now {
            Share::Chosen(_) => 2,
            _ if choosing => 2,
            Share::Gm => 0,
            Share::All => 1,
        };
        let glyphs = [icons::EYE_SLASH, icons::USERS, icons::USER];
        for i in 0..if choose { 3 } else { 2 } {
            let on = i == current;
            let (r, row) = ui.allocate_exact_size(egui::vec2(240.0, 26.0), Sense::click());
            if on || row.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(4), if on { ws.selection } else { ws.hover });
            }
            let ink = if i == 0 { ws.muted } else { ws.warning };
            icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(r.left() + 6.0, r.center().y - 7.0), egui::vec2(14.0, 14.0)), glyphs[i], 13.0, ink);
            ui.painter().text(egui::pos2(r.left() + 26.0, r.center().y), egui::Align2::LEFT_CENTER, &words_of[i], FontId::proportional(12.5), ws.text);
            if on {
                icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(r.right() - 20.0, r.center().y - 7.0), egui::vec2(14.0, 14.0)), icons::CHECK, 12.0, ws.accent);
            }
            let row = row.on_hover_text(tips[i]).on_hover_cursor(egui::CursorIcon::PointingHand);
            if row.clicked() && !on {
                match i {
                    0 => {
                        out = Some(Share::Gm);
                        ui.close();
                    }
                    1 => {
                        out = Some(Share::All);
                        ui.close();
                    }
                    // Chosen: the ticks show, none ticked; nothing changes
                    // before the first tick.
                    _ => ui.ctx().data_mut(|d| d.insert_temp(choosing_id, true)),
                }
            }
        }
        if choose && current == 2 {
            let mut staged = ui.ctx().data(|d| d.get_temp::<Vec<String>>(staged_id)).unwrap_or_else(|| match &now {
                Share::Chosen(k) => k.clone(),
                _ => Vec::new(),
            });
            ui.add_space(2.0);
            if players.is_empty() {
                ui.label(widgets::text(lang.tr("No players yet: invite them on the Players page."), widgets::Role::Caption, ws.muted));
            }
            egui::Frame::new().inner_margin(egui::Margin { left: 26, right: 4, top: 0, bottom: 2 }).show(ui, |ui| {
                for (key, name) in players {
                    let mut on = staged.contains(key);
                    if widgets::check(ui, &mut on, name).changed() {
                        if on {
                            staged.push(key.clone());
                        } else {
                            staged.retain(|x| x != key);
                        }
                    }
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(staged_id, staged.clone()));
            // One button takes the ticks: one confirm, not one per tick.
            let new = Share::Chosen(staged.clone());
            if !staged.is_empty() && new.normal() != now {
                let names = chosen_names(ui, lang, &staged, players, CHIP_ROOM);
                let label = if words == Words::Chat {
                    lang.tr_fmt("To {0}", &[&names])
                } else if now.reveals(&new, players) {
                    lang.tr_fmt("Show to {0}", &[&names])
                } else {
                    lang.tr("Save")
                };
                ui.add_space(4.0);
                if widgets::button(ui, None, &label, widgets::Look::Primary, 24.0).clicked() {
                    out = Some(new);
                    ui.close();
                }
            }
        }
    });
    out
}

/// The confirm's sentence: who will see `title` now (those who did not
/// before), then `after` ("Secret blocks stay hidden.").
pub fn reveal_text(lang: &Language, old: &Share, new: &Share, players: &[(String, String)], title: &str, after: &str) -> String {
    let who = match new.normal() {
        Share::All => lang.tr("All players"),
        n => {
            let before: Vec<&String> = old.viewers(players).iter().map(|p| &p.0).collect();
            let added: Vec<&str> = n.viewers(players).into_iter().filter(|p| !before.contains(&&p.0)).map(|p| p.1.as_str()).collect();
            if added.is_empty() {
                lang.tr("The players you chose")
            } else {
                names(lang, &added)
            }
        }
    };
    let s = lang.tr_fmt("{0} will see \"{1}\" now.", &[&who, &title]);
    if after.is_empty() {
        s
    } else {
        format!("{s} {after}")
    }
}

/// What the confirm asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevealDo {
    Show,
    Cancel,
    /// "View as player", for an item whose preview is not in the dialog
    /// (a board: its player view).
    Preview,
}

/// The confirm shown before an item becomes visible to more people: its
/// sentence, a "View as player" link, then "Show to them" and Cancel.
/// With `preview`, the link opens the player's view inside the dialog;
/// without, it answers [`RevealDo::Preview`].
pub fn reveal_dialog(ctx: &egui::Context, id: impl std::hash::Hash, text: &str, lang: &Language, preview: Option<&mut dyn FnMut(&mut Ui)>) -> Option<RevealDo> {
    let id = egui::Id::new(("reveal", id));
    let mut open = ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let mut out = None;
    dialog::modal(ctx, id, if open { 520.0 } else { 420.0 }, |ui| {
        let ws = theme::ws(ui);
        dialog::heading(ui, &lang.tr("Show to players?"));
        ui.add_space(4.0);
        ui.label(widgets::text(text, widgets::Role::Body, ws.text));
        ui.add_space(4.0);
        let link = if open { lang.tr("Hide the player's view") } else { lang.tr("View as player") };
        if ui.link(widgets::text(format!("{} {link}", icons::EYE), widgets::Role::Caption, ws.accent)).clicked() {
            match preview {
                Some(_) => open = !open,
                None => out = Some(RevealDo::Preview),
            }
        }
        if let (true, Some(p)) = (open, preview) {
            ui.add_space(4.0);
            egui::Frame::new().fill(ws.well).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| p(ui));
            });
        }
        dialog::buttons(ui, |ui| {
            if dialog::button(ui, &lang.tr("Show to them"), true).clicked() {
                out = Some(RevealDo::Show);
            }
            if dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                out = Some(RevealDo::Cancel);
            }
        });
    });
    if out.is_some() {
        open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reveals_and_the_sentence() {
        let p = |k: &str, n: &str| (k.to_owned(), n.to_owned());
        let players = vec![p("a", "Anna"), p("b", "Bob"), p("c", "Cleo")];
        let chosen = |k: &[&str]| Share::Chosen(k.iter().map(|s| s.to_string()).collect());
        assert!(Share::Gm.reveals(&Share::All, &players));
        assert!(Share::Gm.reveals(&chosen(&["a"]), &players));
        assert!(!Share::Gm.reveals(&chosen(&[]), &players), "no one chosen is GM only");
        assert!(!Share::All.reveals(&Share::Gm, &players) && !Share::All.reveals(&chosen(&["a"]), &players), "narrowing never asks");
        assert!(chosen(&["a"]).reveals(&chosen(&["a", "b"]), &players));
        assert!(!chosen(&["a", "b"]).reveals(&chosen(&["a"]), &players));
        assert!(chosen(&["a"]).reveals(&Share::All, &players));
        assert!(!chosen(&["a", "b", "c"]).reveals(&Share::All, &players), "everyone saw it already");
        let lang = Language::default();
        assert_eq!(reveal_text(&lang, &chosen(&["a"]), &chosen(&["a", "b", "c"]), &players, "Docks", "Secret blocks stay hidden."), "Bob and Cleo will see \"Docks\" now. Secret blocks stay hidden.");
        assert_eq!(reveal_text(&lang, &Share::Gm, &Share::All, &players, "Docks", ""), "All players will see \"Docks\" now.");
        assert_eq!(names(&lang, &["Anna", "Bob", "Cleo"]), "Anna, Bob and Cleo");
        assert_eq!(NoteShare::from(chosen(&[])), NoteShare::Private);
        assert_eq!(Visibility::from(Share::from(&Visibility::Members(vec!["a".into()]))), Visibility::Members(vec!["a".into()]));
    }
}
