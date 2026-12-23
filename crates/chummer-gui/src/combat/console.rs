//! The rigger console: the battle map side panel's Rigger section, with
//! every vehicle and drone of a character, how each is controlled (and so who rolls what), its
//! condition, its weapons and ammunition, the pools it rolls now, and
//! what can be done with it on the map: deploy it, aim one of its
//! weapons, or send a group of drones at one target.

use std::collections::BTreeSet;

use chummer_core::campaign::scene::{Domain, Icon, Kind, Layer, Object, ObjectId, Rgba, SceneCmd};
use chummer_core::play::biodrone;
use chummer_core::play::rigging::{self, Mode, Test};
use eframe::egui::{self, RichText, Stroke, Vec2};

use super::{tok, weapons_of, Aim, CombatUi, Ctx, Effect, Out};
use crate::theme;
use crate::workspace::{icons, widgets};

/// The console's state: whose it is, and the drones picked for a group
/// action.
#[derive(Default)]
pub(super) struct Console {
    /// The rigger's member and token.
    pub(super) open: Option<(String, ObjectId)>,
    picked: BTreeSet<String>,
    /// Opened from the map (the wheel): the section scrolls into view
    /// and unfolds once.
    reveal: bool,
}

/// The token of vehicle `guid` on the map, if it is deployed.
fn deployed(cx: &Ctx<'_>, member: &str, guid: &str) -> Option<ObjectId> {
    cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).find(|t| t.member == Some(member) && t.vehicle == Some(guid)).map(|t| t.o.id)
}

/// A critter on this map's side of things that a rigger can control.
struct Biodrone<'a> {
    /// The rigger's contact it is linked to.
    contact: &'a chummer_core::xml::Element,
    /// Its member.
    member: String,
    ch: &'a chummer_core::character::Character,
    /// Its own sheet.
    sheet: &'a chummer_core::calc::Sheet,
    implants: biodrone::Implants,
}

/// The rigger's biodrones whose sheets are here.
fn biodrones<'a>(cx: &Ctx<'a>, ch: &'a chummer_core::character::Character) -> Vec<Biodrone<'a>> {
    biodrone::linked(ch)
        .filter_map(|(contact, member)| {
            let (ch, sheet) = cx.sheets.own(&member)?;
            let implants = biodrone::implants(ch);
            implants.controlled().then_some(Biodrone { contact, member, ch, sheet, implants })
        })
        .collect()
}

/// It has something for the console: vehicles, drones, biodrones.
pub(super) fn is_rigger(cx: &Ctx<'_>, ch: &chummer_core::character::Character) -> bool {
    !ch.items("vehicles", "vehicle").is_empty() || !biodrones(cx, ch).is_empty()
}

/// Jumping into one takes the rigger out of the others (`into`: its
/// guid, or its contact's).
fn jump_out(ch: &chummer_core::character::Character, member: &str, into: &str, out: &mut Out) {
    let value = || Mode::Remote.key().to_owned();
    for v in ch.items("vehicles", "vehicle").into_iter().filter(|v| v.get("guid") != into && rigging::mode_of(v).jumped_in()) {
        out.effects.push(Effect::SetVehicleField { member: member.to_owned(), vehicle: v.get("guid"), field: rigging::MODE_FIELD, value: value() });
    }
    for (c, _) in biodrone::linked(ch).filter(|(c, _)| c.get("guid") != into && Mode::from_key(&c.get(rigging::MODE_FIELD)).is_some_and(Mode::jumped_in)) {
        out.effects.push(Effect::SetContactField { member: member.to_owned(), contact: c.get("guid"), field: rigging::MODE_FIELD, value: value() });
    }
}

