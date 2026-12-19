//! The city map (the GM's): a GeoPackage city drawn in tiles, with three
//! levels of detail, districts to select and the GM's own pins, notes and
//! marked areas on top (a scene, kept in `city-overrides.json` beside the
//! city, never in its GeoPackage).
//!
//! Tiles are built on worker threads (each with its own database
//! connection) into meshes in metres relative to the tile; drawing a frame
//! only moves the cached meshes, so panning and zooming stay smooth.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{mpsc, Arc};

use chummer_core::campaign::scene::{Author, Scene, SceneKind};
use chummer_map::{City, Geom, Layer};
use eframe::egui::{self, epaint, Color32, Mesh, Pos2, Rect, Stroke, Vec2};
use serde::{Deserialize, Serialize};

use crate::canvas::camera::Camera;
use crate::canvas::{Canvas, Tool};

/// gui.ini's key for the city folder.
pub const CITY_DIR: &str = "city_map_dir";
/// The GM's changes, beside the city.
pub const OVERRIDES: &str = "city-overrides.json";

/// A tile: its level and place. World units are metres; world y is −northing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    level: u8,
    x: i32,
    y: i32,
}

/// Tile sizes by level (metres) and the zoom (points per metre) each is drawn up to.
const LEVELS: [(f64, f64); 3] = [(16_384.0, 0.06), (4096.0, 0.45), (1024.0, f64::INFINITY)];

fn level_for(zoom: f64) -> u8 {
    LEVELS.iter().position(|(_, max)| zoom <= *max).unwrap_or(2) as u8
}

/// A built tile: one mesh (in metres from the tile's top left) and the
/// labels it carries.
struct Tile {
    mesh: Arc<Mesh>,
    labels: Vec<Label>,
}

#[derive(Clone)]
struct Label {
    at: [f64; 2],
    text: String,
    prio: i32,
    color: Color32,
}

/// A style colour.
fn c(rgb: chummer_map::style::Rgb) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// A style colour at `a` opacity.
fn ca(rgb: chummer_map::style::Rgb, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], (a * 255.0) as u8)
}

/// The city map's colours in the app's theme: the theme's ground and
/// text, faint tints of the style's hues for the land, the style's
/// meaningful colours (amber roads, magenta trams, water) made readable.
#[derive(Debug, Clone, PartialEq)]
struct Palette {
    ground: Color32,
    text: Color32,
    accent: Color32,
    light: bool,
    areas: Vec<(&'static str, Color32)>,
    water: Color32,
    water_edge: Color32,
    casing: Color32,
    core: Color32,
    minor: Color32,
    region: Color32,
    major: Color32,
    tram: Color32,
    rail: Color32,
    edge: Color32,
}

impl Palette {
    fn of(th: &crate::canvas::tactical::MapTheme) -> Palette {
        use chummer_map::style as st;
        let hue = |rgb: st::Rgb| c(rgb);
        let k = if th.light { 1.6 } else { 1.0 };
        let tint = |rgb: st::Rgb, t: f32| th.tint(hue(rgb), t * k);
        Palette {
            ground: th.ground,
            text: th.text,
            accent: th.accent,
            light: th.light,
            areas: vec![
                ("farmland", tint([150, 160, 80], 0.06)),
                ("forest", tint(st::CANOPY_EDGE, 0.1)),
                ("green", tint(st::CANOPY_EDGE, 0.08)),
                ("industrial", tint([190, 120, 50], 0.08)),
                ("commercial", tint(st::VIOLET, 0.08)),
                ("paved", th.tint(th.text, 0.05)),
            ],
            water: tint(st::WATER_EDGE, 0.14),
            water_edge: th.sem(ca(st::WATER_EDGE, 0.8)),
            casing: th.tint(th.text, 0.06),
            core: th.tint(th.text, 0.28),
            minor: th.tint(th.text, 0.1),
            region: th.tint(th.text, 0.16),
            major: th.sem(c(st::AMBER)),
            tram: th.sem(c(st::TRAM)),
            rail: th.tint(th.text, 0.45),
            edge: th.accent.gamma_multiply(0.75),
        }
    }

    fn area(&self, class: &str) -> Option<Color32> {
        self.areas.iter().find(|(k, _)| *k == class).map(|(_, c)| *c)
    }

