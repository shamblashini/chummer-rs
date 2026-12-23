//! Combat on the battle map: the action wheel around the selected token,
//! targeting (range bands, the line of fire, the odds), and the combat
//! tray with each attack's rolls ([`card`]).
//!
//! The rules are `chummer_core::combat`; this draws them and turns
//! clicks into scene commands (the exchange, token state) and effects
//! the caller applies to characters (ammunition, damage, Edge).

mod aim;
mod card;
pub use card::TRAY_RECT;
mod console;
mod follow;
mod ride;
pub use ride::{rides, Ride};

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
    /// The character and what it rolls: a critter a rigger is jumped into
    /// rolls the rigger's ([`Ride`]).
    fn sheet(&self, member: &str) -> Option<(&Character, &Sheet)>;
    /// The character with its own sheet, whoever is jumped into it.
    fn own(&self, member: &str) -> Option<(&Character, &Sheet)>;
    /// The rigger jumped into it.
    fn ride(&self, member: &str) -> Option<&Ride>;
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
    /// How a rigger controls the biodrone linked to a contact.
    SetContactField { member: String, contact: String, field: &'static str, value: String },
}

impl Effect {
    /// The member whose character it changes (none for a roll).
    pub fn member(&self) -> Option<&str> {
        match self {
            Effect::Fire { member, .. } | Effect::Damage { member, .. } | Effect::SpendEdge { member } | Effect::Reload { member, .. } | Effect::UseUp { member, .. } | Effect::SetVehicleField { member, .. } | Effect::SetContactField { member, .. } => Some(member),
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
    /// A canvas tool other than selecting is at work: no wheel.
    pub picking: bool,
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
    /// What the side panel's Rigger section asked for, for the next
    /// `overlay` (it is drawn before the map).
    side_out: Out,
    /// A token to select (from the console).
    focus: Option<ObjectId>,
    /// The GM's new standing modifier being typed: label, value, what
    /// it applies to.
    pub form: (String, i32, chummer_core::combat::Applies),
    /// What the follow-ups watch ([`follow`]).
    watch: follow::Watch,
    /// The metres the token ramming moved this turn (the aim bar's default).
    ram_moved: f32,
    /// "What can I do?" from the ring's "More actions…": for which
    /// member and token.
    turn: crate::turn_helper::TurnHelper,
    turn_for: Option<(String, ObjectId)>,
}

impl Default for CombatUi {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        CombatUi { aim: None, wheel: Wheel::Actions, wheel_for: None, seen: HashMap::new(), floats: Vec::new(), rng: Rng::seeded(seed), cards: Default::default(), console: Default::default(), focus: None, form: Default::default(), watch: Default::default(), ram_moved: 0.0, side_out: Out::default(), turn: Default::default(), turn_for: None }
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
        // What the side panel's Rigger section asked for this frame.
        let mut out = std::mem::take(&mut self.side_out);
        let now = ui.input(|i| i.time);
        self.note_results(cx, now, &theme::ws(ui));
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
        self.turn_drawer(ui, cx, &mut out);
        out.focus = self.focus.take();
        self.follow(cx, &mut out);
        out
    }

    /// "What can I do?" for the token it was opened for: a Roll posts the
    /// roll as the ring's rolls do.
    fn turn_drawer(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, out: &mut Out) {
        let Some((member, id)) = self.turn_for.clone() else { return };
        let (Some((ch, sheet)), Some(t)) = (cx.sheets.sheet(&member), tok(cx.scene, id)) else {
            self.turn.close();
            return;
        };
        if let Some(a) = self.turn.ui(ui.ctx(), cx.lang, ch, sheet, None) {
            let r = chummer_core::dice::roll(&mut self.rng, a.pool, false, None);
            let rec = RollRecord { at: chummer_core::campaign::now_ms(), label: format!("{} \u{b7} {}", a.label, t.name()), pool: a.pool, dice: r.dice, ..Default::default() };
            out.effects.push(Effect::Roll { who: t.name(), member: Some(member), rec });
        }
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
    fn note_results(&mut self, cx: &Ctx<'_>, now: f64, ws: &theme::WsPalette) {
        // The theme's colours: a light map needs dark text.
        let ws_dark = ws;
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
        let ws = theme::ws(ui);
        for f in &self.floats {
            let Some(t) = tok(cx.scene, f.token) else { continue };
            let age = (now - f.at) as f32;
            let c = cx.cam.to_screen(cx.view, t.at()) - Vec2::new(0.0, cx.cam.len(t.o.h / 2.0) + 8.0 + age * 26.0);
            let alpha = (1.0 - (age - 1.4).max(0.0) / 0.8).clamp(0.0, 1.0);
            let font = egui::FontId::new(18.0 + (0.3 - age).max(0.0) * 20.0, egui::FontFamily::Proportional);
            // A halo of the ground colour: readable over a map picture in
            // either theme.
            let halo = ws.ground.gamma_multiply(0.85 * alpha);
            for d in [Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, -1.0)] {
                p.text(c + d, egui::Align2::CENTER_BOTTOM, &f.text, font.clone(), halo);
            }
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
        if cx.picking || !controls(cx.who, t.o) || cx.scene.kind != chummer_core::campaign::scene::SceneKind::Battle {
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
        if !cx.view.expand(-10.0).contains(c) {
            return;
        }
        let st = t.state.clone();
        let turn = cx.scene.turn;
        let sprinted = st.sprint_turn == turn && turn > 0;
        // Each action: its icon and name on a pill (the rules in its
        // tooltip), its side (stances left, actions right), whether it is
        // on now, a short state, and whether a × takes it back.
        struct B {
            glyph: &'static str,
            label: String,
            tip: String,
            on: bool,
            state: String,
            undo: bool,
            right: bool,
        }
        let vehicle_name = st.aboard.and_then(|v| tok(cx.scene, v)).map(|v| v.name());
        let buttons = [
            B { glyph: icons::CROSSHAIR, label: lang.tr("Attack…"), tip: lang.tr("Pick a weapon, then a target"), on: self.wheel == Wheel::Weapons, state: String::new(), undo: false, right: true },
            B { glyph: icons::CROSSHAIR_SIMPLE, label: lang.tr("Take aim"), tip: lang.tr("+1 die on the next shot for each Take Aim in a row, up to half the Agility (Simple Action). × takes it back."), on: st.aims > 0, state: if st.aims > 0 { format!("+{}", st.aims) } else { String::new() }, undo: st.aims > 0, right: true },
            B { glyph: icons::SHIELD, label: lang.tr("Cover"), tip: lang.tr("Partial cover: +2 to defense; good cover: +4 (SR5 p. 189). Click the one it has; click it again for none."), on: st.cover != Cover::None, state: String::new(), undo: false, right: true },
            B { glyph: if st.prone { icons::ARROW_LINE_UP } else { icons::ARROW_LINE_DOWN }, label: if st.prone { lang.tr("Prone") } else { lang.tr("Drop prone") }, tip: if st.prone { lang.tr("Prone: click to stand up (Simple Action)") } else { lang.tr("Drop prone (Free Action)") }, on: st.prone, state: String::new(), undo: false, right: false },
            B { glyph: icons::SHIELD_CHECKERED, label: lang.tr("Full defense"), tip: lang.tr("+Willpower to every defense this turn (−10 initiative). Click again to take it back."), on: st.full_defense_turn == turn && turn > 0, state: String::new(), undo: false, right: false },
            B { glyph: icons::ARROWS_CLOCKWISE, label: lang.tr("Reload"), tip: lang.tr("Reload the weapon in hand"), on: false, state: String::new(), undo: false, right: true },
            B { glyph: icons::PERSON_SIMPLE_RUN, label: lang.tr("Sprint"), tip: lang.tr("Running + Strength: more metres this turn (Complex Action). × takes it back."), on: sprinted, state: if sprinted { format!("+{} m", st.sprint_metres) } else { String::new() }, undo: sprinted, right: true },
            B { glyph: icons::CAR, label: match &vehicle_name { Some(v) => lang.tr_fmt("Get out of {0}", &[v]), None => lang.tr("Get in") }, tip: match &vehicle_name { Some(v) => lang.tr_fmt("Get out of {0}", &[v]), None => lang.tr("Get into the vehicle next to it") }, on: st.aboard.is_some(), state: String::new(), undo: false, right: false },
            B { glyph: icons::ROBOT, label: lang.tr("Rigger console"), tip: lang.tr("Its drones and vehicles"), on: self.console.open.as_ref().is_some_and(|(m, _)| m == member), state: String::new(), undo: false, right: false },
            B { glyph: icons::TRUCK, label: lang.tr("Ram"), tip: lang.tr_fmt("Drive into a token ({0} m this turn)", &[&format!("{:.0}", aim::speed_of(cx.scene, &t))]), on: false, state: String::new(), undo: false, right: true },
            B { glyph: icons::LINK_BREAK, label: lang.tr("Break free"), tip: lang.tr("Unarmed Combat + Strength against the grip (Complex Action)"), on: false, state: String::new(), undo: false, right: true },
            B { glyph: icons::HAND_GRABBING, label: lang.tr("Tighten the grip"), tip: lang.tr("Another unarmed attack, +2 (superior position)"), on: false, state: String::new(), undo: false, right: true },
            B { glyph: icons::HAND_FIST, label: lang.tr("Squeeze"), tip: lang.tr("Strength in Stun damage, no attack roll"), on: false, state: String::new(), undo: false, right: true },
            B { glyph: icons::HAND_PALM, label: lang.tr("Let go"), tip: lang.tr("Release the grapple"), on: false, state: String::new(), undo: false, right: false },
            B { glyph: icons::ERASER, label: lang.tr("Clear marks"), tip: lang.tr_fmt("Clear its marks: {0}", &[&st.marks.iter().map(|m| m.label.clone()).collect::<Vec<_>>().join(", ")]), on: false, state: String::new(), undo: false, right: false },
            B { glyph: icons::LIST_CHECKS, label: lang.tr("More actions…"), tip: lang.tr("Every action of a pass, with its rule"), on: self.turn.is_open(), state: String::new(), undo: false, right: false },
        ];
        let held = st.held_by(cx.scene, *id);
        let holding = st.holding.filter(|h| tok(cx.scene, *h).is_some_and(|v| v.state.held_by(cx.scene, *h).is_some_and(|(by, _)| by == *id)));
        // A vehicle near enough to get in (or the one it is in).
        let near_vehicle = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|v| v.vehicle.is_some() && v.o.id != *id && dist(v.at(), t.at()) <= 3.0 + v.o.w / 2.0).map(|v| v.o.id).next();
        let has_vehicles = t.vehicle.is_none() && console::is_rigger(cx, ch);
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
        // The weapons, under Attack… while it is open (right side).
        let weapons: Vec<&Element> = if self.wheel == Wheel::Weapons { weapons_of(ch, t.vehicle).into_iter().take(9).collect() } else { Vec::new() };
        let right: Vec<usize> = shown.iter().copied().filter(|k| buttons[*k].right).collect();
        let left: Vec<usize> = shown.iter().copied().filter(|k| !buttons[*k].right).collect();
        // Two columns of pills that start on a ring round the token: the
        // ring as large as the taller column needs.
        const ROW: f32 = 30.0;
        let tr = cx.cam.len(t.o.w / 2.0).max(14.0);
        let rows_r = right.len() + weapons.len();
        let tall = rows_r.max(left.len()) as f32;
        let base = (tr + 40.0).max((tall - 1.0) * ROW / 2.0 + 18.0);
        // Wider until no pill lies on another token (a click there picks
        // the token, not the pill).
        let others: Vec<(Pos2, f32)> = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|u| u.o.id != *id).map(|u| (cx.cam.to_screen(cx.view, u.at()), cx.cam.len(u.o.w / 2.0).max(6.0))).collect();
        let pill_w = |label: &str, state: &str, undo: bool| -> f32 {
            let tw = ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::proportional(12.5), ws.text).size().x;
            let sw = if state.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(state.to_owned(), egui::FontId::monospace(11.5), ws.accent).size().x + 8.0 };
            28.0 + tw + sw + if undo { 22.0 } else { 0.0 } + 12.0
        };
        // The right column's rows: Attack…, its weapons under it while it
        // is open, then the other actions.
        let width_of = |k: &usize| if *k == 2 { 26.0 + 2.0 * 70.0 + 28.0 } else { pill_w(&buttons[*k].label, &buttons[*k].state, buttons[*k].undo) };
        let widths_r: Vec<f32> = right.iter().take(1).map(width_of).chain(weapons.iter().map(|w| pill_w(&w.get("name"), "000P SA · 00", false) + 14.0)).chain(right.iter().skip(1).map(width_of)).collect();
        let widths_l: Vec<f32> = left.iter().map(|k| pill_w(&buttons[*k].label, &buttons[*k].state, buttons[*k].undo)).collect();
        let covers = |r: f32| -> bool {
            let mut any = false;
            for (side, ws_, n) in [(true, &widths_r, rows_r), (false, &widths_l, left.len())] {
                for (k, w) in ws_.iter().enumerate() {
                    let dy = (k as f32 - (n as f32 - 1.0) / 2.0) * ROW;
                    let dx = (r * r - dy * dy).max(0.0).sqrt();
                    let x0 = if side { c.x + dx - 13.0 } else { c.x - dx + 13.0 - w };
                    let rect = Rect::from_min_size(Pos2::new(x0, c.y + dy - 13.0), Vec2::new(*w, 26.0));
                    any |= others.iter().any(|(o, orad)| rect.expand(*orad * 0.5).contains(*o));
                }
            }
            any
        };
        let mut r = base;
        while covers(r) && r < base + 160.0 {
            r += 12.0;
        }
        let p = ui.painter_at(cx.view);
        p.circle_stroke(c, r, Stroke::new(1.0_f32, ws.control.gamma_multiply(0.6)));
        let at_ring = |k: usize, n: usize, right: bool| -> Pos2 {
            let dy = (k as f32 - (n as f32 - 1.0) / 2.0) * ROW;
            let dx = (r * r - dy * dy).max(0.0).sqrt();
            Pos2::new(if right { c.x + dx } else { c.x - dx }, c.y + dy)
        };
        // A pill: the icon in a disc on the ring, its name outward, a
        // state after it, and a × to take it back. Returns (clicked, ×).
        let pill = |ui: &egui::Ui, key: egui::Id, at: Pos2, right: bool, glyph: &str, label: &str, state: &str, on: bool, undo: bool, tip: &str, accent: Color32| -> (bool, bool, bool) {
            let font = egui::FontId::proportional(12.5);
            let text_w = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), ws.text).size().x;
            let state_w = if state.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(state.to_owned(), egui::FontId::monospace(11.5), ws.accent).size().x + 8.0 };
            let undo_w = if undo { 22.0 } else { 0.0 };
            let w = 28.0 + text_w + state_w + undo_w + 12.0;
            let h = 26.0;
            // The disc's centre sits on the ring; the pill runs outward.
            let rect = if right { Rect::from_min_size(Pos2::new(at.x - h / 2.0, at.y - h / 2.0), Vec2::new(w, h)) } else { Rect::from_min_size(Pos2::new(at.x + h / 2.0 - w, at.y - h / 2.0), Vec2::new(w, h)) };
            let mut hit = (false, false);
            egui::Area::new(key).order(egui::Order::Foreground).fixed_pos(rect.min).show(ui.ctx(), |ui| {
                let (rect, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::click());
                let undo_rect = if undo { Some(if right { Rect::from_min_size(Pos2::new(rect.right() - undo_w - 2.0, rect.top() + 2.0), Vec2::new(undo_w, h - 4.0)) } else { Rect::from_min_size(Pos2::new(rect.left() + 2.0, rect.top() + 2.0), Vec2::new(undo_w, h - 4.0)) }) } else { None };
                let undo_resp = undo_rect.map(|u| ui.interact(u, key.with("undo"), egui::Sense::click()));
                let over_undo = undo_resp.as_ref().is_some_and(|u| u.hovered());
                let hov = resp.hovered() && !over_undo;
                let p = ui.painter();
                let fill = if on { ws.selection } else if hov { ws.hover } else { ws.raised };
                p.rect(rect, egui::CornerRadius::same(13), fill, Stroke::new(1.0_f32, if on { ws.primary } else { ws.control }), egui::StrokeKind::Inside);
                let disc = if right { Pos2::new(rect.left() + h / 2.0, rect.center().y) } else { Pos2::new(rect.right() - h / 2.0, rect.center().y) };
                p.circle(disc, h / 2.0 - 2.0, if on { ws.primary.gamma_multiply(0.25) } else { ws.well }, Stroke::NONE);
                icons::paint(p, Rect::from_center_size(disc, Vec2::splat(16.0)), glyph, 14.0, if on { ws.accent } else { accent });
                let text_x = if right { rect.left() + h + 4.0 } else { rect.left() + 8.0 + undo_w };
                p.text(Pos2::new(text_x, rect.center().y), egui::Align2::LEFT_CENTER, label, font.clone(), if on || hov { ws.text } else { ws.text.gamma_multiply(0.85) });
                if !state.is_empty() {
                    p.text(Pos2::new(text_x + text_w + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, state, egui::FontId::monospace(11.5), ws.accent);
                }
                if let (Some(u), Some(ur)) = (undo_rect, undo_resp.as_ref()) {
                    if ur.hovered() {
                        p.circle_filled(u.center(), 9.0, ws.hover);
                    }
                    icons::paint(p, u, icons::X, 11.0, if ur.hovered() { ws.text } else { ws.muted });
                }
                if let Some(ur) = undo_resp {
                    if ur.on_hover_text(cx.lang.tr("Take it back")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        hit.1 = true;
                    }
                }
                if crate::rules_help::tip_with_rule(resp, cx.lang, tip, crate::rules_help::action_rule(label, cx.lang)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !over_undo {
                    hit.0 = true;
                }
            });
            (hit.0, hit.1, true)
        };
        let mut clicked = None;
        let mut undone = None;
        let mut cover_to: Option<Cover> = None;
        for (side, list, rows) in [(true, &right, rows_r), (false, &left, left.len())] {
            for (slot, &k) in list.iter().enumerate() {
                let b = &buttons[k];
                // Under Attack…, its weapons first (they come out of it).
                let row = if side && slot > 0 { slot + weapons.len() } else { slot };
                let at = at_ring(row, rows, side);
                if k == 2 {
                    // Cover: one control. The shield, then its two levels as
                    // parts (the one on is filled; a click on it clears),
                    // and a × while it has cover (R22, R38).
                    let names = [lang.tr("Partial"), lang.tr("Good")];
                    let font = egui::FontId::proportional(12.5);
                    let seg_w: Vec<f32> = names.iter().map(|n| ui.painter().layout_no_wrap(n.clone(), font.clone(), ws.text).size().x + 20.0).collect();
                    let has = st.cover != Cover::None;
                    let undo_w = if has { 24.0 } else { 0.0 };
                    let h = 26.0;
                    let w = h + seg_w.iter().sum::<f32>() + undo_w + 4.0;
                    let rect = if side { Rect::from_min_size(Pos2::new(at.x - h / 2.0, at.y - h / 2.0), Vec2::new(w, h)) } else { Rect::from_min_size(Pos2::new(at.x + h / 2.0 - w, at.y - h / 2.0), Vec2::new(w, h)) };
                    egui::Area::new(egui::Id::new(("combat_wheel", k))).order(egui::Order::Foreground).fixed_pos(rect.min).show(ui.ctx(), |ui| {
                        let (rect, whole) = ui.allocate_exact_size(rect.size(), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect(rect, egui::CornerRadius::same(13), ws.raised, Stroke::new(1.0_f32, if has { ws.primary } else { ws.control }), egui::StrokeKind::Inside);
                        let disc = Pos2::new(rect.left() + h / 2.0, rect.center().y);
                        p.circle(disc, h / 2.0 - 2.0, if has { ws.primary.gamma_multiply(0.25) } else { ws.well }, Stroke::NONE);
                        icons::paint(p, Rect::from_center_size(disc, Vec2::splat(16.0)), b.glyph, 14.0, if has { ws.accent } else { ws.muted });
                        whole.on_hover_text(&b.tip);
                        let mut x = rect.left() + h;
                        for (j, lvl) in [Cover::Partial, Cover::Good].into_iter().enumerate() {
                            let seg = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(seg_w[j], h - 4.0));
                            x += seg_w[j];
                            let on = st.cover == lvl;
                            let resp = ui.interact(seg, egui::Id::new(("combat_cover", j)), egui::Sense::click());
                            let hov = resp.hovered();
                            if on || hov {
                                ui.painter().rect_filled(seg, egui::CornerRadius::same(10), if on { ws.selection } else { ws.hover });
                            }
                            ui.painter().text(seg.center(), egui::Align2::CENTER_CENTER, &names[j], font.clone(), if on { ws.accent } else { ws.text });
                            let tip = if on { lang.tr("Click again for no cover") } else { lang.tr_fmt("Take {0}", &[&lang.tr(lvl.label())]) };
                            if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                cover_to = Some(if on { Cover::None } else { lvl });
                            }
                        }
                        if has {
                            let u = Rect::from_min_size(Pos2::new(x + 2.0, rect.top() + 2.0), Vec2::new(undo_w - 4.0, h - 4.0));
                            let resp = ui.interact(u, egui::Id::new("combat_cover_x"), egui::Sense::click());
                            if resp.hovered() {
                                ui.painter().circle_filled(u.center(), 9.0, ws.hover);
                            }
                            icons::paint(ui.painter(), u, icons::X, 11.0, if resp.hovered() { ws.text } else { ws.muted });
                            if resp.on_hover_text(lang.tr("No cover")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                cover_to = Some(Cover::None);
                            }
                        }
                    });
                    continue;
                }
                let (hit, x, _) = pill(ui, egui::Id::new(("combat_wheel", k)), at, side, b.glyph, &b.label, &b.state, b.on, b.undo, &b.tip, ws.muted);
                if hit {
                    clicked = Some(k);
                }
                if x {
                    undone = Some(k);
                }
            }
        }
        // The weapons, under Attack…: one picked aims it.
        let mut pick_weapon: Option<(String, AimKind)> = None;
        if !weapons.is_empty() {
            let sheet = cx.sheets.sheet(member).map(|(_, s)| s);
            for (j, w) in weapons.iter().enumerate() {
                // Each weapon right under Attack…, set in from it.
                let at = at_ring(1 + j, rows_r, true) + Vec2::new(22.0, 0.0);
                let melee = plan::is_melee(w);
                let (label, state) = match sheet {
                    Some(sh) => {
                        let wst = chummer_core::items::weapon::stats(ch, sh, w);
                        let ammo = if chummer_core::play::ammo::uses_ammo(w) { format!(" \u{b7} {}", chummer_core::play::ammo::remaining(w)) } else { String::new() };
                        (w.get("name"), format!("{}{}{}", wst.damage, if melee { String::new() } else { format!(" {}", w.get("mode")) }, ammo))
                    }
                    None => (w.get("name"), String::new()),
                };
                let (hit, _, _) = pill(ui, egui::Id::new(("combat_fan", j)), at, true, if melee { icons::SWORD } else { icons::CROSSHAIR }, &label, &state, false, false, &lang.tr("Aim with it, then click a target"), ws.physical);
                if hit {
                    let dmg = sheet.map(|sh| chummer_core::items::weapon::stats(ch, sh, w).damage).unwrap_or_default();
                    let kind = match aim::blast_of(ch, w, &dmg) {
                        Some(b) => AimKind::Throw(b),
                        None => AimKind::Weapon,
                    };
                    pick_weapon = Some((w.get("guid"), kind));
                }
            }
        }
        if let Some((guid, kind)) = pick_weapon {
            self.aim = Some(Aim::new(*id, guid, kind));
            self.wheel = Wheel::Actions;
        }
        if let Some(cv) = cover_to {
            out.cmds.extend(set_state(cx.scene, *id, |s| {
                s.cover = cv;
                s.other_action();
            }));
        }
        match undone {
            Some(1) => out.cmds.extend(set_state(cx.scene, *id, |s| s.aims = 0)),
            Some(6) => out.cmds.extend(set_state(cx.scene, *id, |s| {
                s.sprint_turn = 0;
                s.sprint_metres = 0;
            })),
            _ => {}
        }
        let cmd = |f: &dyn Fn(&mut TokenState)| set_state(cx.scene, *id, |s| f(s));
        match clicked {
            Some(0) => self.wheel = if self.wheel == Wheel::Weapons { Wheel::Actions } else { Wheel::Weapons },
            Some(1) => out.cmds.extend(cmd(&|s| {
                s.aims = (s.aims + 1).min(6);
                s.acted();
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
                    let pool = (running + sh.attr("STR") + sh.dice_modifier()).max(0) as u32;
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
            // The side panel's Rigger section: this rigger's, scrolled to
            // and unfolded.
            Some(8) => self.open_console(member, *id),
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
            Some(15) => {
                if self.turn.is_open() {
                    self.turn.close();
                } else {
                    self.turn.show(Some(chummer_core::play::actions::Context::Combat));
                    self.turn_for = Some((member.to_owned(), *id));
                }
            }
            _ => {}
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
            // Thrown gear (a knife, a grenade): one less of the gear, whose
            // weapon goes with the last.
            let gear = chummer_core::play::find(&doc.ch().doc, weapon).map(|w| w.get("parentid")).filter(|g| !g.is_empty()).and_then(|g| chummer_core::play::find(&doc.ch().doc, &g)).filter(|e| e.name == "gear").map(|e| (e.get("guid"), e.get_f64("qty").unwrap_or(1.0)));
            if let Some((guid, qty)) = gear {
                if qty > 1.0 {
                    doc.run(Command::SetItemQuantity { guid, qty: qty - 1.0 }, status);
                } else {
                    doc.run(Command::RemoveItem { container: "gears".into(), guid }, status);
                }
                return;
            }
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
        Effect::SetContactField { contact, field, value, .. } => {
            doc.run(Command::SetContactField { contact: contact.clone(), key: (*field).to_owned(), value: value.clone() }, status);
        }
        Effect::Roll { .. } => {}
    }
}
