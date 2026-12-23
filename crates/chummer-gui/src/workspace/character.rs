//! The Workspace's access to a character view (`crate::view`): the
//! sidebar model with issue badges, the pages of its sections, the
//! inspector sections, the budget strip and the Play screen.
//!
//! A child module of `view` (declared there with `#[path]`) so it can
//! use the view's state; it only draws, through the same commands and
//! helpers as the Classic tabs.

use std::sync::Arc;

use chummer_core::chargen::issues::{Issue, Severity};
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::sections::{self, Section as Sec};
use chummer_core::sources::SourcebookLibrary;
use chummer_core::{career, format};
use eframe::egui::{self, RichText};

use super::issues_ui::{gear_sub_tab, tab_of};
use super::{CharacterView, Tab, STREET_GEAR, TABS};
use crate::pdf_ui::Status;
use crate::theme::{self, Badge};
use crate::workspace::widgets::{self, Tone};
use crate::workspace::popout::PopOuts;
use crate::workspace::{icons, NavGroup, NavItem, Section};

// The rebuilt pages and their inspector sections (children of `view`, so
// they can use the view's state).
pub(super) mod build;

/// The label of Street Gear sub-tab `i`.
pub fn gear_label(i: usize) -> &'static str {
    STREET_GEAR.get(i).map_or("", |(l, _)| l)
}

/// Item lists and the section that shows them, for the palette.
const ITEM_SECTIONS: &[(Sec, Section)] = &[
    (sections::QUALITIES, Section::Page(Tab::Common)),
    (sections::CYBERWARE, Section::Page(Tab::Cyberware)),
    (sections::GEAR, Section::Gear(0)),
    (sections::ARMOR, Section::Gear(1)),
    (sections::WEAPONS, Section::Gear(2)),
    (sections::LIFESTYLES, Section::Gear(4)),
    (sections::VEHICLES, Section::Page(Tab::Vehicles)),
    (sections::SPELLS, Section::Page(Tab::Magician)),
    (sections::SPIRITS, Section::Page(Tab::Magician)),
    (sections::POWERS, Section::Page(Tab::Adept)),
    (sections::COMPLEX_FORMS, Section::Page(Tab::Technomancer)),
    (sections::AI_PROGRAMS, Section::Page(Tab::AdvancedPrograms)),
    (sections::CRITTER_POWERS, Section::Page(Tab::Critter)),
    (sections::METAMAGICS, Section::Page(Tab::Initiation)),
    (sections::MARTIAL_ARTS, Section::Page(Tab::MartialArts)),
    (sections::CONTACTS, Section::Page(Tab::Relationships)),
];

/// An item of the character for the palette.
pub struct ItemRef {
    pub name: String,
    /// The list it is in ("Cyberware", "Weapons"), translated.
    pub list: String,
    pub section: Section,
    pub guid: String,
}

/// One value of the budget strip.
pub struct Chip {
    pub label: String,
    pub value: String,
    pub fill: Option<f32>,
    pub tone: Tone,
}

/// The sidebar header: initials, name, a line about the character, and
/// the mode line.
pub struct Header {
    pub initials: String,
    pub name: String,
    pub about: String,
    pub mode: String,
}

/// Badge for issues that count (errors and warnings).
fn badge<'a>(issues: impl Iterator<Item = &'a Issue>) -> Option<Badge> {
    let (mut count, mut error) = (0, false);
    for i in issues.filter(|i| i.severity != Severity::Info) {
        count += 1;
        error |= i.is_error();
    }
    (count > 0).then_some(Badge { count, error })
}

pub(crate) fn initials(name: &str) -> String {
    let mut out: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
    if out.chars().count() < 2 {
        out = name.chars().filter(|c| c.is_alphanumeric()).take(2).collect();
    }
    out.to_uppercase()
}

impl CharacterView {
    /// Stays the same while the tab is open (`workspace::DocKey`).
    pub fn ws_id(&self) -> u64 {
        self.ws_id
    }

    /// Creation mode (budgets and issues).
    pub fn ws_creating(&self) -> bool {
        self.budget.is_some()
    }

    /// Start of a frame (see `CharacterView::ui`); returns true if the
    /// character changed.
    pub fn ws_begin(&mut self) -> bool {
        self.begin_frame()
    }

    /// Whether a dialog drawn at the end of the frame is open.
    pub fn ws_has_dialog(&self) -> bool {
        self.confirm_remove.is_some() || self.sell_ask.is_some() || self.hint_ask.is_some() || self.holds_ask.is_some() || self.confirm_finish || self.drug_builder.open || self.custom_improvements.is_open() || self.packs.is_open() || self.spell_designer.open
    }

