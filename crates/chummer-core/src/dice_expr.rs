//! Free dice rolls in the usual notation, for the campaign chat's `/r`:
//! `3d6 + 34`, `2d20kh1`, `d6`, `4d6kh3 - 2`, `1d100`.
//!
//! - `NdM`: N dice of M sides (N defaults to 1). At most
//!   [`MAX_DICE`] dice in all and [`MAX_SIDES`] sides.
//! - `khK` / `klK` after a dice term: keep the K highest / lowest.
//! - Whole numbers, `+` and `-` between terms. Spaces are ignored.
//!
//! A roll keeps every die, so it can be shown (and checked) as rolled.
//! Shadowrun pool rolls (hits, glitches) are [`crate::dice`].

use serde::{Deserialize, Serialize};

/// The most dice one roll may have.
pub const MAX_DICE: u32 = 200;
/// The most sides a die may have.
pub const MAX_SIDES: u32 = 1000;

/// Keep only some dice of a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keep {
    Highest(u32),
    Lowest(u32),
}

/// One term of an expression, as rolled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Term {
    Dice {
        /// -1 or 1.
        sign: i8,
        sides: u32,
        keep: Option<Keep>,
        /// Every die, in the order rolled.
        rolls: Vec<u32>,
    },
    Number(i64),
}

/// A rolled expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExprRoll {
    /// The expression as typed (tidied: `3d6 + 34`).
    pub expr: String,
    pub terms: Vec<Term>,
    /// Unix ms, on the machine that rolled.
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExprError {
    #[error("nothing to roll")]
    Empty,
    #[error("cannot read \"{0}\" (try 3d6 + 2)")]
    Bad(String),
    #[error("too many dice (at most {MAX_DICE})")]
    TooMany,
    #[error("dice need 2 to {MAX_SIDES} sides")]
    Sides,
}

/// A parsed term before rolling.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Dice { sign: i8, count: u32, sides: u32, keep: Option<Keep> },
    Number(i64),
}

