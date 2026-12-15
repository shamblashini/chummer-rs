//! Scenes: a campaign's boards (notes, text and pictures, like a
//! whiteboard) and battle scenes (a map with tokens). Both are a flat plane
//! of [`Object`]s; a battle scene adds a grid (1 square = 1.5 m by
//! default, world units are metres).
//!
//! A scene changes only through [`SceneCmd`]s, applied by
//! [`Scene::apply`], which checks what the author may do and returns the
//! commands that undo the change. Undo sends those back, so it only takes
//! back the author's own change, never someone else's made since.
//!
//! What players see is decided here too ([`Scene::player_sees`]): a scene
//! kept for the GM, objects marked hidden and the GM layer are never part
//! of a player's copy ([`Scene::for_players`]).

use serde::{Deserialize, Serialize};

use super::SceneId;
use crate::blob::BlobRef;

/// The most objects one scene holds.
pub const MAX_OBJECTS: usize = 20_000;
/// The longest text of one object, in characters.
pub const MAX_TEXT: usize = 20_000;
/// The most points of one drawn line.
pub const MAX_POINTS: usize = 20_000;
/// Coordinates stay within this many units of the origin (a city in
/// metres fits with room to spare).
pub const MAX_COORD: f64 = 1.0e8;

/// An object's id: random, unique within its scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub struct ObjectId(pub u64);

impl ObjectId {
    pub fn random() -> ObjectId {
        let b = super::random16();
        // Never 0 (reserved for "none" in the UI).
        ObjectId(u64::from_le_bytes(b[..8].try_into().expect("8 bytes")).max(1))
    }
}

/// What the scene is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SceneKind {
    /// Text, notes, pictures and arrows.
    #[default]
    Board,
    /// A battle map with a grid and tokens.
    Battle,
}

/// Who may see the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Visibility {
    /// The GM only.
    #[default]
    Gm,
    /// The GM and every player of the campaign.
    Players,
}

/// The layers, drawn in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum Layer {
    /// The map: background pictures and terrain.
    Map,
    /// Notes, text, pictures and drawings.
    #[default]
    Objects,
    /// Characters, NPCs, drones.
    Tokens,
    /// The GM's own notes and secrets: never sent to players.
    Gm,
}

impl Layer {
    pub const ALL: [Layer; 4] = [Layer::Map, Layer::Objects, Layer::Tokens, Layer::Gm];

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            Layer::Map => "Map",
            Layer::Objects => "Objects",
            Layer::Tokens => "Tokens",
            Layer::Gm => "GM only",
        }
    }
}

/// A colour, sRGB with alpha (not premultiplied).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba([r, g, b, 255])
    }
    pub const TRANSPARENT: Rgba = Rgba([0, 0, 0, 0]);
    pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
    /// The note colours the board offers.
    pub const NOTES: [Rgba; 6] = [Rgba::rgb(255, 230, 120), Rgba::rgb(255, 170, 160), Rgba::rgb(160, 220, 170), Rgba::rgb(150, 200, 255), Rgba::rgb(215, 180, 250), Rgba::rgb(235, 235, 235)];
}

/// A shape's outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ShapeKind {
    #[default]
    Rect,
    Ellipse,
}

/// The grid of a battle scene.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grid {
    pub kind: GridKind,
    /// One square, in metres (1.5 by default; the table may choose another).
    pub size: f64,
    /// Where a square's corner is.
    pub origin: [f64; 2],
    pub color: Rgba,
    pub snap: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Grid { kind: GridKind::None, size: 1.5, origin: [0.0, 0.0], color: Rgba([255, 255, 255, 40]), snap: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GridKind {
    #[default]
    None,
    Square,
    Hex,
}

/// One thing on the plane. `x`, `y` is its centre, `w`, `h` its size before
/// rotation (`rot`, radians, about the centre).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: ObjectId,
    #[serde(default)]
    pub layer: Layer,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub rot: f64,
    /// Cannot be moved or changed until unlocked.
    #[serde(default)]
    pub locked: bool,
    /// Seen by the GM only, wherever it is.
    #[serde(default)]
    pub hidden: bool,
    pub kind: Kind,
}

