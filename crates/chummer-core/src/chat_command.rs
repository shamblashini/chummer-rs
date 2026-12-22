//! The chat's commands: one grammar, declared as data ([`COMMANDS`]). The
//! parser, the suggestions, the strip of blocks above the composer and the
//! help window all read that table, so they cannot drift apart
//! (docs/design/chat-commands.md has the decisions).
//!
//! [`read`] turns the composer's text into blocks with their places in it
//! and what is wrong with each; [`suggest`] says what may go where the
//! cursor is. Rolling, sending and drawing are the app's.

use std::ops::Range;
use std::rc::Rc;

use crate::calc::Sheet;
use crate::campaign::damage::Attack;
use crate::character::Character;
use crate::dice::{self, Rng, RollRecord, Soaking};
use crate::dice_expr;
use crate::roll_targets::{self, How, RollTarget};

/// The kinds of argument. Each has its colour (always with its caption).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arg {
    /// What is rolled: a number of dice, dice that add up, or anything on
    /// the sheet.
    What,
    /// `@name`: the characters.
    Who,
    /// `8P -4`: the damage resisted, with its AP.
    Damage,
    /// `+2`, `-2`.
    Bonus,
    /// `t3`.
    Threshold,
    /// `l6`.
    Limit,
    /// `edge`.
    Edge,
    /// `"text"`.
    Note,
    /// `@name`: a member of the campaign.
    Member,
    /// The rest of the line.
    Text,
}

/// An argument of a command.
#[derive(Debug)]
pub struct ArgSpec {
    pub arg: Arg,
    /// The caption on its block.
    pub name: &'static str,
    pub required: bool,
    /// What it means and what it takes.
    pub help: &'static str,
    /// As it is written.
    pub example: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cmd {
    Roll,
    Ask,
    Whisper,
    ToGm,
    Emote,
    Clear,
    Help,
}

/// A command.
#[derive(Debug)]
pub struct CommandSpec {
    pub cmd: Cmd,
    /// Without the slash.
    pub name: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub args: &'static [ArgSpec],
    /// Whole lines that work as they stand.
    pub examples: &'static [&'static str],
}

const fn arg(arg: Arg, name: &'static str, required: bool, example: &'static str, help: &'static str) -> ArgSpec {
    ArgSpec { arg, name, required, help, example }
}

const BONUS: ArgSpec = arg(Arg::Bonus, "bonus", false, "+2", "Dice added to the pool, or taken from it: +2, -2.");
const THRESHOLD: ArgSpec = arg(Arg::Threshold, "threshold", false, "t3", "The hits needed: t3. The card then says success or failure, and the net hits.");
const LIMIT: ArgSpec = arg(Arg::Limit, "limit", false, "l6", "The most hits that count: l6. Without it the sheet's own limit applies.");
const NOTE: ArgSpec = arg(Arg::Note, "note", false, "\"in the dark\"", "Words shown with the roll, in quotes.");

pub static COMMANDS: [CommandSpec; 7] = [
    CommandSpec {
        cmd: Cmd::Roll,
        name: "r",
        title: "Roll",
        help: "Roll dice, or anything on a character's sheet. The arguments may come in any order.",
        args: &[
            arg(Arg::What, "what", true, "Pistols", "A number of dice (12), dice that add up (2d6 + 3), or anything on the sheet: a skill, an attribute, a weapon, initiative, soak."),
            arg(Arg::Damage, "damage", false, "8P -4", "The damage to resist: its value, P or S, and the armor penetration."),
            arg(Arg::Who, "who", false, "@name", "Who rolls: @ and a name; several names roll one after the other. Without it: your character, or the one the GM has selected."),
            BONUS,
            THRESHOLD,
            LIMIT,
            arg(Arg::Edge, "edge", false, "edge", "Push the Limit: 1 Edge for your Edge in dice more, 6s roll again, no limit."),
            NOTE,
        ],
        examples: &["/r 12", "/r Pistols +2 t3", "/r soak 8P -4", "/r initiative", "/r 2d6 + 3"],
    },
    CommandSpec {
        cmd: Cmd::Ask,
        name: "ask",
        title: "Ask for a roll",
        help: "The players of these characters get a card with a Roll button. A character no player has rolls at once.",
        args: &[
            arg(Arg::Who, "who", true, "@name", "Who should roll: @ and a name, several if you like, or @everyone for all the players' characters."),
            arg(Arg::What, "what", true, "Perception", "What they roll, from their own sheet: a skill, an attribute, a test."),
            arg(Arg::Damage, "damage", false, "8P -4", "The damage to resist, when you ask for soak."),
            BONUS,
            THRESHOLD,
            LIMIT,
            NOTE,
        ],
        examples: &["/ask @everyone Perception t2", "/ask @everyone Composure \"the lights go out\""],
    },
    CommandSpec {
        cmd: Cmd::Whisper,
        name: "w",
        title: "Whisper",
        help: "A message to one member of the campaign; the GM sees it too.",
        args: &[arg(Arg::Member, "to", true, "@name", "Who gets it: @ and the player's name."), arg(Arg::Text, "message", true, "meet me outside", "What you say.")],
        examples: &[],
    },
    CommandSpec {
        cmd: Cmd::ToGm,
        name: "gm",
        title: "To the GM",
        help: "A message only the GM sees.",
        args: &[arg(Arg::Text, "message", true, "I pocket the chip", "What you say.")],
        examples: &["/gm I pocket the chip"],
    },
    CommandSpec {
        cmd: Cmd::Emote,
        name: "me",
        title: "Emote",
        help: "Your name and what you do, as one line.",
        args: &[arg(Arg::Text, "action", true, "waves", "What you do.")],
        examples: &["/me looks around"],
    },
    CommandSpec { cmd: Cmd::Clear, name: "clear", title: "Clear the chat", help: "Folds the messages so far into one line at the top. They are kept, and only your view changes.", args: &[], examples: &["/clear"] },
    CommandSpec { cmd: Cmd::Help, name: "help", title: "Help", help: "Opens this list.", args: &[], examples: &["/help"] },
];

pub fn spec(cmd: Cmd) -> &'static CommandSpec {
    COMMANDS.iter().find(|c| c.cmd == cmd).unwrap_or(&COMMANDS[0])
}

/// How an old command name reads its arguments: into the same thing as
/// the new one, with these habits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Habit {
    /// Names come first, without `@`, with commas.
    bare_names: bool,
    /// Always dice for hits.
    pool: bool,
    /// Rolls initiative (the GM: the encounter's).
    initiative: bool,
}

/// The names commands had: they still work, and are neither suggested nor
/// in the help.
fn alias(name: &str) -> Option<(Cmd, Habit)> {
    let bare = Habit { bare_names: true, ..Habit::default() };
    let pool = Habit { pool: true, ..Habit::default() };
    let init = Habit { initiative: true, ..Habit::default() };
    let none = Habit::default();
    Some(match name {
        "roll" | "rs" | "rc" | "skill" => (Cmd::Roll, none),
        "sr" | "pool" | "p" => (Cmd::Roll, pool),
        "rn" | "npc" => (Cmd::Roll, bare),
        "init" | "initiative" => (Cmd::Roll, init),
        "rr" | "request" => (Cmd::Ask, bare),
        "whisper" | "msg" => (Cmd::Whisper, none),
        "em" => (Cmd::Emote, none),
        "cls" => (Cmd::Clear, none),
        "?" => (Cmd::Help, none),
        _ => return None,
    })
}

