//! A city folder: `wroclaw2080.gpkg` (the features), `districts.json`
//! (the districts and their suggested 2080 profiles) and the overlays.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use crate::geom::{self, En, Geom};
use crate::proj;

#[derive(Debug, thiserror::Error)]
pub enum CityError {
    #[error("{0}: no city map here (it needs a .gpkg file and districts.json)")]
    NotACity(PathBuf),
    #[error("{0}")]
    Sql(#[from] rusqlite::Error),
    #[error("districts.json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// A district's suggested 2080 profile (the GM's overrides go on top).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub name: Option<String>,
    pub archetype: String,
    pub blurb: String,
    pub security: String,
    pub notes: String,
}

/// A district, as `districts.json` lists it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct District {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub zone_id: String,
    pub zone: String,
    pub area_km2: f64,
    pub label_point_2180: [f64; 2],
    pub stats: serde_json::Value,
    pub sr: Profile,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct DistrictsFile {
    districts: Vec<District>,
}

/// The feature layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    Zones,
    Districts,
    Areas,
    Waterways,
    Railways,
    Roads,
    Buildings,
    Pois,
}

impl Layer {
    fn table(self) -> &'static str {
        match self {
            Layer::Zones => "zones",
            Layer::Districts => "districts",
            Layer::Areas => "areas",
            Layer::Waterways => "waterways",
            Layer::Railways => "railways",
            Layer::Roads => "roads",
            Layer::Buildings => "buildings",
            Layer::Pois => "pois",
        }
    }

    /// (the class column, the name column, the second name column).
    fn columns(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Layer::Zones => ("kind", "name", "id"),
            Layer::Districts => ("kind", "name", "id"),
            Layer::Areas => ("class", "name", "osm_name"),
            Layer::Waterways => ("waterway", "name", "name"),
            Layer::Railways => ("railway", "name", "name"),
            Layer::Roads => ("highway", "name", "name"),
            Layer::Buildings => ("building", "name", "sr_label"),
            Layer::Pois => ("type_2080", "name", "osm_name"),
        }
    }
}

/// One feature: its row, its class (the road class, the area class, the
/// POI's 2080 type...), its names and its shape in metres.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    pub fid: i64,
    pub class: String,
    pub name: String,
    /// The second name: a POI's real name, a building's 2080 identity, a
    /// district's id.
    pub other: String,
    /// The OpenStreetMap id (stable across rebuilds), when there is one.
    pub osm_id: Option<i64>,
    pub geom: Geom,
}

/// A search hit.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub layer: Layer,
    pub name: String,
    pub detail: String,
    pub at: En,
}

/// A city folder, opened.
#[derive(Debug, Clone)]
pub struct City {
    pub dir: PathBuf,
    pub gpkg: PathBuf,
    pub districts: Vec<District>,
}

