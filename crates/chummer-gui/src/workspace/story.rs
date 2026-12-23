//! The Limits page and the story and record pages: Character Info,
//! Game Notes, Calendar, Relationships, Improvements and Karma & Nuyen,
//! in Workspace cards. The same commands as the Classic tabs.

use chummer_core::character::INFO_FIELDS;
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use eframe::egui::{self, RichText};

use crate::pdf_ui::Status;
use crate::theme;
use crate::view::CharacterView;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// Year and week, the days that is, and the button that adds it.
fn week_form(ui: &mut egui::Ui, doc: &mut crate::doc::Doc, from: (i32, i32), action: &str, lang: &Language) -> bool {
    use chummer_core::calendar;
    let ws = theme::ws(ui);
    let id = ui.id().with("week form");
    let (mut year, mut week) = ui.data(|d| d.get_temp::<(i32, i32)>(id)).unwrap_or(from);
    let mut added = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (key, label, v, max) in [("year", lang.tr("Year"), &mut year, 2999), ("week", lang.tr("Week"), &mut week, 53)] {
            ui.label(RichText::new(&label).size(12.0).color(ws.muted));
            widgets::stepper(ui, key, v, if key == "year" { 1900 } else { 1 }, max, &lang.tr_fmt("Lower {0}", &[&label]), &lang.tr_fmt("Raise {0}", &[&label]));
        }
        week = week.min(calendar::weeks_in_year(year));
        let w = calendar::Week { guid: String::new(), year, week, notes: String::new() };
        ui.label(RichText::new(w.days()).size(12.0).color(ws.text));
        let taken = calendar::weeks(doc).iter().any(|w| (w.year, w.week) == (year, week));
        let r = ui.add_enabled_ui(!taken, |ui| widgets::button(ui, Some(icons::PLUS), action, Look::Primary, 24.0)).inner;
        if r.on_disabled_hover_text(lang.tr("This week is in the calendar already")).clicked() {
            added = doc.set(Command::AddWeekAt { year, week });
        }
    });
    ui.data_mut(|d| if added { d.remove_temp::<(i32, i32)>(id); } else { d.insert_temp(id, (year, week)); });
    added
}

/// The label column of the Character Info cards.
const DETAIL_LABEL: f32 = 104.0;

type El = chummer_core::xml::Element;

/// Every element of the character that has a guid, by its guid
/// (lowercase): one walk of the document per table drawn, instead of one
/// per row.
struct Guids<'a>(std::collections::HashMap<String, &'a El>);

impl<'a> Guids<'a> {
    fn of(ch: &'a chummer_core::character::Character) -> Guids<'a> {
        fn walk<'a>(e: &'a El, out: &mut std::collections::HashMap<String, &'a El>) {
            let g = e.get("guid");
            if !g.is_empty() {
                out.entry(g.to_lowercase()).or_insert(e);
            }
            for c in e.elements() {
                walk(c, out);
            }
        }
        let mut out = std::collections::HashMap::new();
        walk(&ch.doc, &mut out);
        Guids(out)
    }

    fn get(&self, guid: &str) -> Option<&'a El> {
        if guid.is_empty() {
            return None;
        }
        self.0.get(&guid.to_lowercase()).copied()
    }

    /// The name of the element with this guid ("Hawk Eye", "Perception
    /// (Hearing)"), for tables that would otherwise show the guid.
    fn name(&self, guid: &str) -> Option<String> {
        let looks_like_guid = guid.len() == 36 && guid.chars().filter(|c| *c == '-').count() == 4;
        if !looks_like_guid {
            return None;
        }
        let e = self.get(guid)?;
        let name = e.get("name");
        let extra = e.get("extra");
        Some(match (name.is_empty(), extra.is_empty()) {
            (true, _) => return None,
            (false, true) => name,
            (false, false) => format!("{name} ({extra})"),
        })
    }

    /// An improvement's target, by name when it is a guid.
    fn target(&self, i: &chummer_core::improvement::Improvement) -> String {
        self.name(&i.improved_name).unwrap_or_else(|| i.improved_name.clone())
    }

    /// Where an improvement comes from: its name and its kind ("Hawk Eye",
    /// "Quality"); the kind twice when it has no name.
    fn source(&self, i: &chummer_core::improvement::Improvement) -> (String, String) {
        let kind = widgets::humanize(&i.source);
        (self.name(&i.source_name).unwrap_or_else(|| kind.clone()), kind)
    }
}

