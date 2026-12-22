//! In-play tracking at the table: the Edge boxes in the sidebar, and in
//! the item details a weapon's ammunition (what is loaded, reload,
//! unload, buy more), a device's matrix attributes and condition monitor,
//! and a vehicle's damage track; a shotgun's choke setting (also on the
//! Play and GM screens, with the texts from here). Firing is the Play
//! screen's.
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
use crate::workspace::widgets::{self, Block, Look, Tile, TileLook};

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

/// What the choke set does, under its switch in the item details.
fn choke_line(lang: &Language, w: &Element) -> String {
    choke::choke(w).map_or_else(|| lang.tr("Not set (slugs)"), |c| choke_note(lang, c, None))
}

/// The choke block's caption and size, for a weapon with a choke.
pub fn choke_block(ui: &egui::Ui, lang: &Language, w: &Element) -> Option<Block> {
    choke::has_choke(w).then(|| {
        let names: Vec<String> = Choke::ALL.iter().map(|c| lang.tr(c.short_label())).collect();
        let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
        let line = widgets::text_width(ui, &choke_line(lang, w), &widgets::font(widgets::Role::Caption));
        let size = egui::vec2(widgets::segmented_width(ui, &items, BUTTON_H).max(line), widgets::TILE_H);
        Block { caption: lang.tr("Choke"), tip: lang.tr("Click the setting again to clear it (slugs)."), size, ..Default::default() }
    })
}

/// The choke block: one toggle per setting, each with its tooltip, and
/// what the one set does. Returns whether it changed.
pub fn choke_ui(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, w: &Element) -> bool {
    let current = choke::choke(w);
    let mut changed = false;
    let names: Vec<String> = Choke::ALL.iter().map(|c| lang.tr(c.short_label())).collect();
    let tips: Vec<String> = Choke::ALL.iter().map(|c| choke_tip(lang, *c, None)).collect();
    let items: Vec<(&str, &str)> = names.iter().zip(&tips).map(|(n, t)| (n.as_str(), t.as_str())).collect();
    let at = current.map_or(usize::MAX, |c| c as usize);
    if let Some(i) = ui.push_id("choke", |ui| widgets::segmented(ui, &items, at, BUTTON_H)).inner {
        changed |= ch.set(Command::SetChoke { weapon: w.get("guid"), choke: choke_click(current, i) });
    }
    widgets::under_note(ui, &choke_line(lang, w));
    changed
}

/// A weapon's ammunition choices between frames (item details, Play).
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
    /// "Buy ammunition…" was clicked: the caller opens the catalog on it.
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

/// The ammunition block of a weapon's details.
pub enum AmmoPart {
    /// In play: what is loaded, a drop-down with everything about it.
    Loaded { head: String, text: String },
    /// In creation: what it takes, and buying it.
    Takes(Vec<Tile>, Vec<AmmoDo>),
}

/// What a click on a tile of [`AmmoPart::Takes`] does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AmmoDo {
    Nothing,
    Buy,
    /// Move the ammunition in the character's gear into the vehicle.
    MoveIn,
}

/// The menu's width: its notes wrap in it.
const MENU_W: f32 = 280.0;

