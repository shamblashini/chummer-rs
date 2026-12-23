//! What each [`Command`] does: the calls the GUI used to make directly.

use super::{Command, ImprovementRef, RecordRef, Rejected};
use crate::career::{self, CareerRules, NuyenExpenseType};
use crate::character::Character;
use crate::data::{self, DataStore, Record};
use crate::engine::Engine;
use crate::items::magic::{account, martialart, mentor, metamagic, power, spell, spirit};
use crate::items::{self, edit, lifestyle};
use crate::play::{ai, ammo, matrix, vehicle};
use crate::{calendar, chargen, contacts, custom_improvement as custom, format};

/// How a command ended.
pub(super) enum Done {
    /// Nothing to change (the value was already set, the item is gone).
    Unchanged,
    Changed { message: Option<String>, count: Option<usize> },
}

type R = Result<Done, Rejected>;

fn changed() -> R {
    Ok(Done::Changed { message: None, count: None })
}

fn said(message: impl Into<String>) -> R {
    Ok(Done::Changed { message: Some(message.into()), count: None })
}

/// The usual "returns true if it changed anything".
fn flag(b: bool) -> R {
    if b {
        changed()
    } else {
        Ok(Done::Unchanged)
    }
}

fn reject<E: std::fmt::Display>(e: E) -> Rejected {
    Rejected::new(e.to_string())
}

/// A field a command names becomes an element name in the save.
fn field_name(key: &str) -> Result<(), Rejected> {
    if crate::xml::is_name(key) {
        Ok(())
    } else {
        Err(Rejected::new(format!("{key:?} is not a field name")))
    }
}

/// Chummer's `Message_SpellLimit`, when a spell is added past the creation limit.
const SPELL_LIMIT: &str = "You cannot have more spells, rituals or alchemical preparations than twice your MAG score. Ref: Page 69, SR5 Core.";

/// The character fields `SetField` may set, the ones the GUI edits: the
/// personal details and long texts (`INFO_FIELDS`, `TEXT_FIELDS`; not the
/// metatype, which `ChangeMetatype` changes), the reputation values, the
/// rigging rules choice and, while creating, the karma spent on nuyen.
/// Other fields (initiative dice, rule flags such as `ignorerules`, the
/// MAG split) change through their own commands or not at all.
fn settable_field(ch: &Character, engine: &Engine, key: &str, value: &str) -> Result<(), Rejected> {
    use crate::character::{INFO_FIELDS, TEXT_FIELDS};
    let whole = |max: i32| -> Result<(), Rejected> {
        match value.trim().parse::<i32>() {
            Ok(v) if (0..=max).contains(&v) => Ok(()),
            _ => Err(Rejected::new(format!("{value:?} is not a value for {key} (0 to {max})"))),
        }
    };
    match key {
        "metatype" | "metavariant" => Err(Rejected::new("The metatype changes through Change Metatype")),
        k if INFO_FIELDS.iter().chain(TEXT_FIELDS).any(|(f, _)| *f == k) => Ok(()),
        "streetcred" | "notoriety" | "publicawareness" => whole(i32::MAX),
        crate::play::rigging::RULES_FIELD if matches!(value, "" | "simple") => Ok(()),
        "nuyenbp" => {
            creating(ch).map_err(|_| Rejected::new("In career mode karma is no longer spent on nuyen"))?;
            let max = engine.settings().resolve_for(ch).map_or(10, |s| s.nuyen_max_karma()) + crate::expr::standard_round(ch.improvements.val("NuyenMaxBP", None));
            whole(max)
        }
        _ => Err(Rejected::new(format!("{key} cannot be set directly"))),
    }
}

/// A record of kind `tag` (`items::KINDS`).
fn with_record<T>(store: &DataStore, file: &str, container: &str, item: &str, r: &RecordRef, f: impl FnOnce(Record<'_>) -> Result<T, Rejected>) -> Result<T, Rejected> {
    let doc = store.doc(file).map_err(reject)?;
    let rec = (!r.id.is_empty()).then(|| data::find(&doc, container, item, &r.id)).flatten().or_else(|| data::find(&doc, container, item, &r.name));
    match rec {
        Some(rec) => f(rec),
        None => Err(Rejected::new(format!("{} is not in {file}", if r.name.is_empty() { &r.id } else { &r.name }))),
    }
}

/// The improvement `at` names, if it is still where the command saw it.
fn improvement(ch: &Character, at: &ImprovementRef) -> Result<usize, Rejected> {
    let i = at.index as usize;
    match ch.improvements.list.get(i) {
        Some(imp) if imp.source_name == at.source => Ok(i),
        _ => Err(Rejected::new("the improvement has changed; try again")),
    }
}

fn skill_mut<'a>(ch: &'a mut Character, guid: &str) -> Result<&'a mut crate::skills::Skill, Rejected> {
    ch.skills.iter_mut().find(|s| s.guid.eq_ignore_ascii_case(guid)).ok_or_else(|| Rejected::new(format!("no skill {guid}")))
}

/// `Skill.CanHaveSpecs`: not exotic, and a rating to specialize
/// (`KnowledgeSkill.CanHaveSpecs`: also not a native language).
fn can_specialize(ch: &Character, engine: &Engine, guid: &str) -> Result<(), Rejected> {
    let sheet = engine.sheet(ch);
    let v = sheet.skills.iter().chain(&sheet.knowledge_skills).find(|s| s.guid.eq_ignore_ascii_case(guid)).ok_or_else(|| Rejected::new(format!("no skill {guid}")))?;
    let exotic = ch.skills.iter().find(|s| s.guid.eq_ignore_ascii_case(guid)).is_some_and(|s| engine.catalog.get(&s.suid).is_some_and(|d| d.exotic));
    if exotic {
        return Err(Rejected::new(format!("{} takes its weapon as its specific, not a specialization", v.name)));
    }
    if v.native {
        return Err(Rejected::new(format!("{} is a native language: it has no specialization", v.name)));
    }
    if v.total_base <= 0 {
        return Err(Rejected::new(format!("{} needs a rating before it can have a specialization", v.name)));
    }
    Ok(())
}

fn knowledge_mut<'a>(ch: &'a mut Character, guid: &str) -> Result<&'a mut crate::skills::KnowledgeSkill, Rejected> {
    ch.knowledge_skills.iter_mut().find(|s| s.guid.eq_ignore_ascii_case(guid)).ok_or_else(|| Rejected::new(format!("no knowledge skill {guid}")))
}

fn group_mut<'a>(ch: &'a mut Character, name: &str) -> Result<&'a mut crate::skills::SkillGroup, Rejected> {
    ch.skill_groups.iter_mut().find(|g| g.name == name).ok_or_else(|| Rejected::new(format!("no skill group {name}")))
}

fn attribute_mut<'a>(ch: &'a mut Character, name: &str) -> Result<&'a mut crate::attributes::Attribute, Rejected> {
    ch.attribute_mut(name).ok_or_else(|| Rejected::new(format!("no attribute {name}")))
}

/// Points and karma levels are set outright only while creating.
fn creating(ch: &Character) -> Result<(), Rejected> {
    if ch.created {
        return Err(Rejected::new("In career mode this is raised with karma, not set"));
    }
    Ok(())
}

/// A value for `what` from 0 to `max`; one above `max` that is already
/// there (an old save, a changed setting) may stay or be lowered.
fn in_range(what: &str, value: i32, current: i32, max: i32) -> Result<(), Rejected> {
    if value < 0 || value > max.max(current) {
        return Err(Rejected::new(format!("{value} is out of range for {what} (0 to {})", max.max(current).max(0))));
    }
    Ok(())
}

