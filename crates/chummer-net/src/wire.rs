//! The protocol between the app and an authority server, over one
//! WebSocket (`<server>/ws`).
//!
//! 1. The server sends a [`Challenge`] (a JSON text message: every app,
//!    of any version, can read it): its protocol and app version and a
//!    random nonce.
//! 2. The app answers [`Hello`] (JSON): its versions, its device key and
//!    the key's signature over the nonce ([`hello_message`]). There are no
//!    accounts or passwords: a device is its key.
//! 3. The server answers [`Welcome`] (JSON): accepted (and whether this
//!    device is one of the server's admins), or a [`DenyReason`]; another
//!    protocol version is refused here, with both apps' versions.
//! 4. Then binary messages, postcard: the app sends [`Request`]s, each
//!    answered by a [`Frame::Reply`] with its id; the server also sends
//!    [`Frame::Push`] at any time (a campaign's changes for this device).
//!
//! Campaign messages are opaque here (`chummer_sync::msg` defines them);
//! [`ServerRequest`]s are the server's own administration.

use serde::{Deserialize, Serialize};

use crate::invite::CampaignId;
use crate::keys::{PublicKey, Signature};

/// The protocol version. It always equals `chummer_sync::msg::SYNC_VERSION`
/// (checked there at compile time): a change to the sync messages is a
/// change to the protocol, refused at the handshake with a message that
/// says whose app is older. 7: authority servers (WebSockets). 9: boards.
/// 11: custom items (`Purchase::custom`). 12: no field left out when
/// empty (11 misread messages after `Purchase::custom`, `Combatant::adjust`).
/// 13: each campaign keeps its rulesets (`PutRuleset`). 14: commands
/// `RemoveInitiationGrade`, `SetIgnoreRules`. 15: a spirit's `AddItem`
/// reads its answer (unbound). 17 (delta.11; 16 was never released):
/// commands `SustainSpell`,
/// `ReleaseSpell`, `SetSustainedNote`; chat whispers and emotes; Edge
/// after a roll (`RollRecord::follow`); pinned cards (`Kind::Card`); the
/// GM's campaign document (`PutCampaignDoc`, `CampaignDoc`); whole
/// campaigns moved between servers (`ExportCampaign`, `ImportCampaign`);
/// the notes vault; commlinks. 18: commlinks anew (the GM's edits, places,
/// unshared threads; no signal); the GM's stash and hidden things
/// (commands `ReceiveItem`, `TakeItem`, `SetHidden`, `AddHidden`;
/// `AdminRequest::MoveItem`; what players are sent of a character that
/// hides something); a character's pictures (`AddPicture`,
/// `RemovePicture`, `SetMatrixIcon`). 19: the command
/// `BringWeapon`; a Natural Weapon power brings its weapon; the command
/// `FinishCreationAnyway`; commlink messages moved together
/// (`MoveMessages`). 20: the campaign's in-game
/// clock (`CommChange::Clock`, `CommReply::clock`).
pub const PROTOCOL_VERSION: u32 = 20;

/// This app's version (`CARGO_PKG_VERSION`: the crates share the
/// workspace's version).
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Largest message either side reads (snapshots may be big).
pub const MAX_MESSAGE: usize = 64 << 20;

const HELLO_DOMAIN: &[u8] = b"chummer-rs/server-hello/1\0";

/// The server's first message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Challenge {
    pub protocol: u32,
    pub app_version: String,
    /// 32 random bytes, hex.
    pub nonce: String,
    /// The server's name (its operator's choice), for the app's labels.
    #[serde(default)]
    pub server: String,
}

/// The app's answer to a [`Challenge`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub app_version: String,
    pub device: PublicKey,
    /// `device`'s signature over [`hello_message`], hex.
    pub signature: String,
}

/// What a device signs to connect: the nonce and its own key, under a
/// domain of its own (the signature is good for nothing else).
pub fn hello_message(nonce: &str, device: &PublicKey) -> Vec<u8> {
    let mut m = Vec::with_capacity(HELLO_DOMAIN.len() + nonce.len() + 32);
    m.extend_from_slice(HELLO_DOMAIN);
    m.extend_from_slice(nonce.as_bytes());
    m.extend_from_slice(device.as_bytes());
    m
}

