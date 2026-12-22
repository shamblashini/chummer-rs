//! The selected item's details: a title line (its name, renamed in
//! place; its location and other choices; what can be bought into it)
//! over a row of blocks side by side (`widgets::BlockRow`): mounts,
//! racks, ammunition, condition, notes. The item pages dock them under
//! the table (`workspace/items.rs`); on the other pages they are the side
//! panel's Item section.
//!
//! What the item's table row shows is not shown again: [`RowFacts`] says
//! which values it has in view, and the details show the rest.
//!
//! Every change is a `Command` (`chummer_core::items::edit`).

use std::sync::Arc;

use chummer_core::command::Command;
use chummer_core::data::DataStore;
use chummer_core::engine::Engine;
use chummer_core::format;
use chummer_core::items::{self, edit, place};
use chummer_core::lang::Language;
use chummer_core::play::{matrix, rigging};
use chummer_core::sections::Section as Sec;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use chummer_core::xml::Element;
use eframe::egui::{self, Color32, FontId, Rect, RichText, Sense};

use super::ws_inventory;
use super::CharacterView;
use crate::doc::Doc;
use crate::item_editor::EditorResult;
use crate::lifestyle_ui::{self, LifestyleEditor};
use crate::pdf_ui::{self, Status};
use crate::play_ui::{self, AmmoPart};
use crate::theme;
use crate::workspace::icons;
use crate::workspace::table::{self, Cell, Col, Edit, Row, Tone};
use crate::workspace::widgets::{self, Block, BlockRow, Look, Tile, TileHit, TileLook};

/// The height of the title line's controls.
const CTL_H: f32 = 24.0;
/// The room between the parts of the title line.
const CTL_GAP: f32 = 8.0;
/// The least the notes take beside other blocks.
const NOTES_MIN: f32 = 200.0;

/// What the details keep between frames, for the item `guid`; it starts
/// over when another item is shown.
pub struct WsItemEditor {
    guid: String,
    /// `SellItem.SellPercent`, in percent.
    sell_percent: f64,
    /// Delete was clicked once; the second click confirms.
    confirm_remove: bool,
    /// Ammunition choices (`play_ui`).
    play: play_ui::PlayPanel,
    /// The name being typed in the title, and whether its field has had
    /// the keys yet.
    renaming: Option<(String, bool)>,
}

impl Default for WsItemEditor {
    fn default() -> Self {
        WsItemEditor { guid: String::new(), sell_percent: 50.0, confirm_remove: false, play: Default::default(), renaming: None }
    }
}

/// What an item's table row shows of it, and what it does not (its column
/// is hidden or folded away; in the side panel there is no row).
#[derive(Default)]
pub struct RowFacts {
    /// The columns in view with something in this row.
    shown: Vec<&'static str>,
    /// The others with something to show: column, name, cell.
    hidden: Vec<(&'static str, String, Cell)>,
    /// The Cost column's value: the item's own.
    own_cost: Option<f64>,
    /// The Capacity column's text, in view or not.
    cap: String,
    /// Without a row: the marks after its name.
    tags: Vec<String>,
}

impl RowFacts {
    /// Of the item `guid` in `rows`; `view` are the columns in view
    /// (`None`: there is no table).
    pub fn of(rows: &[Row], cols: &[Col], view: Option<&table::ColLayout>, guid: &str) -> RowFacts {
        fn find<'a>(rows: &'a [Row], key: &str) -> Option<&'a Row> {
            rows.iter().find_map(|r| if r.key == key { Some(r) } else { find(&r.children, key) })
        }
        let mut out = RowFacts::default();
        let Some(r) = find(rows, guid) else { return out };
        for (i, c) in cols.iter().enumerate().skip(1) {
            let Some(cell) = r.value.cells.get(i - 1) else { continue };
            if c.key == "cost" {
                out.own_cost = cell.num;
            }
            if c.key == "cap" {
                out.cap = cell.text.clone();
            }
            // (A rating of 0 that cannot be chosen is no rating.)
            if c.key == "actions" || cell.blank() && cell.edit.is_none() || c.key == "rating" && cell.edit.is_none() && cell.text == "0" {
                continue;
            }
            if view.is_some_and(|v| v.shown.contains(&i)) {
                out.shown.push(c.key);
            } else {
                out.hidden.push((c.key, c.label.clone(), cell.clone()));
            }
        }
        if view.is_none() {
            out.tags = r.value.tags.iter().map(|t| t.text.clone()).filter(|t| !t.is_empty()).collect();
        }
        out
    }

    /// Whether the row, or a tile of the details, has column `key`.
    fn has(&self, key: &str) -> bool {
        self.shown.contains(&key) || self.hidden.iter().any(|h| h.0 == key)
    }

    fn hidden(&self, key: &str) -> Option<&Cell> {
        self.hidden.iter().find(|h| h.0 == key).map(|h| &h.2)
    }
}

/// A block of the details.
enum Part {
    Rating { min: i32, max: i32 },
    Quantity { step: f64 },
    /// Equipped and Wireless.
    State { equipped: bool, wireless: bool },
    Ctl(Ctl),
    /// Facts: nothing to do on them.
    Facts(Vec<Tile>),
    /// A click on a tile selects its item.
    Mounts(Vec<Tile>, Vec<Option<String>>),
    /// Rack, and the drone in it.
    Racks(Vec<Tile>, Vec<(String, Option<String>)>),
    Ammo(AmmoPart),
    Choke,
    /// A condition monitor; the matrix one when true.
    Track(bool),
    Life(lifestyle_ui::Part),
    Notes,
}

/// A choice in the title line (in the side panel, a block).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctl {
    Location,
    PilotSkill,
    Commlink,
    HomeNode,
}

/// The details of an item, laid out for a width: how tall they are is
/// known before anything is drawn.
pub struct Details {
    guid: String,
    e: Element,
    tag: String,
    /// Its name as the table shows it.
    name: String,
    category: String,
    ctls: Vec<Ctl>,
    /// What can be bought into it: kind, label.
    adds: Vec<(&'static str, String)>,
    /// The book, when the table has no Source column in view.
    book: Option<SourceRef>,
    /// "380¥ with contents" and its hover text, when that is not the
    /// row's own cost.
    cost: Option<(String, String)>,
    tags: Vec<String>,
    included: bool,
    parts: Vec<Part>,
    row: BlockRow,
    life: Option<lifestyle_ui::Draft>,
}

impl Details {
    /// The height of the blocks.
    pub fn height(&self) -> f32 {
        self.row.height()
    }
}

impl CharacterView {
    /// Whether the inspector's Item panel has something to show: an
    /// item (the catalog's record is bought from its card in the list).
    pub(crate) fn ws_inspector_has_item(&self) -> bool {
        self.item_editor.is_some()
    }

    /// Close the Item panel.
    pub(crate) fn ws_inspector_close(&mut self) {
        self.item_editor = None;
    }

