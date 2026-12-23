//! A joined campaign's boards, as a player sees them: the ones the GM
//! shares, without what the GM hides. A board the GM lets players edit
//! takes their text and moves.

use chummer_core::campaign::scene::{Author, Scene};
use chummer_core::campaign::SceneId;
use eframe::egui;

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
    /// Showing the notes vault (over the rest).
    pub(crate) notes_on: bool,
    pub(crate) notes: crate::notes_ui::NotesView,
    open: Option<SceneId>,
    pictures: BlobSync,
    /// Pictures this player added (theirs to upload).
    mine: Vec<chummer_core::blob::BlobId>,
    /// This player's pings: where, when (Unix ms).
    pings: Vec<([f64; 2], i64)>,
    /// The newest GM pull taken (Unix ms).
    pulled: i64,
    /// The list of boards is folded to a strip.
    folded: bool,
    /// Combat on the battle maps.
    combat: crate::combat::CombatUi,
    /// Exchanges this player was told about (waiting for their roll).
    told: std::collections::HashSet<u64>,
    /// This player's characters without a tab, and their sheets.
    closed: Vec<chummer_sync::CharacterId>,
    others: crate::pets::Others,
}

impl App {
    /// The Campaign / Boards switch over a joined campaign's page; draws the
    /// boards and returns true when they are shown.
    pub(super) fn ws_joined_boards_bar(&mut self, ctx: &egui::Context, i: usize) -> bool {
        let ws = theme::current(ctx).ws;
        let session = self.online.joined[i].session.clone();
        let scenes: Vec<Scene> = match session.try_replica() {
            Some(r) => r.scenes().shown().values().filter(|s| s.visibility.shared()).cloned().collect(),
            None => return self.ws.boards.on || self.ws.boards.notes_on,
        };
        if scenes.is_empty() {
            self.ws.boards.on = false;
        }
        let lang = self.lang.clone();
        // Campaign · Boards (when the GM shares some) · Notes.
        egui::TopBottomPanel::top("ws_joined_switch").frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin::symmetric(16, 6))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let n = scenes.len().to_string();
                let mut items = vec![(lang.tr("Campaign"), String::new())];
                if !scenes.is_empty() {
                    items.push((lang.tr_fmt("Boards ({0})", &[&n]), lang.tr("What the GM shares with the players")));
                }
                items.push((lang.tr("Notes"), lang.tr("Your pages, and those shared with you")));
                let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                let notes_at = items.len() - 1;
                let sel = if self.ws.boards.notes_on { notes_at } else { usize::from(self.ws.boards.on) };
                if let Some(k) = widgets::segmented(ui, &refs, sel, 26.0) {
                    if self.ws.boards.notes_on && k != notes_at {
                        self.ws.boards.notes.flush(&session);
                    }
                    self.ws.boards.notes_on = k == notes_at;
                    self.ws.boards.on = k == 1 && !scenes.is_empty();
                }
            });
        });
        // A page asked for (a board sticky's link, Ctrl+K).
        if let Some(target) = crate::notes_ui::take_open(ctx) {
            if self.ws.boards.notes.open_target(&session, &target) {
                self.ws.boards.notes_on = true;
            } else {
                self.status = Some((lang.tr_fmt("No page \"{0}\" yet", &[&target]), true));
            }
        }
        if self.ws.boards.notes_on {
            let s = session.clone();
            let mut act = None;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 16, right: 0, top: 10, bottom: 6 })).show(ctx, |ui| {
                act = self.ws.boards.notes.ui(ui, Some(&s), &lang);
            });
            if let Some(p) = self.ws.boards.notes.take_problem() {
                self.status = Some((p, true));
            }
            // An embed: the knowledge entry, or the shared board.
            if let Some(crate::notes_ui::NotesAction::Embed(kind, name)) = act {
                use chummer_core::campaign::notes::EmbedKind;
                match kind {
                    EmbedKind::Item | EmbedKind::Rule => {
                        crate::knowledge_ui::show_named(ctx, &name, kind == EmbedKind::Rule);
                    }
                    EmbedKind::Board => match scenes.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim())) {
                        Some(s) => {
                            self.ws.boards.notes_on = false;
                            self.ws.boards.on = true;
                            self.ws.boards.open = Some(s.id);
                        }
                        None => self.status = Some((lang.tr_fmt("The GM has not shared \"{0}\"", &[&name]), true)),
                    },
                    EmbedKind::Member => {}
                }
            }
            return true;
        }
        // An attack waiting for this player's roll: say so, once.
        let me = session.try_replica().and_then(|r| r.me()).map_or(chummer_core::campaign::scene::PlayerKey::NONE, |k| chummer_core::campaign::scene::PlayerKey(*k.as_bytes()));
        for s in &scenes {
            for (id, text) in crate::combat::CombatUi::waiting_for(s, Author::Player(me)) {
                if self.ws.boards.told.insert(id) {
                    self.status = Some((text, true));
                    ctx.request_repaint();
                }
            }
        }
        if !self.ws.boards.on {
            return false;
        }
        // Pictures: fetch the boards', send this player's own.
        let want: Vec<_> = scenes.iter().flat_map(|s| s.blobs().into_iter().map(|b| b.id.clone())).collect();
        self.ws.boards.pictures.tick(ctx, &session, &want, &self.ws.boards.mine);
        if let Some(p) = self.ws.boards.pictures.problem() {
            self.status = Some((p, true));
        }
        let b = &mut self.ws.boards;
        // This player's characters without a tab (a pet, say) act on the
        // map too.
        let closed: Vec<chummer_sync::CharacterId> = match session.try_replica() {
            Some(r) => r.characters().filter(|id| id.0 != chummer_sync::msg::STASH && !self.views.iter().any(|v| v.doc().player_key().is_some_and(|(_, c)| c == **id))).cloned().collect(),
            None => b.closed.clone(),
        };
        let others: Vec<(String, crate::pets::Read)> = closed.iter().filter_map(|id| b.others.member(&session, &self.engine, id).map(|r| (id.0.clone(), r))).collect();
        b.closed = closed;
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
        let mut open = !b.folded;
        crate::gm_screen::boards::side_panel(ctx, "joined_boards", &mut open, &lang.tr("Boards"), &lang, |ui| {
            for s in &scenes {
                let glyph = if s.players_edit || s.kind == chummer_core::campaign::scene::SceneKind::Battle { icons::PENCIL_SIMPLE } else { icons::CHALKBOARD_SIMPLE };
                let tip = lang.tr(if s.players_edit { "You can add to this board" } else if s.kind == chummer_core::campaign::scene::SceneKind::Battle { "You can place and move your own tokens" } else { "The GM's board (to read)" });
                if widgets::nav_item(ui, b.open == Some(s.id), glyph, &s.name, None).on_hover_text(tip).clicked() {
                    b.open = Some(s.id);
                }
            }
            // On a battle map: your rigger's drones (the wheel's Rigger
            // console opens this).
            if let Some(scene) = b.open.and_then(|id| scenes.iter().find(|s| s.id == id)).filter(|s| s.kind == chummer_core::campaign::scene::SceneKind::Battle) {
                let me = session.try_replica().and_then(|r| r.me()).map_or(chummer_core::campaign::scene::PlayerKey::NONE, |k| chummer_core::campaign::scene::PlayerKey(*k.as_bytes()));
                let sheets = PlayerSheets::new(&self.views, &others);
                let (sel, cam, view, picking) = (b.canvas.selection.clone(), b.canvas.cam, b.canvas.view, b.canvas.picking());
                let cx = crate::combat::Ctx { scene, who: Author::Player(me), sheets: &sheets, cam, view, selection: &sel, lang: &lang, picking };
                ui.add_space(10.0);
                b.combat.rigger_section(ui, &cx);
            }
        });
        b.folded = !open;
        let mut status = None;
        let mut effects: Vec<crate::combat::Effect> = Vec::new();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            let Some(mut scene) = b.open.and_then(|id| scenes.iter().find(|s| s.id == id)).cloned() else { return };
            let id = scene.id;
            let now = chummer_core::campaign::now_ms();
            b.pings.retain(|(_, t)| now - t < 3000);
            b.canvas.pings = crate::canvas::remote::pings(Some(&session), id, &b.pings, now);
            let me = session.try_replica().and_then(|r| r.me()).map_or(chummer_core::campaign::scene::PlayerKey::NONE, |k| chummer_core::campaign::scene::PlayerKey(*k.as_bytes()));
            // Their own characters, for the place menu.
            b.canvas.members = session.try_replica().map(|r| r.characters().map(|c| crate::canvas::place::Member { id: c.0.clone(), name: r.name(c).unwrap_or_default().to_owned(), side: chummer_core::campaign::scene::Side::Friend, domain: Default::default(), icon: Default::default() }).collect()).unwrap_or_default();
            b.canvas.read_only = b.combat.aiming();
            let mut out = b.canvas.ui(ui, &mut scene, Author::Player(me), &lang);
            b.canvas.read_only = false;
            // Combat: this player's characters and drones, with their sheets.
            if scene.kind == chummer_core::campaign::scene::SceneKind::Battle {
                let sheets = PlayerSheets::new(&self.views, &others);
                let (sel, cam, view) = (b.canvas.selection.clone(), b.canvas.cam, b.canvas.view);
                let cx = crate::combat::Ctx { scene: &scene, who: Author::Player(me), sheets: &sheets, cam, view, selection: &sel, lang: &lang, picking: b.canvas.picking() };
                let mut co = b.combat.overlay(ui, &cx);
                let tray = b.combat.tray(ui, &cx);
                co.cmds.extend(tray.cmds);
                co.effects.extend(tray.effects);
                if let Some(id) = co.focus.take() {
                    b.canvas.selection = vec![id];
                }
                if co.status.is_some() {
                    status = co.status.clone();
                }
                for c in co.cmds {
                    if scene.apply(&c, Author::Player(me)).is_ok() {
                        out.applied.push(c);
                    }
                }
                effects = co.effects;
            }
            if let Some(at) = out.ping {
                b.pings.push((at, now));
                session.ping(chummer_sync::scenes::Ping { scene: id, at, pull: None, who: String::new() });
            }
            if !out.applied.is_empty() {
                // Pictures this player brought in are theirs to send.
                for c in &out.applied {
                    if let chummer_core::campaign::scene::SceneCmd::Add { object, .. } | chummer_core::campaign::scene::SceneCmd::Replace { object } = c {
                        for r in object.kind.blobs() {
                            if !b.mine.contains(&r.id) {
                                b.mine.push(r.id.clone());
                            }
                        }
                    }
                }
                session.edit_scenes(|s| s.local(id, out.applied));
            }
            if out.status.is_some() {
                status = out.status;
            }
        });
        // Effects on this player's own characters.
        for e in effects {
            let Some(member) = e.member().map(str::to_owned) else { continue };
            if let Some(v) = self.views.iter_mut().find(|v| v.doc().player_key().is_some_and(|(_, c)| c.0 == member)) {
                let sheet = v.sheet.clone();
                crate::combat::apply_to(v.doc_mut(), &sheet, &e, &mut self.status);
            } else if let Some((id, r)) = others.iter().find(|(id, _)| *id == member) {
                let backend = crate::doc::Backend::Player { session: session.clone(), id: chummer_sync::CharacterId::new(id.as_str()) };
                if let Some(mut d) = crate::doc::Doc::online(backend, self.engine.clone()) {
                    crate::combat::apply_to(&mut d, &r.1, &e, &mut self.status);
                }
            }
        }
        if let Some(s) = status {
            self.status = Some(s);
        }
        true
    }
}