/// Encodes a signature for [`Hello::signature`].
pub fn signature_hex(sig: &Signature) -> String {
    crate::hex::encode(&sig.to_bytes())
}

/// Reads [`Hello::signature`].
pub fn parse_signature(s: &str) -> Option<Signature> {
    crate::hex::decode::<64>(s).map(|b| Signature::from_bytes(&b))
}

/// The server's answer to a [`Hello`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Welcome {
    Accepted {
        /// This device is one of the server's admins (a GM who set the
        /// server up): it may make campaigns and is GM in all of them.
        admin: bool,
    },
    Denied(DenyReason),
}

/// One request from the app.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub body: RequestBody,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum RequestBody {
    /// A campaign message (`chummer_sync::msg::ClientMessage`, encoded).
    Campaign { campaign: CampaignId, payload: Vec<u8> },
    Server(ServerRequest),
    Ping,
}

/// The server's administration (admins only, except [`ServerRequest::Claim`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerRequest {
    /// Become an admin with the server's setup key (printed by the server
    /// on its first start, or set by its operator).
    Claim { setup_key: String, name: String },
    /// The campaigns on the server.
    Campaigns,
    /// A new, empty campaign. The admin who makes it is its GM, as is
    /// every admin.
    CreateCampaign { id: CampaignId, name: String },
    /// Deletes a campaign and everything the server keeps of it.
    DeleteCampaign { id: CampaignId },
    /// The server's admins.
    Admins,
    /// Takes an admin out (not the last one).
    RemoveAdmin { device: PublicKey },
    /// Part `part` of everything the server keeps of a campaign (its
    /// files: characters with their history, boards, pictures, chat,
    /// rolls, rulesets, knowledge base, the GM's document), answered with
    /// [`ServerReply::CampaignFiles`]; ask for the next part while `more`.
    /// Part 0 saves the campaign first.
    ExportCampaign { id: CampaignId, part: u32 },
    /// A campaign from another server (or a backup), in parts: part 0
    /// starts it, `done` checks everything and puts it in place (refused
    /// when the server has the campaign already, unless `replace`: then
    /// the campaign there goes to its deleted folder, only once the new
    /// one is checked). Paths are relative, `/`-separated.
    ImportCampaign { id: CampaignId, part: u32, files: Vec<(String, Vec<u8>)>, done: bool, replace: bool },
}

/// One campaign as [`ServerRequest::Campaigns`] lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignSummary {
    pub id: CampaignId,
    pub name: String,
    pub characters: u32,
    pub players: u32,
    /// Unix milliseconds of the last change (0: none).
    pub last_change: i64,
}

/// One admin as [`ServerRequest::Admins`] lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminInfo {
    pub device: PublicKey,
    pub name: String,
    /// Unix seconds.
    pub since: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerReply {
    Done,
    Campaigns(Vec<CampaignSummary>),
    Admins(Vec<AdminInfo>),
    /// A part of [`ServerRequest::ExportCampaign`]: (path, bytes).
    CampaignFiles { files: Vec<(String, Vec<u8>)>, more: bool },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ReplyBody {
    /// A campaign's answer (`chummer_sync::msg::ServerMessage`, encoded).
    Campaign(Vec<u8>),
    Server(ServerReply),
    Pong,
}

/// A binary message from the server.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Frame {
    /// The answer to the request with this id; `Err` when it could not be
    /// handled at all (with the reason).
    Reply { id: u64, body: Result<ReplyBody, String> },
    /// Something for this device from a campaign it joined
    /// (`chummer_sync::msg::ServerMessage`, encoded).
    Push { campaign: CampaignId, payload: Vec<u8> },
}

