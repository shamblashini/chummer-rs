//! The campaign chat: the GM screen's left column, and the Play screen's
//! table panel on a player's online character.
//!
//! Messages are sent as typed; commands start with `/`:
//! - `/r 12`, `/r 12d6 limit 4 edge Pistols` (also `/sr`): a Shadowrun
//!   pool (hits on 5+, glitches);
//! - `/r 1d6 + 10`, `/roll 2d20kh1`: other rolls add up the dice;
//! - `/rr Anna's Munin, Raven Agility +2 note`: (GM) asks the players of
//!   those characters for a roll; names and roll types complete with Tab;
//! - `/rn Nick, Ganger 2 Perception +2 t3`: (GM) those NPCs roll from
//!   their sheets;
//! - `/rs Pistols t3 edge`: (player) your character rolls from its sheet;
//! - a threshold (`t3`, `vs 3`, `threshold 3`) on any pool roll gives net
//!   hits, success or failure, and a critical success at 4+ net hits;
//! - `/help`.
//!
//! The switch next to the field sends to everyone or to the GM only
//! (private). The GM's roll requests reach only the players asked, as a
//! card with Roll buttons (public or private).

use chummer_core::dice_expr::{self, ExprRoll, Term};
use chummer_core::lang::Language;
use chummer_net::invite::Role;
use chummer_sync::msg::{Audience, ChatBody, ChatLine, RollAsk};
use chummer_sync::CharacterId;
use eframe::egui::{self, Color32, RichText};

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
    /// Put the cursor at the end of the text (after a completion).
    to_end: bool,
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
    /// The pool builder beside the field: open, and what it holds.
    pub builder: Builder,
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

/// The pool builder's settings (a dice count, a limit, Push the Limit,
/// the character's modifiers on or off).
#[derive(Debug, Clone)]
pub(crate) struct Builder {
    pub open: bool,
    pub dice: i32,
    pub use_limit: bool,
    pub limit: i32,
    pub push: bool,
    pub modifiers: bool,
}

impl Default for Builder {
    fn default() -> Self {
        Builder { open: false, dice: 6, use_limit: false, limit: 6, push: false, modifiers: true }
    }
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
    /// A Shadowrun pool (`threshold`: the test's, for net hits).
    Pool { pool: u32, limit: Option<u32>, edge: bool, label: String, threshold: Option<u32> },
    /// (GM) These NPCs (by name) roll a roll type from their sheets.
    NpcRoll { npcs: Vec<String>, key: String, label: String, roll: RollTail },
    /// (Player) The character rolls a roll type from its sheet.
    SkillRoll { key: String, label: String, roll: RollTail },
    /// The GM asks these characters (by name) for a roll.
    Request { characters: Vec<String>, key: String, label: String, modifier: i32, note: String },
    /// A player answers request `seq` for `character`.
    Answer { seq: u64, character: CharacterId, key: String, modifier: i32, label: String, private: bool },
    /// `/w <member> <text>`: to that member only (the GM sees it too).
    Whisper { to: chummer_net::EndpointId, text: String },
    /// `/gm <text>`: to the GM only.
    ToGm(String),
    /// `/me <text>`: an emote.
    Emote(String),
    /// `/init`: roll initiative (the character's, into its turn; the
    /// GM's: the encounter's).
    Init,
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
    /// Character names for `/rr` (the GM's players' characters first).
    pub characters: Vec<String>,
    /// (GM) The NPCs' names, for `/rn`.
    pub npcs: Vec<String>,
    /// Roll types for `/rr`, `/rn` and `/rs`: (key, label).
    pub targets: Vec<(String, String)>,
    /// Our own characters (a player's): requests naming them get Roll
    /// buttons.
    pub mine: Vec<(CharacterId, String)>,
    /// Whose roll an answer to a request is (id -> name).
    pub names: Vec<(CharacterId, String)>,
    /// The character's dice modifier on its tests (wounds, sustained
    /// spells) and what makes it up, for the pool builder.
    pub modifier: Option<(i32, String)>,
    /// The character's Edge (rating, points left), for Push the Limit.
    pub edge: Option<(u32, u32)>,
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
    session.try_replica().and_then(|r| r.membership().map(|m| m.members.iter().filter(|x| x.id != m.you && !x.name.is_empty()).map(|x| (x.id, x.name.clone())).collect())).unwrap_or_default()
}

