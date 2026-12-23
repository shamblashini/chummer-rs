//! Going back to an older version while items change hands. What the GM
//! gave or took since stays done: the item is where it is now, whatever
//! version its owner goes back to, so none is lost and none is there
//! twice. [`crate::Authority::restore_to`] and
//! [`crate::Authority::revert_by`] walk the older state through the
//! transfers ([`Command::ReceiveItem`], [`Command::TakeItem`]) that it
//! misses, then check it against what is there now.

use std::collections::BTreeSet;

use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, Rejected};
use chummer_core::engine::Engine;
use chummer_core::hidden;
use chummer_core::items::{bundle, edit, place};

use crate::msg::Entry;

/// What going back says of the items (`names`) that did not go with it.
pub fn stayed(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one} changed hands since and stays where it is now.")),
        [a, b] => Some(format!("{a} and {b} changed hands since and stay where they are now.")),
        more => Some(format!("{} items changed hands since and stay where they are now.", more.len())),
    }
}

fn has(ch: &Character, guid: &str) -> bool {
    edit::find(ch, guid).is_some()
}

/// Whether going back leaves `cmd` done: a transfer, and what the GM said
/// since about an item that was `received`. `player`: a player went back,
/// which undoes nothing only the GM may do.
pub fn stands(cmd: &Command, received: &BTreeSet<String>, player: bool) -> bool {
    match cmd {
        Command::ReceiveItem { .. } | Command::TakeItem { .. } => true,
        Command::SetHidden { guid, .. } => player || received.contains(&guid.to_ascii_lowercase()),
        c => player && c.gm_only(),
    }
}

/// The items `entries` brought.
pub fn received<'a>(entries: impl Iterator<Item = &'a Entry>) -> BTreeSet<String> {
    entries
        .filter_map(|e| match &e.env.cmd {
            Command::ReceiveItem { item, .. } => bundle::main(item),
            _ => None,
        })
        .collect()
}

/// Whether an item went away in `entries`.
pub fn taken<'a>(mut entries: impl Iterator<Item = &'a Entry>) -> bool {
    entries.any(|e| matches!(e.env.cmd, Command::TakeItem { .. }))
}

/// An older state on its way to where the items are now.
pub struct Walk<'a> {
    engine: &'a Engine,
    /// What the other characters received: a [`Command::TakeItem`] only
    /// names the item, the other side of it has all that went along.
    receipts: &'a [Entry],
    /// Guids that went away since, and did not come back.
    gone: BTreeSet<String>,
    /// Guids that a transfer took out of the older state.
    swept: BTreeSet<String>,
    /// Names of what is not as in the older state.
    stay: Vec<String>,
}

