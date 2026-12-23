//! The dice rolls at the table: what a roll was (who, what for, the
//! dice), the result card shown under the card's dice pools,
//! the last result on the member's encounter row, and the
//! Play screen's Table rolls (players).
//!
//! The GM's own rolls come from the card's pools and weapons (with Push
//! the Limit). In an online campaign the players' rolls arrive too (made
//! on their own Play screen, marked with the player's name), and the GM's
//! go to the campaign's roll log: private unless the campaign shows the
//! GM's rolls or the GM rolls one openly ([`GmScreen::next_open`]). The
//! last [`KEPT`] are saved with the campaign file.

use chummer_core::campaign::{LoggedRoll, MemberId, RollSettings};
use chummer_core::dice::{self, Glitch, RollRecord};
use chummer_core::lang::Language;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, StrokeKind};

use super::GmScreen;
use crate::theme;
use crate::view::CharacterView;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Status};

/// Rolls kept (newest first), as many as the campaign file keeps.
pub(crate) const KEPT: usize = chummer_core::campaign::ROLLS_KEPT;


/// One roll at the table.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GmRoll {
    /// The online campaign's id for it ([`chummer_sync::msg::RollId`] as
    /// text); empty for a roll made offline.
    pub id: String,
    /// Whose roll it is (the member's or character's name).
    pub who: String,
    pub member: Option<MemberId>,
    /// A player's roll: the player ("Anna"). Made on their machine.
    pub player: Option<String>,
    /// A GM's roll shown to players.
    pub open: bool,
    /// Ours, not answered by the GM's app yet (Play screen).
    pub waiting: bool,
    /// The dice and how they were rolled (what for, the pool, Edge, the
    /// limit, when).
    pub rec: RollRecord,
    /// Worked out from `rec`.
    pub roll: dice::Roll,
    /// The GM's roll request (its chat line) this roll answers.
    pub request: Option<u64>,
    /// Seen only by the GM (a private roll).
    pub private: bool,
    /// Sent to these players only (and the GM): their names.
    pub to: Vec<String>,
    /// The GM rolled it for a player's character.
    pub by_gm: bool,
}

/// The names of members `ids`, as `m` knows them ("you" for oneself;
/// `lang`: for those words, English without one).
pub(crate) fn member_names(m: Option<&chummer_sync::msg::Membership>, ids: &[chummer_net::EndpointId], lang: Option<&Language>) -> Vec<String> {
    let members: Vec<(chummer_net::EndpointId, &str)> = m.map(|m| m.members.iter().map(|x| (x.id, x.name.as_str())).collect()).unwrap_or_default();
    names_of(m.map(|m| m.you), &members, ids, lang)
}

fn names_of(you: Option<chummer_net::EndpointId>, members: &[(chummer_net::EndpointId, &str)], ids: &[chummer_net::EndpointId], lang: Option<&Language>) -> Vec<String> {
    let tr = |s: &str| lang.map_or_else(|| s.to_owned(), |l| l.tr(s));
    ids.iter()
        .map(|id| if you == Some(*id) { tr("you") } else { members.iter().find(|x| x.0 == *id).map_or_else(|| tr("a player"), |x| x.1.to_owned()) })
        .collect()
}

impl GmRoll {
    pub fn new(who: &str, member: Option<MemberId>, rec: RollRecord) -> GmRoll {
        GmRoll { id: String::new(), who: who.to_owned(), member, player: None, open: false, waiting: false, roll: rec.outcome(), rec, request: None, private: false, to: Vec::new(), by_gm: false }
    }

    /// A roll of the campaign's roll log; `m`: the membership, to name
    /// who a roll to chosen players went to.
    pub fn from_table(t: &chummer_sync::msg::TableRoll, player: Option<String>, m: Option<&chummer_sync::msg::Membership>, lang: Option<&Language>) -> GmRoll {
        let member = t.character.as_ref().and_then(super::online::member_id);
        let by_gm = t.author_role == chummer_net::invite::Role::Gm && t.character.as_ref().is_some_and(|c| m.is_some_and(|m| m.characters.iter().any(|x| x.id == *c && x.owner.is_some_and(|o| o != t.author))));
        GmRoll { id: t.id.to_string(), player, by_gm, open: t.open, request: t.request, to: member_names(m, &t.to, lang), private: !t.open && t.author_role == chummer_net::invite::Role::Player, ..GmRoll::new(&t.who, member, t.roll.clone()) }
    }

    pub fn from_logged(l: &LoggedRoll) -> GmRoll {
        let player = Some(l.player.clone()).filter(|p| !p.is_empty());
        GmRoll { id: l.id.clone(), player, open: l.open, ..GmRoll::new(&l.who, l.member, l.roll.clone()) }
    }

