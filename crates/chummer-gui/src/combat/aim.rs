//! Aiming: the range bands, the bar of modes and options, the line of
//! fire with the odds, extra targets (a shotgun's spread, a split pool),
//! and the spots a grenade or a suppression zone is aimed at. A click
//! starts the exchanges.

use chummer_core::campaign::scene::{Blast, ObjectId, Scene, SceneCmd};
use chummer_core::character::Character;
use chummer_core::calc::Sheet;
use chummer_core::combat::exchange::{Attack, AttackKind, Exchange, Party, Stage};
use chummer_core::combat::plan::{self, MeleeOpts};
use chummer_core::combat::ranged::{self, Mode, Options};
use chummer_core::combat::tactics::{self, Choke, Material};
use chummer_core::xml::Element;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};

use super::{attack_ctx, dist, in_melee, plan_attack, tok, weapons_of, CombatUi, Ctx, Out, Tok};
use crate::canvas::tactical::metres;
use crate::theme;
use crate::workspace::{icons, widgets};

/// What is being aimed.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum AimKind {
    /// A weapon at a token (or, firing suppressive, at a spot).
    Weapon,
    /// A grenade or rocket at a spot: its blast.
    Throw(Blast),
    /// The vehicle itself, driven into a token.
    Ram,
}

/// An attack being aimed: the weapon picked, the target not yet.
#[derive(Debug, Clone)]
pub(super) struct Aim {
    pub attacker: ObjectId,
    pub weapon: String,
    pub mode: Option<Mode>,
    pub opts: Options,
    pub melee: MeleeOpts,
    /// Blind fire was set by the line of fire (not by hand).
    pub auto_blind: bool,
    /// More attackers at the same target (a group of drones): token,
    /// weapon.
    pub also: Vec<(ObjectId, String)>,
    pub kind: AimKind,
    /// The called shot's key ("" none).
    pub called: &'static str,
    /// The maneuver's key ("" none).
    pub maneuver: &'static str,
    pub choke: Choke,
    /// Targets picked with Shift before the click.
    pub extra: Vec<ObjectId>,
    /// The barrier between, as the attacker says it is (none: as the map
    /// has it).
    pub material: Option<Material>,
    /// Nothing in the way, whatever the map shows.
    pub clear: bool,
    /// A ram's speed set by hand, metres a combat turn (none: as moved).
    pub speed: Option<f32>,
}

impl Aim {
    pub fn new(attacker: ObjectId, weapon: String, kind: AimKind) -> Aim {
        Aim { attacker, weapon, mode: None, opts: Options::default(), melee: MeleeOpts::default(), auto_blind: false, also: Vec::new(), kind, called: "", maneuver: "", choke: Choke::Narrow, extra: Vec::new(), material: None, clear: false, speed: None }
    }
}

/// The picks of an aim (or an exchange) put on an attack context.
pub(super) fn picks(ac: &mut plan::AttackCtx, called: &str, maneuver: &str, choke: u8) {
    ac.called = tactics::called(called);
    ac.maneuver = tactics::maneuver(maneuver);
    ac.choke = Choke::from_key(choke);
}

/// The party of a token.
pub(super) fn party(u: &Tok<'_>) -> Party {
    Party { token: u.o.id, name: u.name(), member: u.member.map(str::to_owned), vehicle: u.vehicle.map(str::to_owned) }
}

/// The skill a weapon attacks with, rated.
fn skill_of(ch: &Character, sheet: &Sheet, w: &Element) -> i32 {
    let st = chummer_core::items::weapon::stats(ch, sheet, w);
    sheet.skills.iter().find(|s| s.name == st.skill).map_or(0, |s| s.rating)
}

/// The metres a token moved this combat turn (a ram's speed).
pub(super) fn speed_of(scene: &Scene, t: &Tok<'_>) -> f64 {
    if t.moved_turn == scene.turn && scene.turn > 0 { t.moved as f64 } else { 0.0 }
}

