//! What a character's player has of it while the GM hides things on it
//! ([`chummer_core::hidden`]): the view, its hashes, and which changes
//! the player hears of.
//!
//! The versions are the character's own. A change the player's copy can
//! make itself (applied to the view before it, it gives the view after
//! it) is sent as it is; any other sends the view whole. A change that
//! mentions something hidden is never shown, now or in the history.

use std::collections::{BTreeSet, VecDeque};

use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, Rejected};
use chummer_core::engine::Engine;
use chummer_core::hidden::{self, Secrets};
use serde::{Deserialize, Serialize};

use crate::msg::{Entry, Hash};
use crate::persist::PersistError;

/// What the player hears of a change.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Told {
    /// The change as it is, and their copy makes it.
    Same,
    /// As they made it or read it, and their copy makes it.
    As(Entry),
    /// A line of what happened; their copy is sent whole.
    Line(Entry),
    /// Nothing; their copy is sent whole.
    Nothing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Step {
    told: Told,
    /// The view's hash after it.
    hash: Hash,
}

/// The player's side of a character. Made when something is first hidden
/// on it, and kept from then on: what was secret stays so.
#[derive(Debug, Clone)]
pub(crate) struct Side {
    /// The view; `None`: nothing is hidden now, it is the character.
    view: Option<Box<View>>,
    hash: Hash,
    /// The hash at the log window's base.
    base_hash: Hash,
    /// One per entry of the character's log window.
    steps: VecDeque<Step>,
    secrets: Secrets,
    /// The versions the player must not hear of (also in the history).
    private: BTreeSet<u64>,
    snapshot: Option<(u64, Vec<u8>)>,
}

#[derive(Debug, Clone)]
struct View {
    ch: Character,
    improvements: Vec<Option<usize>>,
}

/// [`Side`] in the authority file.
#[derive(Serialize, Deserialize)]
pub(crate) struct StoredSide {
    view: Option<(Vec<u8>, Vec<Option<u32>>)>,
    hash: Hash,
    base_hash: Hash,
    steps: Vec<Step>,
    secrets: Secrets,
    private: Vec<u64>,
}

/// What the player's own change did on their copy.
pub(crate) struct Tried {
    after: Character,
    env: Envelope,
    pub description: String,
    /// It changed something they have. If not, it is no change at all,
    /// whatever it would do to something hidden.
    pub changed: bool,
}

/// Whether the change says what is hidden, whatever it names.
fn tells(cmd: &Command) -> bool {
    matches!(cmd, Command::SetHidden { hidden: Some(_), .. } | Command::ReceiveItem { hidden: Some(_), .. } | Command::AddHidden { .. })
}

fn mentions(secrets: &Secrets, env: &Envelope, description: &str) -> bool {
    secrets.in_text(description) || !matches!(env.cmd, Command::Revert { .. }) && secrets.in_text(&serde_json::to_string(&env.cmd).unwrap_or_default())
}

impl Side {
    /// The side of a character that hides something from now on: before
    /// it (`log`, with the hash after each entry, oldest first) the
    /// player had the character itself.
    pub fn begin(ch: &Character, engine: &Engine, base_hash: Hash, log: &[(&Entry, Hash)]) -> Side {
        let mut s = Side { view: None, hash: base_hash, base_hash, steps: VecDeque::new(), secrets: Secrets::default(), private: BTreeSet::new(), snapshot: None };
        s.see(ch, engine);
        for (e, hash) in log {
            let hide = mentions(&s.secrets, &e.env, &e.description);
            if hide {
                s.private.insert(e.version);
            }
            s.steps.push_back(Step { told: if hide { Told::Nothing } else { Told::Same }, hash: *hash });
        }
        s
    }

    /// The view as it is now.
    fn see(&mut self, ch: &Character, engine: &Engine) {
        match hidden::view_after(ch, engine, &self.secrets) {
            Some(v) => {
                self.secrets.update(Some(&v.secrets), &v.ch);
                self.hash = command::state_hash(&v.ch);
                self.view = Some(Box::new(View { ch: v.ch, improvements: v.improvements }));
            }
            None => {
                self.secrets.update(None, ch);
                self.hash = command::state_hash(ch);
                self.view = None;
            }
        }
    }

