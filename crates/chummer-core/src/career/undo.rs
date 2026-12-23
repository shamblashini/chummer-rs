//! Reversing an expense entry (`tsUndoKarmaExpense_Click` and
//! `tsUndoNuyenExpense_Click` in `CharacterCareer.cs`): reverse what was
//! bought, give back the amount and drop the entry.

use super::karma::{group_karma_unbroken, sync_grades};
use super::ledger::{find_entry, remove_entry, ExpenseEntry, ExpenseType, KarmaExpenseType as K, NuyenExpenseType as N};
use super::nuyen::{find_item_deep_mut, take_item};
use crate::items::magic::account;
use super::{require_career, CareerError};
use crate::character::Character;
use crate::chargen;
use crate::engine::Engine;
use crate::improvement::fmt_num;

/// Undo an entry by guid: reverse its purchase, refund the amount and
/// remove it from the log.
pub fn undo_expense(ch: &mut Character, engine: &Engine, entry_guid: &str) -> Result<(), CareerError> {
    require_career(ch)?;
    let e = find_entry(ch, entry_guid).ok_or_else(|| CareerError::NotFound(format!("expense {entry_guid}")))?;
    let Some(u) = e.undo.clone() else {
        return Err(CareerError::Refused("this entry has no undo history".into()));
    };
    if u.karma_type == K::ImproveInitiateGrade || (e.kind == ExpenseType::Nuyen && u.nuyen_type == N::ImproveInitiateGrade) {
        check_highest_grade(ch, &u.object_id)?;
    }
    match e.kind {
        ExpenseType::Karma => undo_karma_object(ch, engine, &e)?,
        ExpenseType::Nuyen => undo_nuyen_object(ch, &e)?,
    }
    match e.kind {
        ExpenseType::Karma => ch.karma -= e.karma_delta(),
        ExpenseType::Nuyen => ch.nuyen -= e.amount,
    }
    remove_entry(ch, entry_guid);
    ch.dirty = true;
    Ok(())
}

/// Only the highest grade can be undone.
fn check_highest_grade(ch: &Character, grade_guid: &str) -> Result<(), CareerError> {
    let grades = ch.items("initiationgrades", "initiationgrade");
    let max = grades.iter().filter_map(|g| g.get_i32("grade")).max().unwrap_or(0);
    match grades.iter().find(|g| g.get_eq_ignore_case("guid", grade_guid)) {
        Some(g) if g.get_i32("grade").unwrap_or(0) < max => Err(CareerError::Refused("only the highest grade can be undone".into())),
        _ => Ok(()),
    }
}

/// The per-type part of `tsUndoKarmaExpense_Click`.
fn undo_karma_object(ch: &mut Character, engine: &Engine, e: &ExpenseEntry) -> Result<(), CareerError> {
    let u = e.undo.as_ref().expect("checked by caller");
    let id = u.object_id.as_str();
    match u.karma_type {
        K::ImproveAttribute => {
            let rules = super::CareerRules::for_character(engine, ch).rules;
            super::actions::degrade_attribute(ch, &rules, id);
        }
        // What was bought must still be there: undoing the purchase of a
        // quality already removed (or bought off) would refund it twice.
        K::AddQuality => {
            if !ch.items("qualities", "quality").iter().any(|q| q.get_eq_ignore_case("guid", id)) {
                return Err(gone());
            }
            chargen::remove_quality(ch, id);
        }
        K::AddSpell => taken_back(ch.remove_item("spells", id))?,
        K::AddComplexForm => taken_back(ch.remove_item("complexforms", id))?,
        K::AddMetamagic => taken_back(ch.remove_item("metamagics", id) || ch.remove_item("arts", id))?,
        K::AddMartialArt => taken_back(ch.remove_item("martialarts", id))?,
        K::AddCritterPower => taken_back(crate::items::magic::critterpower::remove(ch, id))?,
        K::SkillSpec | K::AddSpecialization => remove_specialization(ch, id),
        K::ImproveSkillGroup => lower_skill_group(ch, engine, id)?,
        K::AddSkill => undo_add_skill(ch, engine, id)?,
        K::ImproveSkill => lower_skill(ch, id),
        K::ImproveInitiateGrade => remove_grade(ch, id),
        K::RemoveQuality => restore_quality(ch, engine, id, &u.extra)?,
        K::JoinGroup => ch.doc.set_child_text("groupmember", "False"),
        K::LeaveGroup => ch.doc.set_child_text("groupmember", "True"),
        K::AddPowerPoint => {
            let pp = ch.doc.get_i32("magsplitadept").unwrap_or(0);
            ch.doc.set_child_text("magsplitadept", (pp - 1).max(0).to_string());
        }
        K::BindFocus => unbind_focus(ch, engine, id),
        K::AddMartialArtTechnique => remove_technique(ch, id),
        K::ManualAdd | K::ManualSubtract | K::QuickeningMetamagic => {}
        // Chummer has no case for these, so its undo refunds the karma and
        // keeps the program. Removing it matches the other purchases.
        K::AddAIProgram | K::AddAIAdvancedProgram => {
            if let Some(by) = crate::items::aiprogram::required_by(ch, &engine.store, id) {
                return Err(CareerError::Refused(format!("{by} requires this program; remove {by} first")));
            }
            crate::items::aiprogram::remove(ch, id).map_err(CareerError::Refused)?;
        }
        // chummer-rs deviates from Chummer here (LB-01): Chummer has no case
        // for this, so the karma is refunded and the spirit stays fettered
        // with the MAG -1. Fettering costs Force x 3 karma and 1 Magic
        // (SG p. 192), so the refund also releases the spirit and gives
        // the Magic back.
        K::SpiritFettering => undo_fettering(ch, id)?,
    }
    Ok(())
}