/// What `text` asks for; `Err` with what is wrong.
pub(crate) fn parse(text: &str, ctx: &ChatCtx) -> Result<Option<ChatDo>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if !t.starts_with('/') {
        return Ok(Some(ChatDo::Text(t.to_owned())));
    }
    let (cmd, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
    let rest = rest.trim();
    match cmd.to_ascii_lowercase().as_str() {
        "/r" | "/roll" => {
            // A count of dice is a Shadowrun pool (hits, glitches): `12`,
            // `12 + 2`, `20d6`, `8d6 limit 4 edge Pistols`. Dice with a
            // number (`1d6 + 10`, initiative) or other dice add up.
            let (lead, words) = split_lead(rest);
            if let Some(pool) = pool_count(&lead) {
                return Ok(Some(pool_do(pool, words)));
            }
            dice_expr::roll(rest).map(|r| Some(ChatDo::Expr(r))).map_err(|e| e.to_string())
        }
        "/sr" | "/pool" | "/p" => {
            let (lead, words) = split_lead(rest);
            let pool = pool_count(&lead).ok_or("say how many dice: /sr 12")?;
            Ok(Some(pool_do(pool, words)))
        }
        "/rr" | "/request" => {
            if !ctx.gm {
                return Err("only the GM asks for rolls".into());
            }
            let (characters, after) = names_at(rest, &ctx.characters);
            if characters.is_empty() {
                return Err("name a character: /rr <character>, <character> <roll type>".into());
            }
            let after = after.trim();
            let Some((key, label, tail)) = target_or_free(after, &ctx.targets) else {
                return Err(format!("no roll type \"{after}\" (Tab lists them)"));
            };
            let mut tail = tail.trim();
            let mut modifier = 0;
            if let Some(m) = tail.split_whitespace().next().filter(|w| w.starts_with(['+', '-'])).and_then(|w| w.parse::<i32>().ok()) {
                modifier = m;
                tail = tail.split_once(char::is_whitespace).map_or("", |(_, r)| r).trim();
            }
            Ok(Some(ChatDo::Request { characters, key, label, modifier, note: tail.to_owned() }))
        }
        "/rn" | "/npc" => {
            if !ctx.gm {
                return Err("only the GM rolls for NPCs (use /rs for your character)".into());
            }
            let (npcs, after) = names_at(rest, &ctx.npcs);
            if npcs.is_empty() {
                return Err("name an NPC: /rn <NPC>, <NPC> <roll type> (Tab lists them)".into());
            }
            let after = after.trim();
            let Some((key, label, tail)) = target_or_free(after, &ctx.targets) else {
                return Err(format!("no roll type \"{after}\" (Tab lists them)"));
            };
            Ok(Some(ChatDo::NpcRoll { npcs, key, label, roll: roll_tail(tail) }))
        }
        "/rs" | "/rc" | "/skill" => {
            if ctx.gm {
                return Err("/rs rolls for a player's own character; as the GM use /rn <NPC> <roll type>".into());
            }
            let Some((key, label, tail)) = target_or_free(rest, &ctx.targets) else {
                return Err(format!("no roll type \"{rest}\" (Tab lists them)"));
            };
            Ok(Some(ChatDo::SkillRoll { key, label, roll: roll_tail(tail) }))
        }
        "/w" | "/whisper" | "/msg" => {
            if !ctx.online {
                return Err("whispers need an online campaign".into());
            }
            // The longest member name the text starts with.
            let lower = rest.to_lowercase();
            let mut found: Option<&(chummer_net::EndpointId, String)> = None;
            for m in &ctx.members {
                let n = m.1.to_lowercase();
                if lower.starts_with(&n) && rest[n.len()..].starts_with(char::is_whitespace) && found.is_none_or(|f| f.1.len() < m.1.len()) {
                    found = Some(m);
                }
            }
            let Some((to, name)) = found else {
                return Err("name someone in the campaign: /w <name> <message> (Tab lists them)".into());
            };
            let text = rest[name.len()..].trim();
            if text.is_empty() {
                return Err(format!("say something to {name}: /w {name} <message>"));
            }
            Ok(Some(ChatDo::Whisper { to: *to, text: text.to_owned() }))
        }
        "/gm" => {
            if ctx.gm {
                return Err("you are the GM: use /w <name> for one player, or the lock beside the field".into());
            }
            if !ctx.online {
                return Err("/gm needs an online campaign".into());
            }
            if rest.is_empty() {
                return Err("say something to the GM: /gm <message>".into());
            }
            Ok(Some(ChatDo::ToGm(rest.to_owned())))
        }
        "/me" | "/em" => {
            if rest.is_empty() {
                return Err("say what you do: /me <action>".into());
            }
            Ok(Some(ChatDo::Emote(rest.to_owned())))
        }
        "/init" | "/initiative" => Ok(Some(ChatDo::Init)),
        "/help" | "/?" => Err(HELP.into()),
        other => Err(format!("unknown command {other} (/help lists them)")),
    }
}

/// The chat's commands, one per line (R5: a list, not a run of dots).
const HELP: &str = "/r 12 or /r 12d6 [t3] [limit 4] [edge] [label]: a Shadowrun pool (hits on 5+; t3 is a threshold of 3)
/sr 12 [t3] [limit 4] [edge] [label]: the same, always a Shadowrun pool
/r 1d6 + 10, 2d20kh1, d100: dice that add up
/rs <roll type> [+2] [t3]: your character's skill or attribute
/rn <NPC>, <NPC> <roll type> [+2] [t3]: NPCs roll (GM)
/rr <character>, <character> <roll type> [+2] [note]: ask players for a roll (GM)
/w <name> <message>: to one member only (the GM sees it too)
/gm <message>: to the GM only
/me <action>: an emote, shown as your name and the action
/init: roll initiative (your character's; the GM: the encounter's)
/clear: fold the messages so far into one line at the top (they are kept; only for you)
Enter or Tab takes a suggestion; the switch right of the field sends to everyone or to the GM only";

