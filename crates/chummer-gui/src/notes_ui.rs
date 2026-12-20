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
pub(crate) struct Draft {
    page: NotePage,
    /// When it last changed (unsaved), in the UI's time.
    dirty: Option<f64>,
}

/// The file dialog of the editor's picture button (`bg`).
const PICK_PICTURE: &str = "dialog:notes-picture";
/// The folder dialogs of the vault's export and import (`bg`).
const PICK_EXPORT: &str = "dialog:notes-export";
const PICK_IMPORT: &str = "dialog:notes-import";

/// A folder's Markdown files and pictures (path inside it, bytes), at
/// most a few thousand files and 200 MB.
fn read_folder(dir: &std::path::Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>, bytes: &mut usize) -> Result<(), String> {
        for e in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                walk(root, &p, out, bytes)?;
            } else if name.to_lowercase().ends_with(".md") || crate::canvas::images::is_picture(&p) {
                let b = std::fs::read(&p).map_err(|e| e.to_string())?;
                *bytes += b.len();
                if out.len() > 5000 || *bytes > 200 << 20 {
                    return Err("The folder is too large to import (over 5,000 files or 200 MB).".into());
                }
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.push((rel, b));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out, &mut 0)?;
    Ok(out)
}

/// Save this long after the last key.
const SAVE_AFTER: f64 = 0.8;

#[derive(Default)]
pub struct NotesView {
    open: Option<PageId>,
    pub(crate) draft: Option<Draft>,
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
    /// Pictures: fetched from the campaign's server, and this user's own
    /// sent to it.
    pictures: crate::canvas::remote::BlobSync,
    mine: Vec<chummer_core::blob::BlobId>,
    /// A picture being picked from a file (`bg` dialog).
    picking: bool,
    /// Something to tell the user (a picture that could not be added).
    problem: Option<String>,
    /// Where a picture goes in the text (bytes).
    insert_at: Option<usize>,
    /// Something done to say (an export, an import).
    notice: Option<String>,
    /// A folder read for an import, waiting for a yes.
    importing: Option<PendingImport>,
    /// Undoing the AI assistant's change to this page: waiting for a yes.
    confirm_undo: Option<PageId>,
    /// The pages the AI deleted, listed to bring back.
    ai_deleted: bool,
    /// A page about to be shown to more players: waiting for a yes.
    reveal: Option<(PageId, widgets::Share)>,
}

/// A folder's pages read for an import.
struct PendingImport {
    dir: std::path::PathBuf,
    pages: Vec<NotePage>,
    /// How many replace pages the GM has.
    updated: usize,
}

/// A page asked for from elsewhere (a board sticky's link, Ctrl+K): by
/// title or path, or "new:<title>" for a new page.
const OPEN: &str = "notes_open_request";

/// Ask the campaign's notes to open `target` (a page's title or path).
pub fn request_open(ctx: &egui::Context, target: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN), target.to_owned()));
}

/// Ask for a new page titled `title`.
pub fn request_new(ctx: &egui::Context, title: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN), format!("new:{title}")));
}

/// What [`request_open`] asked for since the last call.
pub fn take_open(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new(OPEN)))
}

/// Who is looking, from the campaign's membership.
struct Me {
    gm: bool,
    key: String,
    /// The players (key, name), for the Share control.
    players: Vec<(String, String)>,
}

impl Me {
    /// The players one may share with: the others.
    fn share_players(&self) -> Vec<(String, String)> {
        self.players.iter().filter(|p| p.0 != self.key).cloned().collect()
    }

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
    /// Open the page `target` names (a title or path), or make a new one
    /// ("new:<title>"). False: there is no such page.
    pub fn open_target(&mut self, session: &PlayerSession, target: &str) -> bool {
        if let Some(title) = target.strip_prefix("new:") {
            let Some(me) = me(session) else { return false };
            self.flush(session);
            let p = NotePage::new(title.trim(), if me.gm { None } else { Some(me.key.clone()) });
            session.edit_notes(|n| n.put(p.clone()));
            self.open = Some(p.id);
            self.draft = Some(Draft { page: p, dirty: None });
            self.focus_body = Some(0);
            return true;
        }
        let pages = pages(session);
        match notes::resolve(&pages, target, "") {
            Some(p) => {
                let id = p.id;
                self.flush(session);
                self.show(id);
                true
            }
            None => false,
        }
    }