    /// The side panel's Item section (on the pages without a table of
    /// items): the title, the blocks, what is inside, Sell or Remove.
    /// Returns true if the character changed.
    pub(crate) fn ws_inspector(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let Some(guid) = self.item_editor.as_ref().map(|(g, _)| g.clone()) else { return false };
        let Some(sec) = self.ws_section_of_item(&guid) else {
            self.item_editor = None;
            return false;
        };
        let cols = ws_inventory::columns(sec.container, self.doc.created, lang);
        let rows = self.ws_inventory_rows(&sec, &cols, lang, None, table::GroupBy::Default);
        let facts = RowFacts::of(&rows, &cols, None, &guid);
        let width = ui.available_width();
        let Some(d) = self.ws_details(ui, engine, lang, &sec, &guid, facts, width, false) else { return false };
        let store = self.store.clone();
        let mut ed = std::mem::take(&mut self.ws_gear.editor);
        let mut res = EditorResult::default();
        ui.spacing_mut().item_spacing.y = 6.0;
        ed.side_title(ui, &mut self.doc, lang, pdfs, status, &d, &mut res);
        ui.add_space(4.0);
        self.ws_gear.editor = ed;
        let (tag, included) = (d.tag.clone(), d.included);
        self.ws_details_blocks(ui, engine, lang, d, &mut res, status);
        let mut ed = std::mem::take(&mut self.ws_gear.editor);
        ui.add_space(4.0);
        ed.contents(ui, &mut self.doc, &store, lang, &guid, &mut res);
        widgets::rule(ui);
        if widgets::button(ui, Some(icons::LIST_MAGNIFYING_GLASS), &lang.tr("All data…"), Look::Ghost, CTL_H).clicked() {
            self.data_ask = Some(guid.clone());
        }
        ed.remove(ui, &mut self.doc, &store, lang, &guid, &tag, included, &mut res);
        self.ws_gear.editor = ed;
        self.ws_details_done(res, lang, status)
    }

    /// The section of the item pages an item belongs to.
    fn ws_section_of_item(&self, guid: &str) -> Option<Sec> {
        if edit::find(&self.doc, guid)?.name == "drug" {
            return Some(ws_inventory::DRUGS);
        }
        let c = place::root_container(&self.doc, guid)?;
        chummer_core::sections::EQUIPMENT.iter().find(|s| s.container == c).copied()
    }

    /// The details of item `guid`, laid out in `width`. `docked`: under
    /// its table; else in the side panel, where the title's choices are
    /// blocks too.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ws_details(&mut self, ui: &egui::Ui, engine: &Arc<Engine>, lang: &Language, sec: &Sec, guid: &str, facts: RowFacts, width: f32, docked: bool) -> Option<Details> {
        let e = edit::find(&self.doc, guid)?.clone();
        let store = self.store.clone();
        let mut ed = std::mem::take(&mut self.ws_gear.editor);
        if ed.guid != guid {
            ed = WsItemEditor { guid: guid.to_owned(), ..Default::default() };
        }
        let name = if e.name == "drug" { e.get("name") } else { super::display_name(sec, &e, lang) };
        let d = ed.plan(ui, &self.doc, &store, engine, lang, e, name, facts, width, docked);
        self.ws_gear.editor = ed;
        Some(d)
    }

    /// The docked details' title line in `rect`: from the name on (the
    /// caller draws the fold arrow and the icon). Returns true if the
    /// character changed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ws_details_title(&mut self, ui: &mut egui::Ui, rect: Rect, d: &Details, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let store = self.store.clone();
        let mut ed = std::mem::take(&mut self.ws_gear.editor);
        let mut res = EditorResult::default();
        let cx = crate::magic_ui::Ctx { store: &self.store, engine, sheet: &self.sheet, settings: self.settings.as_ref(), lang };
        ed.title(ui, rect, &mut self.doc, &store, lang, pdfs, status, d, &mut self.lifestyle_editor, &cx, &mut res);
        self.ws_gear.editor = ed;
        self.ws_details_done(res, lang, status)
    }

    /// The docked details' blocks. Returns true if the character changed.
    pub(super) fn ws_details_body(&mut self, ui: &mut egui::Ui, d: Details, engine: &Arc<Engine>, lang: &Language, status: &mut Status) -> bool {
        let mut res = EditorResult::default();
        self.ws_details_blocks(ui, engine, lang, d, &mut res, status);
        self.ws_details_done(res, lang, status)
    }

    fn ws_details_blocks(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, mut d: Details, res: &mut EditorResult, status: &mut Status) {
        let store = self.store.clone();
        let mut ed = std::mem::take(&mut self.ws_gear.editor);
        let mut life = d.life.take();
        ed.blocks(ui, &mut self.doc, &store, lang, &d, life.as_mut(), res);
        self.ws_gear.editor = ed;
        if let Some(life) = life {
            let cx = crate::magic_ui::Ctx { store: &self.store, engine, sheet: &self.sheet, settings: self.settings.as_ref(), lang };
            res.changed |= self.lifestyle_editor.finish(ui, &mut self.doc, &cx, life, status);
        }
    }

    /// Do what the details asked for. Returns true if the character
    /// changed.
    fn ws_details_done(&mut self, mut res: EditorResult, lang: &Language, status: &mut Status) -> bool {
        if let Some(s) = res.status.take() {
            *status = Some(s);
        }
        if let Some((tag, parent)) = res.add_child.take() {
            // The catalog adds into the item, showing that kind.
            if let (Some(page), Some(k)) = (self.ws_item_page(self.tab), items::kind(&tag)) {
                self.ws_add_into(page, &parent, Some(k.tag));
            }
        }
        if let Some(b) = res.buy_ammo.take() {
            self.ws_buy_ammo(b, lang);
        }
        if let Some(g) = res.select.take() {
            // As a click on its row: the catalog adds into it when it can.
            match self.ws_item_page(self.tab) {
                Some(page) => self.ws_select_item(page, &g),
                None => self.item_editor = Some((g, crate::item_editor::ItemEditor)),
            }
        } else if res.removed {
            self.item_editor = None;
        }
        res.changed
    }
}

/// The location of an item and what it may be, for the picker.
fn location_now(ch: &Doc, lang: &Language, guid: &str) -> String {
    place::place_of(ch, guid).map_or_else(|| lang.tr("No location"), |p| p.label().to_owned())
}

/// A name's field in the data, and the name it has without one.
fn rename_of(d: &Details) -> Option<(&'static str, String)> {
    let field = edit::custom_name_field(&d.tag)?;
    Some((field, if field == "name" { d.e.get("baselifestyle") } else { d.e.get("name") }))
}

/// Whether the item is equipped and its wireless on, as tiles a click
/// switches.
fn state_tiles(e: &Element, equipped: bool, wireless: bool, lang: &Language, ws: &theme::WsPalette) -> Vec<Tile> {
    let tile = |label: &str, on: bool| Tile {
        head: lang.tr(label),
        body: if on { lang.tr("On") } else { lang.tr("Off") },
        color: (!on).then_some(ws.muted),
        glyph: Some(if on { (icons::CHECK, ws.accent) } else { (icons::X, ws.muted) }),
        click: true,
        ..Default::default()
    };
    let mut out = Vec::new();
    if equipped {
        out.push(tile("Equipped", e.get_bool("equipped").unwrap_or(true)));
    }
    if wireless {
        out.push(tile("Wireless", e.get_bool("wirelesson").unwrap_or(false)));
    }
    out
}

impl WsItemEditor {
    /// Whether the title's name is being typed.
    pub(super) fn renaming(&self) -> bool {
        self.renaming.is_some()
    }