impl PlayPanel {
    /// The ammunition block of weapon `w`, when it takes any.
    pub fn ammo_block(&mut self, ui: &egui::Ui, ch: &Doc, store: &DataStore, lang: &Language, w: &Element) -> Option<(Block, AmmoPart)> {
        if w.name != "weapon" {
            return None;
        }
        self.for_weapon(&w.get("guid"));
        if ch.created {
            if !ammo::uses_ammo(w) {
                return None;
            }
            let clips = ammo::clips(w);
            if clips.is_empty() {
                return None;
            }
            let fed = ammo::requires_ammo(w);
            let (slot, left) = (ammo::active_slot(w), ammo::remaining(w));
            let mut text = format!("{left} / {}", ammo::capacity(ch, w).max(left));
            if fed {
                text = format!("{text} {}", clip_name(ch, lang, w, &clips[slot - 1]));
            }
            // The clip when it has several, else the kind it takes.
            let head = if clips.len() > 1 { lang.tr_fmt("Clip {0} of {1}", &[&slot, &clips.len()]) } else { w.get("ammo") };
            let width = widgets::dropdown_width(ui, None, &text).clamp(120.0, 240.0);
            let caption = if fed { lang.tr("Loaded") } else { lang.tr("Charges") };
            return Some((Block { caption, size: egui::vec2(width, widgets::TILE_H), ..Default::default() }, AmmoPart::Loaded { head, text }));
        }
        if !ammo::requires_ammo(w) {
            return None;
        }
        self.find_fires(ch, store, lang, w);
        let f = self.fires.as_ref()?;
        if f.ids.is_empty() && !ammo::uses_ammo(w) {
            return None;
        }
        let mut tip = vec![f.names.join("\n")];
        if let Some((_, v)) = &f.vehicle {
            tip.insert(0, lang.tr_fmt("Reloads from the gear in {0}", &[v]));
        }
        let mut tiles = vec![Tile { head: lang.tr("Takes"), body: lang.data_name("weapons.xml", "", &f.category), tip: tip.join("\n"), ..Default::default() }];
        let mut does = vec![AmmoDo::Nothing];
        // On a vehicle, with its ammunition in the character's own gear.
        if let Some((_, v)) = f.vehicle.as_ref().filter(|_| ammo::reloadable(ch, Some(store), &w.get("guid")).is_empty()) {
            let stowed = ammo::stowed_elsewhere(ch, Some(store), &w.get("guid"));
            if !stowed.is_empty() {
                let tip = lang.tr_fmt("Move it into {0}'s gear, where {1} reloads from", &[v, &w.get("name")]);
                tiles.push(Tile { head: lang.tr("In your gear"), body: lang.tr("Move into the vehicle"), tip: format!("{}\n{tip}", stowed_names(&stowed)), look: TileLook::Action, click: true, ..Default::default() });
                does.push(AmmoDo::MoveIn);
            }
        }
        if let Some((_, tip)) = self.buying(lang, w) {
            let ink = crate::theme::ws(ui).text;
            tiles.push(Tile { body: lang.tr("Buy ammunition…"), glyph: Some((icons::SHOPPING_CART, ink)), tip, look: TileLook::Action, click: true, ..Default::default() });
            does.push(AmmoDo::Buy);
        }
        let size = widgets::tiles_size(ui, &tiles, f32::INFINITY);
        Some((Block { caption: lang.tr("Ammunition"), size, ..Default::default() }, AmmoPart::Takes(tiles, does)))
    }

