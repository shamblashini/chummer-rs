//! A battle map of a square of the city: the ground drawn into a picture
//! (areas and their surfaces, roads and pavements as real-width bands,
//! rails, trees as merged canopy, barriers, buildings with a shadow and a
//! roof coloured by height), and the labels beside it (street names,
//! places, floors) for the GM's own layer.
//!
//! The picture has no background and translucent fills, so the app's
//! own ground shows through: it reads on a light or a dark theme. Its
//! scale is `PX_PER_CELL` points a grid square (70: the usual VTT size).

use tiny_skia::{BlendMode, Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Stroke, StrokeDash, Transform};

use crate::city::{CityError, Feature, Layer, Reader};
use crate::geom::En;
use crate::style;

/// Pixels a grid square.
pub const PX_PER_CELL: f64 = 70.0;

/// What to draw: the square's centre (metres), its side and the grid's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Square {
    pub center: En,
    pub size: f64,
    pub cell: f64,
    /// Where random fill trees go.
    pub seed: u64,
}

impl Square {
    /// The square in metres: min e, min n, max e, max n.
    pub fn bounds(&self) -> [f64; 4] {
        let h = self.size / 2.0;
        [self.center[0] - h, self.center[1] - h, self.center[0] + h, self.center[1] + h]
    }

    /// Squares across.
    pub fn cells(&self) -> u32 {
        (self.size / self.cell).round().max(1.0) as u32
    }
}

/// A label for the GM's layer. `at` is in metres from the square's top
/// left corner, y down (the battle scene's units).
#[derive(Debug, Clone, PartialEq)]
pub struct MapLabel {
    pub at: [f64; 2],
    pub text: String,
    pub kind: LabelKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LabelKind {
    Street,
    /// A place: its owner ("corp", "city"...) and its type.
    Place { owner: String, what: String },
    /// A building's 2080 floors ("4F").
    Floors,
}

/// A generated battle map: the picture (RGBA, not premultiplied) and
/// the labels.
pub struct BattleMap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub labels: Vec<MapLabel>,
    /// What blocks sight (building outlines, walls, hedges), in metres from
    /// the top left, y down: (points, closed).
    pub blockers: Vec<(Vec<[f64; 2]>, bool)>,
}

/// The features a square needs, loaded once.
#[derive(Debug, Clone, Default)]
pub struct Features {
    pub areas: Vec<Feature>,
    pub surfaces: Vec<Feature>,
    pub path_surfaces: Vec<Feature>,
    pub roads: Vec<Feature>,
    pub rails: Vec<Feature>,
    pub trees: Vec<Feature>,
    pub barriers: Vec<Feature>,
    pub buildings: Vec<Feature>,
    pub pois: Vec<Feature>,
}

impl Features {
    /// Everything within the square and 40 m around it.
    pub fn load(r: &Reader, sq: &Square) -> Result<Features, CityError> {
        let b = sq.bounds();
        let bb = [b[0] - 40.0, b[1] - 40.0, b[2] + 40.0, b[3] + 40.0];
        // Layers a city folder may lack (older data) read as empty.
        let opt = |l: Layer| r.features(l, bb, &[]).unwrap_or_default();
        Ok(Features {
            areas: r.features(Layer::Areas, bb, &[])?,
            surfaces: opt(Layer::Surfaces),
            path_surfaces: opt(Layer::PathSurfaces),
            roads: r.features(Layer::Roads, bb, &[])?,
            rails: r.features(Layer::Railways, bb, &["tram", "rail", "light_rail", "subway"])?,
            trees: opt(Layer::Trees),
            barriers: opt(Layer::Barriers),
            buildings: r.features(Layer::Buildings, bb, &[])?,
            pois: r.features(Layer::Pois, [b[0], b[1], b[2], b[3]], &[])?,
        })
    }
}

/// Generate the battle map of `sq` from the city.
pub fn generate(r: &Reader, sq: &Square) -> Result<BattleMap, CityError> {
    Ok(render(&Features::load(r, sq)?, sq))
}

// ---------------------------------------------------------------- widths

/// A carriageway's width (metres) by road class.
pub fn road_width(highway: &str) -> Option<f64> {
    Some(match highway {
        "motorway" => 16.0,
        "trunk" => 14.0,
        "primary" => 12.0,
        "secondary" => 10.0,
        "tertiary" => 8.0,
        "motorway_link" | "trunk_link" | "primary_link" | "secondary_link" | "tertiary_link" => 7.0,
        "unclassified" | "residential" => 6.0,
        "living_street" => 5.0,
        "service" => 4.0,
        "track" => 3.0,
        _ => return None,
    })
}

/// A footpath's width (metres).
pub fn walk_width(highway: &str) -> Option<f64> {
    Some(match highway {
        "pedestrian" => 6.0,
        "footway" | "cycleway" => 2.2,
        "path" => 1.6,
        "steps" => 2.4,
        "bridleway" | "corridor" => 2.0,
        "platform" => 3.0,
        _ => return None,
    })
}

fn underground(tunnel: &str) -> bool {
    !matches!(tunnel, "" | "no")
}

// ---------------------------------------------------------------- drawing

/// The square's pixels: metres to pixels.
struct Canvas {
    pix: Pixmap,
    e0: f64,
    n1: f64,
    /// Pixels a metre.
    k: f64,
}