/// A biodrone's card: how it is controlled, its condition, what it rolls
/// now, and its attacks.
#[allow(clippy::too_many_arguments)]
fn biodrone_card(this: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, rigger: &str, token: ObjectId, rigger_ch: &chummer_core::character::Character, rigger_sheet: &chummer_core::calc::Sheet, rig: &rigging::Rig, b: &Biodrone<'_>, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let guid = b.contact.get("guid");
    let name = b.ch.display_name();
    let mode = biodrone::mode_of(b.contact, b.implants, rig);
    let on_map = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).find(|t| t.member == Some(b.member.as_str()) && t.vehicle.is_none()).map(|t| t.o.id);
    let inner = (ui.available_width().min(ui.clip_rect().right() - ui.cursor().left()) - 22.0).max(120.0);
    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(inner);
        ui.set_max_width(inner);
        ui.horizontal(|ui| {
            ui.label(icons::icon(icons::PAW_PRINT, 15.0, ws.accent));
            ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(13.0)).color(ws.text)).wrap());
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang.data_name("critters.xml", "", &b.ch.doc.get("metatype"))).size(11.0).color(ws.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match on_map {
                Some(id) => {
                    if widgets::button(ui, Some(icons::MAP_PIN), &lang.tr("On the map"), widgets::Look::Ghost, 22.0).on_hover_text(lang.tr("It is on the map")).clicked() {
                        this.focus = Some(id);
                    }
                }
                None => {
                    if widgets::button(ui, Some(icons::PLUS), &lang.tr("Deploy"), widgets::Look::Secondary, 22.0).on_hover_text(lang.tr("Put its token next to the rigger")).clicked() {
                        if let Some(r) = tok(cx.scene, token) {
                            let s = cx.scene.grid.size.max(0.5);
                            let mut o = Object::new(Layer::Tokens, r.o.x - s, r.o.y + s, s * 0.8, s * 0.8, Kind::Token { label: name.clone(), color: Rgba::TRANSPARENT, image: None, member: Some(b.member.clone()), side: r.side, domain: Domain::Ground, icon: Icon::Critter, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: None });
                            o.owner = r.o.owner.clone();
                            out.cmds.push(SceneCmd::Add { object: o, index: None });
                        }
                    }
                }
            });
        });
        // How it is controlled (the modes its cyberware allows).
        let modes = b.implants.modes();
        let labels: Vec<(String, String)> = modes.iter().map(|m| (lang.tr(biodrone::mode_name(*m)), lang.tr(biodrone::mode_tip(*m, b.implants)))).collect();
        let items: Vec<(&str, &str)> = labels.iter().map(|(l, t)| (l.as_str(), t.as_str())).collect();
        let at = modes.iter().position(|m| *m == mode).unwrap_or(0);
        if let Some(k) = ui.push_id(("biodrone mode", &guid), |ui| widgets::segmented(ui, &items, at, 22.0)).inner {
            if modes[k].jumped_in() && rig.control_rig == 0 {
                out.status = Some((lang.tr("Jumping in takes a control rig."), true));
            } else {
                if modes[k].jumped_in() {
                    jump_out(rigger_ch, rigger, &guid, out);
                }
                out.effects.push(Effect::SetContactField { member: rigger.to_owned(), contact: guid.clone(), field: rigging::MODE_FIELD, value: modes[k].key().to_owned() });
            }
        }
        track(ui, &lang.tr("Physical"), b.ch.physical_cm_filled, b.sheet.physical_cm, ws.physical);
        track(ui, &lang.tr("Stun"), b.ch.stun_cm_filled, b.sheet.stun_cm, ws.stun);
        // What it rolls now.
        let pools = biodrone::pools(rigger_sheet, rig, &biodrone::Biodrone { contact: &guid, ch: b.ch, sheet: b.sheet, mode });
        let tip = |d: &rigging::DronePool| -> String {
            let mut t: Vec<String> = d.parts.iter().map(|p| format!("{} {}", p.label, p.value)).collect();
            t.extend(d.limit.map(|l| format!("[{l}]")));
            t.extend(d.notes.iter().map(|n| lang.tr(n)));
            t.join("\n")
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            for d in pools.iter().filter(|d| d.test != Test::Attack) {
                let text = if d.test == Test::Initiative { format!("{} {}+{}d6", lang.tr(&d.title), d.dice, d.init_dice) } else { format!("{} {}", lang.tr(&d.title), d.dice) };
                widgets::small_chip(ui, &text, ws.text).on_hover_text(tip(d));
            }
        });
        for d in pools.iter().filter(|d| d.test == Test::Attack) {
            let Some((wg, wname)) = &d.weapon else { continue };
            ui.horizontal(|ui| {
                ui.label(icons::icon(icons::SWORD, 13.0, ws.muted));
                ui.add(egui::Label::new(RichText::new(wname).size(12.0).color(ws.text)).truncate());
                ui.label(RichText::new(d.dice.to_string()).size(11.5).color(ws.accent)).on_hover_text(tip(d));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled_ui(on_map.is_some(), |ui| widgets::button(ui, Some(icons::CROSSHAIR), "", widgets::Look::Secondary, 22.0)).inner.on_hover_text(lang.tr("Aim")).on_disabled_hover_text(lang.tr("Deploy it first")).clicked() {
                        if let Some(id) = on_map {
                            this.aim = Some(Aim::new(id, wg.clone(), super::AimKind::Weapon));
                        }
                    }
                });
            });
        }
    });
}

