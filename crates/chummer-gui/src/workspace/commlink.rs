//! The commlink messenger (docs/design/commlink.md): the conversations on
//! the left, the open one on the right. One widget in two places: a
//! campaign character has it as a page, with that character's
//! conversations (the player writes as them; the GM has the GM's tools,
//! `commlink_gm`: writing as anyone, into the past, unseen), and the
//! campaign has a Commlink page with everyone's for the GM.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use chummer_core::blob::{BlobId, BlobRef, Store};
use chummer_core::contacts::ContactType;
use chummer_core::lang::Language;
use chummer_sync::commlink::{split_date, Body, CommChange, CommCopies, Ident, Message, Thread, ThreadId, ThreadKind, Who, PARTY};
use chummer_sync::{CharacterId, PlayerSession};
use eframe::egui::emath::GuiRounding as _;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::commlink_gm::Tools;
use super::game_time::{self, Now};
use super::widgets::{Look, CONTROL_H};
use super::{dialog, icons, widgets};
use crate::theme::{self, WsPalette};

/// Below this width the list is a screen of its own.
const NARROW: f32 = 560.0;
/// The widest a bubble gets.
const BUBBLE: f32 = 520.0;
/// The room of the head of the list and of a conversation.
const HEAD: f32 = 44.0;
const AVATAR: f32 = 28.0;

/// The app's status line.
type Status = Option<(String, bool)>;

/// Who looks at the messenger.
pub struct Seat<'a> {
    pub session: &'a PlayerSession,
    /// Whose commlink it is; none: everyone's (the campaign's page).
    pub me: Option<&'a CharacterId>,
    /// With the GM's tools.
    pub gm: bool,
}

/// [`Seat`] as the parts of the messenger need it.
#[derive(Clone, Copy)]
pub(super) struct At<'a> {
    /// Whose conversations, on the right side of them.
    pub me: Option<&'a Ident>,
    pub gm: bool,
}

impl At<'_> {
    fn has(&self, t: &Thread) -> bool {
        self.me.is_none_or(|m| t.members.contains(m))
    }
}

/// A copy of what the app has, taken when it changed.
pub(super) struct View {
    pub c: CommCopies,
    /// Each thread's messages in their places.
    order: BTreeMap<ThreadId, Vec<u64>>,
}

impl View {
    fn of(c: CommCopies) -> View {
        let mut order: BTreeMap<ThreadId, Vec<u64>> = BTreeMap::new();
        for m in c.messages.values() {
            order.entry(m.thread).or_default().push(m.id);
        }
        for list in order.values_mut() {
            list.sort_by_key(|i| (c.messages[i].pos, *i));
        }
        View { c, order }
    }

    pub fn messages(&self, t: ThreadId) -> impl DoubleEndedIterator<Item = &Message> {
        self.order.get(&t).into_iter().flatten().filter_map(|i| self.c.messages.get(i))
    }

    /// The players' characters.
    pub fn party(&self) -> Vec<Ident> {
        self.c.threads.get(&PARTY).map(|t| t.members.iter().filter(|m| matches!(m, Ident::Pc(_))).cloned().collect()).unwrap_or_default()
    }

    /// Whom `w` names, if they are known.
    pub fn known(&self, w: &Who) -> Option<Ident> {
        match w {
            Who::Is(i) => Some(i.clone()),
            Who::Named(n) => self.c.people.values().find(|p| same_name(&p.name, n)).map(|p| p.id.clone()),
        }
    }

    pub fn who_name(&self, w: &Who) -> String {
        match w {
            Who::Is(i) => self.c.name(i),
            Who::Named(n) => n.clone(),
        }
    }

    /// A conversation's members in the order they are shown: for the GM
    /// theirs first; for a player without their own character.
    pub fn shown_members(&self, t: &Thread, me: Option<&Ident>) -> Vec<Ident> {
        let party = self.party();
        let mut v: Vec<Ident> = t.members.iter().filter(|m| Some(*m) != me).cloned().collect();
        if me.is_none() && t.kind != ThreadKind::Party {
            v.sort_by_key(|m| party.contains(m));
        }
        v
    }

    pub fn title(&self, t: &Thread, me: Option<&Ident>, lang: &Language) -> String {
        if !t.title.is_empty() {
            return t.title.clone();
        }
        if t.kind == ThreadKind::Party {
            return lang.tr("Party");
        }
        self.shown_members(t, me).iter().map(|m| self.c.name(m)).collect::<Vec<_>>().join(", ")
    }

    fn direct(&self, a: &Ident, b: &Ident) -> Option<ThreadId> {
        self.c.threads.values().filter(|t| t.kind == ThreadKind::Direct && t.members.contains(a) && t.members.contains(b)).map(|t| t.id).max()
    }
}

pub(super) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// What the right side shows.
#[derive(Clone, Debug, PartialEq, Default)]
enum Open {
    #[default]
    Nothing,
    Thread(ThreadId),
    /// A player to someone with no conversation yet: the first message
    /// makes it.
    To(Who),
}

/// A payment being written.
#[derive(Clone, Default)]
pub(super) struct Pay {
    pub amount: String,
    pub to: Option<Ident>,
    pub note: String,
    /// The GM's tick (none: as it usually is).
    pub move_money: Option<bool>,
}

/// What is being written in one conversation.
#[derive(Clone, Default)]
pub(super) struct Draft {
    pub text: String,
    /// Pictures and files to go with it.
    pub attached: Vec<Body>,
    pub pay: Option<Pay>,
}

/// Someone to write to.
#[derive(Clone)]
struct Choice {
    who: Who,
    name: String,
    note: String,
    group: &'static str,
}

/// The New conversation dialog.
#[derive(Default)]
struct Picker {
    find: String,
    title: String,
    /// Whom there is (none until the session could be read).
    choices: Option<Vec<Choice>>,
    ticked: Vec<Who>,
    focused: bool,
}

/// The messenger's state.
#[derive(Default)]
pub struct Messenger {
    open: Open,
    find: String,
    pub(super) drafts: BTreeMap<ThreadId, Draft>,
    /// The GM: who writes, per conversation.
    pub(super) speaking: BTreeMap<ThreadId, Who>,
    picker: Option<Picker>,
    /// A conversation just asked for: its members' names, the threads
    /// there were, and the revision it was asked at.
    awaited: Option<(BTreeSet<String>, BTreeSet<ThreadId>, u64)>,
    /// A picture looked at large.
    looking: Option<BlobRef>,
    blobs: crate::canvas::remote::BlobSync,
    view: Option<Arc<View>>,
    /// Drawn heights: by message, with what they depend on.
    heights: HashMap<u64, (u64, f32)>,
    /// A picture or file being read: for the draft of this conversation.
    reading: Option<ThreadId>,
    /// When text was last pasted (a paste without text may be a picture).
    text_pasted: f64,
    /// Give the field the keys.
    pub(super) focus: bool,
    /// The unread count at the last look for news.
    told: Option<u32>,
    /// The unread count last known.
    unread: std::cell::Cell<u32>,
    /// A file to save once it is here.
    saving: Option<(BlobId, String)>,
    pub(super) gm: Tools,
    /// The days the characters' calendars are at (the GM's).
    pub(super) days: Vec<String>,
    days_read: Option<f64>,
}

impl Messenger {
    /// The newest message, when one came since the last look and the
    /// messenger was not on screen: a line to say it with.
    pub fn news(&mut self, session: &PlayerSession, of: Option<&CharacterId>, lang: &Language) -> Option<String> {
        let now = self.unread(session, of);
        let before = self.told.replace(now)?;
        if now <= before {
            return None;
        }
        let r = session.try_replica()?;
        let c = r.commlink();
        let of = of.map(|c| Ident::Pc(c.clone()));
        let at = At { me: of.as_ref(), gm: false };
        let m = c.messages.values().filter(|m| c.unread(m.thread) > 0 && c.threads.get(&m.thread).is_some_and(|t| at.has(t))).max_by_key(|m| m.seq)?;
        Some(lang.tr_fmt("Commlink, {0}: {1}", &[&c.name(&m.from), &preview(lang, &m.body)]))
    }

    /// Unread messages of all conversations, or those `of` is in (the last
    /// count while the session is busy).
    pub fn unread(&self, session: &PlayerSession, of: Option<&CharacterId>) -> u32 {
        if let Some(r) = session.try_replica() {
            let c = r.commlink();
            let of = of.map(|c| Ident::Pc(c.clone()));
            let at = At { me: of.as_ref(), gm: false };
            self.unread.set(c.threads.values().filter(|t| at.has(t)).map(|t| c.unread(t.id)).sum());
        }
        self.unread.get()
    }