    pub fn to_logged(&self) -> LoggedRoll {
        LoggedRoll { id: self.id.clone(), who: self.who.clone(), member: self.member, player: self.player.clone().unwrap_or_default(), open: self.open, roll: self.rec.clone() }
    }

    pub fn at(&self) -> i64 {
        self.rec.at
    }

    /// What names this roll for its animation (it runs once): not the
    /// id, which a roll only gets once the server took it.
    pub fn key(&self) -> (i64, u32, Vec<u8>) {
        (self.rec.at, self.rec.pool, self.rec.dice.clone())
    }

    /// Whose roll, with the player for a player's: "Raven (Anna)".
    pub fn who_text(&self) -> String {
        match &self.player {
            Some(p) if !p.is_empty() && *p != self.who => format!("{} ({p})", self.who),
            _ => self.who.clone(),
        }
    }

    /// What it was rolled for ("Roll" for a free roll).
    pub fn label(&self, lang: &Language) -> String {
        if self.rec.title().is_empty() {
            lang.tr("Roll")
        } else {
            self.rec.title().to_owned()
        }
    }


    /// The roll log line: "Who: Label 9d6 → 3 hits  [6 5 …]".
    pub fn line(&self, lang: &Language) -> String {
        let who = self.who_text();
        let mut l = match self.rec.score() {
            Some(s) => {
                let d: Vec<String> = self.rec.dice.iter().map(u8::to_string).collect();
                format!("{who}: {} {}d6 → {s}  [{}]", self.label(lang), self.rec.dice_count(), d.join(" "))
            }
            None => crate::campaign_ui::roll_line(lang, &who, &self.label(lang), self.rec.dice_count() as i32, &self.roll),
        };
        if let Some(lim) = self.rec.limit {
            l.push_str(&format!("  ({})", lang.tr_fmt("Limit {0}", &[&lim])));
        }
        match self.rec.edge {
            Some(e) => l.push_str(&format!("  ({})", lang.tr_fmt("Push the Limit +{0}", &[&e]))),
            None if self.rec.rule_of_six => l.push_str(&format!("  ({})", lang.tr("Rule of Six"))),
            None => {}
        }
        l
    }

    /// The glitch as words, `None` without one.
    /// The verdict against the test's threshold, when it had one.
    pub(crate) fn verdict(&self) -> Option<(dice::Verdict, u32)> {
        if self.rec.initiative.is_some() {
            return None;
        }
        let t = self.rec.threshold()?;
        Some((dice::verdict(self.roll.hits, t, self.roll.glitch), t))
    }

    fn glitch(&self) -> Option<Status> {
        if self.rec.initiative.is_some() {
            return None;
        }
        match self.roll.glitch {
            Glitch::None => None,
            Glitch::Glitch => Some(Status::Glitch),
            Glitch::Critical => Some(Status::CriticalGlitch),
        }
    }

    /// The status pills (R9): the verdict first, then a glitch; a
    /// critical glitch replaces "Failed" (it says more).
    pub(crate) fn pills(&self, lang: &Language) -> Vec<(Status, String, String)> {
        let mut out = Vec::new();
        let glitch = self.glitch();
        if let Some((v, t)) = self.verdict() {
            let th = lang.tr_fmt("threshold {0}", &[&t]);
            match v {
                dice::Verdict::Failure if glitch == Some(Status::CriticalGlitch) => {}
                dice::Verdict::Failure => out.push((Status::Failed, lang.tr("Failed"), th)),
                dice::Verdict::Success { net } => out.push((Status::Success, lang.tr("Success"), format!("{}, {th}", widgets::count(lang, net as i64, "{0} net hit", "{0} net hits")))),
                dice::Verdict::Critical { net } => out.push((Status::CriticalSuccess, lang.tr("Critical success"), format!("{}, {th}", widgets::count(lang, net as i64, "{0} net hit", "{0} net hits")))),
            }
        }
        match glitch {
            Some(Status::Glitch) => out.push((Status::Glitch, lang.tr("Glitch"), widgets::count(lang, self.roll.ones as i64, "{0} one", "{0} ones"))),
            Some(Status::CriticalGlitch) => out.push((Status::CriticalGlitch, lang.tr("Critical glitch"), lang.tr("no hits"))),
            _ => {}
        }
        out
    }

    /// The focal number's colour: the first pill's, else muted for no
    /// hits, else text.
    fn focal_color(&self, ws: &theme::WsPalette, lang: &Language) -> egui::Color32 {
        match self.pills(lang).first() {
            Some((s, _, _)) => s.color(ws),
            None if self.rec.initiative.is_none() && self.roll.hits == 0 => ws.muted,
            None => ws.text,
        }
    }
}

