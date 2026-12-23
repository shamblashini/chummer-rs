//! The notes vault on the screen: the GM's Notes page and the players'
//! Notes tab of a campaign (pages: `chummer_core::campaign::notes`, their
//! sync: `chummer_sync::notes`).
//!
//! Left: search, the tags as pills and the tree of folders and pages in
//! the order the server keeps, with New page; a right-click renames,
//! deletes or makes a page or folder there, a drag moves one (R46).
//! Right: the page, read (links and embeds as chips, the GM's secret
//! blocks framed) or edited in place (Edit, Esc to read again), its
//! Markdown coloured as typed, `[[` offering the pages, saved as you type.
//! Under its title, one row read and edited alike: the formatting, the GM
//! secret and the chip of who reads it (R45).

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

/// The page being written: its text as typed (links by title; the page
/// keeps them by id), and since when unsaved.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    page: NotePage,
    /// When it last changed (unsaved), in the UI's time.
    dirty: Option<f64>,
    /// The server's copy the text is written on (none: a new page), and
    /// the last save not answered yet: a newer copy is merged in.
    base: Option<NotePage>,
    sent: Option<NotePage>,
    /// The pages by title and path when the writing began (lower case):
    /// a link typed to a page renamed since still finds it.
    known: BTreeMap<String, PageId>,
    /// A newer copy that could not be merged (the same lines changed):
    /// the save makes a conflict copy; not tried again each frame.
    stuck: Option<u64>,
}

impl Draft {
    /// A draft of `page` as `pages` show it (links by title).
    fn of(page: &NotePage, base: Option<NotePage>, sent: Option<NotePage>, pages: &[NotePage]) -> Draft {
        let mut known = BTreeMap::new();
        for p in pages {
            known.insert(p.path().to_lowercase(), p.id);
            if pages.iter().filter(|x| x.title.eq_ignore_ascii_case(&p.title)).count() == 1 {
                known.insert(p.title.trim().to_lowercase(), p.id);
            }
        }
        let body = notes::ids_to_titles(&page.body, pages, |_| true);
        Draft { page: NotePage { body, ..page.clone() }, dirty: None, base, sent, known, stuck: None }
    }

    /// The page to save: its links by id again.
    fn to_save(&self, pages: &[NotePage]) -> NotePage {
        let body = notes::titles_to_ids(&self.page.body, pages, &self.page.folder, |t| self.known.get(&t.trim().to_lowercase()).copied()).unwrap_or_else(|| self.page.body.clone());
        NotePage { body, ..self.page.clone() }
    }
}

