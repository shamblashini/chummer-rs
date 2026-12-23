//! The Relationships tab: Contacts, Enemies and Pets & Cohorts sub-tabs
//! (Chummer's `tabPeople` with `ContactControl` and `PetControl` rows).
//!
//! Any entry can be linked to another character file (`.chumrs`, `.chum5`
//! or `.chum5lz`, "Attach Character"); the
//! linked character's name, metatype, gender, age and mugshot are shown in
//! place of the entry's own, and "Open Character" asks the main window to
//! open it in a tab (see [`take_open_request`]). In a campaign the link can
//! name one of its characters instead of a file. The link gives nobody
//! anything: who plays a pet is the GM's to set ([`Played`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chummer_core::command::Command;
use chummer_core::contacts::{self, ContactType, LinkedCharacter, LinkedPath};
use chummer_core::data::DataStore;
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use chummer_sync::msg::AdminRequest;
use chummer_sync::CharacterId;
use eframe::egui::{self, RichText};

use crate::doc::Doc;
use crate::pdf_ui::Status;
use crate::workspace::widgets::{self, Look};
use crate::workspace::{dialog, icons};

const OPEN_REQUEST: &str = "relationships_open_request";

/// Ask the main window to open a character file in a new tab (or switch
/// to it when it is open already).
pub fn request_open(ctx: &egui::Context, path: PathBuf) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN_REQUEST), path));
}

const OPEN_MEMBER: &str = "relationships_open_member";

/// Ask the main window to open a character of the campaign.
pub fn request_open_member(ctx: &egui::Context, id: &CharacterId) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN_MEMBER), id.0.clone()));
}

/// A character of the campaign asked for since the last call (its page's
/// "Open Character").
pub fn take_open_member(ctx: &egui::Context) -> Option<CharacterId> {
    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new(OPEN_MEMBER))).map(CharacterId::new)
}

/// A file asked for by [`request_open`] since the last call.
pub fn take_open_request(ctx: &egui::Context) -> Option<PathBuf> {
    ctx.data_mut(|d| d.remove_temp::<PathBuf>(egui::Id::new(OPEN_REQUEST)))
}

const SUB_TABS: [(ContactType, &str); 3] =
    [(ContactType::Contact, "Contacts"), (ContactType::Enemy, "Enemies"), (ContactType::Pet, "Pets & Cohorts")];

/// A linked file as last loaded, keyed by the `<file>`/`<relative>` it was
/// loaded for so a new link reloads it.
struct Linked {
    key: (String, String),
    state: Result<LinkedCharacter, String>,
    mugshot: Option<egui::TextureHandle>,
}

enum Confirm {
    Delete(String, ContactType),
    Unlink(String),
}

/// A character of the campaign an entry can be linked to.
struct Candidate {
    id: CharacterId,
    name: String,
    metatype: String,
    critter: bool,
    /// Whose it is, when it is another player's (the GM sees all).
    owner: String,
}

/// The characters of `ch`'s campaign that this app has (a player: their
/// own), but not itself; those an entry of `kind` most likely means first.
fn candidates(ch: &Doc, kind: ContactType) -> Vec<Candidate> {
    let Some(b) = ch.backend() else { return Vec::new() };
    let r = b.session().replica();
    let Some(ms) = r.membership() else { return Vec::new() };
    let owner = |id: &CharacterId| ms.characters.iter().find(|c| c.id == *id).and_then(|c| c.owner);
    let called = |p| ms.members.iter().find(|m| m.id == p).map(|m| m.name.clone()).unwrap_or_default();
    let mine = owner(b.id());
    let mut out: Vec<Candidate> = r
        .characters()
        .filter(|id| *id != b.id() && id.0 != chummer_sync::msg::STASH)
        .filter_map(|id| {
            let c = r.character(id)?;
            let has = owner(id);
            Some(Candidate {
                id: id.clone(),
                name: c.display_name(),
                metatype: LinkedCharacter::of(c, Path::new("")).display_metatype(),
                critter: c.flag("iscritter"),
                owner: has.filter(|_| has != mine).map(called).unwrap_or_default(),
            })
        })
        .collect();
    out.sort_by_key(|c| (c.critter != (kind == ContactType::Pet), c.name.to_lowercase()));
    out
}

#[derive(Default)]
pub struct RelationshipsPanel {
    tab: usize,
    /// The GM looks at it: contacts can be hidden from the player.
    pub(crate) gm: bool,
    linked: HashMap<String, Linked>,
    /// The entries whose details are open under their row.
    expanded: HashSet<String>,
    /// An entry to scroll to on the next frame (one just added, or one
    /// asked for from elsewhere), and whether its name takes the keyboard.
    reveal: Option<(String, bool)>,
    confirm: Option<Confirm>,
    lists: Option<std::rc::Rc<Lists>>,
    /// Linked files loading on another thread: contact guid → the key
    /// being loaded.
    loading: HashMap<String, (String, String)>,
    /// The guid of the contact an Attach Character dialog is for.
    attaching: Option<String>,
    /// What the Attach Character menu is narrowed to.
    attach_search: String,
    /// An Add from File dialog is open for this panel.
    importing: bool,
}

/// A linked file, loaded on another thread: the character and its
/// decoded mugshot.
type Loaded = (Result<LinkedCharacter, String>, Option<egui::ColorImage>);

/// The panel's file dialogs (`bg`).
const ATTACH: &str = "dialog:contact-attach";
const IMPORT: &str = "dialog:contacts-import";

/// Drag-and-drop payload: the guid of the entry being dragged.
struct DragContact(String);

/// A stored (light-mode) colour as shown in the current theme, like
/// `ColorManager.GenerateCurrentModeColor`.
fn shown_color(ui: &egui::Ui, rgb: [u8; 3]) -> egui::Color32 {
    let [r, g, b] = if ui.visuals().dark_mode { chummer_core::html_color::dark_mode(rgb) } else { rgb };
    egui::Color32::from_rgb(r, g, b)
}

/// Drop-down lists, read once.
struct Lists {
    fields: HashMap<&'static str, Vec<String>>,
    metatypes: Vec<(String, String, String)>,
    critters: Vec<(String, String, String)>,
}

impl RelationshipsPanel {
    /// Show a contact: the Contacts sub-tab, with its details open.
    pub fn show_contact(&mut self, guid: &str) {
        self.tab = 0;
        self.expanded.insert(guid.to_owned());
        self.reveal = Some((guid.to_owned(), false));
    }

