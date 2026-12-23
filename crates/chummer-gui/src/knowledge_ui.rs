//! The knowledge base in the app: book links that show an item's entry,
//! the Knowledge window (search, read, edit with "show changes", import
//! from the user's PDFs) and its palette entries.
//!
//! There are two kinds of knowledge base: the user's own (on this
//! computer, editable: a GM's house rules) and those a campaign's GM sent
//! (read-only here). Both are searched; the own one is opened when it
//! exists, and made the first time something is written to it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use chummer_core::engine::Engine;
use chummer_core::knowledge::{self, import, Change, Edit, Entry, Hit, Kind, Store, View};
use chummer_core::lang::Language;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use eframe::egui::{self, RichText};

use crate::workspace::widgets::{self, Look, Share};
use crate::workspace::{dialog, icons};

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Sharing with campaigns
// ---------------------------------------------------------------------------

/// The campaigns (by key) the GM shares the own base with, and with whom
/// (every player, or the ones chosen), kept in `knowledge-sharing.json`
/// in the config folder. Sharing is the GM's choice per campaign; nothing
/// is sent before it.
fn sharing_path() -> Option<std::path::PathBuf> {
    chummer_core::paths::config_root().map(|d| d.join("knowledge-sharing.json"))
}

#[derive(Default)]
struct Sharing {
    loaded: bool,
    campaigns: std::collections::BTreeMap<String, Share>,
    /// Campaigns whose server copy is to be cleared.
    clear: Vec<String>,
}

/// The file: a map of campaign to share; an old one is a list of the
/// campaigns shared with every player.
fn read_sharing(bytes: &[u8]) -> std::collections::BTreeMap<String, Share> {
    serde_json::from_slice(bytes).ok().or_else(|| serde_json::from_slice::<Vec<String>>(bytes).ok().map(|v| v.into_iter().map(|k| (k, Share::All)).collect())).unwrap_or_default()
}

fn sharing() -> MutexGuard<'static, Sharing> {
    static S: OnceLock<Mutex<Sharing>> = OnceLock::new();
    let mut g = S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if !g.loaded {
        g.loaded = true;
        g.campaigns = sharing_path().and_then(|p| std::fs::read(p).ok()).map(|b| read_sharing(&b)).unwrap_or_default();
    }
    g
}

/// Whether the own base is shared with `campaign`.
pub fn is_shared(campaign: &str) -> bool {
    sharing().campaigns.get(campaign).is_some_and(Share::shared)
}

/// Who of `campaign`'s players the own base is shared with.
pub fn share_of(campaign: &str) -> Share {
    sharing().campaigns.get(campaign).cloned().unwrap_or_default()
}

/// Share the own base with `campaign`'s players (all, or chosen ones), or
/// stop (its players then have none from this GM).
pub fn set_share(campaign: &str, share: Share) {
    let mut g = sharing();
    if share.shared() {
        g.campaigns.insert(campaign.to_owned(), share.normal());
        g.clear.retain(|c| c != campaign);
    } else if g.campaigns.remove(campaign).is_some() {
        g.clear.push(campaign.to_owned());
    }
    if let Some(p) = sharing_path() {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
        let _ = std::fs::write(p, serde_json::to_vec(&g.campaigns).unwrap_or_default());
    }
}

/// Share with every player of `campaign`, or stop (the tests).
#[cfg(test)]
pub fn set_shared(campaign: &str, on: bool) {
    set_share(campaign, if on { Share::All } else { Share::Gm });
}

/// Whether the server's copy for `campaign` is to be cleared (sharing was
/// turned off); taken once.
pub fn take_clear(campaign: &str) -> bool {
    let mut g = sharing();
    let had = g.clear.iter().any(|c| c == campaign);
    g.clear.retain(|c| c != campaign);
    had
}

/// What a book link is a link to: a data record, or a saved item by its
/// name (no record id at hand), or just the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Find {
    pub file: String,
    pub record: String,
    pub name: String,
}

impl Find {
    pub fn record(file: &str, record: &str, name: &str) -> Find {
        Find { file: file.to_owned(), record: record.to_owned(), name: name.to_owned() }
    }

    pub fn named(name: &str) -> Find {
        Find { name: name.to_owned(), ..Default::default() }
    }

    /// A saved item (its data record by `sourceid` when it has one).
    pub fn item(el: &chummer_core::xml::Element) -> Find {
        Find { file: String::new(), record: el.get("sourceid"), name: el.get("name") }
    }
}

/// An entry and where it is from.
#[derive(Debug, Clone)]
pub struct Found {
    pub view: View,
    /// From the user's own knowledge base (editable), not a campaign's.
    pub own: bool,
    /// The record had no entry: this is the entry of the record it is a
    /// variant of (its title).
    pub via: Option<String>,
}

/// Asked from a popup or the palette; the app opens the window for it.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Request {
    Show(String),
    Edit(String),
    NewRule,
    /// Write the entry of an item that has none: (what, its page).
    NewItem(Find, Option<SourceRef>),
    /// Text selected in the Book pane: the record it was opened for (if
    /// any) gets it, or the gap being filled, or a new rule.
    Selection { find: Option<Find>, source: SourceRef, text: String },
    #[default]
    Open,
}

#[derive(Default)]
struct Shared {
    own: Option<Store>,
    /// The own base was looked for (it may not exist yet).
    tried: bool,
    /// Knowledge bases campaigns sent, by campaign.
    campaigns: Vec<(String, Store)>,
    cache: HashMap<(Find, String, i32), Option<Found>>,
    error: Option<String>,
    /// Bumped on every change (windows refresh their lists).
    generation: u64,
    /// The user's changes to the own base, in order, for the campaigns
    /// it is shared with (see `knowledge_sync`).
    ops: Vec<knowledge::pack::Op>,
    /// Bumped when the own base changed in bulk (an import): campaigns
    /// get a new pack instead of operations.
    bulk: u64,
}

fn shared() -> MutexGuard<'static, Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    let mut g = S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if !g.tried {
        g.tried = true;
        // Only an existing base is opened: looking does not make one.
        if let Some(p) = knowledge::default_path().filter(|p| p.is_file()) {
            match Store::open(&p) {
                Ok(s) => g.own = Some(s),
                Err(e) => g.error = Some(e.to_string()),
            }
        }
    }
    g
}

impl Shared {
    fn changed(&mut self) {
        self.cache.clear();
        self.generation += 1;
    }

    /// The own base, made when missing.
    fn own_mut(&mut self) -> Result<&mut Store, String> {
        if self.own.is_none() {
            let path = knowledge::default_path().ok_or("no folder for the knowledge base")?;
            self.own = Some(Store::open(&path).map_err(|e| e.to_string())?);
        }
        Ok(self.own.as_mut().expect("just opened"))
    }

    /// The campaigns' bases first: a GM's house rule wins over a
    /// player's own import of the same entry.
    fn stores(&self) -> impl Iterator<Item = (&Store, bool)> {
        self.campaigns.iter().map(|(_, s)| (s, false)).chain(self.own.iter().map(|s| (s, true)))
    }

    fn get(&self, key: &str) -> Option<Found> {
        self.stores().find_map(|(s, own)| s.get(key).map(|view| Found { view, own, via: None }))
    }
}

/// The entry a book link shows, if there is one.
pub fn lookup(r: &SourceRef, f: &Find) -> Option<Found> {
    let mut g = shared();
    let k = (f.clone(), r.book.clone(), r.page);
    if let Some(hit) = g.cache.get(&k) {
        return hit.clone();
    }
    let hit = g.stores().find_map(|(s, own)| s.find(&f.file, &f.record, &f.name, &r.book, r.page).map(|view| Found { view, own, via: None })).or_else(|| {
        // None of its own: the entry of the record it is a variant of.
        g.stores().find_map(|(s, own)| s.related(&f.file, &f.name).map(|view| Found { via: Some(view.title().to_owned()), view, own }))
    });
    g.cache.insert(k, hit.clone());
    hit
}

pub fn get(key: &str) -> Option<Found> {
    shared().get(key)
}

/// Full-text search over every knowledge base; `true` for the own one.
pub fn search(text: &str, limit: usize) -> Vec<(Hit, bool)> {
    let g = shared();
    let mut out: Vec<(Hit, bool)> = Vec::new();
    for (s, own) in g.stores() {
        for h in s.search(text, limit) {
            if !out.iter().any(|(o, _)| o.key == h.key) {
                out.push((h, own));
            }
        }
    }
    out.truncate(limit);
    out
}

