//! What follows from an exchange without anyone clicking: a grenade's
//! victims once it lands, the tests of tokens in a suppression zone, the
//! rammer's own damage, and the chance to intercept a token running
//! past. Each follow-up has a fixed id ([`Exchange::follow_id`]), so the
//! attacker's app and the GM's (which sees hidden tokens) can both make
//! it without making it twice.
//!
//! Also drawn here: the zones, the blasts that landed, and the marks on
//! tokens.

use std::collections::HashMap;

use chummer_core::campaign::scene::{Author, Kind, ObjectId, Scene, SceneCmd};
use chummer_core::combat::exchange::{Attack, AttackKind, Exchange, Stage};
use chummer_core::combat::tactics;
use chummer_core::combat::{Formula, Term};
use eframe::egui::{self, Pos2, RichText, Stroke, Vec2};

use super::aim::{party, Aim, AimKind};
use super::{controls, dist, tok, weapons_of, CombatUi, Ctx, Out, Tok};
use crate::theme;
use crate::workspace::icons;

/// What the follow-ups remember between frames.
#[derive(Default)]
pub(super) struct Watch {
    /// Each token's last move, as last seen.
    paths: HashMap<ObjectId, Vec<[f64; 2]>>,
    /// Offers to intercept: who may, whom, since when.
    prompts: Vec<(ObjectId, ObjectId, f64)>,
    started: bool,
    /// Follow-ups made here or seen on the map: never made again (one
    /// called off stays off).
    made: std::collections::HashSet<u64>,
}

/// A suppression zone that is on.
pub(super) struct Zone<'a> {
    pub lead: &'a Exchange,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub hits: i32,
}

/// The suppression zones on (SR5 p. 179): rolled, in this combat turn
/// (or the last three minutes with no fight on), the shooter where it
/// stood.
pub(super) fn zones(scene: &Scene) -> Vec<Zone<'_>> {
    let now = chummer_core::campaign::now_ms();
    scene
        .combat
        .iter()
        .filter(|e| e.attack.kind == AttackKind::Suppress && e.attack.group == 0 && e.stage == Stage::Done)
        .filter(|e| if scene.tracker.round > 0 { e.round == scene.tracker.round } else { now - rolled_at(e) < 180_000 })
        .filter_map(|e| {
            let (from, to) = (e.attack.origin?, e.attack.at?);
            let s = tok(scene, e.attacker.token)?;
            (dist(s.at(), from) < 0.75).then(|| Zone { lead: e, from, to, hits: e.attack_roll.hits().unwrap_or(0) as i32 })
        })
        .filter(|z| z.hits > 0)
        .collect()
}

/// The penalty on `t`'s actions from the zones it is in (not its own):
/// the worst one counts (SR5 p. 180).
pub(super) fn suppressed(scene: &Scene, t: &Tok<'_>) -> Option<i32> {
    zones(scene).into_iter().filter(|z| z.lead.attacker.token != t.o.id && tactics::in_zone(z.from, z.to, tactics::SUPPRESSION_WIDTH + 2.0, t.at())).map(|z| z.hits).max()
}

