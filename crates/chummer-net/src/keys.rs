//! Ed25519 keys: each installation's device key, invite member keys and
//! signatures.
//!
//! The API is the one iroh's key types had (the app used them before the
//! authority servers), so the sync layer did not change: a [`PublicKey`]
//! (also called [`EndpointId`]: a device's id) prints as 64 lower-case hex
//! characters, serialises as 32 bytes in binary formats and as that hex in
//! JSON.

use std::fmt;
use std::str::FromStr;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A device's id: the public half of its key.
pub type EndpointId = PublicKey;

/// 32 bytes from the OS random source.
pub fn random32() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the OS random source works");
    b
}

/// An ed25519 public key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicKey([u8; 32]);

/// The key could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a valid key")]
pub struct KeyParsingError;

/// A signature did not verify.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid signature")]
pub struct SignatureError;

impl PublicKey {
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<PublicKey, KeyParsingError> {
        VerifyingKey::from_bytes(bytes).map_err(|_| KeyParsingError)?;
        Ok(PublicKey(*bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    fn verifying(&self) -> VerifyingKey {
        VerifyingKey::from_bytes(&self.0).expect("checked when made")
    }

    pub fn verify(&self, message: &[u8], signature: &Signature) -> Result<(), SignatureError> {
        self.verifying().verify_strict(message, &signature.0).map_err(|_| SignatureError)
    }

    /// The first 5 bytes in hex, for logs and short labels.
    pub fn fmt_short(&self) -> impl fmt::Display + Copy + 'static {
        Short([self.0[0], self.0[1], self.0[2], self.0[3], self.0[4]])
    }
}

#[derive(Clone, Copy)]
struct Short([u8; 5]);

impl fmt::Display for Short {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::hex::encode(&self.0))
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::hex::encode(&self.0))
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({})", self.fmt_short())
    }
}

impl FromStr for PublicKey {
    type Err = KeyParsingError;
    fn from_str(s: &str) -> Result<PublicKey, KeyParsingError> {
        let b = crate::hex::decode::<32>(s.trim()).ok_or(KeyParsingError)?;
        PublicKey::from_bytes(&b)
    }
}

impl TryFrom<&[u8]> for PublicKey {
    type Error = KeyParsingError;
    fn try_from(b: &[u8]) -> Result<PublicKey, KeyParsingError> {
        PublicKey::from_bytes(b.try_into().map_err(|_| KeyParsingError)?)
    }
}

impl Serialize for PublicKey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            s.collect_str(self)
        } else {
            self.0.serialize(s)
        }
    }
}

impl<'de> Deserialize<'de> for PublicKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<PublicKey, D::Error> {
        if d.is_human_readable() {
            let s: std::borrow::Cow<'de, str> = Deserialize::deserialize(d)?;
            s.parse().map_err(serde::de::Error::custom)
        } else {
            let b: [u8; 32] = Deserialize::deserialize(d)?;
            PublicKey::from_bytes(&b).map_err(serde::de::Error::custom)
        }
    }
}

/// An ed25519 secret key. Its `Debug` form does not show the secret.
#[derive(Clone)]
pub struct SecretKey(SigningKey);

impl SecretKey {
    /// A new random key.
    pub fn generate() -> SecretKey {
        SecretKey::from_bytes(&random32())
    }

    pub fn from_bytes(bytes: &[u8; 32]) -> SecretKey {
        SecretKey(SigningKey::from_bytes(bytes))
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key().to_bytes())
    }

    pub fn sign(&self, msg: &[u8]) -> Signature {
        Signature(self.0.sign(msg))
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretKey(public {})", self.public().fmt_short())
    }
}

impl PartialEq for SecretKey {
    fn eq(&self, other: &SecretKey) -> bool {
        self.to_bytes() == other.to_bytes()
    }
}

impl Eq for SecretKey {}

/// An ed25519 signature.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature(ed25519_dalek::Signature);

impl Signature {
    pub fn to_bytes(&self) -> [u8; 64] {
        self.0.to_bytes()
    }

    pub fn from_bytes(b: &[u8; 64]) -> Signature {
        Signature(ed25519_dalek::Signature::from_bytes(b))
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature({}…)", crate::hex::encode(&self.to_bytes()[..6]))
    }
}

impl Serialize for Signature {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        let mut t = s.serialize_tuple(64)?;
        for b in self.to_bytes() {
            t.serialize_element(&b)?;
        }
        t.end()
    }
}

impl<'de> Deserialize<'de> for Signature {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Signature, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Signature;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("64 bytes")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Signature, A::Error> {
                let mut b = [0u8; 64];
                for (i, x) in b.iter_mut().enumerate() {
                    *x = seq.next_element()?.ok_or_else(|| serde::de::Error::invalid_length(i, &self))?;
                }
                Ok(Signature::from_bytes(&b))
            }
        }
        d.deserialize_tuple(64, V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_sign_print_and_serialise() {
        let k = SecretKey::from_bytes(&[7; 32]);
        let p = k.public();
        let sig = k.sign(b"hello");
        assert!(p.verify(b"hello", &sig).is_ok());
        assert!(p.verify(b"hellO", &sig).is_err());
        assert_eq!(p.to_string().len(), 64);
        assert_eq!(p.to_string().parse::<PublicKey>().unwrap(), p);
        assert_eq!(p.fmt_short().to_string(), p.to_string()[..10]);
        let bin = postcard::to_stdvec(&(p, sig)).unwrap();
        assert_eq!(bin.len(), 96);
        assert_eq!(postcard::from_bytes::<(PublicKey, Signature)>(&bin).unwrap(), (p, sig));
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(json, format!("\"{p}\""));
        assert_eq!(serde_json::from_str::<PublicKey>(&json).unwrap(), p);
        assert_ne!(SecretKey::generate().public(), SecretKey::generate().public());
    }
}
