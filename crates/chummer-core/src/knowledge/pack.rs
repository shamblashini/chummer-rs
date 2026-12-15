//! A knowledge base as one blob (a "pack") and the GM's later changes as
//! small operations, for sending a campaign's knowledge base to its
//! members.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use super::{Edit, Entry, View};

/// A GM's change to a knowledge base already sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Set the GM's edit of an entry.
    Edit { key: String, edit: Edit },
    /// Take the edit back.
    Revert { key: String },
    /// A new (or changed) entry the GM wrote.
    Write { entry: Entry, edit: Edit },
    /// Remove an entry.
    Delete { key: String },
}

impl Op {
    pub fn key(&self) -> &str {
        match self {
            Op::Edit { key, .. } | Op::Revert { key } | Op::Delete { key } => key,
            Op::Write { entry, .. } => &entry.key,
        }
    }
}

/// Apply `op` to `views` (kept in key order).
pub fn apply(views: &mut Vec<View>, op: &Op) {
    let at = views.binary_search_by(|v| v.entry.key.as_str().cmp(op.key()));
    match (op, at) {
        (Op::Edit { edit, .. }, Ok(i)) => views[i].edit = Some(edit.clone()),
        (Op::Revert { .. }, Ok(i)) => views[i].edit = None,
        (Op::Delete { .. }, Ok(i)) => {
            views.remove(i);
        }
        (Op::Write { entry, edit }, Ok(i)) => views[i] = View { entry: Entry { original: None, ..entry.clone() }, edit: Some(edit.clone()) },
        (Op::Write { entry, edit }, Err(i)) => views.insert(i, View { entry: Entry { original: None, ..entry.clone() }, edit: Some(edit.clone()) }),
        (_, Err(_)) => {}
    }
}

const MAGIC: &[u8; 4] = b"CKB1";

/// The pack of `views`: the same views give the same bytes.
pub fn encode(views: &[View]) -> Vec<u8> {
    let mut sorted: Vec<&View> = views.iter().collect();
    sorted.sort_by(|a, b| a.entry.key.cmp(&b.entry.key));
    let body = postcard::to_allocvec(&sorted).expect("knowledge entries serialise");
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&body).expect("in memory");
    let mut out = MAGIC.to_vec();
    out.extend(z.finish().expect("in memory"));
    out
}

/// The views of a pack, in key order.
pub fn decode(bytes: &[u8]) -> Result<Vec<View>, String> {
    let body = bytes.strip_prefix(MAGIC.as_slice()).ok_or("not a knowledge pack")?;
    let mut raw = Vec::new();
    flate2::read::DeflateDecoder::new(body).take(512 << 20).read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let mut views: Vec<View> = postcard::from_bytes(&raw).map_err(|e| e.to_string())?;
    views.sort_by(|a, b| a.entry.key.cmp(&b.entry.key));
    views.dedup_by(|a, b| a.entry.key == b.entry.key);
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::{rule_key, Kind};
    use crate::sources::SourceRef;

    fn widget() -> View {
        View { entry: Entry::item("gear.xml", "w1", "Widget", &SourceRef { book: "XB".into(), page: 3 }, "An invented widget.".into()), edit: None }
    }

    #[test]
    fn packs_round_trip_and_ops_apply() {
        let views = vec![widget()];
        let bytes = encode(&views);
        assert_eq!(decode(&bytes).unwrap(), views);
        assert_eq!(encode(&views), bytes, "the same views, the same bytes");
        assert!(decode(b"nope").is_err());

        let mut v = decode(&bytes).unwrap();
        let key = widget().entry.key;
        let edit = Edit { title: "Widget".into(), tags: vec![], text: "A blue invented widget.".into() };
        apply(&mut v, &Op::Edit { key: key.clone(), edit: edit.clone() });
        assert_eq!(v[0].text(), "A blue invented widget.");
        assert_eq!(v[0].entry.original.as_deref(), Some("An invented widget."), "the original stays");
        apply(&mut v, &Op::Revert { key: key.clone() });
        assert_eq!(v[0].text(), "An invented widget.");
        let rule = Entry { key: rule_key("r"), kind: Kind::Rule, file: String::new(), record: String::new(), title: "Rule".into(), tags: vec![], book: String::new(), page: 0, original: None };
        apply(&mut v, &Op::Write { entry: rule.clone(), edit: edit.clone() });
        assert_eq!(v.len(), 2);
        assert!(v.windows(2).all(|w| w[0].entry.key < w[1].entry.key), "kept in key order");
        apply(&mut v, &Op::Delete { key: rule.key });
        apply(&mut v, &Op::Delete { key: "rule/none".into() });
        assert_eq!(v.len(), 1);
    }
}
