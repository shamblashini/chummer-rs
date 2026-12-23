//! A local campaign: the GM's players, NPCs, critters and enemies, their
//! encounters (initiative and damage), and the activity feed.
//!
//! The format is chummer-rs's own (Chummer has no campaign file). A
//! `.chummercampaign` file is a [`crate::container`] (ZIP +
//! `manifest.json`, format `"chummer-rs campaign"`, schema version 1),
//! the same container as a `.chumrs` character ([`crate::chumrs`]):
//!
//! - `campaign.json`: the campaign as one JSON document:
//!
//! ```text
//! { "id": "<32 hex>", "name": "...", "created": "2026-10-06T12:00:00",
//!   "gm_notes": "...",
//!   "members": [ { "id": "<32 hex>", "kind": "Player", "name": "...",
//!                  "character": { "storage": "embedded", "entry": "members/<id>.xml" }
//!                               | { "storage": "linked", "path": "runners/ghost.chumrs" },
//!                  "player": "...", "owner": null, "group": "...", "notes": "..." } ],
//!   "encounters": [ ... ], "log": [ { "at": 1759750000000, "author": "GM",
//!                  "member": "<32 hex>", "description": "..." } ],
//!   "roll_settings": { "show_gm_rolls": false, "players_see_each_other": true },
//!   "rolls": [ { "id": "...", "who": "...", "member": "<32 hex>", "player": "",
//!                "open": false, "roll": { "at": ..., "label": "Pistols",
//!                "pool": 9, "dice": [6, 5, ...], ... } } ] }
//! ```
//!
//! - `members/<id>.xml`: an embedded character, its canonical XML
//!   ([`crate::command::canonical`]), with its mugshots in
//!   `members/<id>/mugshots/<n>.<ext>` as in a `.chumrs`. Loading it back
//!   gives the same [`crate::command::state_hash`].
//!
//! A linked character stays in its own file (`.chumrs`, `.chum5` or
//! `.chum5lz`); a relative path is resolved against the campaign file's
//! folder. Every field has a default and unknown fields are ignored. Files
//! from before the container (one LZMA stream of JSON with `"format":
//! "chummer-rs campaign", "version": 1` and the embedded characters as an
//! `"xml"` string) still load, as does plain JSON in that form (for
//! debugging); saving writes the container.
//!
//! Ids are 128 random bits written as 32 lower-case hex digits, the form
//! `chummer_net::invite::CampaignId` uses, so the two convert through
//! `to_string()` / `parse()`.

pub mod boosts;
pub mod damage;
pub mod initiative;
pub mod scene;
pub mod notes;

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::character::{Character, LoadError};
use crate::command::{self, Command, Envelope};
use crate::engine::Engine;
use crate::xml::{Element, Node};

pub use initiative::{Combatant, Encounter, InitAdjust, InitStats, Lasts};

/// The `format` value of a campaign file.
pub const FORMAT: &str = "chummer-rs campaign";
/// The `version` of the JSON document ([`Campaign::to_json`]).
pub const VERSION: u32 = 1;
/// The container's schema version this build writes.
pub const SCHEMA_VERSION: u32 = 1;
/// The campaign's entry in the container.
pub const CAMPAIGN_ENTRY: &str = "campaign.json";

/// Upgrades of older campaign containers, by schema version.
pub static MIGRATIONS: &[crate::container::Migration] = &[];

pub static KIND: crate::container::Kind = crate::container::Kind {
    format: FORMAT,
    noun: "campaign",
    schema_version: SCHEMA_VERSION,
    migrations: MIGRATIONS,
    limits: crate::container::Limits { file: 256 << 20, entries: 16384, entry: crate::chum5lz::MAX_DECOMPRESSED, total: 1 << 30, manifest: 8 << 20 },
};
/// File extension, without the dot.
pub const EXTENSION: &str = "chummercampaign";

// ---------------------------------------------------------------------------
// Ids
// ---------------------------------------------------------------------------

/// 128 bits from the process's randomly keyed hasher, the clock and a
/// counter. Not for secrets (invite tokens come from chummer-net's OS
/// random source), but unique enough for ids.
pub(crate) fn random16() -> [u8; 16] {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut out = [0u8; 16];
    for (i, half) in out.chunks_mut(8).enumerate() {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(t);
        h.write_u64(n);
        h.write_usize(i);
        let mut rng = crate::dice::Rng::from_time();
        h.write_u64(rng.next_u64());
        half.copy_from_slice(&h.finish().to_le_bytes());
    }
    out
}

fn hex16(b: &[u8; 16]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex16(s: &str) -> Option<[u8; 16]> {
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("not a valid {0}: expected 32 hex digits")]
pub struct BadId(&'static str);

macro_rules! id16 {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub [u8; 16]);

        impl $name {
            pub fn random() -> Self {
                Self(random16())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&hex16(&self.0))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self)
            }
        }

        impl FromStr for $name {
            type Err = BadId;
            fn from_str(s: &str) -> Result<Self, BadId> {
                unhex16(s).map(Self).ok_or(BadId(stringify!($name)))
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s: std::borrow::Cow<'de, str> = Deserialize::deserialize(d)?;
                s.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}

id16!(
    /// A campaign; the same form as `chummer_net::invite::CampaignId`.
    CampaignId
);
id16!(
    /// A board, battle scene or other canvas of a campaign ([`scene`]).
    SceneId
);
id16!(
    /// A member of a campaign (one character). Stable for the member's
    /// life, so the sync layer can key versions and logs by it.
    MemberId
);
id16!(
    /// A combatant in an encounter.
    CombatantId
);
id16!(
    /// A page of the campaign's notes vault ([`notes`]).
    PageId
);

// ---------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------

/// What a member is: a type label with its icon, nothing more. Who plays
/// it is [`Member::is_player`]; no rule may ask the kind for that. Older
/// files' "Player" (every character made in the builder, whoever had it)
/// loads as [`MemberKind::Character`]. Unknown kinds from newer files load
/// as [`MemberKind::Other`] with their name kept.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum MemberKind {
    #[default]
    Character,
    Npc,
    Critter,
    Enemy,
    Spirit,
    Drone,
    Other(String),
}

