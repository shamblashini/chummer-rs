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
//! kept for the GM is sent to no player, one shared with chosen players to
//! them only ([`Scene::seen_by`]), and hidden objects are never part of a
//! player's copy ([`Scene::for_member`]).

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
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Visibility {
    /// The GM only.
    #[default]
    Gm,
    /// The GM and every player of the campaign.
    Players,
    /// The GM and these players (member keys, 64 hex digits).
    Members(Vec<String>),
}

impl Visibility {
    /// Whether the player with member key `me` (hex) sees the scene.
    pub fn shows(&self, me: &str) -> bool {
        match self {
            Visibility::Gm => false,
            Visibility::Players => true,
            Visibility::Members(m) => m.iter().any(|k| k == me),
        }
    }

    /// Whether any player may see it.
    pub fn shared(&self) -> bool {
        match self {
            Visibility::Gm => false,
            Visibility::Players => true,
            Visibility::Members(m) => !m.is_empty(),
        }
    }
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
    /// Old data only: what was on the GM layer is a hidden object now
    /// ([`Object::migrate`]); never sent to players.
    Gm,
}

impl Layer {
    /// The layers one can put things on.
    pub const ALL: [Layer; 3] = [Layer::Map, Layer::Objects, Layer::Tokens];

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            Layer::Map => "Map",
            Layer::Objects => "Objects",
            Layer::Tokens => "Tokens",
            Layer::Gm => "Objects",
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
    /// Hidden from players: the GM's alone, wherever it is.
    #[serde(default)]
    pub hidden: bool,
    /// The step of a plan it belongs to (0: not part of one, always shown).
    #[serde(default)]
    pub step: u32,
    /// The player it belongs to (their device id, hex): one they placed, or
    /// their character's token. They may move and change it.
    #[serde(default)]
    pub owner: Option<String>,
    pub kind: Kind,
}

/// What an object is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Text on its own; `size` is the letter height in world units.
    Text { text: String, size: f64, color: Rgba },
    /// A text box: text in a frame (`color` its border; transparent: the
    /// theme's).
    Note { text: String, color: Rgba },
    /// A picture, stretched to the object's size.
    Image { image: BlobRef },
    /// A rectangle or ellipse.
    Shape { shape: ShapeKind, stroke: Rgba, fill: Rgba, width: f64 },
    /// A drawn line or arrow. Points are relative to the centre, in world
    /// units; `w`, `h` are their extent (resizing scales the points).
    Line { points: Vec<[f64; 2]>, color: Rgba, width: f64, arrow: bool },
    /// A token: a character, NPC, critter or drone, drawn as a tactical
    /// symbol: the side is its colour, the domain its frame, the icon what
    /// it is.
    Token {
        label: String,
        color: Rgba,
        image: Option<BlobRef>,
        member: Option<String>,
        #[serde(default)]
        side: Side,
        #[serde(default)]
        domain: Domain,
        #[serde(default)]
        icon: Icon,
        /// The tactical symbol, or the picture in a circle or square.
        #[serde(default)]
        look: TokenLook,
        /// How far it walks in a combat turn, in metres (its character's
        /// Agility × 2; 0: not known). It runs twice as far.
        #[serde(default)]
        walk: f32,
        /// How far it has moved in combat turn `moved_turn`.
        #[serde(default)]
        moved: f32,
        #[serde(default)]
        moved_turn: u32,
        /// Its last move's way, corner by corner (where it went from, then
        /// on to where it is): others' views follow it.
        #[serde(default)]
        path: Vec<[f64; 2]>,
        /// Its state in a fight (aim, cover, recoil...).
        #[serde(default)]
        state: crate::combat::TokenState,
        /// The vehicle or drone it is (a guid on its character's sheet).
        #[serde(default)]
        vehicle: Option<String>,
    },
    /// A point of interest: a marker and its label, the same size on
    /// screen at every zoom.
    Pin { label: String, color: Rgba },
    /// An area of effect: `points` are its origin and where it reaches,
    /// relative to the centre (a blast's centre and edge; a cone's tip and
    /// the middle of its far side; a line's ends).
    Template {
        shape: TemplateShape,
        points: [[f64; 2]; 2],
        color: Rgba,
        /// A blast's damage and how it falls off (grenades, rockets).
        #[serde(default)]
        blast: Option<Blast>,
        /// What it is (its colour, and stripes when it hurts).
        #[serde(default)]
        kind: TemplateKind,
        /// Its label ("STUNBALL F5"); empty: the kind's name.
        #[serde(default)]
        label: String,
    },
    /// A planned route: waypoints relative to the centre, drawn with each
    /// leg's length (drones, a run across the roof).
    Path { points: Vec<[f64; 2]>, color: Rgba },
    /// A measurement left on the map: its two ends, relative to the
    /// centre, drawn with the distance between them.
    Measure { points: [[f64; 2]; 2] },
    /// A building drawn on a battle map: its outline (relative to the
    /// centre, metres) and its floors (the roof's colour).
    Building { points: Vec<[f64; 2]>, floors: f64 },
    /// A wall, fence or hedge along a line, `thick` metres.
    Barrier {
        points: Vec<[f64; 2]>,
        kind: BarrierKind,
        thick: f64,
        /// What it is made of, for shots through it (none: as its kind is).
        #[serde(default)]
        material: Option<crate::combat::tactics::Material>,
    },
    /// A door or window across a wall: `w` wide, along the object's `rot`.
    Opening { kind: OpeningKind },
    /// A tree or a bush: its crown fills the object's size.
    Tree { bush: bool },
    /// A surface: paving, grass, gravel, water, rubble (an outline).
    Area { points: Vec<[f64; 2]>, surface: Surface },
    /// A Matrix or PAN link between two points.
    Link { points: [[f64; 2]; 2] },
    /// Something pinned from the app (an item, a knowledge base entry, a
    /// rule): its title, key facts and text as they were when pinned,
    /// and where it came from (`link`, e.g. `kb:<key>`).
    Card { title: String, stats: Vec<String>, text: String, link: String },
}

/// What a [`Kind::Barrier`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BarrierKind {
    /// Hard cover.
    #[default]
    Wall,
    /// Blocks movement, not sight.
    Fence,
    /// Blocks sight, soft cover.
    Hedge,
}

