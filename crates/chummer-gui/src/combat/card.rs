//! The combat tray: each attack in progress as a card with its next
//! roll (attack, defense, damage resistance), the formula as chips that
//! can be switched off or added to, and the result when it is done.

use std::collections::{HashMap, HashSet};

use chummer_core::campaign::scene::{Author, SceneCmd};
use chummer_core::combat::exchange::{AttackKind, Exchange, Stage, Step};
use chummer_core::combat::plan::{self, Choice, DefenseCtx};
use chummer_core::combat::ranged::{Mode, Options};
use chummer_core::combat::{Formula, Source, Term};
use chummer_core::dice::{self, RollRecord};
use eframe::egui::{self, Color32, RichText, Stroke, Vec2};

use super::{attack_ctx, controls, dist, set_state, tok, weapons_of, CombatUi, Ctx, Effect, Out, Tok};
use crate::theme;
use crate::workspace::{icons, widgets};

/// Which roll of an exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Which {
    Attack,
    Defense,
    Soak,
}

/// The cards' own state: formulas edited before their roll, the
/// defense picked, Push the Limit.
#[derive(Default)]
pub(super) struct Cards {
    edits: HashMap<(u64, Which), Formula>,
    editing: Option<(u64, Which)>,
    new_label: String,
    new_value: i32,
    choice: HashMap<u64, Choice>,
    push: HashSet<(u64, Which)>,
    /// Rolls the GM took over from a player.
    took: HashSet<(u64, Which)>,
}

/// The defense context of `t` against `a`.
pub(super) fn defense_ctx(scene: &chummer_core::campaign::scene::Scene, a: &Tok<'_>, t: &Tok<'_>, melee: bool, attacker_reach: i32) -> DefenseCtx {
    let near = |u: &Tok<'_>| scene.objects.iter().filter_map(|o| tok(scene, o.id)).any(|v| v.o.id != u.o.id && v.side != u.side && dist(v.at(), u.at()) <= 2.0);
    // A passenger: good cover in the vehicle, +3 while it moves (SR5 p. 189).
    let vehicle = t.state.aboard.and_then(|v| tok(scene, v));
    let mut state = t.state.clone();
    if vehicle.is_some() {
        state.cover = state.cover.max_by(chummer_core::combat::Cover::Good);
    }
    DefenseCtx {
        in_moving_vehicle: vehicle.as_ref().is_some_and(|v| v.moved_turn == scene.turn && v.moved > 0.0 && scene.turn > 0),
        melee,
        distance: dist(a.at(), t.at()),
        state,
        turn: scene.turn,
        running: t.running(scene.turn),
        sprinted: t.state.sprint_turn == scene.turn && scene.turn > 0,
        in_melee: !melee && near(t),
        reach: if melee { attacker_reach } else { 0 },
        mods: scene.mods.clone(),
    }
}

/// Rolls formula `f` (with Push the Limit: Edge dice, sixes again, no
/// limit) as a roll record labelled `label`.
fn roll(rng: &mut dice::Rng, f: &Formula, limit: Option<&Formula>, edge: Option<i32>, label: &str) -> RollRecord {
    let pool = f.dice();
    let push = edge.is_some();
    let extra = edge.unwrap_or(0).max(0) as u32;
    let limit = if push { None } else { limit.map(|l| l.total().max(0) as u32) };
    let r = dice::roll(rng, pool + extra, push, limit);
    RollRecord { at: chummer_core::campaign::now_ms(), label: label.to_owned(), pool, edge: push.then_some(extra), rule_of_six: push, limit, dice: r.dice, ..Default::default() }
}

