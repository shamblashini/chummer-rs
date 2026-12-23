//! One open character: its tabs and the stats sidebar.

use std::path::PathBuf;
use std::sync::Arc;

use chummer_core::attributes;
use chummer_core::calc::{self, Rules, Sheet};
use chummer_core::character::Character;
use chummer_core::engine::Engine;
use chummer_core::format;
use chummer_core::lang::Language;
use chummer_core::sections::{self, Section};
use chummer_core::tree::Entry;
use chummer_core::sources::SourcebookLibrary;

use chummer_core::career;
use chummer_core::chargen;
use chummer_core::command::Command;
use chummer_core::data;
use chummer_core::settings::CharacterSettings;

use crate::doc::Doc;
use crate::pdf_ui::Status;
use crate::workspace::widgets::{self, Look};
use crate::workspace::{dialog, icons};
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

// Creation issues and guided creation; child modules so they can use the
// view's state.
#[path = "guide_ui.rs"]
mod guide_ui;
#[path = "issues_ui.rs"]
mod issues_ui;
pub use guide_ui::{guided_offer, guided_preference, paint_step_mark, save_guided_preference};
// The Workspace layout's access to the view (`crate::workspace`).
#[path = "workspace/pictures.rs"]
pub(crate) mod pictures;
#[path = "workspace/character.rs"]
pub(crate) mod workspace;
// The Workspace's Play screen ("At the table").
#[path = "workspace/biodrones.rs"]
mod biodrones;
#[path = "workspace/play.rs"]
pub(crate) mod play;
// The Workspace's item pages, inline catalog and item inspector.
#[path = "workspace/items.rs"]
pub(crate) mod ws_items;
#[path = "workspace/catalog.rs"]
pub(crate) mod ws_catalog;
#[path = "workspace/inventory.rs"]
pub(crate) mod ws_inventory;
#[path = "workspace/inspector.rs"]
pub(crate) mod ws_inspector;

/// The character tabs, in Chummer5a's order (CharacterCareer.Designer.cs).
/// Magic, resonance and critter tabs only show when the character has
/// them, like in Chummer; see [`CharacterView::visible`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    Common,
    Skills,
    Limits,
    MartialArts,
    Magician,
    Adept,
    Technomancer,
    AdvancedPrograms,
    Critter,
    Initiation,
    Cyberware,
    StreetGear,
    Vehicles,
    CharacterInfo,
    Karma,
    Calendar,
    Notes,
    Improvements,
    Relationships,
}

pub(crate) const TABS: &[(Tab, &str)] = &[
    (Tab::Common, "Common"),
    (Tab::Skills, "Skills"),
    (Tab::Limits, "Limits"),
    (Tab::MartialArts, "Martial Arts"),
    (Tab::Magician, "Spells & Spirits"),
    (Tab::Adept, "Adept Powers"),
    (Tab::Technomancer, "Complex Forms & Sprites"),
    (Tab::AdvancedPrograms, "Advanced Programs"),
    (Tab::Critter, "Critter Powers"),
    (Tab::Initiation, "Initiation"),
    (Tab::Cyberware, "Cyberware & Bioware"),
    (Tab::StreetGear, "Street Gear"),
    (Tab::Vehicles, "Vehicles & Drones"),
    (Tab::CharacterInfo, "Character Info"),
    (Tab::Karma, "Karma & Nuyen"),
    (Tab::Calendar, "Calendar"),
    (Tab::Notes, "Game Notes"),
    (Tab::Improvements, "Improvements"),
    (Tab::Relationships, "Relationships"),
];

/// Street Gear sub-tabs: Gear, Clothing & Armor, Weapons, Drugs, Lifestyles.
const STREET_GEAR: [(&str, Option<Section>); 5] = [
    ("Gear", Some(sections::GEAR)),
    ("Clothing & Armor", Some(sections::ARMOR)),
    ("Weapons", Some(sections::WEAPONS)),
    ("Drugs", None),
    ("Lifestyles", Some(sections::LIFESTYLES)),
];

/// The Sell dialog's item and the share of its value asked.
#[derive(Debug, Clone)]
pub(crate) struct SellAsk {
    pub guid: String,
    pub name: String,
    /// Of its value, in percent.
    pub percent: f64,
}