/// What an object is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Text on its own; `size` is the letter height in world units.
    Text { text: String, size: f64, color: Rgba },
    /// A sticky note: text on a coloured card.
    Note { text: String, color: Rgba },
    /// A picture, stretched to the object's size.
    Image { image: BlobRef },
    /// A rectangle or ellipse.
    Shape { shape: ShapeKind, stroke: Rgba, fill: Rgba, width: f64 },
    /// A drawn line or arrow. Points are relative to the centre, in the
    /// object's own (unscaled) frame: `w`, `h` scale them from `bw`, `bh`.
    Line { points: Vec<[f64; 2]>, color: Rgba, width: f64, arrow: bool },
    /// A token: a character, NPC, critter or drone.
    Token { label: String, color: Rgba, image: Option<BlobRef>, member: Option<String> },
}

impl Kind {
    /// English noun; goes through `lang.tr`.
    pub fn noun(&self) -> &'static str {
        match self {
            Kind::Text { .. } => "Text",
            Kind::Note { .. } => "Note",
            Kind::Image { .. } => "Picture",
            Kind::Shape { shape: ShapeKind::Rect, .. } => "Rectangle",
            Kind::Shape { shape: ShapeKind::Ellipse, .. } => "Ellipse",
            Kind::Line { arrow: true, .. } => "Arrow",
            Kind::Line { .. } => "Drawing",
            Kind::Token { .. } => "Token",
        }
    }

    /// The text it shows, if it has any.
    pub fn text(&self) -> Option<&str> {
        match self {
            Kind::Text { text, .. } | Kind::Note { text, .. } => Some(text),
            Kind::Token { label, .. } => Some(label),
            _ => None,
        }
    }

    /// The blobs it shows.
    pub fn blobs(&self) -> impl Iterator<Item = &BlobRef> {
        match self {
            Kind::Image { image } => Some(image),
            Kind::Token { image, .. } => image.as_ref(),
            _ => None,
        }
        .into_iter()
    }
}

impl Object {
    pub fn new(layer: Layer, x: f64, y: f64, w: f64, h: f64, kind: Kind) -> Object {
        Object { id: ObjectId::random(), layer, x, y, w, h, rot: 0.0, locked: false, hidden: false, kind }
    }

    /// The axis-aligned bounds (min x, min y, max x, max y), rotation included.
    pub fn bounds(&self) -> [f64; 4] {
        let (s, c) = self.rot.sin_cos();
        let (hw, hh) = (self.w.abs() / 2.0, self.h.abs() / 2.0);
        let ex = (hw * c).abs() + (hh * s).abs();
        let ey = (hw * s).abs() + (hh * c).abs();
        [self.x - ex, self.y - ey, self.x + ex, self.y + ey]
    }

    fn check(&self) -> Result<(), SceneError> {
        let nums = [self.x, self.y, self.w, self.h, self.rot];
        if nums.iter().any(|v| !v.is_finite() || v.abs() > MAX_COORD) {
            return Err(SceneError::BadNumber);
        }
        let ok = match &self.kind {
            Kind::Text { text, size, .. } => text.chars().count() <= MAX_TEXT && size.is_finite() && *size > 0.0,
            Kind::Note { text, .. } => text.chars().count() <= MAX_TEXT,
            Kind::Token { label, .. } => label.chars().count() <= 200,
            Kind::Image { image } => image.id.is_valid(),
            Kind::Shape { width, .. } => width.is_finite() && *width >= 0.0,
            Kind::Line { points, width, .. } => points.len() <= MAX_POINTS && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD) && width.is_finite() && *width >= 0.0,
        };
        let token_ok = !matches!(&self.kind, Kind::Token { image: Some(i), .. } if !i.id.is_valid());
        if ok && token_ok {
            Ok(())
        } else {
            Err(SceneError::TooBig)
        }
    }
}

/// The scene's settings a [`SceneCmd::SetMeta`] changes (`None`: as is).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Meta {
    pub name: Option<String>,
    pub visibility: Option<Visibility>,
    pub players_edit: Option<bool>,
    pub grid: Option<Grid>,
}

/// A change to a scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SceneCmd {
    /// Put an object in, at `index` of the drawing order (on top when
    /// `None` or past the end).
    Add { object: Object, index: Option<usize> },
    /// Take objects out.
    Remove { ids: Vec<ObjectId> },
    /// Replace an object (same id) with a changed copy.
    Replace { object: Object },
    /// Move objects.
    Translate { ids: Vec<ObjectId>, dx: f64, dy: f64 },
    /// Move an object in the drawing order.
    Reorder { id: ObjectId, index: usize },
    /// Rename, share, grid: the GM's.
    SetMeta(Meta),
}