/// What the reader knows of the table.
pub struct Known<'a> {
    pub gm: bool,
    /// The campaign is on a server with other people.
    pub online: bool,
    /// The characters `@` may name in rolls.
    pub characters: &'a [String],
    /// The members `/w` may name.
    pub members: &'a [String],
    /// The character that rolls when none is named.
    pub own: Option<&'a str>,
    /// What these characters can roll ([`EVERYONE`] among them: all who
    /// would); none named: the one that rolls by default.
    pub targets: &'a dyn Fn(&[String]) -> Rc<Vec<RollTarget>>,
}

/// `@everyone`: the players' characters (asked), or those in the
/// encounter (rolled).
pub const EVERYONE: &str = "everyone";

/// Something wrong: a text with `{0}` for `about`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub text: &'static str,
    pub about: String,
}

fn problem(text: &'static str, about: impl Into<String>) -> Option<Problem> {
    Some(Problem { text, about: about.into() })
}

/// Every text a [`Problem`] can have (for the translations).
pub const PROBLEMS: [&str; 24] = [
    NO_COMMAND, GM_ONLY, PLAYER_ONLY, ONLINE_ONLY, NO_CHARACTER, NO_MEMBER, NO_TARGET, TWICE, NUMBER, NO_CLOSE, EXPR, ADDS_UP, INITIATIVE_PLAIN, DAMAGE_SOAK, POOL_ONLY, SAY_WHAT, SAY_WHO, PICK, SAY_MEMBER, SAY_TEXT, SAY_COMMAND, ASK_SHEET, ASK_INITIATIVE, NO_NAME,
];
const NO_COMMAND: &str = "There is no command /{0}";
const GM_ONLY: &str = "Only the GM asks for rolls";
const PLAYER_ONLY: &str = "You are the GM: whisper with /w, or set who sees it beside the field";
const ONLINE_ONLY: &str = "There is nobody else here to write to";
const NO_CHARACTER: &str = "No character called {0}";
const NO_MEMBER: &str = "Nobody here is called {0}";
const NO_TARGET: &str = "Nothing to roll is called {0}";
const TWICE: &str = "Given twice";
const NUMBER: &str = "A number goes with {0}";
const NO_CLOSE: &str = "The closing quote is missing";
const EXPR: &str = "These dice can't be read: {0}";
const ADDS_UP: &str = "Only for dice that count hits; these add up";
const INITIATIVE_PLAIN: &str = "Initiative takes none";
const DAMAGE_SOAK: &str = "Only soak takes damage";
const POOL_ONLY: &str = "A number of dice, like 12";
const SAY_WHAT: &str = "Say what to roll";
const SAY_WHO: &str = "Say who: @ and a name";
const PICK: &str = "Pick a character, or write @ and a name";
const SAY_MEMBER: &str = "Say to whom: @ and a name";
const SAY_TEXT: &str = "Say something";
const SAY_COMMAND: &str = "Pick a command";
const ASK_SHEET: &str = "Ask for something on their sheet, like Perception";
const ASK_INITIATIVE: &str = "Initiative goes into the encounter: roll it there, or with /r";
const NO_NAME: &str = "A name goes after @";

/// What is rolled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// Dice for hits.
    Pool(u32),
    /// Dice that add up (tidied).
    Dice(String),
    /// Something on the sheet, by key and name.
    Target { key: String, label: String, how: How },
}

/// A block: an argument as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub arg: Arg,
    /// Where it is in the text (bytes).
    pub span: Range<usize>,
    /// What it stands for, as shown.
    pub value: String,
    pub problem: Option<Problem>,
}

/// Dice ready to roll: a command worked out for one character.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ready {
    /// What it is for, with the threshold ([`dice::label_with_threshold`]).
    pub label: String,
    /// The dice; for initiative how many d6.
    pub pool: u32,
    pub limit: Option<u32>,
    pub edge: bool,
    pub soak: Option<Soaking>,
    /// Initiative: the score the dice are added to.
    pub initiative: Option<i32>,
}

impl Ready {
    /// Roll it. `edge`: the Edge dice Push the Limit adds (without a
    /// character's Edge only the Rule of Six applies).
    pub fn roll(&self, rng: &mut Rng, at: i64, edge: Option<u32>) -> RollRecord {
        let base = RollRecord { at, label: self.label.clone(), pool: self.pool, soak: self.soak, ..Default::default() };
        if let Some(score) = self.initiative {
            return RollRecord { initiative: Some(score), dice: dice::initiative(rng, score, self.pool).1, ..base };
        }
        let push = self.edge && edge.is_some();
        let limit = self.limit.filter(|_| !push);
        let edge = edge.filter(|_| push);
        let r = dice::roll(rng, self.pool + edge.unwrap_or(0), self.edge, limit);
        RollRecord { edge, rule_of_six: self.edge, limit, dice: r.dice, ..base }
    }
}

/// The most dice a pool rolls.
const MOST_DICE: i32 = 200;

impl Values {
    /// The dice of a roll (not of [`What::Dice`], which add up) for the
    /// character `from` (with what it can roll). `None`: it needs a
    /// character, or rolls nothing.
    pub fn ready(&self, from: Option<(&Character, &Sheet, &[RollTarget])>) -> Option<Ready> {
        let label = |what: &str| {
            let text = match (what, self.note.as_str()) {
                ("", n) => n.to_owned(),
                (w, "") => w.to_owned(),
                (w, n) => format!("{w} ({n})"),
            };
            dice::label_with_threshold(&text, self.threshold)
        };
        let pool = |n: i32| n.saturating_add(self.bonus).clamp(0, MOST_DICE) as u32;
        match self.what.as_ref()? {
            What::Dice(_) => None,
            What::Pool(n) => Some(Ready { label: label(""), pool: pool(i32::try_from(*n).unwrap_or(MOST_DICE)), limit: self.limit, edge: self.edge, ..Default::default() }),
            What::Target { key, label: name, .. } => {
                let (ch, sheet, targets) = from?;
                let t = roll_targets::find_any(targets, key, name);
                let limit = self.limit.or(t.limit.map(|l| l.max(0) as u32));
                let base = Ready { label: label(&t.label), pool: pool(t.pool), limit, edge: self.edge, ..Default::default() };
                Some(match (t.how, self.damage) {
                    (How::Initiative(d), _) => Ready { pool: d.clamp(1, 5) as u32, limit: None, edge: false, initiative: Some(t.pool.saturating_add(self.bonus)), ..base },
                    (How::Soak, Some(a)) => {
                        let inc = roll_targets::soak(ch, sheet, a);
                        Ready { pool: pool(inc.soak_pool), soak: Some(Soaking { dv: inc.dv, physical: a.physical, ap: a.ap, to_stun: inc.converted }), ..base }
                    }
                    _ => base,
                })
            }
        }
    }
}

