//! The Versions page: the copies kept of a character's file, and back to
//! one of them as a change that can be undone.

use chummer_core::command::Command;

use super::*;

#[test]
fn back_to_a_saved_copy() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1280.0, 900.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        let path = h.app.views[i].path().unwrap();
        for alias in ["Ghost", "Raven"] {
            h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: alias.into() }).unwrap();
            // Kept before each save (the app does it in the save job).
            crate::backups::keep(&crate::backups::backups_dir().unwrap(), &path, 5, std::time::SystemTime::now()).unwrap();
            h.frames(45);
        }
        go_special(&mut h, Section::History);
        h.frames(4);
        assert!(h.find_text("Saved copies").is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-saved-copies"));
        }
        // The newest copy: from before "Raven" was saved.
        let row = h.find_text("just now").expect("a copy");
        let back = h.on_screen();
        let kept = crate::backups::of_file(&crate::backups::backups_dir().unwrap(), &path);
        let alias = chummer_core::character::Character::load(&kept[0].path).expect("a copy opens").field("alias");
        assert_eq!(alias, "Ghost", "{back:?} at {row:?}");
        let ch = chummer_core::character::Character::load(&kept[0].path).unwrap();
        assert!(h.app.views[i].doc_mut().restore_copy(&ch, "Back"));
        h.frames(3);
        assert_eq!(h.app.views[i].ch().field("alias"), "Ghost");
        h.app.views[i].doc_mut().undo();
        assert_eq!(h.app.views[i].ch().field("alias"), "Raven", "undone");
    }
}