/// The file dialog of the editor's picture button (`bg`).
const PICK_PICTURE: &str = "dialog:notes-picture";
/// Around the text of the title and the editor: as in every field.
const FIELD_PAD: egui::Margin = egui::Margin::symmetric(8, 3);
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
    /// The title field wants the keyboard (a new page).
    focus_title: bool,
    /// The title field has it (a title being typed is saved when left).
    title_focus: bool,
    /// A page's delete asked (from the tree); waiting for a yes.
    confirm_delete: Option<PageId>,
    /// A folder's delete asked; waiting for a yes.
    confirm_folder: Option<String>,
    /// A row of the tree being renamed in place, and its name as typed;
    /// its field wants the keyboard.
    renaming: Option<(notes::NoteItem, String)>,
    rename_focus: bool,
    /// A row being dragged, and the folded folder held over (since when).
    drag: Option<notes::NoteItem>,
    drag_over: Option<(String, f64)>,
    /// The pages offered after `[[`, and the `[[` they were closed on.
    suggest: Option<Suggest>,
    suggest_off: Option<usize>,
    /// The editor's colouring, by the text's hash.
    hl: Option<(u64, egui::text::LayoutJob)>,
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
            self.draft = Some(Draft::of(&p, None, Some(p.clone()), &pages(session)));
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
        let all = pages(session);
        // (Links by title, every page known: one to a player's page too.)
        let pages: Vec<NotePage> = all.iter().filter(|p| p.owner.is_none()).map(|p| NotePage { body: notes::ids_to_titles(&p.body, &all, |_| true), ..p.clone() }).collect();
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
        self.confirm_delete = self.open;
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
        // Their links by id, to these pages and the vault's.
        let all: Vec<NotePage> = pages.iter().cloned().chain(have.into_iter().filter(|h| !pages.iter().any(|p| p.id == h.id))).collect();
        for p in &mut pages {
            if let Some(b) = notes::titles_to_ids(&p.body, &all, &p.folder, |_| None) {
                p.body = b;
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
        self.suggest = None;
    }

    /// Save the draft if it changed (leaving the page, closing).
    pub fn flush(&mut self, session: &PlayerSession) {
        // (Also a title the autosave held back while it was typed.)
        let held = self.draft.as_ref().is_some_and(|d| session.replica().notes().shown().get(&d.page.id).is_some_and(|s| s.title != d.page.title));
        if self.draft.as_ref().is_some_and(|d| d.dirty.is_some() || held) {
            self.save(session, false);
        }
    }

    /// Save the draft, made on its base (the server merges what changed
    /// since). `hold_title`: a title still being typed waits.
    fn save(&mut self, session: &PlayerSession, hold_title: bool) {
        let pages = pages(session);
        let Some(d) = self.draft.as_mut() else { return };
        d.dirty = None;
        let mut page = d.to_save(&pages);
        if hold_title {
            if let Some(t) = session.replica().notes().shown().get(&page.id).map(|p| p.title.clone()) {
                page.title = t;
            }
        }
        d.sent = Some(page.clone());
        let base = d.base.clone();
        session.edit_notes(|n| n.put_on(page, base));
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
        self.delete_dialogs(ui.ctx(), session, &me, &pages, lang);
        if let Some(Some(path)) = crate::bg::take::<Option<std::path::PathBuf>>(PICK_PICTURE) {
            self.picking = false;
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::canvas::images::import_file(&b)) {
                Ok(r) => self.insert_picture(&r.id, &path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), now),
                Err(e) => self.problem = Some(e),
            }
        }
        // Autosave a moment after the last key.
        if self.draft.as_ref().and_then(|d| d.dirty).is_some_and(|t| now - t > SAVE_AFTER) {
            self.autosave(session);
        }
        if let Some(t) = self.draft.as_ref().and_then(|d| d.dirty) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((SAVE_AFTER - (now - t)).max(0.05)));
        }
        self.follow(ui.ctx(), session);
        if self.open.is_none_or(|id| !pages.iter().any(|p| p.id == id) && self.draft.as_ref().is_none_or(|d| d.page.id != id)) {
            self.open = notes::tree(&pages, &folders(session)).into_iter().find_map(|r| if let notes::NoteItem::Page(id) = r.item { Some(id) } else { None });
            self.draft = None;
        }
        let mut action = None;
        let height = ui.available_height().max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Left: search, tags, tree.
            ui.allocate_ui_with_layout(egui::vec2(230.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(230.0);
                self.tree(ui, session, &me, &pages, lang, &ws, now);
            });
            let r = ui.available_rect_before_wrap();
            ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0_f32, ws.divider));
            ui.add_space(1.0);
            // The page.
            let mid_w = ui.available_width().max(240.0);
            ui.allocate_ui_with_layout(egui::vec2(mid_w, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(mid_w);
                egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 4, bottom: 4 }).show(ui, |ui| {
                    if let Some(a) = self.page(ui, session, &me, &pages, lang, &ws, now) {
                        action = Some(a);
                    }
                });
            });
        });
        action
    }

    /// The draft follows the server's copy: its place always. When the
    /// server has a newer copy (another device, the AI assistant, or the
    /// answer to a save, merged), an untouched draft takes it, and one
    /// being typed in takes in what changed (a three-way merge with what
    /// it was written on); the same lines changed both ways: it keeps its
    /// text, and the save makes a conflict copy.
    fn follow(&mut self, ctx: &egui::Context, session: &PlayerSession) {
        let Some(d) = self.draft.as_mut() else { return };
        let (conf, saving) = {
            let r = session.replica();
            let n = r.notes();
            if let Some(s) = n.shown().get(&d.page.id) {
                d.page.folder = s.folder.clone();
                d.page.order = s.order;
            }
            (n.confirmed(&d.page.id).cloned(), n.saving(&d.page.id))
        };
        let Some(conf) = conf else { return };
        if saving || (d.sent.is_none() && d.base.as_ref().is_some_and(|b| b.rev == conf.rev)) || d.stuck == Some(conf.rev) {
            return;
        }
        let pages = pages(session);
        let theirs = notes::ids_to_titles(&conf.body, &pages, |_| true);
        if d.dirty.is_none() && !self.title_focus {
            keep_cursor(ctx, &d.page.body, &theirs);
            d.page = NotePage { body: theirs, ..conf.clone() };
            d.base = Some(conf);
            d.sent = None;
            d.stuck = None;
            return;
        }
        let was = d.sent.as_ref().or(d.base.as_ref()).cloned();
        let base = was.as_ref().map(|w| notes::ids_to_titles(&w.body, &pages, |_| true)).unwrap_or_default();
        match notes::merge3(&base, &theirs, &d.page.body) {
            Some(m) => {
                keep_cursor(ctx, &d.page.body, &m);
                d.page.body = m;
                if was.as_ref().is_some_and(|w| w.title == d.page.title) && !self.title_focus {
                    d.page.title = conf.title.clone();
                }
                d.page.share = conf.share.clone();
                d.page.rev = conf.rev;
                d.base = Some(conf);
                d.sent = None;
                d.stuck = None;
            }
            // (Kept on what it was written on: the save is a conflict copy.)
            None => {
                if d.sent.is_some() {
                    d.base = d.sent.take().or(d.base.take());
                }
                d.stuck = Some(conf.rev);
            }
        }
    }

    /// The autosave: as [`NotesView::flush`], but a title still being
    /// typed waits (every pause would be a rename), and so does a save
    /// while the last one is not answered (the next is made on it).
    fn autosave(&mut self, session: &PlayerSession) {
        let Some(d) = self.draft.as_ref().filter(|d| d.dirty.is_some()) else { return };
        if session.replica().notes().saving(&d.page.id) {
            return;
        }
        self.save(session, self.title_focus);
    }

    /// A new page in `folder`, open with its title to type.
    fn new_page(&mut self, session: &PlayerSession, me: &Me, folder: &str, lang: &Language) {
        self.flush(session);
        let mut p = NotePage::new(lang.tr("Untitled"), if me.gm { None } else { Some(me.key.clone()) });
        p.folder = folder.to_owned();
        session.edit_notes(|n| n.put(p.clone()));
        let p = session.replica().notes().shown().get(&p.id).cloned().unwrap_or(p);
        self.folded.remove(folder);
        self.open = Some(p.id);
        self.draft = Some(Draft::of(&p, None, Some(p.clone()), &pages(session)));
        self.focus_title = true;
    }

    /// The confirms of a delete from the tree: a page, or a folder with
    /// what it holds.
    fn delete_dialogs(&mut self, ctx: &egui::Context, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language) {
        if let Some(id) = self.confirm_delete {
            let Some(page) = pages.iter().find(|p| p.id == id) else {
                self.confirm_delete = None;
                return;
            };
            let (mut yes, mut no) = (false, false);
            dialog::modal(ctx, "notes_delete", 400.0, |ui| {
                dialog::heading(ui, &lang.tr_fmt("Delete \"{0}\"?", &[&page.title]));
                ui.label(lang.tr("Everyone who sees it loses it. Its pictures stay in the campaign."));
                dialog::buttons(ui, |ui| {
                    yes = dialog::button(ui, &lang.tr("Delete"), false).clicked();
                    no = dialog::button(ui, &lang.tr("Keep"), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if yes {
                session.edit_notes(|n| n.delete(id));
                if self.open == Some(id) {
                    self.draft = None;
                    self.open = None;
                }
            }
            if yes || no {
                self.confirm_delete = None;
            }
        }
        if let Some(path) = self.confirm_folder.clone() {
            let inside: Vec<&NotePage> = pages.iter().filter(|p| notes::in_folder(&p.folder, &path)).collect();
            let gone = inside.iter().filter(|p| p.writable_by(me.reader())).count();
            let stay = inside.len() - gone;
            let (mut yes, mut no) = (false, false);
            dialog::modal(ctx, "notes_delete_folder", 420.0, |ui| {
                dialog::heading(ui, &lang.tr_fmt("Delete the folder \"{0}\"?", &[&notes::folder_name(&path)]));
                ui.label(if gone == 0 {
                    lang.tr("No page goes with it.")
                } else {
                    widgets::count(lang, gone as i64, "{0} page in it goes too. Everyone who sees it loses it.", "{0} pages in it go too. Everyone who sees them loses them.")
                });
                if stay > 0 {
                    ui.label(widgets::count(lang, stay as i64, "{0} player's page stays: it moves up a folder.", "{0} players' pages stay: they move up a folder."));
                }
                dialog::buttons(ui, |ui| {
                    yes = dialog::button(ui, &lang.tr("Delete"), false).clicked();
                    no = dialog::button(ui, &lang.tr("Keep"), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if yes {
                session.edit_notes(|n| n.delete_folder(path.clone()));
                let open_gone = self.open.and_then(|id| inside.iter().find(|p| p.id == id)).is_some_and(|p| p.writable_by(me.reader()));
                if open_gone {
                    self.draft = None;
                    self.open = None;
                }
            }
            if yes || no {
                self.confirm_folder = None;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tree(&mut self, ui: &mut egui::Ui, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language, ws: &WsPalette, now: f64) {
        let folders = folders(session);
        let mut todo: Option<TreeDo> = None;
        // (No margin at the left: it starts on the page's edge.)
        egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 10, top: 4, bottom: 4 }).show(ui, |ui| {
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
                    // The one visible way in (R46): in the folder of the
                    // page shown. Right-click a folder for one there.
                    if widgets::button(ui, Some(icons::PLUS), &lang.tr("New page"), Look::Ghost, 24.0).on_hover_text(lang.tr("In the folder of the page shown; right-click a folder for one there")).clicked() {
                        let folder = self.open.and_then(|id| pages.iter().find(|x| x.id == id)).map(|x| x.folder.clone()).unwrap_or_default();
                        todo = Some(TreeDo::NewPage(folder));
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
            if self.tag.as_ref().is_some_and(|t| !all_tags.contains_key(t)) {
                self.tag = None;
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
            let tag = self.tag.clone();
            let filtering = !needle.is_empty() || tag.is_some();
            let hit = |p: &NotePage| tag.as_ref().is_none_or(|t| notes::tags(&p.body).contains(t)) && (needle.is_empty() || p.title.to_lowercase().contains(&needle) || p.body.to_lowercase().contains(&needle) || p.folder.to_lowercase().contains(&needle));
            // While searching: the folders that hold a match, open.
            let mut hit_folders: BTreeSet<String> = BTreeSet::new();
            let mut any_hit = false;
            if filtering {
                for p in pages.iter().filter(|p| hit(p)) {
                    any_hit = true;
                    let mut f = p.folder.as_str();
                    while !f.is_empty() {
                        hit_folders.insert(f.to_owned());
                        f = notes::parent_folder(f);
                    }
                }
            }
            let by_id: BTreeMap<PageId, &NotePage> = pages.iter().map(|p| (p.id, p)).collect();
            let can_folder = |path: &str| me.gm || (folders.iter().filter(|f| notes::in_folder(&f.path, path)).all(|f| f.owner.as_deref() == Some(me.key.as_str())) && pages.iter().filter(|p| notes::in_folder(&p.folder, path)).all(|p| p.owner.as_deref() == Some(me.key.as_str())));
            let can_page = |p: &NotePage| me.gm || p.writable_by(me.reader());
            egui::ScrollArea::vertical().id_salt("notes_tree").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if pages.is_empty() && folders.is_empty() {
                    ui.label(RichText::new(lang.tr("No pages yet: New page starts one.")).size(11.5).color(ws.muted));
                } else if filtering && !any_hit {
                    ui.label(RichText::new(lang.tr("No page matches.")).size(11.5).color(ws.muted));
                }
                // The rows drawn: (item, its parent folder, depth, rect).
                let mut drawn: Vec<(notes::NoteItem, String, usize, egui::Rect)> = Vec::new();
                let mut skip: Option<usize> = None;
                let w = ui.available_width();
                for row in notes::tree(pages, &folders) {
                    if let Some(d) = skip {
                        if row.depth > d {
                            continue;
                        }
                        skip = None;
                    }
                    let depth = row.depth as f32 * 14.0;
                    match &row.item {
                        notes::NoteItem::Folder(path) => {
                            if filtering && !hit_folders.contains(path) {
                                skip = Some(row.depth);
                                continue;
                            }
                            let folded = !filtering && self.folded.contains(path);
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::click_and_drag());
                            let lifted = self.drag.as_ref() == Some(&row.item);
                            if resp.hovered() || lifted {
                                ui.painter().rect_filled(rect, CornerRadius::same(4), ws.hover);
                            }
                            let tone = if lifted { ws.muted } else { ws.text };
                            let glyph = if folded { icons::CARET_RIGHT } else { icons::CARET_DOWN };
                            ui.painter().text(egui::pos2(rect.left() + 4.0 + depth, rect.center().y), egui::Align2::LEFT_CENTER, glyph, egui::FontId::proportional(11.0), ws.muted);
                            let x = rect.left() + 18.0 + depth;
                            ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, if folded { icons::FOLDER } else { icons::FOLDER_OPEN }, egui::FontId::proportional(12.5), ws.muted);
                            if self.renaming.as_ref().is_some_and(|r| r.0 == row.item) {
                                if let Some(t) = self.rename_field(ui, egui::Rect::from_min_max(egui::pos2(x + 16.0, rect.top() + 1.0), egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0))) {
                                    todo = Some(t);
                                }
                            } else {
                                let g = ui.painter().layout_no_wrap(notes::folder_name(path).to_owned(), egui::FontId::proportional(12.5), tone);
                                ui.painter().with_clip_rect(rect.shrink(2.0)).galley(egui::pos2(x + 18.0, rect.center().y - g.size().y / 2.0), g, tone);
                            }
                            let may = can_folder(path);
                            if resp.clicked() {
                                if folded {
                                    self.folded.remove(path);
                                } else {
                                    self.folded.insert(path.clone());
                                }
                            }
                            if !filtering && may && resp.drag_started() {
                                self.drag = Some(row.item.clone());
                            }
                            resp.on_hover_text(path.as_str()).context_menu(|ui| {
                                if ui.button(lang.tr("New page here")).clicked() {
                                    todo = Some(TreeDo::NewPage(path.clone()));
                                    ui.close();
                                }
                                if ui.button(lang.tr("New folder here")).clicked() {
                                    todo = Some(TreeDo::NewFolder(path.clone()));
                                    ui.close();
                                }
                                if may {
                                    ui.separator();
                                    if ui.button(lang.tr("Rename")).clicked() {
                                        todo = Some(TreeDo::Rename(row.item.clone()));
                                        ui.close();
                                    }
                                    if ui.button(lang.tr("Delete folder…")).clicked() {
                                        todo = Some(TreeDo::Delete(row.item.clone()));
                                        ui.close();
                                    }
                                }
                            });
                            drawn.push((row.item.clone(), notes::parent_folder(path).to_owned(), row.depth, rect));
                            if folded {
                                skip = Some(row.depth);
                            }
                        }
                        notes::NoteItem::Page(id) => {
                            let Some(p) = by_id.get(id).copied() else { continue };
                            if filtering && !hit(p) {
                                continue;
                            }
                            let on = self.open == Some(p.id);
                            let lifted = self.drag.as_ref() == Some(&row.item);
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::click_and_drag());
                            if on || resp.hovered() || lifted {
                                ui.painter().rect_filled(rect, CornerRadius::same(4), if on && !lifted { ws.selection } else { ws.hover });
                            }
                            let x = rect.left() + 8.0 + depth;
                            let tone = if lifted { ws.muted } else if on { ws.accent } else { ws.text };
                            let glyph = if p.owner.is_some() && me.gm { icons::USER } else { icons::FILE_TEXT };
                            ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, glyph, egui::FontId::proportional(12.0), if on { ws.accent } else { ws.muted });
                            // Shared pages: an amber dot on the right (R45).
                            if p.share != NoteShare::Private {
                                ui.painter().circle_filled(egui::pos2(rect.right() - 9.0, rect.center().y), 3.5, ws.warning);
                            }
                            if self.renaming.as_ref().is_some_and(|r| r.0 == row.item) {
                                if let Some(t) = self.rename_field(ui, egui::Rect::from_min_max(egui::pos2(x + 16.0, rect.top() + 1.0), egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0))) {
                                    todo = Some(t);
                                }
                            } else {
                                let g = ui.painter().layout_no_wrap(p.title.clone(), egui::FontId::proportional(12.5), tone);
                                let mut clip = rect.shrink(2.0);
                                if p.share != NoteShare::Private {
                                    clip.max.x -= 14.0;
                                }
                                ui.painter().with_clip_rect(clip).galley(egui::pos2(x + 18.0, rect.center().y - g.size().y / 2.0), g, tone);
                            }
                            let may = can_page(p);
                            let writes = p.writable_by(me.reader());
                            if !filtering && may && resp.drag_started() {
                                self.drag = Some(row.item.clone());
                            }
                            // (Cut titles show whole on hover, R30.)
                            let tip = if p.share != NoteShare::Private { format!("{} ({})", p.path(), lang.tr("players read it")) } else { p.path() };
                            let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.clicked() && !on {
                                todo = Some(TreeDo::Open(p.id));
                            }
                            if writes {
                                resp.context_menu(|ui| {
                                    if ui.button(lang.tr("Rename")).clicked() {
                                        todo = Some(TreeDo::Rename(row.item.clone()));
                                        ui.close();
                                    }
                                    if ui.button(lang.tr("Delete page…")).clicked() {
                                        todo = Some(TreeDo::Delete(row.item.clone()));
                                        ui.close();
                                    }
                                });
                            }
                            drawn.push((row.item.clone(), p.folder.clone(), row.depth, rect));
                        }
                    }
                }
                // The pages the AI deleted: listed to bring back (the GM's).
                let deleted = if me.gm { ai_deleted(session).len() } else { 0 };
                if deleted > 0 {
                    ui.add_space(6.0);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), ws.hover);
                    }
                    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, format!("{} {}", icons::TRASH, lang.tr_fmt("Deleted by the AI ({0})", &[&deleted])), egui::FontId::proportional(12.5), ws.muted);
                    if resp.on_hover_text(lang.tr("Pages the AI assistant deleted: bring them back")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.ai_deleted = true;
                    }
                }
                // The space below: the top level (right-click, a drop).
                let (below, resp) = ui.allocate_exact_size(egui::vec2(w, ui.available_height().max(40.0)), egui::Sense::click());
                resp.context_menu(|ui| {
                    if ui.button(lang.tr("New page")).clicked() {
                        todo = Some(TreeDo::NewPage(String::new()));
                        ui.close();
                    }
                    if ui.button(lang.tr("New folder")).clicked() {
                        todo = Some(TreeDo::NewFolder(String::new()));
                        ui.close();
                    }
                });
                if let Some(t) = self.drag_and_drop(ui, &drawn, below, pages, ws, now) {
                    todo = Some(t);
                }
            });
        });
        if let Some(t) = todo {
            self.tree_do(t, session, me, pages, lang, now);
        }
    }

    /// The inline name field of a row being renamed: Enter or a click
    /// elsewhere takes it, Esc leaves it as it was.
    fn rename_field(&mut self, ui: &mut egui::Ui, rect: egui::Rect) -> Option<TreeDo> {
        let (item, text) = self.renaming.as_mut()?;
        let id = egui::Id::new("notes_rename");
        let r = ui.put(rect, egui::TextEdit::singleline(text).id(id).font(egui::FontId::proportional(12.5)).margin(egui::Margin::symmetric(4, 1)));
        if self.rename_focus {
            r.request_focus();
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
                st.store(ui.ctx(), id);
            }
            self.rename_focus = false;
            return None;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.renaming = None;
            return None;
        }
        if r.lost_focus() {
            let t = TreeDo::Commit(item.clone(), text.clone());
            self.renaming = None;
            return Some(t);
        }
        None
    }

    /// A drag in the tree: the row lifted, a chip at the pointer, a line
    /// where it lands (or the folder it goes into, lit); the move on
    /// release.
    fn drag_and_drop(&mut self, ui: &mut egui::Ui, drawn: &[(notes::NoteItem, String, usize, egui::Rect)], below: egui::Rect, pages: &[NotePage], ws: &WsPalette, now: f64) -> Option<TreeDo> {
        let item = self.drag.clone()?;
        let (pos, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let inside = |path: &str| matches!(&item, notes::NoteItem::Folder(f) if notes::in_folder(path, f));
        // Where it would land: (folder, before, what to paint).
        let mut target: Option<(String, Option<notes::NoteItem>, Mark)> = None;
        if let Some(pos) = pos {
            if let Some(k) = drawn.iter().position(|d| d.3.y_range().contains(pos.y) && d.3.x_range().contains(pos.x)) {
                let (it, parent, depth, rect) = &drawn[k];
                let x = rect.left() + 8.0 + *depth as f32 * 14.0;
                // (After a row: before the next of its folder, the dragged one
                // skipped: it is not there once it moves.)
                let next = || drawn[k + 1..].iter().take_while(|d| d.2 >= *depth).filter(|d| d.0 != item).find(|d| d.2 == *depth).map(|d| d.0.clone());
                let t = match it {
                    notes::NoteItem::Folder(path) if pos.y > rect.top() + rect.height() * 0.3 => (path.clone(), None, Mark::Into(*rect)),
                    _ if pos.y < rect.center().y || matches!(it, notes::NoteItem::Folder(_)) => (parent.clone(), Some(it.clone()), Mark::Line(x, rect.top())),
                    _ => (parent.clone(), next(), Mark::Line(x, rect.bottom())),
                };
                let on_self = *it == item || matches!(it, notes::NoteItem::Folder(f) if inside(f)) || inside(parent);
                if !on_self && !inside(&t.0) {
                    target = Some(t);
                }
            } else if below.contains(pos) {
                // Below the rows: last at the top level.
                let y = drawn.last().map_or(below.top(), |d| d.3.bottom());
                target = Some((String::new(), None, Mark::Line(below.left() + 8.0, y)));
            }
            // Near the edges: the list scrolls.
            let clip = ui.clip_rect();
            if pos.y < clip.top() + 24.0 {
                ui.scroll_with_delta(egui::vec2(0.0, 6.0));
            } else if pos.y > clip.bottom() - 24.0 {
                ui.scroll_with_delta(egui::vec2(0.0, -6.0));
            }
            // A folded folder held over opens.
            if let Some((f, None, Mark::Into(_))) = &target {
                match &self.drag_over {
                    Some((g, t)) if g == f => {
                        if now - t > 0.6 && self.folded.remove(f) {
                            self.drag_over = None;
                        }
                    }
                    _ => self.drag_over = Some((f.clone(), now)),
                }
            } else {
                self.drag_over = None;
            }
            let label = match &item {
                notes::NoteItem::Page(id) => pages.iter().find(|p| p.id == *id).map(|p| p.title.clone()).unwrap_or_default(),
                notes::NoteItem::Folder(f) => notes::folder_name(f).to_owned(),
            };
            crate::workspace::table::drag_chip(ui.ctx(), ws, pos, &label, None);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            ui.ctx().request_repaint();
        }
        let painter = ui.painter();
        match target.as_ref().map(|t| &t.2) {
            Some(Mark::Line(x, y)) => {
                let right = drawn.first().map_or(below.right(), |d| d.3.right()) - 4.0;
                painter.line_segment([egui::pos2(*x + 4.0, *y), egui::pos2(right, *y)], Stroke::new(2.0_f32, ws.accent));
                painter.circle_stroke(egui::pos2(*x + 1.0, *y), 3.0, Stroke::new(1.5_f32, ws.accent));
            }
            Some(Mark::Into(r)) => {
                painter.rect(*r, CornerRadius::same(4), ws.accent.gamma_multiply(0.14), Stroke::new(1.5_f32, ws.accent), egui::StrokeKind::Inside);
            }
            None => {}
        }
        if down {
            return None;
        }
        self.drag = None;
        self.drag_over = None;
        let (folder, before, _) = target?;
        Some(TreeDo::Move(item, folder, before))
    }

    /// What a click, a menu or a drop in the tree asked for, done after the
    /// tree is drawn.
    fn tree_do(&mut self, t: TreeDo, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language, now: f64) {
        match t {
            TreeDo::Open(id) => {
                self.flush(session);
                self.show(id);
            }
            TreeDo::NewPage(folder) => self.new_page(session, me, &folder, lang),
            TreeDo::NewFolder(parent) => {
                let base = lang.tr("New folder");
                let taken = |p: &str| folders(session).iter().any(|f| f.path.eq_ignore_ascii_case(p));
                let mut path = join(&parent, &base);
                let mut n = 2;
                while taken(&path) {
                    path = join(&parent, &format!("{base} {n}"));
                    n += 1;
                }
                session.edit_notes(|n| n.new_folder(path.clone()));
                self.folded.remove(&parent);
                self.renaming = Some((notes::NoteItem::Folder(path.clone()), notes::folder_name(&path).to_owned()));
                self.rename_focus = true;
            }
            TreeDo::Rename(item) => {
                let name = match &item {
                    notes::NoteItem::Page(id) => self.draft.as_ref().filter(|d| d.page.id == *id).map(|d| d.page.title.clone()).or_else(|| pages.iter().find(|p| p.id == *id).map(|p| p.title.clone())),
                    notes::NoteItem::Folder(f) => Some(notes::folder_name(f).to_owned()),
                };
                if let Some(name) = name {
                    self.renaming = Some((item, name));
                    self.rename_focus = true;
                }
            }
            TreeDo::Commit(item, name) => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return;
                }
                match item {
                    notes::NoteItem::Page(id) => {
                        if let Some(d) = self.draft.as_mut().filter(|d| d.page.id == id) {
                            if d.page.title != name {
                                d.page.title = name;
                                d.dirty = Some(now);
                                self.flush(session);
                            }
                        } else if let Some(p) = pages.iter().find(|p| p.id == id).filter(|p| p.title != name) {
                            let mut p = p.clone();
                            p.title = name;
                            session.edit_notes(|n| n.put(p));
                        }
                    }
                    notes::NoteItem::Folder(from) => {
                        let to = join(notes::parent_folder(&from), &name.replace('/', "-"));
                        if to != from {
                            session.edit_notes(|n| n.rename_folder(from.clone(), to.clone()));
                            self.refold(&from, &to);
                        }
                    }
                }
            }
            TreeDo::Delete(notes::NoteItem::Page(id)) => self.confirm_delete = Some(id),
            TreeDo::Delete(notes::NoteItem::Folder(f)) => self.confirm_folder = Some(f),
            TreeDo::Move(item, folder, before) => {
                self.flush(session);
                if let notes::NoteItem::Folder(f) = &item {
                    let to = join(&folder, notes::folder_name(f));
                    self.refold(f, &to);
                }
                self.folded.remove(&folder);
                session.edit_notes(|n| n.move_item(item, folder, before));
            }
        }
    }

    /// The folded folders after `from` became `to`.
    fn refold(&mut self, from: &str, to: &str) {
        let moved: Vec<String> = self.folded.iter().filter(|f| notes::in_folder(f, from)).cloned().collect();
        for f in moved {
            self.folded.remove(&f);
            self.folded.insert(format!("{to}{}", &f[from.len()..]));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, ui: &mut egui::Ui, session: &PlayerSession, me: &Me, pages: &[NotePage], lang: &Language, ws: &WsPalette, now: f64) -> Option<NotesAction> {
        let Some(id) = self.open else {
            self.title_focus = false;
            widgets::empty_state(ui, icons::NOTEBOOK, &lang.tr("Notes"), &lang.tr("Pages for the campaign: people, places, runs. Link them with [[Page]]."));
            return None;
        };
        let page = self.draft.as_ref().filter(|d| d.page.id == id).map(|d| d.page.clone()).or_else(|| pages.iter().find(|p| p.id == id).cloned())?;
        let writable = page.writable_by(me.reader()) || (page.rev == 0 && self.draft.is_some());
        let editing = self.draft.as_ref().is_some_and(|d| d.page.id == id);
        let mut action = None;
        self.title_focus = false;
        // Header: title (a field while editing), the save state, Edit.
        ui.horizontal(|ui| {
            if let Some(d) = self.draft.as_mut().filter(|_| editing) {
                let r = ui.add(egui::TextEdit::singleline(&mut d.page.title).font(widgets::bold(18.0)).margin(FIELD_PAD).desired_width((ui.available_width() - 228.0).max(160.0)).id(egui::Id::new("notes_title")));
                if self.focus_title {
                    r.request_focus();
                    // (All of "Untitled" selected: typing replaces it.)
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(d.page.title.chars().count()))));
                        st.store(ui.ctx(), r.id);
                    }
                    self.focus_title = false;
                }
                self.title_focus = r.has_focus();
                // (Saved when it is left: each pause is no rename.)
                if r.changed() || r.lost_focus() {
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
                    if editing {
                        if widgets::button(ui, Some(icons::CHECK), &lang.tr("Done"), Look::Primary, 26.0).on_hover_text("Esc").clicked() {
                            self.title_focus = false;
                            self.flush(session);
                            self.draft = None;
                            self.suggest = None;
                        }
                    } else if widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr("Edit"), Look::Secondary, 26.0).clicked() {
                        // (The keyboard to the text, at its end.)
                        self.focus_body = Some(page.body.len());
                        let r = session.replica();
                        let n = r.notes();
                        let shown = n.shown().get(&page.id).cloned().unwrap_or_else(|| page.clone());
                        let sent = n.saving(&page.id).then(|| shown.clone());
                        self.draft = Some(Draft::of(&shown, n.confirmed(&page.id).cloned(), sent, pages));
                    }
                }
                save_chip(ui, session, &page, self.draft.as_ref().and_then(|d| d.dirty).is_some(), lang, ws);
            });
        });
        // (Done in the header ends the editing this frame.)
        let editing = editing && self.draft.is_some();
        // The second row, the same read and edited (R16): formatting, the
        // GM secret, who reads it.
        self.toolbar(ui, session, me, &page, writable, editing, lang, ws, now);
        if let Some(b) = self.confirm_undo.and_then(|_| session.replica().notes().ai_change(&page.id).cloned()).filter(|b| self.confirm_undo == Some(b.page)) {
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
        ui.add_space(4.0);
        if editing && self.draft.is_some() {
            // Esc: the suggestions close first; then read again (saved).
            if self.suggest.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.suggest_off = self.suggest.take().map(|s| s.start);
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.flush(session);
                self.draft = None;
                self.suggest = None;
                return None;
            }
            self.editor(ui, pages, lang, ws, now);
        } else {
            self.suggest = None;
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

    /// The page's second row, under the title, read and edited alike
    /// (R16): the formatting buttons (working while editing), the GM
    /// secret and the one chip of who reads it (R45); for a page one only
    /// reads, whose it is and who reads it.
    #[allow(clippy::too_many_arguments)]
    fn toolbar(&mut self, ui: &mut egui::Ui, session: &PlayerSession, me: &Me, page: &NotePage, writable: bool, editing: bool, lang: &Language, ws: &WsPalette, now: f64) {
        let id = egui::Id::new("notes_body");
        let mut wrap: Option<(&str, &str)> = None;
        let mut secret = false;
        let mut picture: Option<bool> = None;
        // The AI assistant's change to it, still to undo (the GM's).
        let ai = if me.gm && !editing { session.replica().notes().ai_change(&page.id).cloned() } else { None };
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            if writable {
                ui.add_enabled_ui(editing, |ui| {
                    let off = lang.tr("Edit the page to format it");
                    if widgets::icon_button(ui, icons::TEXT_B, 26.0).on_hover_text(lang.tr("Bold")).on_disabled_hover_text(&off).clicked() {
                        wrap = Some(("**", "**"));
                    }
                    if widgets::icon_button(ui, icons::TEXT_ITALIC, 26.0).on_hover_text(lang.tr("Italic")).on_disabled_hover_text(&off).clicked() {
                        wrap = Some(("*", "*"));
                    }
                    if widgets::icon_button(ui, icons::LINK, 26.0).on_hover_text(lang.tr("Link a page: [[Page]] (also [[npc:…]], [[item:…]], [[rule:…]], [[board:…]])")).on_disabled_hover_text(&off).clicked() {
                        wrap = Some(("[[", "]]"));
                    }
                    let pic = widgets::icon_button(ui, icons::IMAGE, 26.0).on_hover_text(lang.tr("A picture (or drop one here)")).on_disabled_hover_text(&off);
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
                    if me.gm && page.owner.is_none() {
                        ui.add_space(6.0);
                        if widgets::button(ui, Some(icons::EYE_SLASH), &lang.tr("GM secret"), Look::Secondary, 26.0).on_hover_text(lang.tr("Only you see it; players get the page without it")).on_disabled_hover_text(&off).clicked() {
                            secret = true;
                        }
                    }
                });
                ui.add_space(10.0);
                // The one chip of who reads it (R45): the owner sets it.
                let current = widgets::Share::from(&page.share);
                let players = me.share_players();
                let tips = if me.gm {
                    [lang.tr("Only you read it"), lang.tr("Every player reads it. Secret blocks stay hidden."), lang.tr("The players you tick read it. Secret blocks stay hidden.")]
                } else {
                    [lang.tr("Only you and the GM read it"), lang.tr("Every player reads it"), lang.tr("The players you tick read it")]
                };
                let words = if me.gm { widgets::Words::Item } else { widgets::Words::Own };
                if let Some(new) = widgets::visibility_chip(ui, ("note_share", page.id), &current, words, &players, [&tips[0], &tips[1], &tips[2]], lang) {
                    if current.reveals(&new, &players) {
                        self.reveal = Some((page.id, new));
                    } else {
                        self.set_share(session, page, new.into());
                    }
                }
            } else {
                ui.spacing_mut().item_spacing.x = 10.0;
                if let Some(k) = page.owner.as_ref().filter(|k| **k != me.key) {
                    let whose = me.players.iter().find(|p| p.0 == *k).map_or_else(|| lang.tr("A player's page"), |p| lang.tr_fmt("{0}'s page (read only)", &[&p.1]));
                    ui.label(RichText::new(whose).size(11.5).color(ws.warning));
                }
                let (glyph, t) = widgets::share::chip_text(ui, lang, &widgets::Share::from(&page.share), widgets::Words::Own, &me.players, 200.0);
                let t = if page.share == NoteShare::Private { lang.tr("Its owner and the GM") } else { t };
                ui.label(RichText::new(format!("{glyph} {t}")).size(11.5).color(ws.muted));
            }
            // What the AI assistant changed, and the way back (the GM's;
            // the one place for it).
            if let Some(b) = &ai {
                ui.add_space(12.0);
                let t = if b.before.is_some() { lang.tr_fmt("Changed by the AI assistant ({0})", &[&b.label]) } else { lang.tr_fmt("Made by the AI assistant ({0})", &[&b.label]) };
                ui.label(RichText::new(format!("{} {t}", icons::ROBOT)).size(11.5).color(ws.accent));
                if widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Undo the AI's change…"), Look::Ghost, 22.0).clicked() {
                    self.confirm_undo = Some(page.id);
                }
            }
        });
        let Some(d) = self.draft.as_mut().filter(|d| editing && d.page.id == page.id) else { return };
        let cursor = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        let sel = cursor.map(|r| {
            let (a, b) = (r.primary.index.min(r.secondary.index), r.primary.index.max(r.secondary.index));
            (byte_at(&d.page.body, a), byte_at(&d.page.body, b))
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

    /// The source editor: the Markdown coloured as it is typed, and the
    /// pages to link offered after `[[`.
    fn editor(&mut self, ui: &mut egui::Ui, pages: &[NotePage], lang: &Language, ws: &WsPalette, now: f64) {
        let id = egui::Id::new("notes_body");
        // The suggestions' keys, before the text sees them (their state is
        // the last frame's).
        let mut pick = None;
        if let Some(s) = self.suggest.as_mut() {
            let n = s.items.len().max(1);
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    s.choice = (s.choice + 1) % n;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    s.choice = (s.choice + n - 1) % n;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                    pick = Some(s.choice);
                }
            });
        }
        if let Some(k) = pick {
            self.complete(k, now);
        }
        let Some(d) = self.draft.as_mut() else { return };
        // (A click on the toolbar or a suggestion took the keyboard this
        // frame: it goes back to the text on the next.)
        if let Some(at) = self.focus_body.take() {
            if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
                self.focus_body = Some(at);
            } else {
                set_cursor(ui.ctx(), id, &d.page.body, at);
            }
        }
        let hl = &mut self.hl;
        let gm_page = d.page.owner.is_none();
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let text = buf.as_str();
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                text.hash(&mut h);
                (gm_page, ws.accent, ws.text, ws.muted, ws.warning, ws.well).hash(&mut h);
                h.finish()
            };
            if hl.as_ref().is_none_or(|c| c.0 != key) {
                *hl = Some((key, highlight(text, gm_page, ws)));
            }
            let mut job = hl.as_ref().map(|c| c.1.clone()).unwrap_or_default();
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let out = egui::ScrollArea::vertical()
            .id_salt("notes_edit")
            .auto_shrink([false, false])
            .show(ui, |ui| egui::TextEdit::multiline(&mut d.page.body).id(id).margin(FIELD_PAD).lock_focus(true).layouter(&mut layouter).desired_width(f32::INFINITY).desired_rows(24).hint_text(lang.tr("Write here. # heading, - list, **bold**, [[Page]] links, #tags")).show(ui))
            .inner;
        if out.response.changed() {
            d.dirty = Some(now);
        }
        // `[[` before the cursor, not closed: the pages to link.
        let cursor = out.cursor_range.filter(|_| out.response.has_focus()).map(|r| r.primary);
        let prev = self.suggest.take();
        // A press on the popup takes the keyboard from the text: the popup
        // stays for its click (which gives the keyboard back).
        let pressing = ui.input(|i| (i.pointer.any_down() || i.pointer.any_released()) && i.pointer.interact_pos().is_some_and(|p| prev.as_ref().is_some_and(|s| s.rect.contains(p))));
        if pressing && cursor.is_none() {
            self.suggest = prev;
        } else {
        self.suggest = cursor.and_then(|c| {
            let at = byte_at(&d.page.body, c.index);
            let mut s = suggest_at(&d.page.body, at, pages, d.page.id)?;
            s.at = out.galley_pos + out.galley.pos_from_cursor(c).left_bottom().to_vec2();
            if let Some(p) = prev.as_ref().filter(|p| p.start == s.start) {
                s.rect = p.rect;
                if p.query == s.query {
                    s.choice = p.choice.min(s.items.len() - 1);
                }
            }
            Some(s)
        });
        }
        // (Closed with Esc: stays closed until the cursor leaves that `[[`.)
        match (&self.suggest, self.suggest_off) {
            (Some(s), Some(off)) if s.start == off => self.suggest = None,
            (None, Some(_)) if cursor.is_none() => {}
            (s, Some(_)) if s.as_ref().is_none_or(|s| Some(s.start) != self.suggest_off) => self.suggest_off = None,
            _ => {}
        }
        let Some(s) = &self.suggest else { return };
        let mut clicked = None;
        let shown = egui::Area::new(egui::Id::new("notes_suggest")).order(egui::Order::Foreground).fixed_pos(s.at + egui::vec2(0.0, 2.0)).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.control)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(4)).shadow(ui.visuals().popup_shadow).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (k, (title, folder, _)) in s.items.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(280.0, 24.0), egui::Sense::click());
                    if k == s.choice || resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), if k == s.choice { ws.selection } else { ws.hover });
                    }
                    let tone = if k == s.choice { ws.accent } else { ws.text };
                    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, icons::FILE_TEXT, egui::FontId::proportional(12.0), ws.muted);
                    let f = ui.painter().layout_no_wrap(folder.clone(), egui::FontId::proportional(11.0), ws.muted);
                    let fw = f.size().x.min(110.0);
                    ui.painter().with_clip_rect(egui::Rect::from_min_max(egui::pos2(rect.right() - 8.0 - fw, rect.top()), rect.max)).galley(egui::pos2(rect.right() - 8.0 - fw, rect.center().y - f.size().y / 2.0), f, ws.muted);
                    let g = ui.painter().layout_no_wrap(title.clone(), egui::FontId::proportional(12.5), tone);
                    ui.painter().with_clip_rect(egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 14.0 - fw, rect.bottom()))).galley(egui::pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0), g, tone);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        clicked = Some(k);
                    }
                }
            });
        });
        if let Some(s) = self.suggest.as_mut() {
            s.rect = shown.response.rect;
        }
        if let Some(k) = clicked {
            self.complete(k, now);
        }
    }

    /// The suggestion `k` taken: `Title]]` after the `[[`, the cursor
    /// after it.
    fn complete(&mut self, k: usize, now: f64) {
        let Some(s) = self.suggest.take() else { return };
        let Some(d) = self.draft.as_mut() else { return };
        let Some((_, _, insert)) = s.items.get(k) else { return };
        let end = s.end.min(d.page.body.len());
        if s.start > end || !d.page.body.is_char_boundary(s.start) || !d.page.body.is_char_boundary(end) {
            return;
        }
        let closed = d.page.body[end..].starts_with("]]");
        let text = if closed { insert.clone() } else { format!("{insert}]]") };
        d.page.body.replace_range(s.start..end, &text);
        d.dirty = Some(now);
        self.focus_body = Some(s.start + text.len() + if closed { 2 } else { 0 });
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
        // (The page as kept, not the draft's text: that is saved as typed.)
        let stored = session.replica().notes().shown().get(&page.id).cloned();
        let mut p = stored.unwrap_or_else(|| page.clone());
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
}

