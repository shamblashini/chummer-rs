//! A character's pictures: the reference art (`<referenceart>`) and the
//! Matrix icon (`<matrixicon>`, what others see on their commlinks). The
//! document names them by content ([`BlobRef`]); the bytes are in the
//! user's image store and, for a campaign's character, in the campaign's.
//! A `.chumrs` carries them ([`crate::chumrs`]). Chummer5a's own
//! `<mugshots>` (base64 in the document) stay as they are and count as
//! reference art.

use crate::blob::{BlobId, BlobRef, Store};
use crate::xml::Element;

const ART: &str = "referenceart";
const ICON: &str = "matrixicon";
/// The most reference pictures of a character.
pub const MAX_ART: usize = 24;

fn read(e: &Element) -> Option<BlobRef> {
    let id = BlobId(e.attr("id")?.to_owned());
    let n = |k| e.attr(k).and_then(|v| v.parse().ok()).unwrap_or(1);
    id.is_valid().then(|| BlobRef { id, width: n("width"), height: n("height") })
}

fn write(e: &mut Element, p: &BlobRef) {
    e.set_attr("id", p.id.0.clone());
    e.set_attr("width", p.width.to_string());
    e.set_attr("height", p.height.to_string());
}

/// The reference art kept by content, as added.
pub fn art(doc: &Element) -> Vec<BlobRef> {
    doc.child(ART).map(|a| a.children_named("picture").filter_map(read).collect()).unwrap_or_default()
}

/// Chummer5a's mugshots, base64, the main one first.
pub fn mugshots(doc: &Element) -> Vec<String> {
    let mut all: Vec<String> = doc.child("mugshots").map(|m| m.children_named("mugshot").map(Element::text).collect()).unwrap_or_default();
    if let Some(i) = doc.get_i32("mainmugshotindex").and_then(|i| usize::try_from(i).ok()).filter(|i| *i < all.len()) {
        let main = all.remove(i);
        all.insert(0, main);
    }
    all.retain(|s| !s.trim().is_empty());
    all
}

pub fn matrix_icon(doc: &Element) -> Option<BlobRef> {
    doc.child(ICON).and_then(read)
}

/// Whether the Matrix icon was ever set or removed on the sheet (then
/// what the commlinks kept from before no longer counts).
pub fn has_matrix_icon_entry(doc: &Element) -> bool {
    doc.child(ICON).is_some()
}

/// Every picture the document names by content.
pub fn refs(doc: &Element) -> Vec<BlobRef> {
    let mut all = art(doc);
    all.extend(matrix_icon(doc).filter(|i| !all.contains(i)));
    all
}

/// Whether there is a picture of the character ([`portrait`]).
pub fn has_portrait(doc: &Element) -> bool {
    doc.child("mugshots").is_some_and(|m| m.elements().next().is_some()) || !art(doc).is_empty()
}

/// The picture of the character, as its file's bytes: the first of the
/// reference art (none when this computer does not have it).
pub fn portrait(doc: &Element) -> Option<Vec<u8>> {
    if let Some(s) = mugshots(doc).first() {
        return crate::contacts::decode_base64(s);
    }
    Store::user()?.get(&art(doc).first()?.id)
}

fn check(p: &BlobRef) -> Result<(), String> {
    if !p.id.is_valid() || p.width == 0 || p.height == 0 {
        return Err("Not a picture".into());
    }
    Ok(())
}

pub fn add(doc: &mut Element, p: &BlobRef) -> Result<bool, String> {
    check(p)?;
    let have = art(doc);
    if have.iter().any(|h| h.id == p.id) {
        return Ok(false);
    }
    if have.len() >= MAX_ART {
        return Err(format!("A character has {MAX_ART} reference pictures at most"));
    }
    let mut e = Element::new("picture");
    write(&mut e, p);
    doc.child_or_insert(ART).push(e);
    Ok(true)
}

/// Takes picture `id` off the reference art (a mugshot: by the hash of its
/// bytes).
pub fn remove(doc: &mut Element, id: &BlobId) -> bool {
    use crate::xml::Node;
    let mut gone = false;
    if let Some(a) = doc.child_mut(ART) {
        let before = a.children.len();
        a.children.retain(|n| !matches!(n, Node::Element(e) if e.attr("id") == Some(id.0.as_str())));
        gone = a.children.len() < before;
    }
    if gone {
        if doc.child(ART).is_some_and(|a| a.elements().next().is_none()) {
            doc.remove_children(ART);
        }
        return true;
    }
    let at = doc.child("mugshots").and_then(|m| m.children_named("mugshot").position(|e| crate::contacts::decode_base64(&e.text()).is_some_and(|b| BlobId::of(&b) == *id)));
    let Some(at) = at else { return false };
    let main = doc.get_i32("mainmugshotindex").unwrap_or(-1);
    let shots = doc.child_mut("mugshots").expect("found in it");
    let mut n = 0;
    shots.children.retain(|c| {
        let shot = matches!(c, Node::Element(e) if e.name == "mugshot");
        n += usize::from(shot);
        !(shot && n == at + 1)
    });
    let left = shots.children_named("mugshot").count() as i32;
    let main = if main > at as i32 { main - 1 } else { main }.min(left - 1);
    doc.set_child_text("mainmugshotindex", main.to_string());
    true
}

pub fn set_matrix_icon(doc: &mut Element, p: Option<&BlobRef>) -> Result<bool, String> {
    if let Some(p) = p {
        check(p)?;
    }
    if matrix_icon(doc).as_ref() == p {
        return Ok(false);
    }
    let e = doc.child_or_insert(ICON);
    e.attrs.clear();
    if let Some(p) = p {
        write(e, p);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_named_added_and_removed() {
        let r = |b: &[u8]| BlobRef { id: BlobId::of(b), width: 4, height: 3 };
        let shot = |b: &[u8]| crate::chumrs::encode_base64(b);
        let mut d = crate::xml::parse(&format!("<character><mainmugshotindex>1</mainmugshotindex><mugshots><mugshot>{}</mugshot><mugshot>{}</mugshot></mugshots></character>", shot(b"one"), shot(b"two"))).unwrap();
        assert_eq!(portrait(&d).as_deref(), Some(&b"two"[..]));
        assert!(add(&mut d, &r(b"a")).unwrap() && !add(&mut d, &r(b"a")).unwrap() && add(&mut d, &r(b"b")).unwrap());
        assert!(add(&mut d, &BlobRef { id: BlobId("../x".into()), width: 1, height: 1 }).is_err());
        assert!(!has_matrix_icon_entry(&d) && set_matrix_icon(&mut d, Some(&r(b"i"))).unwrap());
        // Through the file's text and back.
        let mut d = crate::xml::parse(&d.to_xml_string()).unwrap();
        assert_eq!((art(&d), matrix_icon(&d)), (vec![r(b"a"), r(b"b")], Some(r(b"i"))));
        assert_eq!(refs(&d).len(), 3);
        assert!(remove(&mut d, &BlobId::of(b"one")) && remove(&mut d, &BlobId::of(b"a")) && !remove(&mut d, &BlobId::of(b"a")));
        assert_eq!((portrait(&d).as_deref(), d.get_i32("mainmugshotindex")), (Some(&b"two"[..]), Some(0)));
        assert!(remove(&mut d, &BlobId::of(b"two")) && has_portrait(&d) && remove(&mut d, &BlobId::of(b"b")) && !has_portrait(&d));
        assert!(set_matrix_icon(&mut d, None).unwrap() && matrix_icon(&d).is_none() && has_matrix_icon_entry(&d));
    }
}
