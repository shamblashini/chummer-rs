//! The GM's side of the messenger (`commlink`): writing as anyone, at any
//! place and date; changing, moving and deleting messages; pasting whole
//! conversations; names, portraits and members; and showing a
//! conversation to its players when it is ready.

use std::collections::BTreeMap;

use chummer_core::blob::BlobRef;
use chummer_core::lang::Language;
use chummer_sync::commlink::{split_date, Body, CommChange, Ident, Message, MessageChange, Pasted, PersonChange, Thread, ThreadChange, ThreadId, ThreadKind, Who, PARTY};
use eframe::egui::{self, Align2, CornerRadius, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::commlink::{choice_row, copy_entry, day_short, face, initials, preview, same_name, words, Draft, Messenger, Pay, View};
use super::share::{self, Share, Words};
use super::widgets::{Look, CONTROL_H};
use super::{dialog, icons, widgets};
use crate::theme::{self, WsPalette};

/// What the GM is doing in the open conversation.
#[derive(Default)]
pub(super) struct Tools {
    /// Write before this message (none: at the end).
    pub place: Option<u64>,
    /// The message being changed.
    pub editing: Option<u64>,
    /// The message looking for a new place.
    moving: Option<u64>,
    /// The in-game day and time the next messages get.
    dated: (String, String),
    /// Give the payment form the keys.
    pub pay_focus: bool,
    /// What was being written before an edit began.
    kept: Option<Kept>,
    /// The place the pointer is at: painted over the messages.
    mark: Option<(Rect, String)>,
    /// What is typed to find someone (or a new name).
    other: String,
    /// The members when their list was opened, in this order.
    listed: Vec<Who>,
    about: Option<About>,
    paste: Option<String>,
    delete: Option<Delete>,
    /// The Show to players dialog: whether it is news to them.
    show: Option<bool>,
}

struct Kept {
    draft: Draft,
    speaking: Option<Who>,
    dated: (String, String),
}

/// The Names and pictures dialog.
#[derive(Default)]
struct About {
    title: String,
    names: BTreeMap<Ident, String>,
    /// Whose portrait is being chosen.
    portrait: Option<Ident>,
}

#[derive(Clone, Copy, PartialEq)]
enum Delete {
    Message(u64),
    Thread,
}

impl Tools {
    /// The in-game date the next message gets (none: the calendar's, or
    /// its neighbour's in the past).
    pub fn date(&self) -> Option<String> {
        let (day, time) = (self.dated.0.trim(), self.dated.1.trim());
        match (day.is_empty(), time.is_empty() || !is_time(time)) {
            (true, _) => None,
            (_, true) => Some(day.to_owned()),
            _ => Some(format!("{day}, {time}")),
        }
    }

    fn set_date(&mut self, d: Option<&str>) {
        self.dated = d.map(split_date).map(|(d, t)| (d.to_owned(), t.unwrap_or_default().to_owned())).unwrap_or_default();
    }
}

fn is_time(t: &str) -> bool {
    split_date(&format!("x, {t}")).1.is_some()
}

/// The start of a message, to name it by.
fn start_of(lang: &Language, m: &Message) -> String {
    let p = preview(lang, &m.body);
    if p.chars().count() > 40 { p.chars().take(39).chain(['…']).collect() } else { p }
}

impl Messenger {
    /// Another conversation: what was going on in this one ends.
    pub(super) fn leave(&mut self) {
        if let Some(t) = self.open_thread() {
            let mut d = self.drafts.remove(&t).unwrap_or_default();
            self.stop_editing(t, &mut d);
            self.drafts.insert(t, d);
        }
        self.gm = Tools::default();
    }

    // ----- the head -----

    /// Who sees it, and the conversation's ⋯ menu (from the right).
    pub(super) fn gm_head(&mut self, ui: &mut Ui, lang: &Language, v: &View, t: &Thread, todo: &mut Vec<CommChange>) {
        let b = widgets::icon_button(ui, icons::DOTS_THREE_VERTICAL, 24.0).on_hover_text(lang.tr("More"));
        egui::Popup::menu(&b).show(|ui| {
            ui.set_width(220.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if widgets::menu_entry(ui, false, Some(icons::PENCIL_SIMPLE), &lang.tr("Names and pictures…"), "", true) {
                self.gm.about = Some(About { title: t.title.clone(), ..About::default() });
            }
            if widgets::menu_entry(ui, false, Some(icons::CLIPBOARD_TEXT), &lang.tr("Paste a conversation…"), "", true) {
                self.gm.paste = Some(String::new());
            }
            if t.id != PARTY && widgets::menu_entry(ui, false, Some(icons::TRASH), &lang.tr("Delete the conversation…"), "", true) {
                self.gm.delete = Some(Delete::Thread);
            }
        });
        let players = players(v, t);
        if players.is_empty() || t.id == PARTY {
            return;
        }
        let now = if t.shared { Share::All } else { Share::Gm };
        let tips = [lang.tr("Only you see it: prepare it in peace"), lang.tr("The players in it see it"), String::new()];
        let tips = [tips[0].as_str(), tips[1].as_str(), ""];
        let room = ui.available_width() - share::chip_width(ui, lang, &now, Words::Members, &players, false);
        let new = if room < 150.0 { share::visibility_chip_compact(ui, ("comm", t.id), &now, Words::Members, &players, tips, lang) } else { share::visibility_chip(ui, ("comm", t.id), &now, Words::Members, &players, tips, lang) };
        match new {
            Some(Share::Gm) => todo.push(CommChange::EditThread { id: t.id, change: ThreadChange::Shared { on: false, notify: false } }),
            Some(_) => self.gm.show = Some(false),
            None => {}
        }
    }

    // ----- between the messages -----

    /// The strip before message `m`: a click writes there (or moves a
    /// message there).
    pub(super) fn gm_gap(&mut self, ui: &mut Ui, lang: &Language, m: &Message, first: bool, todo: &mut Vec<CommChange>) {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 12.0, if first { 14.0 } else { 7.0 }), Sense::click());
        if m.seq == 0 {
            return;
        }
        let here = self.gm.place == Some(m.id);
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        let moving = self.gm.moving.filter(|x| *x != m.id);
        if r.hovered() || here && self.gm.mark.is_none() {
            let text = match (moving, here) {
                (Some(_), _) => lang.tr("Move here"),
                (None, true) => lang.tr("Writing here"),
                (None, false) => lang.tr("Write here"),
            };
            self.gm.mark = Some((rect, text));
        }
        if r.clicked() {
            match moving {
                Some(id) => {
                    todo.push(CommChange::EditMessage { id, change: MessageChange::Before(Some(m.id)) });
                    self.gm.moving = None;
                }
                None => self.write_before(m.id),
            }
        }
    }

    fn write_before(&mut self, id: u64) {
        self.gm.moving = None;
        self.gm.place = Some(id);
        self.focus = true;
    }

    /// Under the last message: the end, for a message that moves; then
    /// the marked place, over all.
    pub(super) fn gm_end(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, todo: &mut Vec<CommChange>) {
        if let Some(id) = self.gm.moving {
            let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 12.0, 22.0), Sense::click());
            if r.hovered() {
                self.gm.mark = Some((rect, lang.tr("Move to the end")));
            }
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                todo.push(CommChange::EditMessage { id, change: MessageChange::Before(None) });
                self.gm.moving = None;
            }
        }
        if let Some((rect, text)) = self.gm.mark.take() {
            let p = ui.painter();
            let y = rect.center().y;
            p.hline(rect.x_range(), y, Stroke::new(1.5_f32, ws.primary));
            let g = p.layout_no_wrap(text, widgets::bold(11.0), ws.on_primary);
            let pill = Rect::from_center_size(egui::pos2(rect.center().x, y), g.size() + egui::vec2(16.0, 4.0));
            p.rect_filled(pill, CornerRadius::same(9), ws.primary);
            p.galley(pill.center() - g.size() / 2.0, g, ws.on_primary);
        }
    }

    /// What a message has for the GM: a pen on one made up in a player's
    /// name, its menu (⋯ beside it, or a right click).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gm_message(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, m: &Message, r: &Response, rect: Rect, right: bool) {
        let mut x = 5.0;
        let beside = |x: f32, w: f32| if right { rect.left() - x - w } else { rect.right() + x };
        if m.written_by_gm && v.party().contains(&m.from) {
            let at = Rect::from_center_size(egui::pos2(beside(x, 14.0) + 7.0, rect.center().y), Vec2::splat(14.0));
            icons::paint(ui.painter(), at, icons::PENCIL_SIMPLE, 12.0, ws.muted);
            ui.interact(at, ui.id().with(("comm_pen", m.id)), Sense::hover()).on_hover_text(lang.tr("Written or changed by you. Players see nothing of it."));
            x += 18.0;
        }
        let more = Rect::from_min_size(egui::pos2(beside(x, 22.0), rect.center().y - 11.0), Vec2::splat(22.0));
        let id = ui.id().with(("comm_more", m.id));
        let menu = id.with("menu");
        let open = egui::Popup::is_id_open(ui.ctx(), menu);
        let zone = rect.union(more).expand2(egui::vec2(6.0, 2.0));
        if open || ui.rect_contains_pointer(zone) {
            let b = ui.interact(more, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if b.hovered() || open {
                ui.painter().rect_filled(more, CornerRadius::same(5), ws.hover);
            }
            icons::paint(ui.painter(), more, icons::DOTS_THREE, 14.0, if b.hovered() { ws.text } else { ws.muted });
            egui::Popup::menu(&b).id(menu).show(|ui| self.message_menu(ui, lang, v, m));
        }
        r.context_menu(|ui| self.message_menu(ui, lang, v, m));
        if self.gm.editing == Some(m.id) || self.gm.moving == Some(m.id) {
            ui.painter().rect_stroke(rect.expand(2.0), CornerRadius::same(13), Stroke::new(1.5_f32, ws.primary), StrokeKind::Outside);
        }
    }

    fn message_menu(&mut self, ui: &mut Ui, lang: &Language, v: &View, m: &Message) {
        copy_entry(ui, lang, &m.body);
        if widgets::menu_entry(ui, false, Some(icons::PENCIL_SIMPLE), &lang.tr("Edit"), "", true) {
            self.edit(m);
        }
        if widgets::menu_entry(ui, false, Some(icons::ARROW_LINE_UP), &lang.tr("Write before this"), "", true) {
            self.write_before(m.id);
        }
        if widgets::menu_entry(ui, false, Some(icons::ARROWS_DOWN_UP), &lang.tr("Move…"), "", v.messages(m.thread).nth(1).is_some()) {
            self.gm.moving = Some(m.id);
            self.gm.place = None;
        }
        if widgets::menu_entry(ui, false, Some(icons::TRASH), &lang.tr("Delete…"), "", true) {
            self.gm.delete = Some(Delete::Message(m.id));
        }
    }

    // ----- changing a message -----

    /// The field takes message `m`: its words, sender and date.
    fn edit(&mut self, m: &Message) {
        let mut d = self.drafts.remove(&m.thread).unwrap_or_default();
        self.stop_editing(m.thread, &mut d);
        self.gm.kept = Some(Kept { draft: d, speaking: self.speaking.get(&m.thread).cloned(), dated: self.gm.dated.clone() });
        self.gm.editing = Some(m.id);
        self.gm.moving = None;
        self.gm.set_date(m.game_date.as_deref());
        self.speaking.insert(m.thread, m.from.clone().into());
        let mut d = Draft { text: words(&m.body), ..Draft::default() };
        if let Body::Transfer { amount, to, note } = &m.body {
            d = Draft { pay: Some(Pay { amount: amount.to_string(), to: Some(to.clone()), note: note.clone(), move_money: None }), ..Draft::default() };
            self.gm.pay_focus = true;
        }
        self.drafts.insert(m.thread, d);
        self.focus = true;
    }

    /// Back to what was being written before the edit.
    pub(super) fn stop_editing(&mut self, t: ThreadId, d: &mut Draft) {
        self.gm.editing = None;
        if let Some(k) = self.gm.kept.take() {
            *d = k.draft;
            self.gm.dated = k.dated;
            match k.speaking {
                Some(w) => self.speaking.insert(t, w),
                None => self.speaking.remove(&t),
            };
        }
    }

    /// Whether the edited message may be left without words (a picture).
    pub(super) fn wordless(&self, v: &View) -> bool {
        self.gm.editing.and_then(|i| v.c.messages.get(&i)).is_some_and(|m| matches!(m.body, Body::Photo { .. }))
    }

    /// Takes the edit: what of the message differs.
    pub(super) fn gm_save(&mut self, v: &View, d: &mut Draft, from: Who, amount: Option<u64>, todo: &mut Vec<CommChange>) {
        let Some(m) = self.gm.editing.and_then(|i| v.c.messages.get(&i)) else { return };
        let text = d.text.trim().to_owned();
        let body = match &m.body {
            Body::Photo { picture, .. } => Body::Photo { picture: picture.clone(), caption: text },
            Body::File { blob, size, .. } => Body::File { blob: blob.clone(), name: text, size: *size },
            Body::Transfer { amount: a, to, note } => {
                let p = d.pay.clone().unwrap_or(Pay { note: note.clone(), ..Pay::default() });
                Body::Transfer { amount: amount.unwrap_or(*a), to: p.to.unwrap_or_else(|| to.clone()), note: p.note.trim().to_owned() }
            }
            _ => Body::Text(text),
        };
        let mut change = |change| todo.push(CommChange::EditMessage { id: m.id, change });
        if body != m.body {
            change(MessageChange::Body(body));
        }
        if v.known(&from).as_ref() != Some(&m.from) {
            change(MessageChange::From(from));
        }
        let date = self.gm.date();
        if date != m.game_date {
            change(MessageChange::Date(date));
        }
        let t = m.thread;
        self.stop_editing(t, d);
    }

    // ----- who writes, when -----

    /// Who writes (Alt+Up and Alt+Down switch); above the field, what it
    /// is doing when that is not simply writing.
    pub(super) fn gm_speaker(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, t: &Thread, me: Option<&Ident>) -> Option<Who> {
        let there = |i: &Option<u64>| i.and_then(|i| v.c.messages.get(&i)).filter(|m| m.thread == t.id);
        if self.gm.editing.is_some() && there(&self.gm.editing).is_none() {
            let mut d = self.drafts.remove(&t.id).unwrap_or_default();
            self.stop_editing(t.id, &mut d);
            self.drafts.insert(t.id, d);
        }
        self.gm.place = there(&self.gm.place).map(|m| m.id);
        self.gm.moving = there(&self.gm.moving).map(|m| m.id);
        let doing = match (there(&self.gm.editing), there(&self.gm.moving), there(&self.gm.place)) {
            (Some(m), ..) => Some((icons::PENCIL_SIMPLE, lang.tr_fmt("Changing “{0}”", &[&start_of(lang, m)]))),
            (_, Some(m), _) => Some((icons::ARROWS_DOWN_UP, lang.tr_fmt("Moving “{0}”: click between two messages", &[&start_of(lang, m)]))),
            (.., Some(m)) => Some((icons::ARROW_LINE_UP, lang.tr_fmt("Writing before “{0}”", &[&start_of(lang, m)]))),
            _ => None,
        };
        if let Some((glyph, text)) = doing {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(6), super::commlink::mix(ws.ground, ws.primary, 0.14));
            icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 7.0), Vec2::splat(14.0)), glyph, 13.0, ws.accent);
            let font = FontId::proportional(12.0);
            ui.painter().text(egui::pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, widgets::fit_text(ui, &text, &font, rect.width() - 62.0), font, ws.text);
            let mut x = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(egui::pos2(rect.right() - 26.0, rect.top() + 2.0), Vec2::splat(22.0))));
            let esc = !egui::Popup::is_any_open(ui.ctx()) && self.quiet() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            if widgets::icon_button(&mut x, icons::X, 22.0).on_hover_text(lang.tr("Leave it (Esc)")).clicked() || esc {
                if self.gm.editing.is_some() {
                    let mut d = self.drafts.remove(&t.id).unwrap_or_default();
                    self.stop_editing(t.id, &mut d);
                    self.drafts.insert(t.id, d);
                } else if self.gm.moving.take().is_none() {
                    self.gm.place = None;
                }
                self.focus = true;
            }
        }
        let party = v.party();
        let mut all: Vec<Who> = v.shown_members(t, None).into_iter().map(Who::Is).collect();
        // In the party's conversation nobody is lit before a pick: what is
        // written there would be a player's words by accident.
        // (On the page of a character of the GM's own, that one.)
        let own = me.filter(|m| !party.contains(m)).cloned().map(Who::Is);
        let mut on = self.speaking.get(&t.id).cloned().or(own).or_else(|| all.iter().find(|w| t.kind != ThreadKind::Party && v.known(w).is_some_and(|i| !party.contains(&i))).cloned());
        if let Some(w) = on.as_mut() {
            if let Some(i) = v.known(w) {
                *w = Who::Is(i);
            }
            if !all.contains(w) {
                all.push(w.clone());
            }
        }
        let step = ui.input_mut(|i| i32::from(i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)) - i32::from(i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp)));
        if step != 0 && !all.is_empty() {
            let n = all.len() as i32;
            let at = on.as_ref().and_then(|w| all.iter().position(|x| x == w)).map_or(if step > 0 { 0 } else { n - 1 }, |k| (k as i32 + step).rem_euclid(n));
            on = Some(all[at as usize].clone());
            self.speaking.insert(t.id, all[at as usize].clone());
        }
        on
    }

    /// Between the field and Send: who writes, the date, the members, in
    /// `width` ([`tools_width`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gm_tools(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, t: &Thread, me: Option<&Ident>, on: Option<&Who>, width: f32, todo: &mut Vec<CommChange>) {
        ui.spacing_mut().item_spacing.x = 6.0;
        let roomy = width >= ROOMY;
        self.sender(ui, ws, lang, v, t, on, if roomy { 146.0 } else { 46.0 });
        self.date_field(ui, ws, lang, v, t, if roomy { 92.0 } else { 34.0 });
        self.members(ui, ws, lang, v, t, me, if roomy { 92.0 } else { 46.0 }, todo);
    }

    /// Who writes: the members, then everyone else (they join).
    #[allow(clippy::too_many_arguments)]
    fn sender(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, t: &Thread, on: Option<&Who>, width: f32) {
        let name = on.map(|w| v.who_name(w)).unwrap_or_else(|| lang.tr("Who writes?"));
        let tip = format!("{}\n{}", lang.tr_fmt("Write as: {0}", &[&name]), lang.tr("Alt+Up and Alt+Down switch"));
        let (r, rect) = tool(ui, ws, "comm_sender", width, &tip);
        let pic = Rect::from_min_size(egui::pos2(rect.left() + 5.0, rect.center().y - 10.0), Vec2::splat(20.0));
        match on {
            Some(w) => match v.known(w) {
                Some(i) => face(ui, ws, v, &i, pic),
                None => initials(ui, ws, &name, pic),
            },
            None => icons::paint(ui.painter(), pic, icons::USER, 15.0, ws.warning),
        }
        if width > 60.0 {
            let font = FontId::proportional(12.5);
            let shown = widgets::fit_text(ui, &name, &font, rect.right() - 22.0 - pic.right() - 6.0);
            ui.painter().text(egui::pos2(pic.right() + 6.0, rect.center().y), Align2::LEFT_CENTER, shown, font, if on.is_some() { ws.text } else { ws.warning });
        }
        if r.clicked() {
            self.gm.other.clear();
        }
        let mut pick = None;
        popup(&r).show(|ui| {
            let mut here: Vec<Who> = v.shown_members(t, None).into_iter().map(Who::Is).collect();
            here.extend(on.filter(|w| !here.contains(w)).cloned());
            let ticked: Vec<Who> = on.cloned().into_iter().collect();
            pick = people(ui, ws, lang, v, &mut self.gm.other, &here, &lang.tr("Someone else: they join"), &ticked, &|_| false);
            if pick.is_some() {
                ui.close();
            }
        });
        if let Some(w) = pick {
            self.speaking.insert(t.id, w);
            self.focus = true;
        }
    }

    /// The conversation's members: a few faces and how many more; the list
    /// ticks people in and out.
    #[allow(clippy::too_many_arguments)]
    fn members(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, t: &Thread, me: Option<&Ident>, width: f32, todo: &mut Vec<CommChange>) {
        // (With what is on its way: two quick ticks both count.)
        let asked = v.c.outbox().iter().rev().find_map(|o| match &o.change {
            CommChange::EditThread { id, change: ThreadChange::Members(m) } if *id == t.id => Some(m.clone()),
            _ => None,
        });
        let now: Vec<Who> = asked.unwrap_or_else(|| v.shown_members(t, None).into_iter().map(Who::Is).collect());
        let names = now.iter().map(|w| v.who_name(w)).collect::<Vec<_>>().join(", ");
        let (r, rect) = tool(ui, ws, "comm_members", width, &lang.tr_fmt("In the conversation: {0}", &[&names]));
        let faces = if width > 60.0 { 3 } else { 1 };
        let shown = if now.len() > faces { faces - usize::from(faces > 1) } else { now.len() };
        let mut x = rect.left() + 5.0;
        if faces == 1 {
            icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), Vec2::splat(16.0)), icons::USERS, 14.0, ws.muted);
        } else {
            for w in &now[..shown] {
                let pic = Rect::from_min_size(egui::pos2(x, rect.center().y - 10.0), Vec2::splat(20.0));
                ui.painter().circle_filled(pic.center(), 11.5, ws.well);
                match v.known(w) {
                    Some(i) => face(ui, ws, v, &i, pic),
                    None => initials(ui, ws, &v.who_name(w), pic),
                }
                x += 16.0;
            }
            if now.len() > shown {
                ui.painter().text(egui::pos2(x + 7.0, rect.center().y), Align2::LEFT_CENTER, format!("+{}", now.len() - shown), FontId::proportional(11.5), ws.muted);
            }
        }
        // The list keeps the order it opened with: a tick moves nothing.
        if r.clicked() || self.gm.listed.is_empty() {
            self.gm.listed.clone_from(&now);
            self.gm.other.clear();
        }
        let party = v.party();
        let least = if t.kind == ThreadKind::Party { 0 } else { 2 };
        let fixed = |w: &Who| {
            let i = v.known(w);
            let ours = i.as_ref().is_some_and(|i| t.kind == ThreadKind::Party && party.contains(i) || Some(i) == me);
            ours || now.contains(w) && now.len() <= least
        };
        let mut flip = None;
        popup(&r).show(|ui| {
            let listed = self.gm.listed.clone();
            flip = people(ui, ws, lang, v, &mut self.gm.other, &listed, &lang.tr("Everyone else"), &now, &fixed);
        });
        if let Some(w) = flip {
            let mut list = now;
            if list.contains(&w) {
                list.retain(|x| *x != w);
            } else {
                if !self.gm.listed.contains(&w) && matches!(w, Who::Named(_)) {
                    self.gm.listed.push(w.clone());
                }
                list.push(w);
            }
            todo.push(CommChange::EditThread { id: t.id, change: ThreadChange::Members(list) });
        }
    }

    /// The in-game date the next messages get, when it is not the
    /// calendar's.
    fn date_field(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, t: &Thread, width: f32) {
        let now = self.gm.date();
        let mut tip = lang.tr("The in-game date of what you write. Left empty, it is the calendar's; in the past, that of the message there.");
        if let Some(d) = &now {
            tip = format!("{d}\n{tip}");
        }
        let (r, rect) = tool(ui, ws, "comm_date", width, &tip);
        let ink = if now.is_some() { ws.accent } else { ws.muted };
        icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(rect.left() + 6.0, rect.center().y - 7.0), Vec2::splat(14.0)), icons::CALENDAR_BLANK, 13.0, ink);
        if width > 60.0 {
            let font = FontId::proportional(12.0);
            let text = now.as_deref().map_or_else(|| lang.tr("Date"), |d| {
                let (day, time) = split_date(d);
                // (What does not fit is in the hover text.)
                time.map_or_else(|| day_short(day).to_owned(), |t| if day_short(day).chars().count() > 6 { t.to_owned() } else { format!("{}, {t}", day_short(day)) })
            });
            let text = widgets::fit_text(ui, &text, &font, rect.right() - 20.0 - (rect.left() + 24.0));
            ui.painter().text(egui::pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, text, font, if now.is_some() { ws.text } else { ws.muted });
        }
        let days = self.days_offered(v, t);
        popup(&r).show(|ui| {
            ui.set_width(270.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                widgets::text_field(ui, &mut self.gm.dated.0, &lang.tr("Day"), 270.0 - 76.0);
                widgets::text_field(ui, &mut self.gm.dated.1, &lang.tr("22:10"), 70.0);
            });
            let time = self.gm.dated.1.trim();
            if !time.is_empty() && !is_time(time) {
                dialog::warning(ui, lang.tr("Write the time as 22:10"));
            } else if !time.is_empty() && self.gm.dated.0.trim().is_empty() {
                dialog::warning(ui, lang.tr("A time needs its day"));
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            for d in &days {
                if widgets::menu_entry(ui, self.gm.dated.0.trim() == d, Some(icons::CALENDAR_BLANK), d, "", true) {
                    self.gm.dated.0 = d.clone();
                }
            }
            if self.gm.dated != Default::default() && widgets::menu_entry(ui, false, Some(icons::X), &lang.tr("No date of its own"), "", true) {
                self.gm.dated = Default::default();
            }
        });
    }

    /// The days to offer: the characters' calendars, then those this
    /// conversation has.
    fn days_offered(&self, v: &View, t: &Thread) -> Vec<String> {
        let mut out = self.days.clone();
        for m in v.messages(t.id).rev() {
            if out.len() >= 7 {
                break;
            }
            if let Some((d, _)) = m.game_date.as_deref().map(split_date) {
                if !d.is_empty() && !out.iter().any(|x| x == d) {
                    out.push(d.to_owned());
                }
            }
        }
        out
    }

    /// No dialog of ours is open.
    fn quiet(&self) -> bool {
        let g = &self.gm;
        g.about.is_none() && g.paste.is_none() && g.delete.is_none() && g.show.is_none()
    }

    // ----- dialogs -----

    pub(super) fn gm_dialogs(&mut self, ctx: &egui::Context, lang: &Language, v: &View, t: ThreadId, todo: &mut Vec<CommChange>, status: &mut Option<(String, bool)>) {
        let Some(th) = v.c.threads.get(&t) else { return };
        self.about_dialog(ctx, lang, v, th, todo, status);
        self.paste_dialog(ctx, lang, v, th, todo);
        self.delete_dialog(ctx, lang, v, th, todo);
        self.show_dialog(ctx, lang, v, th, todo);
    }

    fn show_dialog(&mut self, ctx: &egui::Context, lang: &Language, v: &View, t: &Thread, todo: &mut Vec<CommChange>) {
        let Some(mut news) = self.gm.show else { return };
        let mut done = None;
        dialog::modal(ctx, "comm_show", 420.0, |ui| {
            let ws = theme::ws(ui);
            let names: Vec<String> = players(v, t).into_iter().map(|p| p.1).collect();
            let names = share::names(lang, &names.iter().map(String::as_str).collect::<Vec<_>>());
            dialog::heading(ui, &lang.tr("Show to players?"));
            ui.add_space(4.0);
            ui.add(egui::Label::new(widgets::text(lang.tr_fmt("{0} will see this conversation now, as if it had always been there.", &[&names]), widgets::Role::Body, ws.text)).wrap());
            ui.add_space(6.0);
            widgets::check(ui, &mut news, &lang.tr("Its newest message is news to them")).on_hover_text(lang.tr("It counts as unread. Without it the conversation appears quietly."));
            dialog::buttons(ui, |ui| {
                if dialog::button(ui, &lang.tr("Show to them"), true).clicked() {
                    done = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        });
        self.gm.show = Some(news);
        if let Some(yes) = done {
            self.gm.show = None;
            if yes {
                todo.push(CommChange::EditThread { id: t.id, change: ThreadChange::Shared { on: true, notify: news } });
            }
        }
    }

    fn delete_dialog(&mut self, ctx: &egui::Context, lang: &Language, v: &View, t: &Thread, todo: &mut Vec<CommChange>) {
        let Some(what) = self.gm.delete else { return };
        let (head, text, change) = match what {
            Delete::Message(id) => {
                let Some(m) = v.c.messages.get(&id) else {
                    self.gm.delete = None;
                    return;
                };
                let mut text = format!("{}: {}", v.c.name(&m.from), start_of(lang, m));
                if matches!(m.body, Body::Transfer { .. }) {
                    text = format!("{text}\n{}", lang.tr("The sheets keep what was booked."));
                }
                (lang.tr("Delete this message?"), text, CommChange::RemoveMessage { id })
            }
            Delete::Thread => {
                let n = widgets::count(lang, v.messages(t.id).count() as i64, "{0} message", "{0} messages");
                (lang.tr("Delete the conversation?"), lang.tr_fmt("“{0}” and its {1} go for everyone. This cannot be undone.", &[&v.title(t, None, lang), &n]), CommChange::RemoveThread { id: t.id })
            }
        };
        let mut done = None;
        dialog::modal(ctx, "comm_delete", 380.0, |ui| {
            let ws = theme::ws(ui);
            dialog::heading(ui, &head);
            ui.add_space(4.0);
            ui.add(egui::Label::new(widgets::text(text, widgets::Role::Body, ws.text)).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), Look::Danger, CONTROL_H).clicked() {
                    done = Some(true);
                }
                if widgets::button(ui, None, &lang.tr("Cancel"), Look::Secondary, CONTROL_H).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        });
        if let Some(yes) = done {
            self.gm.delete = None;
            if yes {
                todo.push(change);
            }
        }
    }

    /// The conversation's name, its people's names and portraits (a
    /// character's are on their sheet).
    fn about_dialog(&mut self, ctx: &egui::Context, lang: &Language, v: &View, t: &Thread, todo: &mut Vec<CommChange>, status: &mut Option<(String, bool)>) {
        let Some(mut a) = self.gm.about.take() else { return };
        let members = v.shown_members(t, None);
        let mut open = true;
        dialog::window(ctx, "comm_about", &lang.tr("Names and pictures"), &mut open, egui::vec2(400.0, 0.0), false, |ui| {
            let ws = theme::ws(ui);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(widgets::overline(&lang.tr("Name"), &ws));
            let as_is = v.title(&Thread { title: String::new(), ..t.clone() }, None, lang);
            let r = widgets::text_field(ui, &mut a.title, &as_is, ui.available_width());
            if r.lost_focus() && a.title.trim() != t.title {
                todo.push(CommChange::EditThread { id: t.id, change: ThreadChange::Title(a.title.trim().to_owned()) });
            }
            ui.add_space(4.0);
            ui.label(widgets::overline(&lang.tr("Members"), &ws));
            for m in &members {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    face(ui, &ws, v, m, rect);
                    let sheet = matches!(m, Ident::Pc(_));
                    let r = if sheet { r.on_hover_text(lang.tr("Their Matrix icon: it is on their sheet, on Character Info.")) } else { r };
                    let r = if sheet { r } else { r.on_hover_text(lang.tr("Their picture")).on_hover_cursor(egui::CursorIcon::PointingHand) };
                    if !sheet && r.hovered() {
                        ui.painter().circle_stroke(rect.center(), 15.0, Stroke::new(1.5_f32, ws.accent));
                    }
                    let has = v.c.people.get(m).is_some_and(|p| p.portrait.is_some());
                    if !sheet {
                        egui::Popup::menu(&r).show(|ui| {
                        ui.set_width(180.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if widgets::menu_entry(ui, false, Some(icons::IMAGE), &lang.tr("Choose a picture…"), "", true) && crate::bg::dialog(ui.ctx(), PORTRAIT, pick_portrait) {
                            a.portrait = Some(m.clone());
                        }
                        if widgets::menu_entry(ui, false, Some(icons::X), &lang.tr("No picture"), "", has) {
                            todo.push(CommChange::EditPerson { id: m.clone(), change: PersonChange::Portrait(None) });
                        }
                    });
                    }
                    let w = ui.available_width();
                    let name = v.c.name(m);
                    match m {
                        Ident::Npc(_) => {
                            let text = a.names.entry(m.clone()).or_insert_with(|| name.clone());
                            let r = widgets::text_field(ui, text, &lang.tr("Name"), w);
                            if r.lost_focus() && !text.trim().is_empty() && text.trim() != name {
                                todo.push(CommChange::EditPerson { id: m.clone(), change: PersonChange::Name(text.trim().to_owned()) });
                            } else if !r.has_focus() && !r.lost_focus() && v.c.outbox().is_empty() {
                                text.clone_from(&name);
                            }
                        }
                        Ident::Pc(_) => {
                            widgets::cell(ui, w, CONTROL_H, |ui| ui.add(egui::Label::new(RichText::new(&name).size(13.0).color(ws.text)).truncate()).on_hover_text(lang.tr("A character's name is on their sheet.")));
                        }
                    }
                });
            }
        });
        if let Some(who) = a.portrait.clone() {
            match crate::bg::take::<Option<Result<BlobRef, String>>>(PORTRAIT) {
                Some(r) => {
                    a.portrait = None;
                    match r {
                        Some(Ok(p)) => todo.push(CommChange::EditPerson { id: who, change: PersonChange::Portrait(Some(p)) }),
                        Some(Err(e)) => *status = Some((e, true)),
                        None => {}
                    }
                }
                None if !crate::bg::busy(PORTRAIT) => a.portrait = None,
                None => {}
            }
        }
        if open {
            self.gm.about = Some(a);
        }
    }

    /// A whole conversation as text, with what becomes of it.
    fn paste_dialog(&mut self, ctx: &egui::Context, lang: &Language, v: &View, t: &Thread, todo: &mut Vec<CommChange>) {
        let Some(mut text) = self.gm.paste.take() else { return };
        // Times without a day are on the day of where it goes.
        let day = self.gm.date().map(|d| split_date(&d).0.to_owned()).or_else(|| {
            let near = self.gm.place.and_then(|p| v.c.messages.get(&p)).or_else(|| v.messages(t.id).next_back());
            near.and_then(|m| m.game_date.as_deref()).map(|d| split_date(d).0.to_owned())
        });
        let (lines, stray) = parse(&text, day.or_else(|| self.days.first().cloned()).as_deref());
        let mut open = true;
        let mut go = false;
        dialog::window(ctx, "comm_paste", &lang.tr("Paste a conversation"), &mut open, egui::vec2(560.0, 520.0), true, |ui| {
            let ws = theme::ws(ui);
            let place = match self.gm.place.and_then(|p| v.c.messages.get(&p)) {
                Some(m) => lang.tr_fmt("They go in before “{0}”.", &[&start_of(lang, m)]),
                None => lang.tr("They go in at the end."),
            };
            dialog::with_footer(
                ui,
                "comm_paste",
                |ui| {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let label = if lines.is_empty() { lang.tr("Put them in") } else { widgets::count(lang, lines.len() as i64, "Put in {0} message", "Put in {0} messages") };
                        go = ui.add_enabled_ui(!lines.is_empty() && !stray, |ui| widgets::button(ui, None, &label, Look::Primary, CONTROL_H)).inner.clicked();
                        let (note, ink) = if stray { (lang.tr("The first line needs a name: “Anna: Hello”."), ws.warning) } else { (place, ws.muted) };
                        ui.add(egui::Label::new(widgets::text(note, widgets::Role::Caption, ink)).truncate());
                    });
                },
                |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let w = ui.available_width() - 12.0;
                    ui.set_max_width(w);
                    dialog::note(ui, lang.tr("One message a line, with who says it: “Anna: Hello”. A line without a name goes on with the one before. A line in brackets sets the date of what follows: “[Week 12, 2072, 22:10]”, or only a time."));
                    ui.allocate_ui(egui::vec2(w, 170.0), |ui| {
                        ui.set_min_size(egui::vec2(w, 170.0));
                        let r = widgets::notes_field(ui, "comm_paste_text", &mut text, &lang.tr("Anna: Is this still your number?"));
                        if text.is_empty() && !r.has_focus() {
                            r.request_focus();
                        }
                    });
                    if lines.is_empty() {
                        return;
                    }
                    ui.label(widgets::overline(&lang.tr("Preview"), &ws));
                    let mut last = None;
                    for l in &lines {
                        if l.date != last {
                            last.clone_from(&l.date);
                            if let Some(d) = &l.date {
                                ui.label(widgets::text(d, widgets::Role::Caption, ws.muted));
                            }
                        }
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                            let who = v.known(&Who::Named(l.name.clone()));
                            match &who {
                                Some(i) => face(ui, &ws, v, i, rect),
                                None => initials(ui, &ws, &l.name, rect),
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.horizontal(|ui| {
                                    ui.add(egui::Label::new(RichText::new(&l.name).font(widgets::bold(12.0)).color(ws.text)).truncate());
                                    if who.is_none() {
                                        widgets::small_chip(ui, &lang.tr("new person"), ws.warning);
                                    }
                                });
                                ui.add(egui::Label::new(widgets::text(&l.text, widgets::Role::Body, ws.text)).wrap());
                            });
                        });
                    }
                },
            );
        });
        if go {
            let set = self.gm.date();
            let lines = lines.into_iter().map(|l| Pasted { from: Who::Named(l.name), game_date: l.date.or_else(|| set.clone()), body: Body::Text(l.text) }).collect();
            todo.push(CommChange::SendMany { thread: t.id, before: self.gm.place, lines });
        } else if open {
            self.gm.paste = Some(text);
        }
    }
}