    /// The messenger, filling `ui`.
    pub fn ui(&mut self, ui: &mut Ui, lang: &Language, seat: &Seat, status: &mut Status) {
        let ws = theme::ws(ui);
        if let Some(r) = seat.session.try_replica() {
            let c = r.commlink();
            if self.view.as_ref().is_none_or(|v| v.c.rev() != c.rev()) {
                self.view = Some(Arc::new(View::of(c.clone())));
            }
            let now = ui.input(|i| i.time);
            if seat.gm && self.days_read.is_none_or(|t| now - t > 3.0) {
                self.days_read = Some(now);
                self.days.clear();
                for ch in r.characters().filter_map(|c| r.character(c)) {
                    if let Some(d) = chummer_core::calendar::weeks(ch).iter().max_by_key(|w| (w.year, w.week)).map(|w| w.label()) {
                        if !self.days.contains(&d) {
                            self.days.push(d);
                        }
                    }
                }
            }
        }
        let Some(v) = self.view.clone() else {
            ui.ctx().request_repaint();
            return;
        };
        let me = seat.me.map(|c| Ident::Pc(c.clone()));
        let me = At { me: me.as_ref(), gm: seat.gm };
        self.told = Some(self.unread(seat.session, seat.me));
        let mut todo: Vec<CommChange> = Vec::new();
        self.settle(&v, me.me);
        self.transfers(ui, seat, &v, status);
        self.take_files(ui, status);

        // (On whole pixels, and so all in it.)
        let full = ui.available_rect_before_wrap().round_ui();
        ui.allocate_rect(full, Sense::hover());
        let narrow = full.width() < NARROW;
        let list_w = if narrow { full.width() } else { (full.width() * 0.3).clamp(220.0, 300.0).round() };
        if !narrow || self.open == Open::Nothing {
            let rect = Rect::from_min_size(full.min, egui::vec2(list_w, full.height()));
            let mut left = ui.new_child(egui::UiBuilder::new().id_salt("comm_list").max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            self.list(&mut left, &ws, lang, &v, me);
        }
        if !narrow {
            ui.painter().vline(full.left() + list_w + 12.0, full.y_range(), Stroke::new(1.0_f32, ws.divider));
        }
        if !narrow || self.open != Open::Nothing {
            let rect = Rect::from_min_max(egui::pos2(if narrow { full.left() } else { full.left() + list_w + 24.0 }, full.top()), full.max);
            let mut right = ui.new_child(egui::UiBuilder::new().id_salt("comm_talk").max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            self.talk(&mut right, &ws, lang, &v, me, narrow, &mut todo);
        }
        self.pick(ui.ctx(), lang, seat, &v, me, &mut todo);
        if me.gm {
            if let Open::Thread(t) = self.open {
                self.gm_dialogs(ui.ctx(), lang, &v, t, &mut todo, status);
            }
        }
        self.look(ui.ctx(), lang);
        if !todo.is_empty() {
            seat.session.edit_commlink(|c| {
                for x in todo {
                    c.queue(x);
                }
            });
            ui.ctx().request_repaint();
        }
        // What is open is read.
        if let Open::Thread(t) = self.open {
            if v.c.unread(t) > 0 && ui.input(|i| i.focused) {
                seat.session.edit_commlink(|c| c.read(t));
            }
        }
    }

    /// The conversation shown, if one is.
    pub(super) fn open_thread(&self) -> Option<ThreadId> {
        if let Open::Thread(t) = self.open { Some(t) } else { None }
    }

    /// Opens what was asked for once it is there; leaves what is gone.
    fn settle(&mut self, v: &View, me: Option<&Ident>) {
        if let Some((names, old, rev)) = &self.awaited {
            let found = v.c.threads.values().filter(|t| !old.contains(&t.id)).filter(|t| t.members.iter().map(|m| v.c.name(m).trim().to_lowercase()).collect::<BTreeSet<_>>() == *names).map(|t| t.id).max();
            if let Some(t) = found {
                self.open = Open::Thread(t);
                self.focus = true;
                self.awaited = None;
            } else if v.c.rev() != *rev && v.c.outbox().is_empty() {
                // (Refused: the app says why. A copy from before the
                // request, while the session is busy, tells nothing.)
                self.awaited = None;
            }
        }
        match &self.open {
            Open::Thread(t) if !v.c.threads.contains_key(t) => self.open = Open::Nothing,
            Open::To(w) => {
                if let Some(t) = me.zip(v.known(w)).and_then(|(me, w)| v.direct(me, &w)) {
                    self.open = Open::Thread(t);
                    if let Some(d) = self.drafts.remove(&0) {
                        self.drafts.insert(t, d);
                    }
                }
            }
            _ => {}
        }
    }

    /// Pictures and files: those shown are fetched, our own uploaded.
    fn transfers(&mut self, ui: &Ui, seat: &Seat, v: &View, status: &mut Status) {
        let ctx = ui.ctx();
        crate::canvas::images::Images::of(ctx).lock().unwrap_or_else(|e| e.into_inner()).poll(ctx);
        let mut want: Vec<BlobId> = v.c.people.values().filter_map(|p| p.portrait.as_ref()).map(|p| p.id.clone()).collect();
        let mut ours = want.clone();
        for m in v.c.messages.values() {
            if let Some(b) = m.body.blob() {
                ours.push(b.clone());
                if matches!(m.body, Body::Photo { .. }) || self.saving.as_ref().is_some_and(|(s, _)| s == b) {
                    want.push(b.clone());
                }
            }
        }
        for o in v.c.outbox() {
            match &o.change {
                CommChange::Send { body, .. } => ours.extend(body.blob().cloned()),
                CommChange::EditPerson { change: chummer_sync::commlink::PersonChange::Portrait(Some(p)), .. } => ours.push(p.id.clone()),
                _ => {}
            }
        }
        self.blobs.tick(ctx, seat.session, &want, &ours);
        if let Some(p) = self.blobs.problem() {
            *status = Some((p, true));
        }
        // A file asked for: saved once it is here.
        if let Some((blob, name)) = self.saving.clone() {
            if let Some(bytes) = Store::user().filter(|s| s.has(&blob)).and_then(|s| s.get(&blob)) {
                self.saving = None;
                crate::bg::dialog(ctx, "comm:save", move || rfd::FileDialog::new().set_file_name(&name).save_file().map(|p| std::fs::write(&p, bytes).map_err(|e| e.to_string())));
            }
        }
        if let Some(Some(Err(e))) = crate::bg::take::<Option<Result<(), String>>>("comm:save") {
            *status = Some((e, true));
        }
    }

    // ----- the list -----

    fn list(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At) {
        let new = lang.tr("New");
        let new_w = widgets::button_width(ui, Some(icons::PLUS), &new, CONTROL_H);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), CONTROL_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            dialog::search(ui, &mut self.find, &lang.tr("Search messages"), ui.available_width() - new_w - 8.0);
            if widgets::button(ui, Some(icons::PLUS), &new, Look::Primary, CONTROL_H).on_hover_text(lang.tr("Write to someone")).clicked() {
                self.picker = Some(Picker::default());
            }
        });
        ui.add_space(HEAD - CONTROL_H - 8.0);
        let find = self.find.trim().to_lowercase();
        let mut rows: Vec<(i64, &Thread, String, Option<&Message>)> = Vec::new();
        for t in v.c.threads.values().filter(|t| me.has(t)) {
            let last = v.messages(t.id).next_back();
            // (A talk nobody has said anything in is no news to a player.)
            if !me.gm && last.is_none() && t.kind == ThreadKind::Direct {
                continue;
            }
            let title = v.title(t, me.me, lang);
            // A search finds names, and the newest message that says it.
            let shown = if find.is_empty() || title.to_lowercase().contains(&find) || t.members.iter().any(|m| v.c.name(m).to_lowercase().contains(&find)) {
                last
            } else {
                match v.messages(t.id).rev().find(|m| words(&m.body).to_lowercase().contains(&find)) {
                    Some(m) => Some(m),
                    None => continue,
                }
            };
            let at = v.messages(t.id).map(|m| m.at).max().unwrap_or(if t.id == PARTY { 0 } else { i64::MAX });
            rows.push((at, t, title, shown));
        }
        rows.sort_by_key(|r| std::cmp::Reverse((r.0, r.1.id)));
        egui::ScrollArea::vertical().id_salt("comm_threads").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if rows.is_empty() {
                ui.label(widgets::text(lang.tr("Nothing found"), widgets::Role::Caption, ws.muted));
            }
            for (_, t, title, m) in rows {
                if self.row(ui, ws, lang, v, me, t, &title, m).clicked() {
                    self.show_thread(t.id);
                }
            }
        });
    }

    fn show_thread(&mut self, t: ThreadId) {
        if self.open != Open::Thread(t) {
            self.leave();
        }
        self.open = Open::Thread(t);
        self.focus = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At, t: &Thread, title: &str, m: Option<&Message>) -> Response {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), Sense::click());
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        if !ui.is_rect_visible(rect) {
            return r;
        }
        let on = self.open == Open::Thread(t.id);
        if on || r.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(7), if on { ws.selection } else { ws.hover });
        }
        let face = Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 18.0), Vec2::splat(36.0));
        self.thread_face(ui, ws, v, me, t, face);
        let left = face.right() + 10.0;
        let mut right = rect.right() - 8.0;
        let (top, low) = (rect.top() + 17.0, rect.top() + 35.0);
        if let Some(m) = m {
            let g = ui.painter().layout_no_wrap(when_short(lang, m, Now::of(&v.c)), FontId::proportional(11.0), ws.muted);
            right -= g.size().x;
            ui.painter().galley(egui::pos2(right, top - g.size().y / 2.0), g, ws.muted);
            right -= 6.0;
        }
        if me.gm && !t.shared {
            right -= 14.0;
            icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(right + 7.0, top), Vec2::splat(14.0)), icons::EYE_SLASH, 13.0, ws.muted);
            right -= 6.0;
        }
        let font = widgets::bold(13.0);
        let name = widgets::fit_text(ui, title, &font, right - left);
        let cut = name != title;
        ui.painter().text(egui::pos2(left, top), Align2::LEFT_CENTER, name, font, ws.text);
        let mut right = rect.right() - 8.0;
        let unread = v.c.unread(t.id);
        if unread > 0 {
            let g = ui.painter().layout_no_wrap(unread.min(999).to_string(), widgets::bold(10.5), ws.on_badge);
            let w = (g.size().x + 9.0).max(17.0);
            let pill = Rect::from_min_size(egui::pos2(right - w, low - 8.5), egui::vec2(w, 17.0));
            ui.painter().rect_filled(pill, CornerRadius::same(9), ws.warning);
            ui.painter().galley(pill.center() - g.size() / 2.0, g, ws.on_badge);
            right = pill.left() - 8.0;
        }
        let font = FontId::proportional(12.0);
        let line = match m {
            None => lang.tr("No messages yet"),
            Some(m) => {
                let line = preview(lang, &m.body);
                if !me.gm && Some(&m.from) == me.me {
                    lang.tr_fmt("You: {0}", &[&line])
                } else if me.gm || t.kind != ThreadKind::Direct {
                    format!("{}: {line}", v.c.name(&m.from))
                } else {
                    line
                }
            }
        };
        let ink = if unread > 0 { ws.text } else { ws.muted };
        ui.painter().text(egui::pos2(left, low), Align2::LEFT_CENTER, widgets::fit_text(ui, &line, &font, right - left), font, ink);
        if cut { r.on_hover_text(title) } else { r }
    }

    /// A conversation's picture: the other's, or a group's sign.
    fn thread_face(&self, ui: &Ui, ws: &WsPalette, v: &View, me: At, t: &Thread, rect: Rect) {
        let who = v.shown_members(t, me.me);
        match who.first() {
            Some(i) if t.kind == ThreadKind::Direct => face(ui, ws, v, i, rect),
            _ => {
                ui.painter().circle(rect.center(), rect.width() / 2.0, ws.well, Stroke::new(1.0_f32, ws.divider));
                icons::paint(ui.painter(), rect, icons::USERS_THREE, rect.width() * 0.5, ws.muted);
            }
        }
    }

    // ----- a conversation -----

    #[allow(clippy::too_many_arguments)]
    fn talk(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At, narrow: bool, todo: &mut Vec<CommChange>) {
        let (id, thread) = match &self.open {
            Open::Nothing => {
                let r = ui.max_rect();
                icons::paint(ui.painter(), Rect::from_center_size(r.center() - egui::vec2(0.0, 22.0), Vec2::splat(40.0)), icons::CHATS_CIRCLE, 34.0, ws.muted.gamma_multiply(0.6));
                ui.painter().text(r.center() + egui::vec2(0.0, 12.0), Align2::CENTER_CENTER, lang.tr("Pick a conversation, or start a new one"), FontId::proportional(13.0), ws.muted);
                return;
            }
            Open::Thread(t) => match v.c.threads.get(t) {
                Some(th) => (*t, Some(th)),
                None => return,
            },
            Open::To(_) => (0, None),
        };
        // The head: back, whose, the GM's tools.
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), HEAD - 8.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(HEAD - 8.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            if narrow && widgets::icon_button(ui, icons::ARROW_LEFT, 24.0).on_hover_text(lang.tr("Back")).clicked() {
                self.open = Open::Nothing;
                self.leave();
            }
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
            let (title, about) = match (thread, &self.open) {
                (Some(t), _) => {
                    self.thread_face(ui, ws, v, me, t, rect);
                    let title = v.title(t, me.me, lang);
                    let who = v.shown_members(t, me.me);
                    let names = who.iter().map(|m| v.c.name(m)).collect::<Vec<_>>().join(", ");
                    let about = if names == title { String::new() } else { names };
                    (title, about)
                }
                (None, Open::To(w)) => {
                    let name = v.who_name(w);
                    match v.known(w) {
                        Some(i) => face(ui, ws, v, &i, rect),
                        None => initials(ui, ws, &name, rect),
                    }
                    (name, String::new())
                }
                _ => Default::default(),
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let (true, Some(t)) = (me.gm, thread) {
                    self.gm_head(ui, lang, v, t, todo);
                }
                let room = ui.available_rect_before_wrap();
                let font = widgets::bold(14.5);
                let shown = widgets::fit_text(ui, &title, &font, room.width());
                let y = if about.is_empty() { room.center().y } else { room.center().y - 8.0 };
                ui.painter().text(egui::pos2(room.left(), y), Align2::LEFT_CENTER, &shown, font, ws.text);
                let small = FontId::proportional(11.5);
                let line = widgets::fit_text(ui, &about, &small, room.width());
                ui.painter().text(egui::pos2(room.left(), room.center().y + 9.0), Align2::LEFT_CENTER, &line, small, ws.muted);
                if shown != title || line != about {
                    ui.interact(room, ui.id().with("comm_title"), Sense::hover()).on_hover_text(if about.is_empty() { title.clone() } else { format!("{title}\n{about}") });
                }
            });
        });
        widgets::hline(ui, ws.divider);
        let bar = egui::TopBottomPanel::bottom(ui.id().with("comm_write")).frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 0, top: 8, bottom: 4 })).show_separator_line(false).show_inside(ui, |ui| {
            self.write(ui, ws, lang, v, me, id, thread, todo);
        });
        // The toasts stay above the writing, as above the battle map's tray.
        if ui.ctx().viewport_id() == egui::ViewportId::ROOT {
            let pass = ui.ctx().cumulative_pass_nr();
            ui.data_mut(|d| d.insert_temp(egui::Id::new(crate::combat::TRAY_RECT), (bar.response.rect, pass)));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(("comm_talk", id)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.messages(ui, ws, lang, v, me, id, thread, todo);
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn messages(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At, id: ThreadId, thread: Option<&Thread>, todo: &mut Vec<CommChange>) {
        // What is on its way stands where it will be.
        let mut going: BTreeMap<Option<u64>, Vec<Message>> = BTreeMap::new();
        for o in v.c.outbox() {
            let CommChange::Send { thread: t, to, from: Who::Is(from), body, before, game_date, .. } = &o.change else { continue };
            let here = match (&self.open, t, to) {
                (_, Some(t), _) => *t == id,
                (Open::To(w), None, Some(to)) => w == to,
                _ => false,
            };
            if here {
                going.entry(*before).or_default().push(Message { id: o.op, seq: 0, pos: 0, thread: id, from: from.clone(), author: None, written_by_gm: false, at: chummer_core::campaign::now_ms(), game_date: game_date.clone().or_else(|| v.c.game_now().map(chummer_core::calendar::stamp)), body: body.clone() });
            }
        }
        let mut list: Vec<&Message> = Vec::new();
        for m in v.messages(id) {
            list.extend(going.get(&Some(m.id)).into_iter().flatten());
            list.push(m);
        }
        list.extend(going.get(&None).into_iter().flatten());
        if list.is_empty() {
            ui.add_space((ui.available_height() / 2.0 - 20.0).max(20.0));
            ui.vertical_centered(|ui| {
                ui.label(widgets::text(lang.tr("No messages yet"), widgets::Role::Body, ws.muted));
                if me.gm && thread.is_some_and(|t| !t.shared) {
                    ui.label(widgets::text(lang.tr("Only you see this conversation until you share it."), widgets::Role::Caption, ws.muted));
                }
            });
            return;
        }
        let party = v.party();
        let right_side = |i: &Ident| match me.me {
            Some(me) => i == me,
            None => !party.contains(i),
        };
        ui.add_space(10.0);
        let clip = ui.clip_rect().expand(200.0);
        let mut day = String::new();
        let now = Now::of(&v.c);
        for (k, m) in list.iter().enumerate() {
            let (key, label) = day_of(lang, m, now);
            let new_day = key != day;
            // A run is one sender's; its time shows where it changes.
            let run = |a: &Message, b: &Message| a.from == b.from && day_of(lang, a, now).0 == day_of(lang, b, now).0 && (a.game_date.is_some() || (a.at - b.at).abs() < 15 * 60_000);
            let first = new_day || k == 0 || !run(list[k - 1], m);
            let last = k + 1 == list.len() || !run(m, list[k + 1]) || time_of(m) != time_of(list[k + 1]);
            if new_day {
                day = key;
                let r = self.day_line(ui, ws, &label);
                if me.gm && r.is_positive() && m.seq != 0 {
                    let ids: Vec<u64> = list[k..].iter().take_while(|m| day_of(lang, m, now).0 == day).filter(|m| m.seq != 0).map(|m| m.id).collect();
                    self.gm_day(ui, ws, lang, v, m, r, &ids, todo);
                }
            }
            if me.gm {
                self.gm_gap(ui, lang, v, m, first && !new_day, todo);
            } else if !new_day {
                ui.add_space(if first { 10.0 } else { 3.0 });
            }
            // Heights are kept: what is not in view only takes its room.
            let mut key = m.seq.wrapping_mul(0x9E37_79B9).wrapping_add(u64::from(ui.available_width().to_bits()));
            key = (key << 2) | u64::from(first) << 1 | u64::from(last);
            let top = ui.cursor().top();
            if self.gm.reveal == Some(m.id) && !v.c.outbox().iter().any(|o| matches!(o.change, CommChange::MoveMessages { .. })) {
                self.gm.reveal = None;
                ui.scroll_to_rect(Rect::from_min_size(egui::pos2(ui.cursor().left(), top), egui::vec2(10.0, 40.0)), Some(egui::Align::Center));
            }
            if let Some((k, h)) = self.heights.get(&m.id) {
                if *k == key && (top + h < clip.top() || top > clip.bottom()) {
                    ui.allocate_space(egui::vec2(ui.available_width(), *h));
                    continue;
                }
            }
            let named = if me.gm { true } else { !right_side(&m.from) && thread.is_some_and(|t| t.kind != ThreadKind::Direct) };
            self.message(ui, ws, lang, v, me, m, Place { right: right_side(&m.from), named, first, last }, todo);
            self.heights.insert(m.id, (key, ui.cursor().top() - top));
        }
        if me.gm {
            self.gm_end(ui, ws, lang, v, id, todo);
        }
        ui.add_space(8.0);
    }

    /// Returns where its words are.
    fn day_line(&self, ui: &mut Ui, ws: &WsPalette, label: &str) -> Rect {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return Rect::NOTHING;
        }
        let font = FontId::proportional(11.5);
        let g = ui.painter().layout_no_wrap(widgets::fit_text(ui, label, &font, rect.width() - 40.0), font, ws.muted);
        let half = g.size().x / 2.0 + 10.0;
        let y = rect.center().y;
        let line = Stroke::new(1.0_f32, ws.divider);
        ui.painter().hline(rect.left()..=rect.center().x - half, y, line);
        ui.painter().hline(rect.center().x + half..=rect.right() - 12.0, y, line);
        let words = Rect::from_center_size(rect.center(), g.size() + egui::vec2(12.0, 8.0));
        ui.painter().galley(rect.center() - g.size() / 2.0, g, ws.muted);
        words
    }

    /// One message: the sender's face and name at the start of a run, the
    /// time at its end.
    #[allow(clippy::too_many_arguments)]
    fn message(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At, m: &Message, at: Place, todo: &mut Vec<CommChange>) {
        // (Room for the scroll bar.)
        let width = ui.available_width() - 12.0;
        let gutter = if at.named { AVATAR + 8.0 } else { 0.0 };
        let most = ((width - gutter) * 0.78).min(BUBBLE);
        let fill = if at.right { mix(ws.raised, ws.primary, 0.30) } else { ws.raised };
        let laid = Laid::of(ui, ws, lang, v, &m.body, most);
        let size = laid.size();
        let name_h = if at.first && at.named { 17.0 } else { 0.0 };
        let time_h = if at.last { 17.0 } else { 0.0 };
        let (row, _) = ui.allocate_exact_size(egui::vec2(width, name_h + size.y + time_h), Sense::hover());
        let x = if at.right { row.right() - gutter - size.x } else { row.left() + gutter };
        let rect = Rect::from_min_size(egui::pos2(x, row.top() + name_h), size);
        let beside = |w: f32| if at.right { rect.right() - w } else { rect.left() };
        if name_h > 0.0 {
            let face_x = if at.right { row.right() - AVATAR } else { row.left() };
            face(ui, ws, v, &m.from, Rect::from_min_size(egui::pos2(face_x, row.top() + 1.0), Vec2::splat(AVATAR)));
            let g = ui.painter().layout_no_wrap(widgets::fit_text(ui, &v.c.name(&m.from), &widgets::bold(11.5), most), widgets::bold(11.5), ws.muted);
            ui.painter().galley(egui::pos2(beside(g.size().x), row.top() + 1.0), g, ws.muted);
        }
        let tail = if at.last { 4 } else { 12 };
        let radius = if at.right { CornerRadius { nw: 12, ne: 12, sw: 12, se: tail } } else { CornerRadius { nw: 12, ne: 12, sw: tail, se: 12 } };
        ui.painter().rect(rect, radius, fill, Stroke::new(1.0_f32, if at.right { fill } else { ws.divider }), StrokeKind::Inside);
        laid.paint(ui, ws, rect, radius);
        let r = ui.interact(rect, ui.id().with(("comm_message", m.id)), Sense::click());
        let picking = me.gm && self.gm.picking(ui);
        let r = match &m.body {
            _ if picking => r.on_hover_cursor(egui::CursorIcon::PointingHand),
            Body::Photo { picture, .. } => {
                let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.clicked() {
                    self.looking = Some(picture.clone());
                }
                r
            }
            Body::File { blob, name, .. } => {
                let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(lang.tr("Save…"));
                if r.clicked() {
                    self.saving = Some((blob.clone(), name.clone()));
                }
                r
            }
            _ => r,
        };
        if at.last {
            let y = rect.bottom() + 9.0;
            let mut x = if at.right { rect.right() - 2.0 } else { rect.left() + 2.0 };
            let mut put = |ui: &Ui, text: String, icon: bool, ink: Color32| {
                let font = if icon { FontId::proportional(11.0) } else { FontId::proportional(10.5) };
                let g = ui.painter().layout_no_wrap(text, font, ink);
                let w = g.size().x;
                let left = if at.right { x - w } else { x };
                ui.painter().galley(egui::pos2(left, y - g.size().y / 2.0), g, ink);
                x += if at.right { -(w + 5.0) } else { w + 5.0 };
            };
            if m.seq == 0 {
                put(ui, lang.tr("Sending…"), false, ws.muted);
            } else {
                let time = time_of(m);
                if !time.is_empty() {
                    put(ui, time, false, ws.muted);
                }
            }
        }
        if m.seq == 0 {
            return;
        }
        if me.gm {
            self.gm_message(ui, ws, lang, v, m, &r, rect, at.right, todo);
        } else if !words(&m.body).is_empty() {
            r.context_menu(|ui| copy_entry(ui, lang, &m.body));
        }
    }

    // ----- writing -----

    #[allow(clippy::too_many_arguments)]
    fn write(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At, id: ThreadId, thread: Option<&Thread>, todo: &mut Vec<CommChange>) {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let from: Option<Who> = if me.gm { thread.and_then(|t| self.gm_speaker(ui, ws, lang, v, t, me.me, todo)) } else { me.me.cloned().map(Who::Is) };
        let editing = self.gm.editing.is_some();
        let mut d = self.drafts.remove(&id).unwrap_or_default();
        // What goes with it.
        let mut drop = None;
        if !d.attached.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (k, b) in d.attached.iter().enumerate() {
                    if attached(ui, ws, lang, b) {
                        drop = Some(k);
                    }
                }
            });
        }
        if let Some(k) = drop {
            d.attached.remove(k);
        }
        let mut send = false;
        if d.pay.is_some() {
            send |= self.pay_form(ui, ws, lang, v, me, id, thread, &from, &mut d);
        }
        let paying = d.pay.is_some();
        let mut tools_below = paying;
        if !paying {
            let ready = from.is_some() && (!d.text.trim().is_empty() || !d.attached.is_empty() || self.wordless(v));
            let field = egui::Id::new(("comm_field", ui.id()));
            // Enter sends; Shift+Enter is a new line.
            if ui.memory(|m| m.has_focus(field)) {
                let enter = ui.input_mut(|i| {
                    let before = i.events.len();
                    i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift && !modifiers.alt));
                    i.events.len() < before
                });
                send |= enter && ready;
                self.paste_picture(ui, id);
            }
            let hint = match (&from, editing) {
                (None, _) => lang.tr("Pick who writes"),
                (_, true) => lang.tr("The message"),
                _ => lang.tr("Write a message"),
            };
            let side = 28.0;
            // The GM's tools (who writes, when, the members) between the
            // field and Send; under it when that would squeeze the field.
            let under = me.gm && ui.available_width() < 400.0;
            let tools = if me.gm && !under { super::commlink_gm::tools_width(ui.available_width()) + 6.0 } else { 0.0 };
            let field_w = ui.available_width() - 2.0 * (side + 6.0) - tools;
            let font = FontId::proportional(13.0);
            let text_h = ui.painter().layout(d.text.clone(), font.clone(), ws.text, field_w - 20.0).size().y + if d.text.ends_with('\n') { 16.0 } else { 0.0 };
            let h = (text_h + 13.0).clamp(30.0, 150.0).ceil();
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), h), egui::Layout::left_to_right(egui::Align::Max), |ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(side, h), Sense::hover());
                let mut plus = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 29.0), r.max)));
                let b = plus.add_enabled_ui(!editing, |ui| widgets::icon_button(ui, icons::PLUS, side).on_hover_text(lang.tr("A picture, a file or a payment"))).inner;
                egui::Popup::menu(&b).show(|ui| {
                    ui.set_width(180.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if widgets::menu_entry(ui, false, Some(icons::IMAGE), &lang.tr("Picture…"), "", true) {
                        self.choose(ui, id, true);
                    }
                    if widgets::menu_entry(ui, false, Some(icons::FILE), &lang.tr("File…"), "", true) {
                        self.choose(ui, id, false);
                    }
                    if widgets::menu_entry(ui, false, Some(icons::CURRENCY_JPY), &lang.tr("Payment"), "", from.is_some() && thread.is_some()) {
                        d.pay = Some(Pay::default());
                        self.gm.pay_focus = true;
                    }
                });
                let (rect, back) = ui.allocate_exact_size(egui::vec2(field_w, h), Sense::click());
                let on = ui.memory(|m| m.has_focus(field));
                ui.painter().rect(rect, CornerRadius::same(8), ws.well, Stroke::new(1.0_f32, if on { ws.primary } else { ws.control }), StrokeKind::Inside);
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(10.0, 6.0))).layout(egui::Layout::top_down(egui::Align::Min)));
                let hint = widgets::fit_text(ui, &hint, &font, field_w - 20.0);
                let edit = egui::ScrollArea::vertical().id_salt("comm_field_scroll").auto_shrink([false, false]).show(&mut inner, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut d.text).id(field).frame(false).margin(egui::Margin::ZERO).font(font).desired_rows(1).desired_width(f32::INFINITY).return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter)).hint_text(RichText::new(hint).color(ws.muted)))
                });
                if back.clicked() || std::mem::take(&mut self.focus) {
                    edit.inner.request_focus();
                }
                if let (true, Some(t)) = (me.gm && !under, thread) {
                    self.gm_tools(ui, ws, lang, v, t, me.me, from.as_ref(), tools - 6.0, todo);
                }
                let (r, _) = ui.allocate_exact_size(egui::vec2(side, h), Sense::hover());
                let r = Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 29.0), r.max);
                let b = ui.interact(r, ui.id().with("comm_send"), if ready { Sense::click() } else { Sense::hover() });
                let tip = if editing { lang.tr("Save (Enter)") } else { lang.tr("Send (Enter; Shift+Enter: a new line)") };
                let b = b.on_hover_text(tip);
                if ready {
                    ui.painter().circle_filled(r.center(), 14.0, if b.hovered() { ws.primary.gamma_multiply(0.88) } else { ws.primary });
                }
                icons::paint(ui.painter(), r, if editing { icons::CHECK } else { icons::PAPER_PLANE_RIGHT }, 15.0, if ready { ws.on_primary } else { ws.muted.gamma_multiply(0.6) });
                send |= b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && ready;
            });
            tools_below = under;
        }
        if let (true, Some(t)) = (me.gm && tools_below, thread) {
            let w = super::commlink_gm::tools_width(ui.available_width());
            ui.horizontal(|ui| self.gm_tools(ui, ws, lang, v, t, me.me, from.as_ref(), w, todo));
        }
        if let (true, Some(from)) = (send, from) {
            if editing {
                let amount = d.pay.as_ref().and_then(|p| amount_of(&p.amount));
                self.gm_save(v, &mut d, from, amount, todo);
            } else {
                self.send(&mut d, id, from, me, v, todo);
            }
            self.focus = true;
        }
        self.drafts.insert(id, d);
    }

    /// Everything of the draft, in order.
    fn send(&mut self, d: &mut Draft, id: ThreadId, from: Who, me: At, v: &View, todo: &mut Vec<CommChange>) {
        let (thread, to) = match &self.open {
            Open::To(w) => (None, Some(v.known(w).map_or_else(|| w.clone(), Who::Is))),
            _ => (Some(id), None),
        };
        let (before, game_date) = if me.gm { (self.gm.place, self.gm.date()) } else { (None, None) };
        let mut say = |body: Body, move_money: bool| todo.push(CommChange::Send { thread, to: to.clone(), from: from.clone(), body, before, game_date: game_date.clone(), move_money });
        if let Some(p) = d.pay.take() {
            let to = p.to.clone().or_else(|| self.payee(v, me, id, &from));
            if let (Some(amount), Some(to)) = (amount_of(&p.amount), to) {
                let live = me.gm && p.move_money.unwrap_or_else(|| self.moves_money(v, &from));
                say(Body::Transfer { amount, to, note: p.note.trim().to_owned() }, live);
            }
            return;
        }
        let mut text = std::mem::take(&mut d.text).trim().to_owned();
        for mut b in std::mem::take(&mut d.attached) {
            // The first picture takes the words as its caption.
            if let Body::Photo { caption, .. } = &mut b {
                *caption = std::mem::take(&mut text);
            }
            say(b, false);
        }
        if !text.is_empty() {
            say(Body::Text(text), false);
        }
        if me.gm {
            let year = self.year(v, id);
            self.gm.sent(year);
        }
    }

    /// Whom a payment goes to when nobody was picked.
    fn payee(&self, v: &View, me: At, id: ThreadId, from: &Who) -> Option<Ident> {
        let from = me.me.filter(|_| !me.gm).cloned().or_else(|| v.known(from));
        v.c.threads.get(&id)?.members.iter().find(|m| Some(*m) != from.as_ref()).cloned()
    }

    /// Whether a GM's payment usually moves the money: only one that
    /// happens now, from someone who is no player's character.
    fn moves_money(&self, v: &View, from: &Who) -> bool {
        self.gm.place.is_none() && self.gm.date().is_none() && v.known(from).is_none_or(|i| !v.party().contains(&i))
    }

    /// The payment form. Returns whether to send it.
    #[allow(clippy::too_many_arguments)]
    fn pay_form(&mut self, ui: &mut Ui, ws: &WsPalette, lang: &Language, v: &View, me: At, id: ThreadId, thread: Option<&Thread>, from: &Option<Who>, d: &mut Draft) -> bool {
        let Some(p) = d.pay.as_mut() else { return false };
        let editing = self.gm.editing.is_some();
        let sender = from.as_ref().and_then(|w| v.known(w));
        let to = p.to.clone().filter(|t| Some(t) != sender.as_ref()).or_else(|| from.as_ref().and_then(|f| self.payee(v, me, id, f)));
        let (mut send, mut close) = (false, false);
        egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let cols = widgets::even_widths(ui.available_width(), 2, 8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let first = widgets::text_field_with_id(ui, egui::Id::new(("comm_amount", id)), &mut p.amount, &lang.tr("Amount (¥)"), cols[0]);
                if std::mem::take(&mut self.gm.pay_focus) {
                    first.request_focus();
                }
                let name = to.as_ref().map(|t| lang.tr_fmt("To {0}", &[&v.c.name(t)])).unwrap_or_default();
                let members = thread.map(|t| v.shown_members(t, me.me.filter(|_| !me.gm))).unwrap_or_default();
                widgets::dropdown(ui, ("comm_pay_to", id), Some(icons::USER), "", &name, None, "", egui::vec2(cols[1], CONTROL_H), |ui| {
                    ui.set_width((cols[1] - 12.0).max(180.0));
                    for m in members.iter().filter(|m| Some(*m) != sender.as_ref()) {
                        if widgets::menu_entry(ui, Some(m) == to.as_ref(), None, &v.c.name(m), "", true) {
                            p.to = Some(m.clone());
                        }
                    }
                });
            });
            widgets::text_field(ui, &mut p.note, &lang.tr("What for"), ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let ready = amount_of(&p.amount).is_some() && to.is_some() && from.is_some();
                let label = if editing { lang.tr("Save") } else { lang.tr("Pay") };
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && ready;
                send = ui.add_enabled_ui(ready, |ui| widgets::button(ui, None, &label, Look::Primary, CONTROL_H)).inner.clicked() || enter;
                close = widgets::button(ui, None, &lang.tr("Cancel"), Look::Secondary, CONTROL_H).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                if let (true, Some(f), false) = (me.gm, from, editing) {
                    let mut on = p.move_money.unwrap_or_else(|| self.moves_money(v, f));
                    if widgets::check(ui, &mut on, &lang.tr("Move the money")).on_hover_text(lang.tr("Books it on the characters' sheets. Without it the message is only a record.")).changed() {
                        p.move_money = Some(on);
                    }
                } else if editing {
                    ui.label(widgets::text(lang.tr("The sheets keep what was booked."), widgets::Role::Caption, ws.muted));
                }
            });
        });
        p.to = p.to.take().or(to);
        if close {
            d.pay = None;
            if editing {
                self.stop_editing(id, d);
            }
        }
        send
    }

    // ----- pictures and files -----

    fn job(ui: &Ui) -> String {
        format!("comm:file:{:?}", ui.ctx().viewport_id())
    }

    /// Ask for a picture or a file.
    fn choose(&mut self, ui: &Ui, id: ThreadId, picture: bool) {
        let job = Self::job(ui);
        if crate::bg::dialog(ui.ctx(), job, move || {
            let mut dialog = rfd::FileDialog::new();
            if picture {
                dialog = dialog.add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]);
            }
            read_files(dialog.pick_files().unwrap_or_default(), picture)
        }) {
            self.reading = Some(id);
        }
    }

    /// Ctrl+V with no text to paste: a picture, if the clipboard has one.
    fn paste_picture(&mut self, ui: &Ui, id: ThreadId) {
        let (now, text, keys) = ui.input(|i| {
            let text = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
            // (egui says nothing of a paste without text: its key coming up
            // does.)
            let keys = i.events.iter().any(|e| match e {
                egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. } => modifiers.command,
                egui::Event::Key { key: egui::Key::Insert, pressed: true, modifiers, .. } => modifiers.shift,
                _ => false,
            });
            (i.time, text, keys)
        });
        if text {
            self.text_pasted = now;
        } else if keys && now - self.text_pasted > 1.0 {
            let job = Self::job(ui);
            if crate::bg::spawn(ui.ctx(), job, "Reading the clipboard…", || -> Result<Vec<Body>, String> {
                match crate::canvas::images::paste_from_clipboard() {
                    Some(r) => r.map(|picture| vec![Body::Photo { picture, caption: String::new() }]),
                    None => Ok(Vec::new()),
                }
            }) {
                self.reading = Some(id);
            }
        }
    }

    /// Pictures dropped on the window, and what was picked or pasted.
    fn take_files(&mut self, ui: &Ui, status: &mut Status) {
        let id = match &self.open {
            Open::Thread(t) => *t,
            Open::To(_) => 0,
            Open::Nothing => return,
        };
        let job = Self::job(ui);
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).filter(|p| crate::canvas::images::is_picture(p)).collect());
        if !dropped.is_empty() && crate::bg::spawn(ui.ctx(), job.clone(), "Reading the picture…", move || read_files(dropped, true)) {
            self.reading = Some(id);
        }
        match crate::bg::take::<Result<Vec<Body>, String>>(&job) {
            Some(Ok(b)) => {
                let to = self.reading.take().unwrap_or(id);
                self.drafts.entry(to).or_default().attached.extend(b);
                self.focus = true;
            }
            Some(Err(e)) => *status = Some((e, true)),
            None => {}
        }
    }

    /// The picture looked at.
    fn look(&mut self, ctx: &egui::Context, lang: &Language) {
        let Some(p) = self.looking.clone() else { return };
        if let Some(save) = crate::view::pictures::look(ctx, lang, &p) {
            self.looking = None;
            if save {
                self.saving = Some((p.id, "picture.png".to_owned()));
            }
        }
    }

    // ----- a new conversation -----

    fn pick(&mut self, ctx: &egui::Context, lang: &Language, seat: &Seat, v: &View, me: At, todo: &mut Vec<CommChange>) {
        let Some(p) = self.picker.as_mut() else { return };
        if p.choices.is_none() {
            p.choices = choices(seat, v, me.me);
        }
        let mut open = true;
        let mut go = false;
        dialog::window(ctx, "comm_new", &lang.tr("New conversation"), &mut open, egui::vec2(400.0, 460.0), true, |ui| {
            let ws = theme::ws(ui);
            // (On the campaign's page a conversation is between others: two at least.)
            let least = if me.me.is_some() { 1 } else { 2 };
            let ticked = p.ticked.clone();
            let mut start = false;
            dialog::with_footer(
                ui,
                "comm_new",
                |ui| {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let group = ticked.len() >= 2;
                        let label = match ticked.as_slice() {
                            [one] if !me.gm => lang.tr_fmt("Write to {0}", &[&v.who_name(one)]),
                            _ => lang.tr("Start"),
                        };
                        let font = FontId::proportional(12.0);
                        let label = widgets::fit_text(ui, &label, &font, ui.available_width() - 40.0);
                        start = ui.add_enabled_ui(ticked.len() >= least, |ui| widgets::button(ui, None, &label, Look::Primary, CONTROL_H)).inner.clicked();
                        if group {
                            widgets::text_field(ui, &mut p.title, &lang.tr("Name (optional)"), ui.available_width());
                        } else if me.me.is_none() {
                            ui.label(widgets::text(lang.tr("Pick two or more people."), widgets::Role::Caption, ws.muted));
                        }
                    });
                },
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let field = egui::Id::new("comm_new_find");
                    let r = widgets::boxed_field(ui, Some(field), Some(icons::MAGNIFYING_GLASS), &mut p.find, &lang.tr("Find, or type a new name"), ui.available_width() - 12.0);
                    if !std::mem::replace(&mut p.focused, true) {
                        r.request_focus();
                    }
                    let typed = p.find.trim().to_owned();
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(4.0);
                    let all = p.choices.clone().unwrap_or_default();
                    let needle = typed.to_lowercase();
                    let shown: Vec<&Choice> = all.iter().filter(|c| needle.is_empty() || c.name.to_lowercase().contains(&needle) || c.note.to_lowercase().contains(&needle)).collect();
                    let mut flip = None;
                    // Those typed in, ticked.
                    for w in p.ticked.iter().filter(|w| !all.iter().any(|c| c.who == **w)) {
                        if choice_row(ui, &ws, v, w, "", true).clicked() {
                            flip = Some(w.clone());
                        }
                    }
                    if !typed.is_empty() && !all.iter().any(|c| same_name(&c.name, &typed)) && !p.ticked.iter().any(|w| same_name(&v.who_name(w), &typed)) {
                        let w = Who::Named(typed.clone());
                        if choice_row(ui, &ws, v, &w, &lang.tr("new"), false).clicked() || enter && shown.is_empty() {
                            flip = Some(w);
                        }
                    }
                    if let (true, Some(c)) = (enter, shown.first()) {
                        flip = Some(c.who.clone());
                    }
                    let mut group = "";
                    for c in shown {
                        if c.group != group {
                            group = c.group;
                            ui.add_space(6.0);
                            ui.label(widgets::overline(&lang.tr(group), &ws));
                        }
                        let r = choice_row(ui, &ws, v, &c.who, &c.note, p.ticked.contains(&c.who));
                        if r.double_clicked() && me.me.is_some() {
                            p.ticked = vec![c.who.clone()];
                            go = true;
                        } else if r.clicked() {
                            flip = Some(c.who.clone());
                        }
                    }
                    if let Some(w) = flip {
                        if p.ticked.contains(&w) {
                            p.ticked.retain(|x| *x != w);
                        } else {
                            p.ticked.push(w);
                        }
                        p.find.clear();
                        if enter {
                            p.focused = false;
                        }
                    }
                },
            );
            go |= start;
        });
        if !go {
            if !open {
                self.picker = None;
            }
            return;
        }
        let p = self.picker.take().expect("open");
        self.leave();
        self.find.clear();
        let known: Vec<Who> = p.ticked.iter().map(|w| v.known(w).map_or_else(|| w.clone(), Who::Is)).collect();
        match (me.gm, known.as_slice()) {
            (false, [one]) => {
                self.open = Open::To(one.clone());
                self.focus = true;
                // (An existing conversation opens on the next frame.)
            }
            _ => {
                let mut members = known;
                members.extend(me.me.map(|m| Who::Is(m.clone())));
                let title = p.title.trim().to_owned();
                if let ([Who::Is(a), Who::Is(b)], true) = (members.as_slice(), title.is_empty()) {
                    if let Some(t) = v.direct(a, b) {
                        self.show_thread(t);
                        return;
                    }
                }
                let names = members.iter().map(|w| v.who_name(w).trim().to_lowercase()).collect();
                self.awaited = Some((names, v.c.threads.keys().copied().collect(), v.c.rev()));
                todo.push(CommChange::NewThread { title, members, shared: !me.gm });
            }
        }
        ctx.request_repaint();
    }
}