/// This player's characters' sheets: their open documents, and the
/// characters without a tab as the app last had them.
struct PlayerSheets<'a> {
    all: Vec<(String, &'a chummer_core::character::Character, &'a chummer_core::calc::Sheet)>,
    rides: std::collections::BTreeMap<String, crate::combat::Ride>,
}

impl<'a> PlayerSheets<'a> {
    fn new(views: &'a [crate::view::CharacterView], others: &'a [(String, crate::pets::Read)]) -> PlayerSheets<'a> {
        let mut all: Vec<_> = views.iter().filter_map(|v| v.doc().player_key().map(|(_, c)| (c.0, v.doc().ch(), &v.sheet))).collect();
        all.extend(others.iter().map(|(id, r)| (id.clone(), &r.0, &r.1)));
        let rides = crate::combat::rides(&all);
        PlayerSheets { all, rides }
    }
}

impl crate::combat::Sheets for PlayerSheets<'_> {
    fn sheet(&self, member: &str) -> Option<(&chummer_core::character::Character, &chummer_core::calc::Sheet)> {
        let (ch, own) = self.own(member)?;
        Some((ch, self.ride(member).map_or(own, |r| &r.sheet)))
    }

    fn own(&self, member: &str) -> Option<(&chummer_core::character::Character, &chummer_core::calc::Sheet)> {
        self.all.iter().find(|(id, _, _)| id == member).map(|(_, ch, s)| (*ch, *s))
    }

    fn ride(&self, member: &str) -> Option<&crate::combat::Ride> {
        self.rides.get(member)
    }
}
