//! The battle map's place menu (Ctrl+K on a battle map, or the toolbar's
//! +): everything that can be put on the map, found by typing. The first
//! word picks what ("token", "tree", "blast"…); more words fill its options
//! in any order, forgiving small typos ("token ground decker hostlie").
//! Enter asks for what is still missing, one option list at a time;
//! Backspace on an empty field steps back.

use chummer_core::campaign::scene::{Domain, Icon, Side, Surface, TemplateKind};
use chummer_core::lang::Language;
use eframe::egui::{self, Key, RichText, Sense, Stroke};

use chummer_core::campaign::scene::{Asset, AssetKind};
use super::Tool;
use crate::theme;
use crate::workspace::{icons, widgets};

/// An option a placeable needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Side,
    Domain,
    Icon,
    Surface,
}

impl Slot {
    /// English; goes through `lang.tr`.
    fn title(self) -> &'static str {
        match self {
            Slot::Side => "Whose side",
            Slot::Domain => "Where (the frame)",
            Slot::Icon => "What it is",
            Slot::Surface => "Which surface",
        }
    }

    /// The choices: (index, English name).
    fn options(self) -> Vec<(usize, &'static str)> {
        match self {
            Slot::Side => Side::ALL.iter().enumerate().map(|(i, s)| (i, s.noun())).collect(),
            Slot::Domain => Domain::ALL.iter().enumerate().map(|(i, s)| (i, s.noun())).collect(),
            Slot::Icon => Icon::ALL.iter().enumerate().map(|(i, s)| (i, s.noun())).collect(),
            Slot::Surface => Surface::ALL.iter().enumerate().map(|(i, s)| (i, s.noun())).collect(),
        }
    }
}

/// What placing does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// Take this tool.
    Tool(Tool),
    /// Take a template tool making this kind.
    Template(Tool, TemplateKind),
    /// Place a token (the options filled).
    Token,
    /// Lay a surface.
    Surface,
}

/// One thing the menu offers.
pub struct Placeable {
    /// English name; goes through `lang.tr`.
    pub name: &'static str,
    /// More words that find it.
    pub words: &'static [&'static str],
    pub slots: &'static [Slot],
    pub act: Act,
    pub icon: &'static str,
}

const TOKEN_SLOTS: &[Slot] = &[Slot::Side, Slot::Domain, Slot::Icon];