const REQUEST: &str = "knowledge request";

/// Ask the app (of `ctx`) to open the Knowledge window for `r`.
pub fn request(ctx: &egui::Context, r: Request) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(REQUEST), r));
}

/// What [`request`] asked for since the last call.
pub fn take_request(ctx: &egui::Context) -> Option<Request> {
    ctx.data_mut(|d| d.remove_temp::<Request>(egui::Id::new(REQUEST)))
}

pub fn generation() -> u64 {
    shared().generation
}

/// Number of entries in the own base and in the campaigns' bases.
pub fn counts() -> (usize, usize) {
    let g = shared();
    (g.own.as_ref().map_or(0, Store::len), g.campaigns.iter().map(|(_, s)| s.len()).sum())
}

/// Change the own knowledge base (made when missing).
pub fn with_own<R>(f: impl FnOnce(&mut Store) -> R) -> Result<R, String> {
    let mut g = shared();
    let r = f(g.own_mut()?);
    g.changed();
    Ok(r)
}

/// Record a change to the own base for the campaigns it is shared with.
fn record(op: knowledge::pack::Op) {
    shared().ops.push(op);
}

#[cfg(test)]
pub fn record_for_test(op: knowledge::pack::Op) {
    record(op);
}

/// The changes to the own base from `from` on, and how many there are.
pub fn ops_since(from: usize) -> (Vec<knowledge::pack::Op>, usize) {
    let g = shared();
    (g.ops.get(from..).map(<[_]>::to_vec).unwrap_or_default(), g.ops.len())
}

/// Whether the book text under the user's edit of `key` changed since
/// (a later import read it better).
pub fn book_changed(key: &str) -> bool {
    shared().own.as_ref().is_some_and(|s| s.book_changed(key))
}

/// Changes in bulk so far (see `Shared::bulk`).
pub fn bulk() -> u64 {
    shared().bulk
}

/// Put in (or replace) the knowledge base a campaign sent.
pub fn set_campaign(campaign: &str, views: &[View]) -> Result<(), String> {
    let mut store = Store::memory().map_err(|e| e.to_string())?;
    store.replace_all(views).map_err(|e| e.to_string())?;
    let mut g = shared();
    g.campaigns.retain(|(c, _)| c != campaign);
    if !views.is_empty() {
        g.campaigns.push((campaign.to_owned(), store));
    }
    g.changed();
    Ok(())
}

/// The text of `key` in the knowledge base `campaign` sent (tests).
#[cfg(test)]
pub fn campaign_text(campaign: &str, key: &str) -> Option<String> {
    shared().campaigns.iter().find(|(c, _)| c == campaign).and_then(|(_, s)| s.get(key)).map(|v| v.text().to_owned())
}

/// Every entry of the own base (to send to a campaign).
pub fn own_entries() -> Vec<View> {
    shared().own.as_ref().map(Store::all).unwrap_or_default()
}

/// Entries by title for the window's list (no search typed).
fn all_titles(limit: usize) -> Vec<(Hit, bool)> {
    let g = shared();
    let mut out: Vec<(Hit, bool)> = Vec::new();
    for (s, own) in g.stores() {
        for v in s.all() {
            if out.iter().any(|(h, _)| h.key == v.entry.key) {
                continue;
            }
            out.push((Hit { key: v.entry.key.clone(), kind: v.entry.kind, title: v.title().to_owned(), book: v.entry.book.clone(), page: v.entry.page, snippet: String::new() }, own));
        }
    }
    out.sort_by_cached_key(|(h, _)| h.title.to_lowercase());
    out.truncate(limit);
    out
}

// ---------------------------------------------------------------------------
// Book links
// ---------------------------------------------------------------------------

/// A book link ("📖 SR5 p. 143"). A click always opens its card: the
/// entry (its text, or as the book prints it) or that there is none yet,
/// and what can be done: open the book, link its PDF, write the entry.
/// Returns the page to open, when asked.
pub fn book_button(ui: &mut egui::Ui, pdfs: &SourcebookLibrary, lang: &Language, r: &SourceRef, find: &Find, height: f32) -> Option<SourceRef> {
    let found = lookup(r, find);
    let glyph = if found.is_some() { icons::BOOK_BOOKMARK } else if pdfs.is_linked(&r.book) { icons::BOOK_OPEN } else { icons::BOOK };
    let resp = widgets::button(ui, Some(glyph), &r.to_string(), Look::Ghost, height);
    book_menu(lang, pdfs, r, find, found, resp)
}

/// A table's book cell: `text` ("SR5 434") as a link that opens what
/// [`book_button`] opens.
pub fn book_link(ui: &mut egui::Ui, pdfs: &SourcebookLibrary, lang: &Language, text: &str, r: &SourceRef, find: &Find) -> Option<SourceRef> {
    let ws = crate::theme::ws(ui);
    let linked = pdfs.is_linked(&r.book);
    let found = lookup(r, find);
    let rect = ui.max_rect();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), ws.muted);
    let hit = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - 10.0), egui::vec2(galley.size().x.min(rect.width()), 20.0));
    let resp = ui.interact(hit, ui.id().with(("book", text)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let live = found.is_some() || linked;
    let color = if resp.hovered() { ws.accent } else if live { ws.text } else { ws.muted };
    let pos = egui::pos2(hit.left(), rect.center().y - galley.size().y / 2.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), color);
    ui.painter().with_clip_rect(rect).galley(pos, galley, color);
    if resp.hovered() {
        ui.painter().with_clip_rect(rect).hline(hit.left()..=hit.right(), pos.y + 14.0, egui::Stroke::new(1.0_f32, ws.accent));
    }
    book_menu(lang, pdfs, r, find, found, resp)
}

/// A click on a book button or link: its card.
fn book_menu(lang: &Language, pdfs: &SourcebookLibrary, r: &SourceRef, find: &Find, found: Option<Found>, resp: egui::Response) -> Option<SourceRef> {
    let mut open = None;
    let resp = if egui::Popup::is_id_open(&resp.ctx, egui::Popup::default_response_id(&resp)) { resp } else { resp.on_hover_text(if found.is_some() { lang.tr("Read the entry") } else { lang.tr("What the book says") }) };
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        if source_card(ui, lang, pdfs, r, find, found.as_ref()) {
            open = Some(r.clone());
            ui.close();
        }
    });
    // (The Book pane makes entries for this record.)
    if open.is_some() && !find.name.is_empty() {
        crate::book_viewer::set_context(find.clone());
    }
    open
}

/// gui.ini: entries shown as the book prints them ("on"), or as text.
const AS_PRINTED: &str = "entry_as_printed";

fn as_printed(ui: &egui::Ui) -> bool {
    ui.data_mut(|d| *d.get_temp_mut_or_insert_with(egui::Id::new(AS_PRINTED), || !cfg!(test) && crate::theme::load_value(AS_PRINTED).is_some_and(|v| v == "on")))
}

/// The switch between an entry's text and its place in the book (nothing
/// without the book's PDF).
fn printed_switch(ui: &mut egui::Ui, lang: &Language, pdfs: &SourcebookLibrary, f: &Found) {
    if !f.view.entry.source().is_some_and(|r| crate::cutouts::can(pdfs, &r)) {
        return;
    }
    let on = as_printed(ui);
    if let Some(i) = widgets::segmented(ui, &[(icons::TEXT_ALIGN_LEFT, &lang.tr("Its text")), (icons::BOOK_OPEN, &lang.tr("As the book prints it"))], usize::from(on), 24.0) {
        ui.data_mut(|d| d.insert_temp(egui::Id::new(AS_PRINTED), i == 1));
        if !cfg!(test) {
            let _ = crate::theme::save_value(AS_PRINTED, if i == 1 { "on" } else { "off" });
        }
    }
}

/// An entry's text, or as printed when that is chosen and there is the
/// PDF.
fn text_or_printed(ui: &mut egui::Ui, lang: &Language, pdfs: &SourcebookLibrary, f: &Found, size: f32) {
    if as_printed(ui) {
        if let Some(r) = f.view.entry.source().filter(|r| crate::cutouts::can(pdfs, r)) {
            // (The book's words, not the GM's.)
            if crate::cutouts::show(ui, lang, pdfs, &r, f.view.title(), Some(f.view.entry.original.as_deref().unwrap_or(f.view.text()))) {
                return;
            }
        }
    }
    crate::rules_help::rule_body(ui, lang, f, size);
}

