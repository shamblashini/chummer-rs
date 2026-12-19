//! The notes vault on the screen: the GM's Notes page and the players'
//! Notes tab of a campaign (pages: `chummer_core::campaign::notes`, their
//! sync: `chummer_sync::notes`).
//!
//! Left: search, the tags as pills and the pages in their folders, with
//! New page. Middle: the page, read (links and embeds as chips, the GM's
//! secret blocks framed) or edited in place (Edit, Esc to read again),
//! saved as you type. Right (folds): who reads it (the one Share
//! control), its tags and the pages that link to it.

use std::collections::{BTreeMap, BTreeSet};

use chummer_core::campaign::notes::{self, NoteLink, NotePage, NoteShare, Reader};
use chummer_core::campaign::PageId;
use chummer_core::lang::Language;
use chummer_sync::player::PlayerSession;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};

use crate::theme::{self, WsPalette};
use crate::workspace::widgets::{self, Look};
use crate::workspace::{dialog, icons};

/// What a click in a page asks of the screen around it.
#[derive(Debug, Clone, PartialEq)]
pub enum NotesAction {
    /// An embed: a member, a knowledge entry or a board, by name.
    Embed(notes::EmbedKind, String),
}

/// The page being written: its text as typed, and since when unsaved.
#[derive(Debug, Clone)]
struct Draft {
    page: NotePage,
    /// When it last changed (unsaved), in the UI's time.
    dirty: Option<f64>,
}

/// Save this long after the last key.
const SAVE_AFTER: f64 = 0.8;

#[derive(Default)]
pub struct NotesView {
    open: Option<PageId>,
    draft: Option<Draft>,
    search: String,
    tag: Option<String>,
    /// Folders folded in the tree.
    folded: BTreeSet<String>,
    /// The right column folded.
    side_folded: bool,
    /// The title field wants the keyboard (a new page).
    focus_title: bool,
    /// Delete asked; waiting for a yes.
    confirm_delete: bool,
    /// The text wants the keyboard next frame, the cursor there (bytes).
    focus_body: Option<usize>,
}

/// Who is looking, from the campaign's membership.
struct Me {
    gm: bool,
    key: String,
    /// The players (key, name), for the Share control.
    players: Vec<(String, String)>,
}

impl Me {
    fn reader(&self) -> Reader<'_> {
        if self.gm {
            Reader::Gm
        } else {
            Reader::Player(&self.key)
        }
    }
}

fn me(session: &PlayerSession) -> Option<Me> {
    let r = session.replica();
    let m = r.membership()?;
    let key = chummer_sync::notes::member_key(&m.you);
    let gm = m.role == chummer_net::invite::Role::Gm;
    let players = m.members.iter().filter(|x| x.role != chummer_net::invite::Role::Gm).map(|x| (chummer_sync::notes::member_key(&x.id), x.name.clone())).collect();
    Some(Me { gm, key, players })
}

impl NotesView {
    fn show(&mut self, id: PageId) {
        self.open = Some(id);
        self.draft = None;
        self.confirm_delete = false;
    }

    /// Save the draft if it changed (leaving the page, closing).
    pub fn flush(&mut self, session: &PlayerSession) {
        if let Some(d) = self.draft.as_mut().filter(|d| d.dirty.is_some()) {
            d.dirty = None;
            let page = d.page.clone();
            session.edit_notes(|n| n.put(page));
        }
    }

