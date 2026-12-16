//! Combat on the battle map: the action wheel around the selected token,
//! targeting (range bands, the line of fire, the odds), and the combat
//! tray with each attack's rolls ([`card`]).
//!
//! The rules are `chummer_core::combat`; this draws them and turns
//! clicks into scene commands (the exchange, token state) and effects
//! the caller applies to characters (ammunition, damage, Edge).

mod aim;
mod card;
mod console;
mod follow;

use aim::{Aim, AimKind};

use std::collections::HashMap;

use chummer_core::calc::Sheet;
use chummer_core::campaign::scene::{Author, Kind, Object, ObjectId, Scene, SceneCmd, Side};
use chummer_core::character::Character;
use chummer_core::combat::exchange::{AttackKind, Stage};
use chummer_core::combat::plan::{self, AttackCtx, MeleeOpts};
use chummer_core::combat::ranged::{Mode, Options};
use chummer_core::combat::{Cover, TokenState};
use chummer_core::dice::{RollRecord, Rng};
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::canvas::camera::{Camera, World};
use crate::theme;
use crate::workspace::icons;

/// Where the caller finds characters' sheets: by campaign member (the
/// token's `member`).
pub trait Sheets {
    fn sheet(&self, member: &str) -> Option<(&Character, &Sheet)>;
}

/// What the caller does to characters after a click.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Use the rounds of an attack (`Command::Fire`).
    Fire { member: String, weapon: String, mode: Mode },
    /// Damage after soaking: on the character, or its vehicle.
    Damage { member: String, vehicle: Option<String>, boxes: i32, physical: bool },
    /// One Edge point spent (Push the Limit).
    SpendEdge { member: String },
    /// Reload a weapon with what the character carries.
    Reload { member: String, weapon: String },
    /// A roll for the table's roll log: who, the roll.
    Roll { who: String, member: Option<String>, rec: RollRecord },
    /// One of a thrown weapon used up (a grenade).
    UseUp { member: String, weapon: String },
    /// A vehicle's rigging field (its control mode, slaved).
    SetVehicleField { member: String, vehicle: String, field: &'static str, value: String },
}

impl Effect {
    /// The member whose character it changes (none for a roll).
    pub fn member(&self) -> Option<&str> {
        match self {
            Effect::Fire { member, .. } | Effect::Damage { member, .. } | Effect::SpendEdge { member } | Effect::Reload { member, .. } | Effect::UseUp { member, .. } | Effect::SetVehicleField { member, .. } => Some(member),
            Effect::Roll { .. } => None,
        }
    }
}

/// What the combat UI did this frame.
#[derive(Default)]
pub struct Out {
    pub cmds: Vec<SceneCmd>,
    /// Select this token (the console's "On the map").
    pub focus: Option<ObjectId>,
    pub effects: Vec<Effect>,
    pub status: Option<(String, bool)>,
}

/// What drawing needs from the caller.
pub struct Ctx<'a> {
    pub scene: &'a Scene,
    pub who: Author,
    pub sheets: &'a dyn Sheets,
    pub cam: Camera,
    /// Where the canvas is on screen.
    pub view: Rect,
    /// The canvas's selection.
    pub selection: &'a [ObjectId],
    pub lang: &'a Language,
}

/// What the wheel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wheel {
    Actions,
    Weapons,
}

/// A number floating up from a token (damage, "Miss").
struct Float {
    token: ObjectId,
    text: String,
    color: Color32,
    at: f64,
}

/// The combat UI's state on one battle map.
pub struct CombatUi {
    aim: Option<Aim>,
    wheel: Wheel,
    wheel_for: Option<ObjectId>,
    /// Exchanges seen: to float their results once.
    seen: HashMap<u64, Stage>,
    floats: Vec<Float>,
    rng: Rng,
    /// Card state: edits and choices before a roll ([`card`]).
    cards: card::Cards,
    console: console::Console,
    /// A token to select (from the console).
    focus: Option<ObjectId>,
    /// The GM's new standing modifier being typed: label, value, what
    /// it applies to.
    pub form: (String, i32, chummer_core::combat::Applies),
    /// What the follow-ups watch ([`follow`]).
    watch: follow::Watch,
    /// The metres the token ramming moved this turn (the aim bar's default).
    ram_moved: f32,
}

