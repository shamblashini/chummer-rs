//! The GM's Boards tab: the campaign's boards in a list, the open one on
//! the canvas. A board is the GM's alone until shared with the players.
//!
//! Offline the boards are the campaign file's. Online the server holds
//! them: changes go to it through the session (shown at once), and the
//! campaign file keeps a copy, so the boards are there offline too.

use chummer_core::campaign::scene::{Author, Meta, Scene, SceneCmd, SceneKind, Visibility};
use chummer_core::campaign::SceneId;
use eframe::egui::{self, RichText};

use super::workspace::Env;
use super::GmScreen;
use crate::canvas::remote::BlobSync;
use crate::canvas::Canvas;
use crate::theme;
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
    /// Online: the file's boards the server lacked were sent (once a run).
    uploaded: bool,
    /// Online: the session's board revision last copied into the file.
    mirrored: u64,
    pictures: BlobSync,
}

impl GmScreen {
    /// The boards as shown: the server's (online) or the file's.
    fn board_scenes(&self) -> Vec<Scene> {
        match &self.online {
            Some(o) => match o.session.try_replica() {
                Some(r) => r.scenes().shown().values().cloned().collect(),
                None => self.campaign.scenes.clone(),
            },
            None => self.campaign.scenes.clone(),
        }
    }

    /// Change board `id` (through the server when online).
    fn board_cmds(&mut self, id: SceneId, cmds: Vec<SceneCmd>, applied_here: Option<&Scene>) {
        if cmds.is_empty() {
            return;
        }
        match &self.online {
            Some(o) => {
                o.session.edit_scenes(|s| s.local(id, cmds));
                // The file keeps the board as shown.
                if let Some(s) = applied_here {
                    self.mirror_one(s.clone());
                }
            }
            None => {
                if let Some(s) = self.campaign.scenes.iter_mut().find(|s| s.id == id) {
                    for c in &cmds {
                        let _ = s.apply(c, Author::Gm);
                    }
                }
            }
        }
        self.dirty = true;
    }

    fn mirror_one(&mut self, s: Scene) {
        match self.campaign.scenes.iter_mut().find(|x| x.id == s.id) {
            Some(x) => *x = s,
            None => self.campaign.scenes.push(s),
        }
    }

    fn board_new(&mut self, s: Scene) {
        if let Some(o) = &self.online {
            o.session.edit_scenes(|c| c.put(s.clone()));
        }
        self.campaign.scenes.push(s);
        self.dirty = true;
    }

    fn board_delete(&mut self, id: SceneId) {
        if let Some(o) = &self.online {
            o.session.edit_scenes(|c| c.delete(id));
        }
        self.campaign.scenes.retain(|s| s.id != id);
        self.dirty = true;
    }

    /// Online: send the file's boards the server lacks, keep the file's
    /// copy up to date, and move pictures both ways.
    fn sync_boards(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.online else { return };
        let session = o.session.clone();
        let Some(r) = session.try_replica() else { return };
        // Joined once: the server's boards are known.
        if r.membership().is_none() {
            return;
        }
        let rev = r.scenes().rev();
        let shown: Vec<Scene> = r.scenes().shown().values().cloned().collect();
        let known: Vec<SceneId> = r.scenes().confirmed().keys().copied().chain(shown.iter().map(|s| s.id)).collect();
        drop(r);
        if !self.boards.uploaded {
            self.boards.uploaded = true;
            let missing: Vec<Scene> = self.campaign.scenes.iter().filter(|s| !known.contains(&s.id)).cloned().collect();
            if !missing.is_empty() {
                session.edit_scenes(|c| {
                    for s in missing {
                        c.put(s);
                    }
                });
            }
        }
        if rev != self.boards.mirrored {
            self.boards.mirrored = rev;
            if shown != self.campaign.scenes && !shown.is_empty() {
                self.campaign.scenes = shown.clone();
                self.dirty = true;
            }
        }
        let want: Vec<_> = shown.iter().flat_map(|s| s.blobs().into_iter().map(|b| b.id.clone())).collect();
        // The GM's app has every picture of the GM's boards to give.
        self.boards.pictures.tick(ctx, &session, &want, &want);
    }