/// Why the server refused a device or a campaign join.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum DenyReason {
    #[error("this campaign is not on the server (the GM may have deleted it)")]
    NoSuchCampaign,
    #[error("you are not invited to this campaign; ask the GM for an invite link")]
    NotInvited,
    #[error("this invite link was already used on another device; ask the GM to issue you a new link")]
    Claimed,
    #[error("the GM revoked this invite")]
    Revoked,
    #[error("this invite link has expired; ask the GM for a new one")]
    Expired,
    #[error("the GM replaced this invite link with a newer one; use the new link")]
    Superseded,
    #[error("the device key could not be proven")]
    BadProof,
    #[error("{0}")]
    Other(String),
    /// Another protocol version, with both apps' versions (empty when
    /// unknown). New variants go after this one.
    #[error("{}", version_text(*client, *server, client_app, server_app))]
    VersionGap { client: u32, server: u32, client_app: String, server_app: String },
    #[error("only the server's admins (the GM who set it up) may do that")]
    NotAdmin,
    #[error("the setup key is wrong")]
    BadSetupKey,
}

/// The version part of a message: the other app's version, or (unknown,
/// or the same number) the protocol numbers.
fn version_detail(mine: u32, theirs: u32, my_app: &str, their_app: &str) -> String {
    if !their_app.is_empty() && their_app != my_app {
        if my_app.is_empty() {
            format!("version {their_app}")
        } else {
            format!("version {their_app}; yours is {my_app}")
        }
    } else {
        format!("protocol {theirs}; yours is {mine}")
    }
}

/// What the app is told when the server speaks protocol `server` and the
/// app `client`: who has to update.
pub fn version_text(client: u32, server: u32, client_app: &str, server_app: &str) -> String {
    let detail = version_detail(client, server, client_app, server_app);
    match client.cmp(&server) {
        std::cmp::Ordering::Greater => format!("The campaign's server runs an older chummer-rs ({detail}). Ask your GM to update the server."),
        std::cmp::Ordering::Less => format!("Your chummer-rs is older than the campaign's server ({detail}). Update chummer-rs."),
        std::cmp::Ordering::Equal => format!("Your chummer-rs and the campaign's server do not match ({detail}). Use the same version."),
    }
}

impl DenyReason {
    /// The refusal holds until the GM does something (a new link) or an
    /// app is updated: trying again does not help.
    pub fn is_final(&self) -> bool {
        !matches!(self, DenyReason::Other(_))
    }

    /// The apps speak different versions.
    pub fn is_version(&self) -> bool {
        matches!(self, DenyReason::VersionGap { .. })
    }

    /// The refusal for an app of protocol `client` (app `client_app`).
    pub fn version(client: u32, client_app: &str) -> DenyReason {
        DenyReason::VersionGap { client, server: PROTOCOL_VERSION, client_app: client_app.to_owned(), server_app: APP_VERSION.to_owned() }
    }
}

/// Encodes a binary message (postcard).
pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_stdvec(msg).expect("protocol messages serialise")
}

pub fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, String> {
    postcard::from_bytes(bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::SecretKey;

    #[test]
    fn hello_signatures() {
        let k = SecretKey::from_bytes(&[5; 32]);
        let nonce = "ab".repeat(32);
        let sig = k.sign(&hello_message(&nonce, &k.public()));
        let hex = signature_hex(&sig);
        let back = parse_signature(&hex).unwrap();
        assert!(k.public().verify(&hello_message(&nonce, &k.public()), &back).is_ok());
        assert!(k.public().verify(&hello_message(&"cd".repeat(32), &k.public()), &back).is_err());
        let other = SecretKey::from_bytes(&[6; 32]).public();
        assert!(other.verify(&hello_message(&nonce, &other), &back).is_err());
    }

    #[test]
    fn version_refusals_name_the_older_app() {
        let d = DenyReason::VersionGap { client: 8, server: 7, client_app: "0.9.0".into(), server_app: "0.8.0".into() };
        assert_eq!(d.to_string(), "The campaign's server runs an older chummer-rs (version 0.8.0; yours is 0.9.0). Ask your GM to update the server.");
        let d = DenyReason::VersionGap { client: 6, server: 7, client_app: "".into(), server_app: "".into() };
        assert!(d.to_string().starts_with("Your chummer-rs is older"));
        assert!(d.is_final() && d.is_version());
        let json = serde_json::to_string(&Welcome::Denied(DenyReason::Revoked)).unwrap();
        assert_eq!(serde_json::from_str::<Welcome>(&json).unwrap(), Welcome::Denied(DenyReason::Revoked));
    }
}
