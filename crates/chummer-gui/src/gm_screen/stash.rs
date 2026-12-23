//! The GM's stash: things prepared for the characters, which nobody has
//! yet. On the campaign's server they are on a character of their own
//! that only GMs get ([`chummer_sync::msg::STASH`]), opened as a tab to
//! add to it from the catalog; what the GM writes about them (a note, a
//! group, whom they are for) is in the campaign's document. Giving one,
//! and taking one back, is one step on the server
//! ([`AdminRequest::MoveItem`]), so asking again does no harm.

use std::sync::{Arc, Mutex};

use chummer_core::campaign::{MemberId, StashNote, STASH};
use chummer_core::character::Character;
use chummer_core::items::{bundle, edit};
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use chummer_sync::msg::AdminRequest;
use eframe::egui::{self, RichText};

use super::online::character_id;
use super::workspace::Env;
use super::{doc_ref, Action, GmScreen};
use crate::theme;
use crate::workspace::widgets::{self, Look};
use crate::workspace::{controls, dialog, icons};

/// What the server said to a thing given or taken back, to show.
pub(super) type Moved = Arc<Mutex<Vec<(String, bool)>>>;

/// How often a move is asked again when no answer came.
const TRIES: usize = 4;

/// The drag payload of a thing in the stash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DragStash {
    pub guid: String,
    pub name: String,
}

/// The Stash page's state.
#[derive(Default)]
pub(crate) struct StashState {
    /// The details being written (a note, a group, whom it is for).
    pub edit: Option<(String, StashNote)>,
    /// Asked to delete: the item and its name.
    remove: Option<(String, String)>,
    /// A thing dropped on a character of the roster (given next frame).
    dropped: Option<(DragStash, MemberId)>,
    /// Open the stash's tab once the server has made it.
    wanted: bool,
}

/// A thing in the stash, as its page lists it.
struct Thing {
    guid: String,
    name: String,
    icon: &'static str,
    /// What it holds.
    holds: String,
    note: StashNote,
}

