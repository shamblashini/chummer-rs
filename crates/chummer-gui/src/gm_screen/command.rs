//! The chat's commands on screen: the strip of blocks above the composer
//! while one is typed (what each argument is, what may go there, what
//! will be rolled) and the help window. Both draw the grammar's table
//! (`chummer_core::chat_command`), as docs/design/chat-commands.md says.
//!
//! [`Cast`] is who can roll here: the owner of a chat (the GM screen, a
//! character's page, a joined campaign) names them, and the strip's
//! preview and the roll itself come from the same [`Cast::orders`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use chummer_core::calc::Sheet;
use chummer_core::character::Character;
use chummer_core::chat_command::{self as cc, Arg, ArgSpec, Cmd, CommandSpec, Known, Problem, Read, Ready, Suggestion, Values, What};
use chummer_core::lang::Language;
use chummer_core::roll_targets::{self, How, RollTarget};
use chummer_sync::msg::RollAsk;
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

use crate::theme::{self, WsPalette};
use crate::workspace::widgets::{self, Role};
use crate::workspace::{dialog, icons};

// ----- who can roll -----

/// What each character can roll, kept while it does not change (its
/// revision, the list).
pub(crate) type TargetCache = Rc<RefCell<HashMap<String, (u64, Rc<Vec<RollTarget>>)>>>;

/// A character that can roll here.
pub(crate) struct Actor<'a> {
    pub name: String,
    pub ch: &'a Character,
    pub sheet: &'a Sheet,
    /// Changes with the character.
    pub rev: u64,
    /// Its Edge: the rating, and the points left.
    pub edge: (u32, u32),
    /// A player's character: `@everyone` in `/ask`.
    pub played: bool,
    /// Its player is in the campaign: `/ask` sends them a card (else the
    /// GM's app rolls).
    pub asked: bool,
}

/// Everyone who can roll in a chat.
#[derive(Default)]
pub(crate) struct Cast<'a> {
    pub actors: Vec<Actor<'a>>,
    /// Who rolls when nobody is named: your character, or the GM's
    /// selected one.
    pub own: Option<String>,
    /// Those in the encounter: `@everyone` in `/r`.
    pub fighting: Vec<String>,
    pub cache: TargetCache,
}

/// One character's roll, ready.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Order {
    /// Who rolls; `None`: just dice.
    pub who: Option<String>,
    /// What of the sheet ([`RollTarget::key`]); empty: just dice.
    pub key: String,
    pub ready: Ready,
}

/// What the character `name` can roll, worked out once for each `rev`.
pub(crate) fn cached(cache: &TargetCache, name: &str, rev: u64, ch: &chummer_core::character::Character, sheet: &chummer_core::calc::Sheet) -> Rc<Vec<RollTarget>> {
    if let Some((r, list)) = cache.borrow().get(name) {
        if *r == rev {
            return list.clone();
        }
    }
    let list = Rc::new(roll_targets::targets(ch, sheet));
    cache.borrow_mut().insert(name.to_owned(), (rev, list.clone()));
    list
}

