//! The combat tray: each attack in progress as a card with its next
//! roll (attack, defense, damage resistance), the formula as chips that
//! can be switched off or added to, and the result when it is done.

use std::collections::{HashMap, HashSet};

use chummer_core::campaign::scene::{Author, SceneCmd};
use chummer_core::combat::exchange::{AttackKind, Exchange, Stage, Step};
use chummer_core::combat::plan::{self, Choice, DefenseCtx};
use chummer_core::combat::ranged::{Mode, Options};
use chummer_core::combat::{tactics, Formula, Source, Term};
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
        held: t.state.held_by(scene, t.o.id).is_some(),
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
fn total(ui: &mut egui::Ui, f: &Formula, limit: Option<&Formula>, lang: &chummer_core::lang::Language) {
    let unit = lang.tr("dice");
    let ws = theme::ws(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(f.dice().to_string()).font(widgets::bold(22.0)).color(ws.text));
        ui.label(RichText::new(unit).size(11.5).color(ws.muted));
        if let Some(l) = limit {
            ui.label(RichText::new(format!("[{}]", l.total())).size(13.0).color(ws.muted)).on_hover_text(l.line());
        }
        if f.edited() {
            ui.label(icons::icon(icons::PENCIL_SIMPLE, 11.0, ws.accent)).on_hover_text(lang.tr("Changed by hand"));
        }
    });
}

/// The dice of a roll, small: hits filled, ones outlined.
/// The rule of a defense choice.
fn defense_rule(c: Choice, melee: bool) -> &'static str {
    match c {
        Choice::FullDefense => "full_defense",
        Choice::Dodge => "dodge",
        Choice::Block => "block",
        Choice::Parry => "parry",
        _ if melee => "melee_defense",
        _ => "ranged_defense",
    }
}

/// The rule chips of an exchange's roll: its rules, and Edge's when used.
fn rule_chips(ui: &mut egui::Ui, lang: &chummer_core::lang::Language, ids: &[&str], r: &RollRecord, salt: (u64, &str)) {
    let edge = (r.edge.is_some() || r.follow.is_some()).then_some("edge_effects");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        for c in ids.iter().copied().chain(edge).filter_map(chummer_core::knowledge::concepts::concept) {
            ui.vertical(|ui| crate::rules_help::chip(ui, lang, c, salt, false));
        }
    });
}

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
        // (No dice: the count starts on the card's edge.)
        if !r.dice.is_empty() {
            ui.add_space(4.0);
        }
        ui.label(RichText::new(format!("{} hits", o.hits)).size(12.0).color(ws.text));
        let glitch = match o.glitch {
            dice::Glitch::Critical => "critical glitch",
            dice::Glitch::Glitch => "glitch",
            dice::Glitch::None => return,
        };
        ui.add_space(6.0);
        ui.label(RichText::new(glitch).size(12.0).color(ws.error));
    });
}

/// Where the exchange tray was drawn last: (rect, pass), in egui memory.
pub const TRAY_RECT: &str = "combat_tray_rect";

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
    let tray = egui::Area::new(egui::Id::new(("combat_tray", cx.scene.id))).order(egui::Order::Foreground).fixed_pos(at).pivot(egui::Align2::RIGHT_BOTTOM).show(ui.ctx(), |ui| {
        ui.set_width(360.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        for e in shown {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, if e.stage.open() { ws.control } else { ws.divider })).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(340.0);
                ui.push_id(e.id, |ui| card(c, ui, cx, e, out));
            });
        }
    });
    // Where it is, so the app's toasts stand above it (not over it).
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(TRAY_RECT), (tray.response.rect, pass)));
}