pub struct CharacterView {
    /// The character; changed only through commands (`Doc::apply`).
    doc: Doc,
    /// The settings preset key `rules`, `store` and `settings` are for.
    settings_key: String,
    /// `Session::revision` the sheet was computed for.
    seen_revision: u64,
    /// Game data with the character's custom data applied.
    store: Arc<chummer_core::data::DataStore>,
    pub sheet: Sheet,
    pub rules: Rules,
    tab: Tab,
    skill_filter: String,
    only_rated: bool,
    /// (container, guid, name) of an item waiting for removal confirmation.
    confirm_remove: Option<(String, String, String)>,
    /// Career: the Sell dialog, while open.
    sell_ask: Option<SellAsk>,
    /// "Holds items…": (gear guid, its name, the capacity typed; 0: no
    /// limit), while its dialog is open.
    pub(crate) holds_ask: Option<(String, String, i32)>,
    /// The item whose data a dialog shows ("All data…").
    data_ask: Option<String>,
    /// An item asked to be pinned to a board (the app takes it).
    pin_request: Option<crate::gm_screen::boards::PinCard>,
    /// An item to take back to the GM's stash: (guid, name).
    stash_request: Option<crate::gm_screen::stash::DragStash>,
    /// What the player sees for a hidden thing, being written: (list,
    /// guid, name, text).
    hint_ask: Option<(String, String, String, String)>,
    /// Creation-mode budget, recomputed with the sheet.
    budget: Option<chargen::Budget>,
    /// Creation issues (`chargen::issues`), recomputed with the budget.
    issues: Vec<chargen::issues::Issue>,
    /// The availability limit for adding while creating, and its sources.
    pub(crate) avail_limit: Option<chargen::issues::AvailLimit>,
    /// Issue hint lines closed until their issues change.
    dismissed: issues_ui::Dismissed,
    /// Guided creation, when on.
    guide: Option<guide_ui::Guide>,
    /// "Hide guide" was clicked; the app turns the preference off.
    guide_hidden: bool,
    settings: Option<CharacterSettings>,
    confirm_finish: bool,
    /// Finish creation whatever its rules say (this once, the GM's
    /// switch by the button).
    ignore_creation: bool,
    new_kno: (String, String, bool),
    relationships: crate::relationships_ui::RelationshipsPanel,
    /// Life module picker: (stage, module id, version id).
    life: (String, String, String),
    action: Option<CareerAction>,
    /// Manual ledger entry: (karma?, amount, reason).
    manual: (bool, f64, String),
    initiation: career::InitiationOptions,
    // Magic, lifestyle and drug editors (magic_ui, drug_ui).
    magic_editor: crate::magic_ui::MagicEditor,
    drug_builder: crate::drug_ui::DrugBuilder,
    custom_improvements: crate::improvement_ui::ImprovementsPanel,
    // GM tools (gm_ui): PACKS kits and the custom spell designer.
    packs: crate::gm_ui::PacksWindow,
    spell_designer: crate::gm_ui::SpellDesigner,
    /// "Change Priority Selection" / "Change Metatype", while open.
    change_metatype: Option<crate::metatype_ui::ChangeDialog>,
    /// Item detail pane: (selected item guid, editor).
    item_editor: Option<(String, crate::item_editor::ItemEditor)>,
    /// Counterspelling dice added to the spell defense pools; not saved
    /// (Chummer's `CurrentCounterspellingDice`).
    counterspelling: i32,
    /// Street Gear sub-tab, an index into `STREET_GEAR`.
    gear_tab: usize,
    /// Character Info sub-tab: the text field shown.
    info_text: &'static str,
    /// The campaign member this tab edits (`gm_screen`), if any.
    pub campaign_member: Option<chummer_core::campaign::MemberId>,
    /// Names the tab for the Workspace (`workspace::DocKey`).
    ws_id: u64,
    /// The Workspace's Play screen: rolls, initiative, ammunition choices.
    play: play::PlayState,
    /// Items whose weapon is missing ([`CharacterView::natural_weapon_notice`]).
    no_weapon: crate::memo::Memo<(), Vec<(String, String)>>,
    /// The Workspace pages' own state (selection, ledger filter).
    ws_build: workspace::build::State,
    /// The Workspace's item pages: the inline catalog and item inspector.
    ws_gear: ws_items::GearState,
    /// The commlink page's (a campaign character).
    comm: crate::workspace::commlink::Messenger,
    /// Character Info's pictures.
    pictures: pictures::State,
    /// Career upgrade costs (each takes a whole sheet; see
    /// [`CharacterView::career_costs`]).
    career_costs: crate::memo::Memo<(), Arc<career::SkillCosts>>,
    /// Weapon stats by (guid, with the character's house rules).
    weapon_stats: crate::memo::Memo<(String, bool), chummer_core::items::weapon::WeaponStats>,
    /// Suggested specializations by skill guid, as (value, label).
    pub(crate) spec_suggestions: crate::memo::Memo<String, Arc<Vec<(String, String)>>>,
    /// Which window the dialogs below show in (a pop-out's, when opened
    /// from it).
    ws_dialogs: crate::workspace::popout::DialogHome,
}

/// A skill's pool as Chummer's `DisplayPool` shows it: "7 (9)" when a
/// specialization applies, the specialized pool in brackets.
pub(crate) fn skill_pool_text(s: &chummer_core::calc::SkillValues) -> String {
    if !s.specs.is_empty() && s.spec_bonus > 0 {
        format!("{} ({})", s.pool, s.pool + s.spec_bonus)
    } else {
        s.pool.to_string()
    }
}

/// A career-mode purchase chosen while drawing, run afterwards (it needs
/// the engine and may fail with "not enough karma").
#[derive(Debug, Clone)]
enum CareerAction {
    RaiseAttribute(String),
    RaiseSkill(String),
    RaiseGroup(String),
    Specialize(String, String),
    LearnKnowledge(String, String),
    Undo(String),
    Initiate(career::InitiationOptions),
    RemoveQuality(String),
    /// A quality's level (guid, level): in career mode levels cost karma.
    SetQualityLevel(String, i32),
}

impl CareerAction {
    fn command(&self) -> Command {
        match self.clone() {
            CareerAction::RaiseAttribute(attribute) => Command::RaiseAttribute { attribute },
            CareerAction::RaiseSkill(skill) => Command::RaiseSkill { skill },
            CareerAction::RaiseGroup(group) => Command::RaiseSkillGroup { group },
            CareerAction::Specialize(skill, name) => Command::BuySpecialization { skill, name },
            CareerAction::LearnKnowledge(name, kind) => Command::LearnKnowledgeSkill { name, kind },
            CareerAction::Undo(entry) => Command::UndoExpense { entry },
            CareerAction::Initiate(options) => Command::Initiate { options },
            CareerAction::RemoveQuality(guid) => Command::RemoveItem { container: "qualities".into(), guid },
            CareerAction::SetQualityLevel(guid, level) => Command::SetQualityLevel { guid, level },
        }
    }
}


impl Tab {
    /// `--tab` argument: a tab label prefix ("skills", "street"), or one of
    /// the names of chummer-rs's older tabs.
    pub fn parse(s: &str) -> Option<Tab> {
        let s = s.to_ascii_lowercase().replace(['-', '_', ' ', '&'], "");
        let old = match s.as_str() {
            "info" => Some(Tab::CharacterInfo),
            "attributes" | "qualities" => Some(Tab::Common),
            "magic" | "spells" => Some(Tab::Magician),
            "equipment" | "gear" => Some(Tab::StreetGear),
            "contacts" => Some(Tab::Relationships),
            "log" => Some(Tab::Karma),
            "notes" => Some(Tab::Notes),
            _ => None,
        };
        old.or_else(|| TABS.iter().find(|(_, label)| label.to_ascii_lowercase().replace([' ', '&'], "").starts_with(&s)).map(|(t, _)| *t))
    }
}