    /// The tab's contents; true when the character changed.
    pub fn ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, status: &mut Status) -> bool {
        let dialogs = self.take_dialogs(ch, status);
        if self.lists.is_none() {
            let _s = crate::trace::span("relationships lists");
            self.lists = Some(std::rc::Rc::new(Lists {
                fields: contacts::CHOICE_LISTS.iter().map(|(f, _, _)| (*f, contacts::choices(store, f))).collect(),
                metatypes: contacts::metatype_choices(store, "metatypes.xml"),
                critters: contacts::metatype_choices(store, "critters.xml"),
            }));
        }
        // Sub-tabs with the number of entries.
        let labels: Vec<String> = SUB_TABS.iter().map(|(k, l)| format!("{}  {}", lang.tr(l), contacts::of_type(ch, *k).len())).collect();
        let items: Vec<&str> = labels.iter().map(String::as_str).collect();
        if let Some(i) = ui.push_id("relationship_tabs", |ui| crate::workspace::controls::tabs(ui, &items, self.tab.min(2))).inner {
            self.tab = i;
        }
        ui.add_space(4.0);
        let kind = SUB_TABS[self.tab.min(2)].0;
        let mut changed = false;
        changed |= self.ws_toolbar(ui, ch, kind, lang, status);
        rule(ui);
        let entries: Vec<Element> = contacts::of_type(ch, kind).into_iter().cloned().collect();
        crate::trace::time("linked contacts", || self.refresh_linked(ui.ctx(), ch, &entries));
        egui::ScrollArea::vertical().id_salt(("relationships", self.tab)).auto_shrink(false).show(ui, |ui| {
            if entries.is_empty() {
                let (title, hint) = match kind {
                    ContactType::Enemy => (lang.tr("No enemies"), lang.tr("Enemies are people who want your character gone; Add Enemy records one.")),
                    ContactType::Pet => (lang.tr("No pets or cohorts"), lang.tr("Pets, cohorts and other companions; Add Pet records one.")),
                    _ => (lang.tr("No contacts yet"), lang.tr("Add Contact adds one, Add from File imports a saved contact or character.")),
                };
                widgets::empty_state(ui, icons::USERS, &title, &hint);
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let cols = Cols::of(ui, kind);
            cols.header(ui, lang);
            let count = entries.len();
            // Room for the pictures only when an entry has one.
            let pictures = entries.iter().any(|c| self.linked.get(&c.get("guid")).is_some_and(|l| l.mugshot.is_some() || l.state.is_err()));
            for (i, c) in entries.iter().enumerate() {
                let guid = c.get("guid");
                let row = ui.push_id(&guid, |ui| {
                    let open = self.expanded.contains(&guid);
                    let r = self.row(ui, ch, c, &cols, (i, count), pictures, lang, &mut changed);
                    if self.reveal.as_ref().is_some_and(|(g, _)| *g == guid) {
                        r.scroll_to_me(Some(egui::Align::Center));
                    }
                    if r.clicked() {
                        if open {
                            self.expanded.remove(&guid);
                        } else {
                            self.expanded.insert(guid.clone());
                        }
                    }
                    if open {
                        changed |= self.details(ui, ch, c, kind, lang, status);
                    }
                });
                changed |= drop_target(ui, ch, &row.response, &guid);
                widgets::rule(ui);
            }
        });
        self.reveal = None;
        changed |= self.confirm_dialog(ui.ctx(), ch, lang);
        // A click or drop that changed the list shows on the next frame.
        if changed || ui.input(|i| i.pointer.any_released()) {
            ui.ctx().request_repaint();
        }
        changed || dialogs
    }

    /// "Attach Character": the dialog on its own thread; the contact is
    /// linked when the file is picked ([`RelationshipsPanel::take_dialogs`]).
    fn start_attach(&mut self, ctx: &egui::Context, ch: &Doc, guid: &str) {
        let dir = ch.file.as_deref().and_then(Path::parent).map(Path::to_owned);
        let open = crate::bg::dialog(ctx, ATTACH, move || {
            let mut dlg = rfd::FileDialog::new().add_filter("Character", &["chumrs", "chum5", "chum5lz"]).add_filter("All files", &["*"]);
            if let Some(dir) = dir {
                dlg = dlg.set_directory(dir);
            }
            dlg.pick_file()
        });
        if open {
            self.attaching = Some(guid.to_owned());
        }
    }

    /// The answers of this panel's file dialogs, once there. Returns true
    /// if the character changed.
    fn take_dialogs(&mut self, ch: &mut Doc, status: &mut Status) -> bool {
        let mut changed = false;
        if self.attaching.is_some() {
            if let Some(f) = crate::bg::take::<Option<PathBuf>>(ATTACH) {
                if let (Some(guid), Some(f)) = (self.attaching.take(), f) {
                    let startup = contacts::startup_dir();
                    changed |= ch.set(Command::LinkContact { contact: guid, file: f.to_string_lossy().into_owned(), startup: startup.to_string_lossy().into_owned() });
                }
                self.attaching = None;
            }
        }
        if self.importing {
            if let Some(r) = crate::bg::take::<Option<(PathBuf, Result<String, String>)>>(IMPORT) {
                self.importing = false;
                if let Some((f, xml)) = r {
                    changed |= import_contacts(ch, &f, xml, status);
                }
            }
        }
        changed
    }

    /// The toolbar: add, add from file, sort.
    fn ws_toolbar(&mut self, ui: &mut egui::Ui, ch: &mut Doc, kind: ContactType, lang: &Language, _status: &mut Status) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let add = match kind {
                ContactType::Contact => "Add Contact",
                ContactType::Enemy => "Add Enemy",
                ContactType::Pet => "Add Pet",
            };
            if widgets::button(ui, Some(icons::USER_PLUS), &lang.tr(add), Look::Primary, 26.0).clicked() {
                changed |= ch.set(Command::AddContact { kind });
                // The new one opens, its name ready to type.
                if let Some(c) = contacts::of_type(ch, kind).last() {
                    let guid = c.get("guid");
                    self.expanded.insert(guid.clone());
                    self.reveal = Some((guid, true));
                }
            }
            if kind == ContactType::Contact
                && widgets::button(ui, Some(icons::FILE_ARROW_UP), &lang.tr("Add from File"), Look::Secondary, 26.0).clicked() && add_from_file(ui.ctx()) {
                    self.importing = true;
                }
            let sort = widgets::button(ui, Some(icons::SORT_ASCENDING), &lang.tr("Sort"), Look::Ghost, 26.0).on_hover_text(lang.tr("Sort the list once; the order is saved"));
            egui::Popup::menu(&sort).show(|ui| changed |= sort_menu(ui, ch, kind, lang));
        });
        ui.add_space(4.0);
        changed
    }

    /// Load the linked files of `entries` whose link is new or changed
    /// (on another thread: a linked save is a whole character file).
    fn refresh_linked(&mut self, ctx: &egui::Context, ch: &Doc, entries: &[Element]) {
        let owner = ch.file.as_deref();
        for (guid, key) in std::mem::take(&mut self.loading) {
            match crate::bg::take::<Loaded>(&format!("linked:{guid}")) {
                Some((state, img)) => {
                    let mugshot = img.map(|i| ctx.load_texture(format!("mugshot_{guid}"), i, egui::TextureOptions::LINEAR));
                    self.linked.insert(guid, Linked { key, state, mugshot });
                }
                None => {
                    self.loading.insert(guid, key);
                }
            }
        }
        let mut startup = None;
        for c in entries {
            let guid = c.get("guid");
            if let Some(m) = contacts::member_of(c) {
                self.refresh_member(ctx, ch, guid, m);
                continue;
            }
            let key = (c.get("file"), c.get("relative"));
            if !contacts::is_linked(c) {
                self.linked.remove(&guid);
                continue;
            }
            if self.linked.get(&guid).is_some_and(|l| l.key == key) || self.loading.get(&guid) == Some(&key) {
                continue;
            }
            let startup = startup.get_or_insert_with(contacts::startup_dir);
            let found = match contacts::resolve(c, startup, owner) {
                Some(f) => f,
                None => continue,
            };
            let job = move || -> Loaded {
                let state = match found {
                    LinkedPath::Found(p) => LinkedCharacter::load(&p),
                    LinkedPath::Missing(f) => Err(missing(&f)),
                };
                let img = state.as_ref().ok().and_then(|l| l.mugshot.as_deref()).and_then(decode_mugshot);
                (state, img)
            };
            // A load of an older link still running: try again next frame.
            if crate::bg::spawn(ctx, format!("linked:{guid}"), "Loading linked characters…", job) {
                self.loading.insert(guid, key);
            }
        }
    }

    /// An entry linked to a character of the campaign: read again when
    /// that character changed; nothing when this app doesn't have it.
    fn refresh_member(&mut self, ctx: &egui::Context, ch: &Doc, guid: String, member: String) {
        let Some(session) = ch.backend().map(|b| b.session()) else {
            self.linked.remove(&guid);
            return;
        };
        // Busy: what was read last stays for now.
        let Some(r) = session.try_replica() else { return };
        let id = CharacterId::new(member.as_str());
        let Some(c) = r.character(&id) else {
            self.linked.remove(&guid);
            return;
        };
        let key = (member, format!("{:?}/{}", r.version(&id), r.outbox(&id).len()));
        if self.linked.get(&guid).is_some_and(|l| l.key == key) || self.loading.contains_key(&guid) {
            return;
        }
        let l = LinkedCharacter::of(c, Path::new(""));
        // Only a new picture takes time.
        let before = self.linked.get(&guid).and_then(|x| x.state.as_ref().ok()).and_then(|x| x.mugshot.as_ref());
        if l.mugshot.is_none() || l.mugshot.as_ref() == before {
            let mugshot = self.linked.remove(&guid).and_then(|x| x.mugshot).filter(|_| l.mugshot.is_some());
            self.linked.insert(guid, Linked { key, state: Ok(l), mugshot });
            return;
        }
        let job = move || -> Loaded {
            let img = l.mugshot.as_deref().and_then(decode_mugshot);
            (Ok(l), img)
        };
        if crate::bg::spawn(ctx, format!("linked:{guid}"), "Loading linked characters…", job) {
            self.loading.insert(guid, key);
        }
    }

    /// The Attach Character menu in a campaign: its characters, and the
    /// file dialog last.
    fn attach_menu(&mut self, ui: &mut egui::Ui, ch: &mut Doc, guid: &str, kind: ContactType, lang: &Language) -> bool {
        let ws = crate::theme::ws(ui);
        let all = candidates(ch, kind);
        let mut picked = None;
        ui.set_width(280.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        if all.len() > 10 {
            widgets::text_field(ui, &mut self.attach_search, &lang.tr("Search"), 280.0);
            ui.add_space(4.0);
        } else {
            self.attach_search.clear();
        }
        let q = self.attach_search.trim().to_lowercase();
        let shown: Vec<&Candidate> = all.iter().filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q) || c.metatype.to_lowercase().contains(&q)).collect();
        if shown.is_empty() {
            let gm = ch.backend().is_some_and(|b| b.is_gm());
            let text = if !all.is_empty() {
                "Nothing found"
            } else if gm {
                "No other characters in this campaign yet. Add a critter on the campaign's page."
            } else {
                "You have no other characters in this campaign. Your GM can attach one of theirs."
            };
            ui.add(egui::Label::new(RichText::new(lang.tr(text)).size(12.0).color(ws.muted)).wrap());
            ui.add_space(4.0);
        }
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for critters in [kind == ContactType::Pet, kind != ContactType::Pet] {
                let mut some = shown.iter().filter(|c| c.critter == critters).peekable();
                if some.peek().is_none() {
                    continue;
                }
                ui.add_space(4.0);
                caption(ui, &lang.tr(if critters { "Critters" } else { "Characters" }));
                for c in some {
                    let note = if c.owner.is_empty() { c.metatype.clone() } else { format!("{}, {}", c.metatype, c.owner) };
                    if widgets::menu_entry(ui, false, Some(if critters { icons::PAW_PRINT } else { icons::USER }), &c.name, &note, true) {
                        picked = Some(*c);
                    }
                }
            }
        });
        ui.add_space(4.0);
        widgets::rule(ui);
        ui.add_space(4.0);
        if widgets::menu_entry(ui, false, Some(icons::FILE_ARROW_UP), &lang.tr("From a file…"), "", true) {
            self.start_attach(ui.ctx(), ch, guid);
        }
        let Some(c) = picked else { return false };
        // A pet keeps its name and metatype when it leaves the campaign; a
        // contact's true name is not for its player to read here.
        let (name, metatype) = if kind == ContactType::Pet { (c.name.clone(), c.metatype.clone()) } else { Default::default() };
        ch.set(Command::LinkContactMember { contact: guid.to_owned(), character: c.id.0.clone(), name, metatype })
    }

    fn linked_of(&self, guid: &str) -> Option<&LinkedCharacter> {
        self.linked.get(guid).and_then(|l| l.state.as_ref().ok())
    }

    /// One entry as a line to read: who they are, what they do, what
    /// they are worth. A click opens its details.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut egui::Ui, ch: &mut Doc, c: &Element, cols: &Cols, (index, count): (usize, usize), pictures: bool, lang: &Language, changed: &mut bool) -> egui::Response {
        let ws = crate::theme::ws(ui);
        let guid = c.get("guid");
        let linked = self.linked_of(&guid).cloned();
        let open = self.expanded.contains(&guid);
        let name = linked.as_ref().map_or_else(|| c.get("name"), |l| l.name.clone());
        let metatype = linked.as_ref().map_or_else(|| c.get("metatype"), |l| l.display_metatype());
        let r = widgets::table_row(ui, &guid, open, ROW_H, |ui| {
            widgets::cell(ui, HANDLE_W, ROW_H, |ui| *changed |= self.order_handle(ui, ch, &guid, index, count, lang));
            widgets::cell(ui, cols.name, ROW_H, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(icons::icon(if open { icons::CARET_DOWN } else { icons::CARET_RIGHT }, 12.0, ws.muted));
                if pictures {
                    widgets::cell(ui, 28.0, ROW_H, |ui| self.mugshot(ui, &guid, 28.0));
                }
                // What is true of this one only, after the name.
                let mut marks: Vec<(&str, String)> = Vec::new();
                if !c.get("notes").is_empty() {
                    marks.push((icons::NOTE, c.get("notes")));
                }
                if self.gm && chummer_core::hidden::hint(c).is_some() {
                    marks.push((icons::EYE_SLASH, lang.tr("The player doesn't know of them")));
                }
                if contacts::is_linked(c) {
                    marks.push((icons::LINK, lang.tr("Linked to a character file")));
                } else if contacts::member_of(c).is_some() && linked.is_some() {
                    marks.push((icons::LINK, lang.tr("Linked to a character of the campaign")));
                }
                let mut flags = Vec::new();
                if cols.rating > 0.0 {
                    for (key, label) in FLAGS {
                        if flag(ch, c, key) {
                            flags.push(lang.tr(label));
                        }
                    }
                }
                let font = egui::FontId::proportional(11.5);
                let taken: f32 = marks.len() as f32 * 21.0 + flags.iter().map(|f| widgets::text_width(ui, f, &font) + 22.0).sum::<f32>();
                let room = (ui.available_width() - taken).max(60.0);
                let (text, ink) = if name.is_empty() { (lang.tr("No name"), ws.muted) } else { (name.clone(), ws.text) };
                let bold = widgets::bold(13.0);
                let fitted = widgets::fit_text(ui, &text, &bold, room);
                let cut = fitted != text;
                let r = ui.label(RichText::new(fitted).font(bold).color(ink));
                if cut {
                    r.on_hover_text(text);
                }
                for f in &flags {
                    widgets::small_chip(ui, f, ws.muted);
                }
                for (glyph, tip) in marks {
                    let ink = match glyph {
                        icons::NOTE => shown_color(ui, contacts::notes_color(c)),
                        icons::EYE_SLASH => ws.accent,
                        _ => ws.muted,
                    };
                    ui.label(icons::icon(glyph, 13.0, ink)).on_hover_text(tip);
                }
            });
            let text = |ui: &mut egui::Ui, w: f32, t: String| {
                if w > 0.0 {
                    widgets::cell(ui, w, ROW_H, |ui| ui.add(egui::Label::new(RichText::new(t).size(12.5).color(ws.muted)).truncate()));
                }
            };
            text(ui, cols.role, lang.data_name("contacts.xml", "", &c.get("role")));
            text(ui, cols.location, c.get("location"));
            text(ui, cols.metatype, metatype.clone());
            if cols.rating > 0.0 {
                for v in [c.get_i32("connection").unwrap_or(1), contacts::loyalty(ch, c)] {
                    widgets::cell(ui, cols.rating, ROW_H, |ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(widgets::mono(v.to_string(), 13.5, ws.accent))));
                }
            }
        });
        // The colour the entry was given in Chummer, on its edge.
        if let Some([_, red, g, b]) = contacts::preferred_color(c) {
            let edge = egui::Rect::from_min_size(r.rect.min, egui::vec2(3.0, r.rect.height()));
            ui.painter().rect_filled(edge, 0.0, shown_color(ui, [red, g, b]));
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// The open entry: its fields, notes, linked character and Delete.
    fn details(&mut self, ui: &mut egui::Ui, ch: &mut Doc, c: &Element, kind: ContactType, lang: &Language, status: &mut Status) -> bool {
        let guid = c.get("guid");
        let linked = self.linked_of(&guid).cloned();
        let linked = linked.as_ref();
        let lists = self.lists.clone().expect("lists loaded");
        let read_only = kind != ContactType::Pet && c.child("readonly").is_some_and(|r| !r.text().trim().eq_ignore_ascii_case("false"));
        let focus = self.reveal.as_ref().is_some_and(|(g, f)| *g == guid && *f);
        let mut changed = false;
        egui::Frame::new().inner_margin(egui::Margin { left: DETAILS_IN, right: 12, top: 8, bottom: 14 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(12.0, 10.0);
            let total = ui.available_width();
            let n = ((total + 12.0) / 232.0).floor().clamp(1.0, 4.0);
            let w = ((total - 12.0 * (n - 1.0)) / n).floor().min(340.0);
            if kind == ContactType::Pet {
                in_rows(ui, |ui| {
                    field(ui, &lang.tr("Name"), w, |ui| changed |= name_field(ui, ch, c, linked, lang, w, focus));
                    field(ui, &lang.tr("Metatype"), w, |ui| match linked {
                        Some(l) => read_only_field(ui, "metatype", &l.display_metatype(), w),
                        None => changed |= metatype_field(ui, ch, &guid, c, &lists.critters, lang, w),
                    });
                    if let Some(p) = linked.and_then(|_| Played::of(ch, c)) {
                        field(ui, &lang.tr("Played by"), w, |ui| p.ui(ui, ch, &guid, lang, w));
                    }
                });
                changed |= notes_field(ui, ch, c, lang);
            } else {
                let max = chummer_core::chargen::connection_maximum(ch);
                let forced = contacts::forced(ch, c);
                let group = contacts::is_group(ch, c);
                in_rows(ui, |ui| {
                    field(ui, &lang.tr("Name"), w, |ui| changed |= name_field(ui, ch, c, linked, lang, w, focus));
                    field(ui, &lang.tr("Archetype"), w, |ui| changed |= combo_field(ui, ch, &guid, c, "role", &lists.fields["role"], "contacts.xml", lang, w, true));
                    field(ui, &lang.tr("Location"), w, |ui| changed |= text_field(ui, ch, &guid, c, "location", w, true));
                    field(ui, &lang.tr("Connection"), 96.0, |ui| changed |= int_field(ui, ch, &guid, c, "connection", 1..=max, !read_only, lang));
                    // Fixed by a group or a quality: what it counts as.
                    field(ui, &lang.tr("Loyalty"), 96.0, |ui| changed |= int_field(ui, ch, &guid, c, "loyalty", 1..=6, !(read_only || group || forced.loyalty), lang));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let group_free = c.get_bool("groupenabled").unwrap_or(true);
                    for (key, label) in FLAGS {
                        let enabled = !read_only && !(key == "free" && forced.free) && !(key == "group" && (forced.group || !group_free));
                        changed |= flag_field(ui, ch, &guid, c, key, &lang.tr(label), enabled);
                    }
                });
                changed |= notes_field(ui, ch, c, lang);
                in_rows(ui, |ui| {
                    field(ui, &lang.tr("Type"), w, |ui| changed |= combo_field(ui, ch, &guid, c, "contacttype", &lists.fields["contacttype"], "contacts.xml", lang, w, true));
                    field(ui, &lang.tr("Metatype"), w, |ui| match linked {
                        Some(l) => read_only_field(ui, "metatype", &l.display_metatype(), w),
                        None => changed |= metatype_field(ui, ch, &guid, c, &lists.metatypes, lang, w),
                    });
                    field(ui, &lang.tr("Gender"), w, |ui| changed |= linked_or_combo(ui, ch, &guid, c, "gender", linked.map(|l| l.gender.clone()), &lists.fields["gender"], lang, w));
                    field(ui, &lang.tr("Age"), w, |ui| changed |= linked_or_combo(ui, ch, &guid, c, "age", linked.map(|l| l.age.clone()), &lists.fields["age"], lang, w));
                    for (key, label) in [("personallife", "Personal Life"), ("preferredpayment", "Preferred Payment"), ("hobbiesvice", "Hobbies/Vice")] {
                        field(ui, &lang.tr(label), w, |ui| changed |= combo_field(ui, ch, &guid, c, key, &lists.fields[key], "contacts.xml", lang, w, true));
                    }
                });
            }
            changed |= self.link_and_delete(ui, ch, c, kind, lang, status, read_only);
        });
        changed
    }

    /// The drag handle (Chummer drags the whole `ContactControl`) and Move
    /// Up / Move Down buttons.
    fn order_handle(&mut self, ui: &mut egui::Ui, ch: &mut Doc, guid: &str, index: usize, count: usize, lang: &Language) -> bool {
        let mut changed = false;
        let ws = crate::theme::ws(ui);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let id = egui::Id::new(("contact_drag", guid));
            let handle = ui
                .dnd_drag_source(id, DragContact(guid.to_owned()), |ui| {
                    ui.add_sized([HANDLE_W, ROW_H], egui::Label::new(icons::icon(icons::DOTS_SIX_VERTICAL, 14.0, ws.muted)));
                })
                .response;
            // The drag source only senses drags: a click area on top of it
            // takes the right-click (egui finds click and drag targets
            // separately, so dragging still works).
            let menu = ui.interact(handle.rect, id.with("menu"), egui::Sense::click());
            menu.on_hover_text(lang.tr("Drag to reorder; right-click to move up or down")).context_menu(|ui| {
                if ui.add_enabled(index > 0, egui::Button::new(lang.tr("Move Up"))).clicked() {
                    changed |= ch.set(Command::MoveContactStep { contact: guid.to_owned(), up: true });
                    ui.close();
                }
                if ui.add_enabled(index + 1 < count, egui::Button::new(lang.tr("Move Down"))).clicked() {
                    changed |= ch.set(Command::MoveContactStep { contact: guid.to_owned(), up: false });
                    ui.close();
                }
            });
        });
        changed
    }

    fn mugshot(&self, ui: &mut egui::Ui, guid: &str, size: f32) {
        match self.linked.get(guid) {
            Some(Linked { mugshot: Some(t), .. }) => {
                let s = t.size_vec2();
                let scale = size / s.x.max(s.y).max(1.0);
                ui.image((t.id(), s * scale));
            }
            Some(Linked { state: Err(e), .. }) => {
                ui.label(icons::icon(icons::WARNING, 16.0, crate::theme::ws(ui).warning)).on_hover_text(e);
            }
            _ => {}
        }
    }

    /// The linked character file, and Delete at the right edge.
    #[allow(clippy::too_many_arguments)]
    fn link_and_delete(&mut self, ui: &mut egui::Ui, ch: &mut Doc, c: &Element, kind: ContactType, lang: &Language, status: &mut Status, read_only: bool) -> bool {
        let guid = c.get("guid");
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let member = contacts::member_of(c);
            let here = self.linked.contains_key(&guid) || self.loading.contains_key(&guid);
            if let Some(m) = member.filter(|_| here || self.gm) {
                if here {
                    if widgets::button(ui, Some(icons::LINK), &lang.tr("Open Character"), Look::Secondary, 24.0).clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(OPEN_MEMBER), m));
                    }
                } else {
                    ui.label(icons::icon(icons::WARNING, 14.0, crate::theme::ws(ui).warning));
                    ui.label(lang.tr("Its character is no longer in the campaign"));
                }
                if widgets::button(ui, None, &lang.tr("Remove Character"), Look::Ghost, 24.0).clicked() {
                    self.confirm = Some(Confirm::Unlink(guid.clone()));
                }
            } else if contacts::is_linked(c) {
                if widgets::button(ui, Some(icons::LINK), &lang.tr("Open Character"), Look::Secondary, 24.0).on_hover_text(crate::app_io::shown_name(Path::new(&c.get("file")))).clicked() {
                    match contacts::resolve(c, &contacts::startup_dir(), ch.file.as_deref()) {
                        Some(LinkedPath::Found(p)) => request_open(ui.ctx(), p),
                        _ => *status = Some((lang.tr_fmt("The save file {0} could not be found.", &[&crate::app_io::shown_name(Path::new(&c.get("file")))]), true)),
                    }
                }
                if widgets::button(ui, None, &lang.tr("Remove Character"), Look::Ghost, 24.0).clicked() {
                    self.confirm = Some(Confirm::Unlink(guid.clone()));
                }
                if widgets::icon_button(ui, icons::ARROWS_CLOCKWISE, 24.0).on_hover_text(lang.tr("Read the linked file again")).clicked() {
                    self.linked.remove(&guid);
                }
            } else {
                let r = widgets::button(ui, Some(icons::PAPERCLIP), &lang.tr("Attach Character"), Look::Secondary, 24.0);
                if ch.is_online() {
                    let r = r.on_hover_text(lang.tr("Their name, metatype and picture then come from a character of the campaign, or a character file."));
                    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| changed |= self.attach_menu(ui, ch, &guid, kind, lang));
                } else if r.on_hover_text(lang.tr("Their name, metatype and picture then come from their own character file.")).clicked() {
                    self.start_attach(ui.ctx(), ch, &guid);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled_ui(!read_only, |ui| widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), Look::Ghost, 24.0)).inner.clicked() {
                    self.confirm = Some(Confirm::Delete(guid.clone(), kind));
                }
                if self.gm {
                    let hidden = chummer_core::hidden::hint(c).is_some();
                    let (icon, text) = if hidden { (icons::EYE, "Reveal to the player") } else { (icons::EYE_SLASH, "Hide from the player") };
                    if widgets::button(ui, Some(icon), &lang.tr(text), Look::Ghost, 24.0).clicked() {
                        changed |= ch.run(Command::SetHidden { container: "contacts".into(), guid: guid.clone(), hidden: (!hidden).then(String::new) }, status).is_some();
                    }
                }
            });
        });
        changed
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, ch: &mut Doc, lang: &Language) -> bool {
        let Some(confirm) = &self.confirm else { return false };
        let (title, text, ok) = match confirm {
            Confirm::Delete(_, ContactType::Enemy) => (lang.tr("Delete"), lang.tr("Are you sure you want to delete this Enemy?"), lang.tr("Delete")),
            Confirm::Delete(..) => (lang.tr("Delete"), lang.tr("Are you sure you want to delete this Contact?"), lang.tr("Delete")),
            Confirm::Unlink(g) if ch.items("contacts", "contact").into_iter().any(|c| c.get("guid") == *g && contacts::member_of(c).is_some()) => (
                lang.tr("Remove Character Association"),
                lang.tr("The character stays in the campaign, with whoever plays it."),
                lang.tr("Remove Character"),
            ),
            Confirm::Unlink(_) => (
                lang.tr("Remove Character Association"),
                lang.tr("Are you sure you want to remove this Character association?\\nThe save file will NOT be deleted."),
                lang.tr("Remove Character"),
            ),
        };
        let mut choice = None;
        dialog::modal(ctx, "relationships_confirm", 380.0, |ui| {
            dialog::heading(ui, &title);
            ui.label(text.replace("\\n", "\n"));
            dialog::buttons(ui, |ui| {
                if dialog::button(ui, &ok, true).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    choice = Some(false);
                }
            });
        });
        let Some(yes) = choice else { return false };
        let confirm = self.confirm.take();
        if !yes {
            return false;
        }
        match confirm {
            Some(Confirm::Delete(guid, _)) => {
                self.linked.remove(&guid);
                ch.set(Command::RemoveContact { contact: guid })
            }
            Some(Confirm::Unlink(guid)) => {
                self.linked.remove(&guid);
                ch.set(Command::UnlinkContact { contact: guid })
            }
            None => false,
        }
    }
}