const PORTRAIT: &str = "comm:portrait";

fn pick_portrait() -> Option<Result<BlobRef, String>> {
    let p = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]).pick_file()?;
    Some(std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| crate::canvas::images::import_file(&b)))
}

/// The players' characters in a conversation (id, name).
fn players(v: &View, t: &Thread) -> Vec<(String, String)> {
    let party = v.party();
    t.members.iter().filter(|m| party.contains(m)).filter_map(|m| if let Ident::Pc(c) = m { Some((c.to_string(), v.c.name(m))) } else { None }).collect()
}

/// The [`Messenger::gm_tools`]' width with names, and with icons only.
const ROOMY: f32 = 146.0 + 92.0 + 92.0 + 2.0 * 6.0;

pub(super) fn tools_width(row: f32) -> f32 {
    if row >= 590.0 { ROOMY } else { 46.0 + 34.0 + 46.0 + 2.0 * 6.0 }
}

/// A field as tall as the writing's that opens a list; its contents are
/// painted by the caller.
fn tool(ui: &mut Ui, ws: &WsPalette, id: &str, width: f32, tip: &str) -> (Response, Rect) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::hover());
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), id.with("menu"));
    ui.painter().rect(rect, CornerRadius::same(8), if r.hovered() || open { ws.hover } else { ws.well }, Stroke::new(1.0_f32, if open { ws.primary } else { ws.control }), StrokeKind::Inside);
    if width > 40.0 {
        icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), Vec2::splat(12.0)), icons::CARET_DOWN, 10.0, ws.muted);
    }
    (if open { r } else { r.on_hover_text(tip) }, rect)
}