/// `SpiritFettering` undo: the id is the spirit guid. Release the spirit
/// (which drops the `SpiritFettering` improvement). If the spirit is gone
/// and no other one is fettered, drop any stale improvement.
fn undo_fettering(ch: &mut Character, id: &str) -> Result<(), CareerError> {
    use crate::items::magic::spirit;
    let spirits = ch.items("spirits", "spirit");
    if spirits.iter().any(|s| s.get_eq_ignore_case("guid", id) && s.get_bool("fettered").unwrap_or(false)) {
        spirit::set_fettered(ch, id, false).map_err(CareerError::Refused)?;
    } else if !spirits.iter().any(|s| s.get_bool("fettered").unwrap_or(false)) {
        ch.improvements.list.retain(|i| i.source != spirit::FETTERING_SOURCE);
    }
    Ok(())
}

/// `BindFocus` undo: the id is the focus guid, or a stacked focus guid,
/// or (old files) the focus gear's guid. The gear loses its bonded flag
/// and bonus, the focus is dropped; a stacked focus is only unbonded.
fn unbind_focus(ch: &mut Character, engine: &Engine, id: &str) {
    let gear = ch.items("foci", "focus").into_iter().find(|f| f.get_eq_ignore_case("guid", id)).map(|f| f.get("gearid"));
    if let Some(gear) = gear {
        account::unbind_focus(ch, &gear);
        account::set_focus_bonded(ch, &engine.store, &gear, false);
        return;
    }
    if let Some(stack) = ch.doc.child_mut("stackedfoci").and_then(|c| c.elements_mut().find(|s| s.name == "stackedfocus" && s.get_eq_ignore_case("guid", id))) {
        stack.set_child_text("bonded", "False");
        ch.improvements.list.retain(|i| !(i.source == "StackedFocus" && i.source_name.eq_ignore_ascii_case(id)));
        ch.dirty = true;
        return;
    }
    if account::unbind_focus(ch, id) {
        account::set_focus_bonded(ch, &engine.store, id, false);
    }
}

/// `AddMartialArtTechnique` undo: remove the technique from its art, with
/// its improvements.
fn remove_technique(ch: &mut Character, id: &str) {
    let Some(arts) = ch.doc.child_mut("martialarts") else { return };
    let mut removed = false;
    for art in arts.elements_mut() {
        if let Some(list) = art.child_mut("martialarttechniques") {
            let before = list.children.len();
            list.children.retain(|n| !matches!(n, crate::xml::Node::Element(t) if t.get_eq_ignore_case("guid", id)));
            removed |= list.children.len() != before;
        }
    }
    if removed {
        ch.improvements.remove_from_source(id);
        ch.dirty = true;
    }
}

fn remove_specialization(ch: &mut Character, spec_guid: &str) {
    let hit = |s: &crate::skills::Specialization| s.guid.eq_ignore_ascii_case(spec_guid);
    for k in &mut ch.knowledge_skills {
        k.specs.retain(|s| !hit(s));
    }
    for s in &mut ch.skills {
        s.specs.retain(|s| !hit(s));
    }
}

fn lower_skill(ch: &mut Character, guid: &str) {
    if let Some(s) = ch.skills.iter_mut().find(|s| s.guid.eq_ignore_ascii_case(guid)) {
        s.karma = (s.karma - 1).max(0);
    } else if let Some(k) = ch.knowledge_skills.iter_mut().find(|k| k.guid.eq_ignore_ascii_case(guid)) {
        k.karma = (k.karma - 1).max(0);
    }
}

/// Lower a skill group found by id or (old files) name, if not broken.
fn lower_skill_group(ch: &mut Character, engine: &Engine, id: &str) -> Result<(), CareerError> {
    let Some(name) = ch.skill_groups.iter().find(|g| g.id.eq_ignore_ascii_case(id) || g.name == id).map(|g| g.name.clone()) else {
        return Ok(());
    };
    if !group_karma_unbroken(ch, engine, &name) {
        return Err(CareerError::Refused(format!("the {name} skill group is broken; lower its skills first")));
    }
    if let Some(g) = ch.skill_groups.iter_mut().find(|g| g.name == name) {
        g.karma = (g.karma - 1).max(0);
    }
    Ok(())
}