/// Who plays a pet that is a character of the campaign, for its GM.
struct Played {
    id: CharacterId,
    /// The player of the pet's owner, and whoever plays the pet now.
    player: (chummer_net::EndpointId, String),
    now: Option<(chummer_net::EndpointId, String)>,
    /// The player doesn't know of the pet.
    hidden: bool,
}

impl Played {
    fn of(ch: &Doc, c: &Element) -> Option<Played> {
        let b = ch.backend().filter(|b| b.is_gm())?;
        let id = CharacterId::new(contacts::member_of(c)?);
        let r = b.session().replica();
        let ms = r.membership()?;
        let of = |id: &CharacterId| {
            let o = ms.characters.iter().find(|c| c.id == *id)?.owner?;
            Some((o, ms.members.iter().find(|m| m.id == o).map(|m| m.name.clone()).unwrap_or_default()))
        };
        Some(Played { player: of(b.id())?, now: of(&id), hidden: chummer_core::hidden::hint(c).is_some(), id })
    }

    /// The field: the GM or the owner's player (not while the pet is
    /// hidden from them).
    fn ui(&self, ui: &mut egui::Ui, ch: &Doc, guid: &str, lang: &Language, width: f32) {
        let gm = lang.tr("The GM");
        let now = self.now.as_ref().map(|n| n.0);
        let shown = self.now.as_ref().map_or(gm.as_str(), |n| n.1.as_str());
        let mut to = None;
        widgets::dropdown(ui, ("pet_played_by", guid), Some(icons::USER), "", shown, None, &lang.tr("Who can open its sheet and change it"), egui::vec2(width, 24.0), |ui| {
            ui.set_width((width - 12.0).max(200.0));
            if widgets::menu_entry(ui, now.is_none(), Some(icons::USER), &gm, "", true) {
                to = Some(None);
            }
            let on = now == Some(self.player.0);
            let blocked = self.hidden && !on;
            if widgets::menu_entry(ui, on, Some(icons::USER), &self.player.1, &if blocked { lang.tr("reveal the pet first") } else { String::new() }, !blocked) {
                to = Some(Some(self.player.0));
            }
        });
        if let (Some(owner), Some(b)) = (to.filter(|t| *t != now), ch.backend()) {
            b.session().admin_now(AdminRequest::SetOwner { id: self.id.clone(), owner });
        }
    }
}