/// "Success: 2 net hits, threshold 3", "Failed: threshold 3" (a log line).
pub(crate) fn verdict_text(lang: &Language, v: dice::Verdict, threshold: u32) -> String {
    let th = lang.tr_fmt("threshold {0}", &[&threshold]);
    match v {
        dice::Verdict::Failure => format!("{}: {th}", lang.tr("Failed")),
        dice::Verdict::Success { net } => format!("{}: {}, {th}", lang.tr("Success"), widgets::count(lang, net as i64, "{0} net hit", "{0} net hits")),
        dice::Verdict::Critical { net } => format!("{}: {}, {th}", lang.tr("Critical success"), widgets::count(lang, net as i64, "{0} net hit", "{0} net hits")),
    }
}

/// The colour that marks a roll: critical glitch error, glitch warning,
/// else `ok`.
fn tone(r: &GmRoll, ws: &theme::WsPalette, ok: Color32) -> Color32 {
    match r.roll.glitch {
        _ if r.rec.initiative.is_some() => ok,
        Glitch::Critical => ws.error,
        Glitch::Glitch => ws.warning,
        Glitch::None => ok,
    }
}

/// Why the GM can trust a player's dice only so far (a tooltip and a
/// line under the tray).
pub(crate) const PLAYER_DICE: &str = "Players roll on their own machines: these are the dice their app sent. The hits are worked out from the dice.";

/// "12:03" of Unix ms.
/// "21:01" for a roll today, "10-08 21:01" for an older one.
pub(crate) fn clock(at: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    clock_at(at, now)
}

fn clock_at(at: i64, now: i64) -> String {
    let t = crate::history_ui::short_time(at);
    if t.get(..5) == crate::history_ui::short_time(now).get(..5) {
        t.get(t.len().saturating_sub(5)..).unwrap_or("").to_owned()
    } else {
        t
    }
}

impl GmScreen {
    /// Roll `pool` for `who` (member `member`): with Push the Limit when
    /// the GM chose it for that member (its Edge added, the Rule of Six;
    /// spends 1 Edge in Career Mode). Online, the roll goes to the
    /// campaign's roll log, shown to players when the campaign shows the
    /// GM's rolls or the GM chose to roll this one openly.
    pub(crate) fn roll_for(&mut self, member: Option<MemberId>, who: &str, label: &str, pool: i32, views: &mut [CharacterView]) {
        let push = member.is_some() && self.push == member;
        let edge = push.then(|| member.and_then(|m| self.live.get(&m)).map_or(0, |l| l.sheet.attr("EDG").max(0)));
        let (pool, edge) = (pool.max(0) as u32, edge.map(|e| e as u32));
        let r = dice::roll(&mut self.rng, pool + edge.unwrap_or(0), push, None);
        let rec = RollRecord { at: chummer_core::campaign::now_ms(), label: label.to_owned(), pool, edge, rule_of_six: push, dice: r.dice, ..Default::default() };
        let mut roll = GmRoll::new(who, member, rec);
        if let Some(o) = &self.online {
            roll.open = self.next_open();
            let character = member.map(super::online::character_id);
            let t = o.session.roll_as(character, Some(who.to_owned()), roll.rec.clone(), !roll.open, None);
            roll.id = t.id.to_string();
        }
        self.next_open = None;
        self.add_roll(roll);
        if push {
            self.push = None;
            self.spend_edge(member, views);
        }
    }

    /// A roll from the chat (`/r`): `o` for its character, else for `me`
    /// (just dice). Push the Limit spends a point of the character's
    /// Edge. Initiative goes into the encounter when the character is in
    /// it. `private` keeps it from the players; `to`: not private, shown
    /// to these players only (and the GM).
    pub(crate) fn roll_order(&mut self, me: &str, o: &super::command::Order, private: bool, to: Vec<chummer_net::EndpointId>, views: &mut [CharacterView]) {
        let member = o.who.as_ref().and_then(|n| self.campaign.members.iter().find(|m| m.name == *n)).map(|m| m.id);
        let at = chummer_core::campaign::now_ms().max(self.rolls.first().map_or(0, |r| r.at() + 1));
        let rec = match member.and_then(|m| self.encounter_initiative(m, &o.ready, &o.key, at, views)) {
            Some(rec) => rec,
            None => {
                let edge = member.map(|m| self.edge_left(m, views)).filter(|(left, _)| *left > 0).map(|e| e.1 as u32);
                let rec = o.ready.roll(&mut self.rng, at, edge);
                if rec.edge.is_some() {
                    self.spend_edge(member, views);
                }
                rec
            }
        };
        let who = o.who.as_deref().unwrap_or(me);
        let mut roll = GmRoll::new(who, member, rec);
        roll.open = !private;
        roll.private = private;
        roll.by_gm = member.and_then(|m| self.campaign.member(m)).is_some_and(chummer_core::campaign::Member::is_player);
        if let Some(o) = &self.online {
            // (The chosen come from the membership: their names are there.)
            roll.to = o.session.replica().membership().map(|m| m.members.iter().filter(|x| to.contains(&x.id)).map(|x| x.name.clone()).collect()).unwrap_or_default();
            let t = o.session.roll_to(member.map(super::online::character_id), Some(who.to_owned()), roll.rec.clone(), private, to, None);
            roll.id = t.id.to_string();
        }
        self.add_roll(roll);
    }