/// Boxes as a bar: `filled` of `max`.
fn track(ui: &mut egui::Ui, label: &str, filled: i32, max: i32, color: egui::Color32) {
    let ws = theme::ws(ui);
    let row = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // The label column: the tracks start at one x.
        widgets::cell(ui, 46.0, 14.0, |ui| ui.add(egui::Label::new(RichText::new(label).size(10.5).color(ws.muted)).truncate()));
        // All the boxes on this line (many: narrower; past its end they
        // widened the panel and cut everything in it).
        let n = max.clamp(0, 30);
        let w = ((ui.available_width() - 40.0) / n.max(1) as f32 - 2.0).floor().clamp(2.0, 7.0);
        for k in 0..n {
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 10.0), egui::Sense::hover());
            ui.painter().rect(r, egui::CornerRadius::same(1), if k < filled { color } else { ws.well }, Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        }
        ui.label(RichText::new(format!(" {filled}/{max}")).size(10.5).color(if filled >= max { ws.error } else { ws.muted }));
    });
    ui.spacing_mut().interact_size.y = row;
}

impl CombatUi {
    /// Opens the console of `member` (its token `token`).
    pub(super) fn open_console(&mut self, member: &str, token: ObjectId) {
        self.console.open = Some((member.to_owned(), token));
        self.console.reveal = true;
    }