fn attribute_values(ch: &Character, engine: &Engine, store: &DataStore, name: &str) -> Result<crate::calc::AttributeValues, Rejected> {
    if ch.attribute(name).is_none() {
        return Err(Rejected::new(format!("no attribute {name}")));
    }
    Ok(crate::calc::attribute_values_with(ch, name, &engine.rules_for(ch), Some(store)))
}

/// The skill's group, when it has points (bought or free).
fn group_with_points(ch: &Character, engine: &Engine, guid: &str) -> Option<String> {
    let s = ch.skills.iter().find(|s| s.guid.eq_ignore_ascii_case(guid))?;
    let def = engine.catalog.get(&s.suid)?;
    let g = ch.skill_groups.iter().find(|g| !g.name.is_empty() && g.name == def.group)?;
    (g.base + ch.improvements.val_int("SkillGroupBase", Some(&g.name)) > 0).then(|| g.name.clone())
}

/// The most points or karma levels an active skill takes while creating:
/// the settings' maximum plus `Skill` improvements' maximum (Aptitude).
fn skill_cap(ch: &Character, engine: &Engine, guid: &str) -> i32 {
    let cap = engine.rules_for(ch).max_skill_rating_create;
    let Some(s) = ch.skills.iter().find(|s| s.guid.eq_ignore_ascii_case(guid)) else { return cap };
    let Some(def) = engine.catalog.get(&s.suid) else { return cap };
    let key = if def.exotic && !s.specific.is_empty() { format!("{} ({})", def.name, s.specific) } else { def.name.clone() };
    cap + ch.improvements.of_kind("Skill").filter(|i| i.improved_name == key).map(|i| i.max as i32).sum::<i32>()
}

/// An item's rating or quantity (`what`) is set only while creating and
/// only on items bought on their own: in career mode a higher rating or
/// quantity is bought (Chummer's career screen has no such spinners),
/// and an item that comes with its parent keeps what the data gives it.
/// `using_up`: a quantity lowered in career mode (one used, no refund).
fn editable_amount(ch: &Character, guid: &str, what: &str, using_up: bool) -> Result<(), Rejected> {
    let name = edit::find(ch, guid).map(|e| e.get("name")).ok_or_else(|| Rejected::new(format!("no item with guid {guid}")))?;
    if ch.created && !using_up {
        return Err(Rejected::new(format!("In career mode the {what} of {name} cannot be raised or set: buy more instead")));
    }
    if edit::is_included(ch, guid) {
        return Err(Rejected::new(format!("{name} comes with its parent item: its {what} cannot be changed")));
    }
    Ok(())
}

/// A quantity is a whole number of at least 1, except for currency
/// (`SelectGear` gives the Currency category two decimals).
fn valid_quantity(ch: &Character, guid: &str, qty: f64) -> Result<(), Rejected> {
    let e = edit::find(ch, guid).ok_or_else(|| Rejected::new(format!("no item with guid {guid}")))?;
    let fractional = e.name == "gear" && e.get("category") == "Currency";
    if qty <= 0.0 || (!fractional && (qty < 1.0 || qty.fract() != 0.0)) {
        let n = crate::improvement::fmt_num(qty);
        return Err(Rejected::new(if fractional { format!("{n} is not a quantity: it must be more than 0") } else { format!("{n} is not a quantity: it must be a whole number of at least 1") }));
    }
    Ok(())
}

/// How far items are over their capacity (used beyond total, or vehicle
/// slots), taken before a change, to refuse a change that puts one of them
/// further over when the settings enforce capacity
/// (`place::enforces_capacity`). An item already over (an old save, a
/// setting switched on later) may stay so, but not get worse.
struct Overflow {
    before: Vec<(String, f64)>,
    rules: crate::items::vehicle::VehicleRules,
}

impl Overflow {
    /// A vehicle's room is counted as the settings say (by Rigger 5
    /// category, `vehicle::room`); other items by their capacity.
    fn over(ch: &Character, guid: &str, rules: &crate::items::vehicle::VehicleRules) -> f64 {
        match edit::find(ch, guid) {
            Some(e) if e.name == "vehicle" => f64::from(crate::items::vehicle::room(e, rules).over()),
            _ => edit::capacity(ch, guid).map_or(0.0, |(used, total)| (used - total).max(0.0)),
        }
    }

    /// Note the items `guids` (empty ones are skipped), when enforced.
    fn watch<'a>(ch: &Character, engine: &Engine, guids: impl IntoIterator<Item = &'a str>) -> Overflow {
        let rules = crate::items::vehicle::VehicleRules { ignore_rules: ch.flag("ignorerules"), ..engine.rules_for(ch).vehicle };
        let before = if items::place::enforces_capacity(ch, engine) {
            guids.into_iter().filter(|g| !g.is_empty()).map(|g| (g.to_owned(), Self::over(ch, g, &rules))).collect()
        } else {
            Vec::new()
        };
        Overflow { before, rules }
    }

    /// Refuse when one of the items is further over than before; `item`
    /// names what was added or changed, for the message.
    fn check(&self, ch: &Character, item: &str) -> Result<(), Rejected> {
        for (g, was) in &self.before {
            if Self::over(ch, g, &self.rules) > was + 1e-9 {
                let place = edit::find(ch, g).map(|e| e.get("name")).unwrap_or_default();
                let name = edit::find(ch, item).map(|e| e.get("name")).unwrap_or_else(|| "It".into());
                let fmt = crate::improvement::fmt_num;
                if let Some(crate::items::vehicle::Room::Categories(cats)) = edit::find(ch, g).filter(|e| e.name == "vehicle").map(|e| crate::items::vehicle::room(e, &self.rules)) {
                    if let Some(c) = cats.iter().find(|c| c.used > c.total) {
                        return Err(Rejected::new(format!("{name} does not fit: {place} would use {} of its {} {} mod slots", c.used, c.total, c.category.to_lowercase())));
                    }
                }
                let (used, total) = edit::capacity(ch, g).unwrap_or_default();
                let what = if edit::find(ch, g).is_some_and(|e| e.name == "vehicle") { "mod slots" } else { "capacity" };
                return Err(Rejected::new(format!("{name} does not fit: {place} would use {} of its {} {what}", fmt(used), fmt(total))));
            }
        }
        Ok(())
    }
}

/// Essence before a change of ware, to refuse ware that takes it below 0
/// (SR5 p. 52: at 0 the character dies; Essence exactly 0 is left to the
/// creation issues, which want more than 0). Essence already below 0 (an
/// old save) may stay, but not fall further. Not checked for characters
/// without Essence or that ignore the rules.
struct EssenceWatch {
    before: f64,
}

impl EssenceWatch {
    fn watch(ch: &Character, engine: &Engine) -> Option<EssenceWatch> {
        if ch.flag("ignorerules") || ch.attribute("ESS").is_some_and(|a| a.metatype_max <= 0) {
            return None;
        }
        Some(EssenceWatch { before: engine.sheet(ch).essence })
    }

    fn check(&self, ch: &Character, engine: &Engine, name: &str) -> Result<(), Rejected> {
        let after = engine.sheet(ch).essence;
        if after < -1e-9 && after < self.before - 1e-9 {
            return Err(Rejected::new(format!("{name} would take Essence below 0 ({})", crate::improvement::fmt_num(after))));
        }
        Ok(())
    }
}