/// The game data the pages read on their first visit, parsed and indexed
/// on another thread when a character opens (`DataStore::warm`): the
/// item pages look every row's record up (`edit::with_record`), and
/// Relationships lists the contact choices and every metatype and critter.
/// Otherwise the first visit parses a file of up to 1 MB in its frame.
const WARM_INDEXES: &[(&str, &str, &str)] = &[
    ("gear.xml", "gears", "gear"),
    ("cyberware.xml", "cyberwares", "cyberware"),
    ("bioware.xml", "biowares", "bioware"),
    ("armor.xml", "armors", "armor"),
    ("armor.xml", "mods", "mod"),
    ("weapons.xml", "weapons", "weapon"),
    ("weapons.xml", "accessories", "accessory"),
    ("vehicles.xml", "vehicles", "vehicle"),
    ("vehicles.xml", "mods", "mod"),
    ("lifestyles.xml", "lifestyles", "lifestyle"),
];
const WARM_DOCS: &[&str] = &["contacts.xml", "metatypes.xml", "critters.xml"];

/// Of the stock data (`data::shared_store`, without custom data): the
/// weapons `weapon::stats` reads (the Play page's weapon cards).
const WARM_SHARED: &str = "weapons.xml";

fn warm_data(store: &Arc<chummer_core::data::DataStore>) {
    store.warm(WARM_DOCS, WARM_INDEXES);
    static SHARED: std::sync::Once = std::sync::Once::new();
    SHARED.call_once(|| {
        let job = || {
            let _ = chummer_core::data::shared_store().map(|s| s.doc(WARM_SHARED));
        };
        let _ = std::thread::Builder::new().name("warm stock data".into()).spawn(job);
    });
}

impl CharacterView {
    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    /// Whether "Hide guide" was clicked since the last call.
    pub fn take_guide_hidden(&mut self) -> bool {
        std::mem::take(&mut self.guide_hidden)
    }

    pub fn open_packs(&mut self, mode: crate::gm_ui::PacksMode) {
        self.packs.open(mode);
    }

    /// Waits until the game data the pages read is loaded ([`WARM_DOCS`]),
    /// as it is a moment after a character opens.
    #[cfg(test)]
    pub(crate) fn wait_warm(&self) {
        self.store.wait_warm();
        // Waits for the parse when it runs (`DataStore::doc`).
        let _ = chummer_core::data::shared_store().map(|s| s.doc(WARM_SHARED));
    }

    pub fn new(ch: Character, engine: &Arc<Engine>) -> Self {
        CharacterView::from_doc(Doc::new(ch, engine.clone()), engine)
    }

    /// A tab for an open document (a campaign member lent by the GM
    /// screen, with its history).
    pub fn from_doc(doc: Doc, engine: &Arc<Engine>) -> Self {
        let rules = engine.rules_for(&doc);
        let store = engine.store_for_character(&doc);
        warm_data(&store);
        let sheet = calc::compute(&doc, &rules, Some(&store), Some(&engine.catalog));
        let settings_key = doc.field("settings");
        let settings = engine.settings().resolve_for(&doc).cloned();
        let mut v = CharacterView {
            settings_key,
            seen_revision: doc.revision(),
            store,
            doc,
            sheet,
            rules,
            tab: Tab::Common,
            skill_filter: String::new(),
            only_rated: false,
            confirm_remove: None,
            sell_ask: None,
            holds_ask: None,
            data_ask: None,
            pin_request: None,
            stash_request: None,
            hint_ask: None,
            budget: None,
            issues: Vec::new(),
            avail_limit: None,
            dismissed: Default::default(),
            guide: None,
            guide_hidden: false,
            settings,
            confirm_finish: false,
            ignore_creation: false,
            new_kno: (String::new(), "Academic".into(), false),
            relationships: Default::default(),
            life: (String::new(), String::new(), String::new()),
            action: None,
            manual: (true, 0.0, String::new()),
            initiation: career::InitiationOptions::default(),
            magic_editor: Default::default(),
            drug_builder: Default::default(),
            custom_improvements: Default::default(),
            packs: Default::default(),
            spell_designer: Default::default(),
            change_metatype: None,
            item_editor: None,
            counterspelling: 0,
            gear_tab: 0,
            info_text: "description",
            campaign_member: None,
            ws_id: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
            play: Default::default(),
            no_weapon: Default::default(),
            ws_build: Default::default(),
            ws_gear: Default::default(),
            comm: Default::default(),
            pictures: Default::default(),
            career_costs: Default::default(),
            weapon_stats: Default::default(),
            spec_suggestions: Default::default(),
            ws_dialogs: Default::default(),
        };
        v.refresh_budget();
        v.set_guided(guided_preference());
        v
    }

    fn refresh_budget(&mut self) {
        let _s = crate::trace::span("budget + issues");
        match (&self.settings, self.doc.created) {
            (Some(st), false) => {
                let b = chargen::budget_with(&self.doc, &self.sheet, &self.rules, st, Some(&self.store));
                self.issues = chargen::issues::issues(&self.doc, &b, &self.sheet, st, Some(&self.store));
                self.avail_limit = Some(chargen::issues::avail_limit(&self.doc, st, Some(&self.store)));
                self.budget = Some(b);
            }
            _ => {
                self.budget = None;
                self.avail_limit = None;
                self.issues.clear();
            }
        }
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.doc.file.clone()
    }

    /// The character, read-only; changes go through [`CharacterView::apply`].
    pub fn ch(&self) -> &Character {
        self.doc.ch()
    }

    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    /// For the GM screen's edits to a member open in this tab; the sheet
    /// follows on the next frame (the session's revision changes).
    pub fn doc_mut(&mut self) -> &mut Doc {
        self.career_costs.clear();
        self.weapon_stats.clear();
        self.spec_suggestions.clear();
        self.play_memo_clear();
        &mut self.doc
    }