impl BarrierKind {
    pub const ALL: [BarrierKind; 3] = [BarrierKind::Wall, BarrierKind::Fence, BarrierKind::Hedge];
    pub fn noun(self) -> &'static str {
        match self {
            BarrierKind::Wall => "Wall",
            BarrierKind::Fence => "Fence",
            BarrierKind::Hedge => "Hedge",
        }
    }
    /// What it is made of, unless set (SR5 p. 197).
    pub fn material(self) -> crate::combat::tactics::Material {
        match self {
            BarrierKind::Wall => crate::combat::tactics::Material::Structural,
            BarrierKind::Fence => crate::combat::tactics::Material::Fragile,
            BarrierKind::Hedge => crate::combat::tactics::Material::Cheap,
        }
    }

    /// Does it block a line of sight?
    pub fn blocks_sight(self) -> bool {
        !matches!(self, BarrierKind::Fence)
    }
}

/// What a [`Kind::Opening`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OpeningKind {
    #[default]
    Door,
    Window,
}

/// What a [`Kind::Area`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Surface {
    #[default]
    Paved,
    Grass,
    Gravel,
    Water,
    Rubble,
}

impl Surface {
    pub const ALL: [Surface; 5] = [Surface::Paved, Surface::Grass, Surface::Gravel, Surface::Water, Surface::Rubble];
    pub fn noun(self) -> &'static str {
        match self {
            Surface::Paved => "Paved",
            Surface::Grass => "Grass",
            Surface::Gravel => "Gravel",
            Surface::Water => "Water",
            Surface::Rubble => "Rubble",
        }
    }
}

/// A blast's Damage Value at its centre and its fall-off: `per_m` less a
/// metre out, or the same over a fixed `radius`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Blast {
    /// What it is ("Grenade: Fragmentation").
    pub name: String,
    pub dv: i32,
    /// "P" or "S" (and any flag, "P(f)").
    pub kind: String,
    pub per_m: f64,
    pub radius: Option<f64>,
}

impl Blast {
    /// Read from a damage text: "18P(f) (-1/m)", "10S (10m Radius)".
    pub fn parse(name: &str, damage: &str) -> Option<Blast> {
        let dv: i32 = damage.trim().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()?;
        let after = damage.trim().trim_start_matches(|c: char| c.is_ascii_digit());
        let kind: String = after.split_whitespace().next().unwrap_or("").to_owned();
        let per_m = damage.find("/m)").and_then(|end| damage[..end].rfind('(').map(|start| &damage[start + 1..end])).and_then(|s| s.trim().trim_start_matches('-').parse::<f64>().ok());
        let radius = damage.find("m Radius").and_then(|end| damage[..end].rfind('(').map(|start| &damage[start + 1..end])).and_then(|s| s.trim().parse::<f64>().ok());
        (per_m.is_some() || radius.is_some()).then(|| Blast { name: name.to_owned(), dv, kind, per_m: per_m.unwrap_or(0.0), radius })
    }

    /// How far it reaches (where the DV falls to 0, or its radius).
    pub fn reach(&self) -> f64 {
        match self.radius {
            Some(r) => r,
            None if self.per_m > 0.0 => self.dv as f64 / self.per_m,
            None => 0.0,
        }
    }

    /// The DV `d` metres out.
    pub fn dv_at(&self, d: f64) -> i32 {
        match self.radius {
            Some(r) if d <= r => self.dv,
            Some(_) => 0,
            None => (self.dv as f64 - self.per_m * d.floor()).max(0.0) as i32,
        }
    }
}

/// The shape of a [`Kind::Template`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TemplateShape {
    /// A blast: everything within the radius.
    Circle,
    /// A cone, `angle` degrees wide.
    Cone { angle: f64 },
    /// A strip `width` wide.
    Line { width: f64 },
}

impl TemplateShape {
    /// English; goes through `lang.tr`.
    pub fn noun(self) -> &'static str {
        match self {
            TemplateShape::Circle => "Blast",
            TemplateShape::Cone { .. } => "Cone",
            TemplateShape::Line { .. } => "Line",
        }
    }
}

/// A thing the GM keeps in the campaign's library to place again: a
/// token as it was set up (its picture, look, size), or a picture. A
/// character's token is kept by its member and updated as it changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: u64,
    pub name: String,
    /// The campaign member whose token it is.
    #[serde(default)]
    pub member: Option<String>,
    pub kind: AssetKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AssetKind {
    Token {
        side: Side,
        domain: Domain,
        icon: Icon,
        look: TokenLook,
        color: Rgba,
        image: Option<BlobRef>,
        /// Squares across and down.
        size: [u8; 2],
        /// The vehicle or drone it is, on its character's sheet.
        #[serde(default)]
        vehicle: Option<String>,
    },
    Picture { image: BlobRef, w: f64, h: f64 },
}

impl Asset {
    /// The library entry for token or picture `o` on a map with squares
    /// of `square` metres (`None` for anything else).
    pub fn of(o: &Object, square: f64, id: u64) -> Option<Asset> {
        let sq = square.max(0.5);
        let squares = |v: f64| ((v / 0.92) / sq).round().clamp(1.0, 12.0) as u8;
        match &o.kind {
            Kind::Token { label, color, image, member, side, domain, icon, look, vehicle, .. } => Some(Asset {
                id,
                name: if label.trim().is_empty() { icon.noun().to_owned() } else { label.clone() },
                member: member.clone(),
                kind: AssetKind::Token { side: *side, domain: *domain, icon: *icon, look: *look, color: *color, image: image.clone(), size: [squares(o.w), squares(o.h)], vehicle: vehicle.clone() },
            }),
            Kind::Image { image } => Some(Asset { id, name: "Picture".to_owned(), member: None, kind: AssetKind::Picture { image: image.clone(), w: o.w, h: o.h } }),
            _ => None,
        }
    }

    /// The same thing as the library has it (its id and name aside).
    pub fn same_as(&self, other: &Asset) -> bool {
        self.kind == other.kind && self.member == other.member
    }

    /// Whose token this is, when it is someone's: the member and, for one
    /// of their drones or vehicles, its guid. One prototype per identity.
    pub fn identity(&self) -> Option<(String, Option<String>)> {
        let m = self.member.clone()?;
        let v = match &self.kind {
            AssetKind::Token { vehicle, .. } => vehicle.clone(),
            AssetKind::Picture { .. } => return None,
        };
        Some((m, v))
    }

