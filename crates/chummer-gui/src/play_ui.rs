//! In-play tracking at the table: the Edge boxes in the sidebar, and in
//! the item pane a weapon's ammunition (clips, fire, reload, unload), a
//! device's matrix attributes, matrix condition monitor and active
//! commlink, and a vehicle's damage track; a shotgun's choke setting
//! (also on the Play and GM screens, with the texts from here).
//!
//! All changes go through `chummer_core::play`; this file only draws.

use chummer_core::command::Command;
use chummer_core::data::DataStore;
use chummer_core::lang::Language;
use chummer_core::play::choke::{self, Band, Choke};
use chummer_core::play::{ammo, matrix, vehicle};
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

use crate::doc::Doc;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// Height of the item pane's play buttons.
const BUTTON_H: f32 = 24.0;


// ----- shotgun choke (SR5 p. 180) -----

/// The range bands of a weapon's cone: its alternate ranges (a
/// shotgun's flechette ranges) when it has them, else its own. Empty
/// strings when unknown.
pub fn choke_ranges(st: &chummer_core::items::weapon::WeaponStats) -> [String; 4] {
    let r = &st.ranges;
    if !r.alt_short.is_empty() {
        [r.alt_short.clone(), r.alt_medium.clone(), r.alt_long.clone(), r.alt_extreme.clone()]
    } else {
        [r.short.clone(), r.medium.clone(), r.long.clone(), r.extreme.clone()]
    }
}

/// "Short (0-15 m)", or just "Short" when the range is unknown.
fn band_text(lang: &Language, b: Band, ranges: Option<&[String; 4]>) -> String {
    match ranges.map(|r| &r[b as usize]).filter(|r| !r.is_empty()) {
        Some(r) => format!("{} ({r} m)", lang.tr(b.label())),
        None => lang.tr(b.label()),
    }
}

/// What a choke setting does at one band: "DV −1, up to 2 targets
/// within 2 m" (the defender's modifier is the same at every band).
fn effect_text(lang: &Language, e: choke::Effect) -> String {
    let mut parts = vec![format!("{} {}", lang.tr("DV"), choke::signed(e.dv))];
    if e.accuracy != 0 {
        parts.push(format!("{} {}", lang.tr("Accuracy"), choke::signed(e.accuracy)));
    }
    if e.targets > 1 {
        parts.push(lang.tr_fmt("up to {0} targets within {1} m", &[&e.targets, &e.spread_m]));
    }
    parts.join(", ")
}

/// The tooltip of a choke setting: the defender's modifier, and per
/// range band the DV, Accuracy and the targets in the cone.
pub fn choke_tip(lang: &Language, c: Choke, ranges: Option<&[String; 4]>) -> String {
    let mut lines = vec![lang.tr(c.label())];
    if c.by_range() {
        lines.push(lang.tr_fmt("Defender {0} at every range. No Called Shots.", &[&choke::signed(c.defense())]));
        for b in Band::ALL {
            lines.push(format!("{}: {}", band_text(lang, b, ranges), effect_text(lang, c.effect(b))));
        }
        lines.push(lang.tr("The cone is as long as the range band."));
    } else {
        lines.push(lang.tr_fmt("One target. Defender {0} at every range; DV and Accuracy unchanged.", &[&choke::signed(c.defense())]));
    }
    lines.push(lang.tr("For shot rounds (flechette rules). Changing the choke is a Simple Action, a Free Action with a smartlink (SR5 p. 180)."));
    lines.join("\n")
}

