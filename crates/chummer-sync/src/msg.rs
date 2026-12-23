//! The sync messages: what travels inside chummer-net's opaque campaign
//! payloads (`RequestBody::Campaign`, its answer and the server's pushes).
//!
//! Every message is encoded as one version byte ([`SYNC_VERSION`]) and the
//! postcard form of a [`ClientMessage`] or [`ServerMessage`]. A peer
//! refuses a version it does not know rather than misreading it.
//!
//! Flow (each `ClientMessage` is one request, its `ServerMessage` the
//! answer; the server pushes `ServerMessage`s too):
//! 1. After chummer-net's handshake, the client sends [`ClientMessage::Join`]
//!    (with the invite's member key the first time) and the versions it
//!    already has; the server answers
//!    [`ServerMessage::Joined`]: the membership (which characters this
//!    member may see) and a [`Push`] for every character the client is
//!    behind on.
//! 2. [`ClientMessage::Submit`] carries a [`SubmitBatch`]; the answer is an
//!    [`Ack`], which also carries the authoritative log from the batch's
//!    base version, so the client never has to order an ack against pushes.
//! 3. The host sends [`ServerMessage::Push`] on its own when another member
//!    (usually the GM) changed a character the client sees.
//! 4. [`ClientMessage::Resync`] asks for a snapshot after a hash mismatch.
//! 5. [`ClientMessage::Rolls`] reports dice rolls (a log, not changes:
//!    no versions, no conflicts); the answer [`ServerMessage::RollsTaken`]
//!    names the ones the authority has, so the client stops resending
//!    them. The authority sends members the rolls they may see as
//!    [`ServerMessage::Rolls`], like pushes.
//! 6. The membership carries the settings presets the member's characters
//!    use ([`SharedPreset`]), so they resolve as at the GM's. `Join` names
//!    the player's built-in presets; a built-in the player has with the
//!    same content travels without its XML.
//! 7. The campaign chat: [`ClientMessage::Chat`] posts a line (text or a
//!    free dice roll), the server sends members the lines they may see as
//!    [`ServerMessage::Chat`]. The GM's roll requests are chat lines too,
//!    addressed to the players whose characters must roll; their answer is
//!    a roll ([`RollReport::request`]).
//! 8. The GM's administration ([`ClientMessage::Admin`]: invites,
//!    characters, owners, reverts, settings) and its state
//!    ([`ServerMessage::GmState`]); a character's full history
//!    ([`ClientMessage::History`]) and going back to an older version
//!    ([`AdminRequest::Restore`], also for a player's own characters).

use std::fmt;

use chummer_core::command::Envelope;
use chummer_core::dice::RollRecord;
use chummer_core::dice_expr::ExprRoll;
use chummer_net::invite::{CampaignId, InviteId, MemberSecret, Role};
use chummer_net::wire::DenyReason;
use chummer_net::EndpointId;
use serde::{Deserialize, Serialize};

/// Version of the sync messages. 2: member keys (claims by mail,
/// refusals, the GM's campaign keys in the membership). 3: commands
/// changed (`MoveItem`, `Purchase::location`). 4: dice rolls. 5: commands
/// changed (`SetChoke`, `SetQualityLevel`) and settings presets (the
/// membership's campaign id and presets, the built-ins in `Join`). 6:
/// commands changed (`SetSpecialization`). 7: authority servers (the
/// invite's member key in `Join`, no mail), chat, roll requests, the GM's
/// administration, history. 9: boards and battle scenes
/// ([`ClientMessage::Scenes`]), picture downloads ([`ClientMessage::BlobToken`]),
/// the campaign's knowledge base ([`ClientMessage::Knowledge`]). 11:
/// commands changed (`Purchase::custom`: custom items). 12: no field is
/// left out when empty (`Purchase::custom`, `Combatant::adjust`: 11 sent
/// them so, and messages after them were misread). 13: the campaign keeps
/// its rulesets ([`AdminRequest::PutRuleset`], [`AdminReply::Rules`]).
/// 14: commands changed (`RemoveInitiationGrade`, `SetIgnoreRules`). 15:
/// `AddItem` of a spirit reads its answer ("Unbound"). 17 (delta.11; 16
/// was never released): commands
/// changed (`SustainSpell`, `ReleaseSpell`, `SetSustainedNote`,
/// `SetAccessoryMount`); chat
/// whispers and emotes (`ChatBody::Whisper`, `ChatBody::Emote`); Edge
/// spent after a roll (`RollRecord::follow`); cards pinned to boards
/// (`scene::Kind::Card`); the GM's campaign document
/// ([`AdminRequest::PutCampaignDoc`], [`AdminRequest::CampaignDoc`],
/// [`ServerMessage::CampaignDoc`]); the notes vault ([`ClientMessage::Notes`],
/// [`ServerMessage::Notes`]); commlinks ([`ClientMessage::Commlink`],
/// [`ServerMessage::Commlink`]). 18: commlinks anew (`CommChange`,
/// `CommReply`, `commlink::Message`); the GM's stash and hidden things
/// (commands `ReceiveItem`, `TakeItem`, `SetHidden`, `AddHidden`;
/// `AdminRequest::MoveItem`; what players are sent of a character that
/// hides something). 19: the command `BringWeapon`; a Natural Weapon
/// power brings its weapon; the command `FinishCreationAnyway`, and
/// `FinishCreation` is refused while creation has errors; commlink
/// messages moved together (`CommChange::MoveMessages`). 20: the campaign's in-game
/// clock (`CommChange::Clock`, `CommReply::clock`).
pub const SYNC_VERSION: u8 = 20;