impl MemberKind {
    /// The kinds one can pick.
    pub const ALL: [MemberKind; 6] = [MemberKind::Character, MemberKind::Npc, MemberKind::Enemy, MemberKind::Critter, MemberKind::Spirit, MemberKind::Drone];

    pub fn as_str(&self) -> &str {
        match self {
            MemberKind::Character => "Character",
            MemberKind::Npc => "NPC",
            MemberKind::Critter => "Critter",
            MemberKind::Enemy => "Enemy",
            MemberKind::Spirit => "Spirit",
            MemberKind::Drone => "Drone",
            MemberKind::Other(s) => s,
        }
    }

}

impl From<String> for MemberKind {
    fn from(s: String) -> MemberKind {
        match s.as_str() {
            "Character" | "Player" => MemberKind::Character,
            "NPC" | "Npc" => MemberKind::Npc,
            "Critter" => MemberKind::Critter,
            "Enemy" => MemberKind::Enemy,
            "Spirit" => MemberKind::Spirit,
            "Drone" => MemberKind::Drone,
            _ => MemberKind::Other(s),
        }
    }
}

impl From<MemberKind> for String {
    fn from(k: MemberKind) -> String {
        k.as_str().to_owned()
    }
}

/// A heading of the roster ([`Campaign::roster`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RosterGroup {
    /// The characters players have ([`Member::is_player`]).
    Players,
    /// The GM's characters of one group or faction.
    Named(String),
    /// The GM's characters in no group.
    Others,
}

/// Where a member's character lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "storage", rename_all = "lowercase")]
pub enum MemberCharacter {
    /// Inside the campaign file, as canonical XML.
    Embedded {
        #[serde(default)]
        xml: String,
    },
    /// In its own `.chum5`/`.chum5lz`.
    Linked {
        #[serde(default)]
        path: PathBuf,
    },
}

