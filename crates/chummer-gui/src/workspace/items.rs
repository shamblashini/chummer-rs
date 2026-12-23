//! The Workspace's item pages: Cyberware & Bioware, the Street Gear
//! sub-tabs (Gear, Clothing & Armor, Weapons, Drugs, Lifestyles) and
//! Vehicles & Drones ("D · Purchase & inventory").
//!
//! Each page is the inventory: the section's items in the item table
//! (`ws_inventory`, `workspace::table`) in a fixed-height panel that
//! scrolls itself, with the selected item's details docked under it (a
//! lifestyle's editor among them). The catalog (`ws_catalog`) opens from
//! its strip beside the inventory, or above it with a drag handle when
//! the page is narrow; the inventory stays where it is. What is added
//! shows there at once, marked, with an inline Undo; the head counts what
//! was added on the page, with Undo all. Nuyen and essence are the budget
//! bar's (before → after while a catalog record is picked). A click on an
//! item selects it and, while the catalog is open, makes it the catalog's
//! target when it can hold what the catalog sells.
//!
//! A child module of `view` (declared there with `#[path]`) so it can
//! use the view's state; changes go through the same commands as the
//! Classic tab pages.

use std::collections::HashSet;
use std::sync::Arc;

use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::items::{edit, place};
use chummer_core::lang::Language;
use chummer_core::sections::{self, Section as Sec};
use chummer_core::sources::SourcebookLibrary;
use eframe::egui::{self, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind};

use super::ws_inspector;
use super::ws_inventory::{self, DRUGS};
use super::{kind_noun, CharacterView, Tab, STREET_GEAR};
use crate::pdf_ui::Status;
use crate::theme;
use crate::workspace::icons;
use crate::workspace::table::{self, EmptyCard, Footer, Row};
use crate::workspace::widgets::{self, Look};

/// The page is laid out side by side from this width (else stacked).
pub const SIDE_BY_SIDE: f32 = 820.0;
/// What the attribute table needs beside a catalog.
const ATTRIBUTES_LEAST: f32 = 712.0;
/// Below this window width the inspector folds into the catalog's
/// details strip while the catalog is open.
pub const FOLD_INSPECTOR: f32 = 1180.0;
const HEAD_H: f32 = 36.0;
const HANDLE_H: f32 = 10.0;

/// The Workspace's item-page state, kept in the view.
#[derive(Default)]
pub struct GearState {
    /// The inline catalog, while one is open.
    pub(super) catalog: Option<super::ws_catalog::Catalog>,
    /// The Workspace item inspector's own state (sell percentage,
    /// location being typed, ammunition choices).
    pub(super) editor: super::ws_inspector::WsItemEditor,
    /// The inventory rows per revision (`ws_inventory_rows`).
    pub(super) rows: crate::memo::Memo<ws_inventory::RowsKey, Arc<Vec<Row>>>,
    /// The page being visited and what was bought on it.
    pub(super) visit: Option<Visit>,
    /// Scroll the inventory to this row next frame (just added).
    pub(super) scroll_to: Option<String>,
    /// Keys go to the catalog (else the inventory); Tab switches.
    pub(super) focus_catalog: bool,
    /// While a row is dragged: the inventory's drop targets
    /// (`ws_inventory_drops`), with the key they were computed for.
    pub(super) drops: Option<(u64, table::Drops)>,
    /// While an inventory row is dragged: its siblings, which it may be
    /// put before or after (none while a column sort is on).
    pub(super) reorder: Option<HashSet<String>>,
    /// The kind last chosen for adding into an item, by the item's kind
    /// ("vehicle" → "weaponmount"), for this session.
    pub(super) into_kinds: std::collections::HashMap<String, &'static str>,
    /// The details dock last frame: the height its content needs, and
    /// the height it has.
    #[cfg(test)]
    pub(super) dock: (f32, f32),
}

/// A visit of an item page: from showing it until another page shows.
pub struct Visit {
    pub page: Page,
    /// Items bought here, oldest first.
    pub adds: Vec<Added>,
    /// The catalog was folded here (it opens by itself otherwise, when
    /// the preference says so).
    pub folded: bool,
}

/// An item bought on the page: which, and where its command sits in the
/// session log (to tell whether Undo would take back exactly it).
pub struct Added {
    pub guid: String,
    /// The session log's length right after it.
    pub log_len: usize,
}

/// An item page: its tab and, on Street Gear, the sub-tab.
pub type Page = (Tab, usize);

/// The kinds bought on a page whose items are in `container` (what
/// Classic's "Add …" buttons offer).
pub(crate) fn page_kinds(container: &str) -> &'static [&'static str] {
    match container {
        "gears" => &["gear"],
        "cyberwares" => &["cyberware", "bioware"],
        "armors" => &["armor", "armormod"],
        "weapons" => &["weapon", "accessory"],
        "vehicles" => &["vehicle", "mod"],
        "lifestyles" => &["lifestyle", "lifestylequality"],
        // Pages whose Add button opens the catalog (`ws_catalog_page`).
        "qualities" => &["quality"],
        "powers" => &["power"],
        "complexforms" => &["complexform"],
        "spells" => &["spell"],
        "aiprograms" => &["aiprogram"],
        "martialarts" => &["martialart"],
        "critterpowers" => &["critterpower"],
        _ => &[],
    }
}