/// A BLAKE3 hash of a character's canonical form ([`chummer_core::command::state_hash`]).
pub type Hash = [u8; 32];

/// Identifies a character within a campaign. Chosen by the authority when
/// the character joins the campaign (any unique text; the campaign file's
/// id for it).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CharacterId(pub String);

impl CharacterId {
    pub fn new(id: impl Into<String>) -> CharacterId {
        CharacterId(id.into())
    }
}

impl fmt::Display for CharacterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for CharacterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CharacterId({})", self.0)
    }
}

/// A unique id for one submitted command, so a command delivered twice (a
/// resubmitted outbox, a mailbox replay) runs once. `origin` is random per
/// replica (or authority), `seq` counts up.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OpId {
    pub origin: [u8; 16],
    pub seq: u64,
}

impl fmt::Debug for OpId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OpId({:02x}{:02x}{:02x}{:02x}:{})", self.origin[0], self.origin[1], self.origin[2], self.origin[3], self.seq)
    }
}

/// A unique id for one dice roll, so a roll delivered twice (resent
/// before its answer came, mailed and then sent live) is logged once.
/// `origin` is random per replica (or authority), `seq` counts up.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RollId {
    pub origin: [u8; 16],
    pub seq: u64,
}

impl fmt::Display for RollId {
    /// `<origin hex>:<seq>` (the campaign file's roll ids).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.origin {
            write!(f, "{b:02x}")?;
        }
        write!(f, ":{}", self.seq)
    }
}

impl fmt::Debug for RollId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RollId({:02x}{:02x}{:02x}{:02x}:{})", self.origin[0], self.origin[1], self.origin[2], self.origin[3], self.seq)
    }
}

/// A dice roll a member made, as reported to the authority. Rolls are
/// made on the member's machine; the authority only checks that the
/// dice fit the pool, and works the hits out from the dice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollReport {
    pub id: RollId,
    /// The character it was rolled for (a player's own; any for the GM).
    pub character: Option<CharacterId>,
    pub roll: RollRecord,
    /// Only the GM sees it (and the roller).
    pub private: bool,
    /// The chat line of the GM's roll request it answers.
    pub request: Option<u64>,
    /// The GM's roll for someone not in the campaign's characters (an
    /// NPC of an encounter): their name.
    pub who: Option<String>,
    /// Not private: only these members see it (and the GM); empty:
    /// everyone it may go to.
    #[serde(default)]
    pub to: Vec<EndpointId>,
}

/// A roll in the campaign's roll log, as the authority keeps it and
/// sends it to members who may see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRoll {
    /// The order the authority took it in.
    pub seq: u64,
    pub id: RollId,
    /// Who rolled (the proven sender).
    pub author: EndpointId,
    pub author_name: String,
    pub author_role: Role,
    /// The character it was rolled for, when the receiver sees that
    /// character.
    pub character: Option<CharacterId>,
    /// Whose roll it is: the character's name as the GM calls it (or the
    /// GM's name for an NPC or combatant).
    pub who: String,
    /// Shown to players (a GM's roll made openly; a player's roll that
    /// was not private).
    pub open: bool,
    pub roll: RollRecord,
    /// The chat line of the roll request it answers.
    pub request: Option<u64>,
    /// Shown to these players only (and the GM); empty: as `open` says.
    #[serde(default)]
    pub to: Vec<EndpointId>,
}