impl Cast<'_> {
    pub fn actor(&self, name: &str) -> Option<&Actor<'_>> {
        self.actors.iter().find(|a| a.name.eq_ignore_ascii_case(name))
    }

    fn list(&self, a: &Actor) -> Rc<Vec<RollTarget>> {
        cached(&self.cache, &a.name, a.rev, a.ch, a.sheet)
    }

    /// The characters a command names; `/r @everyone` the encounter's,
    /// `/ask @everyone` the players'.
    pub fn who(&self, cmd: Cmd, named: &[String]) -> Vec<String> {
        if !named.iter().any(|n| n == cc::EVERYONE) {
            return if named.is_empty() { self.own.iter().cloned().collect() } else { named.to_vec() };
        }
        if cmd == Cmd::Roll && !self.fighting.is_empty() {
            return self.fighting.clone();
        }
        self.actors.iter().filter(|a| a.played).map(|a| a.name.clone()).collect()
    }

    /// What `named` can roll (nobody named: the one who rolls then).
    pub fn targets(&self, named: &[String]) -> Rc<Vec<RollTarget>> {
        let everyone = named.iter().any(|n| n == cc::EVERYONE);
        let some: Vec<&Actor> = match (named.is_empty(), &self.own) {
            (true, Some(own)) => self.actor(own).into_iter().collect(),
            (true, None) => self.actors.iter().collect(),
            _ => self.actors.iter().filter(|a| everyone || named.iter().any(|n| n.eq_ignore_ascii_case(&a.name))).collect(),
        };
        match some.as_slice() {
            [] if self.actors.is_empty() => Rc::default(),
            [] => Rc::new(roll_targets::common()),
            [a] => self.list(a),
            many => {
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for a in many {
                    for t in self.list(a).iter() {
                        // (Two characters' same gun is one choice.)
                        if seen.insert(t.label.to_lowercase()) {
                            out.push(t.clone());
                        }
                    }
                }
                Rc::new(out)
            }
        }
    }

    fn order(&self, v: &Values, name: Option<&str>) -> Option<Order> {
        let key = match &v.what {
            Some(What::Target { key, .. }) => key.clone(),
            _ => String::new(),
        };
        let actor = name.and_then(|n| self.actor(n));
        let ready = match actor {
            Some(a) => v.ready(Some((a.ch, a.sheet, &self.list(a))))?,
            None => v.ready(None)?,
        };
        // (A weapon's key is another character's: the found target's.)
        let key = match (actor, &v.what) {
            (Some(a), Some(What::Target { label, .. })) => roll_targets::find_any(&self.list(a), &key, label).key,
            _ => key,
        };
        Some(Order { who: actor.map(|a| a.name.clone()), key, ready })
    }

    /// The rolls a command comes to, one per character. Plain dice need
    /// nobody (and are `named`'s when someone is).
    pub fn orders(&self, cmd: Cmd, v: &Values) -> Vec<Order> {
        let plain = matches!(v.what, Some(What::Pool(_)));
        if plain && v.who.is_empty() {
            return self.order(v, self.own.as_deref().filter(|_| v.edge)).into_iter().collect();
        }
        self.who(cmd, &v.who).iter().filter_map(|n| self.order(v, Some(n))).collect()
    }

    /// An order for `name` alone (an answer to a request).
    pub fn answer(&self, name: &str, ask: &RollAsk) -> Option<Order> {
        self.order(&asked(ask), Some(name))
    }

    /// The first named without Edge left, when the command spends it.
    fn no_edge(&self, cmd: Cmd, v: &Values) -> Option<&Actor<'_>> {
        v.edge.then(|| self.who(cmd, &v.who).iter().filter_map(|n| self.actor(n)).find(|a| a.edge.1 == 0)).flatten()
    }
}

/// A request's roll as a command's values (its note is the card's).
fn asked(ask: &RollAsk) -> Values {
    Values {
        what: Some(What::Target { key: ask.key.clone(), label: ask.label.clone(), how: How::Pool }),
        damage: ask.damage,
        bonus: ask.modifier,
        threshold: ask.threshold,
        limit: ask.limit,
        ..Default::default()
    }
}

/// `/ask`: the request to send (its characters the sender's to fill in).
pub(crate) fn request(v: &Values) -> Option<RollAsk> {
    let Some(What::Target { key, label, .. }) = &v.what else { return None };
    Some(RollAsk { characters: Vec::new(), key: key.clone(), label: label.clone(), modifier: v.bonus, note: v.note.clone(), threshold: v.threshold, limit: v.limit, damage: v.damage })
}

/// "8P AP −4".
pub(crate) fn damage_text(dv: i32, physical: bool, ap: i32) -> String {
    let ap = if ap == 0 { String::new() } else { format!(" AP {ap:+}").replace('-', "\u{2212}") };
    format!("{dv}{}{ap}", if physical { "P" } else { "S" })
}

// ----- blocks -----

/// A muted colour of its own per kind of argument, turned from the
/// theme's primary; a block always has its caption too.
fn tint(ws: &WsPalette, arg: Option<Arg>) -> Color32 {
    let turn = match arg {
        None | Some(Arg::Note | Arg::Text) => return ws.muted,
        Some(Arg::What) => 0.0,
        Some(Arg::Who | Arg::Member) => -0.14,
        Some(Arg::Damage) => 0.30,
        Some(Arg::Bonus) => -0.24,
        Some(Arg::Threshold) => 0.44,
        Some(Arg::Limit) => 0.14,
        Some(Arg::Edge) => 0.52,
    };
    // (Hsva is in linear light: 0.2 is a mid tone.)
    let c = egui::ecolor::Hsva::from(ws.primary);
    let dark = egui::ecolor::Hsva::from(ws.ground).v < 0.5;
    egui::ecolor::Hsva::new((c.h + turn).rem_euclid(1.0), if dark { 0.42 } else { 0.8 }, if dark { 0.86 } else { 0.2 }, 1.0).into()
}

/// How a block stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stand {
    /// Written.
    Filled,
    /// Taken as given (your character, the selected one).
    Given,
    /// Needed, not there yet.
    Needed,
    /// May be added.
    Open,
    /// Written wrong.
    Wrong,
}

struct BlockLook {
    arg: Option<Arg>,
    caption: String,
    value: String,
    stand: Stand,
    /// The cursor is on it.
    active: bool,
    tip: String,
}

/// A block's height: the caption over the value.
const BLOCK_H: f32 = 36.0;
/// The widest a block gets; its value is cut, whole on hover.
const BLOCK_MAX: f32 = 168.0;

fn block_fonts() -> (egui::FontId, egui::FontId) {
    (egui::FontId::proportional(10.5), widgets::font(Role::Body))
}

