//! The GM's Boards tab: the campaign's boards in a list, the open one on
//! the canvas. A board is the GM's alone until shared with the players.
//!
//! Offline the boards are the campaign file's. Online the server holds
//! them: changes go to it through the session (shown at once), and the
//! campaign file keeps a copy, so the boards are there offline too.

use chummer_core::campaign::scene::{Author, Kind, Meta, Scene, SceneCmd, SceneKind, Visibility};
use chummer_core::campaign::SceneId;
use eframe::egui::{self, RichText};

use super::workspace::Env;

/// Something to pin to a board ("Pin to board…"): an item's or a
/// knowledge base entry's title, key facts, text and where it came from.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PinCard {
    pub title: String,
    pub stats: Vec<String>,
    pub text: String,
    /// Where it came from: `kb:<key>`, `item:<guid>`.
    pub link: String,
}

fn pin_id() -> egui::Id {
    egui::Id::new("pin to board")
}

/// Ask to pin `card` to a board (the app asks which board).
pub(crate) fn request_pin(ctx: &egui::Context, card: PinCard) {
    ctx.data_mut(|d| d.insert_temp(pin_id(), Some(card)));
}

/// The card waiting for its board, if any (it stays until taken or
/// dropped).
pub(crate) fn pending_pin(ctx: &egui::Context) -> Option<PinCard> {
    ctx.data(|d| d.get_temp::<Option<PinCard>>(pin_id())).flatten()
}

/// Ask to show the item `guid` a card came from (its character's tab,
/// the item selected).
pub(crate) fn request_open_item(ctx: &egui::Context, guid: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("open pinned item"), Some(guid.to_owned())));
}

/// The item a card asked to show, taken.
pub(crate) fn take_open_item(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<Option<String>>(egui::Id::new("open pinned item"))).flatten()
}

/// Drop the card waiting for its board.
pub(crate) fn clear_pin(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Option<PinCard>>(pin_id()));
}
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
    /// The board shown (its canvas is `canvas`).
    pub open: Option<SceneId>,
    /// The other boards' canvases: their view and undo, kept.
    stash: std::collections::HashMap<SceneId, Canvas>,
    /// The name field: the board, the text typed.
    name_edit: Option<(SceneId, String)>,
    /// A board just made: its name field takes the keyboard.
    focus_name: Option<SceneId>,
    /// Online: the file's boards the server lacked were sent (once a run).
    pub(super) uploaded: bool,
    /// Online: the session's board revision last copied into the file.
    mirrored: u64,
    /// This GM's own pings: where, when (Unix ms).
    pings: Vec<([f64; 2], i64)>,
    /// The characters' weapons, by member, with the revision they are from.
    weapons: std::collections::HashMap<chummer_core::campaign::MemberId, (u64, Vec<crate::canvas::WeaponInfo>)>,
    pictures: BlobSync,
    /// A picture transfer that failed, for the status line.
    problem: Option<String>,
}

/// A member's usual symbol: side by colour, domain by frame, what it is.
fn member_symbol(m: &chummer_core::campaign::Member) -> (chummer_core::campaign::scene::Side, chummer_core::campaign::scene::Domain, chummer_core::campaign::scene::Icon) {
    use chummer_core::campaign::scene::{Domain, Icon, Side};
    use chummer_core::campaign::MemberKind;
    let (side, domain, icon) = match m.kind {
        MemberKind::Character | MemberKind::Npc => (Side::Neutral, Domain::Ground, Icon::Contact),
        MemberKind::Enemy => (Side::Hostile, Domain::Ground, Icon::Armed),
        MemberKind::Critter => (Side::Hostile, Domain::Ground, Icon::Critter),
        MemberKind::Spirit => (Side::Friend, Domain::Astral, Icon::Spirit),
        MemberKind::Drone => (Side::Friend, Domain::Ground, Icon::Drone),
        MemberKind::Other(_) => (Side::Unknown, Domain::Ground, Icon::Contact),
    };
    (if m.is_player() { Side::Friend } else { side }, domain, icon)
}

/// A new board's or battle map's name ("{0}": its number).
fn new_name(kind: SceneKind) -> &'static str {
    match kind {
        SceneKind::Board => "Board {0}",
        SceneKind::Battle => "Battle map {0}",
    }
}

/// A side panel on the right, folded to a strip when `open` is off.
pub(crate) fn side_panel(ctx: &egui::Context, id: impl std::hash::Hash, open: &mut bool, title: &str, lang: &chummer_core::lang::Language, body: impl FnOnce(&mut egui::Ui)) {
    let ws = theme::current(ctx).ws;
    let id = egui::Id::new(("gm_side", id));
    // Narrow (the Book pane open): folded until asked for, so the map
    // keeps its room.
    let narrow = ctx.available_rect().width() < 270.0 + 520.0;
    let asked = ctx.data(|d| d.get_temp::<bool>(id.with("asked"))).unwrap_or(false);
    if !narrow && asked {
        ctx.data_mut(|d| d.remove::<bool>(id.with("asked")));
    }
    if !*open || (narrow && !asked) {
        egui::SidePanel::right(id.with("folded")).exact_width(36.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 4, right: 4, top: 10, bottom: 8 })).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                if widgets::icon_button(ui, icons::SIDEBAR_SIMPLE, 26.0).on_hover_text(lang.tr_fmt("Show the {0} panel", &[&title.to_lowercase()])).clicked() {
                    *open = true;
                    if narrow {
                        ui.ctx().data_mut(|d| d.insert_temp(id.with("asked"), true));
                    }
                }
            });
        });
        return;
    }
    egui::SidePanel::right(id).exact_width(270.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 8 })).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(widgets::bold(15.0)).color(ws.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, icons::CARET_DOUBLE_RIGHT, 24.0).on_hover_text(lang.tr("Hide the panel")).clicked() {
                    *open = false;
                }
            });
        });
        ui.add_space(8.0);
        crate::workspace::page_scroll(ui, id.with("scroll"), body);
    });
}

impl GmScreen {
    fn state(&mut self, kind: SceneKind) -> &mut BoardsState {
        match kind {
            SceneKind::Board => &mut self.boards,
            SceneKind::Battle => &mut self.battle,
        }
    }

    /// The boards as shown: the server's (online) or the file's.
    pub(super) fn board_scenes(&self) -> Vec<Scene> {
        match &self.online {
            Some(o) => match o.session.try_replica() {
                Some(r) => r.scenes().shown().values().cloned().collect(),
                None => self.campaign.scenes.clone(),
            },
            None => self.campaign.scenes.clone(),
        }
    }

    /// Pin `card` to board `id`: a card object near the board's middle
    /// (beside earlier pins), as the board is seen (by who sees it).
    pub(crate) fn board_pin(&mut self, id: SceneId, card: PinCard) {
        use chummer_core::campaign::scene::{Layer, Object};
        let Some(scene) = self.board_scenes().into_iter().find(|s| s.id == id) else { return };
        let u = crate::canvas::unit(&scene);
        let n = scene.objects.iter().filter(|o| matches!(o.kind, Kind::Card { .. })).count() as f64;
        let lines = card.text.lines().count().max(1) as f64 + (card.text.len() as f64 / 48.0);
        let (w, h) = (360.0 * u, ((120.0 + lines.min(20.0) * 24.0) * u).min(720.0 * u));
        let at = [n * 40.0 * u, n * 40.0 * u];
        let obj = Object::new(Layer::Objects, at[0], at[1], w, h, Kind::Card { title: card.title, stats: card.stats, text: card.text, link: card.link });
        let mut shown = scene.clone();
        let cmd = SceneCmd::Add { object: obj, index: None };
        let _ = shown.apply(&cmd, Author::Gm);
        self.board_cmds(id, vec![cmd], Some(&shown));
    }