/// How a message stands in its conversation.
#[derive(Clone, Copy)]
struct Place {
    right: bool,
    /// With its sender's face and name.
    named: bool,
    /// The first and the last of a run of one sender.
    first: bool,
    last: bool,
}

/// Whom one can write to: none while the session is busy.
fn choices(seat: &Seat, v: &View, me: Option<&Ident>) -> Option<Vec<Choice>> {
    let r = seat.session.try_replica()?;
    let party = v.party();
    let mut out: Vec<Choice> = Vec::new();
    let mut add = |c: Choice| {
        if !c.name.trim().is_empty() && Some(&c.who) != me.map(|m| Who::Is(m.clone())).as_ref() && !out.iter().any(|o| same_name(&o.name, &c.name)) {
            out.push(c);
        }
    };
    for p in &party {
        add(Choice { who: p.clone().into(), name: v.c.name(p), note: String::new(), group: "The party" });
    }
    let mut contacts = Vec::new();
    for c in r.characters() {
        if seat.me.map_or_else(|| !party.contains(&Ident::Pc(c.clone())), |m| m != c) {
            continue;
        }
        let Some(ch) = r.character(c) else { continue };
        for x in ch.items("contacts", "contact") {
            if ContactType::of(x) == ContactType::Contact {
                let note = if seat.me.is_some() { x.get("role") } else { ch.display_name() };
                contacts.push((x.get("name"), note));
            }
        }
    }
    let who = |n: &str| v.known(&Who::Named(n.to_owned())).map_or_else(|| Who::Named(n.trim().to_owned()), Who::Is);
    let mine = |add: &mut dyn FnMut(Choice), group| {
        for (n, note) in &contacts {
            add(Choice { who: who(n), name: n.trim().to_owned(), note: note.clone(), group });
        }
    };
    if seat.me.is_some() {
        mine(&mut add, "Contacts");
    }
    let mut rest: Vec<_> = v.c.people.values().filter(|p| !party.contains(&p.id)).collect();
    rest.sort_by_key(|p| p.name.to_lowercase());
    for p in rest {
        add(Choice { who: p.id.clone().into(), name: p.name.clone(), note: String::new(), group: "Others" });
    }
    if seat.me.is_none() {
        mine(&mut add, "The players' contacts");
    }
    Some(out)
}

