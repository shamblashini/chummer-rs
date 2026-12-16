//! Combat on the battle map: the action wheel around the selected token,
//! targeting (range bands, the line of fire, the odds), and the combat
//! tray with each attack's rolls ([`card`]).
//!
//! The rules are `chummer_core::combat`; this draws them and turns
//! clicks into scene commands (the exchange, token state) and effects
//! the caller applies to characters (ammunition, damage, Edge).

mod card;
mod console;

use std::collections::HashMap;

use chummer_core::calc::Sheet;
use chummer_core::campaign::scene::{Author, Kind, Object, ObjectId, Scene, SceneCmd, Side};
use chummer_core::character::Character;
use chummer_core::combat::exchange::{Attack, AttackKind, Exchange, Party, Stage};
use chummer_core::combat::plan::{self, AttackCtx, MeleeOpts};
use chummer_core::combat::ranged::{self, Mode, Options};
use chummer_core::combat::{Cover, TokenState};
use chummer_core::dice::{RollRecord, Rng};
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};

use crate::canvas::camera::{Camera, World};
use crate::theme;
use crate::workspace::{icons, widgets};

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
    /// A vehicle's rigging field (its control mode, slaved).
    SetVehicleField { member: String, vehicle: String, field: &'static str, value: String },
}

impl Effect {
    /// The member whose character it changes (none for a roll).
    pub fn member(&self) -> Option<&str> {
        match self {
            Effect::Fire { member, .. } | Effect::Damage { member, .. } | Effect::SpendEdge { member } | Effect::Reload { member, .. } | Effect::SetVehicleField { member, .. } => Some(member),
            Effect::Roll { .. } => None,
        }
    }
}

/// What the combat UI did this frame.
#[derive(Default)]
pub struct Out {
    pub cmds: Vec<SceneCmd>,
    /// A grenade or rocket picked: the canvas places its blast where
    /// the next click is.
    pub arm: Option<chummer_core::campaign::scene::Blast>,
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

/// An attack being aimed: the weapon picked, the target not yet.
#[derive(Debug, Clone)]
struct Aim {
    attacker: ObjectId,
    weapon: String,
    mode: Option<Mode>,
    opts: Options,
    melee: MeleeOpts,
    /// Blind fire was set by the line of fire (not by hand).
    auto_blind: bool,
    /// More attackers at the same target (a group of drones): token,
    /// weapon.
    also: Vec<(ObjectId, String)>,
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
    /// The token that armed the blast being placed.
    armed_by: Option<ObjectId>,
}

impl Default for CombatUi {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        CombatUi { aim: None, wheel: Wheel::Actions, wheel_for: None, seen: HashMap::new(), floats: Vec::new(), rng: Rng::seeded(seed), cards: Default::default(), console: Default::default(), focus: None, form: Default::default(), armed_by: None }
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
        mods: scene.mods.clone(),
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
        self.draw_floats(ui, cx, now);
        self.pending_rings(ui, cx, now);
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