    /// The boards and maps players see (for their tabs).
    pub(crate) fn shared_scenes(&self) -> Vec<SceneId> {
        match self.online.as_ref().and_then(|o| o.session.try_replica()) {
            Some(r) => r.scenes().shown().values().filter(|s| s.visibility.shared()).map(|s| s.id).collect(),
            None => self.campaign.scenes.iter().filter(|s| s.visibility.shared()).map(|s| s.id).collect(),
        }
    }

    /// The boards' and maps' kinds, ids and names (cheap: for the tabs).
    pub(crate) fn scene_names(&self) -> Vec<(SceneKind, SceneId, String)> {
        let list = |v: &mut dyn Iterator<Item = &Scene>| v.map(|s| (s.kind, s.id, s.name.clone())).collect();
        match self.online.as_ref().and_then(|o| o.session.try_replica()) {
            Some(r) => list(&mut r.scenes().shown().values()),
            None => list(&mut self.campaign.scenes.iter()),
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
        self.changed = true;
    }

    /// Scene `old` becomes `new` (tests: an edit made directly).
    #[cfg(test)]
    pub(crate) fn scene_replace(&mut self, old: &Scene, new: Scene) {
        if let Some(o) = &self.online {
            match chummer_sync::scenes::diff(old, &new) {
                Some(cmds) => o.session.edit_scenes(|c| c.local(new.id, cmds)),
                None => o.session.edit_scenes(|c| c.put(new.clone())),
            }
        }
        self.mirror_one(new);
        self.changed = true;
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
        self.changed = true;
    }

    /// A copy of board `id`, the GM's until shared; its id.
    pub(crate) fn board_duplicate(&mut self, id: SceneId, lang: &chummer_core::lang::Language) -> Option<SceneId> {
        let mut copy = self.board_scenes().into_iter().find(|s| s.id == id)?;
        copy.id = SceneId::random();
        copy.name = lang.tr_fmt("{0} (copy)", &[&copy.name]);
        copy.visibility = Visibility::Gm;
        let new = copy.id;
        self.board_new(copy);
        Some(new)
    }

    /// Start renaming board `id` in its header.
    pub(crate) fn board_rename_start(&mut self, kind: SceneKind, id: SceneId) {
        let st = self.state(kind);
        st.name_edit = None;
        st.focus_name = Some(id);
    }

    pub(crate) fn board_delete(&mut self, id: SceneId) {
        if let Some(o) = &self.online {
            o.session.edit_scenes(|c| c.delete(id));
        }
        self.campaign.scenes.retain(|s| s.id != id);
        self.changed = true;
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
                self.changed = true;
            }
        }
        let want: Vec<_> = shown.iter().flat_map(|s| s.blobs().into_iter().map(|b| b.id.clone())).collect();
        // The GM's app has every picture of the GM's boards to give.
        self.boards.pictures.tick(ctx, &session, &want, &want);
        if let Some(p) = self.boards.pictures.problem() {
            self.boards.problem = Some(p);
        }
    }

    /// A new board or battle map (the GM's until shared); its id.
    pub(crate) fn board_create(&mut self, kind: SceneKind, lang: &chummer_core::lang::Language) -> SceneId {
        let n = self.board_scenes().iter().filter(|s| s.kind == kind).count() + 1;
        let s = Scene::new(lang.tr_fmt(new_name(kind), &[&n]), kind);
        let id = s.id;
        self.board_new(s);
        self.state(kind).focus_name = Some(id);
        id
    }

    /// A battle map from a square of the city: the ground's picture under
    /// everything (locked), the grid on its squares, and what stands on it
    /// as shapes (trees, walls, fences, hedges, buildings with their
    /// floors; trees and buildings locked) to move, change or delete. The map data's credit is drawn in
    /// every view of it. Its id.
    pub(crate) fn battle_from_city(&mut self, m: crate::citymap::MadeBattle, lang: &chummer_core::lang::Language) -> SceneId {
        use chummer_core::campaign::scene::{BarrierKind, GridKind, Kind, Layer, Object};
        use chummer_map::battle::MapShape;
        let name = if m.name.is_empty() { lang.tr("City battle map") } else { lang.tr_fmt("Battle map: {0}", &[&m.name]) };
        let mut s = Scene::new(name, SceneKind::Battle);
        s.grid.kind = GridKind::Square;
        s.grid.size = chummer_map::battle::CELL;
        s.grid.origin = [0.0, 0.0];
        s.credit = chummer_map::style::CREDIT.to_owned();
        let [w, h] = m.size;
        let mut ground = Object::new(Layer::Map, w / 2.0, h / 2.0, w, h, Kind::Image { image: m.image });
        ground.locked = true;
        s.objects.push(ground);
        // Points about their centre, as the drawing tools keep them.
        let shaped = |pts: &[[f64; 2]], kind: &dyn Fn(Vec<[f64; 2]>) -> Kind| {
            let b = pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            Object::new(Layer::Objects, c[0], c[1], (b[2] - b[0]).max(0.1), (b[3] - b[1]).max(0.1), kind(pts.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect()))
        };
        // Trees under walls, walls under buildings.
        for sh in &m.shapes {
            if let MapShape::Tree { at, r, bush } = sh {
                // Locked: they do not get in the way (Ctrl+click or a
                // double-click selects one).
                let mut o = Object::new(Layer::Objects, at[0], at[1], 2.0 * r, 2.0 * r, Kind::Tree { bush: *bush });
                o.locked = true;
                s.objects.push(o);
            }
        }
        for sh in &m.shapes {
            if let MapShape::Barrier { points, kind } = sh {
                let (kind, thick) = match *kind {
                    "fence" => (BarrierKind::Fence, 0.1),
                    "hedge" => (BarrierKind::Hedge, 1.2),
                    _ => (BarrierKind::Wall, 0.4),
                };
                s.objects.push(shaped(points, &|p| Kind::Barrier { points: p, kind, thick, material: None }));
            }
        }
        for sh in &m.shapes {
            if let MapShape::Building { outline, floors } = sh {
                let floors = *floors;
                let mut o = shaped(outline, &|p| Kind::Building { points: p, floors });
                o.locked = true;
                s.objects.push(o);
            }
        }
        let id = s.id;
        self.board_new(s);
        id
    }

    /// A board's or battle map's tab: the canvas, and the side panel with
    /// its settings on the right.
    pub(crate) fn ws_boards(&mut self, ctx: &egui::Context, env: &mut Env, kind: SceneKind, open: SceneId) {
        let ws = theme::current(ctx).ws;
        let lang = env.lang;
        self.sync_boards(ctx);
        if let Some(p) = self.boards.problem.take() {
            *env.status = Some((p, true));
        }
        let scenes = self.board_scenes();
        let Some(mut scene) = scenes.iter().find(|s| s.id == open).cloned() else {
            // Deleted (here or by the server): back to the Table.
            self.go_page = Some(super::drawer::GmPage::Table);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |_| {});
            return;
        };
        // A battle map fights its own encounter: shown when it opens.
        if kind == SceneKind::Battle && !self.campaign.encounters.is_empty() {
            match self.campaign.battle_encounters.get(&open).and_then(|eid| self.campaign.encounters.iter().position(|e| e.id == *eid)) {
                Some(i) if self.battle.open != Some(open) => self.encounter = i,
                Some(_) => {}
                None => {
                    let eid = self.campaign.encounters[self.encounter.min(self.campaign.encounters.len() - 1)].id;
                    self.campaign.battle_encounters.insert(open, eid);
                    self.changed = true;
                }
            }
        }
        // Each board keeps its own view and undo while another is shown.
        let st = self.state(kind);
        if st.open != Some(open) {
            let fresh = st.stash.remove(&open).unwrap_or_default();
            let old = std::mem::replace(&mut st.canvas, fresh);
            if let Some(prev) = st.open {
                st.stash.insert(prev, old);
            }
            st.open = Some(open);
        }
        // A battle map's controls on the right (a board needs none: its
        // name is edited in place, Duplicate and Delete are on its tab).
        if kind == SceneKind::Battle {
            let mut side_open = self.side_open;
            side_panel(ctx, "ws_gm_battle_side", &mut side_open, &lang.tr("Battle map"), lang, |ui| self.battle_side(ui, &scene, env));
            self.side_open = side_open;
            if let Some(e) = self.campaign.encounters.get(self.encounter) {
                if self.campaign.battle_encounters.get(&open) != Some(&e.id) {
                    self.campaign.battle_encounters.insert(open, e.id);
                    self.changed = true;
                }
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            self.board_header(ui, &scene, env);
            if kind == SceneKind::Battle {
                self.battle.canvas.token_info = self.token_infos(env);
                self.battle.canvas.token_weapons = self.token_weapons(env);
                self.battle.canvas.library = self.campaign.library.clone();
                self.battle.canvas.members = self.campaign.members.iter().map(|m| {
                    let (side, domain, icon) = member_symbol(m);
                    crate::canvas::place::Member { id: m.id.to_string(), name: m.name.clone(), side, domain, icon }
                }).collect();
            }
            // Kept in step with the campaign: characters' tokens are their
            // players' (online) and walk their Agility × 2; the map's
            // combat turn and initiative order are its encounter's.
            if kind == SceneKind::Battle && !self.view_players {
                let fixes = self.battle_sync(&scene);
                if !fixes.is_empty() {
                    for c in &fixes {
                        let _ = scene.apply(c, Author::Gm);
                    }
                    self.board_cmds(open, fixes, Some(&scene));
                }
            }
            let now = chummer_core::campaign::now_ms();
            let session = self.online.as_ref().map(|o| o.session.clone());
            let view_players = self.view_players;
            let aiming = self.combat.aiming();
            let before = self.state(kind).canvas.selection.clone();
            let st = self.state(kind);
            st.pings.retain(|(_, t)| now - t < 3000);
            st.canvas.pings = crate::canvas::remote::pings(session.as_ref(), open, &st.pings, now);
            if view_players {
                // As the players get it: what is hidden left out, the fog
                // dark; only to look at.
                let mut seen = scene.player_view();
                st.canvas.read_only = true;
                st.canvas.selection.retain(|id| seen.get(*id).is_some());
                let out = st.canvas.ui(ui, &mut seen, Author::Player(chummer_core::campaign::scene::PlayerKey::NONE), lang);
                st.canvas.read_only = false;
                if let Some(s) = out.status {
                    *env.status = Some(s);
                }
                return;
            }
            // While a weapon is aimed, a click picks the target: nothing moves.
            st.canvas.read_only = aiming;
            let out = st.canvas.ui(ui, &mut scene, Author::Gm, lang);
            st.canvas.read_only = false;
            let wanted = std::mem::take(&mut st.canvas.portrait_wanted);
            let joining = std::mem::take(&mut st.canvas.join_wanted);
            // A character's token picked: the selected character (what the
            // chat's /r rolls for).
            let picked = match st.canvas.selection.as_slice() {
                [id] if st.canvas.selection != before => scene.get(*id).and_then(chummer_core::campaign::scene::token_identity).and_then(|(m, _)| m.parse::<chummer_core::campaign::MemberId>().ok()),
                _ => None,
            };
            if let Some(at) = out.ping {
                st.pings.push((at, now));
                if let Some(s) = &session {
                    s.ping(chummer_sync::scenes::Ping { scene: open, at, pull: None, who: String::new() });
                }
            }
            let mut out = out;
            if let Some(m) = picked.filter(|m| self.live.contains_key(m)) {
                self.selected = Some(m);
            }
            // The library: what the map kept in it, or took out.
            if !out.library_put.is_empty() || !out.library_drop.is_empty() {
                for a in std::mem::take(&mut out.library_put) {
                    self.campaign.library.retain(|x| x.id != a.id && (a.member.is_none() || x.member != a.member));
                    self.campaign.library.push(a);
                }
                for id in std::mem::take(&mut out.library_drop) {
                    self.campaign.library.retain(|x| x.id != id);
                }
                self.changed = true;
            }
            // Combat: the wheel, targeting and the tray, over the map.
            if kind == SceneKind::Battle {
                let st = &self.battle;
                let (sel, cam, view) = (st.canvas.selection.clone(), st.canvas.cam, st.canvas.view);
                let sheets = GmSheets::new(&self.live, env.views);
                let cx = crate::combat::Ctx { scene: &scene, who: Author::Gm, sheets: &sheets, cam, view, selection: &sel, lang, picking: st.canvas.picking() };
                let mut co = self.combat.overlay(ui, &cx);
                let tray = self.combat.tray(ui, &cx);
                co.cmds.extend(tray.cmds);
                co.effects.extend(tray.effects);
                co.status = co.status.or(tray.status);
                if let Some(id) = co.focus.take() {
                    self.battle.canvas.selection = vec![id];
                }
                // Defense choices that cost initiative: taken off the encounter.
                co.cmds.extend(self.combat_initiative(&scene));
                for c in co.cmds {
                    if scene.apply(&c, Author::Gm).is_ok() {
                        out.applied.push(c);
                    }
                }
                self.combat_effects(co.effects, env);
                if let Some(s) = co.status {
                    *env.status = Some(s);
                }
            }
            for tid in joining {
                self.join_token(&scene, tid, env);
            }
            // Tokens given their character's portrait.
            for (tid, m) in wanted {
                let shot = self.campaign.members.iter().find(|x| x.id.to_string() == m).and_then(|x| super::doc_ref(&self.live, env.views, x.id)).and_then(|d| chummer_core::pictures::portrait(&d.doc));
                let img = shot.ok_or_else(|| lang.tr("The character has no portrait")).and_then(|bytes| crate::canvas::images::import_file(&bytes));
                match img {
                    Ok(img) => {
                        if let Some(mut o) = scene.get(tid).cloned() {
                            if let Kind::Token { image, look, .. } = &mut o.kind {
                                *image = Some(img);
                                if *look == chummer_core::campaign::scene::TokenLook::Symbol {
                                    *look = chummer_core::campaign::scene::TokenLook::Round;
                                }
                            }
                            let cmd = SceneCmd::Replace { object: o };
                            if scene.apply(&cmd, Author::Gm).is_ok() {
                                out.applied.push(cmd);
                            }
                        }
                    }
                    Err(e) => *env.status = Some((e, true)),
                }
            }
            // Characters' tokens (and their drones' and vehicles') look as
            // their prototypes have them, on every map.
            if kind == SceneKind::Battle {
                for cmd in self.prototypes(&scene, &out.applied) {
                    if scene.apply(&cmd, Author::Gm).is_ok() {
                        out.applied.push(cmd);
                    }
                }
            }
            if !out.applied.is_empty() {
                self.board_cmds(open, out.applied, Some(&scene));
            }
            if let Some(s) = out.status {
                *env.status = Some(s);
            }
        });
    }

    /// Prototype tokens (as Foundry's prototype token, Roll20's default
    /// token): each character, and each of their drones and vehicles, has
    /// one look in the campaign's library (picture, look, colour, size in
    /// squares). A token of it changed here (`applied` replaced it: a
    /// picture, a size) changes its prototype; any other token of it, new
    /// or on another map, is made to look as the prototype has it,
    /// whichever way it came (the add menu, the roster, a deployed drone).
    /// Returns the commands that bring this map's tokens in line.
    fn prototypes(&mut self, s: &Scene, applied: &[SceneCmd]) -> Vec<SceneCmd> {
        use chummer_core::campaign::scene::{token_identity, Asset};
        let edited: std::collections::HashSet<chummer_core::campaign::scene::ObjectId> = applied.iter().filter_map(|c| match c {
            SceneCmd::Replace { object } => Some(object.id),
            _ => None,
        }).collect();
        let mut fix = Vec::new();
        for o in &s.objects {
            let Some(who) = token_identity(o) else { continue };
            let at = self.campaign.library.iter().position(|a| a.identity().as_ref() == Some(&who));
            let id = at.map_or_else(|| chummer_core::campaign::now_ms() as u64 ^ o.id.0, |i| self.campaign.library[i].id);
            let Some(mut now) = Asset::of(o, s.grid.size, id) else { continue };
            match at {
                // The first of it: it is the prototype.
                None => {
                    self.campaign.library.push(now);
                    self.changed = true;
                }
                Some(i) if self.campaign.library[i].same_as(&now) => {}
                // Changed here: the prototype follows.
                Some(i) if edited.contains(&o.id) => {
                    now.name = self.campaign.library[i].name.clone();
                    self.campaign.library[i] = now;
                    self.changed = true;
                }
                // Anywhere else: it follows the prototype.
                Some(i) => {
                    let mut n = o.clone();
                    self.campaign.library[i].apply_to(&mut n, s.grid.size);
                    if n != *o {
                        fix.push(SceneCmd::Replace { object: n });
                    }
                }
            }
        }
        fix
    }

    /// What keeps battle map `s` in step with the campaign: tokens' owners
    /// and walks, the combat turn and the initiative order.
    fn battle_sync(&self, s: &Scene) -> Vec<SceneCmd> {
        let mut out = Vec::new();
        for o in &s.objects {
            let Kind::Token { member: Some(mid), walk, .. } = &o.kind else { continue };
            let Some(m) = self.campaign.members.iter().find(|m| m.id.to_string() == *mid) else { continue };
            let mut n = o.clone();
            // Only a player's: what a player placed stays theirs.
            if m.owner.is_some() && m.owner != o.owner {
                n.owner = m.owner.clone();
            }
            let agi = self.battle.canvas.token_info.get(mid).and_then(|i| i.agility);
            if let (Some(a), Kind::Token { walk: w, .. }) = (agi, &mut n.kind) {
                if (*walk - a as f32 * 2.0).abs() > 0.01 {
                    *w = a as f32 * 2.0;
                }
            }
            if n != *o {
                out.push(SceneCmd::Replace { object: n });
            }
        }
        let (turn, tracker) = match self.campaign.encounters.get(self.encounter) {
            Some(e) => {
                let current = e.current();
                let rows = e.order().into_iter().map(|i| {
                    let c = &e.combatants[i];
                    let token = match c.member {
                        Some(m) => s.objects.iter().find(|o| matches!(&o.kind, Kind::Token { member: Some(x), .. } if *x == m.to_string())).map(|o| o.id),
                        None => c.token.map(chummer_core::campaign::scene::ObjectId).filter(|id| s.get(*id).is_some()),
                    };
                    chummer_core::campaign::scene::TrackRow { name: c.name.clone(), score: c.score, token, acting: current == Some(i), acted: c.acted }
                }).collect();
                (e.round, chummer_core::campaign::scene::Tracker { round: e.round, pass: e.pass, rows })
            }
            None => (0, Default::default()),
        };
        if turn != s.turn || tracker != s.tracker {
            out.push(SceneCmd::SetMeta(Meta { turn: (turn != s.turn).then_some(turn), tracker: (tracker != s.tracker).then_some(tracker), ..Default::default() }));
        }
        out
    }

    /// Put token `tid` of battle map `s` in the encounter: its character,
    /// or a combatant of its own (initiative 8 + 1D6 to start with).
    fn join_token(&mut self, s: &Scene, tid: chummer_core::campaign::scene::ObjectId, env: &mut Env) {
        let Some(o) = s.get(tid) else { return };
        let Kind::Token { member, label, icon, .. } = &o.kind else { return };
        if let Some(m) = member.as_ref().and_then(|m| m.parse::<chummer_core::campaign::MemberId>().ok()) {
            if self.can_join(m) {
                self.add_to_encounter(m, env.views, false);
            }
            return;
        }
        let Some(e) = self.campaign.encounters.get_mut(self.encounter) else { return };
        if e.combatants.iter().any(|c| c.token == Some(tid.0)) {
            return;
        }
        let name = if label.trim().is_empty() { env.lang.tr(icon.noun()) } else { label.clone() };
        let mut c = chummer_core::campaign::Combatant::ad_hoc(name, 8, 1, 10, 10);
        c.token = Some(tid.0);
        e.combatants.push(c);
        if e.round > 0 {
            let i = e.combatants.len() - 1;
            e.reroll(i, &mut self.rng, None);
        }
        self.changed = true;
    }

    /// A battle map's side panel: the map's controls and how the tools
    /// work.
    fn battle_side(&mut self, ui: &mut egui::Ui, s: &Scene, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        // The fight on this map: its encounter, the same as on the
        // Encounter tab.
        ui.horizontal(|ui| {
            ui.label(widgets::overline(&lang.tr("Encounter"), &ws));
            let round = self.campaign.encounters.get(self.encounter).map_or(0, |e| e.round);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr(if round > 0 { "Next turn" } else { "Roll initiative" }), Look::Secondary, 22.0).on_hover_text(lang.tr("Start the next combat round: everyone rolls, and moves count from zero")).clicked() {
                    self.roll_initiative(env.views);
                }
            });
        });
        self.ws_encounter_select(ui, lang);
        self.ws_encounter(ui, env);
        ui.add_space(12.0);
        ui.label(widgets::overline(&lang.tr("Map"), &ws));
        self.battle_controls(ui, s, env);
        ui.add_space(12.0);
        ui.label(widgets::overline(&lang.tr("Combat"), &ws));
        self.battle_combat(ui, s, lang);
        ui.add_space(12.0);
        // A rigger's drones and vehicles (the wheel's Rigger console opens
        // this section).
        {
            let st = &self.battle;
            let (sel, cam, view, picking) = (st.canvas.selection.clone(), st.canvas.cam, st.canvas.view, st.canvas.picking());
            let sheets = GmSheets::new(&self.live, env.views);
            let cx = crate::combat::Ctx { scene: s, who: Author::Gm, sheets: &sheets, cam, view, selection: &sel, lang, picking };
            self.combat.rigger_section(ui, &cx);
        }
        ui.add_space(12.0);
        ui.label(widgets::overline(&lang.tr("Chase"), &ws));
        self.battle_chase(ui, s, lang);
        ui.add_space(12.0);
        // How the tools work: folded (it is long; a click shows it).
        if widgets::fold_line(ui, egui::Id::new("battle_tools_help"), &lang.tr("How the tools work")) {
            ui.label(widgets::text(lang.tr("Drag a token to move it (Space drops a corner); its rings show how far it may still walk and run this combat turn. Ctrl+K (or +) places anything: type \u{201c}token hostile drone\u{201d}, \u{201c}tree\u{201d}, \u{201c}building\u{201d}, \u{201c}blast\u{201d}… Measure (M): drag for a quick look, or click, then click again to leave it on the map. Line of sight (K): drag; buildings, walls and hedges block it. Reveal (F) and darken (D) the fog. Ctrl+H hides the selection from the players. Points snap to half a square (Ctrl: free); Shift keeps a tool after placing."), widgets::Role::Caption, ws.muted));
        }
    }

    /// The board's name in its header: click it to rename it there
    /// (Enter keeps the new name, Esc the old).
    fn board_name(&mut self, ui: &mut egui::Ui, s: &Scene, lang: &chummer_core::lang::Language) {
        let ws = theme::ws(ui);
        let (id, kind) = (s.id, s.kind);
        let st = self.state(kind);
        let start = st.focus_name.take_if(|f| *f == id).is_some();
        if start {
            st.name_edit = Some((id, s.name.clone()));
        }
        let mut done: Option<String> = None;
        match st.name_edit.as_mut().filter(|(e, _)| *e == id) {
            Some((_, text)) => {
                let r = ui.add(egui::TextEdit::singleline(text).font(widgets::bold(14.0)).desired_width(280.0).margin(egui::Margin::symmetric(4, 1)));
                if start {
                    r.request_focus();
                    // All of it selected: typing replaces it.
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                        let n = text.chars().count();
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                        state.store(ui.ctx(), r.id);
                    }
                }
                if r.lost_focus() {
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    done = Some(if esc { String::new() } else { text.trim().to_owned() });
                }
            }
            None => {
                let r = ui.add(egui::Label::new(RichText::new(&s.name).font(widgets::bold(14.0)).color(ws.text)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::Text).on_hover_text(lang.tr("Click to rename"));
                if r.clicked() {
                    st.focus_name = Some(id);
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some(new) = done {
            self.state(kind).name_edit = None;
            if !new.is_empty() && new != s.name {
                self.board_meta(id, Meta { name: Some(new), ..Default::default() });
            }
        }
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
        let (id, vis, edit) = (s.id, s.visibility.clone(), s.players_edit);
        egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                self.board_name(ui, s, lang);
                if self.online.is_some() {
                    ui.label(RichText::new(lang.tr("on the campaign's server")).size(11.5).color(ws.muted));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Who sees the board: the one chip (R45).
                    let players = widgets::share::players_of(self.online.as_ref().map(|o| &o.session));
                    let now = widgets::Share::from(&vis);
                    let tips = [lang.tr("Only you see this board"), lang.tr("Every player sees it. Hidden objects stay yours."), lang.tr("The players you tick see it. Hidden objects stay yours.")];
                    if let Some(new) = widgets::visibility_chip(ui, ("board_share", id), &now, widgets::Words::Item, &players, [&tips[0], &tips[1], &tips[2]], lang) {
                        if now.reveals(&new, &players) {
                            self.board_reveal = Some((id, new));
                        } else {
                            self.board_meta(id, Meta { visibility: Some(new.into()), ..Default::default() });
                        }
                    }
                    if let Some((rid, new)) = self.board_reveal.clone().filter(|(r, _)| *r == id) {
                        let after = if s.objects.iter().any(|o| o.hidden) { lang.tr("Hidden objects stay hidden.") } else { String::new() };
                        let text = widgets::share::reveal_text(lang, &now, &new, &players, &s.name, &after);
                        match widgets::share::reveal_dialog(ui.ctx(), ("board", rid), &text, lang, None) {
                            Some(widgets::share::RevealDo::Show) => {
                                self.board_reveal = None;
                                self.board_meta(id, Meta { visibility: Some(new.into()), ..Default::default() });
                            }
                            Some(widgets::share::RevealDo::Preview) => {
                                self.board_reveal = None;
                                self.view_players = true;
                            }
                            Some(widgets::share::RevealDo::Cancel) => self.board_reveal = None,
                            None => {}
                        }
                    }
                    ui.add_space(8.0);
                    let items = [(lang.tr("GM"), lang.tr("Everything, as you edit it")), (lang.tr("Player"), lang.tr("As the players see it: hidden things and the dark left out (to look only)"))];
                    let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                    if let Some(n) = widgets::segmented(ui, &refs, usize::from(self.view_players), 24.0) {
                        self.view_players = n == 1;
                    }
                    ui.label(RichText::new(lang.tr("View as")).size(11.5).color(ws.muted));
                    // Shared boards only: left of the switches, so those
                    // stay put when the chip changes.
                    ui.add_space(8.0);
                    if vis.shared() {
                        let cam = self.state(s.kind).canvas.cam;
                        if let Some(o) = &self.online {
                            if widgets::button(ui, Some(icons::CROSSHAIR), &lang.tr("Pull players here"), Look::Ghost, 24.0).on_hover_text(lang.tr("Every player's view jumps to what you see now (Alt+click pings a spot)")).clicked() {
                                o.session.ping(chummer_sync::scenes::Ping { scene: id, at: cam.center, pull: Some(cam.zoom), who: String::new() });
                                *env.status = Some((lang.tr("Pulled the players' view here"), false));
                            }
                        }
                        let mut e = edit;
                        if widgets::check(ui, &mut e, &lang.tr("Players can edit")).on_hover_text(lang.tr("Players may change anything that is not locked or hidden; without this, only their own things (what they placed, their characters' tokens)")).changed() {
                            self.board_meta(id, Meta { players_edit: Some(e), ..Default::default() });
                        }
                    }
                });
            });
        });
    }

    /// What the battle map's tokens show: each character's condition and
    /// place in the current encounter.
    fn token_infos(&self, env: &Env) -> std::collections::HashMap<String, crate::canvas::draw::TokenInfo> {
        let mut out = std::collections::HashMap::new();
        let enc = self.campaign.encounters.get(self.encounter);
        let current = enc.and_then(|e| e.current());
        for m in &self.campaign.members {
            let Some(doc) = super::doc_ref(&self.live, env.views, m.id) else { continue };
            let Some(sheet) = self.live.get(&m.id).map(|l| &l.sheet) else { continue };
            let mut info = crate::canvas::draw::TokenInfo { physical: (chummer_core::play::ai::physical_filled(doc), sheet.physical_cm), stun: (chummer_core::play::ai::stun_filled(doc), sheet.stun_cm), agility: Some(sheet.attr("AGI")).filter(|a| *a > 0), portrait: chummer_core::pictures::has_portrait(&doc.doc), ..Default::default() };
            if let Some(e) = enc {
                if let Some((i, c)) = e.combatants.iter().enumerate().find(|(_, c)| c.member == Some(m.id)) {
                    if e.round > 0 {
                        info.initiative = Some(c.score);
                        info.acting = current == Some(i);
                    }
                }
            }
            out.insert(m.id.to_string(), info);
        }
        out
    }

    /// What each character can attack with (cached until it changes).
    fn token_weapons(&mut self, env: &Env) -> std::collections::HashMap<String, Vec<crate::canvas::WeaponInfo>> {
        let mut out = std::collections::HashMap::new();
        let ids: Vec<chummer_core::campaign::MemberId> = self.campaign.members.iter().map(|m| m.id).collect();
        for id in ids {
            let Some(doc) = super::doc_ref(&self.live, env.views, id) else { continue };
            let Some(sheet) = self.live.get(&id).map(|l| &l.sheet) else { continue };
            let rev = doc.revision();
            let fresh = self.battle.weapons.get(&id).is_some_and(|(r, _)| *r == rev);
            if !fresh {
                let list = doc.items("weapons", "weapon").into_iter().map(|w| crate::canvas::WeaponInfo::of(&w.get("name"), &chummer_core::items::weapon::stats(doc, sheet, w))).filter(|w| w.bands.iter().any(|b| *b > 0.0) || w.blast.is_some()).collect();
                self.battle.weapons.insert(id, (rev, list));
            }
            out.insert(id.to_string(), self.battle.weapons[&id].1.clone());
        }
        out
    }

    /// A battle map's own controls: tokens, the map picture, the grid, fog.
    fn battle_controls(&mut self, ui: &mut egui::Ui, s: &Scene, env: &mut Env) {
        use chummer_core::campaign::scene::{GridKind, Kind, Layer, Object};
        let lang = env.lang;
        let id = s.id;
        let mut add: Option<Object> = None;
        let size = s.grid.size;
        ui.horizontal(|ui| {
        widgets::flush(ui);
        if widgets::button(ui, Some(icons::IMAGE), &lang.tr("Map picture…"), Look::Ghost, 24.0).on_hover_text(lang.tr("A picture under everything, at 50 px a square; locked, so tokens move over it")).clicked() {
            crate::bg::dialog(ui.ctx(), "battle:map", || rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).pick_file());
        }
        });
        if let Some(Some(path)) = crate::bg::take::<Option<std::path::PathBuf>>("battle:map") {
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::canvas::images::import_file(&b)) {
                Ok(img) => {
                    let (w, h) = (img.width as f64 / 50.0 * size, img.height as f64 / 50.0 * size);
                    // Its top left on a square's corner.
                    let mut o = Object::new(Layer::Map, s.grid.origin[0] + w / 2.0, s.grid.origin[1] + h / 2.0, w, h, Kind::Image { image: img });
                    o.locked = true;
                    add = Some(o);
                }
                Err(e) => *env.status = Some((format!("{}: {e}", crate::app_io::shown_name(&path)), true)),
            }
        }
        let mut g = s.grid;
        let mut cm = (g.size * 100.0).round() as i32;
        let changed_size = ui.horizontal(|ui| {
            widgets::form_label(ui, &lang.tr("Square (cm)"));
            widgets::num_stepper(ui, ("battle_grid", id), &mut cm, 25, 5000, &lang.tr("Smaller"), &lang.tr("Larger")).on_hover_text(lang.tr("One square, in centimetres (150 = 1.5 m)")).changed()
        }).inner;
        let mut shown = g.kind != GridKind::None;
        let mut fog = s.fog.enabled;
        let (changed_grid, changed_fog) = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let a = widgets::check(ui, &mut shown, &lang.tr("Grid")).changed();
            let b = widgets::check(ui, &mut fog, &lang.tr("Fog")).on_hover_text(lang.tr("Players see only what you reveal (F); the rest is dark, and tokens in it are not sent to them")).changed();
            (a, b)
        }).inner;
        if changed_fog {
            self.board_meta(id, Meta { fog: Some(fog), ..Default::default() });
        }
        if changed_size || changed_grid {
            g.size = cm as f64 / 100.0;
            g.kind = if shown { GridKind::Square } else { GridKind::None };
            self.board_meta(id, Meta { grid: Some(g), ..Default::default() });
        }
        if let Some(o) = add {
            let mut shown = self.board_scenes().into_iter().find(|x| x.id == id);
            let cmd = SceneCmd::Add { object: o, index: None };
            if let Some(sc) = &mut shown {
                let _ = sc.apply(&cmd, Author::Gm);
            }
            self.board_cmds(id, vec![cmd], shown.as_ref());
        }
    }
}