    /// Work out what the details show and where.
    #[allow(clippy::too_many_arguments)]
    fn plan(&mut self, ui: &egui::Ui, ch: &Doc, store: &DataStore, engine: &Engine, lang: &Language, e: Element, name: String, facts: RowFacts, width: f32, docked: bool) -> Details {
        let ws = theme::ws(ui);
        let guid = e.get("guid");
        let tag = edit::tag_of(&e).to_owned();
        let kind = items::kind(&tag);
        let label = kind.map_or_else(|| tag.clone(), |k| lang.tr(k.label));
        let cat = e.get("category");
        let category = match kind {
            // (A weapon mount's is "Size".)
            _ if cat.is_empty() || tag == "weaponmount" => label.clone(),
            Some(k) => lang.data_name(k.file, "", &cat),
            None => cat,
        };
        // The title's choices.
        let mut ctls = Vec::new();
        if place::has_place(ch, &guid) {
            ctls.push(Ctl::Location);
        }
        if tag == "vehicle" {
            ctls.push(Ctl::PilotSkill);
        }
        let device = matrix::has_matrix(&e);
        if device && matrix::is_commlink(&e) {
            ctls.push(Ctl::Commlink);
        }
        // `chkGearHomeNode` & co.: only A.I.s have a home node.
        if device && ch.is_ai() {
            ctls.push(Ctl::HomeNode);
        }
        let mut parts: Vec<(Part, Block)> = Vec::new();
        let block = |caption: String, size: egui::Vec2| Block { caption, size, ..Default::default() };
        let facts_block = |caption: String, t: Vec<Tile>| (block(caption, widgets::tiles_size(ui, &t, width)), Part::Facts(t));
        let h = widgets::TILE_H;
        if !docked {
            for c in &ctls {
                let (caption, w) = match c {
                    Ctl::Location => (lang.tr("Location"), 220.0),
                    Ctl::PilotSkill => (lang.tr("Pilot skill"), 160.0),
                    Ctl::Commlink | Ctl::HomeNode => (lang.tr("Matrix"), pill_width(ui, lang, &e, *c)),
                };
                parts.push((Part::Ctl(*c), block(caption, egui::vec2(w, CTL_H))));
            }
        }
        // What the row would edit, were its column in view.
        if let Some(Edit::Rating { value, min, max }) = facts.hidden("rating").and_then(|c| c.edit.clone()) {
            let caption = e.child_text("ratinglabel").map(|l| if lang.has(&l) { lang.s(&l) } else { l }).filter(|l| !l.starts_with("String_") && !l.starts_with("Label_")).unwrap_or_else(|| lang.tr("Rating"));
            parts.push((Part::Rating { min, max }, block(caption, egui::vec2(widgets::stepper_width(ui, &min.to_string(), &max.to_string(), &value.to_string()), h))));
        }
        if let Some(Edit::Qty { value, step }) = facts.hidden("qty").and_then(|c| c.edit.clone()) {
            let w = widgets::stepper_width(ui, "1", "100000", &chummer_core::improvement::fmt_num(value));
            parts.push((Part::Quantity { step }, block(lang.tr("Quantity"), egui::vec2(w, h))));
        }
        let toggle = |k: &str| facts.hidden(k).is_some_and(|c| matches!(c.edit, Some(Edit::Toggle { .. })));
        let (equipped, wireless) = (toggle("equipped"), toggle("wireless"));
        if equipped || wireless {
            let size = widgets::tiles_size(ui, &state_tiles(&e, equipped, wireless, lang, &ws), width);
            parts.push((Part::State { equipped, wireless }, block(lang.tr("State"), size)));
        }
        // The other values its table has no room for.
        let ammo = self.play.ammo_block(ui, ch, store, lang, &e);
        let skip = |k: &str| match k {
            "source" | "equipped" | "wireless" => true,
            "ammo" => matches!(ammo, Some((_, AmmoPart::Loaded { .. }))),
            // A lifestyle's own blocks have these.
            "months" | "roommates" => true,
            "cost" => tag == "lifestyle",
            _ => false,
        };
        let mut stats: Vec<Tile> = facts
            .hidden
            .iter()
            .filter(|(k, _, c)| !skip(k) && !matches!(c.edit, Some(Edit::Rating { .. } | Edit::Qty { .. })))
            .map(|(_, label, c)| Tile { head: label.clone(), body: c.text.clone(), value: true, tip: c.tip.clone(), color: tone(c.tone, &ws), ..Default::default() })
            .collect();
        // Ware in ware has an essence of its own that the table leaves out.
        if !facts.has("ess") {
            let rules = engine.rules_for(ch);
            if let Some(v) = edit::essence(ch, store, &rules, &guid).filter(|v| v.abs() > 1e-9) {
                stats.push(Tile { head: lang.tr("Essence"), body: format::essence(v, rules.essence_decimals), value: true, tip: lang.tr("Not counted: it is inside other ware"), ..Default::default() });
            }
        }
        // What it takes of the item it is in, when its row shows its own
        // capacity instead.
        if !facts.cap.starts_with('[') {
            if let Some(p) = edit::parent(ch, &guid) {
                let need = place::need_in(p, &e, &tag, e.get_i32("rating").unwrap_or(0));
                if need > 0.0 {
                    let head = if p.name == "vehicle" { lang.tr("Takes mod slots") } else { lang.tr("Takes capacity") };
                    stats.push(Tile { head, body: format!("[{}]", chummer_core::improvement::fmt_num(need)), value: true, ..Default::default() });
                }
            }
        }
        if !stats.is_empty() {
            let (b, p) = facts_block(lang.tr("Stats"), stats);
            parts.push((p, b));
        }
        // A vehicle's room by Rigger 5's categories, each against its Body.
        if tag == "vehicle" {
            if let items::vehicle::Room::Categories(cats) = items::vehicle::room(&e, &ch.vehicle_rules()) {
                let t = cats.iter().map(|c| Tile { head: lang.tr(c.category), body: format!("{} / {}", c.used, c.total), value: true, color: (c.used > c.total).then_some(ws.error), ..Default::default() }).collect();
                let (b, p) = facts_block(lang.tr("Mod slots"), t);
                parts.push((p, b));
            }
            let (t, racks) = rack_tiles(ui, ch, &guid, lang);
            if !t.is_empty() {
                let size = widgets::tiles_size(ui, &t, width);
                parts.push((Part::Racks(t, racks), block(lang.tr("Drone racks"), size)));
            }
        }
        if tag == "weaponmount" {
            let t: Vec<Tile> = e
                .child("weaponmountoptions")
                .into_iter()
                .flat_map(|x| x.children_named("weaponmountoption"))
                .map(|o| Tile { head: lang.tr(&o.get("category")), body: o.get("name"), ..Default::default() })
                .collect();
            if !t.is_empty() {
                let (b, p) = facts_block(lang.tr("Mount options"), t);
                parts.push((p, b));
            }
        }
        if e.name == "weapon" {
            let (t, guids) = mount_tiles(&e, lang, ws.muted);
            if !t.is_empty() {
                let size = widgets::tiles_size(ui, &t, width);
                parts.push((Part::Mounts(t, guids), block(lang.tr("Mounts"), size)));
            }
            if let Some((b, a)) = ammo {
                parts.push((Part::Ammo(a), b));
            }
            if let Some(b) = play_ui::choke_block(ui, lang, &e) {
                parts.push((Part::Choke, b));
            }
        }
        // Damage, and what a device does in the Matrix.
        let track = |matrix_track: bool, caption: String| {
            let (boxes, filled) = play_ui::condition_of(ch, &e, matrix_track);
            (Part::Track(matrix_track), Block { caption, note: format!("{filled}/{boxes}"), size: widgets::track_size(boxes), ..Default::default() })
        };
        if tag == "vehicle" {
            parts.push(track(false, lang.tr("Condition")));
        }
        if device {
            // (A device's row shows its Device Rating as its rating.)
            let rating = facts.has("rating") && edit::rating_range(ch, store, &guid).is_none();
            let (b, p) = facts_block(lang.tr("Matrix"), play_ui::matrix_tiles(lang, &e, !rating));
            parts.push((p, b));
            parts.push(track(true, lang.tr("Matrix damage")));
        }
        let life = (tag == "lifestyle").then(|| lifestyle_ui::Draft::new(&e));
        if let Some(l) = &life {
            parts.extend(lifestyle_ui::blocks(ui, ch, l, lang, width).into_iter().map(|(p, b)| (Part::Life(p), b)));
        }
        parts.push((Part::Notes, Block { caption: lang.tr("Notes"), size: egui::vec2(NOTES_MIN, h), grow: true, ..Default::default() }));
        let (parts, blocks): (Vec<Part>, Vec<Block>) = parts.into_iter().unzip();
        let mut row = BlockRow::new(ui, blocks, width, if docked { h } else { CTL_H });
        let last = parts.len() - 1;
        row.set_height(last, widgets::notes_height(ui, &e.get("notes"), row.width(last)));
        // With what it holds, when that is not what its row says; at list
        // price on hover when anything in it was added for free.
        let total = edit::total_cost(ch, store, &guid);
        let cost = facts.own_cost.filter(|own| (total - own).abs() > 0.5 && e.elements().any(|c| edit::is_item(c) || c.elements().any(edit::is_item))).map(|_| {
            let mut tip = lang.tr("Its cost and that of what is in it");
            if edit::holds_free(&e) {
                if let Some(worth) = edit::at_list_prices(ch, store).map(|l| edit::total_cost(&l, store, &guid)).filter(|w| (w - total).abs() > 0.5) {
                    tip = format!("{tip}\n{}", lang.tr_fmt("At list price: {0}", &[&format::nuyen(worth)]));
                }
            }
            (lang.tr_fmt("{0} with contents", &[&format::nuyen(total)]), tip)
        });
        let adds = place::accepts(ch, store, &guid).iter().map(|k| (k.tag, format!("{}…", lang.tr(k.label)))).collect();
        Details {
            tag,
            name,
            category,
            ctls,
            adds,
            book: if facts.shown.contains(&"source") { None } else { SourceRef::of(&e) },
            cost,
            tags: facts.tags,
            included: edit::is_included(ch, &guid),
            parts,
            row,
            life,
            guid,
            e,
        }
    }