/// The formula `f` as chips: what each term adds, the ones switched off
/// struck through; editing, a click switches one and custom terms can
/// be added. Returns true when it changed.
fn chips(ui: &mut egui::Ui, f: &mut Formula, editing: bool, new: (&mut String, &mut i32), lang: &chummer_core::lang::Language) -> bool {
    let ws = theme::ws(ui);
    let mut changed = false;
    let mut toggle = None;
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for (i, t) in f.terms.iter().enumerate() {
            let color = match t.source {
                Source::Base => ws.text,
                Source::Rule => if t.value < 0 { ws.warning } else { ws.success },
                Source::Scene => ws.stun,
                Source::Custom => ws.accent,
            };
            let mut text = RichText::new(format!("{} {}", t.label, t.signed())).size(11.5).color(if t.on { color } else { ws.muted });
            if !t.on {
                text = text.strikethrough();
            }
            let frame = egui::Frame::new().fill(if t.source == Source::Custom { ws.well } else { ws.raised }).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(egui::CornerRadius::same(9)).inner_margin(egui::Margin::symmetric(7, 2));
            let r = frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.label(text);
                    if editing && t.source == Source::Custom && widgets::icon_button(ui, icons::X, 14.0).clicked() {
                        remove = Some(i);
                    }
                });
            });
            let r = ui.interact(r.response.rect, ui.id().with(("chip", i)), egui::Sense::click());
            let tip = if t.cite.is_empty() { String::new() } else { t.cite.clone() };
            let r = if editing { r.on_hover_text(if t.on { lang.tr("Click to leave it out") } else { lang.tr("Click to count it") }) } else if tip.is_empty() { r } else { r.on_hover_text(tip) };
            if editing && r.clicked() && remove.is_none() {
                toggle = Some(i);
            }
        }
    });
    if let Some(i) = toggle {
        f.toggle(i);
        changed = true;
    }
    if let Some(i) = remove {
        f.remove_custom(i);
        changed = true;
    }
    if editing {
        let (label, value) = new;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            widgets::text_field(ui, label, &lang.tr("Modifier (e.g. Homebrew wind)"), 170.0);
            let sign = if *value >= 0 { "+" } else { "" };
            ui.add(egui::DragValue::new(value).range(-30..=30).prefix(sign));
            let ok = !label.trim().is_empty() && *value != 0;
            if ui.add_enabled_ui(ok, |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("Add"), widgets::Look::Secondary, 22.0)).inner.clicked() {
                f.terms.push(Term::custom(label.trim(), *value));
                label.clear();
                *value = 0;
                changed = true;
            }
        });
    }
    changed
}

/// The total of a formula, large.
fn total(ui: &mut egui::Ui, f: &Formula, limit: Option<&Formula>, unit: &str) {
    let ws = theme::ws(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(f.dice().to_string()).font(widgets::bold(22.0)).color(ws.text));
        ui.label(RichText::new(unit).size(11.5).color(ws.muted));
        if let Some(l) = limit {
            ui.label(RichText::new(format!("[{}]", l.total())).size(13.0).color(ws.muted)).on_hover_text(l.line());
        }
        if f.edited() {
            ui.label(icons::icon(icons::PENCIL_SIMPLE, 11.0, ws.accent)).on_hover_text("Changed by hand");
        }
    });
}

/// The dice of a roll, small: hits filled, ones outlined.
fn dice_row(ui: &mut egui::Ui, r: &RollRecord) {
    let ws = theme::ws(ui);
    let o = r.outcome();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
        for d in r.dice.iter().take(40) {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
            let hit = *d >= 5;
            let p = ui.painter();
            p.rect(rect.shrink(1.0), egui::CornerRadius::same(3), if hit { ws.accent } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, if *d == 1 { ws.error } else if hit { ws.accent } else { ws.control }), egui::StrokeKind::Inside);
            p.text(rect.center(), egui::Align2::CENTER_CENTER, d.to_string(), egui::FontId::monospace(9.5), if hit { ws.on_primary } else { ws.muted });
        }
        let g = match o.glitch {
            dice::Glitch::Critical => " \u{b7} critical glitch",
            dice::Glitch::Glitch => " \u{b7} glitch",
            dice::Glitch::None => "",
        };
        ui.label(RichText::new(format!(" {} hits{g}", o.hits)).size(12.0).color(if g.is_empty() { ws.text } else { ws.error }));
    });
}

pub(super) fn tray(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, out: &mut Out) {
    let ws = theme::ws(ui);
    let now = chummer_core::campaign::now_ms();
    // The attacks still open, and the last few done (a minute).
    let shown: Vec<&Exchange> = cx.scene.combat.iter().filter(|e| e.stage.open() || (e.stage == Stage::Done && now - e.at < 90_000)).collect();
    let shown: Vec<&Exchange> = shown.into_iter().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    if shown.is_empty() {
        return;
    }
    let at = cx.view.right_bottom() - Vec2::new(12.0, 12.0);
    egui::Area::new(egui::Id::new(("combat_tray", cx.scene.id))).order(egui::Order::Foreground).fixed_pos(at).pivot(egui::Align2::RIGHT_BOTTOM).show(ui.ctx(), |ui| {
        ui.set_width(360.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        for e in shown {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, if e.stage.open() { ws.control } else { ws.divider })).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(340.0);
                ui.push_id(e.id, |ui| card(c, ui, cx, e, out));
            });
        }
    });
}