impl<'a> Walk<'a> {
    pub fn new(engine: &'a Engine, receipts: &'a [Entry]) -> Walk<'a> {
        Walk { engine, receipts, gone: BTreeSet::new(), swept: BTreeSet::new(), stay: Vec::new() }
    }

    fn note(&mut self, name: String) {
        if !name.is_empty() && !self.stay.contains(&name) {
            self.stay.push(name);
        }
    }

    /// The bundle that went away with [`Command::TakeItem`] `guid` at `at`.
    fn receipt(&self, guid: &str, at: i64) -> Option<&'a str> {
        let of = |e: &'a Entry| match &e.env.cmd {
            Command::ReceiveItem { item, .. } if e.env.at <= at && bundle::main(item).is_some_and(|m| m.eq_ignore_ascii_case(guid)) => Some((e.env.at, item.as_str())),
            _ => None,
        };
        self.receipts.iter().filter_map(of).max_by_key(|r| r.0).map(|r| r.1)
    }

    /// Applies `env` to the state.
    pub fn step(&mut self, state: &mut Character, env: &Envelope) -> Result<(), Rejected> {
        match &env.cmd {
            Command::ReceiveItem { item, .. } => {
                for g in bundle::guids(item) {
                    self.gone.remove(&g);
                }
                // (The same item: never a second one.)
                if let Some(m) = bundle::main(item).filter(|m| has(state, m)) {
                    self.remove(state, &m, env);
                }
                command::apply(state, self.engine, env).map(|_| ())
            }
            Command::TakeItem { guid } => {
                let went = self.receipt(guid, env.at);
                self.gone.insert(guid.to_ascii_lowercase());
                self.gone.extend(went.map(bundle::guids).unwrap_or_default());
                if has(state, guid) {
                    self.remove(state, guid, env);
                } else if let Some(b) = went {
                    // (It was not there: bought in a change that is
                    // taken back. It stays where it went.)
                    self.note(bundle::name(b));
                }
                Ok(())
            }
            _ => command::apply(state, self.engine, env).map(|_| ()),
        }
    }

    /// Takes the item out, from inside another one too.
    fn remove(&mut self, state: &mut Character, guid: &str, env: &Envelope) {
        if let Ok(b) = bundle::pack(state, guid) {
            self.swept.extend(bundle::guids(&b));
        }
        let run = |state: &mut Character, cmd: Command| command::apply(state, self.engine, &Envelope { cmd, ..env.clone() });
        if run(state, Command::TakeItem { guid: guid.to_owned() }).is_err() {
            let container = edit::find(state, guid).and_then(|e| place::top_container(edit::tag_of(e))).unwrap_or("gears");
            if let Err(e) = run(state, Command::RemoveItem { container: container.to_owned(), guid: guid.to_owned() }) {
                tracing::warn!("an item that changed hands could not be taken out of an older version: {}", e.reason);
            }
        }
    }

    /// Settles the state against `now`: what is elsewhere is not in it,
    /// what is here is. Returns the names of what is not as it was then.
    pub fn finish(mut self, state: &mut Character, now: &Character, env: &Envelope) -> Vec<String> {
        for g in std::mem::take(&mut self.gone) {
            if !has(now, &g) {
                if let Some(name) = edit::find(state, &g).map(bundle::shown_name) {
                    self.note(name);
                    self.remove(state, &g, env);
                }
            }
        }
        // What went with another item then, and is here on its own now.
        let mut back: Vec<String> = std::mem::take(&mut self.swept).into_iter().filter(|g| has(now, g)).collect();
        back.sort_by_key(|g| edit::parent(now, g).is_some());
        for g in back {
            if has(state, &g) {
                continue;
            }
            let hint = edit::find(now, &g).and_then(hidden::hint);
            let packed = bundle::pack(now, &g).or_else(|_| {
                let mut out = now.clone();
                let top = Command::MoveItem { item: g.clone(), to: place::Dest::Top };
                command::apply(&mut out, self.engine, &Envelope { cmd: top, ..env.clone() }).map_err(|e| e.reason)?;
                bundle::pack(&out, &g)
            });
            // (Parts that belong to an item came with it.)
            let Ok(item) = packed else { continue };
            let cmd = Command::ReceiveItem { item, hidden: hint };
            if let Err(e) = command::apply(state, self.engine, &Envelope { cmd, ..env.clone() }) {
                tracing::warn!("an item could not be kept while going back: {}", e.reason);
            }
        }
        self.stay
    }
}

/// `state` (a character at an older version) with the transfers `since`
/// done to it; `now`: the character as it is. With the names of what
/// differs from the older version.
pub fn settle(engine: &Engine, state: &mut Character, now: &Character, since: &[&Entry], receipts: &[Entry], env: &Envelope) -> Vec<String> {
    let received = received(since.iter().copied());
    let mut items: Vec<String> = received.iter().cloned().collect();
    items.extend(since.iter().filter_map(|e| if let Command::TakeItem { guid } = &e.env.cmd { Some(guid.to_ascii_lowercase()) } else { None }));
    if items.is_empty() {
        return Vec::new();
    }
    let then = state.clone();
    let mut walk = Walk::new(engine, receipts);
    for e in since.iter().filter(|e| stands(&e.env.cmd, &received, false)) {
        if let Err(r) = walk.step(state, &e.env) {
            tracing::debug!("a transfer that no longer applies: {}", r.reason);
        }
    }
    // (Only what the version picked had or did not have.)
    walk.stay.clear();
    let mut stay = walk.finish(state, now, env);
    for g in items {
        let (was, is) = (edit::find(&then, &g), edit::find(state, &g));
        if let (Some(e), None) | (None, Some(e)) = (was, is) {
            let name = bundle::shown_name(e);
            if !stay.contains(&name) {
                stay.push(name);
            }
        }
    }
    stay
}