    /// The vault in `ui` (the whole of it). `None` session: the campaign
    /// has no server (yet), said.
    pub fn ui(&mut self, ui: &mut egui::Ui, session: Option<&PlayerSession>, lang: &Language) -> Option<NotesAction> {
        let ws = theme::ws(ui);
        let Some(session) = session else {
            widgets::empty_state(ui, icons::NOTEBOOK, &lang.tr("Notes need the campaign's server"), &lang.tr("They are kept on it, so every player gets the pages shared with them."));
            return None;
        };
        let Some(me) = me(session) else {
            widgets::empty_state(ui, icons::NOTEBOOK, &lang.tr("Connecting…"), &lang.tr("The notes come with the campaign."));
            return None;
        };
        let pages = pages(session);
        let now = ui.input(|i| i.time);
        // Autosave a moment after the last key.
        if self.draft.as_ref().and_then(|d| d.dirty).is_some_and(|t| now - t > SAVE_AFTER) {
            self.flush(session);
        }
        if let Some(t) = self.draft.as_ref().and_then(|d| d.dirty) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((SAVE_AFTER - (now - t)).max(0.05)));
        }
        if self.open.is_none_or(|id| !pages.iter().any(|p| p.id == id) && self.draft.as_ref().is_none_or(|d| d.page.id != id)) {
            self.open = pages.first().map(|p| p.id);
            self.draft = None;
        }
        let mut action = None;
        let height = ui.available_height().max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Left: search, tags, tree.
            ui.allocate_ui_with_layout(egui::vec2(230.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(230.0);
                self.tree(ui, session, &me, &pages, lang, &ws);
            });
            let r = ui.available_rect_before_wrap();
            ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0_f32, ws.divider));
            ui.add_space(1.0);
            // Middle and right.
            let side_w = if self.side_folded { 34.0 } else { 240.0 };
            let mid_w = (ui.available_width() - side_w - 1.0).max(240.0);
            ui.allocate_ui_with_layout(egui::vec2(mid_w, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(mid_w);
                egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 4, bottom: 4 }).show(ui, |ui| {
                    if let Some(a) = self.page(ui, session, &me, &pages, lang, &ws, now) {
                        action = Some(a);
                    }
                });
            });
            let r = ui.available_rect_before_wrap();
            ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0_f32, ws.divider));
            ui.allocate_ui_with_layout(egui::vec2(side_w, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(side_w);
                self.side(ui, session, &me, &pages, lang, &ws);
            });
        });
        action
    }

    fn tree(&mut self, ui: &mut egui::Ui, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language, ws: &WsPalette) {
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 4, bottom: 4 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
            ui.horizontal(|ui| {
                ui.label(widgets::overline(&lang.tr("Notes"), ws));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, Some(icons::PLUS), &lang.tr("New page"), Look::Ghost, 24.0).clicked() {
                        self.flush(session);
                        let mut p = NotePage::new(lang.tr("Untitled"), if me.gm { None } else { Some(me.key.clone()) });
                        // In the folder of the page shown.
                        p.folder = self.open.and_then(|id| pages.iter().find(|x| x.id == id)).map(|x| x.folder.clone()).unwrap_or_default();
                        session.edit_notes(|n| n.put(p.clone()));
                        self.open = Some(p.id);
                        self.draft = Some(Draft { page: p, dirty: None });
                        self.focus_title = true;
                    }
                });
            });
            dialog::search(ui, &mut self.search, &lang.tr("Search the notes"), ui.available_width());
            // Tags: All, then each.
            let mut all_tags: BTreeMap<String, usize> = BTreeMap::new();
            for p in pages {
                for t in notes::tags(&p.body) {
                    *all_tags.entry(t).or_default() += 1;
                }
            }
            if !all_tags.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    if widgets::all_pill(ui, &lang.tr("All"), self.tag.is_none()).clicked() {
                        self.tag = None;
                    }
                    for t in all_tags.keys() {
                        let on = self.tag.as_deref() == Some(t.as_str());
                        if widgets::toggle_pill(ui, on, &format!("#{t}")).clicked() {
                            self.tag = if on { None } else { Some(t.clone()) };
                        }
                    }
                });
            }
            let needle = self.search.trim().to_lowercase();
            let shown: Vec<&NotePage> = pages
                .iter()
                .filter(|p| self.tag.as_ref().is_none_or(|t| notes::tags(&p.body).contains(t)))
                .filter(|p| needle.is_empty() || p.title.to_lowercase().contains(&needle) || p.body.to_lowercase().contains(&needle) || p.folder.to_lowercase().contains(&needle))
                .collect();
            egui::ScrollArea::vertical().id_salt("notes_tree").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if shown.is_empty() {
                    ui.label(RichText::new(if pages.is_empty() { lang.tr("No pages yet: New page starts one.") } else { lang.tr("No page matches.") }).size(11.5).color(ws.muted));
                }
                // Folders, then their pages, by name.
                let mut by_folder: BTreeMap<String, Vec<&NotePage>> = BTreeMap::new();
                for p in shown {
                    by_folder.entry(p.folder.clone()).or_default().push(p);
                }
                for (folder, mut list) in by_folder {
                    list.sort_by_key(|p| p.title.to_lowercase());
                    let depth = if folder.is_empty() { 0 } else { 1 };
                    if !folder.is_empty() {
                        let folded = self.folded.contains(&folder);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::same(4), ws.hover);
                        }
                        let glyph = if folded { icons::CARET_RIGHT } else { icons::CARET_DOWN };
                        ui.painter().text(egui::pos2(rect.left() + 4.0, rect.center().y), egui::Align2::LEFT_CENTER, glyph, egui::FontId::proportional(11.0), ws.muted);
                        ui.painter().text(egui::pos2(rect.left() + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, format!("{} {folder}", icons::FOLDER), egui::FontId::proportional(12.5), ws.text);
                        if resp.clicked() {
                            if folded {
                                self.folded.remove(&folder);
                            } else {
                                self.folded.insert(folder.clone());
                            }
                        }
                        if folded {
                            continue;
                        }
                    }
                    for p in list {
                        let on = self.open == Some(p.id);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
                        if on || resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::same(4), if on { ws.selection } else { ws.hover });
                        }
                        let x = rect.left() + 8.0 + depth as f32 * 14.0;
                        let glyph = if p.owner.is_some() && me.gm { icons::USER } else if p.share != NoteShare::Private { icons::USERS_THREE } else { icons::FILE_TEXT };
                        ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, glyph, egui::FontId::proportional(12.0), if on { ws.accent } else { ws.muted });
                        let g = ui.painter().layout_no_wrap(p.title.clone(), egui::FontId::proportional(12.5), if on { ws.accent } else { ws.text });
                        ui.painter().with_clip_rect(rect.shrink(2.0)).galley(egui::pos2(x + 18.0, rect.center().y - g.size().y / 2.0), g, ws.text);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                            self.flush(session);
                            self.show(p.id);
                        }
                    }
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, ui: &mut egui::Ui, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language, ws: &WsPalette, now: f64) -> Option<NotesAction> {
        let Some(id) = self.open else {
            widgets::empty_state(ui, icons::NOTEBOOK, &lang.tr("Notes"), &lang.tr("Pages for the campaign: people, places, runs. Link them with [[Page]]."));
            return None;
        };
        let page = self.draft.as_ref().filter(|d| d.page.id == id).map(|d| d.page.clone()).or_else(|| pages.iter().find(|p| p.id == id).cloned())?;
        let writable = page.writable_by(me.reader()) || (page.rev == 0 && self.draft.is_some());
        let editing = self.draft.as_ref().is_some_and(|d| d.page.id == id);
        let mut action = None;
        // Header: title (a field while editing), the save state, Edit.
        ui.horizontal(|ui| {
            if editing {
                let d = self.draft.as_mut().expect("editing");
                let r = ui.add(egui::TextEdit::singleline(&mut d.page.title).font(widgets::bold(18.0)).desired_width((ui.available_width() - 220.0).max(160.0)).id(egui::Id::new("notes_title")));
                if self.focus_title {
                    r.request_focus();
                    // (All of "Untitled" selected: typing replaces it.)
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(d.page.title.chars().count()))));
                        st.store(ui.ctx(), r.id);
                    }
                    self.focus_title = false;
                }
                if r.changed() {
                    d.dirty = Some(now);
                }
                // Enter: on to the text (the key spent here, not a new line).
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, .. })));
                    self.focus_body = Some(0);
                }
            } else {
                ui.label(RichText::new(&page.title).font(widgets::bold(18.0)).color(ws.text));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if writable {
                    let more = widgets::icon_button(ui, icons::DOTS_THREE, 24.0).on_hover_text(lang.tr("More"));
                    egui::Popup::menu(&more).show(|ui| {
                        if ui.button(lang.tr("Delete page…")).clicked() {
                            self.confirm_delete = true;
                            ui.close();
                        }
                    });
                    if editing {
                        if widgets::button(ui, Some(icons::CHECK), &lang.tr("Done"), Look::Primary, 26.0).on_hover_text("Esc").clicked() {
                            self.flush(session);
                            self.draft = None;
                        }
                    } else if widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr("Edit"), Look::Secondary, 26.0).clicked() {
                        self.draft = Some(Draft { page: page.clone(), dirty: None });
                    }
                }
                save_chip(ui, session, &page, self.draft.as_ref().and_then(|d| d.dirty).is_some(), lang, ws);
            });
        });
        // Where it is, whose it is.
        let whose = match &page.owner {
            Some(k) if *k != me.key => me.players.iter().find(|p| p.0 == *k).map_or_else(|| lang.tr("A player's page"), |p| lang.tr_fmt("{0}'s page · read only", &[&p.1])),
            _ => String::new(),
        };
        ui.horizontal(|ui| {
            if editing {
                let d = self.draft.as_mut().expect("editing");
                ui.label(RichText::new(lang.tr("Folder")).size(11.5).color(ws.muted));
                let r = ui.add(egui::TextEdit::singleline(&mut d.page.folder).hint_text(lang.tr("e.g. NPCs/Fixers")).desired_width(200.0));
                if r.changed() {
                    d.dirty = Some(now);
                }
            } else {
                if !page.folder.is_empty() {
                    ui.label(RichText::new(format!("{} {}", icons::FOLDER, page.folder)).size(11.5).color(ws.muted));
                }
                if !whose.is_empty() {
                    ui.label(RichText::new(whose).size(11.5).color(ws.warning));
                }
            }
        });
        if self.confirm_delete {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.error)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.label(RichText::new(lang.tr_fmt("Delete \"{0}\"? Everyone who sees it loses it.", &[&page.title])).color(ws.text));
                ui.horizontal(|ui| {
                    if widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), Look::Danger, 24.0).clicked() {
                        session.edit_notes(|n| n.delete(page.id));
                        self.draft = None;
                        self.open = None;
                        self.confirm_delete = false;
                    }
                    if widgets::button(ui, None, &lang.tr("Keep"), Look::Ghost, 24.0).clicked() {
                        self.confirm_delete = false;
                    }
                });
            });
        }
        ui.add_space(4.0);
        if editing {
            // Esc: read again (saved).
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.flush(session);
                self.draft = None;
                return None;
            }
            self.editor(ui, me, lang, now);
        } else {
            egui::ScrollArea::vertical().id_salt(("notes_read", id)).auto_shrink([false, false]).show(ui, |ui| {
                if page.body.trim().is_empty() {
                    ui.label(RichText::new(if writable { lang.tr("Empty. Edit to write it.") } else { lang.tr("Empty.") }).color(ws.muted));
                }
                if let Some(a) = render(ui, &page, pages, me.gm, ws, lang, &mut |target| self.open = Some(target), &mut self.tag) {
                    action = Some(a);
                }
            });
        }
        action
    }

    /// The source editor, with its toolbar.
    fn editor(&mut self, ui: &mut egui::Ui, me: &Me, lang: &Language, now: f64) {
        let d = self.draft.as_mut().expect("editing");
        let id = egui::Id::new("notes_body");
        // Toolbar: bold, italic, link, the GM's secret block.
        let cursor = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        let sel = cursor.map(|r| {
            let (a, b) = (r.primary.index.min(r.secondary.index), r.primary.index.max(r.secondary.index));
            (byte_at(&d.page.body, a), byte_at(&d.page.body, b))
        });
        let mut wrap: Option<(&str, &str)> = None;
        let mut secret = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if widgets::icon_button(ui, icons::TEXT_B, 26.0).on_hover_text(lang.tr("Bold")).clicked() {
                wrap = Some(("**", "**"));
            }
            if widgets::icon_button(ui, icons::TEXT_ITALIC, 26.0).on_hover_text(lang.tr("Italic")).clicked() {
                wrap = Some(("*", "*"));
            }
            if widgets::icon_button(ui, icons::LINK, 26.0).on_hover_text(lang.tr("Link a page: [[Page]] (also [[npc:…]], [[item:…]], [[rule:…]], [[board:…]])")).clicked() {
                wrap = Some(("[[", "]]"));
            }
            if me.gm && d.page.owner.is_none() {
                ui.add_space(6.0);
                if widgets::button(ui, Some(icons::EYE_SLASH), &lang.tr("GM secret"), Look::Secondary, 26.0).on_hover_text(lang.tr("Only you see it; players get the page without it")).clicked() {
                    secret = true;
                }
            }
        });
        let (start, end) = sel.unwrap_or((d.page.body.len(), d.page.body.len()));
        if let Some((a, b)) = wrap {
            d.page.body.insert_str(end, b);
            d.page.body.insert_str(start, a);
            d.dirty = Some(now);
            self.focus_body = Some(end + a.len());
        }
        if secret {
            let (body, at) = notes::wrap_gm(&d.page.body, start..end);
            d.page.body = body;
            d.dirty = Some(now);
            self.focus_body = Some(at);
        }
        // (A click on the toolbar took the keyboard this frame: it goes
        // back to the text on the next.)
        if let Some(at) = self.focus_body.take() {
            if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
                self.focus_body = Some(at);
            } else {
                set_cursor(ui.ctx(), id, &d.page.body, at);
            }
        }
        egui::ScrollArea::vertical().id_salt("notes_edit").auto_shrink([false, false]).show(ui, |ui| {
            let r = ui.add(egui::TextEdit::multiline(&mut d.page.body).id(id).font(egui::FontId::monospace(13.0)).desired_width(f32::INFINITY).desired_rows(24).hint_text(lang.tr("Write here. # heading, - list, **bold**, [[Page]] links, #tags")));
            if r.changed() {
                d.dirty = Some(now);
            }
        });
    }

    fn side(&mut self, ui: &mut egui::Ui, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language, ws: &WsPalette) {
        if self.side_folded {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                if widgets::icon_button(ui, icons::SIDEBAR_SIMPLE, 26.0).on_hover_text(lang.tr("Show who reads it, tags and links")).clicked() {
                    self.side_folded = false;
                }
            });
            return;
        }
        let Some(id) = self.open else { return };
        let page = self.draft.as_ref().filter(|d| d.page.id == id).map(|d| d.page.clone()).or_else(|| pages.iter().find(|p| p.id == id).cloned());
        let Some(page) = page else { return };
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 10, top: 4, bottom: 4 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.label(widgets::overline(&lang.tr("Who reads it"), ws));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::CARET_DOUBLE_RIGHT, 22.0).on_hover_text(lang.tr("Hide")).clicked() {
                        self.side_folded = true;
                    }
                });
            });
            // The one Share control: the owner sets it.
            if page.writable_by(me.reader()) {
                let sel = match page.share {
                    NoteShare::Private => 0,
                    NoteShare::Everyone => 1,
                    NoteShare::Members(_) => 2,
                };
                let items = [(lang.tr("Only me"), String::new()), (lang.tr("Everyone"), String::new()), (lang.tr("Choose…"), String::new())];
                let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                let mut new_share = None;
                if let Some(k) = widgets::segmented(ui, &refs, sel, 24.0) {
                    new_share = Some(match k {
                        0 => NoteShare::Private,
                        1 => NoteShare::Everyone,
                        _ => NoteShare::Members(match &page.share {
                            NoteShare::Members(m) => m.clone(),
                            _ => Vec::new(),
                        }),
                    });
                }
                if let NoteShare::Members(chosen) = &page.share {
                    let others: Vec<&(String, String)> = me.players.iter().filter(|p| p.0 != me.key).collect();
                    if others.is_empty() {
                        ui.label(RichText::new(lang.tr("No other players yet.")).size(11.5).color(ws.muted));
                    }
                    for (key, name) in others {
                        let mut on = chosen.contains(key);
                        if widgets::check(ui, &mut on, name).changed() {
                            let mut m = chosen.clone();
                            if on {
                                m.push(key.clone());
                            } else {
                                m.retain(|k| k != key);
                            }
                            new_share = Some(NoteShare::Members(m));
                        }
                    }
                }
                let note = if me.gm { lang.tr("Secret blocks stay yours whoever reads it.") } else { lang.tr("The GM can always read your pages.") };
                ui.label(RichText::new(note).size(11.0).color(ws.muted));
                if let Some(s) = new_share {
                    let mut p = page.clone();
                    p.share = s;
                    if let Some(d) = self.draft.as_mut().filter(|d| d.page.id == p.id) {
                        d.page.share = p.share.clone();
                    }
                    session.edit_notes(|n| n.put(p));
                }
            } else {
                let t = match &page.share {
                    NoteShare::Private => lang.tr("Its owner and the GM"),
                    NoteShare::Everyone => lang.tr("Everyone"),
                    NoteShare::Members(m) => lang.tr_fmt("{0} chosen players", &[&m.len()]),
                };
                ui.label(RichText::new(t).size(12.0).color(ws.text));
            }
            let tags = notes::tags(&page.body);
            if !tags.is_empty() {
                ui.add_space(4.0);
                ui.label(widgets::overline(&lang.tr("Tags"), ws));
                ui.horizontal_wrapped(|ui| {
                    for t in tags {
                        if widgets::toggle_pill(ui, self.tag.as_deref() == Some(t.as_str()), &format!("#{t}")).clicked() {
                            self.tag = Some(t);
                        }
                    }
                });
            }
            ui.add_space(4.0);
            ui.label(widgets::overline(&lang.tr("Linked from"), ws));
            let back = notes::backlinks(pages, &page);
            if back.is_empty() {
                ui.label(RichText::new(lang.tr("No page links here yet.")).size(11.5).color(ws.muted));
            }
            for b in back {
                if ui.link(RichText::new(&b.title).size(12.5)).clicked() {
                    let id = b.id;
                    self.flush(session);
                    self.show(id);
                }
            }
        });
    }
}