    /// Career upgrade costs of attributes, skills, groups and
    /// specializations, worked out once per revision of the character
    /// (asking `career::skill_upgrade_karma_cost` for every row of a
    /// page computed a sheet per row, every frame).
    pub(crate) fn career_costs(&self, engine: &Engine) -> Arc<career::SkillCosts> {
        self.career_costs.get(self.doc.revision(), (), || Arc::new(crate::trace::time("career costs", || career::SkillCosts::new(engine, &self.doc))))
    }

    /// A weapon's final stats, once per revision: with the character's
    /// house rules and ranges (`full`), or Chummer's defaults
    /// (`weapon::stats`).
    pub(crate) fn weapon_stats(&self, w: &Element, full: bool) -> chummer_core::items::weapon::WeaponStats {
        use chummer_core::items::weapon;
        let work = || {
            crate::trace::time("weapon stats", || {
                if full {
                    let rules = self.settings.as_ref().map(weapon::WeaponRules::from_settings).unwrap_or_default();
                    weapon::stats_with(&self.doc, &self.sheet, Some(&self.store), w, &rules)
                } else {
                    weapon::stats(&self.doc, &self.sheet, w)
                }
            })
        };
        let guid = w.get("guid");
        if guid.is_empty() {
            return work();
        }
        // Keyed by the revision the sheet is for: within the frame of a
        // change the sheet is still the old one.
        self.weapon_stats.get(self.seen_revision, (guid, full), work)
    }

    /// Close the tab, keeping the document.
    pub fn into_doc(self) -> Doc {
        self.doc
    }

    /// Edit → Undo. Returns what was undone.
    pub fn undo(&mut self, engine: &Engine) -> Option<String> {
        let r = self.doc.undo();
        self.recompute(engine);
        r
    }

    pub fn redo(&mut self, engine: &Engine) -> Option<String> {
        let r = self.doc.redo();
        self.recompute(engine);
        r
    }

    /// Put the character back as it was when it opened (one change).
    pub fn ws_restore_opened(&mut self, engine: &Engine) -> bool {
        let changed = self.doc.restore_opened();
        if changed {
            self.recompute(engine);
        }
        changed
    }

    /// A background save of this character (`Doc::save_job`) to `path`
    /// succeeded.
    pub fn doc_saved(&mut self, path: &std::path::Path, revision: u64) {
        self.doc.saved(path, revision);
    }

    /// Re-resolve the character's preset, e.g. after the settings library
    /// was reloaded.
    pub fn refresh_settings(&mut self, engine: &Engine) {
        self.settings_key = self.doc.field("settings");
        self.rules = engine.rules_for(&self.doc);
        self.store = engine.store_for_character(&self.doc);
        warm_data(&self.store);
        self.settings = engine.settings().resolve_for(&self.doc).cloned();
        self.recompute(engine);
    }

    /// Chummer's "Change Settings File": use another preset.
    fn switch_settings(&mut self, key: &str, status: &mut Status) -> bool {
        self.doc.run(Command::SwitchSettings { key: key.to_owned() }, status).is_some()
    }

    /// The sheet and budgets for the character as it is now. Essence loss
    /// is refreshed by the commands themselves (`command::apply`).
    fn recompute(&mut self, engine: &Engine) {
        self.seen_revision = self.doc.revision();
        // Settings may have changed without a new revision.
        self.career_costs.clear();
        self.weapon_stats.clear();
        self.spec_suggestions.clear();
        if self.doc.field("settings") != self.settings_key {
            // Switched (or undone back to) another preset.
            self.refresh_settings(engine);
            return;
        }
        self.sheet = crate::trace::time("recompute (calc::compute)", || calc::compute(&self.doc, &self.rules, Some(&self.store), Some(&engine.catalog)));
        self.refresh_budget();
    }

    /// Whether a tab shows for this character. Like Chummer, the magic,
    /// resonance and critter tabs follow the character's flags; a tab also
    /// shows while the character has items it lists, so nothing becomes
    /// unreachable.
    pub fn visible(&self, tab: Tab) -> bool {
        let ch = &self.doc;
        let has = |s: &Section| !ch.items(s.container, s.item).is_empty();
        match tab {
            Tab::Magician => (ch.mag_enabled() && ch.is_magician()) || has(&sections::SPELLS) || (has(&sections::SPIRITS) && !ch.res_enabled()),
            Tab::Adept => (ch.mag_enabled() && ch.is_adept()) || has(&sections::POWERS),
            Tab::Technomancer => ch.res_enabled() || has(&sections::COMPLEX_FORMS),
            Tab::AdvancedPrograms => ch.advanced_programs_enabled() || has(&sections::AI_PROGRAMS),
            Tab::Critter => ch.flag("critter") || has(&sections::CRITTER_POWERS),
            Tab::Initiation => ch.mag_enabled() || ch.res_enabled() || has(&sections::METAMAGICS),
            Tab::Karma => ch.created || !career::entries(ch).is_empty(),
            Tab::Calendar | Tab::Notes => ch.created,
            Tab::Improvements => ch.created || !chummer_core::custom_improvement::listed(ch).is_empty(),
            _ => true,
        }
    }

    /// Start of a frame: take what arrived for an online character, and
    /// leave a tab the character no longer has. Returns true if the
    /// character changed.
    fn begin_frame(&mut self) -> bool {
        // An online character takes what arrived from the campaign.
        let changed = self.doc.refresh();
        if !self.visible(self.tab) {
            self.tab = Tab::Common;
        }
        changed
    }

    /// End of a frame: the dialogs, a career purchase picked while
    /// drawing, and the sheet and budgets after a change.
    fn end_frame(&mut self, ctx: &egui::Context, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status, mut changed: bool) {
        if self.ws_dialogs.here(ctx) {
            changed |= self.frame_dialogs(ctx, engine, lang, pdfs, status);
        }
        self.finish_frame(engine, status, changed);
    }