/// The character names at the start of `s` (comma separated), longest
/// match first; and what follows.
fn names_at<'s>(s: &'s str, names: &[String]) -> (Vec<String>, &'s str) {
    let mut sorted: Vec<&String> = names.iter().collect();
    sorted.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while let Some(n) = sorted.iter().find(|n| rest.len() >= n.len() && rest.is_char_boundary(n.len()) && rest[..n.len()].eq_ignore_ascii_case(n) && rest[n.len()..].chars().next().is_none_or(|c| c == ',' || c.is_whitespace())) {
        out.push((*n).clone());
        rest = rest[n.len()..].trim_start();
        match rest.strip_prefix(',') {
            Some(r) => rest = r.trim_start(),
            None => break,
        }
    }
    (out, rest)
}

/// The roll type at the start of `s` (by label or key, longest first):
/// key, label, and what follows.
fn target_at<'s>(s: &'s str, targets: &[(String, String)]) -> Option<(String, String, &'s str)> {
    let mut best: Option<(usize, &(String, String))> = None;
    for t in targets {
        for cand in [&t.1, &t.0] {
            let n = cand.len();
            if s.len() >= n && s.is_char_boundary(n) && s[..n].eq_ignore_ascii_case(cand) && s[n..].chars().next().is_none_or(char::is_whitespace) && best.is_none_or(|(b, _)| n > b) {
                best = Some((n, t));
            }
        }
    }
    best.map(|(n, t)| (t.0.clone(), t.1.clone(), &s[n..]))
}

/// The roll type at the start of `s`, or, when none is known, the words
/// before what may follow a roll (`+2`, `t3`, `edge`...) as a skill:
/// a character without it still rolls (with what its sheet gives).
fn target_or_free<'s>(s: &'s str, targets: &[(String, String)]) -> Option<(String, String, &'s str)> {
    if let Some(t) = target_at(s, targets) {
        return Some(t);
    }
    let s = s.trim_start();
    let mut end = 0;
    for w in s.split_whitespace() {
        let lw = w.to_ascii_lowercase();
        let tail = lw.starts_with(['+', '-']) || matches!(lw.as_str(), "limit" | "l" | "vs" | "threshold" | "th" | "edge" | "e" | "!") || (lw.len() > 1 && lw.starts_with('t') && lw[1..].parse::<u32>().is_ok());
        if tail {
            break;
        }
        end = s.find(w).map_or(end, |i| i + w.len());
    }
    let name = s[..end].trim();
    (!name.is_empty()).then(|| (format!("skill:{name}"), name.to_owned(), &s[end..]))
}

/// What Tab would complete the composer's text with: (what to show,
/// the whole new text).
#[cfg(test)]
pub(crate) fn completions(text: &str, ctx: &ChatCtx) -> Vec<(String, String)> {
    completions_with(text, ctx, &ctx.members)
}

/// [`completions`] with the members as last known (a frame where the
/// session was busy has none in `ctx`).
fn completions_with(text: &str, ctx: &ChatCtx, members: &[(chummer_net::EndpointId, String)]) -> Vec<(String, String)> {
    let lower = text.to_ascii_lowercase();
    if text.starts_with('/') && !text.contains(char::is_whitespace) {
        let cmds: &[&str] = match (ctx.gm, ctx.online) {
            (true, true) => &["/r ", "/sr ", "/rn ", "/rr ", "/w ", "/me ", "/init", "/clear", "/help"],
            (true, false) => &["/r ", "/sr ", "/rn ", "/rr ", "/me ", "/init", "/clear", "/help"],
            (false, true) => &["/r ", "/rs ", "/sr ", "/w ", "/gm ", "/me ", "/init", "/clear", "/help"],
            (false, false) => &["/r ", "/rs ", "/sr ", "/me ", "/init", "/clear", "/help"],
        };
        return cmds.iter().filter(|c| c.starts_with(&lower) && c.trim() != lower).map(|c| (c.trim().to_owned(), (*c).to_owned())).collect();
    }
    // A member's name: /w <name>.
    for cmd in ["/w ", "/whisper ", "/msg "] {
        if let Some(part) = lower.strip_prefix(cmd) {
            if members.iter().any(|(_, n)| part.starts_with(&format!("{} ", n.to_lowercase()))) {
                return Vec::new();
            }
            return members.iter().filter(|(_, n)| n.to_lowercase().starts_with(part.trim_start())).take(8).map(|(_, n)| (n.clone(), format!("{}{n} ", &text[..cmd.len()]))).collect();
        }
    }
    // A roll type alone: /rs <type>.
    if let Some(rest) = lower.strip_prefix("/rs ").map(|_| &text[4..]) {
        return complete_target(&text[..4], rest, ctx, false);
    }
    // Names, then a roll type: /rr and /rn.
    let (cut, names) = if lower.starts_with("/rr ") {
        (4, &ctx.characters)
    } else if lower.starts_with("/rn ") {
        (4, &ctx.npcs)
    } else {
        return Vec::new();
    };
    let rest = &text[cut..];
    let (picked, after) = names_at(rest, names);
    let head_len = text.len() - after.len();
    let head = &text[..head_len];
    // Still typing a name: after the command or after a comma.
    let typing_name = picked.is_empty() || head.trim_end().ends_with(',');
    if typing_name {
        let part = after.trim_start().to_ascii_lowercase();
        let base = if head.trim_end().ends_with(',') { format!("{} ", head.trim_end()) } else { head.to_owned() };
        return names.iter().filter(|n| !picked.contains(n) && n.to_ascii_lowercase().contains(&part)).take(8).map(|n| (n.clone(), format!("{base}{n} "))).collect();
    }
    complete_target(&format!("{} ", head.trim_end()), after.trim_start(), ctx, true)
}