    /// Token `o` made to look as this prototype has it (picture, look,
    /// colour, size on a map of `square` metres), its centre kept.
    pub fn apply_to(&self, o: &mut Object, square: f64) {
        let AssetKind::Token { look: lk, color: cl, image: im, size, .. } = &self.kind else { return };
        let sq = square.max(0.5);
        o.w = f64::from(size[0].max(1)) * sq * 0.92;
        o.h = f64::from(size[1].max(1)) * sq * 0.92;
        if let Kind::Token { look, color, image, .. } = &mut o.kind {
            *look = *lk;
            *color = *cl;
            *image = im.clone();
        }
    }
}

/// Whose token `o` is: (member, its drone or vehicle), when it is a
/// character's (see [`Asset::identity`]).
pub fn token_identity(o: &Object) -> Option<(String, Option<String>)> {
    match &o.kind {
        Kind::Token { member: Some(m), vehicle, .. } => Some((m.clone(), vehicle.clone())),
        _ => None,
    }
}

/// Whose a token is: shown by its colour only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Side {
    /// The team, their drones, spirits and contacts.
    Friend,
    /// Anyone actively against them.
    Hostile,
    /// Bystanders, civilians.
    Neutral,
    /// Not identified yet.
    #[default]
    Unknown,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Friend, Side::Hostile, Side::Neutral, Side::Unknown];

    /// English; goes through `lang.tr`.
    pub fn noun(self) -> &'static str {
        match self {
            Side::Friend => "Friend",
            Side::Hostile => "Hostile",
            Side::Neutral => "Neutral",
            Side::Unknown => "Unknown",
        }
    }
}

/// Where a token is: shown by its frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Domain {
    #[default]
    Ground,
    /// Flying: the frame is open at the bottom.
    Air,
    /// On the astral plane: a dashed frame.
    Astral,
    /// In the Matrix: a dotted frame.
    Matrix,
}

impl Domain {
    pub const ALL: [Domain; 4] = [Domain::Ground, Domain::Air, Domain::Astral, Domain::Matrix];

    pub fn noun(self) -> &'static str {
        match self {
            Domain::Ground => "Ground",
            Domain::Air => "Air",
            Domain::Astral => "Astral",
            Domain::Matrix => "Matrix",
        }
    }
}

/// How a token is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TokenLook {
    /// The tactical symbol: side, frame and icon.
    #[default]
    Symbol,
    /// Its picture in a circle, ringed in its side's colour.
    Round,
    /// Its picture in a square.
    Square,
}

impl TokenLook {
    pub const ALL: [TokenLook; 3] = [TokenLook::Symbol, TokenLook::Round, TokenLook::Square];
    /// English; goes through `lang.tr`.
    pub fn noun(self) -> &'static str {
        match self {
            TokenLook::Symbol => "Symbol",
            TokenLook::Round => "Round picture",
            TokenLook::Square => "Square picture",
        }
    }
}

/// What a token is: the icon in its frame (none: just a contact).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Icon {
    #[default]
    Contact,
    Armed,
    Security,
    Awakened,
    Decker,
    Vehicle,
    Drone,
    Spirit,
    Critter,
}

impl Icon {
    pub const ALL: [Icon; 9] = [Icon::Contact, Icon::Armed, Icon::Security, Icon::Awakened, Icon::Decker, Icon::Vehicle, Icon::Drone, Icon::Spirit, Icon::Critter];

    pub fn noun(self) -> &'static str {
        match self {
            Icon::Contact => "Contact",
            Icon::Armed => "Armed",
            Icon::Security => "Security",
            Icon::Awakened => "Awakened",
            Icon::Decker => "Decker",
            Icon::Vehicle => "Vehicle",
            Icon::Drone => "Drone",
            Icon::Spirit => "Spirit",
            Icon::Critter => "Critter",
        }
    }
}

/// What an area template is: its colour, and stripes for what hurts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TemplateKind {
    /// Any area.
    #[default]
    Area,
    /// Explosives: grenades, rockets (a blast's DV falls off with distance).
    Blast,
    /// A missile or drone strike, with its scatter.
    Strike,
    /// A spell's area.
    Spell,
    /// A sensor's range.
    Sensor,
    Smoke,
    ThermalSmoke,
    Fire,
    Gas,
    /// Matrix noise.
    Noise,
    /// A shotgun's spread (a cone).
    Cone,
    /// A flamethrower (a cone that burns).
    Flamer,
    /// A camera's view (a cone).
    Camera,
    /// A kill zone, cordon or minefield (a strip).
    Zone,
    /// A ward (a line).
    Ward,
    /// A laser tripwire (a line).
    Laser,
    /// Monowire (a line).
    Wire,
}

impl TemplateKind {
    /// The kinds a shape can be.
    pub fn for_shape(shape: TemplateShape) -> &'static [TemplateKind] {
        use TemplateKind::*;
        match shape {
            TemplateShape::Circle => &[Area, Blast, Strike, Spell, Sensor, Smoke, ThermalSmoke, Fire, Gas, Noise],
            TemplateShape::Cone { .. } => &[Cone, Flamer, Camera],
            TemplateShape::Line { .. } => &[Zone, Ward, Laser, Wire],
        }
    }

    /// English; goes through `lang.tr`.
    pub fn noun(self) -> &'static str {
        use TemplateKind::*;
        match self {
            Area => "Area",
            Blast => "Blast",
            Strike => "Strike",
            Spell => "Spell",
            Sensor => "Sensor",
            Smoke => "Smoke",
            ThermalSmoke => "Thermal smoke",
            Fire => "Fire",
            Gas => "Gas",
            Noise => "Matrix noise",
            Cone => "Cone",
            Flamer => "Flamer",
            Camera => "Camera",
            Zone => "Zone",
            Ward => "Ward",
            Laser => "Laser",
            Wire => "Monowire",
        }
    }

    /// Does it do damage (drawn with stripes)?
    pub fn hurts(self) -> bool {
        use TemplateKind::*;
        matches!(self, Blast | Strike | Fire | Gas | Flamer | Zone)
    }

    /// A line, not an area (wards, lasers, monowire).
    pub fn is_line(self) -> bool {
        matches!(self, TemplateKind::Ward | TemplateKind::Laser | TemplateKind::Wire)
    }
}

/// Fog of war: the grid squares players see; everything else is dark to
/// them, and what lies wholly in the dark (but the map) is not sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Fog {
    pub enabled: bool,
    pub revealed: std::collections::BTreeSet<[i32; 2]>,
}