/// An entry's text as read: the book's heading lines in capitals become
/// small headings in title case, a heading that only repeats the
/// entry's title is left out (it is shown above), and a list of a
/// section's parts is a list.
pub(crate) fn entry_text(ui: &mut egui::Ui, text: &str, title: &str, size: f32, color: egui::Color32) {
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
    let caps = |s: &str| s.chars().any(char::is_alphabetic) && !s.chars().any(char::is_lowercase) && s.chars().count() < 70;
    ui.spacing_mut().item_spacing.y = 6.0;
    // How the entry's prose writes its words ("IC", "PANs"), for its
    // headings.
    let mut cased: HashMap<String, String> = HashMap::new();
    for w in text.split("\n\n").filter(|p| !caps(p)).flat_map(|p| p.split(|c: char| !c.is_alphanumeric())).chain(title.split(|c: char| !c.is_alphanumeric())) {
        if w.chars().skip(1).any(char::is_uppercase) {
            cased.insert(w.to_lowercase(), w.to_owned());
        }
    }
    let title_case = |s: &str| title_case_with(s, &cased);
    for (n, para) in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).enumerate() {
        if n == 0 && caps(para) && words(para) == words(title) {
            continue;
        }
        if para.contains('\t') {
            // A table's header and row(s): a small grid, the header muted.
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).corner_radius(egui::CornerRadius::same(4)).fill(crate::theme::ws(ui).well).show(ui, |ui| {
                egui::Grid::new(("kb_table", n, para.len())).num_columns(para.lines().map(|l| l.split('\t').count()).max().unwrap_or(1)).spacing([14.0, 4.0]).show(ui, |ui| {
                    for (i, line) in para.lines().enumerate() {
                        for cell in line.split('\t') {
                            let t = RichText::new(cell).size(size - 1.0);
                            ui.label(if i == 0 && para.lines().count() > 1 { t.color(crate::theme::ws(ui).muted).font(widgets::bold(size - 1.5)) } else { t.color(color) });
                        }
                        ui.end_row();
                    }
                });
            });
        } else if para.lines().all(|l| l.starts_with('\u{2022}')) {
            let items: Vec<String> = para.lines().map(|l| format!("\u{2022}  {}", title_case(l.trim_start_matches('\u{2022}').trim()))).collect();
            ui.add(egui::Label::new(RichText::new(items.join("\n")).size(size).color(color)).wrap().selectable(true));
        } else if caps(para) && !para.contains('\n') {
            ui.add(egui::Label::new(RichText::new(title_case(para)).font(widgets::bold(size)).color(color)).wrap().selectable(true));
        } else {
            crate::rules_help::prose(ui, para, title, size, color);
        }
    }
}

/// "SLOW MAN'S LEVER (SIMPLE)" as "Slow Man's Lever (Simple)"; text
/// with small letters stays as it is.
fn title_case(s: &str) -> String {
    title_case_with(s, &HashMap::new())
}

/// [`title_case`], words found in `cased` written that way ("IC"), and
/// words with no vowel left in capitals ("MMG").
fn title_case_with(s: &str, cased: &HashMap<String, String>) -> String {
    if s.chars().any(char::is_lowercase) {
        return s.to_owned();
    }
    let small = ["a", "an", "and", "as", "at", "by", "for", "in", "of", "on", "or", "the", "to", "v", "vs", "with"];
    let mut out = String::with_capacity(s.len());
    for (i, w) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let lower = w.to_lowercase();
        if i > 0 && small.contains(&lower.as_str()) {
            out.push_str(&lower);
            continue;
        }
        // Each run of letters and digits on its own ("MAG-5", "UP/DOWN").
        let mut run = String::new();
        let mut after: Option<char> = None;
        let flush = |run: &mut String, after: Option<char>, out: &mut String| {
            if run.is_empty() {
                return;
            }
            let low = run.to_lowercase();
            if let Some(k) = cased.get(&low) {
                out.push_str(k);
            } else if run.chars().filter(|c| c.is_alphabetic()).count() >= 2 && !low.chars().any(|c| "aeiouy".contains(c)) {
                out.push_str(run);
            } else if matches!(after, Some('\'' | '’')) {
                // "MAN’S": the letters after an apostrophe.
                out.push_str(&low);
            } else {
                let mut cs = low.chars();
                if let Some(f) = cs.next() {
                    out.extend(f.to_uppercase());
                    out.push_str(cs.as_str());
                }
            }
            run.clear();
        };
        for c in w.chars() {
            if c.is_alphanumeric() {
                run.push(c);
            } else {
                flush(&mut run, after, &mut out);
                out.push(c);
                after = Some(c);
            }
        }
        flush(&mut run, after, &mut out);
    }
    out
}

/// A book link's card: the entry or that there is none, and what can be
/// done with it. True: open the book at the page.
fn source_card(ui: &mut egui::Ui, lang: &Language, pdfs: &SourcebookLibrary, r: &SourceRef, find: &Find, found: Option<&Found>) -> bool {
    let ws = crate::theme::ws(ui);
    let linked = pdfs.is_linked(&r.book);
    let mut open = false;
    ui.set_max_width(440.0);
    ui.set_min_width(300.0);
    match found {
        Some(f) => entry_card(ui, lang, pdfs, f),
        None => {
            ui.label(RichText::new(if find.name.is_empty() { r.to_string() } else { find.name.clone() }).font(widgets::bold(14.0)).color(ws.text));
            if !find.name.is_empty() {
                ui.label(RichText::new(r.to_string()).size(11.0).color(ws.muted));
            }
            ui.add_space(4.0);
            let shown = !find.name.is_empty()
                && crate::cutouts::can(pdfs, r)
                && egui::ScrollArea::vertical().id_salt("kb_card").max_height(340.0).show(ui, |ui| crate::cutouts::show(ui, lang, pdfs, r, &find.name, None)).inner;
            if !shown {
                let gone = pdfs.books.get(&r.book).and_then(|b| b.path.as_ref()).is_some_and(|p| !p.is_file());
                let say = if gone {
                    lang.tr_fmt("The PDF linked for {0} is not where it was.", &[&r.book])
                } else if linked {
                    lang.tr("There is no text for it in the knowledge base. The book has it on this page.")
                } else {
                    lang.tr_fmt("There is no text for it in the knowledge base, and no PDF is linked for {0}.", &[&r.book])
                };
                ui.add(egui::Label::new(RichText::new(say).size(12.5).color(ws.muted)).wrap());
            }
        }
    }
    ui.add_space(6.0);
    let there = pdfs.books.get(&r.book).and_then(|b| b.path.as_ref()).is_some_and(|p| p.is_file());
    ui.horizontal(|ui| {
        if there {
            open = widgets::button(ui, Some(icons::BOOK_OPEN), &lang.tr("Open the book"), Look::Primary, 24.0).clicked();
        } else if widgets::button(ui, Some(icons::FOLDER_OPEN), &lang.tr("Choose its PDF…"), Look::Primary, 24.0).on_hover_text(lang.tr_fmt("Link the PDF of {0}: its page references then open in the app", &[&r.book])).clicked() {
            crate::pdf_ui::choose_pdf(ui.ctx(), r);
            ui.close();
        }
        match found {
            Some(f) => entry_actions(ui, lang, f),
            None if !find.name.is_empty() => {
                if widgets::button(ui, Some(icons::NOTE_PENCIL), &lang.tr("Write the definition…"), Look::Ghost, 24.0).clicked() {
                    request(ui.ctx(), Request::NewItem(find.clone(), Some(r.clone())));
                    ui.close();
                }
            }
            None => {}
        }
    });
    open
}