impl Default for CombatUi {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        CombatUi { aim: None, wheel: Wheel::Actions, wheel_for: None, seen: HashMap::new(), floats: Vec::new(), rng: Rng::seeded(seed), cards: Default::default(), console: Default::default(), focus: None, form: Default::default(), watch: Default::default(), ram_moved: 0.0 }
    }
}

/// A token's parts that combat needs.
pub(crate) struct Tok<'a> {
    pub o: &'a Object,
    pub label: &'a str,
    pub member: Option<&'a str>,
    pub vehicle: Option<&'a str>,
    pub state: &'a TokenState,
    pub side: Side,
    pub walk: f32,
    pub moved: f32,
    pub moved_turn: u32,
}

pub(crate) fn tok(scene: &Scene, id: ObjectId) -> Option<Tok<'_>> {
    let o = scene.get(id)?;
    match &o.kind {
        Kind::Token { label, member, vehicle, state, side, walk, moved, moved_turn, .. } => Some(Tok { o, label, member: member.as_deref(), vehicle: vehicle.as_deref(), state, side: *side, walk: *walk, moved: *moved, moved_turn: *moved_turn }),
        _ => None,
    }
}

impl Tok<'_> {
    pub fn at(&self) -> World {
        [self.o.x, self.o.y]
    }

    /// It ran this combat turn (moved past its walk).
    pub fn running(&self, turn: u32) -> bool {
        turn > 0 && self.moved_turn == turn && self.walk > 0.0 && self.moved > self.walk + 0.01
    }

    pub fn name(&self) -> String {
        if self.label.is_empty() { "Token".into() } else { self.label.to_owned() }
    }
}

/// Metres between two points.
pub(crate) fn dist(a: World, b: World) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// May `who` act for token `o`?
pub(crate) fn controls(who: Author, o: &Object) -> bool {
    match who {
        Author::Gm => true,
        Author::Player(me) => me.owns(o),
    }
}

/// A token of another side within 2 m: in melee with it.
fn in_melee(scene: &Scene, t: &Tok<'_>) -> bool {
    scene.objects.iter().filter_map(|o| tok(scene, o.id)).any(|u| u.o.id != t.o.id && u.side != t.side && dist(u.at(), t.at()) <= 2.0)
}

/// The token with its state changed by `f`, as a command.
pub(crate) fn set_state(scene: &Scene, id: ObjectId, f: impl FnOnce(&mut TokenState)) -> Option<SceneCmd> {
    let mut o = scene.get(id)?.clone();
    if let Kind::Token { state, .. } = &mut o.kind {
        let before = state.clone();
        f(state);
        if *state == before {
            return None;
        }
    }
    Some(SceneCmd::Replace { object: o })
}

/// The weapons a token's character has, in the sheet's order (the
/// vehicle's when it is a vehicle).
pub(crate) fn weapons_of<'a>(ch: &'a Character, vehicle: Option<&str>) -> Vec<&'a Element> {
    match vehicle {
        Some(v) => chummer_core::play::find(&ch.doc, v).map(chummer_core::play::rigging::weapons_of).unwrap_or_default(),
        None => ch.items("weapons", "weapon").into_iter().filter(|w| w.get_bool("equipped").unwrap_or(true) || w.get("name") == "Unarmed Attack").collect(),
    }
}

/// An attack by a character, or by its vehicle `vehicle`.
pub(crate) fn plan_attack(ch: &Character, sheet: &Sheet, vehicle: Option<&str>, w: &Element, ctx: &AttackCtx) -> plan::AttackPlan {
    match vehicle {
        Some(v) => plan::vehicle_attack(ch, sheet, v, w, ctx),
        None => plan::attack(ch, sheet, w, ctx),
    }
}

