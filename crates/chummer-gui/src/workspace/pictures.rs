//! A character's pictures on Character Info: the Matrix icon (their
//! picture on every commlink) and the reference art. The sheet names them
//! by content ([`chummer_core::pictures`]); a campaign's server is sent
//! those it lacks, and gives those this computer lacks.

use std::path::PathBuf;

use chummer_core::blob::{BlobRef, Store};
use chummer_core::command::Command;
use chummer_core::lang::Language;
use eframe::egui::{self, Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::canvas::images;
use crate::pdf_ui::Status;
use crate::theme;
use crate::workspace::commlink::picture;
use crate::workspace::widgets::{Look, CONTROL_H};
use crate::workspace::{dialog, icons, widgets};

use super::CharacterView;

/// How tall the pictures are shown.
const TALL: f32 = 112.0;
/// The Matrix icon's longest side, as kept (it goes to everyone).
const ICON_SIDE: u32 = 512;

#[derive(Default)]
pub struct State {
    blobs: crate::canvas::remote::BlobSync,
    looking: Option<BlobRef>,
    /// Chummer5a's mugshots as pictures of the store, and what of the
    /// character they were read from.
    shots: Option<(u64, Vec<BlobRef>)>,
    /// Where the Matrix icon was drawn (a picture dropped on it).
    icon_at: Option<Rect>,
}

/// What was read: for the icon, or for the reference art.
type Read = Result<(bool, Vec<BlobRef>), String>;

fn read(paths: Vec<PathBuf>, icon: bool) -> Read {
    let mut out = Vec::new();
    for p in paths {
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        out.push(if icon { icon_of(&bytes) } else { images::import_file(&bytes) }.map_err(|e| format!("{}: {e}", p.display()))?);
        if icon {
            break;
        }
    }
    Ok((icon, out))
}

/// A picture made small enough for an icon.
fn icon_of(bytes: &[u8]) -> Result<BlobRef, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    if img.width().max(img.height()) <= ICON_SIDE {
        return images::import_file(bytes);
    }
    let (out, width, height) = images::compact(img.resize(ICON_SIDE, ICON_SIDE, image::imageops::FilterType::Lanczos3))?;
    let id = Store::user().ok_or("No folder for pictures")?.put(&out).map_err(|e| e.to_string())?;
    Ok(BlobRef { id, width, height })
}

/// Picture `p` as large as the window takes. `Some(save)` when it closes.
pub(crate) fn look(ctx: &egui::Context, lang: &Language, p: &BlobRef) -> Option<bool> {
    let room = ctx.content_rect().size() - egui::vec2(80.0, 130.0);
    let size = egui::vec2(p.width.max(1) as f32, p.height.max(1) as f32);
    let size = (size * (room.x / size.x).min(room.y / size.y).min(1.0)).max(Vec2::splat(40.0));
    let mut done = None;
    dialog::modal(ctx, "picture_look", size.x.max(220.0), |ui| {
        let ws = theme::ws(ui);
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            if !picture(ui, p, rect, CornerRadius::same(4)) {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, lang.tr("Picture on its way…"), FontId::proportional(12.0), ws.muted);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, None, &lang.tr("Close"), Look::Primary, CONTROL_H).clicked() {
                done = Some(false);
            }
            if widgets::button(ui, Some(icons::DOWNLOAD_SIMPLE), &lang.tr("Save…"), Look::Secondary, CONTROL_H).clicked() {
                done = Some(true);
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            done = Some(false);
        }
    });
    done
}

fn save(ctx: &egui::Context, p: &BlobRef) {
    if let Some(bytes) = Store::user().and_then(|s| s.get(&p.id)) {
        let name = if bytes.starts_with(b"\xFF\xD8") { "picture.jpg" } else { "picture.png" };
        crate::bg::dialog(ctx, "pictures:save", move || rfd::FileDialog::new().set_file_name(name).save_file().map(|p| std::fs::write(&p, bytes).map_err(|e| e.to_string())));
    }
}