fn card(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
    // Who, whom, with what.
    let melee = e.attack.kind == AttackKind::Melee;
    ui.horizontal(|ui| {
        ui.label(icons::icon(if melee { icons::SWORD } else { icons::CROSSHAIR }, 14.0, ws.accent));
        ui.label(RichText::new(format!("{} \u{2192} {}", e.attacker.name, e.target.name)).font(widgets::bold(13.0)).color(ws.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let may_drop = match cx.who {
                Author::Gm => true,
                Author::Player(me) => e.attack_roll.roll.is_none() && cx.scene.get(e.attacker.token).is_some_and(|o| me.owns(o)),
            };
            if may_drop && widgets::icon_button(ui, icons::X, 18.0).on_hover_text(lang.tr(if e.stage.open() { "Call it off" } else { "Clear" })).clicked() {
                out.cmds.push(SceneCmd::DropExchange(e.id));
            }
        });
    });
    let mode = Mode::from_key(&e.attack.mode).map(|m| format!(" \u{b7} {}", lang.tr(m.label()))).unwrap_or_default();
    ui.label(RichText::new(format!("{}{mode} \u{b7} {}", e.attack.weapon_name, crate::canvas::tactical::metres(e.attack.distance as f64))).size(11.5).color(ws.muted));
    // The rolls made so far, a line each.
    if let Some(r) = &e.attack_roll.roll {
        ui.label(widgets::overline(&lang.tr("Attack"), &ws));
        dice_row(ui, r);
    }
    if let Some(r) = &e.defense.roll {
        ui.label(widgets::overline(&lang.tr_fmt("Defense: {0}", &[&lang.tr(Choice::from_key(&e.defense.choice).label())]), &ws));
        dice_row(ui, r);
    }
    if let Some(r) = &e.soak.roll {
        ui.label(widgets::overline(&lang.tr("Damage resistance"), &ws));
        dice_row(ui, r);
    }
    if let Some(r) = &e.feedback_roll.roll {
        ui.label(widgets::overline(&lang.tr("Biofeedback"), &ws));
        dice_row(ui, r);
    }
    match e.stage {
        Stage::Attack => step_attack(c, ui, cx, e, out),
        Stage::Defense => step_defense(c, ui, cx, e, out),
        Stage::Soak => step_soak(c, ui, cx, e, out),
        Stage::Feedback => step_feedback(c, ui, cx, e, out),
        Stage::Done | Stage::Cancelled => {
            let text = match &e.applied {
                Some(a) => a.note.clone(),
                None if e.attack_roll.hits().is_some_and(|h| h > 0) && e.net() == 0 => lang.tr("Grazed: no damage"),
                None => lang.tr("Missed"),
            };
            let color = match &e.applied {
                Some(a) if a.boxes > 0 && a.physical => ws.physical,
                Some(a) if a.boxes > 0 => ws.stun,
                _ => ws.muted,
            };
            ui.label(RichText::new(text).font(widgets::bold(14.0)).color(color));
        }
    }
}

/// Whether this side makes the roll of `token` now: its controller; the
/// GM waits for a player's token until taking the roll over.
fn rolls_here(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, token: chummer_core::campaign::scene::ObjectId, name: &str, key: (u64, Which)) -> bool {
    let Some(o) = cx.scene.get(token) else { return matches!(cx.who, Author::Gm) };
    let gm = matches!(cx.who, Author::Gm);
    if !controls(cx.who, o) {
        waiting(ui, cx, name, false);
        return false;
    }
    if gm && o.owner.is_some() && !c.cards.took.contains(&key) {
        if waiting(ui, cx, name, true) {
            c.cards.took.insert(key);
        }
        return false;
    }
    true
}