fn parse(expr: &str) -> Result<(Vec<Part>, String), ExprError> {
    let s: String = expr.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    if s.is_empty() {
        return Err(ExprError::Empty);
    }
    let mut parts = Vec::new();
    let mut tidy = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut total_dice = 0u32;
    let mut first = true;
    while i < bytes.len() {
        let mut sign = 1i8;
        if bytes[i] == b'+' || bytes[i] == b'-' {
            sign = if bytes[i] == b'-' { -1 } else { 1 };
            i += 1;
        } else if !first {
            return Err(ExprError::Bad(s[i..].to_owned()));
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b'+' && bytes[i] != b'-' {
            i += 1;
        }
        let term = &s[start..i];
        if term.is_empty() {
            return Err(ExprError::Bad(s.clone()));
        }
        let part = parse_term(term, sign)?;
        if let Part::Dice { count, .. } = part {
            total_dice = total_dice.saturating_add(count);
            if total_dice > MAX_DICE {
                return Err(ExprError::TooMany);
            }
        }
        if first {
            if sign < 0 {
                tidy.push('-');
            }
        } else {
            tidy.push_str(if sign < 0 { " - " } else { " + " });
        }
        tidy.push_str(term);
        parts.push(part);
        first = false;
    }
    Ok((parts, tidy))
}

fn parse_term(t: &str, sign: i8) -> Result<Part, ExprError> {
    let bad = || ExprError::Bad(t.to_owned());
    match t.split_once('d') {
        None => {
            let n: i64 = t.parse().map_err(|_| bad())?;
            Ok(Part::Number(n * i64::from(sign)))
        }
        Some((count, rest)) => {
            let count: u32 = if count.is_empty() { 1 } else { count.parse().map_err(|_| bad())? };
            let (sides, keep) = match rest.find('k') {
                Some(k) => {
                    let (sides, keep) = rest.split_at(k);
                    let n = |x: &str| x.parse::<u32>().map_err(|_| bad());
                    let keep = if let Some(h) = keep.strip_prefix("kh") {
                        Keep::Highest(n(h)?)
                    } else if let Some(l) = keep.strip_prefix("kl") {
                        Keep::Lowest(n(l)?)
                    } else if let Some(h) = keep.strip_prefix('k') {
                        Keep::Highest(n(h)?)
                    } else {
                        return Err(bad());
                    };
                    (sides, Some(keep))
                }
                None => (rest, None),
            };
            let sides: u32 = sides.parse().map_err(|_| bad())?;
            if !(2..=MAX_SIDES).contains(&sides) {
                return Err(ExprError::Sides);
            }
            if count == 0 {
                return Err(bad());
            }
            if count > MAX_DICE {
                return Err(ExprError::TooMany);
            }
            Ok(Part::Dice { sign, count, sides, keep })
        }
    }
}

/// Checks an expression without rolling it.
pub fn check(expr: &str) -> Result<String, ExprError> {
    parse(expr).map(|(_, tidy)| tidy)
}

/// Rolls `expr` with `die(sides)` giving each die (1..=sides).
pub fn roll_with(expr: &str, at: i64, mut die: impl FnMut(u32) -> u32) -> Result<ExprRoll, ExprError> {
    let (parts, tidy) = parse(expr)?;
    let terms = parts
        .into_iter()
        .map(|p| match p {
            Part::Number(n) => Term::Number(n),
            Part::Dice { sign, count, sides, keep } => Term::Dice { sign, sides, keep, rolls: (0..count).map(|_| die(sides).clamp(1, sides)).collect() },
        })
        .collect();
    Ok(ExprRoll { expr: tidy, terms, at })
}

/// Rolls `expr` with the OS random source.
pub fn roll(expr: &str) -> Result<ExprRoll, ExprError> {
    let mut rng = crate::dice::Rng::from_time();
    roll_with(expr, crate::campaign::now_ms(), |sides| rng.below(sides) + 1)
}

impl Term {
    /// The dice of this term that count (after keep), as indexes into
    /// `rolls`.
    pub fn kept(&self) -> Vec<usize> {
        match self {
            Term::Number(_) => Vec::new(),
            Term::Dice { rolls, keep, .. } => {
                let mut idx: Vec<usize> = (0..rolls.len()).collect();
                match keep {
                    None => idx,
                    Some(Keep::Highest(k)) => {
                        idx.sort_by(|a, b| rolls[*b].cmp(&rolls[*a]).then(a.cmp(b)));
                        idx.truncate(*k as usize);
                        idx.sort();
                        idx
                    }
                    Some(Keep::Lowest(k)) => {
                        idx.sort_by(|a, b| rolls[*a].cmp(&rolls[*b]).then(a.cmp(b)));
                        idx.truncate(*k as usize);
                        idx.sort();
                        idx
                    }
                }
            }
        }
    }

    pub fn value(&self) -> i64 {
        match self {
            Term::Number(n) => *n,
            Term::Dice { sign, rolls, .. } => i64::from(*sign) * self.kept().iter().map(|&i| i64::from(rolls[i])).sum::<i64>(),
        }
    }
}

impl ExprRoll {
    pub fn total(&self) -> i64 {
        self.terms.iter().map(Term::value).sum()
    }

    /// Every die rolled with its sides.
    pub fn dice(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.terms.iter().flat_map(|t| match t {
            Term::Dice { sides, rolls, .. } => rolls.iter().map(|&r| (r, *sides)).collect::<Vec<_>>(),
            Term::Number(_) => Vec::new(),
        })
    }

    /// Whether the dice fit the expression (faces in range, as many as
    /// asked).
    pub fn is_valid(&self) -> bool {
        let Ok((parts, _)) = parse(&self.expr) else { return false };
        parts.len() == self.terms.len()
            && parts.iter().zip(&self.terms).all(|(p, t)| match (p, t) {
                (Part::Number(a), Term::Number(b)) => a == b,
                (Part::Dice { sign, count, sides, keep }, Term::Dice { sign: s2, sides: sd2, keep: k2, rolls }) => sign == s2 && sides == sd2 && keep == k2 && rolls.len() == *count as usize && rolls.iter().all(|r| (1..=*sides).contains(r)),
                _ => false,
            })
    }

    /// `3d6 + 34 = [4, 2, 6] + 34 = 46`.
    pub fn breakdown(&self) -> String {
        let mut out = String::new();
        for (i, t) in self.terms.iter().enumerate() {
            let neg = matches!(t, Term::Dice { sign: -1, .. }) || matches!(t, Term::Number(n) if *n < 0);
            if i > 0 {
                out.push_str(if neg { " - " } else { " + " });
            } else if neg {
                out.push('-');
            }
            match t {
                Term::Number(n) => out.push_str(&n.abs().to_string()),
                Term::Dice { rolls, .. } => {
                    let kept = t.kept();
                    let shown: Vec<String> = rolls.iter().enumerate().map(|(j, r)| if kept.contains(&j) { r.to_string() } else { format!("({r})") }).collect();
                    out.push('[');
                    out.push_str(&shown.join(", "));
                    out.push(']');
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(v: &[u32]) -> impl FnMut(u32) -> u32 + '_ {
        let mut i = 0;
        move |_| {
            let r = v[i % v.len()];
            i += 1;
            r
        }
    }

    #[test]
    fn rolls_and_totals() {
        let r = roll_with("3d6 + 34", 0, seq(&[4, 2, 6])).unwrap();
        assert_eq!(r.expr, "3d6 + 34");
        assert_eq!(r.total(), 46);
        assert_eq!(r.breakdown(), "[4, 2, 6] + 34");
        assert!(r.is_valid());
        let r = roll_with("d20-2", 0, seq(&[11])).unwrap();
        assert_eq!((r.expr.as_str(), r.total()), ("d20 - 2", 9));
        let r = roll_with("4d6kh3", 0, seq(&[1, 5, 3, 6])).unwrap();
        assert_eq!(r.total(), 14);
        assert_eq!(r.breakdown(), "[(1), 5, 3, 6]");
        let r = roll_with("2d20kl1 + 1d4", 0, seq(&[17, 3, 2])).unwrap();
        assert_eq!(r.total(), 5);
        let r = roll_with("-1d6 + 10", 0, seq(&[4])).unwrap();
        assert_eq!(r.total(), 6);
        assert_eq!(r.dice().collect::<Vec<_>>(), vec![(4, 6)]);
    }

    #[test]
    fn bad_expressions() {
        assert_eq!(check(""), Err(ExprError::Empty));
        assert_eq!(check("  "), Err(ExprError::Empty));
        assert!(matches!(check("3x6"), Err(ExprError::Bad(_))));
        assert!(matches!(check("3d"), Err(ExprError::Bad(_))));
        assert!(matches!(check("3d6++2"), Err(ExprError::Bad(_))));
        assert_eq!(check("500d6"), Err(ExprError::TooMany));
        assert_eq!(check("150d6+150d6"), Err(ExprError::TooMany));
        assert_eq!(check("2d1"), Err(ExprError::Sides));
        assert_eq!(check("3D6+1").unwrap(), "3d6 + 1");
        // Faked dice do not check.
        let mut r = roll_with("2d6", 0, seq(&[3, 4])).unwrap();
        r.terms = vec![Term::Dice { sign: 1, sides: 6, keep: None, rolls: vec![7, 6] }];
        assert!(!r.is_valid());
    }

    #[test]
    fn real_rolls_stay_in_range() {
        for _ in 0..50 {
            let r = roll("10d6 + 2d20").unwrap();
            assert!(r.is_valid());
            assert!((12..=100).contains(&r.total()));
        }
    }
}