/// The note on a roll with a choke set, for the GM: "Medium spread,
/// Short: DV −1, up to 2 targets within 2 m; defender −3". Without a
/// band, the DV of each band ("DV −1/−3/−5/−7 by range").
pub fn choke_note(lang: &Language, c: Choke, band: Option<Band>) -> String {
    let defender = lang.tr_fmt("defender {0}", &[&choke::signed(c.defense())]);
    if !c.by_range() {
        return format!("{}: {defender}", lang.tr(c.label()));
    }
    match band {
        Some(b) => format!("{}, {}: {}; {defender}", lang.tr(c.label()), lang.tr(b.label()), effect_text(lang, c.effect(b))),
        None => {
            let dv: Vec<String> = c.effects().iter().map(|e| choke::signed(e.dv)).collect();
            format!("{}: {defender}, {}", lang.tr(c.label()), lang.tr_fmt("DV {0} by range", &[&dv.join("/")]))
        }
    }
}

/// The new choke when setting `i` of [`Choke::ALL`] is clicked: clicking
/// the one set clears it (slugs).
pub fn choke_click(current: Option<Choke>, i: usize) -> Option<Choke> {
    let c = Choke::ALL[i];
    (current != Some(c)).then_some(c)
}

/// "N", "M", "W": the choke settings' short labels.
pub fn choke_code(c: Choke) -> &'static str {
    match c {
        Choke::Narrow => "N",
        Choke::Medium => "M",
        Choke::Wide => "W",
    }
}

/// The item pane's choke row: one toggle per setting,
/// each with its tooltip. Returns whether it changed.
fn choke_ui(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, w: &Element) -> bool {
    let current = choke::choke(w);
    let mut changed = false;
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        let ws = crate::theme::ws(ui);
        ui.label(widgets::overline(&lang.tr("Choke"), &ws)).on_hover_text(lang.tr("Click the setting again to clear it (slugs)."));
        let names: Vec<String> = Choke::ALL.iter().map(|c| lang.tr(c.short_label())).collect();
        let tips: Vec<String> = Choke::ALL.iter().map(|c| choke_tip(lang, *c, None)).collect();
        let items: Vec<(&str, &str)> = names.iter().zip(&tips).map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let at = current.map_or(usize::MAX, |c| c as usize);
        if let Some(i) = ui.push_id("choke", |ui| widgets::segmented(ui, &items, at, BUTTON_H)).inner {
            changed |= ch.set(Command::SetChoke { weapon: w.get("guid"), choke: choke_click(current, i) });
        }
    });
    if let Some(c) = current {
        ui.label(RichText::new(choke_note(lang, c, None)).small().weak());
    }
    changed
}

/// State of the item pane's play section between frames.
#[derive(Default)]
pub struct PlayPanel {
    /// Weapon the choices below belong to.
    weapon: String,
    /// Ammunition picked for Reload: a gear guid, or "" for an external
    /// source.
    ammo: Option<String>,
    /// Rounds to load (one of `ammo::reload_counts`).
    count: String,
    /// Charges to set for a weapon without ammunition.
    charges: i32,
    /// A "Not enough Ammunition" question waiting for Yes/No.
    confirm: Option<String>,
    /// What the weapon fires, from the data (kept for the weapon):
    /// record ids, their names, the weapon category to buy for.
    fires: Option<Fires>,
    /// "Buy ammunition" was clicked: the caller opens the catalog on it.
    pub buy_ammo: Option<BuyAmmo>,
}

/// The ammunition records a weapon fires.
#[derive(Clone, Default)]
struct Fires {
    weapon: String,
    ids: Vec<String>,
    names: Vec<String>,
    category: String,
    /// The vehicle it is on (guid, name): it reloads from that
    /// vehicle's gear.
    vehicle: Option<(String, String)>,
}

/// Buy ammunition for a weapon: the records it fires, the weapon
/// category the ammunition is for, and the weapon's name.
#[derive(Clone, Debug)]
pub struct BuyAmmo {
    pub ids: Vec<String>,
    pub category: String,
    pub weapon: String,
    /// A weapon on a vehicle: bought into that vehicle (guid), where it
    /// reloads from.
    pub vehicle: Option<String>,
}