pub(super) fn run(ch: &mut Character, engine: &Engine, cmd: &Command) -> R {
    use Command::*;
    let store = engine.store_for_character(ch);
    let store = &*store;
    match cmd {
        // ----- fields and settings -----
        SetField { key, value } => {
            field_name(key)?;
            settable_field(ch, engine, key, value)?;
            ch.set_field(key, value.clone());
            changed()
        }
        SetKarma { value } => {
            ch.karma = *value;
            changed()
        }
        SetNuyen { value } => {
            ch.nuyen = *value;
            changed()
        }
        ChangeMetatype { choice } => {
            let before = super::canonical(ch);
            chargen::rebuild::apply(ch, engine, choice).map_err(Rejected::new)?;
            flag(super::canonical(ch) != before)
        }
        SwitchSettings { key } => {
            let preset = engine.settings().find_in(key, ch.settings_scope.as_deref()).cloned().ok_or_else(|| Rejected::new(format!("no settings preset {key}")))?;
            crate::settings::switch_character(ch, &preset).map_err(Rejected::new)?;
            changed()
        }

        // ----- creation -----
        // Career mode raises these with karma (RaiseAttribute, RaiseSkill,
        // RaiseSkillGroup, LearnKnowledgeSkill), which charge for it.
        SetAttributeBase { attribute, value } => {
            creating(ch)?;
            let v = attribute_values(ch, engine, store, attribute)?;
            in_range(attribute, *value, v.base, (v.total_max - v.total_min - v.free_base - v.karma).max(v.base))?;
            attribute_mut(ch, attribute)?.base = *value;
            changed()
        }
        SetAttributeKarma { attribute, value } => {
            creating(ch)?;
            let v = attribute_values(ch, engine, store, attribute)?;
            in_range(attribute, *value, v.karma, v.total_max - v.total_base)?;
            attribute_mut(ch, attribute)?.karma = *value;
            changed()
        }
        SetSkillBase { skill, value } => {
            creating(ch)?;
            let cap = skill_cap(ch, engine, skill);
            let group = group_with_points(ch, engine, skill);
            let s = skill_mut(ch, skill)?;
            in_range("the skill", *value, s.base, cap)?;
            // They would not count (points of its group stand in place of
            // the skill's own).
            if let Some(g) = group.filter(|_| *value > s.base) {
                return Err(Rejected::new(format!("the {g} group has points, so skill points cannot raise this skill: raise it with karma, or take the points out of the group")));
            }
            s.base = *value;
            changed()
        }
        SetSkillKarma { skill, value } => {
            creating(ch)?;
            let cap = skill_cap(ch, engine, skill);
            let s = skill_mut(ch, skill)?;
            in_range("the skill", *value, s.karma, cap)?;
            s.karma = *value;
            changed()
        }
        SetKnowledgeBase { skill, value } => {
            creating(ch)?;
            let cap = engine.rules_for(ch).max_skill_rating_create;
            let s = knowledge_mut(ch, skill)?;
            in_range(&s.name.clone(), *value, s.base, cap)?;
            s.base = *value;
            changed()
        }
        SetKnowledgeKarma { skill, value } => {
            creating(ch)?;
            let cap = engine.rules_for(ch).max_skill_rating_create;
            let s = knowledge_mut(ch, skill)?;
            in_range(&s.name.clone(), *value, s.karma, cap)?;
            s.karma = *value;
            changed()
        }
        SetGroupBase { group, value } => {
            creating(ch)?;
            let cap = engine.rules_for(ch).max_skill_rating_create;
            let g = group_mut(ch, group)?;
            in_range(group, *value, g.base, cap)?;
            g.base = *value;
            changed()
        }
        SetGroupKarma { group, value } => {
            creating(ch)?;
            let cap = engine.rules_for(ch).max_skill_rating_create;
            let g = group_mut(ch, group)?;
            in_range(group, *value, g.karma, cap)?;
            g.karma = *value;
            changed()
        }
        AddKnowledgeSkill { name, kind, native } => {
            creating(ch)?;
            chargen::add_knowledge_skill(ch, name, kind, *native);
            changed()
        }
        RemoveKnowledgeSkill { skill } => {
            chargen::remove_knowledge_skill(ch, skill);
            changed()
        }
        AddSpecialization { skill, name } => {
            if ch.created {
                return Err(Rejected::new("in career mode a specialization is bought with karma"));
            }
            can_specialize(ch, engine, skill)?;
            chargen::add_specialization(ch, skill, name).map_err(Rejected::new)?;
            changed()
        }
        SetSpecialization { skill, name } => {
            if ch.created {
                return Err(Rejected::new("in career mode a specialization is bought with karma"));
            }
            if !name.trim().is_empty() {
                can_specialize(ch, engine, skill)?;
            }
            flag(chargen::set_specialization(ch, skill, name).map_err(Rejected::new)?)
        }
        SetTradition { name } => {
            chargen::set_tradition(ch, store, name).map_err(Rejected::new)?;
            changed()
        }
        AddLifeModule { module, version } => {
            chargen::add_life_module(ch, store, module, version.as_deref()).map_err(Rejected::new)?;
            changed()
        }
        FinishCreation | FinishCreationAnyway => {
            if ch.created {
                return Ok(Done::Unchanged);
            }
            let anyway = matches!(cmd, FinishCreationAnyway);
            let settings = engine.settings().resolve_for(ch).cloned().ok_or_else(|| Rejected::new("the character's settings preset is missing"))?;
            let rules = engine.rules_for(ch);
            let sheet = crate::calc::compute(ch, &rules, Some(store), Some(&engine.catalog));
            let budget = chargen::budget_with(ch, &sheet, &rules, &settings, Some(store));
            if !anyway {
                if let Some(p) = chargen::validity_problems(ch, &sheet, &budget, &settings, Some(store)).first() {
                    return Err(Rejected::new(format!("creation can't be finished yet: {p}")));
                }
            }
            chargen::finalize(ch, &budget, &settings, anyway);
            changed()
        }

        // ----- career karma -----
        RaiseAttribute { attribute } => said(career::improve_attribute(ch, engine, attribute).map_err(reject)?),
        RaiseSkill { skill } => said(career::improve_skill(ch, engine, skill).map_err(reject)?),
        RaiseSkillGroup { group } => said(career::improve_skill_group(ch, engine, group).map_err(reject)?),
        BuySpecialization { skill, name } => said(career::buy_specialization(ch, engine, skill, name).map_err(reject)?),
        LearnKnowledgeSkill { name, kind } => said(career::learn_knowledge_skill(ch, engine, name, kind).map_err(reject)?),
        Initiate { options } => said(career::add_initiation_grade(ch, engine, *options).map_err(reject)?),
        RemoveInitiationGrade => said(career::remove_creation_grade(ch).map_err(reject)?),
        SustainSpell { spell, force, focus } => {
            crate::play::sustain::sustain(ch, spell, *force, focus.as_deref()).map_err(reject)?;
            changed()
        }
        ReleaseSpell { entry } => {
            if !crate::play::sustain::release(ch, entry) {
                return Err(reject("That spell is not sustained".to_owned()));
            }
            changed()
        }
        SetSustainedNote { entry, note } => flag(crate::play::sustain::set_note(ch, entry, note)),
        SetHoldsItems { guid, on, capacity } => flag(edit::set_holds_items(ch, guid, *on, *capacity).map_err(Rejected::new)?),
        ReorderItem { item, before } => flag(edit::reorder(ch, item, before.as_deref()).map_err(Rejected::new)?),
        SaveLoadout { name } => {
            crate::items::loadout::save(ch, name).map_err(Rejected::new)?;
            changed()
        }
        ApplyLoadout { loadout } => flag(crate::items::loadout::apply(ch, store, loadout).map_err(Rejected::new)?),
        RenameLoadout { loadout, name } => flag(crate::items::loadout::rename(ch, loadout, name).map_err(Rejected::new)?),
        RemoveLoadout { loadout } => flag(crate::items::loadout::remove(ch, loadout).map_err(Rejected::new)?),
        DockDrone { drone, dock } => flag(crate::items::dock::set_dock(ch, drone, dock.as_deref()).map_err(Rejected::new)?),
        SetDroneDeployed { drone, out } => flag(crate::items::dock::set_deployed(ch, drone, *out).map_err(Rejected::new)?),
        SetAccessoryMount { accessory, mount } => flag(crate::items::weapon::set_mount(ch, store, accessory, mount).map_err(Rejected::new)?),
        SetIgnoreRules { on } => {
            ch.set_field("ignorerules", if *on { "True" } else { "False" });
            said(if *on { "The rules are ignored for this character".to_owned() } else { "The rules apply again".to_owned() })
        }
        UndoExpense { entry } => {
            career::undo_expense(ch, engine, entry).map_err(reject)?;
            changed()
        }
        ManualExpense { karma, gain, expense } => {
            let rules = CareerRules::for_character(engine, ch);
            let r = match (karma, gain) {
                (true, true) => career::karma_gained(ch, &rules, expense),
                (true, false) => career::karma_spent(ch, &rules, expense),
                (false, true) => career::nuyen_gained(ch, &rules, expense),
                (false, false) => career::nuyen_spent(ch, &rules, expense),
            };
            r.map_err(reject)?;
            changed()
        }

        // ----- career actions -----
        SpendEdge => {
            career::spend_edge(ch, engine).map_err(reject)?;
            changed()
        }
        RegainEdge => {
            career::regain_edge(ch).map_err(reject)?;
            changed()
        }
        BurnEdge => {
            career::burn_edge(ch, engine).map_err(reject)?;
            changed()
        }
        SetEdgeUsed { used } => {
            let total = engine.sheet(ch).attr("EDG").max(0);
            flag(career::set_edge_used(ch, total, *used))
        }
        RefreshEdge => flag(career::refresh_edge(ch)),
        BurnStreetCred => {
            career::burn_street_cred(ch, engine).map_err(reject)?;
            changed()
        }
        SetGroupMember { member } => {
            career::set_group_member(ch, engine, *member).map_err(reject)?;
            changed()
        }

        // ----- items -----
        AddItem { tag, record, purchase } => add_item(ch, engine, store, tag, record, purchase),
        RemoveItem { container, guid } => match container.as_str() {
            // Career mode: buying off a negative quality costs karma.
            // Every level goes (`DeleteQuality(blnFullRemoval)`), or none:
            // Chummer refuses when the karma for all levels is not there
            // (a refusal restores the character).
            "qualities" if ch.created => {
                let mut msg = None;
                for g in quality_levels_of(ch, guid, true) {
                    msg = msg.or(career::remove_quality(ch, engine, &g).map_err(reject)?);
                }
                Ok(Done::Changed { message: msg, count: None })
            }
            "qualities" => {
                for g in quality_levels_of(ch, guid, false) {
                    chargen::remove_quality(ch, &g);
                }
                changed()
            }
            // With the weapons it brought (`items::linked`).
            "cyberwares" | "gears" => flag(edit::remove(ch, guid)),
            "critterpowers" => flag(items::magic::critterpower::remove(ch, guid)),
            c => flag(ch.remove_item(c, guid)),
        },
        DeleteItem { guid } => flag(edit::remove(ch, guid)),
        SellItem { guid, fraction } => {
            let v = edit::sell(ch, store, guid, *fraction).map_err(reject)?;
            said(format!("Sold for {}", format::nuyen(v)))
        }
        SetItemRating { guid, rating } => {
            editable_amount(ch, guid, "rating", false)?;
            // Neither its parent nor the item itself may end up holding
            // more than fits (a mod's capacity grows with its rating; an
            // item's own capacity shrinks with it).
            let parent = edit::parent(ch, guid).map(|p| p.get("guid")).unwrap_or_default();
            let watch = Overflow::watch(ch, engine, [parent.as_str(), guid.as_str()]);
            let ware = edit::find(ch, guid).filter(|e| e.name == "cyberware").map(|e| e.get("name"));
            let essence = ware.as_ref().and_then(|_| EssenceWatch::watch(ch, engine));
            edit::apply_rating_change(ch, store, guid, *rating).map_err(Rejected::new)?;
            watch.check(ch, guid)?;
            if let (Some(w), Some(name)) = (essence, ware) {
                w.check(ch, engine, &name)?;
            }
            changed()
        }
        SetQualityLevel { guid, level } => set_quality_level(ch, engine, store, guid, *level),
        SetItemQuantity { guid, qty } => {
            // Career mode: lowering is using some up (Play's "use one");
            // the last one goes with RemoveItem/DeleteItem.
            let now = edit::find(ch, guid).and_then(|e| e.get_f64("qty")).unwrap_or(1.0);
            editable_amount(ch, guid, "quantity", *qty < now)?;
            valid_quantity(ch, guid, *qty)?;
            flag(edit::set_quantity(ch, guid, *qty))
        }
        SetItemEquipped { guid, on } => {
            let done = edit::set_equipped(ch, store, guid, *on);
            if done {
                crate::items::loadout::note_equipped(ch, guid, *on);
            }
            flag(done)
        }
        SetItemWireless { guid, on } => flag(edit::set_wireless(ch, store, guid, *on)),
        SetItemText { guid, field, value } => {
            field_name(field)?;
            let tag = edit::find(ch, guid).map(|e| edit::tag_of(e).to_owned()).unwrap_or_default();
            if !edit::text_field_allowed(&tag, field) {
                // Cost, rating, quantity and the like change through their
                // own commands, which check and charge for them.
                return Err(Rejected::new(format!("{field:?} cannot be set as text")));
            }
            flag(edit::set_text(ch, guid, field, value))
        }
        AddItemLocation { guid, name } => match edit::add_location(ch, guid, name) {
            Some(loc) => flag(edit::set_text(ch, guid, "location", &loc)),
            None => Ok(Done::Unchanged),
        },
        MoveItem { item, to } => {
            let enforce = items::place::enforces_capacity(ch, engine);
            let worth = ch.created.then(|| edit::inventory_value(ch, store));
            match items::place::move_item(ch, store, item, to, enforce) {
                Ok(true) => {
                    // Career mode: a move must not make nuyen (a plugin
                    // priced by its parent, a plugin into a bigger stack).
                    if let Some(before) = worth {
                        let after = edit::inventory_value(ch, store);
                        if (after - before).abs() > 0.005 {
                            let name = edit::find(ch, item).map(|e| e.get("name")).unwrap_or_else(|| "That item".into());
                            return Err(Rejected::new(format!(
                                "Moving {name} to {} would change what your things are worth ({} to {}); in career mode sell it and buy it again there",
                                items::place::place_name(ch, to),
                                format::nuyen(before),
                                format::nuyen(after)
                            )));
                        }
                    }
                    changed()
                }
                Ok(false) => Ok(Done::Unchanged),
                Err(m) => {
                    let name = edit::find(ch, item).map(|e| e.get("name")).unwrap_or_else(|| "That item".into());
                    Err(Rejected::new(m.message(&name, &items::place::place_name(ch, to))))
                }
            }
        }
        AddWeaponMount { vehicle, size } => {
            let watch = Overflow::watch(ch, engine, [vehicle.as_str()]);
            let guid = edit::add_weapon_mount(ch, store, vehicle, size).map_err(Rejected::new)?;
            watch.check(ch, &guid)?;
            changed()
        }
        AddCustomDrug { name, grade, components } => add_custom_drug(ch, store, name, grade, components),
        ApplyKit { kit } => {
            let kit = crate::xml::parse(kit).map_err(reject)?;
            let settings = engine.settings().resolve_for(ch).cloned();
            let report = crate::gm::packs::apply(ch, store, settings.as_ref(), &kit);
            let message = (!report.skipped.is_empty()).then(|| report.skipped.join("\n"));
            Ok(Done::Changed { message, count: Some(report.added.len()) })
        }
        RemoveAiProgram { guid } => {
            items::aiprogram::remove(ch, guid).map_err(Rejected::new)?;
            changed()
        }

        // ----- lifestyles -----
        UpdateLifestyle { guid, options } => flag(lifestyle::update(ch, guid, options)),
        PayLifestyleMonth { guid } => {
            let l = ch.items("lifestyles", "lifestyle").into_iter().find(|l| l.get("guid") == *guid).cloned().ok_or_else(|| Rejected::new("no such lifestyle"))?;
            let cost = lifestyle::monthly_cost(ch, &l);
            career::spend_nuyen(ch, cost, &format!("Lifestyle {}", l.get("name")), NuyenExpenseType::IncreaseLifestyle, guid, 0.0).map_err(reject)?;
            let mut o = lifestyle::Options::from_saved(&l);
            o.months += 1;
            lifestyle::update(ch, guid, &o);
            said(format!("Paid {} for {}", format::nuyen(cost), l.get("name")))
        }
        AddLifestyleQuality { lifestyle: lguid, quality, answer, free } => {
            let r = RecordRef { id: String::new(), name: quality.clone() };
            with_record(store, "lifestyles.xml", "qualities", "quality", &r, |rec| lifestyle::add_quality(ch, store, lguid, rec, answer.as_deref(), *free).map_err(Rejected::new))?;
            said(format!("Added {quality}"))
        }
        RemoveLifestyleQuality { lifestyle: lguid, quality } => flag(lifestyle::remove_quality(ch, lguid, quality)),

        // ----- magic -----
        AddSpell { record, answer, options } => {
            if !ch.created && crate::gm::custom_spell::creation_limit_reached(ch, &engine.sheet(ch)) {
                return Err(Rejected::new(SPELL_LIMIT));
            }
            let name = with_record(store, "spells.xml", "spells", "spell", record, |rec| {
                let name = rec.name();
                if ch.created {
                    career::learn_spell_with(ch, engine, store, rec, answer.as_deref(), options).map_err(reject)?;
                } else {
                    spell::add(ch, store, rec, answer.as_deref(), options);
                }
                Ok(name)
            })?;
            said(if ch.created { format!("Learned {name}") } else { format!("Added {name}") })
        }
        AddCustomSpell { design } => {
            if !ch.created && crate::gm::custom_spell::creation_limit_reached(ch, &engine.sheet(ch)) {
                return Err(Rejected::new(SPELL_LIMIT));
            }
            crate::gm::custom_spell::add(ch, engine, design).map_err(reject)?;
            changed()
        }
        QuickenSpell { spell, karma } => {
            career::quicken_spell(ch, spell, *karma).map_err(reject)?;
            changed()
        }
        SetMentorChoices { mentor: guid, choice1, choice2 } => {
            mentor::set_mentor_choices(ch, store, guid, choice1.as_deref(), choice2.as_deref()).map_err(Rejected::new)?;
            changed()
        }
        ChooseMentor { quality, mentor_type, name } => {
            mentor::add_mentor_for_quality(ch, store, quality, mentor_type, name, None, None).map_err(Rejected::new)?;
            said(format!("{name} is now your mentor; pick its choices below"))
        }
        AddMetamagic { kind, name, answer, grade } => {
            let (file, container, item) = metamagic::data_path(kind);
            let r = RecordRef { id: String::new(), name: name.clone() };
            with_record(store, file, container, item, &r, |rec| {
                if ch.created {
                    career::learn_metamagic(ch, engine, rec, answer.as_deref(), *grade).map(|_| ()).map_err(reject)
                } else {
                    metamagic::add(ch, store, rec, answer.as_deref()).map(|_| ()).map_err(Rejected::new)
                }
            })?;
            said(format!("Added {name}"))
        }
        LearnTechnique { art, technique } => {
            if ch.created {
                career::learn_technique(ch, engine, store, art, technique).map_err(reject)?;
            } else {
                martialart::add_technique(ch, store, art, technique).map_err(Rejected::new)?;
            }
            said(format!("Learned {technique}"))
        }
        BuyPowerPoint => {
            career::buy_power_point(ch, engine).map_err(reject)?;
            said("Bought a power point")
        }
        SetPowerRating { power: guid, rating } => set_power_rating(ch, engine, store, guid, *rating),
        SetSpiritState { spirit: guid, force, services, bound, fettered } => {
            let s = ch.items("spirits", "spirit").into_iter().find(|s| s.get("guid") == *guid).cloned().ok_or_else(|| Rejected::new("no such spirit"))?;
            let was = s.get_bool("fettered").unwrap_or(false);
            if ch.created && *fettered != was {
                // Career mode: fettering costs karma (Spirit.Fettered).
                career::set_spirit_fettered(ch, engine, guid, *fettered).map_err(reject)?;
                said(if *fettered { format!("Fettered {}", s.get("name")) } else { format!("Released {}", s.get("name")) })
            } else {
                flag(spirit::set_state(ch, guid, *force, *services, *bound, *fettered))
            }
        }
        BindFocus { gear } => {
            let message = if ch.created {
                let name = ch.items("gears", "gear").into_iter().find(|g| g.get("guid") == *gear).map(|g| g.get("name")).unwrap_or_default();
                let cost = ch.karma;
                career::bind_focus(ch, engine, gear).map_err(reject)?;
                Some(format!("Bound {name} for {} karma", cost - ch.karma))
            } else {
                account::bind_focus(ch, gear).ok_or_else(|| Rejected::new("this focus cannot be bound"))?;
                None
            };
            account::set_focus_bonded(ch, store, gear, true);
            Ok(Done::Changed { message, count: None })
        }
        UnbindFocus { gear } => {
            account::unbind_focus(ch, gear);
            account::set_focus_bonded(ch, store, gear, false);
            changed()
        }

        // ----- custom improvements -----
        CreateImprovement { form, group, edit } => {
            custom::create(ch, store, form, group, edit.as_deref()).map_err(reject)?;
            changed()
        }
        RemoveImprovement { source } => flag(custom::remove(ch, source)),
        SetImprovementEnabled { at, on } => {
            let i = improvement(ch, at)?;
            flag(custom::set_enabled(ch, i, *on))
        }
        SetImprovementNotes { at, notes } => {
            let i = improvement(ch, at)?;
            custom::set_notes(ch, i, notes);
            changed()
        }
        SetImprovementGroup { at, group } => {
            let i = improvement(ch, at)?;
            custom::set_group(ch, i, group);
            changed()
        }
        SetImprovementGroupEnabled { group, on } => flag(custom::set_group_enabled(ch, group, *on) > 0),
        AddImprovementGroup { name } => flag(custom::add_group(ch, name)),
        RenameImprovementGroup { old, new } => flag(custom::rename_group(ch, old, new)),
        RemoveImprovementGroup { name } => flag(custom::remove_group(ch, name)),

        // ----- contacts -----
        AddContact { kind } => {
            contacts::add(ch, *kind);
            changed()
        }
        ImportContacts { xml } => {
            let n = contacts::import(ch, xml).map_err(Rejected::new)?;
            if n == 0 {
                return Ok(Done::Unchanged);
            }
            Ok(Done::Changed { message: None, count: Some(n) })
        }
        SetContactField { contact, key, value } => {
            field_name(key)?;
            flag(contacts::set_field(ch, contact, key, value))
        }
        SetContactNotes { contact, notes, color } => {
            let text = notes.as_ref().is_some_and(|n| contacts::set_field(ch, contact, "notes", n));
            flag(text | contacts::set_notes_color(ch, contact, *color))
        }
        MoveContact { contact, target, after } => flag(contacts::move_contact(ch, contact, target, *after)),
        MoveContactStep { contact, up } => flag(contacts::move_step(ch, contact, *up)),
        SortContacts { kind, by } => flag(contacts::sort(ch, *kind, *by)),
        RemoveContact { contact } => flag(contacts::remove(ch, contact)),
        LinkContact { contact, file, startup } => flag(contacts::link(ch, contact, std::path::Path::new(file), std::path::Path::new(startup))),
        LinkContactMember { contact, character, name, metatype } => flag(contacts::link_member(ch, contact, character, name, metatype)),
        BringWeapon { from: power } => {
            let made = items::weapon::powers_without_weapon(ch).into_iter().find(|p| p.get_eq_ignore_case("guid", power)).and_then(items::weapon::of_power);
            let Some((w, i)) = made else { return flag(items::linked::grant(ch, store, power)) };
            ch.items_mut("weapons").push(w);
            ch.improvements.list.push(i);
            changed()
        }
        UnlinkContact { contact } => flag(contacts::unlink(ch, contact)),

        // ----- calendar -----
        AddWeek => {
            calendar::add_next_week(ch, None);
            changed()
        }
        AddWeekAt { year, week } => {
            calendar::add_week_at(ch, *year, *week).map_err(Rejected::new)?;
            changed()
        }
        SetWeekNotes { week, notes } => {
            calendar::set_notes(ch, week, notes);
            changed()
        }
        RemoveWeek { week } => flag(calendar::remove_week(ch, week)),

        // ----- play -----
        SetPhysicalDamage { filled } => flag(ai::set_physical_filled(ch, *filled)),
        SetStunDamage { filled } => flag(ai::set_stun_filled(ch, *filled)),
        SetActiveClip { weapon, slot } => flag(ammo::set_active_slot(ch, weapon, *slot as usize)),
        Fire { weapon, mode } => match ammo::fire(ch, weapon, *mode) {
            ammo::Fired::Fired(_) => changed(),
            ammo::Fired::OutOfAmmo => Err(Rejected::new(ammo::OUT_OF_AMMO)),
            ammo::Fired::Cannot(m) => Err(Rejected::new(m)),
            ammo::Fired::Confirm(m) => Err(Rejected { reason: m.to_owned(), confirm: true }),
        },
        SetAmmoRemaining { weapon, count } => flag(ammo::set_remaining(ch, weapon, *count)),
        Reload { weapon, ammo: a, count } => {
            ammo::reload(ch, weapon, a.as_deref(), *count).map_err(Rejected::new)?;
            changed()
        }
        Unload { weapon } => flag(ammo::unload(ch, weapon)),
        SetCharges { weapon, count } => flag(ammo::set_charges(ch, weapon, *count)),
        SetVehicleDamage { vehicle: guid, filled } => {
            let rules = crate::items::vehicle::VehicleRules { ignore_rules: ch.flag("ignorerules"), ..engine.rules_for(ch).vehicle };
            flag(vehicle::set_filled(ch, guid, *filled, &rules))
        }
        SetMatrixDamage { device, filled } => flag(matrix::set_filled(ch, device, *filled)),
        SetActiveCommlink { device, on } => flag(matrix::set_active(ch, device, *on)),
        SetHomeNode { device, on } => flag(matrix::set_home_node(ch, device, *on)),
        SetChoke { weapon, choke } => flag(crate::play::choke::set_choke(ch, weapon, *choke)),
        ReceiveItem { item, hidden } => {
            let guid = items::bundle::unpack_onto(ch, store, item).map_err(Rejected::new)?;
            if let Some(hint) = hidden {
                let container = items::edit::find(ch, &guid).and_then(|e| items::place::top_container(edit::tag_of(e))).unwrap_or_default();
                crate::hidden::set(ch, engine, container, &guid, Some(hint)).map_err(Rejected::new)?;
            }
            changed()
        }
        TakeItem { guid } => {
            items::bundle::take(ch, guid).map_err(Rejected::new)?;
            changed()
        }
        AddPicture { picture } => flag(crate::pictures::add(&mut ch.doc, picture).map_err(Rejected::new)?),
        RemovePicture { id } => flag(crate::pictures::remove(&mut ch.doc, id)),
        SetMatrixIcon { picture } => flag(crate::pictures::set_matrix_icon(&mut ch.doc, picture.as_ref()).map_err(Rejected::new)?),
        SetHidden { container, guid, hidden } => flag(crate::hidden::set(ch, engine, container, guid, hidden.as_deref()).map_err(Rejected::new)?),
        AddHidden { tag, record, purchase, spell, hint } => {
            if purchase.parent.is_some() {
                return Err(Rejected::new("a part of something else can't be hidden: hide the whole item"));
            }
            let lists = |ch: &Character| -> Vec<(&'static str, String)> { crate::hidden::KINDS.iter().flat_map(|(l, t)| ch.items(l, t).into_iter().filter(|e| e.get("parentid").is_empty()).map(|e| (*l, e.get("guid")))).collect() };
            let had: std::collections::HashSet<(&str, String)> = lists(ch).into_iter().collect();
            let add = match spell {
                Some(o) => AddSpell { record: record.clone(), answer: purchase.answer.clone(), options: items::magic::spell::SpellOptions { free_bonus: true, ..o.clone() } },
                None => AddItem { tag: tag.clone(), record: record.clone(), purchase: items::Purchase { free: true, ..purchase.clone() } },
            };
            run(ch, engine, &add)?;
            let new: Vec<_> = lists(ch).into_iter().filter(|x| !had.contains(x)).collect();
            if new.is_empty() {
                return Err(Rejected::new(format!("{} can't be hidden", record.name)));
            }
            for (list, guid) in new {
                crate::hidden::set(ch, engine, list, &guid, Some(hint)).map_err(Rejected::new)?;
            }
            changed()
        }
        Revert { snapshot, .. } => {
            let mut state = super::restore(snapshot).map_err(reject)?;
            if super::canonical(&state) == super::canonical(ch) {
                return Ok(Done::Unchanged);
            }
            state.file = ch.file.clone();
            state.settings_scope = ch.settings_scope.clone();
            *ch = state;
            changed()
        }
    }
}

/// The selection dialog's "Add": in career mode karma (qualities, martial
/// arts, critter powers, programs) or nuyen (equipment) is spent and
/// logged; an item that cannot be paid for is not added.
/// Item kinds paid with nuyen (the others: karma, power points...).
fn nuyen_kind_of(tag: &str) -> bool {
    NUYEN_KINDS.contains(&tag)
}

const NUYEN_KINDS: [&str; 12] = ["gear", "cyberware", "bioware", "armor", "armormod", "weapon", "accessory", "vehicle", "mod", "weaponmount", "lifestyle", "drug"];

fn add_item(ch: &mut Character, engine: &Engine, store: &DataStore, tag: &str, record: &RecordRef, purchase: &items::Purchase) -> R {
    // The cost multiplier is the selection dialog's black-market box:
    // none (1, or 0 = not given) or the 10% discount, which needs a Black
    // Market Pipeline (`BlackMarketDiscount` improvement).
    let m = purchase.cost_multiplier;
    let black_market = (m - 0.9).abs() < 1e-9;
    if !(m == 0.0 || m == 1.0 || black_market) {
        return Err(Rejected::new(format!("{} is not a cost multiplier: only the 10% black-market discount (0.9) is", crate::improvement::fmt_num(m))));
    }
    if black_market && !ch.improvements.list.iter().any(|i| i.enabled && i.kind == "BlackMarketDiscount") {
        return Err(Rejected::new("Only a character with a black-market pipeline buys at the black-market discount"));
    }
    // Free karma purchases (a quality, a martial art, a critter power, a
    // complex form...): added as usual, then nothing is paid: the karma
    // spent comes back and the ledger says "(free)"; at creation the new
    // element is marked so it does not count.
    if purchase.free && !NUYEN_KINDS.contains(&tag) && tag != "lifestylequality" {
        let kind = items::kind(tag).ok_or_else(|| Rejected::new(format!("unknown item kind {tag}")))?;
        let before: std::collections::HashSet<String> = ch.items(kind.container, kind.tag).iter().map(|e| e.get("guid")).collect();
        let ledger = career::expense_guids(ch);
        let paid = items::Purchase { free: false, ..purchase.clone() };
        // Whatever the balance: karma lent for the purchase, then given
        // back with what it spent (a refusal restores the character).
        const LENT: i32 = 1_000_000;
        ch.karma += LENT;
        let r = add_item(ch, engine, store, tag, record, &paid);
        career::waive_karma_since(ch, &ledger);
        ch.karma -= LENT;
        r?;
        let new: Vec<String> = ch.items(kind.container, kind.tag).iter().map(|e| e.get("guid")).filter(|g| !before.contains(g)).collect();
        for g in &new {
            mark_free(ch, tag, g);
        }
        return said(format!("Added {} for free", record.name));
    }
    let kind = items::kind(tag).ok_or_else(|| Rejected::new(format!("unknown item kind {tag}")))?;
    // A custom item: its record made from what the player gave.
    let custom = match &purchase.custom {
        Some(spec) => Some(items::custom::record(tag, kind.data_item, spec).map_err(|e| Rejected::new(format!("A custom item needs: {e}")))?),
        None => None,
    };
    let mut body = |rec: Record<'_>| {
        let name = rec.name();
        // A quality's requirements and how many copies it allows.
        let quality_slots = if tag == "quality" { quality_slots(ch, engine, rec)? } else { None };
        let mut purchase = std::borrow::Cow::Borrowed(purchase);
        if let Some(left) = quality_slots {
            // A level to reach: no more levels than are left.
            let taken = items::quality::taken(ch, rec);
            if purchase.rating > taken + left {
                purchase.to_mut().rating = taken + left;
            }
        }
        let purchase = &*purchase;
        if ch.created && matches!(tag, "quality" | "martialart" | "critterpower" | "aiprogram") {
            let answer = purchase.answer.as_deref();
            match tag {
                "martialart" => career::learn_martial_art(ch, engine, rec, answer),
                "critterpower" => career::learn_critter_power(ch, engine, rec, purchase.rating, answer),
                "aiprogram" => career::learn_ai_program(ch, engine, rec, purchase),
                _ => {
                    // One karma expense per level, as Chummer's loop; a
                    // level that cannot be paid for ends it.
                    let n = chargen::quality_copies_to_add(ch, rec, purchase.rating).min(quality_slots.unwrap_or(i32::MAX));
                    if n == 0 {
                        return Err(Rejected::new(format!("{name} is already at level {}", items::quality::taken(ch, rec))));
                    }
                    let first = career::add_quality(ch, engine, rec, answer).map_err(reject)?;
                    for _ in 1..n {
                        if career::add_quality(ch, engine, rec, answer).is_err() {
                            break;
                        }
                    }
                    Ok(first)
                }
            }
            .map_err(reject)?;
            return said(format!("Added {name}"));
        }
        // Into another item: the purchase rules of the place, as the
        // catalog checks them (kind, categories, mounts, parent details);
        // its capacity after the add, with the rating the item got.
        let parent = purchase.parent.as_deref().filter(|p| !p.is_empty());
        if let Some(pg) = parent {
            let cand = items::place::Candidate::Record { tag, rec: rec.el(), rating: purchase.rating };
            let dest = items::place::Dest::Item(pg.to_owned());
            if let Err(m) = items::place::check(ch, store, cand, &dest, false) {
                return Err(Rejected::new(m.message(&name, &items::place::place_name(ch, &dest))));
            }
        }
        let watch = Overflow::watch(ch, engine, parent);
        let essence = matches!(tag, "cyberware" | "bioware").then(|| EssenceWatch::watch(ch, engine)).flatten();
        // The black-market discount only where the pipeline covers it.
        let discount = black_market && !purchase.free && nuyen_kind_of(tag);
        if discount && items::black_market(ch, store, tag, rec).is_none() {
            return Err(Rejected::new(format!("{name} is not in a category the black-market pipeline covers")));
        }
        let guid = items::add(tag, ch, store, rec, purchase).map_err(|e| Rejected::new(format!("Could not add {name}: {e}")))?;
        if discount {
            // 10% off its price (each kind's cost reads the mark).
            edit::set_text(ch, &guid, "discountedcost", "True");
        }
        // The house rule that restricted or forbidden items cost more:
        // the multiplier it is bought under, kept on the item (a later
        // change of the settings does not reprice what was bought).
        if nuyen_kind_of(tag) && !purchase.free {
            let legality = edit::find(ch, &guid).and_then(|e| items::avail::total(ch, Some(store), e)).map(|a| a.legality);
            let m = match (legality, engine.settings().resolve_for(ch)) {
                (Some(l), Some(st)) => items::legality_cost_multiplier(st, l),
                _ => 1.0,
            };
            if (m - 1.0).abs() > 1e-9 {
                edit::set_text(ch, &guid, "legalitycostmultiplier", &crate::improvement::fmt_num(m));
            }
        }
        edit::settle_new_item(ch, &guid);
        watch.check(ch, &guid)?;
        if let Some(w) = essence {
            w.check(ch, engine, &name)?;
        }
        // Into a location: a top-level item of a kind with locations.
        if let Some(loc) = purchase.location.as_deref().filter(|l| !l.is_empty()) {
            if !edit::has_location(ch, &guid) || !edit::locations(ch, &guid).iter().any(|(g, _)| g.eq_ignore_ascii_case(loc)) {
                return Err(Rejected::new(format!("{name} can't be put in that location")));
            }
            edit::set_text(ch, &guid, "location", loc);
        }
        let mut msg = format!("Added {name}");
        let nuyen_kind = NUYEN_KINDS.contains(&tag);
        // Free: at no cost whatever its price or availability, marked on
        // the item and, in career mode, in the ledger (a 0¥ entry).
        if purchase.free && nuyen_kind {
            // Its record's price kept for what it is worth
            // (`edit::at_list_prices`; the builders may have set it to 0).
            edit::set_text(ch, &guid, "listcost", &rec.el().get("cost"));
            edit::set_text(ch, &guid, "cost", "0");
            edit::set_text(ch, &guid, "addedfree", "True");
            if ch.created {
                let parent_tag = purchase.parent.as_ref().and_then(|p| items::find_by_guid_mut(&mut ch.doc, p).map(|e| e.name.clone()));
                career::record_free_item(ch, tag, parent_tag.as_deref(), &guid).map_err(reject)?;
            }
            return said(format!("Added {name} for free"));
        }
        if ch.created && nuyen_kind {
            // Once for each unit of the stack it goes into (a plugin in
            // 10 commlinks is 10 plugins).
            let cost = edit::value(ch, store, &guid);
            let parent_tag = purchase.parent.as_ref().and_then(|p| items::find_by_guid_mut(&mut ch.doc, p).map(|e| e.name.clone()));
            if cost > 0.0 {
                let note = if discount { " (black-market discount)" } else { "" };
                career::pay_for_item_noted(ch, tag, parent_tag.as_deref(), &guid, cost, note).map_err(reject)?;
                msg = format!("Bought {name} for {}{note}", format::nuyen(cost));
            }
        } else if discount {
            msg = format!("Added {name} at the black-market discount");
        }
        said(msg)
    };
    match &custom {
        Some(el) => body(Record(el)),
        None => with_record(store, kind.file, kind.data_container, kind.data_item, record, body),
    }
}

