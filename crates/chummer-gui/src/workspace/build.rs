//! The Workspace's own character pages (Main.dc.html, A-career.dc.html):
//! Attributes & Qualities with the derived values, and the item tables
//! the other pages use (the guide's hint line is `view::guide_ui`).
//! Skills are in `skills.rs`, magic and the other build pages in
//! `magic.rs`, the story and record pages in `story.rs`, the career
//! ledger and the palette's advances in `career.rs`, and the inspector
//! for a selected attribute or skill in `stats.rs`.
//!
//! Descendants of `view` (through `character.rs`), so they use the
//! view's state; every change goes through the same commands and helpers
//! as the Classic tabs (`Doc::set`, `CareerAction`, the catalog).

use std::collections::HashMap;
use std::sync::Arc;

use chummer_core::attributes;
use chummer_core::chargen::issues::{Area, Severity};
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::sections::Section as Sec;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use chummer_core::tree::Entry;
use chummer_core::{calc, format};
use eframe::egui::{self, RichText};

use crate::pdf_ui::Status;
use crate::theme;
use crate::view::issues_ui::message;
use crate::view::{CareerAction, CharacterView, Tab};
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

#[path = "career.rs"]
pub(crate) mod career_ws;
#[path = "magic.rs"]
mod magic;
#[path = "skills.rs"]
pub(crate) mod skills;
#[path = "stats.rs"]
mod stats;
#[path = "story.rs"]
mod story;

/// What the inspector shows besides an item: an attribute or a skill
/// picked on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    /// An attribute by abbreviation ("AGI").
    Attribute(String),
    /// An active or knowledge skill by guid.
    Skill(String),
    /// A skill group by name.
    Group(String),
}

/// The Workspace pages' state in a character view.
#[derive(Default)]
pub struct State {
    pub sel: Option<Selected>,
    /// The ledger's filter: 0 all, 1 karma, 2 nuyen.
    pub ledger: usize,
    /// The ledger's manual entry row is open.
    pub adding: bool,
}

/// An attribute's long name in the UI language.
pub(crate) fn attr_long(lang: &Language, name: &str) -> String {
    let key = format!("String_Attribute{name}Long");
    if lang.has(&key) {
        lang.s(&key)
    } else {
        lang.tr(attributes::long_name(name))
    }
}

/// "14 karma": a karma cost in a button (spelled out: "14 k" read as
/// 14,000).
pub(crate) fn k(cost: i32) -> String {
    format!("{cost} karma")
}

/// A vertical scroll area for a page, by tab.
fn page<R>(ui: &mut egui::Ui, tab: Tab, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    crate::workspace::page_scroll(ui, ("ws_page", tab as u8), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        add(ui)
    })
}

impl CharacterView {
    /// The selected attribute or skill, for the inspector.
    pub fn ws_selected(&self) -> Option<&Selected> {
        self.ws_build.sel.as_ref()
    }

    pub fn ws_clear_selected(&mut self) {
        self.ws_build.sel = None;
    }

    /// Select an attribute or skill (the item pane closes: the inspector
    /// shows one thing).
    pub(crate) fn ws_select(&mut self, s: Selected) {
        self.item_editor = None;
        self.ws_build.sel = Some(s);
    }

    /// Open an item in the inspector (and drop the attribute or skill).
    pub(crate) fn ws_open_item(&mut self, guid: String) {
        self.ws_build.sel = None;
        self.item_editor = Some((guid, crate::item_editor::ItemEditor));
    }