/// The pages this member sees (with their own changes), by title.
pub fn pages(session: &PlayerSession) -> Vec<NotePage> {
    let mut v: Vec<NotePage> = session.replica().notes().shown().values().cloned().collect();
    v.sort_by_key(|p| (p.folder.to_lowercase(), p.title.to_lowercase()));
    v
}

/// "Saved", "Saving…" or "Offline · waiting", as the top bar says it.
fn save_chip(ui: &mut egui::Ui, session: &PlayerSession, page: &NotePage, typing: bool, lang: &Language, ws: &WsPalette) {
    let waiting = Some(session.replica()).is_some_and(|r| r.notes().outbox().iter().any(|o| match &o.change {
        chummer_sync::notes::NoteChange::Put { page: p, .. } => p.id == page.id,
        chummer_sync::notes::NoteChange::Delete(id) => *id == page.id,
    }));
    let offline = !matches!(session.last_mode(), Some(chummer_sync::SyncMode::Online));
    let (glyph, text, color) = if typing || (waiting && !offline) {
        (icons::CLOUD_ARROW_UP, lang.tr("Saving…"), ws.accent)
    } else if waiting {
        (icons::WARNING, lang.tr("Offline · waiting"), ws.warning)
    } else {
        (icons::CHECK_CIRCLE, lang.tr("Saved"), ws.muted)
    };
    ui.label(RichText::new(format!("{glyph} {text}")).size(11.5).color(color));
}

fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(i, _)| i)
}

fn set_cursor(ctx: &egui::Context, id: egui::Id, text: &str, byte: usize) {
    let n = text[..byte.min(text.len())].chars().count();
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
    st.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// A page read: headings, lists, quotes, code; links and embeds as
/// chips; the GM's secret blocks framed (the GM sees them; players never
/// get them). `go`: a page link clicked; `tag`: a tag clicked.
#[allow(clippy::too_many_arguments)]
fn render(ui: &mut egui::Ui, page: &NotePage, pages: &[NotePage], gm: bool, ws: &WsPalette, lang: &Language, go: &mut dyn FnMut(PageId), tag: &mut Option<String>) -> Option<NotesAction> {
    let body = &page.body;
    let secret = if gm && page.owner.is_none() { notes::gm_blocks(body) } else { Vec::new() };
    let mut action = None;
    let mut at = 0;
    let mut code = false;
    // Lines, grouped: a secret block's lines go in its frame.
    let lines: Vec<(usize, &str)> = body.split_inclusive('\n').map(|l| {
        let s = at;
        at += l.len();
        (s, l)
    }).collect();
    let mut i = 0;
    while i < lines.len() {
        let (start, _) = lines[i];
        if let Some(r) = secret.iter().find(|r| r.start == start) {
            // The block's inner lines.
            let inner: Vec<&str> = lines.iter().filter(|(s, _)| *s > r.start && *s < r.end).map(|(_, l)| *l).filter(|l| l.trim() != notes::GM_CLOSE).collect();
            egui::Frame::new().fill(ws.warning.gamma_multiply(0.08)).stroke(Stroke::new(1.0_f32, ws.warning.gamma_multiply(0.6))).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("{} {}", icons::EYE_SLASH, lang.tr("GM only"))).size(10.5).color(ws.warning));
                for l in inner {
                    if let Some(a) = line(ui, l, pages, &page.folder, ws, go, tag, &mut code) {
                        action = Some(a);
                    }
                }
            });
            while i < lines.len() && lines[i].0 < r.end {
                i += 1;
            }
            continue;
        }
        if let Some(a) = line(ui, lines[i].1, pages, &page.folder, ws, go, tag, &mut code) {
            action = Some(a);
        }
        i += 1;
    }
    action
}