impl Default for MemberCharacter {
    fn default() -> Self {
        MemberCharacter::Embedded { xml: String::new() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub id: MemberId,
    pub kind: MemberKind,
    /// The roster name (kept in step with the character's name).
    pub name: String,
    pub character: MemberCharacter,
    /// Who plays it ("Anna"); empty for the GM's characters.
    pub player: String,
    /// The owning player's node id (hex), for online campaigns.
    pub owner: Option<String>,
    /// Group or faction ("Halloweeners", "Lone Star").
    pub group: String,
    pub notes: String,
    /// Put away: the roster shows it only under its Archived filter.
    pub archived: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CampaignError {
    #[error("could not read {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("not a chummer-rs campaign file")]
    NotACampaign,
    #[error("the campaign file is damaged: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the member's character could not be loaded: {0}")]
    Character(#[from] LoadError),
    #[error("the member has no character")]
    Empty,
    #[error("cannot open the campaign: {0}")]
    Format(#[from] crate::container::ContainerError),
}

impl Member {
    fn new(kind: MemberKind, name: String, character: MemberCharacter) -> Member {
        Member { id: MemberId::random(), kind, name, character, ..Default::default() }
    }

    /// A member whose character is kept in the campaign file.
    pub fn embedded(kind: MemberKind, ch: &Character) -> Member {
        Member::new(kind, ch.display_name(), MemberCharacter::Embedded { xml: command::canonical(ch) })
    }

    /// A member whose character stays in its own file.
    pub fn linked(kind: MemberKind, path: &Path, ch: &Character) -> Member {
        Member::new(kind, ch.display_name(), MemberCharacter::Linked { path: path.to_owned() })
    }

    /// A player has this character: on the server (`owner`), or by name
    /// alone (a table without accounts). The one place that decides who is
    /// a player character; everyone else is the GM's.
    pub fn is_player(&self) -> bool {
        self.owner.is_some() || !self.player.trim().is_empty()
    }

    /// Give it to a player (their id on the server, if they have one, and
    /// their name), or back to the GM with `None`.
    pub fn assign(&mut self, to: Option<(Option<String>, String)>) {
        (self.owner, self.player) = to.unwrap_or_default();
    }

    /// Its heading in the roster.
    pub fn roster_group(&self) -> RosterGroup {
        match self.group.trim() {
            _ if self.is_player() => RosterGroup::Players,
            "" => RosterGroup::Others,
            g => RosterGroup::Named(g.to_owned()),
        }
    }

    pub fn is_linked(&self) -> bool {
        matches!(self.character, MemberCharacter::Linked { .. })
    }

    /// The linked file, resolved against the campaign's folder.
    pub fn linked_path(&self, base: Option<&Path>) -> Option<PathBuf> {
        match &self.character {
            MemberCharacter::Linked { path } if path.is_relative() => Some(base.map_or_else(|| path.clone(), |b| b.join(path))),
            MemberCharacter::Linked { path } => Some(path.clone()),
            MemberCharacter::Embedded { .. } => None,
        }
    }

    /// Load the character. `base` is the campaign file's folder.
    pub fn load_character(&self, base: Option<&Path>) -> Result<Character, CampaignError> {
        match &self.character {
            MemberCharacter::Embedded { xml } if xml.is_empty() => Err(CampaignError::Empty),
            MemberCharacter::Embedded { xml } => Ok(Character::from_str(xml)?),
            MemberCharacter::Linked { .. } => {
                let p = self.linked_path(base).expect("linked");
                Ok(Character::load(&p)?)
            }
        }
    }

    /// Keep `ch` as the member's character: an embedded member stores its
    /// canonical form (a linked one is saved to its file by the caller).
    /// The roster name follows the character.
    pub fn store_character(&mut self, ch: &Character) {
        if let MemberCharacter::Embedded { xml } = &mut self.character {
            *xml = command::canonical(ch);
        }
        self.name = ch.display_name();
    }
}

/// One line of the campaign's activity feed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogItem {
    /// Unix time in milliseconds.
    pub at: i64,
    /// Who made the change ("GM", a player's name); empty for the local user.
    pub author: String,
    pub member: Option<MemberId>,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Campaign {
    pub id: CampaignId,
    pub name: String,
    /// When the campaign was made (ISO, UTC).
    pub created: String,
    pub gm_notes: String,
    pub members: Vec<Member>,
    pub encounters: Vec<Encounter>,
    /// Which encounter each battle map fights (battle map → encounter).
    pub battle_encounters: std::collections::BTreeMap<SceneId, CombatantId>,
    /// The activity feed, oldest first.
    pub log: Vec<LogItem>,
    /// Who sees which dice rolls (online campaigns).
    pub roll_settings: RollSettings,
    /// The last [`ROLLS_KEPT`] dice rolls at the table, the GM's and (online)
    /// the players', newest first.
    pub rolls: Vec<LoggedRoll>,
    /// The settings preset (its key) that characters made for the campaign
    /// start with; empty for none. Online, the preset reaches the players
    /// with their characters.
    pub default_settings: String,
    /// Every character of the campaign uses [`Campaign::default_settings`]
    /// (online, the server holds the players' characters to it too).
    #[serde(default)]
    pub settings_required: bool,
    /// The authority server the campaign runs on, once it is online.
    pub server: Option<ServerLink>,
    /// Boards and battle scenes ([`scene`]); in the container as
    /// `scenes/<id>.json`, their pictures in the image store ([`crate::blob`]).
    #[serde(default)]
    pub scenes: Vec<scene::Scene>,
    /// The GM's library: tokens and pictures to place again (a
    /// character's token kept as it was set up).
    #[serde(default)]
    pub library: Vec<scene::Asset>,
    /// What the GM wrote about the things in the stash (the things are on
    /// the campaign's server, in a character of their own).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stash: Vec<StashNote>,
}

/// The stash where members are named: it is opened and changed like a
/// character of the campaign, but is nobody's and in no list.
pub const STASH: MemberId = MemberId([0xff; 16]);

/// A thing in the GM's stash.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StashNote {
    /// The item's guid.
    pub id: String,
    pub note: String,
    /// The GM's heading for it ("Warehouse"); empty for none.
    pub group: String,
    /// The character it is meant for.
    #[serde(rename = "for", skip_serializing_if = "Option::is_none")]
    pub meant: Option<MemberId>,
}

/// Where an online campaign runs: its authority server and its id there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerLink {
    /// The server's address as this app reaches it (`https://...`).
    pub url: String,
    /// The address players reach it at, when it differs (a server in the
    /// GM's app: the machine's network address).
    pub public_url: String,
    /// The campaign's id on the server (32 hex digits).
    pub campaign: String,
}

/// Rolls a campaign file keeps.
pub const ROLLS_KEPT: usize = 200;

/// Who sees which dice rolls in an online campaign. The GM sees every
/// roll; a player sees their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RollSettings {
    /// The GM's rolls are shown to players (off: only those the GM rolls
    /// openly one by one).
    pub show_gm_rolls: bool,
    /// Players see each other's rolls.
    pub players_see_each_other: bool,
}

impl Default for RollSettings {
    fn default() -> Self {
        RollSettings { show_gm_rolls: false, players_see_each_other: true }
    }
}

/// A dice roll in the campaign's roll log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggedRoll {
    /// The online campaign's id for it (`<origin hex>:<seq>`), to merge
    /// with the authority's roll log; empty for a roll made offline.
    pub id: String,
    /// Whose roll it is (the member's or character's name).
    pub who: String,
    pub member: Option<MemberId>,
    /// A player's roll: the player ("Anna"); empty for the GM's.
    pub player: String,
    /// The GM's roll was shown to players.
    pub open: bool,
    pub roll: crate::dice::RollRecord,
}

/// The file's envelope around a [`Campaign`].
#[derive(Serialize, Deserialize)]
struct FileDoc {
    #[serde(default)]
    format: String,
    #[serde(default)]
    version: u32,
    #[serde(flatten)]
    campaign: Campaign,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Campaign {
    pub fn new(name: impl Into<String>) -> Campaign {
        Campaign { id: CampaignId::random(), name: name.into(), created: crate::chargen::now_iso(), ..Default::default() }
    }

    /// What the GM wrote about the stash's item `guid`.
    pub fn stash_note(&self, guid: &str) -> StashNote {
        self.stash.iter().find(|n| n.id == guid).cloned().unwrap_or_else(|| StashNote { id: guid.to_owned(), ..Default::default() })
    }

    /// Keeps `note` (nothing written: no entry).
    pub fn set_stash_note(&mut self, note: StashNote) {
        let at = self.stash.iter().position(|n| n.id == note.id);
        let blank = note.note.trim().is_empty() && note.group.trim().is_empty() && note.meant.is_none();
        match at {
            Some(i) if blank => {
                self.stash.remove(i);
            }
            Some(i) => self.stash[i] = note,
            None if blank => {}
            None => self.stash.push(note),
        }
    }

    pub fn member(&self, id: MemberId) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    pub fn member_mut(&mut self, id: MemberId) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.id == id)
    }