    /// The dialogs (in the window `ctx` draws). Returns true if the
    /// character changed.
    fn frame_dialogs(&mut self, ctx: &egui::Context, engine: &Arc<Engine>, lang: &Language, _pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let mut changed = self.confirm_dialog(ctx, lang);
        changed |= self.sell_dialog(ctx, lang, status);
        changed |= self.hint_dialog(ctx, lang, status);
        changed |= self.holds_dialog(ctx, lang, status);
        self.data_dialog(ctx, lang);
        changed |= self.drug_builder.window(ctx, &mut self.doc, &self.store, lang, status);
        changed |= self.custom_improvements.window(ctx, &mut self.doc, &self.store, self.settings.as_ref(), lang);
        changed |= self.packs.window(ctx, &mut self.doc, &self.store, self.settings.as_ref(), &self.sheet, lang, status);
        changed |= self.spell_designer.window(ctx, &mut self.doc, engine, &self.store, lang, status);
        changed |= self.change_metatype_dialog(ctx, engine, lang, status);
        changed |= self.finish_dialog(ctx, lang);
        changed
    }

    /// A career purchase picked while drawing, and the sheet and budgets
    /// after a change.
    fn finish_frame(&mut self, engine: &Arc<Engine>, status: &mut Status, mut changed: bool) {
        if let Some(a) = self.action.take() {
            changed |= self.run_action(a, status);
        }
        if changed || self.doc.revision() != self.seen_revision {
            self.recompute(engine);
        }
    }

    // ----- right-hand panel -----

