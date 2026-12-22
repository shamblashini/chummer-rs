//! Shadowrun dice: pools of d6, hits on 5+, glitches when half or more of
//! the dice show 1.

use std::time::{SystemTime, UNIX_EPOCH};

/// Small non-cryptographic RNG (xorshift64*). Good enough for dice.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    pub fn from_time() -> Self {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x9E37_79B9);
        Rng::seeded(t ^ 0x2545_F491_4F6C_DD1D)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `0..n` (n > 0), without modulo bias.
    pub fn below(&mut self, n: u32) -> u32 {
        let n = u64::from(n.max(1));
        let zone = u64::MAX - (u64::MAX % n);
        loop {
            let v = self.next_u64();
            if v < zone {
                return (v % n) as u32;
            }
        }
    }
    /// Uniform in `1..=6`, without modulo bias.
    pub fn d6(&mut self) -> u8 {
        loop {
            let v = self.next_u64() >> 61; // 0..8
            if v < 6 {
                return v as u8 + 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic scope (see `command`)
// ---------------------------------------------------------------------------

/// What a change may generate while [`deterministic`] is in effect: random
/// values (new GUIDs) from a seeded generator, and a fixed "now".
struct Scope {
    rng: Rng,
    now: String,
    /// GUIDs already in use, lowercase ([`reserve_guids`]); `None`: not
    /// known.
    taken: Option<std::collections::HashSet<String>>,
}

thread_local! {
    static SCOPE: std::cell::RefCell<Option<Scope>> = const { std::cell::RefCell::new(None) };
}

/// Ends the scope set up by [`deterministic`] when dropped.
pub struct ScopeGuard {
    prev: Option<Scope>,
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        SCOPE.with(|s| *s.borrow_mut() = prev);
    }
}

/// SplitMix64, to spread nearby seeds before they seed the xorshift.
fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Until the guard drops, [`crate::items::new_guid`] draws from a generator
/// seeded with `seed` and [`crate::chargen::now_iso`] returns `now`, on this
/// thread. Used by `command::apply` so a change gives the same result on
/// every machine.
pub fn deterministic(seed: u64, now: String) -> ScopeGuard {
    let scope = Scope { rng: Rng::seeded(splitmix(seed)), now, taken: None };
    let prev = SCOPE.with(|s| s.borrow_mut().replace(scope));
    ScopeGuard { prev }
}

/// Tell the deterministic scope which GUIDs are in use already: a seed the
/// client chose (and may reuse) must not give a GUID the character has
/// ([`claim_guid`]).
pub fn reserve_guids(guids: impl IntoIterator<Item = String>) {
    SCOPE.with(|s| {
        if let Some(sc) = s.borrow_mut().as_mut() {
            sc.taken = Some(guids.into_iter().map(|g| g.to_ascii_lowercase()).collect());
        }
    });
}

/// Take `guid` for a new object: false when the scope knows it is in use
/// already (true outside a scope, or when the scope knows none).
pub fn claim_guid(guid: &str) -> bool {
    SCOPE.with(|s| match s.borrow_mut().as_mut().and_then(|sc| sc.taken.as_mut()) {
        Some(taken) => taken.insert(guid.to_ascii_lowercase()),
        None => true,
    })
}

/// The next value of the deterministic scope's generator, if one is set.
pub fn scoped_u64() -> Option<u64> {
    SCOPE.with(|s| s.borrow_mut().as_mut().map(|sc| sc.rng.next_u64()))
}

/// The deterministic scope's "now", if one is set.
pub fn scoped_now() -> Option<String> {
    SCOPE.with(|s| s.borrow().as_ref().map(|sc| sc.now.clone()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glitch {
    None,
    Glitch,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roll {
    pub dice: Vec<u8>,
    pub hits: u32,
    pub ones: u32,
    pub glitch: Glitch,
}

/// Count hits and glitches for a set of dice. `rule_of_six` re-rolls (adds)
/// a die for every 6, as with Edge's Push the Limit.
pub fn evaluate(dice: Vec<u8>, threshold: u8) -> Roll {
    let hits = dice.iter().filter(|&&d| d >= threshold).count() as u32;
    let ones = dice.iter().filter(|&&d| d == 1).count() as u32;
    let glitch = if !dice.is_empty() && ones * 2 >= dice.len() as u32 {
        if hits == 0 { Glitch::Critical } else { Glitch::Glitch }
    } else {
        Glitch::None
    };
    Roll { dice, hits, ones, glitch }
}

pub fn roll(rng: &mut Rng, pool: u32, rule_of_six: bool, limit: Option<u32>) -> Roll {
    let mut dice = Vec::with_capacity(pool as usize);
    let mut todo = pool;
    while todo > 0 && dice.len() < 1000 {
        todo -= 1;
        let d = rng.d6();
        if rule_of_six && d == 6 {
            todo += 1;
        }
        dice.push(d);
    }
    let mut r = evaluate(dice, 5);
    if let Some(l) = limit {
        r.hits = r.hits.min(l);
    }
    r
}

/// A roll as it is logged and sent (the GM's roll log, a player's roll
/// reaching the GM): the dice and how they were rolled. The result is
/// worked out from the dice ([`RollRecord::outcome`]), never taken from
/// whoever made the roll, so the two always agree.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RollRecord {
    /// Unix ms, on the machine that rolled.
    pub at: i64,
    /// What it was rolled for ("Pistols · Ares Predator V", "Soak",
    /// "Initiative"); empty for a free roll.
    pub label: String,
    /// The dice asked for, before Edge (initiative: the d6 count).
    pub pool: u32,
    /// Push the Limit: the Edge dice added.
    pub edge: Option<u32>,
    /// Every 6 rolled added a die (Edge).
    pub rule_of_six: bool,
    /// The limit on hits, when one applied.
    pub limit: Option<u32>,
    /// An initiative roll: its base (the score is base + the dice).
    pub initiative: Option<i32>,
    pub dice: Vec<u8>,
    /// Edge spent after another roll ([`RollRecord::follow_up`]): this
    /// record holds the dice that added.
    pub follow: Option<Follow>,
    /// Damage resisted with this roll: what came in, after armor.
    pub soak: Option<Soaking>,
}

/// The damage a roll resists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Soaking {
    /// The damage value and its kind as they came ("8P", AP -4).
    pub dv: i32,
    pub physical: bool,
    pub ap: i32,
    /// Physical damage the armor turned into Stun.
    pub to_stun: bool,
}

impl Soaking {
    /// The boxes left after `hits`, and whether they are Physical.
    pub fn left(&self, hits: u32) -> (i32, bool) {
        ((self.dv - i32::try_from(hits).unwrap_or(i32::MAX)).max(0), self.physical && !self.to_stun)
    }
}

/// Edge spent after a roll (SR5 p. 56): which use, on which roll.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Follow {
    /// The roll it follows: its time ([`RollRecord::at`]) on the machine
    /// that rolled it.
    pub of: i64,
    pub kind: EdgeAfter,
}

/// A use of Edge after the roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EdgeAfter {
    /// Re-roll every die that is not a hit: no Rule of Six, the limit
    /// still counts, a glitch stays.
    SecondChance,
    /// Roll Edge dice more: they explode, the limit is ignored.
    PushTheLimit,
}

/// Marks the threshold at the end of a roll's label ([`RollRecord::label`]
/// is `"Pistols\u{1f}t3"`). The threshold lives in the label so the roll
/// log keeps its format (server, replica and campaign files); give it a
/// field of its own with the next format change.
const THRESHOLD_TAG: &str = "\u{1f}t";

/// How a test with a threshold went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Fewer hits than the threshold (or a critical glitch).
    Failure,
    /// The threshold met: `net` hits over it.
    Success { net: u32 },
    /// Four or more net hits.
    Critical { net: u32 },
}

/// The verdict of `hits` against `threshold` (a critical glitch fails).
pub fn verdict(hits: u32, threshold: u32, glitch: Glitch) -> Verdict {
    if glitch == Glitch::Critical || hits < threshold {
        return Verdict::Failure;
    }
    let net = hits - threshold;
    if net >= 4 { Verdict::Critical { net } } else { Verdict::Success { net } }
}

/// A label with a threshold for a [`RollRecord`] (`None`: none).
pub fn label_with_threshold(label: &str, threshold: Option<u32>) -> String {
    match threshold {
        Some(t) => format!("{label}{THRESHOLD_TAG}{t}"),
        None => label.to_owned(),
    }
}

/// A label without its threshold mark.
pub fn label_title(label: &str) -> &str {
    label.split_once(THRESHOLD_TAG).map_or(label, |(l, _)| l)
}

/// The threshold marked in a label.
pub fn label_threshold(label: &str) -> Option<u32> {
    label.split_once(THRESHOLD_TAG).and_then(|(_, t)| t.parse().ok())
}

impl RollRecord {
    /// What it was rolled for, without the threshold mark.
    pub fn title(&self) -> &str {
        label_title(&self.label)
    }

    /// The test's threshold, when it had one.
    pub fn threshold(&self) -> Option<u32> {
        label_threshold(&self.label)
    }

    /// The verdict against the threshold, when the roll had one.
    pub fn verdict(&self) -> Option<Verdict> {
        let r = self.outcome();
        self.threshold().map(|t| verdict(r.hits, t, r.glitch))
    }

    /// The hits, ones and glitch of the dice (hits capped by the limit).
    pub fn outcome(&self) -> Roll {
        let mut r = evaluate(self.dice.clone(), 5);
        if let Some(l) = self.limit {
            r.hits = r.hits.min(l);
        }
        r
    }

    /// Whether Edge can still be spent on this roll after it (SR5 p. 56:
    /// one point per test): a pool roll, not pushed before it, not a
    /// follow-up itself.
    pub fn takes_edge_after(&self) -> bool {
        self.initiative.is_none() && self.edge.is_none() && !self.rule_of_six && self.follow.is_none() && !self.dice.is_empty()
    }

    /// The dice that did not score a hit (Second Chance re-rolls them).
    pub fn misses(&self) -> u32 {
        self.dice.iter().filter(|&&d| d < 5).count() as u32
    }

    /// Edge spent after this roll: the follow-up's dice (`edge`: the
    /// character's Edge, the dice Push the Limit adds).
    pub fn follow_up(&self, rng: &mut Rng, kind: EdgeAfter, edge: u32, at: i64) -> RollRecord {
        let (pool, extra, six) = match kind {
            EdgeAfter::SecondChance => (self.misses(), None, false),
            EdgeAfter::PushTheLimit => (0, Some(edge), true),
        };
        let r = roll(rng, pool + extra.unwrap_or(0), six, None);
        RollRecord { at, label: self.label.clone(), pool, edge: extra, rule_of_six: six, limit: None, initiative: None, dice: r.dice, follow: Some(Follow { of: self.at, kind }), soak: None }
    }

    /// This roll with its follow-up `f`: the hits of both (Second Chance
    /// keeps the limit, Push the Limit ignores it), the glitch of this
    /// one (Edge cannot undo it).
    pub fn with_follow(&self, f: &RollRecord) -> Roll {
        let mine = evaluate(self.dice.clone(), 5);
        let more = evaluate(f.dice.clone(), 5).hits;
        let mut hits = mine.hits + more;
        if f.follow.as_ref().is_some_and(|x| x.kind == EdgeAfter::SecondChance) {
            if let Some(l) = self.limit {
                hits = hits.min(l);
            }
        }
        Roll { hits, ..mine }
    }

    /// An initiative roll's score.
    pub fn score(&self) -> Option<i32> {
        self.initiative.map(|b| b.saturating_add(self.dice.iter().map(|&d| i32::from(d)).sum::<i32>()))
    }

    /// The dice rolled, with Edge.
    pub fn dice_count(&self) -> u32 {
        self.pool + self.edge.unwrap_or(0)
    }

    /// Whether the dice fit how they were rolled: faces 1 to 6, as many
    /// as the pool and Edge (and one more per 6 with the Rule of Six).
    pub fn check(&self) -> Result<(), String> {
        if self.dice.iter().any(|&d| !(1..=6).contains(&d)) {
            return Err("a die shows no face of a d6".into());
        }
        let asked = self.dice_count() as usize;
        let sixes = if self.rule_of_six { self.dice.iter().filter(|&&d| d == 6).count() } else { 0 };
        // `roll` stops at 1000 dice.
        if self.dice.len() != (asked + sixes).min(1000) {
            return Err(format!("{} dice for a pool of {asked}", self.dice.len()));
        }
        if self.initiative.is_some() && (self.rule_of_six || self.limit.is_some()) {
            return Err("an initiative roll has no limit or Rule of Six".into());
        }
        Ok(())
    }
}

/// Initiative: base + Nd6.
pub fn initiative(rng: &mut Rng, base: i32, dice: u32) -> (i32, Vec<u8>) {
    let rolled: Vec<u8> = (0..dice).map(|_| rng.d6()).collect();
    (base.saturating_add(rolled.iter().map(|&d| i32::from(d)).sum::<i32>()), rolled)
}

#[cfg(test)]
mod tests {

    /// Edge after a roll (SR5 p. 56): Second Chance re-rolls the misses
    /// (the limit still counts, a glitch stays); Push the Limit adds
    /// exploding Edge dice and ignores the limit; one Edge per test.
    #[test]
    fn edge_after_the_roll() {
        let rec = RollRecord { at: 7, label: "Pistols".into(), pool: 6, limit: Some(3), dice: vec![6, 5, 1, 1, 1, 2], ..Default::default() };
        assert!(rec.takes_edge_after());
        assert_eq!(rec.misses(), 4);
        let mut rng = Rng::seeded(3);
        let sc = rec.follow_up(&mut rng, EdgeAfter::SecondChance, 4, 8);
        assert_eq!((sc.pool, sc.dice.len(), sc.rule_of_six, sc.follow.as_ref().map(|f| f.of)), (4, 4, false, Some(7)));
        assert!(sc.check().is_ok());
        assert!(!sc.takes_edge_after(), "one Edge per test");
        let both = rec.with_follow(&sc);
        assert!(both.hits <= 3, "the limit still counts");
        assert_eq!(both.glitch, rec.outcome().glitch, "a glitch stays");
        let push = rec.follow_up(&mut rng, EdgeAfter::PushTheLimit, 4, 9);
        assert_eq!((push.pool, push.edge, push.rule_of_six), (0, Some(4), true));
        assert!(push.check().is_ok());
        let more = evaluate(push.dice.clone(), 5).hits;
        assert_eq!(rec.with_follow(&push).hits, 2 + more, "no limit");
        // Pushed before the roll: nothing after it.
        let pushed = RollRecord { edge: Some(3), rule_of_six: true, ..rec.clone() };
        assert!(!pushed.takes_edge_after());
    }

    use super::*;

    #[test]
    fn thresholds_in_the_label() {
        let l = label_with_threshold("Pistols", Some(3));
        assert_eq!((label_title(&l), label_threshold(&l)), ("Pistols", Some(3)));
        assert_eq!((label_title("Pistols"), label_threshold("Pistols")), ("Pistols", None));
        assert_eq!(verdict(2, 3, Glitch::None), Verdict::Failure);
        assert_eq!(verdict(3, 3, Glitch::None), Verdict::Success { net: 0 });
        assert_eq!(verdict(7, 3, Glitch::Glitch), Verdict::Critical { net: 4 });
        assert_eq!(verdict(0, 0, Glitch::Critical), Verdict::Failure);
        let r = RollRecord { label: l, pool: 3, dice: vec![5, 6, 2], ..Default::default() };
        assert_eq!((r.title(), r.verdict()), ("Pistols", Some(Verdict::Failure)));
    }

    #[test]
    fn hits_and_glitches() {
        let r = evaluate(vec![5, 6, 1, 2], 5);
        assert_eq!((r.hits, r.ones, r.glitch), (2, 1, Glitch::None));
        let r = evaluate(vec![1, 1, 5, 3], 5);
        assert_eq!(r.glitch, Glitch::Glitch);
        let r = evaluate(vec![1, 1, 2, 3], 5);
        assert_eq!(r.glitch, Glitch::Critical);
    }

    #[test]
    fn d6_is_in_range_and_covers_all_faces() {
        let mut rng = Rng::seeded(42);
        let mut seen = [0u32; 7];
        for _ in 0..6000 {
            seen[rng.d6() as usize] += 1;
        }
        assert_eq!(seen[0], 0);
        assert!(seen[1..].iter().all(|&n| n > 800), "{seen:?}");
    }

    #[test]
    fn records_work_out_their_result_from_the_dice() {
        let r = RollRecord { label: "Pistols".into(), pool: 4, limit: Some(1), dice: vec![6, 5, 1, 2], ..Default::default() };
        assert_eq!(r.outcome().hits, 1, "capped by the limit");
        assert_eq!(r.check(), Ok(()));
        assert!(RollRecord { dice: vec![6, 5, 1], ..r.clone() }.check().is_err(), "a die short");
        assert!(RollRecord { dice: vec![6, 5, 1, 7], ..r.clone() }.check().is_err());
        // Push the Limit: Edge dice, and one more for each 6.
        let p = RollRecord { pool: 2, edge: Some(1), rule_of_six: true, dice: vec![6, 3, 2, 5], ..Default::default() };
        assert_eq!(p.check(), Ok(()));
        let i = RollRecord { label: "Initiative".into(), pool: 2, initiative: Some(9), dice: vec![3, 4], ..Default::default() };
        assert_eq!((i.score(), i.check()), (Some(16), Ok(())));
    }

    #[test]
    fn limit_caps_hits() {
        let mut rng = Rng::seeded(7);
        let r = roll(&mut rng, 30, false, Some(3));
        assert!(r.hits <= 3);
        assert_eq!(r.dice.len(), 30);
    }
}