    /// Initiative `ready` rolled by member `m` into the encounter, as its
    /// row's own reroll does; `None` when it is something else, or `m` is
    /// not in it.
    fn encounter_initiative(&mut self, m: MemberId, ready: &chummer_core::chat_command::Ready, key: &str, at: i64, views: &[CharacterView]) -> Option<RollRecord> {
        // (A vehicle's initiative is not its rider's.)
        chummer_core::roll_targets::Init::from_key(key)?;
        let base = ready.initiative?;
        let stats = self.initiative_stats(views, m)?;
        let e = self.campaign.encounters.get_mut(self.encounter)?;
        let i = e.combatants.iter().position(|c| c.member == Some(m))?;
        e.reroll(i, &mut self.rng, Some(chummer_core::campaign::InitStats { base, dice: ready.pool, ..stats }));
        let c = &e.combatants[i];
        let sum: i32 = c.rolled.iter().map(|d| i32::from(*d)).sum();
        self.changed = true;
        Some(RollRecord { at, label: ready.label.clone(), pool: c.rolled.len() as u32, initiative: Some(c.score - sum), dice: c.rolled.clone(), ..Default::default() })
    }

    /// Keeps a roll, newest arrival first: a play-by-post roll made
    /// yesterday comes in at the top (its card shows its date).
    pub(crate) fn add_roll(&mut self, r: GmRoll) {
        self.rolls.insert(0, r);
        self.rolls.truncate(KEPT);
    }

    /// Whether the GM's next roll is shown to players: the campaign's
    /// setting, unless the GM chose otherwise for this one.
    pub(crate) fn next_open(&self) -> bool {
        self.next_open.unwrap_or(self.campaign.roll_settings.show_gm_rolls)
    }

    /// Shows (or hides) the GM's next roll against the setting.
    pub(crate) fn set_next_open(&mut self, open: bool) {
        self.next_open = (open != self.campaign.roll_settings.show_gm_rolls).then_some(open);
    }

    /// Who sees which rolls (saved with the campaign; online, at once).
    pub(crate) fn set_roll_settings(&mut self, s: RollSettings) {
        if s == self.campaign.roll_settings {
            return;
        }
        self.campaign.roll_settings = s;
        self.next_open = None;
        self.changed = true;
        self.send_roll_settings();
    }

    /// The GM's rolls, newest first.
    #[cfg(test)]
    pub(crate) fn rolls(&self) -> &[GmRoll] {
        &self.rolls
    }

    /// The member's newest roll.
    pub(crate) fn last_roll(&self, m: MemberId) -> Option<&GmRoll> {
        self.rolls.iter().find(|r| r.member == Some(m))
    }

    /// Whether the GM's next roll is shown to players, and the
    /// campaign's setting: `None` offline (for [`open_check`]).
    pub(crate) fn open_state(&self) -> Option<(bool, bool)> {
        self.online.as_ref().map(|_| (self.next_open(), self.campaign.roll_settings.show_gm_rolls))
    }

    /// The campaign's roll settings as two checkboxes (online). Both
    /// layouts.
    pub(crate) fn roll_settings_ui(&mut self, ui: &mut egui::Ui, lang: &Language) {
        if self.online.is_none() {
            return;
        }
        let mut s = self.campaign.roll_settings;
        let check = |ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str| {
            let r = widgets::check(ui, on, label);
            r.on_hover_text(tip);
        };
        check(ui, &mut s.show_gm_rolls, &lang.tr("Show my rolls to players"), &lang.tr("Off: your rolls are yours alone, unless you roll one for everyone (the chip next to the dice pools)."));
        check(ui, &mut s.players_see_each_other, &lang.tr("Players see each other's rolls"), &lang.tr("Each player always sees their own rolls."));
        self.set_roll_settings(s);
    }