fn block_width(ui: &egui::Ui, b: &BlockLook) -> f32 {
    let (small, body) = block_fonts();
    let w = widgets::text_width(ui, &b.caption, &small).max(widgets::text_width(ui, &b.value, &body));
    (w + 16.0).ceil().clamp(36.0, BLOCK_MAX)
}

fn paint_block(ui: &egui::Ui, rect: Rect, b: &BlockLook, hovered: bool) {
    let ws = theme::ws(ui);
    let c = tint(&ws, b.arg);
    let (fill, stroke) = match b.stand {
        Stand::Wrong => (ws.error.gamma_multiply(0.12), Stroke::new(1.0_f32, ws.error)),
        Stand::Filled => (c.gamma_multiply(if hovered { 0.28 } else { 0.20 }), Stroke::new(1.0_f32, c.gamma_multiply(0.45))),
        Stand::Given | Stand::Needed => (c.gamma_multiply(if hovered { 0.16 } else { 0.08 }), Stroke::new(1.0_f32, c.gamma_multiply(0.45))),
        Stand::Open => (if hovered { ws.hover } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, ws.divider)),
    };
    let stroke = if b.active && b.stand != Stand::Wrong { Stroke::new(1.5_f32, c) } else { stroke };
    let (caption, value) = match b.stand {
        Stand::Open => (ws.muted, ws.muted),
        Stand::Wrong => (ws.error, ws.text),
        Stand::Needed => (c, ws.muted),
        _ => (c, ws.text),
    };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
    let (small, body) = block_fonts();
    let room = rect.width() - 16.0;
    p.text(rect.left_top() + egui::vec2(8.0, 4.0), egui::Align2::LEFT_TOP, widgets::fit_text(ui, &b.caption, &small, room), small, caption);
    p.text(rect.left_bottom() + egui::vec2(8.0, -4.0), egui::Align2::LEFT_BOTTOM, widgets::fit_text(ui, &b.value, &body, room), body, value);
}