/// Whether the player may take the quality `rec` (`SelectionShared.
/// RequirementsMet`, as the selection list shows it): its `<required>` and
/// `<forbidden>` conditions, and a copy left under its `<limit>` (one copy
/// unless the data gives a number or `False`). Returns the copies left,
/// `None` for no limit; nothing is checked when the character ignores
/// the rules.
fn quality_slots(ch: &Character, engine: &Engine, rec: Record<'_>) -> Result<Option<i32>, Rejected> {
    use crate::requirements::{self, Check};
    if ch.flag("ignorerules") {
        return Ok(None);
    }
    let sheet = engine.sheet(ch);
    let unmet = requirements::unmet(rec.el(), &Check { ch, sheet: &sheet, ignore_quality: None });
    if !unmet.is_empty() {
        return Err(Rejected::new(format!("{} cannot be taken: {}", rec.name(), unmet.join("; "))));
    }
    match requirements::remaining_quality_slots(rec.el(), ch) {
        Some(0) => Err(Rejected::new(format!("{} is already taken as often as it can be", rec.name()))),
        left => Ok(left.map(|n| i32::try_from(n).unwrap_or(i32::MAX))),
    }
}

/// Marks a karma purchase as free, the way each kind's cost counting
/// knows (qualities: not counted toward karma or the limit; spells and
/// forms: a free bonus; critter powers: no karma).
fn mark_free(ch: &mut Character, tag: &str, guid: &str) {
    let Some(kind) = items::kind(tag) else { return };
    let Some(e) = ch.items_mut(kind.container).elements_mut().find(|e| e.name == kind.tag && e.get_eq_ignore_case("guid", guid)) else { return };
    e.set_child_text("addedfree", "True");
    match tag {
        "quality" => {
            e.set_child_text("contributetobp", "False");
            e.set_child_text("contributetolimit", "False");
        }
        "spell" | "complexform" => e.set_child_text("freebonus", "True"),
        "critterpower" => e.set_child_text("karma", "0"),
        _ => {}
    }
    ch.dirty = true;
}