    /// The battle map side panel's Rigger section: the chosen rigger's
    /// vehicles and drones (the only rigger on the map when there is just
    /// one; else a pick among them). What it asks for is handed to the
    /// next `overlay`.
    pub fn rigger_section(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>) {
        let ws = theme::ws(ui);
        let lang = cx.lang;
        // Riggers on the map: tokens of characters with vehicles (not the
        // vehicles' own tokens), one per character.
        let mut riggers: Vec<(String, ObjectId, String)> = Vec::new();
        for o in &cx.scene.objects {
            let Some(t) = tok(cx.scene, o.id) else { continue };
            let (Some(m), None) = (t.member, t.vehicle) else { continue };
            if riggers.iter().any(|(x, _, _)| x == m) {
                continue;
            }
            if cx.sheets.sheet(m).is_some_and(|(ch, _)| is_rigger(cx, ch)) {
                riggers.push((m.to_owned(), o.id, t.name()));
            }
        }
        if riggers.is_empty() {
            return;
        }
        if self.console.open.as_ref().is_none_or(|(m, _)| !riggers.iter().any(|(x, _, _)| x == m)) {
            self.console.open = (riggers.len() == 1).then(|| (riggers[0].0.clone(), riggers[0].1));
        }
        let id = ui.make_persistent_id("battle_rigger_section");
        let reveal = std::mem::take(&mut self.console.reveal);
        // (Open to start with.)
        ui.data_mut(|d| {
            if reveal || d.get_temp::<bool>(id).is_none() {
                d.insert_temp(id, true);
            }
        });
        if reveal {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
        }
        let mut out = std::mem::take(&mut self.side_out);
        if widgets::fold_line(ui, id, &lang.tr("Rigger")) {
            // Several riggers: whose drones.
            if riggers.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for (m, t, name) in &riggers {
                        let on = self.console.open.as_ref().is_some_and(|(x, _)| x == m);
                        if widgets::choice_box(ui, on, name).clicked() {
                            self.console.open = Some((m.clone(), *t));
                        }
                    }
                });
                if self.console.open.is_none() {
                    ui.label(RichText::new(lang.tr("Pick a rigger, or Rigger console on a token's wheel.")).size(11.5).color(ws.muted));
                }
            }
            self.console_body(ui, cx, &mut out);
        }
        self.side_out = out;
    }

    /// The chosen rigger's vehicles and drones.
    fn console_body(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, out: &mut Out) {
        let Some((member, rigger)) = self.console.open.clone() else { return };
        let Some((ch, sheet)) = cx.sheets.sheet(&member) else {
            self.console.open = None;
            return;
        };
        let lang = cx.lang;
        let who = [ch.doc.get("alias"), ch.doc.get("name"), tok(cx.scene, rigger).map(|t| t.name()).unwrap_or_default()].into_iter().find(|n| !n.trim().is_empty()).unwrap_or_else(|| lang.tr("Rigger"));
        let mut draw = |this: &mut CombatUi, ui: &mut egui::Ui| {
            let ws = theme::ws(ui);
            let rig = rigging::rig(ch, sheet.simple_drones);
            // The rigger: control rig, RCC and what it shares.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(icons::icon(icons::ROBOT, 16.0, ws.accent));
                ui.label(RichText::new(&who).font(widgets::bold(14.0)).color(ws.text));
                let cr = if rig.control_rig > 0 { lang.tr_fmt("Control rig {0}", &[&rig.control_rig]) } else { lang.tr("No control rig") };
                ui.label(RichText::new(cr).size(12.0).color(ws.muted));
                if let Some(rcc) = &rig.rcc {
                    let soft: Vec<String> = rcc.autosofts.iter().map(|a| if a.target.is_empty() { format!("{} {}", a.kind.label(), a.rating) } else { format!("{} ({}) {}", a.kind.label(), a.target, a.rating) }).collect();
                    let tip = if soft.is_empty() { lang.tr("Shares no autosofts") } else { lang.tr_fmt("Shares: {0}", &[&soft.join(", ")]) };
                    ui.label(RichText::new(format!("{} DR {}", rcc.name, rcc.device_rating)).size(12.0).color(ws.muted)).on_hover_text(tip);
                }
            });
            widgets::divider(ui, None);
            let vehicles: Vec<_> = ch.items("vehicles", "vehicle");
            let biodrones = biodrones(cx, ch);
            if vehicles.is_empty() && biodrones.is_empty() {
                ui.label(RichText::new(lang.tr("No vehicles or drones.")).color(ws.muted));
                return;
            }
            ui.vertical(|ui| {
                for v in vehicles {
                    let guid = v.get("guid");
                    let mode = rigging::mode_of(v);
                    let drone = chummer_core::items::vehicle::is_drone(v);
                    // Exactly the panel's inner width (what is in view: a
                    // wide row above may have widened the panel's ui).
                    let inner = (ui.available_width().min(ui.clip_rect().right() - ui.cursor().left()) - 22.0).max(120.0);
                    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(inner);
                        ui.set_max_width(inner);
                        ui.horizontal(|ui| {
                            let mut on = this.console.picked.contains(&guid);
                            if widgets::check(ui, &mut on, "").on_hover_text(lang.tr("Pick for a group action")).changed() {
                                if on {
                                    this.console.picked.insert(guid.clone());
                                } else {
                                    this.console.picked.remove(&guid);
                                }
                            }
                            ui.label(icons::icon(if drone { icons::ROBOT } else { icons::CAR }, 15.0, ws.accent));
                            ui.add(egui::Label::new(RichText::new(v.get("name")).font(widgets::bold(13.0)).color(ws.text)).wrap());
                        });
                        // Its kind, and what can be done with it on the map.
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(v.get("category")).size(11.0).color(ws.muted));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if let Some(id) = deployed(cx, &member, &guid) {
                                    // A crash: rare, so in the ⋯ menu.
                                    let r = widgets::icon_button(ui, icons::DOTS_THREE, 22.0);
                                    egui::Popup::menu(&r).show(|ui| {
                                        let body = chummer_core::items::vehicle::stats_with(v, &sheet.vehicle_rules).body;
                                        if ui.button(lang.tr_fmt("Crash… (it and everyone aboard resist {0}, AP −6)", &[&body])).on_hover_text(lang.tr("A failed Vehicle test on a collision course, or a critical glitch (SR5 p. 201)")).clicked() {
                                            ui.close();
                                            crash(this, cx, id, body, lang, out);
                                        }
                                    });
                                }
                                match deployed(cx, &member, &guid) {
                                    Some(id) => {
                                        if widgets::button(ui, Some(icons::MAP_PIN), &lang.tr("On the map"), widgets::Look::Ghost, 22.0).on_hover_text(lang.tr("It is on the map")).clicked() {
                                            this.focus = Some(id);
                                        }
                                    }
                                    None => {
                                        if widgets::button(ui, Some(icons::PLUS), &lang.tr("Deploy"), widgets::Look::Secondary, 22.0).on_hover_text(lang.tr("Put its token next to the rigger")).clicked() {
                                            if let Some(r) = tok(cx.scene, rigger) {
                                                let s = cx.scene.grid.size.max(0.5);
                                                let n = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|t| t.member == Some(member.as_str()) && t.vehicle.is_some()).count() as f64;
                                                let at = [r.o.x + s * (1.0 + n), r.o.y + s];
                                                let air = v.get("category").contains("Air") || v.get("category").contains("Aircraft") || v.get("category").contains("Drones: Micro") || v.get("category").contains("Drones: Mini");
                                                let mut o = Object::new(Layer::Tokens, at[0], at[1], s * 0.8, s * 0.8, Kind::Token { label: v.get("name"), color: Rgba::TRANSPARENT, image: None, member: Some(member.clone()), side: r.side, domain: if air { Domain::Air } else { Domain::Ground }, icon: if drone { Icon::Drone } else { Icon::Vehicle }, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: Some(guid.clone()) });
                                                o.owner = r.o.owner.clone();
                                                out.cmds.push(SceneCmd::Add { object: o, index: None });
                                            }
                                        }
                                    }
                                }
                            });
                        });
                        // How it is controlled: who rolls, with what.
                        ui.horizontal_wrapped(|ui| {
                            let items: Vec<(&str, &str)> = Mode::ALL.iter().map(|m| (m.short(), m.label())).collect();
                            let at = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
                            if let Some(k) = widgets::segmented(ui, &items, at, 22.0) {
                                if Mode::ALL[k].jumped_in() {
                                    jump_out(ch, &member, &guid, out);
                                }
                                out.effects.push(Effect::SetVehicleField { member: member.clone(), vehicle: guid.clone(), field: rigging::MODE_FIELD, value: Mode::ALL[k].key().to_owned() });
                            }
                            if rig.rcc.is_some() {
                                let mut slaved = rigging::slaved(v);
                                if widgets::check(ui, &mut slaved, &lang.tr("Slaved to the RCC")).on_hover_text(lang.tr("Slaved drones run the RCC's shared autosofts and use its Firewall")).changed() {
                                    out.effects.push(Effect::SetVehicleField { member: member.clone(), vehicle: guid.clone(), field: rigging::SLAVED_FIELD, value: if slaved { "True" } else { "False" }.into() });
                                }
                            }
                        });
                        let max = chummer_core::play::vehicle::condition_monitor(v, &sheet.vehicle_rules);
                        track(ui, &lang.tr("Damage"), chummer_core::play::vehicle::filled(v), max, ws.physical);
                        track(ui, &lang.tr("Matrix"), chummer_core::play::matrix::filled(v), chummer_core::play::matrix::condition_monitor(v), ws.accent);
                        // The pools it rolls now, with why one cannot be rolled.
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            for d in sheet.drones.iter().filter(|d| d.vehicle == guid && d.test != Test::Attack) {
                                let text = if d.test == Test::Initiative { format!("{} {}+{}d6", lang.tr(d.test.short()), d.dice, d.init_dice) } else { format!("{} {}", lang.tr(d.test.short()), d.dice) };
                                let color = if d.blocked.is_some() { ws.warning } else { ws.text };
                                let mut tip: Vec<String> = d.parts.iter().map(|p| format!("{} {}", p.label, p.value)).collect();
                                if let Some(l) = d.limit {
                                    tip.push(format!("[{l}]"));
                                }
                                tip.extend(d.notes.iter().cloned());
                                if let Some(b) = &d.blocked {
                                    tip.push(b.clone());
                                }
                                widgets::small_chip(ui, &text, color).on_hover_text(tip.join("\n"));
                            }
                        });
                        // In a chase: its range and the chase actions (SR5 p. 204).
                        if let Some(id) = deployed(cx, &member, &guid).filter(|_| cx.scene.chase.on) {
                            chase_row(this, ui, cx, id, out);
                        }
                        // Its weapons: ammunition, reload, aim.
                        for w in weapons_of(ch, Some(&guid)) {
                            let wg = w.get("guid");
                            let atk = sheet.drones.iter().find(|d| d.vehicle == guid && d.test == Test::Attack && d.weapon.as_ref().is_some_and(|(g, _)| *g == wg));
                            // Its name, then its numbers and actions under it
                            // (the panel is narrow).
                            ui.horizontal(|ui| {
                                ui.label(icons::icon(icons::CROSSHAIR, 13.0, ws.muted));
                                ui.add(egui::Label::new(RichText::new(w.get("name")).size(12.0).color(ws.text)).wrap());
                            });
                            ui.horizontal(|ui| {
                                if let Some(d) = atk {
                                    let c = if d.blocked.is_some() { ws.warning } else { ws.accent };
                                    ui.label(RichText::new(format!("{} {}", lang.tr("Attack"), d.dice)).size(11.5).color(c)).on_hover_text(d.parts.iter().map(|p| format!("{} {}", p.label, p.value)).chain(d.blocked.clone()).collect::<Vec<_>>().join("\n"));
                                }
                                if chummer_core::play::ammo::uses_ammo(w) {
                                    let left = chummer_core::play::ammo::remaining(w);
                                    let cap = chummer_core::play::ammo::capacity(ch, w);
                                    // Rounds loaded of what it holds, said so (a bare
                                    // "0/42" read like a score).
                                    let tip = if left == 0 { lang.tr("Empty: Reload") } else { lang.tr_fmt("{0} rounds loaded of {1}", &[&left, &cap]) };
                                    ui.label(RichText::new(lang.tr_fmt("ammo {0}/{1}", &[&left, &cap])).size(11.5).color(if left == 0 { ws.error } else { ws.muted })).on_hover_text(tip);
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let token = deployed(cx, &member, &guid);
                                    // Icons (the row is narrow), what they do on hover.
                                    if ui.add_enabled_ui(token.is_some(), |ui| widgets::button(ui, Some(icons::CROSSHAIR), "", widgets::Look::Secondary, 22.0)).inner.on_hover_text(lang.tr("Aim")).on_disabled_hover_text(lang.tr("Deploy it first")).clicked() {
                                        if let Some(id) = token {
                                            this.aim = Some(Aim::new(id, wg.clone(), super::AimKind::Weapon));
                                        }
                                    }
                                    if chummer_core::play::ammo::uses_ammo(w) && widgets::button(ui, Some(icons::ARROWS_CLOCKWISE), "", widgets::Look::Secondary, 22.0).on_hover_text(lang.tr("Reload")).clicked() {
                                        out.effects.push(Effect::Reload { member: member.clone(), weapon: wg.clone() });
                                    }
                                });
                            });
                        }
                    });
                    ui.add_space(6.0);
                }
            });
            for b in &biodrones {
                biodrone_card(this, ui, cx, &member, rigger, ch, sheet, &rig, b, out);
                ui.add_space(6.0);
            }
            // A group: one target for every picked drone that is on the map.
            if ch.items("vehicles", "vehicle").is_empty() {
                return;
            }
            ui.horizontal(|ui| {
                let group: Vec<(ObjectId, String)> = this.console.picked.iter().filter_map(|g| {
                    let id = deployed(cx, &member, g)?;
                    let w = weapons_of(ch, Some(g)).into_iter().next()?;
                    Some((id, w.get("guid")))
                }).collect();
                let label = lang.tr_fmt("Group attack ({0})", &[&group.len()]);
                if ui.add_enabled_ui(group.len() >= 2, |ui| widgets::button(ui, Some(icons::CROSSHAIR), &label, widgets::Look::Primary, 26.0)).inner.on_hover_text(lang.tr("Every picked drone on the map fires its first weapon at the target you click (the RCC's group command)")).on_disabled_hover_text(lang.tr("Pick two or more deployed drones")).clicked() {
                    let (first, rest) = group.split_first().map(|(f, r)| (f.clone(), r.to_vec())).unwrap_or_default();
                    this.aim = Some(Aim { also: rest, ..Aim::new(first.0, first.1, super::AimKind::Weapon) });
                }
            });
        };
        draw(self, ui);
    }
}