impl CombatUi {
    /// The follow-up exchanges this side should make now.
    pub(super) fn follow_ups(&mut self, cx: &Ctx<'_>, out: &mut Out) {
        let gm = matches!(cx.who, Author::Gm);
        let now = chummer_core::campaign::now_ms();
        self.watch.made.extend(cx.scene.combat.iter().filter(|e| e.attack.group != 0).map(|e| e.id));
        let made = &self.watch.made;
        let have = |id: u64| made.contains(&id) || cx.scene.combat.iter().any(|e| e.id == id) || out.cmds.iter().any(|c| matches!(c, SceneCmd::PutExchange(e) if e.id == id));
        let mut new: Vec<Exchange> = Vec::new();
        for lead in &cx.scene.combat {
            let mine = gm || cx.scene.get(lead.attacker.token).is_some_and(|o| controls(cx.who, o));
            if !mine || now - rolled_at(lead) > 600_000 {
                continue;
            }
            match lead.attack.kind {
                // A grenade landed: everyone in its blast resists (SR5 p. 182).
                AttackKind::Throw if lead.stage == Stage::Done && now - rolled_at(lead) < 120_000 => {
                    let (Some(at), Some(b)) = (lead.attack.at, &lead.attack.blast) else { continue };
                    let (_, physical, element) = chummer_core::combat::plan::parse_damage(&format!("{}{}", b.dv, b.kind));
                    for u in cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)) {
                        let d = dist(u.at(), at);
                        let here = b.dv_at(d);
                        if here <= 0 || d > b.reach() + 0.01 {
                            continue;
                        }
                        let id = lead.follow_id(u.o.id, 0);
                        if have(id) || new.iter().any(|e| e.id == id) {
                            continue;
                        }
                        new.push(Exchange {
                            id,
                            round: lead.round,
                            pass: lead.pass,
                            attacker: lead.attacker.clone(),
                            target: party(&u),
                            attack: Attack { kind: AttackKind::Blast, weapon_name: b.name.clone(), distance: d as f32, group: lead.id, at: Some(at), ..Default::default() },
                            dv: Formula::new().with(Term::base(format!("{} at {}", b.name, crate::canvas::tactical::metres(d)), here)),
                            ap: lead.ap.clone(),
                            physical,
                            element: element.clone(),
                            stage: Stage::Soak,
                            at: now,
                            ..Default::default()
                        });
                    }
                }
                // The rammer resists half (SR5 p. 203; a chase ram: Body / 2).
                AttackKind::Ram | AttackKind::Chase if lead.hit() && (lead.attack.kind == AttackKind::Ram || lead.attack.chase == "ram") => {
                    let id = lead.follow_id(lead.attacker.token, 1);
                    if have(id) || new.iter().any(|e| e.id == id) {
                        continue;
                    }
                    let half = if lead.attack.kind == AttackKind::Ram { (lead.dv_after() + 1) / 2 } else { (lead.dv.total() + 1) / 2 };
                    new.push(Exchange {
                        id,
                        round: lead.round,
                        pass: lead.pass,
                        attacker: lead.attacker.clone(),
                        target: lead.attacker.clone(),
                        attack: Attack { kind: AttackKind::Crash, weapon_name: "Ram".into(), group: lead.id, ..Default::default() },
                        dv: Formula::new().with(Term::rule("The rammer takes half", half, "SR5 p. 203")),
                        physical: true,
                        stage: Stage::Soak,
                        at: now,
                        log: vec!["Vehicle tests: the rammer 2, the one rammed 3, or out of control (SR5 p. 203)".into()],
                        ..Default::default()
                    });
                }
                _ => {}
            }
        }
        // Tokens in a suppression zone test (SR5 p. 180): again after moving.
        for z in zones(cx.scene) {
            let mine = gm || cx.scene.get(z.lead.attacker.token).is_some_and(|o| controls(cx.who, o));
            if !mine {
                continue;
            }
            for u in cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)) {
                if u.o.id == z.lead.attacker.token || !tactics::in_zone(z.from, z.to, tactics::SUPPRESSION_WIDTH, u.at()) {
                    continue;
                }
                // Prone, in good cover or behind a wall: safe.
                if u.state.prone || u.state.cover == chummer_core::combat::Cover::Good || crate::canvas::tactical::sight_blocked(cx.scene, z.from, u.at()).is_some() {
                    continue;
                }
                let salt = u.moved_turn as u64 * 100_000 + (u.moved * 10.0) as u64;
                let id = z.lead.follow_id(u.o.id, salt);
                if have(id) || new.iter().any(|e| e.id == id) {
                    continue;
                }
                let lead = z.lead;
                new.push(Exchange {
                    id,
                    round: lead.round,
                    pass: lead.pass,
                    attacker: lead.attacker.clone(),
                    target: party(&u),
                    attack: Attack { kind: AttackKind::Suppress, weapon: lead.attack.weapon.clone(), weapon_name: lead.attack.weapon_name.clone(), mode: lead.attack.mode.clone(), distance: dist(z.from, u.at()) as f32, group: lead.id, ..Default::default() },
                    attack_roll: lead.attack_roll.clone(),
                    dv: lead.dv.clone(),
                    ap: lead.ap.clone(),
                    physical: lead.physical,
                    element: lead.element.clone(),
                    stage: Stage::Defense,
                    at: now,
                    ..Default::default()
                });
            }
        }
        self.watch.made.extend(new.iter().map(|e| e.id));
        out.cmds.extend(new.into_iter().map(|e| SceneCmd::PutExchange(Box::new(e))));
    }

    /// Offers to intercept (SR5 p. 168, 194): a hostile token that just
    /// moved past one of this side's, within its reach.
    pub(super) fn interceptions(&mut self, ui: &mut egui::Ui, cx: &Ctx<'_>, out: &mut Out) {
        let now = ui.input(|i| i.time);
        let started = self.watch.started;
        self.watch.started = true;
        let mut moved: Vec<ObjectId> = Vec::new();
        for o in &cx.scene.objects {
            let Kind::Token { path, .. } = &o.kind else { continue };
            let before = self.watch.paths.insert(o.id, path.clone());
            if started && before.is_some_and(|b| b != *path) && path.len() >= 2 {
                moved.push(o.id);
            }
        }
        for m in moved {
            let Some(mv) = tok(cx.scene, m) else { continue };
            let Kind::Token { path, .. } = &mv.o.kind else { continue };
            for i in cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)) {
                if i.o.id == m || i.side == mv.side || i.state.prone || !controls(cx.who, i.o) || i.vehicle.is_some() {
                    continue;
                }
                let Some((ch, sheet)) = i.member.and_then(|x| cx.sheets.sheet(x)) else { continue };
                let reach = weapons_of(ch, None).into_iter().filter(|w| chummer_core::combat::plan::is_melee(w)).map(|w| chummer_core::items::weapon::stats(ch, sheet, w).reach).max().unwrap_or(0);
                let r = 1.5 + reach.max(0) as f64;
                let near = path.windows(2).any(|s| seg_dist(s[0], s[1], i.at()) <= r);
                // Not if it stopped next to it (that is an attack, not a run past).
                if near && dist(mv.at(), i.at()) > r && !self.watch.prompts.iter().any(|(a, b, _)| *a == i.o.id && *b == m) {
                    self.watch.prompts.push((i.o.id, m, now));
                }
            }
        }
        self.watch.prompts.retain(|(_, _, t)| now - t < 10.0);
        let ws = theme::ws(ui);
        let mut take = None;
        for (k, (i, m, _)) in self.watch.prompts.iter().enumerate() {
            let (Some(it), Some(mt)) = (tok(cx.scene, *i), tok(cx.scene, *m)) else { continue };
            let c = cx.cam.to_screen(cx.view, it.at()) + Vec2::new(0.0, cx.cam.len(it.o.h / 2.0) + 18.0);
            if !cx.view.contains(c) {
                continue;
            }
            let r = egui::Area::new(egui::Id::new(("combat_intercept", k))).order(egui::Order::Foreground).fixed_pos(c).pivot(egui::Align2::CENTER_TOP).show(ui.ctx(), |ui| {
                let text = cx.lang.tr_fmt("Intercept {0}", &[&mt.name()]);
                let b = egui::Button::new(RichText::new(format!("{}  {text}", icons::SWORD)).size(12.5).color(ws.text)).fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.warning)).corner_radius(egui::CornerRadius::same(12));
                ui.add(b).on_hover_text(cx.lang.tr("A melee attack as it passes (−5 initiative); it stops if the damage it takes reaches its Body (SR5 p. 194)"))
            });
            if r.inner.clicked() {
                take = Some(k);
            }
        }
        if let Some(k) = take {
            let (i, m, _) = self.watch.prompts.remove(k);
            if let (Some(it), Some(mt)) = (tok(cx.scene, i), tok(cx.scene, m)) {
                self.intercept(cx, &it, &mt, out);
            }
        }
        if !self.watch.prompts.is_empty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// `i` intercepts `m`: a melee attack with its best melee weapon (or
    /// unarmed), −5 initiative.
    fn intercept(&mut self, cx: &Ctx<'_>, i: &Tok<'_>, m: &Tok<'_>, out: &mut Out) {
        let Some((ch, sheet)) = i.member.and_then(|x| cx.sheets.sheet(x)) else { return };
        let list = weapons_of(ch, None);
        let ready = list.iter().find(|w| w.get("guid") == i.state.ready && chummer_core::combat::plan::is_melee(w)).or_else(|| list.iter().filter(|w| chummer_core::combat::plan::is_melee(w)).max_by_key(|w| chummer_core::items::weapon::stats(ch, sheet, w).dice_pool));
        let Some(w) = ready.copied() else { return };
        let aim = Aim::new(i.o.id, w.get("guid"), AimKind::Weapon);
        let mut ac = super::attack_ctx(cx.scene, i, m, None, aim.opts, aim.melee);
        ac.distance = 1.0;
        let plan = super::plan_attack(ch, sheet, None, w, &ac);
        let mut e = self.begin(cx, i, m, Some(w), &plan, &aim);
        e.attack.distance = 1.0;
        e.attack.options.push("intercept".into());
        e.attacker_init = 5;
        out.cmds.push(SceneCmd::PutExchange(Box::new(e)));
    }

    /// The zones on, the combat turn's record (moves, shots, blasts) and
    /// the marks on tokens.
    pub(super) fn draw_follow(&self, ui: &egui::Ui, cx: &Ctx<'_>) {
        let ws = theme::ws(ui);
        let p = ui.painter_at(cx.view);
        let font = egui::FontId::proportional(11.5);
        for z in zones(cx.scene) {
            let (dx, dy) = (z.to[0] - z.from[0], z.to[1] - z.from[1]);
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            let (nx, ny) = (-dy / len * tactics::SUPPRESSION_WIDTH / 2.0, dx / len * tactics::SUPPRESSION_WIDTH / 2.0);
            let pts: Vec<Pos2> = [z.from, [z.to[0] + nx, z.to[1] + ny], [z.to[0] - nx, z.to[1] - ny]].iter().map(|q| cx.cam.to_screen(cx.view, *q)).collect();
            p.add(egui::Shape::convex_polygon(pts.clone(), ws.warning.gamma_multiply(0.10), Stroke::new(1.0_f32, ws.warning.gamma_multiply(0.7))));
            let mid = cx.cam.to_screen(cx.view, [z.from[0] + dx * 0.7, z.from[1] + dy * 0.7]);
            p.text(mid, egui::Align2::CENTER_CENTER, cx.lang.tr_fmt("Suppressed \u{2212}{0}", &[&z.hits]), font.clone(), ws.warning);
        }
        let now = chummer_core::campaign::now_ms();
        // The combat turn's record: in a fight, what happened this turn
        // stays until the turn ends (each token's action plan: where it
        // went, what it shot, what landed); out of one, it fades in 30 s.
        let turn = cx.scene.turn;
        let fade_of = |e: &Exchange| -> f32 {
            if turn > 0 {
                if e.round == turn { 1.0 } else { 0.0 }
            } else {
                1.0 - ((now - rolled_at(e)) as f32 / 30_000.0).clamp(0.0, 1.0)
            }
        };
        // Moves: the way each token went this turn.
        if turn > 0 {
            for o in &cx.scene.objects {
                let chummer_core::campaign::scene::Kind::Token { path, moved_turn, .. } = &o.kind else { continue };
                if *moved_turn != turn || path.len() < 2 {
                    continue;
                }
                let pts: Vec<Pos2> = path.iter().map(|q| cx.cam.to_screen(cx.view, *q)).collect();
                let ink = ws.text.gamma_multiply(0.45);
                p.add(egui::Shape::dashed_line(&pts, Stroke::new(1.5_f32, ink), 5.0, 4.0));
                p.circle_stroke(pts[0], 4.0, Stroke::new(1.5_f32, ink));
                for q in &pts[1..pts.len() - 1] {
                    p.circle_filled(*q, 2.5, ink);
                }
            }
        }
        // Shots: in progress, a bold red arrow from the shooter; done, a
        // faint line with what came of it at the target.
        for e in &cx.scene.combat {
            if matches!(e.attack.kind, AttackKind::Throw | AttackKind::Suppress) && e.attacker.token == e.target.token {
                continue;
            }
            let fade = if e.stage.open() { 1.0 } else { fade_of(e) };
            if fade <= 0.0 {
                continue;
            }
            let (Some(a), Some(t)) = (cx.scene.get(e.attacker.token), cx.scene.get(e.target.token)) else { continue };
            let from = cx.cam.to_screen(cx.view, e.attack.origin.unwrap_or([a.x, a.y]));
            let to = cx.cam.to_screen(cx.view, [t.x, t.y]);
            let tr = cx.cam.len(t.w / 2.0).max(8.0);
            let dir = (to - from).normalized();
            let tip = to - dir * (tr + 3.0);
            if e.stage.open() {
                let pulse = (((now as f64) / 1000.0 * 3.0).sin() * 0.5 + 0.5) as f32;
                let ink = ws.physical.gamma_multiply(0.7 + 0.3 * pulse);
                p.line_segment([from, tip], Stroke::new(2.5_f32, ink));
                arrow_head(&p, tip, dir, 10.0, ink);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            } else {
                let ink = ws.physical.gamma_multiply(0.45 * fade);
                p.add(egui::Shape::dashed_line(&[from, tip], Stroke::new(1.5_f32, ink), 6.0, 4.0));
                let hit = e.applied.as_ref().is_some_and(|x| x.boxes > 0) || e.hit();
                let m = tip - dir * 2.0;
                if hit {
                    let d = 5.0;
                    let k = ws.physical.gamma_multiply(fade);
                    p.line_segment([m + Vec2::new(-d, -d), m + Vec2::new(d, d)], Stroke::new(2.0_f32, k));
                    p.line_segment([m + Vec2::new(-d, d), m + Vec2::new(d, -d)], Stroke::new(2.0_f32, k));
                } else {
                    p.circle_stroke(m, 4.5, Stroke::new(1.5_f32, ws.muted.gamma_multiply(fade)));
                    p.text(m + Vec2::new(0.0, -8.0), egui::Align2::CENTER_BOTTOM, cx.lang.tr("miss"), egui::FontId::proportional(10.5), ws.muted.gamma_multiply(fade));
                }
            }
        }
        // Blasts: where each landed, and how far it reaches.
        for e in cx.scene.combat.iter().filter(|e| e.attack.kind == AttackKind::Throw && e.stage == Stage::Done) {
            let (Some(at), Some(b)) = (e.attack.at, &e.attack.blast) else { continue };
            let fade = fade_of(e);
            if fade <= 0.0 {
                continue;
            }
            let c = cx.cam.to_screen(cx.view, at);
            p.circle(c, cx.cam.len(b.reach()), ws.physical.gamma_multiply(0.10 * fade), Stroke::new(1.5_f32, ws.physical.gamma_multiply(0.8 * fade)));
            if let Some(o) = e.attack.origin {
                p.add(egui::Shape::dashed_line(&[cx.cam.to_screen(cx.view, o), c], Stroke::new(1.0_f32, ws.physical.gamma_multiply(0.4 * fade)), 6.0, 4.0));
            }
            p.text(c, egui::Align2::CENTER_CENTER, &b.name, font.clone(), ws.physical.gamma_multiply(fade));
        }
        // What each token is doing or has on it, as chips under it: its
        // stances (prone, cover, full defense...), aim, sprint, grapple,
        // then the marks.
        let turn = cx.scene.turn;
        let now_turn = |t: u32| turn > 0 && t == turn;
        // (Not on the token whose action ring is open: its pills say it.)
        let ringed = cx.selection.first().copied().filter(|_| cx.selection.len() == 1 && self.wheel_for.is_some() && !cx.picking && self.aim.is_none());
        for t in cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)) {
            if ringed == Some(t.o.id) && self.wheel_for == Some(t.o.id) {
                continue;
            }
            let st = &t.state;
            let lang = cx.lang;
            let mut chips: Vec<(&str, String, egui::Color32)> = Vec::new();
            if st.prone {
                chips.push((icons::ARROW_LINE_DOWN, lang.tr("Prone"), ws.text));
            }
            if st.cover != chummer_core::combat::Cover::None {
                chips.push((icons::SHIELD, lang.tr(st.cover.label()), ws.text));
            }
            if now_turn(st.full_defense_turn) {
                chips.push((icons::SHIELD_CHECKERED, lang.tr("Full defense"), ws.accent));
            }
            if now_turn(st.full_offense_turn) {
                chips.push((icons::SWORD, lang.tr("Full offense"), ws.warning));
            }
            if st.aims > 0 {
                chips.push((icons::CROSSHAIR_SIMPLE, format!("{} +{}", lang.tr("Aim"), st.aims), ws.accent));
            }
            if now_turn(st.sprint_turn) {
                chips.push((icons::PERSON_SIMPLE_RUN, format!("+{} m", st.sprint_metres), ws.text));
            }
            if let Some((by, grip)) = st.held_by(cx.scene, t.o.id) {
                let name = tok(cx.scene, by).map(|b| b.name()).unwrap_or_default();
                chips.push((icons::HAND_GRABBING, lang.tr_fmt("Held by {0} ({1})", &[&name, &grip]), ws.warning));
            }
            if st.holding.is_some() {
                chips.push((icons::HAND_GRABBING, lang.tr("Holding"), ws.text));
            }
            if st.shocked_until >= turn && turn > 0 {
                chips.push((icons::LIGHTNING, lang.tr("Shocked"), ws.warning));
            }
            for m in st.marks.iter().filter(|m| m.live(turn)) {
                chips.push((icons::WARNING, if m.dice != 0 { format!("{} {}", m.label, m.dice) } else { m.label.clone() }, ws.warning));
            }
            if chips.is_empty() {
                continue;
            }
            // Side by side, centred under the token.
            let gs: Vec<_> = chips.iter().map(|(_, s, c)| p.layout_no_wrap(s.clone(), font.clone(), *c)).collect();
            let widths: Vec<f32> = gs.iter().map(|g| g.size().x + 26.0).collect();
            let total = widths.iter().sum::<f32>() + 4.0 * (widths.len() as f32 - 1.0);
            let c = cx.cam.to_screen(cx.view, t.at()) + Vec2::new(0.0, cx.cam.len(t.o.h / 2.0) + 6.0);
            let mut x = c.x - total / 2.0;
            for ((glyph, _, color), (g, w)) in chips.iter().zip(gs.into_iter().zip(widths)) {
                let r = egui::Rect::from_min_size(egui::pos2(x, c.y), egui::vec2(w, 18.0));
                p.rect(r, egui::CornerRadius::same(9), ws.raised.gamma_multiply(0.92), Stroke::new(1.0_f32, color.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                icons::paint(&p, egui::Rect::from_min_size(egui::pos2(r.left() + 5.0, r.top() + 2.0), egui::vec2(14.0, 14.0)), glyph, 11.0, *color);
                p.galley(egui::pos2(r.left() + 21.0, r.center().y - g.size().y / 2.0), g, *color);
                x += w + 4.0;
            }
        }
    }
}

/// An arrowhead at `tip` pointing along `dir`.
pub(super) fn arrow_head(p: &egui::Painter, tip: Pos2, dir: Vec2, size: f32, color: egui::Color32) {
    let back = tip - dir * size;
    let side = Vec2::new(-dir.y, dir.x) * size * 0.5;
    p.add(egui::Shape::convex_polygon(vec![tip, back + side, back - side], color, Stroke::NONE));
}

/// When an exchange's attack was rolled (else when it began).
fn rolled_at(e: &Exchange) -> i64 {
    e.attack_roll.roll.as_ref().map_or(e.at, |r| r.at)
}

/// The distance from `p` to the segment `a`–`b`.
fn seg_dist(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    dist([a[0] + dx * t, a[1] + dy * t], p)
}