/// The blocks in rows, all one height, 4 apart; the one clicked.
fn blocks_ui(ui: &mut egui::Ui, blocks: &[BlockLook], click: bool) -> Option<usize> {
    let room = ui.available_width().floor();
    let mut at = egui::vec2(0.0, 0.0);
    let mut places = Vec::new();
    for b in blocks {
        let w = block_width(ui, b).min(room);
        if at.x > 0.0 && at.x + w > room {
            at = egui::vec2(0.0, at.y + BLOCK_H + 4.0);
        }
        places.push(Rect::from_min_size(at.to_pos2(), Vec2::new(w, BLOCK_H)));
        at.x += w + 4.0;
    }
    let (all, _) = ui.allocate_exact_size(egui::vec2(room, at.y + BLOCK_H), Sense::hover());
    let mut clicked = None;
    for (i, (b, r)) in blocks.iter().zip(places).enumerate() {
        let r = r.translate(all.min.to_vec2());
        let resp = ui.interact(r, ui.id().with(("command_block", i)), if click { Sense::click() } else { Sense::hover() });
        paint_block(ui, r, b, click && resp.hovered());
        let resp = if click { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
        let resp = if b.tip.is_empty() { resp } else { resp.on_hover_text(&b.tip) };
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

fn caption_of(spec: &CommandSpec, arg: Arg, lang: &Language) -> String {
    spec.args.iter().find(|a| a.arg == arg).map(|a| lang.tr(a.name)).unwrap_or_default()
}

pub(crate) fn problem_text(p: &Problem, lang: &Language) -> String {
    lang.tr_fmt(p.text, &[&p.about])
}

// ----- the strip -----

/// Everything the strip is drawn from.
pub(crate) struct Strip<'a> {
    pub text: &'a str,
    pub read: &'a Read,
    pub known: &'a Known<'a>,
    pub cast: &'a Cast<'a>,
    pub suggestions: &'a [Suggestion],
    /// The suggestion highlighted.
    pub pick: usize,
    /// It moved by key: scroll to it.
    pub scroll: bool,
    /// The cursor's place (bytes).
    pub cursor: usize,
    /// What Enter puts in the text instead of sending it.
    pub takes: Option<&'a str>,
    /// Enter was refused: what is missing shows as wrong.
    pub refused: bool,
    pub lang: &'a Language,
}

/// What a click in the strip does to the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StripDo {
    /// Take this suggestion.
    Take(usize),
    /// Put the cursor over this part of the text.
    Select(Range<usize>),
    /// Add this at the end and select that part of it.
    Add(String, Range<usize>),
    /// The help window, on this command.
    Help(Cmd),
}

/// What adding an argument writes, and the part of it to type over.
fn starter(arg: Arg) -> (&'static str, Range<usize>) {
    match arg {
        Arg::Who | Arg::Member => ("@", 1..1),
        Arg::Damage => ("8P -4", 0..5),
        Arg::Bonus => ("+2", 0..2),
        Arg::Threshold => ("t2", 1..2),
        Arg::Limit => ("l6", 1..2),
        Arg::Edge => ("edge", 4..4),
        Arg::Note => ("\"\"", 1..1),
        Arg::What | Arg::Text => ("", 0..0),
    }
}

impl Strip<'_> {
    /// The blocks of the line, and what a click on each does.
    fn blocks(&self) -> Vec<(BlockLook, StripDo)> {
        let lang = self.lang;
        let mut out = Vec::new();
        let line = match self.read {
            Read::Message => return out,
            Read::Name { head, .. } => {
                let typed = self.text[head.clone()].to_owned();
                out.push((BlockLook { arg: None, caption: lang.tr("command"), value: typed, stand: if self.suggestions.is_empty() { Stand::Wrong } else { Stand::Needed }, active: true, tip: String::new() }, StripDo::Select(head.clone())));
                return out;
            }
            Read::Command(l) => l,
        };
        let focus = cc::focus(self.text, line, self.cursor);
        out.push((BlockLook { arg: None, caption: lang.tr("command"), value: format!("/{}", line.spec.name), stand: Stand::Filled, active: false, tip: lang.tr(line.spec.help) }, StripDo::Help(line.spec.cmd)));
        for (i, b) in line.blocks.iter().enumerate() {
            let active = focus.block == Some(i);
            // Still being typed with something to take: not wrong yet.
            let stand = match &b.problem {
                Some(_) if active && !self.suggestions.is_empty() => Stand::Needed,
                Some(_) => Stand::Wrong,
                None => Stand::Filled,
            };
            let value = if b.value.is_empty() { "\u{2026}".to_owned() } else { b.value.clone() };
            let tip = match &b.problem {
                Some(p) if stand == Stand::Wrong => problem_text(p, lang),
                _ => b.value.clone(),
            };
            out.push((BlockLook { arg: Some(b.arg), caption: caption_of(line.spec, b.arg, lang), value, stand, active, tip }, StripDo::Select(b.span.clone())));
        }
        for a in line.open() {
            let missing = line.missing.as_ref().is_some_and(|m| m.0 == a.arg);
            let active = focus.block.is_none() && focus.arg == Some(a.arg);
            let (text, sel) = starter(a.arg);
            let act = StripDo::Add(text.to_owned(), sel);
            if a.arg == Arg::Who && !missing && line.spec.cmd == Cmd::Roll {
                // Who rolls when nobody is named (not plain dice).
                if let Some(own) = self.cast.own.as_ref().filter(|_| !matches!(line.values.what, Some(What::Pool(_)))) {
                    let tip = if self.known.gm { lang.tr("The character you have selected; click to name another") } else { lang.tr("Your character") };
                    out.push((BlockLook { arg: Some(a.arg), caption: lang.tr(a.name), value: own.clone(), stand: Stand::Given, active, tip }, act));
                    continue;
                }
            }
            if missing {
                out.push((BlockLook { arg: Some(a.arg), caption: lang.tr(a.name), value: "\u{2026}".into(), stand: if self.refused { Stand::Wrong } else { Stand::Needed }, active, tip: lang.tr(a.help) }, act));
                continue;
            }
            // Edge only with some left to spend.
            if a.arg == Arg::Edge && self.cast.who(line.spec.cmd, &line.values.who).iter().filter_map(|n| self.cast.actor(n)).any(|x| x.edge.1 == 0) {
                continue;
            }
            out.push((BlockLook { arg: Some(a.arg), caption: lang.tr(a.name), value: a.example.into(), stand: Stand::Open, active, tip: lang.tr(a.help) }, act));
            // A plain pool holds no wounds yet: they are a bonus to add.
            let modifier = self.cast.own.as_ref().and_then(|o| self.cast.actor(o)).map_or(0, |x| x.sheet.dice_modifier());
            if a.arg == Arg::Bonus && modifier < 0 && matches!(line.values.what, Some(What::Pool(_))) {
                let text = modifier.to_string();
                let end = text.len();
                out.push((BlockLook { arg: Some(Arg::Bonus), caption: lang.tr("wounds"), value: text.clone(), stand: Stand::Open, active: false, tip: lang.tr("Your wounds and sustained spells, on this pool (SR5 p. 169, p. 281); a skill's or a quick roll's pool holds them already") }, StripDo::Add(text, end..end)));
            }
        }
        out
    }

    /// The argument the cursor is on, for the line that explains it.
    fn explained(&self) -> Option<(String, String, Option<Arg>)> {
        let lang = self.lang;
        match self.read {
            Read::Message => None,
            Read::Name { .. } => Some((lang.tr("command"), lang.tr("What to do: roll, ask for a roll, whisper\u{2026}"), None)),
            Read::Command(l) => {
                let f = cc::focus(self.text, l, self.cursor);
                let spec: Option<&ArgSpec> = f.arg.and_then(|a| l.spec.args.iter().find(|s| s.arg == a));
                Some(match spec {
                    Some(a) => (lang.tr(a.name), lang.tr(a.help), Some(a.arg)),
                    None => (lang.tr(l.spec.title), lang.tr(l.spec.help), None),
                })
            }
        }
    }

    /// What Enter will do, or what is wrong.
    fn outcome(&self) -> (bool, String) {
        match self.takes {
            Some(t) => (true, self.lang.tr_fmt("Enter takes {0}", &[&t])),
            None => outcome(self.read, self.cast, self.lang),
        }
    }

    /// Each roll in words, a line each, when there are several.
    fn each(&self) -> Option<String> {
        let line = self.read.line().filter(|_| self.takes.is_none())?;
        let v = &line.values;
        let orders = match line.spec.cmd {
            Cmd::Roll => self.cast.orders(Cmd::Roll, v),
            _ => return None,
        };
        let text = |o: &Order| {
            let edge = o.who.as_ref().and_then(|w| self.cast.actor(w)).map(|a| a.edge.0);
            format!("{}: {}", o.who.as_deref().unwrap_or_default(), order_text(o, edge, self.lang))
        };
        (orders.len() > 1).then(|| orders.iter().map(text).collect::<Vec<_>>().join("\n"))
    }
}

