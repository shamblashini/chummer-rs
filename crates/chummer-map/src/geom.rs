//! GeoPackage geometry blobs (a `GP` header, then WKB), read into
//! projected shapes.

/// A point in metres: [easting, northing].
pub type En = [f64; 2];

#[derive(Debug, Clone, PartialEq)]
pub enum Geom {
    Point(En),
    Line(Vec<En>),
    /// Rings: the outline first, then holes.
    Polygon(Vec<Vec<En>>),
    Multi(Vec<Geom>),
}

impl Geom {
    /// Every polygon in it.
    pub fn polygons(&self) -> Vec<&Vec<Vec<En>>> {
        match self {
            Geom::Polygon(p) => vec![p],
            Geom::Multi(v) => v.iter().flat_map(Geom::polygons).collect(),
            _ => Vec::new(),
        }
    }

    /// Every line in it (polygon outlines not included).
    pub fn lines(&self) -> Vec<&Vec<En>> {
        match self {
            Geom::Line(l) => vec![l],
            Geom::Multi(v) => v.iter().flat_map(Geom::lines).collect(),
            _ => Vec::new(),
        }
    }

    pub fn points(&self) -> Vec<En> {
        match self {
            Geom::Point(p) => vec![*p],
            Geom::Multi(v) => v.iter().flat_map(Geom::points).collect(),
            _ => Vec::new(),
        }
    }

    /// Bounds: min e, min n, max e, max n.
    pub fn bounds(&self) -> [f64; 4] {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut add = |p: &En| {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        };
        match self {
            Geom::Point(p) => add(p),
            Geom::Line(l) => l.iter().for_each(&mut add),
            Geom::Polygon(rings) => rings.iter().flatten().for_each(&mut add),
            Geom::Multi(v) => {
                for g in v {
                    let gb = g.bounds();
                    add(&[gb[0], gb[1]]);
                    add(&[gb[2], gb[3]]);
                }
            }
        }
        b
    }

    /// Whether `p` lies inside (polygons only; holes count as outside).
    pub fn contains(&self, p: En) -> bool {
        self.polygons().iter().any(|rings| {
            let mut inside = false;
            for (n, ring) in rings.iter().enumerate() {
                if ring_contains(ring, p) {
                    if n == 0 {
                        inside = true;
                    } else {
                        return false;
                    }
                }
            }
            inside
        })
    }
}

fn ring_contains(ring: &[En], p: En) -> bool {
    let mut c = false;
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.at)?;
        self.at += 1;
        Some(v)
    }
    fn u32(&mut self, le: bool) -> Option<u32> {
        let s: [u8; 4] = self.b.get(self.at..self.at + 4)?.try_into().ok()?;
        self.at += 4;
        Some(if le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) })
    }
    fn f64(&mut self, le: bool) -> Option<f64> {
        let s: [u8; 8] = self.b.get(self.at..self.at + 8)?.try_into().ok()?;
        self.at += 8;
        Some(if le { f64::from_le_bytes(s) } else { f64::from_be_bytes(s) })
    }
}

/// A GeoPackage geometry, projected with `project` (lon/lat in, metres out).
pub fn decode(blob: &[u8], project: &dyn Fn([f64; 2]) -> En) -> Option<Geom> {
    if blob.len() < 8 || &blob[..2] != b"GP" {
        return None;
    }
    let flags = blob[3];
    let envelope = match (flags >> 1) & 0b111 {
        0 => 0,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return None,
    };
    let mut r = Reader { b: blob, at: 8 + envelope };
    wkb(&mut r, project, 0)
}

fn wkb(r: &mut Reader<'_>, project: &dyn Fn([f64; 2]) -> En, depth: u8) -> Option<Geom> {
    if depth > 4 {
        return None;
    }
    let le = r.u8()? == 1;
    let raw = r.u32(le)?;
    // ISO (1000s) and EWKB-style flags for Z and M.
    let (kind, dims) = {
        let base = raw & 0x0fff_ffff;
        let mut dims = 2;
        if raw & 0x8000_0000 != 0 || (1000..2000).contains(&base) || (3000..4000).contains(&base) {
            dims += 1;
        }
        if raw & 0x4000_0000 != 0 || (2000..4000).contains(&base) {
            dims += 1;
        }
        (base % 1000, dims)
    };
    let point = |r: &mut Reader<'_>| -> Option<En> {
        let x = r.f64(le)?;
        let y = r.f64(le)?;
        for _ in 2..dims {
            r.f64(le)?;
        }
        Some(project([x, y]))
    };
    let points = |r: &mut Reader<'_>| -> Option<Vec<En>> {
        let n = r.u32(le)? as usize;
        if n > 10_000_000 {
            return None;
        }
        (0..n).map(|_| point(r)).collect()
    };
    match kind {
        1 => Some(Geom::Point(point(r)?)),
        2 => Some(Geom::Line(points(r)?)),
        3 => {
            let n = r.u32(le)? as usize;
            let rings: Option<Vec<Vec<En>>> = (0..n.min(100_000)).map(|_| points(r)).collect();
            Some(Geom::Polygon(rings?))
        }
        4..=7 => {
            let n = r.u32(le)? as usize;
            let parts: Option<Vec<Geom>> = (0..n.min(1_000_000)).map(|_| wkb(r, project, depth + 1)).collect();
            Some(Geom::Multi(parts?))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polygon_with_a_hole() {
        // GP header, no envelope, then little-endian WKB polygon with two rings.
        let mut b = vec![b'G', b'P', 0, 1, 0xe6, 0x10, 0, 0, 1];
        b.extend(3u32.to_le_bytes());
        b.extend(2u32.to_le_bytes());
        for ring in [&[[0.0_f64, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]][..], &[[4.0_f64, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0], [4.0, 4.0]][..]] {
            b.extend((ring.len() as u32).to_le_bytes());
            for p in ring {
                b.extend(p[0].to_le_bytes());
                b.extend(p[1].to_le_bytes());
            }
        }
        let g = decode(&b, &|p| p).unwrap();
        assert!(g.contains([1.0, 1.0]));
        assert!(!g.contains([5.0, 5.0]), "in the hole");
        assert!(!g.contains([11.0, 5.0]));
        assert_eq!(g.bounds(), [0.0, 0.0, 10.0, 10.0]);
    }
}