/// A command as submitted: its id and its envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Op {
    pub id: OpId,
    pub env: Envelope,
}

/// Commands for one character, made on top of the client's confirmed
/// state `base_version` (hash `base_hash`), in order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitBatch {
    pub character: CharacterId,
    pub base_version: u64,
    pub base_hash: Hash,
    pub ops: Vec<Op>,
}

/// A command the authority ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    pub op: OpId,
    /// The character's version after it (unchanged when the command found
    /// nothing to do).
    pub version: u64,
    pub hash: Hash,
    /// False when there was nothing to change; no log entry was made.
    pub changed: bool,
    /// True when it ran on a newer state than the client's base.
    pub rebased: bool,
    pub description: String,
}

/// A command the engine refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedOp {
    pub op: OpId,
    pub reason: String,
    /// The reason is a question (see [`chummer_core::command::Rejected::confirm`]).
    pub confirm: bool,
}

/// The answer to a [`SubmitBatch`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ack {
    pub character: CharacterId,
    pub accepted: Vec<Accepted>,
    pub rejected: Vec<RejectedOp>,
    /// The authoritative state from the batch's base to now.
    pub update: Push,
}

/// One command in the authority's log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// The character's version after this command.
    pub version: u64,
    pub op: OpId,
    /// As applied; `author` is the proven sender's node id in hex.
    pub env: Envelope,
    pub author: EndpointId,
    /// What it did ("Raised Pistols to 5 (10 karma)").
    pub description: String,
}

/// How a [`Push`] brings the client up to date.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PushBody {
    /// The commands after `from_version`, in order.
    Entries(Vec<Entry>),
    /// The whole character at `version` ([`chummer_core::command::snapshot`]),
    /// for a client that is too far behind or diverged; `recent` are the
    /// last commands before it, for the activity feed only.
    Snapshot { bytes: Vec<u8>, recent: Vec<Entry> },
}

/// The authority's state of one character, from `from_version` to `version`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Push {
    pub character: CharacterId,
    pub name: String,
    pub from_version: u64,
    pub body: PushBody,
    pub version: u64,
    pub hash: Hash,
}

impl Push {
    pub fn is_snapshot(&self) -> bool {
        matches!(self.body, PushBody::Snapshot { .. })
    }

    /// The log entries this push carries (the feed part, for a snapshot).
    pub fn entries(&self) -> &[Entry] {
        match &self.body {
            PushBody::Entries(e) => e,
            PushBody::Snapshot { recent, .. } => recent,
        }
    }
}

/// "My copy of this character drifted: send me a snapshot."
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResyncRequest {
    pub character: CharacterId,
    pub have_version: u64,
}

/// What the client already has of one character.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Have {
    pub character: CharacterId,
    pub version: u64,
    pub hash: Hash,
}

/// A character as listed in the membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterInfo {
    pub id: CharacterId,
    pub name: String,
    /// The player who owns it; `None` for the GM's own (NPCs).
    pub owner: Option<EndpointId>,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberInfo {
    pub id: EndpointId,
    pub role: Role,
    pub name: String,
    /// The GM's suggestion for the member's "Learning the rules" switch
    /// (`None`: none); the member's own choice wins.
    #[serde(default)]
    pub learning: Option<bool>,
}

/// A settings preset (house rules) one of the member's characters uses, as
/// the GM has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPreset {
    /// What the characters' `<settings>` holds: the GM's file name for the
    /// GM's own presets, the GUID for built-ins.
    pub key: String,
    pub name: String,
    /// [`chummer_core::settings::CharacterSettings::content_hash`].
    pub hash: Hash,
    /// The preset's XML; `None` for a built-in the player has with the
    /// same content (named in their `Join`).
    pub xml: Option<String>,
}

/// A preset by key and content hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetHash {
    pub key: String,
    pub hash: Hash,
}