    /// Add a member; returns its id.
    pub fn add(&mut self, m: Member) -> MemberId {
        let id = m.id;
        self.note(None, "", format!("Added {} ({})", m.name, m.kind.as_str()));
        self.members.push(m);
        id
    }

    /// Remove a member, and its combatants from every encounter.
    pub fn remove(&mut self, id: MemberId) -> Option<Member> {
        let i = self.members.iter().position(|m| m.id == id)?;
        let m = self.members.remove(i);
        for e in &mut self.encounters {
            e.combatants.retain(|c| c.member != Some(id));
        }
        self.note(None, "", format!("Removed {}", m.name));
        Some(m)
    }

    /// Add a line to the feed.
    pub fn note(&mut self, member: Option<MemberId>, author: &str, description: impl Into<String>) {
        self.log.push(LogItem { at: now_ms(), author: author.to_owned(), member, description: description.into() });
    }

    /// The JSON document (uncompressed), as the file holds it.
    pub fn to_json(&self) -> String {
        let doc = FileDoc { format: FORMAT.into(), version: VERSION, campaign: self.clone() };
        serde_json::to_string_pretty(&doc).expect("campaigns serialise")
    }

    pub fn from_json(s: &str) -> Result<Campaign, CampaignError> {
        let doc: FileDoc = serde_json::from_str(s)?;
        if doc.format != FORMAT {
            return Err(CampaignError::NotACampaign);
        }
        Ok(doc.campaign)
    }

    /// Write the campaign to `path` (atomically: a failed write leaves the
    /// old file).
    pub fn save(&self, path: &Path) -> Result<(), CampaignError> {
        crate::container::atomic_write(path, &self.to_bytes()).map_err(|e| CampaignError::Io(path.to_owned(), e))
    }