    /// A roof by 2080 floors: the style's ramp, over the ground (softer on
    /// a light theme).
    fn roof(&self, floors: f64) -> Color32 {
        crate::canvas::tactical::mix(self.ground, c(chummer_map::style::city_roof(floors)), if self.light { 0.55 } else { 0.9 })
    }
}

/// What a level shows: the road classes (empty: all).
fn roads_at(level: u8) -> &'static [&'static str] {
    match level {
        0 => &["motorway", "trunk", "primary", "secondary", "motorway_link", "trunk_link", "primary_link", "tertiary", "secondary_link", "tertiary_link"],
        1 => &["motorway", "trunk", "primary", "secondary", "motorway_link", "trunk_link", "primary_link", "tertiary", "secondary_link", "tertiary_link", "unclassified", "residential", "living_street"],
        _ => &[],
    }
}

/// Build one tile (on a worker). The style: dark flat fills, the colour on
/// edges and on what matters (major roads amber, trams magenta, roofs by
/// height); widths in metres, wider on the coarser levels.
fn build(r: &chummer_map::Reader, key: TileKey, pal: &Palette) -> Tile {
    use chummer_map::style::{self as st, RoadClass};
    let _ = &pal.accent;
    let size = LEVELS[key.level as usize].0;
    let (e0, n1) = (key.x as f64 * size, -(key.y as f64) * size);
    let bbox = [e0, n1 - size, e0 + size, n1];
    // Metres from the tile's top left, y down.
    let local = |p: [f64; 2]| Pos2::new((p[0] - e0) as f32, (n1 - p[1]) as f32);
    let mut mesh = Mesh::default();
    // About one screen point at the zoom this level is usually seen at
    // (in metres), for smooth edges.
    let feather = [30.0_f32, 4.0, 0.6][key.level as usize];
    // Widths grow on the coarser levels, so lines stay about as thick on screen.
    let k = [10.0_f32, 3.0, 1.0][key.level as usize];
    let opts = epaint::TessellationOptions { feathering: true, feathering_size_in_pixels: feather, ..Default::default() };
    let mut tess = epaint::Tessellator::new(1.0, opts, [1, 1], Vec::new());
    let fill = |mesh: &mut Mesh, rings: &[Vec<[f64; 2]>], color: Color32| {
        let mut flat: Vec<f64> = Vec::new();
        let mut holes = Vec::new();
        for (n, ring) in rings.iter().enumerate() {
            if n > 0 {
                holes.push(flat.len() / 2);
            }
            for p in ring {
                let q = local(*p);
                flat.push(q.x as f64);
                flat.push(q.y as f64);
            }
        }
        let Ok(tris) = earcutr::earcut(&flat, &holes, 2) else { return };
        let base = mesh.vertices.len() as u32;
        for c in flat.chunks(2) {
            mesh.colored_vertex(Pos2::new(c[0] as f32, c[1] as f32), color);
        }
        mesh.indices.extend(tris.into_iter().map(|i| base + i as u32));
    };
    let line = |tess: &mut epaint::Tessellator, mesh: &mut Mesh, pts: &[[f64; 2]], width: f32, color: Color32| {
        if pts.len() < 2 {
            return;
        }
        let path: Vec<Pos2> = pts.iter().map(|p| local(*p)).collect();
        tess.tessellate_shape(egui::Shape::line(path, Stroke::new(width, color)), mesh);
    };
    let dashed = |tess: &mut epaint::Tessellator, mesh: &mut Mesh, pts: &[[f64; 2]], width: f32, color: Color32, on: f32, off: f32| {
        if pts.len() < 2 {
            return;
        }
        let path: Vec<Pos2> = pts.iter().map(|p| local(*p)).collect();
        for s in egui::Shape::dashed_line(&path, Stroke::new(width, color), on, off) {
            tess.tessellate_shape(s, mesh);
        }
    };
    let ring_line = |tess: &mut epaint::Tessellator, mesh: &mut Mesh, ring: &[[f64; 2]], width: f32, color: Color32| {
        let mut closed = ring.to_vec();
        if closed.first() != closed.last() {
            closed.push(closed[0]);
        }
        line(tess, mesh, &closed, width, color);
    };
    let mut labels = Vec::new();
    // Land use and water.
    let area_classes: &[&str] = if key.level == 0 { &["water", "forest", "green", "farmland", "industrial"] } else { &[] };
    if let Ok(fs) = r.features(Layer::Areas, bbox, area_classes) {
        let mut fs = fs;
        // Water over the land.
        fs.sort_by_key(|f| f.class == "water");
        for f in fs {
            let water = f.class == "water";
            let fc = if water { Some(pal.water) } else { pal.area(&f.class) };
            if let Some(fc) = fc {
                for rings in f.geom.polygons() {
                    fill(&mut mesh, rings, fc);
                    if let (true, Some(outer)) = (water, rings.first()) {
                        ring_line(&mut tess, &mut mesh, outer, 0.8 * k, pal.water_edge);
                    }
                }
            }
        }
    }
    if let Ok(fs) = r.features(Layer::Waterways, bbox, &["river", "canal"]) {
        for f in fs {
            for l in f.geom.lines() {
                line(&mut tess, &mut mesh, l, 1.2 * k, pal.water_edge.gamma_multiply(0.75));
            }
        }
    }
    // Roads: minor lines, then mid and major as a casing with a core.
    if let Ok(fs) = r.features(Layer::Roads, bbox, roads_at(key.level)) {
        let fs: Vec<_> = fs.into_iter().filter(|f| !matches!(f.tag.as_str(), "yes" | "building_passage")).collect();
        let class = |f: &chummer_map::Feature| st::road_class(&f.class);
        if key.level >= 2 {
            for f in fs.iter().filter(|f| class(f) == RoadClass::Minor) {
                for l in f.geom.lines() {
                    line(&mut tess, &mut mesh, l, 2.0, pal.minor);
                }
            }
        }
        if key.level == 0 {
            for f in fs.iter().filter(|f| class(f) == RoadClass::Mid) {
                for l in f.geom.lines() {
                    line(&mut tess, &mut mesh, l, 2.5 * k, pal.region);
                }
            }
            for f in fs.iter().filter(|f| class(f) == RoadClass::Major) {
                for l in f.geom.lines() {
                    line(&mut tess, &mut mesh, l, 4.5 * k, pal.major.gamma_multiply(0.8));
                }
            }
        } else {
            for (cls, casing, core, core_col) in [(RoadClass::Mid, 9.0, 2.4, pal.core), (RoadClass::Major, 14.0, 3.6, pal.major)] {
                for f in fs.iter().filter(|f| class(f) == cls) {
                    for l in f.geom.lines() {
                        line(&mut tess, &mut mesh, l, casing * k, pal.casing);
                    }
                }
                for f in fs.iter().filter(|f| class(f) == cls) {
                    for l in f.geom.lines() {
                        line(&mut tess, &mut mesh, l, core * k, core_col);
                    }
                }
            }
        }
        if key.level >= 2 {
            for f in fs.iter().filter(|f| !f.name.is_empty() && class(f) != RoadClass::Minor) {
                if let Some(l) = f.geom.lines().first() {
                    labels.push(Label { at: l[l.len() / 2], text: f.name.to_uppercase(), prio: if class(f) == RoadClass::Major { 12 } else { 8 }, color: pal.text.gamma_multiply(0.85) });
                }
            }
        }
    }
    if key.level >= 1 {
        if let Ok(fs) = r.features(Layer::Railways, bbox, &["rail", "tram", "light_rail"]) {
            for f in fs.iter().filter(|f| !matches!(f.tag.as_str(), "yes" | "building_passage")) {
                for l in f.geom.lines() {
                    if f.class == "tram" {
                        line(&mut tess, &mut mesh, l, 1.2 * k, pal.tram);
                    } else {
                        dashed(&mut tess, &mut mesh, l, 1.0 * k, pal.rail, 8.0 * k, 4.0 * k);
                    }
                }
            }
        }
    }
    // Buildings: roofs by 2080 height, cyan edges.
    if key.level >= 1 {
        if let Ok(fs) = r.features(Layer::Buildings, bbox, &[]) {
            for f in fs {
                let roof = if key.level == 1 { pal.roof(3.0) } else { pal.roof(f.num) };
                for rings in f.geom.polygons() {
                    fill(&mut mesh, rings, roof);
                    if key.level >= 2 {
                        if let Some(outer) = rings.first() {
                            ring_line(&mut tess, &mut mesh, outer, 0.35, pal.edge);
                        }
                    }
                }
            }
        }
    }
    if key.level >= 2 {
        if let Ok(fs) = r.features(Layer::Pois, bbox, &[]) {
            for f in fs {
                if f.name.is_empty() || f.num <= 0.0 {
                    continue;
                }
                if let Some(p) = f.geom.points().first() {
                    labels.push(Label { at: *p, text: f.name.clone(), prio: 20 + f.num as i32, color: if pal.light { crate::canvas::tactical::mix(c(st::owner(&f.tag)), pal.text, 0.45) } else { c(st::owner(&f.tag)) } });
                }
            }
        }
    }
    Tile { mesh: Arc::new(mesh), labels }
}