/// The arguments' values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Values {
    pub what: Option<What>,
    /// The characters named, as they are called ([`EVERYONE`] may be one).
    pub who: Vec<String>,
    pub damage: Option<Attack>,
    pub bonus: i32,
    pub threshold: Option<u32>,
    pub limit: Option<u32>,
    pub edge: bool,
    pub note: String,
    pub member: Option<String>,
    pub text: String,
}

/// A command as read.
#[derive(Debug, Clone)]
pub struct Line {
    pub spec: &'static CommandSpec,
    /// The command's own place, with the slash.
    pub head: Range<usize>,
    pub blocks: Vec<Block>,
    pub values: Values,
    /// The first required argument that is not there, and what to say.
    pub missing: Option<(Arg, Problem)>,
    /// Why the command cannot be used here at all.
    pub refused: Option<Problem>,
}

impl Line {
    pub fn has(&self, a: Arg) -> bool {
        self.blocks.iter().any(|b| b.arg == a)
    }

    /// The first thing that keeps it from being sent.
    pub fn problem(&self) -> Option<&Problem> {
        self.refused.as_ref().or_else(|| self.blocks.iter().find_map(|b| b.problem.as_ref())).or(self.missing.as_ref().map(|m| &m.1))
    }

    /// The arguments it can still take, in the table's order: those that
    /// make sense with what is rolled.
    pub fn open(&self) -> Vec<&'static ArgSpec> {
        let how = match &self.values.what {
            Some(What::Target { how, .. }) => Some(*how),
            _ => None,
        };
        let adds = matches!(self.values.what, Some(What::Dice(_)));
        self.spec
            .args
            .iter()
            .filter(|a| !self.has(a.arg) || a.arg == Arg::Who)
            .filter(|a| match a.arg {
                Arg::Damage => how == Some(How::Soak),
                Arg::Who => !self.has(Arg::Who) && !adds,
                Arg::Threshold | Arg::Limit | Arg::Edge => !adds && !matches!(how, Some(How::Initiative(_))),
                Arg::Bonus | Arg::Note => !adds,
                _ => true,
            })
            .collect()
    }
}

/// The composer's text.
#[derive(Debug, Clone)]
pub enum Read {
    /// Nothing, or a message.
    Message,
    /// A command's name, not finished or not known.
    Name { head: Range<usize>, problem: Problem },
    Command(Box<Line>),
}

impl Read {
    pub fn line(&self) -> Option<&Line> {
        match self {
            Read::Command(l) => Some(l),
            _ => None,
        }
    }
}

/// Whether `cmd` is of use here.
pub fn refused(cmd: Cmd, gm: bool, online: bool) -> Option<Problem> {
    match cmd {
        Cmd::Ask if !gm => problem(GM_ONLY, ""),
        Cmd::ToGm if gm => problem(PLAYER_ONLY, ""),
        Cmd::Whisper | Cmd::ToGm if !online => problem(ONLINE_ONLY, ""),
        _ => None,
    }
}

/// Read the composer's text.
pub fn read(text: &str, known: &Known) -> Read {
    let lead = text.len() - text.trim_start().len();
    if !text[lead..].starts_with('/') {
        return Read::Message;
    }
    let end = text[lead..].find(char::is_whitespace).map_or(text.len(), |i| lead + i);
    let head = lead..end;
    let name = text[lead + 1..end].to_ascii_lowercase();
    let found = COMMANDS.iter().find(|c| c.name == name).map(|c| (c.cmd, Habit::default())).or_else(|| alias(&name));
    let Some((cmd, habit)) = found else {
        let p = if name.is_empty() { problem(SAY_COMMAND, "") } else { problem(NO_COMMAND, &text[lead + 1..end]) };
        return Read::Name { head, problem: p.expect("one of two") };
    };
    let mut r = Reader { text, at: end, known, habit, blocks: Vec::new(), v: Values::default(), targets: Rc::new(Vec::new()) };
    match cmd {
        Cmd::Roll | Cmd::Ask => {
            // The names first (they may stand anywhere): what can be
            // rolled is theirs.
            r.roll();
            r.targets = (known.targets)(&r.v.who);
            (r.at, r.blocks, r.v) = (end, Vec::new(), Values::default());
            r.roll();
            r.settle(cmd);
        }
        Cmd::Whisper => {
            r.member();
            r.rest();
        }
        Cmd::ToGm | Cmd::Emote => r.rest(),
        Cmd::Clear | Cmd::Help => {}
    }
    let (blocks, values) = (r.blocks, r.v);
    let mut line = Line { spec: spec(cmd), head, blocks, values, missing: None, refused: refused(cmd, known.gm, known.online) };
    line.missing = line.spec.args.iter().filter(|a| a.required && !line.has(a.arg)).find_map(|a| {
        let p = match a.arg {
            Arg::What => problem(SAY_WHAT, ""),
            Arg::Who => problem(SAY_WHO, ""),
            Arg::Member => problem(SAY_MEMBER, ""),
            _ => problem(SAY_TEXT, ""),
        };
        p.map(|p| (a.arg, p))
    });
    // A roll from a sheet needs a character.
    if cmd == Cmd::Roll && line.missing.is_none() && !line.has(Arg::Who) && known.own.is_none() && matches!(line.values.what, Some(What::Target { .. })) {
        line.missing = problem(PICK, "").map(|p| (Arg::Who, p));
    }
    Read::Command(Box::new(line))
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    known: &'a Known<'a>,
    habit: Habit,
    blocks: Vec<Block>,
    v: Values,
    targets: Rc<Vec<RollTarget>>,
}

/// Whether `s` starts with `name` as a whole (any case).
fn starts(s: &str, name: &str) -> bool {
    !name.is_empty() && s.get(..name.len()).is_some_and(|x| x.eq_ignore_ascii_case(name) || x.to_lowercase() == name.to_lowercase()) && s[name.len()..].chars().next().is_none_or(|c| c.is_whitespace() || matches!(c, ',' | '@' | '"'))
}

/// A signed number: "+2", "-3", "−3".
fn signed(w: &str) -> Option<i32> {
    let w = w.replace('−', "-");
    let digits = w.strip_prefix(['+', '-'])?;
    (!digits.is_empty() && digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| w.parse().ok()).flatten()
}

/// A number after `lead`: "t3" with "t".
fn lettered(w: &str, lead: char) -> Option<u32> {
    let d = w.strip_prefix(lead)?;
    (!d.is_empty() && d.len() <= 3 && d.bytes().all(|b| b.is_ascii_digit())).then(|| d.parse().ok()).flatten()
}

/// Part of a dice expression: "12", "2d6", "d20", "2d20kh1", "8d6+2".
fn dicey(w: &str) -> bool {
    let w = w.to_ascii_lowercase();
    let mut c = w.chars();
    let lead = match c.next() {
        Some('d') => c.next().is_some_and(|c| c.is_ascii_digit()),
        Some(c) => c.is_ascii_digit(),
        None => false,
    };
    lead && w.chars().all(|c| c.is_ascii_digit() || "dkhl+-x*/".contains(c))
}