/// Who is in the campaign and which characters the receiving member sees:
/// a player their own, the GM all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub campaign: CampaignId,
    /// The campaign's name, as the GM calls it.
    pub campaign_name: String,
    pub you: EndpointId,
    pub role: Role,
    /// The name the GM gave this member's invite ("Anna"); empty for
    /// members the GM added by node id.
    pub label: String,
    pub members: Vec<MemberInfo>,
    pub characters: Vec<CharacterInfo>,
    /// The presets of the characters in `characters`, by key (and the
    /// campaign's rules preset).
    pub presets: Vec<SharedPreset>,
    /// The campaign's rules: the settings preset its characters use.
    #[serde(default)]
    pub rules: Option<CampaignRules>,
}

/// The settings preset (house rules) of a campaign: new characters are
/// made with it; `required`: every character in the campaign uses it
/// (the server sets it on characters brought in, and refuses switching
/// away from it).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CampaignRules {
    /// The preset's key (a character's `<settings>`).
    pub preset: String,
    pub required: bool,
}

/// One line of the activity feed: "<author>: <text>".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedEntry {
    /// Unix milliseconds (the command's time).
    pub at: i64,
    pub character: CharacterId,
    pub character_name: String,
    pub author: EndpointId,
    pub author_name: String,
    pub author_role: Role,
    pub text: String,
    /// The character's version after it, for applied commands.
    pub version: Option<u64>,
    /// Set for a refused command: the reason.
    pub rejected: Option<String>,
    /// A revert or a restore (Undo skips these).
    pub revert: bool,
}

impl fmt::Display for FeedEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.author_name, self.text)?;
        if let Some(r) = &self.rejected {
            write!(f, " (refused: {r})")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClientMessage {
    /// The first message for a campaign on a connection. `name` is shown
    /// to the GM and other members. `invite` is the member key of the
    /// invite link (the first join claims the invite; later joins of the
    /// same device may leave it out). `builtins` are the player's
    /// built-in settings presets.
    Join { name: String, have: Vec<Have>, invite: Option<MemberSecret>, builtins: Vec<PresetHash> },
    Submit(SubmitBatch),
    Resync(ResyncRequest),
    /// Dice rolls not answered yet (oldest first).
    Rolls(Vec<RollReport>),
    /// A chat line (answered with the lines not sent yet).
    Chat(ChatPost),
    /// The GM's administration (GMs only).
    Admin(AdminRequest),
    /// A character's history, newest first, before `before` (`None`: from
    /// the newest), at most `limit` entries.
    History { character: CharacterId, before: Option<u64>, limit: u32 },
    /// Changes to boards and battle scenes (answered with
    /// [`ServerMessage::Scenes`]).
    Scenes(Vec<crate::scenes::SceneOp>),
    /// A token for the server's picture routes (`/blob/<campaign>/<hash>`).
    BlobToken,
    /// A ping on a scene (sent on to who sees it; answered with `Admin(Done)`).
    Ping(crate::scenes::Ping),
    /// The GM's knowledge base for the campaign (GMs only; answered with
    /// [`ServerMessage::Knowledge`]).
    Knowledge { id: u64, req: crate::knowledge::KnowledgeRequest },
    /// Changes to notes vault pages (answered with [`ServerMessage::Notes`]).
    Notes(Vec<crate::notes::NoteOp>),
    /// Commlink changes (answered with [`ServerMessage::Commlink`]).
    Commlink(Vec<crate::commlink::CommOp>),
}

/// What a member posts to the chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatPost {
    /// Unique per poster (a resent post is taken once).
    pub id: RollId,
    /// Speaking as this character (one the poster sees).
    pub character: Option<CharacterId>,
    /// Only the GM sees it (and the poster).
    pub private: bool,
    pub body: ChatBody,
    /// Not private: only these members see it (and the GM and the
    /// poster); empty: everyone.
    #[serde(default)]
    pub to: Vec<EndpointId>,
}

/// A chat line's content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatBody {
    Text(String),
    /// A free dice roll (`/r 3d6 + 4`), rolled at the poster's.
    Dice(ExprRoll),
    /// The GM asks characters for a roll: their players get a card with
    /// a button to roll it.
    Request(RollAsk),
    /// Written by the server ("Anna joined").
    System(String),
    /// A message to one member (`/w`): only they, the GM and the author
    /// see it.
    Whisper { to: EndpointId, text: String },
    /// An emote (`/me waves`), shown as "Anna waves".
    Emote(String),
}