fn popup(r: &Response) -> egui::Popup<'_> {
    egui::Popup::menu(r).id(r.id.with("menu")).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// A list of people with a search: `first`, then everyone else under
/// `rest`; a name typed that is nobody's is a new person. Returns who was
/// clicked (Enter: the first shown). `fixed` ones cannot be.
#[allow(clippy::too_many_arguments)]
fn people(ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, find: &mut String, first: &[Who], rest: &str, ticked: &[Who], fixed: &dyn Fn(&Who) -> bool) -> Option<Who> {
    const W: f32 = 250.0;
    ui.set_width(W);
    ui.spacing_mut().item_spacing.y = 2.0;
    let r = widgets::boxed_field(ui, Some(egui::Id::new("comm_people_find")), Some(icons::MAGNIFYING_GLASS), find, &lang.tr("Find, or type a new name"), W);
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    let typed = find.trim().to_owned();
    let needle = typed.to_lowercase();
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut others: Vec<_> = v.c.people.values().filter(|p| !first.contains(&Who::Is(p.id.clone())) && !first.iter().any(|w| same_name(&v.who_name(w), &p.name))).collect();
    others.sort_by_key(|p| p.name.to_lowercase());
    let hit = |w: &Who| needle.is_empty() || v.who_name(w).to_lowercase().contains(&needle);
    let here: Vec<Who> = first.iter().filter(|w| hit(w)).cloned().collect();
    let others: Vec<Who> = others.into_iter().map(|p| Who::Is(p.id.clone())).filter(|w| hit(w)).collect();
    let new = !typed.is_empty() && !v.c.people.values().any(|p| same_name(&p.name, &typed)) && !first.iter().any(|w| same_name(&v.who_name(w), &typed));
    let mut out = None;
    ui.add_space(2.0);
    // (One height whatever is found: nothing jumps while typing.)
    egui::ScrollArea::vertical().max_height(270.0).min_scrolled_height(270.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        if new && (choice_row(ui, ws, v, &Who::Named(typed.clone()), &lang.tr("new"), false).clicked() || enter && here.is_empty() && others.is_empty()) {
            out = Some(Who::Named(typed.clone()));
        }
        for (k, (group, list)) in [("", &here), (rest, &others)].into_iter().enumerate() {
            if !group.is_empty() && !list.is_empty() {
                ui.add_space(4.0);
                ui.label(widgets::overline(group, ws));
            }
            for (n, w) in list.iter().enumerate() {
                let free = !fixed(w);
                let r = ui.add_enabled_ui(free, |ui| choice_row(ui, ws, v, w, "", ticked.contains(w))).inner;
                if free && (r.clicked() || enter && n == 0 && (k == 0 || here.is_empty())) {
                    out = Some(w.clone());
                }
            }
        }
    });
    if out.is_some() {
        find.clear();
    }
    out
}