/// The most revealed squares a scene keeps.
pub const MAX_FOG: usize = 2_000_000;

impl Kind {
    /// English noun; goes through `lang.tr`.
    pub fn noun(&self) -> &'static str {
        match self {
            Kind::Text { .. } => "Text",
            Kind::Note { .. } => "Text box",
            Kind::Image { .. } => "Picture",
            Kind::Shape { shape: ShapeKind::Rect, .. } => "Rectangle",
            Kind::Shape { shape: ShapeKind::Ellipse, .. } => "Ellipse",
            Kind::Line { arrow: true, .. } => "Arrow",
            Kind::Line { .. } => "Drawing",
            Kind::Token { .. } => "Token",
            Kind::Template { blast: Some(_), .. } => "Blast",
            Kind::Template { kind, .. } => kind.noun(),
            Kind::Path { .. } => "Route",
            Kind::Measure { .. } => "Measurement",
            Kind::Building { .. } => "Building",
            Kind::Barrier { kind, .. } => kind.noun(),
            Kind::Opening { kind: OpeningKind::Door } => "Door",
            Kind::Opening { kind: OpeningKind::Window } => "Window",
            Kind::Tree { bush: false } => "Tree",
            Kind::Tree { bush: true } => "Bush",
            Kind::Area { surface, .. } => surface.noun(),
            Kind::Link { .. } => "Link",
            Kind::Pin { .. } => "Pin",
            Kind::Card { .. } => "Card",
        }
    }

    /// The text it shows, if it has any.
    pub fn text(&self) -> Option<&str> {
        match self {
            Kind::Text { text, .. } | Kind::Note { text, .. } => Some(text),
            Kind::Token { label, .. } | Kind::Pin { label, .. } | Kind::Card { title: label, .. } => Some(label),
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
    /// Old data: an object on the GM layer becomes a hidden one on Objects
    /// (one way to keep a thing from the players).
    pub fn migrate(&mut self) {
        if self.layer == Layer::Gm {
            self.layer = Layer::Objects;
            self.hidden = true;
        }
    }

    /// [`Object::migrate`]d.
    pub fn migrated(mut self) -> Object {
        self.migrate();
        self
    }

    pub fn new(layer: Layer, x: f64, y: f64, w: f64, h: f64, kind: Kind) -> Object {
        Object { id: ObjectId::random(), layer, x, y, w, h, rot: 0.0, locked: false, hidden: false, step: 0, owner: None, kind }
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
            Kind::Token { label, walk, moved, path, .. } => label.chars().count() <= 200 && walk.is_finite() && moved.is_finite() && path.len() <= 64 && path.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD),
            Kind::Pin { label, .. } => label.chars().count() <= 200,
            Kind::Card { title, stats, text, link } => title.chars().count() <= 200 && stats.len() <= 16 && stats.iter().all(|s| s.chars().count() <= 200) && text.chars().count() <= MAX_TEXT && link.len() <= 500,
            Kind::Image { image } => image.id.is_valid(),
            Kind::Shape { width, .. } => width.is_finite() && *width >= 0.0,
            Kind::Line { points, width, .. } => points.len() <= MAX_POINTS && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD) && width.is_finite() && *width >= 0.0,
            Kind::Path { points, .. } => points.len() <= MAX_POINTS && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD),
            Kind::Measure { points } | Kind::Link { points } => points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD),
            Kind::Building { points, floors } => points.len() >= 3 && points.len() <= MAX_POINTS && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD) && floors.is_finite() && *floors >= 0.0 && *floors <= 500.0,
            Kind::Area { points, .. } => points.len() >= 3 && points.len() <= MAX_POINTS && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD),
            Kind::Barrier { points, thick, .. } => points.len() >= 2 && points.len() <= MAX_POINTS && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD) && thick.is_finite() && *thick > 0.0 && *thick < 100.0,
            Kind::Opening { .. } | Kind::Tree { .. } => true,
            Kind::Template { shape, points, .. } => {
                let shape_ok = match shape {
                    TemplateShape::Circle => true,
                    TemplateShape::Cone { angle } => angle.is_finite() && *angle > 0.0 && *angle <= 360.0,
                    TemplateShape::Line { width } => width.is_finite() && *width > 0.0 && *width < MAX_COORD,
                };
                shape_ok && points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD)
            }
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
    /// Fog of war on or off.
    pub fog: Option<bool>,
    /// The combat turn (0: no fight on).
    pub turn: Option<u32>,
    /// The initiative order, as everyone sees it.
    pub tracker: Option<Tracker>,
    /// The standing combat modifiers.
    pub mods: Option<Vec<crate::combat::SceneMod>>,
    /// Visibility, light, wind.
    pub conditions: Option<crate::combat::Conditions>,
    /// The chase.
    pub chase: Option<crate::combat::tactics::Chase>,
}

/// A battle map's initiative order, kept in step with its encounter by
/// the GM so players see it too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Tracker {
    pub round: u32,
    pub pass: u32,
    /// In initiative order.
    pub rows: Vec<TrackRow>,
}

/// One combatant in a [`Tracker`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TrackRow {
    pub name: String,
    pub score: i32,
    /// Its token on the map, if it has one.
    pub token: Option<ObjectId>,
    pub acting: bool,
    pub acted: bool,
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
    /// Show (`reveal`) or darken grid squares for the players: the GM's.
    Fog { reveal: bool, cells: Vec<[i32; 2]> },
    /// Start or update an attack ([`crate::combat::exchange::may_put`]).
    PutExchange(Box<crate::combat::Exchange>),
    /// Take an attack off the map.
    DropExchange(u64),
}

/// Who makes a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    Gm,
    /// A player, by their device id (all zeros: someone who owns nothing,
    /// like the GM looking as the players do).
    Player(PlayerKey),
}

/// A player's device id (the 32 bytes of their public key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerKey(pub [u8; 32]);

impl PlayerKey {
    /// No one: owns nothing.
    pub const NONE: PlayerKey = PlayerKey([0; 32]);

    /// As objects and members name owners: 64 lower-case hex characters.
    pub fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// From that hex (`None` if it is not).
    pub fn from_hex(s: &str) -> Option<PlayerKey> {
        if s.len() != 64 {
            return None;
        }
        let mut b = [0u8; 32];
        for (i, v) in b.iter_mut().enumerate() {
            *v = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
        }
        Some(PlayerKey(b))
    }