    /// The rolls (their times) whose cards offer Edge after the roll: a
    /// member's, with Edge left, not pushed or followed already.
    pub(crate) fn edge_ready(&self, views: &[CharacterView]) -> Vec<i64> {
        let followed: Vec<i64> = self.rolls.iter().filter_map(|r| r.rec.follow.as_ref().map(|f| f.of)).collect();
        self.rolls.iter().filter(|r| r.rec.takes_edge_after() && !followed.contains(&r.rec.at) && r.member.is_some_and(|m| self.edge_left(m, views).0 > 0)).map(|r| r.rec.at).collect()
    }

    /// Edge spent after the roll made at `at` (SR5 p. 56): the member's
    /// Edge goes down by 1; the dice it adds are logged (and sent, as
    /// openly as the roll was).
    pub(crate) fn edge_after(&mut self, at: i64, kind: chummer_core::dice::EdgeAfter, views: &mut [CharacterView]) {
        let Some(r) = self.rolls.iter().find(|r| r.rec.at == at && r.rec.follow.is_none()).cloned() else { return };
        let Some(m) = r.member else { return };
        let (left, rating) = self.edge_left(m, views);
        if left <= 0 || !r.rec.takes_edge_after() || self.rolls.iter().any(|x| x.rec.follow.as_ref().is_some_and(|f| f.of == at)) {
            return;
        }
        let rec = r.rec.follow_up(&mut self.rng, kind, rating.max(0) as u32, chummer_core::campaign::now_ms().max(at + 1));
        let mut roll = GmRoll::new(&r.who, r.member, rec);
        roll.open = r.open;
        roll.private = r.private;
        if let Some(o) = &self.online {
            let t = o.session.roll_as(Some(super::online::character_id(m)), Some(r.who.clone()), roll.rec.clone(), !r.open, None);
            roll.id = t.id.to_string();
        }
        self.add_roll(roll);
        self.spend_edge(Some(m), views);
    }

    /// The soak rolls (their times) whose damage the GM can apply: those
    /// rolled here, for a loaded character.
    pub(crate) fn soaks(&self) -> Vec<i64> {
        self.rolls.iter().filter(|r| r.rec.soak.is_some() && r.player.is_none() && r.member.is_some_and(|m| self.live.contains_key(&m))).map(|r| r.rec.at).collect()
    }

    /// The damage left by the soak roll made at `at`, onto the
    /// character's condition monitors.
    pub(crate) fn apply_soak(&mut self, at: i64, views: &mut [CharacterView], status: &mut super::Status) {
        let Some(r) = self.rolls.iter().find(|r| r.rec.at == at && r.rec.soak.is_some()) else { return };
        let follow = self.rolls.iter().find(|f| f.rec.follow.as_ref().is_some_and(|x| x.of == at));
        let (Some((boxes, physical)), Some(m)) = (soak_left(r, follow), r.member) else { return };
        let Some(sheet) = self.live.get(&m).map(|l| l.sheet.clone()) else { return };
        let Some(doc) = super::doc_mut(&mut self.live, views, m) else { return };
        for c in crate::campaign_ui::boxes_commands(doc, &sheet, boxes, physical) {
            doc.run(c, status);
        }
        self.campaign.note(Some(m), super::AUTHOR, format!("took {boxes} {}", if physical { "Physical" } else { "Stun" }));
    }

    /// Edge a member has left to push the limit with: (left, rating).
    pub(crate) fn edge_left(&self, m: MemberId, views: &[CharacterView]) -> (i32, i32) {
        edge_left(&self.live, m, views)
    }
}

/// [`GmScreen::edge_left`], of its characters alone.
pub(super) fn edge_left(live: &std::collections::BTreeMap<MemberId, super::Live>, m: MemberId, views: &[CharacterView]) -> (i32, i32) {
    let rating = live.get(&m).map_or(0, |l| l.sheet.attr("EDG").max(0));
    let used = super::doc_ref(live, views, m).filter(|d| d.created).and_then(|d| d.doc.get_i32("edgeused")).unwrap_or(0);
    ((rating - used).max(0), rating)
}

/// The chip that says who sees the GM's next roll, from
/// [`GmScreen::open_state`]:
/// the new choice when it was changed (for [`GmScreen::set_next_open`]).
pub(crate) fn open_check(ui: &mut egui::Ui, lang: &Language, (open, setting): (bool, bool)) -> Option<bool> {
    // The chip (R45): who sees the next roll.
    let now = if open { widgets::Share::All } else { widgets::Share::Gm };
    let gm = if setting { lang.tr("Only you see the next roll (your rolls are usually shown to players)") } else { lang.tr("Only you see your rolls") };
    let all = if setting { lang.tr("The players see your rolls") } else { lang.tr("The players see the next roll (your rolls are usually yours alone)") };
    widgets::visibility_chip(ui, "gm_roll_open", &now, widgets::Words::Roll, &[], [&gm, &all, ""], lang).map(|s| s.shared())
}