/// Tiles: built on workers, cached; built again when the theme changes.
struct Tiles {
    ready: HashMap<TileKey, Tile>,
    asked: HashSet<TileKey>,
    to_workers: Option<mpsc::Sender<(TileKey, Arc<Palette>, u64)>>,
    from_workers: Option<mpsc::Receiver<(TileKey, Tile, u64)>>,
    /// Use order, for dropping the least used.
    used: BTreeMap<TileKey, u64>,
    clock: u64,
    /// The colours tiles are built with, and their generation.
    palette: Arc<Palette>,
    gen: u64,
}

impl Tiles {
    fn new(city: &City, ctx: &egui::Context) -> Tiles {
        let (tx, rx) = mpsc::channel::<(TileKey, Arc<Palette>, u64)>();
        let (done_tx, done_rx) = mpsc::channel();
        let rx = Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..3 {
            let rx = rx.clone();
            let done = done_tx.clone();
            let city = city.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let Ok(reader) = city.reader() else { return };
                loop {
                    let (key, pal, gen) = match rx.lock().expect("tiles").recv() {
                        Ok(k) => k,
                        Err(_) => return,
                    };
                    if done.send((key, build(&reader, key, &pal), gen)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        let palette = Arc::new(Palette::of(&crate::canvas::tactical::MapTheme::of(ctx)));
        Tiles { ready: HashMap::new(), asked: HashSet::new(), to_workers: Some(tx), from_workers: Some(done_rx), used: BTreeMap::new(), clock: 0, palette, gen: 0 }
    }

    /// Use these colours: tiles are built again.
    fn set_palette(&mut self, p: Palette) {
        if *self.palette != p {
            self.palette = Arc::new(p);
            self.gen += 1;
            self.ready.clear();
            self.asked.clear();
            self.used.clear();
        }
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.from_workers {
            while let Ok((k, t, gen)) = rx.try_recv() {
                // Built with old colours: dropped (asked again).
                if gen != self.gen {
                    continue;
                }
                self.asked.remove(&k);
                self.ready.insert(k, t);
            }
        }
        // At most 400 tiles kept.
        if self.ready.len() > 400 {
            let mut by_use: Vec<(u64, TileKey)> = self.ready.keys().map(|k| (self.used.get(k).copied().unwrap_or(0), *k)).collect();
            by_use.sort();
            for (_, k) in by_use.into_iter().take(100) {
                self.ready.remove(&k);
                self.used.remove(&k);
            }
        }
    }

    /// The tile, or ask for it.
    fn get(&mut self, k: TileKey) -> Option<&Tile> {
        self.clock += 1;
        self.used.insert(k, self.clock);
        if !self.ready.contains_key(&k) && !self.asked.contains(&k) {
            if let Some(tx) = &self.to_workers {
                let _ = tx.send((k, self.palette.clone(), self.gen));
                self.asked.insert(k);
            }
        }
        self.ready.get(&k)
    }
}

/// The GM's changes to a district's 2080 profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DistrictEdit {
    pub name: String,
    pub archetype: String,
    pub security: String,
    pub notes: String,
}

/// `city-overrides.json`: the GM's district profiles and their marks
/// (pins, notes, areas) as a scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    pub version: u32,
    pub districts: BTreeMap<String, DistrictEdit>,
    pub marks: Scene,
}

impl Default for Overrides {
    fn default() -> Self {
        Overrides { version: 1, districts: BTreeMap::new(), marks: Scene::new("City map", SceneKind::Board) }
    }
}

/// Which raster lies over the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overlay {
    #[default]
    None,
    Security,
    Matrix,
    Astral,
}

