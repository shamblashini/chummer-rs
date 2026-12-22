//! The campaign chat: the GM screen's left column, and the Play screen's
//! table panel on a player's online character.
//!
//! Messages are sent as typed; commands start with `/` and are read by
//! `chummer_core::chat_command` (one table for the parser, the strip of
//! blocks above the composer and the help window; `super::command`).
//!
//! The switch next to the field sends to everyone or to the GM only
//! (private). The GM's roll requests reach only the players asked, as a
//! card with Roll buttons (public or private).

use chummer_core::chat_command::{self as cc, Cmd, Known, Read, What};
use chummer_core::dice_expr::{self, ExprRoll, Term};
use chummer_core::lang::Language;
use chummer_net::invite::Role;
use chummer_sync::msg::{Audience, ChatBody, ChatLine, RollAsk};
use chummer_sync::CharacterId;
use eframe::egui::{self, Color32, RichText};

use super::command::{self, Cast, Help, Order, Strip, StripDo};
use super::rolls::SoakDo;
use super::GmRoll;
use crate::theme;
use crate::workspace::{icons, widgets};

/// A line the app keeps itself: offline rolls, help, refusals.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LocalLine {
    pub at: i64,
    pub who: String,
    pub body: ChatBody,
}

/// The chat's composer and the lines kept locally.
#[derive(Debug, Default)]
pub(crate) struct ChatState {
    pub text: String,
    /// Send to the GM only.
    pub private: bool,
    /// Not private: send to these members only (and the GM); empty: to
    /// everyone.
    pub to: Vec<chummer_net::EndpointId>,
    pub local: Vec<LocalLine>,
    /// The autocomplete choice highlighted.
    pick: usize,
    /// Sent texts, for Up/Down.
    sent: Vec<String>,
    back: Option<usize>,
    /// The suggestion was chosen with the arrows: Enter takes it.
    picked: bool,
    /// Select this part of the text (bytes; after a completion, a click
    /// on a block), next frame.
    select: Option<std::ops::Range<usize>>,
    /// Esc hid the blocks for this text.
    hidden: Option<String>,
    /// Enter was refused for this text: what is missing shows as wrong.
    refused: Option<String>,
    /// Where the blocks were shown last frame (a click on them must not
    /// hide them first).
    strip: Option<egui::Rect>,
    /// The help window.
    help: Help,
    /// What each character can roll, kept.
    pub targets: command::TargetCache,
    /// The composer's height last frame: the lines take the rest, so the
    /// field sits at the bottom.
    composer_h: f32,
    /// `/clear`: lines up to this time fold into one line at the top
    /// (here only; nothing is deleted).
    folded_before: Option<i64>,
    /// The folded lines are shown.
    fold_open: bool,
    /// Which chat this is (a campaign), for the fold kept between
    /// sessions; `None`: not kept.
    key: Option<String>,
    /// The members last known (a frame where the session is busy has
    /// none): whispers name them.
    members: Vec<(chummer_net::EndpointId, String)>,
    /// When this chat was first shown: only soak rolls made since offer
    /// their damage (an older one may have been dealt with).
    born: i64,
    /// The soak rolls whose damage was applied here.
    applied: std::collections::BTreeSet<i64>,
    /// The players among them, last known.
    players: Vec<chummer_net::EndpointId>,
}

/// Where each chat was `/clear`ed (chat key -> time), kept between
/// sessions (eframe storage, `FOLDS_KEY`).
static FOLDS: std::sync::Mutex<Vec<(String, i64)>> = std::sync::Mutex::new(Vec::new());

/// The storage key of the folds.
pub(crate) const FOLDS_KEY: &str = "chat_folds";

fn folds() -> std::sync::MutexGuard<'static, Vec<(String, i64)>> {
    FOLDS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The folds as saved text: a line per chat, "key<TAB>time".
pub(crate) fn folds_text() -> String {
    folds().iter().map(|(k, t)| format!("{k}\t{t}")).collect::<Vec<_>>().join("\n")
}

/// Take the saved folds (at start).
pub(crate) fn load_folds(text: &str) {
    *folds() = text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(k, t)| Some((k.to_owned(), t.parse().ok()?))).collect();
}

impl ChatState {
    /// Who the composer sends to, as the chip has it.
    fn share(&self) -> widgets::Share {
        if self.private {
            widgets::Share::Gm
        } else if self.to.is_empty() {
            widgets::Share::All
        } else {
            widgets::Share::Chosen(self.to.iter().map(chummer_sync::notes::member_key).collect())
        }
    }

    /// Take the chip's choice; `members` (id, name) are those one may pick.
    fn set_share(&mut self, s: widgets::Share, members: &[(chummer_net::EndpointId, String)]) {
        match s.normal() {
            widgets::Share::Gm => (self.private, self.to) = (true, Vec::new()),
            widgets::Share::All => (self.private, self.to) = (false, Vec::new()),
            widgets::Share::Chosen(k) => (self.private, self.to) = (false, members.iter().filter(|m| k.contains(&chummer_sync::notes::member_key(&m.0))).map(|m| m.0).collect()),
        }
    }
    /// `now` (the members as the session knows them this frame), or the
    /// ones last known when the session was busy.
    pub(crate) fn members_or_known(&self, now: Vec<(chummer_net::EndpointId, String)>) -> Vec<(chummer_net::EndpointId, String)> {
        if now.is_empty() {
            self.members.clone()
        } else {
            now
        }
    }