/// Everything placeable, in the order shown with nothing typed.
pub fn placeables() -> Vec<Placeable> {
    use TemplateKind as K;
    let p = |name, words, slots, act, icon| Placeable { name, words, slots, act, icon };
    vec![
        p("Token", &["symbol", "npc", "enemy"], TOKEN_SLOTS, Act::Token, icons::USER_CIRCLE_PLUS),
        p("Building", &["house", "room", "rectangle"], &[], Act::Tool(Tool::Room), icons::BUILDING),
        p("Building outline", &["polygon", "house"], &[], Act::Tool(Tool::Building), icons::POLYGON),
        p("Wall", &["barrier", "cover"], &[], Act::Tool(Tool::Wall), icons::WALL),
        p("Fence", &["barrier"], &[], Act::Tool(Tool::Fence), icons::DOTS_THREE_OUTLINE),
        p("Hedge", &["barrier", "green wall"], &[], Act::Tool(Tool::Hedge), icons::PLANT),
        p("Door", &["opening"], &[], Act::Tool(Tool::Door), icons::DOOR_OPEN),
        p("Window", &["opening"], &[], Act::Tool(Tool::Window), icons::FRAME_CORNERS),
        p("Tree", &["plant"], &[], Act::Tool(Tool::Tree), icons::TREE),
        p("Bush", &["shrub", "plant"], &[], Act::Tool(Tool::Bush), icons::TREE_EVERGREEN),
        p("Surface", &["area", "ground", "paved", "grass", "gravel", "water", "rubble"], &[Slot::Surface], Act::Surface, icons::BOUNDING_BOX),
        p("Route", &["waypoints", "path"], &[], Act::Tool(Tool::Route), icons::PATH),
        p("Matrix link", &["link", "pan"], &[], Act::Tool(Tool::Link), icons::LINK_SIMPLE),
        p("Text", &["label", "note"], &[], Act::Tool(Tool::Text), icons::TEXT_T),
        p("Arrow", &["line"], &[], Act::Tool(Tool::Arrow), icons::ARROW_UP_RIGHT),
        p("Blast", &["radius", "grenade", "explosion", "circle"], &[], Act::Template(Tool::Blast, K::Blast), icons::CIRCLE_DASHED),
        p("Area", &["radius", "circle"], &[], Act::Template(Tool::Blast, K::Area), icons::CIRCLE_DASHED),
        p("Strike", &["missile", "rocket", "radius"], &[], Act::Template(Tool::Blast, K::Strike), icons::CIRCLE_DASHED),
        p("Spell", &["radius", "magic", "area spell"], &[], Act::Template(Tool::Blast, K::Spell), icons::CIRCLE_DASHED),
        p("Sensor", &["radius", "range"], &[], Act::Template(Tool::Blast, K::Sensor), icons::CIRCLE_DASHED),
        p("Smoke", &["cloud", "radius"], &[], Act::Template(Tool::Blast, K::Smoke), icons::CIRCLE_DASHED),
        p("Thermal smoke", &["cloud", "radius"], &[], Act::Template(Tool::Blast, K::ThermalSmoke), icons::CIRCLE_DASHED),
        p("Fire", &["cloud", "radius"], &[], Act::Template(Tool::Blast, K::Fire), icons::CIRCLE_DASHED),
        p("Gas", &["cloud", "radius"], &[], Act::Template(Tool::Blast, K::Gas), icons::CIRCLE_DASHED),
        p("Matrix noise", &["noise", "radius"], &[], Act::Template(Tool::Blast, K::Noise), icons::CIRCLE_DASHED),
        p("Cone", &["shotgun", "spread"], &[], Act::Template(Tool::Cone, K::Cone), icons::CELL_SIGNAL_HIGH),
        p("Flamer", &["flamethrower", "cone"], &[], Act::Template(Tool::Cone, K::Flamer), icons::CELL_SIGNAL_HIGH),
        p("Camera", &["view", "cone"], &[], Act::Template(Tool::Cone, K::Camera), icons::CELL_SIGNAL_HIGH),
        p("Zone", &["kill zone", "cordon", "minefield", "strip", "line area"], &[], Act::Template(Tool::Strip, K::Zone), icons::LINE_SEGMENT),
        p("Ward", &["line", "barrier"], &[], Act::Template(Tool::Strip, K::Ward), icons::LINE_SEGMENT),
        p("Laser", &["tripwire", "line"], &[], Act::Template(Tool::Strip, K::Laser), icons::LINE_SEGMENT),
        p("Monowire", &["wire", "line"], &[], Act::Template(Tool::Strip, K::Wire), icons::LINE_SEGMENT),
    ]
}

/// A campaign member the menu can place: id, name and its usual symbol.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub side: Side,
    pub domain: Domain,
    pub icon: Icon,
}

/// What a token will be.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TokenSpec {
    pub side: Side,
    pub domain: Domain,
    pub icon: Icon,
    /// A campaign member's (id, name).
    pub member: Option<(String, String)>,
    /// From the library: its look, picture and size.
    pub asset: Option<chummer_core::campaign::scene::Asset>,
}

/// What the menu chose.
#[derive(Debug, Clone, PartialEq)]
pub enum Chosen {
    Tool(Tool),
    Template(Tool, TemplateKind),
    Token(TokenSpec),
    Surface(Surface),
    /// Search the whole app (the normal Ctrl+K) for the text typed.
    SearchApp(String),
    /// A picture from the library.
    Picture(chummer_core::campaign::scene::Asset),
    /// Take this entry (its id) out of the library.
    DropAsset(u64),
}

/// A placeable with what is filled so far.
#[derive(Debug, Clone, PartialEq, Default)]
struct Filling {
    which: usize,
    side: Option<usize>,
    domain: Option<usize>,
    icon: Option<usize>,
    surface: Option<usize>,
    /// The order they were filled in (Backspace takes the last back).
    order: Vec<Slot>,
}