    /// The title line, from the name on. What gives way when it is
    /// narrow, in order: the category, the name (cut), the cost with
    /// contents, the choices' width, the buttons (into one "Add" menu).
    #[allow(clippy::too_many_arguments)]
    fn title(&mut self, ui: &mut egui::Ui, rect: Rect, ch: &mut Doc, store: &DataStore, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, d: &Details, life: &mut LifestyleEditor, cx: &crate::magic_ui::Ctx<'_>, res: &mut EditorResult) {
        let ws = theme::ws(ui);
        let small = widgets::font(widgets::Role::Caption);
        let name_font = widgets::bold(13.0);
        let name_w = widgets::text_width(ui, &d.name, &name_font).ceil();
        let cat_w = widgets::text_width(ui, &d.category, &small).ceil();
        let parent = edit::parent(ch, &d.guid).map(|p| (p.get("guid"), lang.tr_fmt("in {0}", &[&super::display_name(&ws_inventory::DRUGS, p, lang)])));
        let link_font = FontId::proportional(12.0);
        let parent_w = |ui: &egui::Ui, max: f32| parent.as_ref().map(|p| widgets::button_width(ui, Some(icons::ARROW_BEND_LEFT_UP), &widgets::fit_text(ui, &p.1, &link_font, max), CTL_H));
        let book_w = d.book.as_ref().map(|r| widgets::button_width(ui, Some(icons::BOOK), &r.to_string(), CTL_H));
        // (As wide as the longest of most places, or a longer one.)
        let place_w = (widgets::text_width(ui, &location_now(ch, lang, &d.guid), &FontId::proportional(12.5)) + 54.0).ceil().clamp(180.0, 260.0);
        let ctl_w = |ui: &egui::Ui, c: Ctl, tight: bool| match c {
            Ctl::Location if tight => 120.0,
            Ctl::Location => place_w,
            Ctl::PilotSkill => widgets::dropdown_width(ui, Some(icons::STEERING_WHEEL), &pilot_text(lang, &d.e, tight)),
            c => pill_width(ui, lang, &d.e, c),
        };
        let cost_w = d.cost.as_ref().map(|c| widgets::text_width(ui, &c.0, &small).ceil());
        let mut add_ws: Vec<f32> = d.adds.iter().map(|a| widgets::button_width(ui, Some(icons::PLUS), &a.1, CTL_H)).collect();
        if d.tag == "lifestyle" {
            add_ws.push(LifestyleEditor::add_quality_width(ui, lang).ceil());
        }
        let sum = |v: &[f32], gap: f32| v.iter().sum::<f32>() + gap * v.len().saturating_sub(1) as f32;
        // (A single button gives up its text instead, not its click.)
        let menu_w = if d.adds.len() == 1 { CTL_H } else { widgets::button_width(ui, Some(icons::PLUS), &lang.tr("Add…"), CTL_H) };
        // The widths at each step of giving way.
        #[derive(Clone, Copy)]
        struct Fit {
            category: bool,
            name_least: f32,
            cost: bool,
            tight: bool,
            menu: bool,
        }
        let full = Fit { category: true, name_least: f32::INFINITY, cost: true, tight: false, menu: false };
        let steps = [
            full,
            Fit { category: false, ..full },
            Fit { category: false, name_least: 140.0, ..full },
            Fit { category: false, name_least: 140.0, cost: false, ..full },
            Fit { category: false, name_least: 140.0, cost: false, tight: true, menu: false },
            Fit { category: false, name_least: 140.0, cost: false, tight: false, menu: !d.adds.is_empty() },
            Fit { category: false, name_least: 140.0, cost: false, tight: true, menu: !d.adds.is_empty() },
            Fit { category: false, name_least: 48.0, cost: false, tight: true, menu: !d.adds.is_empty() },
        ];
        // Everything but the name.
        let others = |f: &Fit| {
            let mut w: Vec<f32> = Vec::new();
            if f.category && !d.category.is_empty() {
                w.push(cat_w);
            }
            w.extend(parent_w(ui, if f.tight { 80.0 } else { 240.0 }));
            w.extend(book_w);
            w.extend(d.ctls.iter().map(|c| ctl_w(ui, *c, f.tight)));
            w.extend(cost_w.filter(|_| f.cost));
            if !add_ws.is_empty() {
                w.push(if f.menu { menu_w } else { sum(&add_ws, 4.0) });
            }
            w.iter().map(|w| w + CTL_GAP).sum::<f32>()
        };
        let fit = *steps.iter().find(|f| others(f) + name_w.min(f.name_least) <= rect.width()).unwrap_or(&steps[steps.len() - 1]);
        let name_w = name_w.min(rect.width() - others(&fit)).max(24.0).floor();
        let mid = rect.center().y.round();
        // A part of the line: `w` wide, centred on it.
        let spot = |x: f32, w: f32| Rect::from_min_size(egui::pos2(x.round(), mid - CTL_H / 2.0), egui::vec2(w, CTL_H));
        let child = |ui: &mut egui::Ui, r: Rect, salt: &str| {
            let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("ws_title", salt)).max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
            c.spacing_mut().item_spacing.x = 4.0;
            c
        };
        let mut x = rect.left();
        if self.renaming.is_some() {
            // (In the room of the name and the category.)
            let slot = name_w + if fit.category { CTL_GAP + cat_w } else { 0.0 };
            let w = slot.max(160.0).min(rect.right() - x);
            self.rename_field(ui, spot(x - 5.0, w + 5.0), ch, d, res);
            x += slot.max(160.0) + CTL_GAP;
        } else {
            self.name(ui, spot(x, name_w), d, lang);
            x += name_w + CTL_GAP;
            if fit.category && !d.category.is_empty() {
                ui.painter().text(egui::pos2(x, mid), egui::Align2::LEFT_CENTER, &d.category, small.clone(), ws.muted);
                x += cat_w + CTL_GAP;
            }
        }
        if let (Some((pg, text)), Some(w)) = (&parent, parent_w(ui, if fit.tight { 80.0 } else { 240.0 })) {
            let text = widgets::fit_text(ui, text, &link_font, if fit.tight { 80.0 } else { 240.0 });
            // (A ghost button's own padding is the gap.)
            x -= CTL_GAP;
            if widgets::button(&mut child(ui, spot(x, w), "parent"), Some(icons::ARROW_BEND_LEFT_UP), &text, Look::Ghost, CTL_H).on_hover_text(lang.tr("Show the item this is in")).clicked() {
                res.select = Some(pg.clone());
            }
            x += w + CTL_GAP;
        }
        if let (Some(r), Some(w)) = (&d.book, book_w) {
            if let Some(r) = crate::knowledge_ui::book_button(&mut child(ui, spot(x, w), "book"), pdfs, lang, r, &crate::knowledge_ui::Find::item(&d.e), CTL_H) {
                pdf_ui::open(pdfs, &r, status);
            }
            x += w + CTL_GAP;
        }
        for (i, c) in d.ctls.iter().enumerate() {
            let w = ctl_w(ui, *c, fit.tight);
            ctl_ui(&mut child(ui, spot(x, w), &format!("ctl{i}")), *c, ch, store, lang, d, w, res);
            x += w + CTL_GAP;
        }
        // From the right edge: what can be bought into it, then the cost.
        let mut right = rect.right();
        if let (true, [(tag, label)]) = (fit.menu, d.adds.as_slice()) {
            right -= menu_w;
            let tip = format!("{label}\n{}", lang.tr_fmt("Buy into {0}", &[&d.name]));
            if widgets::icon_button(&mut child(ui, spot(right, menu_w), "add"), icons::PLUS, CTL_H).on_hover_text(tip).clicked() {
                res.add_child = Some(((*tag).to_owned(), d.guid.clone()));
            }
        } else if fit.menu {
            right -= menu_w;
            let r = widgets::button(&mut child(ui, spot(right, menu_w), "add"), Some(icons::PLUS), &lang.tr("Add…"), Look::Secondary, CTL_H);
            egui::Popup::menu(&r).show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (tag, label) in &d.adds {
                    if widgets::menu_entry(ui, false, Some(ws_inventory::kind_icon(tag)), label, "", true) {
                        res.add_child = Some(((*tag).to_owned(), d.guid.clone()));
                    }
                }
            });
        } else if !add_ws.is_empty() {
            right -= sum(&add_ws, 4.0);
            let mut ax = right;
            for (i, w) in add_ws.iter().enumerate() {
                let mut c = child(ui, spot(ax, *w), &format!("add{i}"));
                match d.adds.get(i) {
                    Some((tag, label)) => {
                        if widgets::button(&mut c, Some(icons::PLUS), label, Look::Secondary, CTL_H).on_hover_text(lang.tr_fmt("Buy into {0}", &[&d.name])).clicked() {
                            res.add_child = Some(((*tag).to_owned(), d.guid.clone()));
                        }
                    }
                    None => life.add_quality(&mut c, cx, &d.guid),
                }
                ax += w + 4.0;
            }
        }
        if let (true, Some((text, tip)), Some(w)) = (fit.cost, &d.cost, cost_w) {
            right -= if add_ws.is_empty() { w } else { w + CTL_GAP };
            let r = spot(right, w);
            ui.painter().text(egui::pos2(r.left(), mid), egui::Align2::LEFT_CENTER, text, small, ws.muted);
            ui.interact(r, egui::Id::new("ws_title_cost"), Sense::hover()).on_hover_text(tip);
        }
    }

    /// The item's name: a click renames it in place, when it can have a
    /// name of its own.
    fn name(&mut self, ui: &mut egui::Ui, rect: Rect, d: &Details, lang: &Language) {
        let ws = theme::ws(ui);
        let font = widgets::bold(13.0);
        let shown = widgets::fit_text(ui, &d.name, &font, rect.width() + 0.5);
        let rename = rename_of(d);
        let r = ui.interact(rect, egui::Id::new(("ws_title_name", &d.guid)), if rename.is_some() { Sense::click() } else { Sense::hover() });
        if rename.is_some() && r.hovered() {
            ui.painter().rect_filled(rect.expand2(egui::vec2(4.0, 0.0)), 5.0, ws.hover);
        }
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, &shown, font, ws.text);
        let mut tip: Vec<String> = Vec::new();
        if shown != d.name {
            tip.push(d.name.clone());
        }
        if d.included {
            tip.push(lang.tr("Included with its parent item."));
        }
        if rename.is_some() {
            tip.push(lang.tr("Click to give it a name of its own"));
        }
        let r = if tip.is_empty() { r } else { r.on_hover_text(tip.join("\n")) };
        let r = if rename.is_some() { r.on_hover_cursor(egui::CursorIcon::Text) } else { r };
        if let (true, Some((field, plain))) = (r.clicked(), rename) {
            let own = d.e.get(field);
            self.renaming = Some((if own.is_empty() { plain } else { own }, false));
        }
    }

    /// The name being typed: Enter or leaving the field takes it, Esc
    /// leaves it as it was; an empty one goes back to the data's name.
    fn rename_field(&mut self, ui: &mut egui::Ui, rect: Rect, ch: &mut Doc, d: &Details, res: &mut EditorResult) {
        let (Some((text, started)), Some((field, plain))) = (self.renaming.as_mut(), rename_of(d)) else {
            self.renaming = None;
            return;
        };
        let id = egui::Id::new(("ws_title_rename", &d.guid));
        let r = widgets::field_in(ui, rect, id, text, &plain);
        if !*started {
            widgets::focus_select_all(ui.ctx(), id, text.chars().count());
            *started = true;
            return;
        }
        if r.lost_focus() || !r.has_focus() {
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                let typed = text.trim().to_owned();
                let value = if typed.is_empty() || typed == plain { if field == "name" { plain } else { String::new() } } else { typed };
                if value != d.e.get(field) {
                    res.changed |= ch.set(Command::SetItemText { guid: d.guid.clone(), field: field.to_owned(), value });
                }
            }
            self.renaming = None;
        }
    }

    /// The side panel's title: the name (and book), then the kind, where
    /// it is, and its marks.
    #[allow(clippy::too_many_arguments)]
    fn side_title(&mut self, ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, d: &Details, res: &mut EditorResult) {
        let ws = theme::ws(ui);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CTL_H), Sense::hover());
        let mut right = rect.right();
        if let Some(r) = &d.book {
            let w = widgets::button_width(ui, Some(icons::BOOK), &r.to_string(), CTL_H);
            right -= w;
            let mut c = ui.new_child(egui::UiBuilder::new().id_salt("ws_side_book").max_rect(Rect::from_min_size(egui::pos2(right.round(), rect.top()), egui::vec2(w, CTL_H))));
            if let Some(r) = crate::knowledge_ui::book_button(&mut c, pdfs, lang, r, &crate::knowledge_ui::Find::item(&d.e), CTL_H) {
                pdf_ui::open(pdfs, &r, status);
            }
            right -= CTL_GAP;
        }
        let slot = Rect::from_min_max(rect.min, egui::pos2(right.floor(), rect.bottom()));
        if self.renaming.is_some() {
            self.rename_field(ui, slot, ch, d, res);
        } else {
            let w = widgets::text_width(ui, &d.name, &widgets::bold(13.0)).ceil().min(slot.width());
            self.name(ui, Rect::from_min_size(slot.min, egui::vec2(w, CTL_H)), d, lang);
        }
        let mut line = vec![d.category.clone()];
        line.extend(d.tags.iter().cloned());
        if d.included {
            line.push(lang.tr("Included with its parent item."));
        }
        widgets::facts(ui, &line, 11.5, ws.muted);
        if let Some(p) = edit::parent(ch, &d.guid) {
            let pg = p.get("guid");
            let text = widgets::fit_text(ui, &lang.tr_fmt("in {0}", &[&p.get("name")]), &FontId::proportional(12.0), rect.width() - 40.0);
            if widgets::button(ui, Some(icons::ARROW_BEND_LEFT_UP), &text, Look::Ghost, CTL_H).on_hover_text(lang.tr("Show the item this is in")).clicked() {
                res.select = Some(pg);
            }
        }
        if let Some((text, tip)) = &d.cost {
            ui.label(RichText::new(text).size(11.5).color(ws.muted)).on_hover_text(tip);
        }
    }

    /// The blocks, as [`WsItemEditor::plan`] laid them out.
    #[allow(clippy::too_many_arguments)]
    fn blocks(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, d: &Details, mut life: Option<&mut lifestyle_ui::Draft>, res: &mut EditorResult) {
        let (guid, e) = (&d.guid, &d.e);
        d.row.show(ui, ("ws_item_blocks", guid), |ui, i| match &d.parts[i] {
            Part::Rating { min, max } => {
                let mut r = e.get_i32("rating").unwrap_or(*min);
                if widgets::rating_stepper(ui, &mut r, *min, *max, &lang.tr("Lower Rating"), &lang.tr("Raise Rating")).changed() {
                    res.changed |= ch.run(Command::SetItemRating { guid: guid.clone(), rating: r }, &mut res.status).is_some();
                }
            }
            Part::Quantity { step } => {
                let mut q = e.get_f64("qty").unwrap_or(1.0);
                // Whole units, except money (the command refuses the rest).
                let decimals = if e.get("category") == "Currency" { 2 } else { 0 };
                if widgets::qty_stepper(ui, ("ws_item_qty", guid), &mut q, 1.0, 100_000.0, *step, decimals, &lang.tr("Lower"), &lang.tr("Raise")).changed() {
                    let q = if decimals == 0 { q.round().max(1.0) } else { q };
                    res.changed |= ch.run(Command::SetItemQuantity { guid: guid.clone(), qty: q }, &mut res.status).is_some_and(|r| r.changed);
                }
            }
            Part::State { equipped, wireless } => {
                let t = state_tiles(e, *equipped, *wireless, lang, &theme::ws(ui));
                if let Some((i, _)) = widgets::tiles(ui, ("ws_item_state", guid), &t) {
                    let set = if *equipped && i == 0 {
                        Command::SetItemEquipped { guid: guid.clone(), on: !e.get_bool("equipped").unwrap_or(true) }
                    } else {
                        Command::SetItemWireless { guid: guid.clone(), on: !e.get_bool("wirelesson").unwrap_or(false) }
                    };
                    res.changed |= ch.set(set);
                }
            }
            Part::Ctl(c) => {
                let w = ui.max_rect().width();
                ctl_ui(ui, *c, ch, store, lang, d, w, res);
            }
            Part::Facts(t) => {
                widgets::tiles(ui, ("ws_item_facts", i, guid), t);
            }
            Part::Mounts(t, on) => {
                if let Some((i, _)) = widgets::tiles(ui, ("ws_mounts", guid), t) {
                    res.select = on[i].clone();
                }
            }
            Part::Racks(t, racks) => match widgets::tiles(ui, ("ws_racks", guid), t) {
                Some((i, TileHit::Drop)) => {
                    if let Some(drag) = table::dragging(ui.ctx()) {
                        res.changed |= ch.set(Command::DockDrone { drone: drag.key.clone(), dock: Some(racks[i].0.clone()) });
                        egui::DragAndDrop::clear_payload(ui.ctx());
                    }
                }
                Some((i, _)) => res.select = racks[i].1.clone(),
                None => {}
            },
            Part::Ammo(a) => {
                res.changed |= self.play.ammo_ui(ui, ch, store, lang, e, a, &mut res.status);
                res.buy_ammo = self.play.buy_ammo.take();
            }
            Part::Choke => res.changed |= play_ui::choke_ui(ui, ch, lang, e),
            Part::Track(m) => res.changed |= play_ui::condition_ui(ui, ch, lang, e, *m),
            Part::Life(p) => {
                if let Some(l) = life.as_deref_mut() {
                    lifestyle_ui::part_ui(ui, *p, ch, l, lang);
                }
            }
            Part::Notes => {
                let mut notes = e.get("notes");
                if widgets::notes_field(ui, ("item_notes", guid), &mut notes, &lang.tr("Anything to remember about it")).changed() {
                    res.changed |= ch.set(Command::SetItemText { guid: guid.clone(), field: "notes".into(), value: notes });
                }
            }
        });
    }

    /// The side panel's list of what is inside, and the "Add …" buttons.
    fn contents(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, guid: &str, res: &mut EditorResult) {
        let ws = theme::ws(ui);
        // (A vehicle's own Armor value is no item.)
        let kids: Vec<_> = edit::children(ch, guid).into_iter().filter(|k| !k.0.is_empty()).collect();
        // What it takes: each opens the catalog on that kind, adding into
        // it (as selecting it in the inventory does).
        let kinds = place::accepts(ch, store, guid);
        if kids.is_empty() && kinds.is_empty() {
            return;
        }
        ui.label(widgets::overline(&lang.tr("Contents"), &ws));
        if kids.is_empty() {
            ui.label(RichText::new(lang.tr("Nothing inside.")).size(12.0).color(ws.muted));
        }
        for (g, t, name) in &kids {
            let label = items::kind(t).map_or_else(|| t.clone(), |k| lang.tr(k.label));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(icons::icon(icons::CARET_RIGHT, 11.0, ws.muted));
                let r = ui.add(egui::Label::new(RichText::new(name).size(12.5).color(ws.accent)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.label(RichText::new(label).size(11.0).color(ws.muted));
                if r.clicked() {
                    res.select = Some(g.clone());
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for k in &kinds {
                if widgets::button(ui, Some(icons::PLUS), &format!("{}…", lang.tr(k.label)), Look::Secondary, 24.0).clicked() {
                    res.add_child = Some((k.tag.to_owned(), guid.to_owned()));
                }
            }
        });
    }

    /// Career mode sells (`ICanSell.Sell`), creation mode deletes.
    #[allow(clippy::too_many_arguments)]
    fn remove(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, guid: &str, tag: &str, included: bool, res: &mut EditorResult) {
        if included {
            return;
        }
        let ws = theme::ws(ui);
        if ch.created && tag != "lifestyle" {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // The same choices as the inventory's Sell… menu.
                const PERCENTS: [f64; 4] = [100.0, 75.0, 50.0, 25.0];
                let labels: Vec<String> = PERCENTS.iter().map(|p| format!("{p} %")).collect();
                let items: Vec<(&str, &str)> = labels.iter().map(|l| (l.as_str(), "")).collect();
                let at = PERCENTS.iter().position(|p| (*p - self.sell_percent).abs() < 0.5).unwrap_or(2);
                if let Some(i) = ui.push_id("sell_percent", |ui| widgets::segmented(ui, &items, at, 24.0)).inner {
                    self.sell_percent = PERCENTS[i];
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let value = edit::sale_value(ch, store, guid, self.sell_percent / 100.0);
                let r = widgets::button(ui, Some(icons::COINS), &lang.tr_fmt("Sell for {0}", &[&format::nuyen(value)]), Look::Secondary, 26.0);
                if r.on_hover_text(lang.tr("Removes the item and adds the proceeds to the log")).clicked() {
                    if let Some(r) = ch.run(Command::SellItem { guid: guid.to_owned(), fraction: self.sell_percent / 100.0 }, &mut res.status) {
                        res.status = r.message.map(|m| (m, false));
                        res.changed = true;
                        res.removed = true;
                    }
                }
            });
        }
        let what = if ch.created && tag != "lifestyle" { lang.tr("Remove without refund") } else { lang.tr("Remove") };
        let text = if self.confirm_remove { lang.tr("Click again to remove") } else { what };
        let r = ui
            .scope(|ui| {
                if self.confirm_remove {
                    ui.visuals_mut().override_text_color = Some(ws.error);
                }
                widgets::button(ui, Some(icons::TRASH), &text, if self.confirm_remove { Look::Outline } else { Look::Danger }, 26.0)
            })
            .inner;
        if r.on_hover_text(lang.tr("Also removes its improvements and everything inside it")).clicked() {
            if self.confirm_remove {
                if ch.set(Command::DeleteItem { guid: guid.to_owned() }) {
                    res.changed = true;
                    res.removed = true;
                }
                self.confirm_remove = false;
            } else {
                self.confirm_remove = true;
            }
        }
    }
}

