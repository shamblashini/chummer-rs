//! The Workspace inspector's Item panel: the selected item (rating,
//! quantity, equipped, wireless, custom name, location, cost and the
//! other values, the play panels, notes, contents with their "Add …"
//! commands, Sell or Delete), or, while the inline catalog has a record
//! selected, that record (`ws_catalog`).
//!
//! Every change is a `Command` (`chummer_core::items::edit`).

use std::sync::Arc;

use chummer_core::command::Command;
use chummer_core::data::DataStore;
use chummer_core::engine::Engine;
use chummer_core::format;
use chummer_core::items::{self, edit};
use chummer_core::lang::Language;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use eframe::egui::{self, RichText};

use super::CharacterView;
use crate::doc::Doc;
use crate::item_editor::EditorResult;
use crate::pdf_ui::{self, Status};
use crate::theme;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// What the Workspace item panel keeps between frames, for the item
/// `guid`; it starts over when another item is shown.
pub struct WsItemEditor {
    guid: String,
    /// `SellItem.SellPercent`, in percent.
    sell_percent: f64,
    /// Delete was clicked once; the second click confirms.
    confirm_remove: bool,
    /// Ammunition, matrix and damage tracking (`play_ui`).
    play: crate::play_ui::PlayPanel,
    /// Inline: the book link (the table shows no Source column).
    book: bool,
    /// Inline: the values its table folded away (column, value).
    folded: Vec<(String, String)>,
    /// Inline: what its table row shows or edits itself ("rating",
    /// "qty", "equipped", "wireless"); the details leave those out.
    row_controls: Vec<&'static str>,
}