/// One order as words: "14 dice, limit 7", "11 + 2d6", "18 dice against 8P".
fn order_text(o: &Order, edge: Option<u32>, lang: &Language) -> String {
    let r = &o.ready;
    if let Some(score) = r.initiative {
        return format!("{score} + {}d6", r.pool);
    }
    let mut t = widgets::count(lang, i64::from(r.pool), "{0} die", "{0} dice");
    if let Some(e) = edge.filter(|_| r.edge) {
        t = lang.tr_fmt("{0} + {1} Edge dice, no limit", &[&r.pool, &e]);
    } else if let Some(l) = r.limit {
        t = format!("{t}, {}", lang.tr_fmt("limit {0}", &[&l]));
    }
    if let Some(n) = chummer_core::dice::label_threshold(&r.label) {
        t = format!("{t}, {}", lang.tr_fmt("threshold {0}", &[&n]));
    }
    if let Some(s) = r.soak {
        t = lang.tr_fmt("{0} against {1}", &[&t, &damage_text(s.dv, s.physical, s.ap)]);
    }
    t
}

/// The rolls of several characters as one: "3 characters: 5 to 8 dice,
/// threshold 2" (the strip has each on hover).
fn orders_text(orders: &[Order], lang: &Language) -> String {
    let who = lang.tr_fmt("{0} characters", &[&orders.len()]);
    let first = &orders[0].ready;
    let range = |of: &dyn Fn(&Order) -> i64| (orders.iter().map(of).min().unwrap_or(0), orders.iter().map(of).max().unwrap_or(0));
    if first.initiative.is_some() {
        let (a, b) = range(&|o| i64::from(o.ready.initiative.unwrap_or(0)));
        let base = if a == b { a.to_string() } else { lang.tr_fmt("{0} to {1}", &[&a, &b]) };
        return lang.tr_fmt("{0}: {1} and their dice", &[&who, &base]);
    }
    let (a, b) = range(&|o| i64::from(o.ready.pool));
    let mut t = if a == b { widgets::count(lang, a, "{0} die", "{0} dice") } else { lang.tr_fmt("{0} to {1} dice", &[&a, &b]) };
    if first.edge {
        t = format!("{t}, {}", lang.tr("with Edge"));
    } else if let Some(l) = first.limit.filter(|_| orders.iter().all(|o| o.ready.limit == first.limit)) {
        t = format!("{t}, {}", lang.tr_fmt("limit {0}", &[&l]));
    }
    if let Some(n) = chummer_core::dice::label_threshold(&first.label) {
        t = format!("{t}, {}", lang.tr_fmt("threshold {0}", &[&n]));
    }
    if let Some(s) = first.soak {
        t = lang.tr_fmt("{0} against {1}", &[&t, &damage_text(s.dv, s.physical, s.ap)]);
    }
    format!("{who}: {t}")
}