/// "8P", "6s", "10S(e)": the value, and whether it is Physical.
fn damage_code(w: &str) -> Option<(i32, bool)> {
    let w = w.to_ascii_lowercase();
    let w = w.strip_suffix("(e)").or_else(|| w.strip_suffix("(f)")).unwrap_or(&w);
    let physical = w.ends_with('p');
    let n = w.strip_suffix(['p', 's'])?;
    (!n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse().ok()).flatten().map(|n| (n, physical))
}

impl Reader<'_> {
    fn skip(&mut self) {
        let s = &self.text[self.at..];
        self.at += s.len() - s.trim_start().len();
    }

    fn left(&self) -> &str {
        &self.text[self.at..]
    }

    /// The word at `at`.
    fn word_at(&self, at: usize) -> &str {
        let s = &self.text[at..];
        &s[..s.find(char::is_whitespace).unwrap_or(s.len())]
    }

    /// The word after the one ending at `end`, and where it starts.
    fn next_word(&self, end: usize) -> (usize, &str) {
        let s = &self.text[end..];
        let at = end + (s.len() - s.trim_start().len());
        (at, self.word_at(at))
    }

    fn push(&mut self, arg: Arg, end: usize, value: impl Into<String>, problem: Option<Problem>) {
        let twice = !matches!(arg, Arg::Who | Arg::Bonus | Arg::Note) && self.blocks.iter().any(|b| b.arg == arg);
        let problem = if twice { self::problem(TWICE, "") } else { problem };
        self.blocks.push(Block { arg, span: self.at..end, value: value.into(), problem });
        self.at = end;
    }

    /// The longest of `names` at `at`.
    fn name_at(&self, at: usize, names: &[String]) -> Option<String> {
        let s = &self.text[at..];
        let all = names.iter().filter(|n| starts(s, n)).max_by_key(|n| n.len()).cloned();
        all.or_else(|| starts(s, EVERYONE).then(|| EVERYONE.to_owned()).filter(|_| self.known.gm))
    }

    fn who(&mut self, name_from: usize, name: String) {
        let end = name_from + name.len();
        if self.v.who.contains(&name) {
            self.push(Arg::Who, end, name, problem(TWICE, ""));
        } else {
            self.v.who.push(name.clone());
            self.push(Arg::Who, end, name, None);
        }
    }

    /// The arguments of a roll, in any order.
    fn roll(&mut self) {
        if self.habit.initiative {
            self.v.what = Some(What::Target { key: "init:physical".into(), label: "Initiative".into(), how: How::Initiative(1) });
            let at = self.at;
            self.blocks.push(Block { arg: Arg::What, span: at..at, value: "Initiative".into(), problem: None });
        }
        let mut names = self.habit.bare_names;
        loop {
            self.skip();
            if self.at >= self.text.len() {
                return;
            }
            if names {
                if let Some(n) = self.name_at(self.at, self.known.characters) {
                    self.who(self.at, n);
                    self.skip();
                    if self.left().starts_with(',') {
                        self.at += 1;
                        continue;
                    }
                }
                names = false;
                continue;
            }
            match self.left().chars().next() {
                Some('"' | '“' | '„') => self.note(),
                Some('@') => self.at_name(),
                _ => self.word(),
            }
        }
    }

    fn at_name(&mut self) {
        let from = self.at + 1;
        if let Some(n) = self.name_at(from, self.known.characters) {
            self.who(from, n);
            return;
        }
        let w = self.word_at(from).trim_end_matches(',').to_owned();
        let end = from + w.len();
        let p = if w.is_empty() { problem(NO_NAME, "") } else { problem(NO_CHARACTER, &w) };
        self.push(Arg::Who, end.max(from), w, p);
    }

    fn note(&mut self) {
        let s = self.left();
        let open = s.chars().next().map_or(1, char::len_utf8);
        let (inner, end, p) = match s[open..].find(['"', '”', '“']) {
            Some(i) => (s[open..open + i].to_owned(), self.at + open + i + s[open + i..].chars().next().map_or(1, char::len_utf8), None),
            None => (s[open..].to_owned(), self.text.len(), problem(NO_CLOSE, "")),
        };
        self.add_note(&inner);
        self.push(Arg::Note, end, inner, p);
    }

    fn add_note(&mut self, s: &str) {
        let s = s.trim();
        if !s.is_empty() {
            if !self.v.note.is_empty() {
                self.v.note.push(' ');
            }
            self.v.note.push_str(s);
        }
    }

    /// One of the short arguments at `at`: its kind and where it ends.
    /// `free`: what is rolled is still to come, so the one-letter forms
    /// ("l 6") need their number to count.
    fn short(&self, at: usize, free: bool) -> Option<(Arg, usize, i32)> {
        let w = self.word_at(at);
        let lw = w.to_lowercase();
        let end = at + w.len();
        if let Some(n) = signed(&lw) {
            return Some((Arg::Bonus, end, n));
        }
        if matches!(lw.as_str(), "+" | "-" | "−") {
            let (a, n) = self.next_word(end);
            let v: i32 = n.parse().ok().filter(|v| (0..1000).contains(v))?;
            return Some((Arg::Bonus, a + n.len(), if lw == "+" { v } else { -v }));
        }
        if let Some(n) = lettered(&lw, 't') {
            return Some((Arg::Threshold, end, n as i32));
        }
        if let Some(n) = lettered(&lw, 'l') {
            return Some((Arg::Limit, end, n as i32));
        }
        let long = match lw.as_str() {
            "threshold" | "th" | "vs" => Some(Arg::Threshold),
            "limit" | "l" => Some(Arg::Limit),
            _ => None,
        };
        if let Some(a) = long {
            let (from, n) = self.next_word(end);
            return match n.parse::<u32>().ok().filter(|v| *v < 1000) {
                Some(v) => Some((a, from + n.len(), v as i32)),
                None if free || lw.len() < 3 => None,
                None => Some((a, end, -1)),
            };
        }
        if lw == "edge" || (!free && matches!(lw.as_str(), "e" | "!")) {
            return Some((Arg::Edge, end, 0));
        }
        None
    }

    fn word(&mut self) {
        let free = self.v.what.is_none() && !self.blocks.iter().any(|b| b.arg == Arg::What);
        let w = self.word_at(self.at).to_owned();
        let end = self.at + w.len();
        if let Some((dv, physical)) = damage_code(&w) {
            // The signed number right after the code is its AP.
            let (from, n) = self.next_word(end);
            let ln = n.to_lowercase();
            let bare = ln.strip_prefix("ap").unwrap_or(&ln);
            let (ap, end) = if ln == "ap" {
                let (from, n) = self.next_word(from + n.len());
                signed(n).or_else(|| n.parse().ok()).map_or((0, end), |v| (v, from + n.len()))
            } else {
                signed(bare).map_or((0, end), |v| (v, from + n.len()))
            };
            self.v.damage = Some(Attack { dv, physical, ap });
            let shown = format!("{dv}{}{}", if physical { "P" } else { "S" }, if ap == 0 { String::new() } else { format!(" AP {ap:+}") });
            self.push(Arg::Damage, end, shown, None);
            return;
        }
        if free && dicey(&w) {
            self.dice(&w, end);
            return;
        }
        if let Some((a, end, n)) = self.short(self.at, free) {
            let p = if n < 0 && a != Arg::Bonus { problem(NUMBER, &w) } else { None };
            let shown = match a {
                Arg::Bonus => {
                    self.v.bonus = self.v.bonus.saturating_add(n);
                    format!("{n:+}")
                }
                Arg::Threshold => {
                    self.v.threshold = u32::try_from(n).ok();
                    n.max(0).to_string()
                }
                Arg::Limit => {
                    self.v.limit = u32::try_from(n).ok();
                    n.max(0).to_string()
                }
                _ => {
                    self.v.edge = true;
                    "Edge".into()
                }
            };
            self.push(a, end, shown, p);
            return;
        }
        if free {
            self.target();
            return;
        }
        // Loose words after what is rolled: a note.
        let end = self.words_end(false);
        let words = self.text[self.at..end].to_owned();
        self.add_note(&words);
        self.push(Arg::Note, end, words, None);
    }

    /// Where the words at `at` end: before the next argument.
    fn words_end(&self, free: bool) -> usize {
        let mut end = self.at;
        loop {
            let (from, w) = if end == self.at { (self.at, self.word_at(self.at)) } else { self.next_word(end) };
            if w.is_empty() || (end > self.at && (w.starts_with(['@', '"', '“', '„']) || self.short(from, free).is_some() || damage_code(w).is_some())) {
                return end;
            }
            // (A name joined to the word: "Pistols@Munin".)
            match w.find('@') {
                Some(i) if i > 0 => return from + i,
                _ => end = from + w.len(),
            }
        }
    }

    fn dice(&mut self, w: &str, end: usize) {
        let mut expr = w.to_owned();
        let mut end = end;
        // Plain numbers count dice, and a "+2" after them is a bonus; with
        // a d among them, the signed terms that follow belong to them.
        if w.to_ascii_lowercase().contains('d') {
            loop {
                let (from, n) = self.next_word(end);
                if let Some(rest) = n.strip_prefix(['+', '-']) {
                    if rest.is_empty() {
                        let (from2, m) = self.next_word(from + n.len());
                        if dicey(m) {
                            expr.push_str(n);
                            expr.push_str(m);
                            end = from2 + m.len();
                            continue;
                        }
                    } else if dicey(rest) {
                        expr.push_str(n);
                        end = from + n.len();
                        continue;
                    }
                }
                break;
            }
        }
        match pool_count(&expr, self.habit.pool) {
            Some(n) => {
                self.v.what = Some(What::Pool(n));
                self.push(Arg::What, end, n.to_string(), None);
            }
            None if self.habit.pool => self.push(Arg::What, end, expr, problem(POOL_ONLY, "")),
            None => match dice_expr::check(&expr) {
                Ok(tidy) => {
                    self.v.what = Some(What::Dice(tidy.clone()));
                    self.push(Arg::What, end, tidy, None);
                }
                Err(_) => self.push(Arg::What, end, expr.clone(), problem(EXPR, expr)),
            },
        }
    }

    /// Something on the sheet: the longest name that fits here.
    fn target(&mut self) {
        let s = self.left();
        let names = |t: &RollTarget| std::iter::once(t.label.as_str()).chain(t.aka.iter().copied()).chain(std::iter::once(t.key.as_str())).filter(|n| starts(s, n)).map(str::len).max();
        let best = self.targets.iter().filter_map(|t| names(t).map(|n| (n, t))).fold(None, |b: Option<(usize, &RollTarget)>, x| if b.is_none_or(|b| x.0 > b.0) { Some(x) } else { b });
        if let Some((n, t)) = best {
            let (key, label, how) = (t.key.clone(), t.label.clone(), t.how);
            self.v.what = Some(What::Target { key, label: label.clone(), how });
            let end = self.at + n;
            self.push(Arg::What, end, label, None);
            return;
        }
        let end = self.words_end(true);
        let words = self.text[self.at..end].trim_end_matches(',').to_owned();
        let p = if self.habit.pool { problem(POOL_ONLY, "") } else { problem(NO_TARGET, &words) };
        self.push(Arg::What, self.at + words.len().max(1), words, p);
    }

    /// What only shows once everything is read.
    fn settle(&mut self, cmd: Cmd) {
        // "/r edge": the attribute, not Push the Limit on nothing.
        if self.v.what.is_none() && !self.blocks.iter().any(|b| b.arg == Arg::What) {
            if let (Some(b), Some(t)) = (self.blocks.iter_mut().find(|b| b.arg == Arg::Edge), roll_targets::find(&self.targets, "attr:EDG", "")) {
                b.arg = Arg::What;
                b.value.clone_from(&t.label);
                self.v.edge = false;
                self.v.what = Some(What::Target { key: t.key.clone(), label: t.label.clone(), how: t.how });
                // (A second one is Push the Limit after all.)
                if let Some(b) = self.blocks.iter_mut().find(|b| b.arg == Arg::Edge) {
                    b.problem = None;
                    self.v.edge = true;
                }
            }
        }
        // "/init" with nobody named: the GM's is the encounter's.
        if self.habit.initiative && self.known.gm && self.v.who.is_empty() && !self.blocks.iter().any(|b| b.arg == Arg::Who) {
            self.v.who.push(EVERYONE.to_owned());
        }
        let adds = matches!(self.v.what, Some(What::Dice(_)));
        let how = match &self.v.what {
            Some(What::Target { how, .. }) => Some(*how),
            _ => None,
        };
        for b in self.blocks.iter_mut().filter(|b| b.problem.is_none()) {
            b.problem = match b.arg {
                Arg::Bonus | Arg::Threshold | Arg::Limit | Arg::Edge | Arg::Note if adds => problem(ADDS_UP, ""),
                Arg::Threshold | Arg::Limit | Arg::Edge if matches!(how, Some(How::Initiative(_))) => problem(INITIATIVE_PLAIN, ""),
                Arg::Damage if self.v.what.is_some() && how != Some(How::Soak) => problem(DAMAGE_SOAK, ""),
                Arg::What if cmd == Cmd::Ask && how.is_none() => problem(ASK_SHEET, ""),
                Arg::What if cmd == Cmd::Ask && matches!(how, Some(How::Initiative(_))) => problem(ASK_INITIATIVE, ""),
                _ => None,
            };
        }
    }

    fn member(&mut self) {
        self.skip();
        let from = self.at + usize::from(self.left().starts_with('@'));
        if from >= self.text.len() && from == self.at {
            return;
        }
        let s = &self.text[from..];
        if let Some(n) = self.known.members.iter().filter(|n| starts(s, n)).max_by_key(|n| n.len()).cloned() {
            self.v.member = Some(n.clone());
            self.push(Arg::Member, from + n.len(), n, None);
            return;
        }
        let w = self.word_at(from).to_owned();
        let p = if w.is_empty() { problem(NO_NAME, "") } else { problem(NO_MEMBER, &w) };
        self.push(Arg::Member, from + w.len(), w, p);
    }

    fn rest(&mut self) {
        self.skip();
        let s = self.left().trim_end().to_owned();
        if !s.is_empty() {
            self.v.text.clone_from(&s);
            self.push(Arg::Text, self.at + s.len(), s, None);
        }
    }
}