pub(super) fn choice_row(ui: &mut Ui, ws: &WsPalette, v: &View, w: &Who, note: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 12.0, 34.0), Sense::click());
    if on || r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), if on { ws.selection } else { ws.hover });
    }
    let name = v.who_name(w);
    let pic = Rect::from_min_size(egui::pos2(rect.left() + 6.0, rect.center().y - 12.0), Vec2::splat(24.0));
    match v.known(w) {
        Some(i) => face(ui, ws, v, &i, pic),
        None => initials(ui, ws, &name, pic),
    }
    let mut right = rect.right() - 8.0;
    if on {
        icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(right - 7.0, rect.center().y), Vec2::splat(14.0)), icons::CHECK, 13.0, ws.accent);
        right -= 22.0;
    }
    if !note.is_empty() {
        let small = FontId::proportional(11.5);
        let note = widgets::fit_text(ui, note, &small, rect.width() * 0.4);
        right = ui.painter().text(egui::pos2(right, rect.center().y), Align2::RIGHT_CENTER, note, small, ws.muted).left() - 8.0;
    }
    let font = FontId::proportional(13.0);
    let shown = widgets::fit_text(ui, &name, &font, right - pic.right() - 8.0);
    let r = if shown != name { r.on_hover_text(&name) } else { r };
    ui.painter().text(egui::pos2(pic.right() + 8.0, rect.center().y), Align2::LEFT_CENTER, shown, font, ws.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn read_files(paths: Vec<PathBuf>, pictures: bool) -> Result<Vec<Body>, String> {
    let mut out = Vec::new();
    for p in paths {
        let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
        if pictures || crate::canvas::images::is_picture(&p) {
            out.push(Body::Photo { picture: crate::canvas::images::import_file(&bytes)?, caption: String::new() });
        } else {
            let blob = Store::user().ok_or("no folder for files")?.put(&bytes).map_err(|e| e.to_string())?;
            out.push(Body::File { blob, name: p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), size: bytes.len() as u64 });
        }
    }
    Ok(out)
}

