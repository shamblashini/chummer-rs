//! Commands: every change to a character as a value.
//!
//! A [`Command`] says what the user wants ("raise Pistols", "add this gear
//! at rating 4", "set the notes"), with stable identifiers: item, skill and
//! contact guids, data record ids and names. [`apply`] is the one entry
//! point that changes a [`Character`]; the GUI and the CLI both go through
//! it (the GUI through a [`Session`], which adds undo/redo and the log).
//!
//! Determinism: a command travels in an [`Envelope`] with a seed and a
//! time. While [`apply`] runs, [`crate::items::new_guid`] draws from the
//! seed and [`crate::chargen::now_iso`] returns the envelope's time (see
//! [`crate::dice::deterministic`]), so applying the same envelope to the
//! same state gives a byte-identical character on every machine. Nothing
//! else a command runs reads the clock or a random source, and no rule
//! iterates a `HashMap` into its output (the two `HashSet`s in the bonus
//! code only filter duplicates).
//!
//! A rejected command leaves the character exactly as it was: [`apply`]
//! keeps a copy of the state before and puts it back. [`Applied`] carries
//! that copy, which is what undo restores.
//!
//! [`state_hash`] hashes the canonical form (the saved XML), and
//! [`snapshot`]/[`restore`] pack a whole character for resyncing. See
//! `docs/online-design.md`.

mod describe;
mod numbers;
mod run;
mod session;

use serde::{Deserialize, Serialize};

use crate::career::{InitiationOptions, ManualExpense};
use crate::character::{Character, LoadError};
use crate::contacts::{ContactSort, ContactType};
use crate::custom_improvement::Form;
use crate::engine::Engine;
use crate::gm::custom_spell::SpellDesign;
use crate::items::lifestyle::Options as LifestyleOptions;
use crate::items::magic::spell::SpellOptions;
use crate::items::Purchase;
use crate::play::ammo::FireMode;
use crate::play::choke::Choke;

pub use numbers::FLOAT_LIMIT;
pub use session::{LogEntry, Report, Session, HISTORY_LIMIT};

/// A data record named by its `<id>` (preferred) and `<name>` (fallback,
/// for records without an id).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordRef {
    pub id: String,
    pub name: String,
}

impl RecordRef {
    pub fn of(rec: crate::data::Record<'_>) -> RecordRef {
        RecordRef { id: rec.id(), name: rec.name() }
    }
}

/// One improvement of the list: its index and its `<sourcename>`, which
/// must still match when the command runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImprovementRef {
    pub index: u32,
    pub source: String,
}