/// A cell's colour on a tile: only states have one.
fn tone(t: Tone, ws: &theme::WsPalette) -> Option<Color32> {
    match t {
        Tone::Error => Some(ws.error),
        Tone::Warn => Some(ws.warning),
        _ => None,
    }
}

fn pill_label(lang: &Language, c: Ctl) -> String {
    if c == Ctl::HomeNode { lang.tr("Home Node") } else { lang.tr("Active commlink") }
}

fn pill_on(e: &Element, c: Ctl) -> bool {
    e.get_bool(if c == Ctl::HomeNode { "homenode" } else { "active" }).unwrap_or(false)
}

fn pill_width(ui: &egui::Ui, lang: &Language, e: &Element, c: Ctl) -> f32 {
    widgets::toggle_pill_width(ui, pill_on(e, c), &pill_label(lang, c))
}

/// The skill a vehicle is driven with; in little room without "Pilot"
/// (its icon says it).
fn pilot_text(lang: &Language, e: &Element, tight: bool) -> String {
    let name = lang.data_name("skills.xml", "", rigging::skill_of(e));
    if tight { name.strip_prefix("Pilot ").map(str::to_owned).unwrap_or(name) } else { name }
}

/// One of the title's choices, `width` wide.
#[allow(clippy::too_many_arguments)]
fn ctl_ui(ui: &mut egui::Ui, c: Ctl, ch: &mut Doc, store: &DataStore, lang: &Language, d: &Details, width: f32, res: &mut EditorResult) {
    let guid = &d.guid;
    match c {
        // One place list for the whole character: every list's locations,
        // the lifestyles (homes) and, for gear, the vehicles it can be
        // stowed in. Typing a new name makes it.
        Ctl::Location => {
            let places = place::places(ch, store, guid);
            let none = lang.tr("No location");
            let (home, vehicle) = (lang.tr("home"), lang.tr("vehicle"));
            let mut opts = vec![widgets::PickOption { label: &none, icon: icons::MINUS, note: "" }];
            for p in &places {
                opts.push(match p {
                    place::Place::Named { name, home: true } => widgets::PickOption { label: name, icon: icons::HOUSE, note: &home },
                    place::Place::Named { name, .. } => widgets::PickOption { label: name, icon: icons::MAP_PIN, note: "" },
                    place::Place::Vehicle { name, .. } => widgets::PickOption { label: name, icon: icons::CAR, note: &vehicle },
                });
            }
            let picked = widgets::pick_or_create(ui, egui::Id::new(("ws_place", guid)), icons::MAP_PIN, &location_now(ch, lang, guid), &opts, &lang.tr("Create"), width, CTL_H);
            let to = match picked {
                Some(widgets::Picked::Option(0)) => None,
                Some(widgets::Picked::Option(i)) => places.get(i - 1).cloned(),
                Some(widgets::Picked::Create(name)) => Some(place::Place::Named { name, home: false }),
                None => return,
            };
            for cmd in place::place_commands(ch, guid, to.as_ref()) {
                if ch.run(cmd, &mut res.status).is_none() {
                    break;
                }
                res.changed = true;
            }
        }
        // The skill a vehicle is driven with; a guess from its category
        // until picked.
        Ctl::PilotSkill => {
            let cur = rigging::skill_of(&d.e);
            let guessed = !rigging::PILOT_SKILLS.iter().any(|s| s.eq_ignore_ascii_case(&d.e.get(rigging::SKILL_FIELD)));
            let mut tip = lang.tr("The skill it is driven with");
            if guessed {
                tip = format!("{tip} ({})", lang.tr("guessed from the category"));
            }
            let name = |s: &str| lang.data_name("skills.xml", "", s);
            let mut pick = None;
            let tight = width < widgets::dropdown_width(ui, Some(icons::STEERING_WHEEL), &pilot_text(lang, &d.e, false));
            widgets::dropdown(ui, ("ws_item_skill", guid), Some(icons::STEERING_WHEEL), "", &pilot_text(lang, &d.e, tight), None, &tip, egui::vec2(width, CTL_H), |ui| {
                for s in rigging::PILOT_SKILLS {
                    if widgets::menu_entry(ui, s == cur, None, &name(s), "", true) {
                        pick = Some(s);
                    }
                }
            });
            if let Some(s) = pick.filter(|s| *s != cur || guessed) {
                res.changed |= ch.set(Command::SetItemText { guid: guid.clone(), field: rigging::SKILL_FIELD.into(), value: s.to_owned() });
            }
        }
        Ctl::Commlink => {
            let on = pill_on(&d.e, c);
            if widgets::toggle_pill(ui, on, &pill_label(lang, c)).on_hover_text(lang.tr("Your persona runs on this commlink")).clicked() {
                res.changed |= ch.set(Command::SetActiveCommlink { device: guid.clone(), on: !on });
            }
        }
        Ctl::HomeNode => {
            let on = pill_on(&d.e, c);
            let depth = chummer_core::calc::attribute_values(ch, "DEP", &Default::default()).total;
            let can = on || matrix::can_be_home_node(&d.e, depth);
            if ui.add_enabled_ui(can, |ui| widgets::toggle_pill(ui, on, &pill_label(lang, c))).inner.clicked() {
                res.changed |= ch.set(Command::SetHomeNode { device: guid.clone(), on: !on });
            }
        }
    }
}