    /// Name the chat (a campaign's): its `/clear` is kept between
    /// sessions.
    pub(crate) fn keyed(&mut self, key: String) {
        if self.key.as_deref() != Some(key.as_str()) {
            self.folded_before = folds().iter().find(|(k, _)| *k == key).map(|(_, t)| *t);
            self.fold_open = false;
            self.key = Some(key);
        }
    }
}

/// What the chat asks for (done by its owner).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ChatDo {
    Text(String),
    Expr(ExprRoll),
    /// Rolls, one per character (or just dice). `round`: a new round of
    /// the encounter's initiative instead (`/r initiative @everyone`).
    Roll { orders: Vec<Order>, round: bool },
    /// (GM) Ask the players of `characters` (by name) for a roll; `here`:
    /// those no player has, rolled at once.
    Ask { characters: Vec<String>, ask: RollAsk, here: Vec<Order> },
    /// A player answers request `seq` for `character`.
    Answer { seq: u64, character: CharacterId, ask: RollAsk, private: bool },
    /// `/w <member> <text>`: to that member only (the GM sees it too).
    Whisper { to: chummer_net::EndpointId, text: String },
    /// `/gm <text>`: to the GM only.
    ToGm(String),
    /// `/me <text>`: an emote.
    Emote(String),
    /// Spend Edge after the roll made at `at` (SR5 p. 56).
    Edge { at: i64, kind: chummer_core::dice::EdgeAfter },
    /// Put the damage the soak roll made at this time left on the
    /// character's condition monitor.
    Apply(i64),
}

/// What the chat shows and offers.
pub(crate) struct ChatCtx<'a> {
    pub lang: &'a Language,
    /// The GM's chat (roll requests, every line).
    pub gm: bool,
    /// Lines go to a server (else they stay here).
    pub online: bool,
    pub lines: &'a [ChatLine],
    /// The table's pool rolls (any order).
    pub rolls: &'a [GmRoll],
    /// Posts not taken by the server yet.
    pub pending: usize,
    /// Who can roll here, and what.
    pub cast: &'a Cast<'a>,
    /// Our own characters (a player's): requests naming them get Roll
    /// buttons.
    pub mine: Vec<(CharacterId, String)>,
    /// Whose roll an answer to a request is (id -> name).
    pub names: Vec<(CharacterId, String)>,
    /// The campaign's other members (id, name), for `/w`; empty offline.
    pub members: Vec<(chummer_net::EndpointId, String)>,
    /// The other players (not the GM), whom a message may go to.
    pub players: Vec<chummer_net::EndpointId>,
    /// The rolls (their times) whose cards offer Edge after the roll:
    /// the user's own, with Edge left (the GM: any character's).
    pub edge_ats: Vec<i64>,
    /// The soak rolls (their times) whose damage the user may apply.
    pub soaks: Vec<i64>,
}

/// The campaign's other players (not the GM), whom a message may be
/// sent to.
pub(crate) fn players(session: &chummer_sync::PlayerSession) -> Vec<chummer_net::EndpointId> {
    session.try_replica().and_then(|r| r.membership().map(|m| m.members.iter().filter(|x| x.id != m.you && x.role != Role::Gm).map(|x| x.id).collect())).unwrap_or_default()
}

/// The campaign's other members (id, name) as `session` knows them,
/// for `/w`.
pub(crate) fn members(session: &chummer_sync::PlayerSession) -> Vec<(chummer_net::EndpointId, String)> {
    session.try_replica().and_then(|r| r.membership().map(|m| m.members.iter().filter(|x| x.id != m.you && !x.name.is_empty() && !(x.role == Role::Gm && x.name == chummer_sync::hub::SERVER_NAME)).map(|x| (x.id, x.name.clone())).collect())).unwrap_or_default()
}

