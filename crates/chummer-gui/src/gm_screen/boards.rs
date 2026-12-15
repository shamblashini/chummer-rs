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
    /// The board shown (its canvas is `canvas`).
    pub open: Option<SceneId>,
    /// The other boards' canvases: their view and undo, kept.
    stash: std::collections::HashMap<SceneId, Canvas>,
    /// The name field: the board, the text typed.
    name_edit: Option<(SceneId, String)>,
    /// A board just made: its name field takes the keyboard.
    focus_name: Option<SceneId>,
    /// A board the GM asked to delete (a second click deletes it).
    delete_ask: Option<SceneId>,
    /// Online: the file's boards the server lacked were sent (once a run).
    uploaded: bool,
    /// Online: the session's board revision last copied into the file.
    mirrored: u64,
    /// This GM's own pings: where, when (Unix ms).
    pings: Vec<([f64; 2], i64)>,
    /// The characters' weapons, by member, with the revision they are from.
    weapons: std::collections::HashMap<chummer_core::campaign::MemberId, (u64, Vec<crate::canvas::WeaponInfo>)>,
    pictures: BlobSync,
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
    if !*open {
        egui::SidePanel::right(id.with("folded")).exact_width(36.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 4, right: 4, top: 10, bottom: 8 })).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                if widgets::icon_button(ui, icons::SIDEBAR_SIMPLE, 26.0).on_hover_text(lang.tr_fmt("Show the {0} panel", &[&title.to_lowercase()])).clicked() {
                    *open = true;
                }
            });
        });
        return;
    }
    egui::SidePanel::right(id).exact_width(270.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(egui::Margin { left: 12, right: 10, top: 10, bottom: 8 })).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(widgets::bold(15.0)).color(ws.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, icons::CARET_DOUBLE_RIGHT, 24.0).on_hover_text(lang.tr("Hide the panel")).clicked() {
                    *open = false;
                }
            });
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink(false).show(ui, body);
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
    fn board_scenes(&self) -> Vec<Scene> {
        match &self.online {
            Some(o) => match o.session.try_replica() {
                Some(r) => r.scenes().shown().values().cloned().collect(),
                None => self.campaign.scenes.clone(),
            },
            None => self.campaign.scenes.clone(),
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

    /// A new board or battle map (the GM's until shared); its id.
    pub(crate) fn board_create(&mut self, kind: SceneKind, lang: &chummer_core::lang::Language) -> SceneId {
        let n = self.board_scenes().iter().filter(|s| s.kind == kind).count() + 1;
        let s = Scene::new(lang.tr_fmt(new_name(kind), &[&n]), kind);
        let id = s.id;
        self.board_new(s);
        self.state(kind).focus_name = Some(id);
        id
    }

    /// A board's or battle map's tab: the canvas, and the side panel with
    /// its settings on the right.
    pub(crate) fn ws_boards(&mut self, ctx: &egui::Context, env: &mut Env, kind: SceneKind, open: SceneId) {
        let ws = theme::current(ctx).ws;
        let lang = env.lang;
        self.sync_boards(ctx);
        let scenes = self.board_scenes();
        let Some(mut scene) = scenes.iter().find(|s| s.id == open).cloned() else {
            // Deleted (here or by the server): back to the Table.
            self.go_page = Some(super::drawer::GmPage::Table);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |_| {});
            return;
        };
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
        let title = lang.tr(if kind == SceneKind::Battle { "Battle map" } else { "Board" });
        let mut side_open = self.side_open;
        side_panel(ctx, ("ws_gm_scene_side", kind == SceneKind::Battle), &mut side_open, &title, lang, |ui| self.scene_side(ui, &scene, &scenes, env));
        self.side_open = side_open;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground)).show(ctx, |ui| {
            self.board_header(ui, &scene, env);
            if kind == SceneKind::Battle {
                self.battle.canvas.token_info = self.token_infos(env);
                self.battle.canvas.token_weapons = self.token_weapons(env);
            }
            let now = chummer_core::campaign::now_ms();
            let session = self.online.as_ref().map(|o| o.session.clone());
            let st = self.state(kind);
            st.pings.retain(|(_, t)| now - t < 3000);
            st.canvas.pings = crate::canvas::remote::pings(session.as_ref(), open, &st.pings, now);
            let out = st.canvas.ui(ui, &mut scene, Author::Gm, lang);
            if let Some(at) = out.ping {
                st.pings.push((at, now));
                if let Some(s) = &session {
                    s.ping(chummer_sync::scenes::Ping { scene: open, at, pull: None, who: String::new() });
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

    /// The side panel of a board or battle map: its name, the map's
    /// controls, Duplicate and Delete.
    fn scene_side(&mut self, ui: &mut egui::Ui, s: &Scene, scenes: &[Scene], env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let (id, kind) = (s.id, s.kind);
        ui.label(widgets::overline(&lang.tr("Name"), &ws));
        let st = self.state(kind);
        if st.name_edit.as_ref().is_none_or(|(i, _)| *i != id) {
            st.name_edit = Some((id, s.name.clone()));
        }
        let (_, text) = st.name_edit.as_mut().expect("just set");
        let r = widgets::text_field(ui, text, &lang.tr("Board name"), ui.available_width());
        if st.focus_name.take_if(|f| *f == id).is_some() {
            r.request_focus();
        }
        let typed = text.trim().to_owned();
        if r.lost_focus() || (r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            if !typed.is_empty() && typed != s.name {
                self.board_meta(id, Meta { name: Some(typed), ..Default::default() });
            } else {
                self.state(kind).name_edit = None;
            }
        } else if !r.has_focus() && typed != s.name {
            // Renamed elsewhere (the server): show the new name.
            self.state(kind).name_edit = None;
        }
        if kind == SceneKind::Battle {
            ui.add_space(12.0);
            ui.label(widgets::overline(&lang.tr("Map"), &ws));
            self.battle_controls(ui, s, env);
        }
        ui.add_space(12.0);
        ui.label(widgets::overline(&lang.tr("Tools"), &ws));
        let help = match kind {
            SceneKind::Board => "Text boxes (N), text (T), shapes, arrows and drawings; paste or drop pictures. Double-click empty space for a text box.",
            SceneKind::Battle => "Measure (M): drag for a quick look, or click, then click again to leave the measurement on the map. Blasts (B), cones (C), lines (L), routes (W); reveal (F) and darken (D) the fog.",
        };
        ui.label(widgets::text(lang.tr(help), widgets::Role::Caption, ws.muted));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Some(icons::COPY), &lang.tr("Duplicate"), Look::Secondary, 26.0).on_hover_text(lang.tr("A copy, for the GM until shared, in a new tab")).clicked() {
                if let Some(s) = scenes.iter().find(|s| s.id == id) {
                    let mut copy = s.clone();
                    copy.id = SceneId::random();
                    copy.name = lang.tr_fmt("{0} (copy)", &[&s.name]);
                    copy.visibility = Visibility::Gm;
                    self.go_page = Some(super::drawer::GmPage::Scene(kind, copy.id));
                    self.board_new(copy);
                }
            }
            let asked = self.state(kind).delete_ask == Some(id);
            let label = if asked { lang.tr("Click again to delete") } else { lang.tr("Delete…") };
            if widgets::button(ui, Some(icons::TRASH), &label, Look::Ghost, 26.0).on_hover_text(lang.tr("Delete it for everyone (no undo)")).clicked() {
                if asked {
                    self.board_delete(id);
                    self.state(kind).delete_ask = None;
                } else {
                    self.state(kind).delete_ask = Some(id);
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
                        let cam = self.state(s.kind).canvas.cam;
                        if let Some(o) = &self.online {
                            if widgets::button(ui, Some(icons::CROSSHAIR), &lang.tr("Pull players here"), Look::Ghost, 24.0).on_hover_text(lang.tr("Every player's view jumps to what you see now (Alt+click pings a spot)")).clicked() {
                                o.session.ping(chummer_sync::scenes::Ping { scene: id, at: cam.center, pull: Some(cam.zoom), who: String::new() });
                                *env.status = Some((lang.tr("Pulled the players' view here"), false));
                            }
                        }
                        let mut e = edit;
                        if widgets::check(ui, &mut e, &lang.tr("Players can edit")).on_hover_text(lang.tr("Players may add text and move what is not locked or hidden")).changed() {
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

    /// What the battle map's tokens show: each character's condition and
    /// place in the current encounter.
    fn token_infos(&self, env: &Env) -> std::collections::HashMap<String, crate::canvas::draw::TokenInfo> {
        let mut out = std::collections::HashMap::new();
        let enc = self.campaign.encounters.get(self.encounter);
        let current = enc.and_then(|e| e.current());
        for m in &self.campaign.members {
            let Some(doc) = super::doc_ref(&self.live, env.views, m.id) else { continue };
            let Some(sheet) = self.live.get(&m.id).map(|l| &l.sheet) else { continue };
            let mut info = crate::canvas::draw::TokenInfo { physical: (chummer_core::play::ai::physical_filled(doc), sheet.physical_cm), stun: (chummer_core::play::ai::stun_filled(doc), sheet.stun_cm), ..Default::default() };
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
        use chummer_core::campaign::scene::{GridKind, Kind, Layer, Object, Rgba};
        use chummer_core::campaign::MemberKind;
        let lang = env.lang;
        let id = s.id;
        let mut add: Option<Object> = None;
        let cam_center = self.battle.canvas.cam.center;
        let size = s.grid.size;
        let snap = |p: [f64; 2]| [((p[0] - s.grid.origin[0]) / size).floor() * size + s.grid.origin[0] + size / 2.0, ((p[1] - s.grid.origin[1]) / size).floor() * size + s.grid.origin[1] + size / 2.0];
        ui.horizontal(|ui| {
        ui.menu_button(format!("{} {}", icons::USER_CIRCLE_PLUS, lang.tr("Token")), |ui| {
            for m in &self.campaign.members {
                let color = match m.kind {
                    MemberKind::Player => Rgba::rgb(70, 130, 230),
                    MemberKind::Npc => Rgba::rgb(220, 170, 60),
                    MemberKind::Enemy => Rgba::rgb(210, 60, 60),
                    MemberKind::Critter | MemberKind::Spirit => Rgba::rgb(150, 90, 210),
                    MemberKind::Drone => Rgba::rgb(130, 140, 150),
                    MemberKind::Other(_) => Rgba::rgb(120, 120, 120),
                };
                let on_map = s.objects.iter().any(|o| matches!(&o.kind, Kind::Token { member: Some(x), .. } if *x == m.id.to_string()));
                let label = if on_map { format!("{}  ·  {}", m.name, lang.tr("on the map")) } else { m.name.clone() };
                if ui.button(label).clicked() {
                    ui.close();
                    let c = snap(cam_center);
                    let mut o = Object::new(Layer::Tokens, c[0], c[1], size * 0.92, size * 0.92, Kind::Token { label: m.name.clone(), color, image: None, member: Some(m.id.to_string()) });
                    // The GM's own until shown: enemies start hidden.
                    o.hidden = matches!(m.kind, MemberKind::Enemy);
                    add = Some(o);
                }
            }
            ui.separator();
            if ui.button(lang.tr("A plain token")).clicked() {
                ui.close();
                let c = snap(cam_center);
                add = Some(Object::new(Layer::Tokens, c[0], c[1], size * 0.92, size * 0.92, Kind::Token { label: lang.tr("Token"), color: Rgba::rgb(120, 120, 120), image: None, member: None }));
            }
        });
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
                Err(e) => *env.status = Some((format!("{}: {e}", path.display()), true)),
            }
        }
        let mut g = s.grid;
        let mut cm = (g.size * 100.0).round() as i32;
        let changed_size = ui.horizontal(|ui| {
            ui.label(RichText::new(lang.tr("Square (cm)")).size(11.5).color(theme::ws(ui).muted));
            widgets::num_stepper(ui, ("battle_grid", id), &mut cm, 25, 5000, &lang.tr("Smaller"), &lang.tr("Larger")).on_hover_text(lang.tr("One square, in centimetres (150 = 1.5 m)")).changed()
        }).inner;
        let mut shown = g.kind != GridKind::None;
        let mut fog = s.fog.enabled;
        let (changed_grid, changed_fog) = ui.horizontal(|ui| {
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