/// One pasted message.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    name: String,
    date: Option<String>,
    text: String,
}

/// Reads `Name: text` lines (see the dialog's words). `day` is that of
/// times without one. Also whether it begins with a line of nobody's.
fn parse(text: &str, day: Option<&str>) -> (Vec<Line>, bool) {
    let mut out: Vec<Line> = Vec::new();
    let mut stray = false;
    let mut day = day.map(str::to_owned);
    let mut date: Option<String> = None;
    for raw in text.lines() {
        let mut line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // "[Week 12, 2072, 22:10]" on its own, or before a name.
        if let Some((d, rest)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            let rest = rest.trim();
            let (d, time) = split_date(d);
            if rest.is_empty() || time.is_some() && name_of(rest).is_some() {
                if !d.is_empty() {
                    day = Some(d.to_owned());
                }
                date = match (&day, time) {
                    (Some(d), Some(t)) => Some(format!("{d}, {t}")),
                    (Some(d), None) => Some(d.clone()),
                    (None, _) => None,
                };
                if rest.is_empty() {
                    continue;
                }
                line = rest;
            }
        }
        match name_of(line) {
            Some((name, said)) => out.push(Line { name: name.to_owned(), date: date.clone(), text: said.to_owned() }),
            None => match out.last_mut() {
                Some(l) => {
                    if !l.text.is_empty() {
                        l.text.push('\n');
                    }
                    l.text.push_str(line);
                }
                None => stray = true,
            },
        }
    }
    out.retain(|l| !l.text.is_empty());
    (out, stray)
}

