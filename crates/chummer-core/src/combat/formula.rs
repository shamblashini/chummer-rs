//! A number made of named terms: a dice pool, a limit, a DV, an AP.
//!
//! Every term says where it comes from ("Pistols 5", "Medium range −1",
//! "Smartlink +2") and can be switched off. People add their own terms
//! ("Homebrew: rain +2"); those are kept apart from the rules' terms so
//! the card can show what was changed by hand. The total is the sum of
//! the terms that are on.

use serde::{Deserialize, Serialize};

/// Where a term comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Source {
    /// An attribute, a skill, a weapon's value: the base of the number.
    #[default]
    Base,
    /// A rule's modifier (range, cover, recoil, wounds).
    Rule,
    /// A standing modifier of the battle map (the GM's or the table's).
    Scene,
    /// Added by hand on this roll.
    Custom,
}

/// One named part of a number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Term {
    pub label: String,
    pub value: i32,
    pub source: Source,
    /// Counted (switched off: shown struck through).
    pub on: bool,
    /// Where the rule is ("SR5 p. 178"); empty for custom terms.
    pub cite: String,
}

impl Term {
    pub fn base(label: impl Into<String>, value: i32) -> Term {
        Term { label: label.into(), value, source: Source::Base, on: true, cite: String::new() }
    }

    pub fn rule(label: impl Into<String>, value: i32, cite: &str) -> Term {
        Term { label: label.into(), value, source: Source::Rule, on: true, cite: cite.to_owned() }
    }

    pub fn custom(label: impl Into<String>, value: i32) -> Term {
        Term { label: label.into(), value, source: Source::Custom, on: true, cite: String::new() }
    }

    pub fn off(mut self) -> Term {
        self.on = false;
        self
    }

    /// "+2", "−1", "5" (a base term without its sign).
    pub fn signed(&self) -> String {
        if self.source == Source::Base && self.value >= 0 {
            return self.value.to_string();
        }
        match self.value {
            v if v < 0 => format!("\u{2212}{}", -v),
            v => format!("+{v}"),
        }
    }
}

/// A number made of terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Formula {
    pub terms: Vec<Term>,
}

impl Formula {
    pub fn new() -> Formula {
        Formula::default()
    }

    pub fn with(mut self, t: Term) -> Formula {
        self.push(t);
        self
    }

    /// Adds a term; a rule's term of value 0 is left out (nothing to say).
    pub fn push(&mut self, t: Term) {
        if t.value == 0 && t.source == Source::Rule {
            return;
        }
        self.terms.push(t);
    }

    pub fn extend(&mut self, ts: impl IntoIterator<Item = Term>) {
        for t in ts {
            self.push(t);
        }
    }

    /// The sum of the terms that are on.
    pub fn total(&self) -> i32 {
        self.terms.iter().filter(|t| t.on).map(|t| t.value).sum()
    }

    /// A pool's dice: the total, never below 0.
    pub fn dice(&self) -> u32 {
        self.total().max(0) as u32
    }

    /// Whether anything was changed by hand.
    pub fn edited(&self) -> bool {
        self.terms.iter().any(|t| t.source == Source::Custom || (!t.on && t.source != Source::Custom))
    }

    /// Switches term `i` on or off.
    pub fn toggle(&mut self, i: usize) {
        if let Some(t) = self.terms.get_mut(i) {
            t.on = !t.on;
        }
    }

    /// Takes out a custom term (rules' terms are switched off instead).
    pub fn remove_custom(&mut self, i: usize) {
        if self.terms.get(i).is_some_and(|t| t.source == Source::Custom) {
            self.terms.remove(i);
        }
    }

    /// Keeps the hand-made changes of `old` on a freshly worked-out
    /// formula: its custom terms, and the rules' terms it switched off
    /// (matched by label).
    pub fn keep_edits(mut self, old: &Formula) -> Formula {
        for t in &mut self.terms {
            if old.terms.iter().any(|o| o.label == t.label && o.source == t.source && !o.on) {
                t.on = false;
            }
        }
        // The old custom terms, in place of fresh ones of the same name (a
        // party with no sheet starts from a custom "Defense dice" term:
        // kept once, with the value set by hand).
        let customs: Vec<Term> = old.terms.iter().filter(|t| t.source == Source::Custom).cloned().collect();
        self.terms.retain(|t| !(t.source == Source::Custom && customs.iter().any(|o| o.label == t.label)));
        self.terms.extend(customs);
        self
    }

    /// "Pistols 5 + Agility 5 + Smartlink +2 − Medium range 1 = 11".
    pub fn line(&self) -> String {
        let parts: Vec<String> = self.terms.iter().filter(|t| t.on).map(|t| format!("{} {}", t.label, t.signed())).collect();
        format!("{} = {}", parts.join(", "), self.total())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_custom_term_is_kept_once() {
        // A party with no sheet: its pool is one custom term, every frame.
        let fresh = || Formula::new().with(Term::custom("Defense dice", 6));
        let mut f = fresh();
        for _ in 0..5 {
            f = fresh().keep_edits(&f);
        }
        assert_eq!(f.terms.len(), 1);
        assert_eq!(f.total(), 6);
    }

    #[test]
    fn edits_survive_a_new_reckoning() {
        let mut f = Formula::new().with(Term::base("Pistols", 5)).with(Term::base("Agility", 5)).with(Term::rule("Medium range", -1, "SR5 p. 185"));
        f.toggle(2);
        f.push(Term::custom("Rain", 2));
        assert_eq!(f.total(), 12);
        let fresh = Formula::new().with(Term::base("Pistols", 5)).with(Term::base("Agility", 6)).with(Term::rule("Medium range", -1, "SR5 p. 185"));
        let kept = fresh.keep_edits(&f);
        assert_eq!(kept.total(), 13);
        assert!(kept.edited());
    }
}