/// An entry in a popup: title, where from, text.
fn entry_card(ui: &mut egui::Ui, lang: &Language, pdfs: &SourcebookLibrary, f: &Found) {
    let ws = crate::theme::ws(ui);
    ui.horizontal(|ui| {
        let title = widgets::fit_text(ui, f.view.title(), &widgets::bold(14.0), ui.available_width() - 80.0);
        ui.label(RichText::new(title).font(widgets::bold(14.0)).color(ws.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| printed_switch(ui, lang, pdfs, f));
    });
    ui.label(RichText::new(source_line(lang, &f.view, f.own)).size(11.0).color(ws.muted));
    if let Some(o) = origin(lang, f) {
        ui.label(RichText::new(format!("{} {o}", icons::ARROW_BEND_DOWN_RIGHT)).size(11.0).color(ws.accent));
    }
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("kb_card").max_height(340.0).show(ui, |ui| {
        text_or_printed(ui, lang, pdfs, f, 12.5);
    });
}

/// What can be done with an entry, in its card's last row.
fn entry_actions(ui: &mut egui::Ui, lang: &Language, f: &Found) {
    // (A family's entry is edited from its own record, not a variant's.)
    if f.own && f.via.is_none() && widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr("Edit definition"), Look::Ghost, 24.0).clicked() {
        request(ui.ctx(), Request::Edit(f.view.entry.key.clone()));
        ui.close();
    }
    if widgets::button(ui, Some(icons::BOOKS), &lang.tr("Knowledge base"), Look::Ghost, 24.0).clicked() {
        request(ui.ctx(), Request::Show(f.view.entry.key.clone()));
        ui.close();
    }
    // The rarer things, in its ⋯ menu.
    let more = widgets::icon_button(ui, icons::DOTS_THREE, 24.0).on_hover_text(lang.tr("More"));
    egui::Popup::menu(&more).show(|ui| {
        if ui.button(format!("{}  {}", icons::PUSH_PIN, lang.tr("Pin to board…"))).clicked() {
            let stats = source_line(lang, &f.view, f.own).split(" \u{b7} ").map(str::to_owned).collect();
            crate::gm_screen::boards::request_pin(ui.ctx(), crate::gm_screen::boards::PinCard { title: f.view.title().to_owned(), stats, text: f.view.text().to_owned(), link: format!("kb:{}", f.view.entry.key) });
            ui.close();
        }
    });
}

/// Where an entry's text comes from when it is not the record's own:
/// another record's entry, a table, or the section it is part of.
fn origin(lang: &Language, f: &Found) -> Option<String> {
    if let Some(t) = &f.via {
        return Some(lang.tr_fmt("From the {0} entry", &[t]));
    }
    let text = f.view.text();
    let paras: Vec<&str> = text.split("\n\n").map(str::trim).collect();
    let caps = |p: &str| p.chars().any(char::is_alphabetic) && !p.chars().any(char::is_lowercase) && !p.contains('\t') && p.chars().count() < 70;
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
    if let Some(i) = paras.iter().position(|p| p.contains('\t')) {
        return Some(match paras[..i].iter().rev().find(|p| caps(p)) {
            Some(t) => lang.tr_fmt("From the {0} table", &[&title_case(t)]),
            None => lang.tr("From a table"),
        });
    }
    let first = paras.first().filter(|p| caps(p))?;
    let (fw, tw) = (words(first), words(f.view.title()));
    // (A heading "NAME: SUBTITLE" or "NAME (KIND)" is the record's own.)
    let own = fw.starts_with(&tw) || tw.starts_with(&fw) || tw.iter().all(|w| fw.contains(w));
    (!own).then(|| lang.tr_fmt("From the {0} section", &[&title_case(first)]))
}

fn source_line(lang: &Language, v: &View, own: bool) -> String {
    // "Rule (SR5 p. 168): changed by the GM, from the campaign".
    let kind = lang.tr(if v.entry.kind == Kind::Rule { "Rule" } else { "Item" });
    let head = match v.entry.source() {
        Some(s) => format!("{kind} ({s})"),
        None => kind,
    };
    let mut parts: Vec<String> = Vec::new();
    if !v.tags().is_empty() {
        parts.push(v.tags().join(", "));
    }
    if v.changed() {
        parts.push(lang.tr("changed by the GM"));
    } else if v.written() {
        parts.push(lang.tr("written by the GM"));
    }
    if !own {
        parts.push(lang.tr("from the campaign"));
    }
    if parts.is_empty() {
        head
    } else {
        format!("{head}: {}", parts.join(", "))
    }
}

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

/// Show the entry titled `name` (a rule, or an item): the one of that
/// title, else the best hit. False: none.
pub fn show_named(ctx: &egui::Context, name: &str, rule: bool) -> bool {
    let hits = search(name, 12);
    let want = if rule { Kind::Rule } else { Kind::Item };
    let pick = hits.iter().find(|(h, _)| h.title.eq_ignore_ascii_case(name.trim()) && h.kind == want).or_else(|| hits.iter().find(|(h, _)| h.title.eq_ignore_ascii_case(name.trim()))).or_else(|| hits.first());
    match pick {
        Some((h, _)) => {
            request(ctx, Request::Show(h.key.clone()));
            true
        }
        None => false,
    }
}

/// Palette entries for `query`: matching entries, and for the own ones
/// "Edit definition".
pub fn palette_entries(query: &str, lang: &Language) -> Vec<crate::workspace::palette::Entry> {
    use crate::workspace::palette::{Entry as PEntry, Kind as PKind, Target};
    if query.trim().chars().count() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen: Vec<(String, String, i32)> = Vec::new();
    for (h, _) in search(query, 12) {
        // A rule and an action on the same page are one ruling.
        let same = (h.title.to_lowercase(), h.book.clone(), h.page);
        if seen.contains(&same) {
            continue;
        }
        seen.push(same);
        let what = lang.tr(if h.kind == Kind::Rule { "Rule" } else { "Definition" });
        let where_ = match SourceRef::new(&h.book, &h.page.to_string()) {
            Some(s) => format!("{what} ({s})"),
            None => what,
        };
        // (Not the title again: the text starts with the book's heading.
        // The full-text search found it: what was typed finds it here too.
        // Editing is in the opened entry, not a second row here.)
        let snippet = match h.snippet.get(..h.title.len()) {
            Some(head) if head.eq_ignore_ascii_case(&h.title) => h.snippet[h.title.len()..].trim_start(),
            _ => h.snippet.as_str(),
        };
        out.push(PEntry { kind: PKind::Knowledge, icon: if h.kind == Kind::Rule { icons::SCALES } else { icons::BOOK_BOOKMARK }, title: h.title.clone(), detail: format!("{where_}: {snippet}"), hint: String::new(), keywords: query.to_owned(), enabled: true, target: Target::Knowledge(h.key.clone()) });
    }
    out
}

// ---------------------------------------------------------------------------
// The Knowledge window
// ---------------------------------------------------------------------------

/// The editor's fields.
#[derive(Debug, Clone, Default)]
struct Draft {
    /// The entry edited; `None` for a new one (`new` says what).
    key: Option<String>,
    new: Option<Entry>,
    title: String,
    tags: String,
    text: String,
    book: String,
    page: String,
}