/// The campaign members' sheets, for combat.
struct GmSheets<'a> {
    live: &'a std::collections::BTreeMap<chummer_core::campaign::MemberId, super::Live>,
    views: &'a [crate::view::CharacterView],
    rides: std::collections::BTreeMap<String, crate::combat::Ride>,
}

impl<'a> GmSheets<'a> {
    fn new(live: &'a std::collections::BTreeMap<chummer_core::campaign::MemberId, super::Live>, views: &'a [crate::view::CharacterView]) -> GmSheets<'a> {
        let mut all: Vec<(String, &chummer_core::character::Character, &chummer_core::calc::Sheet)> = live.iter().filter_map(|(id, l)| l.doc.as_ref().map(|d| (id.to_string(), d.ch(), &l.sheet))).collect();
        for v in views {
            if let Some(id) = v.campaign_member.map(|m| m.to_string()).filter(|id| !all.iter().any(|(x, _, _)| x == id)) {
                all.push((id, v.doc().ch(), &v.sheet));
            }
        }
        GmSheets { live, views, rides: crate::combat::rides(&all) }
    }
}

impl crate::combat::Sheets for GmSheets<'_> {
    fn sheet(&self, member: &str) -> Option<(&chummer_core::character::Character, &chummer_core::calc::Sheet)> {
        let (ch, own) = self.own(member)?;
        Some((ch, self.ride(member).map_or(own, |r| &r.sheet)))
    }

    fn own(&self, member: &str) -> Option<(&chummer_core::character::Character, &chummer_core::calc::Sheet)> {
        let id: chummer_core::campaign::MemberId = member.parse().ok()?;
        if let Some(l) = self.live.get(&id) {
            if let Some(d) = &l.doc {
                return Some((d.ch(), &l.sheet));
            }
        }
        self.views.iter().find(|v| v.campaign_member == Some(id)).map(|v| (v.doc().ch(), &v.sheet))
    }

    fn ride(&self, member: &str) -> Option<&crate::combat::Ride> {
        self.rides.get(member)
    }
}