/// Drag and drop onto a row: a line shows where the dragged entry goes
/// (above the row when the pointer is in its upper half, else below);
/// releasing moves it there.
fn drop_target(ui: &mut egui::Ui, ch: &mut Doc, row: &egui::Response, guid: &str) -> bool {
    let Some(dragged) = row.dnd_hover_payload::<DragContact>() else { return false };
    if dragged.0 == guid {
        return false;
    }
    let Some(pos) = ui.ctx().pointer_interact_pos() else { return false };
    let after = pos.y > row.rect.center().y;
    let y = if after { row.rect.bottom() } else { row.rect.top() };
    let stroke = egui::Stroke::new(2.0_f32, crate::theme::accent(ui));
    ui.painter().hline(row.rect.x_range(), y, stroke);
    match row.dnd_release_payload::<DragContact>() {
        Some(p) => ch.set(Command::MoveContact { contact: p.0.clone(), target: guid.to_owned(), after }),
        None => false,
    }
}

fn missing(file: &str) -> String {
    format!("The save file {file} could not be found.")
}

/// A base64 PNG/JPEG mugshot, decoded.
fn decode_mugshot(b64: &str) -> Option<egui::ColorImage> {
    let bytes = contacts::decode_base64(b64)?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// "Add from File": the dialog and the read, on another thread; the
/// contacts are added by [`RelationshipsPanel::take_dialogs`].
fn add_from_file(ctx: &egui::Context) -> bool {
    crate::bg::dialog(ctx, IMPORT, || {
        let f = rfd::FileDialog::new().add_filter("XML", &["xml"]).add_filter("All files", &["*"]).pick_file()?;
        let xml = std::fs::read_to_string(&f).map_err(|e| e.to_string());
        Some((f, xml))
    })
}

/// Contacts from a Chummer contacts XML file read by [`add_from_file`].
fn import_contacts(ch: &mut Doc, f: &Path, xml: Result<String, String>, status: &mut Status) -> bool {
    match xml.and_then(|xml| ch.apply(Command::ImportContacts { xml }).map_err(|e| e.reason)) {
        Ok(r) => {
            let n = r.count.unwrap_or(0);
            *status = Some((format!("Added {n} contacts from {}", crate::app_io::shown_name(f)), false));
            n > 0
        }
        Err(e) => {
            *status = Some((format!("{}: {e}", crate::app_io::shown_name(f)), true));
            false
        }
    }
}

/// The name box; the linked character's name, read-only, when linked.
fn name_field(ui: &mut egui::Ui, ch: &mut Doc, c: &Element, linked: Option<&LinkedCharacter>, lang: &Language, width: f32, focus: bool) -> bool {
    match linked {
        Some(l) => {
            ui.add_enabled_ui(false, |ui| widgets::preset_input(ui, "name", &mut l.name.clone(), &[], "", width)).inner.on_disabled_hover_text(if l.path.as_os_str().is_empty() { lang.tr("The linked character's") } else { l.path.display().to_string() });
            false
        }
        None => {
            let mut v = c.get("name");
            let r = {
                widgets::preset_input(ui, "name", &mut v, &[], &lang.tr("Name"), width)
            };
            if focus {
                r.request_focus();
            }
            r.changed() && set_field(ch, &c.get("guid"), "name", v)
        }
    }
}

fn set_field(ch: &mut Doc, guid: &str, key: &str, value: String) -> bool {
    ch.set(Command::SetContactField { contact: guid.to_owned(), key: key.to_owned(), value })
}

fn text_field(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, key: &str, width: f32, enabled: bool) -> bool {
    let mut v = c.get(key);
    let r = {
        ui.add_enabled_ui(enabled, |ui| widgets::preset_input(ui, key, &mut v, &[], "", width)).inner
    };
    r.changed() && set_field(ch, guid, key, v)
}

/// Connection and loyalty: a stepper.
#[allow(clippy::too_many_arguments)]
fn int_field(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, key: &str, range: std::ops::RangeInclusive<i32>, enabled: bool, lang: &Language) -> bool {
    let mut v = c.get_i32(key).unwrap_or(1);
    if key == "loyalty" {
        v = contacts::loyalty(ch, c);
    }
    if !enabled {
        // Read-only (set by what added it): the number as text.
        let ws = crate::theme::ws(ui);
        ui.label(RichText::new(v.to_string()).font(widgets::bold(13.0)).color(ws.text));
        return false;
    }
    let changed = {
        let what = if key == "loyalty" { lang.tr("Loyalty") } else { lang.tr("Connection") };
        let (lo, hi) = (*range.start(), *range.end());
        ui.add_enabled_ui(enabled, |ui| widgets::num_stepper(ui, key, &mut v, lo, hi, &lang.tr_fmt("Lower {0}", &[&what]), &lang.tr_fmt("Raise {0}", &[&what]))).inner.changed()
    };
    changed && set_field(ch, guid, key, v.to_string())
}

/// The yes-or-no facts of a contact, as saved and as named.
const FLAGS: [(&str, &str); 4] = [("free", "Free"), ("group", "Group"), ("blackmail", "Blackmail"), ("family", "Family")];

/// Whether a flag counts: set on the entry, or by a quality.
fn flag(ch: &Doc, c: &Element, key: &str) -> bool {
    match key {
        "free" => contacts::is_free(ch, c),
        "group" => contacts::is_group(ch, c),
        _ => c.get_bool(key).unwrap_or(false),
    }
}

fn flag_field(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, key: &str, label: &str, enabled: bool) -> bool {
    let on = flag(ch, c, key);
    let clicked = ui.add_enabled_ui(enabled, |ui| widgets::check_box(ui, on, label)).inner.clicked();
    clicked && set_field(ch, guid, key, if on { "False" } else { "True" }.to_owned())
}

/// Fields side by side, wrapped, their tops in line.
fn in_rows(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(ui.available_width(), 42.0);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true), add);
}