    /// Does `o` belong to this player?
    pub fn owns(&self, o: &Object) -> bool {
        *self != PlayerKey::NONE && o.owner.as_deref().is_some_and(|h| PlayerKey::from_hex(h) == Some(*self))
    }
}

impl Author {
    pub fn is_gm(&self) -> bool {
        *self == Author::Gm
    }
    pub fn is_player(&self) -> bool {
        !self.is_gm()
    }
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
    #[error("That part is not yours to change")]
    NotYours,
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
    #[serde(deserialize_with = "migrated_objects")]
    pub objects: Vec<Object>,
    /// Fog of war (battle scenes).
    pub fog: Fog,
    /// Changes applied: a scene's version.
    pub version: u64,
    /// What blocks sight on a map made from a city (its buildings, walls
    /// and hedges are in its picture): outlines and lines, in the scene's
    /// units.
    pub blockers: Vec<Blocker>,
    /// A credit drawn in the corner of every view of it (the map data's).
    pub credit: String,
    /// The combat turn tokens' moves count in (0: no fight on).
    pub turn: u32,
    /// The initiative order (battle maps with an encounter).
    pub tracker: Tracker,
    /// The attacks on this map, oldest first ([`crate::combat::exchange::KEPT`]).
    pub combat: Vec<crate::combat::Exchange>,
    /// Standing combat modifiers.
    pub mods: Vec<crate::combat::SceneMod>,
    /// Visibility, light and wind on the map.
    pub conditions: crate::combat::Conditions,
    /// A vehicle chase, if one is on.
    pub chase: crate::combat::tactics::Chase,
}

/// A scene's objects as saved, the old GM layer made hidden objects.
fn migrated_objects<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Object>, D::Error> {
    let mut v = Vec::<Object>::deserialize(d)?;
    v.iter_mut().for_each(Object::migrate);
    Ok(v)
}

/// An outline (closed) or a line that blocks sight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Blocker {
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
}

/// The most blockers a scene keeps.
pub const MAX_BLOCKERS: usize = 20_000;