/// A change to a character. Variants are grouped as the GUI is: fields,
/// creation, career karma, career actions, items, lifestyles, magic,
/// custom improvements, contacts, calendar and play.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Command {
    // ----- character fields and settings -----
    /// A plain document field (`Character::set_field`): info fields,
    /// reputation, alias, `nuyenbp`, the long texts.
    SetField { key: String, value: String },
    SetKarma { value: i32 },
    SetNuyen { value: f64 },
    /// "Change Settings File": use another settings preset.
    SwitchSettings { key: String },
    /// "Change Priorities" / "Change Metatype" during creation: metatype,
    /// priorities and talent chosen again ([`crate::chargen::rebuild`]).
    ChangeMetatype { choice: crate::chargen::rebuild::Choice },

    // ----- creation: attributes, skills, build -----
    SetAttributeBase { attribute: String, value: i32 },
    SetAttributeKarma { attribute: String, value: i32 },
    SetSkillBase { skill: String, value: i32 },
    SetSkillKarma { skill: String, value: i32 },
    SetKnowledgeBase { skill: String, value: i32 },
    SetKnowledgeKarma { skill: String, value: i32 },
    SetGroupBase { group: String, value: i32 },
    SetGroupKarma { group: String, value: i32 },
    AddKnowledgeSkill { name: String, kind: String, native: bool },
    RemoveKnowledgeSkill { skill: String },
    AddSpecialization { skill: String, name: String },
    /// Chummer's creation-mode specialization box: replace the skill's
    /// player-chosen specialization with `name`, or remove it when empty.
    SetSpecialization { skill: String, name: String },
    SetTradition { name: String },
    AddLifeModule { module: String, version: Option<String> },
    /// Leave creation for career mode.
    FinishCreation,

    // ----- career karma -----
    RaiseAttribute { attribute: String },
    RaiseSkill { skill: String },
    RaiseSkillGroup { group: String },
    BuySpecialization { skill: String, name: String },
    LearnKnowledgeSkill { name: String, kind: String },
    Initiate { options: InitiationOptions },
    /// The Karma & Nuyen tab's "Undo" on a ledger entry (a rules-level
    /// refund, not the editor's undo).
    UndoExpense { entry: String },
    /// A manual ledger entry: karma or nuyen, gained or spent.
    ManualExpense { karma: bool, gain: bool, expense: ManualExpense },

    // ----- career actions -----
    SpendEdge,
    RegainEdge,
    BurnEdge,
    /// The Edge boxes in the sidebar: this many points spent.
    SetEdgeUsed { used: i32 },
    RefreshEdge,
    BurnStreetCred,
    SetGroupMember { member: bool },

    // ----- items -----
    /// Add a record of kind `tag` (`items::KINDS`) as the selection dialog
    /// does; in career mode karma or nuyen is spent and logged.
    AddItem { tag: String, record: RecordRef, purchase: Purchase },
    /// Remove a top-level item from a section's tree (qualities are bought
    /// off in career mode).
    RemoveItem { container: String, guid: String },
    /// The item pane's Delete: the item, wherever it is nested.
    DeleteItem { guid: String },
    SellItem { guid: String, fraction: f64 },
    SetItemRating { guid: String, rating: i32 },
    /// A quality's level (Chummer's `nudQualityLevel`): copies are added
    /// or removed; in career mode each level is paid for or bought off.
    SetQualityLevel { guid: String, level: i32 },
    SetItemQuantity { guid: String, qty: f64 },
    SetItemEquipped { guid: String, on: bool },
    SetItemWireless { guid: String, on: bool },
    /// A text field of an item: custom name, location, notes.
    SetItemText { guid: String, field: String, value: String },
    /// Create a location and put the item there.
    AddItemLocation { guid: String, name: String },
    AddWeaponMount { vehicle: String, size: String },
    AddCustomDrug { name: String, grade: String, components: Vec<(String, i32)> },
    /// Add a PACKS kit, given as its XML.
    ApplyKit { kit: String },
    RemoveAiProgram { guid: String },

    // ----- lifestyles -----
    UpdateLifestyle { guid: String, options: LifestyleOptions },
    /// Career mode: pay one more month.
    PayLifestyleMonth { guid: String },
    AddLifestyleQuality { lifestyle: String, quality: String, answer: Option<String>, free: bool },
    RemoveLifestyleQuality { lifestyle: String, quality: String },

    // ----- magic, resonance, martial arts -----
    AddSpell { record: RecordRef, answer: Option<String>, options: SpellOptions },
    AddCustomSpell { design: SpellDesign },
    QuickenSpell { spell: String, karma: i32 },
    SetMentorChoices { mentor: String, choice1: Option<String>, choice2: Option<String> },
    /// Pick the mentor spirit (or paragon) a quality grants.
    ChooseMentor { quality: String, mentor_type: String, name: String },
    /// `kind` is "Metamagic" or "Echo"; `grade` is used in career mode.
    AddMetamagic { kind: String, name: String, answer: Option<String>, grade: i32 },
    LearnTechnique { art: String, technique: String },
    BuyPowerPoint,
    SetPowerRating { power: String, rating: i32 },
    SetSpiritState { spirit: String, force: i32, services: i32, bound: bool, fettered: bool },
    BindFocus { gear: String },
    UnbindFocus { gear: String },

    // ----- custom improvements -----
    /// Create, or with `edit` replace, a custom improvement.
    CreateImprovement { form: Form, group: String, edit: Option<String> },
    RemoveImprovement { source: String },
    SetImprovementEnabled { at: ImprovementRef, on: bool },
    SetImprovementNotes { at: ImprovementRef, notes: String },
    SetImprovementGroup { at: ImprovementRef, group: String },
    SetImprovementGroupEnabled { group: String, on: bool },
    AddImprovementGroup { name: String },
    RenameImprovementGroup { old: String, new: String },
    RemoveImprovementGroup { name: String },

    // ----- contacts, enemies, pets -----
    AddContact { kind: ContactType },
    /// "Add from File": a Chummer contacts XML file's text.
    ImportContacts { xml: String },
    SetContactField { contact: String, key: String, value: String },
    /// The notes dialog: new text (`None` when unchanged) and colour.
    SetContactNotes { contact: String, notes: Option<String>, color: [u8; 3] },
    MoveContact { contact: String, target: String, after: bool },
    MoveContactStep { contact: String, up: bool },
    /// Sort the contacts, enemies or pets once (saved as their order).
    SortContacts { kind: ContactType, by: ContactSort },
    RemoveContact { contact: String },
    /// Link to a save file; `startup` is the directory relative links are
    /// resolved against.
    LinkContact { contact: String, file: String, startup: String },
    UnlinkContact { contact: String },

    // ----- calendar -----
    AddWeek,
    /// A week of the calendar by its date: the first one, or one left out.
    AddWeekAt { year: i32, week: i32 },
    SetWeekNotes { week: String, notes: String },
    RemoveWeek { week: String },

    // ----- play: damage, ammunition, devices -----
    SetPhysicalDamage { filled: i32 },
    SetStunDamage { filled: i32 },
    SetActiveClip { weapon: String, slot: u32 },
    Fire { weapon: String, mode: FireMode },
    SetAmmoRemaining { weapon: String, count: i32 },
    Reload { weapon: String, ammo: Option<String>, count: i32 },
    Unload { weapon: String },
    SetCharges { weapon: String, count: i32 },
    SetVehicleDamage { vehicle: String, filled: i32 },
    SetMatrixDamage { device: String, filled: i32 },
    SetActiveCommlink { device: String, on: bool },
    SetHomeNode { device: String, on: bool },

    // ----- online campaigns -----
    /// The GM reverted earlier changes: the whole character becomes
    /// `snapshot` ([`snapshot`]), the state the campaign authority rebuilt
    /// without them. `what` describes what was reverted, for the log;
    /// `from..=to` are the campaign versions it takes back (the
    /// authority's bookkeeping, so later reverts can rebuild around it).
    Revert { snapshot: Vec<u8>, what: String, from: u64, to: u64 },

    // ----- items (appended: the wire form numbers variants in order) -----
    /// Move an owned item into another item, to the top level of its list
    /// or into a location, under the rules of buying it there
    /// ([`crate::items::place`]).
    MoveItem { item: String, to: crate::items::place::Dest },

    // ----- play (appended) -----
    /// A shotgun's choke setting ([`crate::play::choke`]); `None` clears
    /// it (slugs).
    SetChoke { weapon: String, choke: Option<Choke> },
    // (New variants go last: old logs keep their indices.)
    /// At creation (with "Allow initiation in creation"): take back the
    /// last initiation or submersion grade; its karma returns to the build.
    RemoveInitiationGrade,
    /// Ignore the rules for this character (`<ignorerules>`, Chummer's
    /// "Ignore Rules"): no creation issues, no requirement or limit
    /// checks ([`IGNORED_BY_RULES_OFF`]); costs still count.
    SetIgnoreRules { on: bool },
    /// Sustain a spell the character knows at `force`
    /// ([`crate::play::sustain`]): −2 dice on all tests while it lasts,
    /// unless `focus` (a bonded sustaining focus's gear guid) holds it.
    SustainSpell { spell: String, force: i32, focus: Option<String> },
    /// Stop sustaining the sustained spell `entry`.
    ReleaseSpell { entry: String },
    /// A sustained spell's note: on whom it is.
    SetSustainedNote { entry: String, note: String },
    /// Put an owned accessory on another free mount of its weapon that
    /// it fits (a laser sight from Top to Under). Integral accessories
    /// keep theirs ([`crate::items::weapon::set_mount`]).
    SetAccessoryMount { accessory: String, mount: String },
    /// Gear holds other gear (a backpack, a rig), `capacity` items at
    /// most (`None`: no limit); off only when it holds nothing
    /// ([`crate::items::edit::set_holds_items`]).
    SetHoldsItems { guid: String, on: bool, capacity: Option<i32> },
    /// Put an item just before its sibling `before` (`None`: last) in the
    /// list that holds it ([`crate::items::edit::reorder`]).
    ReorderItem { item: String, before: Option<String> },
    /// A new loadout of what is equipped now ([`crate::items::loadout`]).
    SaveLoadout { name: String },
    /// Equip and unequip as a loadout says; it becomes the active one.
    ApplyLoadout { loadout: String },
    RenameLoadout { loadout: String, name: String },
    RemoveLoadout { loadout: String },
    /// A drone into a rack or vehicle, or home (`None`;
    /// [`crate::items::dock`]).
    DockDrone { drone: String, dock: Option<String> },
    /// A drone out in the field (no battle map shows it), or back.
    SetDroneDeployed { drone: String, out: bool },
    /// The GM gives the character a packed item
    /// ([`crate::items::bundle`]) for nothing, unknown to its player when
    /// `hidden` (the words their breakdowns show for it, may be empty).
    ReceiveItem { item: String, hidden: Option<String> },
    /// The GM takes an item off the character, with all it holds.
    TakeItem { guid: String },
    /// The GM hides a thing the character has from its player
    /// ([`crate::hidden`]), or (`None`) reveals it.
    SetHidden { container: String, guid: String, hidden: Option<String> },
    /// The GM adds a thing from the catalog for free, hidden from the
    /// player from the start: [`Command::AddItem`] (with `spell`,
    /// [`Command::AddSpell`]) and [`Command::SetHidden`] as one change, so
    /// the player's app never has it.
    AddHidden { tag: String, record: RecordRef, purchase: Purchase, spell: Option<SpellOptions>, hint: String },
    /// A picture for the reference art ([`crate::pictures`]).
    AddPicture { picture: crate::blob::BlobRef },
    RemovePicture { id: crate::blob::BlobId },
    /// What others see on their commlinks (`None`: no icon).
    SetMatrixIcon { picture: Option<crate::blob::BlobRef> },
    /// Link a contact, enemy or pet to a character of the same campaign
    /// (its id there). `name` and `metatype` fill the entry's own where
    /// they are blank (empty: they stay blank).
    LinkContactMember { contact: String, character: String, name: String, metatype: String },
    /// The weapon an item brings, where it lacks it: the attack in a
    /// Natural Weapon power's text, a cybergun's gun, a throwing knife.
    BringWeapon { from: String },
    /// [`Command::FinishCreation`] whatever the creation rules say: the
    /// GM allows this character as it is. Its errors do not stop it, and
    /// all the karma and nuyen left carry over. The rules apply again
    /// from then on (unlike [`Command::SetIgnoreRules`]).
    FinishCreationAnyway,
}