impl Default for WsItemEditor {
    fn default() -> Self {
        WsItemEditor { guid: String::new(), sell_percent: 50.0, confirm_remove: false, play: Default::default(), book: false, folded: Vec::new(), row_controls: Vec::new() }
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

    /// The Item panel's contents. Returns true if the character changed.
    pub(crate) fn ws_inspector(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        self.ws_item_details(ui, engine, lang, pdfs, status, false)
    }

    /// The selected item's details: the side panel's (`inline` false) or
    /// under its row in the inventory. Returns true if the character
    /// changed.
    pub(crate) fn ws_item_details(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, inline: bool) -> bool {
        let Some(guid) = self.item_editor.as_ref().map(|(g, _)| g.clone()) else { return false };
        let store = self.store.clone();
        let mut ed = std::mem::take(&mut self.ws_gear.editor);
        if ed.guid != guid {
            ed = WsItemEditor { guid: guid.clone(), ..Default::default() };
        }
        ed.book = self.ws_gear.book_in_details;
        ed.folded = self.ws_gear.folded_stats.clone();
        ed.row_controls = if inline { self.ws_gear.row_controls.clone() } else { Vec::new() };
        // A lifestyle: its editor (type, months, roommates, points,
        // qualities) first, here rather than in a card over the page; its
        // values are the editor's, not tiles.
        let mut life_changed = false;
        if edit::find(&self.doc, &guid).is_some_and(|e| edit::tag_of(e) == "lifestyle") {
            ed.folded.clear();
            let cx = crate::magic_ui::Ctx { store: &self.store, engine, sheet: &self.sheet, settings: self.settings.as_ref(), lang };
            life_changed = self.lifestyle_editor.ui_for(ui, &mut self.doc, &cx, status, &guid);
            widgets::rule(ui);
        }
        let mut res = ed.ui(ui, &mut self.doc, &store, engine, lang, pdfs, status, &guid, inline);
        res.changed |= life_changed;
        self.ws_gear.editor = ed;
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

impl WsItemEditor {
    /// The item's details: in the side panel (`inline` false: one column
    /// with its name on top), or under its row in the inventory (`inline`:
    /// in columns when there is room, without the name the row shows).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, engine: &Engine, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, guid: &str, inline: bool) -> EditorResult {
        let ws = theme::ws(ui);
        let mut res = EditorResult::default();
        let Some(e) = edit::find(ch, guid).cloned() else {
            res.removed = true;
            return res;
        };
        let tag = edit::tag_of(&e).to_owned();
        let label = items::kind(&tag).map_or_else(|| tag.clone(), |k| lang.tr(k.label));
        let included = edit::is_included(ch, guid);
        ui.spacing_mut().item_spacing.y = 6.0;
        if !inline {
        // Header: name, kind and category, the parent, the source.
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(e.get("name")).font(widgets::bold(14.0)).color(ws.text)).wrap());
            if let Some(r) = SourceRef::of(&e) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(r) = crate::knowledge_ui::book_button(ui, pdfs, lang, &r, &crate::knowledge_ui::Find::item(&e), 22.0) {
                        pdf_ui::open(pdfs, &r, status);
                    }
                });
            }
        });
        }
        let _ = &ws;
        self.facts(ui, ch, lang, pdfs, status, guid, &e, &label, &tag, included, inline, &mut res);
        // What its table row cannot show at this width (a vehicle's
        // stats, a weapon's DV and AP), as the catalog's tiles.
        if inline && !self.folded.is_empty() {
            super::ws_catalog::stat_tiles(ui, &self.folded);
        }
        if inline && ui.available_width() >= 640.0 {
            // Columns: what can be changed, the values, then the table
            // panels and notes.
            let w = ui.available_width();
            // No first column when there is nothing to choose.
            // (Not what its row edits itself.)
            let row = |k: &str| self.row_controls.contains(&k);
            let choosing = (edit::rating_range(ch, store, guid).is_some() && !row("rating"))
                || (matches!(e.name.as_str(), "gear" | "drug") && !edit::single_install(&e.get("category")) && !row("qty"))
                || (edit::can_equip(&e) && !row("equipped"))
                || (e.child("wirelesson").is_some() && !row("wireless"))
                || edit::custom_name_field(&tag).is_some()
                || items::place::has_place(ch, guid);
            let (c1, c2) = (if choosing { 300.0_f32 } else { 0.0 }, 210.0_f32);
            let c3 = (w - c1 - c2 - 48.0).max(180.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                if choosing {
                    ui.allocate_ui_with_layout(egui::vec2(c1, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(c1);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        self.choices(ui, ch, store, lang, guid, &e, &tag, included, &mut res);
                    });
                }
                ui.allocate_ui_with_layout(egui::vec2(c2, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(c2);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    self.values(ui, ch, store, engine, lang, guid, &e, &tag);
                });
                ui.allocate_ui_with_layout(egui::vec2(c3, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(c3);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    self.play_notes(ui, ch, store, lang, guid, &e, &mut res);
                });
            });
        } else {
            self.choices(ui, ch, store, lang, guid, &e, &tag, included, &mut res);
            widgets::rule(ui);
            self.values(ui, ch, store, engine, lang, guid, &e, &tag);
            self.play_notes(ui, ch, store, lang, guid, &e, &mut res);
        }
        if inline {
            // What it takes. (Sell and Remove are the row's: its ⋯ menu.)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                self.contents(ui, ch, store, lang, guid, &mut res, true);
            });
            all_data(ui, &e, lang);
        } else {
            self.contents(ui, ch, store, lang, guid, &mut res, false);
            all_data(ui, &e, lang);
            widgets::rule(ui);
            self.remove(ui, ch, store, lang, guid, &tag, included, &mut res);
        }
        res
    }

    /// Kind, category and grade; the item it is in; included with it; and,
    /// inline, its book.
    #[allow(clippy::too_many_arguments)]
    fn facts(&mut self, ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, guid: &str, e: &chummer_core::xml::Element, label: &str, tag: &str, included: bool, inline: bool, res: &mut EditorResult) {
        let ws = theme::ws(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            widgets::tag(ui, label, ws.muted, ws.divider);
            // In the reader's language, as the tables show it.
            // Only when it says more than the kind ("Armor · Armor").
            let cat = e.get("category");
            let same = |a: &str, b: &str| {
                let n = |s: &str| s.trim().to_lowercase().trim_end_matches('s').to_owned();
                n(a) == n(b)
            };
            if !cat.is_empty() && !same(&cat, &e.name) && !same(&cat, label) {
                let shown = items::kind(tag).map_or_else(|| cat.clone(), |k| lang.data_name(k.file, "", &cat));
                if !same(&shown, label) {
                    widgets::tag(ui, &shown, ws.muted, ws.divider);
                }
            }
            if tag.ends_with("ware") && !e.get("grade").is_empty() {
                widgets::tag(ui, &e.get("grade"), ws.accent, ws.primary);
            }
            if inline {
                if let Some(p) = edit::parent(ch, guid) {
                    let pg = p.get("guid");
                    if widgets::button(ui, Some(icons::ARROW_BEND_LEFT_UP), &lang.tr_fmt("in {0}", &[&p.get("name")]), Look::Ghost, 22.0).on_hover_text(lang.tr("Show the item this is in")).clicked() {
                        res.select = Some(pg);
                    }
                }
                if included {
                    ui.label(RichText::new(lang.tr("Included with its parent item.")).size(11.5).color(ws.muted));
                }
                // The book, when the table has no room for its Source column.
                if self.book {
                    if let Some(r) = SourceRef::of(e) {
                        if let Some(r) = crate::knowledge_ui::book_button(ui, pdfs, lang, &r, &crate::knowledge_ui::Find::item(e), 22.0) {
                            pdf_ui::open(pdfs, &r, status);
                        }
                    }
                }
            }
        });
        if !inline {
            if let Some(p) = edit::parent(ch, guid) {
                let pg = p.get("guid");
                if widgets::button(ui, Some(icons::ARROW_BEND_LEFT_UP), &lang.tr_fmt("in {0}", &[&p.get("name")]), Look::Ghost, 22.0).on_hover_text(lang.tr("Show the item this is in")).clicked() {
                    res.select = Some(pg);
                }
            }
            if included {
                ui.label(RichText::new(lang.tr("Included with its parent item.")).size(11.5).color(ws.muted));
            }
        }
    }

    /// Rating, quantity, equipped, wireless, custom name, location.
    #[allow(clippy::too_many_arguments)]
    fn choices(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, guid: &str, e: &chummer_core::xml::Element, tag: &str, included: bool, res: &mut EditorResult) {
        let ws = theme::ws(ui);
        let career = ch.created;
        let tag = tag.to_owned();
        let e = e.clone();
        let rating_tip = |up: bool| lang.tr(if up { "Raise Rating" } else { "Lower Rating" });
        egui::Grid::new(("ws_item_edit", guid)).num_columns(2).spacing([12.0, 6.0]).min_row_height(24.0).show(ui, |ui| {
            let caption = |ui: &mut egui::Ui, t: &str| {
                ui.label(RichText::new(t).size(12.0).color(ws.muted));
            };
            // Rating and quantity are bought in career mode, not edited
            // (CharacterCareer has no rating/quantity spinners).
            let row = |k: &str| self.row_controls.contains(&k);
            if let Some((min, max)) = edit::rating_range(ch, store, guid).filter(|_| !row("rating")) {
                caption(ui, &e.child_text("ratinglabel").map(|l| if lang.has(&l) { lang.s(&l) } else { l }).filter(|l| !l.starts_with("String_") && !l.starts_with("Label_")).unwrap_or_else(|| lang.tr("Rating")));
                let mut r = e.get_i32("rating").unwrap_or(min);
                // Fixed (career, or part of its parent): the value as text.
                if career || included {
                    ui.label(RichText::new(r.to_string()).font(widgets::bold(13.0)).color(ws.text));
                } else if widgets::rating_stepper(ui, &mut r, min, max, &rating_tip(false), &rating_tip(true)).changed() {
                    res.changed |= ch.run(Command::SetItemRating { guid: guid.to_owned(), rating: r }, &mut res.status).is_some();
                }
                ui.end_row();
            }
            if matches!(e.name.as_str(), "gear" | "drug") && !edit::single_install(&e.get("category")) && !row("qty") {
                caption(ui, &lang.tr("Quantity"));
                let mut q = e.get_f64("qty").unwrap_or(1.0);
                let step = e.get_f64("costfor").filter(|c| *c > 0.0).unwrap_or(1.0);
                // Whole units, except money (the command refuses the rest).
                let decimals = if e.get("category") == "Currency" { 2 } else { 0 };
                if career || included {
                    ui.label(RichText::new(chummer_core::improvement::fmt_num(q)).font(widgets::bold(13.0)).color(ws.text));
                } else if widgets::qty_stepper(ui, ("ws_item_qty", guid), &mut q, 1.0, 100_000.0, step, decimals, &lang.tr("Lower"), &lang.tr("Raise")).changed() {
                    let q = if decimals == 0 { q.round().max(1.0) } else { q };
                    res.changed |= ch.run(Command::SetItemQuantity { guid: guid.to_owned(), qty: q }, &mut res.status).is_some_and(|r| r.changed);
                }
                ui.end_row();
            }
            let equip = edit::can_equip(&e) && !row("equipped");
            let wireless = e.child("wirelesson").is_some() && !row("wireless");
            if equip || wireless {
                caption(ui, &lang.tr("State"));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if equip {
                        let mut on = e.get_bool("equipped").unwrap_or(true);
                        if widgets::check(ui, &mut on, &lang.tr("Equipped")).changed() {
                            res.changed |= ch.set(Command::SetItemEquipped { guid: guid.to_owned(), on });
                        }
                    }
                    if wireless {
                        let mut on = e.get_bool("wirelesson").unwrap_or(false);
                        if widgets::check(ui, &mut on, &lang.tr("Wireless")).changed() {
                            res.changed |= ch.set(Command::SetItemWireless { guid: guid.to_owned(), on });
                        }
                    }
                });
                ui.end_row();
            }
            // A vehicle: the pilot skill it is driven with; a guess from
            // its category until picked.
            if tag == "vehicle" {
                use chummer_core::play::rigging;
                caption(ui, &lang.tr("Pilot skill"));
                ui.vertical(|ui| {
                    let cur = rigging::skill_of(&e);
                    let guessed = !rigging::PILOT_SKILLS.iter().any(|s| s.eq_ignore_ascii_case(&e.get(rigging::SKILL_FIELD)));
                    let at = rigging::PILOT_SKILLS.iter().position(|s| *s == cur).unwrap_or(0);
                    let short = [lang.tr("Ground"), lang.tr("Air"), lang.tr("Water"), lang.tr("Walker"), lang.tr("Exotic")];
                    let full: Vec<String> = rigging::PILOT_SKILLS.iter().map(|s| lang.data_name("skills.xml", "", s)).collect();
                    let items: Vec<(&str, &str)> = short.iter().zip(&full).map(|(s, f)| (s.as_str(), f.as_str())).collect();
                    let mut pick = None;
                    if widgets::segmented_width(ui, &items, 24.0) <= ui.available_width() {
                        pick = widgets::segmented(ui, &items, at, 24.0);
                    } else {
                        crate::combo::Combo::from_id_salt(("ws_item_skill", guid)).selected_text(full[at].clone()).width(ui.available_width().min(200.0)).show_ui(ui, |ui| {
                            for (i, f) in full.iter().enumerate() {
                                if crate::combo::selectable_label(ui, i == at, f).clicked() {
                                    pick = Some(i);
                                }
                            }
                        });
                    }
                    if guessed {
                        ui.label(RichText::new(lang.tr("guessed from the category")).size(11.0).italics().color(ws.muted));
                    }
                    if let Some(i) = pick.filter(|i| *i != at || guessed) {
                        res.changed |= ch.set(Command::SetItemText { guid: guid.to_owned(), field: rigging::SKILL_FIELD.into(), value: rigging::PILOT_SKILLS[i].into() });
                    }
                });
                ui.end_row();
            }
            if let Some(field) = edit::custom_name_field(&tag) {
                caption(ui, &if tag == "lifestyle" { lang.tr("Name") } else { lang.tr("Custom name") });
                let mut v = e.get(field);
                // The caption says what it is; the hint is the name it has now.
                let hint = if tag == "lifestyle" { e.get("baselifestyle") } else { e.get("name") };
                if widgets::text_field(ui, &mut v, &hint, ui.available_width().min(220.0)).changed() {
                    res.changed |= ch.set(Command::SetItemText { guid: guid.to_owned(), field: field.to_owned(), value: v });
                }
                ui.end_row();
            }
            if items::place::has_place(ch, guid) {
                // One place list for the whole character: every list's
                // locations, the lifestyles (homes) and, for gear, the
                // vehicles it can be stowed in. Typing a new name makes it.
                caption(ui, &lang.tr("Location"));
                let places = items::place::places(ch, store, guid);
                let now = items::place::place_of(ch, guid);
                let none = lang.tr("Nowhere in particular");
                let (home, vehicle) = (lang.tr("home"), lang.tr("vehicle"));
                let mut opts = vec![widgets::PickOption { label: &none, icon: icons::MINUS, note: "" }];
                for p in &places {
                    opts.push(match p {
                        items::place::Place::Named { name, home: true } => widgets::PickOption { label: name, icon: icons::HOUSE, note: &home },
                        items::place::Place::Named { name, .. } => widgets::PickOption { label: name, icon: icons::MAP_PIN, note: "" },
                        items::place::Place::Vehicle { name, .. } => widgets::PickOption { label: name, icon: icons::CAR, note: &vehicle },
                    });
                }
                let current = now.as_ref().map_or_else(|| none.clone(), |p| p.label().to_owned());
                let picked = widgets::pick_or_create(ui, egui::Id::new(("ws_place", guid)), &current, &opts, &lang.tr("Create"), ui.available_width().min(240.0));
                let to = match picked {
                    Some(widgets::Picked::Option(0)) => Some(None),
                    Some(widgets::Picked::Option(i)) => places.get(i - 1).cloned().map(Some),
                    Some(widgets::Picked::Create(name)) => Some(Some(items::place::Place::Named { name, home: false })),
                    None => None,
                };
                if let Some(to) = to {
                    for cmd in items::place::place_commands(ch, guid, to.as_ref()) {
                        if ch.run(cmd, &mut res.status).is_none() {
                            break;
                        }
                        res.changed = true;
                    }
                }
                ui.end_row();
            }
        });

    }

    /// Cost, availability, essence, capacity and the like.
    #[allow(clippy::too_many_arguments)]
    fn values(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, engine: &Engine, lang: &Language, guid: &str, e: &chummer_core::xml::Element, tag: &str) {
        let ws = theme::ws(ui);
        let tag = tag.to_owned();
        let e = e.clone();
        let rules = engine.rules_for(ch);
        // With what it holds; at list price too when anything in it was
        // added for free.
        let paid = edit::total_cost(ch, store, guid);
        let holds = e.elements().any(|c| edit::is_item(c) || c.elements().any(edit::is_item));
        let free = edit::holds_free(&e);
        let label = if holds { lang.tr("Cost with contents") } else { lang.tr("Cost") };
        let paid_text = if edit::added_free(&e) && !holds { lang.tr_fmt("{0} (free)", &[&format::nuyen(paid)]) } else { format::nuyen(paid) };
        widgets::value_row(ui, &label, &paid_text, ws.text, "");
        if free {
            if let Some(list) = edit::at_list_prices(ch, store) {
                let worth = edit::total_cost(&list, store, guid);
                if (worth - paid).abs() > 0.5 {
                    widgets::value_row(ui, &lang.tr("List price"), &format::nuyen(worth), ws.text, "");
                }
            }
        }
        let avail = edit::availability(ch, store, guid);
        if !avail.is_empty() {
            widgets::value_row(ui, &lang.tr("Availability"), &avail, ws.text, "");
        }
        if let Some(ess) = edit::essence(ch, store, &rules, guid) {
            widgets::value_row(ui, &lang.tr("Essence"), &format::essence(ess, rules.essence_decimals), ws.accent, "");
        }
        // A vehicle's room as the settings count it: one total, or each
        // Rigger 5 category against its Body.
        if tag == "vehicle" {
            let slots = |ui: &mut egui::Ui, label: &str, used: i32, total: i32| {
                widgets::value_row(ui, label, &format!("{used} / {total}"), if used > total { ws.error } else { ws.text }, "");
            };
            match chummer_core::items::vehicle::room(&e, &ch.vehicle_rules()) {
                chummer_core::items::vehicle::Room::Slots { used, total } => slots(ui, &lang.tr("Mod slots"), used, total),
                chummer_core::items::vehicle::Room::Categories(cats) => {
                    for c in cats {
                        slots(ui, &lang.tr_fmt("{0} mod slots", &[&lang.tr(c.category)]), c.used, c.total);
                    }
                }
            }
        } else if let Some((used, total)) = edit::capacity(ch, guid) {
            let t = format!("{} / {}", chummer_core::improvement::fmt_num(used), chummer_core::improvement::fmt_num(total));
            widgets::value_row(ui, &lang.tr("Capacity"), &t, if used > total { ws.error } else { ws.text }, "");
        }
        // What it takes of its parent's capacity (as the catalog and the
        // inventory's Cap column say it).
        if let Some(p) = edit::parent(ch, guid).filter(|p| p.name != "vehicle") {
            let need = items::place::need_in(p, &e, &tag, e.get_i32("rating").unwrap_or(0));
            if need > 0.0 {
                widgets::value_row(ui, &lang.tr("Takes capacity"), &format!("[{}]", chummer_core::improvement::fmt_num(need)), ws.text, "");
            }
        }
        if tag.ends_with("ware") && !e.get("location").is_empty() {
            widgets::value_row(ui, &lang.tr("Side"), &e.get("location"), ws.text, "");
        }
        // (A lifestyle's months are in its editor, below.)
        // A weapon mount's size, flexibility, control and visibility.
        if tag == "weaponmount" {
            for o in e.child("weaponmountoptions").into_iter().flat_map(|x| x.children_named("weaponmountoption")) {
                let cat = o.get("category");
                widgets::value_row(ui, &lang.tr(&cat), &o.get("name"), ws.text, "");
            }
            if let Some(sl) = e.child_text("slots").filter(|v| !v.is_empty()) {
                widgets::value_row(ui, &lang.tr("Takes mod slots"), &sl, ws.text, "");
            }
        }
        // An accessory: the mount it takes and what it adds to the weapon.
        if tag == "accessory" {
            let mount: Vec<String> = [e.get("mount"), e.get("extramount")].into_iter().filter(|m| !m.is_empty() && m != "None").map(|m| lang.tr(&m)).collect();
            if !mount.is_empty() {
                widgets::value_row(ui, &lang.tr("Mount"), &mount.join(" + "), ws.text, "");
            }
            for (f, label) in [("rc", "Recoil comp."), ("accuracy", "Accuracy")] {
                let v = e.get(f);
                if v.trim().parse::<f64>().is_ok_and(|n| n != 0.0) {
                    let v = if v.starts_with(['+', '-']) { v } else { format!("+{v}") };
                    widgets::value_row(ui, &lang.tr(label), &v, ws.text, "");
                }
            }
        }
        // A vehicle mod: the slots it takes of its vehicle, at its rating.
        if tag == "mod" && !e.get("slots").trim().is_empty() {
            let n = items::armor::rating_value(&e.get("slots"), e.get_i32("rating").unwrap_or(0));
            widgets::value_row(ui, &lang.tr("Takes mod slots"), &chummer_core::improvement::fmt_num(n), ws.text, "");
        }

    }

    /// The table panels (ammunition, matrix, damage) and the notes.
    #[allow(clippy::too_many_arguments)]
    fn play_notes(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, guid: &str, e: &chummer_core::xml::Element, res: &mut EditorResult) {
        let ws = theme::ws(ui);
        // A weapon: its mounts and what sits on each.
        if e.name == "weapon" {
            mounts(ui, e, guid, lang, res);
        }
        // A vehicle with drone racks: what rides in each.
        if e.name == "vehicle" {
            racks(ui, ch, guid, lang, res);
        }
        // At the table: ammunition, matrix, vehicle damage.
        // In a horizontal scroll area: its tables would widen the inspector.
        let play = &mut self.play;
        let status = &mut res.status;
        res.changed |= egui::ScrollArea::horizontal().id_salt(("ws_item_play", guid)).show(ui, |ui| play.ui(ui, ch, store, lang, guid, status)).inner;
        res.buy_ammo = play.buy_ammo.take();

        // Notes.
        ui.add_space(2.0);
        ui.label(widgets::overline(&lang.tr("Notes"), &ws));
        let mut notes = e.get("notes");
        if super::dialog::notes_area(ui, ("item_notes", guid), &mut notes, 3, &lang.tr("Anything to remember about it")).changed() {
            res.changed |= ch.set(Command::SetItemText { guid: guid.to_owned(), field: "notes".into(), value: notes });
        }

    }

    /// Nested items and the "Add …" commands.
    #[allow(clippy::too_many_arguments)]
    fn contents(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, guid: &str, res: &mut EditorResult, inline: bool) {
        let ws = theme::ws(ui);
        let kids = edit::children(ch, guid);
        // What it takes: each opens the catalog on that kind, adding into
        // it (as selecting it in the inventory does).
        let kinds = items::place::accepts(ch, store, guid);
        if kids.is_empty() && kinds.is_empty() {
            return;
        }
        if inline {
            // In the details dock: its head line has the "+ …" buttons.
            return;
        }
        ui.add_space(2.0);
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

/// The rest of what the item holds, folded: its own values (not the
/// bookkeeping, nor the items inside it, which have rows of their own).
fn all_data(ui: &mut egui::Ui, e: &chummer_core::xml::Element, lang: &Language) {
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
        return;
    }
    let ws = theme::ws(ui);
    egui::CollapsingHeader::new(RichText::new(lang.tr("All data")).size(11.5).color(ws.muted)).id_salt(("ws_item_all_data", e.get("guid"))).show(ui, |ui| {
        crate::browser::record_fields(ui, &shown, 1);
    });
}