/// A picture or file waiting to go; whether its × was clicked.
fn attached(ui: &mut Ui, ws: &WsPalette, lang: &Language, b: &Body) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(if matches!(b, Body::Photo { .. }) { 64.0 } else { 190.0 }, 52.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(7), ws.raised, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
    match b {
        Body::Photo { picture: p, .. } => {
            picture(ui, p, rect.shrink(1.0), CornerRadius::same(6));
        }
        Body::File { name, size, .. } => {
            icons::paint(ui.painter(), Rect::from_min_size(rect.min, egui::vec2(38.0, rect.height())), icons::FILE, 18.0, ws.muted);
            let font = FontId::proportional(12.0);
            ui.painter().text(egui::pos2(rect.left() + 38.0, rect.center().y - 8.0), Align2::LEFT_CENTER, widgets::fit_text(ui, name, &font, 124.0), font, ws.text);
            ui.painter().text(egui::pos2(rect.left() + 38.0, rect.center().y + 9.0), Align2::LEFT_CENTER, bytes_text(*size), FontId::proportional(11.0), ws.muted);
        }
        _ => {}
    }
    let x = Rect::from_min_size(egui::pos2(rect.right() - 20.0, rect.top() + 3.0), Vec2::splat(17.0));
    let r = ui.interact(x, ui.id().with(("comm_drop", x.left() as i32, x.top() as i32)), Sense::click()).on_hover_text(lang.tr("Leave it out")).on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().circle_filled(x.center(), 8.5, if r.hovered() { ws.hover } else { ws.ground });
    icons::paint(ui.painter(), x, icons::X, 10.0, ws.text);
    r.clicked()
}