/// What [`Command::SetIgnoreRules`] switches off (English; the GUI's hover).
pub const IGNORED_BY_RULES_OFF: &[&str] = &[
    "creation checks (the issues and their budgets' limits)",
    "quality requirements, forbidden combinations and how often a quality may be taken",
    "adept power levels beyond Magic, and creation's spell limit",
    "focus limits when binding foci",
    "the guard against Essence falling below zero",
    "vehicle and drone stat maximums",
];

impl Command {
    /// Every number in the command is a usable game value: integers within
    /// ±[`crate::xml::NUM_LIMIT`], decimals finite and within
    /// ±[`FLOAT_LIMIT`]. [`apply`] refuses other commands, and the wire
    /// forms do not decode them (LB-44, LB-45): NaN cannot be written as
    /// JSON, and absurd values would overflow the rules math.
    pub fn check_numbers(&self) -> Result<(), Rejected> {
        numbers::check(self).map_err(|e| Rejected::new(e.0))
    }

    /// Commands that set a value outright (text boxes, spinners): a later
    /// one with the same key replaces an earlier one, so a [`Session`]
    /// merges a burst of them into one undo step and one log entry.
    pub fn coalesce_key(&self) -> Option<String> {
        use Command::*;
        Some(match self {
            SetField { key, .. } => format!("field:{key}"),
            SetKarma { .. } => "karma".into(),
            SetNuyen { .. } => "nuyen".into(),
            SetAttributeBase { attribute, .. } => format!("attr-base:{attribute}"),
            SetAttributeKarma { attribute, .. } => format!("attr-karma:{attribute}"),
            SetSkillBase { skill, .. } => format!("skill-base:{skill}"),
            SetSkillKarma { skill, .. } => format!("skill-karma:{skill}"),
            SetKnowledgeBase { skill, .. } => format!("kno-base:{skill}"),
            SetKnowledgeKarma { skill, .. } => format!("kno-karma:{skill}"),
            SetGroupBase { group, .. } => format!("group-base:{group}"),
            SetGroupKarma { group, .. } => format!("group-karma:{group}"),
            SetItemQuantity { guid, .. } => format!("qty:{guid}"),
            SetItemText { guid, field, .. } => format!("item-text:{guid}:{field}"),
            UpdateLifestyle { guid, .. } => format!("lifestyle:{guid}"),
            SetPowerRating { power, .. } => format!("power:{power}"),
            SetImprovementNotes { at, .. } => format!("imp-notes:{}", at.source),
            SetContactField { contact, key, .. } => format!("contact:{contact}:{key}"),
            SetWeekNotes { week, .. } => format!("week:{week}"),
            SetSustainedNote { entry, .. } => format!("sustained-note:{entry}"),
            RenameLoadout { loadout, .. } => format!("loadout-name:{loadout}"),
            _ => return None,
        })
    }

