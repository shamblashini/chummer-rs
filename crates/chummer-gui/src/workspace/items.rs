//! The Workspace's item pages: Cyberware & Bioware, the Street Gear
//! sub-tabs (Gear, Clothing & Armor, Weapons, Drugs, Lifestyles) and
//! Vehicles & Drones ("D · Purchase & inventory").
//!
//! Each page is a toolbar, the page's summary (essence; the lifestyle
//! editor) and the inventory: the section's items in the item table
//! (`ws_inventory`, `workspace::table`) in a fixed-height panel that
//! scrolls itself. "Add …" opens the inline catalog (`ws_catalog`) next to
//! the inventory, side by side, or above it with a drag handle when the
//! page is narrow; the inventory stays in view, and what is added shows
//! there at once, marked, with an inline Undo and the "Added since you
//! opened this page" tray. A click on an item opens it in the inspector
//! (`ws_inspector`) and, while the catalog is open, makes it the catalog's
//! target when it can hold what the catalog sells.
//!
//! A child module of `view` (declared there with `#[path]`) so it can
//! use the view's state; changes go through the same commands as the
//! Classic tab pages.

use std::collections::HashSet;
use std::sync::Arc;

use chummer_core::engine::Engine;
use chummer_core::format;
use chummer_core::items::{edit, place};
use chummer_core::lang::Language;
use chummer_core::sections::{self, Section as Sec};
use chummer_core::sources::SourcebookLibrary;
use eframe::egui::{self, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind};

use super::ws_inventory::{self, DRUGS};
use super::{kind_noun, CharacterView, Tab, STREET_GEAR};
use crate::pdf_ui::Status;
use crate::theme;
use crate::workspace::icons;
use crate::workspace::table::{self, EmptyCard, Footer, Row};
use crate::workspace::widgets::{self, Look};

/// The page is laid out side by side from this width (else stacked).
pub const SIDE_BY_SIDE: f32 = 820.0;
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
    /// The kind last chosen for adding into an item, by the item's kind
    /// ("vehicle" → "weaponmount"), for this session.
    pub(super) into_kinds: std::collections::HashMap<String, &'static str>,
    /// The inventory shows no Source column (too narrow): the details
    /// carry the book link.
    pub(super) book_in_details: bool,
    /// The selected item's values in columns the inventory folded away:
    /// (column name, value), shown as tiles in the details.
    pub(super) folded_stats: Vec<(String, String)>,
}

/// A visit of an item page: from showing it until another page shows.
pub struct Visit {
    pub page: Page,
    /// Items bought here, oldest first.
    pub adds: Vec<Added>,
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
        "lifestyles" => &["lifestyle"],
        _ => &[],
    }
}