/// A roll the GM asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollAsk {
    /// The characters that should roll.
    pub characters: Vec<CharacterId>,
    /// What to roll: a key of `chummer_core::roll_targets` ("attr:AGI",
    /// "skill:Pistols", "test:defense"...), worked out at the player's
    /// with their character.
    pub key: String,
    /// What the GM sees and the card says ("Agility", "Defense").
    pub label: String,
    /// Dice added to (or taken from) the pool.
    pub modifier: i32,
    /// The GM's note ("against 4 hits").
    pub note: String,
    /// The hits needed.
    #[serde(default)]
    pub threshold: Option<u32>,
    /// The limit, in place of the sheet's.
    #[serde(default)]
    pub limit: Option<u32>,
    /// The damage to resist (a soak roll).
    #[serde(default)]
    pub damage: Option<chummer_core::campaign::damage::Attack>,
}

/// Who may see a chat line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audience {
    Everyone,
    /// The GM (and the author).
    Gm,
    /// These members, the GM and the author.
    Members(Vec<EndpointId>),
}

/// A line of the campaign chat, as the server keeps and sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatLine {
    /// The order the server took it in.
    pub seq: u64,
    /// Unix milliseconds (the server's clock).
    pub at: i64,
    pub id: RollId,
    pub author: EndpointId,
    pub author_name: String,
    pub author_role: Role,
    pub character: Option<CharacterId>,
    /// Whose line it is: the character's name, or the author's.
    pub who: String,
    pub audience: Audience,
    pub body: ChatBody,
}

/// The GM's administration of a campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminRequest {
    /// A new invite (a player slot); answered with its link's member key.
    CreateInvite { label: String, assign: Option<CharacterId>, expires: Option<u64> },
    RevokeInvite(InviteId),
    /// A new link for the invite (a new device).
    ReissueInvite { id: InviteId, expires: Option<u64> },
    RemoveInvite(InviteId),
    /// Takes a member (and their device) out.
    RemoveMember(EndpointId),
    /// Adds a character (a snapshot, `chummer_core::command::snapshot`).
    /// A player may add one owned by themselves (bringing their own
    /// character into the campaign); everything else is the GM's.
    AddCharacter { id: CharacterId, owner: Option<EndpointId>, snapshot: Vec<u8> },
    /// Takes a character out (the GM, or the player who owns it).
    RemoveCharacter(CharacterId),
    /// Gives a character to a player (`None`: back to the GM).
    SetOwner { id: CharacterId, owner: Option<EndpointId> },
    /// Takes back the change that made `version` (with its burst).
    Revert { id: CharacterId, version: u64 },
    /// Sets the character to how it was at `version` (as a new version;
    /// nothing is lost). Players may do this for their own characters.
    Restore { id: CharacterId, version: u64 },
    SetRollSettings(chummer_core::campaign::RollSettings),
    SetName(String),
    /// Rulesets (settings presets, `xml` set) for the campaign to keep,
    /// e.g. those of the characters someone brings: new keys are added,
    /// none replaced (the campaign's copy is what its characters use;
    /// [`AdminRequest::PutRuleset`] changes it). A player's with the key
    /// of one the campaign has with other rules is refused.
    SetPresets(Vec<SharedPreset>),
    /// Asks for [`ServerMessage::GmState`] now.
    State,
    /// The campaign's rules (`None`: none). The preset is one of the
    /// campaign's rulesets or a built-in. Answered with
    /// [`AdminReply::Rules`].
    SetRules(Option<CampaignRules>),
    /// The GM writes one of the campaign's rulesets. `base`: the hash of
    /// the ruleset this edit started from (`None`: a new one). A write
    /// whose base is no longer the campaign's is refused, so an edit made
    /// on an old copy never overwrites a newer one. Every member gets the
    /// new rules at once.
    PutRuleset { key: String, xml: String, base: Option<Hash> },
    /// The GM's campaign document (roster, encounters, notes, the GM's
    /// roll log: the campaign without its characters, which are the
    /// server's), opaque to the server. `base`: the version this one was
    /// made from (0: the campaign has none yet). A write whose base is no
    /// longer the campaign's is answered with [`AdminReply::CampaignDocStale`]
    /// and the current one, for the GM's app to make its change again on
    /// it. Taken: [`AdminReply::CampaignDoc`] with the new version.
    PutCampaignDoc { base: u64, doc: Vec<u8> },
    /// Asks for the campaign document ([`AdminReply::CampaignDoc`]).
    CampaignDoc,
    /// The GM suggests the member's "Learning the rules" switch (`None`:
    /// no suggestion). It reaches them with the membership.
    SetLearning { member: EndpointId, on: Option<bool> },
    /// A new key for an AI assistant to reach the campaign's notes vault
    /// (an authority server's `/mcp`), answered with
    /// [`AdminReply::AiKey`]. Refused by the server inside the app.
    CreateAiKey { label: String },
    /// Takes an AI key back at once (its id).
    RevokeAiKey(String),
    /// Moves the item `guid`, with all that comes with it, from one
    /// character to another for nothing: the GM's stash is one of them
    /// ([`STASH`]). `hidden`: the player it goes to is not to know (the
    /// words their breakdowns show for it). Both characters change
    /// together or not at all; asked again (the answer was lost), it is
    /// done once.
    MoveItem { from: CharacterId, to: CharacterId, guid: String, hidden: Option<String> },
}