    /// Only the GM may do these.
    pub fn gm_only(&self) -> bool {
        matches!(self, Command::ReceiveItem { .. } | Command::TakeItem { .. } | Command::SetHidden { .. } | Command::AddHidden { .. } | Command::FinishCreationAnyway)
    }

    /// What a revert takes back, in words (nothing for any other).
    pub fn revert_text(&self) -> &str {
        match self {
            Command::Revert { what, .. } => what,
            _ => "",
        }
    }

    /// False for edits of plain text (names, notes, descriptions), which
    /// cannot change any rule: [`apply`] skips the essence-loss refresh
    /// for them, which keeps typing fast.
    pub fn affects_rules(&self) -> bool {
        use Command::*;
        match self {
            SetField { key, .. } => !crate::character::INFO_FIELDS.iter().chain(crate::character::TEXT_FIELDS).any(|(k, _)| k == key) || matches!(key.as_str(), "metatype" | "metavariant"),
            SetItemText { field, .. } => field == "location",
            // A revert restores a state the rules already produced.
            SetContactField { .. } | SetContactNotes { .. } | SortContacts { .. } | SetWeekNotes { .. } | SetImprovementNotes { .. } | Revert { .. } => false,
            // The choke changes no sheet value, only the notes on a roll.
            SetChoke { .. } => false,
            SetSustainedNote { .. } => false,
            ReorderItem { .. } | RenameLoadout { .. } | DockDrone { .. } | SetDroneDeployed { .. } | SetHidden { .. } | AddPicture { .. } | RemovePicture { .. } | SetMatrixIcon { .. } | LinkContactMember { .. } => false,
            _ => true,
        }
    }