    /// Note a press in the window `ctx` draws: with no dialog open, the
    /// next one opens in that window.
    pub fn ws_track_dialogs(&mut self, ctx: &egui::Context) {
        let open = self.ws_has_dialog();
        self.ws_dialogs.track(ctx, open);
    }

    /// Which window the dialogs show in.
    pub fn ws_dialog_home(&mut self) -> &mut crate::workspace::popout::DialogHome {
        &mut self.ws_dialogs
    }

    /// The dialogs, when they belong to the window `ctx` draws (a
    /// pop-out of a character whose frame ran in another window).
    pub fn ws_dialogs_in(&mut self, ctx: &egui::Context, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) {
        // Embedded (one window): the main frame drew them.
        if self.ws_dialogs.here(ctx) && ctx.viewport_id() != egui::ViewportId::ROOT {
            let changed = self.frame_dialogs(ctx, engine, lang, pdfs, status);
            self.finish_frame(engine, status, changed);
        }
    }

    /// End of a frame: dialogs, purchases, recomputing.
    pub fn ws_end(&mut self, ctx: &egui::Context, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, changed: bool) {
        self.end_frame(ctx, engine, lang, pdfs, status, changed);
    }

    /// The section the view is on, given the Workspace's own section
    /// (Play, History) and the tab it was picked on.
    pub fn ws_current(&self, special: Option<(Section, Tab)>) -> Section {
        match special {
            Some((s, t)) if t == self.tab => s,
            _ if self.reviewing() => Section::Review,
            _ if self.tab == Tab::StreetGear => Section::Gear(self.gear_tab),
            _ => Section::Page(self.tab),
        }
    }

    /// Go to a section's tab (Play and History keep the tab).
    pub fn ws_go(&mut self, s: Section) {
        self.set_reviewing(s == Section::Review);
        // An item opened on another page would stay in the inspector.
        if matches!(s, Section::Page(_) | Section::Gear(_)) && s != self.ws_current(None) && self.ws_has_item() {
            self.ws_close_item();
        }
        match s {
            Section::Page(t) => self.tab = t,
            Section::Gear(i) => {
                self.tab = Tab::StreetGear;
                self.gear_tab = i;
            }
            _ => {}
        }
    }

    /// The tab the view is on.
    pub fn ws_tab(&self) -> Tab {
        self.tab
    }

    /// The Street Gear sub-tab.
    pub fn ws_gear_tab(&self) -> usize {
        self.gear_tab
    }

    pub fn ws_set_gear_tab(&mut self, i: usize) {
        self.gear_tab = i;
    }

    /// The session and id of a campaign character, and whether the GM looks
    /// at it: it has a commlink.
    pub(crate) fn comm_seat(&self) -> Option<(chummer_sync::PlayerSession, chummer_sync::CharacterId, bool)> {
        let b = self.doc.backend().filter(|_| !self.is_stash())?;
        b.session().role()?;
        Some((b.session().clone(), b.id().clone(), b.is_gm()))
    }

    /// A commlink message to this character that just came, in a line.
    pub fn comm_news(&mut self, lang: &Language) -> Option<String> {
        let (session, id, _) = self.comm_seat()?;
        self.comm.news(&session, Some(&id), lang)
    }

    fn tab_badge(&self, t: Tab) -> Option<Badge> {
        badge(self.issues.iter().filter(|i| i.tab().map(tab_of) == Some(t)))
    }