/// One thing the chat shows.
enum Item<'a> {
    Line(&'a ChatLine),
    Roll(&'a GmRoll),
    Local(&'a LocalLine),
}

impl Item<'_> {
    fn at(&self) -> i64 {
        match self {
            Item::Line(l) => l.at,
            Item::Roll(r) => r.at(),
            Item::Local(l) => l.at,
        }
    }
}

/// "21:01" today, "10-08 21:01" before (R12; the GM tray's too).
fn clock(at: i64) -> String {
    super::rolls::clock(at)
}

/// The chat: lines (scrolling, newest at the bottom) and the composer.
/// `height` is what it may use.
pub(crate) fn chat_ui(ui: &mut egui::Ui, st: &mut ChatState, ctx: &ChatCtx, height: f32) -> Option<ChatDo> {
    let ws = theme::ws(ui);
    let lang = ctx.lang;
    if !ctx.members.is_empty() {
        st.members.clone_from(&ctx.members);
        st.players.clone_from(&ctx.players);
    }
    if st.born == 0 {
        st.born = chummer_core::campaign::now_ms();
    }
    let members = st.members.clone();
    let (applied, born) = (st.applied.clone(), st.born);
    let mut todo = None;
    // A roll's Edge follow-up shows on the roll's card, not as one of its own.
    let mut items: Vec<Item> = ctx.lines.iter().map(Item::Line).chain(ctx.rolls.iter().filter(|r| r.rec.follow.is_none()).map(Item::Roll)).chain(st.local.iter().map(Item::Local)).collect();
    items.sort_by_key(Item::at);
    let composer = if st.composer_h > 0.0 { st.composer_h } else { 40.0 };
    egui::ScrollArea::vertical().id_salt("chat_lines").auto_shrink(false).stick_to_bottom(true).max_height((height - composer).max(80.0)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(4.0);
        if items.is_empty() {
            ui.add_space(12.0);
            let empty = if ctx.online || ctx.gm { lang.tr("Nothing said yet. Type to talk; /r 12 rolls 12 dice for hits; /help lists the commands.") } else { lang.tr("No rolls yet. Rolls made on the character's pages land here; /r 12 rolls 12 dice; /help lists the commands.") };
            ui.label(RichText::new(empty).size(11.5).color(ws.muted));
        }
        // `/clear`: the earlier lines, folded into one line at the top.
        let cut = st.folded_before.map_or(0, |t| items.iter().take_while(|it| it.at() <= t).count());
        if cut > 0 {
            let open = st.fold_open;
            let text = if open { lang.tr("Fold the earlier messages") } else { lang.tr_fmt("{0} earlier messages", &[&cut]) };
            let glyph = if open { icons::CARET_DOWN } else { icons::CARET_RIGHT };
            let r = widgets::wide_button(ui, Some(glyph), &text, widgets::Look::Secondary, 22.0);
            if r.on_hover_text(lang.tr("Cleared with /clear: the messages are kept, folded away")).clicked() {
                st.fold_open = !open;
            }
        }
        let shown = if st.fold_open { &items[..] } else { &items[cut..] };
        for (i, it) in shown.iter().enumerate() {
            if st.fold_open && cut > 0 && i == cut {
                // Where the clear was.
                ui.add_space(2.0);
                ui.separator();
            }
            match it {
                Item::Line(l) => {
                    if let Some(d) = line_ui(ui, l, ctx, &members) {
                        todo = Some(d);
                    }
                }
                Item::Roll(r) => {
                    if let Some(d) = roll_ui(ui, r, ctx, soak_state(&applied, born, ctx, r)) {
                        todo = Some(d);
                    }
                }
                Item::Local(l) => local_ui(ui, l, lang),
            }
        }
        if ctx.pending > 0 {
            ui.label(RichText::new(lang.tr_fmt("{0} sending…", &[&ctx.pending])).size(11.0).color(ws.muted));
        }
    });
    let top = ui.cursor().top();
    ui.add_space(4.0);
    if let Some(d) = composer_ui(ui, st, ctx) {
        todo = Some(d);
    }
    if let Some(ChatDo::Apply(at)) = todo {
        st.applied.insert(at);
    }
    let h = ui.min_rect().bottom() - top;
    if (h - st.composer_h).abs() > 0.5 {
        // Lay out again with the new height.
        st.composer_h = h;
        ui.ctx().request_discard("chat composer height");
    }
    todo
}

/// What the card of roll `r` offers for the damage it resisted.
fn soak_state(applied: &std::collections::BTreeSet<i64>, born: i64, ctx: &ChatCtx, r: &GmRoll) -> SoakDo {
    if applied.contains(&r.rec.at) {
        SoakDo::Applied
    } else if ctx.soaks.contains(&r.rec.at) && r.rec.at >= born {
        SoakDo::Offer
    } else {
        SoakDo::Shown
    }
}

/// A message's header (R12): the author (a "GM" badge when the name does
/// not say it), then flags and the time on the right. Caption, no bold.
fn header(ui: &mut egui::Ui, who: &str, role: Option<Role>, at: i64, to: Option<&(&str, String)>) {
    let ws = theme::ws(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if role == Some(Role::Gm) && !who.eq_ignore_ascii_case("GM") {
            ui.label(RichText::new("GM").font(widgets::bold(9.5)).color(ws.on_badge).background_color(ws.accent));
        }
        ui.add(egui::Label::new(widgets::text(who, widgets::Role::Caption, ws.text)).truncate());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let flags: Vec<(&str, String)> = to.cloned().into_iter().collect();
            widgets::card_meta(ui, &clock(at), &crate::history_ui::short_time(at), "", "", &flags);
        });
    });
}

fn bubble(ui: &mut egui::Ui, tint: Option<Color32>, add: impl FnOnce(&mut egui::Ui)) {
    let ws = theme::ws(ui);
    widgets::card(&ws, tint).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        add(ui);
    });
}