fn card(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
    // Who, whom, with what.
    let glyph = match e.attack.kind {
        AttackKind::Melee | AttackKind::Escape => icons::SWORD,
        AttackKind::Ram | AttackKind::Crash | AttackKind::Chase => icons::CAR,
        AttackKind::Throw | AttackKind::Blast => icons::LIGHTNING,
        _ => icons::CROSSHAIR,
    };
    let selfish = e.attacker.token == e.target.token;
    let title = match e.attack.kind {
        AttackKind::Throw => lang.tr_fmt("{0} throws {1}", &[&e.attacker.name, &e.attack.weapon_name]),
        AttackKind::Suppress if selfish => lang.tr_fmt("{0}: suppressive fire", &[&e.attacker.name]),
        AttackKind::Suppress => lang.tr_fmt("{0} in {1}'s fire", &[&e.target.name, &e.attacker.name]),
        AttackKind::Escape => lang.tr_fmt("{0} breaks free of {1}", &[&e.attacker.name, &e.target.name]),
        AttackKind::Crash if selfish => lang.tr_fmt("{0}: {1}", &[&e.target.name, &lang.tr(&e.attack.weapon_name)]),
        AttackKind::Crash => lang.tr_fmt("{0} in {1}'s crash", &[&e.target.name, &e.attacker.name]),
        AttackKind::Blast => lang.tr_fmt("{0} in the blast", &[&e.target.name]),
        AttackKind::Chase => format!("{} \u{2192} {} \u{b7} {}", e.attacker.name, e.target.name, lang.tr(tactics::ChaseAction::from_key(&e.attack.chase).map_or("Chase", |a| a.label()))),
        _ => format!("{} \u{2192} {}", e.attacker.name, e.target.name),
    };
    ui.horizontal(|ui| {
        ui.label(icons::icon(glyph, 14.0, ws.accent));
        // The title takes what the close button leaves, cut short with an ellipsis.
        let room = (ui.available_width() - 26.0).max(40.0);
        ui.allocate_ui(Vec2::new(room, 18.0), |ui| {
            ui.add(egui::Label::new(RichText::new(&title).font(widgets::bold(13.0)).color(ws.text)).truncate()).on_hover_text(&title);
        });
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
    let mut extra = String::new();
    if let Some(c) = e.called() {
        extra.push_str(&format!(" \u{b7} {}", lang.tr(c.label)));
    }
    if let Some(m) = tactics::maneuver(&e.attack.maneuver) {
        extra.push_str(&format!(" \u{b7} {}", lang.tr(m.label)));
    }
    if e.attack.split > 1 {
        extra.push_str(&format!(" \u{b7} {}/{}", e.attack.split_at + 1, e.attack.split));
    }
    if let Some(m) = e.attack.barrier.filter(|_| e.attack.kind == AttackKind::Ranged) {
        extra.push_str(&format!(" \u{b7} {} {}", lang.tr("through"), lang.tr(m.short())));
    }
    ui.label(RichText::new(format!("{}{mode} \u{b7} {}{extra}", e.attack.weapon_name, crate::canvas::tactical::metres(e.attack.distance as f64))).size(11.5).color(ws.muted));
    for l in e.log.iter().rev().take(2).rev() {
        ui.label(RichText::new(l).size(11.5).color(ws.warning));
    }
    // The rolls made so far, a line each.
    if let Some(r) = &e.attack_roll.roll {
        ui.label(widgets::overline(&lang.tr("Attack"), &ws));
        dice_row(ui, r);
    }
    if let Some(r) = &e.defense.roll {
        ui.label(widgets::overline(&lang.tr_fmt("Defense: {0}", &[&lang.tr(Choice::from_key(&e.defense.choice).label())]), &ws));
        dice_row(ui, r);
        rule_chips(ui, lang, &[defense_rule(Choice::from_key(&e.defense.choice), matches!(e.attack.kind, AttackKind::Melee | AttackKind::Ram))], r, (e.id, "defense"));
    }
    if let Some(r) = &e.soak.roll {
        ui.label(widgets::overline(&lang.tr("Damage resistance"), &ws));
        dice_row(ui, r);
        rule_chips(ui, lang, &["soak"], r, (e.id, "soak"));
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
                None if e.attack.kind == AttackKind::Throw && e.attack_roll.roll.is_some() => lang.tr("Landed"),
                None if e.attack.kind == AttackKind::Suppress && selfish && e.attack_roll.hits().is_some_and(|h| h > 0) => lang.tr_fmt("Zone on: \u{2212}{0}", &[&e.attack_roll.hits().unwrap_or(0)]),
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
    let mut parts = [widgets::InbuiltSwitch { on: &mut on, glyph: icons::LIGHTNING, tip: lang.tr_fmt("Push the Limit: +{0} Edge dice, sixes roll again, no limit (spends 1 Edge)", &[&edge]), usable: edge > 0 }];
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
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let key = (e.id, Which::Attack);
    // A spread's other targets share the first one's roll.
    if e.attack.group != 0 && matches!(e.attack.kind, AttackKind::Ranged | AttackKind::Melee) {
        let lead = cx.scene.combat.iter().find(|x| x.id == e.attack.group).map(|x| x.target.name.clone()).unwrap_or_default();
        ui.label(RichText::new(lang.tr_fmt("One roll with the shot at {0}", &[&lead])).size(12.0).color(ws.muted));
        return;
    }
    if !rolls_here(c, ui, cx, e.attacker.token, &e.attacker.name, key) {
        return;
    }
    let Some(a) = tok(cx.scene, e.attacker.token) else { return };
    let t = tok(cx.scene, e.target.token);
    let Some(member) = a.member else { return };
    let Some((ch, sheet)) = cx.sheets.sheet(member) else {
        waiting(ui, cx, &e.attacker.name, false);
        return;
    };
    // The pool and limit, and the plan of a weapon's attack.
    let mut threshold: Option<i32> = None;
    let mut weapon = None;
    let (pool, limit, p) = match e.attack.kind {
        AttackKind::Escape => {
            let (f, l) = plan::escape(sheet);
            threshold = Some(a.state.held.map_or(1, |h| h.1));
            (f, l, None)
        }
        AttackKind::Chase => {
            let Some(v) = a.vehicle else { return };
            let Some((f, l, terrain)) = plan::vehicle_test(sheet, v, cx.scene.chase.handling, cx.scene.chase.terrain) else {
                ui.label(lang.tr("No Vehicle test for it"));
                return;
            };
            let act = tactics::ChaseAction::from_key(&e.attack.chase);
            if !act.is_some_and(|x| x.opposed()) {
                // A stunt is an Average maneuver (2) in its terrain.
                threshold = Some(terrain + if act == Some(tactics::ChaseAction::Stunt) { 2 } else { 0 });
            }
            (f, l, None)
        }
        AttackKind::Ram => {
            let Some(v) = a.vehicle else { return };
            let p = plan::ram(ch, sheet, v, e.attack.speed as f64, a.running(cx.scene.turn), &cx.scene.mods);
            (p.pool.clone(), p.limit.clone(), Some(p))
        }
        _ => {
            let Some(w) = weapons_of(ch, a.vehicle).into_iter().find(|w| w.get("guid") == e.attack.weapon) else {
                ui.label(lang.tr("The weapon is gone"));
                return;
            };
            weapon = Some(w);
            let mut opts = Options::from_keys(&e.attack.options);
            opts.in_melee = e.attack.kind == AttackKind::Ranged && cx.scene.objects.iter().filter_map(|o| tok(cx.scene, o.id)).any(|v| v.o.id != a.o.id && v.side != a.side && dist(v.at(), a.at()) <= 2.0);
            let has = |k: &str| e.attack.options.iter().any(|x| x == k);
            let melee = plan::MeleeOpts { charging: has("charge"), superior_position: has("superior"), friends_in_melee: has("friends"), target_prone: false };
            let tt = t.as_ref().unwrap_or(&a);
            let mut ac = attack_ctx(cx.scene, &a, tt, Mode::from_key(&e.attack.mode), opts, melee);
            if let Some(at) = e.attack.at {
                ac.distance = dist(a.at(), at);
            }
            if t.as_ref().is_some_and(|t| t.state.held_by(cx.scene, t.o.id).is_some()) {
                ac.melee.target_prone = true;
            }
            super::aim::picks(&mut ac, &e.attack.called, &e.attack.maneuver, e.attack.choke);
            // A split attack counts every round the action fires (SR5 p. 196).
            if let Some(r) = e.attack.recoil_before {
                ac.state.recoil = r + e.attack.rounds * e.attack.split.saturating_sub(1);
            }
            let p = super::plan_attack(ch, sheet, a.vehicle, w, &ac);
            (p.pool.clone(), p.limit.clone(), Some(p))
        }
    };
    let mut fresh = pool;
    if e.attack.split > 1 {
        let all = fresh.dice() as i32;
        let mine = tactics::share(all, e.attack.split, e.attack.split_at);
        fresh.push(Term::rule(format!("Split {} ways", e.attack.split), mine - all, "SR5 p. 196"));
    }
    if let Some(th) = threshold.filter(|t| *t > 0) {
        ui.label(RichText::new(lang.tr_fmt("Threshold {0}", &[&th])).font(widgets::bold(13.0)).color(ws.text));
    }
    let mut f = edited(c, key, fresh);
    formula(c, ui, key, &mut f, lang);
    ui.horizontal(|ui| {
        total(ui, &f, Some(&limit), lang);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let edge = sheet.attr("EDG");
            let label = match e.attack.kind {
                AttackKind::Escape => lang.tr("Break free"),
                AttackKind::Throw => lang.tr("Throw"),
                AttackKind::Chase => lang.tr(tactics::ChaseAction::from_key(&e.attack.chase).map_or("Drive", |x| x.label())),
                AttackKind::Ram => lang.tr("Ram"),
                _ => lang.tr("Attack"),
            };
            let Some(push) = roll_button(c, ui, key, edge, &label, lang) else {
                edit_switch(c, ui, key, lang);
                return;
            };
            let rec = roll(&mut c.rng, &f, Some(&limit), push, &format!("{} \u{b7} {}", e.attack.weapon_name, e.target.name));
            let hits = rec.outcome().hits as i32;
            let mut x = e.clone();
            x.attack_roll = Step { pool: f.clone(), limit: Some(limit.clone()), choice: String::new(), roll: Some(rec.clone()) };
            if let Some(p) = &p {
                x.dv = p.dv.clone();
                x.ap = p.ap.clone();
                x.physical = p.physical;
                x.element = p.element.clone();
                x.defense_mods = p.defense_mods.clone();
                x.attack.rounds = p.rounds;
                x.attack.reach = p.reach;
            }
            // What does no damage carries the attacker's Strength (a grapple, a knockdown).
            let harmless = tactics::maneuver(&e.attack.maneuver).is_some_and(|m| m.harmless) || e.called().is_some_and(|c| matches!(c.does, tactics::Does::DirtyTrick(_) | tactics::Does::BlastOutOfHands | tactics::Does::KnockDown));
            if harmless {
                x.dv = Formula::new().with(Term::base("Strength", sheet.attr("STR")));
            }
            let crit = rec.outcome().glitch == dice::Glitch::Critical;
            if crit {
                x.log.push(lang.tr("Critical glitch"));
            }
            x.stage = if hits == 0 { Stage::Done } else { Stage::Defense };
            match e.attack.kind {
                AttackKind::Throw => {
                    // Where it lands (SR5 p. 182): 3 hits on the spot, else it scatters.
                    let aimed = e.attack.at.unwrap_or(a.at());
                    let from = e.attack.origin.unwrap_or(a.at());
                    let launch = weapon.map_or(tactics::Launch::Thrown, |w| tactics::Launch::of(&w.get("name"), &w.get("category")));
                    let airburst = weapon.is_some_and(|w| w.child("accessories").is_some_and(|ac| ac.children_named("accessory").any(|x| x.get("name").to_lowercase().contains("airburst"))));
                    let landed = if hits >= tactics::ON_THE_SPOT as i32 {
                        x.log.push(lang.tr("On the spot"));
                        aimed
                    } else {
                        let dir = c.rng.d6() as u32 + c.rng.d6() as u32;
                        let far: i32 = (0..launch.dice()).map(|_| c.rng.d6() as i32).sum();
                        let m = (far - hits * if airburst { 2 } else { 1 }).max(0);
                        if m == 0 {
                            x.log.push(lang.tr("On the spot"));
                            aimed
                        } else {
                            x.log.push(lang.tr_fmt("Scattered {0} m ({1} on the diagram, {2} on {3}D6)", &[&m, &dir, &far, &launch.dice()]));
                            tactics::scattered(from, aimed, tactics::scatter_angle(dir), m as f64)
                        }
                    };
                    x.attack.at = Some(landed);
                    x.stage = Stage::Done;
                }
                AttackKind::Suppress => {
                    x.stage = Stage::Done;
                    x.log.push(if hits > 0 { lang.tr_fmt("The zone is on: \u{2212}{0} to everyone in it", &[&hits]) } else { lang.tr("No hits: nobody is pinned down") });
                }
                AttackKind::Escape => {
                    let grip = threshold.unwrap_or(1);
                    let free = hits >= grip;
                    x.stage = Stage::Done;
                    x.applied = Some(chummer_core::combat::exchange::Applied { note: if free { lang.tr("Broke free") } else { lang.tr("Still held") }, ..Default::default() });
                    if free {
                        out.cmds.extend(set_state(cx.scene, a.o.id, |s| s.held = None));
                    }
                }
                AttackKind::Chase => {
                    let act = tactics::ChaseAction::from_key(&e.attack.chase);
                    if act.is_some_and(|x| x.opposed()) {
                        x.dv = Formula::new().with(Term::base("Body", chase_body(ch, sheet, a.vehicle)));
                        x.physical = true;
                    } else {
                        let th = threshold.unwrap_or(0);
                        let over = hits - th;
                        x.stage = Stage::Done;
                        let note = match act {
                            Some(tactics::ChaseAction::Stunt) if over >= 0 => lang.tr_fmt("Pulled it off: pursuers must make a Vehicle test ({0}) or fall back", &[&th]),
                            Some(tactics::ChaseAction::Stunt) => lang.tr("Failed: out of control"),
                            _ if over > 0 => lang.tr_fmt("{0} over the terrain: the range moves", &[&over]),
                            _ => lang.tr("No ground gained"),
                        };
                        x.applied = Some(chummer_core::combat::exchange::Applied { note, ..Default::default() });
                    }
                }
                _ => {}
            }
            // The spread's other targets get the same roll.
            for f2 in cx.scene.combat.iter().filter(|o| o.attack.group == e.id && o.stage == Stage::Attack && matches!(o.attack.kind, AttackKind::Ranged | AttackKind::Melee)) {
                let mut y = f2.clone();
                y.attack_roll = x.attack_roll.clone();
                y.dv = x.dv.clone();
                y.ap = x.ap.clone();
                y.physical = x.physical;
                y.element = x.element.clone();
                y.defense_mods = x.defense_mods.clone();
                y.attack.rounds = 0;
                y.stage = if hits == 0 { Stage::Done } else { Stage::Defense };
                out.cmds.push(SceneCmd::PutExchange(Box::new(y)));
            }
            out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
            if let (Some(m), Some(w)) = (Mode::from_key(&e.attack.mode), weapon) {
                if !plan::is_melee(w) && chummer_core::play::ammo::uses_ammo(w) && e.attack.kind != AttackKind::Throw {
                    out.effects.push(Effect::Fire { member: member.to_owned(), weapon: e.attack.weapon.clone(), mode: m });
                }
            }
            // A thrown grenade is gone (a launcher's is its ammunition).
            if let (AttackKind::Throw, Some(w)) = (e.attack.kind, weapon) {
                if tactics::Launch::of(&w.get("name"), &w.get("category")).thrown() {
                    out.effects.push(Effect::UseUp { member: member.to_owned(), weapon: e.attack.weapon.clone() });
                } else if let Some(m) = Mode::from_key(&e.attack.mode).filter(|_| chummer_core::play::ammo::uses_ammo(w)) {
                    out.effects.push(Effect::Fire { member: member.to_owned(), weapon: e.attack.weapon.clone(), mode: m });
                }
            }
            if push.is_some() {
                out.effects.push(Effect::SpendEdge { member: member.to_owned() });
            }
            out.effects.push(Effect::Roll { who: e.attacker.name.clone(), member: Some(member.to_owned()), rec });
            let rounds = match (Mode::from_key(&e.attack.mode), p.as_ref()) {
                (Some(Mode::SingleShot) | Some(Mode::Suppressive), _) | (_, None) => 0,
                (_, Some(p)) => p.rounds,
            };
            let ready = e.attack.weapon.clone();
            let (turn, offense) = (cx.scene.turn, e.attack.maneuver == "fulloffense");
            let grapple = e.attack.maneuver == "subdue" && hits > 0;
            let target = e.target.token;
            // A split action's aim and marks hold for all its attacks.
            let last = e.attack.split <= 1 || e.attack.split_at + 1 >= e.attack.split;
            out.cmds.extend(set_state(cx.scene, a.o.id, |s| {
                s.recoil += rounds;
                if last {
                    s.aims = 0;
                    s.used_action(turn);
                }
                s.acted();
                if !ready.is_empty() {
                    s.ready = ready;
                }
                if offense {
                    s.full_offense_turn = turn.max(1);
                }
                if grapple {
                    s.holding = Some(target);
                }
            }));
            c.cards.edits.remove(&key);
            c.cards.push.remove(&key);
            edit_switch(c, ui, key, lang);
        });
    });
}

/// A chase ram's DV: the rammer's Body (SR5 p. 204).
fn chase_body(ch: &chummer_core::character::Character, sheet: &chummer_core::calc::Sheet, vehicle: Option<&str>) -> i32 {
    vehicle.and_then(|v| chummer_core::play::find(&ch.doc, v)).map_or(0, |v| chummer_core::items::vehicle::stats_with(v, &sheet.vehicle_rules).body)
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
    let suppress = e.attack.kind == AttackKind::Suppress;
    let head = if suppress { lang.tr_fmt("Suppressive fire: {0} hits to match", &[&hits]) } else { lang.tr_fmt("{0} hits to beat", &[&hits]) };
    ui.label(RichText::new(head).font(widgets::bold(14.0)).color(ws.text));
    if !rolls_here(c, ui, cx, e.target.token, &e.target.name, key) {
        return;
    }
    let (Some(a), Some(t)) = (tok(cx.scene, e.attacker.token), tok(cx.scene, e.target.token)) else { return };
    let melee = matches!(e.attack.kind, AttackKind::Melee | AttackKind::Ram);
    let sheet = t.member.and_then(|m| cx.sheets.sheet(m)).map(|(_, s)| s);
    let vehicle = t.vehicle;
    // Net reach: the attacker's weapon against the one in the defender's hand.
    let own_reach = t.member.and_then(|m| cx.sheets.sheet(m)).and_then(|(ch, s)| weapons_of(ch, t.vehicle).into_iter().find(|w| w.get("guid") == t.state.ready && plan::is_melee(w)).map(|w| chummer_core::items::weapon::stats(ch, s, w).reach)).unwrap_or(0);
    let dc = defense_ctx(cx.scene, &a, &t, melee, e.attack.reach - own_reach);
    let mut choice = *c.cards.choice.get(&e.id).unwrap_or(&Choice::Normal);
    let chase = e.attack.kind == AttackKind::Chase;
    let fresh = |ch: Choice| -> (Formula, Option<Formula>) {
        // Hidden behind a wall: it cannot see it coming, only its cover counts (SR5 p. 189).
        if e.attack.hidden {
            let cover = dc.state.cover.max_by(chummer_core::combat::Cover::Good);
            return (Formula::new().with(Term::rule(lang.tr_fmt("Unaware behind {0}: cover only", &[&lang.tr(e.attack.barrier.map_or("a wall", |m| m.short()))]), cover.bonus(), "SR5 p. 189")), None);
        }
        match sheet {
            Some(s) if chase => match vehicle.and_then(|v| plan::vehicle_test(s, v, cx.scene.chase.handling, cx.scene.chase.terrain)) {
                Some((f, l, _)) => (f, Some(l)),
                None => (by_hand("Vehicle test dice"), None),
            },
            Some(s) if suppress && vehicle.is_none() => (plan::suppression_test(s, &dc), None),
            Some(s) if vehicle.is_some() => (plan::vehicle_defense(s, vehicle.unwrap_or_default(), &dc, &e.defense_mods), None),
            Some(s) => plan::defense(s, &dc, ch, &e.defense_mods),
            None => {
                let mut f = by_hand("Defense dice");
                f.extend(e.defense_mods.terms.iter().cloned());
                (f, None)
            }
        }
    };
    // The choices that add something (a skill the defender has); none on
    // Full Offense, none against a ram but dodging (SR5 p. 203).
    let offense = t.state.full_offense_turn == cx.scene.turn && cx.scene.turn > 0;
    let base = fresh(Choice::Normal).0.dice();
    let opts: Vec<Choice> = plan::choices(melee && vehicle.is_none())
        .into_iter()
        .filter(|o| vehicle.is_none() || *o == Choice::Normal)
        .filter(|o| !(offense || suppress || chase || e.attack.hidden) || *o == Choice::Normal)
        .filter(|o| e.attack.kind != AttackKind::Ram || matches!(o, Choice::Normal | Choice::FullDefense | Choice::Dodge))
        .filter(|o| matches!(o, Choice::Normal | Choice::FullDefense) || fresh(*o).0.dice() > base)
        .collect();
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
        total(ui, &f, limit.as_ref(), lang);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let edge = sheet.map_or(0, |s| s.attr("EDG"));
            let label = if suppress { lang.tr("Test") } else if chase { lang.tr("Drive") } else { lang.tr("Defend") };
            let clicked = roll_button(c, ui, key, edge, &label, lang);
            // In a suppression zone: go prone instead of testing (SR5 p. 180).
            if suppress && widgets::button(ui, Some(icons::ARROW_LINE_DOWN), &lang.tr("Hit the dirt"), widgets::Look::Ghost, 24.0).on_hover_text(lang.tr("Drop prone instead of testing (a Free Action, or −5 initiative)")).clicked() {
                let mut x = e.clone();
                x.stage = Stage::Done;
                x.applied = Some(chummer_core::combat::exchange::Applied { note: lang.tr("Hit the dirt"), ..Default::default() });
                out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
                out.cmds.extend(set_state(cx.scene, t.o.id, |s| s.prone = true));
                return;
            }
            edit_switch(c, ui, key, lang);
            let Some(push) = clicked else { return };
            let rec = roll(&mut c.rng, &f, limit.as_ref(), push, &format!("{} \u{b7} {}", lang.tr(if suppress { "Suppression" } else { "Defense" }), e.target.name));
            let mut x = e.clone();
            x.defense = Step { pool: f.clone(), limit: limit.clone(), choice: choice.key().to_owned(), roll: Some(rec.clone()) };
            let hit = x.hit();
            let net = x.net();
            x.stage = if hit { Stage::Soak } else { Stage::Done };
            #[allow(clippy::type_complexity)]
            let mut state_change: Vec<Box<dyn FnOnce(&mut chummer_core::combat::TokenState)>> = Vec::new();
            let turn = cx.scene.turn;
            let note = |text: String| Some(chummer_core::combat::exchange::Applied { note: text, ..Default::default() });
            let strength = e.dv.total();
            let limit_phys = sheet.map_or(0, |s| s.limit_physical);
            if suppress && !hit {
                x.applied = note(lang.tr("Kept clear of it"));
            }
            if chase && e.attack.chase == "cutoff" {
                x.stage = Stage::Done;
                x.applied = note(if hit { lang.tr_fmt("Cut off: a Vehicle test ({0}) or it crashes", &[&net]) } else { lang.tr("Got past") });
            }
            // What does no damage does its thing instead.
            let maneuver = tactics::maneuver(&e.attack.maneuver);
            let called = e.called();
            let held = t.state.held_by(cx.scene, t.o.id).filter(|(by, _)| *by == a.o.id);
            if maneuver.is_some_and(|m| m.harmless) || called.is_some_and(|c| matches!(c.does, tactics::Does::DirtyTrick(_) | tactics::Does::BlastOutOfHands | tactics::Does::KnockDown)) {
                x.stage = Stage::Done;
                let by = a.o.id;
                match (maneuver.map(|m| m.key), called.map(|c| c.does)) {
                    (Some("subdue"), _) => match held {
                        // Tightening the grip: its net hits add, or the defender's come off.
                        Some((_, grip)) => {
                            let g = grip + net;
                            x.applied = note(if g > 0 { lang.tr_fmt("The grip is {0}", &[&g]) } else { lang.tr("Slipped the hold") });
                            state_change.push(Box::new(move |s| s.held = (g > 0).then_some((by, g))));
                        }
                        None if hit && strength + net > limit_phys => {
                            x.applied = note(lang.tr_fmt("Held (grip {0})", &[&net]));
                            state_change.push(Box::new(move |s| s.held = Some((by, net))));
                        }
                        None => x.applied = note(if hit { lang.tr("Not strong enough to hold it") } else { lang.tr("Slipped away") }),
                    },
                    (Some("touch"), _) => x.applied = note(if hit { lang.tr("Touched") } else { lang.tr("Missed") }),
                    (Some("push"), _) if hit => {
                        // Out of reach, where the pusher wants: straight away from it.
                        let (dx, dy) = (t.o.x - a.o.x, t.o.y - a.o.y);
                        let len = (dx * dx + dy * dy).sqrt().max(0.01);
                        let step = 2.5 - len.min(2.5);
                        if step > 0.0 {
                            out.cmds.push(SceneCmd::Translate { ids: vec![t.o.id], dx: dx / len * step, dy: dy / len * step });
                        }
                        x.applied = note(lang.tr("Pushed out of reach"));
                    }
                    (_, Some(tactics::Does::DirtyTrick(n))) if hit => {
                        x.applied = note(lang.tr_fmt("Dirty trick: −{0} on its next action", &[&n]));
                        let label = lang.tr("Dirty trick");
                        state_change.push(Box::new(move |s| s.marks.push(chummer_core::combat::Mark { label, dice: -n, next: true, until: turn.max(1) + 1, cite: "SR5 p. 195".into() })));
                    }
                    (_, Some(tactics::Does::BlastOutOfHands)) if hit => x.applied = note(lang.tr_fmt("Its weapon flies {0} m away", &[&(net - 1).max(0)])),
                    (_, Some(tactics::Does::KnockDown)) if hit && strength + net > limit_phys => {
                        x.applied = note(lang.tr("Knocked down"));
                        state_change.push(Box::new(|s| s.prone = true));
                    }
                    (_, Some(tactics::Does::KnockDown)) if hit => x.applied = note(lang.tr("It kept its feet")),
                    _ => {}
                }
            } else if hit {
                if let Some(tactics::Does::ShakeUp(n)) = called.map(|c| c.does) {
                    x.target_init = n;
                    x.log.push(lang.tr_fmt("Shaken up: −{0} initiative", &[&n]));
                }
            }
            out.cmds.push(SceneCmd::PutExchange(Box::new(x)));
            out.cmds.extend(set_state(cx.scene, t.o.id, |s| {
                s.defenses += 1;
                if choice == Choice::FullDefense {
                    s.full_defense_turn = turn.max(1);
                }
                for f in state_change {
                    f(s);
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
        });
    });
}

fn step_soak(c: &mut CombatUi, ui: &mut egui::Ui, cx: &Ctx<'_>, e: &Exchange, out: &mut Out) {
    let ws = theme::ws(ui);
    let lang = cx.lang;
    let key = (e.id, Which::Soak);
    let dv = e.dv_after();
    let ap = e.ap.total();
    ui.label(RichText::new(format!("{dv}{} AP {ap:+}", if e.physical { "P" } else { "S" })).font(widgets::bold(16.0)).color(if e.physical { ws.physical } else { ws.stun })).on_hover_text(lang.tr_fmt("{0} DV + {1} net hits", &[&e.dv.total(), &e.net()]));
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
        total(ui, &f, None, lang);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let edge = sheet.map_or(0, |s| s.attr("EDG"));
            if let Some(push) = roll_button(c, ui, key, edge, &lang.tr("Resist"), lang) {
                let rec = roll(&mut c.rng, &f, None, push, &format!("{} \u{b7} {}", lang.tr("Soak"), e.target.name));
                let limit = sheet.map_or(6, |s| s.limit_physical);
                let gel = e.attack.options.iter().any(|o| o == "gel");
                let mut applied = if t.vehicle.is_some() { plan::vehicle_damage(dv, armor, rec.outcome().hits) } else { plan::damage(dv, e.physical, armor, rec.outcome().hits, limit, gel) };
                // What a called shot does on top (SR5 p. 195; Run & Gun p. 112-115).
                let mut marks: Vec<chummer_core::combat::Mark> = Vec::new();
                let mut stun_too = 0;
                let net = e.net();
                if let Some(cs) = e.called().filter(|_| applied.boxes > 0) {
                    match cs.does {
                        tactics::Does::Splitting if applied.physical => {
                            // Half Stun, half Physical; the odd box Stun.
                            stun_too = (applied.boxes + 1) / 2;
                            applied.boxes -= stun_too;
                            applied.note = lang.tr_fmt("{0}P and {1}S (split)", &[&applied.boxes, &stun_too]);
                        }
                        tactics::Does::Location | tactics::Does::Component => {
                            // One effect a net hit after the first (vehicle parts: all).
                            let n = if cs.does == tactics::Does::Component { cs.effects.len() } else { (net - 1).max(0) as usize };
                            let took: Vec<&str> = cs.effects.iter().take(n).copied().collect();
                            for fx in &took {
                                if *fx == "Knockdown" {
                                    applied.knockdown = true;
                                }
                                marks.push(chummer_core::combat::Mark { label: format!("{}: {}", lang.tr(cs.label), lang.tr(fx)), dice: 0, next: false, until: 0, cite: cs.cite.into() });
                            }
                            if !took.is_empty() {
                                applied.note.push_str(&format!(" \u{b7} {}", took.iter().map(|x| lang.tr(x)).collect::<Vec<_>>().join(", ")));
                            }
                        }
                        _ => {}
                    }
                }
                // Intercepted: stopped when the damage reaches its Body (SR5 p. 194).
                if e.attack.options.iter().any(|o| o == "intercept") && applied.boxes >= sheet.map_or(i32::MAX, |s| s.attr("BOD")) {
                    applied.note.push_str(&format!(" \u{b7} {}", lang.tr("stopped")));
                }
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
                // Or into the critter: half, or dumpshock when it goes down.
                if let (Some((ch, s)), None, Some(ride)) = (found, t.vehicle, t.member.and_then(|m| cx.sheets.ride(m))) {
                    let (filled, max) = if applied.physical { (ch.physical_cm_filled, s.physical_cm) } else { (ch.stun_cm_filled, s.stun_cm) };
                    if let Some(fb) = chummer_core::play::rigging::biofeedback(ride.mode, applied.boxes + stun_too) {
                        x.feedback = Some(if filled + applied.boxes >= max { (chummer_core::play::rigging::DUMPSHOCK_DV, fb.1) } else { fb });
                        x.stage = Stage::Feedback;
                    }
                }
                if let Some(m) = t.member {
                    if applied.boxes > 0 {
                        out.effects.push(Effect::Damage { member: m.to_owned(), vehicle: t.vehicle.map(str::to_owned), boxes: applied.boxes, physical: applied.physical });
                    }
                    if stun_too > 0 {
                        out.effects.push(Effect::Damage { member: m.to_owned(), vehicle: None, boxes: stun_too, physical: false });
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
                    s.marks.extend(marks);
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
    // Jumped into a critter: the rigger's, not the critter's.
    let member = cx.sheets.ride(member).filter(|_| t.vehicle.is_none()).map_or(member, |r| r.rigger.as_str());
    let Some((ch, sheet)) = cx.sheets.sheet(member) else { return };
    let mut f = edited(c, key, plan::feedback_pool(ch, sheet));
    formula(c, ui, key, &mut f, lang);
    ui.horizontal(|ui| {
        total(ui, &f, None, lang);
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