    /// A tab's page: the Workspace's own for the build, story and record
    /// pages, the Classic one for gear (which gets its own screens).
    /// Returns true if the character changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ws_tab_page(&mut self, ui: &mut egui::Ui, tab: Tab, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, roll: &mut Option<u32>) -> bool {
        match tab {
            Tab::Common => page(ui, tab, |ui| self.ws_common(ui, engine, lang, pdfs, status)),
            Tab::Skills => page(ui, tab, |ui| self.ws_skills(ui, engine, lang, pdfs, status, roll)),
            Tab::Limits => page(ui, tab, |ui| self.ws_limits(ui, lang)),
            Tab::MartialArts | Tab::Magician | Tab::Adept | Tab::Technomancer | Tab::AdvancedPrograms | Tab::Critter | Tab::Initiation => page(ui, tab, |ui| self.ws_magic(ui, tab, engine, lang, pdfs, status)),
            Tab::CharacterInfo => page(ui, tab, |ui| self.ws_info(ui, engine, lang)),
            Tab::Notes => page(ui, tab, |ui| self.ws_notes(ui, lang)),
            Tab::Calendar => page(ui, tab, |ui| self.ws_calendar(ui, lang)),
            Tab::Improvements => page(ui, tab, |ui| self.ws_improvements(ui, lang)),
            Tab::Relationships => self.ws_relationships(ui, lang, status),
            Tab::Karma => page(ui, tab, |ui| ui.push_id("ws_karma_page", |ui| self.ws_karma_page(ui, engine, lang)).inner),
            // Drawn by `ws_items_page` before this is reached.
            Tab::Cyberware | Tab::StreetGear | Tab::Vehicles => false,
        }
    }

    // ----- Attributes & Qualities -----

    fn ws_common(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let mut changed = false;
        let ws = theme::ws(ui);
        changed |= self.ws_identity(ui, lang);
        if !self.doc.created && self.doc.field("buildmethod") == "LifeModule" {
            widgets::card_frame(&ws).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::heading(ui, &lang.tr("Life Modules"), "", 13.0, |_| {});
                changed |= self.life_module_picker(ui, engine, lang, status);
            });
        }
        changed |= self.ws_priorities(ui, engine, lang, status);
        // The attribute table with the radar: beside it when there is room,
        // else above it; a fixed size either way (nothing moves, R34).
        // (What is in view: the page's scroll area may be wider.)
        let room = ui.available_width().min(ui.clip_rect().right() - ui.cursor().left());
        // The table needs about 700 (its columns' least).
        let wide = room - 700.0 >= 220.0;
        if wide {
            // The radar in a square of its own at the right; the table in
            // the rest (it may not push the radar out of view).
            let size = (room - 700.0).clamp(220.0, 290.0);
            let top = ui.cursor().min;
            let square = egui::Rect::from_min_size(egui::pos2(top.x + room - size - 12.0, top.y + 26.0), egui::vec2(size, size));
            let w = room - size - 28.0;
            let table = ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(w);
                self.ws_attribute_table(ui, engine, lang)
            });
            changed |= table.inner;
            let mut ru = ui.new_child(egui::UiBuilder::new().max_rect(square).layout(egui::Layout::top_down(egui::Align::Min)));
            changed |= self.ws_attribute_radar(&mut ru, engine, lang, size);
            // Below whichever ends lower.
            let below = square.bottom() - ui.cursor().top();
            if below > 0.0 {
                ui.add_space(below);
            }
        } else {
            ui.vertical_centered(|ui| changed |= self.ws_attribute_radar(ui, engine, lang, 260.0));
            changed |= self.ws_attribute_table(ui, engine, lang);
        }
        ui.add_space(4.0);
        self.ws_derived(ui, lang);
        ui.add_space(4.0);
        let count = self.doc.items("qualities", "quality").len();
        let mut add = false;
        widgets::heading(ui, &lang.tr("Qualities"), &count.to_string(), 13.0, |ui| {
            add = widgets::button(ui, Some(icons::PLUS), &lang.tr("Add Quality…"), Look::Secondary, 24.0).clicked();
        });
        if add {
            // The catalog, as a drawer beside the page.
            self.ws_open_catalog((Tab::Common, 0), "quality");
        }
        changed |= self.ws_item_table(ui, &chummer_core::sections::QUALITIES, lang, pdfs, status);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(icons::icon(icons::INFO, 13.0, ws.muted));
            let hint = if self.doc.created {
                lang.tr("Career mode: Raise spends karma and records it in the Karma & Nuyen log, where it can be undone.")
            } else {
                lang.tr("Creation mode: base uses attribute points (priority builds). Changing levels does not deduct karma automatically; the Karma cost column shows what they are worth.")
            };
            ui.label(RichText::new(hint).size(11.5).color(ws.muted));
        });
        changed
    }

    /// Alias, metatype and build; in creation the karma spent on nuyen.
    fn ws_identity(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        // A form of label and value pairs, two to a row when they fit; the
        // labels of a column at one x, with the settings file above.
        let left_w = widgets::FORM_LABEL + widgets::FORM_GAP + 220.0;
        let two = ui.available_width() >= left_w + 16.0 + 300.0;
        let pair = |ui: &mut egui::Ui, a: &mut dyn FnMut(&mut egui::Ui), b: &mut dyn FnMut(&mut egui::Ui)| {
            if two {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    widgets::cell(ui, left_w, 26.0, |ui| a(ui));
                    b(ui);
                });
            } else {
                ui.horizontal(|ui| a(ui));
                ui.horizontal(|ui| b(ui));
            }
        };
        let mut alias = self.doc.field("alias");
        let mut alias_set = false;
        let mut change = false;
        let created = self.doc.created;
        pair(
            ui,
            &mut |ui| {
                widgets::form_label(ui, &lang.tr("Alias"));
                alias_set |= widgets::text_field(ui, &mut alias, "", ui.available_width().min(220.0)).changed();
            },
            // (Career or creation and the build method: the sidebar's head.)
            &mut |ui| {
                widgets::form_label(ui, &lang.tr("Metatype"));
                ui.label(RichText::new(self.doc.field("metatype")).font(widgets::bold(13.0)).color(ws.accent));
                let variant = self.doc.field("metavariant");
                if !variant.is_empty() {
                    widgets::tag(ui, &variant, ws.text, ws.divider);
                }
                // (Priority builds have the button with the priorities.)
                let priority = chummer_core::character::uses_priority_tables(&self.doc.field("buildmethod"));
                if !created && !priority {
                    change |= widgets::button(ui, Some(icons::USER_SWITCH), &crate::metatype_ui::change_label(lang, &self.doc.field("buildmethod")), Look::Ghost, 24.0).clicked();
                }
            },
        );
        if alias_set {
            changed |= self.doc.set(Command::SetField { key: "alias".into(), value: alias });
        }
        if change {
            self.open_change_metatype(None, None);
        }
        if created {
            return changed;
        }
        let nuyen = self.budget.as_ref().map(|b| b.nuyen.0);
        let was = self.doc.doc.get_i32("nuyenbp").unwrap_or(0);
        let mut bp = was;
        let mut kit = None;
        pair(
            ui,
            &mut |ui| {
                let Some(nuyen) = nuyen else { return };
                widgets::form_label(ui, &lang.tr("Karma for nuyen"));
                let max = self.settings.as_ref().map_or(10, |s| s.nuyen_max_karma()) + chummer_core::expr::standard_round(self.doc.improvements.val("NuyenMaxBP", None));
                widgets::stepper(ui, "nuyenbp", &mut bp, 0, max, &lang.tr("Lower"), &lang.tr("Raise"));
                ui.label(RichText::new(format!("{} = {}", lang.tr("karma"), format::nuyen(nuyen))).size(12.0).color(ws.muted)).on_hover_text(lang.tr_fmt("{0} per karma", &[&format::nuyen(f64::from(self.settings.as_ref().map_or(2000, |s| s.int("nuyenperbpwftm", 2000))))]));
            },
            // PACKS kits (Run Faster): at creation, a ready-made set of
            // choices to add, or this character kept as one.
            &mut |ui| {
                widgets::form_label(ui, &lang.tr("PACKS kit"));
                let r = widgets::button(ui, Some(icons::PACKAGE), &lang.tr("Add or make…"), Look::Secondary, 24.0).on_hover_text(lang.tr("Add a ready-made kit of choices, or keep this character as one"));
                egui::Popup::menu(&r).show(|ui| {
                    if ui.button(format!("{}  {}", icons::PLUS, lang.tr("Add a kit…"))).clicked() {
                        kit = Some(crate::gm_ui::PacksMode::Add);
                    }
                    if ui.button(format!("{}  {}", icons::FLOPPY_DISK, lang.tr("Make a kit of this character…"))).clicked() {
                        kit = Some(crate::gm_ui::PacksMode::Create);
                    }
                });
            },
        );
        if bp != was {
            changed |= self.doc.set(Command::SetField { key: "nuyenbp".into(), value: bp.to_string() });
        }
        if let Some(mode) = kit {
            self.open_packs(mode);
        }
        changed
    }

    /// Priority builds in creation: the priorities as the grid
    /// (`metatype_ui::priority_grid`), where a click gives a category a
    /// letter (the one that had it takes the old one); the metatype,
    /// talent and talent skills stay. If that choice is refused (the
    /// metatype or talent is not offered at its new letter), the Change
    /// dialog opens with it and the reason. Sum-to-Ten keeps the letters
    /// as a draft until they add up.
    fn ws_priorities(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language, status: &mut Status) -> bool {
        if self.budget.is_none() || !chummer_core::character::uses_priority_tables(&self.doc.field("buildmethod")) {
            return false;
        }
        let mut choice = chummer_core::chargen::rebuild::Choice::of(&self.doc);
        let Some(p) = choice.priorities else { return false };
        let Some(settings) = self.settings.clone() else { return false };
        // (In career there is no budget: the priorities are history.)
        if self.doc.created {
            return false;
        }
        let editable = true;
        let draft_id = egui::Id::new(("ws_priority_draft", self.ws_id));
        let draft: Option<[char; 5]> = ui.ctx().data(|d| d.get_temp(draft_id));
        let note = if draft.is_some() || ui.available_width() < 640.0 { String::new() } else { lang.tr("click a cell to give that row its letter") };
        let mut open_dialog = false;
        widgets::heading(ui, &lang.tr("Priorities"), &note, 13.0, |ui| {
            if editable {
                open_dialog = widgets::button(ui, Some(icons::PENCIL_SIMPLE), &crate::metatype_ui::change_label(lang, &self.doc.field("buildmethod")), Look::Ghost, 24.0).clicked();
            }
        });
        let mut letters = draft.unwrap_or(p.0);
        let mut changed = false;
        // A Sum-to-Ten draft: says so, and the way back.
        if draft.is_some() {
            let back = ui.horizontal_wrapped(|ui| {
                widgets::flush(ui);
                ui.label(RichText::new(lang.tr("Not applied until the values add up.")).size(12.0).color(theme::ws(ui).warning));
                let label = lang.tr("Back to the character's priorities");
                widgets::wrap_for(ui, widgets::button_width(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &label, 24.0));
                widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &label, Look::Ghost, 24.0).clicked()
            });
            if back.inner {
                ui.ctx().data_mut(|d| d.remove_temp::<[char; 5]>(draft_id));
                return false;
            }
        }
        if crate::metatype_ui::priority_grid(ui, ("build", self.ws_id), &mut letters, engine, &settings, lang, editable) {
            choice.priorities = Some(chummer_core::chargen::Priorities(letters));
            // Sum-to-Ten: only a sum that adds up is a choice to apply;
            // until then the letters are a draft.
            let valid = choice.priorities.is_some_and(|p| p.validate(&settings).is_ok());
            ui.ctx().data_mut(|d| if valid || letters == p.0 {
                    d.remove_temp::<[char; 5]>(draft_id);
                } else {
                    d.insert_temp(draft_id, letters);
                });
            if valid && letters != p.0 {
                match self.doc.apply(Command::ChangeMetatype { choice: choice.clone() }) {
                    Ok(r) => {
                        if r.changed {
                            *status = Some((r.description, false));
                        }
                        changed = r.changed;
                    }
                    Err(e) => self.open_change_metatype(Some(choice), Some(e.reason)),
                }
            }
        }
        if open_dialog {
            self.open_change_metatype(None, None);
        }
        changed
    }

    /// Open "Change Priority Selection" / "Change Metatype", starting
    /// from `start` (default: the character's current choice).
    pub(crate) fn open_change_metatype(&mut self, start: Option<chummer_core::chargen::rebuild::Choice>, error: Option<String>) {
        if self.doc.created {
            return;
        }
        let start = start.unwrap_or_else(|| chummer_core::chargen::rebuild::Choice::of(&self.doc));
        self.change_metatype = Some(crate::metatype_ui::ChangeDialog::new(&start, error));
    }

    /// The Change dialog while open; OK sends `ChangeMetatype` (a refusal
    /// keeps the dialog open with the reason). Returns true if the
    /// character changed.
    pub(crate) fn change_metatype_dialog(&mut self, ctx: &egui::Context, engine: &Engine, lang: &Language, status: &mut Status) -> bool {
        let Some(d) = self.change_metatype.as_mut() else { return false };
        let Some(settings) = self.settings.clone() else {
            self.change_metatype = None;
            return false;
        };
        let bm = self.doc.field("buildmethod");
        match d.show(ctx, engine, &settings, &bm, lang) {
            crate::metatype_ui::ChangeOutcome::None => false,
            crate::metatype_ui::ChangeOutcome::Cancel => {
                self.change_metatype = None;
                false
            }
            crate::metatype_ui::ChangeOutcome::Apply(choice) => match self.doc.apply(Command::ChangeMetatype { choice }) {
                Ok(r) => {
                    self.change_metatype = None;
                    if r.changed {
                        *status = Some((r.description, false));
                    }
                    r.changed
                }
                Err(e) => {
                    if let Some(d) = self.change_metatype.as_mut() {
                        d.error = Some(lang.tr(&e.reason));
                    }
                    false
                }
            },
        }
    }

    /// Improvements that change an attribute's value, as "+1 Wired
    /// Reflexes".
    pub(crate) fn attribute_sources(&self, name: &str) -> Vec<String> {
        let imps = &self.doc.improvements;
        imps.list
            .iter()
            .filter(|i| i.kind == "Attribute" && i.improved_name == name && imps.applies(i) && (i.aug != 0.0 || i.val != 0.0))
            .map(|i| {
                let v = if i.aug != 0.0 { i.aug } else { i.val };
                let from = chummer_core::items::edit::improvement_source(&self.doc, i);
                format!("{}{} {from}", if v > 0.0 { "+" } else { "" }, chummer_core::improvement::fmt_num(v))
            })
            .collect()
    }

    /// The attribute table: steppers for points and karma in creation,
    /// "+1 · cost" in career; a click selects the row for the inspector.
    fn ws_attribute_table(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        let career_mode = self.doc.created;
        let priority = chummer_core::character::uses_priority_tables(&self.doc.field("buildmethod"));
        let attrs = self.shown_attributes();
        let marks: Vec<(String, bool)> = self.issues.iter().filter(|i| matches!(i.area, Area::Attributes | Area::SpecialAttributes) && i.severity != Severity::Info).map(|i| (message(lang, i), i.is_error())).collect();
        let note = String::new();
        widgets::heading(ui, &lang.tr("Attributes"), &note, 13.0, |ui| {
            for (msg, err) in &marks {
                widgets::issue_mark(ui, *err, msg);
            }
        });
        let mut select = None;
        let (captions, spec): (Vec<String>, Vec<f32>) = if career_mode {
            (lang.tr_all(["Attribute", "Rating", "Total", "Range", "Source", "Advance"]).into_iter().collect(), vec![150.0, 48.0, 48.0, 130.0, 0.0, 110.0])
        } else if priority {
            (lang.tr_all(["Attribute", "Points", "Karma", "Total", "Range", "Source", "Karma +1"]).into_iter().collect(), vec![150.0, 84.0, 84.0, 48.0, 120.0, 0.0, 64.0])
        } else {
            (lang.tr_all(["Attribute", "Karma", "Total", "Range", "Source", "Karma +1"]).into_iter().collect(), vec![150.0, 84.0, 48.0, 120.0, 0.0, 64.0])
        };
        widgets::table_frame(&ws).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Narrow: the range goes (the total and its tooltip stay).
            let range = spec.len() - 3;
            let widths = widgets::table_columns_room(ui, &spec, 76.0, &[(0, 130.0), (range, 0.0)]);
            let caps: Vec<&str> = captions.iter().map(String::as_str).collect();
            widgets::table_header(ui, &caps, &widths);
            for name in attrs {
                let Some(v) = self.sheet.attr_values(name).cloned() else { continue };
                let Some((base, karma)) = self.doc.attribute(name).map(|a| (a.base, a.karma)) else { continue };
                let selected = self.ws_build.sel.as_ref() == Some(&Selected::Attribute(name.to_owned()));
                let long = attr_long(lang, name);
                let sources = self.attribute_sources(name).join(", ");
                let career_cost = if career_mode { self.career_costs(engine).attribute(&self.doc, name) } else { None };
                let karma_left = self.doc.karma;
                let mut w = widths.iter().copied();
                let mut next = || w.next().unwrap_or(40.0);
                let mut set = None;
                let mut raise = false;
                let row = widgets::table_row(ui, name, selected, 34.0, |ui| {
                    widgets::cell(ui, next(), 34.0, |ui| {
                        let r = ui.label(RichText::new(&long).size(13.0).color(ws.text));
                        if let Some(h) = crate::view::mystic_magic_hint(lang, name) {
                            r.on_hover_text(h);
                        }
                        ui.label(RichText::new(name).size(11.0).color(ws.muted));
                    });
                    if career_mode {
                        widgets::cell(ui, next(), 34.0, |ui| ui.label(widgets::mono(v.value.to_string(), 13.0, ws.text)));
                    } else {
                        if priority {
                            widgets::cell(ui, next(), 34.0, |ui| {
                                let mut b = base;
                                let max = crate::view::attribute_base_max(&v, base, karma);
                                if widgets::stepper(ui, ("base", name), &mut b, 0, max, &lang.tr_fmt("Lower {0}", &[&long]), &lang.tr_fmt("Raise {0}", &[&long])) {
                                    set = Some(Command::SetAttributeBase { attribute: name.to_owned(), value: b });
                                }
                            });
                        }
                        widgets::cell(ui, next(), 34.0, |ui| {
                            let mut kv = karma;
                            let max = crate::view::attribute_karma_max(&v, karma);
                            if widgets::stepper(ui, ("karma", name), &mut kv, 0, max, &lang.tr_fmt("Lower {0}", &[&long]), &lang.tr_fmt("Raise {0}", &[&long])) {
                                set = Some(Command::SetAttributeKarma { attribute: name.to_owned(), value: kv });
                            }
                        });
                    }
                    widgets::cell(ui, next(), 34.0, |ui| {
                        // Slowed by armor: the total in the warning colour, with
                        // a weight mark, and why on hover.
                        let color = if v.encumbrance < 0 { ws.warning } else if v.total != v.value { ws.accent } else { ws.text };
                        let r = ui.label(widgets::mono(v.total.to_string(), 13.5, color));
                        let mut tip = Vec::new();
                        if v.total != v.value {
                            tip.push(lang.tr_fmt("{0} natural, {1} augmented", &[&v.value, &v.total]));
                        }
                        if v.encumbrance < 0 {
                            let e = calc::armor_encumbrance(&self.doc, &self.rules, Some(&self.store));
                            tip.push(lang.tr_fmt("Armor encumbrance {0}: the armor accessories worn add up to {1}, over Strength {2} (−1 per 2 points over; SR5 p. 169)", &[&v.encumbrance, &e.load, &e.strength]));
                            ui.label(icons::icon(icons::BARBELL, 12.0, ws.warning)).on_hover_text(tip.join("\n"));
                        }
                        if !tip.is_empty() {
                            r.on_hover_text(tip.join("\n"));
                        }
                    });
                    widgets::cell(ui, next(), 34.0, |ui| {
                        widgets::pips(ui, v.value, v.total_max);
                        ui.label(RichText::new(format!("{}–{}", v.total_min, v.total_max)).size(11.0).color(ws.muted)).on_hover_text(lang.tr_fmt("Augmented maximum {0}", &[&v.total_aug_max]));
                    });
                    widgets::cell(ui, next(), 34.0, |ui| {
                        ui.add(egui::Label::new(RichText::new(&sources).size(12.0).color(ws.muted)).truncate());
                    });
                    widgets::cell(ui, next(), 34.0, |ui| {
                        if career_mode {
                            match career_cost {
                                Some(c) => {
                                    let tip = lang.tr_fmt("Raise {0} to {1} for {2} karma", &[&long, &(v.value + 1), &c]);
                                    raise = widgets::cost_cell(ui, 110.0, &format!("+1 ({})", k(c)), karma_left >= c, &tip, &lang.tr("Not enough karma")).clicked();
                                }
                                None => {
                                    ui.label(RichText::new(lang.tr("at maximum")).size(12.0).color(ws.muted));
                                }
                            }
                        } else {
                            let next_cost = calc::attribute_upgrade_cost(&v, &self.rules).map_or_else(|| "—".to_owned(), k);
                            ui.label(RichText::new(next_cost).size(12.0).color(ws.muted)).on_hover_text(lang.tr_fmt("Karma cost so far: {0}", &[&calc::attribute_karma_cost(&v, &self.rules)]));
                        }
                    });
                });
                if let Some(cmd) = set {
                    changed |= self.doc.set(cmd);
                }
                if raise {
                    self.action = Some(CareerAction::RaiseAttribute(name.to_owned()));
                }
                if row.clicked() {
                    select = Some(Selected::Attribute(name.to_owned()));
                }
            }
            ui.add_space(4.0);
        });
        if let Some(s) = select {
            self.ws_select(s);
        }
        ui.label(RichText::new(format!("{} {}", lang.tr("Karma spent on attributes:"), self.sheet.attribute_karma_spent)).size(11.5).color(ws.muted));
        changed
    }

    /// The derived values under the attributes, recomputed as they change.
    fn ws_derived(&self, ui: &mut egui::Ui, lang: &Language) {
        let s = &self.sheet;
        widgets::heading(ui, &lang.tr("Derived"), &lang.tr("recomputed as you edit"), 13.0, |_| {});
        let row = |l: &str, v: String, accent: bool| (lang.tr(l), v, accent);
        let mut limits = vec![row("Physical", s.limit_physical.to_string(), false), row("Mental", s.limit_mental.to_string(), false), row("Social", s.limit_social.to_string(), false)];
        if self.doc.mag_enabled() {
            limits.push(row("Astral", s.limit_astral.to_string(), false));
        }
        let mut init = vec![row("Physical", format!("{} + {}d6", s.initiative, s.initiative_dice), true)];
        if self.doc.mag_enabled() {
            init.push(row("Astral", format!("{} + {}d6", s.astral_initiative, s.astral_initiative_dice), false));
        }
        init.push(row("Matrix cold-sim", format!("{} + {}d6", s.matrix_cold_initiative, s.matrix_cold_dice), false));
        init.push(row("Matrix hot-sim", format!("{} + {}d6", s.matrix_hot_initiative, s.matrix_hot_dice), false));
        let condition = vec![row("Physical CM", s.physical_cm.to_string(), false), row("Stun CM", s.stun_cm.to_string(), false), row("Overflow", s.cm_overflow.to_string(), false)];
        let pools = vec![row("Composure", s.composure.to_string(), false), row("Judge Intentions", s.judge_intentions.to_string(), false), row("Memory", s.memory.to_string(), false), row("Lift and Carry", s.lift_carry.to_string(), false)];
        let other = vec![
            row("Armor", s.armor.to_string(), false),
            row("Essence", format::essence(s.essence, self.rules.essence_decimals), false),
            row("CM Penalty", s.wound_modifier.to_string(), s.wound_modifier != 0),
        ];
        let cards = [(lang.tr("Limits"), limits), (lang.tr("Initiative"), init), (lang.tr("Condition Monitor"), condition), (lang.tr("Pools"), pools), (lang.tr("Other"), other)];
        let gap = 8.0;
        let total = ui.available_width();
        // As many columns as fit at 170px or more.
        let per_row = ((total + gap) / (170.0 + gap)).floor().clamp(1.0, cards.len() as f32) as usize;
        let widths = widgets::even_widths(total, per_row, gap);
        for chunk in cards.chunks(per_row) {
            widgets::mini_cards(ui, chunk, gap, &widths);
        }
    }

    // ----- item tables -----

    /// A section's items as a Workspace table: groups as captions,
    /// nested items indented, issue marks, the source as a link; a click
    /// opens the item in the inspector, the bin removes a top-level item
    /// (after the same question as Classic).
    pub(crate) fn ws_item_table(&mut self, ui: &mut egui::Ui, sec: &Sec, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let ws = theme::ws(ui);
        let marks: HashMap<String, (String, bool)> = self.item_marks(lang);
        let tree = chummer_core::tree::section_tree(&self.doc.doc, sec);
        if tree.is_empty() {
            // Spirits: the summon card above is the empty state.
            if sec.container == "spirits" {
                return false;
            }
            let what = lang.tr(sec.label);
            let how = if crate::view::ws_items::page_kinds(sec.container).is_empty() { lang.tr("Add one with the controls above.") } else { lang.tr("The Add button above opens the catalog beside the page.") };
            widgets::empty_state(ui, icons::TRAY, &lang.tr_fmt("No {0} yet", &[&what.to_lowercase()]), &how);
            let _ = ws;
            return false;
        }
        // Name, up to three more columns, the source and the bin. On a
        // narrow page (a catalog beside it) as many as leave the name
        // room: the item's details have the rest.
        // The GM's: whether the player knows of it.
        let eyes = self.gm_sees() && chummer_core::hidden::KINDS.iter().any(|(c, _)| *c == sec.container);
        let end = if eyes { 48.0 } else { 24.0 };
        let mut hide = None;
        let room = ui.available_width() - 150.0 - (104.0 + end) - 4.0 * widgets::COL_GAP;
        let fit = (room / (72.0 + widgets::COL_GAP)).floor().max(0.0) as usize;
        let extra: Vec<usize> = sec.columns.iter().enumerate().skip(1).filter(|(_, c)| !matches!(c.field, "source" | "page")).map(|(i, _)| i).take(fit.min(3)).collect();
        let extra_w = (room / extra.len().max(1) as f32 - widgets::COL_GAP).clamp(72.0, 92.0).floor();
        let mut spec = vec![0.0];
        spec.extend(extra.iter().map(|_| extra_w));
        spec.extend([104.0, end]);
        let selected = self.item_editor.as_ref().map(|(g, _)| g.clone());
        let mut open = None;
        let mut remove = None;
        let mut book = None;
        let levels = if sec.container == "qualities" { crate::view::quality_levels(&self.doc, &self.store) } else { Default::default() };
        let mut level_to = None;
        widgets::table_frame(&ws).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let widths = widgets::table_columns(ui, &spec);
            let mut caps = vec![lang.tr("Name")];
            caps.extend(extra.iter().map(|i| lang.tr(sec.columns[*i].header)));
            caps.extend([lang.tr("Source"), String::new()]);
            let caps: Vec<&str> = caps.iter().map(String::as_str).collect();
            widgets::table_header(ui, &caps, &widths);
            let mut stack: Vec<(&chummer_core::tree::ItemNode, usize)> = tree.iter().rev().map(|n| (n, 0)).collect();
            while let Some((n, depth)) = stack.pop() {
                let view = crate::view::with_level(crate::view::tree_row(sec, n, lang, &marks), sec, n, &levels);
                match &n.value {
                    Entry::Group(_) => {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0 + depth as f32 * 14.0);
                            widgets::cell(ui, widths[0], 24.0, |ui| ui.label(widgets::overline(&view.cells[0], &ws)));
                        });
                    }
                    Entry::Item { el, top } => {
                        let guid = el.get("guid");
                        let is_sel = selected.as_deref() == Some(guid.as_str());
                        let src = SourceRef::of(el);
                        let mut w = widths.iter().copied();
                        let row = widgets::table_row(ui, &n.key, is_sel, 30.0, |ui| {
                            widgets::cell(ui, w.next().unwrap_or(80.0), 30.0, |ui| {
                                ui.add_space(depth as f32 * 14.0);
                                if let Some((msg, err)) = &view.warning {
                                    widgets::issue_mark(ui, *err, msg);
                                }
                                // A quality with levels: its level stepper first.
                                if let Some(&(mut lv, Some(max))) = levels.get(&guid) {
                                    let name = el.get("name");
                                    if widgets::stepper(ui, ("quality_level", &guid), &mut lv, 1, max, &lang.tr_fmt("Lower {0}", &[&name]), &lang.tr_fmt("Raise {0}", &[&name])) {
                                        level_to = Some((guid.clone(), lv));
                                    }
                                }
                                let r = ui.add(egui::Label::new(RichText::new(&view.cells[0]).size(12.5).color(ws.text)).truncate());
                                if !view.hover.is_empty() {
                                    r.on_hover_text(&view.hover);
                                }
                            });
                            for i in &extra {
                                let text = view.cells.get(*i).cloned().unwrap_or_default();
                                widgets::cell(ui, w.next().unwrap_or(80.0), 30.0, |ui| ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ws.muted)).truncate()));
                            }
                            widgets::cell(ui, w.next().unwrap_or(80.0), 30.0, |ui| {
                                if let Some(r) = &src {
                                    if let Some(r) = source_button(ui, pdfs, lang, r, &crate::knowledge_ui::Find::item(el)) {
                                        book = Some(r);
                                    }
                                }
                            });
                            widgets::cell(ui, w.next().unwrap_or(24.0), 30.0, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if eyes && *top {
                                    let hint = chummer_core::hidden::hint(el);
                                    let (glyph, tip) = if hint.is_some() { (icons::EYE_SLASH, lang.tr("The player doesn't know of it")) } else { (icons::EYE, lang.tr("The player knows of it")) };
                                    let r = widgets::icon_toggle(ui, glyph, hint.is_some(), 22.0).on_hover_text(tip);
                                    egui::Popup::menu(&r).show(|ui| {
                                        ui.set_min_width(190.0);
                                        if hint.is_some() {
                                            if ui.button(format!("{}  {}", icons::EYE, lang.tr("Reveal to the player"))).clicked() {
                                                hide = Some((guid.clone(), None));
                                            }
                                            if ui.button(format!("{}  {}", icons::TEXT_AA, lang.tr("What the player sees…"))).clicked() {
                                                hide = Some((guid.clone(), Some(true)));
                                            }
                                        } else if ui.button(format!("{}  {}", icons::EYE_SLASH, lang.tr("Hide from the player"))).clicked() {
                                            hide = Some((guid.clone(), Some(false)));
                                        }
                                    });
                                }
                                if *top && widgets::icon_button(ui, icons::TRASH, 22.0).on_hover_text(lang.tr("Remove (also removes its improvements)")).clicked() {
                                    remove = Some((sec.container.to_owned(), guid.clone(), view.cells[0].clone()));
                                }
                            });
                        });
                        if row.clicked() && view.clickable {
                            open = Some(guid);
                        }
                    }
                }
                for c in n.children.iter().rev() {
                    stack.push((c, depth + 1));
                }
            }
            ui.add_space(4.0);
        });
        if let Some(r) = book {
            crate::pdf_ui::open(pdfs, &r, status);
        }
        if remove.is_some() {
            self.confirm_remove = remove;
        }
        if let Some((g, l)) = level_to {
            self.set_quality_level(g, l);
        }
        if let Some(g) = open {
            self.ws_open_item(g);
        }
        match hide {
            Some((guid, Some(true))) => {
                let (name, text) = self.doc.items(sec.container, sec.item).into_iter().find(|e| e.get("guid") == guid).map(|e| (e.get("name"), chummer_core::hidden::hint(e).unwrap_or_default())).unwrap_or_default();
                self.ask_hint(sec.container, guid, name, text);
                false
            }
            Some((guid, to)) => {
                let hidden = to.map(|_| String::new());
                self.doc.run(chummer_core::command::Command::SetHidden { container: sec.container.to_owned(), guid, hidden }, status).is_some()
            }
            None => false,
        }
    }

    /// "Add …" buttons for a section's kinds, in the Workspace style.
    /// Each opens the catalog beside the page (the page's kinds only).
    pub(crate) fn ws_add_buttons(&mut self, ui: &mut egui::Ui, lang: &Language, container: &str) {
        let Some(page) = self.ws_catalog_page(self.tab) else { return };
        for t in crate::view::ws_items::page_kinds(container) {
            if !crate::view::ws_items::page_kinds(crate::view::ws_items::page_container(page)).contains(t) {
                continue;
            }
            let label = chummer_core::items::kind(t).map_or(*t, |k| k.label);
            if widgets::button(ui, Some(icons::PLUS), &lang.tr_fmt("Add {0}…", &[&crate::view::kind_noun(lang, label)]), Look::Secondary, 24.0).clicked() {
                self.ws_open_catalog(page, t);
            }
        }
    }
}

