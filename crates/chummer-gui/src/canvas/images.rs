//! Pictures on the canvas: textures made from the image store in the
//! background, and pictures brought in (pasted, dropped, picked).

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use chummer_core::blob::{BlobId, BlobRef, Store};
use eframe::egui;

/// The largest side of a picture shown; bigger ones are scaled down for
/// showing (the stored file keeps its size).
const MAX_SIDE: u32 = 16384;

/// A picture as textures: one per tile, each no larger than the graphics
/// card allows, with the part of the picture it covers (0..1).
#[derive(Clone)]
pub struct Tiles(pub Vec<(egui::TextureHandle, egui::Rect)>);

enum Slot {
    Loading,
    Ready(Tiles),
    /// Not in the store (yet: online, it may still be on its way).
    Missing,
    Failed,
}

/// A finished load: the picture's tiles, or `None` when it could not be read.
type Loaded = (BlobId, Option<Vec<(egui::ColorImage, egui::Rect)>>);

/// Textures by blob, shared by every canvas (in the context's data).
#[derive(Default)]
pub struct Images {
    slots: HashMap<BlobId, Slot>,
    done: Option<(mpsc::Sender<Loaded>, mpsc::Receiver<Loaded>)>,
    /// When the missing ones were last looked for.
    missing_checked: f64,
}

/// What a picture's slot holds now.
pub enum Shown {
    Ready(Tiles),
    Loading,
    Missing,
    Failed,
}

impl Images {
    /// The shared cache of `ctx`.
    pub fn of(ctx: &egui::Context) -> Arc<Mutex<Images>> {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Images>>>(egui::Id::new("canvas_images")).clone())
    }

    /// Take in finished loads; call once a frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some((_, rx)) = &self.done else { return };
        while let Ok((id, img)) = rx.try_recv() {
            let opts = egui::TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, wrap_mode: egui::TextureWrapMode::ClampToEdge, mipmap_mode: Some(egui::TextureFilter::Linear) };
            let slot = match img {
                Some(tiles) => Slot::Ready(Tiles(tiles.into_iter().enumerate().map(|(n, (img, uv))| (ctx.load_texture(format!("blob-{}-{n}", &id.0[..12]), img, opts), uv)).collect())),
                None => Slot::Failed,
            };
            self.slots.insert(id, slot);
        }
        // Pictures not there yet are looked for again now and then.
        let now = ctx.input(|i| i.time);
        if now - self.missing_checked > 2.0 {
            self.missing_checked = now;
            self.slots.retain(|_, s| !matches!(s, Slot::Missing));
        }
    }

    /// `id` has just come into the store: load it now if it was missing.
    pub fn arrived(&mut self, id: &BlobId) {
        if matches!(self.slots.get(id), Some(Slot::Missing)) {
            self.slots.remove(id);
        }
    }

    /// The texture of `image`, loading it in the background the first time.
    pub fn get(&mut self, ctx: &egui::Context, image: &BlobRef) -> Shown {
        if let Some(s) = self.slots.get(&image.id) {
            return match s {
                Slot::Ready(t) => Shown::Ready(t.clone()),
                Slot::Loading => Shown::Loading,
                Slot::Missing => Shown::Missing,
                Slot::Failed => Shown::Failed,
            };
        }
        let Some(store) = Store::user() else {
            self.slots.insert(image.id.clone(), Slot::Missing);
            return Shown::Missing;
        };
        if !store.has(&image.id) {
            self.slots.insert(image.id.clone(), Slot::Missing);
            return Shown::Missing;
        }
        self.slots.insert(image.id.clone(), Slot::Loading);
        let tx = self.done.get_or_insert_with(mpsc::channel).0.clone();
        let id = image.id.clone();
        let ctx2 = ctx.clone();
        // Tiles no larger than the graphics card takes.
        let tile = ctx.input(|i| i.max_texture_side).clamp(256, 4096) as u32;
        std::thread::spawn(move || {
            let img = store.get(&id).and_then(|b| decode_tiles(&b, tile));
            let _ = tx.send((id, img));
            ctx2.request_repaint();
        });
        Shown::Loading
    }
}