/// What Enter will do (true), or what keeps it from it (false).
pub(crate) fn outcome(read: &Read, cast: &Cast, lang: &Language) -> (bool, String) {
    let line = match read {
        Read::Message => return (true, String::new()),
        Read::Name { problem, .. } => return (false, problem_text(problem, lang)),
        Read::Command(l) => l,
    };
    if let Some(p) = line.problem() {
        return (false, problem_text(p, lang));
    }
    let v = &line.values;
    if let Some(a) = cast.no_edge(line.spec.cmd, v) {
        return (false, lang.tr_fmt("{0} has no Edge left", &[&a.name]));
    }
    let text = match line.spec.cmd {
        Cmd::Roll => match &v.what {
            Some(What::Dice(e)) => lang.tr_fmt("{0}, added up", &[e]),
            Some(What::Target { key, .. }) if key == "init:physical" && v.who.iter().any(|w| w == cc::EVERYONE) => lang.tr("A new round: everyone in the encounter rolls"),
            _ => {
                let orders = cast.orders(Cmd::Roll, v);
                let [o] = orders.as_slice() else {
                    return if orders.is_empty() { (false, lang.tr("Nobody here can roll that")) } else { (true, orders_text(&orders, lang)) };
                };
                let edge = o.who.as_ref().and_then(|w| cast.actor(w)).map(|a| a.edge.0);
                match &o.who {
                    Some(w) => format!("{w}: {}", order_text(o, edge, lang)),
                    None => order_text(o, edge, lang),
                }
            }
        },
        Cmd::Ask => {
            let who = cast.who(Cmd::Ask, &v.who);
            let (asked, here): (Vec<&String>, Vec<&String>) = who.iter().partition(|n| cast.actor(n).is_some_and(|a| a.asked));
            let names = |l: &[&String]| widgets::share::names(lang, &l.iter().map(|s| s.as_str()).collect::<Vec<_>>());
            match (asked.is_empty(), here.is_empty()) {
                (true, true) => return (false, lang.tr("No player has a character here")),
                (false, true) => lang.tr_fmt("A Roll card for {0}", &[&names(&asked)]),
                (true, false) => lang.tr_fmt("{0}: rolled here at once, no player is asked", &[&names(&here)]),
                (false, false) => lang.tr_fmt("A Roll card for {0}; {1} rolls here at once", &[&names(&asked), &names(&here)]),
            }
        }
        Cmd::Whisper => lang.tr_fmt("Only {0} sees it (and the GM)", &[&v.member.clone().unwrap_or_default()]),
        Cmd::ToGm => lang.tr("Only the GM sees it"),
        Cmd::Emote | Cmd::Clear | Cmd::Help => lang.tr(line.spec.help),
    };
    (true, text)
}

/// The most rows of suggestions shown at once.
const ROWS: f32 = 7.0;
const ROW_H: f32 = 24.0;

/// The strip, over the chat's lines: its bottom edge 6 above `row` (the
/// composer's row), as wide. From the field up: what Enter does, the
/// blocks, the argument explained, the suggestions; so what is next to
/// the field stays where it is while the rest comes and goes. Returns
/// its place and what was clicked.
pub(crate) fn strip_ui(ctx: &egui::Context, id: egui::Id, row: Rect, s: &Strip) -> (Rect, Option<StripDo>) {
    let ws = theme::current(ctx).ws;
    let mut todo = None;
    let width = row.width().round();
    let area = egui::Area::new(id).order(egui::Order::Foreground).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(egui::pos2(row.left().round(), (row.top() - 6.0).round())).constrain(true).fade_in(false);
    let resp = area.show(ctx, |ui| {
        let frame = egui::Frame::new()
            .fill(ws.raised)
            .stroke(Stroke::new(1.0_f32, ws.control))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(8))
            .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(70) });
        frame.show(ui, |ui| {
            // (The frame's margins and line.)
            ui.set_width(width - 18.0);
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
            if !s.suggestions.is_empty() {
                if let Some(i) = suggestions_ui(ui, s) {
                    todo = Some(StripDo::Take(i));
                }
                widgets::hline(ui, ws.divider);
            }
            if let Some((name, help, arg)) = s.explained() {
                let mut job = egui::text::LayoutJob::default();
                job.append(&name, 0.0, egui::TextFormat::simple(widgets::bold(11.5), tint(&ws, arg)));
                job.append(&help, 6.0, egui::TextFormat::simple(widgets::font(Role::Caption), ws.muted));
                ui.add(egui::Label::new(job).wrap().selectable(false));
            }
            let (looks, acts): (Vec<BlockLook>, Vec<StripDo>) = s.blocks().into_iter().unzip();
            if let Some(i) = blocks_ui(ui, &looks, true) {
                todo = acts.into_iter().nth(i);
            }
            let (ok, text) = s.outcome();
            let color = if ok { ws.text } else if s.refused { ws.error } else { ws.muted };
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 16.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(icons::icon(if ok { icons::ARROW_ELBOW_DOWN_LEFT } else { icons::INFO }, 12.0, if ok { ws.accent } else { color }));
                let r = ui.add(egui::Label::new(widgets::text(&text, Role::Caption, color)).truncate().selectable(false));
                if let Some(each) = s.each() {
                    r.on_hover_text(each);
                }
            });
        });
    });
    // Its height changed: placed again before anyone sees it.
    let h = resp.response.rect.height();
    if ctx.data_mut(|d| d.insert_temp_was(id.with("height"), h)) {
        ctx.request_discard("the command strip's height");
    }
    (resp.response.rect, todo)
}

trait InsertWas {
    /// Keep `v`; whether it was another one.
    fn insert_temp_was(&mut self, id: egui::Id, v: f32) -> bool;
}