impl PlayPanel {
    /// The play section of the item pane for item `guid`, if it has one.
    pub fn ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, guid: &str, status: &mut Option<(String, bool)>) -> bool {
        let Some(e) = chummer_core::items::edit::find(ch, guid).cloned() else { return false };
        let mut changed = false;
        if e.name == "vehicle" {
            changed |= vehicle_track(ui, ch, lang, &e);
        }
        if e.name == "weapon" && ch.created && ammo::uses_ammo(&e) {
            changed |= self.weapon_ui(ui, ch, store, lang, &e, status);
        } else if e.name == "weapon" && ammo::requires_ammo(&e) {
            // Creation: what it fires, and buying more (firing and
            // reloading are for play).
            self.for_weapon(&e.get("guid"));
            self.find_fires(ch, store, lang, &e);
            ui.add_space(6.0);
            ui.label(widgets::overline(&lang.tr("Ammunition"), &crate::theme::ws(ui)));
            ui.horizontal_wrapped(|ui| {
                self.takes_label(ui, lang, &e);
                self.buy_button(ui, lang, &e);
            });
            // On a vehicle, with its ammunition in the character's gear.
            let guid = e.get("guid");
            let vehicle = self.fires.as_ref().and_then(|f| f.vehicle.clone());
            if vehicle.is_some() && ammo::reloadable(ch, Some(store), &guid).is_empty() {
                let stowed = ammo::stowed_elsewhere(ch, Some(store), &guid);
                ui.horizontal_wrapped(|ui| {
                    changed |= missing_ammo(ui, ch, lang, &e, vehicle.as_ref(), &stowed, false, status);
                });
            }
        }
        if choke::has_choke(&e) {
            changed |= choke_ui(ui, ch, lang, &e);
        }
        if matrix::has_matrix(&e) {
            changed |= device_ui(ui, ch, lang, &e);
        }
        changed
    }

    fn weapon_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, w: &Element, status: &mut Option<(String, bool)>) -> bool {
        let guid = w.get("guid");
        self.for_weapon(&guid);
        let mut changed = false;
        let clips = ammo::clips(w);
        if clips.is_empty() {
            return false;
        }
        let slot = ammo::active_slot(w);
        let left = ammo::remaining(w);
        let loaded = ammo::loaded(ch, w).map(|g| g.get("name"));
        let names: Vec<String> = clips
            .iter()
            .map(|c| {
                let gear = c.ammo.as_deref().and_then(|id| chummer_core::items::edit::find(ch, id)).map(|g| g.get("name"));
                gear.unwrap_or_else(|| lang.tr(if c.count > 0 { if ammo::requires_ammo(w) { "External Source" } else { "Internal" } } else { "None" }))
            })
            .collect();

        // As the panel's other facts: an overline, then label and value
        // rows (the clip picker when it has several).
        let ws = crate::theme::ws(ui);
        ui.add_space(6.0);
        ui.label(widgets::overline(&lang.tr("Ammunition"), &ws));
        if clips.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(RichText::new(lang.tr("Ammo")).size(12.5).color(ws.muted));
                let text = |i: usize, c: &ammo::Clip| format!("{} · {} ({})", lang.tr_fmt("Slot {0}", &[&(i + 1)]), names[i], c.count);
                let mut pick = slot;
                crate::combo::Combo::from_id_salt(("clip", &guid)).selected_text(text(slot - 1, &clips[slot - 1])).show_ui(ui, |ui| {
                    for (i, c) in clips.iter().enumerate() {
                        let mut t = text(i, c);
                        if let Some(o) = &c.owner {
                            t = format!("{t} – {o}");
                        }
                        crate::combo::selectable_value(ui, &mut pick, i + 1, t);
                    }
                });
                if pick != slot {
                    changed |= ch.set(Command::SetActiveClip { weapon: guid.clone(), slot: pick as u32 });
                }
            });
        }
        // (As wide as the facts column: label and value stay together.)
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(340.0));
            widgets::value_row(ui, &lang.tr("Current Ammo"), &format!("{} × {}", left, loaded.unwrap_or_else(|| names[slot - 1].clone())), ws.text, "");
            // What it fires: its capacity and the kind of ammunition, the
            // kinds named on hover.
            if ammo::requires_ammo(w) {
                self.find_fires(ch, store, lang, w);
                if let Some((what, kinds)) = self.takes_text(lang, w) {
                    let r = ui.scope(|ui| widgets::value_row(ui, &lang.tr("Takes"), &what, ws.text, "")).response;
                    if !kinds.is_empty() {
                        r.on_hover_text(kinds);
                    }
                }
            }
        });

        // Fire buttons (`cmsAmmoExpense`).
        ui.horizontal_wrapped(|ui| {
            for mode in ammo::FireMode::ALL {
                if !ammo::allows(ch, w, mode) {
                    continue;
                }
                let n = ammo::rounds(w, mode);
                let unit = lang.tr(if n == 1 { "Bullet" } else { "Bullets" });
                let b = ui.add_enabled_ui(left > 0 && self.confirm.is_none(), |ui| widgets::button(ui, None, &lang.tr_fmt(mode.label(), &[&n, &unit]), Look::Secondary, BUTTON_H)).inner;
                if b.clicked() {
                    changed |= self.fire(ch, lang, &guid, mode, status);
                }
            }
        });
        changed |= self.confirm_ui(ui, ch, lang, &guid);

        if ammo::requires_ammo(w) {
            changed |= self.reload_ui(ui, ch, store, lang, w, status);
        } else {
            changed |= self.charges_ui(ui, ch, lang, w);
        }
        changed
    }

    /// Start on weapon `guid`: the choices of another weapon are dropped.
    pub(crate) fn for_weapon(&mut self, guid: &str) {
        if self.weapon != guid {
            *self = PlayPanel { weapon: guid.to_owned(), ..Default::default() };
        }
    }

    /// A fire button (`cmsAmmoExpense`): fire, or ask when there are not
    /// enough rounds ([`PlayPanel::confirm_ui`]). Returns true if the
    /// character changed.
    pub(crate) fn fire(&mut self, ch: &mut Doc, lang: &Language, guid: &str, mode: ammo::FireMode, status: &mut Option<(String, bool)>) -> bool {
        match ch.apply(Command::Fire { weapon: guid.to_owned(), mode }) {
            Ok(_) => true,
            Err(e) if e.confirm => {
                self.confirm = Some(e.reason);
                false
            }
            Err(e) => {
                *status = Some((lang.tr(&e.reason), true));
                false
            }
        }
    }

    /// Whether a fire question waits for an answer.
    pub(crate) fn asking(&self) -> bool {
        self.confirm.is_some()
    }

    /// Whether the choices are for weapon `guid`.
    pub(crate) fn is_for(&self, guid: &str) -> bool {
        self.weapon == guid
    }

    /// The "Not enough Ammunition" question: "Empty the clip" empties it.
    pub(crate) fn confirm_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, guid: &str) -> bool {
        let mut changed = false;
        if let Some(m) = self.confirm.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::theme::warn(ui), lang.tr(&m));
                if widgets::button(ui, None, &lang.tr("Empty the clip"), Look::Primary, BUTTON_H).clicked() {
                    changed |= ch.set(Command::SetAmmoRemaining { weapon: guid.to_owned(), count: 0 });
                    self.confirm = None;
                }
                if widgets::button(ui, None, &lang.tr("Cancel"), Look::Secondary, BUTTON_H).clicked() {
                    self.confirm = None;
                }
            });
        }
        changed
    }

    /// Reload of a weapon without ammunition: the new number of charges.
    pub(crate) fn charges_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, w: &Element) -> bool {
        let guid = w.get("guid");
        let left = ammo::remaining(w);
        let max = ammo::capacity(ch, w);
        // The old field clamped to its range when drawn; the stepper does not.
        self.charges = self.charges.clamp(left, max.max(left));
        let mut changed = false;
        ui.horizontal(|ui| {
            widgets::num_stepper(ui, ("charges", &guid), &mut self.charges, left, max.max(left), &lang.tr("Fewer"), &lang.tr("More"));
            let reload = ui.add_enabled_ui(self.charges != left, |ui| widgets::button(ui, None, &lang.tr("Reload"), Look::Secondary, BUTTON_H)).inner;
            if reload.on_hover_text(lang.tr_fmt("Select the new number of charges/ammo that {0} should have.", &[&w.get("name")])).clicked() {
                changed |= ch.set(Command::SetCharges { weapon: guid.clone(), count: self.charges });
            }
        });
        changed
    }

    /// "15(c), ammunition for Heavy Pistols"; the kinds on hover.
    fn takes_label(&self, ui: &mut egui::Ui, lang: &Language, w: &Element) {
        let Some((what, kinds)) = self.takes_text(lang, w) else { return };
        let r = ui.label(what);
        if !kinds.is_empty() {
            r.on_hover_text(kinds);
        }
    }

    /// What it takes, and the kinds of ammunition (for a hover).
    fn takes_text(&self, lang: &Language, w: &Element) -> Option<(String, String)> {
        let f = self.fires.as_ref()?;
        let mut what = lang.tr_fmt("{0}, ammunition for {1}", &[&w.get("ammo"), &lang.data_name("weapons.xml", "", &f.category)]);
        if let Some((_, v)) = &f.vehicle {
            what = format!("{what}, {}", lang.tr_fmt("from the gear in {0}", &[v]));
        }
        Some((what, f.names.join("\n")))
    }

    /// More of what it fires: the gear catalog, offering only that.
    fn buy_button(&mut self, ui: &mut egui::Ui, lang: &Language, w: &Element) {
        let guid = w.get("guid");
        let Some(f) = self.fires.as_ref().filter(|f| f.weapon == guid && !f.ids.is_empty()) else { return };
        let tip = match &f.vehicle {
            Some((_, v)) => lang.tr_fmt("Open the catalog buying into {0}, with only the ammunition {1} fires", &[v, &w.get("name")]),
            None => lang.tr_fmt("Open the gear catalog with only the ammunition {0} fires", &[&w.get("name")]),
        };
        if widgets::button(ui, Some(icons::SHOPPING_CART), &lang.tr("Buy ammunition…"), Look::Secondary, BUTTON_H).on_hover_text(tip).clicked() {
            self.buy_ammo = Some(BuyAmmo { ids: f.ids.clone(), category: f.category.clone(), weapon: w.get("name"), vehicle: f.vehicle.as_ref().map(|(g, _)| g.clone()) });
        }
    }

    /// What weapon `w` fires, from the data (once per weapon).
    fn find_fires(&mut self, ch: &Doc, store: &DataStore, lang: &Language, w: &Element) {
        let guid = w.get("guid");
        if self.fires.as_ref().is_some_and(|f| f.weapon == guid) {
            return;
        }
        let vehicle = ammo::vehicle_for(ch, &guid).map(|v| {
            let name = chummer_core::items::edit::find(ch, &v).map(|e| e.get("name")).unwrap_or_default();
            (v, lang.data_name("vehicles.xml", "", &name))
        });
        let (ids, category) = ammo::buyable(store, w);
        let ix = store.index("gear.xml", "gears", "gear").ok();
        let names = ids.iter().filter_map(|id| ix.as_ref().and_then(|ix| ix.find(id)).map(|r| lang.data_name("gear.xml", id, &r.name()))).collect();
        self.fires = Some(Fires { weapon: guid, ids, names, category, vehicle });
    }

    /// `Weapon.Reload` / `Unload` for a weapon that needs ammunition, and
    /// "Buy ammunition…".
    pub(crate) fn reload_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, w: &Element, status: &mut Option<(String, bool)>) -> bool {
        self.find_fires(ch, store, lang, w);
        let guid = w.get("guid");
        let mut changed = false;
        let choices = ammo::reloadable(ch, Some(store), &guid);
        let vehicle = self.fires.as_ref().and_then(|f| f.vehicle.clone());
        // On a vehicle, ammunition in the character's own gear does not
        // reach it: say so, and offer to move it in.
        let stowed = if choices.is_empty() && vehicle.is_some() { ammo::stowed_elsewhere(ch, Some(store), &guid) } else { Vec::new() };
        let all_counts = ammo::reload_counts(ch, w);
        let external = all_counts.iter().any(|c| c == "External Source");
        let counts: Vec<String> = all_counts.into_iter().filter(|c| c.trim().parse::<i32>().is_ok()).collect();
        if self.ammo.as_deref().is_some_and(|a| !a.is_empty() && !choices.iter().any(|c| c.0 == a)) {
            self.ammo = None;
        }
        if self.ammo.is_none() {
            self.ammo = choices.first().map(|c| c.0.clone()).or_else(|| external.then(String::new));
        }
        if !counts.contains(&self.count) {
            self.count = counts.first().cloned().unwrap_or_default();
        }
        let label = |a: &str| -> String {
            if a.is_empty() {
                return lang.tr("External Source");
            }
            choices.iter().find(|c| c.0 == a).map(|c| format!("{} ({})", c.1, chummer_core::improvement::fmt_num(c.2))).unwrap_or_default()
        };
        ui.horizontal_wrapped(|ui| {
            if choices.is_empty() && !external {
                changed |= missing_ammo(ui, ch, lang, w, vehicle.as_ref(), &stowed, true, status);
            } else {
                let cur = self.ammo.clone().unwrap_or_default();
                crate::combo::Combo::from_id_salt(("reload_ammo", &guid)).selected_text(label(&cur)).show_ui(ui, |ui| {
                    for c in &choices {
                        crate::combo::selectable_value(ui, &mut self.ammo, Some(c.0.clone()), label(&c.0));
                    }
                    if external {
                        crate::combo::selectable_value(ui, &mut self.ammo, Some(String::new()), label(""));
                    }
                });
                if counts.len() > 1 {
                    crate::combo::Combo::from_id_salt(("reload_count", &guid)).selected_text(self.count.clone()).width(60.0).show_ui(ui, |ui| {
                        for c in &counts {
                            crate::combo::selectable_value(ui, &mut self.count, c.clone(), c);
                        }
                    });
                }
                let n: i32 = self.count.trim().parse().unwrap_or(0);
                if ui.add_enabled_ui(self.ammo.is_some() && n > 0, |ui| widgets::button(ui, None, &lang.tr("Reload"), Look::Secondary, BUTTON_H)).inner.clicked() {
                    let a = self.ammo.clone().unwrap_or_default();
                    changed |= ch.run(Command::Reload { weapon: guid.clone(), ammo: (!a.is_empty()).then_some(a), count: n }, status).is_some();
                }
            }
            let can_unload = ammo::loaded(ch, w).is_some() && ammo::remaining(w) != 0;
            if ui.add_enabled_ui(can_unload, |ui| widgets::button(ui, None, &lang.tr("Unload"), Look::Secondary, BUTTON_H)).inner.clicked() {
                changed |= ch.set(Command::Unload { weapon: guid.clone() });
            }
            self.buy_button(ui, lang, w);
        });
        changed
    }
}