/// An import running in the background.
struct Running {
    done: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

/// What an import found.
pub struct ImportReport {
    pub found: usize,
    pub added: usize,
    /// Entries imported before whose book text is read better now.
    pub refreshed: usize,
    pub missing: usize,
    pub error: Option<String>,
}

const IMPORT_JOB: &str = "knowledge-import";

/// A GM's campaign online: its key, its name, and its players (member
/// key, name).
pub type GmCampaign = (String, String, Vec<(String, String)>);

#[derive(Default)]
pub struct KnowledgeWindow {
    /// Sharing with more players of a campaign: waiting for a yes.
    reveal: Option<(String, Share)>,
    search: String,
    selected: Option<String>,
    draft: Option<Draft>,
    show_changes: bool,
    /// Asking before a delete or a revert: the entry's key.
    confirm: Option<(String, bool)>,
    message: Option<(String, bool)>,
    list: Vec<(Hit, bool)>,
    /// (search, generation) the list is for.
    list_for: Option<(String, u64)>,
    running: Option<Running>,
    /// Looked (once a run) for texts an older version read.
    looked: bool,
    /// The list shows the records with no text yet ("Gaps").
    gaps_mode: bool,
    /// The gaps and the generation they are for.
    gaps: Option<(u64, Vec<import::Target>)>,
    /// The gap being filled: its index in `gaps`, and the text typed.
    gap: Option<usize>,
    gap_text: String,
    /// Gaps of books without a linked PDF are listed too.
    gaps_unlinked: bool,
    /// The gaps of one book, of one kind (None: all).
    gaps_book: Option<String>,
    gaps_kind: Option<String>,
}

/// The records the books describe that have no text in any knowledge
/// base, nor a family entry to show (see [`Store::related`]): books with
/// a linked PDF first, then by book and page.
fn find_gaps(engine: &Engine, pdfs: &SourcebookLibrary) -> Vec<import::Target> {
    let g = shared();
    let mut out: Vec<import::Target> = import::targets(&engine.store)
        .into_iter()
        .filter(|t| {
            let key = knowledge::record_key(&t.file, &t.record);
            !g.stores().any(|(s, _)| s.contains(&key)) && (t.kind == Kind::Rule || !g.stores().any(|(s, _)| s.related(&t.file, &t.name).is_some()))
        })
        .collect();
    out.sort_by(|a, b| (!pdfs.is_linked(&a.source.book), &a.source.book, a.source.page, &a.name).cmp(&(!pdfs.is_linked(&b.source.book), &b.source.book, b.source.page, &b.name)));
    out
}

/// What kind of record a data file and list hold, in words.
fn record_kind(lang: &Language, t: &import::Target) -> String {
    if t.kind == Kind::Rule {
        return lang.tr("Rule");
    }
    chummer_core::data::BROWSABLE.iter().find(|b| b.1 == t.file).map_or_else(|| lang.tr("Item"), |b| lang.tr(b.0))
}

impl KnowledgeWindow {
    /// Act on a request from a popup or the palette.
    pub fn handle(&mut self, r: Request) {
        match r {
            Request::Open => {}
            Request::Show(k) => {
                self.selected = Some(k);
                self.draft = None;
            }
            Request::Edit(k) => {
                self.selected = Some(k.clone());
                self.start_edit(&k);
            }
            Request::NewRule => {
                let id = knowledge::new_rule_id();
                let e = Entry { key: knowledge::rule_key(&id), kind: Kind::Rule, file: String::new(), record: String::new(), title: String::new(), tags: Vec::new(), book: String::new(), page: 0, original: None };
                self.draft = Some(Draft { new: Some(e), ..Default::default() });
            }
            Request::NewItem(f, src) => {
                let record = if f.record.is_empty() { format!("name:{}", f.name.to_lowercase()) } else { f.record.clone() };
                let e = Entry {
                    key: knowledge::item_key(&f.file, &record),
                    kind: Kind::Item,
                    file: f.file.clone(),
                    record: f.record.clone(),
                    title: f.name.clone(),
                    tags: Vec::new(),
                    book: src.as_ref().map(|s| s.book.clone()).unwrap_or_default(),
                    page: src.as_ref().map_or(0, |s| s.page),
                    original: None,
                };
                let (book, page) = (e.book.clone(), if e.page > 0 { e.page.to_string() } else { String::new() });
                self.draft = Some(Draft { new: Some(e), title: f.name.clone(), book, page, ..Default::default() });
            }
            Request::Selection { find, source, text } => {
                // The gap being filled, when it is that record or that book.
                let gap = self.gap.and_then(|i| self.gaps.as_ref().and_then(|(_, g)| g.get(i)));
                let for_gap = self.gaps_mode && gap.is_some_and(|t| find.as_ref().map_or(t.source.book == source.book, |f| f.record == t.record && f.file == t.file));
                if for_gap {
                    if !self.gap_text.trim().is_empty() {
                        self.gap_text.push_str("\n\n");
                    }
                    self.gap_text.push_str(&text);
                    return;
                }
                self.gaps_mode = false;
                // An entry being written gets the text added (nothing typed
                // is lost).
                if let Some(d) = self.draft.as_mut().filter(|d| !d.text.trim().is_empty()) {
                    d.text.push_str("\n\n");
                    d.text.push_str(&text);
                    return;
                }
                match find {
                    Some(f) => {
                        self.handle(Request::NewItem(f, Some(source)));
                    }
                    None => {
                        self.handle(Request::NewRule);
                        if let Some(d) = &mut self.draft {
                            // The first line as the title, when it looks like one.
                            let first = text.lines().next().unwrap_or_default().trim();
                            if first.chars().count() <= 60 {
                                d.title = if first.chars().any(char::is_lowercase) { first.to_owned() } else { title_case(first) };
                            }
                            d.book = source.book.clone();
                            d.page = source.page.to_string();
                        }
                    }
                }
                if let Some(d) = &mut self.draft {
                    d.text = text;
                }
            }
        }
    }

    fn start_edit(&mut self, key: &str) {
        if let Some(f) = get(key).filter(|f| f.own) {
            let v = &f.view;
            self.draft = Some(Draft {
                key: Some(key.to_owned()),
                new: None,
                title: v.title().to_owned(),
                tags: v.tags().join(", "),
                text: v.text().to_owned(),
                book: v.entry.book.clone(),
                page: if v.entry.page > 0 { v.entry.page.to_string() } else { String::new() },
            });
        }
    }

    /// `gm_campaigns`: the GM's campaigns online (key, name, their players
    /// as key and name).
    pub fn ui(&mut self, ui: &mut egui::Ui, lang: &Language, engine: &Arc<Engine>, pdfs: &SourcebookLibrary, gm_campaigns: &[GmCampaign]) -> Option<SourceRef> {
        self.poll(lang);
        let mut open_pdf = None;
        let ws = crate::theme::ws(ui);
        ui.horizontal(|ui| {
            dialog::search(ui, &mut self.search, &lang.tr("Search definitions and rules"), 300.0);
            if widgets::button(ui, Some(icons::PLUS), &lang.tr("New rule entry"), Look::Secondary, 26.0).clicked() {
                self.handle(Request::NewRule);
            }
            match &self.running {
                Some(r) => {
                    let (d, t) = (r.done.load(Ordering::Relaxed), r.total.load(Ordering::Relaxed));
                    ui.label(RichText::new(lang.tr_fmt("Importing… {0} of {1}", &[&d, &t])).color(ws.muted));
                    if widgets::button(ui, Some(icons::X), &lang.tr("Stop"), Look::Ghost, 26.0).clicked() {
                        r.cancel.store(true, Ordering::Relaxed);
                    }
                }
                None => {
                    let tip = lang.tr("Read the entries of the game data's items from your own linked sourcebook PDFs. They stay on this computer (and go only to your campaigns' players).");
                    if widgets::button(ui, Some(icons::DOWNLOAD_SIMPLE), &lang.tr("Import from your PDFs"), Look::Ghost, 26.0).on_hover_text(tip).clicked() {
                        self.start_import(ui.ctx(), lang, engine, pdfs);
                    }
                }
            }
        });
        if let Some((m, err)) = &self.message {
            ui.label(RichText::new(m).size(12.0).color(if *err { ws.error } else { ws.muted }));
        }
        let (own, theirs) = counts();
        let yours = widgets::count(lang, own as i64, "{0} entry of yours", "{0} entries of yours");
        let theirs = widgets::count(lang, theirs as i64, "{0} from a campaign", "{0} from campaigns");
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{yours}, {theirs}")).size(11.5).color(ws.muted));
            // The GM's campaigns online: who of their players gets the base (R45).
            for (key, name, players) in gm_campaigns {
                ui.label(RichText::new(name).size(11.5).color(ws.muted));
                let now = share_of(key);
                let tips = [lang.tr("Its players get none of your entries"), lang.tr("Every player can read your entries (not change them). They go through the campaign's server to them only."), lang.tr("The players you tick can read your entries (not change them)")];
                if let Some(new) = widgets::visibility_chip(ui, ("kb_share", key), &now, widgets::Words::Item, players, [&tips[0], &tips[1], &tips[2]], lang) {
                    if now.reveals(&new, players) {
                        self.reveal = Some((key.clone(), new));
                    } else {
                        set_share(key, new);
                    }
                }
            }
        });
        if let Some((key, new)) = self.reveal.clone() {
            let players = gm_campaigns.iter().find(|c| c.0 == key).map(|c| c.2.clone()).unwrap_or_default();
            let text = widgets::share::reveal_text(lang, &share_of(&key), &new, &players, &lang.tr("your knowledge base"), &lang.tr("They can read your entries, not change them."));
            let mut preview = |ui: &mut egui::Ui| {
                ui.label(RichText::new(widgets::count(lang, own as i64, "{0} entry of yours", "{0} entries of yours")).size(12.0));
                for t in all_titles(40).iter().filter(|h| h.1).take(12).map(|h| h.0.title.clone()) {
                    ui.label(RichText::new(t).size(12.0).color(ws.muted));
                }
            };
            match widgets::share::reveal_dialog(ui.ctx(), ("knowledge", &key), &text, lang, Some(&mut preview)) {
                Some(widgets::share::RevealDo::Show) => {
                    self.reveal = None;
                    set_share(&key, new);
                }
                Some(_) => self.reveal = None,
                None => {}
            }
        }
        dialog::rule(ui);