/// What a roll's card can do about the damage it resisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SoakDo {
    /// Only shown (another's roll, an old one).
    Shown,
    /// Offers Apply.
    Offer,
    /// It is on the condition monitors.
    Applied,
}

/// The damage a soak roll leaves, with its Edge follow-up `f`: boxes, and
/// whether they are Physical.
pub(crate) fn soak_left(r: &GmRoll, f: Option<&GmRoll>) -> Option<(i32, bool)> {
    let hits = f.map_or(r.roll.hits, |f| r.rec.with_follow(&f.rec).hits);
    r.rec.soak.map(|s| s.left(hits))
}

/// The width of a card's focal number: two digits, whatever it shows, so
/// the cards' titles stand on one line (three digits widen it).
pub(crate) fn focal_width(ui: &egui::Ui, number: &str) -> f32 {
    let w = |t: &str| widgets::text_width(ui, t, &widgets::font(widgets::Role::Display));
    // (The number pops in: `dice_anim::result` takes 4 more.)
    w("00").max(w(number)).ceil() + 4.0
}

/// Dice and their notation: beside each other, the notation on the right
/// edge, when all dice fit in one row; else the notation goes under them.
pub(crate) fn dice_and_note(ui: &mut egui::Ui, n: usize, note: &str, dice: impl FnOnce(&mut egui::Ui)) {
    let ws = theme::ws(ui);
    let font = egui::FontId::monospace(11.0);
    let gap = (20.0_f32 * 0.28).max(3.0);
    let need = n as f32 * (20.0 + gap) - gap;
    let room = ui.available_width();
    if note.is_empty() {
        dice(ui);
    } else if need + 8.0 + widgets::text_width(ui, note, &font) <= room {
        ui.allocate_ui_with_layout(egui::vec2(room, 20.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(note).font(font).color(ws.muted));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), dice);
        });
    } else {
        dice(ui);
        ui.add(egui::Label::new(RichText::new(note).font(font).color(ws.muted)).wrap());
    }
}