/// One line of a page, read.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut egui::Ui, raw: &str, pages: &[NotePage], folder: &str, ws: &WsPalette, go: &mut dyn FnMut(PageId), tag: &mut Option<String>, code: &mut bool) -> Option<NotesAction> {
    let l = raw.trim_end_matches(['\n', '\r']);
    if l.trim_start().starts_with("```") {
        *code = !*code;
        return None;
    }
    if *code {
        ui.label(RichText::new(l).monospace().size(12.5).color(ws.text).background_color(ws.well));
        return None;
    }
    if l.trim().is_empty() {
        ui.add_space(6.0);
        return None;
    }
    let (size, text, bold, prefix): (f32, &str, bool, Option<&str>) = if let Some(t) = l.strip_prefix("### ") {
        (14.0, t, true, None)
    } else if let Some(t) = l.strip_prefix("## ") {
        (16.0, t, true, None)
    } else if let Some(t) = l.strip_prefix("# ") {
        (19.0, t, true, None)
    } else if let Some(t) = l.trim_start().strip_prefix("- ").or_else(|| l.trim_start().strip_prefix("* ")) {
        (13.5, t, false, Some("•"))
    } else if let Some(t) = l.strip_prefix("> ") {
        (13.5, t, false, Some("▏"))
    } else {
        (13.5, l, false, None)
    };
    if bold && size > 15.0 {
        ui.add_space(4.0);
    }
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if let Some(p) = prefix {
            ui.label(RichText::new(format!("{p}  ")).size(size).color(ws.muted));
        }
        let links = notes::links(text);
        let mut at = 0;
        let words = |ui: &mut egui::Ui, s: &str, tag: &mut Option<String>| inline(ui, s, size, bold, ws, tag);
        for lk in links {
            let r = lk.at();
            words(ui, &text[at..r.start], tag);
            at = r.end;
            match lk {
                NoteLink::Page { target, label, .. } => {
                    let found = notes::resolve(pages, &target, folder);
                    let shown = label.unwrap_or_else(|| target.clone());
                    let color = if found.is_some() { ws.accent } else { ws.muted };
                    let resp = ui.add(egui::Label::new(RichText::new(&shown).size(size).color(color).underline()).sense(egui::Sense::click()));
                    match found {
                        Some(p) => {
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(p.path()).clicked() {
                                go(p.id);
                            }
                        }
                        None => {
                            resp.on_hover_text(format!("No page \"{target}\" yet"));
                        }
                    }
                }
                NoteLink::Embed { kind, name, label, .. } => {
                    let glyph = match kind {
                        notes::EmbedKind::Member => icons::USER,
                        notes::EmbedKind::Item => icons::BOOK_BOOKMARK,
                        notes::EmbedKind::Rule => icons::SCALES,
                        notes::EmbedKind::Board => icons::SQUARES_FOUR,
                    };
                    let shown = label.unwrap_or_else(|| name.clone());
                    let resp = egui::Frame::new().fill(ws.well).stroke(Stroke::new(1.0_f32, ws.control)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
                        ui.label(RichText::new(format!("{glyph} {shown}")).size(size - 1.0).color(ws.text));
                    });
                    let resp = ui.interact(resp.response.rect, ui.id().with(("embed", &name, r.start)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        action = Some(NotesAction::Embed(kind, name));
                    }
                }
                NoteLink::Picture { alt, .. } => {
                    ui.label(RichText::new(format!("{} {}", icons::IMAGE, if alt.is_empty() { "picture" } else { &alt })).size(size - 1.0).color(ws.muted));
                }
            }
        }
        words(ui, &text[at..], tag);
    });
    action
}