/// Something asked of the tree (a click, its menus, a drop), done once
/// it is drawn: nothing changes under the rows mid-frame.
enum TreeDo {
    Open(PageId),
    /// A new page in this folder.
    NewPage(String),
    /// A new folder in this one, its name to type.
    NewFolder(String),
    Rename(notes::NoteItem),
    /// A row's new name, typed.
    Commit(notes::NoteItem, String),
    Delete(notes::NoteItem),
    /// Into this folder, before that item (or last).
    Move(notes::NoteItem, String, Option<notes::NoteItem>),
}

/// Where a drop lands, as painted: a line between rows (from x, at y),
/// or a folder lit.
enum Mark {
    Line(f32, f32),
    Into(egui::Rect),
}

/// The pages offered after `[[`.
struct Suggest {
    /// Where the typed name starts (after `[[`) and the cursor (bytes).
    start: usize,
    end: usize,
    query: String,
    /// Title, folder, what goes in the link.
    items: Vec<(String, String, String)>,
    choice: usize,
    /// Under the cursor, on the screen, and the popup's place.
    at: egui::Pos2,
    rect: egui::Rect,
}

/// The folders this member sees (kept when empty).
fn folders(session: &PlayerSession) -> Vec<notes::NoteFolder> {
    session.replica().notes().folders().to_vec()
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// The suggestions at byte `at` of `body`: after a `[[` on the line, not
/// closed, the pages whose title holds what was typed (best first: the
/// start of the title, of a word, anywhere, the letters in order), at
/// most eight. `me`: the page written (not offered).
fn suggest_at(body: &str, at: usize, pages: &[NotePage], me: PageId) -> Option<Suggest> {
    let at = at.min(body.len());
    let line = body[..at].rfind('\n').map_or(0, |i| i + 1);
    let before = &body[line..at];
    let open = before.rfind("[[")?;
    let q = &before[open + 2..];
    if q.contains("]]") || q.contains('|') || q.contains(':') || q.contains('[') || q.len() > 80 {
        return None;
    }
    let ql = q.trim().to_lowercase();
    let in_order = |hay: &str| {
        let mut it = hay.chars();
        ql.chars().filter(|c| !c.is_whitespace()).all(|c| it.any(|h| h == c))
    };
    let mut v: Vec<(u8, usize, String, &NotePage)> = pages
        .iter()
        .filter(|p| p.id != me)
        .filter_map(|p| {
            let hay = if ql.contains('/') { p.path().to_lowercase() } else { p.title.to_lowercase() };
            let score = if ql.is_empty() || hay.starts_with(&ql) {
                0
            } else if hay.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&ql)) {
                1
            } else if hay.contains(&ql) {
                2
            } else if in_order(&hay) {
                3
            } else {
                return None;
            };
            Some((score, hay.len(), hay, p))
        })
        .collect();
    v.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    let items: Vec<(String, String, String)> = v
        .into_iter()
        .take(8)
        .map(|(_, _, _, p)| {
            // A title two pages share: the path, so the link finds this one.
            let twice = pages.iter().filter(|x| x.title.eq_ignore_ascii_case(&p.title)).count() > 1;
            (p.title.clone(), p.folder.clone(), if twice { p.path() } else { p.title.clone() })
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    Some(Suggest { start: line + open + 2, end: at, query: q.to_owned(), items, choice: 0, at: egui::Pos2::ZERO, rect: egui::Rect::NOTHING })
}

/// A Markdown text of a character's own (no links, no secrets), styled as
/// it is typed; `height` high, longer text scrolls inside.
pub fn markdown_area(ui: &mut egui::Ui, id: impl std::hash::Hash, text: &mut String, hint: &str, height: f32) -> egui::Response {
    let ws = crate::theme::ws(ui);
    let id = egui::Id::new(id);
    let on = ui.memory(|m| m.has_focus(id));
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = highlight(buf.as_str(), false, &ws);
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    egui::Frame::new()
        .fill(ws.well)
        .stroke(egui::Stroke::new(1.0_f32, if on { ws.primary } else { ws.control }))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            let inside = (height - 26.0).max(40.0);
            egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, true]).min_scrolled_height(inside).max_height(inside).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(text).id(id).frame(false).margin(egui::Margin::ZERO).hint_text(hint).desired_width(f32::INFINITY).min_size(egui::vec2(0.0, inside)).layouter(&mut layouter))
            })
        })
        .inner
        .inner
}