        // The list (search hits, or everything by title) and the entry.
        let gen = generation();
        if self.list_for.as_ref() != Some(&(self.search.clone(), gen)) {
            self.list = if self.search.trim().is_empty() { all_titles(500) } else { search(&self.search, 200) };
            self.list_for = Some((self.search.clone(), gen));
        }
        if self.gaps_mode && self.gaps.as_ref().is_none_or(|(g, _)| *g != gen) {
            // The base changed under it (a re-read in the background): the
            // record being filled stays, also when it has a text now and
            // one is being typed.
            let filling = self.gap.and_then(|i| self.gaps.as_ref()?.1.get(i).cloned());
            let mut gaps = find_gaps(engine, pdfs);
            self.gap = filling.and_then(|t| {
                let at = gaps.iter().position(|g| g.file == t.file && g.record == t.record);
                at.or_else(|| {
                    (!self.gap_text.trim().is_empty()).then(|| {
                        gaps.insert(0, t);
                        0
                    })
                })
            });
            self.gaps = Some((gen, gaps));
        }
        let h = ui.available_height();
        ui.columns(2, |cols| {
            // Entries, or the records still without text.
            let n_gaps = self.gaps.as_ref().map(|(_, g)| g.iter().filter(|t| self.gap_shown(lang, pdfs, t)).count());
            let gaps_label = match n_gaps {
                Some(n) => lang.tr_fmt("Gaps ({0})", &[&n]),
                None => lang.tr("Gaps"),
            };
            let (entries_tip, gaps_tip) = (lang.tr("The definitions and rules you have"), lang.tr("Records of your books with no text yet: fill them in by hand"));
            if let Some(i) = widgets::segmented(&mut cols[0], &[(&lang.tr("Entries"), &entries_tip), (&gaps_label, &gaps_tip)], usize::from(self.gaps_mode), 26.0) {
                self.gaps_mode = i == 1;
                self.gap = None;
            }
            cols[0].add_space(6.0);
            if self.gaps_mode {
                let list = dialog::list_frame(&cols[0]);
                list.show(&mut cols[0], |ui| {
                    ui.set_min_height(h - 52.0);
                    self.gaps_list(ui, lang, pdfs);
                });
                let ui = &mut cols[1];
                egui::ScrollArea::vertical().id_salt("kb_gap").auto_shrink([false; 2]).max_height(h - 10.0).show(ui, |ui| {
                    if let Some(s) = self.gap_filler(ui, lang, pdfs) {
                        open_pdf = Some(s);
                    }
                });
                return;
            }
            let list = dialog::list_frame(&cols[0]);
            list.show(&mut cols[0], |ui| {
                ui.set_min_height(h - 52.0);
                if self.list.is_empty() {
                    // (Inset like the rows.)
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                        dialog::note(ui, if self.search.is_empty() { lang.tr("No entries yet. Import them from your PDFs, or write them.") } else { lang.tr("No matches") });
                    });
                }
                egui::ScrollArea::vertical().id_salt("kb_list").auto_shrink([false; 2]).show_rows(ui, 25.0, self.list.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (hit, own) in &self.list[range] {
                        let extra = match SourceRef::new(&hit.book, &hit.page.to_string()) {
                            Some(s) if *own => s.to_string(),
                            Some(s) => format!("{s} ({})", lang.tr("campaign")),
                            None => String::new(),
                        };
                        if dialog::list_row(ui, self.selected.as_deref() == Some(hit.key.as_str()), &hit.title, &extra, false).clicked() {
                            self.selected = Some(hit.key.clone());
                            self.draft = None;
                            self.show_changes = false;
                        }
                    }
                });
            });
            let ui = &mut cols[1];
            egui::ScrollArea::vertical().id_salt("kb_entry").auto_shrink([false; 2]).max_height(h - 10.0).show(ui, |ui| {
                if self.draft.is_some() {
                    self.editor(ui, lang);
                } else if let Some(f) = self.selected.as_deref().and_then(get) {
                    open_pdf = self.viewer(ui, lang, &f, pdfs);
                } else {
                    widgets::empty_state(ui, icons::BOOKS, &lang.tr("Nothing selected"), &lang.tr("Search on the left, or pick an entry."));
                }
            });
        });
        open_pdf
    }

    /// The first gap listed (tests).
    #[cfg(test)]
    pub fn first_gap(&self) -> Option<import::Target> {
        self.gaps.as_ref().and_then(|(_, g)| g.first().cloned())
    }

    /// The text typed for the gap (tests).
    #[cfg(test)]
    pub fn gap_text(&self) -> &str {
        &self.gap_text
    }

    /// Fill gap `i` next (tests).
    #[cfg(test)]
    pub fn pick_gap(&mut self, i: usize) {
        self.gap = Some(i);
    }

    /// The gaps by book: a heading with how many are left, then a row
    /// per record.
    /// Whether gap `t` is shown under the filters.
    fn gap_shown(&self, lang: &Language, pdfs: &SourcebookLibrary, t: &import::Target) -> bool {
        (self.gaps_unlinked || pdfs.is_linked(&t.source.book)) && self.gaps_book.as_ref().is_none_or(|b| *b == t.source.book) && self.gaps_kind.as_ref().is_none_or(|k| *k == record_kind(lang, t))
    }

    /// The next gap shown after index `from` (or at it).
    fn next_gap(&self, lang: &Language, pdfs: &SourcebookLibrary, from: usize) -> Option<usize> {
        let (_, gaps) = self.gaps.as_ref()?;
        (from..gaps.len()).find(|&i| self.gap_shown(lang, pdfs, &gaps[i]))
    }

    fn gaps_list(&mut self, ui: &mut egui::Ui, lang: &Language, pdfs: &SourcebookLibrary) {
        let ws = crate::theme::ws(ui);
        // The filters: book, kind, and books without a PDF.
        let (books, kinds) = {
            let Some((_, gaps)) = &self.gaps else { return };
            let mut books: Vec<String> = gaps.iter().filter(|g| self.gaps_unlinked || pdfs.is_linked(&g.source.book)).map(|g| g.source.book.clone()).collect();
            books.dedup();
            let mut kinds: Vec<String> = gaps.iter().map(|g| record_kind(lang, g)).collect();
            kinds.sort();
            kinds.dedup();
            (books, kinds)
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let all = lang.tr("All books");
            crate::combo::Combo::from_id_salt("kb_gaps_book").selected_text(self.gaps_book.clone().unwrap_or_else(|| all.clone())).width(110.0).show_ui(ui, |ui| {
                crate::combo::selectable_value(ui, &mut self.gaps_book, None, all.clone());
                for b in &books {
                    crate::combo::selectable_value(ui, &mut self.gaps_book, Some(b.clone()), b.clone());
                }
            });
            let all = lang.tr("All kinds");
            crate::combo::Combo::from_id_salt("kb_gaps_kind").selected_text(self.gaps_kind.clone().unwrap_or_else(|| all.clone())).width(130.0).show_ui(ui, |ui| {
                crate::combo::selectable_value(ui, &mut self.gaps_kind, None, all.clone());
                for k in &kinds {
                    crate::combo::selectable_value(ui, &mut self.gaps_kind, Some(k.clone()), k.clone());
                }
            });
            if widgets::toggle_pill(ui, self.gaps_unlinked, &lang.tr("Include books without a PDF")).clicked() {
                self.gaps_unlinked = !self.gaps_unlinked;
                if !self.gaps_unlinked && self.gaps_book.as_ref().is_some_and(|b| !pdfs.is_linked(b)) {
                    self.gaps_book = None;
                }
            }
        });
        ui.add_space(4.0);
        let Some((_, gaps)) = &self.gaps else { return };
        let shown: Vec<usize> = (0..gaps.len()).filter(|&i| self.gap_shown(lang, pdfs, &gaps[i])).collect();
        if shown.is_empty() {
            widgets::empty_state(ui, icons::CHECK_CIRCLE, &lang.tr("No gaps"), &lang.tr("Every record of your books has a text."));
            return;
        }
        let mut left: HashMap<&str, usize> = HashMap::new();
        for &i in &shown {
            *left.entry(gaps[i].source.book.as_str()).or_default() += 1;
        }
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("kb_gaps").auto_shrink([false; 2]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut book = "";
            for &i in &shown {
                let g = &gaps[i];
                if g.source.book != book {
                    book = &g.source.book;
                    ui.add_space(4.0);
                    let linked = if pdfs.is_linked(book) { String::new() } else { format!(", {}", lang.tr("no PDF linked")) };
                    ui.label(RichText::new(format!("{book} ({}{linked})", lang.tr_fmt("{0} left", &[&left[book]]))).size(11.0).color(ws.muted));
                }
                if dialog::list_row(ui, self.gap == Some(i), &g.name, &format!("p. {}", g.source.page), false).clicked() {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick {
            self.gap = Some(i);
            self.gap_text.clear();
        }
    }

    /// Filling a gap: the record, its page, the text typed; "Save and
    /// next" (Ctrl+Enter) writes it to the user's own knowledge base.
    fn gap_filler(&mut self, ui: &mut egui::Ui, lang: &Language, pdfs: &SourcebookLibrary) -> Option<SourceRef> {
        let ws = crate::theme::ws(ui);
        // (The gap picked may be hidden by a filter changed since.)
        if self.gap.is_some_and(|i| self.gaps.as_ref().and_then(|(_, g)| g.get(i)).is_none_or(|t| !self.gap_shown(lang, pdfs, t))) {
            self.gap = None;
        }
        let Some(t) = self.gap.and_then(|i| self.gaps.as_ref().and_then(|(_, g)| g.get(i))).cloned() else {
            widgets::empty_state(ui, icons::NOTE_PENCIL, &lang.tr("Fill the gaps"), &lang.tr("Pick a record on the left, read its page and write its text. It goes to your own knowledge base, which your campaigns can share."));
            return None;
        };
        let mut open = None;
        dialog::heading(ui, &t.name);
        let left = self.gaps.as_ref().map_or(0, |(_, g)| g.iter().filter(|g| g.source.book == t.source.book).count());
        ui.label(RichText::new(lang.tr_fmt("{0} in {1}, no text yet", &[&record_kind(lang, &t), &t.source])).size(11.5).color(ws.muted));
        ui.label(RichText::new(lang.tr_fmt("{0} left in {1}", &[&left, &t.source.book])).size(11.5).color(ws.accent));
        ui.add_space(4.0);
        if pdfs.is_linked(&t.source.book) && widgets::button(ui, Some(icons::BOOK_OPEN), &lang.tr_fmt("Open p. {0}", &[&t.source.page]), Look::Secondary, 24.0).clicked() {
            open = Some(t.source.clone());
            crate::book_viewer::set_context(Find::record(&t.file, &t.record, &t.name));
        }
        ui.add_space(4.0);
        dialog::notes_area(ui, "kb_gap_text", &mut self.gap_text, 14, &lang.tr("Type or paste the text from the book"));
        let save_key = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        let mut save = false;
        let mut skip = false;
        ui.horizontal(|ui| {
            let ok = !self.gap_text.trim().is_empty();
            save = ui.add_enabled_ui(ok, |ui| widgets::button(ui, Some(icons::CHECK), &lang.tr("Save and next"), Look::Primary, 26.0)).inner.on_hover_text(lang.tr("Ctrl+Enter")).clicked() || (ok && save_key);
            skip = widgets::button(ui, Some(icons::ARROW_RIGHT), &lang.tr("Skip"), Look::Ghost, 26.0).clicked();
        });
        let i = self.gap.unwrap_or_default();
        if save {
            let entry = Entry { key: knowledge::record_key(&t.file, &t.record), kind: t.kind, file: t.file.clone(), record: t.record.clone(), title: t.name.clone(), tags: Vec::new(), book: t.source.book.clone(), page: t.source.page, original: None };
            let edit = Edit { title: t.name.clone(), tags: Vec::new(), text: self.gap_text.trim().to_owned() };
            let r = with_own(|s| s.write(entry.clone(), &edit));
            if matches!(r, Ok(Ok(()))) {
                record(knowledge::pack::Op::Write { entry, edit });
                // Filled: off the list (without reading every gap again).
                if let Some((gen, gaps)) = &mut self.gaps {
                    gaps.remove(i);
                    *gen = generation();
                }
                self.gap_text.clear();
                self.gap = self.next_gap(lang, pdfs, i);
            } else {
                self.report(r.and_then(|r| r.map_err(|e| e.to_string())));
            }
        } else if skip {
            self.gap_text.clear();
            self.gap = self.next_gap(lang, pdfs, i + 1);
        }
        open
    }

    /// An entry: title, where it is from, the text (or the changes).
    fn viewer(&mut self, ui: &mut egui::Ui, lang: &Language, f: &Found, pdfs: &SourcebookLibrary) -> Option<SourceRef> {
        let ws = crate::theme::ws(ui);
        let v = &f.view;
        let mut open = None;
        dialog::heading(ui, v.title());
        ui.label(RichText::new(source_line(lang, v, f.own)).size(11.5).color(ws.muted));
        if let Some(o) = origin(lang, f) {
            ui.label(RichText::new(format!("{} {o}", icons::ARROW_BEND_DOWN_RIGHT)).size(11.5).color(ws.accent));
        }
        if f.own && v.changed() && book_changed(&v.entry.key) {
            dialog::warning(ui, lang.tr("The book text changed after your edit (a new import read it better). Show changes compares your text with the new one."));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if let Some(s) = v.entry.source().filter(|s| pdfs.is_linked(&s.book)) {
                if widgets::button(ui, Some(icons::BOOK_OPEN), &lang.tr("Open the book"), Look::Secondary, 24.0).clicked() {
                    crate::book_viewer::set_context(Find::record(&v.entry.file, &v.entry.record, v.title()));
                    open = Some(s);
                }
            }
            printed_switch(ui, lang, pdfs, f);
            if f.own && widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr("Edit definition"), Look::Secondary, 24.0).clicked() {
                self.start_edit(&v.entry.key);
            }
            if v.changed() {
                widgets::check(ui, &mut self.show_changes, &lang.tr("Show changes"));
                if f.own && widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Revert to the original"), Look::Ghost, 24.0).clicked() {
                    self.confirm = Some((v.entry.key.clone(), false));
                }
            }
            if f.own && v.written() && widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), Look::Danger, 24.0).clicked() {
                self.confirm = Some((v.entry.key.clone(), true));
            }
        });
        if let Some((key, delete)) = self.confirm.clone().filter(|(k, _)| *k == v.entry.key) {
            ui.horizontal(|ui| {
                let q = if delete { lang.tr("Delete this entry?") } else { lang.tr("Take back your changes and show the original?") };
                dialog::warning(ui, q);
                if dialog::button(ui, &lang.tr(if delete { "Delete" } else { "Revert" }), true).clicked() {
                    let r = with_own(|s| if delete { s.delete(&key) } else { s.revert(&key) });
                    if matches!(r, Ok(Ok(()))) {
                        record(if delete { knowledge::pack::Op::Delete { key: key.clone() } } else { knowledge::pack::Op::Revert { key: key.clone() } });
                    }
                    self.report(r.and_then(|r| r.map_err(|e| e.to_string())));
                    self.confirm = None;
                    if delete {
                        self.selected = None;
                    }
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    self.confirm = None;
                }
            });
        }
        dialog::rule(ui);
        if self.show_changes && v.changed() {
            changes(ui, v.entry.original.as_deref().unwrap_or_default(), v.text());
        } else {
            text_or_printed(ui, lang, pdfs, f, 13.0);
        }
        open
    }

    /// The editor: title, tags, book and page (written entries), text.
    fn editor(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = crate::theme::ws(ui);
        let Some(d) = self.draft.as_mut() else { return };
        let written = d.new.is_some() || d.key.as_deref().and_then(get).is_some_and(|f| f.view.written());
        dialog::heading(ui, &lang.tr(if d.new.is_some() { "New entry" } else { "Edit definition" }));
        if !written {
            dialog::note(ui, lang.tr("The imported text stays as it is; your version is shown instead, and you can always go back to it."));
        }
        if d.key.as_deref().is_some_and(book_changed) {
            dialog::warning(ui, lang.tr("The book text changed after your edit (a new import read it better). Saving takes the new book text as the one you edited."));
        }
        egui::Grid::new("kb_editor").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            dialog::label(ui, &lang.tr("Title"));
            widgets::text_field(ui, &mut d.title, &lang.tr("Name of the rule or item"), 320.0);
            ui.end_row();
            dialog::label(ui, &lang.tr("Tags"));
            widgets::text_field(ui, &mut d.tags, &lang.tr("e.g. matrix, house rule"), 320.0);
            ui.end_row();
            if written {
                dialog::label(ui, &lang.tr("Book and page"));
                ui.horizontal(|ui| {
                    widgets::text_field(ui, &mut d.book, &lang.tr("Book"), 70.0);
                    widgets::text_field(ui, &mut d.page, &lang.tr("page"), 60.0);
                });
                ui.end_row();
            }
        });
        ui.add_space(4.0);
        dialog::notes_area(ui, "kb_text", &mut d.text, 14, &lang.tr("The text"));
        let mut save = false;
        let mut cancel = false;
        dialog::buttons(ui, |ui| {
            save = dialog::button(ui, &lang.tr("Save"), true).clicked();
            cancel = dialog::button(ui, &lang.tr("Cancel"), false).clicked();
        });
        if d.title.trim().is_empty() && save {
            ui.label(RichText::new(lang.tr("Give the entry a title.")).color(ws.error));
            return;
        }
        if cancel {
            self.draft = None;
            return;
        }
        if save {
            let d = self.draft.take().expect("editing");
            let edit = Edit { title: d.title.trim().to_owned(), tags: knowledge::parse_tags(&d.tags), text: d.text.trim().to_owned() };
            let page: i32 = d.page.trim().parse().unwrap_or(0);
            let r = with_own(|s| match (&d.new, &d.key) {
                (Some(e), _) => {
                    let mut e = e.clone();
                    e.title = edit.title.clone();
                    e.tags = edit.tags.clone();
                    e.book = d.book.trim().to_owned();
                    e.page = page;
                    let key = e.key.clone();
                    s.write(e, &edit).map(|_| key)
                }
                (None, Some(k)) => {
                    let written = s.get(k).is_some_and(|v| v.written());
                    s.set_edit(k, &edit).and_then(|_| if written { s.set_source(k, d.book.trim(), page) } else { Ok(()) }).map(|_| k.clone())
                }
                (None, None) => Ok(String::new()),
            });
            match r {
                Ok(Ok(key)) => {
                    // For the campaigns the base is shared with.
                    if let Some(f) = get(&key) {
                        let edit = f.view.edit.clone().unwrap_or(edit);
                        record(if f.view.written() { knowledge::pack::Op::Write { entry: f.view.entry.clone(), edit } } else { knowledge::pack::Op::Edit { key: key.clone(), edit } });
                    }
                    self.selected = Some(key);
                    self.message = Some((lang.tr("Saved."), false));
                }
                Ok(Err(e)) => self.message = Some((e.to_string(), true)),
                Err(e) => self.message = Some((e, true)),
            }
        }
    }

    fn report(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.message = Some((e, true));
        }
    }

    fn start_import(&mut self, ctx: &egui::Context, lang: &Language, engine: &Arc<Engine>, pdfs: &SourcebookLibrary) {
        if let Err(e) = import::available() {
            self.message = Some((lang.tr(&e.to_string()), true));
            return;
        }
        if pdfs.linked_count() == 0 {
            self.message = Some((lang.tr(&import::ImportError::NoBooks.to_string()), true));
            return;
        }
        let Some(path) = knowledge::default_path() else { return };
        // Made now, so the import can write to it on its own connection.
        if let Err(e) = with_own(|_| ()) {
            self.message = Some((e, true));
            return;
        }
        let r = Running { done: Arc::default(), total: Arc::default(), cancel: Arc::default() };
        let (done, total, cancel) = (r.done.clone(), r.total.clone(), r.cancel.clone());
        let (engine, pdfs) = (engine.clone(), pdfs.clone());
        let started = crate::bg::spawn(ctx, IMPORT_JOB, lang.tr("Importing definitions…"), move || {
            let targets: Vec<import::Target> = import::targets(&engine.store).into_iter().filter(|t| pdfs.is_linked(&t.source.book)).collect();
            total.store(targets.len(), Ordering::Relaxed);
            let results = import::run(&pdfs, &targets, |d, _| done.store(d, Ordering::Relaxed), &cancel);
            let entries: Vec<Entry> = results.iter().filter_map(|(_, r)| if let import::Got::Found(e, _) = r { Some(e.clone()) } else { None }).collect();
            let missing = results.iter().filter(|(_, r)| matches!(r, import::Got::NotFound | import::Got::Ambiguous)).count();
            let whole = !cancel.load(Ordering::Relaxed);
            let saved = Store::open(&path).and_then(|mut s| {
                let n = s.import(&entries)?;
                if whole {
                    s.set_reader()?;
                }
                Ok(n)
            });
            match saved {
                Ok(n) => ImportReport { found: entries.len(), added: n.added, refreshed: n.refreshed, missing, error: None },
                Err(e) => ImportReport { found: entries.len(), added: 0, refreshed: 0, missing, error: Some(e.to_string()) },
            }
        });
        if started {
            self.running = Some(r);
            self.message = None;
        }
    }

    /// Every frame, the window open or not: an import's end, and once a
    /// run, texts an older version read from the books read again in the
    /// background (the GM's edits stay).
    pub fn tick(&mut self, ctx: &egui::Context, lang: &Language, engine: &Arc<Engine>, pdfs: &SourcebookLibrary) {
        self.poll(lang);
        if self.looked || cfg!(test) {
            return;
        }
        self.looked = true;
        // (Only a base that is there: none is made for this.)
        let there = knowledge::default_path().is_some_and(|p| p.is_file());
        if there && pdfs.linked_count() > 0 && import::available().is_ok() && with_own(|s| s.outdated()).unwrap_or(false) {
            self.start_import(ctx, lang, engine, pdfs);
        }
    }

    fn poll(&mut self, lang: &Language) {
        if self.running.is_none() {
            return;
        }
        if let Some(rep) = crate::bg::take::<ImportReport>(IMPORT_JOB) {
            let stopped = self.running.take().is_some_and(|r| r.cancel.load(Ordering::Relaxed));
            // The import wrote on its own connection: read again.
            let mut g = shared();
            if let Some(p) = knowledge::default_path() {
                g.own = Store::open(&p).ok();
            }
            g.changed();
            g.bulk += 1;
            drop(g);
            self.message = Some(match rep.error {
                Some(e) => (e, true),
                None if stopped => (lang.tr("Import stopped."), false),
                None => (lang.tr_fmt("Imported {0} entries ({1} new, {2} read better than before). {3} items have no entry of their own in the books (they are in tables, or named differently).", &[&rep.found, &rep.added, &rep.refreshed, &rep.missing]), false),
            });
        }
    }
}