impl GmScreen {
    /// Applies combat's effects to the members' characters, and logs its
    /// rolls.
    fn combat_effects(&mut self, effects: Vec<crate::combat::Effect>, env: &mut Env) {
        for e in effects {
            if let crate::combat::Effect::Roll { who, member, rec } = &e {
                let m = member.as_ref().and_then(|m| m.parse().ok());
                self.add_roll(super::rolls::GmRoll::new(who, m, rec.clone()));
                continue;
            }
            let member = e.member().and_then(|m| m.parse::<chummer_core::campaign::MemberId>().ok());
            let Some(id) = member else { continue };
            let sheet = self.live.get(&id).map(|l| l.sheet.clone()).or_else(|| env.views.iter().find(|v| v.campaign_member == Some(id)).map(|v| v.sheet.clone()));
            let Some(sheet) = sheet else { continue };
            if let Some(doc) = super::doc_mut(&mut self.live, env.views, id) {
                crate::combat::apply_to(doc, &sheet, &e, env.status);
            }
        }
    }

    /// Defenses that cost initiative (dodge, full defense...) not yet
    /// taken off: their combatant's score drops, and the exchange is
    /// marked.
    fn combat_initiative(&mut self, scene: &Scene) -> Vec<SceneCmd> {
        let mut out = Vec::new();
        let mut charged: Vec<u64> = Vec::new();
        for e in scene.combat.iter().filter(|e| !e.init_applied && e.defense.roll.is_some()) {
            charged.push(e.id);
            let cost = chummer_core::combat::plan::Choice::from_key(&e.defense.choice).initiative();
            if cost > 0 {
                let member = e.target.member.as_ref().and_then(|m| m.parse::<chummer_core::campaign::MemberId>().ok());
                if let Some(enc) = self.campaign.encounters.get_mut(self.encounter) {
                    if let Some(c) = enc.combatants.iter_mut().find(|c| (member.is_some() && c.member == member) || c.token == Some(e.target.token.0)) {
                        c.score -= cost;
                        self.changed = true;
                    }
                }
            }
            let mut x = e.clone();
            x.init_applied = true;
            out.push(SceneCmd::PutExchange(Box::new(x)));
        }
        // Once done: the initiative a maneuver or a shake-up cost, and a
        // chase's ranges moved.
        let mut chase = scene.chase.clone();
        for e in scene.combat.iter().filter(|e| !e.gm_done && matches!(e.stage, chummer_core::combat::Stage::Done | chummer_core::combat::Stage::Cancelled)) {
            if e.stage == chummer_core::combat::Stage::Done {
                for (party, cost) in [(&e.attacker, e.attacker_init), (&e.target, e.target_init)] {
                    if cost <= 0 {
                        continue;
                    }
                    let member = party.member.as_ref().and_then(|m| m.parse::<chummer_core::campaign::MemberId>().ok());
                    if let Some(enc) = self.campaign.encounters.get_mut(self.encounter) {
                        if let Some(c) = enc.combatants.iter_mut().find(|c| c.token == Some(party.token.0) || (member.is_some() && c.member == member && party.vehicle.is_none())) {
                            c.score -= cost;
                            self.changed = true;
                        }
                    }
                }
                if e.attack.kind == chummer_core::combat::exchange::AttackKind::Chase {
                    let hits = e.attack_roll.hits().unwrap_or(0) as i32;
                    let over = (hits - chase.terrain as i32).max(0) as u8;
                    // One band a hit over the terrain, up to its Acceleration (SR5 p. 204).
                    let accel = e
                        .attacker
                        .member
                        .as_ref()
                        .and_then(|m| m.parse::<chummer_core::campaign::MemberId>().ok())
                        .and_then(|m| self.live.get(&m))
                        .and_then(|l| {
                            let d = l.doc.as_ref()?;
                            let v = chummer_core::play::find(&d.ch().doc, e.attacker.vehicle.as_deref()?)?;
                            Some(chummer_core::items::vehicle::stats_with(v, &l.sheet.vehicle_rules).accel)
                        })
                        .unwrap_or(1)
                        .clamp(1, 4) as u8;
                    match e.attack.chase.as_str() {
                        "catchup" => {
                            for l in chase.legs.iter_mut().filter(|l| l.pursuer == e.attacker.token && l.target == e.target.token) {
                                l.range = l.range.saturating_sub(over.min(accel));
                            }
                        }
                        "breakaway" => {
                            for l in chase.legs.iter_mut().filter(|l| l.target == e.attacker.token) {
                                l.range = (l.range + over.min(accel)).min(4);
                            }
                        }
                        _ => {}
                    }
                }
            }
            let mut x = e.clone();
            x.gm_done = true;
            // The same frame's defense cost stays charged (not twice).
            x.init_applied |= charged.contains(&e.id);
            out.push(SceneCmd::PutExchange(Box::new(x)));
        }
        if chase != scene.chase {
            out.push(SceneCmd::SetMeta(Meta { chase: Some(chase), ..Default::default() }));
        }
        out
    }
}