/// "Anna: Hello": who, and what.
fn name_of(line: &str) -> Option<(&str, &str)> {
    let (name, said) = line.split_once(':')?;
    let name = name.trim();
    // (Not a time, an address or a sentence with a colon in it.)
    let ok = !name.is_empty() && name.chars().count() <= 40 && name.split_whitespace().count() <= 5 && !said.starts_with("//") && !name.chars().all(|c| c.is_ascii_digit()) && !name.ends_with([',', ';', '!', '?']);
    ok.then(|| (name, said.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_conversation_is_read() {
        let l = |n: &str, d: Option<&str>, t: &str| Line { name: n.into(), date: d.map(Into::into), text: t.into() };
        let (got, stray) = parse("Anna: Is this still your number?\nMr. Johnson: It is.\nWho asks?\n\n[Week 12, 2072 (21 Mar), 22:10]\nAnna: See https://example.org: it is bad\n[22:15] Mr. Johnson: 10:30 then\n", None);
        assert!(!stray);
        let d = "Week 12, 2072 (21 Mar), 22:10";
        assert_eq!(got, [l("Anna", None, "Is this still your number?"), l("Mr. Johnson", None, "It is.\nWho asks?"), l("Anna", Some(d), "See https://example.org: it is bad"), l("Mr. Johnson", Some("Week 12, 2072 (21 Mar), 22:15"), "10:30 then")]);
        // Times alone take the day of the place; a first line of nobody's.
        let (got, stray) = parse("hello\n[09:05] Bob: Morning", Some("Week 1, 2080"));
        assert!(stray);
        assert_eq!(got, [l("Bob", Some("Week 1, 2080, 09:05"), "Morning")]);
        // Text that only looks like a name or a date.
        assert_eq!(parse("Bob: Listen\n22:10 is late\nhttp://a.b\n[sic] fine", None).0, [l("Bob", None, "Listen\n22:10 is late\nhttp://a.b\n[sic] fine")]);
    }
}