/// A field with its caption over it.
fn field(ui: &mut egui::Ui, label: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(width, 42.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 4.0;
        caption(ui, label);
        ui.push_id(label, add);
    });
}

/// The notes, in the colour they were given; the swatch beside the
/// caption changes it.
fn notes_field(ui: &mut egui::Ui, ch: &mut Doc, c: &Element, lang: &Language) -> bool {
    let guid = c.get("guid");
    let rgb = contacts::notes_color(c);
    let mut changed = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let stored = c.get("notes").replace("\r\n", "\n");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            caption(ui, &lang.tr("Notes"));
            if !stored.is_empty() {
                let swatch = dialog::swatch(ui, shown_color(ui, rgb)).on_hover_text(lang.tr("The colour of these notes"));
                egui::Popup::menu(&swatch).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    // The picker edits the stored (light-mode) colour.
                    let mut col = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    if egui::widgets::color_picker::color_picker_color32(ui, &mut col, egui::widgets::color_picker::Alpha::Opaque) {
                        changed |= ch.set(Command::SetContactNotes { contact: guid.clone(), notes: None, color: [col.r(), col.g(), col.b()] });
                    }
                });
            }
        });
        let mut text = stored;
        let ink = shown_color(ui, rgb);
        let r = ui.push_id("notes", |ui| dialog::text_area(ui, &mut text, 2, ink)).inner;
        if r.changed() {
            changed |= set_field(ch, &guid, "notes", text);
        }
    });
    changed
}