impl Default for Scene {
    fn default() -> Self {
        Scene { id: SceneId::random(), name: String::new(), kind: SceneKind::Board, visibility: Visibility::Gm, players_edit: false, grid: Grid::default(), objects: Vec::new(), fog: Fog::default(), version: 0, blockers: Vec::new(), credit: String::new(), turn: 0, tracker: Tracker::default(), combat: Vec::new(), mods: Vec::new(), conditions: Default::default(), chase: Default::default() }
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

    /// Whether the player `me` sees this scene at all.
    pub fn seen_by(&self, me: PlayerKey) -> bool {
        me != PlayerKey::NONE && self.visibility.shows(&me.hex())
    }

    /// The scene as a player gets it, whoever may see it: hidden objects
    /// left out, and with fog on, what lies wholly in the dark (the map
    /// layer stays: it is drawn darkened).
    pub fn player_view(&self) -> Scene {
        let objects: Vec<Object> = self.objects.iter().filter(|o| Scene::player_sees(o) && (o.layer == Layer::Map || self.lit(o))).cloned().collect();
        // Who is in the fight shows only with a token they see.
        let mut tracker = self.tracker.clone();
        tracker.rows.retain(|r| r.token.is_some_and(|t| objects.iter().any(|o| o.id == t)));
        Scene { objects, tracker, ..self.clone() }
    }

    /// The scene as the player `me` gets it: `None` when it is not shared
    /// with them. (Who else it is shared with is theirs to know: the GM's
    /// choice of names is not.)
    pub fn for_member(&self, me: PlayerKey) -> Option<Scene> {
        self.seen_by(me).then(|| {
            let mut v = self.player_view();
            if let Visibility::Members(_) = v.visibility {
                v.visibility = Visibility::Members(vec![me.hex()]);
            }
            v
        })
    }

    /// Whether the scene's own fields (not its objects) are within limits.
    pub fn check_extras(&self) -> Result<(), SceneError> {
        let ok = self.blockers.len() <= MAX_BLOCKERS
            && self.blockers.iter().all(|b| b.points.len() <= MAX_POINTS && b.points.iter().flatten().all(|v| v.is_finite() && v.abs() <= MAX_COORD))
            && self.credit.chars().count() <= 300;
        if ok {
            Ok(())
        } else {
            Err(SceneError::TooBig)
        }
    }

    /// The grid square holding world point `p`.
    pub fn cell_at(&self, p: [f64; 2]) -> [i32; 2] {
        let s = self.grid.size.max(1.0e-6);
        [((p[0] - self.grid.origin[0]) / s).floor() as i32, ((p[1] - self.grid.origin[1]) / s).floor() as i32]
    }

    /// The squares a world rectangle (min x, min y, max x, max y) covers.
    pub fn cells_in(&self, b: [f64; 4]) -> impl Iterator<Item = [i32; 2]> {
        let a = self.cell_at([b[0], b[1]]);
        let z = self.cell_at([b[2], b[3]]);
        // At most a million squares (a huge object is simply in them all).
        let (w, h) = ((z[0] - a[0]).clamp(0, 999) + 1, (z[1] - a[1]).clamp(0, 999) + 1);
        (0..w).flat_map(move |x| (0..h).map(move |y| [a[0] + x, a[1] + y]))
    }

    /// Whether players see any of `o` through the fog.
    pub fn lit(&self, o: &Object) -> bool {
        if !self.fog.enabled {
            return true;
        }
        let b = o.bounds();
        // Shrunk a little, so touching a lit square's edge is not "in" it.
        let e = self.grid.size * 0.01;
        self.cells_in([b[0] + e, b[1] + e, b[2] - e, b[3] - e]).any(|c| self.fog.revealed.contains(&c))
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

    /// May `who` change this object (as it is now)? The GM: anything. A
    /// player, on a scene shared with them: their own things (unless
    /// locked), and on a scene they may edit, anything else they see and
    /// is not locked.
    fn may_touch(&self, who: Author, o: &Object) -> Result<(), SceneError> {
        let Author::Player(me) = who else { return Ok(()) };
        if !self.seen_by(me) || !Scene::player_sees(o) {
            return Err(SceneError::GmOnly);
        }
        if !self.players_edit && !me.owns(o) {
            return Err(SceneError::ReadOnly);
        }
        if o.locked {
            return Err(SceneError::Locked);
        }
        Ok(())
    }

    /// May `who` move and change `o` now (the canvas asks before it tries)?
    pub fn may_edit(&self, who: Author, o: &Object) -> bool {
        self.may_touch(who, o).is_ok()
    }

    /// May `who` put new things here (a player's are theirs)?
    pub fn may_add(&self, who: Author) -> bool {
        match who {
            Author::Gm => true,
            Author::Player(me) => self.seen_by(me) && (self.players_edit || (self.kind == SceneKind::Battle && me != PlayerKey::NONE)),
        }
    }

    /// Whose an object is may only be set by the GM, or by a player to
    /// themselves.
    fn may_own(who: Author, o: &Object) -> Result<(), SceneError> {
        match (who, &o.owner) {
            (Author::Player(me), Some(_)) if !me.owns(o) => Err(SceneError::GmOnly),
            _ => Ok(()),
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
                let object = &object.clone().migrated();
                object.check()?;
                Scene::may_own(who, object)?;
                if !self.may_add(who) {
                    return Err(if matches!(who, Author::Player(me) if self.seen_by(me)) { SceneError::ReadOnly } else { SceneError::GmOnly });
                }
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
                let object = &object.clone().migrated();
                object.check()?;
                let i = self.index(object.id).ok_or(SceneError::Missing)?;
                let old = &self.objects[i];
                // Locking and unlocking is the GM's; a player's copy must
                // stay one players see.
                if who.is_player() && (old.locked != object.locked || old.owner != object.owner) {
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
                if let Some(Visibility::Members(k)) = &m.visibility {
                    if k.len() > 500 || k.iter().any(|x| PlayerKey::from_hex(x).is_none()) {
                        return Err(SceneError::TooBig);
                    }
                }
                let old = Meta {
                    name: m.name.as_ref().map(|_| self.name.clone()),
                    visibility: m.visibility.as_ref().map(|_| self.visibility.clone()),
                    players_edit: m.players_edit.map(|_| self.players_edit),
                    grid: m.grid.map(|_| self.grid),
                    fog: m.fog.map(|_| self.fog.enabled),
                    turn: m.turn.map(|_| self.turn),
                    tracker: m.tracker.as_ref().map(|_| self.tracker.clone()),
                    mods: m.mods.as_ref().map(|_| self.mods.clone()),
                    conditions: m.conditions.map(|_| self.conditions),
                    chase: m.chase.as_ref().map(|_| self.chase.clone()),
                };
                if let Some(c) = &m.chase {
                    if c.legs.len() > 50 || c.terrain > 6 || c.legs.iter().any(|l| l.range > 4) {
                        return Err(SceneError::TooBig);
                    }
                    self.chase = c.clone();
                }
                if let Some(c) = m.conditions {
                    if [c.visibility, c.light, c.wind, c.glare].iter().any(|v| *v > 3) {
                        return Err(SceneError::BadNumber);
                    }
                    self.conditions = c;
                }
                if let Some(v) = &m.mods {
                    if v.len() > 100 || v.iter().any(|x| x.label.chars().count() > 200) {
                        return Err(SceneError::TooBig);
                    }
                    self.mods = v.clone();
                }
                if let Some(t) = m.turn {
                    self.turn = t;
                }
                if let Some(t) = &m.tracker {
                    if t.rows.len() > 500 || t.rows.iter().any(|r| r.name.chars().count() > 200) {
                        return Err(SceneError::TooBig);
                    }
                    self.tracker = t.clone();
                }
                if let Some(f) = m.fog {
                    self.fog.enabled = f;
                }
                if let Some(n) = &m.name {
                    self.name.clone_from(n);
                }
                if let Some(v) = &m.visibility {
                    self.visibility = v.clone();
                }
                if let Some(e) = m.players_edit {
                    self.players_edit = e;
                }
                if let Some(g) = m.grid {
                    self.grid = g;
                }
                Ok(vec![SceneCmd::SetMeta(old)])
            }
            SceneCmd::Fog { reveal, cells } => {
                if who != Author::Gm {
                    return Err(SceneError::GmOnly);
                }
                if cells.len() > 200_000 || (*reveal && self.fog.revealed.len() + cells.len() > MAX_FOG) {
                    return Err(SceneError::TooBig);
                }
                let mut changed = Vec::new();
                for c in cells {
                    let did = if *reveal { self.fog.revealed.insert(*c) } else { self.fog.revealed.remove(c) };
                    if did {
                        changed.push(*c);
                    }
                }
                Ok(vec![SceneCmd::Fog { reveal: !reveal, cells: changed }])
            }
            SceneCmd::PutExchange(x) => {
                let at = self.combat.iter().position(|e| e.id == x.id);
                crate::combat::exchange::may_put(self, at.map(|i| &self.combat[i]), x, who).map_err(|_| SceneError::NotYours)?;
                if x.id == 0 || x.attack.options.len() > 30 || [&x.attack_roll, &x.defense, &x.soak].iter().any(|s| s.pool.terms.len() > 60 || s.roll.as_ref().is_some_and(|r| r.dice.len() > 200)) {
                    return Err(SceneError::TooBig);
                }
                let mut x = (**x).clone();
                if let (Author::Player(_), Some(i)) = (who, at) {
                    // What the GM's app applied stays applied.
                    x.gm_done = self.combat[i].gm_done;
                    x.init_applied = self.combat[i].init_applied;
                }
                match at {
                    Some(i) => {
                        let old = std::mem::replace(&mut self.combat[i], x);
                        Ok(vec![SceneCmd::PutExchange(Box::new(old))])
                    }
                    None => {
                        let id = x.id;
                        self.combat.push(x);
                        // The oldest finished ones make room (a suppression
                        // zone still on goes last).
                        let round = self.tracker.round;
                        while self.combat.len() > crate::combat::exchange::KEPT {
                            match self.combat.iter().position(|e| !e.stage.open() && !(e.attack.kind == crate::combat::exchange::AttackKind::Suppress && e.attack.group == 0 && e.round == round)).or_else(|| self.combat.iter().position(|e| !e.stage.open())) {
                                Some(i) => {
                                    self.combat.remove(i);
                                }
                                None => {
                                    self.combat.remove(0);
                                }
                            }
                        }
                        Ok(vec![SceneCmd::DropExchange(id)])
                    }
                }
            }
            SceneCmd::DropExchange(id) => {
                let i = self.combat.iter().position(|e| e.id == *id).ok_or(SceneError::Missing)?;
                let e = &self.combat[i];
                // The GM's, or the attacker's before anything was rolled.
                let mine = match who {
                    Author::Gm => true,
                    Author::Player(me) => e.attack_roll.roll.is_none() && self.get(e.attacker.token).is_some_and(|o| me.owns(o)),
                };
                if !mine {
                    return Err(SceneError::NotYours);
                }
                let old = self.combat.remove(i);
                Ok(vec![SceneCmd::PutExchange(Box::new(old))])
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
        assert_eq!((s.name.as_str(), s.visibility.clone()), ("Clues", Visibility::Gm));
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
        assert!(s.for_member(ANNA).is_none(), "a GM board is sent to nobody");
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player(ANNA)), Err(SceneError::GmOnly));
        s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Players), ..Default::default() }), Author::Gm).unwrap();
        let seen = s.for_member(ANNA).unwrap();
        assert_eq!(seen.objects.iter().map(|o| o.id).collect::<Vec<_>>(), vec![open.id]);
        // Shared but read-only.
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player(ANNA)), Err(SceneError::ReadOnly));
        s.apply(&SceneCmd::SetMeta(Meta { players_edit: Some(true), ..Default::default() }), Author::Gm).unwrap();
        s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player(ANNA)).unwrap();
        // Never the hidden or GM ones, never making one hidden, never the settings.
        assert_eq!(s.apply(&SceneCmd::Remove { ids: vec![secret.id] }, Author::Player(ANNA)), Err(SceneError::GmOnly));
        assert_eq!(s.apply(&SceneCmd::Remove { ids: vec![gm.id] }, Author::Player(ANNA)), Err(SceneError::GmOnly));
        let mut hide = s.get(open.id).unwrap().clone();
        hide.hidden = true;
        assert_eq!(s.apply(&SceneCmd::Replace { object: hide }, Author::Player(ANNA)), Err(SceneError::GmOnly));
        assert_eq!(s.apply(&SceneCmd::SetMeta(Meta { name: Some("x".into()), ..Default::default() }), Author::Player(ANNA)), Err(SceneError::GmOnly));
        let mut lock = s.get(open.id).unwrap().clone();
        lock.locked = true;
        s.apply(&SceneCmd::Replace { object: lock }, Author::Gm).unwrap();
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![open.id], dx: 1.0, dy: 0.0 }, Author::Player(ANNA)), Err(SceneError::Locked));
    }

    const ANNA: PlayerKey = PlayerKey([1; 32]);

    #[test]
    fn chosen_players_alone_see_a_board_and_the_gm_layer_is_hidden() {
        let ben = PlayerKey([2; 32]);
        let mut s = Scene::new("Docks", SceneKind::Board);
        let mut old = note("old secret");
        old.layer = Layer::Gm;
        s.apply(&SceneCmd::Add { object: old.clone(), index: None }, Author::Gm).unwrap();
        let o = s.get(old.id).unwrap();
        assert!(o.hidden && o.layer == Layer::Objects, "the GM layer is a hidden object now");
        s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Members(vec![ANNA.hex()])), ..Default::default() }), Author::Gm).unwrap();
        let seen = s.for_member(ANNA).expect("chosen");
        assert!(seen.objects.is_empty());
        assert!(s.for_member(ben).is_none() && s.for_member(PlayerKey::NONE).is_none(), "not chosen");
        assert!(!s.may_add(Author::Player(ben)) && s.may_add(Author::Player(ANNA)) == s.players_edit);
        // Old saves: the GM layer comes back hidden.
        let mut raw = serde_json::to_value(&s).unwrap();
        raw["objects"][0]["layer"] = "Gm".into();
        raw["objects"][0]["hidden"] = false.into();
        let back: Scene = serde_json::from_value(raw).unwrap();
        assert!(back.objects[0].hidden && back.objects[0].layer == Layer::Objects);
        assert!(serde_json::from_str::<Visibility>("\"Players\"").is_ok(), "old values read");
        assert!(s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Members(vec!["junk".into()])), ..Default::default() }), Author::Gm).is_err());
    }

    #[test]
    fn fog_hides_what_lies_wholly_in_the_dark_from_players() {
        let mut s = Scene::new("Warehouse", SceneKind::Battle);
        s.visibility = Visibility::Players;
        let token = |x: f64| Object::new(Layer::Tokens, x, 0.75, 1.4, 1.4, Kind::Token { label: "Ganger".into(), color: Rgba::rgb(200, 0, 0), image: None, member: None, side: Side::Hostile, domain: Domain::Ground, icon: Icon::Armed, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: None });
        let (near, far) = (token(0.75), token(30.75));
        let map = Object::new(Layer::Map, 0.0, 0.0, 100.0, 100.0, Kind::Image { image: BlobRef { id: crate::blob::BlobId::of(b"map"), width: 1, height: 1 } });
        for o in [&map, &near, &far] {
            s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).unwrap();
        }
        s.apply(&SceneCmd::SetMeta(Meta { fog: Some(true), ..Default::default() }), Author::Gm).unwrap();
        let undo = s.apply(&SceneCmd::Fog { reveal: true, cells: vec![[0, 0], [1, 0]] }, Author::Gm).unwrap();
        let seen: Vec<ObjectId> = s.for_member(ANNA).unwrap().objects.iter().map(|o| o.id).collect();
        assert_eq!(seen, vec![map.id, near.id], "the far ganger stays in the dark");
        assert_eq!(s.apply(&SceneCmd::Fog { reveal: true, cells: vec![[20, 0]] }, Author::Player(ANNA)), Err(SceneError::GmOnly));
        for u in undo {
            s.apply(&u, Author::Gm).unwrap();
        }
        assert!(s.fog.revealed.is_empty());
        assert_eq!(s.for_member(ANNA).unwrap().objects.len(), 1, "only the map");
    }

    #[test]
    fn blasts_read_from_the_damage_text() {
        let frag = Blast::parse("Grenade: Fragmentation", "18P(f) (-1/m)").unwrap();
        assert_eq!((frag.dv, frag.kind.as_str(), frag.per_m, frag.reach()), (18, "P(f)", 1.0, 18.0));
        assert_eq!((frag.dv_at(0.5), frag.dv_at(3.2), frag.dv_at(30.0)), (18, 15, 0));
        let he = Blast::parse("HE", "16P (-2/m)").unwrap();
        assert_eq!(he.reach(), 8.0);
        let flash = Blast::parse("Flash-Bang", "10S (10m Radius)").unwrap();
        assert_eq!((flash.reach(), flash.dv_at(9.9), flash.dv_at(10.1)), (10.0, 10, 0));
        assert_eq!(Blast::parse("Pistol", "8P"), None);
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
        s.apply(&SceneCmd::Add { object: Object::new(Layer::Tokens, 1.5, 3.0, 1.5, 1.5, Kind::Token { label: "Munin".into(), color: Rgba::rgb(200, 50, 50), image: None, member: None, side: Side::Friend, domain: Domain::Ground, icon: Icon::Contact, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: None }), index: None }, Author::Gm).unwrap();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Scene>(&json).unwrap(), s);
    }

    #[test]
    fn players_write_their_own_side_of_an_exchange() {
        use crate::combat::exchange::{AttackKind, Exchange, Party, Stage};
        let (anna, ben) = (PlayerKey([1; 32]), PlayerKey([2; 32]));
        let mut s = Scene::new("Fight", SceneKind::Battle);
        s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Players), ..Default::default() }), Author::Gm).unwrap();
        let mut a = note("Anna's sam");
        a.owner = Some(anna.hex());
        let mut b = note("Ben's rigger");
        b.owner = Some(ben.hex());
        for o in [&a, &b] {
            s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).unwrap();
        }
        // Anna's suppression test for Ben's token: hers to start.
        let e = Exchange { id: 7, attacker: Party { token: a.id, ..Default::default() }, target: Party { token: b.id, ..Default::default() }, stage: Stage::Defense, attacker_init: 5, ..Default::default() };
        let mut e = e;
        e.attack.kind = AttackKind::Suppress;
        assert_eq!(s.apply(&SceneCmd::PutExchange(Box::new(e.clone())), Author::Player(ben)), Err(SceneError::NotYours));
        s.apply(&SceneCmd::PutExchange(Box::new(e.clone())), Author::Player(anna)).unwrap();
        // Ben writes what it cost him, not what it cost her.
        let mut x = e.clone();
        x.target_init = 5;
        s.apply(&SceneCmd::PutExchange(Box::new(x.clone())), Author::Player(ben)).unwrap();
        let mut y = x.clone();
        y.attacker_init = 0;
        assert_eq!(s.apply(&SceneCmd::PutExchange(Box::new(y)), Author::Player(ben)), Err(SceneError::NotYours));
        // What the GM's app applied stays applied, whatever a stale copy says.
        let mut g = x.clone();
        g.gm_done = true;
        s.apply(&SceneCmd::PutExchange(Box::new(g)), Author::Gm).unwrap();
        s.apply(&SceneCmd::PutExchange(Box::new(x)), Author::Player(ben)).unwrap();
        assert!(s.combat[0].gm_done);
        // Chases are the GM's to set.
        assert_eq!(s.apply(&SceneCmd::SetMeta(Meta { chase: Some(Default::default()), ..Default::default() }), Author::Player(anna)), Err(SceneError::GmOnly));
    }

    #[test]
    fn players_edit_their_own_things() {
        let (anna, ben) = (PlayerKey([1; 32]), PlayerKey([2; 32]));
        let mut s = Scene::new("Fight", SceneKind::Battle);
        let mut gm_tok = note("guard");
        gm_tok.layer = Layer::Tokens;
        let mut annas = note("Anna's sam");
        annas.owner = Some(anna.hex());
        s.apply(&SceneCmd::Add { object: gm_tok.clone(), index: None }, Author::Gm).unwrap();
        s.apply(&SceneCmd::Add { object: annas.clone(), index: None }, Author::Gm).unwrap();
        // Not shared: nothing.
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![annas.id], dx: 1.0, dy: 0.0 }, Author::Player(anna)), Err(SceneError::GmOnly));
        s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Players), ..Default::default() }), Author::Gm).unwrap();
        // Shared, players may not edit: their own token only.
        s.apply(&SceneCmd::Translate { ids: vec![annas.id], dx: 1.0, dy: 0.0 }, Author::Player(anna)).unwrap();
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![annas.id], dx: 1.0, dy: 0.0 }, Author::Player(ben)), Err(SceneError::ReadOnly));
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![gm_tok.id], dx: 1.0, dy: 0.0 }, Author::Player(anna)), Err(SceneError::ReadOnly));
        assert!(s.may_edit(Author::Player(anna), s.get(annas.id).unwrap()) && !s.may_edit(Author::Player(ben), s.get(annas.id).unwrap()));
        // Placing: theirs, not someone else's; on a battle map only.
        let mut bens = note("Ben's drone");
        bens.owner = Some(ben.hex());
        s.apply(&SceneCmd::Add { object: bens.clone(), index: None }, Author::Player(ben)).unwrap();
        let mut forged = note("forged");
        forged.owner = Some(ben.hex());
        assert_eq!(s.apply(&SceneCmd::Add { object: forged, index: None }, Author::Player(anna)), Err(SceneError::GmOnly));
        s.apply(&SceneCmd::Remove { ids: vec![bens.id] }, Author::Player(ben)).unwrap();
        // Giving it away is the GM's.
        let mut given = s.get(annas.id).unwrap().clone();
        given.owner = Some(ben.hex());
        assert_eq!(s.apply(&SceneCmd::Replace { object: given.clone() }, Author::Player(anna)), Err(SceneError::GmOnly));
        s.apply(&SceneCmd::Replace { object: given }, Author::Gm).unwrap();
        // Locked by the GM: not even the owner's.
        let mut locked = s.get(annas.id).unwrap().clone();
        locked.locked = true;
        s.apply(&SceneCmd::Replace { object: locked }, Author::Gm).unwrap();
        assert_eq!(s.apply(&SceneCmd::Translate { ids: vec![annas.id], dx: 1.0, dy: 0.0 }, Author::Player(ben)), Err(SceneError::Locked));
        // A board: players add only when they may edit it.
        let mut b = Scene::new("Leads", SceneKind::Board);
        b.visibility = Visibility::Players;
        let mut mine = note("mine");
        mine.owner = Some(anna.hex());
        assert_eq!(b.apply(&SceneCmd::Add { object: mine, index: None }, Author::Player(anna)), Err(SceneError::ReadOnly));
        assert_eq!(PlayerKey::from_hex(&anna.hex()), Some(anna));
    }
}