/// A message's contents, laid out.
enum Laid {
    Text(Arc<egui::Galley>),
    Photo { picture: BlobRef, size: Vec2, caption: Option<Arc<egui::Galley>> },
    /// An icon, a strong line, a muted one, a note.
    Card { glyph: &'static str, ink: Color32, lines: Vec<Arc<egui::Galley>>, wide: f32 },
}

const PAD: Vec2 = Vec2::new(11.0, 7.0);

impl Laid {
    fn of(ui: &Ui, ws: &WsPalette, lang: &Language, v: &View, body: &Body, most: f32) -> Laid {
        let inner = most - 2.0 * PAD.x;
        let text = |s: String, size: f32, ink: Color32, wide: f32| ui.painter().layout(s, FontId::proportional(size), ink, wide);
        let card = |glyph, ink, lines: Vec<Arc<egui::Galley>>| {
            let wide = lines.iter().map(|g| g.size().x).fold(0.0, f32::max);
            Laid::Card { glyph, ink, lines, wide }
        };
        match body {
            Body::Text(t) => Laid::Text(text(t.clone(), 13.0, ws.text, inner)),
            Body::Removed => Laid::Text(text(String::new(), 13.0, ws.text, inner)),
            Body::Photo { picture, caption } => {
                let (w, h) = (picture.width.max(1) as f32, picture.height.max(1) as f32);
                let k = (most.min(300.0) / w).min(320.0 / h).min(1.0);
                // (Not smaller than what one can make out and click.)
                let size = (egui::vec2(w, h) * k).max(egui::vec2(120.0, 60.0));
                let caption = (!caption.is_empty()).then(|| text(caption.clone(), 13.0, ws.text, size.x.max(160.0) - 2.0 * PAD.x));
                Laid::Photo { picture: picture.clone(), size, caption }
            }
            Body::File { name, size, .. } => card(icons::FILE, ws.accent, vec![text(widgets::fit_text(ui, name, &FontId::proportional(13.0), inner - 34.0), 13.0, ws.text, f32::INFINITY), text(bytes_text(*size), 11.5, ws.muted, f32::INFINITY)]),
            Body::Transfer { amount, to, note } => {
                let g = ui.painter().layout_no_wrap(nuyen(*amount), widgets::bold(16.0), ws.text);
                let mut lines = vec![g, text(lang.tr_fmt("To {0}", &[&v.c.name(to)]), 11.5, ws.muted, inner - 34.0)];
                if !note.is_empty() {
                    lines.push(text(note.clone(), 12.5, ws.text, inner - 34.0));
                }
                card(icons::CURRENCY_JPY, ws.success, lines)
            }
        }
    }