    /// Draw the ammunition block. Returns true if the character changed;
    /// `buy_ammo` is set when more is to be bought.
    #[allow(clippy::too_many_arguments)]
    pub fn ammo_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, w: &Element, part: &AmmoPart, status: &mut Option<(String, bool)>) -> bool {
        match part {
            AmmoPart::Loaded { head, text } => {
                let empty = (ammo::remaining(w) == 0).then(|| crate::theme::ws(ui).warning);
                let mut changed = false;
                let tip = lang.tr("Reload, unload or buy more");
                widgets::dropdown(ui, ("ws_item_loaded", w.get("guid")), None, head, text, empty, &tip, ui.max_rect().size(), |ui| {
                    changed = self.loaded_menu(ui, ch, store, lang, w, status);
                });
                changed
            }
            AmmoPart::Takes(tiles, does) => {
                let Some((i, _)) = widgets::tiles(ui, ("ws_item_takes", w.get("guid")), tiles) else { return false };
                match does[i] {
                    AmmoDo::Buy => self.buy_ammo = self.buying(lang, w).map(|b| b.0),
                    AmmoDo::MoveIn => return self.move_in(ch, store, w, status),
                    AmmoDo::Nothing => {}
                }
                false
            }
        }
    }

    /// Everything about what is loaded: a kind to load, the clip in use,
    /// unload, buy more; a weapon without ammunition, its charges.
    fn loaded_menu(&mut self, ui: &mut egui::Ui, ch: &mut Doc, store: &DataStore, lang: &Language, w: &Element, status: &mut Option<(String, bool)>) -> bool {
        let ws = crate::theme::ws(ui);
        ui.set_width(MENU_W);
        // Notes wrap in the menu's width (the details' labels do not).
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let guid = w.get("guid");
        if !ammo::requires_ammo(w) {
            let changed = self.charges_ui(ui, ch, lang, w);
            if changed {
                ui.close();
            }
            return changed;
        }
        self.find_fires(ch, store, lang, w);
        let mut changed = false;
        let heading = |ui: &mut egui::Ui, t: String| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(MENU_W, 24.0), egui::Sense::hover());
            ui.painter().text(egui::pos2(r.left() + 6.0, r.center().y), egui::Align2::LEFT_CENTER, t.to_uppercase(), widgets::font(widgets::Role::Overline), ws.muted);
            r
        };
        let clips = ammo::clips(w);
        if clips.len() > 1 {
            heading(ui, lang.tr("Clip"));
            let slot = ammo::active_slot(w);
            for (i, c) in clips.iter().enumerate() {
                let n = i + 1;
                let label = match &c.owner {
                    Some(o) => lang.tr_fmt("Clip {0} ({1})", &[&n, o]),
                    None => lang.tr_fmt("Clip {0}", &[&n]),
                };
                if widgets::menu_entry(ui, n == slot, None, &label, &format!("{} {}", c.count, clip_name(ch, lang, w, c)), true) && n != slot {
                    changed |= ch.set(Command::SetActiveClip { weapon: guid.clone(), slot: n as u32 });
                }
            }
        }
        let head = heading(ui, lang.tr("Load"));
        let choices = ammo::reloadable(ch, Some(store), &guid);
        let all = ammo::reload_counts(ch, w);
        let external = all.iter().any(|c| c == "External Source");
        let counts: Vec<String> = all.into_iter().filter(|c| c.trim().parse::<i32>().is_ok()).collect();
        if !counts.contains(&self.count) {
            self.count = counts.first().cloned().unwrap_or_default();
        }
        // Several ways to load it (6 in the cylinder, 30 in a clip): how
        // many rounds, beside the heading.
        if counts.len() > 1 {
            let items: Vec<(&str, &str)> = counts.iter().map(|c| (c.as_str(), "")).collect();
            let sw = widgets::segmented_width(ui, &items, 22.0);
            let r = egui::Rect::from_min_size(egui::pos2(head.right() - sw, head.top() + 1.0), egui::vec2(sw, 22.0));
            let at = counts.iter().position(|c| *c == self.count).unwrap_or(0);
            let mut su = ui.new_child(egui::UiBuilder::new().id_salt("rounds").max_rect(r));
            if let Some(i) = widgets::segmented(&mut su, &items, at, 22.0) {
                self.count = counts[i].clone();
            }
        }
        let n: i32 = self.count.trim().parse().unwrap_or(0);
        let mut load = None;
        for (g, name, have) in &choices {
            if widgets::menu_entry(ui, false, Some(icons::ARROWS_CLOCKWISE), name.trim_start_matches("Ammo: "), &format!("×{}", chummer_core::improvement::fmt_num(*have)), n > 0) {
                load = Some(Some(g.clone()));
            }
        }
        if external && widgets::menu_entry(ui, false, Some(icons::ARROWS_CLOCKWISE), &lang.tr("External Source"), "", n > 0) {
            load = Some(None);
        }
        if let Some(a) = load {
            changed |= ch.run(Command::Reload { weapon: guid.clone(), ammo: a, count: n }, status).is_some();
        }
        if choices.is_empty() && !external {
            let vehicle = self.fires.as_ref().and_then(|f| f.vehicle.clone());
            let stowed = if vehicle.is_some() { ammo::stowed_elsewhere(ch, Some(store), &guid) } else { Vec::new() };
            let text = match &vehicle {
                Some((_, v)) if !stowed.is_empty() => lang.tr_fmt("Its ammunition is in your gear, not in {0}: {1}", &[v, &stowed_names(&stowed)]),
                Some((_, v)) => lang.tr_fmt("There is no ammunition for {0} in {1}.", &[&w.get("name"), v]),
                None => lang.tr_fmt("You do not have any Ammunition for {0} remaining!", &[&w.get("name")]),
            };
            egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 6, top: 2, bottom: 6 }).show(ui, |ui| ui.label(RichText::new(text).size(11.5).color(ws.muted)));
            if let Some((_, v)) = vehicle.filter(|_| !stowed.is_empty()) {
                if widgets::menu_entry(ui, false, Some(icons::ARROW_BEND_DOWN_RIGHT), &lang.tr_fmt("Move into {0}", &[&v]), "", true) {
                    changed |= self.move_in(ch, store, w, status);
                }
            }
        }
        ui.add_space(4.0);
        widgets::rule(ui);
        ui.add_space(4.0);
        let can_unload = ammo::loaded(ch, w).is_some() && ammo::remaining(w) != 0;
        if widgets::menu_entry(ui, false, Some(icons::TRAY_ARROW_UP), &lang.tr("Unload"), "", can_unload) {
            changed |= ch.set(Command::Unload { weapon: guid.clone() });
        }
        if let Some((buy, tip)) = self.buying(lang, w) {
            let r = ui.scope(|ui| widgets::menu_entry(ui, false, Some(icons::SHOPPING_CART), &lang.tr("Buy ammunition…"), "", true));
            r.response.on_hover_text(tip);
            if r.inner {
                self.buy_ammo = Some(buy);
            }
        }
        // What it takes; the kinds on hover.
        if let Some((what, kinds)) = self.takes_text(lang, w) {
            let r = egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 6, top: 6, bottom: 2 }).show(ui, |ui| ui.label(RichText::new(what).size(11.5).color(ws.muted))).inner;
            if !kinds.is_empty() {
                r.on_hover_text(kinds);
            }
        }
        changed
    }

    /// Move the ammunition in the character's own gear into the vehicle
    /// the weapon is on.
    fn move_in(&self, ch: &mut Doc, store: &DataStore, w: &Element, status: &mut Option<(String, bool)>) -> bool {
        let Some((v, _)) = self.fires.as_ref().and_then(|f| f.vehicle.clone()) else { return false };
        let mut changed = false;
        for (g, _, _) in ammo::stowed_elsewhere(ch, Some(store), &w.get("guid")) {
            changed |= ch.run(Command::MoveItem { item: g, to: chummer_core::items::place::Dest::Item(v.clone()) }, status).is_some();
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

    /// What it takes, and the kinds of ammunition (for a hover).
    fn takes_text(&self, lang: &Language, w: &Element) -> Option<(String, String)> {
        let f = self.fires.as_ref()?;
        let mut what = lang.tr_fmt("{0}, ammunition for {1}", &[&w.get("ammo"), &lang.data_name("weapons.xml", "", &f.category)]);
        if let Some((_, v)) = &f.vehicle {
            what = format!("{what}, {}", lang.tr_fmt("from the gear in {0}", &[v]));
        }
        Some((what, f.names.join("\n")))
    }

    /// Buying more of what it fires, and what that says on hover.
    fn buying(&self, lang: &Language, w: &Element) -> Option<(BuyAmmo, String)> {
        let guid = w.get("guid");
        let f = self.fires.as_ref().filter(|f| f.weapon == guid && !f.ids.is_empty())?;
        let tip = match &f.vehicle {
            Some((_, v)) => lang.tr_fmt("Open the catalog buying into {0}, with only the ammunition {1} fires", &[v, &w.get("name")]),
            None => lang.tr_fmt("Open the gear catalog with only the ammunition {0} fires", &[&w.get("name")]),
        };
        Some((BuyAmmo { ids: f.ids.clone(), category: f.category.clone(), weapon: w.get("name"), vehicle: f.vehicle.as_ref().map(|(g, _)| g.clone()) }, tip))
    }

    /// More of what it fires: the gear catalog, offering only that.
    fn buy_button(&mut self, ui: &mut egui::Ui, lang: &Language, w: &Element) {
        let Some((buy, tip)) = self.buying(lang, w) else { return };
        if widgets::button(ui, Some(icons::SHOPPING_CART), &lang.tr("Buy ammunition…"), Look::Secondary, BUTTON_H).on_hover_text(tip).clicked() {
            self.buy_ammo = Some(buy);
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
                changed |= missing_ammo(ui, ch, lang, w, vehicle.as_ref(), &stowed, status);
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

/// "Ammo: APDS ×40, Ammo: Gel ×20".
fn stowed_names(stowed: &[(String, String, f64)]) -> String {
    stowed.iter().map(|s| format!("{} ×{}", s.1, chummer_core::improvement::fmt_num(s.2))).collect::<Vec<_>>().join(", ")
}

/// What is in a clip: its ammunition, "External Source", or "Empty".
fn clip_name(ch: &Doc, lang: &Language, w: &Element, c: &ammo::Clip) -> String {
    let gear = c.ammo.as_deref().and_then(|id| chummer_core::items::edit::find(ch, id)).map(|g| g.get("name"));
    match gear {
        Some(n) => n.trim_start_matches("Ammo: ").to_owned(),
        None if c.count > 0 && ammo::requires_ammo(w) => lang.tr("External Source"),
        None if c.count > 0 => lang.tr("Internal"),
        None => lang.tr("Empty"),
    }
}

/// No ammunition the weapon can reach: on a vehicle, what of it is in
/// the character's own gear, with a button that moves it in (or that the
/// vehicle has none); else that there is none left. Returns
/// true if the character changed.
#[allow(clippy::too_many_arguments)]
fn missing_ammo(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, w: &Element, vehicle: Option<&(String, String)>, stowed: &[(String, String, f64)], status: &mut Option<(String, bool)>) -> bool {
    let mut changed = false;
    match vehicle {
        Some((vg, vn)) if !stowed.is_empty() => {
            ui.weak(lang.tr_fmt("Its ammunition is in your gear, not in {0}: {1}", &[vn, &stowed_names(stowed)]));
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
        None => {
            ui.weak(lang.tr_fmt("You do not have any Ammunition for {0} remaining!", &[&w.get("name")]));
        }
    }
    changed
}

/// A vehicle's physical condition monitor, or a device's matrix one:
/// its boxes and how many are filled.
pub fn condition_of(ch: &Doc, e: &Element, matrix_track: bool) -> (i32, i32) {
    if matrix_track {
        (matrix::condition_monitor(e), matrix::filled(e))
    } else {
        (vehicle::condition_monitor(e, &ch.vehicle_rules()), vehicle::filled(e))
    }
}

/// The boxes of [`condition_of`]; a click sets the damage. Returns true
/// if the character changed.
pub fn condition_ui(ui: &mut egui::Ui, ch: &mut Doc, lang: &Language, e: &Element, matrix_track: bool) -> bool {
    let ws = crate::theme::ws(ui);
    let guid = e.get("guid");
    let (boxes, filled) = condition_of(ch, e, matrix_track);
    let (color, tip) = if matrix_track { (ws.accent, lang.tr("Matrix Condition Monitor")) } else { (ws.physical, lang.tr("Condition Monitor")) };
    match widgets::track(ui, ("ws_item_track", matrix_track, &guid), boxes, filled, color, &tip) {
        Some(filled) if matrix_track => ch.set(Command::SetMatrixDamage { device: guid, filled }),
        Some(filled) => ch.set(Command::SetVehicleDamage { vehicle: guid, filled }),
        None => false,
    }
}

/// A device's matrix attributes; not its Device Rating when its row in
/// the table shows that (`rating` false).
pub fn matrix_tiles(lang: &Language, e: &Element, rating: bool) -> Vec<Tile> {
    ["Device Rating", "Attack", "Sleaze", "Data Processing", "Firewall"]
        .into_iter()
        .filter(|l| rating || *l != "Device Rating")
        .map(|l| Tile { head: lang.tr(l), body: matrix::total(e, l).to_string(), value: true, ..Default::default() })
        .collect()
}