/// The security codes' colours, Z (worst) to AAA.
pub const SECURITY: [Color32; 8] = {
    let s = chummer_map::style::SECURITY;
    [
        Color32::from_rgb(s[0][0], s[0][1], s[0][2]),
        Color32::from_rgb(s[1][0], s[1][1], s[1][2]),
        Color32::from_rgb(s[2][0], s[2][1], s[2][2]),
        Color32::from_rgb(s[3][0], s[3][1], s[3][2]),
        Color32::from_rgb(s[4][0], s[4][1], s[4][2]),
        Color32::from_rgb(s[5][0], s[5][1], s[5][2]),
        Color32::from_rgb(s[6][0], s[6][1], s[6][2]),
        Color32::from_rgb(s[7][0], s[7][1], s[7][2]),
    ]
};

/// A raster as a picture (row 0 at the top: the north).
fn overlay_image(o: &chummer_map::overlays::Overlays, which: Overlay) -> Option<egui::ColorImage> {
    let r = match which {
        Overlay::Security => o.security.as_ref()?,
        Overlay::Matrix => o.matrix.as_ref()?,
        Overlay::Astral => o.astral.as_ref()?,
        Overlay::None => return None,
    };
    let (lo, hi) = r.range();
    let amax = lo.abs().max(hi.abs()).max(1e-6);
    let mut img = egui::ColorImage::new([r.width, r.height], vec![Color32::TRANSPARENT; r.width * r.height]);
    for row in 0..r.height {
        for col in 0..r.width {
            let v = r.data[row * r.width + col];
            if !v.is_finite() {
                continue;
            }
            let c = match which {
                Overlay::Security => SECURITY[(v as usize).min(7)].gamma_multiply(0.45),
                Overlay::Matrix => {
                    let t = ((v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0).sqrt();
                    Color32::from_rgba_unmultiplied(80 + (150.0 * t) as u8, 60, 230, (t * 170.0) as u8)
                }
                _ => {
                    let t = (v / amax).clamp(-1.0, 1.0);
                    let a = (t.abs().sqrt() * 170.0) as u8;
                    if t >= 0.0 { Color32::from_rgba_unmultiplied(90, 230, 140, a) } else { Color32::from_rgba_unmultiplied(190, 60, 200, a) }
                }
            };
            img.pixels[(r.height - 1 - row) * r.width + col] = c;
        }
    }
    Some(img)
}

/// The city map page's state.
pub struct CityMap {
    pub city: City,
    tiles: Tiles,
    pub canvas: Canvas,
    pub overrides: Overrides,
    dirty: bool,
    /// The selected district: its id and outline (metres).
    pub selected: Option<(String, Geom)>,
    pub search: String,
    pub hits: Vec<chummer_map::Hit>,
    pub show_districts: bool,
    pub show_labels: bool,
    reader: Option<chummer_map::Reader>,
    /// Where to look at next frame (a search hit): world point and zoom.
    pub fly_to: Option<([f64; 2], f64)>,
    /// The raster shown over the map.
    pub overlay: Overlay,
    overlays: Option<Arc<chummer_map::overlays::Overlays>>,
    overlays_rx: Option<mpsc::Receiver<Option<chummer_map::overlays::Overlays>>>,
    overlay_tex: Option<(Overlay, egui::TextureHandle)>,
    /// Marking the area of a battle map (a drag on the map).
    pub picking: bool,
    /// What a battle map brings over from the city.
    pub bring: Bring,
    /// A battle map being made.
    making: Option<mpsc::Receiver<Result<MadeBattle, String>>>,
}

/// What a battle map brings over from the city (the ground always comes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bring {
    pub buildings: bool,
    pub walls: bool,
    pub fences: bool,
    pub hedges: bool,
    pub trees: bool,
    pub bushes: bool,
}

