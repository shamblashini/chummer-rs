//! A joined campaign's boards, as a player sees them: the ones the GM
//! shares, without what the GM hides. A board the GM lets players edit
//! takes their notes and moves.

use chummer_core::campaign::scene::{Author, Scene, Visibility};
use chummer_core::campaign::SceneId;
use eframe::egui::{self, RichText};

use super::widgets;
use super::icons;
use crate::canvas::remote::BlobSync;
use crate::canvas::Canvas;
use crate::theme;
use crate::App;

#[derive(Default)]
pub(crate) struct PlayerBoards {
    canvas: Canvas,
    /// Showing the boards (else the campaign's page).
    pub(crate) on: bool,
    open: Option<SceneId>,
    pictures: BlobSync,
    /// Pictures this player added (theirs to upload).
    mine: Vec<chummer_core::blob::BlobId>,
    /// This player's pings: where, when (Unix ms).
    pings: Vec<([f64; 2], i64)>,
    /// The newest GM pull taken (Unix ms).
    pulled: i64,
}

impl App {
    /// The Campaign / Boards switch over a joined campaign's page; draws the
    /// boards and returns true when they are shown.
    pub(super) fn ws_joined_boards_bar(&mut self, ctx: &egui::Context, i: usize) -> bool {
        let ws = theme::current(ctx).ws;
        let session = self.online.joined[i].session.clone();
        let scenes: Vec<Scene> = match session.try_replica() {
            Some(r) => r.scenes().shown().values().filter(|s| s.visibility == Visibility::Players).cloned().collect(),
            None => return self.ws.boards.on,
        };
        if scenes.is_empty() {
            self.ws.boards.on = false;
            return false;
        }
        let lang = self.lang.clone();
        egui::TopBottomPanel::top("ws_joined_switch").frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin::symmetric(16, 6))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let n = scenes.len().to_string();
                let items = [(lang.tr("Campaign"), String::new()), (lang.tr_fmt("Boards ({0})", &[&n]), lang.tr("What the GM shares with the players"))];
                let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                if let Some(k) = widgets::segmented(ui, &refs, usize::from(self.ws.boards.on), 26.0) {
                    self.ws.boards.on = k == 1;
                }
            });
        });
        if !self.ws.boards.on {
            return false;
        }
        // Pictures: fetch the boards', send this player's own.
        let want: Vec<_> = scenes.iter().flat_map(|s| s.blobs().into_iter().map(|b| b.id.clone())).collect();
        self.ws.boards.pictures.tick(ctx, &session, &want, &self.ws.boards.mine);
        let b = &mut self.ws.boards;
        if b.open.is_none_or(|id| !scenes.iter().any(|s| s.id == id)) {
            b.open = scenes.first().map(|s| s.id);
        }
        // The GM pulled everyone's view: that board, there.
        let pull = session.try_replica().and_then(|r| r.pings().iter().rev().find(|(p, t)| p.pull.is_some() && *t > b.pulled).cloned());
        if let Some((p, t)) = pull {
            b.pulled = t;
            if scenes.iter().any(|s| s.id == p.scene) {
                b.open = Some(p.scene);
                b.canvas.show(p.scene, p.at, p.pull.unwrap_or(1.0));
            }
        }
        egui::SidePanel::left("ws_joined_boards_list").exact_width(220.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 8 })).show(ctx, |ui| {
            ui.label(RichText::new(lang.tr("Boards")).font(widgets::bold(15.0)).color(ws.text));
            ui.add_space(8.0);
            for s in &scenes {
                let glyph = if s.players_edit { icons::PENCIL_SIMPLE } else { icons::CHALKBOARD_SIMPLE };
                let tip = lang.tr(if s.players_edit { "You can add to this board" } else { "The GM's board (to read)" });
                if widgets::nav_item(ui, b.open == Some(s.id), glyph, &s.name, None).on_hover_text(tip).clicked() {
                    b.open = Some(s.id);
                }
            }
        });
        let mut status = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            let Some(mut scene) = b.open.and_then(|id| scenes.iter().find(|s| s.id == id)).cloned() else { return };
            let id = scene.id;
            let now = chummer_core::campaign::now_ms();
            b.pings.retain(|(_, t)| now - t < 3000);
            b.canvas.pings = crate::canvas::remote::pings(Some(&session), id, &b.pings, now);
            let out = b.canvas.ui(ui, &mut scene, Author::Player, &lang);
            if let Some(at) = out.ping {
                b.pings.push((at, now));
                session.ping(chummer_sync::scenes::Ping { scene: id, at, pull: None, who: String::new() });
            }
            if !out.applied.is_empty() {
                // Pictures this player brought in are theirs to send.
                for c in &out.applied {
                    if let chummer_core::campaign::scene::SceneCmd::Add { object, .. } = c {
                        b.mine.extend(object.kind.blobs().map(|r| r.id.clone()));
                    }
                }
                session.edit_scenes(|s| s.local(id, out.applied));
            }
            status = out.status;
        });
        if let Some(s) = status {
            self.status = Some(s);
        }
        true
    }
}