/// The section of an item page, `None` for Drugs (no tree section).
fn page_section(page: Page) -> Option<Sec> {
    match page.0 {
        Tab::Cyberware => Some(sections::CYBERWARE),
        Tab::Vehicles => Some(sections::VEHICLES),
        Tab::StreetGear => STREET_GEAR.get(page.1).and_then(|(_, s)| *s),
        Tab::Common => Some(sections::QUALITIES),
        Tab::Adept => Some(sections::POWERS),
        Tab::Technomancer => Some(sections::COMPLEX_FORMS),
        Tab::Magician => Some(sections::SPELLS),
        Tab::AdvancedPrograms => Some(sections::AI_PROGRAMS),
        Tab::MartialArts => Some(sections::MARTIAL_ARTS),
        Tab::Critter => Some(sections::CRITTER_POWERS),
        _ => None,
    }
}

/// The container of an item page's items ("" for Drugs).
pub(crate) fn page_container(page: Page) -> &'static str {
    page_section(page).map_or("", |s| s.container)
}

impl CharacterView {
    /// Builds the inventory rows of an item page (Gear for Street Gear) as
    /// on a new revision, with the default sort and grouping; returns the
    /// rows. For the performance suite (`ui_tests/perf.rs`).
    #[cfg(test)]
    pub(crate) fn ws_inventory_rows_cold(&self, tab: Tab, lang: &Language) -> usize {
        let sec = page_section((tab, 0)).unwrap_or(DRUGS);
        let cols = ws_inventory::columns(sec.container, self.doc.created, lang);
        self.ws_inventory_forget();
        self.ws_inventory_rows(&sec, &cols, lang, None, table::GroupBy::Default).len()
    }

    /// Closes the item page's catalog.
    #[cfg(test)]
    pub(crate) fn ws_gear_close_catalog(&mut self) {
        self.ws_gear.catalog = None;
    }

    /// The details dock: the height its content needs and the height it
    /// has.
    #[cfg(test)]
    pub(crate) fn ws_dock_size(&self) -> (f32, f32) {
        self.ws_gear.dock
    }

    /// Drops the built inventory rows, as a new revision would.
    #[cfg(test)]
    pub(crate) fn ws_inventory_forget(&self) {
        self.ws_gear.rows.clear();
    }

    /// The page the view shows, when it is an item page.
    pub(crate) fn ws_item_page(&self, tab: Tab) -> Option<Page> {
        match tab {
            Tab::Cyberware | Tab::Vehicles => Some((tab, 0)),
            Tab::StreetGear => Some((tab, self.gear_tab)),
            _ => None,
        }
    }

    /// The creation budget (None in career).
    pub(crate) fn ws_budget(&self) -> Option<&chummer_core::chargen::Budget> {
        self.budget.as_ref()
    }

    /// The page the catalog serves on a tab: an item page, or a page whose
    /// section's Add button opens it (qualities on Attributes &
    /// Qualities).
    pub(crate) fn ws_catalog_page(&self, tab: Tab) -> Option<Page> {
        self.ws_item_page(tab).or_else(|| matches!(tab, Tab::Common | Tab::Adept | Tab::Technomancer | Tab::Magician | Tab::AdvancedPrograms | Tab::MartialArts | Tab::Critter).then_some((tab, 0)))
    }

    /// Whether the inspector folds away: a narrow window with the catalog
    /// open on the page shown and no owned item selected (the catalog's
    /// details strip shows its record instead).
    pub(crate) fn ws_inspector_folded(&self, window_width: f32) -> bool {
        window_width < FOLD_INSPECTOR && self.item_editor.is_none() && self.ws_gear.catalog.as_ref().is_some_and(|c| self.ws_item_page(self.tab) == Some(c.page))
    }

