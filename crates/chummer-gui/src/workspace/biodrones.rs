//! At the table: the critters a rigger controls through cyberware
//! (Howling Shadows p. 181-183), beside their drones and vehicles. Each
//! is a character of its own, linked as a pet; the rules are
//! `chummer_core::play::biodrone`.

use chummer_core::command::Command;
use chummer_core::items::weapon;
use chummer_core::lang::Language;
use chummer_core::play::biodrone;
use chummer_core::play::rigging::{self, Mode, Rig, Test};
use eframe::egui::{self, RichText};

use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};
use crate::pdf_ui::Status;
use crate::pets::Pet;
use crate::theme;
use super::CharacterView;

impl CharacterView {
    /// The pets this character can control as biodrones.
    pub(super) fn biodrones(&self) -> Vec<Pet> {
        self.play.pets.borrow_mut().biodrones(&self.doc)
    }

    /// Jumping into one takes the rigger out of the others (`into`: a
    /// vehicle's guid, or a contact's).
    pub(super) fn jump_out(&mut self, into: &str) -> bool {
        let mut cmds = Vec::new();
        let (field, value) = (rigging::MODE_FIELD, Mode::Remote.key());
        for v in self.doc.items("vehicles", "vehicle").into_iter().filter(|v| v.get("guid") != into && rigging::mode_of(v).jumped_in()) {
            cmds.push(Command::SetItemText { guid: v.get("guid"), field: field.into(), value: value.into() });
        }
        for c in self.doc.items("contacts", "contact").into_iter().filter(|c| c.get("guid") != into && Mode::from_key(&c.get(field)).is_some_and(Mode::jumped_in)) {
            cmds.push(Command::SetContactField { contact: c.get("guid"), key: field.into(), value: value.into() });
        }
        let mut changed = false;
        for c in cmds {
            changed |= self.doc.set(c);
        }
        changed
    }