/// A crash (SR5 p. 201): the vehicle and everyone aboard resist its
/// Body, AP −6; people take Stun when the Body is under their armor.
fn crash(this: &mut CombatUi, cx: &Ctx<'_>, vehicle: ObjectId, body: i32, lang: &chummer_core::lang::Language, out: &mut Out) {
    use chummer_core::combat::exchange::{Attack, AttackKind, Exchange, Stage};
    use chummer_core::combat::{Formula, Term};
    let Some(v) = tok(cx.scene, vehicle) else { return };
    let lead = this.fresh_id(cx.scene);
    let aboard: Vec<_> = std::iter::once(v.o.id).chain(cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|t| t.state.aboard == Some(vehicle)).map(|t| t.o.id)).collect();
    for (k, id) in aboard.into_iter().enumerate() {
        let Some(t) = tok(cx.scene, id) else { continue };
        out.cmds.push(SceneCmd::PutExchange(Box::new(Exchange {
            id: chummer_core::combat::exchange::follow_id(lead, id, k as u64),
            round: cx.scene.tracker.round,
            pass: cx.scene.tracker.pass,
            attacker: super::aim::party(&v),
            target: super::aim::party(&t),
            attack: Attack { kind: AttackKind::Crash, weapon_name: lang.tr("Crash"), group: lead, ..Default::default() },
            dv: Formula::new().with(Term::base(lang.tr("Vehicle Body"), body)),
            ap: Formula::new().with(Term::rule("Crash", chummer_core::combat::tactics::CRASH_AP, "SR5 p. 202")),
            physical: true,
            stage: Stage::Soak,
            at: chummer_core::campaign::now_ms(),
            log: vec![lang.tr("Then Composure (4), or −1 die a hit short for that many turns")],
            ..Default::default()
        })));
    }
}