    /// The player's copy; `full` is the character.
    pub fn character<'a>(&'a self, full: &'a Character) -> &'a Character {
        self.view.as_ref().map_or(full, |v| &v.ch)
    }

    pub fn hash(&self) -> Hash {
        self.hash
    }

    pub fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    /// Whether the player may hear of `version`, described so.
    pub fn may_tell(&self, version: u64, text: &str) -> bool {
        !self.private.contains(&version) && !self.secrets.in_text(text)
    }

    /// The player's own change, tried on their copy: refused there, it
    /// is refused for a reason they can see. The envelope for the
    /// character itself comes with it.
    pub fn try_own(&self, engine: &Engine, env: &Envelope) -> Result<Option<(Tried, Envelope)>, Rejected> {
        let Some(v) = &self.view else { return Ok(None) };
        let mut after = v.ch.clone();
        let applied = command::apply(&mut after, engine, env)?;
        let mut full = env.clone();
        if let Command::SetImprovementEnabled { at, .. } | Command::SetImprovementNotes { at, .. } | Command::SetImprovementGroup { at, .. } = &mut full.cmd {
            let own = v.ch.improvements.list.get(at.index as usize).is_some_and(|i| i.source != hidden::UNKNOWN);
            match v.improvements.get(at.index as usize).copied().flatten().filter(|_| own) {
                Some(i) => at.index = i as u32,
                None => return Err(Rejected::new("this can't be changed")),
            }
        }
        Ok(Some((Tried { after, env: env.clone(), description: applied.description, changed: applied.changed }, full)))
    }

    /// Takes a change of the character that made `entry`. `before` is
    /// the character before it, `ch` after it; `tried` when it is the
    /// player's own.
    pub fn step(&mut self, engine: &Engine, before: &Character, ch: &Character, hash: Hash, entry: &Entry, tried: Option<Tried>) {
        self.snapshot = None;
        if self.view.is_none() && !hidden::any(ch) && !hidden::names_past(ch, &self.secrets) {
            self.hash = hash;
            let revert = matches!(entry.env.cmd, Command::Revert { .. });
            self.secrets.update(None, ch);
            // (A revert carries the character as the GM has it.)
            let told = if mentions(&self.secrets, &entry.env, &entry.description) {
                Told::Nothing
            } else if revert {
                Told::Line(line(entry))
            } else {
                Told::Same
            };
            return self.push(entry.version, told);
        }
        let old = self.view.take();
        let had = old.as_ref().map_or(before, |v| &v.ch).clone();
        self.see(ch, engine);
        let (after, told) = match tried {
            Some(t) => (Some(t.after), Entry { env: t.env, description: t.description, ..entry.clone() }),
            None => {
                let mut env = entry.env.clone();
                let mut fits = !matches!(env.cmd, Command::Revert { .. });
                // Their list of improvements is another one.
                if let Command::SetImprovementEnabled { at, .. } | Command::SetImprovementNotes { at, .. } | Command::SetImprovementGroup { at, .. } = &mut env.cmd {
                    match old.as_ref().map(|v| v.improvements.iter().position(|i| *i == Some(at.index as usize))) {
                        Some(Some(i)) => at.index = i as u32,
                        Some(None) => fits = false,
                        None => {}
                    }
                }
                let mut after = had;
                let applied = if fits && !tells(&env.cmd) { command::apply(&mut after, engine, &env).ok() } else { None };
                let description = applied.as_ref().map_or_else(|| entry.description.clone(), |a| a.description.clone());
                (applied.map(|_| after), Entry { env, description, ..entry.clone() })
            }
        };
        let told = if tells(&entry.env.cmd) || mentions(&self.secrets, &told.env, &told.description) {
            Told::Nothing
        } else if after.is_some_and(|a| command::state_hash(&a) == self.hash) {
            Told::As(told)
        } else {
            Told::Line(line(&told))
        };
        self.push(entry.version, told);
    }

    fn push(&mut self, version: u64, told: Told) {
        if matches!(told, Told::Nothing) {
            self.private.insert(version);
        }
        self.steps.push_back(Step { told, hash: self.hash });
    }