/// A colour: the style's, at `a` opacity.
fn col(rgb: style::Rgb, a: f32) -> Color {
    Color::from_rgba8(rgb[0], rgb[1], rgb[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

impl Canvas {
    fn new(sq: &Square) -> Canvas {
        let side = (sq.cells() as f64 * PX_PER_CELL).round() as u32;
        let b = sq.bounds();
        Canvas { pix: Pixmap::new(side, side).expect("a picture"), e0: b[0], n1: b[3], k: side as f64 / sq.size }
    }

    fn blank(&self) -> Pixmap {
        Pixmap::new(self.pix.width(), self.pix.height()).expect("a layer")
    }

    fn xy(&self, p: En) -> (f32, f32) {
        (((p[0] - self.e0) * self.k) as f32, ((self.n1 - p[1]) * self.k) as f32)
    }

    fn line(&self, pts: &[En]) -> Option<Path> {
        if pts.len() < 2 {
            return None;
        }
        let mut b = PathBuilder::new();
        let (x, y) = self.xy(pts[0]);
        b.move_to(x, y);
        for p in &pts[1..] {
            let (x, y) = self.xy(*p);
            b.line_to(x, y);
        }
        b.finish()
    }

    fn poly(&self, rings: &[Vec<En>]) -> Option<Path> {
        let mut b = PathBuilder::new();
        for r in rings {
            if r.len() < 3 {
                continue;
            }
            let (x, y) = self.xy(r[0]);
            b.move_to(x, y);
            for p in &r[1..] {
                let (x, y) = self.xy(*p);
                b.line_to(x, y);
            }
            b.close();
        }
        b.finish()
    }

    fn circle(&self, c: En, r: f64) -> Option<Path> {
        let (x, y) = self.xy(c);
        PathBuilder::from_circle(x, y, (r * self.k) as f32)
    }
}

fn fill(pix: &mut Pixmap, path: &Path, c: Color) {
    pix.fill_path(path, &paint(c), FillRule::EvenOdd, Transform::identity(), None);
}

/// Stroke `width` pixels; `dash` (on, off) in pixels.
fn stroke(pix: &mut Pixmap, path: &Path, width: f32, c: Color, cap: LineCap, dash: Option<(f32, f32)>) {
    let s = Stroke { width, line_cap: cap, line_join: LineJoin::Round, dash: dash.and_then(|(a, b)| StrokeDash::new(vec![a.max(0.1), b.max(0.1)], 0.0)), ..Default::default() };
    pix.stroke_path(path, &paint(c), &s, Transform::identity(), None);
}

/// Lay `layer` on `under` at `opacity`.
fn lay(under: &mut Pixmap, layer: &Pixmap, opacity: f32) {
    under.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { opacity, blend_mode: BlendMode::SourceOver, ..Default::default() }, Transform::identity(), None);
}

// ---------------------------------------------------------------- geometry

/// A ring's area (shoelace, absolute).
fn ring_area(r: &[En]) -> f64 {
    let mut a = 0.0;
    for i in 0..r.len() {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    (a / 2.0).abs()
}

fn poly_area(rings: &[Vec<En>]) -> f64 {
    let mut it = rings.iter();
    let outer = it.next().map_or(0.0, |r| ring_area(r));
    outer - it.map(|r| ring_area(r)).sum::<f64>()
}

fn point_in_ring(p: En, r: &[En]) -> bool {
    let mut inside = false;
    let n = r.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (r[i], r[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn point_in_poly(p: En, rings: &[Vec<En>]) -> bool {
    rings.first().is_some_and(|o| point_in_ring(p, o)) && !rings.iter().skip(1).any(|h| point_in_ring(p, h))
}

fn seg_dist(a: En, b: En, p: En) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

fn line_length(pts: &[En]) -> f64 {
    pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

/// The point `d` metres along a line.
fn along(pts: &[En], d: f64) -> En {
    let mut left = d;
    for w in pts.windows(2) {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if left <= l && l > 0.0 {
            let t = left / l;
            return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
        }
        left -= l;
    }
    *pts.last().unwrap_or(&[0.0, 0.0])
}

/// A line moved `off` metres to its left (each vertex along the average
/// of its segments' normals).
fn offset_line(pts: &[En], off: f64) -> Vec<En> {
    let n = pts.len();
    let normal = |a: En, b: En| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-9);
        [-dy / l, dx / l]
    };
    (0..n)
        .map(|i| {
            let a = if i > 0 { normal(pts[i - 1], pts[i]) } else { normal(pts[0], pts[1.min(n - 1)]) };
            let b = if i + 1 < n { normal(pts[i], pts[i + 1]) } else { a };
            let m = [a[0] + b[0], a[1] + b[1]];
            let l = m[0].hypot(m[1]).max(1e-9);
            // Miter, limited to twice the offset.
            let cos = ((a[0] * b[0] + a[1] * b[1] + 1.0) / 2.0).sqrt().max(0.5);
            [pts[i][0] + m[0] / l * off / cos, pts[i][1] + m[1] / l * off / cos]
        })
        .collect()
}

/// A ring shrunk by `d` metres (vertex offsets; good for building
/// footprints, rough on very concave ones).
pub fn inset_ring(r: &[En], d: f64) -> Vec<En> {
    // Inside is left of the edges when the ring turns anticlockwise.
    let mut signed = 0.0;
    for i in 0..r.len() {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        signed += p[0] * q[1] - q[0] * p[1];
    }
    let off = if signed > 0.0 { d } else { -d };
    let mut ring = r.to_vec();
    if ring.first() == ring.last() {
        ring.pop();
    }
    let n = ring.len();
    if n < 3 {
        return ring;
    }
    let mut closed = ring.clone();
    closed.insert(0, ring[n - 1]);
    closed.push(ring[0]);
    offset_line(&closed, off)[1..=n].to_vec()
}

/// The angle (radians) of a polygon's longest outline edge: its axis.
fn axis(rings: &[Vec<En>]) -> f64 {
    rings.first().map_or(0.0, |r| {
        r.windows(2).max_by(|a, b| (a[1][0] - a[0][0]).hypot(a[1][1] - a[0][1]).total_cmp(&(b[1][0] - b[0][0]).hypot(b[1][1] - b[0][1]))).map_or(0.0, |w| (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]))
    })
}

/// Bounds of rings.
fn ring_bounds(rings: &[Vec<En>]) -> [f64; 4] {
    rings.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// The pieces of a line inside a box (each segment clipped, Liang–Barsky).
fn clip_line(pts: &[En], b: [f64; 4]) -> Vec<Vec<En>> {
    let mut out: Vec<Vec<En>> = Vec::new();
    let mut cur: Vec<En> = Vec::new();
    for w in pts.windows(2) {
        let (a, c) = (w[0], w[1]);
        let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        let mut ok = true;
        for (p, q) in [(-dx, a[0] - b[0]), (dx, b[2] - a[0]), (-dy, a[1] - b[1]), (dy, b[3] - a[1])] {
            if p == 0.0 {
                if q < 0.0 {
                    ok = false;
                }
            } else {
                let t = q / p;
                if p < 0.0 {
                    t0 = t0.max(t);
                } else {
                    t1 = t1.min(t);
                }
            }
        }
        if !ok || t0 > t1 {
            if cur.len() >= 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            continue;
        }
        let s = [a[0] + dx * t0, a[1] + dy * t0];
        let e = [a[0] + dx * t1, a[1] + dy * t1];
        if cur.last() != Some(&s) {
            if cur.len() >= 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur = vec![s];
        }
        cur.push(e);
        if t1 < 1.0 {
            out.push(std::mem::take(&mut cur));
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

/// A small seeded random source (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

/// `n` random points inside a polygon.
fn scatter(rings: &[Vec<En>], n: usize, rng: &mut Rng) -> Vec<En> {
    let b = ring_bounds(rings);
    let mut out = Vec::new();
    let mut tries = 0;
    while out.len() < n && tries < n * 20 + 50 {
        tries += 1;
        let p = [rng.range(b[0], b[2]), rng.range(b[1], b[3])];
        if point_in_poly(p, rings) {
            out.push(p);
        }
    }
    out
}

/// Parallel lines `spacing` metres apart at `angle`, across `rings`'
/// bounds (clip them to the polygon with a mask).
fn hatch_lines(rings: &[Vec<En>], spacing: f64, angle: f64) -> Vec<[En; 2]> {
    let b = ring_bounds(rings);
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let r = (b[2] - b[0]).max(b[3] - b[1]) * 0.75 + spacing;
    let (s, co) = angle.sin_cos();
    let mut out = Vec::new();
    let mut y = -r;
    while y <= r {
        let a = [c[0] + (-r) * co - y * s, c[1] + (-r) * s + y * co];
        let z = [c[0] + r * co - y * s, c[1] + r * s + y * co];
        out.push([a, z]);
        y += spacing;
    }
    out
}

// ---------------------------------------------------------------- render

/// Draw the battle map of `sq` from loaded features.
pub fn render(f: &Features, sq: &Square) -> BattleMap {
    use style::*;
    let mut cv = Canvas::new(sq);
    let k = cv.k as f32;
    let mut rng = Rng(sq.seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);

    // ---- Areas: faint tints of their hue.
    let area_style = |class: &str, kind: &str| -> Option<(Color, Option<Color>)> {
        Some(match (class, kind) {
            (_, "leisure=pitch") => (col(GREEN, 0.12), Some(col(GREEN, 0.7))),
            (_, "amenity=parking") => (col(DIM, 0.12), Some(col(DIM, 0.45))),
            ("water", _) => (col(WATER_EDGE, 0.2), Some(col(WATER_EDGE, 0.85))),
            ("green" | "forest", _) => (col(CANOPY_EDGE, 0.1), Some(col(CANOPY_EDGE, 0.3))),
            ("farmland", _) => (col([150, 160, 80], 0.09), None),
            ("industrial", _) => (col([190, 120, 50], 0.09), None),
            ("commercial", _) => (col(VIOLET, 0.07), None),
            ("paved", _) => (col(DIM, 0.1), Some(col(DIM, 0.3))),
            _ => return None,
        })
    };
    let mut areas: Vec<&Feature> = f.areas.iter().collect();
    // Water and pitches over the land.
    areas.sort_by_key(|a| (a.class == "water", a.tag == "leisure=pitch"));
    for a in &areas {
        let Some((fc, edge)) = area_style(&a.class, &a.tag) else { continue };
        for rings in a.geom.polygons() {
            if let Some(p) = cv.poly(rings) {
                fill(&mut cv.pix, &p, fc);
                if let Some(e) = edge {
                    stroke(&mut cv.pix, &p, 1.2, e, LineCap::Butt, None);
                }
            }
        }
    }

    // ---- Surface patterns.
    surfaces(&mut cv, f, &mut rng);

    // ---- Roads: pavements and paths, then carriageways, then markings.
    let roads: Vec<&Feature> = f.roads.iter().filter(|r| !underground(&r.tag) && !matches!(r.class.as_str(), "proposed" | "construction" | "rest_area" | "raceway")).collect();
    {
        let mut layer = cv.blank();
        let edge = col(TEXT, 1.0);
        let body = col(DIM, 1.0);
        let bands: Vec<(Path, f32, LineCap)> = roads
            .iter()
            .flat_map(|r| {
                let (w, cap) = match (road_width(&r.class), walk_width(&r.class)) {
                    (Some(w), _) => (w + if w >= 5.0 { 2.0 * 2.5 } else { 1.2 }, LineCap::Butt),
                    (None, Some(w)) => (w, LineCap::Round),
                    _ => (0.0, LineCap::Butt),
                };
                r.geom.lines().into_iter().filter(move |_| w > 0.0).filter_map(|l| cv.line(l)).map(move |p| (p, (w * cv.k) as f32, cap)).collect::<Vec<_>>()
            })
            .collect();
        for (p, w, cap) in &bands {
            stroke(&mut layer, p, w + 2.0, edge, *cap, None);
        }
        for (p, w, cap) in &bands {
            stroke(&mut layer, p, *w, body, *cap, None);
        }
        lay(&mut cv.pix, &layer, 0.22);
    }
    {
        let mut layer = cv.blank();
        let lanes: Vec<(Path, f32)> = roads.iter().filter_map(|r| road_width(&r.class).map(|w| (r, w))).flat_map(|(r, w)| r.geom.lines().into_iter().filter_map(|l| cv.line(l)).map(move |p| (p, w as f32)).collect::<Vec<_>>()).collect();
        for (p, w) in &lanes {
            stroke(&mut layer, p, w * k + 2.4, col(DIM, 1.0), LineCap::Butt, None);
        }
        for (p, w) in &lanes {
            stroke(&mut layer, p, w * k, col([58, 66, 86], 1.0), LineCap::Butt, None);
        }
        lay(&mut cv.pix, &layer, 0.5);
        for r in &roads {
            let Some(w) = road_width(&r.class) else { continue };
            for l in r.geom.lines() {
                let Some(p) = cv.line(l) else { continue };
                if w >= 8.0 {
                    stroke(&mut cv.pix, &p, 1.4, col(AMBER, 0.8), LineCap::Butt, Some((6.0 * k, 5.0 * k)));
                } else if w >= 5.0 {
                    stroke(&mut cv.pix, &p, 1.0, col([107, 119, 153], 0.7), LineCap::Butt, Some((3.0 * k, 6.0 * k)));
                }
            }
        }
        for r in roads.iter().filter(|r| r.class == "steps" || r.class == "cycleway") {
            for l in r.geom.lines() {
                let Some(p) = cv.line(l) else { continue };
                if r.class == "steps" {
                    stroke(&mut cv.pix, &p, 2.4 * k, col(RAIL, 0.45), LineCap::Butt, Some((0.15 * k, 0.3 * k)));
                } else {
                    stroke(&mut cv.pix, &p, 2.0 * k, col(TEAL, 0.25), LineCap::Butt, None);
                    stroke(&mut cv.pix, &p, 1.0, col(TEAL, 0.8), LineCap::Butt, None);
                }
            }
        }
    }

    // ---- Rails: the bed, sleepers, two rails.
    for r in f.rails.iter().filter(|r| !underground(&r.tag)) {
        let tram = r.class == "tram";
        let (bed, rail) = if tram { (TRAM, TRAM) } else { (RAIL, [195, 202, 216]) };
        for l in r.geom.lines() {
            let Some(p) = cv.line(l) else { continue };
            stroke(&mut cv.pix, &p, 3.2 * k, col(bed, 0.12), LineCap::Butt, None);
            stroke(&mut cv.pix, &p, 2.5 * k, col(bed, 0.3), LineCap::Butt, Some((0.15 * k, 0.75 * k)));
            for off in [-0.72, 0.72] {
                if let Some(q) = cv.line(&offset_line(l, off)) {
                    stroke(&mut cv.pix, &q, 1.3, col(rail, 0.9), LineCap::Butt, None);
                }
            }
        }
    }

    // ---- Trees and bushes, barriers.
    trees(&mut cv, f, &roads, &mut rng);
    barriers(&mut cv, f);

    // ---- Buildings: shadow, roof by floors, edge, wall hint.
    {
        let mut shadow = cv.blank();
        for b in &f.buildings {
            let floors = b.num.max(1.0);
            let o = (0.6 + 0.45 * floors).min(6.0);
            for rings in b.geom.polygons() {
                let moved: Vec<Vec<En>> = rings.iter().map(|r| r.iter().map(|p| [p[0] + 0.7 * o, p[1] - o]).collect()).collect();
                if let Some(p) = cv.poly(&moved) {
                    fill(&mut shadow, &p, Color::BLACK);
                }
            }
        }
        lay(&mut cv.pix, &shadow, 0.3);
        for b in &f.buildings {
            let roof = battle_roof(b.num);
            for rings in b.geom.polygons() {
                let Some(p) = cv.poly(rings) else { continue };
                fill(&mut cv.pix, &p, col(roof, 0.78));
                stroke(&mut cv.pix, &p, 1.4, col(BUILDING_EDGE, 0.9), LineCap::Butt, None);
                if let Some(outer) = rings.first() {
                    if ring_area(outer) > 30.0 {
                        if let Some(q) = cv.poly(&[inset_ring(outer, 0.9)]) {
                            stroke(&mut cv.pix, &q, 0.6, col(BUILDING_EDGE, 0.45), LineCap::Butt, None);
                        }
                    }
                }
            }
        }
    }

    let labels = labels(f, sq);
    let blockers = blockers(f, sq);
    // Not premultiplied.
    let mut rgba = Vec::with_capacity(cv.pix.data().len());
    for px in cv.pix.pixels() {
        let c = px.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    BattleMap { width: cv.pix.width(), height: cv.pix.height(), rgba, labels, blockers }
}

/// Surface patterns over the area tints.
fn surfaces(cv: &mut Canvas, f: &Features, rng: &mut Rng) {
    use style::*;
    let k = cv.k as f32;
    let loose = ["gravel", "compacted", "fine_gravel", "unpaved", "ground", "dirt", "earth", "sand", "pebblestone", "mud"];
    let tiled = ["paving_stones", "sett", "cobblestone", "unhewn_cobblestone", "bricks", "concrete:plates", "grass_paver"];
    // Clip a pattern to a polygon: drawn on a layer, kept where the polygon is.
    let clipped = |cv: &mut Canvas, rings: &[Vec<En>], draw: &mut dyn FnMut(&Canvas, &mut Pixmap)| {
        let Some(shape) = cv.poly(rings) else { return };
        let mut layer = cv.blank();
        draw(cv, &mut layer);
        let mut mask = tiny_skia::Mask::new(layer.width(), layer.height()).expect("a mask");
        mask.fill_path(&shape, FillRule::EvenOdd, true, Transform::identity());
        let mut kept = cv.blank();
        kept.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&mask));
        lay(&mut cv.pix, &kept, 1.0);
    };
    let dots = |cv: &Canvas, layer: &mut Pixmap, rings: &[Vec<En>], per_m2: f64, rng: &mut Rng| {
        let n = (poly_area(rings) * per_m2).min(40_000.0) as usize;
        for p in scatter(rings, n, rng) {
            let (x, y) = cv.xy(p);
            if let Some(c) = PathBuilder::from_circle(x, y, (rng.range(0.04, 0.12) * cv.k) as f32) {
                fill(layer, &c, col([140, 120, 90], 0.55));
            }
        }
    };
    // Only the parts near the square (whole areas can be huge).
    let b = {
        let h = (cv.pix.width() as f64 / cv.k) / 2.0;
        let c = [cv.e0 + h, cv.n1 - h];
        [c[0] - h - 5.0, c[1] - h - 5.0, c[0] + h + 5.0, c[1] + h + 5.0]
    };
    let near = |rings: &[Vec<En>]| {
        let r = ring_bounds(rings);
        r[0] < b[2] && r[2] > b[0] && r[1] < b[3] && r[3] > b[1] && poly_area(rings) < 200_000.0
    };
    for s in &f.surfaces {
        for rings in s.geom.polygons() {
            if !near(rings) {
                continue;
            }
            let parking = s.class == "amenity=parking";
            let surf = s.tag.as_str();
            if loose.contains(&surf) {
                clipped(cv, rings, &mut |cv, l| dots(cv, l, rings, 1.2, &mut Rng(rng.0 ^ 0x5151)));
            } else if parking {
                let a = axis(rings);
                let tight = tiled.contains(&surf);
                clipped(cv, rings, &mut |cv, l| {
                    // Painted bays across the long axis, every 2.5 m.
                    for [p, q] in hatch_lines(rings, 2.5, a + std::f64::consts::FRAC_PI_2) {
                        if let Some(path) = cv.line(&[p, q]) {
                            stroke(l, &path, 1.0, col(DIM, 0.45), LineCap::Butt, None);
                        }
                    }
                    if tight {
                        for [p, q] in hatch_lines(rings, 1.0, a) {
                            if let Some(path) = cv.line(&[p, q]) {
                                stroke(l, &path, 0.5, col(DIM, 0.25), LineCap::Butt, None);
                            }
                        }
                    }
                });
            } else if !matches!(surf, "asphalt" | "concrete") {
                let a = axis(rings);
                clipped(cv, rings, &mut |cv, l| {
                    for ang in [a, a + std::f64::consts::FRAC_PI_2] {
                        for [p, q] in hatch_lines(rings, 1.5, ang) {
                            if let Some(path) = cv.line(&[p, q]) {
                                stroke(l, &path, 0.6, col(DIM, 0.3), LineCap::Butt, None);
                            }
                        }
                    }
                });
            }
        }
    }
    for a in &f.areas {
        for rings in a.geom.polygons() {
            if !near(rings) {
                continue;
            }
            match (a.class.as_str(), a.tag.as_str()) {
                (_, "leisure=pitch") => pitch(cv, rings),
                (_, "landuse=construction") => {
                    // Amber stripes along the edge.
                    clipped(cv, rings, &mut |cv, l| {
                        for [p, q] in hatch_lines(rings, 2.0, std::f64::consts::FRAC_PI_4) {
                            if let Some(path) = cv.line(&[p, q]) {
                                stroke(l, &path, 0.5 * k, col(AMBER, 0.3), LineCap::Butt, None);
                            }
                        }
                    });
                    if let Some(p) = cv.poly(rings) {
                        stroke(&mut cv.pix, &p, 1.6, col(AMBER, 0.85), LineCap::Butt, None);
                    }
                }
                (_, "landuse=brownfield" | "landuse=quarry" | "landuse=landfill") => clipped(cv, rings, &mut |cv, l| dots(cv, l, rings, 1.2, &mut Rng(rng.0 ^ 0x7777))),
                ("water", _) => {
                    // Short ripples.
                    let n = (poly_area(rings) / 25.0).min(4000.0) as usize;
                    for p in scatter(rings, n, rng) {
                        let len = rng.range(1.5, 4.0);
                        let pts = [[p[0] - len / 2.0, p[1]], [p[0] - len / 6.0, p[1] + 0.25], [p[0] + len / 6.0, p[1] - 0.25], [p[0] + len / 2.0, p[1]]];
                        if let Some(path) = cv.line(&pts) {
                            stroke(&mut cv.pix, &path, 0.9, col(WATER_EDGE, 0.45), LineCap::Round, None);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    // Unpaved tracks and paths: loose dots along them.
    for s in &f.path_surfaces {
        let soft = loose.contains(&s.tag.as_str()) || (s.class == "track" && s.tag.is_empty());
        if !soft {
            continue;
        }
        let half = match s.class.as_str() {
            "track" => 1.5,
            "service" => 2.0,
            "path" => 0.8,
            _ => 1.1,
        };
        for l in s.geom.lines() {
            let n = (line_length(l) * half * 2.0 * 1.2).min(5000.0) as usize;
            for _ in 0..n {
                let d = rng.range(0.0, line_length(l));
                let p = along(l, d);
                let q = along(l, (d + 0.5).min(line_length(l)));
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let len = dx.hypot(dy).max(1e-9);
                let o = rng.range(-half, half);
                let at = [p[0] - dy / len * o, p[1] + dx / len * o];
                let (x, y) = cv.xy(at);
                if let Some(c) = PathBuilder::from_circle(x, y, (rng.range(0.04, 0.12) * cv.k) as f32) {
                    fill(&mut cv.pix, &c, col([140, 120, 90], 0.55));
                }
            }
        }
    }
}

/// A pitch's markings: the outline 1 m in, the halfway line, the centre
/// circle and the goal boxes.
fn pitch(cv: &mut Canvas, rings: &[Vec<En>]) {
    let a = axis(rings);
    let Some(outer) = rings.first() else { return };
    let c = {
        let b = ring_bounds(rings);
        [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
    };
    let (s, co) = a.sin_cos();
    let rot = |p: En| [(p[0] - c[0]) * co + (p[1] - c[1]) * s, -(p[0] - c[0]) * s + (p[1] - c[1]) * co];
    let back = |p: En| [c[0] + p[0] * co - p[1] * s, c[1] + p[0] * s + p[1] * co];
    let q: Vec<En> = outer.iter().map(|p| rot(*p)).collect();
    let b = ring_bounds(&[q]);
    let (x0, y0, x1, y1) = (b[0] + 1.0, b[1] + 1.0, b[2] - 1.0, b[3] - 1.0);
    if x1 - x0 < 8.0 || y1 - y0 < 4.0 {
        return;
    }
    let mx = (x0 + x1) / 2.0;
    let my = (y0 + y1) / 2.0;
    let r = (y1 - y0).min(x1 - x0) * 0.12;
    let gw = (y1 - y0) * 0.4;
    let mut shapes: Vec<Vec<En>> = vec![
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
        vec![[mx, y0], [mx, y1]],
        (0..=32).map(|i| {
            let t = i as f64 / 32.0 * std::f64::consts::TAU;
            [mx + r * t.cos(), my + r * t.sin()]
        }).collect(),
    ];
    for (xa, sgn) in [(x0, 1.0), (x1, -1.0)] {
        shapes.push(vec![[xa, my - gw / 2.0], [xa + sgn * gw * 0.6, my - gw / 2.0], [xa + sgn * gw * 0.6, my + gw / 2.0], [xa, my + gw / 2.0]]);
    }
    for sh in shapes {
        let pts: Vec<En> = sh.into_iter().map(back).collect();
        if let Some(p) = cv.line(&pts) {
            stroke(&mut cv.pix, &p, 1.4, col(style::DIM, 0.8), LineCap::Butt, None);
        }
    }
}

/// A tree: (where, crown radius, a bush).
type Tree = (En, f64, bool);

/// A crown: its circles, a bush, its centre and radius.
type Crown = (Vec<(En, f64)>, bool, En, f64);

/// Trees and bushes: the real ones, then fill in woods, parks and scrub;
/// crowns merged into one canopy.
fn trees(cv: &mut Canvas, f: &Features, roads: &[&Feature], rng: &mut Rng) {
    use style::*;
    let mut out: Vec<Tree> = Vec::new();
    for t in &f.trees {
        match t.class.as_str() {
            "row" if t.geom.lines().is_empty() => {
                // Rows come as their trees too.
                for p in t.geom.points() {
                    out.push((p, rng.range(2.2, 3.2), false));
                }
            }
            "row" => {
                for l in t.geom.lines() {
                    let mut d = 2.0;
                    while d < line_length(l) {
                        out.push((along(l, d), rng.range(2.2, 3.2), false));
                        d += 7.0;
                    }
                }
            }
            kind => {
                for p in t.geom.points() {
                    let bush = kind == "shrub";
                    out.push((p, if bush { rng.range(0.8, 1.4) } else { rng.range(2.0, 3.4) }, bush));
                }
            }
        }
    }
    let real: Vec<En> = out.iter().map(|t| t.0).collect();
    // What fill stays off: buildings and carriageways.
    let blocked = |p: En| {
        f.buildings.iter().any(|b| {
            b.geom.polygons().iter().any(|rings| {
                let bb = ring_bounds(rings);
                p[0] >= bb[0] - 1.0 && p[0] <= bb[2] + 1.0 && p[1] >= bb[1] - 1.0 && p[1] <= bb[3] + 1.0 && point_in_poly(p, rings)
            })
        }) || roads.iter().any(|r| road_width(&r.class).is_some_and(|w| r.geom.lines().iter().any(|l| l.windows(2).any(|s| seg_dist(s[0], s[1], p) < w / 2.0 + 0.5))))
    };
    let sq = {
        let h = (cv.pix.width() as f64 / cv.k) / 2.0;
        let c = [cv.e0 + h, cv.n1 - h];
        [c[0] - h - 4.0, c[1] - h - 4.0, c[0] + h + 4.0, c[1] + h + 4.0]
    };
    let woody = ["landuse=forest", "natural=wood"];
    let parks = ["leisure=park", "landuse=cemetery", "leisure=garden"];
    let grassy = ["landuse=grass", "landuse=meadow", "natural=grassland", "landuse=village_green", "landuse=recreation_ground", "landuse=greenfield"];
    let scrub = ["natural=scrub", "natural=shrubbery", "landuse=orchard"];
    for a in &f.areas {
        let (per, rr, bush) = if woody.contains(&a.tag.as_str()) {
            (22.0, (2.4, 3.6), false)
        } else if parks.contains(&a.tag.as_str()) {
            (70.0, (2.0, 3.4), false)
        } else if grassy.contains(&a.tag.as_str()) {
            (400.0, (2.0, 3.2), false)
        } else if scrub.contains(&a.tag.as_str()) {
            (14.0, (0.8, 1.6), true)
        } else {
            continue;
        };
        for rings in a.geom.polygons() {
            // Only the part in the square.
            let bb = ring_bounds(rings);
            let ib = [bb[0].max(sq[0]), bb[1].max(sq[1]), bb[2].min(sq[2]), bb[3].min(sq[3])];
            if ib[0] >= ib[2] || ib[1] >= ib[3] {
                continue;
            }
            let want = ((ib[2] - ib[0]) * (ib[3] - ib[1]) * (poly_area(rings) / ((bb[2] - bb[0]) * (bb[3] - bb[1])).max(1.0)) / per).min(3000.0) as usize;
            let mut kept: Vec<Tree> = Vec::new();
            let mut tries = 0;
            while kept.len() < want && tries < want * 12 + 20 {
                tries += 1;
                let p = [rng.range(ib[0], ib[2]), rng.range(ib[1], ib[3])];
                if !point_in_poly(p, rings) || blocked(p) {
                    continue;
                }
                if !bush && real.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 4.0) {
                    continue;
                }
                let r = rng.range(rr.0, rr.1);
                if kept.iter().rev().take(300).any(|(q, c, _)| (q[0] - p[0]).hypot(q[1] - p[1]) < (r + c) * 0.75) {
                    continue;
                }
                kept.push((p, r, bush));
            }
            out.extend(kept);
        }
    }
    // Crowns: a circle of 0.8 r and a few lobes.
    let crowns: Vec<Crown> = out
        .iter()
        .map(|(p, r, bush)| {
            let mut parts = vec![(*p, r * 0.8)];
            let n = 3 + (rng.next() * 3.0) as usize;
            for _ in 0..n {
                let a = rng.range(0.0, std::f64::consts::TAU);
                let d = r * rng.range(0.25, 0.5);
                parts.push(([p[0] + a.cos() * d, p[1] + a.sin() * d], r * rng.range(0.45, 0.65)));
            }
            (parts, *bush, *p, *r)
        })
        .collect();
    for bushes in [true, false] {
        let set: Vec<&Crown> = crowns.iter().filter(|c| c.1 == bushes).collect();
        if set.is_empty() {
            continue;
        }
        // Shadow, then one merged canopy with an edge.
        if !bushes {
            let mut shadow = cv.blank();
            for (parts, ..) in &set {
                for (c, r) in parts {
                    if let Some(p) = cv.circle([c[0] + 1.2, c[1] - 1.5], *r) {
                        fill(&mut shadow, &p, Color::BLACK);
                    }
                }
            }
            lay(&mut cv.pix, &shadow, 0.22);
        }
        let mut canopy = cv.blank();
        let edge = if bushes { col([42, 143, 85], 1.0) } else { col(CANOPY_EDGE, 1.0) };
        let body = if bushes { col([30, 110, 64], 1.0) } else { col(CANOPY_INNER, 1.0) };
        let e = (1.4 / cv.k).max(0.08);
        for (parts, ..) in &set {
            for (c, r) in parts {
                if let Some(p) = cv.circle(*c, r + e) {
                    fill(&mut canopy, &p, edge);
                }
            }
        }
        for (parts, ..) in &set {
            for (c, r) in parts {
                if let Some(p) = cv.circle(*c, *r) {
                    fill(&mut canopy, &p, body);
                }
            }
        }
        // Each crown keeps a faint outline and a lit spot, so single trees
        // read inside a wood.
        for (_, _, c, r) in &set {
            if let Some(p) = cv.circle(*c, r * 0.8) {
                stroke(&mut canopy, &p, 0.8, edge, LineCap::Butt, None);
            }
            if let Some(p) = cv.circle([c[0] - r * 0.3, c[1] + r * 0.3], r * 0.35) {
                fill(&mut canopy, &p, col(CANOPY_EDGE, 1.0));
            }
        }
        lay(&mut cv.pix, &canopy, if bushes { 0.45 } else { 0.5 });
    }
}

/// Walls, fences, hedges, gates.
fn barriers(cv: &mut Canvas, f: &Features) {
    use style::*;
    let k = cv.k as f32;
    for b in &f.barriers {
        for l in b.geom.lines().into_iter().chain(b.geom.polygons().into_iter().filter_map(|r| r.first())) {
            let Some(p) = cv.line(l) else { continue };
            match b.class.as_str() {
                "wall" | "city_wall" => {
                    stroke(&mut cv.pix, &p, 0.5 * k + 1.6, col(TEXT, 0.9), LineCap::Butt, None);
                    stroke(&mut cv.pix, &p, 0.5 * k, col(DIM, 1.0), LineCap::Butt, None);
                }
                "retaining_wall" => {
                    stroke(&mut cv.pix, &p, 2.0, col(DIM, 0.9), LineCap::Butt, None);
                    if let Some(q) = cv.line(&offset_line(l, -0.5)) {
                        stroke(&mut cv.pix, &q, 0.9, col(DIM, 0.6), LineCap::Round, Some((1.0, 2.5)));
                    }
                }
                "fence" | "guard_rail" | "railing" => stroke(&mut cv.pix, &p, 1.0, col(RAIL, 0.85), LineCap::Butt, Some((4.0, 2.0))),
                "hedge" => {
                    stroke(&mut cv.pix, &p, 1.2 * k + 1.6, col(CANOPY_EDGE, 0.7), LineCap::Round, None);
                    stroke(&mut cv.pix, &p, 1.2 * k, col([15, 58, 34], 0.6), LineCap::Round, None);
                }
                "gate" => stroke(&mut cv.pix, &p, 2.0, col(GOLD, 0.95), LineCap::Butt, None),
                _ => {}
            }
        }
    }
}

/// What blocks sight: building outlines, walls, city walls and hedges
/// within the square (and a little around it).
fn blockers(f: &Features, sq: &Square) -> Vec<(Vec<[f64; 2]>, bool)> {
    let b = sq.bounds();
    let near = |pts: &[En]| pts.iter().any(|p| p[0] >= b[0] - 10.0 && p[0] <= b[2] + 10.0 && p[1] >= b[1] - 10.0 && p[1] <= b[3] + 10.0);
    let local = |pts: &[En]| pts.iter().map(|p| [p[0] - b[0], b[3] - p[1]]).collect::<Vec<_>>();
    let mut out = Vec::new();
    for bd in &f.buildings {
        for rings in bd.geom.polygons() {
            if let Some(r) = rings.first().filter(|r| near(r)) {
                out.push((local(r), true));
            }
        }
    }
    for w in f.barriers.iter().filter(|w| matches!(w.class.as_str(), "wall" | "city_wall" | "hedge")) {
        for l in w.geom.lines() {
            if near(l) {
                out.push((local(l), false));
            }
        }
    }
    out
}

/// Labels for the GM: places (2080 names), street names, floors.
fn labels(f: &Features, sq: &Square) -> Vec<MapLabel> {
    let b = sq.bounds();
    let kk = sq.size / 200.0;
    let inner = [b[0] + 6.0 * kk, b[1] + 6.0 * kk, b[2] - 6.0 * kk, b[3] - 6.0 * kk];
    let inside = |p: En| p[0] >= inner[0] && p[0] <= inner[2] && p[1] >= inner[1] && p[1] <= inner[3];
    let local = |p: En| [p[0] - b[0], b[3] - p[1]];
    let mut out = Vec::new();
    // Places, by priority, kept apart.
    let mut pois: Vec<&Feature> = f.pois.iter().collect();
    pois.sort_by(|a, b| b.num.total_cmp(&a.num));
    let mut placed: Vec<En> = Vec::new();
    for p in pois {
        let Some(at) = p.geom.points().first().copied() else { continue };
        if !inside(at) || placed.iter().any(|q| (q[0] - at[0]).hypot(q[1] - at[1]) < 14.0 * kk) {
            continue;
        }
        let name = if p.name.is_empty() { p.class.clone() } else { p.name.clone() };
        if name.is_empty() {
            continue;
        }
        placed.push(at);
        let what = if p.class != name { p.class.clone() } else { String::new() };
        out.push(MapLabel { at: local(at), text: name, kind: LabelKind::Place { owner: p.tag.clone(), what } });
    }
    // Street names along the longest visible piece of each street.
    let mut done: Vec<String> = Vec::new();
    let mut named: Vec<(&String, Vec<En>)> = Vec::new();
    for r in &f.roads {
        if r.name.is_empty() || (road_width(&r.class).is_none() && r.class != "pedestrian") || underground(&r.tag) {
            continue;
        }
        for l in r.geom.lines() {
            for pts in clip_line(l, inner) {
                named.push((&r.name, pts));
            }
        }
    }
    named.sort_by(|a, b| line_length(&b.1).total_cmp(&line_length(&a.1)));
    for (name, pts) in named {
        if done.contains(name) || line_length(&pts) < 30.0 * kk {
            continue;
        }
        done.push(name.clone());
        out.push(MapLabel { at: local(along(&pts, line_length(&pts) / 2.0)), text: name.to_uppercase(), kind: LabelKind::Street });
    }
    // Floors on footprints over 60 m².
    for bd in &f.buildings {
        for rings in bd.geom.polygons() {
            if poly_area(rings) <= 60.0 {
                continue;
            }
            let bb = ring_bounds(rings);
            let c = [(bb[0] + bb[2]) / 2.0, (bb[1] + bb[3]) / 2.0];
            if inside(c) && point_in_poly(c, rings) {
                out.push(MapLabel { at: local(c), text: format!("{}F", bd.num.max(1.0).round()), kind: LabelKind::Floors });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Geom;

    fn feature(class: &str, tag: &str, num: f64, geom: Geom) -> Feature {
        Feature { fid: 0, class: class.into(), name: String::new(), other: String::new(), num, tag: tag.into(), osm_id: None, geom }
    }

    /// A hand-made square: a road through it, a building beside it, a
    /// tree, a park, a wall and a place; drawn, labelled.
    #[test]
    fn a_square_from_hand_made_features() {
        let sq = Square { center: [100.0, 100.0], size: 80.0, cell: 2.0, seed: 7 };
        let mut road = feature("residential", "", 0.0, Geom::Line(vec![[60.0, 100.0], [140.0, 100.0]]));
        road.name = "Main street".into();
        let house = feature("house", "", 4.0, Geom::Polygon(vec![vec![[110.0, 110.0], [130.0, 110.0], [130.0, 125.0], [110.0, 125.0], [110.0, 110.0]]]));
        let tree = feature("tree", "", 0.0, Geom::Point([80.0, 120.0]));
        let park = feature("green", "leisure=park", 0.0, Geom::Polygon(vec![vec![[65.0, 65.0], [95.0, 65.0], [95.0, 92.0], [65.0, 92.0], [65.0, 65.0]]]));
        let wall = feature("wall", "", 0.0, Geom::Line(vec![[105.0, 70.0], [135.0, 70.0]]));
        let mut place = feature("Street doc", "independent", 5.0, Geom::Point([120.0, 117.0]));
        place.name = "Doc Example".into();
        let f = Features { areas: vec![park], roads: vec![road], buildings: vec![house], trees: vec![tree], barriers: vec![wall], pois: vec![place], ..Default::default() };
        let m = render(&f, &sq);
        assert_eq!((m.width, m.height), (40 * 70, 40 * 70));
        assert_eq!(m.rgba.len(), (m.width * m.height * 4) as usize);
        let at = |e: f64, n: f64| {
            let x = ((e - 60.0) * 35.0) as usize;
            let y = ((140.0 - n) * 35.0) as usize;
            let i = (y * m.width as usize + x) * 4;
            [m.rgba[i], m.rgba[i + 1], m.rgba[i + 2], m.rgba[i + 3]]
        };
        // The road is drawn, the corner far from everything is empty
        // (the app's ground shows through).
        assert!(at(100.0, 100.0)[3] > 60, "the carriageway: {:?}", at(100.0, 100.0));
        assert_eq!(at(138.0, 138.0)[3], 0, "nothing in the corner");
        // The building's roof is opaque enough to hide the ground.
        assert!(at(120.0, 118.0)[3] > 200, "the roof: {:?}", at(120.0, 118.0));
        // The park got trees (the canopy is green).
        let green = (0..30).flat_map(|i| (0..27).map(move |j| (66.0 + i as f64, 66.0 + j as f64))).any(|(e, n)| {
            let c = at(e, n);
            c[1] > c[0] && c[1] > c[2] && c[3] > 90
        });
        assert!(green, "trees in the park");
        // Labels: the place, the street, the floors; in metres from the top left.
        let kinds: Vec<&LabelKind> = m.labels.iter().map(|l| &l.kind).collect();
        assert!(kinds.contains(&&LabelKind::Street) && kinds.contains(&&LabelKind::Floors), "{:?}", m.labels);
        let doc = m.labels.iter().find(|l| l.text == "Doc Example").expect("the place");
        assert!((doc.at[0] - 60.0).abs() < 1e-9 && (doc.at[1] - 23.0).abs() < 1e-9, "{:?}", doc.at);
        assert!(m.labels.iter().any(|l| l.text == "4F"));
        assert!(m.labels.iter().any(|l| l.text == "MAIN STREET"));
    }

    /// A real city's square, when `CHUMMER_CITY` and `CHUMMER_BATTLE_AT`
    /// ("lat,lon[,size,cell]") are set: written as PNGs over a dark and a
    /// light ground to `CHUMMER_BATTLE_OUT` (or the temp folder) to look at.
    #[test]
    fn a_real_square_when_asked() {
        let (Some(dir), Some(at)) = (std::env::var_os("CHUMMER_CITY"), std::env::var("CHUMMER_BATTLE_AT").ok()) else { return };
        let v: Vec<f64> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let sq = Square { center: crate::proj::forward([v[1], v[0]]), size: *v.get(2).unwrap_or(&200.0), cell: *v.get(3).unwrap_or(&5.0), seed: 1 };
        let city = crate::City::open(std::path::Path::new(&dir)).unwrap();
        let t = std::time::Instant::now();
        let m = generate(&city.reader().unwrap(), &sq).unwrap();
        eprintln!("{} × {} in {:?}, {} labels", m.width, m.height, t.elapsed(), m.labels.len());
        let out = std::env::var_os("CHUMMER_BATTLE_OUT").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        for (name, ground) in [("dark", [26u8, 28, 34]), ("light", [246, 247, 250])] {
            let mut img = image::RgbaImage::new(m.width, m.height);
            for (i, px) in img.pixels_mut().enumerate() {
                let s = &m.rgba[i * 4..i * 4 + 4];
                let a = s[3] as f32 / 255.0;
                let mix = |c: usize| (s[c] as f32 * a + ground[c] as f32 * (1.0 - a)) as u8;
                *px = image::Rgba([mix(0), mix(1), mix(2), 255]);
            }
            img.save(out.join(format!("battle-{name}.png"))).unwrap();
        }
    }

    #[test]
    fn insets_shrink_a_square() {
        let r = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let i = inset_ring(&r, 1.0);
        assert!(i.iter().all(|p| (p[0] - 1.0).abs() < 1e-6 || (p[0] - 9.0).abs() < 1e-6), "{i:?}");
        // Clockwise too.
        let mut cw = r.clone();
        cw.reverse();
        let i = inset_ring(&cw, 1.0);
        assert!(i.iter().all(|p| p[0] > 0.5 && p[0] < 9.5 && p[1] > 0.5 && p[1] < 9.5), "{i:?}");
    }
}