    /// The sidebar: Session (career), Build or Character, Story, Records.
    pub fn ws_nav(&self, lang: &Language) -> Vec<NavGroup> {
        let created = self.doc.created;
        let item = |s: Section, badge: Option<Badge>| NavItem { section: s, label: lang.tr(s.label()), badge, check: None };
        // The stash: the pages of what can change hands.
        if self.is_stash() {
            let items = [Section::Gear(0), Section::Gear(1), Section::Gear(2), Section::Page(Tab::Cyberware), Section::Page(Tab::Vehicles), Section::History].map(|s| item(s, None));
            return vec![NavGroup { title: lang.tr("Stash"), items: items.into() }];
        }
        // Guided creation: the build entries are the checklist.
        let page = |t: Tab| NavItem { check: self.tab_check(t), ..item(Section::Page(t), self.tab_badge(t)) };
        let mut groups = Vec::new();
        if created {
            groups.push(NavGroup { title: lang.tr("Session"), items: vec![item(Section::Play, None)] });
        }
        if let Some((session, id, _)) = self.comm_seat() {
            let unread = self.comm.unread(&session, Some(&id)) as usize;
            let it = item(Section::Commlink, (unread > 0).then_some(Badge { count: unread, error: false }));
            match groups.last_mut() {
                Some(g) => g.items.push(it),
                None => groups.push(NavGroup { title: lang.tr("Session"), items: vec![it] }),
            }
        }
        let mut build = Vec::new();
        for (t, _) in TABS {
            match t {
                Tab::CharacterInfo | Tab::Karma | Tab::Calendar | Tab::Notes | Tab::Improvements => continue,
                Tab::StreetGear => {
                    for i in 0..STREET_GEAR.len() {
                        let b = badge(self.issues.iter().filter(|x| x.tab().map(tab_of) == Some(Tab::StreetGear) && gear_sub_tab(x.area).unwrap_or(0) == i));
                        // The gear step's mark sits on the first sub-tab.
                        let check = if i == 0 { self.tab_check(Tab::StreetGear) } else { None };
                        build.push(NavItem { check, ..item(Section::Gear(i), b) });
                    }
                }
                t if self.visible(*t) => build.push(page(*t)),
                _ => {}
            }
        }
        let mut title = lang.tr(if created { "Character" } else { "Build" });
        if let Some((done, total)) = self.guide_progress() {
            build.push(NavItem { check: Some(self.review_clear()), ..item(Section::Review, None) });
            title = format!("{title} ({done}/{total})");
        }
        groups.push(NavGroup { title, items: build });
        let story: Vec<NavItem> = [Tab::CharacterInfo, Tab::Notes, Tab::Calendar].into_iter().filter(|t| self.visible(*t)).map(page).collect();
        groups.push(NavGroup { title: lang.tr("Story"), items: story });
        let mut records: Vec<NavItem> = [Tab::Karma, Tab::Improvements].into_iter().filter(|t| self.visible(*t)).map(page).collect();
        records.push(item(Section::History, None));
        groups.push(NavGroup { title: lang.tr("Records"), items: records });
        groups
    }