/// The names of what an item holds, in order.
fn holds(e: &Element) -> String {
    fn walk(e: &Element, out: &mut Vec<String>) {
        for list in ["accessories", "mods", "weaponmounts", "children", "gears", "underbarrel", "weapons"] {
            for c in e.child(list).into_iter().flat_map(Element::elements) {
                let name = bundle::shown_name(c);
                if !name.is_empty() {
                    out.push(name);
                }
                walk(c, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(e, &mut out);
    out.join(", ")
}

impl GmScreen {
    fn stash_things(&self, ch: &Character) -> Vec<Thing> {
        chummer_core::hidden::KINDS
            .iter()
            .flat_map(|(list, tag)| ch.items(list, tag))
            .filter(|e| bundle::can_move(ch, &e.get("guid")))
            .map(|e| {
                let guid = e.get("guid");
                let mut name = bundle::shown_name(e);
                if let Some(r) = e.get_i32("rating").filter(|r| *r > 0) {
                    name = format!("{name} {r}");
                }
                if let Some(q) = e.get_f64("qty").filter(|q| *q > 1.0) {
                    name = format!("{name} ×{}", chummer_core::improvement::fmt_num(q));
                }
                let icon = crate::view::ws_inventory::kind_icon(if chummer_core::items::cyberware::is_bioware(e) { "bioware" } else { &e.name });
                Thing { name, icon, holds: holds(e), note: self.campaign.stash_note(&guid), guid }
            })
            .collect()
    }

    /// The GM's session, once the campaign runs.
    fn stash_session(&self) -> Option<&chummer_sync::PlayerSession> {
        self.online.as_ref().map(|o| &o.session)
    }

    /// Asks the server to make the stash, when it has none yet.
    fn stash_make(&self, engine: &chummer_core::engine::Engine) -> Option<AdminRequest> {
        if self.live.contains_key(&STASH) {
            return None;
        }
        let ch = bundle::stash(engine).ok()?;
        Some(AdminRequest::AddCharacter { id: character_id(STASH), owner: None, snapshot: chummer_core::command::snapshot(&ch) })
    }

    /// Moves an item between the stash and a character: `done` is said
    /// once the server has it so.
    fn stash_move(&mut self, engine: &chummer_core::engine::Engine, from: MemberId, to: MemberId, guid: &str, hidden: Option<String>, done: String) {
        let make = if to == STASH { self.stash_make(engine) } else { None };
        let Some(o) = &self.online else { return };
        let (session, moved) = (o.session.clone(), o.moved.clone());
        let req = AdminRequest::MoveItem { from: character_id(from), to: character_id(to), guid: guid.to_owned(), hidden };
        session.clone().run(async move {
            // What was changed here first is on the server first.
            session.sync().await;
            if let Some(m) = make {
                // (Refused when another device of the GM's made it.)
                let _ = session.admin(m).await;
            }
            let mut answer = Err(String::new());
            for n in 0..TRIES {
                answer = session.admin(req.clone()).await;
                // No answer, or none in time: asked again (the server does
                // it once).
                if answer.is_ok() || session.is_online() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1 << n)).await;
            }
            let say = match answer {
                Ok(_) => (done, false),
                Err(e) => (e, true),
            };
            moved.lock().unwrap_or_else(|e| e.into_inner()).push(say);
            session.sync().await;
        });
    }

    pub(super) fn stash_answers(&mut self, status: &mut crate::pdf_ui::Status) {
        if let Some(o) = &self.online {
            if let Some(m) = std::mem::take(&mut *o.moved.lock().unwrap_or_else(|e| e.into_inner())).pop() {
                *status = Some(m);
            }
        }
    }

    /// Gives the stash's item to `to`, seen or `hidden` from its player.
    pub(crate) fn stash_give(&mut self, engine: &chummer_core::engine::Engine, item: &DragStash, to: MemberId, hidden: bool, lang: &Language) {
        let who = self.campaign.member(to).map(|m| m.name.clone()).unwrap_or_default();
        let done = if hidden { lang.tr_fmt("{0} has {1} now, hidden from the player", &[&who, &item.name]) } else { lang.tr_fmt("Gave {0} to {1}", &[&item.name, &who]) };
        self.stash_move(engine, STASH, to, &item.guid, hidden.then(String::new), done);
    }

    /// Takes a character's item back to the stash.
    pub(crate) fn stash_take(&mut self, engine: &chummer_core::engine::Engine, from: MemberId, item: &DragStash, lang: &Language) {
        let done = lang.tr_fmt("{0} is in the stash", &[&item.name]);
        self.stash_move(engine, from, STASH, &item.guid, None, done);
    }

    /// The characters things can go to: the players', then the GM's.
    fn stash_takers(&self) -> (Vec<(MemberId, String)>, Vec<(MemberId, String)>) {
        let all = |player: bool| self.campaign.members.iter().filter(|m| !m.archived && m.is_player() == player && self.live.contains_key(&m.id)).map(|m| (m.id, m.name.clone())).collect();
        (all(true), all(false))
    }

    /// The list of characters in a menu; the one it is meant for first.
    fn stash_menu(&self, ui: &mut egui::Ui, meant: Option<MemberId>, lang: &Language) -> Option<MemberId> {
        let (players, mine) = self.stash_takers();
        let mut out = None;
        // As wide as its longest name.
        let font = egui::FontId::proportional(12.5);
        let note = widgets::text_width(ui, &lang.tr("meant for them"), &egui::FontId::proportional(11.5)) + 16.0;
        let wide = players.iter().chain(&mine).map(|(id, n)| 34.0 + widgets::text_width(ui, n, &font) + if Some(*id) == meant { note } else { 0.0 }).fold(120.0, f32::max).ceil();
        ui.set_min_width(wide);
        ui.set_max_width(wide);
        ui.spacing_mut().item_spacing.y = 0.0;
        if players.is_empty() && mine.is_empty() {
            ui.weak(lang.tr("The campaign has no characters yet"));
            return None;
        }
        let all: Vec<&(MemberId, String)> = players.iter().chain(&mine).collect();
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            if let Some((id, name)) = all.iter().find(|(id, _)| Some(*id) == meant) {
                if widgets::menu_entry(ui, false, Some(icons::STAR), name, &lang.tr("meant for them"), true) {
                    out = Some(*id);
                }
                ui.separator();
            }
            for (i, list) in [&players, &mine].into_iter().enumerate() {
                let list: Vec<_> = list.iter().filter(|(id, _)| Some(*id) != meant).collect();
                if i == 1 && !list.is_empty() && !players.is_empty() {
                    ui.separator();
                }
                for (id, name) in list {
                    if widgets::menu_entry(ui, false, Some(if i == 0 { icons::USER } else { icons::MASK_HAPPY }), name, "", true) {
                        out = Some(*id);
                    }
                }
            }
        });
        out
    }

    /// The Stash page: its things by group, each with Give.
    pub(crate) fn stash_page(&mut self, ui: &mut egui::Ui, env: &mut Env) -> Option<Action> {
        let lang = env.lang;
        let mut action = None;
        let mut give = self.stash.dropped.take().map(|(item, to)| (item, to, false));
        // The tab asked for, once the server has the stash.
        if self.stash.wanted && self.live.contains_key(&STASH) {
            self.stash.wanted = false;
            action = Some(Action::Stash(None));
        }
        let things = doc_ref(&self.live, env.views, STASH).map(|d| self.stash_things(d.ch())).unwrap_or_default();
        let ready = self.stash_session().is_some_and(|s| s.is_online());
        let mut prepare = false;
        widgets::heading(ui, &lang.tr("Stash"), "", 17.0, |ui| {
            if !things.is_empty() {
                let r = ui.add_enabled_ui(ready, |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("Prepare something"), Look::Primary, controls::H)).inner;
                prepare = r.on_hover_text(lang.tr("Add from the catalog, with everything on it; nobody has it until you give it")).clicked();
            }
        });
        ui.add_space(8.0);
        if things.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(48.0);
                widgets::empty_state(ui, icons::PACKAGE, &lang.tr("Nothing in the stash"), &lang.tr("Prepare gear, cyberware or a vehicle from the catalog and give it when they find it. From a character: right-click an item and choose Take back to the stash."));
                ui.add_space(10.0);
                prepare |= ui.add_enabled_ui(ready, |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("Prepare something"), Look::Primary, 28.0)).inner.clicked();
            });
        } else {
            // The groups in the order they were first used; those without
            // one last.
            let mut groups: Vec<String> = things.iter().map(|t| t.note.group.trim().to_owned()).filter(|g| !g.is_empty()).collect();
            groups.sort_by_key(|g| g.to_lowercase());
            groups.dedup();
            let named = !groups.is_empty();
            groups.push(String::new());
            crate::workspace::page_scroll(ui, "ws_gm_stash", |ui| {
                for g in &groups {
                    let list: Vec<&Thing> = things.iter().filter(|t| t.note.group.trim() == g).collect();
                    if list.is_empty() {
                        continue;
                    }
                    if named {
                        widgets::heading(ui, &if g.is_empty() { lang.tr("No group") } else { g.clone() }, &list.len().to_string(), 13.0, |_| {});
                        ui.add_space(4.0);
                    }
                    self.stash_table(ui, g, &list, ready, lang, &mut give, &mut action);
                    ui.add_space(14.0);
                }
            });
        }
        if prepare {
            if self.live.contains_key(&STASH) {
                action = Some(Action::Stash(None));
            } else if let (Some(req), Some(s)) = (self.stash_make(env.engine), self.stash_session()) {
                s.admin_now(req);
                self.stash.wanted = true;
            }
        }
        if let Some((item, to, hidden)) = give {
            self.stash_give(env.engine, &item, to, hidden, lang);
        }
        self.stash_dialogs(ui.ctx(), env);
        action
    }

    #[allow(clippy::too_many_arguments)]
    fn stash_table(&mut self, ui: &mut egui::Ui, group: &str, list: &[&Thing], ready: bool, lang: &Language, give: &mut Option<(DragStash, MemberId, bool)>, action: &mut Option<Action>) {
        let ws = theme::ws(ui);
        const ROW: f32 = 40.0;
        let give_text = lang.tr("Give");
        let give_w = widgets::button_width(ui, Some(icons::HAND_ARROW_DOWN), &give_text, controls::H);
        let small = egui::FontId::proportional(11.5);
        widgets::table_frame(&ws).show(ui, |ui| {
            let buttons = give_w + 24.0 + 6.0;
            let widths = widgets::table_columns_room(ui, &[0.0, 260.0, 130.0, buttons], 200.0, &[(1, 160.0), (2, 90.0), (1, 0.0), (2, 0.0)]);
            // (No room for the notes: under the name.)
            let wide = widths[1] > 0.0;
            widgets::table_header(ui, &[&lang.tr("Item"), &lang.tr("Note"), &lang.tr("For"), ""], &widths);
            for t in list {
                let drag = DragStash { guid: t.guid.clone(), name: t.name.clone() };
                let id = egui::Id::new(("ws_gm_stash_row", group, &t.guid));
                let mut busy = false;
                let r = widgets::table_row(ui, id, false, ROW, |ui| {
                    widgets::cell(ui, widths[0], ROW, |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(icons::icon(t.icon, 15.0, ws.accent));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let one = t.holds.is_empty() && (wide || t.note.note.is_empty());
                            ui.add_space(if one { (ROW - 16.0) / 2.0 } else { 4.0 });
                            ui.add(egui::Label::new(RichText::new(&t.name).size(13.0).color(ws.text)).truncate().selectable(false));
                            let under = if wide || t.note.note.is_empty() { &t.holds } else { &t.note.note };
                            if !under.is_empty() {
                                ui.add(egui::Label::new(RichText::new(under).font(small.clone()).color(ws.muted)).truncate().selectable(false));
                            }
                        });
                    });
                    widgets::cell(ui, widths[1], ROW, |ui| {
                        ui.add(egui::Label::new(RichText::new(&t.note.note).size(12.5).color(ws.text)).truncate().selectable(false));
                    });
                    let who = t.note.meant.and_then(|m| self.campaign.member(m)).map(|m| m.name.clone()).unwrap_or_default();
                    widgets::cell(ui, widths[2], ROW, |ui| {
                        ui.add(egui::Label::new(RichText::new(who).size(12.5).color(ws.text)).truncate().selectable(false));
                    });
                    widgets::cell(ui, widths[3], ROW, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let more = widgets::icon_button(ui, icons::DOTS_THREE, 24.0).on_hover_text(lang.tr("More actions (right-click)"));
                            busy |= more.hovered();
                            egui::Popup::menu(&more).show(|ui| self.stash_row_menu(ui, t, ready, lang, give, action));
                            let g = ui.add_enabled_ui(ready, |ui| widgets::button(ui, Some(icons::HAND_ARROW_DOWN), &give_text, Look::Secondary, controls::H)).inner;
                            let g = g.on_hover_text(lang.tr("Give it to a character, free of charge (or drag it onto one)"));
                            busy |= g.hovered();
                            egui::Popup::menu(&g).show(|ui| {
                                if let Some(to) = self.stash_menu(ui, t.note.meant, lang) {
                                    *give = Some((drag.clone(), to, false));
                                }
                            });
                        });
                    });
                });
                let r = r.interact(egui::Sense::click_and_drag());
                if r.drag_started() && ready && !busy {
                    egui::DragAndDrop::set_payload(ui.ctx(), drag.clone());
                }
                r.context_menu(|ui| self.stash_row_menu(ui, t, ready, lang, give, action));
                if r.clicked() && !busy {
                    *action = Some(Action::Stash(Some(t.guid.clone())));
                }
            }
        });
    }

    fn stash_row_menu(&mut self, ui: &mut egui::Ui, t: &Thing, ready: bool, lang: &Language, give: &mut Option<(DragStash, MemberId, bool)>, action: &mut Option<Action>) {
        let ws = theme::ws(ui);
        ui.set_min_width(200.0);
        if ui.button(format!("{}  {}", icons::ARROW_SQUARE_OUT, lang.tr("Open it"))).clicked() {
            *action = Some(Action::Stash(Some(t.guid.clone())));
        }
        if ui.button(format!("{}  {}", icons::NOTE_PENCIL, lang.tr("Note, group and for whom…"))).clicked() {
            self.stash.edit = Some((t.name.clone(), t.note.clone()));
        }
        ui.add_enabled_ui(ready, |ui| {
            ui.menu_button(format!("{}  {}", icons::EYE_SLASH, lang.tr("Give hidden")), |ui| {
                ui.weak(lang.tr("It counts, and the player isn't told"));
                if let Some(to) = self.stash_menu(ui, t.note.meant, lang) {
                    *give = Some((DragStash { guid: t.guid.clone(), name: t.name.clone() }, to, true));
                }
            });
        });
        ui.separator();
        if ui.button(RichText::new(format!("{}  {}", icons::TRASH, lang.tr("Delete…"))).color(ws.error)).clicked() {
            self.stash.remove = Some((t.guid.clone(), t.name.clone()));
        }
    }

    fn stash_dialogs(&mut self, ctx: &egui::Context, env: &mut Env) {
        let lang = env.lang;
        if let Some((name, mut note)) = self.stash.edit.take() {
            let mut done = None;
            dialog::modal(ctx, "ws_gm_stash_note", 400.0, |ui| {
                dialog::heading(ui, &name);
                let width = ui.available_width();
                dialog::label(ui, &lang.tr("Note"));
                dialog::notes_area(ui, "ws_gm_stash_note_text", &mut note.note, 3, &lang.tr("Only you see it"));
                dialog::label(ui, &lang.tr("Group"));
                let mut groups: Vec<String> = self.campaign.stash.iter().map(|n| n.group.trim().to_owned()).filter(|g| !g.is_empty()).collect();
                groups.sort();
                groups.dedup();
                let none = lang.tr("No group");
                let mut options = vec![widgets::PickOption { label: &none, icon: icons::FOLDER_SIMPLE, note: "" }];
                options.extend(groups.iter().map(|g| widgets::PickOption { label: g, icon: icons::FOLDER_SIMPLE, note: "" }));
                let now = if note.group.trim().is_empty() { none.clone() } else { note.group.clone() };
                match widgets::pick_or_create(ui, egui::Id::new("ws_gm_stash_group"), icons::FOLDER_SIMPLE, &now, &options, &lang.tr("New group"), width, 26.0) {
                    Some(widgets::Picked::Option(0)) => note.group.clear(),
                    Some(widgets::Picked::Option(i)) => note.group = groups[i - 1].clone(),
                    Some(widgets::Picked::Create(g)) => note.group = g.trim().to_owned(),
                    None => {}
                }
                dialog::label(ui, &lang.tr("For"));
                let nobody = lang.tr("Nobody yet");
                let who = note.meant.and_then(|m| self.campaign.member(m)).map(|m| m.name.clone()).unwrap_or_else(|| nobody.clone());
                widgets::dropdown(ui, "ws_gm_stash_for", Some(icons::USER), "", &who, None, "", egui::vec2(width, 26.0), |ui| {
                    if widgets::menu_entry(ui, note.meant.is_none(), None, &nobody, "", true) {
                        note.meant = None;
                    }
                    let (players, mine) = self.stash_takers();
                    for (id, name) in players.into_iter().chain(mine) {
                        if widgets::menu_entry(ui, note.meant == Some(id), None, &name, "", true) {
                            note.meant = Some(id);
                        }
                    }
                });
                dialog::buttons(ui, |ui| {
                    if dialog::button(ui, &lang.tr("Done"), true).clicked() {
                        done = Some(true);
                    }
                    if dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => {
                    self.campaign.set_stash_note(note);
                    self.changed = true;
                }
                Some(false) => {}
                None => self.stash.edit = Some((name, note)),
            }
        }
        if let Some((guid, name)) = self.stash.remove.clone() {
            let mut yes = None;
            dialog::modal(ctx, "ws_gm_stash_remove", 380.0, |ui| {
                dialog::heading(ui, &lang.tr_fmt("Delete {0} from the stash?", &[&name]));
                dialog::note(ui, lang.tr("Nobody gets it, and what it holds goes with it."));
                dialog::buttons(ui, |ui| {
                    if widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), Look::Danger, 26.0).clicked() {
                        yes = Some(true);
                    }
                    if dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        yes = Some(false);
                    }
                });
            });
            if yes == Some(true) {
                if let Some(d) = super::doc_mut(&mut self.live, env.views, STASH) {
                    let list = edit::find(d.ch(), &guid).and_then(|e| chummer_core::items::place::top_container(edit::tag_of(e))).unwrap_or_default();
                    d.run(chummer_core::command::Command::RemoveItem { container: list.to_owned(), guid: guid.clone() }, env.status);
                }
                self.campaign.set_stash_note(StashNote { id: guid, ..Default::default() });
                self.changed = true;
            }
            if yes.is_some() {
                self.stash.remove = None;
            }
        }
    }

    /// A roster row as the target of a dragged thing: lit while over it;
    /// a drop gives it (when the page draws next).
    pub(crate) fn stash_drop(&mut self, ui: &egui::Ui, rect: egui::Rect, id: MemberId, lang: &Language) {
        let Some(item) = egui::DragAndDrop::payload::<DragStash>(ui.ctx()) else { return };
        if !ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p)) {
            return;
        }
        let ws = theme::ws(ui);
        let name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
        let ok = self.live.contains_key(&id);
        let hint: Result<String, String> = if ok { Ok(lang.tr_fmt("Give to {0}", &[&name])) } else { Err(lang.tr("Not loaded yet")) };
        ui.data_mut(|d| d.insert_temp(egui::Id::new(super::DROP_HINT), hint));
        if ok {
            ui.painter().rect_stroke(rect, egui::CornerRadius::same(5), egui::Stroke::new(1.0_f32, ws.accent), egui::StrokeKind::Inside);
            if ui.input(|i| i.pointer.any_released()) {
                egui::DragAndDrop::clear_payload(ui.ctx());
                self.stash.dropped = Some(((*item).clone(), id));
            }
        }
    }
}