/// The original and the edit, word by word: taken out struck through in
/// the error colour, put in on the accent colour.
fn changes(ui: &mut egui::Ui, old: &str, new: &str) {
    let ws = crate::theme::ws(ui);
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::proportional(13.0);
    for c in knowledge::diff(old, new) {
        let (text, fmt) = match &c {
            Change::Same(t) => (t, egui::TextFormat { font_id: font.clone(), color: ws.text, ..Default::default() }),
            Change::Removed(t) => (t, egui::TextFormat { font_id: font.clone(), color: ws.error, strikethrough: egui::Stroke::new(1.0_f32, ws.error), ..Default::default() }),
            Change::Added(t) => (t, egui::TextFormat { font_id: font.clone(), color: ws.text, background: ws.well, underline: egui::Stroke::new(1.0_f32, ws.accent), ..Default::default() }),
        };
        job.append(text, 0.0, fmt);
    }
    job.wrap.max_width = ui.available_width();
    ui.add(egui::Label::new(job).wrap().selectable(true));
}

#[cfg(test)]
mod tests {
    #[test]
    fn book_headings_in_title_case() {
        assert_eq!(super::title_case("SLOW MAN’S LEVER (SIMPLE)"), "Slow Man’s Lever (Simple)");
        assert_eq!(super::title_case("THROW CREAM-PIE, SPONGE-CAKE OR FLAN"), "Throw Cream-Pie, Sponge-Cake or Flan");
        assert_eq!(super::title_case("LIFT UP/SET DOWN WIDGET"), "Lift Up/Set Down Widget");
        assert_eq!(super::title_case("Already Mixed"), "Already Mixed");
        assert_eq!(super::title_case("GN WIDG-5 (MMG)"), "GN Widg-5 (MMG)", "no vowel: an abbreviation");
        let cased = std::collections::HashMap::from([("ic".to_owned(), "IC".to_owned()), ("pans".to_owned(), "PANs".to_owned())]);
        assert_eq!(super::title_case_with("TYPES OF IC AND PANS", &cased), "Types of IC and PANs", "as the prose writes them");
    }
}