fn add_custom_drug(ch: &mut Character, store: &DataStore, name: &str, grade: &str, components: &[(String, i32)]) -> R {
    let comps: Vec<(&str, i32)> = components.iter().map(|(n, l)| (n.as_str(), *l)).collect();
    let name = if name.trim().is_empty() { "Custom Drug" } else { name.trim() };
    let d = items::drug::custom_drug(store, name, grade, &comps, &items::new_guid()).map_err(Rejected::new)?;
    let guid = d.get("guid");
    let name = d.get("name");
    let cost = items::drug::cost_with(Some(store), &d);
    items::drug::add_element(ch, d);
    if ch.created && cost > 0.0 {
        career::pay_for_item(ch, "drug", None, &guid, cost).map_err(reject)?;
    }
    said(format!("Added {name} ({} per dose)", format::nuyen(cost)))
}

/// The guids of every level of the quality `guid`: `guid` itself first
/// when `selected_first`, else last (removed after its copies).
fn quality_levels_of(ch: &Character, guid: &str, selected_first: bool) -> Vec<String> {
    let Some(q) = ch.items("qualities", "quality").into_iter().find(|q| q.get_eq_ignore_case("guid", guid)).cloned() else {
        return vec![guid.to_owned()];
    };
    let mut v: Vec<String> = items::quality::level_guids(ch, &q).into_iter().filter(|g| !g.eq_ignore_ascii_case(guid)).collect();
    if selected_first {
        v.insert(0, guid.to_owned());
    } else {
        v.push(guid.to_owned());
    }
    v
}