    /// Examples of every variant, for round-trip tests.
    pub fn examples() -> Vec<Command> {
        use Command::*;
        let s = |v: &str| v.to_owned();
        let g = s("6a4d1c2e-0000-4000-8000-000000000001");
        let at = ImprovementRef { index: 3, source: g.clone() };
        let record = RecordRef { id: g.clone(), name: s("Ares Predator V") };
        vec![
            SetField { key: s("alias"), value: s("Ghost") },
            SetKarma { value: 25 },
            SetNuyen { value: 1234.5 },
            SwitchSettings { key: s("Standard.xml") },
            ChangeMetatype {
                choice: crate::chargen::rebuild::Choice {
                    metatype: s("Elf"),
                    metavariant: None,
                    priorities: Some(crate::chargen::Priorities(['C', 'E', 'A', 'B', 'D'])),
                    talent: s("Magician"),
                    talent_skills: vec![s("Spellcasting")],
                },
            },
            SetAttributeBase { attribute: s("BOD"), value: 3 },
            SetAttributeKarma { attribute: s("AGI"), value: 1 },
            SetSkillBase { skill: g.clone(), value: 4 },
            SetSkillKarma { skill: g.clone(), value: 1 },
            SetKnowledgeBase { skill: g.clone(), value: 2 },
            SetKnowledgeKarma { skill: g.clone(), value: 1 },
            SetGroupBase { group: s("Firearms"), value: 2 },
            SetGroupKarma { group: s("Firearms"), value: 1 },
            AddKnowledgeSkill { name: s("Seattle Gangs"), kind: s("Street"), native: false },
            RemoveKnowledgeSkill { skill: g.clone() },
            AddSpecialization { skill: g.clone(), name: s("Semi-Automatics") },
            SetSpecialization { skill: g.clone(), name: s("Kicks") },
            SetTradition { name: s("Hermetic") },
            AddLifeModule { module: g.clone(), version: Some(g.clone()) },
            FinishCreation,
            RaiseAttribute { attribute: s("LOG") },
            RaiseSkill { skill: g.clone() },
            RaiseSkillGroup { group: s("Athletics") },
            BuySpecialization { skill: g.clone(), name: s("Revolvers") },
            LearnKnowledgeSkill { name: s("Matrix Security"), kind: s("Professional") },
            Initiate { options: InitiationOptions { group: true, ordeal: false, schooling: true } },
            RemoveInitiationGrade,
            SetIgnoreRules { on: true },
            SustainSpell { spell: g.clone(), force: 4, focus: None },
            ReleaseSpell { entry: g.clone() },
            SetSustainedNote { entry: g.clone(), note: s("the street samurai") },
            SetAccessoryMount { accessory: g.clone(), mount: s("Under") },
            SetHoldsItems { guid: g.clone(), on: true, capacity: Some(6) },
            ReorderItem { item: g.clone(), before: Some(g.clone()) },
            SaveLoadout { name: s("Infiltration") },
            ApplyLoadout { loadout: g.clone() },
            RenameLoadout { loadout: g.clone(), name: s("Heavy") },
            RemoveLoadout { loadout: g.clone() },
            DockDrone { drone: g.clone(), dock: None },
            SetDroneDeployed { drone: g.clone(), out: true },
            UndoExpense { entry: g.clone() },
            ManualExpense { karma: true, gain: true, expense: crate::career::ManualExpense { amount: 5.0, reason: s("Run"), date: None, refund: false, force_career_visible: false, exchange: false } },
            SpendEdge,
            RegainEdge,
            BurnEdge,
            SetEdgeUsed { used: 2 },
            RefreshEdge,
            BurnStreetCred,
            SetGroupMember { member: true },
            AddItem { tag: s("weapon"), record: record.clone(), purchase: Purchase { rating: 2, qty: 1.0, grade: Some(s("Alphaware")), answer: Some(s("Pistols")), parent: Some(g.clone()), free: false, cost_multiplier: 0.9, location: Some(g.clone()), custom: None } },
            RemoveItem { container: s("gears"), guid: g.clone() },
            DeleteItem { guid: g.clone() },
            SellItem { guid: g.clone(), fraction: 0.5 },
            SetItemRating { guid: g.clone(), rating: 3 },
            SetQualityLevel { guid: g.clone(), level: 3 },
            SetItemQuantity { guid: g.clone(), qty: 10.0 },
            SetItemEquipped { guid: g.clone(), on: false },
            SetItemWireless { guid: g.clone(), on: true },
            SetItemText { guid: g.clone(), field: s("notes"), value: s("Line 1\nLine 2 ¥ «»") },
            AddItemLocation { guid: g.clone(), name: s("Car") },
            AddWeaponMount { vehicle: g.clone(), size: g.clone() },
            AddCustomDrug { name: s("Brew"), grade: s("Standard"), components: vec![(s("Cram"), 1), (s("Jazz"), 2)] },
            ApplyKit { kit: s("<pack><name>Kit</name></pack>") },
            RemoveAiProgram { guid: g.clone() },
            UpdateLifestyle { guid: g.clone(), options: LifestyleOptions { name: s("Home"), months: 2, roommates: 1, percentage: 50.0, area: 1, comforts: 0, security: 2, bonus_lp: 0, trust_fund: false, split_cost_with_roommates: true, style: s("Advanced"), city: s("Seattle"), district: s("Downtown"), borough: String::new() } },
            PayLifestyleMonth { guid: g.clone() },
            AddLifestyleQuality { lifestyle: g.clone(), quality: s("Cramped"), answer: None, free: true },
            RemoveLifestyleQuality { lifestyle: g.clone(), quality: g.clone() },
            AddSpell { record: record.clone(), answer: Some(s("Fire")), options: SpellOptions { limited: true, extended: false, alchemical: false, free_bonus: false, barehanded_adept: false, source: s("Spell"), grade: 0 } },
            AddCustomSpell { design: SpellDesign::default() },
            QuickenSpell { spell: g.clone(), karma: 3 },
            SetMentorChoices { mentor: g.clone(), choice1: Some(s("A")), choice2: None },
            ChooseMentor { quality: g.clone(), mentor_type: s("MentorSpirit"), name: s("Bear") },
            AddMetamagic { kind: s("Metamagic"), name: s("Centering"), answer: None, grade: 1 },
            LearnTechnique { art: g.clone(), technique: s("Called Shot (Disarm)") },
            BuyPowerPoint,
            SetPowerRating { power: g.clone(), rating: 2 },
            SetSpiritState { spirit: g.clone(), force: 5, services: 3, bound: true, fettered: false },
            BindFocus { gear: g.clone() },
            UnbindFocus { gear: g.clone() },
            CreateImprovement { form: Form { type_id: s("Attribute"), name: s("Buff"), val: 1.0, min: 0.0, max: 0.0, aug: 0.0, apply_to_rating: false, free: false, select: s("BOD") }, group: s("Buffs"), edit: None },
            RemoveImprovement { source: g.clone() },
            SetImprovementEnabled { at: at.clone(), on: false },
            SetImprovementNotes { at: at.clone(), notes: s("note") },
            SetImprovementGroup { at, group: s("Buffs") },
            SetImprovementGroupEnabled { group: s("Buffs"), on: true },
            AddImprovementGroup { name: s("Buffs") },
            RenameImprovementGroup { old: s("Buffs"), new: s("Spells") },
            RemoveImprovementGroup { name: s("Spells") },
            AddContact { kind: ContactType::Enemy },
            ImportContacts { xml: s("<contacts />") },
            SetContactField { contact: g.clone(), key: s("loyalty"), value: s("4") },
            SetContactNotes { contact: g.clone(), notes: Some(s("owes me")), color: [10, 20, 30] },
            MoveContact { contact: g.clone(), target: g.clone(), after: true },
            MoveContactStep { contact: g.clone(), up: false },
            SortContacts { kind: ContactType::Contact, by: ContactSort::Connection },
            RemoveContact { contact: g.clone() },
            LinkContact { contact: g.clone(), file: s("/home/x/fixer.chum5"), startup: s("/opt/chummer") },
            UnlinkContact { contact: g.clone() },
            AddWeek,
            AddWeekAt { year: 2080, week: 12 },
            SetWeekNotes { week: g.clone(), notes: s("Run in Redmond") },
            RemoveWeek { week: g.clone() },
            SetPhysicalDamage { filled: 3 },
            SetStunDamage { filled: 0 },
            SetActiveClip { weapon: g.clone(), slot: 2 },
            Fire { weapon: g.clone(), mode: FireMode::ShortBurst },
            SetAmmoRemaining { weapon: g.clone(), count: 0 },
            Reload { weapon: g.clone(), ammo: Some(g.clone()), count: 15 },
            Unload { weapon: g.clone() },
            SetCharges { weapon: g.clone(), count: 6 },
            SetVehicleDamage { vehicle: g.clone(), filled: 4 },
            SetMatrixDamage { device: g.clone(), filled: 1 },
            SetActiveCommlink { device: g.clone(), on: true },
            SetHomeNode { device: g.clone(), on: false },
            Revert { snapshot: Vec::new(), what: s("Raised Pistols to 5 (10 karma)"), from: 3, to: 4 },
            MoveItem { item: g.clone(), to: crate::items::place::Dest::Item(g.clone()) },
            MoveItem { item: g.clone(), to: crate::items::place::Dest::Top },
            MoveItem { item: g.clone(), to: crate::items::place::Dest::Location(g.clone()) },
            SetChoke { weapon: g.clone(), choke: Some(Choke::Medium) },
            SetChoke { weapon: g.clone(), choke: None },
            ReceiveItem { item: s("<itembundle />"), hidden: Some(s("An itch")) },
            TakeItem { guid: g.clone() },
            SetHidden { container: s("qualities"), guid: g.clone(), hidden: Some(s("")) },
            AddPicture { picture: crate::blob::BlobRef { id: crate::blob::BlobId::of(b"art"), width: 640, height: 480 } },
            RemovePicture { id: crate::blob::BlobId::of(b"art") },
            SetMatrixIcon { picture: Some(crate::blob::BlobRef { id: crate::blob::BlobId::of(b"icon"), width: 256, height: 256 }) },
            LinkContactMember { contact: g.clone(), character: s("00000000000000000000000000000007"), name: s("Rex"), metatype: s("Dog") },
            BringWeapon { from: g },
            FinishCreationAnyway,
            AddHidden { tag: s("quality"), record: record.clone(), purchase: Purchase { rating: 0, qty: 1.0, grade: None, answer: None, parent: None, free: true, cost_multiplier: 1.0, location: None, custom: None }, spell: None, hint: s("An itch") },
        ]
    }
}