fn line_ui(ui: &mut egui::Ui, l: &ChatLine, ctx: &ChatCtx, members: &[(chummer_net::EndpointId, String)]) -> Option<ChatDo> {
    let ws = theme::ws(ui);
    let lang = ctx.lang;
    // Who it went to (R45): the chip's words, on the line.
    let names = |m: &[chummer_net::EndpointId]| {
        let n: Vec<String> = m.iter().map(|id| members.iter().find(|(x, _)| x == id).map_or_else(|| lang.tr("you"), |(_, n)| n.clone())).collect();
        widgets::share::names(lang, &n.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let to: Option<(&str, String)> = match (&l.audience, &l.body) {
        (_, ChatBody::Request(_) | ChatBody::System(_)) => None,
        (_, ChatBody::Whisper { to, .. }) => Some((icons::USER, lang.tr_fmt("To {0}", &[&names(std::slice::from_ref(to))]))),
        (Audience::Gm, _) => Some((icons::EYE_SLASH, lang.tr("To the GM"))),
        (Audience::Members(m), _) => Some((icons::USER, lang.tr_fmt("To {0}", &[&names(m)]))),
        (Audience::Everyone, _) => None,
    };
    let mut todo = None;
    match &l.body {
        ChatBody::System(t) => {
            ui.vertical_centered(|ui| {
                ui.label(widgets::text(format!("{t}, {}", clock(l.at)), widgets::Role::Caption, ws.muted));
            });
        }
        // To chosen players: tinted, and who it went to in words.
        ChatBody::Text(t) | ChatBody::Whisper { text: t, .. } if matches!(l.audience, Audience::Members(_)) || matches!(l.body, ChatBody::Whisper { .. }) => {
            bubble(ui, Some(ws.accent), |ui| {
                header(ui, &l.who, Some(l.author_role), l.at, None);
                if let Some((glyph, words)) = &to {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(icons::icon(glyph, 11.0, ws.warning));
                        ui.label(widgets::text(words, widgets::Role::Caption, ws.warning)).on_hover_text(lang.tr("Only they, the GM and the sender see it"));
                    });
                }
                ui.add(egui::Label::new(widgets::text(t, widgets::Role::Body, ws.text)).wrap());
            });
        }
        ChatBody::Text(t) => bubble(ui, None, |ui| {
            header(ui, &l.who, Some(l.author_role), l.at, to.as_ref());
            ui.add(egui::Label::new(widgets::text(t, widgets::Role::Body, ws.text)).wrap());
        }),
        ChatBody::Dice(r) => expr_card(ui, r, (l.id.origin, l.id.seq), &l.who, l.at, to.as_ref(), lang),
        ChatBody::Request(ask) => {
            todo = request_ui(ui, l, ask, ctx);
        }
        ChatBody::Whisper { .. } => {}
        ChatBody::Emote(t) => {
            emote_ui(ui, &l.who, t, l.at);
            if let Some((_, words)) = &to {
                ui.label(widgets::text(words, widgets::Role::Caption, ws.warning));
            }
        }
    }
    todo
}

/// An emote: "Anna waves", in italics, centred like the system lines.
fn emote_ui(ui: &mut egui::Ui, who: &str, text: &str, at: i64) {
    let ws = theme::ws(ui);
    ui.add(egui::Label::new(widgets::text(format!("{who} {text} ({})", clock(at)), widgets::Role::Body, ws.text).italics()).wrap());
}

/// A free roll (`/r 1d6 + 10`) as a card, laid out like a pool's: the
/// total top-left, the formula as the title (mono), the dice and the
/// breakdown, who and when top-right.
fn expr_card(ui: &mut egui::Ui, r: &ExprRoll, key: impl std::hash::Hash + Copy, who: &str, at: i64, to: Option<&(&str, String)>, lang: &Language) {
    let ws = theme::ws(ui);
    let dice: Vec<(u32, u32, bool)> = r
        .terms
        .iter()
        .flat_map(|t| match t {
            Term::Dice { rolls, sides, .. } => {
                let kept = t.kept();
                rolls.iter().enumerate().map(|(i, v)| (*v, *sides, kept.contains(&i))).collect::<Vec<_>>()
            }
            Term::Number(_) => Vec::new(),
        })
        .collect();
    let flags: Vec<(&str, String)> = to.cloned().into_iter().collect();
    widgets::card(&ws, None).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let total = r.total().to_string();
            let w = super::rolls::focal_width(ui, &total);
            ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                crate::dice_anim::result(ui, key, dice.len(), &total, 28.0, ws.text, at);
                ui.label(widgets::text(lang.tr("total"), widgets::Role::Caption, ws.muted));
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        widgets::card_meta(ui, &clock(at), &crate::history_ui::short_time(at), who, "", &flags);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&r.expr).font(egui::FontId::monospace(14.5)).color(ws.text)).truncate());
                        });
                    });
                });
                // The dice wrap within the card; the sum spelled out goes
                // under them, and only when the dice alone do not say it
                // (a modifier, dice kept or dropped, several terms). A long
                // one wraps: nothing may widen the chat.
                ui.set_max_width(ui.available_width());
                crate::dice_anim::sum_dice(ui, key, &dice, 20.0, at);
                let plain = matches!(r.terms.as_slice(), [t @ Term::Dice { rolls, .. }] if t.kept().len() == rolls.len());
                if !plain {
                    ui.add(egui::Label::new(RichText::new(r.breakdown()).font(egui::FontId::monospace(11.0)).color(ws.muted)).wrap());
                }
            });
        });
    });
}

/// A roll's card; in its last row, the Edge spent after it, or the Edge
/// it can still take.
fn roll_ui(ui: &mut egui::Ui, r: &GmRoll, ctx: &ChatCtx, soak: SoakDo) -> Option<ChatDo> {
    let lang = ctx.lang;
    let follow = ctx.rolls.iter().find(|f| f.rec.follow.as_ref().is_some_and(|x| x.of == r.rec.at) && f.who == r.who);
    let mut todo = None;
    let can = follow.is_none() && ctx.edge_ats.contains(&r.rec.at) && r.rec.takes_edge_after() && soak != SoakDo::Applied;
    let mut foot = |ui: &mut egui::Ui| {
        if let Some(f) = follow {
            edge_spent(ui, lang, r, f);
        } else if let Some(kind) = edge_buttons(ui, lang, r.rec.misses()) {
            todo = Some(ChatDo::Edge { at: r.rec.at, kind });
        }
    };
    let foot: Option<&mut dyn FnMut(&mut egui::Ui)> = if can || follow.is_some() { Some(&mut foot) } else { None };
    if super::rolls::roll_card(ui, lang, r, false, follow, soak, foot) {
        todo = Some(ChatDo::Apply(r.rec.at));
    }
    todo
}

