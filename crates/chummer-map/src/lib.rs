//! City maps for chummer-rs: a GeoPackage city as made by the Wrocław 2080
//! map pipeline (`city/SCHEMA.md` there), read as it is, projected to
//! metres (EPSG:2180), with the GM's own changes kept beside it.

pub mod city;
pub mod geom;
pub mod overlays;
pub mod proj;

pub use city::{City, CityError, District, Feature, Hit, Layer, Reader};
pub use geom::{En, Geom};
