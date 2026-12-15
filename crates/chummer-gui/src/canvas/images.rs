//! Pictures on the canvas: textures made from the image store in the
//! background, and pictures brought in (pasted, dropped, picked).

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use chummer_core::blob::{BlobId, BlobRef, Store};
use eframe::egui;

/// The largest side of a texture; bigger pictures are scaled down for
/// showing (the stored file keeps its size).
const MAX_SIDE: u32 = 4096;

enum Slot {
    Loading,
    Ready(egui::TextureHandle),
    /// Not in the store (yet: online, it may still be on its way).
    Missing,
    Failed,
}

/// A finished load: the picture, or `None` when it could not be read.
type Loaded = (BlobId, Option<egui::ColorImage>);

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
    Ready(egui::TextureHandle),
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
            let slot = match img {
                Some(img) => Slot::Ready(ctx.load_texture(format!("blob-{}", &id.0[..12]), img, egui::TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, wrap_mode: egui::TextureWrapMode::ClampToEdge, mipmap_mode: Some(egui::TextureFilter::Linear) })),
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
        std::thread::spawn(move || {
            let img = store.get(&id).and_then(|b| decode(&b));
            let _ = tx.send((id, img));
            ctx2.request_repaint();
        });
        Shown::Loading
    }
}

/// Decode and scale a picture for showing.
pub fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE { img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// Put a picture's file into the image store. Only PNG and JPEG files
/// (what every client can show) are kept as they are; anything else must
/// come through [`import_rgba`].
pub fn import_file(bytes: &[u8]) -> Result<BlobRef, String> {
    let format = image::guess_format(bytes).map_err(|_| "Not a picture".to_owned())?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
        let rgba = img.to_rgba8();
        return import_rgba(rgba.width(), rgba.height(), rgba.as_raw());
    }
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?.into_dimensions().map_err(|e| e.to_string())?;
    let store = Store::user().ok_or("No folder for pictures")?;
    let id = store.put(bytes).map_err(|e| e.to_string())?;
    Ok(BlobRef { id, width, height })
}

/// Store raw RGBA pixels (a pasted screenshot) as a PNG.
pub fn import_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<BlobRef, String> {
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or("Bad picture data")?;
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let store = Store::user().ok_or("No folder for pictures")?;
    let id = store.put(&png).map_err(|e| e.to_string())?;
    Ok(BlobRef { id, width, height })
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