impl Filling {
    fn get(&self, s: Slot) -> Option<usize> {
        match s {
            Slot::Side => self.side,
            Slot::Domain => self.domain,
            Slot::Icon => self.icon,
            Slot::Surface => self.surface,
        }
    }
    fn set(&mut self, s: Slot, v: usize) {
        self.order.retain(|o| *o != s);
        self.order.push(s);
        match s {
            Slot::Side => self.side = Some(v),
            Slot::Domain => self.domain = Some(v),
            Slot::Icon => self.icon = Some(v),
            Slot::Surface => self.surface = Some(v),
        }
    }
}

/// How far apart two words are (edits: insert, delete, change, swap).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, v) in d[0].iter_mut().enumerate() {
        *v = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// Does typed word `w` stand for `name`: its start, or (four letters or
/// more) one or two letters off.
pub fn word_matches(w: &str, name: &str) -> bool {
    let (w, name) = (w.to_lowercase(), name.to_lowercase());
    if w.is_empty() {
        return false;
    }
    if name.starts_with(&w) || name.split_whitespace().any(|p| p.starts_with(&w)) {
        return true;
    }
    let n = w.chars().count();
    n >= 4 && distance(&w, &name) <= if n >= 6 { 2 } else { 1 }
}

/// Fill `f`'s options from `words` (those that name an option of a slot
/// still open); the words left over.
fn fill_from<'a>(f: &mut Filling, slots: &[Slot], words: &[&'a str], lang: &Language) -> Vec<&'a str> {
    let mut left = Vec::new();
    for w in words {
        let mut used = false;
        for s in slots {
            if f.get(*s).is_some() {
                continue;
            }
            // Exact or close; the English name or the translated one.
            if let Some((i, _)) = s.options().into_iter().find(|(_, n)| word_matches(w, n) || word_matches(w, &lang.tr(n))) {
                f.set(*s, i);
                used = true;
                break;
            }
        }
        if !used {
            left.push(*w);
        }
    }
    left
}

/// The place menu's state.
#[derive(Default)]
pub struct PlaceMenu {
    pub open: bool,
    query: String,
    selected: usize,
    /// The placeable being filled, once picked.
    filling: Option<Filling>,
    focus: bool,
}

/// A line of the list.
enum Row {
    /// A placeable, with what the typed words filled.
    Thing(Filling),
    /// A campaign member's token.
    Member(usize),
    /// An entry of the library (the characters' own tokens are under
    /// their names).
    Asset(usize),
    /// An option of the slot being asked.
    Option(Slot, usize),
    SearchApp,
}

impl PlaceMenu {
    pub fn show(&mut self) {
        *self = PlaceMenu { open: true, focus: true, ..Default::default() };
    }

    /// Open with `query` typed ("token ", "blast ").
    pub fn show_with(&mut self, query: &str) {
        *self = PlaceMenu { open: true, focus: true, query: query.to_owned(), ..Default::default() };
    }