/// Who makes a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    Gm,
    Player,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SceneError {
    #[error("Only the GM can change this")]
    GmOnly,
    #[error("The GM has not let players edit this board")]
    ReadOnly,
    #[error("It is locked")]
    Locked,
    #[error("It is no longer there")]
    Missing,
    #[error("Something with this id is there already")]
    Duplicate,
    #[error("A position or size is not a number")]
    BadNumber,
    #[error("Too large")]
    TooBig,
}

/// A board or battle scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub id: SceneId,
    pub name: String,
    pub kind: SceneKind,
    pub visibility: Visibility,
    /// Players may add and change objects (not hidden or GM ones).
    pub players_edit: bool,
    pub grid: Grid,
    /// In drawing order within each layer.
    pub objects: Vec<Object>,
    /// Changes applied: a scene's version.
    pub version: u64,
}

impl Default for Scene {
    fn default() -> Self {
        Scene { id: SceneId::random(), name: String::new(), kind: SceneKind::Board, visibility: Visibility::Gm, players_edit: false, grid: Grid::default(), objects: Vec::new(), version: 0 }
    }
}

impl Scene {
    pub fn new(name: impl Into<String>, kind: SceneKind) -> Scene {
        let grid = match kind {
            SceneKind::Board => Grid::default(),
            SceneKind::Battle => Grid { kind: GridKind::Square, ..Grid::default() },
        };
        Scene { name: name.into(), kind, grid, ..Scene::default() }
    }

    pub fn get(&self, id: ObjectId) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    fn index(&self, id: ObjectId) -> Option<usize> {
        self.objects.iter().position(|o| o.id == id)
    }

    /// Whether players are sent this object (in a scene they see).
    pub fn player_sees(o: &Object) -> bool {
        !o.hidden && o.layer != Layer::Gm
    }

    /// The scene as a player gets it: `None` when it is the GM's alone.
    pub fn for_players(&self) -> Option<Scene> {
        (self.visibility == Visibility::Players).then(|| Scene { objects: self.objects.iter().filter(|o| Scene::player_sees(o)).cloned().collect(), ..self.clone() })
    }

    /// The objects in drawing order: by layer, then as listed.
    pub fn drawing_order(&self) -> Vec<&Object> {
        let mut v: Vec<&Object> = self.objects.iter().collect();
        v.sort_by_key(|o| o.layer);
        v
    }

    /// The pictures the scene shows.
    pub fn blobs(&self) -> Vec<&BlobRef> {
        self.objects.iter().flat_map(|o| o.kind.blobs()).collect()
    }

    /// May `who` change this object (as it is now)?
    fn may_touch(&self, who: Author, o: &Object) -> Result<(), SceneError> {
        match who {
            Author::Gm => Ok(()),
            Author::Player if self.visibility != Visibility::Players || !Scene::player_sees(o) => Err(SceneError::GmOnly),
            Author::Player if !self.players_edit => Err(SceneError::ReadOnly),
            Author::Player if o.locked => Err(SceneError::Locked),
            Author::Player => Ok(()),
        }
    }

    /// Apply `cmd` by `who`. Returns the commands that undo it (to be
    /// applied in order), or why it was refused (the scene is unchanged).
    pub fn apply(&mut self, cmd: &SceneCmd, who: Author) -> Result<Vec<SceneCmd>, SceneError> {
        let undo = self.apply_inner(cmd, who)?;
        self.version += 1;
        Ok(undo)
    }