    /// The Boards tab.
    pub(crate) fn ws_boards(&mut self, ctx: &egui::Context, env: &mut Env) {
        let ws = theme::current(ctx).ws;
        let lang = env.lang;
        self.sync_boards(ctx);
        let scenes = self.board_scenes();
        let boards: Vec<(SceneId, String, Visibility)> = scenes.iter().filter(|s| s.kind == SceneKind::Board).map(|s| (s.id, s.name.clone(), s.visibility)).collect();
        // Keep the open board one that exists.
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
                        self.board_new(s);
                    }
                });
            });
            ui.add_space(8.0);
            if boards.is_empty() {
                ui.label(widgets::text(lang.tr("No boards yet. A board holds notes, text and pictures: clues, leads, a mission briefing. Share one to let the players see it."), widgets::Role::Caption, ws.muted));
            }
            for (id, name, vis) in &boards {
                self.board_row(ui, *id, name, *vis, &scenes, env);
            }
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            let Some(open) = self.boards.open else {
                ui.add_space(60.0);
                widgets::empty_state(ui, icons::CHALKBOARD_SIMPLE, &lang.tr("Boards"), &lang.tr("Make a board with New: then add notes (N), text (T), shapes and arrows, or paste and drop pictures."));
                return;
            };
            let Some(mut scene) = scenes.iter().find(|s| s.id == open).cloned() else { return };
            self.board_header(ui, &scene, env);
            let out = self.boards.canvas.ui(ui, &mut scene, Author::Gm, lang);
            if !out.applied.is_empty() {
                self.board_cmds(open, out.applied, Some(&scene));
            }
            if let Some(s) = out.status {
                *env.status = Some(s);
            }
        });
    }

    fn board_row(&mut self, ui: &mut egui::Ui, id: SceneId, name: &str, vis: Visibility, scenes: &[Scene], env: &mut Env) {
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
                    let new = text.trim().to_owned();
                    self.boards.renaming = None;
                    if !new.is_empty() && new != name {
                        self.board_meta(id, Meta { name: Some(new), ..Default::default() });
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
                self.board_meta(id, Meta { visibility: Some(if shared { Visibility::Gm } else { Visibility::Players }), ..Default::default() });
            }
            if ui.button(lang.tr("Duplicate")).clicked() {
                ui.close();
                if let Some(s) = scenes.iter().find(|s| s.id == id) {
                    let mut copy = s.clone();
                    copy.id = SceneId::random();
                    copy.name = lang.tr_fmt("{0} (copy)", &[&s.name]);
                    copy.visibility = Visibility::Gm;
                    self.boards.open = Some(copy.id);
                    self.board_new(copy);
                }
            }
            ui.separator();
            let asked = self.boards.delete_ask == Some(id);
            let label = if asked { lang.tr("Click again to delete (no undo)") } else { lang.tr("Delete board…") };
            if ui.add(egui::Button::new(RichText::new(label).color(ws.error))).clicked() {
                if asked {
                    ui.close();
                    self.board_delete(id);
                    self.boards.delete_ask = None;
                } else {
                    self.boards.delete_ask = Some(id);
                }
            }
        });
    }

    fn board_meta(&mut self, id: SceneId, m: Meta) {
        let mut shown = self.board_scenes().into_iter().find(|s| s.id == id);
        if let Some(s) = &mut shown {
            let _ = s.apply(&SceneCmd::SetMeta(m.clone()), Author::Gm);
        }
        self.board_cmds(id, vec![SceneCmd::SetMeta(m)], shown.as_ref());
    }

    /// The strip over the canvas: who sees the board, and whether players may edit it.
    fn board_header(&mut self, ui: &mut egui::Ui, s: &Scene, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let (id, vis, edit) = (s.id, s.visibility, s.players_edit);
        egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(&s.name).font(widgets::bold(14.0)).color(ws.text));
                if self.online.is_some() {
                    ui.label(RichText::new(lang.tr("on the campaign's server")).size(11.5).color(ws.muted));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if vis == Visibility::Players {
                        let mut e = edit;
                        if widgets::check(ui, &mut e, &lang.tr("Players can edit")).on_hover_text(lang.tr("Players may add notes and move what is not locked or hidden")).changed() {
                            self.board_meta(id, Meta { players_edit: Some(e), ..Default::default() });
                        }
                    }
                    let items = [(lang.tr("GM only"), lang.tr("Only you see this board")), (lang.tr("Players"), lang.tr("Every player of the campaign sees it (hidden objects stay yours)"))];
                    let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                    let at = if vis == Visibility::Players { 1 } else { 0 };
                    if let Some(n) = widgets::segmented(ui, &refs, at, 24.0) {
                        self.board_meta(id, Meta { visibility: Some(if n == 1 { Visibility::Players } else { Visibility::Gm }), ..Default::default() });
                    }
                    ui.label(RichText::new(lang.tr("Seen by")).size(11.5).color(ws.muted));
                });
            });
        });
    }
}