/// How many dice `expr` counts for hits: whole numbers (`12`, `12+2-1`)
/// or d6 terms (`20d6`, `8d6+2d6`). `None` when it mixes the two (they
/// add up) or has other dice. `force`: a mix counts too.
fn pool_count(expr: &str, force: bool) -> Option<u32> {
    let (mut total, mut numbers, mut dice) = (0i64, false, false);
    let s = expr.to_ascii_lowercase();
    for t in s.split_inclusive(['+', '-']).scan('+', |sign, t| {
        let now = *sign;
        *sign = t.chars().last().unwrap_or('+');
        Some((now, t.trim_end_matches(['+', '-']).to_owned()))
    }) {
        let n: i64 = match t.1.split_once('d') {
            None => {
                numbers = true;
                t.1.parse().ok()?
            }
            Some((count, "6")) => {
                dice = true;
                if count.is_empty() { 1 } else { count.parse().ok()? }
            }
            Some(_) => return None,
        };
        total += if t.0 == '-' { -n } else { n };
    }
    if numbers && dice && !force {
        return None;
    }
    u32::try_from(total.clamp(1, 100)).ok()
}

/// Where the cursor is: the block it is in, or the argument that comes
/// next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub arg: Option<Arg>,
    /// Its block (`None`: not written yet).
    pub block: Option<usize>,
}

