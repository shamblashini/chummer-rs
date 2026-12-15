//! A battle map of a square of the city: the ground drawn into a picture
//! (areas and their surfaces, roads and pavements as real-width bands,
//! rails), and what stands on it as shapes for the scene (buildings with
//! their floors, walls, fences and hedges, trees and bushes), so they can
//! be moved, changed and deleted, block sight, and follow the app's theme.
//!
//! The picture has no background and translucent fills, so the app's
//! own ground shows through: it reads on a light or a dark theme. It is
//! drawn in tiles, so a sharp picture of a big square stays light on
//! memory.

use tiny_skia::{BlendMode, Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Stroke, StrokeDash, Transform};

use crate::city::{CityError, Feature, Layer, Reader};
use crate::geom::En;
use crate::style;

/// The picture's side at most (pixels), and its sharpness at most
/// (pixels a metre): up to about 100 m at 48 a metre, larger areas less.
pub const MAX_SIDE: f64 = 5000.0;
pub const MAX_PX_PER_M: f64 = 48.0;
/// Tiles drawn at a time (pixels).
const TILE: u32 = 2048;

/// The grid square of battle maps (metres): Shadowrun's 2 m.
pub const CELL: f64 = 2.0;
/// The largest area a battle map covers (metres a side).
pub const MAX_AREA_SIDE: f64 = 400.0;

/// What to draw: an area of the city (metres: min e, min n, max e, max n).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Square {
    pub bounds: [f64; 4],
    /// Where random fill trees go.
    pub seed: u64,
}

impl Square {
    /// An area from two corners (any order).
    pub fn from_corners(a: En, b: En, seed: u64) -> Square {
        Square { bounds: [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])], seed }
    }

    /// The area in metres: min e, min n, max e, max n.
    pub fn bounds(&self) -> [f64; 4] {
        self.bounds
    }

    pub fn width(&self) -> f64 {
        self.bounds[2] - self.bounds[0]
    }

    pub fn height(&self) -> f64 {
        self.bounds[3] - self.bounds[1]
    }

    /// The picture's pixels a metre (at most `MAX_SIDE` pixels a side).
    pub fn px_per_m(&self) -> f64 {
        (MAX_SIDE / self.width().max(self.height()).max(1.0)).min(MAX_PX_PER_M)
    }
}