    /// A blast just placed (by a token's grenade or rocket): everyone
    /// it reaches resists its damage there (SR5 p. 181-183).
    pub fn blasts(&mut self, cx: &Ctx<'_>, applied: &[SceneCmd]) -> Vec<SceneCmd> {
        let mut out = Vec::new();
        for c in applied {
            let SceneCmd::Add { object, .. } = c else { continue };
            let Kind::Template { blast: Some(b), points, .. } = &object.kind else { continue };
            let Some(by) = self.armed_by.take().and_then(|id| tok(cx.scene, id)) else { continue };
            let at = [object.x + points[0][0], object.y + points[0][1]];
            let (_, physical, element) = plan::parse_damage(&format!("{}{}", b.dv, b.kind));
            for t in cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)) {
                let d = dist(t.at(), at);
                let here = b.dv_at(d);
                if here <= 0 || d > b.reach() + 0.01 {
                    continue;
                }
                let id = loop {
                    let id = self.rng.next_u64() >> 11;
                    if id != 0 && !cx.scene.combat.iter().any(|e| e.id == id) && !out.iter().any(|c| matches!(c, SceneCmd::PutExchange(e) if e.id == id)) {
                        break id;
                    }
                };
                let party = |u: &Tok<'_>| Party { token: u.o.id, name: u.name(), member: u.member.map(str::to_owned), vehicle: u.vehicle.map(str::to_owned) };
                let e = Exchange {
                    id,
                    round: cx.scene.tracker.round,
                    pass: cx.scene.tracker.pass,
                    attacker: party(&by),
                    target: party(&t),
                    attack: Attack { kind: AttackKind::Blast, weapon_name: b.name.clone(), distance: d as f32, ..Default::default() },
                    dv: chummer_core::combat::Formula::new().with(chummer_core::combat::Term::base(format!("{} at {}", b.name, crate::canvas::tactical::metres(d)), here)),
                    ap: chummer_core::combat::Formula::new(),
                    physical,
                    element: element.clone(),
                    stage: Stage::Soak,
                    at: chummer_core::campaign::now_ms(),
                    ..Default::default()
                };
                out.push(SceneCmd::PutExchange(Box::new(e)));
            }
        }
        out
    }

    /// Floats a result once for each exchange that just ended.
    fn note_results(&mut self, cx: &Ctx<'_>, now: f64) {
        let ws_dark = theme::WsPalette::DARK;
        for e in &cx.scene.combat {
            let before = self.seen.insert(e.id, e.stage);
            if before == Some(e.stage) || before.is_none() && !e.stage.open() {
                continue;
            }
            match e.stage {
                Stage::Done => {
                    let (text, color) = match &e.applied {
                        Some(a) if a.boxes > 0 => (format!("\u{2212}{}{}", a.boxes, if a.physical { "P" } else { "S" }), if a.physical { ws_dark.physical } else { ws_dark.stun }),
                        Some(_) => ("Soaked".to_owned(), ws_dark.muted),
                        None if e.net() == 0 && e.attack_roll.hits().unwrap_or(0) > 0 => ("Grazed".to_owned(), ws_dark.muted),
                        None => ("Miss".to_owned(), ws_dark.muted),
                    };
                    self.floats.push(Float { token: e.target.token, text, color, at: now });
                }
                Stage::Defense if e.attack_roll.roll.is_some() => {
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
        ];
        // A vehicle near enough to get in (or the one it is in).
        let near_vehicle = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).filter(|v| v.vehicle.is_some() && v.o.id != *id && dist(v.at(), t.at()) <= 3.0 + v.o.w / 2.0).map(|v| v.o.id).next();
        let has_vehicles = t.vehicle.is_none() && !ch.items("vehicles", "vehicle").is_empty();
        let shown: Vec<usize> = (0..buttons.len()).filter(|k| match k {
            6 => t.vehicle.is_none(),
            7 => t.vehicle.is_none() && (st.aboard.is_some() || near_vehicle.is_some()),
            8 => has_vehicles,
            _ => true,
        }).collect();
        let n = shown.len();
        let mut clicked = None;
        for (slot, &k) in shown.iter().enumerate() {
            let b = &buttons[k];
            let a = -std::f32::consts::FRAC_PI_2 + slot as f32 * std::f32::consts::TAU / n as f32;
            let at = c + Vec2::angled(a) * r;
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
            _ => {}
        }
        if self.wheel == Wheel::Weapons {
            self.weapon_fan(ui, cx, &t, ch, c, r, member, &mut out.arm);
        }
    }

    /// The weapons as a fan of pills right of the wheel: one picked aims it.
    #[allow(clippy::too_many_arguments)]
    fn weapon_fan(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, t: &Tok<'_>, ch: &Character, c: Pos2, r: f32, member: &str, arm: &mut Option<chummer_core::campaign::scene::Blast>) {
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
                // A grenade or rocket goes where the next click is (its blast).
                match chummer_core::campaign::scene::Blast::parse(&w.get("name"), &st.damage) {
                    Some(b) => {
                        *arm = Some(b);
                        self.armed_by = Some(t.o.id);
                    }
                    None => self.aim = Some(Aim { attacker: t.o.id, weapon: guid, mode: None, opts: Options::default(), melee: MeleeOpts::default(), auto_blind: false, also: Vec::new() }),
                }
                self.wheel = Wheel::Actions;
            }
        }
    }

    /// Aiming: the range bands, the line of fire to the token under the
    /// pointer with the odds, the firing modes and options; a click on a
    /// token attacks it.
    fn targeting(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, mut aim: Aim, out: &mut Out) {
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
        let Some(w) = weapons_of(ch, a.vehicle).into_iter().find(|w| w.get("guid") == aim.weapon) else {
            self.aim = None;
            return;
        };
        let melee = plan::is_melee(w);
        let st = chummer_core::items::weapon::stats(ch, sheet, w);
        let p = ui.painter_at(cx.view);
        let c = cx.cam.to_screen(cx.view, a.at());
        // Range bands (or the reach), faint rings getting warmer.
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
                p.text(c + Vec2::new(0.0, -rr - 2.0), egui::Align2::CENTER_BOTTOM, format!("{} {}", lang.tr(ranged::Band::ALL[k].label()), crate::canvas::tactical::metres(*e)), egui::FontId::proportional(11.0), colors[k].gamma_multiply(0.85));
                inner = rr;
            }
        }
        // The bar of modes and options, at the bottom of the map.
        let mut cancel = false;
        egui::Area::new(egui::Id::new("combat_aim_bar")).order(egui::Order::Foreground).fixed_pos(Pos2::new(cx.view.center().x, cx.view.bottom() - 64.0)).pivot(egui::Align2::CENTER_TOP).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.control)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(icons::icon(if melee { icons::SWORD } else { icons::CROSSHAIR }, 15.0, ws.accent));
                    ui.label(RichText::new(w.get("name")).font(widgets::bold(13.0)).color(ws.text));
                    if !melee {
                        let modes = Mode::of_weapon(&w.get("mode"));
                        let cur = aim.mode.filter(|m| modes.contains(m)).unwrap_or(modes[0]);
                        let items: Vec<(&str, &str)> = modes.iter().map(|m| (m.key(), m.label())).collect();
                        let at = modes.iter().position(|m| *m == cur).unwrap_or(0);
                        if let Some(k) = widgets::segmented(ui, &items, at, 24.0) {
                            aim.mode = Some(modes[k]);
                        }
                        // The mouse wheel changes the mode.
                        let scroll = ui.input(|i| if i.modifiers.shift { i.raw_scroll_delta.y } else { 0.0 });
                        if scroll.abs() > 0.5 {
                            let k = (at as i32 + if scroll < 0.0 { 1 } else { -1 }).rem_euclid(modes.len() as i32) as usize;
                            aim.mode = Some(modes[k]);
                        }
                    }
                    ui.separator();
                    let toggle = |ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str| {
                        if ui.add(egui::Button::selectable(*on, RichText::new(label).size(12.0))).on_hover_text(tip).clicked() {
                            *on = !*on;
                        }
                    };
                    toggle(ui, &mut aim.opts.called, &lang.tr("Called shot"), &lang.tr("−4 dice; the GM rules what it does (SR5 p. 195)"));
                    toggle(ui, &mut aim.opts.vitals, &lang.tr("Vitals"), &lang.tr("Called shot at the vitals: −4 dice, +2 DV"));
                    if melee {
                        toggle(ui, &mut aim.melee.charging, &lang.tr("Charge"), &lang.tr("Charging: +2 dice (you ran into it)"));
                        toggle(ui, &mut aim.melee.superior_position, &lang.tr("Superior position"), &lang.tr("+2 dice: behind, above, on stable footing"));
                        toggle(ui, &mut aim.melee.friends_in_melee, &lang.tr("Friends in melee"), &lang.tr("+1 die: allies fight it too"));
                    } else {
                        if ui.add(egui::Button::selectable(aim.opts.blind, RichText::new(lang.tr("Blind")).size(12.0))).on_hover_text(lang.tr("Firing blind: −6 in place of the conditions")).clicked() {
                            aim.opts.blind = !aim.opts.blind;
                            aim.auto_blind = false;
                        }
                        toggle(ui, &mut aim.opts.from_moving_vehicle, &lang.tr("Moving vehicle"), &lang.tr("Firing from a moving vehicle: −2"));
                    }
                    toggle(ui, &mut aim.opts.off_hand, &lang.tr("Off hand"), &lang.tr("−2 dice"));
                    if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Stop aiming (Esc)")).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        // The token under the pointer: the line of fire and the odds.
        let hover = ui.ctx().pointer_hover_pos().filter(|p| cx.view.contains(*p));
        let over_ui = ui.ctx().is_pointer_over_area() && hover.is_some_and(|h| ui.ctx().layer_id_at(h).is_some_and(|l| l.order == egui::Order::Foreground));
        let target = hover.filter(|_| !over_ui).and_then(|h| {
            let wpos = cx.cam.to_world(cx.view, h);
            cx.scene.objects.iter().rev().filter_map(|o| tok(cx.scene, o.id)).filter(|u| u.o.id != a.o.id && Scene::player_sees(u.o) || matches!(cx.who, Author::Gm) && u.o.id != a.o.id).find(|u| dist(u.at(), wpos) <= (u.o.w / 2.0).max(0.6))
        });
        if let Some(t) = &target {
            let tc = cx.cam.to_screen(cx.view, t.at());
            let blocked = crate::canvas::tactical::sight_blocked(cx.scene, a.at(), t.at());
            // A target out of sight: blind fire, unless set by hand.
            if !melee {
                if blocked.is_some() && !aim.opts.blind {
                    aim.opts.blind = true;
                    aim.auto_blind = true;
                } else if blocked.is_none() && aim.auto_blind {
                    aim.opts.blind = false;
                    aim.auto_blind = false;
                }
            }
            let mut ac = attack_ctx(cx.scene, &a, t, aim.mode, aim.opts, aim.melee);
            ac.opts.in_melee = !melee && in_melee(cx.scene, &a);
            let plan = plan_attack(ch, sheet, a.vehicle, w, &ac);
            let ok = plan.problems.is_empty();
            let line = if ok { ws.accent } else { ws.error };
            match blocked {
                Some(b) if !melee => {
                    let bs = cx.cam.to_screen(cx.view, b);
                    p.line_segment([c, bs], Stroke::new(2.0_f32, line));
                    p.add(egui::Shape::dashed_line(&[bs, tc], Stroke::new(1.5_f32, ws.warning), 6.0, 5.0));
                }
                _ => {
                    p.line_segment([c, tc], Stroke::new(2.0_f32, line));
                }
            }
            p.circle_stroke(tc, cx.cam.len(t.o.w / 2.0) + 5.0, Stroke::new(2.0_f32, line));
            // The tag: what decides, then the odds.
            let mut lines: Vec<(String, Color32)> = Vec::new();
            let d = dist(a.at(), t.at());
            if let Some(b) = plan.band {
                lines.push((format!("{} \u{b7} {}", lang.tr(b.label()), crate::canvas::tactical::metres(d)), ws.muted));
            } else {
                lines.push((crate::canvas::tactical::metres(d), ws.muted));
            }
            for pr in &plan.problems {
                lines.push((pr.clone(), ws.error));
            }
            if ok {
                let dice = plan.pool.dice();
                let lim = plan.limit.total();
                lines.push((lang.tr_fmt("{0} dice [{1}] \u{b7} \u{2248}{2} hits", &[&dice, &lim, &format!("{:.1}", (dice as f32 / 3.0).min(lim as f32))]), ws.text));
                // The defense, when this side can see the target's sheet.
                if let Some((_, tsheet)) = t.member.and_then(|m| cx.sheets.sheet(m)) {
                    let dc = card::defense_ctx(cx.scene, &a, t, plan.melee, plan.reach);
                    let df = match t.vehicle {
                        Some(v) => plan::vehicle_defense(tsheet, v, &dc, &plan.defense_mods),
                        None => plan::defense(tsheet, &dc, plan::Choice::Normal, &plan.defense_mods).0,
                    };
                    lines.push((lang.tr_fmt("vs {0} defense dice", &[&df.dice()]), ws.muted));
                }
                let dv = plan.dv.total();
                lines.push((format!("{}{} AP {}", dv, if plan.physical { "P" } else { "S" }, plan.ap.total()), ws.muted));
            }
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
            ui.ctx().set_cursor_icon(if ok { egui::CursorIcon::Crosshair } else { egui::CursorIcon::NotAllowed });
            // A click on it attacks.
            let click = ui.input(|i| i.pointer.primary_clicked());
            if click && ok {
                let e = self.begin(cx, &a, t, w, &plan, &aim);
                let mut taken: Vec<u64> = vec![e.id];
                out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
                // The rest of a group, each with its own weapon.
                for (id, wg) in &aim.also {
                    let Some(b) = tok(cx.scene, *id) else { continue };
                    let Some(bw) = weapons_of(ch, b.vehicle).into_iter().find(|w| w.get("guid") == *wg) else { continue };
                    let bc = attack_ctx(cx.scene, &b, t, aim.mode, aim.opts, aim.melee);
                    let bp = plan_attack(ch, sheet, b.vehicle, bw, &bc);
                    if bp.problems.is_empty() {
                        let mut be = self.begin(cx, &b, t, bw, &bp, &aim);
                        while taken.contains(&be.id) {
                            be.id = self.rng.next_u64() >> 11;
                        }
                        taken.push(be.id);
                        out.cmds.push(SceneCmd::PutExchange(Box::new(be)));
                    }
                }
                self.aim = None;
                return;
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

    /// A new exchange: `a` attacks `t` with `w` as `plan` has it.
    fn begin(&mut self, cx: &Ctx<'_>, a: &Tok<'_>, t: &Tok<'_>, w: &Element, plan: &plan::AttackPlan, aim: &Aim) -> Exchange {
        let party = |u: &Tok<'_>| Party { token: u.o.id, name: u.name(), member: u.member.map(str::to_owned), vehicle: u.vehicle.map(str::to_owned) };
        let id = loop {
            let id = self.rng.next_u64() >> 11;
            if id != 0 && !cx.scene.combat.iter().any(|e| e.id == id) {
                break id;
            }
        };
        let mut opts = aim.opts.keys();
        for (on, k) in [(aim.melee.charging, "charge"), (aim.melee.superior_position, "superior"), (aim.melee.friends_in_melee, "friends")] {
            if on {
                opts.push(k.to_owned());
            }
        }
        Exchange {
            id,
            round: cx.scene.tracker.round,
            pass: cx.scene.tracker.pass,
            attacker: party(a),
            target: party(t),
            attack: Attack {
                kind: if plan.melee { AttackKind::Melee } else { AttackKind::Ranged },
                weapon: w.get("guid"),
                weapon_name: w.get("name"),
                mode: plan.mode.map(|m| m.key().to_owned()).unwrap_or_default(),
                rounds: plan.rounds,
                distance: dist(a.at(), t.at()) as f32,
                options: opts,
                reach: plan.reach,
            },
            stage: Stage::Attack,
            at: chummer_core::campaign::now_ms(),
            ..Default::default()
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
        Effect::SetVehicleField { vehicle, field, value, .. } => {
            doc.run(Command::SetItemText { guid: vehicle.clone(), field: (*field).to_owned(), value: value.clone() }, status);
        }
        Effect::Roll { .. } => {}
    }
}