/// A switch as wide as the panel, its segments equally wide: a column of
/// them lines up, whatever the words. Returns the one clicked.
fn levels_switch(ui: &mut egui::Ui, labels: &[String], on: usize) -> Option<usize> {
    let ws = theme::ws(ui);
    let (rect, own) = ui.allocate_exact_size(egui::vec2(ui.available_width(), widgets::CONTROL_H), egui::Sense::hover());
    ui.painter().rect(rect, egui::CornerRadius::same(6), ws.well, egui::Stroke::new(1.0_f32, ws.control), egui::StrokeKind::Inside);
    let inner = rect.shrink(2.0);
    let font = egui::FontId::proportional(11.5);
    let mut x = inner.left();
    let mut clicked = None;
    for (i, (l, w)) in labels.iter().zip(widgets::even_widths(inner.width(), labels.len(), 2.0)).enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(x, inner.top()), egui::vec2(w, inner.height()));
        x += w + 2.0;
        let resp = ui.interact(r, own.id.with(i), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if i == on || resp.hovered() {
            ui.painter().rect_filled(r, egui::CornerRadius::same(4), if i == on { ws.primary } else { ws.hover });
        }
        let shown = widgets::fit_text(ui, l, &font, w - 4.0);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, &shown, font.clone(), if i == on { ws.on_primary } else { ws.text });
        let resp = if shown == *l { resp } else { resp.on_hover_text(l) };
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

