//! Campaign ids, member keys, server addresses and invite links.
//!
//! An invite link is the campaign's authority server, then
//! `/join/<campaign>/<member>`:
//! `https://chummer.example.org/join/<campaign>/<member>`.
//!
//! - The server part is where the server is reached: `https://` (or
//!   `wss://`) behind a TLS proxy, `http://` (or `ws://`) on a LAN or for
//!   tests. The app connects to `<server>/ws`.
//! - `campaign`: 128 random bits, 32 lower-case hex characters.
//! - `member`: the invite's member key (64 hex characters). Each invite
//!   has its own; holding it is the permission to join. The first device
//!   that joins with it claims the invite; after that it only admits that
//!   device, which proves itself by its own device key.
//!
//! Links without a member key (`/join/<campaign>`) are for members the GM
//! added by device id, and for the GM's own devices (the server's admins).

use std::fmt;
use std::str::FromStr;

use crate::keys::{PublicKey, SecretKey};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 128 bits from the OS random source (for ids that must not collide
/// between machines, such as the sync layer's operation ids).
pub fn random_id() -> [u8; 16] {
    random16()
}

fn random16() -> [u8; 16] {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the OS random source works");
    b
}

macro_rules! id16 {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub [u8; 16]);

        impl $name {
            /// A new random value (128 bits from the OS random source).
            pub fn random() -> Self {
                Self(random16())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&crate::hex::encode(&self.0))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self)
            }
        }

        impl FromStr for $name {
            type Err = InviteError;
            fn from_str(s: &str) -> Result<Self, InviteError> {
                crate::hex::decode::<16>(s)
                    .map(Self)
                    .ok_or(InviteError::BadId(stringify!($name)))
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
    /// Identifies a campaign on its host.
    CampaignId
);
id16!(
    /// Identifies one invite (a member slot) in a campaign. It stays the
    /// same when the GM issues the member a new link.
    InviteId
);

/// What a member of a campaign may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// Sees and edits every character in the campaign.
    Gm,
    /// Sees and edits only their own characters.
    Player,
}

/// The secret half of an invite's member key, as carried in the link.
/// Its `Debug` form does not show the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct MemberSecret(pub [u8; 32]);

impl MemberSecret {
    /// A new random member key.
    pub fn random() -> MemberSecret {
        MemberSecret(crate::keys::random32())
    }

    pub fn key(&self) -> SecretKey {
        SecretKey::from_bytes(&self.0)
    }

    pub fn public(&self) -> PublicKey {
        self.key().public()
    }
}

impl fmt::Debug for MemberSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MemberSecret(public {})", self.public().fmt_short())
    }
}

impl fmt::Display for MemberSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::hex::encode(&self.0))
    }
}

impl FromStr for MemberSecret {
    type Err = InviteError;
    fn from_str(s: &str) -> Result<Self, InviteError> {
        crate::hex::decode::<32>(s.trim()).map(MemberSecret).ok_or(InviteError::BadId("member key"))
    }
}

impl Serialize for MemberSecret {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MemberSecret {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s: std::borrow::Cow<'de, str> = Deserialize::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InviteError {
    #[error("not a chummer-rs invite link (it looks like https://<server>/join/<campaign>/<key>)")]
    NotALink,
    #[error("not a server address (it looks like https://chummer.example.org)")]
    BadServer,
    #[error("the invite link has no campaign id")]
    MissingCampaign,
    #[error("not a valid {0}")]
    BadId(&'static str),
    #[error("this is an invite link of an older chummer-rs (campaigns now run on authority servers); ask your GM for a new one")]
    OldLink,
}

/// Where an authority server is reached: its base URL, without a
/// trailing slash (`https://chummer.example.org`, `http://10.0.0.5:7470`,
/// `https://example.org/chummer`).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerUrl(String);

impl ServerUrl {
    /// The base URL as people type and see it (`https://...`).
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the connection is encrypted (TLS).
    pub fn is_tls(&self) -> bool {
        self.0.starts_with("https://")
    }

    /// The WebSocket address the app connects to.
    pub fn ws_url(&self) -> String {
        let rest = self.0.split_once("://").map_or(self.0.as_str(), |(_, r)| r);
        format!("{}://{rest}/ws", if self.is_tls() { "wss" } else { "ws" })
    }

    /// `host[:port]`, for labels.
    pub fn host(&self) -> &str {
        let rest = self.0.split_once("://").map_or(self.0.as_str(), |(_, r)| r);
        rest.split('/').next().unwrap_or(rest)
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ServerUrl({})", self.0)
    }
}

impl FromStr for ServerUrl {
    type Err = InviteError;