    /// The rows for what is typed.
    fn rows(&self, all: &[Placeable], members: &[Member], library: &[Asset], lang: &Language) -> Vec<Row> {
        let words: Vec<&str> = self.query.split_whitespace().collect();
        if let Some(f) = &self.filling {
            // Asking for the first option still open.
            let p = &all[f.which];
            let Some(slot) = p.slots.iter().copied().find(|s| f.get(*s).is_none()) else { return Vec::new() };
            let last = words.last().copied().unwrap_or("");
            return slot.options().into_iter().filter(|(_, n)| last.is_empty() || word_matches(last, n) || word_matches(last, &lang.tr(n))).map(|(i, _)| Row::Option(slot, i)).collect();
        }
        let mut out = Vec::new();
        // The library's own (not characters': they are listed by name).
        let mine: Vec<usize> = (0..library.len()).filter(|i| library[*i].member.is_none()).collect();
        if words.is_empty() {
            out.extend(mine.iter().copied().map(Row::Asset));
            out.extend((0..all.len()).map(|which| Row::Thing(Filling { which, ..Default::default() })));
            out.extend((0..members.len()).map(Row::Member));
            out.push(Row::SearchApp);
            return out;
        }
        // Characters by name.
        let q = self.query.trim().to_lowercase();
        for i in &mine {
            if library[*i].name.to_lowercase().contains(&q) {
                out.push(Row::Asset(*i));
            }
        }
        for (i, m) in members.iter().enumerate() {
            if m.name.to_lowercase().contains(&q) || words.iter().all(|w| m.name.to_lowercase().split_whitespace().any(|p| p.starts_with(&w.to_lowercase()))) {
                out.push(Row::Member(i));
            }
        }
        // Things: one word names it, the others fill its options.
        let mut scored: Vec<(usize, Row)> = Vec::new();
        for (which, p) in all.iter().enumerate() {
            let names: Vec<String> = std::iter::once(lang.tr(p.name)).chain(std::iter::once(p.name.to_owned())).chain(p.words.iter().map(|w| w.to_string())).collect();
            // The whole name typed out ("thermal smoke", "building outline").
            let full = names.iter().position(|n| q.starts_with(&n.to_lowercase()) && n.contains(' '));
            let (rest, rank): (Vec<&str>, usize) = match full {
                Some(i) => {
                    let n = names[i].split_whitespace().count();
                    (words[n.min(words.len())..].to_vec(), if i <= 1 { 0 } else { 2 })
                }
                None => match words.iter().position(|w| names.iter().any(|n| word_matches(w, n))) {
                    Some(k) => {
                        // The name itself ranks over its other words.
                        let rank = if names[..2].iter().any(|n| word_matches(words[k], n)) { 1 } else { 3 };
                        (words.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, w)| *w).collect(), rank)
                    }
                    None => continue,
                },
            };
            let mut f = Filling { which, ..Default::default() };
            let left = fill_from(&mut f, p.slots, &rest, lang);
            if !left.is_empty() && !p.slots.is_empty() {
                continue;
            }
            scored.push((rank, Row::Thing(f)));
        }
        scored.sort_by_key(|(r, _)| *r);
        out.extend(scored.into_iter().map(|(_, r)| r));
        out.push(Row::SearchApp);
        out
    }

    /// Draw the menu over the canvas; what was chosen.
    /// The menu, its top left at `at` (beside the map's tools; the middle
    /// of the screen when `None`).
    pub fn ui(&mut self, ctx: &egui::Context, members: &[Member], library: &[Asset], lang: &Language, at: Option<egui::Pos2>) -> Option<Chosen> {
        if !self.open {
            return None;
        }
        let all = placeables();
        let ws = theme::current(ctx).ws;
        let (up, down, enter, esc, back) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
                self.query.is_empty() && i.key_pressed(Key::Backspace),
            )
        });
        if esc {
            self.open = false;
            return None;
        }
        if back && self.filling.is_some() {
            // A step back: the option asked last is open again, or the thing.
            let f = self.filling.as_mut().expect("filling");
            match f.order.pop() {
                Some(s) => match s {
                    Slot::Side => f.side = None,
                    Slot::Domain => f.domain = None,
                    Slot::Icon => f.icon = None,
                    Slot::Surface => f.surface = None,
                },
                None => self.filling = None,
            }
            self.selected = 0;
        }
        let rows = self.rows(&all, members, library, lang);
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        if up {
            self.selected = self.selected.saturating_sub(1);
        }
        if down && self.selected + 1 < rows.len() {
            self.selected += 1;
        }
        let mut pick: Option<usize> = enter.then_some(self.selected);
        let mut drop_asset: Option<u64> = None;
        let screen = ctx.content_rect();
        let width = 460.0_f32.min(screen.width() - 32.0);
        let pos = at.unwrap_or_else(|| egui::pos2(screen.center().x - width / 2.0, screen.top() + 90.0));
        egui::Area::new(egui::Id::new("battle place menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.control)).corner_radius(8).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(width);
                // Where we are: "Token › Hostile › …".
                let crumbs = self.filling.as_ref().map(|f| {
                    let p = &all[f.which];
                    let mut c = vec![lang.tr(p.name)];
                    for s in p.slots {
                        if let Some(v) = f.get(*s) {
                            c.push(lang.tr(s.options()[v].1));
                        }
                    }
                    c.join(" › ")
                });
                ui.horizontal(|ui| {
                    ui.label(icons::icon(icons::PLUS_CIRCLE, 15.0, ws.accent));
                    if let Some(c) = &crumbs {
                        ui.label(RichText::new(c).size(12.5).color(ws.accent));
                    }
                    let hint = match &self.filling {
                        Some(f) => all[f.which].slots.iter().find(|s| f.get(**s).is_none()).map_or_else(String::new, |s| lang.tr(s.title())),
                        None => lang.tr("Place: token, tree, building, wall, blast, route… (options in any order)"),
                    };
                    let r = ui.add(egui::TextEdit::singleline(&mut self.query).frame(false).hint_text(hint).desired_width(ui.available_width()).id(egui::Id::new("place menu query")));
                    if self.focus || !r.has_focus() {
                        r.request_focus();
                        self.focus = false;
                    }
                    if r.changed() {
                        self.selected = 0;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, row) in rows.iter().enumerate() {
                        let (glyph, title, detail) = match row {
                            Row::Thing(f) => {
                                let p = &all[f.which];
                                let filled: Vec<String> = p.slots.iter().filter_map(|s| f.get(*s).map(|v| lang.tr(s.options()[v].1))).collect();
                                let open: Vec<String> = p.slots.iter().filter(|s| f.get(**s).is_none()).map(|s| lang.tr(s.title()).to_lowercase()).collect();
                                let mut d = filled.join(" · ");
                                if !open.is_empty() {
                                    d = if d.is_empty() { format!("{}…", open.join(", ")) } else { format!("{d} · {}…", open.join(", ")) };
                                }
                                (p.icon, lang.tr(p.name), d)
                            }
                            Row::Member(m) => (icons::USER_CIRCLE, members[*m].name.clone(), lang.tr_fmt("Token · {0}", &[&lang.tr(members[*m].side.noun())])),
                            Row::Asset(a) => match &library[*a].kind {
                                AssetKind::Token { side, size, .. } => (icons::BOOKMARK_SIMPLE, library[*a].name.clone(), format!("{} · {} · {}×{}", lang.tr("Library"), lang.tr(side.noun()), size[0], size[1])),
                                AssetKind::Picture { .. } => (icons::BOOKMARK_SIMPLE, library[*a].name.clone(), format!("{} · {}", lang.tr("Library"), lang.tr("Picture"))),
                            },
                            Row::Option(s, v) => (icons::CARET_RIGHT, lang.tr(s.options()[*v].1), String::new()),
                            Row::SearchApp => (icons::MAGNIFYING_GLASS, lang.tr("Search the app…"), lang.tr("Commands, characters, items, rules")),
                        };
                        let on = i == self.selected;
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
                        if on || resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, if on { ws.selection } else { ws.hover });
                        }
                        icons::paint(ui.painter(), egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 7.0), egui::vec2(16.0, 16.0)), glyph, 14.0, ws.muted);
                        let p = ui.painter();
                        p.text(rect.left_center() + egui::vec2(30.0, 0.0), egui::Align2::LEFT_CENTER, &title, egui::FontId::proportional(13.0), ws.text);
                        if !detail.is_empty() {
                            // A library entry keeps room for its ×.
                            let end = if matches!(row, Row::Asset(_)) { 32.0 } else { 8.0 };
                            p.text(rect.right_center() - egui::vec2(end, 0.0), egui::Align2::RIGHT_CENTER, &detail, egui::FontId::proportional(11.5), ws.muted);
                        }
                        if on && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        // A library entry: × takes it out (on its right end).
                        let mut dropped = false;
                        if let Row::Asset(a) = row {
                            if on || resp.hovered() {
                                let x = egui::Rect::from_center_size(rect.right_center() - egui::vec2(14.0, 0.0), egui::vec2(20.0, 20.0));
                                let xr = ui.interact(x, egui::Id::new(("place drop asset", library[*a].id)), Sense::click());
                                icons::paint(ui.painter(), x, icons::X, 11.0, if xr.hovered() { ws.text } else { ws.muted });
                                if xr.on_hover_text(lang.tr("Take it out of the library")).clicked() {
                                    drop_asset = Some(library[*a].id);
                                    dropped = true;
                                }
                            }
                        }
                        if resp.clicked() && !dropped {
                            pick = Some(i);
                        }
                    }
                    if rows.is_empty() {
                        ui.label(widgets::text(lang.tr("Nothing matches."), widgets::Role::Caption, ws.muted));
                    }
                });
                ui.add_space(2.0);
                ui.label(RichText::new(lang.tr("Enter: pick · Backspace: back · Esc: close")).size(11.0).color(ws.muted));
            });
        });
        if let Some(id) = drop_asset {
            return Some(Chosen::DropAsset(id));
        }
        let row = pick.and_then(|i| rows.into_iter().nth(i))?;
        let mut f = match row {
            Row::Asset(a) => {
                self.open = false;
                let x = library[a].clone();
                return Some(match &x.kind {
                    AssetKind::Token { side, domain, icon, .. } => Chosen::Token(TokenSpec { side: *side, domain: *domain, icon: *icon, member: None, asset: Some(x.clone()) }),
                    AssetKind::Picture { .. } => Chosen::Picture(x),
                });
            }
            Row::SearchApp => {
                self.open = false;
                return Some(Chosen::SearchApp(self.query.clone()));
            }
            Row::Member(m) => {
                self.open = false;
                let m = &members[m];
                // Its token as the library keeps it, when it does.
                let asset = library.iter().find(|a| a.member.as_deref() == Some(m.id.as_str())).cloned();
                return Some(Chosen::Token(TokenSpec { side: m.side, domain: m.domain, icon: m.icon, member: Some((m.id.clone(), m.name.clone())), asset }));
            }
            Row::Thing(f) => f,
            Row::Option(s, v) => {
                let mut f = self.filling.clone().expect("asking");
                f.set(s, v);
                // More options typed with it ("hos air").
                let words: Vec<&str> = self.query.split_whitespace().collect();
                let p = &all[f.which];
                fill_from(&mut f, p.slots, &words, lang);
                f
            }
        };
        self.query.clear();
        self.selected = 0;
        let p = &all[f.which];
        if p.slots.iter().any(|s| f.get(*s).is_none()) {
            self.filling = Some(f);
            return None;
        }
        self.open = false;
        let _ = &mut f;
        Some(match p.act {
            Act::Tool(t) => Chosen::Tool(t),
            Act::Template(t, k) => Chosen::Template(t, k),
            Act::Surface => Chosen::Surface(Surface::ALL[f.surface.unwrap_or(0)]),
            Act::Token => Chosen::Token(TokenSpec { side: Side::ALL[f.side.unwrap_or(3)], domain: Domain::ALL[f.domain.unwrap_or(0)], icon: Icon::ALL[f.icon.unwrap_or(0)], member: None, asset: None }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_match_starts_and_small_typos() {
        assert!(word_matches("hos", "Hostile"));
        assert!(word_matches("hostlie", "Hostile"), "two letters swapped");
        assert!(word_matches("deker", "Decker"), "one letter missing");
        assert!(!word_matches("dog", "Decker"));
        assert!(!word_matches("ab", "Armed"), "short words only match starts");
    }

    #[test]
    fn options_fill_in_any_order() {
        let lang = Language::default();
        let mut f = Filling::default();
        let left = fill_from(&mut f, TOKEN_SLOTS, &["ground", "decker", "hostlie"], &lang);
        assert!(left.is_empty());
        assert_eq!((f.side, f.domain, f.icon), (Some(1), Some(0), Some(4)));
        let mut f = Filling::default();
        fill_from(&mut f, TOKEN_SLOTS, &["armed"], &lang);
        assert_eq!((f.side, f.domain, f.icon), (None, None, Some(1)), "only what is what");
    }
}
