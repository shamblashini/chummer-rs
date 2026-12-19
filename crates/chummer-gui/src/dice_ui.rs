//! Dice roller window, and the roller and roll log of the Workspace's
//! Play screen (`workspace/play.rs`), which keeps one per character (and,
//! for a character of an online campaign, reports each roll to the GM:
//! [`DiceRoller::take_new`]).

use chummer_core::dice::{self, Glitch, Rng};
use chummer_core::lang::Language;
use eframe::egui;

use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// What a logged roll came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A pool of d6 counted for hits.
    Hits(dice::Roll),
    /// Initiative: base + the dice rolled.
    Initiative { score: i32, dice: Vec<u8> },
    /// Something else for the log (damage taken).
    Note(String),
}

/// One line of the roll history, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What was rolled ("Pistols · Ares Predator V"); empty for a plain
    /// roll of the window.
    pub label: String,
    pub pool: u32,
    pub limit: Option<u32>,
    /// Rolled with the Rule of Six (Edge).
    pub rule_of_six: bool,
    /// Push the Limit: the Edge dice added to `pool`.
    pub edge: Option<u32>,
    /// Edge spent after another roll: this entry holds the dice added.
    pub follow: Option<dice::Follow>,
    pub outcome: Outcome,
    /// Unix ms.
    pub at: i64,
}

impl Entry {
    /// The roll as the campaign logs it; `None` for a note.
    pub fn record(&self) -> Option<dice::RollRecord> {
        let base = dice::RollRecord { at: self.at, label: self.label.clone(), pool: self.pool, edge: self.edge, limit: self.limit, rule_of_six: self.rule_of_six, follow: self.follow.clone(), ..Default::default() };
        match &self.outcome {
            Outcome::Hits(r) => Some(dice::RollRecord { dice: r.dice.clone(), ..base }),
            Outcome::Initiative { score, dice } => {
                let sum: i32 = dice.iter().map(|&d| i32::from(d)).sum();
                Some(dice::RollRecord { pool: dice.len() as u32, initiative: Some(score - sum), dice: dice.clone(), limit: None, rule_of_six: false, ..base })
            }
            Outcome::Note(_) => None,
        }
    }

    /// The result: "3 hits", "1 hit · Glitch", the initiative score.
    pub fn result(&self, lang: &Language) -> String {
        match &self.outcome {
            Outcome::Hits(r) => hits_text(lang, r.hits, r.glitch),
            Outcome::Initiative { score, .. } => score.to_string(),
            // "took 6P …: 2 Physical" → "2 Physical".
            Outcome::Note(t) => t.rsplit(": ").next().unwrap_or(t).to_owned(),
        }
    }

    /// The history line of the dice roller window.
    pub fn line(&self, lang: &Language) -> String {
        let what = match &self.outcome {
            Outcome::Hits(r) => match dice::label_threshold(&self.label) {
                Some(t) => format!("{}d6 → {}  ({})", self.pool, self.result(lang), crate::gm_screen::rolls::verdict_text(lang, dice::verdict(r.hits, t, r.glitch), t)),
                None => format!("{}d6 → {}", self.pool, self.result(lang)),
            },
            Outcome::Initiative { dice, .. } => {
                let d: Vec<String> = dice.iter().map(u8::to_string).collect();
                format!("{} [{}]", self.result(lang), d.join(" "))
            }
            Outcome::Note(t) => t.clone(),
        };
        let label = dice::label_title(&self.label);
        if label.is_empty() {
            what
        } else {
            format!("{label}: {what}")
        }
    }
}

/// Rolls kept in the history.
const HISTORY: usize = 30;

pub struct DiceRoller {
    pub pool: u32,
    pub limit: u32,
    pub use_limit: bool,
    pub rule_of_six: bool,
    rng: Rng,
    history: Vec<Entry>,
    /// Rolls made since [`DiceRoller::take_new`].
    new: Vec<Entry>,
    /// Everything logged so far (the history keeps the last ones).
    logged: u64,
}

impl Default for DiceRoller {
    fn default() -> Self {
        Self { pool: 6, limit: 6, use_limit: false, rule_of_six: false, rng: Rng::from_time(), history: Vec::new(), new: Vec::new(), logged: 0 }
    }
}

impl DiceRoller {
    pub fn set_pool(&mut self, pool: u32) {
        self.pool = pool;
    }

    /// Newest first.
    pub fn history(&self) -> &[Entry] {
        &self.history
    }

    /// How many entries were logged so far.
    pub fn logged_count(&self) -> u64 {
        self.logged
    }