/// No ammunition the weapon can reach: on a vehicle, what of it is in
/// the character's own gear, with a button that moves it in (or that the
/// vehicle has none); else, in play, that there is none left. Returns
/// true if the character changed.
#[allow(clippy::too_many_arguments)]
fn missing_ammo(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, w: &Element, vehicle: Option<&(String, String)>, stowed: &[(String, String, f64)], play: bool, status: &mut Option<(String, bool)>) -> bool {
    let mut changed = false;
    match vehicle {
        Some((vg, vn)) if !stowed.is_empty() => {
            let names: Vec<String> = stowed.iter().map(|s| format!("{} ×{}", s.1, chummer_core::improvement::fmt_num(s.2))).collect();
            ui.weak(lang.tr_fmt("Its ammunition is in your gear, not in {0}: {1}", &[vn, &names.join(", ")]));
            let tip = lang.tr_fmt("Move it into {0}'s gear, where {1} reloads from", &[vn, &w.get("name")]);
            if widgets::button(ui, Some(icons::ARROW_BEND_DOWN_RIGHT), &lang.tr_fmt("Move into {0}", &[vn]), Look::Secondary, BUTTON_H).on_hover_text(tip).clicked() {
                for (g, _, _) in stowed {
                    changed |= ch.run(Command::MoveItem { item: g.clone(), to: chummer_core::items::place::Dest::Item(vg.clone()) }, status).is_some();
                }
            }
        }
        Some((_, vn)) => {
            ui.weak(lang.tr_fmt("There is no ammunition for {0} in {1}.", &[&w.get("name"), vn]));
        }
        None if play => {
            ui.weak(lang.tr_fmt("You do not have any Ammunition for {0} remaining!", &[&w.get("name")]));
        }
        None => {}
    }
    changed
}

