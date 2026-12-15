//! EPSG:2180 (Polish CS92): a transverse Mercator on GRS80, central
//! meridian 19° E, scale 0.9993, false easting 500 000 m, false northing
//! −5 300 000 m. Krüger's series (to n⁴), good to well under a millimetre
//! across Poland. Points are [easting, northing] in metres, [longitude,
//! latitude] in degrees.

const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_222_101;
const K0: f64 = 0.9993;
const LON0: f64 = 19.0;
const FE: f64 = 500_000.0;
const FN: f64 = -5_300_000.0;

struct Series {
    a_hat: f64,
    alpha: [f64; 4],
    beta: [f64; 4],
    e: f64,
}

fn series() -> Series {
    let n = F / (2.0 - F);
    let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);
    let a_hat = A / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0);
    let alpha = [n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0, 13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0, 61.0 * n3 / 240.0 - 103.0 * n4 / 140.0, 49561.0 * n4 / 161280.0];
    let beta = [n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0, n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0, 17.0 * n3 / 480.0 - 37.0 * n4 / 840.0, 4397.0 * n4 / 161280.0];
    let e = (F * (2.0 - F)).sqrt();
    Series { a_hat, alpha, beta, e }
}

/// [longitude, latitude] → [easting, northing].
pub fn forward(lonlat: [f64; 2]) -> [f64; 2] {
    let s = series();
    let lat = lonlat[1].to_radians();
    let dlon = (lonlat[0] - LON0).to_radians();
    let t = (lat.sin().atanh() - s.e * (s.e * lat.sin()).atanh()).sinh();
    let xi = t.atan2(dlon.cos());
    let eta = (dlon.sin() / (1.0 + t * t).sqrt()).atanh();
    let mut x = xi;
    let mut y = eta;
    for (j, a) in s.alpha.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        x += a * (k * xi).sin() * (k * eta).cosh();
        y += a * (k * xi).cos() * (k * eta).sinh();
    }
    [FE + K0 * s.a_hat * y, FN + K0 * s.a_hat * x]
}

/// [easting, northing] → [longitude, latitude].
pub fn inverse(en: [f64; 2]) -> [f64; 2] {
    let s = series();
    let xi = (en[1] - FN) / (K0 * s.a_hat);
    let eta = (en[0] - FE) / (K0 * s.a_hat);
    let mut xp = xi;
    let mut yp = eta;
    for (j, b) in s.beta.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        xp -= b * (k * xi).sin() * (k * eta).cosh();
        yp -= b * (k * xi).cos() * (k * eta).sinh();
    }
    let tau0 = xp.sin() / (yp.sinh().hypot(xp.cos()));
    // Latitude from the conformal one by Newton's method.
    let mut tau = tau0;
    for _ in 0..6 {
        let sigma = (s.e * (s.e * tau / (1.0 + tau * tau).sqrt()).atanh()).sinh();
        let tau_p = tau * (1.0 + sigma * sigma).sqrt() - sigma * (1.0 + tau * tau).sqrt();
        let d = (tau0 - tau_p) / (1.0 + tau_p * tau_p).sqrt() * (1.0 + (1.0 - s.e * s.e) * tau * tau) / ((1.0 - s.e * s.e) * (1.0 + tau * tau).sqrt());
        tau += d;
        if d.abs() < 1e-14 {
            break;
        }
    }
    let lat = tau.atan();
    let dlon = yp.sinh().atan2(xp.cos());
    [LON0 + dlon.to_degrees(), lat.to_degrees()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_central_meridian_and_round_trips() {
        // On the central meridian the easting is the false easting.
        let p = forward([19.0, 52.0]);
        assert!((p[0] - 500_000.0).abs() < 1e-6);
        // Against PROJ (pyproj, EPSG:4326 -> EPSG:2180), to the millimetre.
        for (ll, en) in [([19.0, 52.0], [500_000.0, 459_309.209_401_6]), ([17.03, 51.11], [362_140.120_198_9, 362_203.158_238_7]), ([16.5, 50.85], [324_075.079_049_7, 334_431.189_398_7]), ([17.47, 51.41], [393_624.192_942_8, 394_821.004_407_7])] {
            let got = forward(ll);
            assert!((got[0] - en[0]).abs() < 1e-3 && (got[1] - en[1]).abs() < 1e-3, "{ll:?}: {got:?} vs {en:?}");
        }
        for ll in [[17.03, 51.11], [16.5, 50.85], [17.47, 51.41], [14.2, 54.8], [24.1, 49.0]] {
            let back = inverse(forward(ll));
            assert!((back[0] - ll[0]).abs() < 1e-9 && (back[1] - ll[1]).abs() < 1e-9, "{ll:?} -> {back:?}");
        }
    }
}