/// Roll types completing `part` after `base`; `another`: also offer a
/// comma for another name.
fn complete_target(base: &str, part: &str, ctx: &ChatCtx, another: bool) -> Vec<(String, String)> {
    if target_at(part, &ctx.targets).is_some() {
        return Vec::new();
    }
    let p = part.to_ascii_lowercase();
    let mut list: Vec<(String, String)> = ctx.targets.iter().filter(|(k, l)| l.to_ascii_lowercase().starts_with(&p) || k.to_ascii_lowercase().contains(&p)).take(10).map(|(_, l)| (l.clone(), format!("{base}{l} "))).collect();
    if another && p.is_empty() {
        list.insert(0, (",  another one".into(), format!("{},", base.trim_end())));
    }
    list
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
        // Suggestions came or went: lay out again with the new height.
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

/// The leading words of `rest` that make a dice count (digits, `d`, `+`,
/// `-`), joined; and the words after them.
fn split_lead(rest: &str) -> (String, Vec<&str>) {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let n = words.iter().take_while(|w| w.chars().all(|c| c.is_ascii_digit() || matches!(c, 'd' | 'D' | '+' | '-'))).count();
    (words[..n].concat(), words[n..].to_vec())
}

/// How many dice `lead` asks for as a Shadowrun pool: whole numbers
/// (`12`, `12+2-1`) or only d6 terms (`20d6`, `8d6+2d6`). `None` when
/// it mixes dice and numbers, has other dice, or is no count.
fn pool_count(lead: &str) -> Option<u32> {
    let s = lead.to_ascii_lowercase();
    if s.is_empty() || s.starts_with(['+', '-']) {
        return None;
    }
    let mut total: i64 = 0;
    let (mut numbers, mut dice) = (false, false);
    // Split into signed terms.
    let mut sign = 1i64;
    let mut cur = String::new();
    let mut terms = Vec::new();
    for c in s.chars().chain(std::iter::once('+')) {
        if c == '+' || c == '-' {
            if cur.is_empty() {
                return None;
            }
            terms.push((sign, std::mem::take(&mut cur)));
            sign = if c == '-' { -1 } else { 1 };
        } else {
            cur.push(c);
        }
    }
    for (sign, t) in terms {
        let n: i64 = match t.split_once('d') {
            None => {
                numbers = true;
                t.parse().ok()?
            }
            Some((count, "6")) => {
                dice = true;
                if count.is_empty() { 1 } else { count.parse().ok()? }
            }
            Some(_) => return None,
        };
        total += sign * n;
    }
    if numbers && dice {
        return None;
    }
    u32::try_from(total.clamp(1, 100)).ok()
}

/// A pool roll from its count and the words after it (`limit 4`, `edge`,
/// the rest a label).
fn pool_do(pool: u32, words: Vec<&str>) -> ChatDo {
    let t = roll_tail(&words.join(" "));
    ChatDo::Pool { pool: (pool as i32 + t.modifier).clamp(1, 100) as u32, limit: t.limit, edge: t.edge, label: t.note, threshold: t.threshold }
}

/// What may follow a roll: a dice modifier (`+2`), a limit (`limit 4`),
/// a threshold (`t3`, `vs 3`, `threshold 3`), Edge (`edge`, `!`) and a
/// note (any other words).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RollTail {
    pub modifier: i32,
    pub limit: Option<u32>,
    pub threshold: Option<u32>,
    pub edge: bool,
    pub note: String,
}