/// A weapon's accessory mounts (`weapon::mount_map`): each mount it has,
/// what sits there (a lock on what came with it), the free ones dashed,
/// and what is inside it. A click on a taken mount selects what is on
/// it; free mounts are where "+ Accessory…" can go.
fn mounts(ui: &mut egui::Ui, e: &chummer_core::xml::Element, guid: &str, lang: &Language, res: &mut EditorResult) {
    use chummer_core::items::weapon;
    let ws = theme::ws(ui);
    let map = weapon::mount_map(e);
    let inside = weapon::internal(e);
    if map.is_empty() && inside.is_empty() {
        return;
    }
    let mut tiles: Vec<widgets::MountTile> = Vec::new();
    // The book's order (Top, Under, Barrel, Stock, Side), rails after.
    let rank = |m: &str| weapon::MOUNT_ORDER.iter().position(|o| *o == m).unwrap_or(weapon::MOUNT_ORDER.len());
    let mut map = map;
    map.sort_by_key(|s| (s.added, rank(&s.mount)));
    for s in &map {
        tiles.push(widgets::MountTile {
            mount: lang.tr(&s.mount),
            by: s.by.as_ref().map(|u| (u.guid.clone(), u.name.clone())),
            integral: s.by.as_ref().is_some_and(|u| u.integral),
            added: s.added,
        });
    }
    for u in &inside {
        tiles.push(widgets::MountTile { mount: lang.tr("Internal"), by: Some((u.guid.clone(), u.name.clone())), integral: u.integral, added: false });
    }
    ui.label(widgets::overline(&lang.tr("Mounts"), &ws));
    let picked = widgets::mount_map(ui, ("ws_mounts", guid), &tiles, &lang.tr("free"), &lang.tr("Came with the weapon: it stays on this mount"), &lang.tr("A mount an accessory adds"));
    if let Some(g) = picked {
        res.select = Some(g);
    }
    ui.add_space(4.0);
}