/// The id of the GM's stash: a character of the GM's that only holds the
/// items prepared for others.
pub const STASH: &str = "stash";

/// The most a campaign document may hold.
pub const CAMPAIGN_DOC_MAX: usize = 16 << 20;

/// The answer to an [`AdminRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminReply {
    Done,
    /// A new or re-issued invite's member key.
    Invite { id: InviteId, member: MemberSecret },
    /// What a revert or restore did. `stayed`: items that changed hands
    /// since and stay where they are now, so the character is not quite
    /// as it was.
    Reverted { version: u64, dropped: Vec<String>, stayed: Vec<String> },
    /// Rules set; the characters required rules could not switch (with
    /// why).
    Rules { unswitched: Vec<String> },
    /// The campaign document's version and (when asked for) the document
    /// (`None`: the one just sent, taken). Version 0: none yet.
    CampaignDoc { version: u64, doc: Option<Vec<u8>> },
    /// A [`AdminRequest::PutCampaignDoc`] made from an older version: not
    /// taken. The current one, to make the change again on.
    CampaignDocStale { version: u64, doc: Vec<u8> },
    /// A new AI key: its id, and the key itself (shown once; the server
    /// keeps only its hash).
    AiKey { id: String, secret: AiSecret },
}

/// An AI key as its holder pastes it. Not shown in logs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSecret(pub String);

impl std::fmt::Debug for AiSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AiSecret(..)")
    }
}

/// An AI key as the GM's app lists it (never the key itself).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKeyInfo {
    pub id: String,
    pub label: String,
    /// Unix seconds.
    pub created: u64,
    pub last_used: Option<u64>,
}

/// An invite as the GM's app lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteInfo {
    pub id: InviteId,
    pub label: String,
    pub member: MemberSecret,
    pub created: u64,
    pub expires: Option<u64>,
    pub assign: Option<CharacterId>,
    /// The device that claimed it, and when (Unix seconds).
    pub claimed: Option<(EndpointId, u64)>,
    pub revoked: Option<u64>,
}

/// A member as the GM's app lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberState {
    pub id: EndpointId,
    pub role: Role,
    pub name: String,
    pub invite: Option<InviteId>,
    /// Unix seconds.
    pub last_seen: Option<u64>,
    pub online: bool,
}

/// What only the GM sees of a campaign: invites, members and who is
/// connected, the activity feed, the roll settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GmState {
    pub invites: Vec<InviteInfo>,
    pub members: Vec<MemberState>,
    pub feed: Vec<FeedEntry>,
    pub roll_settings: chummer_core::campaign::RollSettings,
    /// Versions that can still be reverted, per character (the oldest).
    pub revertible_from: Vec<(CharacterId, u64)>,
    /// The campaign's AI keys (an authority server's).
    pub ai_keys: Vec<AiKeyInfo>,
}

/// One page of a character's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub character: CharacterId,
    /// Newest first.
    pub entries: Vec<HistoryEntry>,
    /// More before the last one.
    pub more: bool,
}