/// The section of an item page, `None` for Drugs (no tree section).
fn page_section(page: Page) -> Option<Sec> {
    match page.0 {
        Tab::Cyberware => Some(sections::CYBERWARE),
        Tab::Vehicles => Some(sections::VEHICLES),
        Tab::StreetGear => STREET_GEAR.get(page.1).and_then(|(_, s)| *s),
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
            self.ws_gear.visit = Some(Visit { page, adds: Vec::new() });
        }
        let open = self.ws_gear.catalog.as_ref().is_some_and(|c| c.page == page);
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 10.0;
        let wide = ui.available_width().min(ui.clip_rect().width()) >= SIDE_BY_SIDE;
        self.ws_items_toolbar(ui, page, &sec, open, wide, lang);
        if !open {
            match sec.container {
                "cyberwares" => self.ws_essence_card(ui, lang),
                "lifestyles" if !self.doc.items("lifestyles", "lifestyle").is_empty() => changed |= self.ws_lifestyle_card(ui, engine, lang, pdfs, status),
                _ => {}
            }
        }
        // Within the page (a wide card above may have widened the Ui).
        let rect = ui.available_rect_before_wrap();
        let clip = ui.clip_rect();
        let rect = Rect::from_min_max(rect.min, egui::pos2(rect.right().min(clip.right()), rect.bottom().min(clip.bottom()).max(rect.top() + 200.0)));
        let open = self.ws_gear.catalog.as_ref().is_some_and(|c| c.page == page);
        // Side by side, the catalog slides in from a strip and folds back
        // into it.
        let kinds = page_kinds(sec.container);
        let side_by_side = rect.width() >= SIDE_BY_SIDE && !kinds.is_empty() && sec.container != "drugs";
        let anim = crate::workspace::controls::animate(ui.ctx(), ("ws_catalog_open", page.0 as u8, page.1), open, 0.22);
        if side_by_side && (!open || anim < 1.0) {
            let full = (rect.width() * 0.47).clamp(380.0, 540.0);
            let w = crate::workspace::controls::STRIP + (full - crate::workspace::controls::STRIP) * anim;
            let left = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
            let right = Rect::from_min_max(egui::pos2(left.right() + 12.0, rect.top()), rect.max);
            if open {
                // Sliding in: the catalog at its full width, shown as far
                // as it has come.
                let fold = self.ws_inspector_folded(ui.ctx().content_rect().width());
                let saved = ui.clip_rect();
                ui.set_clip_rect(saved.intersect(left));
                let at = Rect::from_min_size(egui::pos2(left.right() - full, rect.top()), egui::vec2(full, rect.height()));
                changed |= self.ws_catalog_panel(ui, at, false, fold, engine, lang, pdfs, status);
                ui.set_clip_rect(saved);
            } else if crate::workspace::controls::strip(ui, left, ("ws_catalog_strip", page.0 as u8, page.1), icons::STOREFRONT, &lang.tr("Catalog"), &lang.tr("Open the catalog")).clicked() {
                self.ws_open_catalog_here(page, kinds[0]);
            }
            changed |= self.ws_inventory_panel(ui, right, page, &sec, false, engine, lang, pdfs, status);
        } else if open {
            // Tab switches between the catalog and the inventory.
            let keys_free = !ui.ctx().wants_keyboard_input() || ui.ctx().memory(|m| m.has_focus(egui::Id::new("ws_catalog_search")));
            if keys_free && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                self.ws_gear.focus_catalog = !self.ws_gear.focus_catalog;
                ui.memory_mut(|m| m.surrender_focus(egui::Id::new("ws_catalog_search")));
            }
            let fold = self.ws_inspector_folded(ui.ctx().content_rect().width());
            if rect.width() >= SIDE_BY_SIDE {
                let cat_w = (rect.width() * 0.47).clamp(380.0, 540.0);
                let left = Rect::from_min_size(rect.min, egui::vec2(cat_w, rect.height()));
                let right = Rect::from_min_max(egui::pos2(left.right() + 12.0, rect.top()), rect.max);
                changed |= self.ws_catalog_panel(ui, left, false, fold, engine, lang, pdfs, status);
                changed |= self.ws_inventory_panel(ui, right, page, &sec, false, engine, lang, pdfs, status);
            } else {
                // Stacked: the catalog above, the inventory below a handle.
                let id = egui::Id::new(("ws_items_split", page.0 as u8, page.1));
                let mut inv_h: f32 = ui.ctx().data_mut(|d| d.get_persisted(id)).unwrap_or(318.0);
                inv_h = inv_h.clamp(120.0, (rect.height() - 180.0).max(120.0));
                // A record picked: the inventory gives up room for its card
                // (back to the dragged height when nothing is picked).
                let wants = self.ws_catalog_wants_height();
                if wants > 0.0 {
                    inv_h = inv_h.min((rect.height() - HANDLE_H - wants).max(120.0));
                }
                let top = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.bottom() - inv_h - HANDLE_H));
                let handle = Rect::from_min_max(egui::pos2(rect.left(), top.bottom()), egui::pos2(rect.right(), top.bottom() + HANDLE_H));
                let bottom = Rect::from_min_max(egui::pos2(rect.left(), handle.bottom()), rect.max);
                changed |= self.ws_catalog_panel(ui, top, true, fold, engine, lang, pdfs, status);
                let r = ui.interact(handle, id.with("handle"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(lang.tr("Resize catalog and inventory"));
                let ws = theme::ws(ui);
                let bar = Rect::from_center_size(handle.center(), egui::vec2(36.0, 4.0));
                ui.painter().rect_filled(bar, CornerRadius::same(2), if r.hovered() || r.dragged() { ws.muted } else { ws.control });
                if r.dragged() {
                    inv_h -= r.drag_delta().y;
                    ui.ctx().data_mut(|d| d.insert_persisted(id, inv_h.clamp(120.0, (rect.height() - 180.0).max(120.0))));
                }
                changed |= self.ws_inventory_panel(ui, bottom, page, &sec, true, engine, lang, pdfs, status);
            }
        } else {
            changed |= self.ws_inventory_panel(ui, rect, page, &sec, false, engine, lang, pdfs, status);
        }
        ui.allocate_rect(rect, Sense::hover());
        Some(changed)
    }

    /// The page's toolbar: a line about the page, the layout switch while
    /// the catalog is open, and the "Add …" buttons.
    fn ws_items_toolbar(&mut self, ui: &mut egui::Ui, page: Page, sec: &Sec, open: bool, wide: bool, lang: &Language) {
        let ws = theme::ws(ui);
        let mut buy = None;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(self.ws_page_note(sec, lang)).size(12.0).color(ws.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if sec.container == "drugs" {
                    if widgets::button(ui, Some(icons::FLASK), &lang.tr("Build custom drug…"), Look::Primary, 26.0).clicked() {
                        self.drug_builder.open = true;
                    }
                    return;
                }
                // The catalog beside (or above) the inventory, or not: the
                // catalog's own kind switch picks what to add.
                let kinds = page_kinds(sec.container);
                if let Some(first) = kinds.first() {
                    let shop = if wide { lang.tr("Side by side") } else { lang.tr("Stacked") };
                    let tip = lang.tr("With the catalog to add from, or the inventory alone");
                    match widgets::segmented(ui, &[(&shop, &tip), (&lang.tr("Inventory only"), &tip)], usize::from(!open), 26.0) {
                        Some(0) if !open => buy = Some(*first),
                        Some(1) if open => close = true,
                        _ => {}
                    }
                }
            });
        });
        if let Some(tag) = buy {
            self.ws_open_catalog_here(page, tag);
        }
        if close {
            self.ws_gear.catalog = None;
        }
    }

    /// The money there is to spend, in the toolbar ("Nuyen left 2,290¥").
    /// The table counts the items; the essence card shows the essence.
    fn ws_page_note(&self, sec: &Sec, lang: &Language) -> String {
        match sec.container {
            "cyberwares" => String::new(),
            _ => match &self.budget {
                Some(b) => format!("{} {}", lang.tr("Nuyen left"), format::nuyen(b.nuyen_left())),
                None => format!("{} {}", lang.tr("Nuyen available"), format::nuyen(self.doc.nuyen)),
            },
        }
    }

    /// Cyberware & Bioware: the essence left and what the ware takes
    /// (initiative and armor are in the stats bar above).
    fn ws_essence_card(&self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let s = &self.sheet;
        let d = self.rules.essence_decimals;
        widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                widgets::budget_chip(ui, &lang.tr("Essence"), &format::essence(s.essence, d), Some((s.essence / 6.0) as f32), widgets::Tone::Normal);
                widgets::budget_chip(ui, &lang.tr("Cyberware"), &format::essence(s.cyberware_essence, d), None, widgets::Tone::Normal);
                widgets::budget_chip(ui, &lang.tr("Bioware"), &format::essence(s.bioware_essence, d), None, widgets::Tone::Normal);
            });
        });
    }

    /// Lifestyles: the lifestyle editor in a card of its own height
    /// (scrolls when long, so the table keeps room).
    fn ws_lifestyle_card(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        let max_h = (ui.available_height() * 0.45).max(160.0);
        let cx = crate::magic_ui::Ctx { store: &self.store, engine, sheet: &self.sheet, settings: self.settings.as_ref(), lang, pdfs };
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("ws_lifestyle_editor").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                changed |= self.lifestyle_editor.ui(ui, &mut self.doc, &cx, status);
            });
        });
        changed
    }

    /// The inventory panel in `rect`: its head (title, count, what was
    /// bought here, expand/collapse, columns), the table and the "Added
    /// since you opened this page" tray. `compact`: the stacked layout
    /// (the tray folds into the head).
    #[allow(clippy::too_many_arguments)]
    fn ws_inventory_panel(&mut self, ui: &mut egui::Ui, rect: Rect, page: Page, sec: &Sec, compact: bool, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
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
        let mut undo_one: Option<String> = None;
        let mut fold_all: Option<bool> = None;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut child;
        ui.painter().rect(rect, CornerRadius::same(6), ws.raised, Stroke::new(1.0_f32, ws.divider), StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        ui.set_clip_rect(inner.intersect(ui.clip_rect()));
        let tray_lines = if compact || !catalog_open { 0 } else { added.len().min(3) };
        let tray_h = if tray_lines > 0 { 40.0 + tray_lines as f32 * 24.0 } else { 0.0 };
        // Head.
        let head = Rect::from_min_size(inner.min, egui::vec2(inner.width(), HEAD_H));
        ui.painter().rect_filled(Rect::from_min_size(egui::pos2(head.left(), head.bottom() - 1.0), egui::vec2(head.width(), 1.0)), CornerRadius::ZERO, ws.divider);
        let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(egui::vec2(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        hu.spacing_mut().item_spacing.x = 8.0;
        let (glyph, title) = match sec.container {
            "cyberwares" => (icons::USER_FOCUS, lang.tr("Installed")),
            "gears" => (icons::PACKAGE, lang.tr("Your gear")),
            "drugs" => (icons::PILL, lang.tr("Your drugs")),
            _ => (super::ws_inventory::kind_icon(sec.item), lang.tr(sec.label)),
        };
        hu.label(icons::icon(glyph, 15.0, ws.accent));
        hu.label(widgets::title(&title, &ws));
        widgets::count_pill(&mut hu, &table::item_count(&rows).to_string(), ws.selection, ws.accent);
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
            if compact && !added.is_empty() {
                let online = self.doc.is_online();
                let r = ui.add_enabled_ui(!online, |ui| widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Undo all"), Look::Ghost, 24.0)).inner;
                if r.on_hover_text(lang.tr("Take back everything bought on this page")).on_disabled_hover_text(lang.tr(crate::doc::ONLINE_UNDO)).clicked() {
                    undo_all = true;
                }
                ui.label(RichText::new(lang.tr_fmt("{0} added on this page", &[&added.len()])).size(11.5).color(ws.stun));
                ui.label(icons::icon(icons::CLOCK_COUNTER_CLOCKWISE, 13.0, ws.stun));
            }
        });
        // The details dock under the table (R16: nothing moves when the
        // selection changes): a block of its own height, resized by its
        // handle, folded to its head line by its chevron; it shows the
        // selected item, or says to select one.
        let dock_id = egui::Id::new("ws_items_dock");
        let folded: bool = ui.ctx().data_mut(|d| d.get_persisted(dock_id.with("folded"))).unwrap_or(false);
        let room = inner.height() - HEAD_H - tray_h - DOCK_HEAD - DOCK_HANDLE;
        let mut dock_h: f32 = ui.ctx().data_mut(|d| d.get_persisted(dock_id.with("h"))).unwrap_or(260.0);
        dock_h = dock_h.clamp(DOCK_MIN, (room - TABLE_MIN).max(DOCK_MIN));
        // Too little room for both: the dock keeps its head line only.
        let body_h = if folded || room - dock_h < TABLE_MIN { 0.0 } else { dock_h };
        let dock_total = DOCK_HANDLE + DOCK_HEAD + body_h;
        // Table.
        let table_rect = Rect::from_min_max(egui::pos2(inner.left(), head.bottom()), egui::pos2(inner.right(), inner.bottom() - tray_h - dock_total));
        let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(table_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let essence_left = (sec.container == "cyberwares").then(|| format::essence(self.sheet.essence, self.rules.essence_decimals));
        let footer = Footer {
            left: match &essence_left {
                Some(_) => format!("{} · {}", ws_inventory::count_line(lang, &rows), lang.tr("Essence left")),
                None => ws_inventory::count_line(lang, &rows),
            },
            accent: essence_left.unwrap_or_default(),
            cells: Vec::new(),
            tail: lang.tr("purchase value"),
        };
        let kinds = page_kinds(sec.container);
        let empty = EmptyCard {
            title: lang.tr_fmt("No {0} yet", &[&kind_noun(lang, sec.label)]),
            sub: if kinds.is_empty() { lang.tr("Build one from its components.") } else { lang.tr("Buy from the catalog; it opens next to this list.") },
            button: if kinds.is_empty() { lang.tr("Build custom drug…") } else { lang.tr("Buy…") },
        };
        let focused = !catalog_open || !self.ws_gear.focus_catalog;
        // The selected item's details, in a row under it (the side panel
        // is not needed on these pages).
        let selected = self.item_editor.as_ref().map(|(g, _)| g.clone()).filter(|g| place::root_container(&self.doc, g) == Some(sec.container));
        let shown_rows: &[Row] = &rows[..];
        self.ws_gear.book_in_details = !table::shows_column(ui.ctx(), id, "source");
        // The selected item's values its table folded away (too narrow):
        // in the details, as tiles with the table's names and values (not
        // cost, availability, essence and capacity: the details list them).
        self.ws_gear.folded_stats = match (selected.as_ref(), table::shown_columns(ui.ctx(), id)) {
            (Some(g), Some(shown)) => {
                fn find<'a>(rows: &'a [Row], key: &str) -> Option<&'a Row> {
                    rows.iter().find_map(|r| if r.key == key { Some(r) } else { find(&r.children, key) })
                }
                find(shown_rows, g)
                    .map(|r| {
                        cols.iter()
                            .enumerate()
                            .skip(1)
                            .filter(|(_, c)| c.icon.is_none() && !matches!(c.key, "actions" | "source" | "avail" | "cost" | "ess" | "cap") && !shown.iter().any(|k| k == c.key))
                            .filter_map(|(i, c)| r.value.cells.get(i - 1).filter(|x| !x.text.trim().is_empty() && x.text != "—").map(|x| (c.label.clone(), x.text.clone())))
                            .collect()
                    })
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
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
            let states = table::States { selected: sel.as_deref(), target: target.as_deref(), added: Some(&added), just_added: just.as_ref().map(|(g, t, c)| (g.as_str(), t.clone(), *c)), scroll_to: scroll.as_deref(), scroll_align: None, drops: drops.as_ref().map(|(_, d)| d) };
            let t = table::Table::new(ws_inventory::table_salt(page), &cols).height(table_rect.height()).footer(footer).focused(focused).draggable().row_menu().select_only().books(pdfs);
            let t = t.empty(empty);
            events = t.show(&mut tu, shown_rows, &states, lang, |_, _| {});
            drop(states);
            self.ws_gear.drops = drops;
        }
        // The dock.
        {
            let top = table_rect.bottom();
            let handle = Rect::from_min_max(egui::pos2(inner.left(), top), egui::pos2(inner.right(), top + DOCK_HANDLE));
            let dhead = Rect::from_min_max(egui::pos2(inner.left(), handle.bottom()), egui::pos2(inner.right(), handle.bottom() + DOCK_HEAD));
            let body = Rect::from_min_max(egui::pos2(inner.left(), dhead.bottom()), egui::pos2(inner.right(), dhead.bottom() + body_h));
            // One divider between the table and the dock; the grab bar
            // sits on it (R35: parts of a card are split by a line, not a
            // band).
            let line = handle.center().y.round();
            ui.painter().rect_filled(Rect::from_min_max(egui::pos2(handle.left(), line), egui::pos2(handle.right(), line + 1.0)), CornerRadius::ZERO, ws.divider);
            if body_h > 0.0 {
                let r = ui.interact(handle, dock_id.with("handle"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(lang.tr("Resize the list and the details"));
                let bar = Rect::from_center_size(handle.center(), egui::vec2(36.0, 3.0));
                ui.painter().rect_filled(bar, CornerRadius::same(2), if r.hovered() || r.dragged() { ws.muted } else { ws.control });
                if r.dragged() {
                    let h = (dock_h - r.drag_delta().y).clamp(DOCK_MIN, (room - TABLE_MIN).max(DOCK_MIN));
                    ui.ctx().data_mut(|d| d.insert_persisted(dock_id.with("h"), h));
                }
            }
            // Head: the chevron (fold), what it shows.
            let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(dhead.shrink2(egui::vec2(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            hu.spacing_mut().item_spacing.x = 6.0;
            let glyph = if folded { icons::CARET_RIGHT } else { icons::CARET_DOWN };
            let tip = if folded { lang.tr("Show the details") } else { lang.tr("Fold the details away") };
            if widgets::icon_button(&mut hu, glyph, 20.0).on_hover_text(tip).clicked() {
                ui.ctx().data_mut(|d| d.insert_persisted(dock_id.with("folded"), !folded));
            }
            match selected.as_deref().and_then(|g| edit::find(&self.doc, g)) {
                Some(e) => {
                    let name = super::display_name(sec, e, lang);
                    let guid = e.get("guid");
                    // What it takes, on the right: each opens the catalog
                    // adding into it (always in view, however tall the
                    // details).
                    let kinds = place::accepts(&self.doc, &self.store, &guid);
                    let mut add: Option<&'static str> = None;
                    hu.label(icons::icon(ws_inventory::kind_icon(edit::tag_of(e)), 13.0, ws.accent));
                    hu.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for k in kinds.iter().rev() {
                            if widgets::button(ui, Some(icons::PLUS), &format!("{}…", lang.tr(k.label)), Look::Secondary, 22.0).on_hover_text(lang.tr_fmt("Buy into {0}", &[&name])).clicked() {
                                add = Some(k.tag);
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(12.5)).color(ws.text)).truncate());
                        });
                    });
                    if let Some(t) = add {
                        self.ws_add_into(page, &guid, Some(t));
                    }
                }
                None => {
                    hu.label(RichText::new(lang.tr("Details")).font(widgets::bold(12.5)).color(ws.muted));
                }
            }
            if body_h > 0.0 {
                let mut du = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
                du.set_clip_rect(body.intersect(ui.clip_rect()));
                if selected.is_some() {
                    egui::ScrollArea::vertical().id_salt(("ws_items_dock_scroll", page.0 as u8, page.1)).max_height(body_h).auto_shrink([false, false]).show(&mut du, |ui| {
                        ui.add_space(4.0);
                        let mut iu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min + egui::vec2(10.0, 0.0), egui::vec2(body.width() - 20.0, f32::INFINITY))).layout(egui::Layout::top_down(egui::Align::Min)));
                        // Labels at their length (the table's cells truncate).
                        iu.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        details_changed |= self.ws_item_details(&mut iu, engine, lang, pdfs, status, true);
                        let used = iu.min_rect().height();
                        ui.allocate_space(egui::vec2(body.width() - 20.0, used + 10.0));
                    });
                } else {
                    du.add_space(10.0);
                    du.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new(lang.tr("Select an item to see its details here.")).size(12.0).color(ws.muted));
                    });
                }
            }
        }
        // Esc drops the selection (when no text box has the keys).
        if selected.is_some() && focused && !popup_was_open && !ui.ctx().wants_keyboard_input() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close_details = true;
        }
        // Esc with nothing selected: stop buying into a location.
        if selected.is_none() && focused && !popup_was_open && !ui.ctx().wants_keyboard_input() && self.ws_gear.catalog.as_ref().is_some_and(|c| c.location.is_some()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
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
        // Tray.
        if tray_lines > 0 {
            let tray = Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - tray_h), inner.max);
            ui.painter().rect_filled(Rect::from_min_size(tray.min, egui::vec2(tray.width(), 1.0)), CornerRadius::ZERO, ws.divider);
            let mut tr = ui.new_child(egui::UiBuilder::new().max_rect(tray.shrink2(egui::vec2(10.0, 8.0))).layout(egui::Layout::top_down(egui::Align::Min)));
            tr.spacing_mut().item_spacing.y = 2.0;
            let (a, b) = self.ws_tray(&mut tr, sec, &added, lang);
            undo_all |= a;
            undo_one = undo_one.or(b);
        }
        // Events.
        if let Some(close) = fold_all {
            table::set_closed(ui.ctx(), id, if close { table::parent_keys(&rows) } else { HashSet::new() });
        }
        let mut changed = false;
        let out = self.ws_inventory_events(events, page, sec, lang, pdfs, status);
        changed |= out.changed | details_changed;
        if let Some(g) = undo_one {
            changed |= self.ws_undo_added(sec, &g, status);
        }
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

    /// "Added since you opened this page": a line per item, newest first,
    /// with its essence and cost and an Undo each. Returns (Undo all,
    /// Undo one).
    fn ws_tray(&self, ui: &mut egui::Ui, sec: &Sec, added: &HashSet<String>, lang: &Language) -> (bool, Option<String>) {
        let ws = theme::ws(ui);
        let mut all = false;
        let mut one = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(icons::icon(icons::CLOCK_COUNTER_CLOCKWISE, 13.0, ws.stun));
            ui.label(RichText::new(lang.tr("Added since you opened this page")).font(widgets::bold(12.0)).color(ws.text));
            widgets::count_pill(ui, &added.len().to_string(), ws.ground, ws.stun);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if added.len() == 2 { lang.tr("Undo both") } else { lang.tr("Undo all") };
                let online = self.doc.is_online();
                let r = ui.add_enabled_ui(!online, |ui| widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &label, Look::Ghost, 22.0)).inner;
                if r.on_disabled_hover_text(lang.tr(crate::doc::ONLINE_UNDO)).clicked() {
                    all = true;
                }
            });
        });
        let Some(v) = &self.ws_gear.visit else { return (all, one) };
        let last = self.ws_last_added().map(str::to_owned);
        for a in v.adds.iter().rev().filter(|a| added.contains(&a.guid)).take(3) {
            let Some(el) = edit::find(&self.doc, &a.guid) else { continue };
            let mut name = super::display_name(sec, el, lang);
            if let Some(r) = el.get_i32("rating").filter(|r| *r > 0) {
                name = format!("{name} {r}");
            }
            let g = el.get("grade");
            if !g.is_empty() && g != "Standard" && g != "None" {
                name = format!("{name} · {g}");
            }
            if let Some(p) = edit::parent(&self.doc, &a.guid) {
                name = format!("{name} → {}", p.get("name"));
            }
            let ess = edit::essence(&self.doc, &self.store, &self.rules, &a.guid).filter(|e| *e > 0.0);
            let cost = edit::total_cost(&self.doc, &self.store, &a.guid);
            let latest = last.as_deref() == Some(a.guid.as_str());
            ui.horizontal(|ui| {
                ui.set_min_height(22.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(icons::icon(icons::PLUS, 12.0, ws.stun));
                let w = (ui.available_width() - 70.0 - 70.0 - 50.0 - 24.0 - 32.0).max(60.0);
                let cell = |ui: &mut egui::Ui, w: f32, right: bool, text: RichText| {
                    let layout = if right { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
                    ui.allocate_ui_with_layout(egui::vec2(w, 20.0), layout, |ui| {
                        ui.set_width(w);
                        ui.add(egui::Label::new(text).truncate());
                    });
                };
                cell(ui, w, false, RichText::new(name).size(12.5).color(ws.text));
                cell(ui, 70.0, true, widgets::mono(ess.map_or(String::new(), |e| format!("−{} {}", format::essence(e, self.rules.essence_decimals), lang.tr("Ess"))), 11.5, ws.muted));
                cell(ui, 70.0, true, widgets::mono(format::nuyen(cost), 11.5, ws.text));
                cell(ui, 50.0, false, RichText::new(if latest { lang.tr("just now") } else { String::new() }).size(11.0).color(ws.muted));
                let tip = if self.doc.is_online() {
                    lang.tr(crate::doc::ONLINE_UNDO)
                } else if self.ws_added_is_latest(&a.guid) {
                    lang.tr("Undo this purchase (Ctrl+Z)")
                } else {
                    lang.tr("Remove it (other changes came after it, so this is not an undo)")
                };
                let r = ui.add_enabled_ui(!self.doc.is_online(), |ui| widgets::icon_button(ui, icons::ARROW_COUNTER_CLOCKWISE, 22.0)).inner;
                let r = r.on_hover_text(&tip).on_disabled_hover_text(&tip);
                if r.clicked() {
                    one = Some(a.guid.clone());
                }
            });
        }
        (all, one)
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

/// The details dock: its head line, its handle, its least height and
/// the least the table keeps above it.
const DOCK_HEAD: f32 = 30.0;
const DOCK_HANDLE: f32 = 6.0;
const DOCK_MIN: f32 = 120.0;
const TABLE_MIN: f32 = 140.0;