/// Everything else an item holds: its own values (not the bookkeeping,
/// nor the items inside it, which have rows of their own).
fn all_data(ui: &mut egui::Ui, e: &Element, lang: &Language) {
    const SKIP: &[&str] = &[
        "guid", "sourceid", "id", "name", "source", "page", "notes", "notesColor", "location", "parentid", "extra", "discountedcost", "includedinparent",
        "wirelesson", "equipped", "active", "homenode", "sortorder", "stolen", "vehiclename", "weaponname", "gearname", "canswapattributes", "attributearray",
        "mods", "gears", "weapons", "weaponmounts", "weaponmountoptions", "cyberwares", "children", "accessories", "armormods", "underbarrel", "focusbindings",
        "conditionmonitor", "matrixcmfilled", "physicalcmfilled", "ammoloaded", "clips", "locations", "improvementsource",
        // Bookkeeping, not facts about the item.
        "suid", "forced", "forcedvalue", "inheritattributes", "sourcename", "customid", "customgroup", "order", "print", "selecttext", "objectid", "ratinglabel", "hide",
    ];
    let mut shown = chummer_core::xml::Element::new(e.name.clone());
    for c in e.elements() {
        let empty = c.elements().next().is_none() && c.text().trim().is_empty() && c.attrs.is_empty();
        if !SKIP.contains(&c.name.as_str()) && !empty {
            shown.push(c.clone());
        }
    }
    if shown.elements().next().is_none() {
        super::dialog::note(ui, lang.tr("Nothing else is known about it."));
        return;
    }
    crate::browser::record_fields(ui, &shown, 1);
}

