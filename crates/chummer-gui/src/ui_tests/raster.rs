//! A small software renderer for the headless UI tests: egui's
//! tessellated meshes and textures to a PNG, with no GPU or display.
//! Used by the `screenshots` test to look at pages while working on the
//! UI; it blends in sRGB space like egui's own renderers, so the pictures
//! match the app closely (not bit for bit).

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::{self, epaint, Color32, TextureId};

#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, Tex>,
}

struct Tex {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

impl Raster {
    /// Apply a frame's texture changes (call for every frame, in order).
    pub fn apply(&mut self, delta: &egui::TexturesDelta) {
        for (id, d) in &delta.set {
            let egui::ImageData::Color(img) = &d.image;
            let [w, h] = img.size;
            match d.pos {
                None => {
                    self.textures.insert(*id, Tex { w, h, px: img.pixels.clone() });
                }
                Some([x0, y0]) => {
                    let Some(t) = self.textures.get_mut(id) else { continue };
                    for y in 0..h {
                        for x in 0..w {
                            if x0 + x < t.w && y0 + y < t.h {
                                t.px[(y0 + y) * t.w + x0 + x] = img.pixels[y * w + x];
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Draw `prims` on a `size` (pixels) canvas and write a PNG.
    pub fn render(&self, prims: &[epaint::ClippedPrimitive], ppp: f32, size: [usize; 2], bg: Color32, out: &Path) {
        let [w, h] = size;
        let mut fb: Vec<[f32; 4]> = vec![[bg.r() as f32, bg.g() as f32, bg.b() as f32, 255.0]; w * h];
        for p in prims {
            let epaint::Primitive::Mesh(mesh) = &p.primitive else { continue };
            let Some(tex) = self.textures.get(&mesh.texture_id) else { continue };
            let clip = p.clip_rect;
            let cx0 = ((clip.min.x * ppp).floor().max(0.0)) as i64;
            let cy0 = ((clip.min.y * ppp).floor().max(0.0)) as i64;
            let cx1 = ((clip.max.x * ppp).ceil()).min(w as f32) as i64;
            let cy1 = ((clip.max.y * ppp).ceil()).min(h as f32) as i64;
            if cx0 >= cx1 || cy0 >= cy1 {
                continue;
            }
            for tri in mesh.indices.as_chunks::<3>().0 {
                let v = [&mesh.vertices[tri[0] as usize], &mesh.vertices[tri[1] as usize], &mesh.vertices[tri[2] as usize]];
                let p: [(f32, f32); 3] = [(v[0].pos.x * ppp, v[0].pos.y * ppp), (v[1].pos.x * ppp, v[1].pos.y * ppp), (v[2].pos.x * ppp, v[2].pos.y * ppp)];
                let area = edge(p[0], p[1], p[2]);
                if area.abs() < 1e-6 {
                    continue;
                }
                let minx = (p.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor() as i64).max(cx0);
                let maxx = (p.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil() as i64).min(cx1);
                let miny = (p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor() as i64).max(cy0);
                let maxy = (p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as i64).min(cy1);
                for y in miny..maxy {
                    for x in minx..maxx {
                        let c = (x as f32 + 0.5, y as f32 + 0.5);
                        let w0 = edge(p[1], p[2], c) / area;
                        let w1 = edge(p[2], p[0], c) / area;
                        let w2 = edge(p[0], p[1], c) / area;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let col = |i: usize| -> f32 { w0 * v[0].color[i] as f32 + w1 * v[1].color[i] as f32 + w2 * v[2].color[i] as f32 };
                        let u = w0 * v[0].uv.x + w1 * v[1].uv.x + w2 * v[2].uv.x;
                        let vv = w0 * v[0].uv.y + w1 * v[1].uv.y + w2 * v[2].uv.y;
                        let t = sample(tex, u, vv);
                        let src = [col(0) * t[0] / 255.0, col(1) * t[1] / 255.0, col(2) * t[2] / 255.0, col(3) * t[3] / 255.0];
                        let d = &mut fb[y as usize * w + x as usize];
                        let k = 1.0 - src[3] / 255.0;
                        for i in 0..4 {
                            d[i] = src[i] + d[i] * k;
                        }
                    }
                }
            }
        }
        let mut img = image::RgbaImage::new(w as u32, h as u32);
        for (i, px) in img.pixels_mut().enumerate() {
            let c = fb[i];
            *px = image::Rgba([c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, 255]);
        }
        if let Some(dir) = out.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        img.save(out).expect("write screenshot");
    }
}

fn edge(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Bilinear sample, premultiplied, 0..255.
fn sample(t: &Tex, u: f32, v: f32) -> [f32; 4] {
    let x = (u * t.w as f32 - 0.5).clamp(0.0, (t.w - 1) as f32);
    let y = (v * t.h as f32 - 0.5).clamp(0.0, (t.h - 1) as f32);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(t.w - 1), (y0 + 1).min(t.h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let p = |x: usize, y: usize| t.px[y * t.w + x];
    let mut out = [0.0; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let a = p(x0, y0)[i] as f32 * (1.0 - fx) + p(x1, y0)[i] as f32 * fx;
        let b = p(x0, y1)[i] as f32 * (1.0 - fx) + p(x1, y1)[i] as f32 * fx;
        *o = a * (1.0 - fy) + b * fy;
    }
    out
}