/// What stands on the ground, in metres from the square's top left
/// corner, y down (the battle scene's units), clipped to the square.
#[derive(Debug, Clone, PartialEq)]
pub enum MapShape {
    /// An outline and its 2080 floors.
    Building { outline: Vec<[f64; 2]>, floors: f64 },
    /// A wall, fence or hedge ("wall", "fence", "hedge").
    Barrier { points: Vec<[f64; 2]>, kind: &'static str },
    /// A tree or bush: where, its crown's radius.
    Tree { at: [f64; 2], r: f64, bush: bool },
}

/// A generated battle map: the ground picture (RGBA, not premultiplied)
/// and the shapes on it.
pub struct BattleMap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub shapes: Vec<MapShape>,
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

/// Metres to the pixels of one tile of the picture.
#[derive(Debug, Clone, Copy)]
struct Frame {
    e0: f64,
    n1: f64,
    /// Pixels a metre.
    k: f64,
    /// The tile's top left in the picture (pixels).
    ox: f64,
    oy: f64,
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

impl Frame {
    fn xy(&self, p: En) -> (f32, f32) {
        (((p[0] - self.e0) * self.k - self.ox) as f32, ((self.n1 - p[1]) * self.k - self.oy) as f32)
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

    /// Whether metres box `b` touches this tile (`w`, `h` pixels).
    fn touches(&self, b: [f64; 4], w: u32, h: u32) -> bool {
        let (x0, y0) = self.xy([b[0], b[3]]);
        let (x1, y1) = self.xy([b[2], b[1]]);
        x1 >= -4.0 && y1 >= -4.0 && x0 <= w as f32 + 4.0 && y0 <= h as f32 + 4.0
    }
}

fn fill(pix: &mut Pixmap, path: &Path, c: Color, mask: Option<&Mask>) {
    pix.fill_path(path, &paint(c), FillRule::EvenOdd, Transform::identity(), mask);
}

/// Stroke `width` pixels; `dash` (on, off) in pixels.
fn stroke(pix: &mut Pixmap, path: &Path, width: f32, c: Color, cap: LineCap, dash: Option<(f32, f32)>, mask: Option<&Mask>) {
    let s = Stroke { width, line_cap: cap, line_join: LineJoin::Round, dash: dash.and_then(|(a, b)| StrokeDash::new(vec![a.max(0.1), b.max(0.1)], 0.0)), ..Default::default() };
    pix.stroke_path(path, &paint(c), &s, Transform::identity(), mask);
}

/// Lay `layer` on `under` at `opacity`.
fn lay(under: &mut Pixmap, layer: &Pixmap, opacity: f32) {
    under.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { opacity, blend_mode: BlendMode::SourceOver, ..Default::default() }, Transform::identity(), None);
}

/// A random source for one feature (the same in every tile).
fn feature_rng(seed: u64, fid: i64) -> Rng {
    Rng((seed ^ (fid as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0x2545_F491_4F6C_DD1D) | 1)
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

/// Draw the battle map of `sq`: the ground, tile by tile, and the shapes.
pub fn render(f: &Features, sq: &Square) -> BattleMap {
    let k = sq.px_per_m();
    let (wpx, hpx) = ((sq.width() * k).round().max(1.0) as u32, (sq.height() * k).round().max(1.0) as u32);
    let b = sq.bounds();
    let mut rgba = vec![0u8; wpx as usize * hpx as usize * 4];
    let mut ty = 0;
    while ty < hpx {
        let mut tx = 0;
        while tx < wpx {
            let (w, h) = (TILE.min(wpx - tx), TILE.min(hpx - ty));
            let fr = Frame { e0: b[0], n1: b[3], k, ox: tx as f64, oy: ty as f64 };
            let mut pix = Pixmap::new(w, h).expect("a tile");
            ground(&mut pix, &fr, f, sq.seed);
            // Into the picture, not premultiplied.
            for (y, row) in pix.pixels().chunks(w as usize).enumerate() {
                let at = ((ty as usize + y) * wpx as usize + tx as usize) * 4;
                for (x, px) in row.iter().enumerate() {
                    let c = px.demultiply();
                    rgba[at + x * 4..at + x * 4 + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
                }
            }
            tx += TILE;
        }
        ty += TILE;
    }
    BattleMap { width: wpx, height: hpx, rgba, shapes: shapes(f, sq) }
}

/// One tile of the ground: areas, surfaces, roads, rails.
fn ground(pix: &mut Pixmap, fr: &Frame, f: &Features, seed: u64) {
    use style::*;
    let k = fr.k as f32;
    let (w, h) = (pix.width(), pix.height());
    let blank = || Pixmap::new(w, h).expect("a layer");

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
    let line_w = (k / 12.0).clamp(1.0, 3.0);
    for a in &areas {
        let Some((fc, edge)) = area_style(&a.class, &a.tag) else { continue };
        for rings in a.geom.polygons() {
            if !fr.touches(ring_bounds(rings), w, h) {
                continue;
            }
            if let Some(p) = fr.poly(rings) {
                fill(pix, &p, fc, None);
                if let Some(e) = edge {
                    stroke(pix, &p, line_w * 1.2, e, LineCap::Butt, None, None);
                }
            }
        }
    }

    // ---- Surface patterns.
    surfaces(pix, fr, f, seed);

    // ---- Roads: pavements and paths, then carriageways, then markings.
    let roads: Vec<&Feature> = f.roads.iter().filter(|r| !underground(&r.tag) && !matches!(r.class.as_str(), "proposed" | "construction" | "rest_area" | "raceway")).collect();
    {
        let mut layer = blank();
        let bands: Vec<(Path, f32, LineCap)> = roads
            .iter()
            .flat_map(|r| {
                let (wd, cap) = match (road_width(&r.class), walk_width(&r.class)) {
                    (Some(wd), _) => (wd + if wd >= 5.0 { 2.0 * 2.5 } else { 1.2 }, LineCap::Butt),
                    (None, Some(wd)) => (wd, LineCap::Round),
                    _ => (0.0, LineCap::Butt),
                };
                r.geom.lines().into_iter().filter(move |_| wd > 0.0).filter_map(|l| fr.line(l)).map(move |p| (p, (wd * fr.k) as f32, cap)).collect::<Vec<_>>()
            })
            .collect();
        for (p, wd, cap) in &bands {
            stroke(&mut layer, p, wd + 2.0 * line_w, col(TEXT, 1.0), *cap, None, None);
        }
        for (p, wd, cap) in &bands {
            stroke(&mut layer, p, *wd, col(DIM, 1.0), *cap, None, None);
        }
        lay(pix, &layer, 0.22);
    }
    {
        let mut layer = blank();
        let lanes: Vec<(Path, f32)> = roads.iter().filter_map(|r| road_width(&r.class).map(|wd| (r, wd))).flat_map(|(r, wd)| r.geom.lines().into_iter().filter_map(|l| fr.line(l)).map(move |p| (p, wd as f32)).collect::<Vec<_>>()).collect();
        for (p, wd) in &lanes {
            stroke(&mut layer, p, wd * k + 2.4 * line_w, col(DIM, 1.0), LineCap::Butt, None, None);
        }
        for (p, wd) in &lanes {
            stroke(&mut layer, p, wd * k, col([58, 66, 86], 1.0), LineCap::Butt, None, None);
        }
        lay(pix, &layer, 0.5);
        for r in &roads {
            let Some(wd) = road_width(&r.class) else { continue };
            for l in r.geom.lines() {
                let Some(p) = fr.line(l) else { continue };
                if wd >= 8.0 {
                    stroke(pix, &p, 0.12 * k, col(AMBER, 0.8), LineCap::Butt, Some((6.0 * k, 5.0 * k)), None);
                } else if wd >= 5.0 {
                    stroke(pix, &p, 0.08 * k, col([107, 119, 153], 0.7), LineCap::Butt, Some((3.0 * k, 6.0 * k)), None);
                }
            }
        }
        for r in roads.iter().filter(|r| r.class == "steps" || r.class == "cycleway") {
            for l in r.geom.lines() {
                let Some(p) = fr.line(l) else { continue };
                if r.class == "steps" {
                    stroke(pix, &p, 2.4 * k, col(RAIL, 0.45), LineCap::Butt, Some((0.15 * k, 0.3 * k)), None);
                } else {
                    stroke(pix, &p, 2.0 * k, col(TEAL, 0.25), LineCap::Butt, None, None);
                    stroke(pix, &p, line_w, col(TEAL, 0.8), LineCap::Butt, None, None);
                }
            }
        }
    }

    // ---- Rails: the bed, sleepers, two rails.
    for r in f.rails.iter().filter(|r| !underground(&r.tag)) {
        let tram = r.class == "tram";
        let (bed, rail) = if tram { (TRAM, TRAM) } else { (RAIL, [195, 202, 216]) };
        for l in r.geom.lines() {
            let Some(p) = fr.line(l) else { continue };
            stroke(pix, &p, 3.2 * k, col(bed, 0.12), LineCap::Butt, None, None);
            stroke(pix, &p, 2.5 * k, col(bed, 0.3), LineCap::Butt, Some((0.15 * k, 0.75 * k)), None);
            for off in [-0.72, 0.72] {
                if let Some(q) = fr.line(&offset_line(l, off)) {
                    stroke(pix, &q, (0.1 * k).max(1.3), col(rail, 0.9), LineCap::Butt, None, None);
                }
            }
        }
    }
}

/// Surface patterns over the area tints, kept inside their areas.
fn surfaces(pix: &mut Pixmap, fr: &Frame, f: &Features, seed: u64) {
    use style::*;
    let k = fr.k as f32;
    let (w, h) = (pix.width(), pix.height());
    let loose = ["gravel", "compacted", "fine_gravel", "unpaved", "ground", "dirt", "earth", "sand", "pebblestone", "mud"];
    let tiled = ["paving_stones", "sett", "cobblestone", "unhewn_cobblestone", "bricks", "concrete:plates", "grass_paver"];
    let fine = (k / 30.0).clamp(0.5, 1.5);
    // A pattern drawn through a mask of its area.
    let masked = |pix: &mut Pixmap, rings: &[Vec<En>], draw: &mut dyn FnMut(&mut Pixmap, &Mask)| {
        let Some(shape) = fr.poly(rings) else { return };
        let mut mask = Mask::new(w, h).expect("a mask");
        mask.fill_path(&shape, FillRule::EvenOdd, true, Transform::identity());
        draw(pix, &mask);
    };
    let dots = |pix: &mut Pixmap, mask: Option<&Mask>, rings: &[Vec<En>], per_m2: f64, rng: &mut Rng| {
        let n = (poly_area(rings) * per_m2).min(40_000.0) as usize;
        for p in scatter(rings, n, rng) {
            let (x, y) = fr.xy(p);
            if x < -4.0 || y < -4.0 || x > w as f32 + 4.0 || y > h as f32 + 4.0 {
                continue;
            }
            if let Some(c) = PathBuilder::from_circle(x, y, (rng.range(0.04, 0.12) * fr.k) as f32) {
                fill(pix, &c, col([140, 120, 90], 0.55), mask);
            }
        }
    };
    let lines = |pix: &mut Pixmap, mask: &Mask, segs: Vec<[En; 2]>, width: f32, c: Color| {
        for [a, b] in segs {
            if let Some(path) = fr.line(&[a, b]) {
                stroke(pix, &path, width, c, LineCap::Butt, None, Some(mask));
            }
        }
    };
    // Only areas near the tile (whole areas can be huge).
    let near = |rings: &[Vec<En>]| fr.touches(ring_bounds(rings), w, h) && poly_area(rings) < 200_000.0;
    for s in &f.surfaces {
        for rings in s.geom.polygons() {
            if !near(rings) {
                continue;
            }
            let parking = s.class == "amenity=parking";
            let surf = s.tag.as_str();
            if loose.contains(&surf) {
                masked(pix, rings, &mut |pix, m| dots(pix, Some(m), rings, 1.2, &mut feature_rng(seed, s.fid)));
            } else if parking {
                let a = axis(rings);
                let tight = tiled.contains(&surf);
                masked(pix, rings, &mut |pix, m| {
                    // Painted bays across the long axis, every 2.5 m.
                    lines(pix, m, hatch_lines(rings, 2.5, a + std::f64::consts::FRAC_PI_2), 0.08 * k, col(DIM, 0.5));
                    if tight {
                        lines(pix, m, hatch_lines(rings, 1.0, a), fine, col(DIM, 0.25));
                    }
                });
            } else if !matches!(surf, "asphalt" | "concrete") {
                let a = axis(rings);
                masked(pix, rings, &mut |pix, m| {
                    for ang in [a, a + std::f64::consts::FRAC_PI_2] {
                        lines(pix, m, hatch_lines(rings, 1.5, ang), fine, col(DIM, 0.3));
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
                (_, "leisure=pitch") => pitch(pix, fr, rings),
                (_, "landuse=construction") => {
                    // Amber stripes, an amber edge.
                    masked(pix, rings, &mut |pix, m| lines(pix, m, hatch_lines(rings, 2.0, std::f64::consts::FRAC_PI_4), 0.5 * k, col(AMBER, 0.3)));
                    if let Some(p) = fr.poly(rings) {
                        stroke(pix, &p, 0.15 * k, col(AMBER, 0.85), LineCap::Butt, None, None);
                    }
                }
                (_, "landuse=brownfield" | "landuse=quarry" | "landuse=landfill") => masked(pix, rings, &mut |pix, m| dots(pix, Some(m), rings, 1.2, &mut feature_rng(seed, a.fid))),
                ("water", _) => {
                    // Short ripples.
                    let mut rng = feature_rng(seed, a.fid);
                    let n = (poly_area(rings) / 25.0).min(4000.0) as usize;
                    for p in scatter(rings, n, &mut rng) {
                        let len = rng.range(1.5, 4.0);
                        let pts = [[p[0] - len / 2.0, p[1]], [p[0] - len / 6.0, p[1] + 0.25], [p[0] + len / 6.0, p[1] - 0.25], [p[0] + len / 2.0, p[1]]];
                        if let Some(path) = fr.line(&pts) {
                            stroke(pix, &path, 0.07 * k, col(WATER_EDGE, 0.45), LineCap::Round, None, None);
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
        let mut rng = feature_rng(seed, s.fid);
        for l in s.geom.lines() {
            let bb = ring_bounds(std::slice::from_ref(l));
            if !fr.touches([bb[0] - 2.0, bb[1] - 2.0, bb[2] + 2.0, bb[3] + 2.0], w, h) {
                continue;
            }
            let len = line_length(l);
            let n = (len * half * 2.0 * 1.2).min(5000.0) as usize;
            for _ in 0..n {
                let d = rng.range(0.0, len);
                let p = along(l, d);
                let q = along(l, (d + 0.5).min(len));
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let dl = dx.hypot(dy).max(1e-9);
                let o = rng.range(-half, half);
                let (x, y) = fr.xy([p[0] - dy / dl * o, p[1] + dx / dl * o]);
                if let Some(c) = PathBuilder::from_circle(x, y, (rng.range(0.04, 0.12) * fr.k) as f32) {
                    fill(pix, &c, col([140, 120, 90], 0.55), None);
                }
            }
        }
    }
}

/// A pitch's markings: the outline 1 m in, the halfway line, the centre
/// circle and the goal boxes.
fn pitch(pix: &mut Pixmap, fr: &Frame, rings: &[Vec<En>]) {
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
        if let Some(p) = fr.line(&pts) {
            stroke(pix, &p, (0.12 * fr.k as f32).max(1.2), col(style::DIM, 0.8), LineCap::Butt, None, None);
        }
    }
}

/// A tree: (where, crown radius, a bush).
type Tree = (En, f64, bool);

/// What stands on the ground: buildings, walls, fences and hedges, and
/// trees (the real ones, then fill in woods, parks and scrub), in the
/// square's units and clipped to it.
fn shapes(f: &Features, sq: &Square) -> Vec<MapShape> {
    let b = sq.bounds();
    let local = |p: En| [p[0] - b[0], b[3] - p[1]];
    let inside = |p: En| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3];
    let mut out = Vec::new();
    for bd in &f.buildings {
        for rings in bd.geom.polygons() {
            let Some(outer) = rings.first() else { continue };
            let clipped = clip_ring(outer, b);
            if clipped.len() >= 3 && ring_area(&clipped) > 1.0 {
                out.push(MapShape::Building { outline: clipped.into_iter().map(local).collect(), floors: bd.num.max(1.0) });
            }
        }
    }
    for w in &f.barriers {
        let kind = match w.class.as_str() {
            "wall" | "city_wall" | "retaining_wall" => "wall",
            "fence" | "guard_rail" | "railing" => "fence",
            "hedge" => "hedge",
            _ => continue,
        };
        for l in w.geom.lines().into_iter().chain(w.geom.polygons().into_iter().filter_map(|r| r.first())) {
            for piece in clip_line(l, b) {
                if line_length(&piece) >= 0.5 {
                    out.push(MapShape::Barrier { points: piece.into_iter().map(local).collect(), kind });
                }
            }
        }
    }
    let mut rng = Rng(sq.seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for (p, r, bush) in trees(f, sq, &mut rng) {
        if inside(p) {
            out.push(MapShape::Tree { at: local(p), r, bush });
        }
    }
    out
}

/// A ring clipped to a box (Sutherland–Hodgman).
fn clip_ring(r: &[En], b: [f64; 4]) -> Vec<En> {
    let mut pts: Vec<En> = r.to_vec();
    if pts.first() == pts.last() {
        pts.pop();
    }
    // Each side of the box: (axis, limit, keep the side above it).
    for (axis, limit, above) in [(0, b[0], true), (0, b[2], false), (1, b[1], true), (1, b[3], false)] {
        if pts.is_empty() {
            break;
        }
        let keep = |p: En| if above { p[axis] >= limit } else { p[axis] <= limit };
        let cut = |a: En, c: En| {
            let t = (limit - a[axis]) / (c[axis] - a[axis]);
            [a[0] + (c[0] - a[0]) * t, a[1] + (c[1] - a[1]) * t]
        };
        let input = std::mem::take(&mut pts);
        for i in 0..input.len() {
            let (cur, prev) = (input[i], input[(i + input.len() - 1) % input.len()]);
            match (keep(cur), keep(prev)) {
                (true, true) => pts.push(cur),
                (true, false) => {
                    pts.push(cut(prev, cur));
                    pts.push(cur);
                }
                (false, true) => pts.push(cut(prev, cur)),
                (false, false) => {}
            }
        }
    }
    pts
}

/// Trees and bushes: the real ones, then fill in woods, parks and scrub
/// (off buildings and carriageways, away from the real ones).
fn trees(f: &Features, sq: &Square, rng: &mut Rng) -> Vec<Tree> {
    let mut out: Vec<Tree> = Vec::new();
    for t in &f.trees {
        let row = t.class == "row";
        for l in t.geom.lines() {
            let mut d = 2.0;
            while d < line_length(l) {
                out.push((along(l, d), rng.range(2.2, 3.2), false));
                d += 7.0;
            }
        }
        for p in t.geom.points() {
            let bush = t.class == "shrub";
            out.push((p, if bush { rng.range(0.8, 1.4) } else if row { rng.range(2.2, 3.2) } else { rng.range(2.0, 3.4) }, bush));
        }
    }
    let real: Vec<En> = out.iter().map(|t| t.0).collect();
    let blocked = |p: En| {
        f.buildings.iter().any(|b| {
            b.geom.polygons().iter().any(|rings| {
                let bb = ring_bounds(rings);
                p[0] >= bb[0] - 1.0 && p[0] <= bb[2] + 1.0 && p[1] >= bb[1] - 1.0 && p[1] <= bb[3] + 1.0 && point_in_poly(p, rings)
            })
        }) || f.roads.iter().any(|r| road_width(&r.class).is_some_and(|w| r.geom.lines().iter().any(|l| l.windows(2).any(|s| seg_dist(s[0], s[1], p) < w / 2.0 + 0.5))))
    };
    let sb = sq.bounds();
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
            let ib = [bb[0].max(sb[0]), bb[1].max(sb[1]), bb[2].min(sb[2]), bb[3].min(sb[3])];
            if ib[0] >= ib[2] || ib[1] >= ib[3] {
                continue;
            }
            let want = ((ib[2] - ib[0]) * (ib[3] - ib[1]) * (poly_area(rings) / ((bb[2] - bb[0]) * (bb[3] - bb[1])).max(1.0)) / per).min(1500.0) as usize;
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
    /// tree, a park, a wall; the ground drawn, the rest as shapes.
    #[test]
    fn a_square_from_hand_made_features() {
        let sq = Square::from_corners([60.0, 60.0], [140.0, 140.0], 7);
        let road = feature("residential", "", 0.0, Geom::Line(vec![[60.0, 100.0], [140.0, 100.0]]));
        // Half outside the square: clipped.
        let house = feature("house", "", 4.0, Geom::Polygon(vec![vec![[110.0, 110.0], [150.0, 110.0], [150.0, 125.0], [110.0, 125.0], [110.0, 110.0]]]));
        let tree = feature("tree", "", 0.0, Geom::Point([80.0, 120.0]));
        let park = feature("green", "leisure=park", 0.0, Geom::Polygon(vec![vec![[65.0, 65.0], [95.0, 65.0], [95.0, 92.0], [65.0, 92.0], [65.0, 65.0]]]));
        let wall = feature("wall", "", 0.0, Geom::Line(vec![[105.0, 70.0], [135.0, 70.0]]));
        let f = Features { areas: vec![park], roads: vec![road], buildings: vec![house], trees: vec![tree], barriers: vec![wall], ..Default::default() };
        let m = render(&f, &sq);
        let k = sq.px_per_m();
        assert_eq!((m.width, m.height), (3840, 3840), "48 px a metre");
        assert_eq!(m.rgba.len(), (m.width * m.height * 4) as usize);
        let at = |e: f64, n: f64| {
            let x = ((e - 60.0) * k) as usize;
            let y = ((140.0 - n) * k) as usize;
            let i = (y * m.width as usize + x) * 4;
            [m.rgba[i], m.rgba[i + 1], m.rgba[i + 2], m.rgba[i + 3]]
        };
        // The road is drawn (across a tile edge too), the corner is empty.
        assert!(at(100.0, 100.0)[3] > 60, "the carriageway: {:?}", at(100.0, 100.0));
        assert!(at(103.0, 100.0)[3] > 60, "past the first tile");
        assert_eq!(at(138.0, 138.0)[3], 0, "nothing in the corner");
        // No building in the picture: it is a shape.
        assert_eq!(at(120.0, 118.0)[3], 0, "the building is not drawn into the ground");
        let building = m.shapes.iter().find_map(|s| if let MapShape::Building { outline, floors } = s { Some((outline.clone(), *floors)) } else { None }).expect("the building");
        assert_eq!(building.1, 4.0);
        assert!(building.0.iter().all(|p| p[0] <= 80.0 + 1e-9), "clipped to the square: {:?}", building.0);
        assert!(m.shapes.iter().any(|s| matches!(s, MapShape::Barrier { kind: "wall", .. })));
        let trees: Vec<_> = m.shapes.iter().filter(|s| matches!(s, MapShape::Tree { .. })).collect();
        assert!(trees.len() >= 3, "the real tree and park fill: {}", trees.len());
        assert!(m.shapes.iter().any(|s| matches!(s, MapShape::Tree { at, .. } if (at[0] - 20.0).abs() < 1e-9 && (at[1] - 20.0).abs() < 1e-9)), "the real tree, in the square's units");
    }

    /// A real city's square, when `CHUMMER_CITY` and `CHUMMER_BATTLE_AT`
    /// ("lat,lon[,width,height]") are set: written as PNGs over a dark and a
    /// light ground to `CHUMMER_BATTLE_OUT` (or the temp folder) to look at.
    #[test]
    fn a_real_square_when_asked() {
        let (Some(dir), Some(at)) = (std::env::var_os("CHUMMER_CITY"), std::env::var("CHUMMER_BATTLE_AT").ok()) else { return };
        let v: Vec<f64> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let c = crate::proj::forward([v[1], v[0]]);
        let (w, h) = (*v.get(2).unwrap_or(&120.0) / 2.0, *v.get(3).unwrap_or(&80.0) / 2.0);
        let sq = Square::from_corners([c[0] - w, c[1] - h], [c[0] + w, c[1] + h], 1);
        let city = crate::City::open(std::path::Path::new(&dir)).unwrap();
        let t = std::time::Instant::now();
        let m = generate(&city.reader().unwrap(), &sq).unwrap();
        eprintln!("{} × {} in {:?}, {} shapes", m.width, m.height, t.elapsed(), m.shapes.len());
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