/// A vehicle's chase: how far it is from what it chases (or what chases
/// it), and its chase actions as buttons.
fn chase_row(this: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, me: ObjectId, out: &mut Out) {
    use chummer_core::combat::tactics::{range_label, ChaseAction};
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let chase = &cx.scene.chase;
    for leg in chase.legs.iter().filter(|l| l.pursuer == me || l.target == me) {
        let pursuing = leg.pursuer == me;
        let other = if pursuing { leg.target } else { leg.pursuer };
        let Some(o) = tok(cx.scene, other) else { continue };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(icons::icon(icons::FLAG_CHECKERED, 13.0, ws.accent));
            let what = if pursuing { lang.tr_fmt("Chasing {0}", &[&o.name()]) } else { lang.tr_fmt("{0} is chasing", &[&o.name()]) };
            ui.label(RichText::new(format!("{what}: {}", lang.tr(range_label(leg.range)))).size(12.0).color(ws.text));
            let acts: &[ChaseAction] = if pursuing { &[ChaseAction::CatchUp, ChaseAction::CutOff, ChaseAction::Ram, ChaseAction::Stunt] } else { &[ChaseAction::BreakAway, ChaseAction::Stunt] };
            for a in acts {
                let close = !a.close() || leg.range == 0;
                let tip = if close { lang.tr("A Complex Action: the driver rolls Vehicle skill + Reaction") } else { lang.tr("Only at short range") };
                let label = lang.tr(a.label());
                widgets::wrap_for(ui, widgets::button_width(ui, None, &label, 22.0));
                if ui.add_enabled_ui(close && leg.range < 4, |ui| widgets::button(ui, None, &label, widgets::Look::Secondary, 22.0)).inner.on_hover_text(tip).clicked() {
                    let Some(m) = tok(cx.scene, me) else { return };
                    let aim = Aim::new(me, String::new(), super::AimKind::Weapon);
                    let mut e = this.begin(cx, &m, &o, None, &chummer_core::combat::plan::AttackPlan { weapon_name: lang.tr(a.label()), ..Default::default() }, &aim);
                    e.attack.kind = chummer_core::combat::exchange::AttackKind::Chase;
                    e.attack.chase = a.key().to_owned();
                    e.attack.distance = chummer_core::combat::tactics::chase_metres(chase.handling, leg.range) as f32;
                    out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
                }
            }
        });
    }
}