/// The Roll button with Push the Limit as its toggle part; returns the
/// Edge rating to add when it is on and the button was clicked.
fn roll_button(c: &mut CombatUi, ui: &mut egui::Ui, key: (u64, Which), edge: i32, label: &str, lang: &chummer_core::lang::Language) -> Option<Option<i32>> {
    let mut on = c.cards.push.contains(&key);
    let mut parts = [widgets::SplitToggle { on: &mut on, glyph: icons::LIGHTNING, tip: lang.tr_fmt("Push the Limit: +{0} Edge dice, sixes roll again, no limit (spends 1 Edge)", &[&edge]), usable: edge > 0 }];
    let clicked = widgets::split_button(ui, icons::DICE_FIVE, label, true, &mut parts, 28.0).clicked();
    if on {
        c.cards.push.insert(key);
    } else {
        c.cards.push.remove(&key);
    }
    clicked.then(|| on.then_some(edge))
}

/// The formula of `key` as worked out now, with this side's edits kept.
fn edited(c: &mut CombatUi, key: (u64, Which), fresh: Formula) -> Formula {
    let f = match c.cards.edits.get(&key) {
        Some(old) => fresh.keep_edits(old),
        None => fresh,
    };
    c.cards.edits.insert(key, f.clone());
    f
}

/// The formula editor of `key` (its chips and the Edit switch).
fn formula(c: &mut CombatUi, ui: &mut egui::Ui, key: (u64, Which), f: &mut Formula, lang: &chummer_core::lang::Language) {
    let editing = c.cards.editing == Some(key);
    let cards = &mut c.cards;
    let changed = chips(ui, f, editing, (&mut cards.new_label, &mut cards.new_value), lang);
    if changed {
        // Kept as a diff against the rules: its own terms, and the rules'
        // terms switched off.
        cards.edits.insert(key, f.clone());
    }
}

fn edit_switch(c: &mut CombatUi, ui: &mut egui::Ui, key: (u64, Which), lang: &chummer_core::lang::Language) {
    let editing = c.cards.editing == Some(key);
    if widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr(if editing { "Done" } else { "Edit" }), widgets::Look::Ghost, 24.0).on_hover_text(lang.tr("Switch terms off, or add your own (a house rule, the weather)")).clicked() {
        c.cards.editing = if editing { None } else { Some(key) };
    }
}

fn waiting(ui: &mut egui::Ui, cx: &Ctx<'_>, who: &str, gm_may: bool) -> bool {
    let ws = theme::ws(ui);
    let mut take = false;
    ui.horizontal(|ui| {
        ui.label(icons::icon(icons::CLOCK, 13.0, ws.muted));
        ui.label(RichText::new(cx.lang.tr_fmt("Waiting for {0}", &[&who])).size(12.0).color(ws.muted));
        if gm_may && widgets::button(ui, None, &cx.lang.tr("Roll for them"), widgets::Look::Ghost, 22.0).clicked() {
            take = true;
        }
    });
    take
}