/// A command with what makes it deterministic: the seed new GUIDs come
/// from, the time (Unix milliseconds) ledger dates and calendar entries
/// use, and who made it.
///
/// Decoding (JSON, postcard, inside sync messages) refuses a command with
/// an unusable number ([`Command::check_numbers`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "RawEnvelope")]
pub struct Envelope {
    pub cmd: Command,
    pub seed: u64,
    /// Unix time in milliseconds.
    pub at: i64,
    /// Who made the change; empty for the local user.
    pub author: String,
}

/// [`Envelope`] as decoded, before its numbers are checked.
#[derive(Deserialize)]
struct RawEnvelope {
    cmd: Command,
    seed: u64,
    at: i64,
    author: String,
}

impl TryFrom<RawEnvelope> for Envelope {
    type Error = Rejected;
    fn try_from(r: RawEnvelope) -> Result<Envelope, Rejected> {
        r.cmd.check_numbers()?;
        Ok(Envelope { cmd: r.cmd, seed: r.seed, at: r.at, author: r.author })
    }
}

impl Envelope {
    pub fn new(cmd: Command, seed: u64, at: i64, author: impl Into<String>) -> Envelope {
        Envelope { cmd, seed, at, author: author.into() }
    }

    /// The envelope's time as ledger dates write it.
    pub fn at_iso(&self) -> String {
        crate::chargen::iso_from_unix(self.at.div_euclid(1000))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("commands serialise")
    }