impl Default for Bring {
    fn default() -> Self {
        Bring { buildings: true, walls: true, fences: true, hedges: true, trees: true, bushes: true }
    }
}

impl Bring {
    /// Whether `s` comes.
    pub fn keeps(&self, s: &chummer_map::battle::MapShape) -> bool {
        use chummer_map::battle::MapShape;
        match s {
            MapShape::Building { .. } => self.buildings,
            MapShape::Barrier { kind: "fence", .. } => self.fences,
            MapShape::Barrier { kind: "hedge", .. } => self.hedges,
            MapShape::Barrier { .. } => self.walls,
            MapShape::Tree { bush: true, .. } => self.bushes,
            MapShape::Tree { .. } => self.trees,
        }
    }
}

/// A battle map made from a square of the city: the ground's picture
/// (stored), what stands on it, its size and grid, and a name.
pub struct MadeBattle {
    pub name: String,
    /// Width and height (metres).
    pub size: [f64; 2],
    pub image: chummer_core::blob::BlobRef,
    /// Buildings, walls, fences, hedges and trees, for the scene.
    pub shapes: Vec<chummer_map::battle::MapShape>,
}

impl CityMap {
    pub fn open(dir: &Path, ctx: &egui::Context) -> Result<CityMap, String> {
        let city = City::open(dir).map_err(|e| e.to_string())?;
        let overrides = std::fs::read(dir.join(OVERRIDES)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let tiles = Tiles::new(&city, ctx);
        let reader = city.reader().ok();
        let mut canvas = Canvas::default();
        canvas.plain = true;
        canvas.tools = Some(&Tool::CITY);
        // The whole city in view.
        let b = city.bounds();
        let marks: &Overrides = &overrides;
        canvas.show(marks.marks.id, [(b[0] + b[2]) / 2.0, -(b[1] + b[3]) / 2.0], 0.02);
        // The rasters load in the background (tens of megabytes).
        let (tx, rx) = mpsc::channel();
        let odir = dir.to_owned();
        let octx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(chummer_map::overlays::Overlays::open(&odir).ok());
            octx.request_repaint();
        });
        Ok(CityMap { city, tiles, canvas, overrides, dirty: false, selected: None, search: String::new(), hits: Vec::new(), show_districts: true, show_labels: true, reader, fly_to: None, overlay: Overlay::None, overlays: None, overlays_rx: Some(rx), overlay_tex: None, picking: false, bring: Bring::default(), making: None })
    }

    pub fn save(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(&self.overrides).map_err(|e| e.to_string())?;
        chummer_core::container::atomic_write(&self.city.dir.join(OVERRIDES), &bytes).map_err(|e| e.to_string())?;
        self.dirty = false;
        Ok(())
    }

    /// Whether the overlays are there (loaded and found).
    pub fn has_overlays(&self) -> bool {
        self.overlays.is_some()
    }

    /// Tiles still being built.
    pub fn busy(&self) -> bool {
        !self.tiles.asked.is_empty()
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// A district's name as the GM calls it (their 2080 name, else the
    /// suggested one, else the real one).
    pub fn district_name(&self, id: &str) -> String {
        let d = self.city.district(id);
        let edit = self.overrides.districts.get(id).map(|e| e.name.clone()).filter(|n| !n.is_empty());
        edit.or_else(|| d.and_then(|d| d.sr.name.clone())).or_else(|| d.map(|d| d.name.clone())).unwrap_or_else(|| id.to_owned())
    }

    pub fn search_now(&mut self) {
        self.hits = match &self.reader {
            Some(r) if self.search.trim().chars().count() >= 2 => {
                let q = self.search.trim().to_lowercase();
                let mut hits: Vec<chummer_map::Hit> = self
                    .city
                    .districts
                    .iter()
                    .filter(|d| d.name.to_lowercase().contains(&q) || self.district_name(&d.id).to_lowercase().contains(&q))
                    .take(8)
                    .map(|d| chummer_map::Hit { layer: Layer::Districts, name: self.district_name(&d.id), detail: format!("{} ({})", d.zone, d.sr.archetype), at: d.label_point_2180 })
                    .collect();
                hits.extend(r.search(&self.search, 30).unwrap_or_default());
                hits
            }
            _ => Vec::new(),
        };
    }

    /// A battle map is being made.
    pub fn making(&self) -> bool {
        self.making.is_some()
    }

    /// The battle map made, once it is (or why not).
    pub fn take_made(&mut self) -> Option<Result<MadeBattle, String>> {
        let r = self.making.as_ref()?.try_recv().ok()?;
        self.making = None;
        Some(r)
    }

    /// Make the battle map of the area between world corners `a` and `b`
    /// (on a worker: drawing and storing the picture takes a moment).
    /// Refused (the reason) when it is too small or too big.
    pub fn make_battle(&mut self, a: [f64; 2], b: [f64; 2], ctx: &egui::Context) -> Result<(), String> {
        use chummer_map::battle::{Square, MAX_AREA_SIDE};
        let (p, q) = ([a[0], -a[1]], [b[0], -b[1]]);
        let sq = Square::from_corners(p, q, 0);
        let (w, h) = (sq.width(), sq.height());
        if w < 10.0 || h < 10.0 {
            return Err(format!("{w:.0} × {h:.0} m is too small (10 m at least)"));
        }
        if w > MAX_AREA_SIDE || h > MAX_AREA_SIDE {
            return Err(format!("{w:.0} × {h:.0} m is too big ({MAX_AREA_SIDE:.0} m a side at most)"));
        }
        let center = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
        let name = self.reader.as_ref().and_then(|r| r.district_at(center).ok().flatten()).map(|id| self.district_name(&id)).unwrap_or_default();
        let city = self.city.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let seed = (center[0] as u64).wrapping_mul(31).wrapping_add(center[1] as u64);
        let sq = Square { seed, ..sq };
        let bring = self.bring;
        std::thread::spawn(move || {
            let made = (|| {
                let r = city.reader().map_err(|e| e.to_string())?;
                let m = chummer_map::battle::generate(&r, &sq).map_err(|e| e.to_string())?;
                let image = crate::canvas::images::import_rgba(m.width, m.height, &m.rgba)?;
                Ok(MadeBattle { name, size: [w, h], image, shapes: m.shapes.into_iter().filter(|s| bring.keeps(s)).collect() })
            })();
            let _ = tx.send(made);
            ctx.request_repaint();
        });
        self.making = Some(rx);
        Ok(())
    }

    /// Select the district at a world point.
    pub fn select_at(&mut self, w: [f64; 2]) {
        let p = [w[0], -w[1]];
        let Some(r) = &self.reader else { return };
        self.selected = r.district_at(p).ok().flatten().and_then(|id| r.district_shape(&id).ok().flatten().map(|g| (id, g)));
    }

    /// Draw the map under the canvas.
    fn underlay(&mut self, painter: &egui::Painter, cam: &Camera, view: Rect) {
        let th = crate::canvas::tactical::MapTheme::of(painter.ctx());
        self.tiles.set_palette(Palette::of(&th));
        self.tiles.poll();
        painter.rect_filled(view, 0.0, th.ground);
        let level = level_for(cam.zoom);
        let size = LEVELS[level as usize].0;
        let v = cam.visible(view);
        let (x0, x1) = ((v[0] / size).floor() as i32, (v[2] / size).floor() as i32);
        let (y0, y1) = ((v[1] / size).floor() as i32, (v[3] / size).floor() as i32);
        let mut labels: Vec<Label> = Vec::new();
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                let k = TileKey { level, x: tx, y: ty };
                // While a tile is built, its coarser one stands in.
                let shown = if self.tiles.get(k).is_some() {
                    Some(k)
                } else {
                    (0..level).rev().map(|l| TileKey { level: l, x: (tx as f64 * size / LEVELS[l as usize].0).floor() as i32, y: (ty as f64 * size / LEVELS[l as usize].0).floor() as i32 }).find(|pk| self.tiles.ready.contains_key(pk))
                };
                let Some(k) = shown else { continue };
                let t = &self.tiles.ready[&k];
                let ts = LEVELS[k.level as usize].0;
                let origin = cam.to_screen(view, [k.x as f64 * ts, k.y as f64 * ts]);
                let z = cam.zoom as f32;
                let mut m = (*t.mesh).clone();
                for vtx in &mut m.vertices {
                    vtx.pos = origin + vtx.pos.to_vec2() * z;
                }
                painter.add(egui::Shape::mesh(m));
                if k.level == level {
                    labels.extend(t.labels.iter().cloned());
                }
            }
        }
        // The raster over the map.
        if let Some(rx) = &self.overlays_rx {
            if let Ok(o) = rx.try_recv() {
                self.overlays = o.map(Arc::new);
                self.overlays_rx = None;
            }
        }
        if self.overlay != Overlay::None {
            if let Some(o) = self.overlays.clone() {
                if self.overlay_tex.as_ref().is_none_or(|(w, _)| *w != self.overlay) {
                    self.overlay_tex = overlay_image(&o, self.overlay).map(|img| (self.overlay, painter.ctx().load_texture("city-overlay", img, egui::TextureOptions::LINEAR)));
                }
                if let Some((_, tex)) = &self.overlay_tex {
                    let g = &o.grid;
                    let (e0, n0) = (g.origin_x, g.origin_y);
                    let (e1, n1) = (e0 + g.width as f64 * g.cell_m, n0 + g.height as f64 * g.cell_m);
                    let r = cam.rect_to_screen(view, [e0, -n1, e1, -n0]);
                    painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
            }
        }
        // The selected district's outline.
        if let Some((_, g)) = &self.selected {
            for rings in g.polygons() {
                for ring in rings {
                    let pts: Vec<Pos2> = ring.iter().map(|p| cam.to_screen(view, [p[0], -p[1]])).collect();
                    painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, th.accent)));
                }
            }
        }
        if !self.show_labels {
            return;
        }
        // Labels: districts when zoomed out, streets and places when in;
        // none on top of another.
        let mut taken: Vec<Rect> = Vec::new();
        // Monospace, with a halo of the background so they read on any fill.
        let put = |text: &str, at: Pos2, size: f32, color: Color32, taken: &mut Vec<Rect>| {
            let font = egui::FontId::monospace(size);
            let g = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
            let r = Rect::from_center_size(at, g.size()).expand(2.0);
            if !view.contains_rect(r) || taken.iter().any(|t| t.intersects(r)) {
                return;
            }
            let bg = th.ground;
            for d in [Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0)] {
                painter.text(at + d, egui::Align2::CENTER_CENTER, text, font.clone(), bg);
            }
            painter.galley(r.min + Vec2::splat(2.0), g, color);
            taken.push(r);
        };
        if self.show_districts && cam.zoom < 0.6 {
            let ids: Vec<(String, [f64; 2])> = self.city.districts.iter().filter(|d| cam.zoom > 0.012 || d.kind == "osiedle").map(|d| (d.id.clone(), d.label_point_2180)).collect();
            for (id, p) in ids {
                let at = cam.to_screen(view, [p[0], -p[1]]);
                if view.contains(at) {
                    put(&self.district_name(&id).to_uppercase(), at, 12.0, th.accent, &mut taken);
                }
            }
        }
        labels.sort_by_key(|l| std::cmp::Reverse(l.prio));
        for l in labels.iter().take(400) {
            let at = cam.to_screen(view, [l.at[0], -l.at[1]]);
            if view.contains(at) {
                put(&l.text, at, if l.prio >= 20 { 11.0 } else { 10.0 }, l.color, &mut taken);
            }
        }
    }

    /// The map and the GM's marks.
    pub fn ui(&mut self, ui: &mut egui::Ui, lang: &chummer_core::lang::Language) -> crate::canvas::Out {
        if let Some((at, zoom)) = self.fly_to.take() {
            let id = self.overrides.marks.id;
            self.canvas.show(id, at, zoom);
        }
        let mut marks = std::mem::take(&mut self.overrides.marks);
        let mut canvas = std::mem::take(&mut self.canvas);
        let out = canvas.ui_with(ui, &mut marks, Author::Gm, lang, &mut |p, cam, view| self.underlay(p, cam, view));
        self.canvas = canvas;
        self.overrides.marks = marks;
        // The battle map's area being marked: its size.
        if let Some([a, b]) = self.picking.then(|| self.canvas.marquee_world()).flatten() {
            let (cam, view) = (self.canvas.cam, self.canvas.view);
            let painter = ui.painter_at(view);
            let th = crate::canvas::tactical::MapTheme::of(ui.ctx());
            let r = cam.rect_to_screen(view, [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]);
            let (w, h) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
            let max = chummer_map::battle::MAX_AREA_SIDE;
            let ok = w >= 10.0 && h >= 10.0 && w <= max && h <= max;
            let col = if ok { th.accent } else { th.sem(Color32::from_rgb(255, 51, 85)) };
            painter.rect_filled(r, 0.0, col.gamma_multiply(0.1));
            let cell = chummer_map::battle::CELL;
            crate::canvas::tactical::label(&painter, r.center_top() - Vec2::new(0.0, 6.0), egui::Align2::CENTER_BOTTOM, &format!("{w:.0} × {h:.0} m ({:.0} × {:.0} squares)", (w / cell).round(), (h / cell).round()), 12.0, col, true);
        }
        if !out.applied.is_empty() {
            self.dirty = true;
        }
        let mut out = out;
        if self.picking {
            if let Some([a, b]) = out.marquee {
                // The dragged area becomes the battle map.
                self.picking = false;
                if let Err(e) = self.make_battle(a, b, ui.ctx()) {
                    out.status = Some((e, true));
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.picking = false;
            }
        } else if let Some(w) = out.clicked_empty {
            self.select_at(w);
        }
        if self.picking {
            self.canvas.tool = Tool::Select;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_zoom() {
        assert_eq!(level_for(0.01), 0);
        assert_eq!(level_for(0.2), 1);
        assert_eq!(level_for(3.0), 2);
    }
}