    /// The `.chummercampaign` container's bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        use crate::container::Archive;
        let mut a = Archive::new();
        let mut doc = serde_json::to_value(self).expect("campaigns serialise");
        if let Some(members) = doc.get_mut("members").and_then(|m| m.as_array_mut()) {
            for m in members {
                let id = m.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
                let Some(c) = m.get_mut("character").and_then(|c| c.as_object_mut()) else { continue };
                if c.get("storage").and_then(|s| s.as_str()) != Some("embedded") {
                    continue;
                }
                let xml = c.remove("xml").and_then(|x| x.as_str().map(str::to_owned)).unwrap_or_default();
                if xml.is_empty() || id.is_empty() {
                    continue;
                }
                let entry = format!("members/{id}.xml");
                // Mugshots out, as in a .chumrs; a document that does not
                // parse is kept as it is.
                match crate::xml::parse(&xml) {
                    Ok(d) => {
                        let (text, shots) = crate::chumrs::split_document(d, &format!("members/{id}/"));
                        a.put(entry.clone(), text);
                        for (n, b) in shots {
                            a.put(n, b);
                        }
                    }
                    Err(_) => a.put(entry.clone(), xml),
                }
                c.insert("entry".into(), entry.into());
            }
        }
        // Scenes as entries of their own (a board's drawings can be long).
        if let Some(scenes) = doc.as_object_mut().and_then(|d| d.remove("scenes")).and_then(|s| match s {
            serde_json::Value::Array(v) => Some(v),
            _ => None,
        }) {
            let mut index = Vec::new();
            for s in scenes {
                let id = s.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
                if id.is_empty() {
                    continue;
                }
                let entry = format!("scenes/{id}.json");
                a.put(entry.clone(), serde_json::to_vec(&s).expect("scenes serialise"));
                index.push(serde_json::Value::String(entry));
            }
            doc["scene_entries"] = serde_json::Value::Array(index);
        }
        a.put(CAMPAIGN_ENTRY, serde_json::to_vec_pretty(&doc).expect("campaigns serialise"));
        a.manifest.created = if self.created.is_empty() || self.created.ends_with('Z') { self.created.clone() } else { format!("{}Z", self.created) };
        a.manifest.extra.insert("summary".into(), serde_json::json!({ "name": self.name, "members": self.members.len() }));
        crate::container::encode(&KIND, &a)
    }

    pub fn load(path: &Path) -> Result<Campaign, CampaignError> {
        let bytes = std::fs::read(path).map_err(|e| CampaignError::Io(path.to_owned(), e))?;
        Campaign::from_bytes(&bytes)
    }

    /// A campaign from a file's bytes: the container, or the older single
    /// LZMA stream (or plain JSON) of [`Campaign::to_json`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Campaign, CampaignError> {
        if crate::container::is_container(bytes) {
            return Campaign::from_container(bytes);
        }
        let text = match bytes.iter().find(|b| !b.is_ascii_whitespace()) {
            Some(b'{') => bytes.to_vec(),
            _ => crate::chum5lz::decompress(bytes).map_err(|_| CampaignError::NotACampaign)?,
        };
        let text = String::from_utf8(text).map_err(|_| CampaignError::NotACampaign)?;
        Campaign::from_json(&text)
    }

    fn from_container(bytes: &[u8]) -> Result<Campaign, CampaignError> {
        use crate::container::ContainerError;
        let a = match crate::container::decode(&KIND, bytes) {
            Ok(a) => a,
            Err(ContainerError::WrongFormat { .. } | ContainerError::NotAContainer(_)) => return Err(CampaignError::NotACampaign),
            Err(e) => return Err(e.into()),
        };
        let text = a.text(CAMPAIGN_ENTRY)?.ok_or_else(|| ContainerError::Corrupt(format!("{CAMPAIGN_ENTRY} is missing")))?;
        let mut doc: serde_json::Value = serde_json::from_str(text)?;
        if let Some(entries) = doc.as_object_mut().and_then(|d| d.remove("scene_entries")) {
            let mut scenes = Vec::new();
            for e in entries.as_array().into_iter().flatten().filter_map(|e| e.as_str()) {
                let raw = a.text(e)?.ok_or_else(|| ContainerError::Corrupt(format!("{e} is missing")))?;
                scenes.push(serde_json::from_str::<serde_json::Value>(raw)?);
            }
            doc["scenes"] = serde_json::Value::Array(scenes);
        }
        if let Some(members) = doc.get_mut("members").and_then(|m| m.as_array_mut()) {
            for m in members {
                let Some(c) = m.get_mut("character").and_then(|c| c.as_object_mut()) else { continue };
                let Some(entry) = c.remove("entry").and_then(|e| e.as_str().map(str::to_owned)) else { continue };
                let raw = a.text(&entry)?.ok_or_else(|| ContainerError::Corrupt(format!("{entry} is missing")))?;
                let xml = match crate::xml::parse(raw) {
                    Ok(mut d) => {
                        crate::chumrs::insert_mugshots(&mut d, &a)?;
                        d.to_xml_string()
                    }
                    // Not XML: as stored (the member fails to load later,
                    // with the parser's message).
                    Err(_) => raw.to_owned(),
                };
                c.insert("xml".into(), xml.into());
            }
        }
        Ok(serde_json::from_value(doc)?)
    }

    /// The roster: the players' characters, then the GM's by group (by
    /// name), those in no group last; each as added.
    pub fn roster(&self) -> Vec<(RosterGroup, Vec<&Member>)> {
        let mut groups: Vec<RosterGroup> = self.members.iter().map(Member::roster_group).collect();
        groups.sort_by_cached_key(|g| match g {
            RosterGroup::Players => (0, String::new(), String::new()),
            RosterGroup::Named(n) => (1, n.to_lowercase(), n.clone()),
            RosterGroup::Others => (2, String::new(), String::new()),
        });
        groups.dedup();
        groups
            .into_iter()
            .map(|g| {
                let ms = self.members.iter().filter(|m| m.roster_group() == g).collect();
                (g, ms)
            })
            .collect()
    }

    /// The groups the members are in, by name.
    pub fn groups(&self) -> Vec<String> {
        let mut out: Vec<String> = self.members.iter().map(|m| m.group.trim().to_owned()).filter(|g| !g.is_empty()).collect();
        out.sort_by_key(|g| g.to_lowercase());
        out.dedup();
        out
    }

    /// The next free number for copies named "`base` N". A member named
    /// just `base` counts as number 1.
    pub fn next_number(&self, base: &str) -> u32 {
        self.members
            .iter()
            .filter_map(|m| if m.name == base { Some(1) } else { m.name.strip_prefix(base)?.strip_prefix(' ')?.parse::<u32>().ok() })
            .max()
            .map_or(1, |n| n.saturating_add(1))
    }

    /// The name for a new member called `name` that tells it apart from
    /// the others: `name` while no member has it or a numbered form of
    /// it, else the next "`base` N" ("Ganger" with a Ganger there →
    /// "Ganger 2").
    pub fn unique_name(&self, name: &str) -> String {
        let base = strip_number(name);
        let taken = self.members.iter().any(|m| m.name == name) || (base == name && self.next_number(base) > 1);
        if taken {
            format!("{base} {}", self.next_number(base))
        } else {
            name.to_owned()
        }
    }

    /// The member to call "`base` 1" when a numbered "`base` N" joins it:
    /// the only one named just `base`, if no player has it and it is not
    /// linked (renaming changes a linked member's own file) and "`base`
    /// 1" is free.
    pub fn unnumbered(&self, base: &str) -> Option<MemberId> {
        let one = format!("{base} 1");
        if self.members.iter().any(|m| m.name == one) {
            return None;
        }
        let mut bare = self.members.iter().filter(|m| m.name == base);
        match (bare.next(), bare.next()) {
            (Some(m), None) if !m.is_player() && !m.is_linked() => Some(m.id),
            _ => None,
        }
    }

    /// A member's new roster name, on the member and its combatants. The
    /// character's own name is changed by a command
    /// ([`rename_command`]); this follows it.
    pub fn set_member_name(&mut self, id: MemberId, name: &str) {
        if let Some(m) = self.member_mut(id) {
            if m.name != name {
                m.name = name.to_owned();
            }
        }
        for e in &mut self.encounters {
            e.rename_member(id, name);
        }
    }

    /// Add `count` copies of `template` (with `ch`, its character), each
    /// with fresh GUIDs and a numbered name ("Halloweener Ganger 3"). The
    /// copies are embedded, also when the template is linked. Returns the
    /// new members' ids. A copy is the GM's, also of a player's character.
    pub fn add_copies(&mut self, engine: &Engine, template: &Member, ch: &Character, count: u32) -> Vec<MemberId> {
        let base = strip_number(&template.name).to_owned();
        let first = self.next_number(&base);
        (0..count)
            .map(|i| {
                let name = format!("{base} {}", first.saturating_add(i));
                let copy = named_copy(engine, ch, &name);
                let mut m = Member::embedded(template.kind.clone(), &copy);
                m.group = template.group.clone();
                m.notes = template.notes.clone();
                self.add(m)
            })
            .collect()
    }
}