    /// A picture put in the page being written, as a drop does (tests).
    #[cfg(test)]
    pub fn add_picture(&mut self, bytes: &[u8]) -> Result<(), String> {
        let r = crate::canvas::images::import_file(bytes)?;
        self.insert_picture(&r.id, "map", 0.0);
        Ok(())
    }

    /// What went wrong since the last call (for the app's toast), also
    /// the pictures' transfers.
    pub fn take_problem(&mut self) -> Option<String> {
        self.problem.take().or_else(|| self.pictures.problem())
    }

    /// What was done since the last call (for the app's toast).
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// The GM's pages as a folder of Markdown files in `dir`, pictures
    /// beside them (Obsidian opens it as a vault).
    pub fn export_to(&mut self, session: &PlayerSession, dir: &std::path::Path, lang: &Language) {
        let pages: Vec<NotePage> = pages(session).into_iter().filter(|p| p.owner.is_none()).collect();
        let store = chummer_core::blob::Store::user();
        let mut missing = 0;
        let files = notes::export(&pages, |h| {
            let b = store.as_ref().and_then(|s| s.get(&chummer_core::blob::BlobId(h.to_owned())));
            if b.is_none() {
                missing += 1;
            }
            b
        });
        let r = chummer_sync::archive::write_files(dir, &files);
        match r {
            Ok(()) => {
                let n = widgets::count(lang, pages.len() as i64, "{0} page", "{0} pages");
                self.notice = Some(if missing == 0 {
                    lang.tr_fmt("{0} written to {1}", &[&n, &dir.display()])
                } else {
                    lang.tr_fmt("{0} written to {1}; {2} not on this computer yet stay links", &[&n, &dir.display(), &widgets::count(lang, missing as i64, "{0} picture", "{0} pictures")])
                });
            }
            Err(e) => self.problem = Some(e),
        }
    }

    /// Pages from a folder of Markdown files (an export, an Obsidian
    /// vault): a page whose folder and title the GM has already is
    /// updated, the rest are new; pictures go to the blob store.
    /// Read `dir` and ask about importing it, as the menu does (tests).
    #[cfg(test)]
    pub fn ask_import(&mut self, session: &PlayerSession, dir: &std::path::Path) {
        self.importing = self.prepare_import(session, dir);
    }

    /// Ask about deleting the page shown, as the menu does (tests).
    #[cfg(test)]
    pub fn ask_delete(&mut self) {
        self.confirm_delete = true;
    }

    #[cfg(test)]
    pub fn import_from(&mut self, session: &PlayerSession, dir: &std::path::Path, lang: &Language) {
        if let Some(p) = self.prepare_import(session, dir) {
            self.apply_import(session, p, lang);
        }
    }

    /// Read a folder for an import: its pages (pictures already stored)
    /// and how many replace pages the GM has.
    fn prepare_import(&mut self, session: &PlayerSession, dir: &std::path::Path) -> Option<PendingImport> {
        let files = match read_folder(dir) {
            Ok(f) => f,
            Err(e) => {
                self.problem = Some(e);
                return None;
            }
        };
        let mut mine = Vec::new();
        let new = notes::import(&files, None, |bytes| {
            let r = crate::canvas::images::import_file(bytes).ok()?;
            mine.push(r.id.clone());
            Some(r.id.0)
        });
        for id in mine {
            if !self.mine.contains(&id) {
                self.mine.push(id);
            }
        }
        let have = pages(session);
        let mut pages = new;
        let mut updated = 0;
        for p in &mut pages {
            if let Some(h) = have.iter().find(|h| h.owner.is_none() && h.path().eq_ignore_ascii_case(&p.path())) {
                p.id = h.id;
                updated += 1;
            }
        }
        Some(PendingImport { dir: dir.to_owned(), pages, updated })
    }

    fn apply_import(&mut self, session: &PlayerSession, p: PendingImport, lang: &Language) {
        let added = p.pages.len() - p.updated;
        session.edit_notes(|n| {
            for page in p.pages {
                n.put(page);
            }
        });
        self.notice = Some(lang.tr_fmt("From {2}: {0} added, {1} updated", &[&widgets::count(lang, added as i64, "{0} page", "{0} pages"), &p.updated, &p.dir.display()]));
    }