    /// One biodrone's card. Returns true if the character changed.
    pub(super) fn play_biodrone(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, pet: &Pet, rig: &Rig) -> bool {
        let ws = theme::ws(ui);
        let (ch, own) = (&pet.read.0, &pet.read.1);
        let Some(contact) = self.doc.items("contacts", "contact").into_iter().find(|c| c.get("guid") == pet.contact).cloned() else { return false };
        let mode = biodrone::mode_of(&contact, pet.implants, rig);
        let jumped = mode.jumped_in();
        let name = ch.display_name();
        let mut changed = false;
        let frame = widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(10, 9));
        let frame = if jumped { frame.stroke(egui::Stroke::new(1.0_f32, ws.primary)) } else { frame };
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(icons::icon(icons::PAW_PRINT, 14.0, if jumped { ws.accent } else { ws.muted }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(id) = &pet.id {
                        if widgets::icon_button(ui, icons::ARROW_RIGHT, 22.0).on_hover_text(lang.tr("Open Character")).clicked() {
                            crate::relationships_ui::request_open_member(ui.ctx(), id);
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(RichText::new(&name).font(widgets::bold(12.5)).color(ws.text));
                        ui.add(egui::Label::new(RichText::new(lang.data_name("critters.xml", "", &ch.doc.get("metatype"))).size(11.5).color(ws.muted)).truncate());
                    });
                });
            });
            // How it is controlled: what its cyberware allows.
            let modes = pet.implants.modes();
            let labels: Vec<(String, String)> = modes.iter().map(|m| (lang.tr(biodrone::mode_name(*m)), lang.tr(biodrone::mode_tip(*m, pet.implants)))).collect();
            let items: Vec<(&str, &str)> = labels.iter().map(|(l, t)| (l.as_str(), t.as_str())).collect();
            let at = modes.iter().position(|m| *m == mode).unwrap_or(0);
            if let Some(k) = ui.push_id(("bio_mode", &pet.contact), |ui| widgets::segmented(ui, &items, at, 22.0)).inner {
                if modes[k].jumped_in() && rig.control_rig == 0 {
                    *status = Some((lang.tr("Jumping in takes a control rig."), true));
                } else {
                    if modes[k].jumped_in() {
                        changed |= self.jump_out(&pet.contact);
                    }
                    changed |= self.doc.set(Command::SetContactField { contact: pet.contact.clone(), key: rigging::MODE_FIELD.into(), value: modes[k].key().into() });
                }
            }
            let line = [
                format!("{} {}", lang.tr("Body"), own.attr("BOD")),
                format!("{} {}", lang.tr("Agility"), own.attr("AGI")),
                format!("{} {}", lang.tr("Reaction"), own.attr("REA")),
                format!("{} {}", lang.tr("Strength"), own.attr("STR")),
                format!("{} {}", lang.tr("Armor"), own.armor),
                format!("{} {}", lang.tr("Physical limit"), own.limit_physical),
            ];
            super::play::fact_grid(ui, &line, 11.5, ws.muted);
            changed |= self.biodrone_tracks(ui, lang, status, pet, mode);
            let pools = biodrone::pools(&self.sheet, rig, &biodrone::Biodrone { contact: &pet.contact, ch, sheet: own, mode });
            // Its attacks, a row each; then the other tests, two in a row.
            for p in pools.iter().filter(|p| p.test == Test::Attack) {
                let w = p.weapon.as_ref().and_then(|(g, _)| chummer_core::play::find(&ch.doc, g));
                let st = w.map(|w| weapon::stats(ch, own, w));
                let label = st.map_or_else(|| p.title.clone(), |s| format!("{}   {}   {} {}", p.title, s.damage, lang.tr("AP"), if s.ap.is_empty() { "0" } else { &s.ap }));
                let width = ui.available_width();
                self.drone_tile(ui, lang, p, &label, width);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let tiles = widgets::even_widths(ui.available_width(), 2, 6.0);
                for (k, p) in pools.iter().filter(|p| p.test != Test::Attack).enumerate() {
                    self.drone_tile(ui, lang, p, &lang.tr(&p.title), tiles[k % 2]);
                }
            });
        });
        changed
    }

    /// Its condition monitors: a click marks the critter's own. Jumped
    /// in, the rigger feels what it takes.
    fn biodrone_tracks(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, pet: &Pet, mode: Mode) -> bool {
        let ws = theme::ws(ui);
        let (ch, own) = (&pet.read.0, &pet.read.1);
        let rows = [(lang.tr("Physical"), ch.physical_cm_filled, own.physical_cm, ws.physical, true), (lang.tr("Stun"), ch.stun_cm_filled, own.stun_cm, ws.stun, false)];
        let name_w = rows.iter().map(|r| widgets::text_width(ui, &r.0.to_uppercase(), &egui::FontId::proportional(10.5))).fold(0.0, f32::max).ceil() + 2.0;
        for (label, filled, boxes, color, physical) in rows {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                widgets::cell(ui, name_w, 14.0, |ui| ui.label(widgets::overline(&label, &ws)));
                let per_row = ((ui.available_width() - 50.0) / 16.0).floor().max(4.0) as i32;
                let clicked = widgets::small_track(ui, ("bio_cm", &pet.contact, physical), boxes, filled.min(boxes), per_row, 14.0, color, &label);
                ui.label(widgets::mono(format!("{filled}/{boxes}"), 11.0, ws.muted));
                let Some(f) = clicked else { return };
                let (Some(id), Some(b)) = (&pet.id, self.doc.backend()) else {
                    *status = Some((lang.tr("It is a linked file: open it to mark its damage."), true));
                    return;
                };
                let cmd = if physical { Command::SetPhysicalDamage { filled: f } } else { Command::SetStunDamage { filled: f } };
                if let Err(e) = b.session().edit_now(id, cmd) {
                    *status = Some((e.to_string(), true));
                    return;
                }
                let name = ch.display_name();
                if mode.jumped_in() && f >= boxes && f > filled {
                    self.play.biofeedback = Some((name.clone(), rigging::DUMPSHOCK_DV, mode == Mode::Hot));
                    *status = Some((lang.tr_fmt("{0} is down: dumpshock.", &[&name]), true));
                } else if let Some((dv, phys)) = rigging::biofeedback(mode, f - filled) {
                    self.play.biofeedback = Some((name, dv, phys));
                }
            });
        }
        false
    }

    /// Items that should have brought a weapon and did not: a critter's
    /// Natural Weapon power that is only text, a cybergun or a throwing
    /// knife bought before they brought theirs. One line for all, with
    /// the button that makes them weapons. Returns true if the character
    /// changed.
    pub(crate) fn natural_weapon_notice(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let todo = self.no_weapon.get(self.doc.revision(), (), || {
            let powers = weapon::powers_without_weapon(&self.doc).into_iter().map(|p| (p.get("guid"), p.get("extra")));
            let items = chummer_core::items::linked::without_weapon(&self.doc, &self.store).into_iter().map(|e| (e.get("guid"), e.get("name")));
            powers.chain(items).collect::<Vec<_>>()
        });
        if todo.is_empty() {
            return false;
        }
        let ws = theme::ws(ui);
        let all = todo.iter().map(|t| t.1.as_str()).collect::<Vec<_>>().join(", ");
        let button = lang.tr(if todo.len() == 1 { "Make it a weapon" } else { "Make them weapons" });
        let mut changed = false;
        widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, Some(icons::PLUS), &button, Look::Primary, 24.0).on_hover_text(lang.tr("Puts its weapon under Weapons, ready to roll")).clicked() {
                        for (guid, _) in &todo {
                            changed |= self.doc.set(Command::BringWeapon { from: guid.clone() });
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(icons::icon(icons::SWORD, 14.0, ws.accent));
                        ui.add(egui::Label::new(RichText::new(&all).size(12.0).color(ws.text)).truncate()).on_hover_text(&all);
                    });
                });
            });
        });
        changed
    }
}