/// One thing a source does to the character, in words.
#[derive(PartialEq)]
struct Effect {
    what: String,
    amount: String,
    when: String,
    /// It counts now (switched on, and its condition holds).
    on: bool,
}

impl Effect {
    /// None: it says nothing its source's name does not.
    fn of(i: &chummer_core::improvement::Improvement, target: &str, source: &str, on: bool, lang: &Language) -> Option<Effect> {
        use chummer_core::improvement::fmt_num;
        let about = |text: &str| Some(lang.tr_fmt(text, &[&target]));
        let what = match i.kind.as_str() {
            // What was chosen: the source's name has it already.
            "Text" | "SpecificQuality" | "MentorSpirit" if source.contains(target) => return None,
            "Text" => about("{0}"),
            "Attribute" if i.val == 0.0 && i.aug == 0.0 && i.max == 0.0 && i.min == 0.0 => Some(lang.tr_fmt("Has {0}", &[&super::attr_long(lang, target)])),
            "Attribute" => Some(super::attr_long(lang, target)),
            "SpecificQuality" => about("Gives {0}"),
            "Skill" | "LimitModifier" => about("{0}"),
            "SkillBase" => about("{0}, free ratings"),
            "SkillCategory" => about("{0} skills"),
            "SkillGroup" => about("{0} skill group"),
            "SkillCategoryKarmaCost" | "SkillCategoryKarmaCostMultiplier" => about("Karma cost of {0} skills"),
            "SkillCategorySpecializationKarmaCost" | "SkillCategorySpecializationKarmaCostMultiplier" => about("Karma cost of {0} specializations"),
            "SkillCategoryPointCostMultiplier" => about("Skill point cost of {0} skills"),
            "SpecialTab" | "SpecialSkills" => about("Opens the {0} rules and skills"),
            "CMThresholdOffset" => Some(lang.tr("Damage taken before the first wound modifier")),
            "CMThreshold" => Some(lang.tr("Damage for each wound modifier")),
            "PhysicalCM" => Some(lang.tr("Physical condition monitor boxes")),
            "StunCM" => Some(lang.tr("Stun condition monitor boxes")),
            "CyberwareEssCost" => Some(lang.tr("Essence cost of cyberware")),
            "BiowareEssCost" => Some(lang.tr("Essence cost of bioware")),
            _ => None,
        };
        let what = what.unwrap_or_else(|| {
            let kind = widgets::humanize(&i.kind);
            if target.is_empty() { kind } else { format!("{kind}: {target}") }
        });
        let percent = ["Multiplier", "EssCost", "LifestyleCost", "Percent"].iter().any(|e| i.kind.ends_with(e));
        let signed = |v: f64| format!("{}{}", if v > 0.0 { "+" } else { "" }, fmt_num(v)).replace('-', "−");
        let mut amount = Vec::new();
        if i.val != 0.0 {
            // A cost at 120% says so; what is added to one keeps its sign.
            amount.push(if percent && i.kind != "LifestyleCost" { format!("{}%", fmt_num(i.val)) } else if percent { format!("{}%", signed(i.val)) } else { signed(i.val) });
        }
        if i.aug != 0.0 {
            amount.push(signed(i.aug));
        }
        if i.max != 0.0 {
            amount.push(lang.tr_fmt("maximum {0}", &[&signed(i.max)]));
        }
        if i.min != 0.0 {
            amount.push(lang.tr_fmt("from {0}", &[&fmt_num(i.min)]));
        }
        let when = match i.condition.as_str() {
            "create" => lang.tr("At creation"),
            "career" => lang.tr("In career mode"),
            c => c.to_owned(),
        };
        Some(Effect { what, amount: amount.join(", "), when, on })
    }
}