    pub fn from_json(s: &str) -> Result<Envelope, serde_json::Error> {
        serde_json::from_str(s)
    }

    /// The compact binary form, for the wire.
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("commands serialise")
    }

    pub fn from_bytes(b: &[u8]) -> Result<Envelope, postcard::Error> {
        postcard::from_bytes(b)
    }
}

/// A command log as JSON: an array of [`Envelope`]s, or of bare
/// [`Command`]s (given seed = their index and time `at`, for hand-written
/// scripts).
pub fn parse_log(json: &str, at: i64) -> Result<Vec<Envelope>, serde_json::Error> {
    let log = match serde_json::from_str::<Vec<Envelope>>(json) {
        Ok(v) => v,
        Err(_) => {
            let cmds: Vec<Command> = serde_json::from_str(json)?;
            cmds.into_iter().enumerate().map(|(i, c)| Envelope::new(c, i as u64, at, "")).collect()
        }
    };
    for env in &log {
        env.cmd.check_numbers().map_err(<serde_json::Error as serde::de::Error>::custom)?;
    }
    Ok(log)
}

/// A command that ran.
#[derive(Debug, Clone)]
pub struct Applied {
    /// For the history and the activity feed, e.g. "Raised Pistols to 5
    /// (10 karma)".
    pub description: String,
    /// A status line the core produced ("Bought X for 250¥").
    pub message: Option<String>,
    /// How many things a bulk command added (kits, imported contacts).
    pub count: Option<usize>,
    /// False when the command found nothing to change; the character is
    /// then exactly as before and nothing needs recording.
    pub changed: bool,
    /// The character before the command: what undo restores.
    pub before: Box<Character>,
}

/// A command that could not run, with the reason. The character is
/// unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub reason: String,
    /// The reason is a question ("Not enough Ammunition. Treat as Single
    /// Shot?"): the UI may ask it and send a follow-up command.
    pub confirm: bool,
}