/// "Halloweener Ganger 3" → "Halloweener Ganger".
pub fn strip_number(name: &str) -> &str {
    match name.rsplit_once(' ') {
        Some((head, n)) if !head.is_empty() && n.parse::<u32>().is_ok() => head,
        _ => name,
    }
}

// ---------------------------------------------------------------------------
// Copies
// ---------------------------------------------------------------------------

/// A copy of a character with new GUIDs for all its items, skills,
/// contacts and ledger entries. Every text that equals an old GUID is
/// replaced (parent links, improvement sources, active clips), so the copy
/// is consistent, e.g. a clip's `<id>` of the loaded ammunition. Data ids
/// (`<sourceid>`, `<suid>`, a record's `<id>`) never equal an item's GUID
/// and stay. The copy
/// has no file and is marked modified.
pub fn fresh_copy(ch: &Character) -> Character {
    let mut doc = ch.to_document();
    let mut guids: Vec<String> = Vec::new();
    let mut data_ids: std::collections::HashSet<String> = Default::default();
    collect_ids(&doc, &mut guids, &mut data_ids);
    let map: std::collections::HashMap<String, String> = guids
        .into_iter()
        .filter(|g| !data_ids.contains(g) && g.chars().any(|c| c != '0' && c != '-'))
        .map(|g| (g, crate::items::new_guid()))
        .collect();
    remap(&mut doc, &map);
    let mut copy = Character::from_document(doc).expect("a character's own document loads");
    copy.file = None;
    copy.dirty = true;
    copy
}

fn collect_ids(e: &Element, guids: &mut Vec<String>, data: &mut std::collections::HashSet<String>) {
    for c in e.elements() {
        let t = c.text().trim().to_ascii_lowercase();
        if !t.is_empty() {
            match c.name.as_str() {
                "guid" if !guids.contains(&t) => guids.push(t),
                "sourceid" | "suid" => {
                    data.insert(t);
                }
                _ => {}
            }
        }
        collect_ids(c, guids, data);
    }
}

fn remap(e: &mut Element, map: &std::collections::HashMap<String, String>) {
    for n in &mut e.children {
        match n {
            Node::Text(t) => {
                if let Some(new) = map.get(&t.trim().to_ascii_lowercase()) {
                    *t = new.clone();
                }
            }
            Node::Element(c) => remap(c, map),
            _ => {}
        }
    }
}

/// The field a character's shown name is in: the alias when it has one,
/// else the name (see `Character::display_name`).
pub fn name_key(ch: &Character) -> &'static str {
    if ch.field("alias").trim().is_empty() {
        "name"
    } else {
        "alias"
    }
}

/// The command that renames `ch` to `name` (its [`name_key`] field), so
/// a rename is undone, saved and synced as any edit is.
pub fn rename_command(ch: &Character, name: &str) -> Command {
    Command::SetField { key: name_key(ch).into(), value: name.to_owned() }
}

/// A fresh copy of `ch` renamed to `name` (the alias when it has one, else
/// the name), through a command as any edit is.
pub fn named_copy(engine: &Engine, ch: &Character, name: &str) -> Character {
    let mut copy = fresh_copy(ch);
    let seed = random16();
    let env = Envelope::new(rename_command(&copy, name), u64::from_le_bytes(seed[..8].try_into().expect("8 bytes")), now_ms(), "GM");
    // Setting a plain field cannot be refused.
    let _ = command::apply(&mut copy, engine, &env);
    copy.dirty = true;
    copy
}

/// A new NPC: a karma-build character of `metatype` with a PACKS kit
/// (given as its XML) applied, as `Add PACKS Kit` would on a new
/// character. Stays in creation mode, so the GM can adjust it. It uses
/// `preferred` (the campaign's [`Campaign::default_settings`]) when that is
/// a karma-build preset.
pub fn kit_npc(engine: &Engine, metatype: &str, kit_xml: &str, name: &str, preferred: &str) -> Result<Character, String> {
    let karma = crate::chargen::creation_presets(engine).into_iter().filter(|p| p.build_method() == "Karma").collect::<Vec<_>>();
    let wanted = engine.settings().find(preferred).map(|p| p.key());
    let preset = karma.iter().find(|p| Some(p.key()) == wanted).or_else(|| karma.first()).ok_or("no Karma build settings preset")?.key();
    let spec = crate::chargen::NewCharacter {
        settings_id: preset,
        metatype: metatype.to_owned(),
        metavariant: None,
        priorities: crate::chargen::Priorities(['E'; 5]),
        talent: String::new(),
        talent_skills: Vec::new(),
        name: name.to_owned(),
    };
    let mut ch = crate::chargen::create(engine, &spec)?;
    let env = Envelope::new(Command::ApplyKit { kit: kit_xml.to_owned() }, u64::from_le_bytes(random16()[..8].try_into().expect("8 bytes")), now_ms(), "GM");
    command::apply(&mut ch, engine, &env).map_err(|e| e.reason)?;
    Ok(ch)
}