/// The Sort menu: sorts the entries of `kind` once (a command, so it is
/// one undo step and is saved). Chummer's "Swap Ordering" only switched
/// the panel's flow; a sort changes the order Chummer shows too.
fn sort_menu(ui: &mut egui::Ui, ch: &mut Doc, kind: ContactType, lang: &Language) -> bool {
    let mut changed = false;
    for by in contacts::ContactSort::ALL {
        let label = lang.tr_fmt("By {0}", &[&lang.tr(by.label())]);
        if ui.button(label).clicked() {
            changed |= ch.set(Command::SortContacts { kind, by });
            ui.close();
        }
    }
    changed
}

/// How high an entry's line is.
const ROW_H: f32 = 38.0;
/// The drag handle before a row.
const HANDLE_W: f32 = 14.0;
/// The details start under the name.
const DETAILS_IN: i8 = 54;

/// The columns of the lines; 0 wide: not shown (a narrow page leaves the
/// location, then the archetype, to the details).
struct Cols {
    name: f32,
    role: f32,
    location: f32,
    metatype: f32,
    rating: f32,
}

impl Cols {
    fn of(ui: &egui::Ui, kind: ContactType) -> Cols {
        let of = |spec: &[f32]| widgets::table_columns(ui, spec);
        if kind == ContactType::Pet {
            let w = of(&[HANDLE_W, 0.0, 260.0]);
            return Cols { name: w[1], role: 0.0, location: 0.0, metatype: w[2], rating: 0.0 };
        }
        let width = ui.available_width();
        let share = |f: f32| ((width - 260.0) * f).floor();
        if width >= 780.0 {
            let w = of(&[HANDLE_W, 0.0, share(0.26), share(0.26), RATING_W, RATING_W]);
            Cols { name: w[1], role: w[2], location: w[3], metatype: 0.0, rating: RATING_W }
        } else if width >= 540.0 {
            let w = of(&[HANDLE_W, 0.0, share(0.42), RATING_W, RATING_W]);
            Cols { name: w[1], role: w[2], location: 0.0, metatype: 0.0, rating: RATING_W }
        } else {
            let w = of(&[HANDLE_W, 0.0, RATING_W, RATING_W]);
            Cols { name: w[1], role: 0.0, location: 0.0, metatype: 0.0, rating: RATING_W }
        }
    }