    /// The import's question: what it adds and what it replaces.
    fn import_dialog(&mut self, ctx: &egui::Context, session: &PlayerSession, lang: &Language) {
        let Some(p) = &self.importing else { return };
        let (mut yes, mut no) = (false, false);
        let (n, updated, dir) = (p.pages.len(), p.updated, p.dir.display().to_string());
        dialog::modal(ctx, "notes_import", 440.0, |ui| {
            dialog::heading(ui, &lang.tr_fmt("Import {0}?", &[&widgets::count(lang, n as i64, "{0} page", "{0} pages")]));
            ui.label(lang.tr_fmt("From {0}.", &[&dir]));
            if updated > 0 {
                ui.label(if updated == n { lang.tr("Each replaces your page of the same folder and title.") } else { format!("{} {}", widgets::count(lang, updated as i64, "{0} of them replaces your page of the same folder and title;", "{0} of them replace your pages of the same folder and title;"), lang.tr("the rest are new.")) });
            } else {
                ui.label(lang.tr("All of them are new pages."));
            }
            dialog::buttons(ui, |ui| {
                yes = dialog::button(ui, &lang.tr("Import"), true).clicked();
                no = dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if yes {
            if let Some(p) = self.importing.take() {
                self.apply_import(session, p, lang);
            }
        } else if no {
            self.importing = None;
        }
    }

    /// The pages the AI deleted, each with Bring back.
    fn ai_deleted_dialog(&mut self, ctx: &egui::Context, session: &PlayerSession, lang: &Language) {
        if !self.ai_deleted {
            return;
        }
        let list = ai_deleted(session);
        let mut back = None;
        let mut close = list.is_empty();
        dialog::modal(ctx, "notes_ai_deleted", 460.0, |ui| {
            let ws = theme::ws(ui);
            dialog::heading(ui, &lang.tr("Deleted by the AI"));
            dialog::note(ui, lang.tr("Pages the AI assistant deleted. Bring one back as it was."));
            for (b, p) in &list {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(icons::icon(icons::FILE_TEXT, 13.0, ws.muted));
                    ui.add(egui::Label::new(RichText::new(p.path()).size(12.5).color(ws.text)).truncate()).on_hover_text(p.path());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Bring back"), Look::Secondary, 22.0).clicked() {
                            back = Some(b.page);
                        }
                        ui.label(RichText::new(lang.tr_fmt("{0}, {1}", &[&b.label, &crate::history_ui::short_time(b.at)])).size(11.5).color(ws.muted));
                    });
                });
            }
            dialog::buttons(ui, |ui| {
                close |= dialog::button(ui, &lang.tr("Close"), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if let Some(id) = back {
            self.flush(session);
            session.edit_notes(|n| n.undo(id));
            self.show(id);
        }
        if close {
            self.ai_deleted = false;
        }
    }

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
        // The pictures of the page shown: fetched; this user's: sent.
        let want: Vec<chummer_core::blob::BlobId> = self
            .open
            .and_then(|id| self.draft.as_ref().filter(|d| d.page.id == id).map(|d| d.page.body.clone()).or_else(|| pages.iter().find(|p| p.id == id).map(|p| p.body.clone())))
            .map(|b| notes::links(&b).into_iter().filter_map(|l| if let NoteLink::Picture { hash, .. } = l { Some(chummer_core::blob::BlobId(hash)) } else { None }).collect())
            .unwrap_or_default();
        self.pictures.tick(ui.ctx(), session, &want, &self.mine);
        if let Some(Some(dir)) = crate::bg::take::<Option<std::path::PathBuf>>(PICK_EXPORT) {
            self.export_to(session, &dir, lang);
        }
        if let Some(Some(dir)) = crate::bg::take::<Option<std::path::PathBuf>>(PICK_IMPORT) {
            self.importing = self.prepare_import(session, &dir);
        }
        self.import_dialog(ui.ctx(), session, lang);
        self.ai_deleted_dialog(ui.ctx(), session, lang);
        self.reveal_dialog(ui.ctx(), session, &me, &pages, lang);
        if let Some(Some(path)) = crate::bg::take::<Option<std::path::PathBuf>>(PICK_PICTURE) {
            self.picking = false;
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::canvas::images::import_file(&b)) {
                Ok(r) => self.insert_picture(&r.id, &path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), now),
                Err(e) => self.problem = Some(e),
            }
        }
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
                    // The vault's rare actions (the GM's): a folder of
                    // Markdown files out and in.
                    if me.gm {
                        let more = widgets::icon_button(ui, icons::DOTS_THREE, 24.0).on_hover_text(lang.tr("More"));
                        egui::Popup::menu(&more).show(|ui| {
                            if ui.button(lang.tr("Export the notes as a folder…")).on_hover_text(lang.tr("Markdown files and their pictures: Obsidian opens it as a vault")).clicked() {
                                crate::bg::dialog(ui.ctx(), PICK_EXPORT, || rfd::FileDialog::new().pick_folder());
                                ui.close();
                            }
                            if ui.button(lang.tr("Import a folder of notes…")).on_hover_text(lang.tr("Markdown files (an export, an Obsidian vault): pages of the same folder and title are updated")).clicked() {
                                crate::bg::dialog(ui.ctx(), PICK_IMPORT, || rfd::FileDialog::new().pick_folder());
                                ui.close();
                            }
                        });
                    }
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
                // "All" beside the heading (R28).
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    ui.label(widgets::overline(&lang.tr("Tags"), ws));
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
                        let glyph = if p.owner.is_some() && me.gm { icons::USER } else { icons::FILE_TEXT };
                        ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, glyph, egui::FontId::proportional(12.0), if on { ws.accent } else { ws.muted });
                        // Shared pages: an amber dot on the right (R45).
                        if p.share != NoteShare::Private {
                            ui.painter().circle_filled(egui::pos2(rect.right() - 9.0, rect.center().y), 3.5, ws.warning);
                        }
                        let g = ui.painter().layout_no_wrap(p.title.clone(), egui::FontId::proportional(12.5), if on { ws.accent } else { ws.text });
                        let mut clip = rect.shrink(2.0);
                        if p.share != NoteShare::Private {
                            clip.max.x -= 14.0;
                        }
                        ui.painter().with_clip_rect(clip).galley(egui::pos2(x + 18.0, rect.center().y - g.size().y / 2.0), g, ws.text);
                        // (Cut titles show whole on hover, R30.)
                        let tip = if p.share != NoteShare::Private { format!("{} ({})", p.path(), lang.tr("players read it")) } else { p.path() };
                        if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                            self.flush(session);
                            self.show(p.id);
                        }
                    }
                }
                // The pages the AI deleted: listed to bring back (the GM's).
                let deleted = if me.gm { ai_deleted(session).len() } else { 0 };
                if deleted > 0 {
                    ui.add_space(6.0);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), ws.hover);
                    }
                    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, format!("{} {}", icons::TRASH, lang.tr_fmt("Deleted by the AI ({0})", &[&deleted])), egui::FontId::proportional(12.5), ws.muted);
                    if resp.on_hover_text(lang.tr("Pages the AI assistant deleted: bring them back")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.ai_deleted = true;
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
                ui.add(egui::Label::new(RichText::new(&page.title).font(widgets::bold(18.0)).color(ws.text)).selectable(false));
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
        // (Done in the header ends the editing this frame.)
        let editing = editing && self.draft.is_some();
        // The AI assistant's change to it, still to undo (the GM's).
        let ai = if me.gm && !editing { session.replica().notes().ai_change(&page.id).cloned() } else { None };
        // Where it is, whose it is.
        let whose = match &page.owner {
            Some(k) if *k != me.key => me.players.iter().find(|p| p.0 == *k).map_or_else(|| lang.tr("A player's page"), |p| lang.tr_fmt("{0}'s page (read only)", &[&p.1])),
            _ => String::new(),
        };
        // (The same line read and edited: nothing below moves, R16.)
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            if editing {
                let d = self.draft.as_mut().expect("editing");
                ui.label(RichText::new(lang.tr("Folder")).size(11.5).color(ws.muted));
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(&mut d.page.folder).hint_text(lang.tr("e.g. NPCs/Fixers")).desired_width(180.0));
                if r.changed() {
                    d.dirty = Some(now);
                }
                ui.add_space(16.0);
                self.toolbar(ui, me, lang, now);
            } else {
                if !page.folder.is_empty() {
                    ui.label(RichText::new(format!("{} {}", icons::FOLDER, page.folder)).size(11.5).color(ws.muted));
                }
                if !whose.is_empty() {
                    ui.label(RichText::new(whose).size(11.5).color(ws.warning));
                }
                // What the AI assistant changed, and the way back (the
                // GM's; the one place for it).
                if let Some(b) = ai.as_ref().filter(|_| me.gm) {
                    let t = if b.before.is_some() { lang.tr_fmt("Changed by the AI assistant ({0})", &[&b.label]) } else { lang.tr_fmt("Made by the AI assistant ({0})", &[&b.label]) };
                    ui.label(RichText::new(format!("{} {t}", icons::ROBOT)).size(11.5).color(ws.accent));
                    if widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Undo the AI's change…"), Look::Ghost, 22.0).clicked() {
                        self.confirm_undo = Some(page.id);
                    }
                }
            }
        });
        if let Some(b) = ai.filter(|b| self.confirm_undo == Some(b.page)) {
            let (mut yes, mut no) = (false, false);
            dialog::modal(ui.ctx(), "notes_undo_ai", 420.0, |ui| {
                dialog::heading(ui, &lang.tr_fmt("Undo the AI's change to \"{0}\"?", &[&page.title]));
                let when = crate::history_ui::short_time(b.at);
                ui.label(if b.before.is_some() {
                    lang.tr_fmt("The page goes back to how it was before {0} changed it ({1}). What the AI wrote since is lost.", &[&b.label, &when])
                } else {
                    lang.tr_fmt("{0} made this page ({1}): it is taken out.", &[&b.label, &when])
                });
                dialog::buttons(ui, |ui| {
                    yes = dialog::button(ui, &lang.tr("Undo"), true).clicked();
                    no = dialog::button(ui, &lang.tr("Keep"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if yes {
                session.edit_notes(|n| n.undo(b.page));
            }
            if yes || no {
                self.confirm_undo = None;
            }
        }
        // Delete asks in a dialog (over the page: nothing moves, R34).
        if self.confirm_delete {
            let (mut yes, mut no) = (false, false);
            dialog::modal(ui.ctx(), "notes_delete", 400.0, |ui| {
                dialog::heading(ui, &lang.tr_fmt("Delete \"{0}\"?", &[&page.title]));
                ui.label(lang.tr("Everyone who sees it loses it. Its pictures stay in the campaign."));
                dialog::buttons(ui, |ui| {
                    yes = dialog::button(ui, &lang.tr("Delete"), false).clicked();
                    no = dialog::button(ui, &lang.tr("Keep"), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if yes {
                session.edit_notes(|n| n.delete(page.id));
                self.draft = None;
                self.open = None;
            }
            if yes || no {
                self.confirm_delete = false;
            }
        }
        ui.add_space(4.0);
        // (A delete above ends the editing too.)
        if editing && self.draft.is_some() {
            // Esc: read again (saved).
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.flush(session);
                self.draft = None;
                return None;
            }
            self.editor(ui, lang, now);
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

    /// The editor's toolbar (on the line under the title: no strip of its
    /// own, R16).
    fn toolbar(&mut self, ui: &mut egui::Ui, me: &Me, lang: &Language, now: f64) {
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
        let mut picture: Option<bool> = None;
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
            let pic = widgets::icon_button(ui, icons::IMAGE, 26.0).on_hover_text(lang.tr("A picture (or drop one here)"));
            egui::Popup::menu(&pic).show(|ui| {
                if ui.button(lang.tr("From a file…")).clicked() {
                    picture = Some(true);
                    ui.close();
                }
                if ui.button(lang.tr("Paste from the clipboard")).clicked() {
                    picture = Some(false);
                    ui.close();
                }
            });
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
        // A picture: from a file (a dialog on its thread), the clipboard,
        // or dropped on the window while writing.
        if picture.is_some() {
            self.insert_at = Some(end);
        }
        match picture {
            Some(true) => {
                self.picking = crate::bg::dialog(ui.ctx(), PICK_PICTURE, || rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]).pick_file());
            }
            Some(false) => match crate::canvas::images::paste_from_clipboard() {
                Some(Ok(r)) => self.insert_picture(&r.id, "", now),
                Some(Err(e)) => self.problem = Some(e),
                None => self.problem = Some(lang.tr("The clipboard holds no picture")),
            },
            None => {}
        }
        let dropped: Vec<std::path::PathBuf> = ui.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).filter(|p| crate::canvas::images::is_picture(p)).collect());
        if !dropped.is_empty() {
            self.insert_at = Some(end);
        }
        for path in dropped {
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::canvas::images::import_file(&b)) {
                Ok(r) => self.insert_picture(&r.id, &path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), now),
                Err(e) => self.problem = Some(e),
            }
        }
    }

    /// The source editor.
    fn editor(&mut self, ui: &mut egui::Ui, lang: &Language, now: f64) {
        let id = egui::Id::new("notes_body");
        let d = self.draft.as_mut().expect("editing");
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

    /// Put `![alt](blob:hash)` at the cursor, on a line of its own; the
    /// picture is this user's to send.
    fn insert_picture(&mut self, id: &chummer_core::blob::BlobId, alt: &str, now: f64) {
        let Some(d) = self.draft.as_mut() else { return };
        let at = self.insert_at.take().unwrap_or(d.page.body.len()).min(d.page.body.len());
        // (On a character boundary.)
        let at = (0..=at).rev().find(|i| d.page.body.is_char_boundary(*i)).unwrap_or(0);
        let mut s = String::new();
        if at > 0 && !d.page.body[..at].ends_with('\n') {
            s.push('\n');
        }
        s.push_str(&format!("![{}](blob:{})\n", alt.replace([']', '['], ""), id.0));
        d.page.body.insert_str(at, &s);
        d.dirty = Some(now);
        self.focus_body = Some(at + s.len());
        if !self.mine.contains(id) {
            self.mine.push(id.clone());
        }
    }

    /// Save a page's new share (and the draft's, if it is open).
    fn set_share(&mut self, session: &PlayerSession, page: &NotePage, share: NoteShare) {
        let mut p = page.clone();
        p.share = share;
        if let Some(d) = self.draft.as_mut().filter(|d| d.page.id == p.id) {
            d.page.share = p.share.clone();
        }
        session.edit_notes(|n| n.put(p));
    }

    /// The confirm before a page is shown to more players (R45), with the
    /// page as they will read it.
    fn reveal_dialog(&mut self, ctx: &egui::Context, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language) {
        let Some((id, new)) = self.reveal.clone() else { return };
        let page = self.draft.as_ref().filter(|d| d.page.id == id).map(|d| d.page.clone()).or_else(|| pages.iter().find(|p| p.id == id).cloned());
        let Some(page) = page else {
            self.reveal = None;
            return;
        };
        let players = me.share_players();
        let after = if page.gm_owned() && page.body.contains(":::") { lang.tr("Secret blocks stay hidden.") } else { String::new() };
        let text = widgets::share::reveal_text(lang, &widgets::Share::from(&page.share), &new, &players, &page.title, &after);
        let mut seen = page.clone();
        if page.gm_owned() {
            seen.body = notes::strip_gm(&page.body);
        }
        let mut preview = |ui: &mut egui::Ui| {
            let ws = theme::ws(ui);
            render(ui, &seen, pages, false, &ws, lang, &mut |_| {}, &mut None);
        };
        match widgets::share::reveal_dialog(ctx, ("note", id), &text, lang, Some(&mut preview)) {
            Some(widgets::share::RevealDo::Show) => {
                self.reveal = None;
                self.set_share(session, &page, new.into());
            }
            Some(_) => self.reveal = None,
            None => {}
        }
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
            // The one Share control (R45): the owner sets it.
            if page.writable_by(me.reader()) {
                let now = widgets::Share::from(&page.share);
                let players = me.share_players();
                let tips = if me.gm {
                    [lang.tr("Only you read it"), lang.tr("Every player reads it. Secret blocks stay hidden."), lang.tr("The players you tick read it. Secret blocks stay hidden.")]
                } else {
                    [lang.tr("Only you and the GM read it"), lang.tr("Every player reads it"), lang.tr("The players you tick read it")]
                };
                let words = if me.gm { widgets::Words::Item } else { widgets::Words::Own };
                if let Some(new) = widgets::visibility_chip(ui, ("note_share", page.id), &now, words, &players, [&tips[0], &tips[1], &tips[2]], lang) {
                    if now.reveals(&new, &players) {
                        self.reveal = Some((page.id, new));
                    } else {
                        self.set_share(session, &page, new.into());
                    }
                }
            } else {
                let (glyph, t) = widgets::share::chip_text(ui, lang, &widgets::Share::from(&page.share), widgets::Words::Own, &me.players, 200.0);
                let t = if page.share == NoteShare::Private { lang.tr("Its owner and the GM") } else { t };
                ui.label(RichText::new(format!("{glyph} {t}")).size(12.0).color(ws.text));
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

/// The GM's: the pages the AI assistant deleted (their before copies),
/// by title.
fn ai_deleted(session: &PlayerSession) -> Vec<(chummer_sync::notes::AiBefore, NotePage)> {
    let r = session.replica();
    let n = r.notes();
    let mut v: Vec<(chummer_sync::notes::AiBefore, NotePage)> = n.ai().filter(|b| !n.shown().contains_key(&b.page)).filter_map(|b| b.before.clone().map(|p| (b.clone(), p))).collect();
    v.sort_by_key(|(_, p)| p.path().to_lowercase());
    v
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
        chummer_sync::notes::NoteChange::Delete(id) | chummer_sync::notes::NoteChange::Undo(id) => *id == page.id,
        chummer_sync::notes::NoteChange::Move { item: notes::NoteItem::Page(id), .. } => *id == page.id,
        _ => false,
    }));
    let offline = !matches!(session.last_mode(), Some(chummer_sync::SyncMode::Online));
    let (glyph, text, color) = if typing || (waiting && !offline) {
        (icons::CLOUD_ARROW_UP, lang.tr("Saving…"), ws.accent)
    } else if waiting {
        (icons::WARNING, lang.tr("Offline (waiting)"), ws.warning)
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
    // The body's first heading, when it is the title: shown once, above.
    if let Some(first) = lines.iter().position(|(_, l)| !l.trim().is_empty()) {
        let l = lines[first].1.trim();
        if l.strip_prefix("# ").is_some_and(|t| t.trim().eq_ignore_ascii_case(page.title.trim())) {
            i = first + 1;
        }
    }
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
    // A picture on a line of its own: shown, as wide as fits.
    if let [NoteLink::Picture { hash, alt, at }] = notes::links(l.trim()).as_slice() {
        if at.start == 0 && at.end == l.trim().len() {
            picture(ui, hash, alt, ws);
            return None;
        }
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
                    // (Laid out as the text around it: on its baseline.)
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&shown, 0.0, egui::TextFormat { font_id: if bold { widgets::bold(size) } else { egui::FontId::proportional(size) }, color, underline: Stroke::new(1.0_f32, color.gamma_multiply(0.6)), ..Default::default() });
                    let resp = ui.add(egui::Label::new(job).sense(egui::Sense::click()));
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

/// A page's picture, as wide as the page (at most its own size, 520
/// points); a frame while it comes.
fn picture(ui: &mut egui::Ui, hash: &str, alt: &str, ws: &WsPalette) {
    let id = chummer_core::blob::BlobId(hash.to_owned());
    let images = crate::canvas::images::Images::of(ui.ctx());
    let shown = match images.lock() {
        Ok(mut i) => {
            i.poll(ui.ctx());
            Ok(i.get(ui.ctx(), &chummer_core::blob::BlobRef { id, width: 0, height: 0 }))
        }
        Err(_) => Err(()),
    };
    let max = ui.available_width().min(520.0);
    match shown {
        Ok(crate::canvas::images::Shown::Ready(tiles)) => {
            // The whole picture's size, from a tile and the part it covers.
            let full = tiles.0.first().map(|(t, uv)| egui::vec2(t.size()[0] as f32 / uv.width().max(1e-3), t.size()[1] as f32 / uv.height().max(1e-3))).unwrap_or(egui::vec2(1.0, 1.0));
            let w = full.x.min(max);
            let size = egui::vec2(w, w * full.y / full.x.max(1.0));
            let (r, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
            for (t, uv) in &tiles.0 {
                let part = egui::Rect::from_min_max(r.min + uv.min.to_vec2() * r.size(), r.min + uv.max.to_vec2() * r.size());
                ui.painter().image(t.id(), part, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            if !alt.is_empty() {
                resp.on_hover_text(alt);
            }
        }
        other => {
            let (r, _) = ui.allocate_exact_size(egui::vec2(max.min(320.0), 120.0), egui::Sense::hover());
            ui.painter().rect(r, CornerRadius::same(6), ws.well, Stroke::new(1.0_f32, ws.control), egui::StrokeKind::Inside);
            let text = match other {
                Ok(crate::canvas::images::Shown::Failed) => "Not a picture this app reads",
                _ => "The picture is on its way",
            };
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, format!("{} {}", icons::IMAGE, if alt.is_empty() { text } else { alt }), egui::FontId::proportional(12.0), ws.muted);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
    }
    ui.add_space(4.0);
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
        let mut job = egui::text::LayoutJob::default();
        job.append(t, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(size), color: ws.accent, ..Default::default() });
        if ui.add(egui::Label::new(job).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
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