/// The attack context for `a` firing at `t` on `scene`.
pub(crate) fn attack_ctx(scene: &Scene, a: &Tok<'_>, t: &Tok<'_>, mode: Option<Mode>, opts: Options, melee: MeleeOpts) -> AttackCtx {
    let mut melee = melee;
    melee.target_prone |= t.state.prone;
    let mut opts = opts;
    opts.from_moving_vehicle |= a.state.aboard.and_then(|v| tok(scene, v)).is_some_and(|v| v.moved_turn == scene.turn && v.moved > 0.0 && scene.turn > 0);
    AttackCtx {
        mode,
        distance: dist(a.at(), t.at()),
        conditions: scene.conditions,
        state: a.state.clone(),
        running: a.running(scene.turn),
        sprinting: a.state.sprint_turn == scene.turn && scene.turn > 0,
        opts,
        melee,
        turn: scene.turn,
        mods: {
            let mut m = scene.mods.clone();
            // Pinned down by suppressive fire (SR5 p. 179): −hits to all actions.
            if let Some(h) = follow::suppressed(scene, a) {
                m.push(chummer_core::combat::SceneMod { label: "Suppressed".into(), value: -h, applies: chummer_core::combat::Applies::Attacks, on: true });
            }
            m
        },
        called: None,
        maneuver: None,
        choke: Default::default(),
        target_vehicle: t.vehicle.is_some(),
    }
}

impl CombatUi {
    /// Whether a weapon is being aimed (the canvas leaves clicks to us).
    pub fn aiming(&self) -> bool {
        self.aim.is_some()
    }

    /// Drawn over the canvas: the wheel around the selected token,
    /// targeting, and the numbers floating from tokens.
    pub fn overlay(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>) -> Out {
        let mut out = Out::default();
        let now = ui.input(|i| i.time);
        self.note_results(cx, now);
        self.draw_follow(ui, cx);
        self.draw_floats(ui, cx, now);
        self.pending_rings(ui, cx, now);
        self.follow_ups(cx, &mut out);
        self.interceptions(ui, cx, &mut out);
        if let Some(aim) = self.aim.clone() {
            self.targeting(ui, cx, aim, &mut out);
        } else {
            self.wheel(ui, cx, &mut out);
        }
        self.console(ui.ctx(), cx, &mut out);
        out.focus = self.focus.take();
        self.follow(cx, &mut out);
        out
    }

    /// The combat tray: the cards of the attacks in progress.
    pub fn tray(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>) -> Out {
        let mut out = Out::default();
        card::tray(self, ui, cx, &mut out);
        out
    }