    fn size(&self) -> Vec2 {
        match self {
            Laid::Text(g) => (g.size() + 2.0 * PAD).ceil(),
            Laid::Photo { size, caption, .. } => match caption {
                Some(c) => egui::vec2(size.x.max(160.0), size.y + c.size().y + 2.0 * PAD.y).ceil(),
                None => size.ceil(),
            },
            Laid::Card { lines, wide, .. } => egui::vec2(wide + 34.0 + 2.0 * PAD.x, lines.iter().map(|g| g.size().y + 1.0).sum::<f32>() + 2.0 * PAD.y).ceil(),
        }
    }

    fn paint(self, ui: &Ui, ws: &WsPalette, rect: Rect, radius: CornerRadius) {
        match self {
            Laid::Text(g) => {
                ui.painter().galley(rect.min + PAD, g, ws.text);
            }
            Laid::Photo { picture: p, size, caption } => {
                let part = Rect::from_min_size(rect.min, egui::vec2(rect.width(), size.y.min(rect.height())));
                let round = if caption.is_some() { CornerRadius { nw: radius.nw, ne: radius.ne, sw: 0, se: 0 } } else { radius };
                if !picture(ui, &p, part.shrink(1.0), round) {
                    icons::paint(ui.painter(), part, icons::IMAGE, 24.0, ws.muted);
                }
                if let Some(c) = caption {
                    ui.painter().galley(egui::pos2(rect.left() + PAD.x, part.bottom() + PAD.y), c, ws.text);
                }
            }
            Laid::Card { glyph, ink, lines, .. } => {
                let c = Rect::from_min_size(rect.min + PAD + egui::vec2(-2.0, 2.0), Vec2::splat(28.0));
                ui.painter().circle_filled(c.center(), 14.0, mix(ws.ground, ink, 0.18));
                icons::paint(ui.painter(), c, glyph, 16.0, ink);
                let mut y = rect.top() + PAD.y;
                for g in lines {
                    let h = g.size().y + 1.0;
                    ui.painter().galley(egui::pos2(rect.left() + PAD.x + 34.0, y), g, ws.text);
                    y += h;
                }
            }
        }
    }
}

/// Paints picture `p` filling `rect` (cut to its shape). Whether it is
/// here.
pub(crate) fn picture(ui: &Ui, p: &BlobRef, rect: Rect, radius: CornerRadius) -> bool {
    let images = crate::canvas::images::Images::of(ui.ctx());
    let shown = images.lock().unwrap_or_else(|e| e.into_inner()).get(ui.ctx(), p);
    let crate::canvas::images::Shown::Ready(tiles) = shown else { return false };
    // The part of the picture shown: its middle, in the room's shape.
    let (w, h) = (p.width.max(1) as f32, p.height.max(1) as f32);
    let k = (rect.width() / w).max(rect.height() / h);
    let part = egui::vec2(rect.width() / (w * k), rect.height() / (h * k));
    let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), part);
    if let [(t, _)] = tiles.0.as_slice() {
        ui.painter().add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), uv));
    } else {
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let whole = Rect::from_center_size(rect.center(), egui::vec2(w * k, h * k));
        for (t, uv) in &tiles.0 {
            let at = |p: egui::Pos2| whole.min + p.to_vec2() * whole.size();
            painter.image(t.id(), Rect::from_min_max(at(uv.min), at(uv.max)), Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
    true
}

/// Someone's portrait, or their initials.
pub(super) fn face(ui: &Ui, ws: &WsPalette, v: &View, who: &Ident, rect: Rect) {
    let p = v.c.people.get(who);
    if let Some(pic) = p.and_then(|p| p.portrait.as_ref()) {
        if picture(ui, pic, rect, CornerRadius::same((rect.width() / 2.0) as u8)) {
            return;
        }
    }
    initials(ui, ws, p.map_or("?", |p| &p.name), rect);
}

/// Initials on a disc in one of the theme's colours, always the same for
/// a name.
pub(super) fn initials(ui: &Ui, ws: &WsPalette, name: &str, rect: Rect) {
    let hues = [ws.accent, ws.success, ws.warning, ws.physical, ws.stun, mix(ws.accent, ws.physical, 0.5), mix(ws.success, ws.warning, 0.5), mix(ws.warning, ws.physical, 0.5)];
    let n = name.bytes().fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
    let ink = hues[n % hues.len()];
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0, mix(ws.ground, ink, 0.22));
    let text = crate::view::workspace::initials(name);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, widgets::bold((rect.width() * 0.36).round()), ink);
}

