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
                widgets::empty_state(ui, icons::MAP_TRIFOLD, &lang.tr("City map"), &lang.tr("Choose your city's folder: the one with its .gpkg file and districts.json. The map stays on this computer and is yours alone; your pins, notes and district changes are kept beside it in city-overrides.json."));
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
        let mut side_open = self.side_open;
        super::boards::side_panel(ctx, "city", &mut side_open, &lang.tr("City map"), lang, |ui| {
            if widgets::button(ui, Some(icons::FOLDER_OPEN), &lang.tr("Another city folder…"), Look::Ghost, 24.0).clicked() {
                crate::bg::dialog(ctx, PICK, || rfd::FileDialog::new().pick_folder());
            }
            ui.add_space(6.0);
            let r = widgets::text_field(ui, &mut map.search, &lang.tr("Find a place or district"), ui.available_width());
            if r.changed() {
                map.search_now();
            }
            {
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
                // A battle map from a square of the city.
                ui.label(widgets::overline(&lang.tr("Battle map"), &ws));
                // What it brings over from the city (the ground always comes).
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(12.0, 4.0);
                    let b = &mut map.bring;
                    for (on, label) in [(&mut b.buildings, "Buildings"), (&mut b.walls, "Walls"), (&mut b.fences, "Fences"), (&mut b.hedges, "Hedges"), (&mut b.trees, "Trees"), (&mut b.bushes, "Bushes")] {
                        widgets::check(ui, on, &lang.tr(label));
                    }
                });
                if map.making() {
                    ui.label(RichText::new(lang.tr("Drawing the battle map…")).size(12.0).color(ws.muted));
                } else if map.picking {
                    ui.label(widgets::text(lang.tr("Drag over the area on the map (Esc: cancel)."), widgets::Role::Caption, ws.accent));
                } else if widgets::button(ui, Some(icons::GRID_FOUR), &lang.tr("Mark an area…"), Look::Secondary, 26.0).on_hover_text(lang.tr("A battle map (2 m squares) of the area you drag over: roads and the ground, with buildings, walls and trees as shapes")).clicked() {
                    map.picking = true;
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
                    ui.label(widgets::text(lang.tr("Click a district to see and change its 2080 profile. Pins (I), text boxes (N), text and areas are yours, kept beside the city."), widgets::Role::Caption, ws.muted));
                }
            }
        });
        self.side_open = side_open;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            let out = map.ui(ui, lang);
            // The map data's attribution, and whether tiles are still coming.
            let r = ui.max_rect();
            let mut text = "© OpenStreetMap contributors".to_owned();
            if map.busy() {
                text = format!("{}  ·  {text}", lang.tr("Drawing the map…"));
            }
            let g = ui.painter().layout_no_wrap(text, egui::FontId::proportional(10.5), ws.muted);
            let at = r.right_bottom() - g.size() - egui::vec2(8.0, 6.0);
            ui.painter().rect_filled(egui::Rect::from_min_size(at, g.size()).expand(3.0), 3.0, ws.chrome.gamma_multiply(0.85));
            ui.painter().galley(at, g, ws.muted);
            if let Some(s) = out.status {
                *env.status = Some(s);
            }
        });
        if let Some(made) = map.take_made() {
            match made {
                Ok(m) => {
                    let id = self.battle_from_city(m, lang);
                    self.go_page = Some(super::drawer::GmPage::Scene(chummer_core::campaign::scene::SceneKind::Battle, id));
                }
                Err(e) => *env.status = Some((lang.tr_fmt("The battle map could not be made: {0}", &[&e]), true)),
            }
        }
        let Some(map) = self.city.as_mut() else { return };
        if let Err(e) = map.save() {
            *env.status = Some((lang.tr_fmt("Could not save the map changes: {0}", &[&e]), true));
        }
    }
}