pub(crate) fn roll_tail(s: &str) -> RollTail {
    let mut t = RollTail::default();
    let mut note = Vec::new();
    let mut words = s.split_whitespace();
    while let Some(w) = words.next() {
        let lw = w.to_ascii_lowercase();
        let num = |x: &str| x.parse::<u32>().ok();
        match lw.as_str() {
            "limit" | "l" => t.limit = words.next().and_then(num),
            "vs" | "threshold" | "th" => t.threshold = words.next().and_then(num),
            "edge" | "e" | "!" => t.edge = true,
            _ if lw.starts_with(['+', '-']) && lw[1..].parse::<u32>().is_ok() => t.modifier += lw.parse::<i32>().unwrap_or(0),
            _ if lw.len() > 1 && lw.starts_with('t') && num(&lw[1..]).is_some() => t.threshold = num(&lw[1..]),
            _ => note.push(w),
        }
    }
    t.note = note.join(" ");
    t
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
            let w = ui.painter().layout_no_wrap(total.clone(), widgets::font(widgets::Role::Display), ws.text).size().x.max(32.0);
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

/// A pool roll as a chat card.
/// A roll's card; under it, the Edge spent after it (what was rolled and
/// the hits now), or the Edge it can still take.
fn roll_ui(ui: &mut egui::Ui, r: &GmRoll, ctx: &ChatCtx, soak: SoakDo) -> Option<ChatDo> {
    use chummer_core::dice::EdgeAfter;
    let ws = theme::ws(ui);
    let lang = ctx.lang;
    let follow = ctx.rolls.iter().find(|f| f.rec.follow.as_ref().is_some_and(|x| x.of == r.rec.at) && f.who == r.who);
    let mut todo = super::rolls::roll_card(ui, lang, r, false, follow, soak).then_some(ChatDo::Apply(r.rec.at));
    if let Some(f) = follow {
        let kind = f.rec.follow.as_ref().map(|x| x.kind);
        let (what, tip) = match kind {
            Some(EdgeAfter::SecondChance) => (lang.tr("Second Chance"), lang.tr("1 Edge: the misses rolled again; the limit counts, a glitch stays (SR5 p. 56)")),
            _ => (lang.tr("Push the Limit"), lang.tr("1 Edge: Edge dice added after the roll, 6s explode, no limit (SR5 p. 56)")),
        };
        let before = r.roll.hits;
        let now = r.rec.with_follow(&f.rec).hits;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            ui.add_space(8.0);
            ui.label(icons::icon(icons::LIGHTNING, 13.0, ws.accent)).on_hover_text(&tip);
            ui.label(widgets::text(format!("{what} ({})", lang.tr("1 Edge")), widgets::Role::Caption, ws.accent)).on_hover_text(&tip);
            crate::dice_anim::sr_dice(ui, ("edge-after", f.rec.at, f.rec.dice.len()), &f.rec.dice, 16.0, f.at(), true);
            let hits = if now == 1 { lang.tr("hit") } else { lang.tr("hits") };
            ui.label(RichText::new(format!("{before} \u{2192} {now} {hits}")).font(widgets::bold(12.5)).color(ws.text));
        });
    } else if ctx.edge_ats.contains(&r.rec.at) && r.rec.takes_edge_after() && soak != SoakDo::Applied {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            ui.add_space(8.0);
            let misses = r.rec.misses();
            let sc = ui.add_enabled_ui(misses > 0, |ui| widgets::button(ui, Some(icons::ARROWS_CLOCKWISE), &lang.tr("Second Chance"), widgets::Look::Ghost, 22.0)).inner;
            if sc.on_hover_text(lang.tr_fmt("Spend 1 Edge: roll the {0} misses again (no Rule of Six; the limit counts, a glitch stays; SR5 p. 56)", &[&misses])).clicked() {
                todo = Some(ChatDo::Edge { at: r.rec.at, kind: EdgeAfter::SecondChance });
            }
            if widgets::button(ui, Some(icons::LIGHTNING), &lang.tr("Push the Limit"), widgets::Look::Ghost, 22.0).on_hover_text(lang.tr("Spend 1 Edge: roll your Edge in dice more, 6s explode, no limit (SR5 p. 56)")).clicked() {
                todo = Some(ChatDo::Edge { at: r.rec.at, kind: EdgeAfter::PushTheLimit });
            }
        });
    }
    todo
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
                            todo = Some(ChatDo::Answer { seq: l.seq, character: id.clone(), key: ask.key.clone(), modifier: ask.modifier, label: ask.label.clone(), private: true });
                        }
                        if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr("Roll"), widgets::Look::Primary, controls_h()).on_hover_text(lang.tr("Roll for everyone: the whole table sees the result")).clicked() {
                            todo = Some(ChatDo::Answer { seq: l.seq, character: id.clone(), key: ask.key.clone(), modifier: ask.modifier, label: ask.label.clone(), private: false });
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

/// The pool builder: a dice count, a limit, Push the Limit (with the
/// character's Edge), the character's modifiers, and Roll.
fn builder_ui(ui: &mut egui::Ui, b: &mut Builder, ctx: &ChatCtx) -> Option<ChatDo> {
    let ws = theme::ws(ui);
    let lang = ctx.lang;
    let mut todo = None;
    egui::Frame::new().fill(ws.well).stroke(egui::Stroke::new(1.0_f32, ws.divider)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            widgets::num_stepper(ui, "chat_builder_dice", &mut b.dice, 1, 60, &lang.tr("Fewer dice"), &lang.tr("More dice"));
            ui.label(RichText::new(lang.tr("dice")).size(11.5).color(ws.muted));
            widgets::check(ui, &mut b.use_limit, &lang.tr("Limit"));
            if b.use_limit {
                widgets::num_stepper(ui, "chat_builder_limit", &mut b.limit, 0, 30, &lang.tr("Lower"), &lang.tr("Raise"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let mut modifier = 0;
            if let Some((m, what)) = ctx.modifier.as_ref().filter(|(m, _)| *m != 0) {
                if widgets::toggle_pill(ui, b.modifiers, what).on_hover_text(lang.tr("Your wounds and sustained spells, on this pool (SR5 p. 169, p. 281); a skill's or a quick roll's pool holds them already")).clicked() {
                    b.modifiers = !b.modifiers;
                }
                if b.modifiers {
                    modifier = *m;
                }
            }
            let mut edge_dice = 0;
            if let Some((rating, left)) = ctx.edge {
                let r = ui.add_enabled_ui(left > 0, |ui| widgets::toggle_pill(ui, b.push && left > 0, &lang.tr_fmt("Push the Limit +{0}", &[&rating]))).inner;
                let r = r.on_hover_text(lang.tr("Spend 1 Edge: add your Edge in dice, 6s explode, no limit (SR5 p. 56)")).on_disabled_hover_text(lang.tr("No Edge left"));
                if r.clicked() {
                    b.push = !b.push;
                }
                if b.push && left > 0 {
                    edge_dice = rating as i32;
                }
            }
            let total = (b.dice + modifier).max(0);
            let label = if edge_dice > 0 { lang.tr_fmt("Roll {0} + {1}", &[&total, &edge_dice]) } else { lang.tr_fmt("Roll {0}", &[&total]) };
            if widgets::button(ui, Some(icons::DICE_FIVE), &label, widgets::Look::Primary, 24.0).clicked() {
                let push = edge_dice > 0;
                todo = Some(ChatDo::Pool { pool: total as u32, limit: (b.use_limit && !push).then_some(b.limit.max(0) as u32), edge: push, label: String::new(), threshold: None });
                // Edge is spent on one roll.
                b.push = false;
            }
        });
    });
    todo
}

/// The toolbar control height.
fn controls_h() -> f32 {
    crate::workspace::controls::H
}

fn composer_ui(ui: &mut egui::Ui, st: &mut ChatState, ctx: &ChatCtx) -> Option<ChatDo> {
    let ws = theme::ws(ui);
    let lang = ctx.lang;
    let mut todo = None;
    let choices = completions_with(&st.text, ctx, &st.members);
    st.pick = st.pick.min(choices.len().saturating_sub(1));
    // The suggestions, above the field.
    if !choices.is_empty() {
        egui::Frame::new().fill(ws.raised).stroke(egui::Stroke::new(1.0_f32, ws.divider)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (label, full)) in choices.iter().enumerate() {
                // Justified: each row spans the list, as one click target.
                let r = ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| crate::combo::selectable_label(ui, i == st.pick, RichText::new(label).size(12.0))).inner;
                if r.clicked() {
                    st.text = full.clone();
                    st.pick = 0;
                    st.to_end = true;
                    ui.memory_mut(|m| m.request_focus(egui::Id::new("chat_composer")));
                }
            }
            ui.label(RichText::new(lang.tr("Tab completes, ↑↓ chooses")).size(10.0).color(ws.muted));
        });
    }
    let id = egui::Id::new("chat_composer");
    // Keys the field would take, read first.
    let focused = ui.memory(|m| m.has_focus(id));
    let (tab, up, down, enter) = if focused {
        ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Tab), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter) && !i.modifiers.shift))
    } else {
        (false, false, false, false)
    };
    // Enter takes a suggestion too (and sends only once nothing is left
    // to complete).
    let complete = enter && choices.get(st.pick).is_some_and(|(_, full)| full.trim_end() != st.text.trim_end());
    let tab = tab || complete;
    if tab {
        if let Some((_, full)) = choices.get(st.pick) {
            st.text = full.clone();
            st.pick = 0;
            st.to_end = true;
        }
    }
    if !choices.is_empty() {
        if up {
            st.pick = st.pick.saturating_sub(1);
        }
        if down {
            st.pick = (st.pick + 1).min(choices.len() - 1);
        }
    } else if up && !st.sent.is_empty() {
        let i = st.back.map_or(st.sent.len() - 1, |b| b.saturating_sub(1));
        st.back = Some(i);
        st.text = st.sent[i].clone();
    } else if down {
        if let Some(b) = st.back {
            if b + 1 < st.sent.len() {
                st.back = Some(b + 1);
                st.text = st.sent[b + 1].clone();
            } else {
                st.back = None;
                st.text.clear();
            }
        }
    }
    let mut send = false;
    if std::mem::take(&mut st.to_end) {
        // A completion: the cursor goes after it.
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            let end = egui::text::CCursor::new(st.text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), id);
        }
    }
    if st.builder.open {
        if let Some(d) = builder_ui(ui, &mut st.builder, ctx) {
            todo = Some(d);
        }
        ui.add_space(4.0);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Who sees it: the chip where the Send button was (Enter sends; R45).
        let audience = ctx.online;
        let players: Vec<(String, String)> = st.members.iter().filter(|(id, _)| st.players.contains(id)).map(|(id, n)| (chummer_sync::notes::member_key(id), n.clone())).collect();
        let share = st.share();
        // Exactly what the chip takes: the row never outgrows its panel.
        // A narrow composer: the chip as its icon, so the field keeps its width.
        let compact = ui.available_width() < 320.0;
        let right = if audience { widgets::share::chip_width(ui, lang, &share, widgets::Words::Chat, &players, compact) } else { 28.0 };
        // The pool builder's button, left of the field.
        if widgets::icon_toggle(ui, icons::DICE_FIVE, st.builder.open, 26.0).on_hover_text(lang.tr("Roll a pool: dice, limit, Edge")).clicked() {
            st.builder.open = !st.builder.open;
        }
        // The field's width leaves room for its own margin (8 + 8) and
        // what is right of it, so the row never widens the panel.
        let w = (ui.available_width() - 16.0 - right - 4.0).max(40.0);
        let hint = if ctx.gm { lang.tr("Message, /r 2d6, /rr name roll…") } else { lang.tr("Message, /r 2d6, /sr 8…") };
        let r = ui.add(egui::TextEdit::singleline(&mut st.text).id(id).hint_text(hint).desired_width(w).margin(egui::Margin::symmetric(8, 6)).lock_focus(true));
        if tab {
            // Tab completed: stay in the field.
            r.request_focus();
        }
        if r.changed() {
            st.back = None;
        }
        send |= enter && r.lost_focus() && !complete;
        if audience {
            let tips = [lang.tr("Only the GM sees what you send"), lang.tr("The whole table sees what you send"), lang.tr("Only the players you tick (and the GM) see it. Rolls too.")];
            let tips = [tips[0].as_str(), tips[1].as_str(), tips[2].as_str()];
            let picked = if compact { widgets::share::visibility_chip_compact(ui, ("chat_to", ctx.gm), &share, widgets::Words::Chat, &players, tips, lang) } else { widgets::visibility_chip(ui, ("chat_to", ctx.gm), &share, widgets::Words::Chat, &players, tips, lang) };
            if let Some(new) = picked {
                let members = st.members.clone();
                st.set_share(new, &members);
            }
        } else {
            send |= widgets::icon_button(ui, icons::PAPER_PLANE_RIGHT, 28.0).on_hover_text(lang.tr("Send (Enter)")).clicked();
        }
        if send {
            r.request_focus();
        }
    });
    if send && matches!(st.text.trim().to_ascii_lowercase().as_str(), "/clear" | "/cls") {
        // Fold everything so far away (here only; nothing is deleted).
        st.text.clear();
        let now = chummer_core::campaign::now_ms();
        st.folded_before = Some(now);
        st.fold_open = false;
        if let Some(k) = &st.key {
            let mut f = folds();
            f.retain(|(o, _)| o != k);
            f.push((k.clone(), now));
        }
        return todo;
    }
    if send {
        let text = std::mem::take(&mut st.text);
        match parse(&text, ctx) {
            Ok(Some(d)) => {
                st.sent.push(text);
                st.back = None;
                todo = Some(d);
            }
            Ok(None) => {}
            Err(e) => {
                st.text = if text.trim() == "/help" { String::new() } else { text };
                st.local.push(LocalLine { at: chummer_core::campaign::now_ms(), who: String::new(), body: ChatBody::System(e) });
            }
        }
    }
    todo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(lang: &Language) -> ChatCtx<'_> {
        ChatCtx {
            lang,
            gm: true,
            online: true,
            lines: &[],
            rolls: &[],
            pending: 0,
            npcs: vec!["Nick".into(), "Ganger 2".into()],
            characters: vec!["Munin".into(), "Raven Black".into(), "Raven".into()],
            targets: vec![("attr:AGI".into(), "Agility".into()), ("test:defense".into(), "Defense".into()), ("skill:Pistols".into(), "Pistols".into())],
            mine: Vec::new(),
            names: Vec::new(),
            modifier: None,
            edge: None,
            members: Vec::new(),
            players: Vec::new(),
            edge_ats: Vec::new(),
            soaks: Vec::new(),
        }
    }

    #[test]
    fn whisper_gm_emote_and_init() {
        let lang = Language::default();
        let anna = chummer_net::SecretKey::generate().public();
        let raven = chummer_net::SecretKey::generate().public();
        let mut c = ctx(&lang);
        c.gm = false;
        c.members = vec![(anna, "Anna".into()), (raven, "Raven Black".into())];
        assert_eq!(parse("/w Raven Black meet me at the docks", &c), Ok(Some(ChatDo::Whisper { to: raven, text: "meet me at the docks".into() })));
        assert_eq!(parse("/whisper anna hi", &c), Ok(Some(ChatDo::Whisper { to: anna, text: "hi".into() })));
        assert!(parse("/w Nobody hi", &c).is_err());
        assert!(parse("/w Anna", &c).is_err(), "nothing to say");
        assert_eq!(parse("/gm I steal the chip", &c), Ok(Some(ChatDo::ToGm("I steal the chip".into()))));
        assert_eq!(parse("/me waves", &c), Ok(Some(ChatDo::Emote("waves".into()))));
        assert_eq!(parse("/init", &c), Ok(Some(ChatDo::Init)));
        // Completion: the command, then the member's name.
        assert!(completions("/", &c).iter().any(|(l, _)| l == "/w") && completions("/", &c).iter().any(|(l, _)| l == "/gm"));
        assert_eq!(completions("/w ra", &c), vec![("Raven Black".to_owned(), "/w Raven Black ".to_owned())]);
        // Offline: no whispers, no /gm.
        c.online = false;
        assert!(parse("/w Anna hi", &c).is_err() && parse("/gm hi", &c).is_err());
        // The GM: /gm says to use /w.
        let gm = ctx(&lang);
        assert!(parse("/gm hi", &gm).is_err());
    }

    #[test]
    fn commands() {
        let lang = Language::default();
        let c = ctx(&lang);
        assert_eq!(parse("hoi", &c).unwrap(), Some(ChatDo::Text("hoi".into())));
        assert_eq!(parse("  ", &c).unwrap(), None);
        assert!(matches!(parse("/r 3d6 + 34", &c).unwrap(), Some(ChatDo::Expr(r)) if r.expr == "3d6 + 34"));
        assert!(matches!(parse("/r 12", &c).unwrap(), Some(ChatDo::Pool { pool: 12, .. })));
        // Only d6 counts are pools; dice with a number add up.
        assert!(matches!(parse("/r 20d6", &c).unwrap(), Some(ChatDo::Pool { pool: 20, .. })));
        assert!(matches!(parse("/r 12 + 2", &c).unwrap(), Some(ChatDo::Pool { pool: 14, .. })));
        assert!(matches!(parse("/r 8d6+2d6 limit 4 edge Pistols", &c).unwrap(), Some(ChatDo::Pool { pool: 10, limit: Some(4), edge: true, label, .. }) if label == "Pistols"));
        assert!(matches!(parse("/r 1d6 + 10", &c).unwrap(), Some(ChatDo::Expr(r)) if r.expr == "1d6 + 10"));
        assert!(matches!(parse("/r 2d20kh1", &c).unwrap(), Some(ChatDo::Expr(_))));
        assert!(matches!(parse("/r d20", &c).unwrap(), Some(ChatDo::Expr(_))));
        assert!(matches!(parse("/sr 6d6 Sneaking", &c).unwrap(), Some(ChatDo::Pool { pool: 6, .. })));
        // Thresholds.
        assert!(matches!(parse("/r 12 t3 Pistols", &c).unwrap(), Some(ChatDo::Pool { pool: 12, threshold: Some(3), label, .. }) if label == "Pistols"));
        assert!(matches!(parse("/sr 8 vs 2 edge", &c).unwrap(), Some(ChatDo::Pool { pool: 8, threshold: Some(2), edge: true, .. })));
        // NPC rolls (GM).
        match parse("/rn nick, Ganger 2 Agility +2 t3", &c).unwrap() {
            Some(ChatDo::NpcRoll { npcs, key, roll, .. }) => {
                assert_eq!((npcs, key.as_str()), (vec!["Nick".to_owned(), "Ganger 2".to_owned()], "attr:AGI"));
                assert_eq!((roll.modifier, roll.threshold), (2, Some(3)));
            }
            other => panic!("{other:?}"),
        }
        assert!(parse("/rn Nobody Agility", &c).is_err());
        // A skill nobody listed still rolls (from the sheet, maybe no dice).
        assert!(matches!(parse("/rn Nick Underwater Basket Weaving t2", &c).unwrap(), Some(ChatDo::NpcRoll { key, roll, .. }) if key == "skill:Underwater Basket Weaving" && roll.threshold == Some(2)));
        assert!(parse("/rs Pistols", &c).is_err(), "the GM uses /rn");
        let mut p = ctx(&lang);
        p.gm = false;
        assert!(matches!(parse("/rs pistols t2 edge", &p).unwrap(), Some(ChatDo::SkillRoll { key, roll, .. }) if key == "skill:Pistols" && roll.threshold == Some(2) && roll.edge));
        assert!(parse("/rn Nick Agility", &p).is_err());
        // Completions.
        assert!(completions("/rn ni", &c).iter().any(|(l, _)| l == "Nick"));
        assert!(completions("/rn Nick ag", &c).iter().any(|(l, full)| l == "Agility" && full == "/rn Nick Agility "));
        assert!(completions("/rs pis", &p).iter().any(|(_, full)| full == "/rs Pistols "));
        assert_eq!(parse("/sr 9 limit 4 edge Pistols", &c).unwrap(), Some(ChatDo::Pool { pool: 9, limit: Some(4), edge: true, label: "Pistols".into(), threshold: None }));
        assert!(parse("/r 3x6", &c).is_err());
        assert_eq!(
            parse("/rr Munin, raven black Agility +2 against 3 hits", &c).unwrap(),
            Some(ChatDo::Request { characters: vec!["Munin".into(), "Raven Black".into()], key: "attr:AGI".into(), label: "Agility".into(), modifier: 2, note: "against 3 hits".into() })
        );
        assert_eq!(parse("/rr Raven Defense", &c).unwrap(), Some(ChatDo::Request { characters: vec!["Raven".into()], key: "test:defense".into(), label: "Defense".into(), modifier: 0, note: String::new() }));
        assert!(parse("/rr Nobody Agility", &c).is_err());
        // A roll type nobody has still goes out (as a skill).
        assert!(matches!(parse("/rr Munin Juggling", &c).unwrap(), Some(ChatDo::Request { key, .. }) if key == "skill:Juggling"));
        let player = ChatCtx { gm: false, ..ctx(&lang) };
        assert!(parse("/rr Munin Agility", &player).is_err(), "players do not ask for rolls");
        assert!(parse("/nope", &c).is_err());
    }

    #[test]
    fn tab_completes_names_then_roll_types() {
        let lang = Language::default();
        let c = ctx(&lang);
        assert!(completions("/r", &c).iter().any(|(l, f)| l == "/rr" && f == "/rr "));
        let names = completions("/rr Rav", &c);
        assert_eq!(names.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["Raven Black", "Raven"]);
        assert_eq!(names[0].1, "/rr Raven Black ");
        let types = completions("/rr Munin Ag", &c);
        assert_eq!(types, vec![("Agility".to_owned(), "/rr Munin Agility ".to_owned())]);
        let more = completions("/rr Munin, ", &c);
        assert!(more.iter().all(|(l, _)| l != "Munin"), "a name is not offered twice");
        assert!(more.iter().any(|(_, f)| f == "/rr Munin, Raven "), "{more:?}");
        assert!(completions("/rr Munin Agility ", &c).is_empty());
        assert!(completions("hello", &c).is_empty());
    }
}
