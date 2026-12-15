//! The city's 50 m rasters (`overlays.npz` + `overlays.json`): security,
//! Matrix density and astral background count.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;

/// Where the rasters lie: cell (r, c) centre is at
/// `origin + (c + 0.5, r + 0.5) * cell` in metres, row 0 the south edge.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Grid {
    pub cell_m: f64,
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: usize,
    pub height: usize,
    #[serde(default)]
    pub security_codes: Vec<String>,
}

/// One raster, row-major from the south.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl Raster {
    /// The value range (finite values only).
    pub fn range(&self) -> (f32, f32) {
        self.data.iter().filter(|v| v.is_finite()).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)))
    }
}

/// The overlays of a city folder.
#[derive(Debug, Clone)]
pub struct Overlays {
    pub grid: Grid,
    pub security: Option<Raster>,
    pub matrix: Option<Raster>,
    pub astral: Option<Raster>,
}

impl Overlays {
    pub fn open(dir: &Path) -> Result<Overlays, String> {
        let text = std::fs::read_to_string(dir.join("overlays.json")).map_err(|e| format!("overlays.json: {e}"))?;
        let grid: Grid = serde_json::from_str(&crate::city::lenient_json(&text)).map_err(|e| format!("overlays.json: {e}"))?;
        let file = std::fs::File::open(dir.join("overlays.npz")).map_err(|e| format!("overlays.npz: {e}"))?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("overlays.npz: {e}"))?;
        let mut get = |name: &str| -> Option<Raster> {
            let mut f = zip.by_name(name).ok()?;
            let mut b = Vec::new();
            f.read_to_end(&mut b).ok()?;
            npy(&b)
        };
        Ok(Overlays { security: get("security_code.npy"), matrix: get("matrix.npy"), astral: get("astral.npy"), grid })
    }
}

/// A 2-D NumPy array (`.npy`, C order) as f32: u1, i4, f4 or f8, either
/// byte order.
pub fn npy(b: &[u8]) -> Option<Raster> {
    if b.get(..6)? != b"\x93NUMPY" {
        return None;
    }
    let major = *b.get(6)?;
    let (len, start) = if major == 1 { (u16::from_le_bytes([b[8], b[9]]) as usize, 10) } else { (u32::from_le_bytes(b.get(8..12)?.try_into().ok()?) as usize, 12) };
    let header = std::str::from_utf8(b.get(start..start + len)?).ok()?;
    let data = b.get(start + len..)?;
    let field = |key: &str| -> Option<&str> {
        let at = header.find(&format!("'{key}':"))? + key.len() + 3;
        Some(header[at..].trim_start())
    };
    let descr = field("descr")?.trim_start_matches('\'');
    let descr = &descr[..descr.find('\'')?];
    if field("fortran_order")?.starts_with("True") {
        return None;
    }
    let shape = field("shape")?;
    let dims: Vec<usize> = shape[1..shape.find(')')?].split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let [height, width] = dims[..] else { return None };
    let n = width * height;
    let big = descr.starts_with('>');
    let kind = descr.trim_start_matches(['<', '>', '|', '=']);
    let read = |w: usize, i: usize| -> Option<&[u8]> { data.get(i * w..(i + 1) * w) };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let v = match kind {
            "u1" => *data.get(i)? as f32,
            "i4" => {
                let a: [u8; 4] = read(4, i)?.try_into().ok()?;
                (if big { i32::from_be_bytes(a) } else { i32::from_le_bytes(a) }) as f32
            }
            "f4" => {
                let a: [u8; 4] = read(4, i)?.try_into().ok()?;
                if big { f32::from_be_bytes(a) } else { f32::from_le_bytes(a) }
            }
            "f8" => {
                let a: [u8; 8] = read(8, i)?.try_into().ok()?;
                (if big { f64::from_be_bytes(a) } else { f64::from_le_bytes(a) }) as f32
            }
            _ => return None,
        };
        out.push(v);
    }
    Some(Raster { width, height, data: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_array() {
        let header = "{'descr': '<f8', 'fortran_order': False, 'shape': (2, 3), }";
        let mut b = b"\x93NUMPY\x01\x00".to_vec();
        b.extend((header.len() as u16).to_le_bytes());
        b.extend(header.as_bytes());
        for v in [1.0f64, 2.0, 3.0, 4.0, 5.0, 6.0] {
            b.extend(v.to_le_bytes());
        }
        let r = npy(&b).unwrap();
        assert_eq!((r.width, r.height, r.data[4]), (3, 2, 5.0));
    }

    #[test]
    fn a_real_citys_overlays_read() {
        let Some(dir) = std::env::var_os("CHUMMER_CITY").map(std::path::PathBuf::from) else { return };
        let Ok(o) = Overlays::open(&dir) else { return };
        let s = o.security.unwrap();
        assert_eq!((s.width, s.height), (o.grid.width, o.grid.height));
        let (lo, hi) = s.range();
        assert!(lo >= 0.0 && hi <= 7.0, "{lo}..{hi}");
        assert!(o.matrix.is_some() && o.astral.is_some());
    }
}
