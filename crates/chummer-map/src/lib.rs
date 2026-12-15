//! City maps for chummer-rs: a city folder (a GeoPackage with the
//! features and `districts.json`), read as it is, projected to metres
//! (EPSG:2180), with the GM's own changes kept beside it.

pub mod battle;
pub mod city;
pub mod geom;
pub mod overlays;
pub mod proj;
pub mod style;

pub use city::{City, CityError, District, Feature, Hit, Layer, Reader};
pub use geom::{En, Geom};