    /// Takes `https://`, `http://`, `wss://` and `ws://` URLs, and a bare
    /// `host[:port]` (as `https://`). A trailing `/ws` or `/` is dropped.
    fn from_str(s: &str) -> Result<ServerUrl, InviteError> {
        let s = s.trim();
        let with_scheme = if s.contains("://") { s.to_owned() } else { format!("https://{s}") };
        let url = url::Url::parse(&with_scheme).map_err(|_| InviteError::BadServer)?;
        let scheme = match url.scheme() {
            "https" | "wss" => "https",
            "http" | "ws" => "http",
            _ => return Err(InviteError::BadServer),
        };
        let host = url.host_str().filter(|h| !h.is_empty()).ok_or(InviteError::BadServer)?;
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
        let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        let path = url.path().trim_end_matches('/');
        let path = path.strip_suffix("/ws").unwrap_or(path);
        Ok(ServerUrl(format!("{scheme}://{host}{port}{path}")))
    }
}

impl Serialize for ServerUrl {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ServerUrl {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s: std::borrow::Cow<'de, str> = Deserialize::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A parsed invite link: `<server>/join/<campaign>[/<member>]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteLink {
    pub server: ServerUrl,
    pub campaign: CampaignId,
    /// The invite's member key. Absent for members the GM added by device
    /// id and for the GM's own devices.
    pub member: Option<MemberSecret>,
}

impl fmt::Display for InviteLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/join/{}", self.server, self.campaign)?;
        if let Some(m) = &self.member {
            write!(f, "/{m}")?;
        }
        Ok(())
    }
}

impl FromStr for InviteLink {
    type Err = InviteError;

    fn from_str(s: &str) -> Result<Self, InviteError> {
        let s = s.trim();
        if s.starts_with("chummer-rs://") {
            return Err(InviteError::OldLink);
        }
        let (server, rest) = s.rsplit_once("/join/").ok_or(InviteError::NotALink)?;
        let server: ServerUrl = server.parse()?;
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let mut parts = rest.split('/').filter(|p| !p.is_empty());
        let campaign = parts.next().ok_or(InviteError::MissingCampaign)?.parse::<CampaignId>()?;
        let member = parts.next().map(str::parse::<MemberSecret>).transpose()?;
        Ok(InviteLink { server, campaign, member })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses() {
        let p = |s: &str| s.parse::<ServerUrl>().map(|u| u.to_string());
        assert_eq!(p("https://chummer.example.org/").unwrap(), "https://chummer.example.org");
        assert_eq!(p("wss://chummer.example.org/ws").unwrap(), "https://chummer.example.org");
        assert_eq!(p("chummer.example.org").unwrap(), "https://chummer.example.org");
        assert_eq!(p("http://10.0.0.5:7470").unwrap(), "http://10.0.0.5:7470");
        assert_eq!(p("ws://127.0.0.1:7470/ws").unwrap(), "http://127.0.0.1:7470");
        assert_eq!(p("https://example.org/chummer/").unwrap(), "https://example.org/chummer");
        assert_eq!(p("ftp://x"), Err(InviteError::BadServer));
        let u: ServerUrl = "https://example.org/chummer".parse().unwrap();
        assert_eq!(u.ws_url(), "wss://example.org/chummer/ws");
        assert_eq!(u.host(), "example.org");
        let u: ServerUrl = "http://127.0.0.1:7470".parse().unwrap();
        assert_eq!(u.ws_url(), "ws://127.0.0.1:7470/ws");
        assert!(!u.is_tls());
    }

    #[test]
    fn format_and_parse() {
        let link = InviteLink { server: "https://chummer.example.org".parse().unwrap(), campaign: CampaignId([0x11; 16]), member: Some(MemberSecret([0xab; 32])) };
        let s = link.to_string();
        assert_eq!(s, format!("https://chummer.example.org/join/{}/{}", "11".repeat(16), "ab".repeat(32)));
        assert_eq!(s.parse::<InviteLink>().unwrap(), link);
        assert!(!format!("{link:?}").contains(&"ab".repeat(32)), "Debug hides the member secret");
        let gm = InviteLink { member: None, ..link.clone() };
        assert_eq!(gm.to_string().parse::<InviteLink>().unwrap(), gm);
        // Pasted with spaces, a trailing slash or a query.
        assert_eq!(format!("  {s}/?x=1 ").parse::<InviteLink>().unwrap(), link);
    }

    #[test]
    fn rejects_bad_links() {
        let c = "11".repeat(16);
        assert_eq!("https://x/open".parse::<InviteLink>(), Err(InviteError::NotALink));
        assert_eq!("https://x/join/".parse::<InviteLink>(), Err(InviteError::MissingCampaign));
        assert_eq!("https://x/join/12".parse::<InviteLink>(), Err(InviteError::BadId("CampaignId")));
        assert_eq!(format!("https://x/join/{c}/zz").parse::<InviteLink>(), Err(InviteError::BadId("member key")));
        assert_eq!(format!("chummer-rs://join/abc?campaign={c}").parse::<InviteLink>(), Err(InviteError::OldLink));
    }

    #[test]
    fn ids_and_member_keys_are_random() {
        assert_ne!(InviteId::random(), InviteId::random());
        assert_ne!(MemberSecret::random(), MemberSecret::random());
        assert_ne!(MemberSecret::random().public(), SecretKey::generate().public());
    }
}