impl CharacterView {
    /// Limits and the improvements that modify them.
    pub(super) fn ws_limits(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let s = &self.sheet;
        let mut cards = vec![(lang.tr("Physical"), s.limit_physical), (lang.tr("Mental"), s.limit_mental), (lang.tr("Social"), s.limit_social)];
        if self.doc.mag_enabled() {
            cards.push((lang.tr("Astral"), s.limit_astral));
        }
        let cards: Vec<(String, String, bool)> = cards.into_iter().map(|(l, v)| (l, v.to_string(), true)).collect();
        widgets::tile_rows(ui, &cards, 110.0, 4, 8.0);
        ui.add_space(4.0);
        widgets::heading(ui, &lang.tr("Limit Modifiers"), "", 13.0, |_| {});
        let imps = &self.doc.improvements;
        let mods: Vec<_> = imps.list.iter().filter(|i| i.kind.contains("Limit")).collect();
        if mods.is_empty() {
            widgets::empty_state(ui, icons::GAUGE, &lang.tr("No limit modifiers"), &lang.tr("Gear, qualities and powers that raise a limit list here."));
            return false;
        }
        let guids = Guids::of(&self.doc);
        widgets::table_frame(&ws).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let widths = widgets::table_columns(ui, &[90.0, 0.0, 60.0, 220.0, 220.0]);
            let caps = lang.tr_all(["Limit", "Modifier", "Bonus", "From", "Condition"]);
            let caps: Vec<&str> = caps.iter().map(String::as_str).collect();
            widgets::table_header(ui, &caps, &widths);
            for (n, i) in mods.into_iter().enumerate() {
                let ink = if imps.applies(i) { ws.text } else { ws.muted };
                // A LimitModifier names its <limitmodifier> element; the
                // others (PhysicalLimit, ...) say the limit in their type.
                let el = guids.get(&i.improved_name);
                let limit = match el.map(|e| e.get("limit")).filter(|l| !l.is_empty()) {
                    Some(l) => lang.tr(&l),
                    // Its element is not in the file (Chummer5a leaves such
                    // improvements behind): no raw type name.
                    None if i.kind == "LimitModifier" => "—".into(),
                    None => lang.tr(i.kind.trim_end_matches("Limit")),
                    // (PhysicalLimit → Physical)
                };
                let what = el.map(|e| e.get("name")).filter(|n| !n.is_empty()).unwrap_or_else(|| if i.unique_name.is_empty() { lang.tr("Limit bonus") } else { i.unique_name.clone() });
                let condition = if i.condition.is_empty() { el.map(|e| e.get("condition")).unwrap_or_default() } else { i.condition.clone() };
                let bonus = format!("{}{}", if i.val > 0.0 { "+" } else { "" }, chummer_core::improvement::fmt_num(i.val));
                let cells = [(limit, ink), (what, ink), (bonus, ws.accent), (guids.source(i).0, ws.muted), (condition, ws.muted)];
                widgets::table_row(ui, ("limit", n), false, 26.0, |ui| {
                    for ((t, c), w) in cells.into_iter().zip(&widths) {
                        widgets::cell(ui, *w, 26.0, |ui| {
                            let tip = t.clone();
                            ui.add(egui::Label::new(RichText::new(t).size(12.0).color(c)).truncate()).on_hover_text(tip)
                        });
                    }
                });
            }
            ui.add_space(4.0);
        });
        false
    }

    /// Character Info: personal details and reputation, then the long
    /// texts.
    pub(super) fn ws_info(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::heading(ui, &lang.tr("Personal details"), "", 13.0, |_| {});
            let gap = 16.0;
            let per_row = ((ui.available_width() + gap) / (280.0 + gap)).floor().clamp(1.0, 4.0) as usize;
            let cols = widgets::even_widths(ui.available_width(), per_row, gap);
            for chunk in INFO_FIELDS.chunks(per_row) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for ((key, label), &col) in chunk.iter().zip(&cols) {
                        widgets::cell(ui, col, 30.0, |ui| {
                            widgets::cell(ui, DETAIL_LABEL, 30.0, |ui| ui.label(RichText::new(lang.tr(label)).size(12.0).color(ws.muted)));
                            let mut v = self.doc.field(key);
                            // The metatype is chosen in creation (Change
                            // Metatype…), not typed: plain text here, not a
                            // greyed box that looks like one.
                            if matches!(*key, "metatype" | "metavariant") {
                                let shown = if v.is_empty() { "—".to_owned() } else { lang.data_name("metatypes.xml", "", &v) };
                                ui.label(RichText::new(shown).size(13.0).color(ws.text)).on_hover_text(lang.tr("Set by the metatype chosen in creation"));
                            } else if widgets::text_field(ui, &mut v, "", col - DETAIL_LABEL - 6.0).changed() {
                                changed |= self.doc.set(Command::SetField { key: (*key).to_owned(), value: v });
                            }
                        });
                    }
                });
            }
        });
        changed |= self.ws_pictures(ui, lang);
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::heading(ui, &lang.tr("Reputation"), "", 13.0, |_| {});
            // The same columns as the details above.
            let gap = 16.0;
            let per_row = ((ui.available_width() + gap) / (280.0 + gap)).floor().clamp(1.0, 4.0) as usize;
            let cols = widgets::even_widths(ui.available_width(), per_row, gap);
            // What counts, and what of it is given by hand.
            let rep = chummer_core::career::reputation_for(engine, &self.doc);
            let values = [("streetcred", lang.tr("Street Cred"), rep.street_cred), ("notoriety", lang.tr("Notoriety"), rep.notoriety), ("publicawareness", lang.tr("Public Awareness"), rep.public_awareness)];
            for chunk in values.chunks(per_row) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for ((key, label, total), &col) in chunk.iter().zip(&cols) {
                        widgets::cell(ui, col, 30.0, |ui| {
                            widgets::cell(ui, DETAIL_LABEL, 30.0, |ui| ui.label(RichText::new(label).size(12.0).color(ws.muted)));
                            let mut v = self.doc.doc.get_i32(key).unwrap_or(0);
                            ui.spacing_mut().item_spacing.x = 8.0;
                            widgets::cell(ui, 24.0, 30.0, |ui| ui.label(widgets::mono(total.to_string(), 14.0, ws.accent)));
                            ui.label(RichText::new(lang.tr("Given")).size(12.0).color(ws.muted)).on_hover_text(lang.tr("Added by hand to what career karma and qualities give"));
                            if widgets::stepper(ui, key, &mut v, 0, 100, &lang.tr_fmt("Lower {0}", &[label]), &lang.tr_fmt("Raise {0}", &[label])) {
                                changed |= self.doc.set(Command::SetField { key: (*key).to_owned(), value: v.to_string() });
                            }
                        });
                    }
                });
            }
        });
        let mut subs: Vec<(&'static str, String)> = vec![("description", lang.tr("Description")), ("background", lang.tr("Background")), ("concept", lang.tr("Concept")), ("notes", lang.tr("Character Notes"))];
        if !self.doc.created {
            // Career mode has its own Game Notes page.
            subs.push(("gamenotes", lang.tr("Game Notes")));
        }
        if !subs.iter().any(|(k, _)| *k == self.info_text) {
            self.info_text = "description";
        }
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let items: Vec<&str> = subs.iter().map(|(_, l)| l.as_str()).collect();
            let current = subs.iter().position(|(k, _)| *k == self.info_text).unwrap_or(0);
            if let Some(i) = ui.push_id("info_text", |ui| crate::workspace::controls::tabs(ui, &items, current)).inner {
                self.info_text = subs[i].0;
            }
            ui.add_space(6.0);
            let key = self.info_text;
            let mut v = self.doc.field(key);
            let height = (ui.available_height() - 24.0).max(260.0);
            if crate::notes_ui::markdown_area(ui, ("info", key), &mut v, "", height).changed() {
                changed |= self.doc.set(Command::SetField { key: key.to_owned(), value: v });
            }
        });
        changed
    }

    /// Game Notes (career): Markdown, shown as it reads while it is typed.
    pub(super) fn ws_notes(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let mut v = self.doc.field("gamenotes");
        let hint = lang.tr("Runs, debts, rumours, who owes whom. # makes a heading, - a list, **bold** what matters.");
        let r = crate::notes_ui::markdown_area(ui, "gamenotes", &mut v, &hint, (ui.available_height() - 8.0).max(240.0));
        r.changed() && self.doc.set(Command::SetField { key: "gamenotes".into(), value: v })
    }

    /// The career calendar: in-game weeks with notes, newest first.
    pub(super) fn ws_calendar(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        use chummer_core::calendar;
        let ws = theme::ws(ui);
        let mut changed = false;
        // The campaign's in-game week, when it has a clock.
        let now = self.comm_seat().and_then(|(s, ..)| s.try_replica()?.commlink().game_now()).map(|s| calendar::week_of(s.div_euclid(86_400)));
        let mut weeks = calendar::weeks(&self.doc);
        weeks.sort_by_key(|w| std::cmp::Reverse((w.year, w.week)));
        if weeks.is_empty() {
            widgets::empty_state(ui, icons::CALENDAR_BLANK, &lang.tr("No weeks recorded yet"), &lang.tr("Say when the story starts; each week can hold notes about what happened."));
            ui.add_space(6.0);
            widgets::card_frame(&ws).show(ui, |ui| {
                ui.set_width(ui.available_width());
                changed |= week_form(ui, &mut self.doc, now.unwrap_or((2080, 1)), &lang.tr("Start Calendar"), lang);
            });
            return changed;
        }
        let missing = now.filter(|n| !weeks.iter().any(|w| (w.year, w.week) == *n));
        let first = missing.or_else(|| weeks.last().map(|w| if w.week > 1 { (w.year, w.week - 1) } else { (w.year - 1, calendar::weeks_in_year(w.year - 1)) })).unwrap_or((2080, 1));
        widgets::heading(ui, &lang.tr("Weeks"), &weeks.len().to_string(), 13.0, |ui| {
            if widgets::button(ui, Some(icons::PLUS), &lang.tr("Next Week"), Look::Secondary, 24.0).clicked() {
                changed |= self.doc.set(Command::AddWeek);
            }
            let other = widgets::button(ui, None, &lang.tr("Another Week…"), Look::Ghost, 24.0);
            egui::Popup::menu(&other).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                if week_form(ui, &mut self.doc, first, &lang.tr("Add Week"), lang) {
                    changed = true;
                    ui.close();
                }
            });
        });
        let mut edits = Vec::new();
        widgets::table_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let narrow = ui.available_width() < 560.0;
            for (n, w) in weeks.iter().enumerate() {
                if n > 0 {
                    widgets::hline(ui, ws.divider);
                }
                let mut notes = w.notes.clone();
                let when = |ui: &mut egui::Ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(lang.tr_fmt("Week {0}", &[&w.week])).font(widgets::bold(13.0)).color(ws.text));
                        ui.label(RichText::new(w.days()).size(11.5).color(ws.muted));
                    });
                };
                let mut field = |ui: &mut egui::Ui| {
                    let width = (ui.available_width() - 34.0).max(80.0);
                    let height = widgets::notes_height(ui, &notes, width);
                    let r = ui.allocate_ui(egui::vec2(width, height), |ui| {
                        ui.set_min_size(egui::vec2(width, height));
                        widgets::notes_field(ui, ("week", &w.guid), &mut notes, &lang.tr("What happened"))
                    });
                    if r.inner.changed() {
                        edits.push(Command::SetWeekNotes { week: w.guid.clone(), notes: notes.clone() });
                    }
                    if widgets::icon_button(ui, icons::TRASH, 22.0).on_hover_text(lang.tr("Remove this week and its notes")).clicked() {
                        edits.push(Command::RemoveWeek { week: w.guid.clone() });
                    }
                };
                egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(12.0, 6.0);
                    if narrow {
                        when(ui);
                        ui.horizontal_top(|ui| field(ui));
                    } else {
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui(egui::vec2(170.0, widgets::TILE_H), |ui| {
                                ui.set_min_width(170.0);
                                when(ui);
                            });
                            field(ui);
                        });
                    }
                });
            }
        });
        for c in edits {
            changed |= self.doc.set(c);
        }
        changed
    }

    /// Custom improvements (their editor) and every improvement the
    /// character has.
    pub(super) fn ws_improvements(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        widgets::heading(ui, &lang.tr("Custom improvements"), "", 13.0, |_| {});
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            changed |= self.custom_improvements.tab(ui, &mut self.doc, &self.store, lang);
        });
        let imps = &self.doc.improvements;
        if imps.list.is_empty() {
            return changed;
        }
        let find_id = egui::Id::new("improvements_find");
        let mut find = ui.data(|d| d.get_temp::<String>(find_id)).unwrap_or_default();
        ui.add_space(6.0);
        widgets::heading(ui, &lang.tr("Where the numbers come from"), "", 13.0, |ui| {
            crate::workspace::dialog::search(ui, &mut find, &lang.tr("Search"), 220.0);
        });
        let want = find.trim().to_lowercase();
        ui.data_mut(|d| d.insert_temp(find_id, find));
        // Each source once, in the order they were added, with what it does.
        let guids = Guids::of(&self.doc);
        let mut sources: Vec<((String, String), Vec<Effect>)> = Vec::new();
        for i in &imps.list {
            let source = guids.source(i);
            let Some(e) = Effect::of(i, &guids.target(i), &source.0, imps.applies(i), lang) else { continue };
            if !want.is_empty() && ![&source.0, &source.1, &e.what].iter().any(|t| t.to_lowercase().contains(&want)) {
                continue;
            }
            match sources.iter_mut().find(|s| s.0 == source) {
                Some(s) if s.1.contains(&e) => {}
                Some(s) => s.1.push(e),
                None => sources.push((source, vec![e])),
            }
        }
        if sources.is_empty() {
            widgets::empty_state(ui, icons::MAGNIFYING_GLASS, &lang.tr("Nothing found"), "");
            return changed;
        }
        widgets::table_frame(&ws).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let widths = widgets::table_columns_room(ui, &[230.0, 0.0, 120.0, 8.0, 200.0], 160.0, &[(4, 110.0), (0, 140.0), (2, 90.0)]);
            let caps = lang.tr_all(["Source", "Effect", "Amount", "", "When"]);
            let caps: Vec<&str> = caps.iter().map(String::as_str).collect();
            widgets::table_header_aligned(ui, &caps, &widths, &[false, false, true, false, false]);
            for (n, ((name, kind), effects)) in sources.iter().enumerate() {
                if n > 0 {
                    widgets::hline(ui, ws.divider);
                }
                for (k, e) in effects.iter().enumerate() {
                    let ink = if e.on { ws.text } else { ws.muted };
                    widgets::table_row(ui, ("effect", n, k), false, 26.0, |ui| {
                        let cell = |ui: &mut egui::Ui, w: f32, text: RichText, tip: String| {
                            widgets::cell(ui, w, 26.0, |ui| {
                                let r = ui.add(egui::Label::new(text).truncate());
                                if !tip.is_empty() {
                                    r.on_hover_text(tip);
                                }
                            });
                        };
                        // The source once, on its first line.
                        let (text, tip) = if k == 0 { (name.as_str(), if kind == name { name.clone() } else { format!("{name}\n{kind}") }) } else { ("", String::new()) };
                        cell(ui, widths[0], RichText::new(text).font(widgets::bold(12.5)).color(ws.text), tip);
                        cell(ui, widths[1], RichText::new(&e.what).size(12.5).color(ink), e.what.clone());
                        widgets::cell(ui, widths[2], 26.0, |ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(widgets::mono(&e.amount, 12.5, if e.on { ws.accent } else { ws.muted })));
                        });
                        ui.add_space(widths[3]);
                        cell(ui, widths[4], RichText::new(&e.when).size(12.0).color(ws.muted), e.when.clone());
                    });
                }
            }
            ui.add_space(4.0);
        });
        changed
    }

    /// Relationships: the contacts editor in a card.
    pub(super) fn ws_relationships(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        let height = ui.available_height();
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height((height - 26.0).max(0.0));
            self.relationships.gm = self.gm_sees();
            changed = self.relationships.ui(ui, &mut self.doc, &self.store, lang, status);
        });
        changed
    }

    /// Karma & Nuyen: the totals, the career actions (Edge, street cred,
    /// group), a manual entry and the whole ledger.
    pub(super) fn ws_karma_page(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        self.ws_karma_tiles(ui, engine, lang);
        if self.doc.created {
            changed |= self.ws_manual_entry(ui, lang, false);
            widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                changed |= crate::career_ui::actions_ui(ui, &mut self.doc, engine, lang);
            });
        }
        ui.add_space(4.0);
        changed |= self.ws_ledger(ui, lang, None);
        changed
    }
}
