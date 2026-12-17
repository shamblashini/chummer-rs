//! The sync wire is postcard, which has no field names: a field left out
//! when empty (`skip_serializing_if`) shifts every byte after it, and the
//! peer misreads the message ("Found an Option discriminant that wasn't
//! 0 or 1"). Values with such fields empty must come back as they went,
//! with what follows them intact.

use chummer_core::campaign::initiative::Combatant;
use chummer_core::items::Purchase;

fn round_trip<T: serde::Serialize + for<'de> serde::Deserialize<'de>>(v: &T) -> T {
    let bytes = postcard::to_stdvec(&(v, Some(7u8), 42u32)).unwrap();
    let (back, after, last): (T, Option<u8>, u32) = postcard::from_bytes(&bytes).expect("decodes");
    assert_eq!((after, last), (Some(7), 42), "what follows is read as sent");
    back
}

#[test]
fn purchase_without_custom() {
    let p = Purchase { location: Some("x".into()), ..Default::default() };
    let back = round_trip(&p);
    assert_eq!(back.location.as_deref(), Some("x"));
    assert!(back.custom.is_none());
}

#[test]
fn combatant_without_adjustments() {
    let c = Combatant { token: Some(5), ..Default::default() };
    assert_eq!(round_trip(&c), c);
}

/// None of the types that go on the wire may leave a field out.
#[test]
fn no_skipped_fields_in_wire_types() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut bad = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(root)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                if text.contains("skip_serializing_if") {
                    bad.push(p.display().to_string());
                }
            }
        }
    }
    assert!(bad.is_empty(), "skip_serializing_if breaks postcard: {bad:?}");
}