    /// The Workspace page for an item tab, `None` for other tabs. Returns
    /// whether the character changed.
    pub(crate) fn ws_items_page(&mut self, ui: &mut egui::Ui, tab: Tab, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> Option<bool> {
        let page = self.ws_item_page(tab)?;
        let sec = page_section(page).unwrap_or(DRUGS);
        if self.ws_gear.visit.as_ref().is_none_or(|v| v.page != page) {
            self.ws_gear.visit = Some(Visit { page, adds: Vec::new(), folded: false });
        }
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 10.0;
        // No toolbar or summary cards above the inventory: the budget bar
        // shows nuyen and essence (before → after while a catalog record
        // is picked), the catalog opens from its strip, a lifestyle's
        // editor is in its details. Nothing above the table comes and
        // goes with the catalog (R16).
        if sec.container == "weapons" {
            changed |= self.natural_weapon_notice(ui, lang);
        }
        // Within the page (a wide card above may have widened the Ui).
        let rect = ui.available_rect_before_wrap();
        let clip = ui.clip_rect();
        let rect = Rect::from_min_max(rect.min, egui::pos2(rect.right().min(clip.right()), rect.bottom().min(clip.bottom()).max(rect.top() + 200.0)));
        let kinds = page_kinds(sec.container);
        let shop = !kinds.is_empty() && sec.container != "drugs";
        // Always open: the catalog is there on every item page, in the
        // page's kind; the keys stay with the inventory.
        let prefs = crate::prefs::Catalog::get(ui.ctx());
        let folded = self.ws_gear.visit.as_ref().is_some_and(|v| v.folded);
        if shop && prefs.always && !folded && self.ws_gear.catalog.as_ref().is_none_or(|c| c.page != page) {
            if let Some(k) = kinds.first() {
                self.ws_open_catalog_here(page, k);
                self.ws_catalog_hand_back();
            }
        }
        // The ground under everything here: a click on nothing drops the
        // selection, and with it what the catalog adds into (as Esc
        // does). Drawn first, so whatever is on it takes its own clicks.
        let ground = ui.interact(rect.expand(12.0).intersect(clip), egui::Id::new(("ws_items_ground", page.0 as u8, page.1)), Sense::click());
        let popup_id = ws_inventory::table_id(page).with("popup_prev");
        let popup = ui.ctx().is_popup_open() || ui.ctx().data(|d| d.get_temp::<bool>(popup_id)).unwrap_or(false);
        let asking = self.confirm_remove.is_some() || self.sell_ask.is_some() || self.hint_ask.is_some() || self.holds_ask.is_some() || self.data_ask.is_some();
        if ground.clicked() && !popup && !asking && !self.ws_gear.editor.renaming() {
            self.item_editor = None;
            self.ws_catalog_leave_into();
        }
        changed |= self.ws_drawer(ui, rect, page, shop, engine, lang, pdfs, status, |v, ui, r, _, status| v.ws_inventory_panel(ui, r, page, &sec, engine, lang, pdfs, status));
        ui.allocate_rect(rect, Sense::hover());
        Some(changed)
    }

    /// A page with the catalog as a drawer: `body` (the inventory, or a
    /// whole page) keeps its place; the catalog slides out on its right
    /// (or its left, as the preferences have it;
    /// wide) or rises under it (narrow), and only the body's far edge
    /// gives way (R16). `strip`: closed, the catalog waits in a strip
    /// (item pages); else the page's own Add button opens it and the
    /// body has all the room. `body` gets its rect and whether it is
    /// stacked. Returns true if the character changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ws_drawer(&mut self, ui: &mut egui::Ui, rect: Rect, page: Page, strip: bool, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, body: impl FnOnce(&mut Self, &mut egui::Ui, Rect, bool, &mut Status) -> bool) -> bool {
        let mut changed = false;
        let open = self.ws_gear.catalog.as_ref().is_some_and(|c| c.page == page);
        let anim = crate::workspace::controls::animate(ui.ctx(), ("ws_catalog_open", page.0 as u8, page.1), open, 0.22);
        let kinds = page_kinds(page_container(page));
        if !strip && anim <= 0.0 {
            return body(self, ui, rect, false, status);
        }
        if open {
            // Tab switches between the catalog and the page.
            let keys_free = !ui.ctx().wants_keyboard_input() || ui.ctx().memory(|m| m.has_focus(egui::Id::new("ws_catalog_search")));
            if keys_free && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                self.ws_gear.focus_catalog = !self.ws_gear.focus_catalog;
                ui.memory_mut(|m| m.surrender_focus(egui::Id::new("ws_catalog_search")));
            }
        }
        // Folded: the strip's width (or height), or nothing.
        let folded = if strip { crate::workspace::controls::STRIP } else { 0.0 };
        // Attributes & Qualities needs more room than the rest.
        let least = if page.0 == Tab::Common { ATTRIBUTES_LEAST } else { SIDE_BY_SIDE - 380.0 };
        if rect.width() >= least + 380.0 {
            let full = (rect.width() * 0.47).clamp(380.0, 540.0).min((rect.width() - least).max(380.0));
            let w = folded + (full - folded) * anim;
            let gap = if w > 0.5 { 12.0 } else { 0.0 };
            let on_left = crate::prefs::Catalog::get(ui.ctx()).left;
            let (side, rest) = if on_left {
                let x = rect.left() + w;
                (Rect::from_min_max(rect.min, egui::pos2(x, rect.bottom())), Rect::from_min_max(egui::pos2(x + gap, rect.top()), rect.max))
            } else {
                let x = rect.right() - w;
                (Rect::from_min_max(egui::pos2(x, rect.top()), rect.max), Rect::from_min_max(rect.min, egui::pos2(x - gap, rect.bottom())))
            };
            changed |= body(self, ui, rest, false, status);
            if open {
                // Sliding out: the catalog at its full width, shown as far
                // as it has come.
                let fold = self.ws_inspector_folded(ui.ctx().content_rect().width());
                let saved = ui.clip_rect();
                ui.set_clip_rect(saved.intersect(side));
                // (Its far edge at the page's edge comes last.)
                let at = Rect::from_min_size(egui::pos2(if on_left { side.right() - full } else { side.left() }, rect.top()), egui::vec2(full, rect.height()));
                changed |= self.ws_catalog_panel(ui, at, false, fold, engine, lang, pdfs, status);
                ui.set_clip_rect(saved);
            } else if strip && strip_side(ui, side, on_left, ("ws_catalog_strip", page.0 as u8, page.1), &lang.tr("Catalog"), &lang.tr("Open the catalog")).clicked() {
                if let Some(k) = kinds.first() {
                    self.ws_open_catalog_here(page, k);
                }
            }
        } else {
            let id = egui::Id::new(("ws_items_split", page.0 as u8, page.1));
            let mut inv_h: f32 = ui.ctx().data_mut(|d| d.get_persisted(id)).unwrap_or(318.0);
            inv_h = inv_h.clamp(120.0, (rect.height() - 180.0).max(120.0));
            let full = rect.height() - inv_h - HANDLE_H;
            let cat_h = folded + (full - folded) * anim;
            let bottom = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - cat_h), rect.max);
            let gap = if cat_h > 0.5 { HANDLE_H } else { 0.0 };
            let handle = Rect::from_min_max(egui::pos2(rect.left(), bottom.top() - gap), egui::pos2(rect.right(), bottom.top()));
            let top = Rect::from_min_max(rect.min, egui::pos2(rect.right(), handle.top()));
            changed |= body(self, ui, top, true, status);
            if open {
                // (A click on the handle is not one on the ground.)
                ui.interact(handle, id.with("handle_click"), Sense::click());
                let fold = self.ws_inspector_folded(ui.ctx().content_rect().width());
                // Rising: the catalog at its full height, shown as far as
                // it has come.
                let saved = ui.clip_rect();
                ui.set_clip_rect(saved.intersect(bottom));
                let at = Rect::from_min_size(bottom.min, egui::vec2(bottom.width(), full));
                changed |= self.ws_catalog_panel(ui, at, true, fold, engine, lang, pdfs, status);
                ui.set_clip_rect(saved);
                if anim >= 1.0 {
                    let r = ui.interact(handle, id.with("handle"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(lang.tr("Resize the catalog and the page"));
                    let ws = theme::ws(ui);
                    let bar = Rect::from_center_size(handle.center(), egui::vec2(36.0, 4.0));
                    ui.painter().rect_filled(bar, CornerRadius::same(2), if r.hovered() || r.dragged() { ws.muted } else { ws.control });
                    if r.dragged() {
                        inv_h += r.drag_delta().y;
                        ui.ctx().data_mut(|d| d.insert_persisted(id, inv_h.clamp(120.0, (rect.height() - 180.0).max(120.0))));
                    }
                }
            } else if strip && strip_across(ui, bottom, ("ws_catalog_strip", page.0 as u8, page.1), &lang.tr("Catalog"), &lang.tr("Open the catalog")).clicked() {
                if let Some(k) = kinds.first() {
                    self.ws_open_catalog_here(page, k);
                }
            }
        }
        changed
    }

    /// The inventory panel in `rect`: its head (title, count, what was
    /// bought here, expand/collapse, columns), the table and the details
    /// dock under it.
    #[allow(clippy::too_many_arguments)]
    fn ws_inventory_panel(&mut self, ui: &mut egui::Ui, rect: Rect, page: Page, sec: &Sec, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let ws = theme::ws(ui);
        let catalog_open = self.ws_gear.catalog.as_ref().is_some_and(|c| c.page == page);
        let cols = ws_inventory::columns(sec.container, self.doc.created, lang);
        let id = ws_inventory::table_id(page);
        let sort = table::sort_of(ui.ctx(), id);
        let group = if sec.container == "drugs" { table::GroupBy::Default } else { table::group_of(ui.ctx(), id) };
        let rows = self.ws_inventory_rows(sec, &cols, lang, sort, group);
        self.ws_inventory_drops(ui.ctx(), page, sec, &rows, lang);
        let added: HashSet<String> = self.ws_gear.visit.as_ref().map(|v| v.adds.iter().map(|a| a.guid.clone()).filter(|g| edit::find(&self.doc, g).is_some()).collect()).unwrap_or_default();
        let events;
        let mut undo_all = false;
        let mut fold_all: Option<bool> = None;
        let mut build_drug = false;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut child;
        ui.painter().rect(rect, CornerRadius::same(6), ws.raised, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        ui.set_clip_rect(inner.intersect(ui.clip_rect()));
        // (What was bought here is marked in the table and counted in the
        // head, with Undo all; no tray that grows and pushes the table.)
        // Head. (A click between its controls is not one on the ground.)
        let head = Rect::from_min_size(inner.min, egui::vec2(inner.width(), HEAD_H));
        ui.interact(Rect::from_min_size(head.min, egui::vec2(head.width(), HEAD_H + table::HEADER_H)), id.with("head_ground"), Sense::click());
        ui.painter().rect_filled(Rect::from_min_size(egui::pos2(head.left(), head.bottom() - 1.0), egui::vec2(head.width(), 1.0)), CornerRadius::ZERO, ws.divider);
        let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(egui::vec2(table::INSET, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        hu.spacing_mut().item_spacing.x = 8.0;
        let (glyph, title) = match sec.container {
            // (No one wears a stash.)
            "gears" if self.is_stash() => (icons::PACKAGE, lang.tr("Gear")),
            "cyberwares" if self.is_stash() => (icons::CPU, lang.tr("Cyberware & Bioware")),
            "cyberwares" => (icons::USER_FOCUS, lang.tr("Installed")),
            "gears" => (icons::PACKAGE, lang.tr("Your gear")),
            "drugs" => (icons::PILL, lang.tr("Your drugs")),
            _ => (super::ws_inventory::kind_icon(sec.item), lang.tr(sec.label)),
        };
        hu.label(icons::icon(glyph, 15.0, ws.accent));
        hu.label(widgets::title(&title, &ws));
        widgets::count_pill(&mut hu, &table::item_count(&rows).to_string(), ws.selection, ws.accent);
        // The loadouts, where equipping is (gear, armor, weapons).
        if !self.is_stash() && chummer_core::items::loadout::LISTS.iter().any(|(c, _)| *c == sec.container) {
            hu.add_space(6.0);
            self.ws_loadout_pills(&mut hu, lang, status);
        }
        hu.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            table::columns_button(ui, id, &cols, lang);
            if sec.container != "drugs" {
                let default = if sec.container == "cyberwares" { lang.tr("Type") } else if sec.container == "lifestyles" { lang.tr("Chummer's groups") } else { lang.tr("Location") };
                table::group_button(ui, id, &[(table::GroupBy::Default, default), (table::GroupBy::Category, lang.tr("Category")), (table::GroupBy::None, lang.tr("None"))], lang);
            }
            let parents = table::parent_keys(&rows);
            if !parents.is_empty() {
                let all_open = table::closed_of(ui.ctx(), id).is_empty();
                let (g, t) = if all_open { (icons::ARROWS_IN_LINE_VERTICAL, lang.tr("Collapse all")) } else { (icons::ARROWS_OUT_LINE_VERTICAL, lang.tr("Expand all")) };
                if widgets::button(ui, Some(g), &t, Look::Ghost, 24.0).clicked() {
                    fold_all = Some(all_open);
                }
            }
            // (An empty list offers it in its empty card instead.)
            if sec.container == "drugs" && !rows.is_empty() && widgets::button(ui, Some(icons::FLASK), &lang.tr("Build custom drug…"), Look::Secondary, 24.0).clicked() {
                build_drug = true;
            }
            if !added.is_empty() {
                let online = self.doc.is_online();
                let r = ui.add_enabled_ui(!online, |ui| widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Undo all"), Look::Ghost, 24.0)).inner;
                if r.on_hover_text(lang.tr("Take back everything bought on this page")).on_disabled_hover_text(lang.tr(crate::doc::ONLINE_UNDO)).clicked() {
                    undo_all = true;
                }
                ui.label(RichText::new(lang.tr_fmt("{0} added on this page", &[&added.len()])).size(11.5).color(ws.stun));
                ui.label(icons::icon(icons::CLOCK_COUNTER_CLOCKWISE, 13.0, ws.stun));
            }
        });
        // The selected item, and its details laid out first: the dock is
        // exactly as tall as they need (one height for nearly every item,
        // so the table keeps its place when the selection changes, R34).
        // (Lifestyles and drugs are lists of their own, not in the item
        // places: their items directly.)
        let selected = self.item_editor.as_ref().map(|(g, _)| g.clone()).filter(|g| {
            place::root_container(&self.doc, g) == Some(sec.container) || self.doc.doc.child(sec.container).is_some_and(|c| c.elements().any(|e| e.get("guid") == *g))
        });
        let dock_id = egui::Id::new("ws_items_dock");
        let folded: bool = ui.ctx().data_mut(|d| d.get_persisted(dock_id.with("folded"))).unwrap_or(false);
        // (Its Esc leaves the name, not the item.)
        let renaming = self.ws_gear.editor.renaming();
        let details = selected.as_deref().and_then(|g| {
            let view = table::layout(&cols, inner.width(), &table::column_choices(ui.ctx(), id));
            let facts = ws_inspector::RowFacts::of(&rows, &cols, Some(&view), g);
            self.ws_details(ui, engine, lang, sec, g, facts, inner.width() - 2.0 * table::INSET, true)
        });
        let want = DOCK_TOP + details.as_ref().map_or(widgets::BAND_H, |d| d.height()) + DOCK_BOTTOM;
        let room = inner.height() - HEAD_H - DOCK_HEAD - TABLE_MIN;
        // Too little room for both: the dock scrolls, or keeps its title
        // line only.
        let body_h = if folded || room < DOCK_MIN { 0.0 } else { want.min(room).floor() };
        #[cfg(test)]
        {
            self.ws_gear.dock = (want, body_h);
        }
        let dock_total = DOCK_HEAD + body_h;
        // Table.
        let table_rect = Rect::from_min_max(egui::pos2(inner.left(), head.bottom()), egui::pos2(inner.right(), inner.bottom() - dock_total));
        let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(table_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        // (Essence left is the budget bar's.)
        let footer = Footer {
            // (Nothing to count or sum in an empty list.)
            left: if rows.is_empty() { String::new() } else { ws_inventory::count_line(lang, &rows) },
            accent: String::new(),
            cells: Vec::new(),
            tail: if rows.is_empty() { String::new() } else { lang.tr("purchase value") },
        };
        let kinds = page_kinds(sec.container);
        let empty = EmptyCard {
            title: lang.tr_fmt("No {0} yet", &[&kind_noun(lang, sec.label)]),
            sub: if kinds.is_empty() { lang.tr("Build one from its components. Ready-made drugs are in the Gear catalog.") } else { lang.tr("Buy from the catalog; it opens next to this list.") },
            button: if kinds.is_empty() { lang.tr("Build custom drug…") } else { lang.tr("Buy…") },
            glyph: icons::PLUS,
        };
        // (A dialog about an item has the keys: its Esc closes it only.)
        let asking = self.confirm_remove.is_some() || self.sell_ask.is_some() || self.hint_ask.is_some() || self.holds_ask.is_some() || self.data_ask.is_some();
        let focused = !asking && (!catalog_open || !self.ws_gear.focus_catalog);
        let shown_rows: &[Row] = &rows[..];
        let mut details_changed = false;
        let mut close_details = false;
        // Esc closes a menu first, not the details under it.
        // (Last frame's too: the menu may have shut on this very key.)
        let popup_prev = id.with("popup_prev");
        let popup_was_open = ui.ctx().is_popup_open() || ui.ctx().data(|d| d.get_temp::<bool>(popup_prev)).unwrap_or(false);
        {
            // The states as copies: the details below change the character.
            let st = self.ws_inventory_states(lang, &added);
            let (sel, target, just, scroll) = (st.selected.map(str::to_owned), st.target.map(str::to_owned), st.just_added.map(|(g, t, c)| (g.to_owned(), t, c)), st.scroll_to.map(str::to_owned));
            // Buying into a location: its group is the target.
            let target = target.or_else(|| self.ws_gear.catalog.as_ref().and_then(|c| c.location.as_ref()).map(|(g, _)| format!("{}/loc/{g}", sec.container)));
            let drops = self.ws_gear.drops.take();
            let reorder = self.ws_gear.reorder.clone();
            let states = table::States { selected: sel.as_deref(), target: target.as_deref(), added: Some(&added), just_added: just.as_ref().map(|(g, t, c)| (g.as_str(), t.clone(), *c)), scroll_to: scroll.as_deref(), scroll_align: None, drops: drops.as_ref().map(|(_, d)| d), reorder: reorder.as_ref() };
            let t = table::Table::new(ws_inventory::table_salt(page), &cols).height(table_rect.height()).footer(footer).focused(focused).draggable().row_menu().select_only().books(pdfs);
            let t = t.empty(empty);
            events = t.show(&mut tu, shown_rows, &states, lang, |_, _| {});
            drop(states);
            self.ws_gear.drops = drops;
        }
        // The dock.
        {
            // One divider between the table and the dock (R35: parts of a
            // card are split by a line, not a band).
            let dhead = Rect::from_min_size(table_rect.left_bottom(), egui::vec2(inner.width(), DOCK_HEAD));
            // Between an item's details is not the ground; an empty dock is.
            if details.is_some() {
                ui.interact(Rect::from_min_max(dhead.min, inner.max), id.with("dock_ground"), Sense::click());
            }
            ui.painter().rect_filled(Rect::from_min_size(dhead.min, egui::vec2(dhead.width(), 1.0)), CornerRadius::ZERO, ws.divider);
            // Title line: the fold arrow, the icon and the name where a
            // row of the table has them.
            let left = dhead.left() + table::INSET;
            // (Under the divider; the title's parts are centred on it too.)
            let line = Rect::from_min_max(egui::pos2(left + 40.0, dhead.top() + 1.0), egui::pos2(dhead.right() - table::INSET, dhead.bottom()));
            let mid = line.center().y.round();
            let mut fu = ui.new_child(egui::UiBuilder::new().id_salt("ws_dock_fold").max_rect(Rect::from_center_size(egui::pos2(left + 8.0, mid), egui::vec2(20.0, 20.0))));
            let glyph = if folded { icons::CARET_RIGHT } else { icons::CARET_DOWN };
            let tip = if folded { lang.tr("Show the details") } else { lang.tr("Fold the details away") };
            if widgets::icon_button(&mut fu, glyph, 20.0).on_hover_text(tip).clicked() {
                ui.ctx().data_mut(|d| d.insert_persisted(dock_id.with("folded"), !folded));
            }
            let body = Rect::from_min_size(dhead.left_bottom(), egui::vec2(inner.width(), body_h));
            match details {
                Some(d) => {
                    if let Some(e) = selected.as_deref().and_then(|g| edit::find(&self.doc, g)) {
                        icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(left + 27.0, mid), egui::vec2(14.0, 14.0)), ws_inventory::kind_icon(edit::tag_of(e)), 14.0, ws.accent);
                    }
                    details_changed |= self.ws_details_title(ui, line, &d, lang, pdfs, status);
                    if body_h > 0.0 {
                        let mut du = ui.new_child(egui::UiBuilder::new().id_salt("ws_dock_body").max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
                        du.set_clip_rect(body.intersect(ui.clip_rect()));
                        // It scrolls only when the window is too short.
                        egui::ScrollArea::vertical().id_salt(("ws_items_dock_scroll", page.0 as u8, page.1)).max_height(body_h).auto_shrink([false, false]).show(&mut du, |ui| {
                            let size = egui::vec2(body.width() - 2.0 * table::INSET, d.height());
                            let at = Rect::from_min_size(ui.cursor().min + egui::vec2(table::INSET, DOCK_TOP), size);
                            let mut iu = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::top_down(egui::Align::Min)));
                            // Labels at their length (the table's cells truncate).
                            iu.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            details_changed |= self.ws_details_body(&mut iu, d, lang, status);
                            ui.allocate_space(egui::vec2(size.x, want));
                        });
                    }
                }
                None => {
                    let p = ui.painter();
                    p.text(egui::pos2(left + 20.0, mid), egui::Align2::LEFT_CENTER, lang.tr("Details"), widgets::bold(13.0), ws.muted);
                    if body_h > 0.0 {
                        p.text(egui::pos2(left + 20.0, body.top() + DOCK_TOP + 7.0), egui::Align2::LEFT_CENTER, lang.tr("Select an item to see its details here."), widgets::font(widgets::Role::Caption), ws.muted);
                    }
                }
            }
        }
        // Esc drops the selection (when no text box has the keys).
        if selected.is_some() && !renaming && focused && !popup_was_open && super::widgets::keys_free(ui.ctx()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close_details = true;
        }
        // Esc with nothing selected: stop buying into a location.
        if selected.is_none() && focused && !popup_was_open && super::widgets::keys_free(ui.ctx()) && self.ws_gear.catalog.as_ref().is_some_and(|c| c.location.is_some()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.ws_catalog_leave_into();
        }
        if close_details {
            self.item_editor = None;
            self.ws_catalog_leave_into();
        }
        let open_now = ui.ctx().is_popup_open();
        ui.ctx().data_mut(|d| d.insert_temp(popup_prev, open_now));
        self.ws_gear.scroll_to = None;
        if tu.ui_contains_pointer() && tu.input(|i| i.pointer.any_pressed()) {
            self.ws_gear.focus_catalog = false;
        }
        if build_drug {
            self.drug_builder.open = true;
        }
        // Events.
        if let Some(close) = fold_all {
            table::set_closed(ui.ctx(), id, if close { table::parent_keys(&rows) } else { HashSet::new() });
        }
        let mut changed = false;
        let out = self.ws_inventory_events(events, page, sec, lang, pdfs, status);
        changed |= out.changed | details_changed;
        if undo_all {
            let adds: Vec<String> = self.ws_gear.visit.as_ref().map(|v| v.adds.iter().rev().map(|a| a.guid.clone()).collect()).unwrap_or_default();
            for g in adds {
                if edit::find(&self.doc, &g).is_some() {
                    changed |= self.ws_undo_added(sec, &g, status);
                }
            }
        }
        if let Some((key, to)) = out.drop_buy {
            changed |= self.ws_catalog_drop_buy(&key, to, lang, status);
        }
        if let Some((tag, into)) = out.buy {
            if !catalog_open || self.ws_gear.catalog.as_ref().is_some_and(|c| !c.sells(&tag) || c.target().is_some()) {
                self.ws_open_catalog(page, &tag);
            }
            self.ws_catalog_set_location(into, lang);
            self.ws_gear.focus_catalog = true;
        }
        changed
    }

    /// Record an item bought on the page (for the marks, the inline Undo
    /// and the tray).
    pub(super) fn ws_record_add(&mut self, guid: String) {
        let log_len = self.doc.session().map_or(0, |s| s.log().len());
        if let Some(v) = &mut self.ws_gear.visit {
            v.adds.push(Added { guid: guid.clone(), log_len });
        }
        self.ws_gear.scroll_to = Some(guid);
    }
}