    /// Chummer's Spell Defense: each pool, with the counterspelling dice
    /// added after an arrow.
    fn spell_defense(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let ws = crate::theme::ws(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang.s("Label_CounterspellingDice")).size(12.0).color(ws.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::workspace::widgets::num_stepper(ui, "counterspelling", &mut self.counterspelling, 0, 100, &lang.tr("Fewer dice"), &lang.tr("More dice"));
            });
        });
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (key, pool) in chummer_core::calc::spell_defense(&self.doc, &self.sheet) {
            let text = if self.counterspelling == 0 { pool.to_string() } else { format!("{pool} → {}", pool + self.counterspelling) };
            crate::workspace::widgets::stat_row(ui, &lang.s(key), &text, self.counterspelling > 0);
        }
        false
    }

    // ----- tabs -----

    /// Confirmation dialog for item removal. Returns true if an item went.
    fn confirm_dialog(&mut self, ctx: &egui::Context, lang: &Language) -> bool {
        let Some((container, guid, name)) = self.confirm_remove.clone() else { return false };
        let mut choice = None;
        dialog::modal(ctx, "confirm_remove", 420.0, |ui| {
            dialog::heading(ui, &lang.tr("Remove item"));
            ui.label(lang.tr_fmt("Remove {0}? Its improvements are removed too. This cannot be undone.", &[&name]));
            dialog::buttons(ui, |ui| {
                if widgets::button(ui, Some(icons::TRASH), &lang.tr("Remove"), Look::Danger, 26.0).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(yes) => {
                self.confirm_remove = None;
                if yes && container == "qualities" && self.doc.created {
                    // Career mode: buying off a negative quality costs karma.
                    self.action = Some(CareerAction::RemoveQuality(guid));
                    return false;
                }
                // No container: an item inside another (the Workspace inventory).
                yes && self.doc.set(if container.is_empty() { Command::DeleteItem { guid } } else { Command::RemoveItem { container, guid } })
            }
            None => false,
        }
    }

    /// Career: sell an item for a part of its value (the ⋯ menu's
    /// Sell…). Returns true if it was sold.
    fn sell_dialog(&mut self, ctx: &egui::Context, lang: &Language, status: &mut Status) -> bool {
        let Some(mut ask) = self.sell_ask.clone() else { return false };
        let full = chummer_core::items::edit::sale_value(&self.doc, &self.store, &ask.guid, 1.0);
        let mut choice = None;
        dialog::modal(ctx, "sell_item", 420.0, |ui| {
            let ws = crate::theme::ws(ui);
            dialog::heading(ui, &lang.tr_fmt("Sell {0}", &[&ask.name]));
            dialog::note(ui, lang.tr("Used gear sells for part of its price. The money goes to the nuyen log."));
            ui.add_space(6.0);
            const PERCENTS: [f64; 4] = [100.0, 75.0, 50.0, 25.0];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let labels: Vec<String> = PERCENTS.iter().map(|p| format!("{p} %")).collect();
                let items: Vec<(&str, &str)> = labels.iter().map(|l| (l.as_str(), "")).collect();
                let at = PERCENTS.iter().position(|p| (*p - ask.percent).abs() < 0.01).unwrap_or(usize::MAX);
                if let Some(i) = widgets::segmented(ui, &items, at, 26.0) {
                    ask.percent = PERCENTS[i];
                }
                ui.label(egui::RichText::new(lang.tr("Other")).size(12.0).color(ws.muted));
                ui.add(egui::DragValue::new(&mut ask.percent).range(0.0..=100.0).speed(1.0).suffix(" %").max_decimals(1));
            });
            ui.add_space(6.0);
            let get = full * ask.percent / 100.0;
            widgets::stat_row(ui, &lang.tr("You get"), &chummer_core::format::nuyen(get), true);
            widgets::stat_row(ui, &lang.tr("Its value"), &chummer_core::format::nuyen(full), false);
            dialog::buttons(ui, |ui| {
                if widgets::button(ui, Some(icons::COINS), &lang.tr_fmt("Sell for {0}", &[&chummer_core::format::nuyen(get)]), Look::Primary, 26.0).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    choice = Some(false);
                }
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                choice = Some(false);
            }
        });
        match choice {
            Some(true) => {
                self.sell_ask = None;
                match self.doc.run(Command::SellItem { guid: ask.guid, fraction: ask.percent / 100.0 }, status) {
                    Some(r) => {
                        *status = r.message.map(|m| (m, false));
                        true
                    }
                    None => false,
                }
            }
            Some(false) => {
                self.sell_ask = None;
                false
            }
            None => {
                self.sell_ask = Some(ask);
                false
            }
        }
    }

    /// "What the player sees…" (a hidden row's menu): the words their
    /// breakdowns have in its place.
    fn hint_dialog(&mut self, ctx: &egui::Context, lang: &Language, status: &mut Status) -> bool {
        let Some((list, guid, name, mut text)) = self.hint_ask.take() else { return false };
        let mut choice = None;
        dialog::modal(ctx, "hidden_hint", 420.0, |ui| {
            dialog::heading(ui, &lang.tr_fmt("What the player sees for {0}", &[&name]));
            dialog::note(ui, lang.tr("Their numbers are the true ones. Where one is worked out, these words stand for it. Left empty, it says Unknown."));
            ui.add_space(6.0);
            let field = dialog::text_input(ui, &mut text, &lang.tr("An itch behind the left ear"), ui.available_width());
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                choice = Some(true);
            }
            dialog::buttons(ui, |ui| {
                if dialog::button(ui, &lang.tr("Done"), true).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => self.doc.run(Command::SetHidden { container: list, guid, hidden: Some(text) }, status).is_some(),
            Some(false) => false,
            None => {
                self.hint_ask = Some((list, guid, name, text));
                false
            }
        }
    }

    /// The GM's stash (nobody's: items only).
    pub(crate) fn is_stash(&self) -> bool {
        self.campaign_member == Some(chummer_core::campaign::STASH)
    }

    /// Asks what the player sees in place of a hidden thing.
    pub(crate) fn ask_hint(&mut self, list: &str, guid: String, name: String, text: String) {
        self.hint_ask = Some((list.to_owned(), guid, name, text));
    }

    /// Whether the GM looks at a character of the campaign, and may hide
    /// what it has from its player.
    pub(crate) fn gm_sees(&self) -> bool {
        self.campaign_member.is_some() && !self.is_stash() && self.doc.is_online()
    }

    /// An item asked back into the stash, taken.
    pub(crate) fn take_stash_request(&mut self) -> Option<crate::gm_screen::stash::DragStash> {
        self.stash_request.take()
    }

    /// "Holds items…" (a row's menu): the gear becomes a container, with
    /// how many items fit (none: no limit).
    fn holds_dialog(&mut self, ctx: &egui::Context, lang: &Language, status: &mut Status) -> bool {
        let Some((guid, name, mut cap)) = self.holds_ask.clone() else { return false };
        let mut choice = None;
        dialog::modal(ctx, "holds_items", 400.0, |ui| {
            dialog::heading(ui, &lang.tr_fmt("{0} holds items", &[&name]));
            dialog::note(ui, lang.tr("Gear goes inside it by a drag onto its row, and it shows how full it is."));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(lang.tr("How many items fit"));
                widgets::num_stepper(ui, "holds_items_cap", &mut cap, 0, 999, &lang.tr("Fewer"), &lang.tr("More"));
                if cap == 0 {
                    ui.label(egui::RichText::new(lang.tr("(no limit)")).size(12.0).color(crate::theme::ws(ui).muted));
                }
            });
            dialog::buttons(ui, |ui| {
                if widgets::button(ui, Some(icons::PACKAGE), &lang.tr("Hold items"), Look::Primary, 26.0).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    choice = Some(false);
                }
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                choice = Some(false);
            }
        });
        match choice {
            Some(true) => {
                self.holds_ask = None;
                self.doc.run(Command::SetHoldsItems { guid, on: true, capacity: (cap > 0).then_some(cap) }, status).is_some()
            }
            Some(false) => {
                self.holds_ask = None;
                false
            }
            None => {
                self.holds_ask = Some((guid, name, cap));
                false
            }
        }
    }

    /// Whether whoever looks may ignore the creation rules: the GM, or
    /// the owner of a character that is in no online campaign.
    pub(crate) fn may_ignore_creation(&self) -> bool {
        self.gm_sees() || !self.doc.is_online()
    }

    fn finish_dialog(&mut self, ctx: &egui::Context, lang: &Language) -> bool {
        if !self.confirm_finish {
            return false;
        }
        let mut choice = None;
        dialog::modal(ctx, "finish_creation", 460.0, |ui| {
            dialog::heading(ui, &lang.tr("Finish creation?"));
            ui.label(lang.tr("The character switches to career mode. Creation budgets go away; karma and nuyen become plain resources."));
            // Everything still open, as Chummer's "are you sure?" prompts.
            let anyway = self.ignore_creation;
            if anyway {
                let (karma, nuyen) = self.budget.as_ref().map_or((0, 0.0), |b| (b.karma_left().max(0), b.nuyen_left().max(0.0)));
                ui.label(lang.tr_fmt("The creation rules are ignored: nothing below stops it, and everything left carries over ({0} karma, {1}).", &[&karma, &chummer_core::format::nuyen(nuyen)]));
            }
            // (Then nothing of karma and nuyen is lost.)
            let lost = |i: &chargen::issues::Issue| matches!(i.kind, chargen::issues::IssueKind::KarmaCarryOver | chargen::issues::IssueKind::NuyenCarryOver);
            for i in self.issues.iter().filter(|i| i.severity != chargen::issues::Severity::Info && !(anyway && lost(i))) {
                let color = if i.is_error() { ui.visuals().error_fg_color } else { crate::theme::warn(ui) };
                ui.colored_label(color, format!("• {}", issues_ui::message(lang, i)));
            }
            dialog::buttons(ui, |ui| {
                if dialog::button(ui, &lang.tr("Finish"), true).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => {
                self.confirm_finish = false;
                let anyway = std::mem::take(&mut self.ignore_creation);
                self.settings.is_some() && self.doc.set(if anyway { Command::FinishCreationAnyway } else { Command::FinishCreation })
            }
            Some(false) => {
                self.confirm_finish = false;
                false
            }
            None => false,
        }
    }

    fn life_module_picker(&mut self, ui: &mut egui::Ui, _engine: &Engine, lang: &Language, status: &mut Status) -> bool {
        let (stages, modules) = chargen::life_modules(&self.store);
        let mut added = false;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if self.life.0.is_empty() {
                    self.life.0 = stages.first().cloned().unwrap_or_default();
                }
                crate::combo::Combo::from_id_salt("lm_stage").selected_text(self.life.0.clone()).show_ui(ui, |ui| {
                    for st in &stages {
                        if crate::combo::selectable_label(ui, self.life.0 == *st, st).clicked() {
                            self.life = (st.clone(), String::new(), String::new());
                        }
                    }
                });
                let in_stage: Vec<&chargen::LifeModule> = modules.iter().filter(|m| m.stage == self.life.0).collect();
                let cur = in_stage.iter().find(|m| m.id == self.life.1).map(|m| format!("{} ({} {})", m.name, m.karma, lang.tr("karma"))).unwrap_or_else(|| lang.tr("Choose a module…"));
                crate::combo::Combo::from_id_salt("lm_module").selected_text(cur).width(320.0).show_ui(ui, |ui| {
                    for m in &in_stage {
                        if crate::combo::selectable_label(ui, self.life.1 == m.id, format!("{} ({} {})", m.name, m.karma, lang.tr("karma"))).clicked() {
                            self.life.1 = m.id.clone();
                            self.life.2 = m.versions.first().map(|v| v.0.clone()).unwrap_or_default();
                        }
                    }
                });
                if let Some(m) = in_stage.iter().find(|m| m.id == self.life.1) {
                    if m.versions.len() > 1 {
                        let cur = m.versions.iter().find(|v| v.0 == self.life.2).map(|v| v.1.clone()).unwrap_or_default();
                        crate::combo::Combo::from_id_salt("lm_version").selected_text(cur).show_ui(ui, |ui| {
                            for (id, n) in &m.versions {
                                crate::combo::selectable_value(ui, &mut self.life.2, id.clone(), n);
                            }
                        });
                    }
                }
                if ui.add_enabled_ui(!self.life.1.is_empty(), |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("Add"), Look::Secondary, 24.0)).inner.clicked() {
                    let v = (!self.life.2.is_empty()).then(|| self.life.2.clone());
                    added |= self.doc.run(Command::AddLifeModule { module: self.life.1.clone(), version: v }, status).is_some();
                }
            });
        });
        added
    }

    /// A quality's level stepper changed: run it after the frame (career
    /// levels cost karma, and a refusal goes to the status line).
    pub(crate) fn set_quality_level(&mut self, guid: String, level: i32) {
        self.action = Some(CareerAction::SetQualityLevel(guid, level));
    }

    fn run_action(&mut self, a: CareerAction, status: &mut Status) -> bool {
        match self.doc.apply(a.command()) {
            Ok(_) => {
                *status = Some((format!("Done: {}", describe_action(&a)), false));
                true
            }
            Err(e) => {
                *status = Some((e.to_string(), true));
                false
            }
        }
    }

    /// The attributes the attribute table lists: the special ones only
    /// when the character has them (MAG (Adept) only under the second-MAG
    /// house rule), Essence never.
    fn shown_attributes(&self) -> Vec<&'static str> {
        attributes::PHYSICAL
            .iter()
            .chain(attributes::MENTAL)
            .chain(attributes::SPECIAL)
            .copied()
            .filter(|n| attributes::shown(&self.doc, n, self.rules.mys_adept_second_mag_attribute))
            .collect()
    }

    /// Log the manual karma or nuyen entry being typed (`self.manual`)
    /// as a gain or an expense, and clear it.
    fn apply_manual(&mut self, gain: bool) -> Result<(), String> {
        let expense = career::ManualExpense { amount: self.manual.1, reason: self.manual.2.clone(), ..Default::default() };
        self.doc.apply(Command::ManualExpense { karma: self.manual.0, gain, expense }).map_err(|e| e.to_string())?;
        self.manual.1 = 0.0;
        self.manual.2.clear();
        Ok(())
    }

}