/// Plain text with **bold**, *italic*, `code` and #tags.
fn inline(ui: &mut egui::Ui, s: &str, size: f32, bold: bool, ws: &WsPalette, tag: &mut Option<String>) {
    if s.is_empty() {
        return;
    }
    let tags: Vec<(usize, String)> = {
        let t = notes::tags(s);
        let mut v = Vec::new();
        for name in t {
            if let Some(i) = s.to_lowercase().find(&format!("#{name}")) {
                v.push((i, name));
            }
        }
        v.sort();
        v
    };
    let mut rest = s;
    let mut offset = 0;
    for (i, name) in tags {
        if i < offset {
            continue;
        }
        styled(ui, &rest[..i - offset], size, bold, ws);
        let len = name.len() + 1;
        let t = &rest[i - offset..i - offset + len];
        if ui.add(egui::Label::new(RichText::new(t).size(size).color(ws.accent)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *tag = Some(name);
        }
        rest = &rest[i - offset + len..];
        offset = i + len;
    }
    styled(ui, rest, size, bold, ws);
}

/// Text with **bold**, *italic* and `code` runs, wrapping word by word.
fn styled(ui: &mut egui::Ui, s: &str, size: f32, bold: bool, ws: &WsPalette) {
    let mut job = egui::text::LayoutJob::default();
    let base = |b: bool, it: bool, mono: bool| egui::TextFormat {
        font_id: if mono { egui::FontId::monospace(size - 1.0) } else if b { widgets::bold(size) } else { egui::FontId::proportional(size) },
        color: ws.text,
        italics: it,
        background: if mono { ws.well } else { Color32::TRANSPARENT },
        ..Default::default()
    };
    let (mut b, mut it, mut mono) = (bold, false, false);
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut k = 0;
    while k < chars.len() {
        let c = chars[k];
        let flush = |job: &mut egui::text::LayoutJob, cur: &mut String, b: bool, it: bool, mono: bool| {
            if !cur.is_empty() {
                job.append(&std::mem::take(cur), 0.0, base(b, it, mono));
            }
        };
        if c == '`' {
            flush(&mut job, &mut cur, b, it, mono);
            mono = !mono;
        } else if !mono && c == '*' && chars.get(k + 1) == Some(&'*') {
            flush(&mut job, &mut cur, b, it, mono);
            b = !b;
            k += 1;
        } else if !mono && c == '*' {
            flush(&mut job, &mut cur, b, it, mono);
            it = !it;
        } else {
            cur.push(c);
        }
        k += 1;
    }
    if !cur.is_empty() {
        job.append(&cur, 0.0, base(b, it, mono));
    }
    job.wrap.max_width = ui.available_width();
    ui.label(job);
}