    fn apply_inner(&mut self, cmd: &SceneCmd, who: Author) -> Result<Vec<SceneCmd>, SceneError> {
        match cmd {
            SceneCmd::Add { object, index } => {
                object.check()?;
                self.may_touch(who, object)?;
                if self.objects.len() >= MAX_OBJECTS {
                    return Err(SceneError::TooBig);
                }
                if object.id.0 == 0 || self.index(object.id).is_some() {
                    return Err(SceneError::Duplicate);
                }
                let at = index.unwrap_or(usize::MAX).min(self.objects.len());
                self.objects.insert(at, object.clone());
                Ok(vec![SceneCmd::Remove { ids: vec![object.id] }])
            }
            SceneCmd::Remove { ids } => {
                let mut found: Vec<usize> = Vec::new();
                for id in ids {
                    let i = self.index(*id).ok_or(SceneError::Missing)?;
                    self.may_touch(who, &self.objects[i])?;
                    if !found.contains(&i) {
                        found.push(i);
                    }
                }
                found.sort_unstable();
                // Undo puts them back lowest first, each at its old place.
                let undo = found.iter().map(|&i| SceneCmd::Add { object: self.objects[i].clone(), index: Some(i) }).collect();
                for &i in found.iter().rev() {
                    self.objects.remove(i);
                }
                Ok(undo)
            }
            SceneCmd::Replace { object } => {
                object.check()?;
                let i = self.index(object.id).ok_or(SceneError::Missing)?;
                let old = &self.objects[i];
                // Locking and unlocking is the GM's; a player's copy must
                // stay one players see.
                if who == Author::Player && (old.locked != object.locked) {
                    return Err(SceneError::GmOnly);
                }
                self.may_touch(who, old)?;
                self.may_touch(who, object)?;
                let old = std::mem::replace(&mut self.objects[i], object.clone());
                Ok(vec![SceneCmd::Replace { object: old }])
            }
            SceneCmd::Translate { ids, dx, dy } => {
                if !dx.is_finite() || !dy.is_finite() {
                    return Err(SceneError::BadNumber);
                }
                let mut at = Vec::new();
                for id in ids {
                    let i = self.index(*id).ok_or(SceneError::Missing)?;
                    let o = &self.objects[i];
                    self.may_touch(who, o)?;
                    if o.locked {
                        return Err(SceneError::Locked);
                    }
                    if (o.x + dx).abs() > MAX_COORD || (o.y + dy).abs() > MAX_COORD {
                        return Err(SceneError::BadNumber);
                    }
                    if !at.contains(&i) {
                        at.push(i);
                    }
                }
                for i in at {
                    self.objects[i].x += dx;
                    self.objects[i].y += dy;
                }
                Ok(vec![SceneCmd::Translate { ids: ids.clone(), dx: -dx, dy: -dy }])
            }
            SceneCmd::Reorder { id, index } => {
                let i = self.index(*id).ok_or(SceneError::Missing)?;
                self.may_touch(who, &self.objects[i])?;
                let o = self.objects.remove(i);
                let to = (*index).min(self.objects.len());
                self.objects.insert(to, o);
                Ok(vec![SceneCmd::Reorder { id: *id, index: i }])
            }
            SceneCmd::SetMeta(m) => {
                if who != Author::Gm {
                    return Err(SceneError::GmOnly);
                }
                if let Some(g) = &m.grid {
                    if !(g.size.is_finite() && g.size > 0.0 && g.size < 1.0e6) || g.origin.iter().any(|v| !v.is_finite() || v.abs() > MAX_COORD) {
                        return Err(SceneError::BadNumber);
                    }
                }
                if m.name.as_ref().is_some_and(|n| n.chars().count() > 200) {
                    return Err(SceneError::TooBig);
                }
                let old = Meta {
                    name: m.name.as_ref().map(|_| self.name.clone()),
                    visibility: m.visibility.map(|_| self.visibility),
                    players_edit: m.players_edit.map(|_| self.players_edit),
                    grid: m.grid.map(|_| self.grid),
                };
                if let Some(n) = &m.name {
                    self.name.clone_from(n);
                }
                if let Some(v) = m.visibility {
                    self.visibility = v;
                }
                if let Some(e) = m.players_edit {
                    self.players_edit = e;
                }
                if let Some(g) = m.grid {
                    self.grid = g;
                }
                Ok(vec![SceneCmd::SetMeta(old)])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Object {
        Object::new(Layer::Objects, 0.0, 0.0, 200.0, 200.0, Kind::Note { text: text.into(), color: Rgba::NOTES[0] })
    }

    fn undo(s: &mut Scene, cmds: Vec<SceneCmd>) {
        for c in cmds {
            s.apply(&c, Author::Gm).unwrap();
        }
    }

    #[test]
    fn every_change_is_undone_by_what_it_returns() {
        let mut s = Scene::new("Clues", SceneKind::Board);
        let (a, b, c) = (note("a"), note("b"), note("c"));
        for o in [&a, &b, &c] {
            s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).unwrap();
        }
        let start = s.objects.clone();
        let mut moved = b.clone();
        moved.x = 50.0;
        for cmd in [
            SceneCmd::Remove { ids: vec![a.id, c.id] },
            SceneCmd::Replace { object: moved },
            SceneCmd::Translate { ids: vec![a.id, b.id], dx: 3.5, dy: -2.0 },
            SceneCmd::Reorder { id: c.id, index: 0 },
        ] {
            let u = s.apply(&cmd, Author::Gm).unwrap();
            assert_ne!(s.objects, start, "{cmd:?} changed nothing");
            undo(&mut s, u);
            assert_eq!(s.objects, start, "{cmd:?} was not undone");
        }
        let u = s.apply(&SceneCmd::SetMeta(Meta { name: Some("Leads".into()), visibility: Some(Visibility::Players), ..Default::default() }), Author::Gm).unwrap();
        undo(&mut s, u);
        assert_eq!((s.name.as_str(), s.visibility), ("Clues", Visibility::Gm));
    }

    #[test]
    fn undo_leaves_other_peoples_changes() {
        let mut s = Scene::new("Board", SceneKind::Board);
        let (a, b) = (note("mine"), note("theirs"));
        let mine = s.apply(&SceneCmd::Add { object: a.clone(), index: None }, Author::Gm).unwrap();
        s.apply(&SceneCmd::Add { object: b.clone(), index: None }, Author::Gm).unwrap();
        undo(&mut s, mine);
        assert_eq!(s.objects.len(), 1);
        assert_eq!(s.objects[0].id, b.id);
    }

    #[test]
    fn players_see_and_change_only_what_the_gm_shares() {
        let mut s = Scene::new("Board", SceneKind::Board);
        let open = note("open");
        let mut secret = note("secret");
        secret.hidden = true;
        let mut gm = note("gm");
        gm.layer = Layer::Gm;
        for o in [&open, &secret, &gm] {
            s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).unwrap();
        }
        assert!(s.for_players().is_none(), "a GM board is sent to nobody");
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player), Err(SceneError::GmOnly));
        s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Players), ..Default::default() }), Author::Gm).unwrap();
        let seen = s.for_players().unwrap();
        assert_eq!(seen.objects.iter().map(|o| o.id).collect::<Vec<_>>(), vec![open.id]);
        // Shared but read-only.
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player), Err(SceneError::ReadOnly));
        s.apply(&SceneCmd::SetMeta(Meta { players_edit: Some(true), ..Default::default() }), Author::Gm).unwrap();
        s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player).unwrap();
        // Never the hidden or GM ones, never making one hidden, never the settings.
        assert_eq!(s.apply(&SceneCmd::Remove { ids: vec![secret.id] }, Author::Player), Err(SceneError::GmOnly));
        assert_eq!(s.apply(&SceneCmd::Remove { ids: vec![gm.id] }, Author::Player), Err(SceneError::GmOnly));
        let mut hide = s.get(open.id).unwrap().clone();
        hide.hidden = true;
        assert_eq!(s.apply(&SceneCmd::Replace { object: hide }, Author::Player), Err(SceneError::GmOnly));
        assert_eq!(s.apply(&SceneCmd::SetMeta(Meta { name: Some("x".into()), ..Default::default() }), Author::Player), Err(SceneError::GmOnly));
        let mut lock = s.get(open.id).unwrap().clone();
        lock.locked = true;
        s.apply(&SceneCmd::Replace { object: lock }, Author::Gm).unwrap();
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player), Err(SceneError::Locked));
    }

    #[test]
    fn bad_numbers_and_duplicates_are_refused() {
        let mut s = Scene::new("Board", SceneKind::Board);
        let a = note("a");
        s.apply(&SceneCmd::Add { object: a.clone(), index: None }, Author::Gm).unwrap();
        assert_eq!(s.apply(&SceneCmd::Add { object: a.clone(), index: None }, Author::Gm), Err(SceneError::Duplicate));
        let mut nan = note("n");
        nan.x = f64::NAN;
        assert_eq!(s.apply(&SceneCmd::Add { object: nan, index: None }, Author::Gm), Err(SceneError::BadNumber));
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![a.id], dx: f64::INFINITY, dy: 0.0 }, Author::Gm), Err(SceneError::BadNumber));
        let v = s.version;
        let _ = s.apply(&SceneCmd::Remove { ids: vec![ObjectId(7)] }, Author::Gm);
        assert_eq!(s.version, v, "a refused change is no change");
    }

    #[test]
    fn scenes_round_trip_through_json() {
        let mut s = Scene::new("Map", SceneKind::Battle);
        s.apply(&SceneCmd::Add { object: Object::new(Layer::Tokens, 1.5, 3.0, 1.5, 1.5, Kind::Token { label: "Munin".into(), color: Rgba::rgb(200, 50, 50), image: None, member: None }), index: None }, Author::Gm).unwrap();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Scene>(&json).unwrap(), s);
    }
}