/// A vehicle's drone racks (`items::dock`): a socket each, its size and
/// kind, the drone in it (faded when out). A drone row dragged onto a
/// socket it fits rides there; a click on a drone selects it.
fn racks(ui: &mut egui::Ui, ch: &mut Doc, guid: &str, lang: &Language, res: &mut EditorResult) {
    use chummer_core::items::dock;
    let ws = theme::ws(ui);
    let list = dock::racks(ch, guid);
    if list.is_empty() {
        return;
    }
    let sockets: Vec<widgets::RackSocket> = list
        .iter()
        .map(|r| widgets::RackSocket { guid: r.guid.clone(), size: lang.tr(dock::SIZES[r.size]), landing: r.landing, drone: r.drone.clone(), out: r.out })
        .collect();
    // (How many are racked is the vehicle's row's tag, R19.)
    ui.label(widgets::overline(&lang.tr("Drone racks"), &ws));
    let picked = {
        let doc: &chummer_core::character::Character = ch;
        widgets::rack_strip(
            ui,
            ("ws_racks", guid),
            &sockets,
            |rack, drone| dock::check(doc, drone, rack).is_ok(),
            &lang.tr("empty"),
            &lang.tr("landing"),
            &lang.tr("Landing rack: takes its drone back by itself"),
            &lang.tr("Standard rack: its drone is put back by hand"),
        )
    };
    match picked {
        Some(widgets::RackOut::Select(g)) => res.select = Some(g),
        Some(widgets::RackOut::Drop(rack, drone)) => res.changed |= ch.set(Command::DockDrone { drone, dock: Some(rack) }),
        None => {}
    }
    ui.add_space(4.0);
}