/// The Markdown source, coloured as it reads: headings larger and bold
/// by level, **bold**, *italic*, `code` and fenced code in the monospace
/// font, links and embeds in the accent colour, #tags marked, secret
/// blocks tinted; the marks themselves (#, **, [[ ]], :::) muted. The
/// text is the source exactly (the cursor depends on it).
fn highlight(text: &str, gm_page: bool, ws: &WsPalette) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, LayoutSection, TextFormat};
    struct Out<'a> {
        job: &'a mut LayoutJob,
        at: usize,
        bg: Color32,
    }
    impl Out<'_> {
        fn push(&mut self, len: usize, mut f: TextFormat) {
            if len == 0 {
                return;
            }
            if f.background == Color32::TRANSPARENT {
                f.background = self.bg;
            }
            self.job.sections.push(LayoutSection { leading_space: 0.0, byte_range: self.at..self.at + len, format: f });
            self.at += len;
        }
    }
    let base = 13.5;
    let fmt = |size: f32, bold: bool, italics: bool, color: Color32| TextFormat { font_id: if bold { widgets::bold(size) } else { egui::FontId::proportional(size) }, color, italics, ..Default::default() };
    let mono = |color: Color32, bg: Color32| TextFormat { font_id: egui::FontId::monospace(12.5), color, background: bg, ..Default::default() };
    let mut job = LayoutJob { text: text.to_owned(), ..Default::default() };
    // (Only the GM's pages have secret blocks: ":::" is text elsewhere.)
    let secret = if gm_page { notes::gm_blocks(text) } else { Vec::new() };
    let tint = ws.warning.gamma_multiply(0.12);
    let mut code = false;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let bg = if secret.iter().any(|r| r.contains(&start)) { tint } else { Color32::TRANSPARENT };
        let mut out = Out { job: &mut job, at: start, bg };
        start += line.len();
        let t = line.trim_end_matches(['\n', '\r']);
        let trimmed = t.trim();
        if trimmed.starts_with("```") {
            code = !code;
            out.push(line.len(), mono(ws.muted, ws.well));
            continue;
        }
        if code {
            out.push(line.len(), mono(ws.text, ws.well));
            continue;
        }
        if bg != Color32::TRANSPARENT && (trimmed == notes::GM_CLOSE || trimmed.eq_ignore_ascii_case(notes::GM_OPEN) || trimmed.eq_ignore_ascii_case(":::gm")) {
            out.push(line.len(), fmt(base, true, false, ws.muted));
            continue;
        }
        // A heading's marks, a list's or a quote's.
        let hashes = t.bytes().take_while(|b| *b == b'#').count();
        let (size, bold) = if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            let size = match hashes {
                1 => 20.0,
                2 => 17.0,
                3 => 15.0,
                _ => 14.0,
            };
            out.push(hashes + 1, fmt(size, true, false, ws.muted));
            (size, true)
        } else {
            let indent = t.len() - t.trim_start().len();
            let rest = &t[indent..];
            if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("> ") {
                out.push(indent + 2, fmt(base, false, false, ws.muted));
            }
            (base, false)
        };
        // The rest of the line, inline.
        let mut i = out.at - (start - line.len());
        let mut plain = i;
        let (mut strong, mut em) = (false, false);
        let flush = |out: &mut Out, from: &mut usize, to: usize, strong: bool, em: bool| {
            out.push(to - *from, fmt(size, bold || strong, em, ws.text));
            *from = to;
        };
        while i < line.len() {
            let rest = &line[i..];
            if let Some(r) = rest.strip_prefix('`') {
                if let Some(j) = r.find('`').filter(|j| !r[..*j].contains('\n')) {
                    flush(&mut out, &mut plain, i, strong, em);
                    out.push(1, mono(ws.muted, ws.well));
                    out.push(j, mono(ws.text, ws.well));
                    out.push(1, mono(ws.muted, ws.well));
                    i += j + 2;
                    plain = i;
                    continue;
                }
            }
            if rest.starts_with("![") {
                if let Some(close) = rest.find("](").filter(|c| !rest[..*c].contains('\n')) {
                    if let Some(e) = rest[close + 2..].find(')').filter(|e| !rest[close + 2..close + 2 + e].contains('\n')) {
                        flush(&mut out, &mut plain, i, strong, em);
                        out.push(2, fmt(size, false, false, ws.muted));
                        out.push(close - 2, fmt(size, bold, false, ws.accent));
                        out.push(e + 3, fmt(size, false, false, ws.muted));
                        i += close + 3 + e;
                        plain = i;
                        continue;
                    }
                }
            }
            if let Some(r) = rest.strip_prefix("[[") {
                if let Some(e) = r.find("]]").filter(|e| !r[..*e].contains('\n') && !r[..*e].trim().is_empty()) {
                    flush(&mut out, &mut plain, i, strong, em);
                    out.push(2, fmt(size, bold, false, ws.muted));
                    match r[..e].find('|') {
                        Some(k) => {
                            out.push(k, fmt(size, bold || strong, em, ws.accent));
                            out.push(1, fmt(size, bold, false, ws.muted));
                            out.push(e - k - 1, fmt(size, bold || strong, em, ws.accent));
                        }
                        None => out.push(e, fmt(size, bold || strong, em, ws.accent)),
                    }
                    out.push(2, fmt(size, bold, false, ws.muted));
                    i += e + 4;
                    plain = i;
                    continue;
                }
            }
            if let Some(r) = rest.strip_prefix("**") {
                if strong || r.contains("**") {
                    flush(&mut out, &mut plain, i, strong, em);
                    out.push(2, fmt(size, bold, false, ws.muted));
                    strong = !strong;
                    i += 2;
                    plain = i;
                    continue;
                }
            }
            if let Some(r) = rest.strip_prefix('*') {
                if em || (!r.starts_with(' ') && r.contains('*')) {
                    flush(&mut out, &mut plain, i, strong, em);
                    out.push(1, fmt(size, bold, false, ws.muted));
                    em = !em;
                    i += 1;
                    plain = i;
                    continue;
                }
            }
            if let Some(r) = rest.strip_prefix('#') {
                let prev = line[..i].chars().next_back();
                let len: usize = r.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/')).map(char::len_utf8).sum();
                if !prev.is_some_and(|p| p.is_alphanumeric() || p == '#' || p == '&') && r[..len].chars().any(char::is_alphabetic) {
                    flush(&mut out, &mut plain, i, strong, em);
                    let mut f = fmt(size, bold || strong, em, ws.accent);
                    f.background = ws.accent.gamma_multiply(0.12);
                    out.push(len + 1, f);
                    i += len + 1;
                    plain = i;
                    continue;
                }
            }
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
        flush(&mut out, &mut plain, line.len(), strong, em);
    }
    job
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