impl GmScreen {
    /// The map's conditions (visibility, light, wind, glare) and its
    /// standing modifiers, switched on and off.
    fn battle_combat(&mut self, ui: &mut egui::Ui, s: &Scene, lang: &chummer_core::lang::Language) {
        use chummer_core::combat::{Applies, SceneMod};
        let ws = theme::ws(ui);
        let mut c = s.conditions;
        let before = c;
        // The name over its switch: a switch beside its name was wider
        // than the panel (and widened it, cutting what is below).
        ui.vertical(|ui| {
            let rows: [(&str, [&str; 4], &mut u8); 4] = [
                ("Visibility", ["Clear", "Light", "Moderate", "Heavy"], &mut c.visibility),
                ("Light", ["Full", "Partial", "Dim", "Dark"], &mut c.light),
                ("Wind", ["None", "Light", "Moderate", "Strong"], &mut c.wind),
                ("Glare", ["None", "Weak", "Moderate", "Blinding"], &mut c.glare),
            ];
            // Four levels each: a switch, one click (not a list to open).
            ui.spacing_mut().item_spacing.y = 2.0;
            for (name, levels, v) in rows {
                ui.label(egui::RichText::new(lang.tr(name)).size(11.5).color(ws.muted));
                let labels: Vec<String> = levels.iter().map(|l| lang.tr(l)).collect();
                if let Some(k) = levels_switch(ui, &labels, (*v as usize).min(3)) {
                    *v = k as u8;
                }
                ui.add_space(4.0);
            }
        });
        if c != before {
            self.board_meta(s.id, Meta { conditions: Some(c), ..Default::default() });
        }
        ui.label(widgets::text(lang.tr("Attacks take the worst condition, range included (SR5 p. 173); vision gear and smartlinks are counted for each shooter."), widgets::Role::Caption, ws.muted));
        // Standing modifiers: on every matching roll on this map.
        let mut mods = s.mods.clone();
        let mut changed = false;
        let applies = [(Applies::Attacks, "Attacks"), (Applies::RangedAttacks, "Ranged attacks"), (Applies::MeleeAttacks, "Melee attacks"), (Applies::Defense, "Defense"), (Applies::DamageResistance, "Damage resistance"), (Applies::Every, "Every roll")];
        let name = |a: Applies| applies.iter().find(|(x, _)| *x == a).map_or("", |(_, n)| n);
        let mut remove = None;
        for (i, m) in mods.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                changed |= widgets::check(ui, &mut m.on, "").changed();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::X, 18.0).on_hover_text(lang.tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                    ui.label(egui::RichText::new(lang.tr(name(m.applies))).size(11.0).color(ws.muted));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(format!("{} {:+}", m.label, m.value)).size(12.0).color(if m.on { ws.text } else { ws.muted })).truncate());
                    });
                });
            });
        }
        if let Some(i) = remove {
            mods.remove(i);
            changed = true;
        }
        let form = &mut self.combat.form;
        widgets::text_field(ui, &mut form.0, &lang.tr("Modifier (e.g. Acid rain)"), ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let sign = if form.1 >= 0 { "+" } else { "" };
            ui.add_sized([40.0, widgets::CONTROL_H], egui::DragValue::new(&mut form.1).range(-20..=20).prefix(sign));
            // The list takes what Add leaves: Add ends on the edge.
            let add = lang.tr("Add");
            let add_w = widgets::button_width(ui, Some(icons::PLUS), &add, widgets::CONTROL_H);
            crate::combo::Combo::from_id_salt("battle_mod_applies").selected_text(lang.tr(name(form.2))).width((ui.available_width() - add_w - 6.0).max(80.0)).show_ui(ui, |ui| {
                for (a, n) in applies {
                    if crate::combo::selectable_label(ui, form.2 == a, lang.tr(n)).clicked() {
                        form.2 = a;
                    }
                }
            });
            let ok = !form.0.trim().is_empty() && form.1 != 0;
            if ui.add_enabled_ui(ok, |ui| widgets::button(ui, Some(icons::PLUS), &add, Look::Secondary, widgets::CONTROL_H)).inner.on_hover_text(lang.tr("Added to every matching roll on this map; switch it off here")).clicked() {
                mods.push(SceneMod { label: form.0.trim().to_owned(), value: form.1, applies: form.2, on: true });
                form.0.clear();
                form.1 = 0;
                changed = true;
            }
        });
        if changed {
            self.board_meta(s.id, Meta { mods: Some(mods), ..Default::default() });
        }
    }

    /// A vehicle chase (SR5 p. 203-205): on or off, the environment and
    /// terrain, and each pursuer's range to what it chases. Drivers act
    /// from the rigger console; the ranges move here as they roll.
    fn battle_chase(&mut self, ui: &mut egui::Ui, s: &Scene, lang: &chummer_core::lang::Language) {
        use chummer_core::campaign::scene::ObjectId;
        use chummer_core::combat::tactics::{range_label, Leg, TERRAIN};
        let ws = theme::ws(ui);
        let mut c = s.chase.clone();
        let before = c.clone();
        widgets::check(ui, &mut c.on, &lang.tr("A chase is on")).on_hover_text(lang.tr("Vehicles in it take chase actions from the rigger console: catch up, break away, cut off, ram, stunts"));
        if c.on {
            ui.horizontal(|ui| {
                if let Some(k) = widgets::segmented(ui, &[(&*lang.tr("Speed"), ""), (&*lang.tr("Handling"), "")], usize::from(c.handling), widgets::CONTROL_H) {
                    c.handling = k == 1;
                }
                let cur = TERRAIN.iter().find(|(_, v)| *v == c.terrain).map_or("Open", |(n, _)| n);
                crate::combo::Combo::from_id_salt("battle_chase_terrain").selected_text(format!("{} +{}", lang.tr(cur), c.terrain)).width(ui.available_width()).show_ui(ui, |ui| {
                    for (n, v) in TERRAIN {
                        if crate::combo::selectable_label(ui, c.terrain == v, format!("{} +{v}", lang.tr(n))).clicked() {
                            c.terrain = v;
                        }
                    }
                });
            });
            let name = |id: ObjectId| s.get(id).and_then(|o| match &o.kind {
                Kind::Token { label, .. } => Some(label.clone()),
                _ => None,
            });
            let mut drop = None;
            for (k, leg) in c.legs.iter_mut().enumerate() {
                let text = format!("{} \u{2192} {}", name(leg.pursuer).unwrap_or_default(), name(leg.target).unwrap_or_default());
                ui.add(egui::Label::new(egui::RichText::new(&text).size(12.0).color(ws.text)).truncate()).on_hover_text(&text);
                ui.horizontal(|ui| {
                    crate::combo::Combo::from_id_salt(("battle_chase_range", k)).selected_text(lang.tr(range_label(leg.range))).width(90.0).show_ui(ui, |ui| {
                        for r in 0..=4u8 {
                            if crate::combo::selectable_label(ui, leg.range == r, lang.tr(range_label(r))).clicked() {
                                leg.range = r;
                            }
                        }
                    });
                    if widgets::icon_button(ui, icons::X, 18.0).on_hover_text(lang.tr("Out of the chase")).clicked() {
                        drop = Some(k);
                    }
                });
            }
            if let Some(k) = drop {
                c.legs.remove(k);
            }
            // A new pursuer: two vehicles on the map.
            let vehicles: Vec<(ObjectId, String)> = s.objects.iter().filter_map(|o| match &o.kind {
                Kind::Token { label, vehicle: Some(_), .. } => Some((o.id, label.clone())),
                _ => None,
            }).collect();
            let id = egui::Id::new(("battle_chase_new", s.id));
            let (mut p, mut t): (u64, u64) = ui.data(|d| d.get_temp(id).unwrap_or_default());
            ui.horizontal(|ui| {
                let w = ((ui.available_width() - 40.0) / 2.0).clamp(60.0, 140.0);
                for (salt, v, hint) in [("p", &mut p, "Pursuer"), ("t", &mut t, "Chases")] {
                    let cur = vehicles.iter().find(|(o, _)| o.0 == *v).map_or(lang.tr(hint), |(_, n)| n.clone());
                    crate::combo::Combo::from_id_salt(("battle_chase_pick", salt)).selected_text(cur).width(w).show_ui(ui, |ui| {
                        for (o, n) in &vehicles {
                            if crate::combo::selectable_label(ui, o.0 == *v, n).clicked() {
                                *v = o.0;
                            }
                        }
                    });
                }
                let ok = p != 0 && t != 0 && p != t && !c.legs.iter().any(|l| l.pursuer.0 == p && l.target.0 == t);
                if ui.add_enabled_ui(ok, |ui| widgets::icon_button(ui, icons::PLUS, 22.0)).inner.on_hover_text(lang.tr("Add this pursuer to the chase")).clicked() {
                    c.legs.push(Leg { pursuer: ObjectId(p), target: ObjectId(t), range: 1 });
                }
            });
            ui.data_mut(|d| d.insert_temp(id, (p, t)));
            if vehicles.len() < 2 {
                ui.label(widgets::text(lang.tr("Deploy two vehicles or drones (rigger console) to chase."), widgets::Role::Caption, ws.muted));
            }
        }
        if c != before {
            self.board_meta(s.id, Meta { chase: Some(c), ..Default::default() });
        }
    }
}
