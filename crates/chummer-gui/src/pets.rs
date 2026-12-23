//! Other characters this app has beside the open one: a rigger's linked
//! pets for the Drones & Vehicles block, a player's characters without a
//! tab for the battle map. Their sheets are kept until they change.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use chummer_core::calc::Sheet;
use chummer_core::character::Character;
use chummer_core::contacts::{self, ContactType, LinkedPath};
use chummer_core::engine::Engine;
use chummer_core::play::biodrone::{self, Implants};
use chummer_sync::player::PlayerSession;
use chummer_sync::CharacterId;

use crate::doc::Doc;

/// A character with its sheet.
pub type Read = Arc<(Character, Sheet)>;

/// A critter linked to a contact that a rigger can control.
#[derive(Clone)]
pub struct Pet {
    /// The contact's guid.
    pub contact: String,
    /// Its id in the campaign (none: a file, whose damage is not ours to
    /// mark).
    pub id: Option<CharacterId>,
    pub read: Read,
    pub implants: Implants,
}

/// Characters read before, each with what it was read at.
#[derive(Default)]
pub struct Others(HashMap<String, (String, Option<Read>)>);

impl Others {
    /// A character of the campaign, read again when it changed. The last
    /// one read while the session is busy.
    pub fn member(&mut self, session: &PlayerSession, engine: &Engine, id: &CharacterId) -> Option<Read> {
        let Some(r) = session.try_replica() else { return self.0.get(&id.0).and_then(|x| x.1.clone()) };
        let Some(ch) = r.character(id) else {
            self.0.remove(&id.0);
            return None;
        };
        let at = format!("{:?}/{:?}/{}", r.version(id), r.confirmed_hash(id), r.outbox(id).len());
        if let Some((k, x)) = self.0.get(&id.0).filter(|x| x.0 == at) {
            let _ = k;
            return x.clone();
        }
        let read = Arc::new((ch.clone(), engine.sheet(ch)));
        self.0.insert(id.0.clone(), (at, Some(read.clone())));
        Some(read)
    }

    /// A linked file, read again when it was saved.
    fn file(&mut self, engine: &Engine, path: PathBuf) -> Option<Read> {
        let at = format!("{:?}", std::fs::metadata(&path).and_then(|m| m.modified()).ok());
        let key = path.to_string_lossy().into_owned();
        if let Some(x) = self.0.get(&key).filter(|x| x.0 == at) {
            return x.1.clone();
        }
        let read = Character::load(&path).ok().map(|ch| {
            let sheet = engine.sheet(&ch);
            Arc::new((ch, sheet))
        });
        self.0.insert(key, (at, read.clone()));
        read
    }

    /// The pets of `doc` with cyberware for a rigger, as far as this app
    /// has them.
    pub fn biodrones(&mut self, doc: &Doc) -> Vec<Pet> {
        let mut out = Vec::new();
        for c in contacts::of_type(doc.ch(), ContactType::Pet) {
            let (id, read) = match (contacts::member_of(c), doc.backend()) {
                (Some(m), Some(b)) => {
                    let id = CharacterId::new(m);
                    let read = self.member(b.session(), doc.engine(), &id);
                    (Some(id), read)
                }
                (None, _) if contacts::is_linked(c) => match contacts::resolve(c, &contacts::startup_dir(), doc.ch().file.as_deref()) {
                    Some(LinkedPath::Found(p)) => (None, self.file(doc.engine(), p)),
                    _ => continue,
                },
                _ => continue,
            };
            let Some(read) = read else { continue };
            let implants = biodrone::implants(&read.0);
            if implants.controlled() {
                out.push(Pet { contact: c.get("guid"), id, read, implants });
            }
        }
        out
    }
}