/// The Edge spent after roll `r` (`f`): what was rolled and the hits now.
fn edge_spent(ui: &mut egui::Ui, lang: &Language, r: &GmRoll, f: &GmRoll) {
    use chummer_core::dice::EdgeAfter;
    let ws = theme::ws(ui);
    let (what, tip) = match f.rec.follow.as_ref().map(|x| x.kind) {
        Some(EdgeAfter::SecondChance) => (lang.tr("Second Chance"), lang.tr("1 Edge: the misses rolled again; the limit counts, a glitch stays (SR5 p. 56)")),
        _ => (lang.tr("Push the Limit"), lang.tr("1 Edge: Edge dice added after the roll, 6s explode, no limit (SR5 p. 56)")),
    };
    let (before, now) = (r.roll.hits, r.rec.with_follow(&f.rec).hits);
    ui.label(icons::icon(icons::LIGHTNING, 13.0, ws.accent)).on_hover_text(&tip);
    ui.label(widgets::text(format!("{what} ({})", lang.tr("1 Edge")), widgets::Role::Caption, ws.accent)).on_hover_text(&tip);
    crate::dice_anim::sr_dice(ui, ("edge-after", f.rec.at, f.rec.dice.len()), &f.rec.dice, 16.0, f.at(), true);
    let hits = if now == 1 { lang.tr("hit") } else { lang.tr("hits") };
    ui.label(RichText::new(format!("{before} \u{2192} {now} {hits}")).font(widgets::bold(12.5)).color(ws.text));
}

/// The Edge a roll can still take, in its card's last row: two buttons,
/// or one with both behind it where they do not fit beside the rule chip.
fn edge_buttons(ui: &mut egui::Ui, lang: &Language, misses: u32) -> Option<chummer_core::dice::EdgeAfter> {
    use chummer_core::dice::EdgeAfter;
    const H: f32 = 22.0;
    let acts = [
        (EdgeAfter::SecondChance, icons::ARROWS_CLOCKWISE, lang.tr("Second Chance"), lang.tr_fmt("Spend 1 Edge: roll the {0} misses again (no Rule of Six; the limit counts, a glitch stays; SR5 p. 56)", &[&misses]), misses > 0),
        (EdgeAfter::PushTheLimit, icons::LIGHTNING, lang.tr("Push the Limit"), lang.tr("Spend 1 Edge: roll your Edge in dice more, 6s explode, no limit (SR5 p. 56)"), true),
    ];
    let mut out = None;
    let need: f32 = acts.iter().map(|a| widgets::button_width(ui, Some(a.1), &a.2, H)).sum::<f32>() + ui.spacing().item_spacing.x;
    if need <= ui.available_size_before_wrap().x + 0.5 {
        for (kind, glyph, text, tip, on) in &acts {
            if ui.add_enabled_ui(*on, |ui| widgets::button(ui, Some(glyph), text, widgets::Look::Secondary, H)).inner.on_hover_text(tip).clicked() {
                out = Some(*kind);
            }
        }
        return out;
    }
    let r = widgets::button(ui, Some(icons::LIGHTNING), &lang.tr("Spend Edge"), widgets::Look::Secondary, H).on_hover_text(lang.tr("Second Chance or Push the Limit, after the roll"));
    egui::Popup::menu(&r).show(|ui| {
        for (kind, glyph, text, tip, on) in &acts {
            if ui.add_enabled(*on, egui::Button::new(format!("{glyph}  {text}"))).on_hover_text(tip).clicked() {
                out = Some(*kind);
                ui.close();
            }
        }
    });
    out
}

fn local_ui(ui: &mut egui::Ui, l: &LocalLine, lang: &Language) {
    let ws = theme::ws(ui);
    match &l.body {
        ChatBody::System(t) => {
            ui.add(egui::Label::new(widgets::text(t, widgets::Role::Caption, ws.muted)).wrap());
        }
        ChatBody::Text(t) => bubble(ui, None, |ui| {
            header(ui, &l.who, None, l.at, None);
            ui.add(egui::Label::new(widgets::text(t, widgets::Role::Body, ws.text)).wrap());
        }),
        ChatBody::Dice(r) => expr_card(ui, r, ("local", l.at), &l.who, l.at, None, lang),
        ChatBody::Emote(t) => emote_ui(ui, &l.who, t, l.at),
        ChatBody::Request(_) | ChatBody::Whisper { .. } => {}
    }
}