/// Decode a picture into tiles of at most `tile` pixels a side, each with
/// the part of the picture it covers.
pub fn decode_tiles(bytes: &[u8], tile: u32) -> Option<Vec<(egui::ColorImage, egui::Rect)>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE { img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let mut out = Vec::new();
    let mut y = 0;
    while y < h {
        let th = tile.min(h - y);
        let mut x = 0;
        while x < w {
            let tw = tile.min(w - x);
            // Row by row (a pixel at a time is slow on big pictures).
            let raw = rgba.as_raw();
            let mut part = Vec::with_capacity((tw * th * 4) as usize);
            for row in y..y + th {
                let at = ((row * w + x) * 4) as usize;
                part.extend_from_slice(&raw[at..at + (tw * 4) as usize]);
            }
            let uv = egui::Rect::from_min_max(egui::pos2(x as f32 / w as f32, y as f32 / h as f32), egui::pos2((x + tw) as f32 / w as f32, (y + th) as f32 / h as f32));
            out.push((egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &part), uv));
            x += tw;
        }
        y += th;
    }
    Some(out)
}

/// Pictures up to this size are kept as they come (PNG or JPEG).
const KEEP_UNDER: usize = 1 << 20;

/// The largest side a picture is stored with: more than any map needs
/// (a battle map of 100 squares is 80 pixels a square).
const STORE_SIDE: u32 = 8192;

/// How well a large picture is kept as JPEG (out of 100).
const JPEG_QUALITY: u8 = 88;

/// Put a picture's file into the image store. Small PNG and JPEG files
/// are kept as they are; anything else, and large pictures, through
/// [`compact`]: every player downloads it, so a 3 MB map sent as 600 kB
/// shows five times sooner.
pub fn import_file(bytes: &[u8]) -> Result<BlobRef, String> {
    let format = image::guess_format(bytes).map_err(|_| "Not a picture".to_owned())?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?.into_dimensions().map_err(|e| e.to_string())?;
    let as_is = matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) && width.max(height) <= STORE_SIDE;
    let store = Store::user().ok_or("No folder for pictures")?;
    if as_is && bytes.len() <= KEEP_UNDER {
        let id = store.put(bytes).map_err(|e| e.to_string())?;
        return Ok(BlobRef { id, width, height });
    }
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let (out, w, h) = compact(img)?;
    // Made no smaller (a JPEG already well packed): the file as it came.
    let (out, w, h) = if as_is && out.len() >= bytes.len() { (bytes.to_vec(), width, height) } else { (out, w, h) };
    let id = store.put(&out).map_err(|e| e.to_string())?;
    Ok(BlobRef { id, width: w, height: h })
}

/// Store raw RGBA pixels (a pasted screenshot): as [`compact`] makes it.
pub fn import_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<BlobRef, String> {
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or("Bad picture data")?;
    let (out, w, h) = compact(image::DynamicImage::ImageRgba8(img))?;
    let store = Store::user().ok_or("No folder for pictures")?;
    let id = store.put(&out).map_err(|e| e.to_string())?;
    Ok(BlobRef { id, width: w, height: h })
}

/// A picture made small to store and send: no side over [`STORE_SIDE`];
/// JPEG when nothing in it is see-through (a map, a photo), else PNG (a
/// token cut out). Returns the file and its size in pixels.
pub fn compact(img: image::DynamicImage) -> Result<(Vec<u8>, u32, u32), String> {
    let img = if img.width().max(img.height()) > STORE_SIDE { img.resize(STORE_SIDE, STORE_SIDE, image::imageops::FilterType::Lanczos3) } else { img };
    let (w, h) = (img.width(), img.height());
    let clear = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut out = Vec::new();
    if clear {
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    } else {
        let rgb = img.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(&rgb).map_err(|e| e.to_string())?;
    }
    Ok((out, w, h))
}

/// A picture on the system clipboard, stored: `None` when the clipboard
/// holds no picture.
pub fn paste_from_clipboard() -> Option<Result<BlobRef, String>> {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(img) = cb.get_image() {
            return Some(import_rgba(img.width as u32, img.height as u32, &img.bytes));
        }
    }
    // Wayland without the data-control protocol: ask wl-paste.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let types = std::process::Command::new("wl-paste").arg("--list-types").output().ok()?;
        let types = String::from_utf8_lossy(&types.stdout);
        let ty = ["image/png", "image/jpeg"].into_iter().find(|t| types.lines().any(|l| l.trim() == *t))?;
        let out = std::process::Command::new("wl-paste").args(["--no-newline", "--type", ty]).output().ok()?;
        if out.status.success() && !out.stdout.is_empty() {
            return Some(import_file(&out.stdout));
        }
    }
    None
}

/// Whether a dropped or picked file is a picture the canvas takes.
pub fn is_picture(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.to_ascii_lowercase().as_str()))
}