/// An item kind's label for use inside a sentence ("Add weapon…"). Only
/// English lowercases it; other languages (German nouns) keep their case.
pub fn kind_noun(lang: &Language, label: &str) -> String {
    let t = lang.tr(label);
    if lang.code.starts_with("en") { t.to_lowercase() } else { t }
}

/// Whether a skill passes the Skills tab's filter (name contains the
/// text; with `only_rated`, a rating above 0).
fn skill_matches(filter: &str, only_rated: bool, name: &str, rating: i32) -> bool {
    (filter.is_empty() || name.to_lowercase().contains(&filter.to_lowercase())) && (!only_rated || rating > 0)
}

/// Creation: the highest base (attribute points) an attribute can take.
pub(crate) fn attribute_base_max(v: &calc::AttributeValues, base: i32, karma: i32) -> i32 {
    (v.total_max - v.total_min - v.free_base - karma).max(base)
}

/// Creation: the highest karma levels an attribute can take.
pub(crate) fn attribute_karma_max(v: &calc::AttributeValues, karma: i32) -> i32 {
    (v.total_max - v.total_base).max(karma)
}

/// The level of each shown quality row, by guid: (level, the maximum when
/// the level can be changed here). Only rows that show a level
/// (`Quality.DisplayName`).
pub(crate) fn quality_levels(ch: &Character, store: &chummer_core::data::DataStore) -> std::collections::HashMap<String, (i32, Option<i32>)> {
    use chummer_core::items::quality;
    let Ok(doc) = store.doc("qualities.xml") else { return Default::default() };
    let mut out = std::collections::HashMap::new();
    for q in ch.items("qualities", "quality") {
        let Some(level) = quality::shown_level(ch, store, q) else { continue };
        let key = q.child_text("sourceid").filter(|s| !s.is_empty()).unwrap_or_else(|| q.get("name"));
        let max = data::find(&doc, "qualities", "quality", &key).and_then(|r| quality::level_editable(q, r.el(), ch.created));
        out.insert(q.get("guid"), (level, max));
    }
    out
}