/// A vehicle's physical condition monitor.
fn vehicle_track(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, v: &Element) -> bool {
    let rules = ch.vehicle_rules();
    let boxes = vehicle::condition_monitor(v, &rules);
    let filled = vehicle::filled(v);
    ui.add_space(6.0);
    let ws = crate::theme::ws(ui);
    match widgets::labeled_track(ui, ("vcm", v.get("guid")), &lang.tr("Condition"), boxes, filled, ws.physical, &lang.tr("Condition Monitor")) {
        Some(filled) => ch.set(Command::SetVehicleDamage { vehicle: v.get("guid"), filled }),
        None => false,
    }
}

/// Matrix attributes, active commlink and matrix condition monitor of a
/// device.
fn device_ui(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, e: &Element) -> bool {
    let guid = e.get("guid");
    let mut changed = false;
    let ws = crate::theme::ws(ui);
    ui.add_space(6.0);
    // The matrix attributes as chips, like a drone's tests.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for l in ["Device Rating", "Attack", "Sleaze", "Data Processing", "Firewall"] {
            widgets::small_chip(ui, &format!("{} {}", lang.tr(l), matrix::total(e, l)), ws.text);
        }
    });
    if matrix::is_commlink(e) {
        let mut on = e.get_bool("active").unwrap_or(false);
        if widgets::check(ui, &mut on, &lang.tr("Active Commlink")).changed() {
            changed |= ch.set(Command::SetActiveCommlink { device: guid.clone(), on });
        }
    }
    // `chkGearHomeNode` & co.: only A.I.s have a home node.
    if ch.is_ai() {
        let mut on = e.get_bool("homenode").unwrap_or(false);
        let depth = chummer_core::calc::attribute_values(ch, "DEP", &Default::default()).total;
        let can = on || matrix::can_be_home_node(e, depth);
        if ui.add_enabled_ui(can, |ui| widgets::check(ui, &mut on, &lang.tr("Home Node"))).inner.changed() {
            changed |= ch.set(Command::SetHomeNode { device: guid.clone(), on });
        }
    }
    if let Some(filled) = widgets::labeled_track(ui, ("mcm", &guid), &lang.tr("Matrix"), matrix::condition_monitor(e), matrix::filled(e), ws.accent, &lang.tr("Matrix Condition Monitor")) {
        changed |= ch.set(Command::SetMatrixDamage { device: guid.clone(), filled });
    }
    changed
}