impl CharacterView {
    /// "All data…" (a row's menu): the item's data, in a dialog.
    pub(super) fn data_dialog(&mut self, ctx: &egui::Context, lang: &Language) {
        let Some(e) = self.data_ask.as_ref().and_then(|g| edit::find(&self.doc, g)) else {
            self.data_ask = None;
            return;
        };
        let mut open = true;
        super::dialog::window(ctx, "ws_item_data", &e.get("name"), &mut open, egui::vec2(480.0, 0.0), false, |ui| {
            ui.set_width(ui.available_width());
            all_data(ui, e, lang);
        });
        if !open {
            self.data_ask = None;
        }
    }
}

/// A weapon's accessory mounts (`weapon::mount_map`) as tiles: what sits
/// on each (a lock on what came with it), the free ones dashed, and what
/// is inside it; with the guid of what is on each. Free mounts are where
/// "+ Accessory…" can go.
fn mount_tiles(e: &Element, lang: &Language, muted: Color32) -> (Vec<Tile>, Vec<Option<String>>) {
    use chummer_core::items::weapon;
    let mut map = weapon::mount_map(e);
    // The book's order (Top, Under, Barrel, Stock, Side), rails after.
    let rank = |m: &str| weapon::MOUNT_ORDER.iter().position(|o| *o == m).unwrap_or(weapon::MOUNT_ORDER.len());
    map.sort_by_key(|s| (s.added, rank(&s.mount)));
    let tile = |mount: String, by: Option<(String, String)>, integral: bool, added: bool| {
        let tip = if integral {
            lang.tr("Came with the weapon: it stays on this mount")
        } else if added {
            lang.tr("A mount an accessory adds")
        } else {
            String::new()
        };
        let (guid, body) = by.map_or((None, lang.tr("free")), |(g, n)| (Some(g), n));
        let look = if guid.is_some() { TileLook::Filled } else { TileLook::Empty };
        (Tile { head: mount, head_accent: added, body, glyph: integral.then_some((icons::LOCK_SIMPLE, muted)), look, tip, click: guid.is_some(), ..Default::default() }, guid)
    };
    let on = map.iter().map(|s| tile(lang.tr(&s.mount), s.by.as_ref().map(|u| (u.guid.clone(), u.name.clone())), s.by.as_ref().is_some_and(|u| u.integral), s.added));
    let inside = weapon::internal(e);
    on.chain(inside.iter().map(|u| tile(lang.tr("Internal"), Some((u.guid.clone(), u.name.clone())), u.integral, false))).unzip()
}