/// Every item guid in a section's container (all depths).
pub(super) fn section_guids(ch: &chummer_core::character::Character, sec: &Sec) -> HashSet<String> {
    let tree = if sec.container == "drugs" {
        return ch.items("drugs", "drug").iter().map(|d| d.get("guid")).collect();
    } else {
        chummer_core::tree::section_tree(&ch.doc, sec)
    };
    let mut out = HashSet::new();
    fn walk(nodes: &[chummer_core::tree::ItemNode], out: &mut HashSet<String>) {
        for n in nodes {
            if let chummer_core::tree::Entry::Item { el, .. } = &n.value {
                let g = el.get("guid");
                if !g.is_empty() {
                    out.insert(g);
                }
            }
            walk(&n.children, out);
        }
    }
    walk(&tree, &mut out);
    out
}

/// The section of the page a catalog was opened on.
pub(super) fn section_of(page: Page) -> Sec {
    page_section(page).unwrap_or(DRUGS)
}

/// The details dock: its title line, the room over and under its blocks,
/// the least its body is shown at, and the least the table keeps.
const DOCK_HEAD: f32 = 36.0;
const DOCK_TOP: f32 = 4.0;
const DOCK_BOTTOM: f32 = 12.0;
const DOCK_MIN: f32 = 60.0;
const TABLE_MIN: f32 = 140.0;

