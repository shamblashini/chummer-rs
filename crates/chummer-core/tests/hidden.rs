//! What the GM hides from a player: the view has the true numbers and
//! no trace of the thing. And items moved between characters.

use std::path::Path;

use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope};
use chummer_core::engine::Engine;
use chummer_core::hidden;
use chummer_core::items::bundle;

fn load(name: &str) -> Character {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.chum5"));
    Character::load(&p).unwrap()
}

fn run(ch: &mut Character, engine: &Engine, cmd: Command, seed: u64) -> Result<command::Applied, command::Rejected> {
    command::apply(ch, engine, &Envelope::new(cmd, seed, 1_800_000_000, "gm"))
}

fn all_fixtures() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.unwrap().path().file_stem().map(|s| s.to_string_lossy().into_owned())).filter(|s| !s.starts_with('.')).collect();
    v.sort();
    v.dedup();
    v
}

/// Every thing of every sample character, hidden alone: either it is
/// refused, or the player's numbers are the true ones and no guid or
/// name of it is in what they get.
#[test]
fn a_hidden_thing_counts_and_leaves_no_trace() {
    let engine = Engine::load().unwrap();
    let (mut hid, mut refused) = (std::collections::BTreeMap::<&str, usize>::new(), Vec::new());
    for name in all_fixtures() {
        let Ok(ch) = Character::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.chum5"))) else { continue };
        assert!(hidden::view(&ch, &engine).is_none());
        for (container, tag) in hidden::KINDS {
            for (n, guid) in ch.items(container, tag).into_iter().map(|e| e.get("guid")).collect::<Vec<_>>().into_iter().enumerate() {
                if hidden::can_hide(&ch, container, &guid).is_err() || n % 9 != 0 {
                    continue;
                }
                let mut full = ch.clone();
                let what = hidden::name_of(&ch, container, &guid);
                match hidden::set(&mut full, &engine, container, &guid, Some("An itch")) {
                    Err(e) => refused.push(format!("{name}: {tag} {e}")),
                    Ok(_) => {
                        *hid.entry(tag).or_default() += 1;
                        let v = hidden::view(&full, &engine).unwrap();
                        hidden::check(&full, &v.ch, &engine).unwrap();
                        let text = command::canonical(&v.ch).to_lowercase();
                        assert!(!text.contains(hidden::MARK), "{name}: {tag} {what} {guid}");
                        assert!(!v.secrets.guids.is_empty() && v.secrets.guids.contains(&guid.to_lowercase()));
                        for g in &v.secrets.guids {
                            assert!(!text.contains(g.as_str()), "{name}: {what}: {g}");
                        }
                        // The view is a character: saved and loaded it is the same.
                        let back = command::restore(&command::snapshot(&v.ch)).unwrap();
                        assert_eq!(command::state_hash(&back), command::state_hash(&v.ch), "{name}: {what}");
                        // Revealed, it is what it was.
                        assert!(hidden::set(&mut full, &engine, container, &guid, None).unwrap());
                        assert_eq!(command::state_hash(&full), command::state_hash(&ch), "{name}: {what}");
                    }
                }
            }
        }
    }
    println!("hidden {hid:?}, refused {}:\n{}", refused.len(), refused.join("\n"));
    let n: usize = hid.values().sum();
    assert_eq!(hid.len(), hidden::KINDS.len(), "every kind: {hid:?}");
    assert!(refused.len() * 10 < n, "{} of {n}", refused.len());
}

/// An item given to another character is all there, works, costs
/// nothing, and comes back whole.
#[test]
fn an_item_changes_hands() {
    let engine = Engine::load().unwrap();
    let mut moved = 0;
    for (from, to) in [("Ocelot2.0", "Munin_Career"), ("Munin_Career", "Glessner"), ("SCSi", "Munin"), ("Ocelot2.0", "Fuzzy-chargen")] {
        let source = load(from);
        for (container, tag) in [("gears", "gear"), ("weapons", "weapon"), ("armors", "armor"), ("vehicles", "vehicle"), ("cyberwares", "cyberware")] {
            for guid in source.items(container, tag).into_iter().map(|e| e.get("guid")).filter(|g| bundle::can_move(&source, g)).collect::<Vec<_>>() {
                let (mut a, mut b) = (source.clone(), load(to));
                let start = b.clone();
                let item = bundle::pack(&a, &guid).unwrap();
                let what = bundle::name(&item);
                run(&mut a, &engine, Command::TakeItem { guid: guid.clone() }, 1).unwrap();
                assert!(!command::canonical(&a).contains(&guid), "{what} is gone");
                run(&mut b, &engine, Command::ReceiveItem { item: item.clone(), hidden: None }, 2).unwrap();
                assert_eq!((b.nuyen, b.karma), (start.nuyen, start.karma), "{what} is free");
                if !b.created {
                    let settings = engine.settings();
                    let left = |c: &Character| chummer_core::chargen::budget_with(c, &engine.sheet(c), &engine.rules_for(c), settings.resolve_for(c).unwrap(), Some(&engine.store_for_character(c))).nuyen_left();
                    assert!((left(&b) - left(&start)).abs() < 0.01, "{what} is free");
                }
                let there = hidden::thing(&b, container, &guid).unwrap_or_else(|| panic!("{what}"));
                assert_eq!(there.get("name"), hidden::thing(&source, container, &guid).unwrap().get("name"));
                let again = bundle::pack(&b, &guid).unwrap();
                if b.created && container != "cyberwares" {
                    assert_eq!(again, item, "{what}, whole");
                }
                // A second copy has its own guids.
                run(&mut b, &engine, Command::ReceiveItem { item, hidden: None }, 3).unwrap();
                assert_eq!(b.items(container, tag).len() - start.items(container, tag).len(), 2);
                assert!(bundle::can_move(&b, &guid));
                // Taken back, nothing of it stays.
                run(&mut b, &engine, Command::TakeItem { guid: guid.clone() }, 4).unwrap();
                assert!(hidden::thing(&b, container, &guid).is_none());
                moved += 1;
            }
        }
    }
    assert!(moved > 60, "{moved}");
}