/// The argument the cursor (a byte place) is on.
pub fn focus(text: &str, line: &Line, cursor: usize) -> Focus {
    // The block it is in, or right behind.
    if let Some(i) = line.blocks.iter().rposition(|b| b.span.start < cursor && cursor <= b.span.end) {
        return Focus { arg: Some(line.blocks[i].arg), block: Some(i) };
    }
    // Words that don't name anything yet go on after a space ("Assault ").
    if let Some(i) = line.blocks.iter().rposition(|b| matches!(b.arg, Arg::What | Arg::Who | Arg::Member) && b.problem.is_some() && !b.value.is_empty() && b.span.end < cursor && text.get(b.span.end..cursor).is_some_and(|s| s.trim().is_empty())) {
        return Focus { arg: Some(line.blocks[i].arg), block: Some(i) };
    }
    Focus { arg: line.missing.as_ref().map(|m| m.0), block: None }
}

/// Something that may go where the cursor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    /// On the right: the dice, what a command does.
    pub note: String,
    /// The text it puts there, and in place of what.
    pub insert: String,
    pub replace: Range<usize>,
}

/// The most suggestions shown.
const MOST: usize = 40;

/// What may go where the cursor is (`sel`: what is selected, bytes; empty
/// at the cursor); nothing when the argument there is finished or free
/// text. A block selected as a whole takes everything of its kind.
pub fn suggest(text: &str, read: &Read, sel: Range<usize>, known: &Known) -> Vec<Suggestion> {
    let cursor = sel.end;
    match read {
        Read::Message => Vec::new(),
        Read::Name { head, .. } => {
            let typed = text[head.start + 1..head.end].to_lowercase();
            commands(known).filter(|c| c.name.starts_with(&typed) || (typed.len() > 1 && c.title.to_lowercase().contains(&typed))).map(|c| Suggestion { label: format!("/{}", c.name), note: c.title.into(), insert: format!("/{} ", c.name), replace: head.clone() }).collect()
        }
        Read::Command(line) => {
            // Right behind a short name that others start with too.
            if cursor <= line.head.end {
                return Vec::new();
            }
            let f = focus(text, line, cursor);
            let block = f.block.map(|i| &line.blocks[i]);
            let at = block.map_or(cursor..cursor, |b| b.span.start..b.span.end.max(cursor));
            let whole = block.is_some_and(|b| !sel.is_empty() && sel.start <= b.span.start && b.span.end <= sel.end);
            let typed = block.filter(|_| !whole).map_or(String::new(), |b| text[b.span.clone()].trim_start_matches('@').trim().to_lowercase());
            let done = block.is_some_and(|b| b.problem.is_none()) && !whole;
            let mut out = match f.arg {
                Some(Arg::What) => targets(&(known.targets)(&line.values.who), &typed, line.spec.cmd),
                Some(Arg::Who) => names(known.characters.iter().filter(|n| !line.values.who.contains(n)), &typed).into_iter().chain((known.gm && EVERYONE.starts_with(&typed) && line.values.who.is_empty()).then(|| (format!("@{EVERYONE}"), String::new()))).collect(),
                Some(Arg::Member) => names(known.members.iter(), &typed),
                _ => Vec::new(),
            };
            if done {
                // It names something: only longer names that begin so.
                out.retain(|(l, _)| l.trim_start_matches('@').to_lowercase().starts_with(&typed) && l.trim_start_matches('@').len() > typed.len());
            }
            // One character's dice; several have their own.
            if line.values.who.len() > 1 || line.values.who.iter().any(|w| w == EVERYONE) || (line.values.who.is_empty() && known.own.is_none()) {
                out.iter_mut().for_each(|(_, note)| note.clear());
            }
            let space = if text.get(at.end..).is_some_and(|s| s.starts_with(char::is_whitespace)) { "" } else { " " };
            out.into_iter().take(MOST).map(|(label, note)| Suggestion { insert: format!("{label}{space}"), label, note, replace: at.clone() }).collect()
        }
    }
}

/// The commands of use here, in the table's order.
pub fn commands<'k>(known: &'k Known) -> impl Iterator<Item = &'static CommandSpec> + 'k {
    COMMANDS.iter().filter(|c| refused(c.cmd, known.gm, known.online).is_none())
}

fn names<'n>(all: impl Iterator<Item = &'n String>, typed: &str) -> Vec<(String, String)> {
    let mut out: Vec<(usize, &String)> = all.filter_map(|n| rank(n, typed).map(|r| (r, n))).collect();
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|(_, n)| (format!("@{n}"), String::new())).collect()
}

/// How well `typed` finds `name`: its start, a word's start, inside.
fn rank(name: &str, typed: &str) -> Option<usize> {
    let n = name.to_lowercase();
    if n.starts_with(typed) {
        Some(0)
    } else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(typed)) {
        Some(1)
    } else {
        n.contains(typed).then_some(2)
    }
}

fn targets(all: &[RollTarget], typed: &str, cmd: Cmd) -> Vec<(String, String)> {
    let mut out: Vec<(usize, &RollTarget)> = all
        .iter()
        .filter(|t| cmd != Cmd::Ask || !matches!(t.how, How::Initiative(_)))
        // Specialisations once their skill is written.
        .filter(|t| !typed.is_empty() || !t.key.contains('/'))
        .filter_map(|t| std::iter::once(t.label.as_str()).chain(t.aka.iter().copied()).filter_map(|n| rank(n, typed)).min().map(|r| (r, t)))
        .collect();
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|(_, t)| (t.label.clone(), if cmd == Cmd::Ask { String::new() } else { dice_text(t) })).collect()
}

