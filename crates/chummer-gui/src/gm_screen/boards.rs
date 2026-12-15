//! The GM's Boards tab: the campaign's boards in a list, the open one on
//! the canvas. A board is the GM's alone until shared with the players.

use chummer_core::campaign::scene::{Author, Meta, Scene, SceneCmd, SceneKind, Visibility};
use chummer_core::campaign::SceneId;
use eframe::egui::{self, RichText};

use super::GmScreen;
use crate::canvas::Canvas;
use crate::theme;
use super::workspace::Env;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// The Boards tab's state.
#[derive(Default)]
pub struct BoardsState {
    pub canvas: Canvas,
    /// The board shown.
    pub open: Option<SceneId>,
    /// A board being renamed, and its new name.
    renaming: Option<(SceneId, String)>,
    /// A board the GM asked to delete (a second click deletes it).
    delete_ask: Option<SceneId>,
}

impl GmScreen {
    /// The Boards tab.
    pub(crate) fn ws_boards(&mut self, ctx: &egui::Context, env: &mut Env) {
        let ws = theme::current(ctx).ws;
        let lang = env.lang;
        // Keep the open board one that exists.
        let boards: Vec<(SceneId, String, Visibility)> = self.campaign.scenes.iter().filter(|s| s.kind == SceneKind::Board).map(|s| (s.id, s.name.clone(), s.visibility)).collect();
        if self.boards.open.is_none_or(|id| !boards.iter().any(|b| b.0 == id)) {
            self.boards.open = boards.first().map(|b| b.0);
        }
        egui::SidePanel::left("ws_gm_boards_list").exact_width(240.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 8 })).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(lang.tr("Boards")).font(widgets::bold(15.0)).color(ws.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, Some(icons::PLUS), &lang.tr("New"), Look::Secondary, 26.0).on_hover_text(lang.tr("A new board, for the GM until shared")).clicked() {
                        let n = boards.len() + 1;
                        let s = Scene::new(lang.tr_fmt("Board {0}", &[&n]), SceneKind::Board);
                        self.boards.open = Some(s.id);
                        self.boards.renaming = Some((s.id, s.name.clone()));
                        self.campaign.scenes.push(s);
                        self.dirty = true;
                    }
                });
            });
            ui.add_space(8.0);
            if boards.is_empty() {
                ui.label(widgets::text(lang.tr("No boards yet. A board holds notes, text and pictures: clues, leads, a mission briefing. Share one to let the players see it."), widgets::Role::Caption, ws.muted));
            }
            for (id, name, vis) in &boards {
                self.board_row(ui, *id, name, *vis, env);
            }
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            let Some(open) = self.boards.open else {
                ui.add_space(60.0);
                widgets::empty_state(ui, icons::CHALKBOARD_SIMPLE, &lang.tr("Boards"), &lang.tr("Make a board with New: then add notes (N), text (T), shapes and arrows, or paste and drop pictures."));
                return;
            };
            let Some(i) = self.campaign.scenes.iter().position(|s| s.id == open) else { return };
            self.board_header(ui, i, env);
            let scene = &mut self.campaign.scenes[i];
            let out = self.boards.canvas.ui(ui, scene, Author::Gm, lang);
            if !out.applied.is_empty() {
                self.dirty = true;
            }
            if let Some(s) = out.status {
                *env.status = Some(s);
            }
        });
    }

    fn board_row(&mut self, ui: &mut egui::Ui, id: SceneId, name: &str, vis: Visibility, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let on = self.boards.open == Some(id);
        if let Some((rid, text)) = &mut self.boards.renaming {
            if *rid == id {
                let r = widgets::text_field(ui, text, &lang.tr("Board name"), ui.available_width());
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let done = r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter));
                if done {
                    let name = text.trim().to_owned();
                    self.boards.renaming = None;
                    if let Some(s) = self.campaign.scenes.iter_mut().find(|s| s.id == id) {
                        if !name.is_empty() && name != s.name && s.apply(&SceneCmd::SetMeta(Meta { name: Some(name), ..Default::default() }), Author::Gm).is_ok() {
                            self.dirty = true;
                        }
                    }
                }
                return;
            }
        }
        let glyph = if vis == Visibility::Players { icons::USERS_THREE } else { icons::CHALKBOARD_SIMPLE };
        let r = widgets::nav_item(ui, on, glyph, name, None).on_hover_text(lang.tr(if vis == Visibility::Players { "Shared with the players" } else { "The GM's only" }));
        if r.clicked() {
            self.boards.open = Some(id);
        }
        if r.double_clicked() {
            self.boards.renaming = Some((id, name.to_owned()));
        }
        r.context_menu(|ui| {
            if ui.button(lang.tr("Rename")).clicked() {
                ui.close();
                self.boards.renaming = Some((id, name.to_owned()));
            }
            let shared = vis == Visibility::Players;
            if ui.button(lang.tr(if shared { "Keep for the GM only" } else { "Share with the players" })).clicked() {
                ui.close();
                self.set_board_visibility(id, if shared { Visibility::Gm } else { Visibility::Players });
            }
            if ui.button(lang.tr("Duplicate")).clicked() {
                ui.close();
                if let Some(s) = self.campaign.scenes.iter().find(|s| s.id == id) {
                    let mut copy = s.clone();
                    copy.id = SceneId::random();
                    copy.name = lang.tr_fmt("{0} (copy)", &[&s.name]);
                    copy.visibility = Visibility::Gm;
                    self.boards.open = Some(copy.id);
                    self.campaign.scenes.push(copy);
                    self.dirty = true;
                }
            }
            ui.separator();
            let asked = self.boards.delete_ask == Some(id);
            let label = if asked { lang.tr("Click again to delete (no undo)") } else { lang.tr("Delete board…") };
            if ui.add(egui::Button::new(RichText::new(label).color(ws.error))).clicked() {
                if asked {
                    ui.close();
                    self.campaign.scenes.retain(|s| s.id != id);
                    self.boards.delete_ask = None;
                    self.dirty = true;
                } else {
                    self.boards.delete_ask = Some(id);
                }
            }
        });
    }

    fn set_board_visibility(&mut self, id: SceneId, v: Visibility) {
        if let Some(s) = self.campaign.scenes.iter_mut().find(|s| s.id == id) {
            if s.apply(&SceneCmd::SetMeta(Meta { visibility: Some(v), ..Default::default() }), Author::Gm).is_ok() {
                self.dirty = true;
            }
        }
    }

    /// The strip over the canvas: who sees the board, and whether players may edit it.
    fn board_header(&mut self, ui: &mut egui::Ui, i: usize, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let (id, name, vis, edit) = {
            let s = &self.campaign.scenes[i];
            (s.id, s.name.clone(), s.visibility, s.players_edit)
        };
        egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(&name).font(widgets::bold(14.0)).color(ws.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if vis == Visibility::Players {
                        let mut e = edit;
                        if widgets::check(ui, &mut e, &lang.tr("Players can edit")).on_hover_text(lang.tr("Players may add notes and move what is not locked or hidden")).changed() {
                            let s = &mut self.campaign.scenes[i];
                            if s.apply(&SceneCmd::SetMeta(Meta { players_edit: Some(e), ..Default::default() }), Author::Gm).is_ok() {
                                self.dirty = true;
                            }
                        }
                    }
                    let items = [(lang.tr("GM only"), lang.tr("Only you see this board")), (lang.tr("Players"), lang.tr("Every player of the campaign sees it (hidden objects stay yours)"))];
                    let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                    let at = if vis == Visibility::Players { 1 } else { 0 };
                    if let Some(n) = widgets::segmented(ui, &refs, at, 24.0) {
                        self.set_board_visibility(id, if n == 1 { Visibility::Players } else { Visibility::Gm });
                    }
                    ui.label(RichText::new(lang.tr("Seen by")).size(11.5).color(ws.muted));
                });
            });
        });
    }
}