/// A roll as a card (the chat, the GM's roll tray), laid out as
/// docs/design/ui-guidelines.md has it: the result top-left (Display,
/// the verdict's colour) with its unit; the label (Title) and the meta
/// (flags, who, time) on the first line; the dice and their notation on
/// the second; the status pills below. `newest`: outlined. A soak roll
/// says what damage is left (`follow`: Edge spent after it) and, with
/// [`SoakDo::Offer`], has the button that applies it: true when clicked.
pub(crate) fn roll_card(ui: &mut egui::Ui, lang: &Language, r: &GmRoll, newest: bool, follow: Option<&GmRoll>, soak: SoakDo, foot: Option<&mut dyn FnMut(&mut egui::Ui)>) -> bool {
    let ws = theme::ws(ui);
    let key = r.key();
    let n = r.rec.dice.len();
    let initiative = r.rec.initiative.is_some();
    let mut frame = widgets::card(&ws, None);
    if newest {
        frame = frame.stroke(Stroke::new(1.0_f32, ws.control));
    }
    // The notation: 9d6, 9 + 2d6, with a limit that cut the hits.
    let raw_hits = r.rec.dice.iter().filter(|d| **d >= 5).count() as u32;
    let notation = match r.rec.initiative {
        Some(b) => format!("{b} + {}d6", n),
        None => format!("{}d6", r.rec.dice_count()),
    };
    let limit = r.rec.limit.filter(|_| !initiative).map(|l| if raw_hits > l { lang.tr_fmt("limit {0} ({1} rolled)", &[&l, &raw_hits]) } else { lang.tr_fmt("limit {0}", &[&l]) });
    let title = match r.rec.title() {
        "" if initiative => lang.tr("Initiative"),
        "" => notation.clone(),
        t => t.to_owned(),
    };
    let title_is_notation = title == notation;
    // The flags (R4): icons with tooltips.
    let mut flags: Vec<(&str, String)> = Vec::new();
    if r.request.is_some() {
        flags.push((icons::ARROW_BEND_DOWN_RIGHT, lang.tr("Answers the GM's request")));
    }
    if r.private || (!r.open && r.player.is_none()) {
        flags.push((icons::EYE_SLASH, lang.tr("GM only")));
    } else if !r.to.is_empty() {
        // To chosen players: as the chat lines say it (R45).
        flags.push((icons::USER, lang.tr_fmt("To {0}", &[&crate::workspace::widgets::share::names(lang, &r.to.iter().map(String::as_str).collect::<Vec<_>>())])));
    }
    match r.rec.edge {
        Some(e) => flags.push((icons::LIGHTNING, format!("{} ({})", lang.tr_fmt("Push the Limit +{0}", &[&e]), lang.tr("Rule of Six")))),
        None if r.rec.rule_of_six => flags.push((icons::LIGHTNING, lang.tr("Rule of Six"))),
        None => {}
    }
    if r.player.is_some() {
        flags.push((icons::USER, lang.tr(PLAYER_DICE)));
    }
    if r.by_gm {
        flags.push((icons::USER_GEAR, lang.tr("Rolled by the GM")));
    }
    let who_tip = match &r.player {
        Some(p) if *p != r.who => lang.tr_fmt("{0}, rolled by {1}", &[&r.who, p]),
        _ => String::new(),
    };
    let clock = if r.waiting { lang.tr("sending") } else { clock(r.at()) };
    let when = if r.waiting { lang.tr("Sending: shown to the table once the server has it") } else { crate::history_ui::short_time(r.at()) };
    if r.waiting {
        flags.push((icons::CLOCK, lang.tr("Sending")));
    }
    let mut apply = false;
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // Focal: the result and its unit.
            let big = r.rec.score().unwrap_or(r.roll.hits as i32);
            let unit = if initiative { lang.tr("score") } else if r.roll.hits == 1 { lang.tr("hit") } else { lang.tr("hits") };
            let w = focal_width(ui, &big.to_string());
            ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                crate::dice_anim::result(ui, &key, n, &big.to_string(), 28.0, r.focal_color(&ws, lang), r.at());
                ui.label(widgets::text(unit, widgets::Role::Caption, ws.muted));
            });
            // Primary, meta, then the evidence.
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let flag_refs: Vec<(&str, String)> = flags.clone();
                        widgets::card_meta(ui, &clock, &when, &r.who, &who_tip, &flag_refs);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let t = if title_is_notation { RichText::new(&title).font(egui::FontId::monospace(14.5)).color(ws.text) } else { widgets::text(&title, widgets::Role::Title, ws.text) };
                            ui.add(egui::Label::new(t).truncate());
                        });
                    });
                });
                let mut note = Vec::new();
                if !title_is_notation {
                    note.push(notation.clone());
                }
                note.extend(limit.clone());
                dice_and_note(ui, n, &note.join("  "), |ui| {
                    crate::dice_anim::sr_dice(ui, &key, &r.rec.dice, 20.0, r.at(), !initiative);
                });
            });
        });
        let pills = r.pills(lang);
        if !pills.is_empty() && !crate::dice_anim::rolling(ui.ctx(), &key, n) {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                for (s, word, detail) in &pills {
                    widgets::status_pill(ui, *s, word, detail);
                }
            });
        }
        if let (Some(s), Some((boxes, physical))) = (r.rec.soak, soak_left(r, follow)) {
            if !crate::dice_anim::rolling(ui.ctx(), &key, n) {
                apply = soak_row(ui, lang, &s, boxes, physical, soak);
            }
        }
        // The rules of the roll (soak, defense, Edge …), folded; the newest
        // open with the learning aids on.
        let edge = r.rec.edge.is_some() || r.rec.follow.is_some();
        crate::rules_help::roll_chips(ui, lang, &r.rec.label, edge, r.at(), newest && crate::rules_help::learning(), foot.filter(|_| !crate::dice_anim::rolling(ui.ctx(), &key, n)));
    });
    apply
}

/// The end of a soak roll's card: the damage left, what it came from,
/// and Apply.
fn soak_row(ui: &mut egui::Ui, lang: &Language, s: &dice::Soaking, boxes: i32, physical: bool, state: SoakDo) -> bool {
    let ws = theme::ws(ui);
    let mut apply = false;
    widgets::hline(ui, ws.divider);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        match state {
            SoakDo::Offer if boxes > 0 => {
                apply = widgets::button(ui, None, &lang.tr("Apply"), widgets::Look::Primary, 24.0).on_hover_text(lang.tr("Put this damage on the condition monitor")).clicked();
            }
            SoakDo::Applied => {
                ui.label(widgets::text(lang.tr("Applied"), widgets::Role::Caption, ws.muted));
                ui.label(icons::icon(icons::CHECK, 12.0, ws.muted));
            }
            _ => {}
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let left = match (boxes, physical) {
                (0, _) => lang.tr("No damage"),
                (b, true) => lang.tr_fmt("{0} Physical", &[&b]),
                (b, false) => lang.tr_fmt("{0} Stun", &[&b]),
            };
            let color = if boxes == 0 { ws.muted } else if physical { ws.physical } else { ws.stun };
            widgets::dot(ui, color, 8.0);
            ui.label(RichText::new(left).font(widgets::bold(13.0)).color(ws.text));
            let code = format!("{}{}{}", s.dv, if s.physical { "P" } else { "S" }, if s.ap == 0 { String::new() } else { format!(" AP {:+}", s.ap).replace('-', "\u{2212}") });
            let from = ui.add(egui::Label::new(widgets::text(lang.tr_fmt("of {0}", &[&code]), widgets::Role::Caption, ws.muted)).truncate());
            if s.to_stun {
                from.on_hover_text(lang.tr("Stun: the damage value is below the modified armor"));
            }
        });
    });
    apply
}