fn step_attack(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let lang = cx.lang;
    let key = (e.id, Which::Attack);
    if !rolls_here(c, ui, cx, e.attacker.token, &e.attacker.name, key) {
        return;
    }
    let (Some(a), Some(t)) = (tok(cx.scene, e.attacker.token), tok(cx.scene, e.target.token)) else { return };
    let Some(member) = a.member else { return };
    let Some((ch, sheet)) = cx.sheets.sheet(member) else {
        waiting(ui, cx, &e.attacker.name, false);
        return;
    };
    let Some(w) = weapons_of(ch, a.vehicle).into_iter().find(|w| w.get("guid") == e.attack.weapon) else {
        ui.label(lang.tr("The weapon is gone"));
        return;
    };
    let mut opts = Options::from_keys(&e.attack.options);
    opts.in_melee = e.attack.kind == AttackKind::Ranged && {
        let near = cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).any(|v| v.o.id != a.o.id && v.side != a.side && dist(v.at(), a.at()) <= 2.0);
        near
    };
    let has = |k: &str| e.attack.options.iter().any(|x| x == k);
    let melee = plan::MeleeOpts { charging: has("charge"), superior_position: has("superior"), friends_in_melee: has("friends"), target_prone: false };
    let ac = attack_ctx(cx.scene, &a, &t, Mode::from_key(&e.attack.mode), opts, melee);
    let p = super::plan_attack(ch, sheet, a.vehicle, w, &ac);
    let mut f = edited(c, key, p.pool.clone());
    formula(c, ui, key, &mut f, lang);
    ui.horizontal(|ui| {
        total(ui, &f, Some(&p.limit), &lang.tr("dice"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let edge = sheet.attr("EDG");
            if let Some(push) = roll_button(c, ui, key, edge, &lang.tr("Attack"), lang) {
                let label = format!("{} \u{b7} {}", e.attack.weapon_name, e.target.name);
                let rec = roll(&mut c.rng, &f, Some(&p.limit), push, &label);
                let mut x = e.clone();
                x.attack_roll = Step { pool: f.clone(), limit: Some(p.limit.clone()), choice: String::new(), roll: Some(rec.clone()) };
                x.dv = p.dv.clone();
                x.ap = p.ap.clone();
                x.physical = p.physical;
                x.element = p.element.clone();
                x.defense_mods = p.defense_mods.clone();
                x.attack.rounds = p.rounds;
                x.attack.reach = p.reach;
                // No hits: a miss, nothing to defend against.
                x.stage = if rec.outcome().hits == 0 { Stage::Done } else { Stage::Defense };
                if rec.outcome().glitch == dice::Glitch::Critical {
                    x.log.push(lang.tr("Critical glitch on the attack"));
                }
                out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
                if let (Some(m), false) = (Mode::from_key(&e.attack.mode), p.melee) {
                    if chummer_core::play::ammo::uses_ammo(w) {
                        out.effects.push(Effect::Fire { member: member.to_owned(), weapon: e.attack.weapon.clone(), mode: m });
                    }
                }
                if push.is_some() {
                    out.effects.push(Effect::SpendEdge { member: member.to_owned() });
                }
                out.effects.push(Effect::Roll { who: e.attacker.name.clone(), member: Some(member.to_owned()), rec });
                let rounds = if Mode::from_key(&e.attack.mode) == Some(Mode::SingleShot) { 0 } else { p.rounds };
                let weapon = e.attack.weapon.clone();
                out.cmds.extend(set_state(cx.scene, a.o.id, |s| {
                    s.recoil += rounds;
                    s.aims = 0;
                    s.acted();
                    s.ready = weapon;
                }));
                c.cards.edits.remove(&key);
                c.cards.push.remove(&key);
            }
            edit_switch(c, ui, key, lang);
        });
    });
}

/// A pool for a party with no sheet: one term the GM sets by hand.
fn by_hand(label: &str) -> Formula {
    Formula::new().with(Term::custom(label, 6))
}