/// A sourcebook reference as a small ghost button ("SR5 p. 65"), dimmed
/// when no PDF is linked; it shows the knowledge-base entry of `find`
/// when there is one. The page to open in the PDF, when asked.
pub(crate) fn source_button(ui: &mut egui::Ui, pdfs: &SourcebookLibrary, lang: &Language, r: &SourceRef, find: &crate::knowledge_ui::Find) -> Option<SourceRef> {
    crate::knowledge_ui::book_button(ui, pdfs, lang, r, find, 22.0)
}

impl CharacterView {
    /// The attribute radar (`radar`): natural values filled, augmented as
    /// an outline, the maximum as the ring, and while a catalog record is
    /// picked what they were before. In creation a vertex drags: raising
    /// spends attribute points while there are any (special points for
    /// Magic and the like) else karma, lowering gives back karma first;
    /// one of the two for the whole drag, so a drag is one undo step (the
    /// session merges a burst of the same command).
    pub(crate) fn ws_attribute_radar(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language, size: f32) -> bool {
        // (Borrowed, not cloned: a sheet is large.)
        let (mut axes, previewing) = match self.ws_catalog_preview_sheet() {
            Some(after) => (crate::workspace::radar::axes(&self.doc, after, Some(&self.sheet)), true),
            None => (crate::workspace::radar::axes(&self.doc, &self.sheet, None), false),
        };
        let creating = !self.doc.created;
        let priority = chummer_core::character::uses_priority_tables(&self.doc.field("buildmethod"));
        let costs = (!creating).then(|| self.career_costs(engine));
        for a in axes.iter_mut() {
            a.long = attr_long(lang, &a.name);
            let Some(v) = self.sheet.attr_values(&a.name) else { continue };
            if creating {
                if !previewing {
                    a.drag = Some((v.value - v.base - v.karma, v.total_max));
                }
                let points = self.ws_points_left(&a.name);
                a.next = if v.value >= v.total_max {
                    lang.tr("at maximum")
                } else if priority && points > 0 {
                    lang.tr("1 attribute point")
                } else {
                    calc::attribute_upgrade_cost(v, &self.rules).map_or_else(String::new, k)
                };
            } else if let Some(c) = costs.as_ref().and_then(|c| c.attribute(&self.doc, &a.name)) {
                a.next = k(c);
            }
        }
        let event = crate::workspace::radar::show(ui, ("attributes", self.ws_id), &axes, size, true);
        let channel_id = egui::Id::new(("ws_radar_channel", self.ws_id));
        match event {
            Some(crate::workspace::radar::Event::Drag { axis, value }) => {
                let name = axes[axis].name.clone();
                let Some(v) = self.sheet.attr_values(&name).cloned() else { return false };
                let Some((base, karma)) = self.doc.attribute(&name).map(|a| (a.base, a.karma)) else { return false };
                let delta = value - v.value;
                // The channel, chosen at the first step of the drag.
                let base_channel: bool = ui.ctx().data(|d| d.get_temp(channel_id)).unwrap_or_else(|| {
                    let b = if delta > 0 { priority && self.ws_points_left(&name) > 0 } else { karma == 0 && base > 0 };
                    ui.ctx().data_mut(|d| d.insert_temp(channel_id, b));
                    b
                });
                let cmd = if base_channel {
                    let room = if delta > 0 { self.ws_points_left(&name).max(0) } else { i32::MAX };
                    let to = (base + delta.min(room)).clamp(0, crate::view::attribute_base_max(&v, base, karma));
                    (to != base).then(|| Command::SetAttributeBase { attribute: name.clone(), value: to })
                } else {
                    let to = (karma + delta).clamp(0, crate::view::attribute_karma_max(&v, karma));
                    (to != karma).then(|| Command::SetAttributeKarma { attribute: name.clone(), value: to })
                };
                return cmd.is_some_and(|c| self.doc.set(c));
            }
            Some(crate::workspace::radar::Event::Release { .. }) => ui.ctx().data_mut(|d| {
                d.remove_temp::<bool>(channel_id);
            }),
            None => {}
        }
        false
    }

    /// Creation: the attribute (or, for Edge and the special attributes,
    /// special) points left.
    fn ws_points_left(&self, name: &str) -> i32 {
        let Some(b) = &self.budget else { return 0 };
        let (total, used) = if matches!(name, "EDG" | "MAG" | "MAGAdept" | "RES" | "DEP") { b.special_points } else { b.attribute_points };
        total - used
    }
}