    fn push(&mut self, e: Entry) {
        self.logged += 1;
        if !matches!(e.outcome, Outcome::Note(_)) {
            self.new.push(e.clone());
        }
        self.history.insert(0, e);
        self.history.truncate(HISTORY);
    }

    /// The rolls made since the last call, oldest first (notes are not
    /// rolls).
    pub fn take_new(&mut self) -> Vec<Entry> {
        std::mem::take(&mut self.new)
    }

    /// Log a roll made another way (a soak roll).
    pub fn logged(&mut self, label: &str, pool: u32, r: dice::Roll) {
        self.push(Entry { follow: None, edge: None, label: label.to_owned(), pool, limit: None, rule_of_six: false, outcome: Outcome::Hits(r), at: chummer_core::campaign::now_ms() });
    }


    /// Roll `pool` dice for `label` (a quick roll); the roller keeps the
    /// pool and limit for rolling again.
    pub fn roll_as(&mut self, label: &str, pool: u32, limit: Option<u32>) {
        self.pool = pool;
        self.use_limit = limit.is_some();
        if let Some(l) = limit {
            self.limit = l;
        }
        let r = dice::roll(&mut self.rng, pool, self.rule_of_six, limit);
        self.push(Entry { follow: None, edge: None, label: label.to_owned(), pool, limit, rule_of_six: self.rule_of_six, outcome: Outcome::Hits(r), at: chummer_core::campaign::now_ms() });
    }


    /// Push the Limit (SR5 p. 56): `pool` dice and `edge` more, every 6
    /// exploding, no limit (the Edge point is spent by the caller).
    pub fn roll_pushed(&mut self, label: &str, pool: u32, edge: u32) {
        let r = dice::roll(&mut self.rng, pool + edge, true, None);
        self.push(Entry { follow: None, edge: Some(edge), label: label.to_owned(), pool, limit: None, rule_of_six: true, outcome: Outcome::Hits(r), at: chummer_core::campaign::now_ms() });
    }

    /// Log a roll made another way, as it was made (Edge spent after a
    /// roll).
    pub fn log_record(&mut self, rec: dice::RollRecord) {
        let r = dice::evaluate(rec.dice.clone(), 5);
        self.push(Entry { follow: rec.follow, edge: rec.edge, label: rec.label, pool: rec.pool, limit: rec.limit, rule_of_six: rec.rule_of_six, outcome: Outcome::Hits(r), at: rec.at });
    }

    /// Edge spent after the logged roll at `at` (SR5 p. 56): the
    /// follow-up's dice, logged; `None` when there is no such roll or it
    /// takes no Edge now. The Edge point is spent by the caller.
    pub fn edge_after(&mut self, at: i64, kind: dice::EdgeAfter, edge: u32) -> Option<dice::RollRecord> {
        let rec = self.history.iter().filter_map(Entry::record).find(|r| r.at == at)?;
        if !rec.takes_edge_after() || self.history.iter().any(|e| e.follow.as_ref().is_some_and(|f| f.of == at)) {
            return None;
        }
        let now = chummer_core::campaign::now_ms().max(at + 1);
        let f = rec.follow_up(&mut self.rng, kind, edge, now);
        self.log_record(f.clone());
        Some(f)
    }

    /// The logged rolls that can still take Edge (their times).
    pub fn edge_ready(&self) -> Vec<i64> {
        let followed: Vec<i64> = self.history.iter().filter_map(|e| e.follow.as_ref().map(|f| f.of)).collect();
        self.history.iter().filter_map(Entry::record).filter(|r| r.takes_edge_after() && !followed.contains(&r.at)).map(|r| r.at).collect()
    }

    /// Roll initiative (`base` + `dice`d6) for the log; returns the score
    /// and the dice.
    pub fn initiative(&mut self, label: &str, base: i32, dice: u32) -> (i32, Vec<u8>) {
        let (score, rolled) = dice::initiative(&mut self.rng, base, dice);
        self.push(Entry { follow: None, edge: None, label: label.to_owned(), pool: dice, limit: None, rule_of_six: false, outcome: Outcome::Initiative { score, dice: rolled.clone() }, at: chummer_core::campaign::now_ms() });
        (score, rolled)
    }

    /// Log something that is not a roll (damage taken).
    pub fn note(&mut self, label: &str, text: String) {
        self.push(Entry { follow: None, edge: None, label: label.to_owned(), pool: 0, limit: None, rule_of_six: false, outcome: Outcome::Note(text), at: chummer_core::campaign::now_ms() });
    }