fn step_defense(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let key = (e.id, Which::Defense);
    let hits = e.attack_roll.hits().unwrap_or(0);
    ui.label(RichText::new(lang.tr_fmt("{0} hits to beat", &[&hits])).font(widgets::bold(14.0)).color(ws.text));
    if !rolls_here(c, ui, cx, e.target.token, &e.target.name, key) {
        return;
    }
    let (Some(a), Some(t)) = (tok(cx.scene, e.attacker.token), tok(cx.scene, e.target.token)) else { return };
    let melee = e.attack.kind == AttackKind::Melee;
    let sheet = t.member.and_then(|m| cx.sheets.sheet(m)).map(|(_, s)| s);
    let vehicle = t.vehicle;
    // Net reach: the attacker's weapon against the one in the defender's hand.
    let own_reach = t.member.and_then(|m| cx.sheets.sheet(m)).and_then(|(ch, s)| weapons_of(ch, t.vehicle).into_iter().find(|w| w.get("guid") == t.state.ready && plan::is_melee(w)).map(|w| chummer_core::items::weapon::stats(ch, s, w).reach)).unwrap_or(0);
    let dc = defense_ctx(cx.scene, &a, &t, melee, e.attack.reach - own_reach);
    let mut choice = *c.cards.choice.get(&e.id).unwrap_or(&Choice::Normal);
    let fresh = |ch: Choice| -> (Formula, Option<Formula>) {
        match sheet {
            Some(s) if vehicle.is_some() => (plan::vehicle_defense(s, vehicle.unwrap_or_default(), &dc, &e.defense_mods), None),
            Some(s) => plan::defense(s, &dc, ch, &e.defense_mods),
            None => {
                let mut f = by_hand("Defense dice");
                f.extend(e.defense_mods.terms.iter().cloned());
                (f, None)
            }
        }
    };
    // The choices, each with its pool.
    // The choices that add something (a skill the defender has).
    let base = fresh(Choice::Normal).0.dice();
    let opts: Vec<Choice> = plan::choices(melee && vehicle.is_none()).into_iter().filter(|o| vehicle.is_none() || *o == Choice::Normal).filter(|o| matches!(o, Choice::Normal | Choice::FullDefense) || fresh(*o).0.dice() > base).collect();
    if sheet.is_some() && opts.len() > 1 {
        let labels: Vec<(String, String)> = opts
            .iter()
            .map(|o| {
                let n = fresh(*o).0.dice();
                let cost = o.initiative();
                (format!("{} {n}", lang.tr(o.label())), if cost > 0 { lang.tr_fmt("−{0} initiative", &[&cost]) } else { String::new() })
            })
            .collect();
        let items: Vec<(&str, &str)> = labels.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let at = opts.iter().position(|o| *o == choice).unwrap_or(0);
        if let Some(k) = widgets::segmented(ui, &items, at, 24.0) {
            choice = opts[k];
            c.cards.choice.insert(e.id, choice);
        }
    }
    let (pool, limit) = fresh(choice);
    let mut f = edited(c, key, pool);
    formula(c, ui, key, &mut f, lang);
    ui.horizontal(|ui| {
        total(ui, &f, limit.as_ref(), &lang.tr("dice"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let edge = sheet.map_or(0, |s| s.attr("EDG"));
            if let Some(push) = roll_button(c, ui, key, edge, &lang.tr("Defend"), lang) {
                let rec = roll(&mut c.rng, &f, limit.as_ref(), push, &format!("{} \u{b7} {}", lang.tr("Defense"), e.target.name));
                let mut x = e.clone();
                x.defense = Step { pool: f.clone(), limit: limit.clone(), choice: choice.key().to_owned(), roll: Some(rec.clone()) };
                x.stage = if x.hit() { Stage::Soak } else { Stage::Done };
                out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
                let turn = cx.scene.turn;
                out.cmds.extend(set_state(cx.scene, t.o.id, |s| {
                    s.defenses += 1;
                    if choice == Choice::FullDefense {
                        s.full_defense_turn = turn.max(1);
                    }
                }));
                if let Some(m) = t.member {
                    if push.is_some() {
                        out.effects.push(Effect::SpendEdge { member: m.to_owned() });
                    }
                }
                out.effects.push(Effect::Roll { who: e.target.name.clone(), member: t.member.map(str::to_owned), rec });
                c.cards.edits.remove(&key);
                c.cards.push.remove(&key);
                c.cards.choice.remove(&e.id);
            }
            edit_switch(c, ui, key, lang);
        });
    });
}