/// The catalog folded into a strip across the bottom of a narrow item
/// page ([`strip_side`] lies along the side of a wide one).
fn strip_across(ui: &mut egui::Ui, rect: Rect, id: impl std::hash::Hash, label: &str, tip: &str) -> egui::Response {
    let ws = theme::ws(ui);
    let resp = ui.interact(rect, egui::Id::new(id), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(rect);
    p.rect(rect, CornerRadius::same(6), if resp.hovered() { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
    let galley = p.layout_no_wrap(label.to_owned(), widgets::bold(12.5), ws.text);
    let x = rect.left() + 12.0;
    icons::paint(&p, Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), egui::vec2(16.0, 16.0)), icons::STOREFRONT, 15.0, ws.accent);
    p.galley(egui::pos2(x + 24.0, rect.center().y - galley.size().y / 2.0), galley.clone(), ws.text);
    icons::paint(&p, Rect::from_min_size(egui::pos2(x + 30.0 + galley.size().x, rect.center().y - 7.0), egui::vec2(14.0, 14.0)), icons::CARET_DOUBLE_UP, 12.0, ws.muted);
    resp
}

/// The catalog folded into a strip down the side of a wide item page:
/// its icon, « (or » on the left) to slide it out, its name written down it.
fn strip_side(ui: &mut egui::Ui, rect: Rect, on_left: bool, id: impl std::hash::Hash, label: &str, tip: &str) -> egui::Response {
    let ws = theme::ws(ui);
    let strip = crate::workspace::controls::STRIP;
    let resp = ui.interact(rect, egui::Id::new(id), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(rect);
    p.rect(rect, CornerRadius::same(6), if resp.hovered() { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
    let top = Rect::from_min_size(rect.min + egui::vec2(0.0, 6.0), egui::vec2(rect.width(), strip));
    icons::paint(&p, top, icons::STOREFRONT, 15.0, ws.accent);
    icons::paint(&p, top.translate(egui::vec2(0.0, strip - 6.0)), if on_left { icons::CARET_DOUBLE_RIGHT } else { icons::CARET_DOUBLE_LEFT }, 12.0, ws.muted);
    let galley = p.layout_no_wrap(label.to_owned(), widgets::bold(12.5), ws.text);
    let pos = egui::pos2(rect.center().x + galley.size().y / 2.0, rect.top() + 2.0 * strip + 6.0);
    p.add(egui::epaint::TextShape::new(pos, galley, ws.text).with_angle(std::f32::consts::FRAC_PI_2));
    resp
}

impl CharacterView {
    /// The loadout switcher: a pill per loadout (the active one filled),
    /// a click applies it; "+" names a new one from what is equipped now.
    /// A pill's right-click menu renames it (in the pill: Enter takes it,
    /// Esc leaves it) or deletes it (asked first).
    fn ws_loadout_pills(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status) {
        use chummer_core::items::loadout;
        let ws = theme::ws(ui);
        let edit_id = egui::Id::new("ws_loadout_edit");
        let ask_id = egui::Id::new("ws_loadout_remove");
        let list = loadout::list(&self.doc);
        let active = loadout::active(&self.doc);
        let mut editing: Option<(String, String)> = ui.ctx().data(|d| d.get_temp(edit_id));
        let mut cmd: Option<Command> = None;
        ui.spacing_mut().item_spacing.x = 4.0;
        // A text box in place of a pill (or of the "+"): Enter takes it.
        let field = |ui: &mut egui::Ui, text: &mut String, hint: &str| -> (bool, bool) {
            let id = egui::Id::new("ws_loadout_field");
            let r = widgets::text_field_with_id(ui, id, text, hint, 130.0);
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            (r.lost_focus() && enter, esc || (r.lost_focus() && !enter))
        };
        for l in &list {
            if let Some((g, text)) = editing.as_mut().filter(|(g, _)| *g == l.guid) {
                let (take, leave) = field(ui, text, &lang.tr("Name"));
                if take && !text.trim().is_empty() {
                    cmd = Some(Command::RenameLoadout { loadout: g.clone(), name: text.trim().to_owned() });
                }
                if take || leave {
                    editing = None;
                }
                continue;
            }
            let on = active.as_deref() == Some(l.guid.as_str());
            let r = widgets::choice_box(ui, on, &l.name).on_hover_text(if on { lang.tr("The loadout you carry; equipping changes it") } else { lang.tr("Switch to this loadout: what it leaves out stays at home") });
            if r.clicked() && !on {
                cmd = Some(Command::ApplyLoadout { loadout: l.guid.clone() });
            }
            r.context_menu(|ui| {
                if ui.button(lang.tr("Rename")).clicked() {
                    editing = Some((l.guid.clone(), l.name.clone()));
                    ui.close();
                }
                if ui.button(lang.tr("Delete…")).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(ask_id, (l.guid.clone(), l.name.clone())));
                    ui.close();
                }
            });
        }
        if let Some((_, text)) = editing.as_mut().filter(|(g, _)| g.is_empty()) {
            let (take, leave) = field(ui, text, &lang.tr("Loadout name"));
            if take && !text.trim().is_empty() {
                cmd = Some(Command::SaveLoadout { name: text.trim().to_owned() });
            }
            if take || leave {
                editing = None;
            }
        } else {
            let tip = if list.is_empty() { lang.tr("Save what is equipped now as a loadout (Street, Infiltration, Heavy)") } else { lang.tr("Save what is equipped now as another loadout") };
            let r = if list.is_empty() { widgets::button(ui, Some(icons::BACKPACK), &lang.tr("Loadout"), Look::Ghost, 24.0) } else { widgets::icon_button(ui, icons::PLUS, 22.0) };
            if r.on_hover_text(tip).clicked() {
                editing = Some((String::new(), String::new()));
            }
        }
        ui.ctx().data_mut(|d| match &editing {
            Some(e) => d.insert_temp(edit_id, e.clone()),
            None => {
                d.remove::<(String, String)>(edit_id);
            }
        });
        // Delete, asked first.
        if let Some((g, name)) = ui.ctx().data(|d| d.get_temp::<(String, String)>(ask_id)) {
            let mut choice = None;
            super::dialog::modal(ui.ctx(), "ws_loadout_remove", 380.0, |ui| {
                super::dialog::heading(ui, &lang.tr_fmt("Delete the loadout {0}?", &[&name]));
                super::dialog::note(ui, lang.tr("The items keep what is equipped now."));
                super::dialog::buttons(ui, |ui| {
                    if widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), Look::Danger, 26.0).clicked() {
                        choice = Some(true);
                    }
                    if super::dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                        choice = Some(false);
                    }
                });
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    choice = Some(false);
                }
            });
            if let Some(yes) = choice {
                ui.ctx().data_mut(|d| d.remove::<(String, String)>(ask_id));
                if yes {
                    cmd = Some(Command::RemoveLoadout { loadout: g });
                }
            }
        }
        let _ = ws;
        if let Some(c) = cmd {
            self.doc.run(c, status);
        }
    }
}
