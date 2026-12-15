//! The wire format check, run by the release workflow: the definitions of
//! every type that goes between the apps and the authority server
//! (followed from the messages, through every type they hold) have a
//! fingerprint, kept in `wire-format.txt` with the protocol versions. A
//! change to those types without a new protocol version fails here, so an
//! old app and a new server never take each other's messages for their
//! own (they refuse each other when the versions differ).
//!
//! After bumping `PROTOCOL_VERSION` (chummer-net) and `SYNC_VERSION`
//! (chummer-sync), write the new fingerprint with
//! `UPDATE_WIRE_FORMAT=1 cargo test -p chummer-sync --test wire_format`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use quote::ToTokens;

/// Where the messages start.
const ROOTS: &[&str] = &["Challenge", "Hello", "Welcome", "Request", "RequestBody", "ServerRequest", "ServerReply", "ReplyBody", "Frame", "ClientMessage", "ServerMessage"];

/// The crates whose types can be in a message.
const CRATES: &[&str] = &["chummer-core", "chummer-net", "chummer-sync"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Only what changes the format: no docs, no other attributes, no
/// visibility.
fn keep_serde(attrs: &mut Vec<syn::Attribute>) {
    attrs.retain(|a| a.path().is_ident("serde"));
}

fn normal_fields(f: &mut syn::Fields) {
    for field in f.iter_mut() {
        keep_serde(&mut field.attrs);
        field.vis = syn::Visibility::Inherited;
    }
}

/// Every struct, enum and type alias by name: its definition as text.
fn definitions(items: &[syn::Item], out: &mut BTreeMap<String, BTreeSet<String>>) {
    for item in items {
        let (name, text) = match item.clone() {
            syn::Item::Struct(mut s) => {
                keep_serde(&mut s.attrs);
                s.vis = syn::Visibility::Inherited;
                normal_fields(&mut s.fields);
                (s.ident.to_string(), s.to_token_stream().to_string())
            }
            syn::Item::Enum(mut e) => {
                keep_serde(&mut e.attrs);
                e.vis = syn::Visibility::Inherited;
                for v in &mut e.variants {
                    keep_serde(&mut v.attrs);
                    normal_fields(&mut v.fields);
                }
                (e.ident.to_string(), e.to_token_stream().to_string())
            }
            syn::Item::Type(mut t) => {
                t.attrs.clear();
                t.vis = syn::Visibility::Inherited;
                (t.ident.to_string(), t.to_token_stream().to_string())
            }
            syn::Item::Mod(m) => {
                // Not the tests.
                let test = m.attrs.iter().any(|a| a.path().is_ident("cfg") && a.to_token_stream().to_string().contains("test"));
                if let (Some((_, inner)), false) = (&m.content, test) {
                    definitions(inner, out);
                }
                continue;
            }
            _ => continue,
        };
        out.entry(name).or_default().insert(text);
    }
}

fn idents(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
}

/// The wire types' definitions, and their fingerprint.
fn fingerprint() -> (usize, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut defs = BTreeMap::new();
    for c in CRATES {
        let mut files = Vec::new();
        rust_files(&root.join(c).join("src"), &mut files);
        for f in files {
            let src = std::fs::read_to_string(&f).expect("readable");
            let file = syn::parse_file(&src).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            definitions(&file.items, &mut defs);
        }
    }
    // Everything the messages reach.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut todo: Vec<String> = ROOTS.iter().map(|s| s.to_string()).collect();
    for r in ROOTS {
        assert!(defs.contains_key(*r), "{r}: a message type not found");
    }
    while let Some(n) = todo.pop() {
        if !seen.insert(n.clone()) {
            continue;
        }
        for text in defs.get(&n).into_iter().flatten() {
            for id in idents(text) {
                if defs.contains_key(id) && !seen.contains(id) {
                    todo.push(id.to_owned());
                }
            }
        }
    }
    let mut h = blake3::Hasher::new();
    for n in &seen {
        for text in &defs[n] {
            h.update(text.as_bytes());
            h.update(b"\n");
        }
    }
    (seen.len(), h.finalize().to_hex().to_string())
}

#[test]
fn wire_types_change_only_with_the_protocol_version() {
    let protocol = chummer_net::wire::PROTOCOL_VERSION;
    let sync = chummer_sync::msg::SYNC_VERSION;
    let (types, hash) = fingerprint();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("wire-format.txt");
    let now = format!("protocol {protocol}\nsync {sync}\ntypes {types}\nfingerprint {hash}\n");
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    let field = |k: &str| kept.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_owned())).unwrap_or_default();
    let same_versions = field("protocol ") == protocol.to_string() && field("sync ") == sync.to_string();
    let same_types = field("fingerprint ") == hash;
    match std::env::var("UPDATE_WIRE_FORMAT").as_deref() {
        Ok("force") => {
            std::fs::write(&path, now).expect("written");
            return;
        }
        Ok(_) if !same_versions || kept.is_empty() => {
            std::fs::write(&path, now).expect("written");
            return;
        }
        Ok(_) if !same_types => panic!("The wire types changed but the protocol versions did not: bump PROTOCOL_VERSION (chummer-net) and SYNC_VERSION (chummer-sync) first. (If only a type that never goes over the wire shares a name with one that does, UPDATE_WIRE_FORMAT=force.)"),
        _ => {}
    }
    assert!(same_versions || !same_types, "The protocol versions changed: write the new fingerprint with UPDATE_WIRE_FORMAT=1 cargo test -p chummer-sync --test wire_format");
    assert!(same_types, "The types that go over the wire changed ({types} types) while the protocol stayed {protocol} / sync {sync}. Bump PROTOCOL_VERSION (chummer-net) and SYNC_VERSION (chummer-sync), then UPDATE_WIRE_FORMAT=1 cargo test -p chummer-sync --test wire_format.");
}