fn step_soak(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let key = (e.id, Which::Soak);
    let dv = e.dv_after();
    let ap = e.ap.total();
    ui.label(RichText::new(format!("{dv}{} AP {ap}", if e.physical { "P" } else { "S" })).font(widgets::bold(16.0)).color(if e.physical { ws.physical } else { ws.stun })).on_hover_text(lang.tr_fmt("{0} DV + {1} net hits", &[&e.dv.total(), &e.net()]));
    if !rolls_here(c, ui, cx, e.target.token, &e.target.name, key) {
        return;
    }
    let Some(t) = tok(cx.scene, e.target.token) else { return };
    let found = t.member.and_then(|m| cx.sheets.sheet(m));
    let sheet = found.map(|(_, s)| s);
    let (pool, armor) = match (found, t.vehicle) {
        (Some((ch, s)), Some(v)) => plan::vehicle_soak(ch, s, v, ap, &cx.scene.mods),
        (Some((_, s)), None) => plan::soak(s, ap, &cx.scene.mods),
        (None, _) => (by_hand("Soak dice"), 0),
    };
    let mut f = edited(c, key, pool);
    formula(c, ui, key, &mut f, lang);
    ui.horizontal(|ui| {
        total(ui, &f, None, &lang.tr("dice"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let edge = sheet.map_or(0, |s| s.attr("EDG"));
            if let Some(push) = roll_button(c, ui, key, edge, &lang.tr("Resist"), lang) {
                let rec = roll(&mut c.rng, &f, None, push, &format!("{} \u{b7} {}", lang.tr("Soak"), e.target.name));
                let limit = sheet.map_or(6, |s| s.limit_physical);
                let gel = e.attack.options.iter().any(|o| o == "gel");
                let applied = if t.vehicle.is_some() { plan::vehicle_damage(dv, armor, rec.outcome().hits) } else { plan::damage(dv, e.physical, armor, rec.outcome().hits, limit, gel) };
                let mut x = e.clone();
                x.soak = Step { pool: f.clone(), limit: None, choice: String::new(), roll: Some(rec.clone()) };
                x.stage = Stage::Done;
                // A rigger jumped into it takes biofeedback (SR5 p. 266).
                if let (Some((ch, _)), Some(v)) = (found, t.vehicle) {
                    let mode = chummer_core::play::find(&ch.doc, v).map_or(chummer_core::play::rigging::Mode::Autopilot, chummer_core::play::rigging::mode_of);
                    if let Some(fb) = chummer_core::play::rigging::biofeedback(mode, applied.boxes) {
                        x.feedback = Some(fb);
                        x.stage = Stage::Feedback;
                    }
                }
                if let Some(m) = t.member {
                    if applied.boxes > 0 {
                        out.effects.push(Effect::Damage { member: m.to_owned(), vehicle: t.vehicle.map(str::to_owned), boxes: applied.boxes, physical: applied.physical });
                    }
                    if push.is_some() {
                        out.effects.push(Effect::SpendEdge { member: m.to_owned() });
                    }
                }
                let turn = cx.scene.turn;
                let shocked = e.element == "e" && applied.boxes > 0;
                let knocked = applied.knockdown;
                out.cmds.extend(set_state(cx.scene, t.o.id, |s| {
                    if knocked {
                        s.prone = true;
                    }
                    if shocked {
                        s.shocked_until = turn.max(1);
                    }
                }));
                x.applied = Some(applied);
                out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
                out.effects.push(Effect::Roll { who: e.target.name.clone(), member: t.member.map(str::to_owned), rec });
                c.cards.edits.remove(&key);
                c.cards.push.remove(&key);
            }
            edit_switch(c, ui, key, lang);
        });
    });
}

fn step_feedback(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let key = (e.id, Which::Soak);
    let Some((dv, physical)) = e.feedback else { return };
    if let Some(a) = &e.applied {
        ui.label(RichText::new(a.note.clone()).size(12.5).color(ws.physical));
    }
    ui.label(RichText::new(lang.tr_fmt("Biofeedback to the rigger: {0}{1}", &[&dv, &if physical { "P" } else { "S" }])).font(widgets::bold(14.0)).color(if physical { ws.physical } else { ws.stun }));
    if !rolls_here(c, ui, cx, e.target.token, &e.target.name, key) {
        return;
    }
    let Some(t) = tok(cx.scene, e.target.token) else { return };
    let Some(member) = t.member else { return };
    let Some((ch, sheet)) = cx.sheets.sheet(member) else { return };
    let mut f = edited(c, key, plan::feedback_pool(ch, sheet));
    formula(c, ui, key, &mut f, lang);
    ui.horizontal(|ui| {
        total(ui, &f, None, &lang.tr("dice"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(push) = roll_button(c, ui, key, sheet.attr("EDG"), &lang.tr("Resist"), lang) {
                let rec = roll(&mut c.rng, &f, None, push, &format!("{} \u{b7} {}", lang.tr("Biofeedback"), e.target.name));
                let boxes = (dv - rec.outcome().hits as i32).max(0);
                let mut x = e.clone();
                x.feedback_roll = Step { pool: f.clone(), limit: None, choice: String::new(), roll: Some(rec.clone()) };
                x.stage = Stage::Done;
                x.log.push(lang.tr_fmt("Rigger took {0}{1} biofeedback", &[&boxes, &if physical { "P" } else { "S" }]));
                out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
                if boxes > 0 {
                    out.effects.push(Effect::Damage { member: member.to_owned(), vehicle: None, boxes, physical });
                }
                if push.is_some() {
                    out.effects.push(Effect::SpendEdge { member: member.to_owned() });
                }
                out.effects.push(Effect::Roll { who: e.target.name.clone(), member: Some(member.to_owned()), rec });
                c.cards.edits.remove(&key);
            }
        });
    });
}