    /// A pulsing ring on each token whose roll an exchange waits for.
    fn pending_rings(&self, ui: &egui::Ui, cx: &Ctx<'_>, now: f64) {
        let ws = theme::ws(ui);
        let p = ui.painter_at(cx.view);
        let mut any = false;
        for e in cx.scene.combat.iter().filter(|e| e.stage.open()) {
            let who = if e.stage == Stage::Attack { e.attacker.token } else { e.target.token };
            let Some(t) = tok(cx.scene, who) else { continue };
            let c = cx.cam.to_screen(cx.view, t.at());
            let pulse = ((now * 3.0).sin() * 0.5 + 0.5) as f32;
            let r = cx.cam.len(t.o.w / 2.0) + 6.0 + pulse * 5.0;
            let mine = controls(cx.who, t.o);
            p.circle_stroke(c, r, Stroke::new(2.0_f32, (if mine { ws.warning } else { ws.muted }).gamma_multiply(0.5 + 0.5 * pulse)));
            any = true;
        }
        if any {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// The exchanges waiting for a roll by this side (for a notice when
    /// the map is not shown): (exchange, what to say).
    pub fn waiting_for(scene: &Scene, who: Author) -> Vec<(u64, String)> {
        scene
            .combat
            .iter()
            .filter(|e| e.stage.open() && e.stage != Stage::Attack)
            .filter(|e| scene.get(e.target.token).is_some_and(|o| matches!(who, Author::Player(me) if me.owns(o))))
            .map(|e| (e.id, format!("{} attacks {}: roll on the battle map \u{201c}{}\u{201d}", e.attacker.name, e.target.name, scene.name)))
            .collect()
    }

    /// Passengers this side controls go where their vehicle went.
    fn follow(&self, cx: &Ctx<'_>, out: &mut Out) {
        for t in cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)) {
            let Some(v) = t.state.aboard.and_then(|v| tok(cx.scene, v)) else { continue };
            if !controls(cx.who, t.o) {
                continue;
            }
            let (dx, dy) = (v.o.x - t.o.x, v.o.y - t.o.y);
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                out.cmds.push(SceneCmd::Translate { ids: vec![t.o.id], dx, dy });
            }
        }
    }

    /// Floats a result once for each exchange that just ended.
    fn note_results(&mut self, cx: &Ctx<'_>, now: f64) {
        let ws_dark = theme::WsPalette::DARK;
        for e in &cx.scene.combat {
            let before = self.seen.insert(e.id, e.stage);
            if before == Some(e.stage) || before.is_none() && !e.stage.open() {
                continue;
            }
            let lead = e.attacker.token == e.target.token && matches!(e.attack.kind, AttackKind::Throw | AttackKind::Suppress);
            match e.stage {
                Stage::Done if lead => {}
                Stage::Done => {
                    let (text, color) = match &e.applied {
                        Some(a) if a.boxes > 0 => (format!("\u{2212}{}{}", a.boxes, if a.physical { "P" } else { "S" }), if a.physical { ws_dark.physical } else { ws_dark.stun }),
                        Some(_) => ("Soaked".to_owned(), ws_dark.muted),
                        None if e.net() == 0 && e.attack_roll.hits().unwrap_or(0) > 0 => ("Grazed".to_owned(), ws_dark.muted),
                        None => ("Miss".to_owned(), ws_dark.muted),
                    };
                    self.floats.push(Float { token: e.target.token, text, color, at: now });
                }
                Stage::Defense if e.attack_roll.roll.is_some() && e.attack.group == 0 => {
                    let h = e.attack_roll.hits().unwrap_or(0);
                    self.floats.push(Float { token: e.attacker.token, text: format!("{h} hits"), color: ws_dark.accent, at: now });
                }
                _ => {}
            }
        }
    }

    fn draw_floats(&mut self, ui: &egui::Ui, cx: &Ctx<'_>, now: f64) {
        self.floats.retain(|f| now - f.at < 2.2);
        if self.floats.is_empty() {
            return;
        }
        let p = ui.painter_at(cx.view);
        for f in &self.floats {
            let Some(t) = tok(cx.scene, f.token) else { continue };
            let age = (now - f.at) as f32;
            let c = cx.cam.to_screen(cx.view, t.at()) - Vec2::new(0.0, cx.cam.len(t.o.h / 2.0) + 8.0 + age * 26.0);
            let alpha = (1.0 - (age - 1.4).max(0.0) / 0.8).clamp(0.0, 1.0);
            let font = egui::FontId::new(18.0 + (0.3 - age).max(0.0) * 20.0, egui::FontFamily::Proportional);
            p.text(c + Vec2::new(1.0, 1.0), egui::Align2::CENTER_BOTTOM, &f.text, font.clone(), Color32::from_black_alpha((160.0 * alpha) as u8));
            p.text(c, egui::Align2::CENTER_BOTTOM, &f.text, font, f.color.gamma_multiply(alpha));
        }
        ui.ctx().request_repaint();
    }

    /// The selected token's action wheel: a ring of buttons around it.
    fn wheel(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, out: &mut Out) {
        let [id] = cx.selection else {
            self.wheel_for = None;
            return;
        };
        let Some(t) = tok(cx.scene, *id) else { return };
        if !controls(cx.who, t.o) || cx.scene.kind != chummer_core::campaign::scene::SceneKind::Battle {
            return;
        }
        let Some(member) = t.member else { return };
        let Some((ch, _)) = cx.sheets.sheet(member) else { return };
        if self.wheel_for != Some(*id) {
            self.wheel_for = Some(*id);
            self.wheel = Wheel::Actions;
        }
        let ws = theme::ws(ui);
        let lang = cx.lang;
        let c = cx.cam.to_screen(cx.view, t.at());
        let r = cx.cam.len(t.o.w / 2.0).max(14.0) + 30.0;
        if !cx.view.expand(-10.0).contains(c) {
            return;
        }
        // A faint ring the buttons sit on.
        let p = ui.painter_at(cx.view);
        p.circle_stroke(c, r, Stroke::new(14.0_f32, ws.ground.gamma_multiply(0.55)));
        let st = t.state.clone();
        let turn = cx.scene.turn;
        struct B {
            glyph: &'static str,
            tip: String,
            on: bool,
        }
        let buttons = [
            B { glyph: icons::CROSSHAIR, tip: lang.tr("Attack…"), on: self.wheel == Wheel::Weapons },
            B { glyph: icons::CROSSHAIR_SIMPLE, tip: if st.aims > 0 { lang.tr_fmt("Take aim (aimed {0}×: +{0} dice)", &[&st.aims]) } else { lang.tr("Take aim: +1 die on the next shot (Simple Action)") }, on: st.aims > 0 },
            B { glyph: icons::SHIELD, tip: lang.tr_fmt("Take cover: {0} (click to change)", &[&lang.tr(st.cover.label())]), on: st.cover != Cover::None },
            B { glyph: if st.prone { icons::ARROW_LINE_UP } else { icons::ARROW_LINE_DOWN }, tip: if st.prone { lang.tr("Stand up (Simple Action)") } else { lang.tr("Drop prone (Free Action)") }, on: st.prone },
            B { glyph: icons::SHIELD_CHECKERED, tip: lang.tr("Full defense: +Willpower to every defense this turn (−10 initiative)"), on: st.full_defense_turn == turn && turn > 0 },
            B { glyph: icons::ARROWS_CLOCKWISE, tip: lang.tr("Reload the weapon in hand"), on: false },
            B { glyph: icons::PERSON_SIMPLE_RUN, tip: if st.sprint_turn == turn && turn > 0 { lang.tr_fmt("Sprinted: +{0} m this turn", &[&st.sprint_metres]) } else { lang.tr("Sprint: Running + Strength, more metres this turn (Complex Action)") }, on: st.sprint_turn == turn && turn > 0 },
            B { glyph: icons::CAR, tip: match st.aboard.and_then(|v| tok(cx.scene, v)) { Some(v) => lang.tr_fmt("Get out of {0}", &[&v.name()]), None => lang.tr("Get into the vehicle next to it") }, on: st.aboard.is_some() },
            B { glyph: icons::ROBOT, tip: lang.tr("Rigger console: drones and vehicles"), on: self.console.open.as_ref().is_some_and(|(m, _)| m == member) },
            B { glyph: icons::TRUCK, tip: lang.tr_fmt("Ram: drive into a token ({0} m this turn)", &[&format!("{:.0}", aim::speed_of(cx.scene, &t))]), on: false },
            B { glyph: icons::LINK_BREAK, tip: lang.tr("Break free: Unarmed Combat + Strength against the grip (Complex Action)"), on: false },
            B { glyph: icons::HAND_GRABBING, tip: lang.tr("Tighten the grip: another unarmed attack, +2 (superior position)"), on: false },
            B { glyph: icons::HAND_FIST, tip: lang.tr("Squeeze: Strength in Stun damage, no attack roll"), on: false },
            B { glyph: icons::HAND_PALM, tip: lang.tr("Let go"), on: false },
            B { glyph: icons::ERASER, tip: lang.tr_fmt("Clear its marks: {0}", &[&st.marks.iter().map(|m| m.label.clone()).collect::<Vec<_>>().join(", ")]), on: false },
        ];
        let held = st.held_by(cx.scene, *id);
        let holding = st.holding.filter(|h| tok(cx.scene, *h).is_some_and(|v| v.state.held_by(cx.scene, *h).is_some_and(|(by, _)| by == *id)));
        // A vehicle near enough to get in (or the one it is in).
        let near_vehicle = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|v| v.vehicle.is_some() && v.o.id != *id && dist(v.at(), t.at()) <= 3.0 + v.o.w / 2.0).map(|v| v.o.id).next();
        let has_vehicles = t.vehicle.is_none() && !ch.items("vehicles", "vehicle").is_empty();
        let shown: Vec<usize> = (0..buttons.len()).filter(|k| match k {
            6 => t.vehicle.is_none(),
            7 => t.vehicle.is_none() && (st.aboard.is_some() || near_vehicle.is_some()),
            8 => has_vehicles,
            9 => t.vehicle.is_some(),
            10 => held.is_some(),
            11..=13 => holding.is_some(),
            14 => !st.marks.is_empty(),
            _ => true,
        }).collect();
        let n = shown.len();
        // The buttons go round the token but step aside from its
        // neighbours, so a click on one still picks it.
        let others: Vec<(Pos2, f32)> = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|u| u.o.id != *id).map(|u| (cx.cam.to_screen(cx.view, u.at()), cx.cam.len(u.o.w / 2.0).max(8.0) + 16.0)).collect();
        let slots: Vec<Pos2> = {
            let even: Vec<Pos2> = (0..n).map(|k| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / n as f32) * r).collect();
            let m = (n * 3).max(24);
            let free: Vec<Pos2> = (0..m).map(|k| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / m as f32) * r).filter(|p| !others.iter().any(|(o, rr)| o.distance(*p) < *rr)).collect();
            if free.len() == m || free.len() < n { even } else { (0..n).map(|i| free[i * free.len() / n]).collect() }
        };
        let mut clicked = None;
        for (slot, &k) in shown.iter().enumerate() {
            let b = &buttons[k];
            let at = slots[slot];
            let resp = egui::Area::new(egui::Id::new(("combat_wheel", k))).order(egui::Order::Foreground).fixed_pos(at - Vec2::splat(15.0)).show(ui.ctx(), |ui| {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                let hov = resp.hovered();
                let fill = if b.on { ws.selection } else if hov { ws.hover } else { ws.raised };
                ui.painter().circle(rect.center(), 14.0, fill, Stroke::new(1.0_f32, if b.on { ws.primary } else { ws.control }));
                icons::paint(ui.painter(), rect, b.glyph, 15.0, if b.on { ws.accent } else if hov { ws.text } else { ws.muted });
                resp.on_hover_text(&b.tip).on_hover_cursor(egui::CursorIcon::PointingHand)
            });
            if resp.inner.clicked() {
                clicked = Some(k);
            }
        }
        let cmd = |f: &dyn Fn(&mut TokenState)| set_state(cx.scene, *id, |s| f(s));
        match clicked {
            Some(0) => self.wheel = if self.wheel == Wheel::Weapons { Wheel::Actions } else { Wheel::Weapons },
            Some(1) => out.cmds.extend(cmd(&|s| {
                s.aims = (s.aims + 1).min(6);
                s.acted();
            })),
            Some(2) => out.cmds.extend(cmd(&|s| {
                s.cover = match s.cover {
                    Cover::None => Cover::Partial,
                    Cover::Partial => Cover::Good,
                    Cover::Good => Cover::None,
                };
                s.other_action();
            })),
            Some(3) => out.cmds.extend(cmd(&|s| {
                s.prone = !s.prone;
                if !s.prone {
                    s.other_action();
                }
            })),
            Some(4) => out.cmds.extend(cmd(&|s| {
                s.full_defense_turn = if s.full_defense_turn == turn { 0 } else { turn.max(1) };
            })),
            Some(5) => {
                let ready = if st.ready.is_empty() { weapons_of(ch, t.vehicle).into_iter().find(|w| chummer_core::play::ammo::uses_ammo(w)).map(|w| w.get("guid")).unwrap_or_default() } else { st.ready.clone() };
                if ready.is_empty() {
                    out.status = Some((lang.tr("No weapon that takes ammunition"), true));
                } else {
                    out.effects.push(Effect::Reload { member: member.to_owned(), weapon: ready });
                    out.cmds.extend(cmd(&|s| s.other_action()));
                }
            }
            Some(6) => {
                // Sprint (SR5 p. 162): Running + Strength [Physical], +2 m a hit
                // (dwarfs and trolls +1).
                let sheet = cx.sheets.sheet(member).map(|(_, s)| s);
                if let Some(sh) = sheet {
                    let running = sh.skills.iter().find(|s| s.name == "Running").map_or(-1, |s| if s.rating > 0 { s.rating } else { -1 });
                    let pool = (running + sh.attr("STR") + sh.wound_modifier.min(0)).max(0) as u32;
                    let r = chummer_core::dice::roll(&mut self.rng, pool, false, Some(sh.limit_physical.max(0) as u32));
                    let meta = ch.doc.get("metatype").to_lowercase();
                    let per = if meta.contains("dwarf") || meta.contains("troll") { 1 } else { 2 };
                    let metres = r.hits * per;
                    let rec = RollRecord { at: chummer_core::campaign::now_ms(), label: format!("{} \u{b7} {}", lang.tr("Sprint"), t.name()), pool, limit: Some(sh.limit_physical.max(0) as u32), dice: r.dice, ..Default::default() };
                    out.effects.push(Effect::Roll { who: t.name(), member: Some(member.to_owned()), rec });
                    out.cmds.extend(cmd(&|s| {
                        s.sprint_turn = turn.max(1);
                        s.sprint_metres += metres;
                        s.other_action();
                    }));
                    self.floats.push(Float { token: *id, text: format!("+{metres} m"), color: ws.accent, at: ui.input(|i| i.time) });
                }
            }
            Some(7) => {
                let to = if st.aboard.is_some() { None } else { near_vehicle };
                if let Some(v) = to.and_then(|v| tok(cx.scene, v)) {
                    // In: onto the vehicle (it moves with it).
                    out.cmds.push(SceneCmd::Translate { ids: vec![*id], dx: v.o.x - t.o.x, dy: v.o.y - t.o.y });
                }
                out.cmds.extend(cmd(&|s| {
                    s.aboard = to;
                    s.other_action();
                }));
            }
            Some(8) => {
                if self.console.open.as_ref().is_some_and(|(m, _)| m == member) {
                    self.console.open = None;
                } else {
                    self.open_console(member, *id);
                }
            }
            Some(9) => self.aim = Some(Aim::new(*id, String::new(), AimKind::Ram)),
            Some(10) => {
                // Breaking free: a roll against the grip.
                if let Some((by, _)) = held.and_then(|(by, g)| tok(cx.scene, by).map(|b| (b, g))) {
                    let mut e = self.begin(cx, &t, &by, None, &plan::AttackPlan { weapon_name: lang.tr("Break free"), melee: true, ..Default::default() }, &Aim::new(*id, String::new(), AimKind::Weapon));
                    e.attack.kind = AttackKind::Escape;
                    out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
                }
            }
            Some(11) | Some(12) => {
                let Some(h) = holding.and_then(|h| tok(cx.scene, h)) else { return };
                let unarmed = weapons_of(ch, None).into_iter().find(|w| w.get("name") == "Unarmed Attack");
                let Some((_, sheet)) = cx.sheets.sheet(member) else { return };
                if clicked == Some(11) {
                    // Tighten: an unarmed attack from above (SR5 p. 195).
                    if let Some(w) = unarmed {
                        let mut aim = Aim::new(*id, w.get("guid"), AimKind::Weapon);
                        aim.maneuver = "subdue";
                        aim.melee.superior_position = true;
                        let mut ac = attack_ctx(cx.scene, &t, &h, None, aim.opts, aim.melee);
                        aim::picks(&mut ac, aim.called, aim.maneuver, 0);
                        let p = plan_attack(ch, sheet, None, w, &ac);
                        let e = self.begin(cx, &t, &h, Some(w), &p, &aim);
                        out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
                    }
                } else {
                    // Squeeze: Strength in Stun, armor applies, no attack test.
                    let str_ = sheet.attr("STR");
                    let mut e = self.begin(cx, &t, &h, None, &plan::AttackPlan { weapon_name: lang.tr("Squeeze"), melee: true, ..Default::default() }, &Aim::new(*id, String::new(), AimKind::Weapon));
                    e.dv = chummer_core::combat::Formula::new().with(chummer_core::combat::Term::base("Strength", str_));
                    e.physical = false;
                    e.stage = Stage::Soak;
                    out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
                }
                out.cmds.extend(cmd(&|s| s.acted()));
            }
            Some(13) => out.cmds.extend(cmd(&|s| s.holding = None)),
            Some(14) => out.cmds.extend(cmd(&|s| s.marks.clear())),
            _ => {}
        }
        if self.wheel == Wheel::Weapons {
            self.weapon_fan(ui, cx, &t, ch, c, r, member);
        }
    }

    /// The weapons as a fan of pills right of the wheel: one picked aims it.
    #[allow(clippy::too_many_arguments)]
    fn weapon_fan(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, t: &Tok<'_>, ch: &Character, c: Pos2, r: f32, member: &str) {
        let ws = theme::ws(ui);
        let Some((_, sheet)) = cx.sheets.sheet(member) else { return };
        let list = weapons_of(ch, t.vehicle);
        if list.is_empty() {
            return;
        }
        let n = list.len().min(9);
        let spread = (n as f32 - 1.0) * 30.0;
        for (k, w) in list.into_iter().take(9).enumerate() {
            let y = c.y - spread / 2.0 + k as f32 * 30.0;
            let at = Pos2::new(c.x + r + 26.0, y - 12.0);
            let st = chummer_core::items::weapon::stats(ch, sheet, w);
            let melee = plan::is_melee(w);
            let left = chummer_core::play::ammo::remaining(w);
            let ammo = if chummer_core::play::ammo::uses_ammo(w) { format!(" \u{b7} {left}") } else { String::new() };
            let text = format!("{}  {} {}{}", w.get("name"), st.damage, if melee { String::new() } else { w.get("mode") }, ammo);
            let guid = w.get("guid");
            let resp = egui::Area::new(egui::Id::new(("combat_fan", k))).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
                let galley = ui.painter().layout_no_wrap(text.clone(), egui::FontId::proportional(12.5), ws.text);
                let size = galley.size() + Vec2::new(34.0, 10.0);
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                let hov = resp.hovered();
                ui.painter().rect(rect, egui::CornerRadius::same(12), if hov { ws.hover } else { ws.raised }, Stroke::new(1.0_f32, if hov { ws.primary } else { ws.control }), egui::StrokeKind::Inside);
                icons::paint(ui.painter(), Rect::from_min_size(rect.min + Vec2::new(6.0, 0.0), Vec2::new(18.0, rect.height())), if melee { icons::SWORD } else { icons::CROSSHAIR }, 13.0, ws.accent);
                ui.painter().galley(rect.min + Vec2::new(26.0, 5.0), galley, ws.text);
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            });
            if resp.inner.clicked() {
                // A grenade or rocket is aimed at a spot (its blast).
                let kind = match chummer_core::campaign::scene::Blast::parse(&w.get("name"), &st.damage) {
                    Some(b) => AimKind::Throw(b),
                    None => AimKind::Weapon,
                };
                self.aim = Some(Aim::new(t.o.id, guid, kind));
                self.wheel = Wheel::Actions;
            }
        }
    }

}