/// A roll request: who must roll what, the answers so far, and (for the
/// players asked) Roll buttons.
/// A GM's roll request (docs/design/ui-guidelines.md 4.2): the roll type
/// (Title) with the GM and time; who was asked; the GM's note; then a
/// row per character: Roll (yours), the result (answered) or waiting.
/// Tinted only while you still have to roll.
fn request_ui(ui: &mut egui::Ui, l: &ChatLine, ask: &RollAsk, ctx: &ChatCtx) -> Option<ChatDo> {
    let ws = theme::ws(ui);
    let lang = ctx.lang;
    let mut todo = None;
    let answers: Vec<&GmRoll> = ctx.rolls.iter().filter(|r| r.request == Some(l.seq)).collect();
    // The characters this member knows (never an id), in the order asked.
    let asked: Vec<(CharacterId, String)> = ask.characters.iter().filter_map(|c| ctx.names.iter().find(|(id, _)| id == c).cloned()).collect();
    let answered = |name: &str| answers.iter().find(|r| r.who == name).copied();
    let to_roll = ctx.mine.iter().any(|(id, n)| ask.characters.contains(id) && answered(n).is_none());
    bubble(ui, to_roll.then_some(ws.accent), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(icons::icon(icons::DICE_FIVE, 15.0, ws.accent)).on_hover_text(lang.tr("A roll the GM asks for"));
            let title = if ask.modifier != 0 { format!("{} {:+}", ask.label, ask.modifier) } else { ask.label.clone() };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::card_meta(ui, &clock(l.at), &crate::history_ui::short_time(l.at), &l.who, "", &[]);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::text(title, widgets::Role::Title, ws.text)).truncate());
                });
            });
        });
        // What the test asks beyond the pool.
        let terms: Vec<String> = [ask.damage.map(|a| lang.tr_fmt("against {0}", &[&command::damage_text(a.dv, a.physical, a.ap)])), ask.threshold.map(|t| lang.tr_fmt("threshold {0}", &[&t])), ask.limit.map(|l| lang.tr_fmt("limit {0}", &[&l]))].into_iter().flatten().collect();
        if !terms.is_empty() {
            ui.label(widgets::text(terms.join(", "), widgets::Role::Caption, ws.muted));
        }
        if !ask.note.is_empty() {
            ui.add(egui::Label::new(widgets::text(&ask.note, widgets::Role::Body, ws.text).italics()).wrap());
        }
        if asked.is_empty() {
            return;
        }
        widgets::hline(ui, ws.divider);
        for (id, name) in &asked {
            ui.horizontal(|ui| {
                ui.set_min_height(26.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(widgets::text(name, widgets::Role::Body, ws.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(r) = answered(name) {
                        let n = r.rec.score().unwrap_or(r.roll.hits as i32);
                        let unit = if r.rec.score().is_some() { lang.tr("initiative") } else if n == 1 { lang.tr("hit") } else { lang.tr("hits") };
                        ui.label(widgets::text(unit, widgets::Role::Caption, ws.muted));
                        ui.label(RichText::new(n.to_string()).font(egui::FontId::monospace(14.5)).color(ws.text));
                        if r.private {
                            ui.label(icons::icon(icons::EYE_SLASH, 12.0, ws.muted)).on_hover_text(lang.tr("GM only"));
                        }
                    } else if ctx.mine.iter().any(|(m, _)| m == id) {
                        // The chip's words (R45): for the GM, or for everyone.
                        if widgets::icon_button(ui, icons::EYE_SLASH, controls_h()).on_hover_text(lang.tr("Roll for the GM: only the GM sees the result")).clicked() {
                            todo = Some(ChatDo::Answer { seq: l.seq, character: id.clone(), ask: ask.clone(), private: true });
                        }
                        if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr("Roll"), widgets::Look::Primary, controls_h()).on_hover_text(lang.tr("Roll for everyone: the whole table sees the result")).clicked() {
                            todo = Some(ChatDo::Answer { seq: l.seq, character: id.clone(), ask: ask.clone(), private: false });
                        }
                    } else {
                        ui.label(widgets::text(lang.tr("waiting"), widgets::Role::Caption, ws.muted));
                        ui.label(icons::icon(icons::CLOCK, 12.0, ws.muted));
                    }
                });
            });
        }
    });
    todo
}

/// The toolbar control height.
fn controls_h() -> f32 {
    crate::workspace::controls::H
}

/// The selection in the field `id` holding `text`, as bytes.
fn selection(ctx: &egui::Context, id: egui::Id, text: &str) -> std::ops::Range<usize> {
    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |x| x.0);
    match egui::TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range()) {
        Some(r) => {
            let [a, b] = [r.primary.index, r.secondary.index];
            byte(a.min(b))..byte(a.max(b))
        }
        None => text.len()..text.len(),
    }
}

/// What a finished command does.
fn command_do(line: &cc::Line, st: &ChatState, ctx: &ChatCtx) -> Option<ChatDo> {
    let v = &line.values;
    match line.spec.cmd {
        Cmd::Roll => match &v.what {
            Some(What::Dice(e)) => dice_expr::roll(e).ok().map(ChatDo::Expr),
            Some(What::Target { key, .. }) if key == "init:physical" && v.who.iter().any(|w| w == cc::EVERYONE) => Some(ChatDo::Roll { orders: Vec::new(), round: true }),
            _ => Some(ChatDo::Roll { orders: ctx.cast.orders(Cmd::Roll, v), round: false }),
        },
        Cmd::Ask => {
            let (asked, here): (Vec<String>, Vec<String>) = ctx.cast.who(Cmd::Ask, &v.who).into_iter().partition(|n| ctx.cast.actor(n).is_some_and(|a| a.asked));
            let here = if here.is_empty() { Vec::new() } else { ctx.cast.orders(Cmd::Ask, &cc::Values { who: here, ..v.clone() }) };
            Some(ChatDo::Ask { characters: asked, ask: command::request(v)?, here })
        }
        Cmd::Whisper => {
            let to = st.members.iter().find(|(_, n)| v.member.as_ref() == Some(n))?.0;
            Some(ChatDo::Whisper { to, text: v.text.clone() })
        }
        Cmd::ToGm => Some(ChatDo::ToGm(v.text.clone())),
        Cmd::Emote => Some(ChatDo::Emote(v.text.clone())),
        Cmd::Clear | Cmd::Help => None,
    }
}