/// `AddSkill`: active skills drop to 0 (they cannot be deleted), knowledge
/// skills are removed. Old files used `AddSkill` for skill groups too.
fn undo_add_skill(ch: &mut Character, engine: &Engine, id: &str) -> Result<(), CareerError> {
    if let Some(s) = ch.skills.iter_mut().find(|s| s.guid.eq_ignore_ascii_case(id)) {
        s.base = 0;
        s.karma = 0;
    } else if ch.knowledge_skills.iter().any(|k| k.guid.eq_ignore_ascii_case(id)) {
        chargen::remove_knowledge_skill(ch, id);
    } else {
        lower_skill_group(ch, engine, id)?;
    }
    Ok(())
}

/// `InitiationGrade.Remove`: drop the grade and the arts, metamagics and
/// enhancements learned at it, and spells (rituals, enchantments) tied to it.
fn remove_grade(ch: &mut Character, grade_guid: &str) {
    let Some(g) = ch.items("initiationgrades", "initiationgrade").into_iter().find(|g| g.get_eq_ignore_case("guid", grade_guid)).cloned() else {
        return;
    };
    let grade = g.get("grade");
    ch.remove_item("initiationgrades", grade_guid);
    for (container, tag) in [("arts", "art"), ("metamagics", "metamagic"), ("enhancements", "enhancement"), ("spells", "spell")] {
        let gone: Vec<String> = ch.items(container, tag).into_iter().filter(|e| e.get("grade") == grade).map(|e| e.get("guid")).collect();
        for guid in gone {
            ch.remove_item(container, &guid);
        }
    }
    sync_grades(ch);
}

/// `RemoveQuality` undo: add the quality back from data.
fn restore_quality(ch: &mut Character, engine: &Engine, source_id: &str, extra: &str) -> Result<(), CareerError> {
    let doc = engine.store.doc("qualities.xml").map_err(|e| CareerError::Refused(e.to_string()))?;
    let rec = crate::data::find(&doc, "qualities", "quality", source_id).ok_or_else(|| CareerError::NotFound(format!("quality {source_id}")))?;
    let answer = Some(extra).filter(|x| !x.is_empty());
    chargen::add_quality(ch, &engine.store, rec, answer);
    Ok(())
}

/// The per-type part of `tsUndoNuyenExpense_Click`.
fn undo_nuyen_object(ch: &mut Character, e: &ExpenseEntry) -> Result<(), CareerError> {
    let u = e.undo.as_ref().expect("checked by caller");
    let id = u.object_id.as_str();
    if id.is_empty() {
        return Ok(());
    }
    // The amount is refunded in full, so what it bought must come back in
    // full: an item sold, or gear partly used, loaded or sold, is refused.
    match u.nuyen_type {
        N::ManualAdd | N::ManualSubtract | N::ImproveInitiateGrade => {}
        N::IncreaseLifestyle => {
            let l = find_item_deep_mut(&mut ch.doc, id).ok_or_else(gone)?;
            let months = l.get_i32("months").unwrap_or(1);
            if months < 1 {
                return Err(gone());
            }
            l.set_child_text("months", (months - 1).to_string());
        }
        N::AddGear | N::AddArmorGear | N::AddCyberwareGear | N::AddWeaponGear | N::AddVehicleGear => reduce_gear(ch, id, u.qty)?,
        N::ModifyVehicleWeaponMount => return Err(CareerError::Unsupported(u.nuyen_type.as_str().into())),
        _ => taken_back(take_item(ch, id).is_some())?,
    }
    Ok(())
}

/// The refusal when what an entry bought is no longer there as bought.
fn gone() -> CareerError {
    CareerError::Refused("what this entry bought is no longer there as it was bought (sold, used or removed), so it cannot be undone".into())
}

fn taken_back(removed: bool) -> Result<(), CareerError> {
    if removed { Ok(()) } else { Err(gone()) }
}

/// Take back the quantity bought; delete the gear when none is left.
/// Refused when the gear is gone, has fewer than were bought, or is
/// loaded in a weapon.
fn reduce_gear(ch: &mut Character, guid: &str, qty: f64) -> Result<(), CareerError> {
    if crate::play::ammo::is_loaded(ch, guid) {
        return Err(gone());
    }
    let g = find_item_deep_mut(&mut ch.doc, guid).ok_or_else(gone)?;
    let left = g.get_f64("qty").unwrap_or(1.0) - qty;
    if qty > 0.0 && left < -1e-9 {
        return Err(gone());
    }
    if qty > 0.0 && left > 1e-9 {
        g.set_child_text("qty", fmt_num(left));
        ch.dirty = true;
    } else {
        take_item(ch, guid);
    }
    Ok(())
}