// ---------------------------------------------------------------------------
// The activity feed from command logs
// ---------------------------------------------------------------------------

/// What the feed has taken from one member's [`command::Session`] log, so
/// later calls add only what is new.
#[derive(Debug, Clone, Default)]
pub struct FeedCursor {
    /// (seed, coalesce key, feed text) of the log entries seen, in order.
    seen: Vec<(u64, Option<String>, String)>,
}

/// The feed's text for a log entry. GM awards read "GM gave Ghost 100
/// karma: note"; anything else is the command's own description.
pub fn feed_text(entry: &command::LogEntry, member: &str) -> String {
    if let Command::ManualExpense { karma, gain, expense } = &entry.envelope.cmd {
        let who = if entry.envelope.author.is_empty() { "You" } else { entry.envelope.author.as_str() };
        let amount = if *karma { format!("{} karma", crate::improvement::fmt_num(expense.amount)) } else { format!("{}¥", crate::improvement::fmt_num(expense.amount)) };
        let text = if *gain { format!("{who} gave {member} {amount}") } else { format!("{who} took {amount} from {member}") };
        return if expense.reason.is_empty() { text } else { format!("{text}: {}", expense.reason) };
    }
    entry.description.clone()
}

impl Campaign {
    /// Bring the feed up to date with a member's session log: new entries
    /// are added; an entry a burst of typing merged into the last one
    /// replaces the feed's last line for it; entries that were undone add
    /// "Undone: …".
    pub fn absorb(&mut self, member: MemberId, log: &[command::LogEntry], cursor: &mut FeedCursor) {
        let name = self.member(member).map(|m| m.name.clone()).unwrap_or_default();
        let common = cursor.seen.iter().zip(log).take_while(|(s, e)| s.0 == e.envelope.seed).count();
        let mut start = common;
        let gone = &cursor.seen[common..];
        if gone.len() == 1 && log.len() == common + 1 {
            let e = &log[common];
            let key = e.envelope.cmd.coalesce_key();
            if key.is_some() && gone[0].1 == key {
                // Merged edit: rewrite the feed's last line for this member.
                if let Some(item) = self.log.iter_mut().rev().find(|i| i.member == Some(member)) {
                    item.description = feed_text(e, &name);
                    item.at = e.envelope.at;
                    start = common + 1;
                }
            }
        }
        if start == common {
            for (_, _, desc) in gone.iter().rev() {
                self.log.push(LogItem { at: now_ms(), author: String::new(), member: Some(member), description: format!("Undone: {desc}") });
            }
        }
        for e in &log[start..] {
            self.log.push(LogItem { at: e.envelope.at, author: e.envelope.author.clone(), member: Some(member), description: feed_text(e, &name) });
        }
        cursor.seen = log.iter().map(|e| (e.envelope.seed, e.envelope.cmd.coalesce_key(), feed_text(e, &name))).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_hex_and_parse() {
        let a = CampaignId::random();
        let b = CampaignId::random();
        assert_ne!(a, b);
        let s = a.to_string();
        assert_eq!(s.len(), 32);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(s.parse::<CampaignId>().unwrap(), a);
        assert!("xyz".parse::<MemberId>().is_err());
        assert_eq!(serde_json::to_string(&a).unwrap(), format!("\"{s}\""));
    }

    #[test]
    fn unknown_fields_and_kinds_load() {
        let json = r#"{"format":"chummer-rs campaign","version":7,"name":"Seattle","future":{"x":1},
            "members":[{"kind":"Mech","name":"Big","character":{"storage":"embedded","xml":""},"extra":true}]}"#;
        let c = Campaign::from_json(json).unwrap();
        assert_eq!(c.name, "Seattle");
        assert_eq!(c.members[0].kind, MemberKind::Other("Mech".into()));
        let back = Campaign::from_json(&c.to_json()).unwrap();
        assert_eq!(back.members[0].kind.as_str(), "Mech");
        assert!(matches!(Campaign::from_json(r#"{"format":"other"}"#), Err(CampaignError::NotACampaign)));
    }

    /// Who has a character decides where it is, not its kind; an older
    /// file's "Player" that nobody plays is the GM's.
    #[test]
    fn the_roster_goes_by_who_plays() {
        let json = r#"{"format":"chummer-rs campaign","version":1,"members":[
            {"kind":"Player","name":"Unplayed","character":{"storage":"embedded","xml":""}},
            {"kind":"NPC","name":"Hers","player":"Anna","group":"Crew","character":{"storage":"embedded","xml":""}},
            {"kind":"Player","name":"Online","owner":"ab12","character":{"storage":"embedded","xml":""}},
            {"kind":"NPC","name":"Zed","group":"Zulu","character":{"storage":"embedded","xml":""}},
            {"kind":"Enemy","name":"Ash","group":" ash ","character":{"storage":"embedded","xml":""}}]}"#;
        let mut c = Campaign::from_json(json).unwrap();
        assert_eq!(c.members[0].kind, MemberKind::Character);
        let show = |c: &Campaign| c.roster().into_iter().map(|(g, ms)| (g, ms.iter().map(|m| m.name.clone()).collect::<Vec<_>>())).collect::<Vec<_>>();
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            show(&c),
            [
                (RosterGroup::Players, names(&["Hers", "Online"])),
                (RosterGroup::Named("ash".into()), names(&["Ash"])),
                (RosterGroup::Named("Zulu".into()), names(&["Zed"])),
                (RosterGroup::Others, names(&["Unplayed"])),
            ]
        );
        c.members[2].assign(None);
        c.members[0].assign(Some((None, "Ben".into())));
        assert_eq!(show(&c)[0].1, names(&["Unplayed", "Hers"]), "assigning moves it");
        assert!(!Campaign::from_json(&c.to_json()).unwrap().members[2].is_player());
    }