    /// The sidebar header.
    pub fn ws_header(&self, lang: &Language) -> Header {
        if self.is_stash() {
            return Header { initials: super::icons::PACKAGE.to_owned(), name: lang.tr("Prepare"), about: lang.tr("The GM's stash"), mode: String::new() };
        }
        let name = self.doc.display_name();
        let metatype = self.doc.field("metatype");
        let about = [metatype, self.doc.field("concept")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let mode = if self.doc.created {
            format!("{} ({})", lang.tr("Career"), lang.tr_fmt("{0} karma", &[&career::career_karma(&self.doc)]))
        } else {
            // The character's own build method (as the Attributes page
            // says); its settings file's only when the save has none.
            let saved = self.doc.field("buildmethod");
            let method = if saved.is_empty() { self.settings.as_ref().map(|s| s.build_method()).unwrap_or_default() } else { saved };
            let method = crate::settings_ui::build_method_label(if method.is_empty() { "Priority" } else { &method }, lang);
            format!("{} ({})", lang.tr("Creation"), method)
        };
        Header { initials: initials(&name), name, about, mode }
    }


    /// Error and warning counts of the creation issues.
    pub fn ws_issue_counts(&self) -> (usize, usize) {
        let errors = self.issues.iter().filter(|i| i.is_error()).count();
        let warnings = self.issues.iter().filter(|i| i.severity == Severity::Warning).count();
        (errors, warnings)
    }

    /// The budget strip: creation budgets, or career resources.
    pub fn ws_budgets(&self, lang: &Language) -> Vec<Chip> {
        if self.is_stash() {
            return Vec::new();
        }
        let s = &self.sheet;
        let essence = format::essence(s.essence, self.rules.essence_decimals);
        let ess_fill = Some((s.essence as f32 / 6.0).clamp(0.0, 1.0));
        let Some(b) = &self.budget else {
            return vec![
                Chip { label: lang.tr("Karma"), value: format!("{}", self.doc.karma), fill: None, tone: Tone::Normal },
                Chip { label: lang.tr("Nuyen"), value: format::nuyen(self.doc.nuyen), fill: None, tone: Tone::Normal },
                Chip { label: lang.tr("Essence"), value: essence, fill: None, tone: Tone::Normal },
                Chip { label: lang.tr("Limits"), value: format!("{} / {} / {}", s.limit_physical, s.limit_mental, s.limit_social), fill: None, tone: Tone::Normal },
                Chip { label: lang.tr("Initiative"), value: format!("{} + {}d6", s.initiative, s.initiative_dice), fill: None, tone: Tone::Normal },
                Chip { label: lang.tr("Armor"), value: s.armor.to_string(), fill: None, tone: Tone::Normal },
            ]
            .into_iter()
            .chain(chummer_core::calendar::weeks(&self.doc).into_iter().max_by_key(|w| (w.year, w.week)).map(|w| Chip { label: lang.tr("Calendar"), value: w.label(), fill: None, tone: Tone::Normal }))
            .collect();
        };
        let points = |label: &str, (total, used): (i32, i32)| {
            let tone = if used > total {
                Tone::Error
            } else if used < total {
                Tone::Warning
            } else {
                Tone::Normal
            };
            let fill = if total > 0 { used as f32 / total as f32 } else { 1.0 };
            Chip { label: lang.tr(label), value: format!("{used} / {total}"), fill: Some(fill), tone }
        };
        let mut out = vec![points("Attributes", b.attribute_points), points("Special", b.special_points), points("Skills", b.skill_points)];
        if b.skill_group_points.0 > 0 {
            out.push(points("Skill Groups", b.skill_group_points));
        }
        out.push(points("Knowledge", b.knowledge_points));
        out.push(points("Contacts", b.contact_points));
        let karma_left = b.karma_left();
        let fill = |used: f64, total: f64| Some(if total > 0.0 { (used / total) as f32 } else { 1.0 });
        out.push(Chip {
            label: lang.tr("Karma"),
            value: lang.tr_fmt("{0} left", &[&karma_left]),
            fill: fill(b.karma.1 as f64, b.karma.0 as f64),
            tone: if karma_left < 0 { Tone::Error } else { Tone::Normal },
        });
        let nuyen_left = b.nuyen_left();
        out.push(Chip { label: lang.tr("Nuyen"), value: format::nuyen(nuyen_left), fill: fill(b.nuyen.1, b.nuyen.0), tone: if nuyen_left < 0.0 { Tone::Error } else { Tone::Normal } });
        out.push(Chip { label: lang.tr("Essence"), value: essence, fill: ess_fill, tone: Tone::Normal });
        out
    }

    /// A section's page: the guide's hint line above a tab page, or the
    /// Workspace's own Play, History and Review & Finish screens. Returns
    /// true if the character changed.
    #[allow(clippy::too_many_arguments)]
    pub fn ws_page(&mut self, ui: &mut egui::Ui, section: Section, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, roll: &mut Option<u32>, pops: &mut PopOuts) -> bool {
        let mut changed = false;
        self.pictures_sync(ui, status);
        // Leaving the item pages ends the visit ("Added since you opened
        // this page").
        if !matches!(section, Section::Gear(_) | Section::Page(Tab::Cyberware | Tab::Vehicles | Tab::StreetGear)) {
            self.ws_gear.visit = None;
        }
        match section {
            Section::Play => changed |= self.ws_play(ui, lang, status, pops),
            Section::Commlink => {
                if let Some((session, id, gm)) = self.comm_seat() {
                    self.comm.ui(ui, lang, &crate::workspace::commlink::Seat { session: &session, me: Some(&id), gm }, status);
                }
            }
            Section::History => {
                let ws = theme::ws(ui);
                let file = self.path();
                widgets::card_frame(&ws).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt("ws_history").auto_shrink([false, true]).show(ui, |ui| changed |= crate::history_ui::panel(ui, &mut self.doc, lang, file.as_deref()));
                });
            }
            Section::Review => {
                let tab = self.tab;
                self.page_hint(ui, lang, pdfs, status, tab, None, true);
            }
            Section::Page(_) | Section::Gear(_) => {
                let tab = match section {
                    Section::Gear(i) => {
                        self.gear_tab = i;
                        Tab::StreetGear
                    }
                    Section::Page(t) => t,
                    _ => unreachable!(),
                };
                if let Some(key) = crate::ruleset_ui::banner(ui, &self.doc, engine, lang, tab == Tab::Common) {
                    changed |= self.switch_settings(&key, status);
                }
                self.page_hint(ui, lang, pdfs, status, tab, matches!(section, Section::Gear(_)).then_some(self.gear_tab), false);
                // Item pages and the inline catalog (`ws_items`); the rest are `ws_tab_page`.
                match self.ws_items_page(ui, tab, engine, lang, pdfs, status) {
                    Some(c) => changed |= c,
                    None => match self.ws_catalog_page(tab) {
                        // A page whose Add button opens the catalog: the
                        // page stays, the catalog a drawer beside or under it.
                        Some(page) => {
                            let rect = ui.available_rect_before_wrap();
                            let clip = ui.clip_rect();
                            let rect = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right().min(clip.right()), rect.bottom().min(clip.bottom()).max(rect.top() + 200.0)));
                            changed |= self.ws_drawer(ui, rect, page, false, engine, lang, pdfs, status, |v, ui, r, _, status| {
                                let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
                                cu.set_clip_rect(r.intersect(ui.clip_rect()));
                                v.ws_tab_page(&mut cu, tab, engine, lang, pdfs, status, roll)
                            });
                            ui.allocate_rect(rect, egui::Sense::hover());
                        }
                        None => changed |= self.ws_tab_page(ui, tab, engine, lang, pdfs, status, roll),
                    },
                }
            }
            _ => {}
        }
        changed
    }

    /// Inspector: every creation issue, and Finish creation.
    pub fn ws_issues(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        // Issues wrap, so long ones do not widen the inspector.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        self.issue_list(ui, lang);
        ui.add_space(6.0);
        if !self.ignore_creation && self.issues.iter().any(Issue::is_error) {
            ui.label(RichText::new(lang.tr("Fix the problems in red to finish creation.")).size(11.5).color(ws.muted));
        }
        let mut ignore = self.ignore_creation;
        if self.finish_button(ui, lang, &mut ignore, 26.0) {
            self.confirm_finish = true;
        }
        self.ignore_creation = ignore;
    }

    /// Finish creation, with the GM's switch to ignore the creation rules
    /// in it; true when clicked.
    pub(crate) fn finish_button(&self, ui: &mut egui::Ui, lang: &Language, ignore: &mut bool, height: f32) -> bool {
        let ok = *ignore || !self.issues.iter().any(Issue::is_error);
        let mut parts = Vec::new();
        if self.may_ignore_creation() {
            parts.push(widgets::InbuiltSwitch {
                on: ignore,
                glyph: icons::PROHIBIT,
                tip: lang.tr("Ignore the creation rules: finish whatever is in red, and keep all the karma and nuyen left (the GM allowed it). Only for finishing: the rules apply again after it. The history says so."),
                usable: true,
            });
        }
        let r = widgets::split_button(ui, icons::CHECK, &lang.tr("Finish creation"), ok, &mut parts, height);
        let r = if ok { r } else { r.on_hover_text(lang.tr("Fix the problems above first")) };
        ok && r.clicked()
    }

    /// Whether an item is open in the item pane.
    pub fn ws_has_item(&self) -> bool {
        self.ws_inspector_has_item()
    }

    pub fn ws_close_item(&mut self) {
        self.ws_inspector_close();
    }

    /// Inspector: the selected item (`ws_inspector`), or the catalog's
    /// selected record.
    pub fn ws_item(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        self.ws_inspector(ui, engine, lang, pdfs, status)
    }

    /// Inspector: the Karma Summary in creation, Other Info and Spell
    /// Defense in career.
    pub fn ws_summary(&mut self, ui: &mut egui::Ui, lang: &Language, roll: &mut Option<u32>) -> bool {
        let mut changed = false;
        match self.budget.clone() {
            Some(b) => {
                // Spent / available, as in the budget strip; red when over.
                ui.spacing_mut().item_spacing.y = 0.0;
                let row = |ui: &mut egui::Ui, label: &str, (total, used): (i32, i32)| {
                    let ws = theme::ws(ui);
                    let color = if used > total { ws.error } else if used < total { ws.accent } else { ws.text };
                    widgets::stat_row_color(ui, &lang.tr(label), &format!("{used} / {total}"), color);
                };
                row(ui, "Karma", b.karma);
                row(ui, "Attribute Points", b.attribute_points);
                row(ui, "Special Points", b.special_points);
                row(ui, "Skill Points", b.skill_points);
                if b.skill_group_points.0 > 0 || b.skill_group_points.1 > 0 {
                    row(ui, "Skill Group Points", b.skill_group_points);
                }
                row(ui, "Knowledge Points", b.knowledge_points);
                row(ui, "Contact Points", b.contact_points);
                if b.free_spells.0 > 0 {
                    row(ui, "Free Spells", b.free_spells);
                }
                ui.add_space(6.0);
                row(ui, "Positive Qualities", (b.quality_limit, b.positive_quality_karma));
                row(ui, "Negative Qualities", (b.quality_limit, b.negative_quality_karma));
                ui.add_space(6.0);
                widgets::stat_row(ui, &lang.tr("Nuyen left"), &format::nuyen(b.nuyen_left()), b.nuyen_left() > 0.0);
            }
            None => {
                self.ws_stats(ui, lang);
                ui.add_space(6.0);
                if widgets::fold_line(ui, egui::Id::new("ws_spell_defense"), &lang.s("String_SpellDefense")) {
                    changed |= self.spell_defense(ui, lang);
                }
                let _ = roll;
            }
        }
        changed
    }

    /// Inspector, career: the derived values in labelled groups, labels
    /// left and values right-aligned on the panel's full width.
    fn ws_stats(&self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let s = &self.sheet;
        let dice = |base: i32, d: i32| format!("{base} + {d}d6");
        let mut groups: Vec<(String, Vec<(String, String)>)> = vec![
            (
                lang.tr("Condition"),
                vec![
                    (lang.tr("Physical CM"), s.physical_cm.to_string()),
                    (lang.tr("Stun CM"), s.stun_cm.to_string()),
                    (lang.tr("Armor"), s.armor.to_string()),
                    (lang.tr("Essence"), format::essence(s.essence, self.rules.essence_decimals)),
                ],
            ),
            (
                lang.tr("Initiative"),
                vec![
                    (lang.tr("Physical"), dice(s.initiative, s.initiative_dice)),
                    (lang.tr("Matrix cold-sim"), dice(s.matrix_cold_initiative, s.matrix_cold_dice)),
                    (lang.tr("Matrix hot-sim"), dice(s.matrix_hot_initiative, s.matrix_hot_dice)),
                ],
            ),
            (lang.tr("Limits"), vec![(lang.tr("Physical"), s.limit_physical.to_string()), (lang.tr("Mental"), s.limit_mental.to_string()), (lang.tr("Social"), s.limit_social.to_string())]),
            (
                lang.tr("Other"),
                vec![
                    (lang.tr("Composure"), s.composure.to_string()),
                    (lang.tr("Judge Intentions"), s.judge_intentions.to_string()),
                    (lang.tr("Lift and Carry"), s.lift_carry.to_string()),
                    (lang.tr("Memory"), s.memory.to_string()),
                ],
            ),
        ];
        if self.doc.mag_enabled() {
            groups[1].1.insert(1, (lang.tr("Astral"), dice(s.astral_initiative, s.astral_initiative_dice)));
            groups[2].1.push((lang.tr("Astral"), s.limit_astral.to_string()));
        }
        for (n, (caption, rows)) in groups.iter().enumerate() {
            if n > 0 {
                ui.add_space(8.0);
            }
            ui.label(widgets::overline(caption, &ws));
            ui.spacing_mut().item_spacing.y = 0.0;
            for (label, value) in rows {
                widgets::stat_row(ui, label, value, false);
            }
            ui.spacing_mut().item_spacing.y = 4.0;
        }
    }

    /// Inspector: this session's changes (the inspector scrolls; a
    /// nested scroll area would widen the side panel every frame).
    pub fn ws_history(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        // Long entries wrap instead of widening the inspector.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        crate::history_ui::panel(ui, &mut self.doc, lang, None)
    }

    /// The character's items, for the palette.
    pub fn ws_items(&self, lang: &Language) -> Vec<ItemRef> {
        let mut out = Vec::new();
        for (sec, section) in ITEM_SECTIONS {
            for el in self.doc.items(sec.container, sec.item) {
                let guid = el.get("guid");
                if guid.is_empty() {
                    continue;
                }
                out.push(ItemRef { name: super::display_name(sec, el, lang), list: lang.tr(sec.label), section: *section, guid });
            }
        }
        out
    }

    /// Go to an item: its section, and its editor in the inspector (a
    /// contact opens in the Relationships tab).
    pub fn ws_show_item(&mut self, section: Section, guid: &str) {
        self.ws_go(section);
        if section == Section::Page(Tab::Relationships) {
            self.relationships.show_contact(guid);
        } else if chummer_core::items::edit::find(&self.doc, guid).is_some_and(chummer_core::items::edit::is_item) {
            self.ws_open_details(guid);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn initials() {
        assert_eq!(super::initials("Apex"), "AP");
        assert_eq!(super::initials("Davis Jones"), "DJ");
        assert_eq!(super::initials("  "), "");
    }
}
