//! The GM's City map tab: the city folder's map, its districts, a search,
//! and the GM's pins, notes and areas. The GM's alone (for now).

use eframe::egui::{self, RichText};

use super::workspace::Env;
use super::GmScreen;
use crate::citymap::{self, CityMap, DistrictEdit};
use crate::theme;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

const PICK: &str = "city:folder";

impl GmScreen {
    /// The City map tab.
    pub(crate) fn ws_city(&mut self, ctx: &egui::Context, env: &mut Env) {
        let ws = theme::current(ctx).ws;
        let lang = env.lang;
        // The folder: picked once, remembered in gui.ini.
        if self.city.is_none() && self.city_error.is_none() {
            let saved = theme::config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| theme::config_get(&t, citymap::CITY_DIR));
            if let Some(dir) = saved.filter(|d| !d.is_empty()) {
                match CityMap::open(std::path::Path::new(&dir), ctx) {
                    Ok(m) => self.city = Some(m),
                    Err(e) => self.city_error = Some(e),
                }
            }
        }
        if let Some(Some(dir)) = crate::bg::take::<Option<std::path::PathBuf>>(PICK) {
            match CityMap::open(&dir, ctx) {
                Ok(m) => {
                    if let Some(path) = theme::config_path() {
                        let old = std::fs::read_to_string(&path).unwrap_or_default();
                        let _ = std::fs::write(&path, theme::config_set(&old, citymap::CITY_DIR, &dir.to_string_lossy()));
                    }
                    self.city = Some(m);
                    self.city_error = None;
                }
                Err(e) => self.city_error = Some(e),
            }
        }
        let Some(map) = self.city.as_mut() else {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 24, right: 24, top: 60, bottom: 8 })).show(ctx, |ui| {
                widgets::empty_state(ui, icons::MAP_TRIFOLD, &lang.tr("City map"), &lang.tr("Choose your city's folder: the one with its .gpkg file and districts.json (the Wrocław 2080 pipeline's city folder). The map stays on this computer and is yours alone; your pins, notes and district changes are kept beside it in city-overrides.json."));
                ui.vertical_centered(|ui| {
                    if let Some(e) = &self.city_error {
                        ui.label(RichText::new(e).color(ws.error));
                    }
                    if widgets::button(ui, Some(icons::FOLDER_OPEN), &lang.tr("Choose the city folder…"), Look::Primary, 30.0).clicked() {
                        crate::bg::dialog(ctx, PICK, || rfd::FileDialog::new().pick_folder());
                    }
                });
            });
            return;
        };
        egui::SidePanel::left("ws_gm_city").exact_width(290.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 12, right: 12, top: 12, bottom: 8 })).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(lang.tr("City map")).font(widgets::bold(15.0)).color(ws.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::FOLDER_OPEN, 24.0).on_hover_text(lang.tr("Another city folder…")).clicked() {
                        crate::bg::dialog(ctx, PICK, || rfd::FileDialog::new().pick_folder());
                    }
                });
            });
            ui.add_space(6.0);
            let r = widgets::text_field(ui, &mut map.search, &lang.tr("Find a place or district"), ui.available_width());
            if r.changed() {
                map.search_now();
            }
            egui::ScrollArea::vertical().id_salt("city_side").show(ui, |ui| {
                if !map.hits.is_empty() {
                    let hits = map.hits.clone();
                    for h in hits.iter().take(30) {
                        let glyph = if h.layer == chummer_map::Layer::Districts { icons::POLYGON } else { icons::MAP_PIN };
                        let resp = widgets::nav_item(ui, false, glyph, &h.name, None).on_hover_text(&h.detail);
                        if resp.clicked() {
                            let zoom = if h.layer == chummer_map::Layer::Districts { 0.25 } else { 2.0 };
                            map.fly_to = Some(([h.at[0], -h.at[1]], zoom));
                            if h.layer == chummer_map::Layer::Districts {
                                map.select_at([h.at[0], -h.at[1]]);
                            }
                        }
                    }
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    widgets::check(ui, &mut map.show_labels, &lang.tr("Labels"));
                    widgets::check(ui, &mut map.show_districts, &lang.tr("District names"));
                });
                if map.has_overlays() {
                    use crate::citymap::Overlay;
                    ui.add_space(4.0);
                    ui.label(widgets::overline(&lang.tr("Overlay"), &ws));
                    let items = [(lang.tr("None"), String::new()), (lang.tr("Security"), lang.tr("Security rating, AAA to Z")), (lang.tr("Matrix"), lang.tr("Device density: more hosts, more noise")), (lang.tr("Astral"), lang.tr("Background count: green sanctified or natural, purple toxic"))];
                    let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                    let at = [Overlay::None, Overlay::Security, Overlay::Matrix, Overlay::Astral].iter().position(|o| *o == map.overlay).unwrap_or(0);
                    if let Some(n) = widgets::segmented(ui, &refs, at, 24.0) {
                        map.overlay = [Overlay::None, Overlay::Security, Overlay::Matrix, Overlay::Astral][n];
                    }
                    if map.overlay == Overlay::Security {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (i, code) in ["Z", "E", "D", "C", "B", "A", "AA", "AAA"].iter().enumerate() {
                                widgets::dot(ui, crate::citymap::SECURITY[i], 9.0);
                                ui.label(RichText::new(*code).size(11.0).color(ws.text));
                            }
                        });
                    }
                }
                ui.add_space(8.0);
                // The selected district: its numbers and the GM's 2080 profile.
                if let Some((id, _)) = map.selected.clone() {
                    let d = map.city.district(&id).cloned().unwrap_or_default();
                    widgets::card(&ws, None).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(map.district_name(&id)).font(widgets::bold(14.0)).color(ws.text));
                        ui.label(RichText::new(format!("{} · {} · {:.2} km²", d.name, d.zone, d.area_km2)).size(11.5).color(ws.muted));
                        let mut edit = map.overrides.districts.get(&id).cloned().unwrap_or_else(|| DistrictEdit { name: d.sr.name.clone().unwrap_or_default(), archetype: d.sr.archetype.clone(), security: d.sr.security.clone(), notes: d.sr.notes.clone() });
                        let before = edit.clone();
                        ui.add_space(4.0);
                        ui.label(widgets::overline(&lang.tr("2080 name"), &ws));
                        widgets::text_field(ui, &mut edit.name, &d.name, ui.available_width());
                        ui.label(widgets::overline(&lang.tr("Archetype"), &ws));
                        widgets::text_field(ui, &mut edit.archetype, "", ui.available_width());
                        ui.label(widgets::overline(&lang.tr("Security"), &ws));
                        ui.horizontal_wrapped(|ui| {
                            for code in ["AAA", "AA", "A", "B", "C", "D", "E", "Z"] {
                                if ui.selectable_label(edit.security == code, code).clicked() {
                                    edit.security = code.to_owned();
                                }
                            }
                        });
                        if !d.sr.blurb.is_empty() {
                            ui.label(RichText::new(&d.sr.blurb).size(11.5).italics().color(ws.muted));
                        }
                        ui.label(widgets::overline(&lang.tr("GM notes"), &ws));
                        crate::workspace::dialog::notes_area(ui, ("city_notes", &id), &mut edit.notes, 5, &lang.tr("What happens here, who runs it"));
                        if edit != before {
                            map.overrides.districts.insert(id.clone(), edit);
                            map.mark_dirty();
                        }
                        // The pipeline's numbers.
                        if let Some(s) = d.stats.as_object() {
                            ui.add_space(4.0);
                            for (k, label) in [("buildings", "Buildings"), ("pois", "Places"), ("avg_sr_levels", "Floors (2080)"), ("historic_share", "Historic"), ("green_share", "Green")] {
                                if let Some(v) = s.get(k).and_then(|v| v.as_f64()) {
                                    let shown = if k.ends_with("share") { format!("{:.0} %", v * 100.0) } else if v.fract() != 0.0 { format!("{v:.1}") } else { format!("{v:.0}") };
                                    widgets::stat_row(ui, &lang.tr(label), &shown, false);
                                }
                            }
                        }
                    });
                } else {
                    ui.label(widgets::text(lang.tr("Click a district to see and change its 2080 profile. Pins (I), notes (N), text and areas are yours, kept beside the city."), widgets::Role::Caption, ws.muted));
                }
            });
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.label(RichText::new("© OpenStreetMap contributors").size(10.5).color(ws.muted));
                if map.busy() {
                    ui.label(RichText::new(lang.tr("Drawing the map…")).size(11.0).color(ws.muted));
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            let out = map.ui(ui, lang);
            if let Some(s) = out.status {
                *env.status = Some(s);
            }
        });
        if let Err(e) = map.save() {
            *env.status = Some((format!("city-overrides.json: {e}"), true));
        }
    }
}
