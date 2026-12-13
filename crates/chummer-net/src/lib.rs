//! Networking for chummer-rs online campaigns.
//!
//! A campaign runs on an authority server (`chummer-authority serve`),
//! which its GM sets up once and runs in a container or on any machine.
//! Apps connect to it over one WebSocket (TLS through the operator's
//! proxy). There is no relay and no peer-to-peer connection. See
//! `docs/online-design.md`.
//!
//! This crate knows nothing about characters: campaign payloads are
//! opaque bytes that the sync layer defines.
//!
//! - [`keys`]: ed25519 device keys and signatures. A device's public key
//!   ([`EndpointId`]) is its identity; there are no accounts or passwords.
//! - [`identity`]: the persistent device key (`node.key` in the config dir).
//! - [`invite`]: campaign ids, member keys, server addresses and invite
//!   links (`https://<server>/join/<campaign>/<member>`).
//! - [`wire`]: the protocol (handshake, requests, pushes, refusals).
//! - [`client`]: the app's [`client::Connection`] to a server.
//! - [`config`]: the user's online settings (name, servers, certificates).

pub mod client;
pub mod config;
pub mod identity;
pub mod invite;
pub mod keys;
pub mod wire;

mod error;
pub mod hex;

pub use error::NetError;
pub use keys::{EndpointId, PublicKey, SecretKey, Signature};