    fn header(&self, ui: &mut egui::Ui, lang: &Language) {
        let mut caps = vec![(String::new(), HANDLE_W, false)];
        for (text, w, right) in [("Name", self.name, false), ("Archetype", self.role, false), ("Location", self.location, false), ("Metatype", self.metatype, false), ("Connection", self.rating, true), ("Loyalty", self.rating, true)] {
            if w > 0.0 {
                caps.push((lang.tr(text), w, right));
            }
        }
        let text: Vec<&str> = caps.iter().map(|c| c.0.as_str()).collect();
        let widths: Vec<f32> = caps.iter().map(|c| c.1).collect();
        let right: Vec<bool> = caps.iter().map(|c| c.2).collect();
        widgets::table_header_aligned(ui, &text, &widths, &right);
    }
}

/// Connection and Loyalty.
const RATING_W: f32 = 84.0;

/// A field caption ("Location"): muted small text.
fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(crate::theme::ws(ui).muted));
}

/// A line under the toolbar and between entries.
fn rule(ui: &mut egui::Ui) {
    ui.add_space(2.0);
    widgets::rule(ui);
    ui.add_space(2.0);
}

/// A disabled text box showing a linked character's value.
fn read_only_field(ui: &mut egui::Ui, key: &str, text: &str, width: f32) {
    ui.add_enabled_ui(false, |ui| widgets::preset_input(ui, key, &mut text.to_owned(), &[], "", width));
}