/// The editor's cursor where it was in `old` once the text is `new` (text
/// merged in before it moves it on): kept before the same text after it,
/// else at the same place.
fn keep_cursor(ctx: &egui::Context, old: &str, new: &str) {
    let id = egui::Id::new("notes_body");
    let Some(mut st) = egui::TextEdit::load_state(ctx, id) else { return };
    let Some(r) = st.cursor.char_range() else { return };
    let map = |c: egui::text::CCursor| {
        let after = &old[byte_at(old, c.index)..];
        let at = if new.ends_with(after) { new.len() - after.len() } else { byte_at(new, c.index) };
        egui::text::CCursor::new(new[..at].chars().count())
    };
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(map(r.secondary), map(r.primary))));
    st.store(ctx, id);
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
                    // (Kept by id: shown by today's title.)
                    let gone = notes::link_id(&target).is_some() && found.is_none();
                    let shown = label.unwrap_or_else(|| match found {
                        Some(p) => p.title.clone(),
                        None if gone => "a deleted page".to_owned(),
                        None => target.clone(),
                    });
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
                            resp.on_hover_text(if gone { "The page is no longer there".to_owned() } else { format!("No page \"{target}\" yet") });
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
    // Where each tag is (as `notes::tags` reads them: a `#` that starts
    // a word, a letter in it), in this text's own bytes.
    let tags: Vec<(usize, String)> = s
        .char_indices()
        .filter(|(i, c)| *c == '#' && !s[..*i].chars().next_back().is_some_and(|p| p.is_alphanumeric() || p == '#' || p == '&'))
        .filter_map(|(i, _)| {
            let raw: String = s[i + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/')).collect();
            let raw = raw.trim_end_matches(['/', '-']);
            raw.chars().any(char::is_alphabetic).then(|| (i, raw.to_owned()))
        })
        .collect();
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
            *tag = Some(name.to_lowercase());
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