impl InsertWas for egui::util::IdTypeMap {
    fn insert_temp_was(&mut self, id: egui::Id, v: f32) -> bool {
        let old = self.get_temp::<f32>(id);
        self.insert_temp(id, v);
        old.is_none_or(|o| (o - v).abs() > 0.5)
    }
}

fn suggestions_ui(ui: &mut egui::Ui, s: &Strip) -> Option<usize> {
    let ws = theme::ws(ui);
    let mut taken = None;
    egui::ScrollArea::vertical().id_salt("command_suggestions").max_height(ROWS * ROW_H).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, x) in s.suggestions.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
            if i == s.pick && s.scroll {
                resp.scroll_to_me(None);
            }
            if ui.is_rect_visible(rect) {
                let fill = if i == s.pick { ws.selection } else if resp.hovered() { ws.hover } else { Color32::TRANSPARENT };
                ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
                let small = egui::FontId::monospace(11.0);
                let note = if x.insert.starts_with('/') { s.lang.tr(&x.note) } else { x.note.clone() };
                let nw = widgets::text_width(ui, &note, &small);
                let body = widgets::font(Role::Body);
                let label = widgets::fit_text(ui, &x.label, &body, rect.width() - nw - 24.0);
                ui.painter().text(rect.left_center() + egui::vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, label, body, ws.text);
                ui.painter().text(rect.right_center() - egui::vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, note, small, ws.muted);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                taken = Some(i);
            }
        }
    });
    taken
}

// ----- help -----

/// The help window's state: open, and its search.
#[derive(Debug, Clone, Default)]
pub(crate) struct Help {
    pub open: bool,
    pub search: String,
}

/// Lines to try, with the names this table has.
fn examples(c: &CommandSpec, known: &Known) -> Vec<String> {
    let name = |i: usize| known.characters.get(i).map(|n| format!("@{n}"));
    let mut out: Vec<String> = c.examples.iter().map(|e| (*e).to_owned()).collect();
    match c.cmd {
        Cmd::Roll if known.gm => {
            if let (Some(a), Some(b)) = (name(0), name(1)) {
                out.insert(1.min(out.len()), format!("/r Perception {a} {b}"));
            }
        }
        Cmd::Ask => {
            if let Some(a) = name(0) {
                out.insert(0, format!("/ask {a} Perception t2"));
            }
        }
        Cmd::Whisper => out.extend(known.members.first().map(|m| format!("/w @{m} meet me outside"))),
        _ => {}
    }
    out
}

/// The help window: every command of use here as the blocks the strip
/// draws, what each argument means, and examples (one clicked goes into
/// the composer: returned).
pub(crate) fn help_ui(ctx: &egui::Context, id: egui::Id, st: &mut Help, known: &Known, lang: &Language) -> Option<String> {
    if !st.open {
        return None;
    }
    let mut picked = None;
    let mut open = true;
    dialog::window(ctx, id, &lang.tr("Chat commands"), &mut open, egui::vec2(560.0, 620.0), true, |ui| {
        let ws = theme::ws(ui);
        let w = ui.available_width();
        dialog::search(ui, &mut st.search, &lang.tr("Search commands and arguments"), w);
        ui.add_space(8.0);
        let find = st.search.trim().to_lowercase();
        let hit = |t: &str| t.to_lowercase().contains(&find);
        egui::ScrollArea::vertical().id_salt("command_help").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let mut any = false;
            for c in cc::commands(known) {
                let whole = find.is_empty() || hit(&format!("/{}", c.name)) || hit(&lang.tr(c.title)) || hit(&lang.tr(c.help));
                if !whole && !c.args.iter().any(|a| hit(&lang.tr(a.name)) || hit(&lang.tr(a.help))) {
                    continue;
                }
                any = true;
                widgets::card(&ws, None).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(widgets::text(lang.tr(c.title), Role::Title, ws.text));
                    ui.add(egui::Label::new(widgets::text(lang.tr(c.help), Role::Body, ws.muted)).wrap());
                    let mut looks = vec![BlockLook { arg: None, caption: lang.tr("command"), value: format!("/{}", c.name), stand: Stand::Filled, active: false, tip: String::new() }];
                    looks.extend(c.args.iter().map(|a| BlockLook { arg: Some(a.arg), caption: lang.tr(a.name), value: a.example.into(), stand: if a.required { Stand::Filled } else { Stand::Given }, active: false, tip: String::new() }));
                    blocks_ui(ui, &looks, false);
                    if !c.args.is_empty() {
                        arguments_ui(ui, c, lang);
                    }
                    let ex = examples(c, known);
                    if !ex.is_empty() && !c.args.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                            ui.label(widgets::text(lang.tr("Try"), Role::Caption, ws.muted));
                            for e in ex {
                                if widgets::button(ui, None, &e, widgets::Look::Secondary, 24.0).on_hover_text(lang.tr("Put it in the message field")).clicked() {
                                    picked = Some(e);
                                }
                            }
                        });
                    }
                });
            }
            if !any {
                widgets::empty_state(ui, icons::MAGNIFYING_GLASS, &lang.tr("No command matches"), &lang.tr("Try the name of an argument, like limit"));
            }
            ui.add(egui::Label::new(widgets::text(lang.tr("While you type a command: Tab or Enter takes a suggestion, the arrows choose one, Esc hides the blocks."), Role::Caption, ws.muted)).wrap());
        });
    });
    st.open = open;
    picked
}