impl ChatState {
    /// Fold everything so far away (here only; nothing is deleted).
    fn clear(&mut self) {
        let now = chummer_core::campaign::now_ms();
        self.folded_before = Some(now);
        self.fold_open = false;
        if let Some(k) = &self.key {
            let mut f = folds();
            f.retain(|(o, _)| o != k);
            f.push((k.clone(), now));
        }
    }

    /// Put `s` where the suggestion goes, the cursor after it.
    fn take(&mut self, s: &cc::Suggestion) {
        self.text.replace_range(s.replace.clone(), &s.insert);
        let end = s.replace.start + s.insert.len();
        self.select = Some(end..end);
        (self.pick, self.picked) = (0, false);
    }

    /// Start a new text (an example, `/r`), keeping what was typed for
    /// the Up key.
    fn start(&mut self, text: String) {
        let old = std::mem::replace(&mut self.text, text);
        if !old.trim().is_empty() {
            self.sent.push(old);
        }
        self.select = Some(self.text.len()..self.text.len());
        self.hidden = None;
    }
}

/// The composer's control height: its buttons, the field and the chip.
const COMPOSER_H: f32 = 28.0;

fn composer_ui(ui: &mut egui::Ui, st: &mut ChatState, ctx: &ChatCtx) -> Option<ChatDo> {
    let lang = ctx.lang;
    let mut todo = None;
    let id = ui.make_persistent_id("chat_composer");
    let cast = ctx.cast;
    let characters: Vec<String> = cast.actors.iter().map(|a| a.name.clone()).collect();
    let members: Vec<String> = st.members.iter().map(|m| m.1.clone()).collect();
    let targets = |who: &[String]| cast.targets(who);
    let known = Known { gm: ctx.gm, online: ctx.online, characters: &characters, members: &members, own: cast.own.as_deref(), targets: &targets };
    // The text as it stands: what it asks for, and what may go where the
    // cursor is.
    let egui_ctx = ui.ctx().clone();
    let look = |st: &ChatState| {
        let read = cc::read(&st.text, &known);
        let sel = st.select.clone().unwrap_or_else(|| selection(&egui_ctx, id, &st.text));
        let hidden = st.hidden.as_ref() == Some(&st.text);
        let list = if hidden { Vec::new() } else { cc::suggest(&st.text, &read, sel.clone(), &known) };
        (read, sel, list)
    };
    let (mut read, _, mut choices) = look(st);
    st.pick = st.pick.min(choices.len().saturating_sub(1));
    // Keys the field would take, read first.
    let focused = ui.memory(|m| m.has_focus(id));
    let command = !matches!(read, Read::Message);
    let (tab, up, down, enter, esc) = if focused {
        ui.input_mut(|i| {
            let key = |i: &mut egui::InputState, k| i.consume_key(egui::Modifiers::NONE, k);
            (key(i, egui::Key::Tab), key(i, egui::Key::ArrowUp), key(i, egui::Key::ArrowDown), key(i, egui::Key::Enter), command && st.hidden.as_ref() != Some(&st.text) && key(i, egui::Key::Escape))
        })
    } else {
        (false, false, false, false, false)
    };
    if esc {
        st.hidden = Some(st.text.clone());
        choices.clear();
    }
    let mut send = false;
    // Enter takes a suggestion while the command is not finished (or one
    // was chosen with the arrows); else it sends.
    let unfinished = |read: &Read| match read {
        Read::Command(l) => l.problem().is_some(),
        Read::Name { .. } => true,
        Read::Message => false,
    };
    if let Some(c) = choices.get(st.pick).filter(|_| tab || (enter && (unfinished(&read) || st.picked))).cloned() {
        st.take(&c);
        (read, _, choices) = look(st);
        // A command without arguments is finished by its name.
        send = enter && read.line().is_some_and(|l| l.spec.args.is_empty());
    } else if enter {
        send = true;
    }
    let mut scroll = false;
    if !choices.is_empty() && (up || down) {
        st.pick = if up { st.pick.saturating_sub(1) } else { (st.pick + 1).min(choices.len() - 1) };
        st.picked = true;
        scroll = true;
    } else if up && !st.sent.is_empty() {
        let i = st.back.map_or(st.sent.len() - 1, |b| b.saturating_sub(1));
        st.back = Some(i);
        st.text = st.sent[i].clone();
        st.select = Some(st.text.len()..st.text.len());
    } else if down {
        if let Some(b) = st.back {
            if b + 1 < st.sent.len() {
                st.back = Some(b + 1);
                st.text = st.sent[b + 1].clone();
            } else {
                st.back = None;
                st.text.clear();
            }
            st.select = Some(st.text.len()..st.text.len());
        }
    }
    if let Some(r) = st.select.take() {
        let at = |b: usize| egui::text::CCursor::new(st.text.get(..b).map_or(0, |s| s.chars().count()));
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(at(r.start), at(r.end))));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
    let across = ui.available_rect_before_wrap().x_range();
    let row = ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), COMPOSER_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Who sees it: the chip where the Send button was (Enter sends; R45).
        let audience = ctx.online;
        let players: Vec<(String, String)> = st.members.iter().filter(|(id, _)| st.players.contains(id)).map(|(id, n)| (chummer_sync::notes::member_key(id), n.clone())).collect();
        let share = st.share();
        // Exactly what the chip takes: the row never outgrows its panel.
        // A narrow composer: the chip as its icon, so the field keeps its width.
        let compact = ui.available_width() < 360.0;
        let right = if audience { widgets::share::chip_width(ui, lang, &share, widgets::Words::Chat, &players, compact) } else { COMPOSER_H };
        // The field's width leaves room for its own margin (8 left, the
        // dice's place right) and what is right of it, so the row never
        // widens the panel.
        let w = (ui.available_width() - 8.0 - COMPOSER_H - right - 4.0).max(40.0);
        let hint = lang.tr("Message, or / for commands");
        let r = ui.add(egui::TextEdit::singleline(&mut st.text).id(id).hint_text(hint).desired_width(w).min_size(egui::vec2(0.0, COMPOSER_H)).vertical_align(egui::Align::Center).margin(egui::Margin { left: 8, right: COMPOSER_H as i8, top: 5, bottom: 5 }).lock_focus(true));
        if r.changed() {
            st.back = None;
            (st.pick, st.picked) = (0, false);
        }
        // The dice stand in the field, at its right end.
        let place = egui::Rect::from_center_size(egui::pos2(r.rect.right() - COMPOSER_H / 2.0, r.rect.center().y), egui::Vec2::splat(COMPOSER_H - 4.0));
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if widgets::icon_button(&mut inside, icons::DICE_FIVE, COMPOSER_H - 4.0).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(lang.tr("Roll dice, or anything on the sheet (/r)")).clicked() {
            st.start("/r ".into());
        }
        if audience {
            let tips = [lang.tr("Only the GM sees what you send"), lang.tr("The whole table sees what you send"), lang.tr("Only the players you tick (and the GM) see it. Rolls too.")];
            let tips = [tips[0].as_str(), tips[1].as_str(), tips[2].as_str()];
            let picked = if compact { widgets::share::visibility_chip_compact(ui, ("chat_to", ctx.gm), &share, widgets::Words::Chat, &players, tips, lang) } else { widgets::visibility_chip(ui, ("chat_to", ctx.gm), &share, widgets::Words::Chat, &players, tips, lang) };
            if let Some(new) = picked {
                let members = st.members.clone();
                st.set_share(new, &members);
            }
        } else if widgets::icon_button(ui, icons::PAPER_PLANE_RIGHT, COMPOSER_H).on_hover_text(lang.tr("Send (Enter)")).clicked() {
            send = true;
        }
    });
    if send && !st.text.trim().is_empty() {
        let read = cc::read(&st.text, &known);
        let (ready, _) = command::outcome(&read, cast, lang);
        match &read {
            Read::Message => {
                todo = Some(ChatDo::Text(st.text.trim().to_owned()));
            }
            Read::Command(l) if ready => match l.spec.cmd {
                Cmd::Clear => {
                    st.clear();
                    st.text.clear();
                }
                Cmd::Help => {
                    st.help.open = true;
                    st.text.clear();
                }
                _ => todo = command_do(l, st, ctx),
            },
            // What is wrong shows on its block; the text stays.
            _ => st.refused = Some(st.text.clone()),
        }
        if todo.is_some() {
            st.sent.push(std::mem::take(&mut st.text));
            st.back = None;
        }
        ui.memory_mut(|m| m.request_focus(id));
    }
    // The blocks, while a command is typed (or they are clicked).
    let pointer = ui.ctx().pointer_latest_pos();
    let on_strip = st.strip.zip(pointer).is_some_and(|(r, p)| r.contains(p));
    let focused = ui.memory(|m| m.has_focus(id));
    let (read, sel, choices) = look(st);
    st.strip = None;
    if !matches!(read, Read::Message) && st.hidden.as_ref() != Some(&st.text) && (focused || on_strip) {
        st.pick = st.pick.min(choices.len().saturating_sub(1));
        let takes = choices.get(st.pick).filter(|_| unfinished(&read) || st.picked).map(|c| c.label.as_str());
        let strip = Strip { takes, text: &st.text, read: &read, known: &known, cast, suggestions: &choices, pick: st.pick, scroll, cursor: sel.end, refused: st.refused.as_ref() == Some(&st.text), lang };
        let (rect, act) = command::strip_ui(ui.ctx(), id.with("strip"), egui::Rect::from_x_y_ranges(across, row.response.rect.y_range()), &strip);
        match act {
            Some(StripDo::Take(i)) => {
                if let Some(c) = choices.get(i) {
                    st.take(c);
                }
            }
            Some(StripDo::Select(r)) => st.select = Some(r),
            Some(StripDo::Add(text, r)) => {
                if !st.text.ends_with(char::is_whitespace) {
                    st.text.push(' ');
                }
                let at = st.text.len();
                st.text.push_str(&text);
                st.select = Some(at + r.start..at + r.end);
            }
            Some(StripDo::Help(c)) => st.help = Help { open: true, search: format!("/{}", cc::spec(c).name) },
            None => {}
        }
        if st.select.is_some() {
            ui.ctx().request_repaint();
        }
        st.strip = Some(rect);
    }
    if let Some(e) = command::help_ui(ui.ctx(), id.with("help"), &mut st.help, &known, lang) {
        st.start(e);
    }
    todo
}