/// `b` over `a`, `t` strong.
pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub(super) fn copy_entry(ui: &mut Ui, lang: &Language, b: &Body) {
    ui.set_width(180.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let text = words(b);
    if !text.is_empty() && widgets::menu_entry(ui, false, Some(icons::COPY), &lang.tr("Copy the text"), "", true) {
        ui.ctx().copy_text(text);
    }
}

/// What a message says in words.
pub(super) fn words(b: &Body) -> String {
    match b {
        Body::Text(t) | Body::Photo { caption: t, .. } | Body::File { name: t, .. } | Body::Transfer { note: t, .. } => t.clone(),
        Body::Removed => String::new(),
    }
}

/// A message in one line.
pub(super) fn preview(lang: &Language, b: &Body) -> String {
    match b {
        Body::Photo { caption, .. } if caption.is_empty() => lang.tr("Picture"),
        Body::Transfer { amount, note, .. } if note.is_empty() => nuyen(*amount),
        Body::Transfer { amount, note, .. } => format!("{} ({note})", nuyen(*amount)),
        b => words(b).split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

/// "2,500¥".
pub(super) fn nuyen(n: u64) -> String {
    chummer_core::format::nuyen(n as f64)
}

fn amount_of(s: &str) -> Option<u64> {
    s.replace([',', '¥', ' ', '\u{a0}'], "").parse().ok().filter(|n| *n > 0)
}

fn bytes_text(n: u64) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / f64::from(1 << 20)) } else { format!("{} kB", n.div_ceil(1024)) }
}

/// The day a message was on: what tells it from others, and how the line
/// over it says it (the in-game day where there is one).
fn day_of(lang: &Language, m: &Message, now: Now) -> (String, String) {
    if let Some((words, _)) = m.game_date.as_deref().map(split_date).filter(|d| !d.0.is_empty()) {
        // (The same day in other words is the same day.)
        return (game_time::day_in(words, now.year).map_or_else(|| words.to_owned(), |d| format!("day {d}")), game_time::shown(lang, words, now));
    }
    let day = real_day(m.at);
    let label = if now.day.is_some() {
        lang.tr_fmt("Sent {0}", &[&game_time::long(lang, day)])
    } else {
        game_time::named(lang, day, Some(real_day(chummer_core::campaign::now_ms())))
    };
    (format!("real {day}"), label)
}

/// The day of this computer's clock, as a day number.
fn real_day(at: i64) -> i64 {
    super::commlink_when::local_minutes(at).div_euclid(24 * 60)
}

/// A message's time: in the game if it is dated so (then nothing when
/// only its day is known).
fn time_of(m: &Message) -> String {
    match m.game_date.as_deref().map(split_date) {
        Some((_, t)) => t.unwrap_or_default().to_owned(),
        None => crate::history_ui::short_time(m.at).get(6..).unwrap_or_default().to_owned(),
    }
}

/// "Week 12, 2072 (21 Mar)": the part in brackets.
pub(super) fn day_short(day: &str) -> &str {
    day.rsplit_once('(').and_then(|x| x.1.split_once(')')).map_or(day, |x| x.0).trim()
}

/// A message's time in the list: the time today, else the day, short.
fn when_short(lang: &Language, m: &Message, now: Now) -> String {
    let words = m.game_date.as_deref().map(split_date).filter(|d| !d.0.is_empty()).map(|d| d.0);
    let (day, today) = match words {
        Some(w) => match game_time::day_in(w, now.year) {
            Some(d) => (d, now.day),
            None => {
                let short = day_short(w);
                return if short.chars().count() > 12 { short.chars().take(11).chain(['…']).collect() } else { short.to_owned() };
            }
        },
        None => (real_day(m.at), Some(real_day(chummer_core::campaign::now_ms()))),
    };
    match today.map(|t| t - day) {
        Some(0) if !time_of(m).is_empty() => time_of(m),
        Some(0) => lang.tr("Today"),
        Some(1) => lang.tr("Yesterday"),
        _ => {
            let year = chummer_core::calendar::day_parts(day).0 != today.map_or(now.year, |t| chummer_core::calendar::day_parts(t).0);
            chummer_core::calendar::write_day(day, chummer_core::calendar::DayStyle::DayMonth { year })
        }
    }
}