/// A command's arguments: the name in its colour, what it means; both in
/// columns of their own.
fn arguments_ui(ui: &mut egui::Ui, c: &CommandSpec, lang: &Language) {
    let ws = theme::ws(ui);
    let font = widgets::bold(11.5);
    let col = c.args.iter().map(|a| widgets::text_width(ui, &lang.tr(a.name), &font)).fold(0.0, f32::max).ceil() + 12.0;
    for a in c.args {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(egui::vec2(col, 16.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.set_min_width(col);
                ui.label(RichText::new(lang.tr(a.name)).font(font.clone()).color(tint(&ws, Some(a.arg))));
            });
            let help = if a.required { lang.tr(a.help) } else { lang.tr_fmt("{0} (optional)", &[&lang.tr(a.help)]) };
            ui.add(egui::Label::new(widgets::text(help, Role::Caption, ws.text)).wrap());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_core::campaign::damage::Attack;

    /// The names, the selected character and `@everyone`: who rolls what.
    #[test]
    fn the_cast_rolls() {
        let Some(engine) = chummer_core::engine::Engine::load().ok() else { return };
        let load = |n: &str| Character::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures").join(n)).unwrap();
        let (a, b) = (load("Munin_Career.chum5"), load("Soma (Career).chum5"));
        let (sa, sb) = (engine.sheet(&a), engine.sheet(&b));
        let actor = |name: &str, ch, sheet, asked| Actor { name: name.into(), ch, sheet, rev: 1, edge: (3, u32::from(asked)), played: asked, asked };
        let cast = Cast { actors: vec![actor("Munin", &a, &sa, true), actor("Ganger", &b, &sb, false)], own: Some("Ganger".into()), fighting: vec!["Munin".into(), "Ganger".into()], cache: Default::default() };
        let names: Vec<String> = cast.actors.iter().map(|a| a.name.clone()).collect();
        let targets = |w: &[String]| cast.targets(w);
        let known = Known { gm: true, online: true, characters: &names, members: &[], own: cast.own.as_deref(), targets: &targets };
        let lang = Language::default();
        let line = |s: &str| cc::read(s, &known);
        let orders = |s: &str| cast.orders(line(s).line().unwrap().spec.cmd, &line(s).line().unwrap().values);
        let who = |s: &str| orders(s).into_iter().map(|o| o.who.unwrap_or_default()).collect::<Vec<_>>();
        assert_eq!(who("/r Agility"), ["Ganger"], "the selected one");
        assert_eq!(who("/r Agility @Munin @Ganger"), ["Munin", "Ganger"]);
        assert_eq!(who("/r Defense @everyone"), ["Munin", "Ganger"], "the encounter");
        assert_eq!(who("/r 12"), [""], "just dice");
        assert_eq!(cast.who(Cmd::Ask, &["everyone".into()]), ["Munin"], "the players'");
        let pool = sb.attr("AGI") + sb.dice_modifier() + 2;
        assert_eq!(orders("/r Agility +2")[0].ready.pool as i32, pool.max(0));
        let say = |s: &str| outcome(&line(s), &cast, &lang);
        assert_eq!(say("/r Agility +2"), (true, format!("Ganger: {pool} dice")));
        assert_eq!(say("/r Agility edge"), (false, "Ganger has no Edge left".into()));
        assert!(say("/r soak 8P -4 @Munin").1.ends_with("dice against 8P AP \u{2212}4"), "{:?}", say("/r soak 8P -4 @Munin"));
        assert_eq!(say("/ask @Munin Agility").1, "A Roll card for Munin");
        let two = say("/r Agility @Munin @Ganger t2").1;
        assert!(two.starts_with("2 characters: ") && two.ends_with(" dice, threshold 2"), "{two}");
        assert!(!say("/r Nonsense").0);
        // A request, answered from the character's own sheet.
        let ask = request(&line("/ask @Munin soak 8P -4 t2").line().unwrap().values).unwrap();
        assert_eq!((ask.damage, ask.threshold), (Some(Attack { dv: 8, physical: true, ap: -4 }), Some(2)));
        let o = cast.answer("Munin", &ask).unwrap();
        assert_eq!((o.ready.soak.is_some(), o.ready.pool as i32), (true, sa.attr("BOD") + (sa.armor - 4).max(0) + sa.sustain_modifier));
    }
}