    #[test]
    fn roll_settings_and_the_roll_log_round_trip() {
        let c = Campaign::from_json(r#"{"format":"chummer-rs campaign","version":1,"name":"Seattle"}"#).unwrap();
        assert_eq!(c.roll_settings, RollSettings { show_gm_rolls: false, players_see_each_other: true }, "an older file gets the defaults");
        let mut c = Campaign::new("x");
        c.roll_settings.show_gm_rolls = true;
        let roll = crate::dice::RollRecord { at: 5, label: "Soak".into(), pool: 3, dice: vec![6, 1, 2], ..Default::default() };
        c.rolls.push(LoggedRoll { id: "ab:1".into(), who: "Raven".into(), player: "Anna".into(), roll, ..Default::default() });
        let back = Campaign::from_json(&c.to_json()).unwrap();
        assert_eq!((back.roll_settings, &back.rolls), (c.roll_settings, &c.rolls));
    }

    #[test]
    fn numbering() {
        assert_eq!(strip_number("Halloweener Ganger 3"), "Halloweener Ganger");
        assert_eq!(strip_number("Ganger"), "Ganger");
        assert_eq!(strip_number("2"), "2");
        let mut c = Campaign::new("x");
        assert_eq!(c.next_number("Ganger"), 1);
        c.members.push(Member { name: "Ganger 4".into(), ..Default::default() });
        c.members.push(Member { name: "Gangers 9".into(), ..Default::default() });
        assert_eq!(c.next_number("Ganger"), 5);
    }

    #[test]
    fn new_members_get_names_told_apart() {
        let npc = |name: &str| Member { id: MemberId::random(), kind: MemberKind::Npc, name: name.into(), ..Default::default() };
        let mut c = Campaign::new("x");
        assert_eq!(c.unique_name("Ganger"), "Ganger", "the first keeps its name");
        c.members.push(npc("Ganger"));
        assert_eq!(c.next_number("Ganger"), 2, "a bare Ganger counts as 1");
        assert_eq!(c.unique_name("Ganger"), "Ganger 2");
        let first = c.members[0].id;
        assert_eq!(c.unnumbered("Ganger"), Some(first), "the bare one becomes Ganger 1");
        c.set_member_name(first, "Ganger 1");
        c.members.push(npc("Ganger 2"));
        assert_eq!(c.unique_name("Ganger"), "Ganger 3");
        assert_eq!(c.unique_name("Ganger 2"), "Ganger 3", "a taken numbered name moves on");
        assert_eq!(c.unique_name("Lone Star Officer"), "Lone Star Officer");
        assert_eq!(c.unnumbered("Ganger"), None, "nobody unnumbered");
        // Players and linked members keep their names.
        let mut p = npc("Ghost");
        p.player = "Anna".into();
        c.members.push(p);
        assert_eq!(c.unique_name("Ghost"), "Ghost 2");
        assert_eq!(c.unnumbered("Ghost"), None);
        let mut l = npc("Rigger");
        l.character = MemberCharacter::Linked { path: "rigger.chum5".into() };
        c.members.push(l);
        assert_eq!(c.unnumbered("Rigger"), None);
    }

    #[test]
    fn renames_reach_combatants_and_the_character() {
        let mut c = Campaign::new("x");
        let m = Member { id: MemberId::random(), kind: MemberKind::Npc, name: "Ganger".into(), ..Default::default() };
        let id = c.add(m);
        let mut e = Encounter::new("e");
        e.combatants.push(Combatant::for_member(id, "Ganger"));
        e.combatants.push(Combatant::ad_hoc("Guard", 8, 1, 10, 10));
        c.encounters.push(e);
        c.set_member_name(id, "Ganger Boss");
        assert_eq!(c.member(id).unwrap().name, "Ganger Boss");
        let names: Vec<&str> = c.encounters[0].combatants.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Ganger Boss", "Guard"]);
        // The character: the alias when it has one, else the name.
        let mut ch = Character::from_str("<character><name>Ganger</name></character>").unwrap();
        assert!(matches!(rename_command(&ch, "Ganger 1"), Command::SetField { key, value } if key == "name" && value == "Ganger 1"));
        ch.set_field("alias", "Spike");
        assert!(matches!(rename_command(&ch, "Spike 2"), Command::SetField { key, value } if key == "alias" && value == "Spike 2"));
    }
}