/// An editable drop-down (Chummer's combo boxes accept free text): a text
/// box with the `choices` behind a chevron inside it.
#[allow(clippy::too_many_arguments)]
fn combo_field(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, key: &str, choices: &[String], data_file: &str, lang: &Language, width: f32, enabled: bool) -> bool {
    let presets: Vec<(String, String)> = choices.iter().map(|v| (v.clone(), lang.data_name(data_file, "", v))).collect();
    preset_field(ui, ch, guid, c, key, &presets, width, enabled)
}

/// A contact's text field with presets (value, label).
#[allow(clippy::too_many_arguments)]
fn preset_field(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, key: &str, presets: &[(String, String)], width: f32, enabled: bool) -> bool {
    let mut v = c.get(key);
    let r = ui.add_enabled_ui(enabled, |ui| widgets::preset_input(ui, key, &mut v, presets, "", width)).inner;
    r.changed() && set_field(ch, guid, key, v)
}

#[allow(clippy::too_many_arguments)]
fn linked_or_combo(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, key: &str, linked: Option<String>, choices: &[String], lang: &Language, width: f32) -> bool {
    match linked {
        Some(v) => {
            read_only_field(ui, key, &v, width);
            false
        }
        None => combo_field(ui, ch, guid, c, key, choices, "contacts.xml", lang, width, true),
    }
}

/// The metatype box: free text or a metatype / "Metatype (Metavariant)".
fn metatype_field(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, c: &Element, choices: &[(String, String, String)], lang: &Language, width: f32) -> bool {
    let presets: Vec<(String, String)> = choices
        .iter()
        .map(|(value, metatype, variant)| {
            let mt = lang.data_name("metatypes.xml", "", metatype);
            let shown = if variant.is_empty() { mt } else { format!("{mt} ({})", lang.data_name("metatypes.xml", "", variant)) };
            (value.clone(), shown)
        })
        .collect();
    preset_field(ui, ch, guid, c, "metatype", &presets, width, true)
}