/// Applies effect `e` to the character in `doc` (its sheet `sheet`):
/// ammunition, damage on its tracks or its vehicle, Edge, reloading.
/// Rolls are the caller's (its roll log).
pub fn apply_to(doc: &mut crate::doc::Doc, sheet: &Sheet, e: &Effect, status: &mut crate::pdf_ui::Status) {
    use chummer_core::command::Command;
    match e {
        Effect::Fire { weapon, mode, .. } => {
            doc.run(Command::Fire { weapon: weapon.clone(), mode: mode.ammo() }, status);
        }
        Effect::Damage { vehicle: Some(v), boxes, .. } => {
            let filled = chummer_core::play::find(&doc.ch().doc, v).map_or(0, chummer_core::play::vehicle::filled);
            doc.run(Command::SetVehicleDamage { vehicle: v.clone(), filled: filled + boxes }, status);
        }
        Effect::Damage { vehicle: None, boxes, physical, .. } => {
            let ch = doc.ch();
            let t = chummer_core::campaign::damage::Tracks { physical: sheet.physical_cm, stun: sheet.stun_cm, overflow: sheet.cm_overflow, physical_filled: ch.physical_cm_filled, stun_filled: ch.stun_cm_filled };
            let (p, s) = chummer_core::campaign::damage::apply(t, *boxes, *physical);
            if p != t.physical_filled {
                doc.run(Command::SetPhysicalDamage { filled: p }, status);
            }
            if s != t.stun_filled {
                doc.run(Command::SetStunDamage { filled: s }, status);
            }
        }
        Effect::SpendEdge { .. } => {
            if doc.created {
                doc.run(Command::SpendEdge, status);
            }
        }
        Effect::Reload { weapon, .. } => {
            let ch = doc.ch();
            let Some(w) = chummer_core::play::find(&ch.doc, weapon) else { return };
            let count = chummer_core::play::ammo::capacity(ch, w);
            let ammo = chummer_core::play::ammo::reloadable(ch, None, weapon).into_iter().next().map(|(g, _, _)| g);
            if ammo.is_none() && chummer_core::play::ammo::requires_ammo(w) {
                *status = Some(("No ammunition to reload with".into(), true));
                return;
            }
            doc.run(Command::Reload { weapon: weapon.clone(), ammo, count }, status);
        }
        Effect::UseUp { weapon, .. } => {
            let qty = chummer_core::play::find(&doc.ch().doc, weapon).and_then(|w| w.get_f64("qty")).unwrap_or(1.0);
            if qty > 1.0 {
                doc.run(Command::SetItemQuantity { guid: weapon.clone(), qty: qty - 1.0 }, status);
            } else {
                doc.run(Command::RemoveItem { container: "weapons".into(), guid: weapon.clone() }, status);
            }
        }
        Effect::SetVehicleField { vehicle, field, value, .. } => {
            doc.run(Command::SetItemText { guid: vehicle.clone(), field: (*field).to_owned(), value: value.clone() }, status);
        }
        Effect::Roll { .. } => {}
    }
}