/// One change in a character's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub version: u64,
    /// Unix milliseconds.
    pub at: i64,
    pub author: EndpointId,
    pub author_name: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServerMessage {
    Joined { membership: Membership, pushes: Vec<Push> },
    Ack(Ack),
    Push(Push),
    /// The membership or character list changed (a character was given to
    /// or taken from this member).
    Membership(Membership),
    /// The request could not be handled at all (not a member, not your
    /// character, unknown character).
    Error(String),
    /// A mailed join was refused (the invite was claimed, revoked, ...).
    Denied(DenyReason),
    /// The answer to [`ClientMessage::Rolls`]: the rolls the authority
    /// has (logged now or before; a roll it could not take is named too,
    /// so it is not sent forever).
    RollsTaken(Vec<RollId>),
    /// Rolls of others this member may see, oldest first.
    Rolls(Vec<TableRoll>),
    /// Chat lines this member may see, oldest first.
    Chat(Vec<ChatLine>),
    /// The answer to an [`AdminRequest`].
    Admin(AdminReply),
    /// The GM's view of the campaign (to GMs, when it changed).
    GmState(GmState),
    History(HistoryPage),
    /// What changed in the boards this member sees, and which of their
    /// ops were taken.
    Scenes(crate::scenes::ScenesReply),
    /// A token for `Authorization: Bearer` on the picture routes, valid
    /// until `expires` (Unix seconds).
    BlobToken { token: String, expires: u64 },
    /// Someone pinged a scene this member sees.
    Ping(crate::scenes::Ping),
    /// The campaign's knowledge base: its pack and the GM's changes since.
    Knowledge(crate::knowledge::KnowledgeState),
    /// The GM's campaign document (to GM devices only, when it changed;
    /// see [`AdminRequest::PutCampaignDoc`]).
    CampaignDoc { version: u64, doc: Vec<u8> },
    /// Notes vault pages this member sees (their view), and the answer to
    /// their [`ClientMessage::Notes`].
    Notes(crate::notes::NotesReply),
    /// The commlink threads, messages and people this member sees, and
    /// the answer to their [`ClientMessage::Commlink`].
    Commlink(crate::commlink::CommReply),
}

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("empty message")]
    Empty,
    #[error("unsupported sync message version {0} (this program speaks {SYNC_VERSION})")]
    Version(u8),
    #[error("could not decode the message: {0}")]
    Postcard(#[from] postcard::Error),
}

/// One version byte, then postcard.
pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    let mut out = vec![SYNC_VERSION];
    out.extend(postcard::to_stdvec(msg).expect("sync messages serialise"));
    out
}

pub fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, DecodeError> {
    match bytes.split_first() {
        None => Err(DecodeError::Empty),
        Some((&SYNC_VERSION, rest)) => Ok(postcard::from_bytes(rest)?),
        Some((&v, _)) => Err(DecodeError::Version(v)),
    }
}

/// The first byte of a [`VersionNotice`]. Never a [`SYNC_VERSION`].
pub const NOTICE_BYTE: u8 = 0;

/// "My app speaks this version": the one message every app reads,
/// whatever its own [`SYNC_VERSION`]. One byte ([`NOTICE_BYTE`]), then
/// JSON (unknown fields are ignored, missing ones empty, so later apps can
/// add to it). The server answers it to a request it cannot read.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionNotice {
    /// The sender's app version ("0.7.0").
    pub app_version: String,
    /// The sender's [`SYNC_VERSION`].
    pub sync_version: u32,
    /// The sender's campaign protocol version.
    pub protocol_version: u32,
}

impl VersionNotice {
    /// This app's notice.
    pub fn mine() -> VersionNotice {
        VersionNotice { app_version: chummer_net::wire::APP_VERSION.to_owned(), sync_version: SYNC_VERSION as u32, protocol_version: chummer_net::wire::PROTOCOL_VERSION }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![NOTICE_BYTE];
        out.extend(serde_json::to_vec(self).expect("a version notice serialises"));
        out
    }

    /// The notice in `bytes`, if they are one.
    pub fn decode(bytes: &[u8]) -> Option<VersionNotice> {
        match bytes.split_first() {
            Some((&NOTICE_BYTE, rest)) => serde_json::from_slice(rest).ok(),
            _ => None,
        }
    }

    /// What a player is told, this notice coming from the GM's app.
    pub fn refusal(&self) -> DenyReason {
        version_gap(self.sync_version, &self.app_version)
    }
}

/// The refusal a player keeps when the server's messages are in sync
/// format `gm_sync` (app version `gm_app`, empty when unknown): the
/// version texts of the handshake, from the sync format (it equals the
/// protocol version).
pub fn version_gap(gm_sync: u32, gm_app: &str) -> DenyReason {
    DenyReason::VersionGap { client: SYNC_VERSION as u32, server: gm_sync, client_app: chummer_net::wire::APP_VERSION.to_owned(), server_app: gm_app.to_owned() }
}