/// A quality row with its level after the name ("Focused Concentration
/// 3") and the karma of all its levels.
pub(crate) fn with_level(mut v: crate::tree_table::RowView, sec: &Section, n: &chummer_core::tree::ItemNode, levels: &std::collections::HashMap<String, (i32, Option<i32>)>) -> crate::tree_table::RowView {
    if let Entry::Item { el, .. } = &n.value {
        if let Some((level, _)) = levels.get(&el.get("guid")) {
            v.cells[0] = format!("{} {level}", v.cells[0]);
            let karma = sec.columns.iter().position(|c| c.field == "bp");
            if let (Some(c), Some(bp)) = (karma.and_then(|i| v.cells.get_mut(i)), el.get_i32("bp")) {
                *c = (bp * level).to_string();
            }
        }
    }
    v
}

/// How MAG and MAG (Adept) relate, for the attribute rows of a mystic
/// adept under the second-MAG house rule (the only case both rows show).
pub(crate) fn mystic_magic_hint(lang: &Language, name: &str) -> Option<String> {
    let rule = lang.s("Checkbox_Options_MysAdeptSecondMAGAttribute");
    match name {
        "MAG" => Some(lang.tr_fmt("Magic for spells, spirits and initiation. This character's settings file has the house rule “{0}”, so Magic (Adept) is a separate attribute: raising Magic does not raise it.", &[&rule])),
        "MAGAdept" => Some(lang.tr_fmt("Magic for adept powers: the power points equal it. This character's settings file has the house rule “{0}”, so it is separate from Magic: it starts at the metatype minimum, has its own maximum, and is bought with its own points or karma. Without the house rule there is one Magic and power points are bought with karma.", &[&rule])),
        _ => None,
    }
}

fn display_name(sec: &Section, it: &Element, lang: &Language) -> String {
    let name = it.get("name");
    let id = it.child_text("sourceid").or_else(|| it.child_text("id")).unwrap_or_default();
    let mut shown = if sec.data_file.is_empty() { name.clone() } else { lang.data_name(sec.data_file, &id, &name) };
    for custom in ["gearname", "weaponname", "armorname", "vehiclename", "crittername"] {
        let c = it.get(custom);
        if !c.is_empty() && c != name {
            shown = format!("{shown} (“{c}”)");
        }
    }
    shown
}

fn cell(it: &Element, field: &str) -> String {
    use chummer_core::expr;
    let v = it.get(field);
    let rating = it.get_i32("rating").unwrap_or(0);
    let min_rating = it.get_i32("minrating").unwrap_or(0);
    // Data expressions such as "Rating * 250" are stored as written; show
    // the value at the item's rating. Strings that need a parent item or a
    // vehicle stay as written.
    let eval = |s: &str| -> Option<f64> {
        let s = expr::fixed_values(s.trim(), rating).replace("MinRating", &min_rating.to_string());
        let r = rating.to_string();
        let s = s.replace("{Rating}", &r).replace("Rating", &r);
        if expr::needs_evaluation(&s) { expr::evaluate_num(&s).ok() } else { expr::parse_plain(&s) }
    };
    match field {
        "equipped" | "bound" => if chummer_core::xml::parse_bool(&v) { "✓".into() } else { String::new() },
        "cost" => eval(&v).map(format::nuyen).unwrap_or(v),
        "avail" if !v.trim().is_empty() && !v.contains("Gear") && !v.contains('{') => {
            expr::Availability::parse(&v, rating, min_rating, &expr::NoAttributes).to_string()
        }
        "ess" => eval(&v).map(|e| format!("{e:.2}")).unwrap_or(v),
        _ => v,
    }
}

/// A tree-table row for a section node: a group's label, or an item's
/// name and column cells.
fn tree_row(sec: &Section, n: &chummer_core::tree::ItemNode, lang: &Language, marks: &std::collections::HashMap<String, (String, bool)>) -> crate::tree_table::RowView {
    use chummer_core::tree::Label;
    match &n.value {
        Entry::Group(label) => {
            let text = match label {
                Label::Ui(s) => lang.tr(s),
                Label::Text(s) => s.clone(),
                Label::Grade(g) => format!("{} {g}", lang.tr("Grade")),
            };
            crate::tree_table::RowView { cells: vec![text], ..Default::default() }
        }
        Entry::Item { el, .. } => {
            let mut cells = vec![display_name(sec, el, lang)];
            // A rating of 0 is no rating (as in every table).
            cells.extend(sec.columns.iter().skip(1).map(|c| if c.field == "rating" && el.get("rating").trim() == "0" { String::new() } else { cell(el, c.field) }));
            crate::tree_table::RowView { cells, clickable: chummer_core::items::edit::is_item(el), hover: el.get("notes"), warning: marks.get(&el.get("guid")).cloned() }
        }
    }
}

fn describe_action(a: &CareerAction) -> String {
    match a {
        CareerAction::RaiseAttribute(n) => format!("raised {n}"),
        CareerAction::RaiseSkill(_) => "raised skill".into(),
        CareerAction::RaiseGroup(g) => format!("raised {g}"),
        CareerAction::Specialize(_, n) => format!("specialized in {n}"),
        CareerAction::LearnKnowledge(n, _) => format!("learned {n}"),
        CareerAction::Undo(_) => "undone".into(),
        CareerAction::Initiate(_) => "initiated".into(),
        CareerAction::RemoveQuality(_) => "quality removed".into(),
        CareerAction::SetQualityLevel(_, l) => format!("quality level {l}"),
    }
}