    /// The log window dropped its oldest entry.
    pub fn trim(&mut self) {
        if let Some(s) = self.steps.pop_front() {
            self.base_hash = s.hash;
        }
    }

    /// The log window starts over at the current version.
    pub fn restart(&mut self) {
        self.steps.clear();
        self.base_hash = self.hash;
        self.snapshot = None;
    }

    /// The view's hash `back` entries before now.
    pub fn hash_back(&self, back: usize) -> Option<Hash> {
        match self.steps.len().checked_sub(back)? {
            0 => Some(self.base_hash),
            n => Some(self.steps[n - 1].hash),
        }
    }

    /// The last `n` changes as the player's copy makes them, or `None`
    /// when it can't. `log` is the character's.
    pub fn entries<'a>(&self, n: usize, log: impl DoubleEndedIterator<Item = &'a Entry>) -> Option<Vec<Entry>> {
        let mut out: Vec<Entry> = Vec::with_capacity(n);
        for (s, e) in self.steps.iter().rev().zip(log.rev()).take(n) {
            out.push(match &s.told {
                Told::Same => e.clone(),
                Told::As(e) => e.clone(),
                _ => return None,
            });
        }
        out.reverse();
        Some(out)
    }

    /// The last changes the player hears of, at most `n`.
    pub fn recent<'a>(&self, n: usize, log: impl DoubleEndedIterator<Item = &'a Entry>) -> Vec<Entry> {
        let mut out: Vec<Entry> = self
            .steps
            .iter()
            .rev()
            .zip(log.rev())
            .filter_map(|(s, e)| match &s.told {
                Told::Same => Some(e),
                Told::As(e) | Told::Line(e) => Some(e),
                Told::Nothing => None,
            })
            // (Something hidden since may have been named then.)
            .filter(|e| !mentions(&self.secrets, &e.env, &e.description))
            .map(line)
            .take(n)
            .collect();
        out.reverse();
        out
    }

    /// The view at `version` (now), when its snapshot is made.
    pub fn has_snapshot(&self, version: u64) -> bool {
        self.view.is_none() || matches!(&self.snapshot, Some((v, _)) if *v == version)
    }

    pub fn put_snapshot(&mut self, version: u64, bytes: Vec<u8>) {
        self.snapshot = Some((version, bytes));
    }

    /// The view's snapshot; `None` when it is the character itself.
    pub fn snapshot(&mut self, version: u64) -> Option<Vec<u8>> {
        let v = self.view.as_ref()?;
        if !matches!(&self.snapshot, Some((at, _)) if *at == version) {
            self.snapshot = Some((version, command::snapshot(&v.ch)));
        }
        self.snapshot.as_ref().map(|(_, b)| b.clone())
    }

    pub fn set_scope(&mut self, scope: &str) {
        if let Some(v) = &mut self.view {
            v.ch.settings_scope = Some(scope.to_owned());
        }
    }

    pub fn store(&self) -> StoredSide {
        StoredSide {
            view: self.view.as_ref().map(|v| (command::snapshot(&v.ch), v.improvements.iter().map(|i| i.map(|i| i as u32)).collect())),
            hash: self.hash,
            base_hash: self.base_hash,
            steps: self.steps.iter().cloned().collect(),
            secrets: self.secrets.clone(),
            private: self.private.iter().copied().collect(),
        }
    }

    pub fn load(s: StoredSide, scope: Option<String>) -> Result<Side, PersistError> {
        let view = match s.view {
            Some((bytes, improvements)) => {
                let mut ch = command::restore(&bytes)?;
                ch.settings_scope = scope;
                Some(Box::new(View { ch, improvements: improvements.into_iter().map(|i| i.map(|i| i as usize)).collect() }))
            }
            None => None,
        };
        Ok(Side { view, hash: s.hash, base_hash: s.base_hash, steps: s.steps.into(), secrets: s.secrets, private: s.private.into_iter().collect(), snapshot: None })
    }
}

/// An entry to be read, not applied: without the character a revert
/// carries.
fn line(e: &Entry) -> Entry {
    let mut e = e.clone();
    if let Command::Revert { snapshot, .. } = &mut e.env.cmd {
        snapshot.clear();
    }
    e
}