/// An empty place for a picture: a well with a sign and words.
fn place(ui: &Ui, rect: Rect, hovered: bool, glyph: &str, text: &str) {
    let ws = theme::ws(ui);
    ui.painter().rect(rect, CornerRadius::same(8), if hovered { ws.hover } else { ws.well }, Stroke::new(1.0_f32, ws.control), StrokeKind::Inside);
    icons::paint(ui.painter(), Rect::from_center_size(rect.center() - egui::vec2(0.0, 9.0), Vec2::splat(24.0)), glyph, 20.0, ws.muted);
    let font = FontId::proportional(11.5);
    ui.painter().text(rect.center() + egui::vec2(0.0, 16.0), Align2::CENTER_CENTER, widgets::fit_text(ui, text, &font, rect.width() - 8.0), font, ws.muted);
}

impl CharacterView {
    fn pictures_job(&self) -> String {
        format!("pictures:{}", self.ws_id())
    }

    /// The pictures of a campaign's character go to and come from its
    /// server, whatever page is open.
    pub(crate) fn pictures_sync(&mut self, ui: &Ui, status: &mut Status) {
        images::Images::of(ui.ctx()).lock().unwrap_or_else(|e| e.into_inner()).poll(ui.ctx());
        if let Some(b) = self.doc.backend() {
            let refs: Vec<_> = chummer_core::pictures::refs(&self.doc.doc).into_iter().map(|p| p.id).collect();
            if !refs.is_empty() {
                self.pictures.blobs.tick(ui.ctx(), b.session(), &refs, &refs);
                if let Some(p) = self.pictures.blobs.problem() {
                    *status = Some((p, true));
                }
            }
        }
        match crate::bg::take::<Read>(&self.pictures_job()) {
            Some(Ok((true, list))) => {
                for picture in list {
                    self.doc.set(Command::SetMatrixIcon { picture: Some(picture) });
                }
            }
            Some(Ok((false, list))) => {
                for picture in list {
                    self.doc.set(Command::AddPicture { picture });
                }
            }
            Some(Err(e)) => *status = Some((e, true)),
            None => {}
        }
        if let Some(Some(Err(e))) = crate::bg::take::<Option<Result<(), String>>>("pictures:save") {
            *status = Some((e, true));
        }
    }