/// The last roll on an encounter row: "3" with a die, in the glitch's
/// colour when it glitched. Hover: the whole roll.
pub(crate) fn roll_chip(ui: &mut egui::Ui, lang: &Language, r: &GmRoll) {
    let ws = theme::ws(ui);
    let color = tone(r, &ws, ws.accent);
    let text = format!("{} {}", icons::DICE_FIVE, r.rec.score().unwrap_or(r.roll.hits as i32));
    let galley = ui.painter().layout_no_wrap(text, egui::FontId::monospace(11.0), color);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(galley.size().x + 10.0, 18.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0_f32, color), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    resp.on_hover_text(r.line(lang));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roll_to_chosen_players_names_them() {
        let (anna, bob) = (chummer_net::SecretKey::from_bytes(&[1; 32]).public(), chummer_net::SecretKey::from_bytes(&[2; 32]).public());
        assert_eq!(names_of(Some(bob), &[(anna, "Anna"), (bob, "Bob")], &[anna, bob], None), ["Anna", "you"]);
        let r = GmRoll { to: vec!["Anna".into()], open: true, ..GmRoll::new("Raven", None, RollRecord::default()) };
        assert!(!r.private && !r.to.is_empty(), "the card's flag: To Anna");
    }

    #[test]
    fn older_rolls_show_their_date() {
        // 2026-10-09 21:01 UTC and the next day.
        let at = 1_791_579_660_000;
        let day = 24 * 60 * 60 * 1000;
        // (In whatever time zone the test runs.)
        let clock = clock_at(at, at + 1000);
        assert!(clock.len() == 5 && clock.ends_with("1"), "{clock}");
        let older = clock_at(at, at + 2 * day);
        assert!(older.starts_with("10-") && older.ends_with(&clock), "{older}");
    }

    #[test]
    fn roll_lines_name_the_edge() {
        let lang = Language::default();
        let rec = RollRecord { label: "Pistols".into(), pool: 4, edge: Some(2), rule_of_six: true, dice: vec![6, 5, 1, 2, 6, 3, 4], ..Default::default() };
        let r = GmRoll::new("Ganger 2", None, rec.clone());
        assert_eq!(r.line(&lang), "Ganger 2: Pistols 6d6 → 3 hits  [6 5 1 2 6 3 4]  (Push the Limit +2)");
        assert_eq!(r.glitch(), None);
        let g = GmRoll::new("Ganger 2", None, RollRecord { edge: None, rule_of_six: false, pool: 3, dice: vec![1, 1, 2], ..rec });
        assert_eq!(g.glitch(), Some(Status::CriticalGlitch));
        assert_eq!(g.pills(&lang).iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["Critical glitch"]);
        // A threshold: the verdict first; a critical glitch replaces Failed.
        let t = GmRoll::new("Sam", None, RollRecord { label: dice::label_with_threshold("Willpower", Some(2)), pool: 3, dice: vec![5, 6, 6], ..Default::default() });
        assert_eq!(t.pills(&lang)[0], (Status::Success, "Success".into(), "1 net hit, threshold 2".into()));
        let f = GmRoll::new("Sam", None, RollRecord { label: dice::label_with_threshold("Willpower", Some(2)), pool: 3, dice: vec![1, 1, 2], ..Default::default() });
        assert_eq!(f.pills(&lang).iter().map(|p| p.0).collect::<Vec<_>>(), [Status::CriticalGlitch]);
        // A player's roll names the player; an initiative roll its score.
        let p = GmRoll { player: Some("Anna".into()), ..GmRoll::new("Raven", None, RollRecord { label: "Initiative".into(), pool: 2, initiative: Some(9), dice: vec![6, 1], ..Default::default() }) };
        assert_eq!(p.line(&lang), "Raven (Anna): Initiative 2d6 → 16  [6 1]");
        assert_eq!(p.glitch(), None, "initiative does not glitch");
        assert_eq!(GmRoll::from_logged(&p.to_logged()), p, "saved and loaded with the campaign");
    }
}