/// A vehicle's drone racks (`items::dock`) as tiles: the rack's size over
/// the drone in it (muted, with an arrow, while it is out). A drone row
/// dragged over them lights the racks it fits and is dropped there.
/// With them, each rack and its drone.
fn rack_tiles(ui: &egui::Ui, ch: &Doc, guid: &str, lang: &Language) -> (Vec<Tile>, Vec<(String, Option<String>)>) {
    use chummer_core::items::dock;
    let ws = theme::ws(ui);
    let drag = table::dragging(ui.ctx());
    // (How many are racked is the vehicle's row's tag, R19.)
    dock::racks(ch, guid)
        .into_iter()
        .map(|r| {
            let size = lang.tr(dock::SIZES[r.size]);
            let head = if r.landing { lang.tr_fmt("{0}, landing", &[&size]) } else { size };
            let tip = if r.landing { lang.tr("Landing rack: takes its drone back by itself") } else { lang.tr("Standard rack: its drone is put back by hand") };
            let drop = drag.as_ref().is_some_and(|d| dock::check(ch, &d.key, &r.guid).is_ok());
            let look = if r.drone.is_some() { TileLook::Filled } else { TileLook::Empty };
            let (glyph, color) = if r.out { (Some((icons::ARROW_SQUARE_OUT, ws.accent)), Some(ws.muted)) } else { (None, None) };
            let body = r.drone.as_ref().map_or_else(|| lang.tr("empty"), |(_, n)| n.clone());
            (Tile { head, body, glyph, color, look, tip, click: r.drone.is_some(), drop, ..Default::default() }, (r.guid, r.drone.map(|(g, _)| g)))
        })
        .unzip()
}