    fn choose_pictures(&self, ui: &Ui, icon: bool) {
        crate::bg::dialog(ui.ctx(), self.pictures_job(), move || {
            let d = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]);
            read(if icon { d.pick_file().into_iter().collect() } else { d.pick_files().unwrap_or_default() }, icon)
        });
    }

    /// Chummer5a's mugshots, as pictures of the store.
    fn mugshots(&mut self) -> Vec<BlobRef> {
        use std::hash::{Hash as _, Hasher as _};
        let shots = chummer_core::pictures::mugshots(&self.doc.doc);
        let mut h = std::hash::DefaultHasher::new();
        shots.hash(&mut h);
        let key = h.finish();
        if self.pictures.shots.as_ref().is_none_or(|s| s.0 != key) {
            // (As the bytes are: the sheet's own picture is found by them.)
            let list = shots.iter().filter_map(|s| {
                let b = chummer_core::contacts::decode_base64(s)?;
                let (width, height) = image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().ok()?.into_dimensions().ok()?;
                Some(BlobRef { id: Store::user()?.put(&b).ok()?, width, height })
            });
            self.pictures.shots = Some((key, list.collect()));
        }
        self.pictures.shots.as_ref().map(|s| s.1.clone()).unwrap_or_default()
    }

    /// The Matrix icon and the reference art.
    pub(crate) fn ws_pictures(&mut self, ui: &mut Ui, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let icon = chummer_core::pictures::matrix_icon(&self.doc.doc);
        let mut art = self.mugshots();
        art.extend(chummer_core::pictures::art(&self.doc.doc));
        let mut cmd = None;
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::heading(ui, &lang.tr("Pictures"), "", 13.0, |_| {});
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(widgets::text(lang.tr("Matrix icon"), widgets::Role::Caption, ws.muted));
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(TALL), Sense::click());
                    self.pictures.icon_at = Some(rect);
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(lang.tr("Their picture on every commlink. Click to change it, or drop a picture on it."));
                    match &icon {
                        Some(p) => {
                            if !picture(ui, p, rect, CornerRadius::same(8)) {
                                place(ui, rect, r.hovered(), icons::IMAGE, &lang.tr("On its way…"));
                            }
                            if r.hovered() {
                                ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.5_f32, ws.accent), StrokeKind::Inside);
                            }
                            egui::Popup::menu(&r).show(|ui| {
                                ui.set_width(190.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if widgets::menu_entry(ui, false, Some(icons::IMAGE), &lang.tr("Choose another…"), "", true) {
                                    self.choose_pictures(ui, true);
                                }
                                if widgets::menu_entry(ui, false, Some(icons::EYE), &lang.tr("Look at it"), "", true) {
                                    self.pictures.looking = Some(p.clone());
                                }
                                if widgets::menu_entry(ui, false, Some(icons::X), &lang.tr("No icon"), "", true) {
                                    cmd = Some(Command::SetMatrixIcon { picture: None });
                                }
                            });
                        }
                        None => {
                            place(ui, rect, r.hovered(), icons::USER, &lang.tr("Choose…"));
                            if r.clicked() {
                                self.choose_pictures(ui, true);
                            }
                        }
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(widgets::text(lang.tr("Reference art"), widgets::Role::Caption, ws.muted));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                        for p in &art {
                            let w = (TALL * p.width.max(1) as f32 / p.height.max(1) as f32).clamp(64.0, 220.0).round().min(ui.max_rect().width());
                            widgets::wrap_for(ui, w);
                            let (rect, r) = ui.allocate_exact_size(egui::vec2(w, TALL), Sense::click());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            if !picture(ui, p, rect, CornerRadius::same(8)) {
                                place(ui, rect, false, icons::IMAGE, &lang.tr("On its way…"));
                            }
                            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r.clicked() {
                                self.pictures.looking = Some(p.clone());
                            }
                            r.context_menu(|ui| {
                                ui.set_width(210.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if widgets::menu_entry(ui, false, Some(icons::USER), &lang.tr("Use as the Matrix icon"), "", true) {
                                    if let Some(i) = Store::user().and_then(|s| s.get(&p.id)).and_then(|b| icon_of(&b).ok()) {
                                        cmd = Some(Command::SetMatrixIcon { picture: Some(i) });
                                    }
                                }
                                if widgets::menu_entry(ui, false, Some(icons::DOWNLOAD_SIMPLE), &lang.tr("Save…"), "", true) {
                                    save(ui.ctx(), p);
                                }
                            });
                            // A × in the corner while the pointer is over it.
                            if ui.rect_contains_pointer(rect) {
                                ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.5_f32, ws.accent), StrokeKind::Inside);
                                let x = Rect::from_min_size(egui::pos2(rect.right() - 24.0, rect.top() + 4.0), Vec2::splat(20.0));
                                let b = ui.interact(x, ui.id().with(("picture_x", &p.id.0)), Sense::click()).on_hover_text(lang.tr("Remove")).on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().circle_filled(x.center(), 10.0, if b.hovered() { ws.hover } else { ws.ground });
                                icons::paint(ui.painter(), x, icons::X, 11.0, ws.text);
                                if b.clicked() {
                                    cmd = Some(Command::RemovePicture { id: p.id.clone() });
                                }
                            }
                        }
                        let w = if art.is_empty() { 200.0_f32.min(ui.max_rect().width()) } else { 84.0 };
                        widgets::wrap_for(ui, w);
                        let (rect, r) = ui.allocate_exact_size(egui::vec2(w, TALL), Sense::click());
                        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(lang.tr("Pictures of the character, their things, their style. Choose files, or drop them on the page."));
                        place(ui, rect, r.hovered(), icons::PLUS, &if art.is_empty() { lang.tr("Add or drop pictures") } else { lang.tr("Add…") });
                        if r.clicked() {
                            self.choose_pictures(ui, false);
                        }
                    });
                });
            });
        });
        // Dropped on the page: on the icon, the icon; else reference art.
        let (dropped, at) = ui.input(|i| (i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).filter(|p| images::is_picture(p)).collect::<Vec<_>>(), i.pointer.latest_pos()));
        if !dropped.is_empty() {
            let on_icon = at.zip(self.pictures.icon_at).is_some_and(|(p, r)| r.contains(p));
            crate::bg::spawn(ui.ctx(), self.pictures_job(), "Reading the picture…", move || read(dropped, on_icon));
        }
        if let Some(p) = self.pictures.looking.clone() {
            if let Some(keep) = look(ui.ctx(), lang, &p) {
                self.pictures.looking = None;
                if keep {
                    save(ui.ctx(), &p);
                }
            }
        }
        cmd.is_some_and(|c| self.doc.set(c))
    }
}