impl City {
    /// The city in `dir` (its .gpkg file and `districts.json`).
    pub fn open(dir: &Path) -> Result<City, CityError> {
        let gpkg = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "gpkg")).ok_or_else(|| CityError::NotACity(dir.to_owned()))?;
        let text = std::fs::read_to_string(dir.join("districts.json")).map_err(|_| CityError::NotACity(dir.to_owned()))?;
        let file: DistrictsFile = serde_json::from_str(&lenient_json(&text))?;
        Ok(City { dir: dir.to_owned(), gpkg, districts: file.districts })
    }

    /// A connection of its own (one per thread).
    pub fn reader(&self) -> Result<Reader, CityError> {
        let conn = Connection::open_with_flags(&self.gpkg, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        Ok(Reader { conn })
    }

    pub fn district(&self, id: &str) -> Option<&District> {
        self.districts.iter().find(|d| d.id == id)
    }

    /// Everything the districts cover, in metres.
    pub fn bounds(&self) -> [f64; 4] {
        self.districts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, d| {
            let p = d.label_point_2180;
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }
}

/// JSON as Python writes it by default: bare `NaN` and `Infinity` (not
/// JSON) become `null`. Strings are left alone.
pub fn lenient_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_str = false;
    let mut esc = false;
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c == '"' {
            in_str = true;
        }
        let word = ["-Infinity", "Infinity", "NaN"].into_iter().find(|w| rest.starts_with(w));
        match word {
            Some(w) => {
                out.push_str("null");
                rest = &rest[w.len()..];
            }
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// Reads a city's features (not shared between threads).
pub struct Reader {
    conn: Connection,
}

/// The lon/lat box around a box in metres.
fn lonlat_box(b: [f64; 4]) -> [f64; 4] {
    let corners = [proj::inverse([b[0], b[1]]), proj::inverse([b[2], b[1]]), proj::inverse([b[0], b[3]]), proj::inverse([b[2], b[3]])];
    corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, c| [a[0].min(c[0]), a[1].min(c[1]), a[2].max(c[0]), a[3].max(c[1])])
}

impl Reader {
    /// The features of `layer` in the box (metres: min e, min n, max e,
    /// max n), with `classes` only when not empty.
    pub fn features(&self, layer: Layer, bbox: [f64; 4], classes: &[&str]) -> Result<Vec<Feature>, CityError> {
        let ll = lonlat_box(bbox);
        let t = layer.table();
        let (class, name, other) = layer.columns();
        let osm = if matches!(layer, Layer::Zones) { "NULL" } else { "t.osm_id" };
        let filter = if classes.is_empty() { String::new() } else { format!(" AND t.{class} IN ({})", classes.iter().map(|c| format!("'{}'", c.replace('\'', "''"))).collect::<Vec<_>>().join(",")) };
        let sql = format!("SELECT t.fid, t.geom, COALESCE(t.{class}, ''), COALESCE(t.{name}, ''), COALESCE(t.{other}, ''), {osm} FROM \"{t}\" t JOIN \"rtree_{t}_geom\" r ON t.fid = r.id WHERE r.maxx >= ?1 AND r.minx <= ?3 AND r.maxy >= ?2 AND r.miny <= ?4{filter}");
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(rusqlite::params![ll[0], ll[1], ll[2], ll[3]], |r| {
            let blob: Vec<u8> = r.get(1)?;
            let osm_id: Option<i64> = r.get::<_, Option<rusqlite::types::Value>>(5)?.and_then(|v| match v {
                rusqlite::types::Value::Integer(i) => Some(i),
                rusqlite::types::Value::Real(f) => Some(f as i64),
                rusqlite::types::Value::Text(s) => s.parse().ok(),
                _ => None,
            });
            Ok((r.get::<_, i64>(0)?, blob, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, osm_id))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (fid, blob, class, name, other, osm_id) = row?;
            if let Some(geom) = geom::decode(&blob, &proj::forward) {
                out.push(Feature { fid, class, name, other, osm_id, geom });
            }
        }
        Ok(out)
    }

    /// The district at `p` (metres): its id.
    pub fn district_at(&self, p: En) -> Result<Option<String>, CityError> {
        let tiny = [p[0] - 1.0, p[1] - 1.0, p[0] + 1.0, p[1] + 1.0];
        Ok(self.features(Layer::Districts, tiny, &[])?.into_iter().find(|f| f.geom.contains(p)).map(|f| f.other))
    }

    /// A district's outline.
    pub fn district_shape(&self, id: &str) -> Result<Option<Geom>, CityError> {
        let mut st = self.conn.prepare_cached("SELECT geom FROM districts WHERE id = ?1")?;
        let blob: Option<Vec<u8>> = st.query_row([id], |r| r.get(0)).ok();
        Ok(blob.and_then(|b| geom::decode(&b, &proj::forward)))
    }

    /// Places and districts whose 2080 or real name contains `text`.
    pub fn search(&self, text: &str, limit: usize) -> Result<Vec<Hit>, CityError> {
        let q = format!("%{}%", text.trim().replace(['%', '_'], ""));
        if q.len() < 4 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut st = self.conn.prepare_cached("SELECT name, COALESCE(type_2080, ''), COALESCE(osm_name, ''), geom FROM pois WHERE name LIKE ?1 OR osm_name LIKE ?1 ORDER BY prio DESC LIMIT ?2")?;
        let rows = st.query_map(rusqlite::params![q, limit as i64], |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Vec<u8>>(3)?)))?;
        for row in rows {
            let (name, kind, real, blob) = row?;
            if let Some(g) = geom::decode(&blob, &proj::forward) {
                let b = g.bounds();
                let detail = if real.is_empty() || real == name { kind } else { format!("{kind} · {real}") };
                out.push(Hit { layer: Layer::Pois, name, detail, at: [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0] });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Wrocław 2080 city folder, when this machine has it.
    fn wroclaw() -> Option<City> {
        let dir = std::env::var_os("CHUMMER_CITY").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/home/shambla/Work/wroclaw-2080-maps/city"));
        match City::open(&dir) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("no city map: {e}");
                None
            }
        }
    }

    #[test]
    fn python_json_with_nan_reads() {
        assert_eq!(lenient_json(r#"{"a": NaN, "b": "NaN \" x", "c": [-Infinity, 1]}"#), r#"{"a": null, "b": "NaN \" x", "c": [null, 1]}"#);
    }

    #[test]
    fn every_districts_label_point_is_in_its_own_district() {
        let Some(city) = wroclaw() else { return };
        let r = city.reader().unwrap();
        let mut checked = 0;
        for d in city.districts.iter().take(60) {
            let shape = r.district_shape(&d.id).unwrap().expect("its shape");
            assert!(shape.contains(d.label_point_2180), "{} ({}) does not hold its label point", d.name, d.id);
            assert_eq!(r.district_at(d.label_point_2180).unwrap().as_deref(), Some(d.id.as_str()));
            checked += 1;
        }
        assert!(checked > 40);
    }

    #[test]
    fn the_old_town_has_buildings_roads_and_places() {
        let Some(city) = wroclaw() else { return };
        let r = city.reader().unwrap();
        // About a kilometre around Rynek.
        let c = proj::forward([17.0327, 51.1101]);
        let b = [c[0] - 500.0, c[1] - 350.0, c[0] + 500.0, c[1] + 350.0];
        let t = std::time::Instant::now();
        let buildings = r.features(Layer::Buildings, b, &[]).unwrap();
        let roads = r.features(Layer::Roads, b, &["primary", "secondary", "tertiary", "residential", "pedestrian"]).unwrap();
        let ms = t.elapsed().as_millis();
        assert!(buildings.len() > 300 && roads.len() > 50, "{} buildings, {} roads", buildings.len(), roads.len());
        assert!(buildings.iter().all(|f| !f.geom.polygons().is_empty()));
        eprintln!("{} buildings and {} roads in {ms} ms", buildings.len(), roads.len());
        assert!(!r.search("Rynek", 10).unwrap().is_empty() || !r.search("Ratusz", 10).unwrap().is_empty());
    }
}