impl Rejected {
    pub fn new(reason: impl Into<String>) -> Rejected {
        Rejected { reason: reason.into(), confirm: false }
    }
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Rejected {}

/// Every GUID the character holds: each `<guid>` in the document, and the
/// skills, knowledge skills and specializations kept outside it. A new
/// GUID must be none of these.
fn guids_in_use(ch: &Character) -> Vec<String> {
    fn walk(e: &crate::xml::Element, out: &mut Vec<String>) {
        for c in e.elements() {
            if c.name == "guid" {
                let t = c.text();
                if !t.trim().is_empty() {
                    out.push(t.trim().to_owned());
                }
            } else {
                walk(c, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&ch.doc, &mut out);
    for s in &ch.skills {
        out.push(s.guid.clone());
        out.extend(s.specs.iter().map(|p| p.guid.clone()));
    }
    for k in &ch.knowledge_skills {
        out.push(k.guid.clone());
        out.extend(k.specs.iter().map(|p| p.guid.clone()));
    }
    out
}

/// Apply one command. This is the only way the GUI and the CLI change a
/// character. On success the derived state (essence loss) is refreshed as
/// after any edit and the character is marked modified; on failure it is
/// left exactly as it was.
pub fn apply(ch: &mut Character, engine: &Engine, env: &Envelope) -> Result<Applied, Rejected> {
    env.cmd.check_numbers()?;
    let before = ch.clone();
    let _scope = crate::dice::deterministic(env.seed, env.at_iso());
    crate::dice::reserve_guids(guids_in_use(ch));
    let rules_matter = env.cmd.affects_rules();
    let essence_before = if rules_matter { Some(essence_key(ch, engine)) } else { None };
    match run::run(ch, engine, &env.cmd) {
        Ok(run::Done::Unchanged) => {
            *ch = before.clone();
            Ok(Applied { description: String::new(), message: None, count: None, changed: false, before: Box::new(before) })
        }
        Ok(run::Done::Changed { message, count }) => {
            // As loading does (LB-44): what is saved is what is in memory.
            ch.improvements.list.iter_mut().for_each(crate::improvement::Improvement::clamp_values);
            if let Some(key) = essence_before {
                refresh_derived(ch, engine, key, matches!(env.cmd, Command::FinishCreation | Command::FinishCreationAnyway));
            }
            ch.dirty = true;
            let description = describe::describe(&env.cmd, &before, ch, engine);
            Ok(Applied { description, message, count, changed: true, before: Box::new(before) })
        }
        Err(e) => {
            *ch = before;
            Err(e)
        }
    }
}

/// Apply envelopes in order, stopping at the first rejection.
pub fn replay(ch: &mut Character, engine: &Engine, log: &[Envelope]) -> Result<(), (usize, Rejected)> {
    for (i, env) in log.iter().enumerate() {
        apply(ch, engine, env).map_err(|e| (i, e))?;
    }
    Ok(())
}

/// What decides whether career mode refreshes essence loss: Chummer
/// refreshes when the essence or the essence at special start changed.
fn essence_key(ch: &Character, engine: &Engine) -> (f64, Option<f64>) {
    (engine.sheet(ch).essence, crate::essence_loss::essence_at_special_start(ch))
}

/// What the GUI did after every change: creation mode regenerates the
/// essence-loss improvements; career mode does when the essence key moved
/// (it may burn karma levels, so not on every change).
///
/// Finishing creation always refreshes: the GUI compared against the key
/// from when the character was opened, and a repeated career-mode refresh
/// burns nothing.
fn refresh_derived(ch: &mut Character, engine: &Engine, essence_before: (f64, Option<f64>), always: bool) {
    let store = engine.store_for_character(ch);
    let rules = engine.rules_for(ch);
    if always || !ch.created || essence_key(ch, engine) != essence_before {
        crate::essence_loss::refresh(ch, &store, &rules);
    }
}

/// The canonical form: the saved XML without what depends on the program
/// rather than the character: `<chummerrsversion>`, and the export-only
/// totals saving stamps in (`<totaless>`, each attribute's
/// `<totalvalue>`). So a saved and reloaded character, or the same
/// character on another chummer-rs version, has the same form.
pub fn canonical(ch: &Character) -> String {
    canonical_document(ch).to_xml_string()
}

/// [`canonical`] as a document.
pub fn canonical_document(ch: &Character) -> crate::xml::Element {
    let mut doc = ch.to_document();
    doc.children.retain(|n| !matches!(n, crate::xml::Node::Element(e) if e.name == "chummerrsversion" || e.name == "totaless"));
    if let Some(attrs) = doc.child_mut("attributes") {
        for a in attrs.elements_mut() {
            a.children.retain(|n| !matches!(n, crate::xml::Node::Element(e) if e.name == "totalvalue"));
        }
    }
    doc
}

/// BLAKE3 of the canonical form. Equal hashes mean equal characters
/// (saved files equal up to the parts [`canonical`] leaves out).
pub fn state_hash(ch: &Character) -> [u8; 32] {
    *blake3::hash(canonical(ch).as_bytes()).as_bytes()
}

/// A hash as lowercase hex.
pub fn hex(hash: &[u8; 32]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The whole character, compressed (LZMA, as `.chum5lz`).
pub fn snapshot(ch: &Character) -> Vec<u8> {
    crate::chum5lz::compress(canonical(ch).as_bytes()).expect("compressing in memory")
}

#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("not a snapshot: {0}")]
    Data(#[from] std::io::Error),
    #[error("snapshot is not UTF-8")]
    Utf8,
    #[error(transparent)]
    Load(#[from] LoadError),
}

/// A character from a [`snapshot`].
pub fn restore(bytes: &[u8]) -> Result<Character, RestoreError> {
    let xml = crate::chum5lz::decompress(bytes)?;
    let xml = String::from_utf8(xml).map_err(|_| RestoreError::Utf8)?;
    Ok(Character::from_str(&xml)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_round_trips() {
        for c in Command::examples() {
            let env = Envelope::new(c, 42, 1_700_000_000_123, "gm");
            let json = env.to_json();
            let back = Envelope::from_json(&json).unwrap();
            assert_eq!(back.to_json(), json);
            let bytes = env.to_bytes();
            let back = Envelope::from_bytes(&bytes).unwrap();
            assert_eq!(back.to_json(), json, "postcard {json}");
        }
    }

    #[test]
    fn examples_cover_every_variant() {
        // A new variant needs an example: count the variant names in the
        // JSON tags against the enum's.
        let names: std::collections::BTreeSet<String> = Command::examples()
            .iter()
            .map(|c| {
                let v = serde_json::to_value(c).unwrap();
                match v {
                    serde_json::Value::String(s) => s,
                    serde_json::Value::Object(m) => m.keys().next().unwrap().clone(),
                    _ => unreachable!(),
                }
            })
            .collect();
        let src = include_str!("command.rs");
        let body = &src[src.find("pub enum Command {").unwrap()..src.find("impl Command {").unwrap()];
        let declared = body
            .lines()
            .map(str::trim)
            .filter(|l| l.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            .map(|l| l.split(|c: char| !c.is_alphanumeric()).next().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(names, declared);
    }

    #[test]
    fn scoped_guids_and_time_follow_the_seed() {
        let one = {
            let _s = crate::dice::deterministic(7, "2070-01-02T03:04:05".into());
            (crate::items::new_guid(), crate::items::new_guid(), crate::chargen::now_iso())
        };
        let two = {
            let _s = crate::dice::deterministic(7, "2070-01-02T03:04:05".into());
            (crate::items::new_guid(), crate::items::new_guid(), crate::chargen::now_iso())
        };
        assert_eq!(one, two);
        assert_ne!(one.0, one.1);
        assert_eq!(one.2, "2070-01-02T03:04:05");
        // Outside the scope GUIDs are random again.
        assert_ne!(crate::items::new_guid(), one.0);
        let g = &one.0;
        assert_eq!(g.len(), 36);
        assert_eq!(&g[14..15], "4");
    }
}