/// `nudQualityLevel_ValueChanged`: add copies up to `level` (capped at the
/// quality's limit), or remove copies other than `guid` down to it; at 0
/// the quality goes. In career mode each new level costs its karma and
/// each removed level is bought off; a level that cannot be paid for ends
/// the change.
fn set_quality_level(ch: &mut Character, engine: &Engine, store: &DataStore, guid: &str, level: i32) -> R {
    let q = ch.items("qualities", "quality").into_iter().find(|q| q.get_eq_ignore_case("guid", guid)).cloned().ok_or_else(|| Rejected::new("no such quality"))?;
    let doc = store.doc("qualities.xml").map_err(reject)?;
    let key = q.child_text("sourceid").filter(|s| !s.is_empty()).unwrap_or_else(|| q.get("name"));
    let rec = data::find(&doc, "qualities", "quality", &key).ok_or_else(|| Rejected::new(format!("{} is not in the game data", q.get("name"))))?;
    let limit = items::quality::level_editable(&q, rec.el(), ch.created).ok_or_else(|| Rejected::new(format!("{} has no levels", q.get("name"))))?;
    let level = level.clamp(0, limit);
    let mut current = items::quality::levels(ch, &q);
    if level == current {
        return Ok(Done::Unchanged);
    }
    let extra = q.get("extra");
    let answer = (!extra.is_empty()).then_some(extra.as_str());
    let mut done = 0;
    while level > current {
        let r = if ch.created { career::add_quality(ch, engine, rec, answer).map(|_| ()) } else {
            chargen::add_quality_level(ch, store, rec, &q);
            Ok(())
        };
        match r {
            Ok(()) => {}
            Err(e) if done == 0 => return Err(reject(e)),
            Err(_) => break,
        }
        current += 1;
        done += 1;
    }
    while level < current {
        let g = items::quality::level_guids(ch, &q).into_iter().rev().find(|g| !g.eq_ignore_ascii_case(guid)).unwrap_or_else(|| guid.to_owned());
        let r = if ch.created { career::remove_quality(ch, engine, &g).map(|_| ()) } else {
            chargen::remove_quality(ch, &g);
            Ok(())
        };
        match r {
            Ok(()) => {}
            Err(e) if done == 0 => return Err(reject(e)),
            Err(_) => break,
        }
        current -= 1;
        done += 1;
    }
    changed()
}