impl CombatUi {
    /// Aiming: the range bands, the line of fire to the token under the
    /// pointer with the odds, the firing modes and options; a click on a
    /// token attacks it (Shift adds it to the targets).
    pub(super) fn targeting(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, mut aim: Aim, out: &mut Out) {
        let ws = theme::ws(ui);
        let lang = cx.lang;
        let Some(a) = tok(cx.scene, aim.attacker) else {
            self.aim = None;
            return;
        };
        let Some(member) = a.member else {
            self.aim = None;
            return;
        };
        let Some((ch, sheet)) = cx.sheets.sheet(member) else {
            self.aim = None;
            return;
        };
        let w = match aim.kind {
            AimKind::Ram => None,
            _ => match weapons_of(ch, a.vehicle).into_iter().find(|w| w.get("guid") == aim.weapon) {
                Some(w) => Some(w),
                None => {
                    self.aim = None;
                    return;
                }
            },
        };
        let ram = aim.kind == AimKind::Ram;
        let melee = ram || w.is_some_and(plan::is_melee);
        let st = w.map(|w| chummer_core::items::weapon::stats(ch, sheet, w));
        self.ram_moved = speed_of(cx.scene, &a) as f32;
        let shotgun = w.is_some_and(|w| tactics::is_shotgun(&w.get("category")));
        let p = ui.painter_at(cx.view);
        let c = cx.cam.to_screen(cx.view, a.at());
        // Range bands (or the reach), faint rings getting warmer.
        if let Some(st) = &st {
            if melee {
                let reach = 1.5 + st.reach.max(0) as f64;
                p.circle(c, cx.cam.len(reach), ws.accent.gamma_multiply(0.08), Stroke::new(1.0_f32, ws.accent.gamma_multiply(0.6)));
            } else {
                let ends = ranged::ends(&st.ranges);
                let colors = [ws.success, ws.accent, ws.warning, ws.error];
                let mut inner = 0.0_f32;
                for (k, e) in ends.iter().enumerate() {
                    if *e <= 0.0 {
                        continue;
                    }
                    let rr = cx.cam.len(*e);
                    if rr > 4000.0 {
                        break;
                    }
                    p.circle_stroke(c, (rr + inner) / 2.0, Stroke::new((rr - inner).max(1.0), colors[k].gamma_multiply(0.07)));
                    p.circle_stroke(c, rr, Stroke::new(1.0_f32, colors[k].gamma_multiply(0.5)));
                    p.text(c + Vec2::new(0.0, -rr - 2.0), egui::Align2::CENTER_BOTTOM, format!("{} {}", lang.tr(ranged::Band::ALL[k].label()), metres(*e)), egui::FontId::proportional(11.0), colors[k].gamma_multiply(0.85));
                    inner = rr;
                }
            }
        }
        // The bar of modes and options, at the bottom of the map.
        let title = match (&aim.kind, w) {
            (AimKind::Ram, _) => lang.tr("Ram"),
            (_, Some(w)) => w.get("name"),
            _ => String::new(),
        };
        let max_split = w.map_or(1, |w| tactics::max_attacks(skill_of(ch, sheet, w)));
        let unarmed = st.as_ref().is_some_and(|s| s.skill == "Unarmed Combat");
        let cancel = self.aim_bar(ui, cx, &mut aim, &title, (melee, unarmed, ram, shotgun), w, a.vehicle.is_none(), max_split);
        let suppress = aim.mode == Some(Mode::Suppressive) && !melee;
        let point = suppress || matches!(aim.kind, AimKind::Throw(_));
        // What is under the pointer.
        let hover = ui.ctx().pointer_hover_pos().filter(|p| cx.view.contains(*p));
        let over_ui = ui.ctx().is_pointer_over_area() && hover.is_some_and(|h| ui.ctx().layer_id_at(h).is_some_and(|l| l.order == egui::Order::Foreground));
        let hover = hover.filter(|_| !over_ui);
        if point {
            if let (Some(h), Some(w)) = (hover, w) {
                if self.point_target(ui, cx, &mut aim, &a, ch, sheet, w, cx.cam.to_world(cx.view, h), out) {
                    self.aim = None;
                    return;
                }
            }
        } else {
            let target = hover.and_then(|h| {
                let wpos = cx.cam.to_world(cx.view, h);
                cx.scene.objects.iter().rev().filter_map(|o| tok(cx.scene, o.id)).filter(|u| u.o.id != a.o.id && (Scene::player_sees(u.o) || matches!(cx.who, chummer_core::campaign::scene::Author::Gm))).find(|u| dist(u.at(), wpos) <= (u.o.w / 2.0).max(0.6))
            });
            // The targets picked so far.
            for (k, id) in aim.extra.iter().enumerate() {
                if let Some(t) = tok(cx.scene, *id) {
                    let tc = cx.cam.to_screen(cx.view, t.at());
                    p.circle_stroke(tc, cx.cam.len(t.o.w / 2.0) + 5.0, Stroke::new(2.0_f32, ws.accent));
                    p.line_segment([c, tc], Stroke::new(1.0_f32, ws.accent.gamma_multiply(0.5)));
                    p.text(tc + Vec2::new(cx.cam.len(t.o.w / 2.0) + 7.0, -cx.cam.len(t.o.h / 2.0)), egui::Align2::LEFT_BOTTOM, format!("{}", k + 1), egui::FontId::proportional(12.0), ws.accent);
                }
            }
            if let Some(t) = &target {
                if self.token_target(ui, cx, &mut aim, &a, ch, sheet, w, t, out) {
                    self.aim = None;
                    return;
                }
            }
        }
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) || ui.input(|i| i.pointer.secondary_clicked());
        if cancel || esc {
            self.aim = None;
            return;
        }
        self.aim = Some(aim);
        ui.ctx().request_repaint();
    }

    /// The bar under the map: the weapon, its modes, the choke, the
    /// called shot and the maneuver, the options. Returns "stop aiming".
    #[allow(clippy::too_many_arguments)]
    fn aim_bar(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, aim: &mut Aim, title: &str, (melee, unarmed, ram, shotgun): (bool, bool, bool, bool), w: Option<&Element>, person: bool, max_split: usize) -> bool {
        let ws = theme::ws(ui);
        let lang = cx.lang;
        let mut cancel = false;
        egui::Area::new(egui::Id::new("combat_aim_bar")).order(egui::Order::Foreground).fixed_pos(Pos2::new(cx.view.center().x, cx.view.bottom() - 64.0)).pivot(egui::Align2::CENTER_TOP).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.control)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let glyph = if ram { icons::CAR } else if melee { icons::SWORD } else { icons::CROSSHAIR };
                    ui.label(icons::icon(glyph, 15.0, ws.accent));
                    ui.label(RichText::new(title).font(widgets::bold(13.0)).color(ws.text));
                    if ram {
                        // Its speed: as moved this turn, or set by hand (SR5 p. 203 table).
                        let mut v = aim.speed.unwrap_or(self.ram_moved);
                        ui.label(RichText::new(lang.tr("Speed")).size(11.5).color(ws.muted));
                        if ui.add(egui::DragValue::new(&mut v).range(0.0..=2000.0).speed(1.0).suffix(" m/turn")).on_hover_text(lang.tr("Metres a combat turn: the ram's DV is Body ½, ×1, ×2, ×3, ×5 or ×10 by speed")).changed() {
                            aim.speed = Some(v);
                        }
                        ui.label(RichText::new(lang.tr("Click a token to drive into it")).size(12.0).color(ws.muted));
                    }
                    let Some(w) = w else {
                        if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Stop aiming (Esc)")).clicked() {
                            cancel = true;
                        }
                        return;
                    };
                    let throw = matches!(aim.kind, AimKind::Throw(_));
                    if !melee && !throw {
                        let modes = Mode::of_weapon(&w.get("mode"));
                        let cur = aim.mode.filter(|m| modes.contains(m)).unwrap_or(modes[0]);
                        let items: Vec<(&str, &str)> = modes.iter().map(|m| (m.key(), m.label())).collect();
                        let at = modes.iter().position(|m| *m == cur).unwrap_or(0);
                        if let Some(k) = widgets::segmented(ui, &items, at, 24.0) {
                            aim.mode = Some(modes[k]);
                        }
                        // Shift + the mouse wheel changes the mode.
                        let scroll = ui.input(|i| if i.modifiers.shift { i.raw_scroll_delta.y } else { 0.0 });
                        if scroll.abs() > 0.5 {
                            let k = (at as i32 + if scroll < 0.0 { 1 } else { -1 }).rem_euclid(modes.len() as i32) as usize;
                            aim.mode = Some(modes[k]);
                        }
                        if shotgun {
                            let items: Vec<(&str, &str)> = Choke::ALL.iter().map(|c| (c.label(), "")).collect();
                            ui.label(RichText::new(lang.tr("Choke")).size(11.5).color(ws.muted)).on_hover_text(lang.tr("Medium and wide hit several targets with one roll (SR5 p. 180); Shift-click them"));
                            if let Some(k) = widgets::segmented(ui, &items, aim.choke.key() as usize, 24.0) {
                                aim.choke = Choke::ALL[k];
                            }
                        }
                    }
                    if !throw {
                        ui.separator();
                        // The called shot: the core ones, the body's spots, a vehicle's parts.
                        let cur = tactics::called(aim.called).map_or(lang.tr("Called shot"), |c| format!("{} {}", lang.tr(c.label), c.modifier));
                        ui.add_enabled_ui(aim.choke == Choke::Narrow, |ui| {
                            let r = ui.menu_button(RichText::new(cur).size(12.0).color(if aim.called.is_empty() { ws.text } else { ws.accent }), |ui| {
                                ui.set_min_width(240.0);
                                if ui.selectable_label(aim.called.is_empty(), lang.tr("No called shot")).clicked() {
                                    aim.called = "";
                                    ui.close();
                                }
                                let mut section = |ui: &mut egui::Ui, title: &str, f: &dyn Fn(&tactics::Called) -> bool| {
                                    ui.label(widgets::overline(&lang.tr(title), &ws));
                                    for c in tactics::CALLED.iter().filter(|c| f(c)) {
                                        let text = format!("{}  {}{}", lang.tr(c.label), c.modifier, c.dv_limit.map(|l| format!(" \u{b7} DV \u{2264} {l}")).unwrap_or_default());
                                        if ui.selectable_label(aim.called == c.key, text).on_hover_text(format!("{} ({})", c.effects.iter().map(|e| lang.tr(e)).collect::<Vec<_>>().join(", "), c.cite)).clicked() {
                                            aim.called = c.key;
                                            ui.close();
                                        }
                                    }
                                };
                                section(ui, "Called shots", &|c| !matches!(c.does, tactics::Does::Location | tactics::Does::Component) && (melee || c.scope != tactics::Scope::Melee));
                                if person {
                                    ui.menu_button(lang.tr("A spot on the body"), |ui| section(ui, "Run & Gun p. 112", &|c| c.does == tactics::Does::Location));
                                }
                                ui.menu_button(lang.tr("A part of a vehicle"), |ui| section(ui, "Run & Gun p. 115", &|c| c.does == tactics::Does::Component));
                            });
                            r.response.on_hover_text(lang.tr("A called shot trades dice for an effect (SR5 p. 195; Run & Gun p. 111-115)"));
                        });
                        // The maneuvers this weapon can make.
                        let modes = Mode::of_weapon(&w.get("mode"));
                        let fits = |m: &tactics::Maneuver| match m.needs {
                            tactics::Needs::SemiAuto => !melee && modes.contains(&Mode::SemiAuto),
                            tactics::Needs::BurstFire => !melee && modes.contains(&Mode::BurstFire),
                            tactics::Needs::FullAuto => !melee && modes.contains(&Mode::FullAutoSimple),
                            tactics::Needs::Melee => melee,
                            tactics::Needs::Unarmed => melee && unarmed,
                        };
                        if tactics::MANEUVERS.iter().any(&fits) {
                            let cur = tactics::maneuver(aim.maneuver).map_or(lang.tr("Maneuver"), |m| lang.tr(m.label));
                            ui.menu_button(RichText::new(cur).size(12.0).color(if aim.maneuver.is_empty() { ws.text } else { ws.accent }), |ui| {
                                ui.set_min_width(220.0);
                                if ui.selectable_label(aim.maneuver.is_empty(), lang.tr("A plain attack")).clicked() {
                                    aim.maneuver = "";
                                    ui.close();
                                }
                                for m in tactics::MANEUVERS.iter().filter(|m| fits(m)) {
                                    if ui.selectable_label(aim.maneuver == m.key, lang.tr(m.label)).on_hover_text(format!("{} ({})", lang.tr(m.tip), m.cite)).clicked() {
                                        aim.maneuver = m.key;
                                        ui.close();
                                    }
                                }
                            });
                        }
                    }
                    ui.separator();
                    let toggle = |ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str| {
                        if widgets::toggle_pill(ui, *on, label).on_hover_text(tip).clicked() {
                            *on = !*on;
                        }
                    };
                    if melee {
                        toggle(ui, &mut aim.melee.charging, &lang.tr("Charge"), &lang.tr("Charging: +2 dice (you ran into it)"));
                        toggle(ui, &mut aim.melee.superior_position, &lang.tr("Superior position"), &lang.tr("+2 dice: behind, above, on stable footing"));
                        toggle(ui, &mut aim.melee.friends_in_melee, &lang.tr("Friends in melee"), &lang.tr("+1 die: allies fight it too"));
                    } else {
                        if widgets::toggle_pill(ui, aim.opts.blind, &lang.tr("Blind")).on_hover_text(lang.tr("Firing blind: −6 in place of the conditions")).clicked() {
                            aim.opts.blind = !aim.opts.blind;
                            aim.auto_blind = false;
                        }
                        toggle(ui, &mut aim.opts.from_moving_vehicle, &lang.tr("Moving vehicle"), &lang.tr("Firing from a moving vehicle: −2"));
                        // What is in the way, when the map has it wrong.
                        let cur = if aim.clear { lang.tr("Nothing in the way") } else { aim.material.map_or(lang.tr("Walls as drawn"), |m| lang.tr(m.short())) };
                        ui.menu_button(RichText::new(cur).size(12.0).color(if aim.clear || aim.material.is_some() { ws.accent } else { ws.text }), |ui| {
                            if ui.selectable_label(!aim.clear && aim.material.is_none(), lang.tr("Walls as drawn")).clicked() {
                                aim.clear = false;
                                aim.material = None;
                                ui.close();
                            }
                            if ui.selectable_label(aim.clear, lang.tr("Nothing in the way")).clicked() {
                                aim.clear = true;
                                aim.material = None;
                                ui.close();
                            }
                            for m in Material::ALL {
                                let (st, ar) = m.rating();
                                if ui.selectable_label(aim.material == Some(m), format!("{}  {st}/{ar}", lang.tr(m.label()))).clicked() {
                                    aim.clear = false;
                                    aim.material = Some(m);
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(lang.tr("What a shot through the wall between meets (SR5 p. 197)"));
                    }
                    toggle(ui, &mut aim.opts.off_hand, &lang.tr("Off hand"), &lang.tr("−2 dice"));
                    if !throw && aim.mode != Some(Mode::Suppressive) && !aim.extra.is_empty() {
                        let most = if aim.choke != Choke::Narrow { 6 } else { max_split };
                        let tip = if aim.choke != Choke::Narrow { lang.tr("Shift-click more targets: one roll hits each (the spread)") } else { lang.tr_fmt("Shift-click more targets: the pool is split between them, up to {0} (half the skill, SR5 p. 196)", &[&most]) };
                        ui.label(RichText::new(lang.tr_fmt("Targets {0}", &[&aim.extra.len()])).size(11.5).color(ws.accent)).on_hover_text(tip);
                    }
                    if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Stop aiming (Esc)")).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        cancel
    }

    /// A token under the pointer: the line of fire, the odds; a click
    /// attacks (Shift: picks it). Returns "done aiming".
    #[allow(clippy::too_many_arguments)]
    fn token_target(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, aim: &mut Aim, a: &Tok<'_>, ch: &Character, sheet: &Sheet, w: Option<&Element>, t: &Tok<'_>, out: &mut Out) -> bool {
        let ws = theme::ws(ui);
        let lang = cx.lang;
        let p = ui.painter_at(cx.view);
        let c = cx.cam.to_screen(cx.view, a.at());
        let tc = cx.cam.to_screen(cx.view, t.at());
        let ram = aim.kind == AimKind::Ram;
        let melee = ram || w.is_some_and(plan::is_melee);
        let hit = crate::canvas::tactical::barrier_hit(cx.scene, a.at(), t.at()).filter(|_| !aim.clear);
        let material = hit.map(|(_, m)| aim.material.unwrap_or(m));
        // A target out of sight: blind fire, unless set by hand.
        let unseen = material.is_some_and(|m| !m.transparent());
        if !melee {
            if unseen && !aim.opts.blind {
                aim.opts.blind = true;
                aim.auto_blind = true;
            } else if !unseen && aim.auto_blind {
                aim.opts.blind = false;
                aim.auto_blind = false;
            }
        }
        let plan = match (w, ram) {
            (_, true) => match a.vehicle {
                Some(v) => plan::ram(ch, sheet, v, aim.speed.map_or(speed_of(cx.scene, a), f64::from), a.running(cx.scene.turn), &cx.scene.mods),
                None => plan::AttackPlan { problems: vec![lang.tr("Only a vehicle can ram")], ..Default::default() },
            },
            (Some(w), false) => {
                let mut ac = attack_ctx(cx.scene, a, t, aim.mode, aim.opts, aim.melee);
                ac.opts.in_melee = !melee && in_melee(cx.scene, a);
                picks(&mut ac, aim.called, aim.maneuver, aim.choke.key());
                plan_attack(ch, sheet, a.vehicle, w, &ac)
            }
            _ => return false,
        };
        let mut problems = plan.problems.clone();
        if melee && hit.is_some() && !ram {
            problems.push(lang.tr("A wall is in the way"));
        }
        // The other targets: within the spread, or as many as the skill splits to.
        let spread = plan.band.filter(|_| aim.choke != Choke::Narrow).map(|b| aim.choke.spread(b));
        let shift = ui.input(|i| i.modifiers.shift);
        let ok = problems.is_empty();
        // An attack reads as one: red, with its head at the target; one
        // that cannot be made, muted and dashed (the tag says why).
        let line = if ok { ws.physical } else { ws.muted };
        let tr = cx.cam.len(t.o.w / 2.0) + 5.0;
        let dir = (tc - c).normalized();
        let tip = tc - dir * tr;
        match hit {
            Some((b, _)) if !melee => {
                let bs = cx.cam.to_screen(cx.view, b);
                p.line_segment([c, bs], Stroke::new(2.5_f32, line));
                p.add(egui::Shape::dashed_line(&[bs, tip], Stroke::new(1.5_f32, ws.warning), 6.0, 5.0));
                p.circle_filled(bs, 4.0, ws.warning);
            }
            _ if ok => {
                p.line_segment([c, tip], Stroke::new(2.5_f32, line));
                super::follow::arrow_head(&p, tip, dir, 11.0, line);
            }
            _ => {
                p.add(egui::Shape::dashed_line(&[c, tip], Stroke::new(1.5_f32, line), 6.0, 5.0));
            }
        }
        p.circle_stroke(tc, tr, Stroke::new(2.0_f32, line));
        if let Some(sp) = spread {
            let first = aim.extra.first().and_then(|id| tok(cx.scene, *id)).map_or(t.at(), |f| f.at());
            p.circle(cx.cam.to_screen(cx.view, first), cx.cam.len(sp.metres), ws.accent.gamma_multiply(0.06), Stroke::new(1.0_f32, ws.accent.gamma_multiply(0.5)));
        }
        // The tag: what decides, then the odds.
        let mut lines: Vec<(String, Color32)> = Vec::new();
        let d = dist(a.at(), t.at());
        match plan.band {
            Some(b) => lines.push((format!("{} \u{b7} {}", lang.tr(b.label()), metres(d)), ws.muted)),
            None => lines.push((metres(d), ws.muted)),
        }
        if let (Some(m), false) = (material, melee) {
            let (s, ar) = m.rating();
            let through = tactics::through_barrier(m, plan.dv.total(), plan.ap.total(), plan.rounds);
            let what = if through > 0 { lang.tr_fmt("{0} gets through", &[&format!("{through}")]) } else { lang.tr("stops it") };
            lines.push((lang.tr_fmt("Through {0} ({1}/{2}): {3}", &[&lang.tr(m.short()), &s, &ar, &what]), ws.warning));
        }
        for pr in &problems {
            lines.push((pr.clone(), ws.error));
        }
        if ok {
            let n = if spread.is_some() { 1 } else { (aim.extra.len() + usize::from(!aim.extra.contains(&t.o.id))).max(1) };
            let dice = if n > 1 { tactics::share(plan.pool.dice() as i32, n as u32, 0) as u32 } else { plan.pool.dice() };
            let lim = plan.limit.total();
            let each = if n > 1 { lang.tr_fmt(" each of {0}", &[&n]) } else { String::new() };
            lines.push((lang.tr_fmt(if dice == 1 { "{0} die [{1}] \u{b7} \u{2248}{2} hits" } else { "{0} dice [{1}] \u{b7} \u{2248}{2} hits" }, &[&dice, &lim, &format!("{:.1}", (dice as f32 / 3.0).min(lim as f32))]) + &each, ws.text));
            // The defense, when this side can see the target's sheet.
            if let Some((_, tsheet)) = t.member.and_then(|m| cx.sheets.sheet(m)) {
                let dc = super::card::defense_ctx(cx.scene, a, t, plan.melee, plan.reach);
                let df = match t.vehicle {
                    Some(v) => plan::vehicle_defense(tsheet, v, &dc, &plan.defense_mods),
                    None => plan::defense(tsheet, &dc, plan::Choice::Normal, &plan.defense_mods).0,
                };
                lines.push((if unseen { lang.tr("It cannot see the shot coming: cover only") } else { lang.tr_fmt("vs {0} defense dice", &[&df.dice()]) }, ws.muted));
            }
            let harmless = tactics::maneuver(aim.maneuver).is_some_and(|m| m.harmless) || tactics::called(aim.called).is_some_and(|c| matches!(c.does, tactics::Does::DirtyTrick(_) | tactics::Does::BlastOutOfHands | tactics::Does::KnockDown));
            if harmless {
                lines.push((lang.tr("No damage: its effect"), ws.muted));
            } else {
                lines.push((format!("{}{} AP {}", plan.dv.total(), if plan.physical { "P" } else { "S" }, plan.ap.total()), ws.muted));
            }
            if aim.extra.is_empty() && !ram {
                lines.push((lang.tr("Shift-click: another target"), ws.muted.gamma_multiply(0.7)));
            }
        }
        tag(&p, cx, tc, t, &lines, &ws);
        ui.ctx().set_cursor_icon(if ok { egui::CursorIcon::Crosshair } else { egui::CursorIcon::NotAllowed });
        let click = ui.input(|i| i.pointer.primary_clicked());
        if !click || !ok {
            return false;
        }
        // Shift: pick it (or drop it) and go on aiming.
        let most = match spread {
            Some(sp) => sp.targets,
            None => w.map_or(1, |w| tactics::max_attacks(skill_of(ch, sheet, w))),
        };
        if shift && !ram {
            if let Some(k) = aim.extra.iter().position(|x| *x == t.o.id) {
                aim.extra.remove(k);
            } else if aim.extra.len() >= most {
                self.say(out, lang.tr_fmt("At most {0} targets", &[&most]), true);
            } else if let Some(sp) = spread.filter(|sp| aim.extra.first().and_then(|f| tok(cx.scene, *f)).is_some_and(|f| dist(f.at(), t.at()) > sp.metres)) {
                self.say(out, lang.tr_fmt("Not within the spread ({0})", &[&metres(sp.metres)]), true);
            } else {
                aim.extra.push(t.o.id);
            }
            return false;
        }
        let mut targets: Vec<ObjectId> = aim.extra.clone();
        if !targets.contains(&t.o.id) {
            if let Some(sp) = spread.filter(|sp| aim.extra.first().and_then(|f| tok(cx.scene, *f)).is_some_and(|f| dist(f.at(), t.at()) > sp.metres)) {
                self.say(out, lang.tr_fmt("Not within the spread ({0})", &[&metres(sp.metres)]), true);
                return false;
            }
            targets.push(t.o.id);
        }
        targets.truncate(most.max(1));
        let Some(w) = w.filter(|_| !ram) else {
            // The ram.
            let mut e = self.begin(cx, a, t, None, &plan, aim);
            e.attack.kind = AttackKind::Ram;
            e.attack.speed = aim.speed.unwrap_or(speed_of(cx.scene, a) as f32);
            out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
            return true;
        };
        let mut taken: Vec<u64> = Vec::new();
        let n = targets.len() as u32;
        let mut lead = 0;
        for (k, id) in targets.iter().enumerate() {
            let Some(u) = tok(cx.scene, *id) else { continue };
            let mut ac = attack_ctx(cx.scene, a, &u, aim.mode, aim.opts, aim.melee);
            picks(&mut ac, aim.called, aim.maneuver, aim.choke.key());
            let up = plan_attack(ch, sheet, a.vehicle, w, &ac);
            let mut e = self.begin(cx, a, &u, Some(w), &up, aim);
            while taken.contains(&e.id) {
                e.id = self.rng.next_u64() >> 11;
            }
            taken.push(e.id);
            // The wall between this one and the shooter.
            let bh = crate::canvas::tactical::barrier_hit(cx.scene, a.at(), u.at()).filter(|_| !aim.clear);
            e.attack.barrier = bh.map(|(_, m)| if u.o.id == t.o.id { aim.material.unwrap_or(m) } else { m });
            e.attack.hidden = e.attack.barrier.is_some_and(|m| !m.transparent());
            if n > 1 {
                if spread.is_some() {
                    // One roll for the spread: the first leads.
                    if k == 0 {
                        lead = e.id;
                    } else {
                        e.attack.group = lead;
                    }
                } else {
                    e.attack.split = n;
                    e.attack.split_at = k as u32;
                    e.attack.recoil_before = Some(a.state.recoil);
                }
            }
            out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
        }
        // The rest of a group of drones, each with its own weapon.
        for (id, wg) in &aim.also {
            let Some(b) = tok(cx.scene, *id) else { continue };
            let Some(bw) = weapons_of(ch, b.vehicle).into_iter().find(|w| w.get("guid") == *wg) else { continue };
            let bc = attack_ctx(cx.scene, &b, t, aim.mode, aim.opts, aim.melee);
            let bp = plan_attack(ch, sheet, b.vehicle, bw, &bc);
            if bp.problems.is_empty() {
                let mut be = self.begin(cx, &b, t, Some(bw), &bp, aim);
                while taken.contains(&be.id) {
                    be.id = self.rng.next_u64() >> 11;
                }
                taken.push(be.id);
                out.cmds.push(SceneCmd::PutExchange(Box::new(be)));
            }
        }
        true
    }

    /// A spot under the pointer, for a grenade's blast or a suppression
    /// zone: what it covers, the odds; a click throws or fires. Returns
    /// "done aiming".
    #[allow(clippy::too_many_arguments)]
    fn point_target(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, aim: &mut Aim, a: &Tok<'_>, ch: &Character, sheet: &Sheet, w: &Element, at: [f64; 2], out: &mut Out) -> bool {
        let ws = theme::ws(ui);
        let lang = cx.lang;
        let p = ui.painter_at(cx.view);
        let st = chummer_core::items::weapon::stats(ch, sheet, w);
        let ends = ranged::ends(&st.ranges);
        let reach = ends[3];
        // Not past the weapon's longest range.
        let d = dist(a.at(), at);
        let at = if d > reach && reach > 0.0 { [a.at()[0] + (at[0] - a.at()[0]) * reach / d, a.at()[1] + (at[1] - a.at()[1]) * reach / d] } else { at };
        let d = dist(a.at(), at);
        let mut ac = attack_ctx(cx.scene, a, a, aim.mode, aim.opts, aim.melee);
        ac.distance = d;
        ac.state.prone = a.state.prone;
        let plan = plan_attack(ch, sheet, a.vehicle, w, &ac);
        let c = cx.cam.to_screen(cx.view, a.at());
        let sc = cx.cam.to_screen(cx.view, at);
        let ok = plan.problems.is_empty();
        let mut lines: Vec<(String, Color32)> = Vec::new();
        let inside: Vec<Tok<'_>>;
        match &aim.kind {
            AimKind::Throw(b) => {
                let r = b.reach();
                p.circle(sc, cx.cam.len(r), ws.error.gamma_multiply(0.10), Stroke::new(1.5_f32, ws.error.gamma_multiply(0.8)));
                let launch = tactics::Launch::of(&w.get("name"), &w.get("category"));
                let most = launch.dice() as f64 * 6.0;
                p.add(egui::Shape::dashed_line(&circle_points(sc, cx.cam.len(r + most)), Stroke::new(1.0_f32, ws.warning.gamma_multiply(0.6)), 5.0, 5.0));
                p.add(egui::Shape::dashed_line(&[c, sc], Stroke::new(1.5_f32, ws.accent), 6.0, 4.0));
                inside = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|u| dist(u.at(), at) <= r && b.dv_at(dist(u.at(), at)) > 0).collect();
                lines.push((format!("{} \u{b7} {}", b.name, metres(d)), ws.muted));
                lines.push((lang.tr_fmt("{0} hits: on the spot; else up to {1}D6 m off", &[&tactics::ON_THE_SPOT, &launch.dice()]), ws.muted));
                lines.push((format!("{}{} \u{b7} {}", b.dv, b.kind, if b.radius.is_some() { format!("{r:.0} m") } else { format!("\u{2212}{}/m", b.per_m) }), ws.error));
            }
            _ => {
                // The zone: a triangle out to the spot, 10 m wide at its end.
                let from = a.at();
                let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
                let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                let (nx, ny) = (-dy / len * tactics::SUPPRESSION_WIDTH / 2.0, dx / len * tactics::SUPPRESSION_WIDTH / 2.0);
                let pts = [from, [at[0] + nx, at[1] + ny], [at[0] - nx, at[1] - ny]].map(|q| cx.cam.to_screen(cx.view, q));
                p.add(egui::Shape::convex_polygon(pts.to_vec(), ws.warning.gamma_multiply(0.12), Stroke::new(1.5_f32, ws.warning.gamma_multiply(0.8))));
                inside = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|u| u.o.id != a.o.id && tactics::in_zone(from, at, tactics::SUPPRESSION_WIDTH, u.at())).collect();
                lines.push((lang.tr_fmt("Suppressive fire \u{b7} {0}", &[&metres(d)]), ws.muted));
                lines.push((lang.tr("Everyone in it: −hits to all actions; Reaction + Edge or be hit"), ws.muted));
            }
        }
        for u in &inside {
            let uc = cx.cam.to_screen(cx.view, u.at());
            p.circle_stroke(uc, cx.cam.len(u.o.w / 2.0) + 4.0, Stroke::new(1.5_f32, ws.warning));
        }
        lines.push((lang.tr_fmt("{0} in it", &[&inside.len()]), ws.text));
        for pr in &plan.problems {
            lines.push((pr.clone(), ws.error));
        }
        if ok {
            let dice = plan.pool.dice();
            let lim = plan.limit.total();
            lines.push((lang.tr_fmt(if dice == 1 { "{0} die [{1}] \u{b7} \u{2248}{2} hits" } else { "{0} dice [{1}] \u{b7} \u{2248}{2} hits" }, &[&dice, &lim, &format!("{:.1}", (dice as f32 / 3.0).min(lim as f32))]), ws.text));
        }
        let mut y = sc.y - 12.0 - lines.len() as f32 * 15.0;
        let x = sc.x + 14.0;
        let fonts: Vec<_> = lines.iter().map(|(s, col)| p.layout_no_wrap(s.clone(), egui::FontId::proportional(12.0), *col)).collect();
        let wmax = fonts.iter().map(|g| g.size().x).fold(0.0, f32::max);
        p.rect(Rect::from_min_size(Pos2::new(x - 6.0, y - 4.0), Vec2::new(wmax + 12.0, lines.len() as f32 * 15.0 + 8.0)), egui::CornerRadius::same(5), ws.raised.gamma_multiply(0.94), Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        for g in fonts {
            p.galley(Pos2::new(x, y), g, ws.text);
            y += 15.0;
        }
        ui.ctx().set_cursor_icon(if ok { egui::CursorIcon::Crosshair } else { egui::CursorIcon::NotAllowed });
        if !(ui.input(|i| i.pointer.primary_clicked()) && ok) {
            return false;
        }
        let mut e = self.begin(cx, a, a, Some(w), &plan, aim);
        e.attack.at = Some(at);
        e.attack.origin = Some(a.at());
        e.attack.distance = d as f32;
        match &aim.kind {
            AimKind::Throw(b) => {
                e.attack.kind = AttackKind::Throw;
                e.attack.blast = Some(b.clone());
            }
            _ => e.attack.kind = AttackKind::Suppress,
        }
        out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
        true
    }

    /// A new exchange: `a` attacks `t` with `w` as `plan` has it.
    pub(super) fn begin(&mut self, cx: &Ctx<'_>, a: &Tok<'_>, t: &Tok<'_>, w: Option<&Element>, plan: &plan::AttackPlan, aim: &Aim) -> Exchange {
        let id = self.fresh_id(cx.scene);
        let mut opts = aim.opts.keys();
        for (on, k) in [(aim.melee.charging, "charge"), (aim.melee.superior_position, "superior"), (aim.melee.friends_in_melee, "friends")] {
            if on {
                opts.push(k.to_owned());
            }
        }
        let attacker_init = tactics::maneuver(aim.maneuver).map_or(0, |m| m.initiative);
        Exchange {
            id,
            round: cx.scene.tracker.round,
            pass: cx.scene.tracker.pass,
            attacker: party(a),
            target: party(t),
            attack: Attack {
                kind: if plan.melee { AttackKind::Melee } else { AttackKind::Ranged },
                weapon: w.map(|w| w.get("guid")).unwrap_or_default(),
                weapon_name: w.map_or_else(|| plan.weapon_name.clone(), |w| w.get("name")),
                mode: plan.mode.map(|m| m.key().to_owned()).unwrap_or_default(),
                rounds: plan.rounds,
                distance: dist(a.at(), t.at()) as f32,
                options: opts,
                reach: plan.reach,
                called: aim.called.to_owned(),
                maneuver: aim.maneuver.to_owned(),
                choke: aim.choke.key(),
                ..Default::default()
            },
            attacker_init,
            stage: Stage::Attack,
            at: chummer_core::campaign::now_ms(),
            ..Default::default()
        }
    }

    /// An exchange id no exchange on the map has.
    pub(super) fn fresh_id(&mut self, scene: &Scene) -> u64 {
        loop {
            let id = self.rng.next_u64() >> 11;
            if id != 0 && !scene.combat.iter().any(|e| e.id == id) {
                return id;
            }
        }
    }

    pub(super) fn say(&mut self, out: &mut Out, text: String, error: bool) {
        out.status = Some((text, error));
    }
}

/// The tag beside a target: lines of text on a raised plate.
fn tag(p: &egui::Painter, cx: &Ctx<'_>, tc: Pos2, t: &Tok<'_>, lines: &[(String, Color32)], ws: &theme::WsPalette) {
    let mut y = tc.y - cx.cam.len(t.o.h / 2.0) - 12.0 - lines.len() as f32 * 15.0;
    let x = tc.x + cx.cam.len(t.o.w / 2.0) + 10.0;
    let fonts: Vec<_> = lines.iter().map(|(s, col)| p.layout_no_wrap(s.clone(), egui::FontId::proportional(12.0), *col)).collect();
    let wmax = fonts.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let bg = Rect::from_min_size(Pos2::new(x - 6.0, y - 4.0), Vec2::new(wmax + 12.0, lines.len() as f32 * 15.0 + 8.0));
    p.rect(bg, egui::CornerRadius::same(5), ws.raised.gamma_multiply(0.94), Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
    for g in fonts {
        p.galley(Pos2::new(x, y), g, ws.text);
        y += 15.0;
    }
}

/// Points round a circle (for a dashed ring).
pub(super) fn circle_points(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..=64).map(|k| c + Vec2::angled(k as f32 / 64.0 * std::f32::consts::TAU) * r).collect()
}

/// The blast weapon `w` makes, if any: from its own damage ("18P(f)
/// (-1/m)": a grenade), else from what is loaded in it (a launcher's
/// damage reads "Grenade" or "Missile": the round's weapon has the blast).
pub(crate) fn blast_of(ch: &Character, w: &Element, damage: &str) -> Option<Blast> {
    if let Some(b) = Blast::parse(&w.get("name"), damage) {
        return Some(b);
    }
    let g = chummer_core::play::ammo::loaded(ch, w)?;
    // The weapon the round's `<addweapon>` made: named after it, or with
    // the round as its parent.
    let gg = g.get("guid");
    let name = g.get("name");
    let mut all = Vec::new();
    ch.doc.descendants("weapon", &mut all);
    let round = all.iter().find(|x| x.get_eq_ignore_case("parentid", &gg)).or_else(|| all.iter().find(|x| x.get("name") == name))?;
    Blast::parse(&name, &round.get("damage"))
}