    /// The random source, for rolls logged another way (a soak roll).
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, lang: &Language) {
        ui.horizontal(|ui| {
            ui.label(lang.tr("Dice"));
            let mut pool = self.pool as i32;
            if widgets::num_stepper(ui, "dice_pool", &mut pool, 1, 100, &lang.tr("Fewer dice"), &lang.tr("More dice")).changed() {
                self.pool = pool.clamp(1, 100) as u32;
            }
            let limit = lang.tr("Limit");
            widgets::check(ui, &mut self.use_limit, &limit);
            let mut l = self.limit as i32;
            if ui.add_enabled_ui(self.use_limit, |ui| widgets::num_stepper(ui, "dice_limit", &mut l, 0, 50, &lang.tr_fmt("Lower {0}", &[&limit]), &lang.tr_fmt("Raise {0}", &[&limit]))).inner.changed() {
                self.limit = l.clamp(0, 50) as u32;
            }
            widgets::check(ui, &mut self.rule_of_six, &lang.tr("Rule of Six (Edge)"));
        });
        if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr("Roll"), Look::Primary, 26.0).clicked() {
            self.roll_as("", self.pool, self.use_limit.then_some(self.limit));
        }
        if let Some(Entry { outcome: Outcome::Hits(r), at, .. }) = self.history.first() {
            ui.separator();
            let key = ("dice-roller", *at, r.dice.len());
            crate::dice_anim::sr_dice(ui, key, &r.dice, 26.0, *at, true);
            let color = if r.glitch == Glitch::None { crate::theme::palette(ui).good } else { crate::theme::palette(ui).bad };
            crate::dice_anim::result(ui, key, r.dice.len(), &hits_text(lang, r.hits, r.glitch), 20.0, color, *at);
        }
        if !self.history.is_empty() {
            ui.separator();
            ui.weak(lang.tr("Roll history"));
            for h in &self.history {
                ui.label(h.line(lang));
            }
        }
    }
}

pub fn hits_text(lang: &Language, hits: u32, g: Glitch) -> String {
    let glitch = match g {
        Glitch::None => String::new(),
        Glitch::Glitch => format!(" · {}", lang.tr("Glitch")),
        Glitch::Critical => format!(" · {}", lang.tr("Critical glitch")),
    };
    format!("{}{glitch}", crate::workspace::widgets::count(lang, i64::from(hits), "{0} hit", "{0} hits"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_are_logged_newest_first() {
        let lang = Language::default();
        let mut d = DiceRoller::default();
        d.roll_as("Pistols", 9, Some(5));
        assert_eq!((d.pool, d.limit, d.use_limit), (9, 5, true), "the roller keeps the quick roll's pool and limit");
        let Some(Entry { outcome: Outcome::Hits(r), .. }) = d.history().first() else { panic!("a roll") };
        assert!(r.hits <= 5, "hits are capped by the limit");
        assert_eq!(r.dice.len(), 9);
        let (score, dice) = d.initiative("Initiative", 9, 2);
        assert_eq!(score, 9 + dice.iter().map(|&x| i32::from(x)).sum::<i32>());
        assert_eq!(d.history().len(), 2);
        assert!(d.history()[0].line(&lang).starts_with(&format!("Initiative: {score} [")));
        d.roll_as("", 4, None);
        assert!(d.history()[0].line(&lang).starts_with("4d6 → "));
        d.note("Damage", "took 6P: 2 Physical".into());
        assert_eq!(d.history()[0].line(&lang), "Damage: took 6P: 2 Physical");
        assert_eq!(d.history()[0].result(&lang), "2 Physical");
        for _ in 0..40 {
            d.roll_as("", 4, None);
        }
        assert_eq!(d.history().len(), HISTORY);
    }

    #[test]
    fn new_rolls_are_taken_once_as_records() {
        let mut d = DiceRoller { rule_of_six: true, ..Default::default() };
        d.roll_as("Longarms + Agility", 8, Some(4));
        d.rule_of_six = false;
        let (score, dice) = d.initiative("Initiative", 9, 2);
        d.note("Damage", "took 6P: 2 Physical".into());
        let new = d.take_new();
        assert_eq!(new.len(), 2, "notes are not rolls");
        assert!(d.take_new().is_empty(), "taken once");
        let r = new[0].record().unwrap();
        assert_eq!((r.label.as_str(), r.pool, r.limit, r.rule_of_six), ("Longarms + Agility", 8, Some(4), true));
        assert_eq!(r.check(), Ok(()), "the dice fit the pool: {r:?}");
        let i = new[1].record().unwrap();
        assert_eq!((i.score(), i.dice.clone(), i.check()), (Some(score), dice, Ok(())));
    }
}
