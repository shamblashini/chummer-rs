//! What the pages paint, checked: nothing runs past the edge it is
//! clipped at (text without an "…", a card without its border), and the
//! edges inside one card meet or are clearly apart (ui-guidelines R48).

use super::*;
use eframe::egui::{epaint::ClippedShape, Shape};

/// A painted text or bordered box: what it is, where, and its clip.
struct Mark {
    /// The text; empty for a box.
    text: String,
    rect: Rect,
    clip: Rect,
}

fn marks(shapes: &[ClippedShape], screen: Rect) -> Vec<Mark> {
    fn walk(s: &Shape, clip: Rect, out: &mut Vec<Mark>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            // (Not text on its side: its bounds are of the text upright.)
            Shape::Text(t) if !t.galley.text().trim().is_empty() && t.opacity_factor > 0.0 && t.angle == 0.0 && t.galley.job.sections.iter().any(|s| s.format.color.a() > 0) => out.push(Mark { text: t.galley.text().trim().to_owned(), rect: t.galley.mesh_bounds.translate(t.pos.to_vec2()), clip }),
            Shape::Rect(r) if r.stroke.width > 0.0 && r.stroke.color.a() > 0 => out.push(Mark { text: String::new(), rect: r.rect, clip }),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in shapes {
        walk(&s.shape, s.clip_rect.intersect(screen), &mut out);
    }
    out.retain(|m| m.rect.is_positive() && m.clip.is_positive());
    out
}

/// Text and boxes cut at the left or right edge they are clipped at. (Up
/// and down they scroll.)
fn cut(marks: &[Mark]) -> Vec<String> {
    let mut out: Vec<String> = marks
        .iter()
        .filter(|m| m.rect.top() < m.clip.bottom() && m.rect.bottom() > m.clip.top())
        .filter_map(|m| {
            let over = (m.rect.right() - m.clip.right()).max(m.clip.left() - m.rect.left());
            let what = if m.text.is_empty() { format!("box {:.0}x{:.0}", m.rect.width(), m.rect.height()) } else { format!("{:?}", m.text.chars().take(40).collect::<String>()) };
            (over > 1.5).then(|| format!("{what} at {:.0},{:.0} runs {over:.0} px past {:.0}..{:.0}", m.rect.left(), m.rect.top(), m.clip.left(), m.clip.right()))
        })
        .collect();
    out.dedup();
    out
}

/// Edges of the boxes in one card that miss each other by 1–3 px: left
/// edges, and right edges at the card's right (elsewhere a control ends
/// where its own width does).
fn near_misses(marks: &[Mark]) -> Vec<String> {
    let boxes: Vec<&Mark> = marks.iter().filter(|m| m.text.is_empty() && m.rect.width() >= 24.0 && m.rect.height() >= 16.0).collect();
    let cards: Vec<Rect> = boxes.iter().map(|m| m.rect).filter(|r| r.width() >= 200.0 && r.height() >= 60.0).collect();
    let inside = |c: Rect, r: Rect| c != r && c.expand(0.5).contains_rect(r);
    let mut out = Vec::new();
    for c in &cards {
        let own: Vec<Rect> = boxes.iter().map(|m| m.rect).filter(|r| inside(*c, *r) && !cards.iter().any(|d| d != c && inside(*c, *d) && inside(*d, *r))).collect();
        for (side, x) in [("left", (|r: &Rect| r.left()) as fn(&Rect) -> f32), ("right", |r| r.right())] {
            for (i, a) in own.iter().enumerate() {
                for b in &own[i + 1..] {
                    let d = (x(a) - x(b)).abs();
                    // (One above the other, not neighbours in a row.)
                    let apart = a.top() >= b.bottom() || b.top() >= a.bottom();
                    let counts = side == "left" || x(a).min(x(b)) > c.right() - 24.0;
                    if d > 0.75 && d < 3.5 && apart && counts {
                        out.push(format!("card {:.0},{:.0}: {side} edges {:.1} (y {:.0}) and {:.1} (y {:.0})", c.left(), c.top(), x(a), a.top(), x(b), b.top()));
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Window widths: the usual ones, and 1280 px at 150 % UI size.
const WIDTHS: [f32; 4] = [853.0, 1000.0, 1280.0, 1600.0];

fn check(h: &mut Harness, page: &str, faults: &mut Vec<String>, near: &mut Vec<String>) {
    for w in WIDTHS {
        h.size = Vec2::new(w, 1000.0);
        h.app.status = None;
        h.frames(12);
        let mut m = marks(&h.shapes, Rect::from_min_size(Pos2::ZERO, h.size));
        // (The toast of a job another test runs grows from one frame to
        // the next: it is anchored by the size it had.)
        if let Some(r) = h.ctx.memory(|m| m.area_rect(egui::Id::new("ws_toasts"))) {
            m.retain(|m| !r.expand(40.0).contains(m.rect.center()));
        }
        faults.extend(cut(&m).into_iter().map(|f| format!("{page} {w}: {f}")));
        near.extend(near_misses(&m).into_iter().map(|f| format!("{page} {w}: {f}")));
    }
}

#[test]
fn pages_cut_nothing() {
    let (mut faults, mut near) = (Vec::new(), Vec::new());
    for name in ["Munin_Career.chum5", "Harmony.chum5", "SCSi.chum5", "Mittens Chargen.chum5"] {
        let mut h = Harness::new(ThemeKind::Dark);
        h.keep_shapes = true;
        let i = h.open(&fixture(name));
        h.app.active = i;
        h.app.home = None;
        for s in pages(&h, i) {
            match s {
                Section::Play | Section::History => go_special(&mut h, s),
                _ => {
                    let id = h.app.views[i].ws_id();
                    h.app.ws.leave_special(id);
                    h.app.views[i].ws_go(s);
                }
            }
            check(&mut h, &format!("{name} {}", s.label()), &mut faults, &mut near);
        }
        if name == "Munin_Career.chum5" {
            for p in crate::settings_page::Part::ALL {
                h.app.open_settings(p);
                check(&mut h, &format!("settings {p:?}"), &mut faults, &mut near);
            }
            h.app.ws.settings_part = None;
            for home in [Home::Roster, Home::MasterIndex] {
                h.app.home = Some(home);
                check(&mut h, &format!("home {home:?}"), &mut faults, &mut near);
            }
            h.app.home = None;
            for (what, open) in [("dice", (|a: &mut App, on| a.show_dice = on) as fn(&mut App, bool)), ("initiative", |a, on| a.show_initiative = on), ("print", |a, on| a.show_print = on), ("export", |a, on| a.show_export = on), ("knowledge", |a, on| a.show_knowledge = on), ("online", |a, on| a.online.show_settings = on), ("wizard", |a, on| a.wizard = on.then(crate::wizard::Wizard::new)), ("critter", |a, on| a.critter = on.then(crate::gm_ui::CritterWizard::new))] {
                open(&mut h.app, true);
                check(&mut h, what, &mut faults, &mut near);
                open(&mut h.app, false);
            }
        }
    }
    report(faults, near);
}

/// The same for the GM's pages, the encounter with a chat full of cards,
/// and a battle map with a rigger's console and a token picked.
#[test]
fn gm_pages_cut_nothing() {
    use crate::gm_screen::drawer::GmPage;
    let (mut faults, mut near) = (Vec::new(), Vec::new());
    let mut h = super::shots::roster_harness(ThemeKind::Dark);
    h.keep_shapes = true;
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        gm.add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
        gm.add_group_to_encounter(&chummer_core::campaign::RosterGroup::Named("Night Crew".into()), views);
        let id = gm.campaign.members[0].id;
        gm.select_member(id);
    }
    h.frames(2);
    h.click_text("Message, or / for commands");
    for text in ["/r Pistols +2 t3 @Ganger", "/r soak 14P -4", "/r initiative @everyone"] {
        h.type_text(text);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(4);
    }
    for p in [GmPage::Table, GmPage::Encounter, GmPage::Players, GmPage::Stash, GmPage::Activity, GmPage::Notes, GmPage::Commlink] {
        h.app.gm.as_mut().unwrap().page = p;
        check(&mut h, &format!("GM {}", p.label()), &mut faults, &mut near);
    }
    h.size = Vec2::new(1500.0, 950.0);
    h.app.gm.as_mut().unwrap().page = GmPage::Table;
    h.frames(3);
    super::boards::battle_with_rigger(&mut h);
    // (Only what is cut: the token's bar wraps, its rows are no columns.)
    check(&mut h, "GM battle map", &mut faults, &mut Vec::new());
    report(faults, near);
}

fn report(mut faults: Vec<String>, near: Vec<String>) {
    faults.dedup();
    assert!(faults.is_empty(), "{} cut:\n{}", faults.len(), faults.join("\n"));
    assert!(near.is_empty(), "{} edges nearly meet:\n{}", near.len(), near.join("\n"));
}