/// "14 [7]" (the limit), "11 + 2d6".
pub fn dice_text(t: &RollTarget) -> String {
    match (t.how, t.limit) {
        (How::Initiative(d), _) => format!("{} + {d}d6", t.pool),
        (_, Some(l)) => format!("{} [{l}]", t.pool),
        (_, None) => t.pool.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Rc<Vec<RollTarget>> {
        let t = |key: &str, label: &str, aka: &'static [&'static str], how: How| RollTarget { key: key.into(), label: label.into(), aka, pool: 9, how, ..Default::default() };
        Rc::new(vec![
            t("init:physical", "Initiative", &["init"], How::Initiative(2)),
            t("test:defense", "Defense", &[], How::Pool),
            t("test:defense-dodge", "Defense: Dodge", &["dodge"], How::Pool),
            t("test:soak", "Damage Resistance", &["soak"], How::Soak),
            t("skill:Pistols", "Pistols", &[], How::Pool),
            t("skill:Pistols/Revolvers", "Pistols (Revolvers)", &[], How::Pool),
            t("skill:Assault Rifles", "Assault Rifles", &[], How::Pool),
            t("attr:EDG", "Edge", &["EDG"], How::Pool),
            t("weapon:1", "Ares Predator V", &[], How::Pool),
        ])
    }

    fn with<R>(gm: bool, own: Option<&str>, f: impl FnOnce(&Known) -> R) -> R {
        let characters: Vec<String> = ["Munin", "Ganger", "Ganger 2", "Raven Black"].map(String::from).to_vec();
        let members: Vec<String> = ["Anna", "Raven Black"].map(String::from).to_vec();
        f(&Known { gm, online: true, characters: &characters, members: &members, own, targets: &|_| table() })
    }

    fn line(s: &str) -> Line {
        with(true, Some("Munin"), |k| match read(s, k) {
            Read::Command(l) => *l,
            r => panic!("{s}: {r:?}"),
        })
    }

    /// The values of a line without anything wrong.
    fn good(s: &str) -> Values {
        let l = line(s);
        assert_eq!(l.problem(), None, "{s}: {l:?}");
        l.values
    }

    fn bad(s: &str) -> &'static str {
        line(s).problem().unwrap_or_else(|| panic!("{s} reads as right")).text
    }

    fn key(v: &Values) -> &str {
        match &v.what {
            Some(What::Target { key, .. }) => key,
            w => panic!("{w:?}"),
        }
    }

    #[test]
    fn arguments_in_any_order() {
        let want = good("/r Pistols +2 t3 l6 edge \"in the dark\" @Munin @Ganger 2");
        assert_eq!((key(&want), want.bonus, want.threshold, want.limit, want.edge, want.note.as_str()), ("skill:Pistols", 2, Some(3), Some(6), true, "in the dark"));
        assert_eq!(want.who, ["Munin", "Ganger 2"], "the longest name");
        assert_eq!(good("/r @Munin edge l6 t3 \"in the dark\" Pistols @ganger 2 +2"), want);
        assert_eq!(good("/r +2 pistols@Munin @Ganger 2 threshold 3 limit 6 edge in the dark"), want, "loose words after it are the note");
        assert_eq!(good("/r Pistols +2 - 1").bonus, 1);
    }

    #[test]
    fn dice_or_a_pool() {
        for (s, n) in [("/r 12", 12), ("/r 12d6", 12), ("/r 12+2", 14), ("/r 8d6+2d6", 10), ("/r 8d6 + 2d6", 10), ("/sr 6d6+2", 8)] {
            assert_eq!(good(s).what, Some(What::Pool(n)), "{s}");
        }
        let v = good("/r 12 +2 Pistols t2");
        assert_eq!((v.what, v.bonus, v.note.as_str(), v.threshold), (Some(What::Pool(12)), 2, "Pistols", Some(2)), "+2 after a count is a bonus");
        for (s, e) in [("/r 2d6 + 3", "2d6 + 3"), ("/r 2d6 +3", "2d6 + 3"), ("/r 1d6+10", "1d6 + 10"), ("/r 2d20kh1", "2d20kh1"), ("/r d20", "1d20")] {
            assert!(matches!(good(s).what, Some(What::Dice(x)) if x.replace(' ', "").ends_with(&e.replace(' ', "")[1..])), "{s}");
        }
        assert_eq!(bad("/r 2d6 + 3 t3"), ADDS_UP);
        assert_eq!(bad("/r 3x6"), EXPR);
        assert_eq!(bad("/sr 2d8"), POOL_ONLY);
        assert_eq!(good("/sr Pistols"), good("/r Pistols"));
    }

    #[test]
    fn soak_takes_damage_and_ap() {
        let hit = |dv, physical, ap| Some(Attack { dv, physical, ap });
        for s in ["/r soak 8P -4 @Munin", "/r @Munin 8p ap-4 soak", "/r soak 8P AP -4 @Munin"] {
            let v = good(s);
            assert_eq!((key(&v), v.damage, v.bonus), ("test:soak", hit(8, true, -4), 0), "{s}");
        }
        let v = good("/r soak 6S +2 -1");
        assert_eq!((v.damage, v.bonus), (hit(6, false, 2), -1), "only the first number is the AP");
        assert!(good("/r soak").damage.is_none());
        assert_eq!(bad("/r Pistols 8P"), DAMAGE_SOAK);
    }

    #[test]
    fn names_that_clash() {
        assert_eq!(key(&good("/r Edge")), "attr:EDG", "the attribute");
        let v = good("/r edge Pistols");
        assert!(v.edge && key(&v) == "skill:Pistols");
        let v = good("/r Edge edge");
        assert!(key(&v) == "attr:EDG" && v.edge);
        assert_eq!(key(&good("/r dodge")), "test:defense-dodge");
        assert_eq!(key(&good("/r Defense: Dodge")), "test:defense-dodge", "the longest name");
        assert_eq!(key(&good("/r Pistols (Revolvers) t2")), "skill:Pistols/Revolvers");
        assert_eq!(key(&good("/r ares predator v")), "weapon:1");
        assert_eq!(bad("/r Pistls t2"), NO_TARGET);
        assert_eq!(line("/r Pistls t2").values.threshold, Some(2));
    }

    #[test]
    fn who_rolls() {
        with(true, None, |k| {
            let Read::Command(l) = read("/r Pistols", k) else { panic!() };
            assert_eq!(l.missing.as_ref().map(|m| (m.0, m.1.text)), Some((Arg::Who, PICK)));
            let Read::Command(l) = read("/r 12", k) else { panic!() };
            assert!(l.problem().is_none(), "plain dice need nobody");
        });
        assert_eq!(bad("/r Pistols @Nobody"), NO_CHARACTER);
        assert_eq!(bad("/r Pistols @Munin @munin"), TWICE);
        assert_eq!(bad("/r Pistols t2 t3"), TWICE);
        assert_eq!(bad("/r initiative t2"), INITIATIVE_PLAIN);
        assert_eq!(bad("/ask Pistols"), SAY_WHO);
        assert_eq!(good("/ask @everyone Pistols t2").who, [EVERYONE]);
        assert_eq!(bad("/ask @Munin 12"), ASK_SHEET);
        with(false, Some("Munin"), |k| assert_eq!(read("/ask @Munin Pistols", k).line().unwrap().refused.as_ref().unwrap().text, GM_ONLY));
    }

    #[test]
    fn messages() {
        let v = good("/w @Raven Black meet me");
        assert_eq!((v.member.as_deref(), v.text.as_str()), (Some("Raven Black"), "meet me"));
        assert_eq!(good("/whisper anna hi").member.as_deref(), Some("Anna"));
        assert_eq!(bad("/w @Nobody hi"), NO_MEMBER);
        assert_eq!(bad("/w @Anna"), SAY_TEXT);
        assert_eq!(good("/me waves").text, "waves");
        assert_eq!(bad("/gm hi"), PLAYER_ONLY);
        with(true, None, |k| {
            assert!(matches!(read("hoi", k), Read::Message));
            assert!(matches!(read("/nope", k), Read::Name { .. }));
            assert_eq!(read("/help", k).line().unwrap().spec.cmd, Cmd::Help);
        });
    }

    #[test]
    fn old_names_read_the_same() {
        assert_eq!(good("/rn ganger, Munin Pistols +2 t3"), good("/r @Ganger @Munin Pistols +2 t3"));
        assert_eq!(good("/rr Raven Black, Munin Defense against 3 hits"), good("/ask @Raven Black @Munin Defense \"against 3 hits\""));
        assert_eq!(good("/rs Pistols t2"), good("/r Pistols t2"));
        assert_eq!(good("/sr 9 limit 4 edge Pistols"), good("/r 9 l4 edge \"Pistols\""));
        assert_eq!(good("/init").who, [EVERYONE], "the GM's is the encounter's");
        with(false, Some("Munin"), |k| {
            let l = read("/init", k);
            assert!(l.line().unwrap().values.who.is_empty());
        });
    }

    fn labels(s: &str) -> Vec<String> {
        with(true, Some("Munin"), |k| suggest(s, &read(s, k), s.len()..s.len(), k).into_iter().map(|x| x.label).collect())
    }

    fn taken(s: &str) -> String {
        with(true, Some("Munin"), |k| {
            let x = suggest(s, &read(s, k), s.len()..s.len(), k).into_iter().next().unwrap_or_else(|| panic!("nothing for {s}"));
            let mut t = s.to_owned();
            t.replace_range(x.replace, &x.insert);
            t
        })
    }

    /// What a command comes to for a character, and its dice.
    #[test]
    fn ready_to_roll() {
        let Ok(engine) = crate::engine::Engine::load() else { return };
        let ch = Character::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Munin_Career.chum5")).unwrap();
        let sheet = engine.sheet(&ch);
        let list = roll_targets::targets(&ch, &sheet);
        let ready = |s: &str| good(s).ready(Some((&ch, &sheet, &list))).unwrap();
        let pistols = roll_targets::find(&list, "skill:Pistols", "").unwrap();
        let r = ready("/r Pistols +2 t3 \"in the dark\"");
        assert_eq!((r.pool, r.limit, r.label), ((pistols.pool + 2) as u32, pistols.limit.map(|l| l as u32), dice::label_with_threshold("Pistols (in the dark)", Some(3))));
        assert_eq!(ready("/r Pistols l2").limit, Some(2));
        assert!(good("/r Pistols").ready(None).is_none(), "needs a character");
        assert_eq!(good("/r 12 +2 Jump").ready(None).map(|r| (r.pool, r.label)), Some((14, "Jump".into())));
        let mut rng = Rng::seeded(4);
        // Soak: Body + armor + AP; a DV under the armor turns to Stun.
        let s = ready("/r soak 30P -4");
        assert_eq!(s.pool as i32, sheet.attr("BOD") + (sheet.armor - 4).max(0) + sheet.sustain_modifier);
        assert_eq!(s.soak, Some(Soaking { dv: 30, physical: true, ap: -4, to_stun: false }));
        assert_eq!(s.soak.unwrap().left(4), (26, true));
        assert_eq!(ready("/r soak 1P").soak.unwrap().left(0), (1, sheet.armor <= 1));
        let rec = s.roll(&mut rng, 5, None);
        assert_eq!((rec.soak, rec.check()), (s.soak, Ok(())));
        // Push the Limit: the Edge dice, no limit.
        let e = ready("/r Pistols edge").roll(&mut rng, 5, Some(3));
        assert_eq!((e.edge, e.rule_of_six, e.limit, e.check()), (Some(3), true, None, Ok(())));
        let i = ready("/r initiative +1").roll(&mut rng, 5, None);
        assert_eq!((i.initiative, i.pool, i.check()), (Some(sheet.initiative + 1), sheet.initiative_dice.max(1) as u32, Ok(())));
    }

    #[test]
    fn suggestions_follow_the_cursor() {
        assert_eq!(labels("/"), ["/r", "/ask", "/w", "/me", "/clear", "/help"], "the GM's commands, no old names");
        assert_eq!(taken("/a"), "/ask ");
        assert!(labels("/r ").contains(&"Defense".to_owned()));
        assert_eq!(taken("/r assault r"), "/r Assault Rifles ");
        assert_eq!(taken("/r t2 Assault "), "/r t2 Assault Rifles ");
        assert_eq!(labels("/r Pistols"), ["Pistols (Revolvers)"], "only what goes on from it");
        assert!(labels("/r Pistols ").is_empty() && labels("/r Pistols t").is_empty());
        assert_eq!(labels("/r Pistols @gang"), ["@Ganger", "@Ganger 2"]);
        assert_eq!(taken("/r Pistols @rav"), "/r Pistols @Raven Black ");
        assert_eq!(labels("/w @"), ["@Anna", "@Raven Black"]);
        assert_eq!(labels("/ask "), ["@Munin", "@Ganger", "@Ganger 2", "@Raven Black", "@everyone"], "who comes first");
        assert!(labels("hello").is_empty());
        // The block selected: everything it can be.
        with(true, Some("Munin"), |k| {
            let s = "/r Pistols t2";
            let all = suggest(s, &read(s, k), 3..10, k);
            assert!(all.len() > 5 && all.iter().all(|x| x.replace == (3..10)));
        });
    }

    #[test]
    fn the_table_holds_together() {
        for c in &COMMANDS {
            assert!(!c.help.is_empty() && alias(c.name).is_none());
            for a in c.args {
                assert!(!a.help.is_empty() && !a.example.is_empty(), "{} {}", c.name, a.name);
            }
            for e in c.examples.iter().filter(|e| !e.contains("Composure") && !e.contains("Perception")) {
                with(c.cmd != Cmd::ToGm, Some("Munin"), |k| assert!(read(e, k).line().is_some_and(|l| l.problem().is_none() && l.spec.cmd == c.cmd), "{e}"));
            }
        }
    }
}