/// An adept power's level, refused when the power points run out.
fn set_power_rating(ch: &mut Character, engine: &Engine, store: &DataStore, guid: &str, r: i32) -> R {
    let p = ch.items("powers", "power").into_iter().find(|p| p.get("guid") == guid).cloned().ok_or_else(|| Rejected::new("no such power"))?;
    if r == p.get_i32("rating").unwrap_or(1) {
        return Ok(Done::Unchanged);
    }
    let settings = engine.settings().resolve_for(ch).cloned();
    let sheet = engine.sheet(ch);
    let second = settings.as_ref().is_some_and(|s| s.flag("mysadeptsecondmagattribute"));
    let mag = account::adept_mag(ch, &sheet, second);
    let (total, used) = match &settings {
        Some(s) => account::power_points_with(ch, &sheet, s),
        None => account::power_points(ch, &sheet),
    };
    let ignore = ch.flag("ignorerules");
    // Up to the power's maximum (its own, and MAG unless the rules are
    // ignored), as the level box; a saved level above it may stay or go down.
    let max = power::total_maximum_levels(&p, mag, ignore).max(1);
    let now = p.get_i32("rating").unwrap_or(1);
    if r > max && r > now {
        return Err(Rejected::new(format!("{} goes up to level {max}", p.get("name"))));
    }
    let cost_now = power::power_point_cost(ch, &p, mag);
    let mut probe = p.clone();
    probe.set_child_text("rating", r.to_string());
    let cost_new = power::power_point_cost(ch, &probe, mag);
    if !ignore && cost_new > cost_now && used - cost_now + cost_new > total + 1e-9 {
        return Err(Rejected::new(format!("Not enough power points for {} level {r}", p.get("name"))));
    }
    power::set_rating(ch, store, guid, r).map_err(Rejected::new)?;
    changed()
}
