//! The canvas: a plane you pan and zoom, with a scene's objects on it.
//! Boards use it now; battle scenes and the city map build on it.
//!
//! The canvas changes a scene only through [`SceneCmd`]s ([`Canvas::ui`]
//! returns the ones it applied, for saving and sending). Undo applies the
//! commands each change returned, so it only takes back this user's own
//! changes.

pub mod camera;
pub mod draw;
pub mod images;
pub mod remote;
pub mod place;
pub mod tactical;

use chummer_core::campaign::scene::{Author, Kind, Layer, Meta, Object, ObjectId, Rgba, Scene, SceneCmd, SceneKind, ShapeKind, Visibility};
use chummer_core::lang::Language;
use eframe::egui::{self, Color32, Key, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

use self::camera::{Camera, World};
use self::images::Images;
use crate::theme;
use crate::workspace::icons;
use crate::workspace::widgets;

/// The prefix of objects copied to the clipboard (as JSON after it).
const CLIP_MARK: &str = "chummer-rs-board:";
/// How far a press may move and still be a click, in points.
const CLICK_SLOP: f32 = 4.0;
/// Size of a resize handle, in points.
const HANDLE: f32 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Note,
    Text,
    Rect,
    Ellipse,
    Arrow,
    Pen,
    /// Measure a distance (seen by this user only).
    Ruler,
    /// Area templates.
    Blast,
    Cone,
    Strip,
    /// Fog of war: show squares to the players, or darken them.
    Reveal,
    Darken,
    /// A point of interest.
    Pin,
    /// A route of waypoints.
    Route,
    /// Line of sight: drag from one point to another (seen by this user only).
    Sight,
    /// Battle map drawing (from the side panel): a building outline
    /// (click corners), a rectangular building (drag), walls, fences and
    /// hedges (click along), doors, windows, trees, bushes, a surface
    /// (click corners), a Matrix link (drag).
    Building,
    Room,
    Wall,
    Fence,
    Hedge,
    Door,
    Window,
    Tree,
    Bush,
    Surface,
    Link,
    /// A token from the place menu (click where).
    Token,
}

impl Tool {
    pub const BOARD: [Tool; 7] = [Tool::Select, Tool::Pen, Tool::Note, Tool::Text, Tool::Rect, Tool::Ellipse, Tool::Arrow];
    pub const CITY: [Tool; 8] = [Tool::Select, Tool::Pen, Tool::Pin, Tool::Note, Tool::Text, Tool::Rect, Tool::Ellipse, Tool::Ruler];
    /// Battle maps: the tools that place nothing; what is placed comes from
    /// the place menu (Ctrl+K, or the toolbar's +).
    pub const BATTLE: [Tool; 6] = [Tool::Select, Tool::Pen, Tool::Ruler, Tool::Sight, Tool::Reveal, Tool::Darken];

    /// Tools that click out points (Enter or a double-click finishes).
    pub fn clicks_points(self) -> bool {
        matches!(self, Tool::Route | Tool::Building | Tool::Wall | Tool::Fence | Tool::Hedge | Tool::Surface)
    }

    /// The tools of a scene of `kind`.
    pub fn of(kind: SceneKind) -> &'static [Tool] {
        match kind {
            SceneKind::Board => &Tool::BOARD,
            SceneKind::Battle => &Tool::BATTLE,
        }
    }

    /// Tools that change nothing (anyone may use them).
    pub fn reads_only(self) -> bool {
        matches!(self, Tool::Select | Tool::Ruler | Tool::Sight)
    }

    /// Tools for the GM only.
    pub fn gm_only(self) -> bool {
        matches!(self, Tool::Reveal | Tool::Darken)
    }

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Note => "Text box",
            Tool::Text => "Text",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Arrow => "Arrow",
            Tool::Pen => "Pen",
            Tool::Ruler => "Measure",
            Tool::Blast => "Blast (radius)",
            Tool::Cone => "Cone",
            Tool::Strip => "Line area",
            Tool::Reveal => "Reveal to the players",
            Tool::Darken => "Hide from the players (fog)",
            Tool::Pin => "Pin a place",
            Tool::Route => "Route (click waypoints, Enter to finish)",
            Tool::Sight => "Line of sight (drag; buildings, walls and hedges block it)",
            Tool::Building => "Building (click its corners, Enter to finish)",
            Tool::Room => "Rectangular building (drag)",
            Tool::Wall => "Wall (click along it, Enter to finish)",
            Tool::Fence => "Fence (click along it, Enter to finish)",
            Tool::Hedge => "Hedge (click along it, Enter to finish)",
            Tool::Door => "Door (click on a wall)",
            Tool::Window => "Window (click on a wall)",
            Tool::Tree => "Tree (click, or drag its size)",
            Tool::Bush => "Bush (click, or drag its size)",
            Tool::Surface => "Surface (click its corners, Enter to finish)",
            Tool::Link => "Matrix link (drag)",
            Tool::Token => "Token (click where)",
        }
    }

    pub fn key(self) -> Key {
        match self {
            Tool::Select => Key::V,
            Tool::Note => Key::N,
            Tool::Text => Key::T,
            Tool::Rect => Key::R,
            Tool::Ellipse => Key::O,
            Tool::Arrow => Key::A,
            Tool::Pen => Key::P,
            Tool::Ruler => Key::M,
            Tool::Blast => Key::B,
            Tool::Cone => Key::C,
            Tool::Strip => Key::L,
            Tool::Reveal => Key::F,
            Tool::Darken => Key::D,
            Tool::Pin => Key::I,
            Tool::Route => Key::W,
            Tool::Sight => Key::K,
            Tool::Building => Key::G,
            Tool::Room => Key::Q,
            Tool::Wall => Key::J,
            Tool::Fence => Key::U,
            Tool::Hedge => Key::Y,
            Tool::Door => Key::E,
            Tool::Window => Key::X,
            Tool::Tree => Key::Num1,
            Tool::Bush => Key::Num2,
            Tool::Surface => Key::Num3,
            Tool::Link => Key::Num4,
            Tool::Token => Key::Num5,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Select => icons::CURSOR,
            Tool::Note => icons::TEXTBOX,
            Tool::Text => icons::TEXT_T,
            Tool::Rect => icons::RECTANGLE,
            Tool::Ellipse => icons::CIRCLE,
            Tool::Arrow => icons::ARROW_UP_RIGHT,
            Tool::Pen => icons::PENCIL_SIMPLE,
            Tool::Ruler => icons::RULER,
            Tool::Blast => icons::CIRCLE_DASHED,
            Tool::Cone => icons::CELL_SIGNAL_HIGH,
            Tool::Strip => icons::LINE_SEGMENT,
            Tool::Reveal => icons::EYE,
            Tool::Darken => icons::CLOUD_FOG,
            Tool::Pin => icons::MAP_PIN,
            Tool::Route => icons::PATH,
            Tool::Sight => icons::BINOCULARS,
            Tool::Building => icons::POLYGON,
            Tool::Room => icons::BUILDING,
            Tool::Wall => icons::WALL,
            Tool::Fence => icons::DOTS_THREE_OUTLINE,
            Tool::Hedge => icons::PLANT,
            Tool::Door => icons::DOOR_OPEN,
            Tool::Window => icons::FRAME_CORNERS,
            Tool::Tree => icons::TREE,
            Tool::Bush => icons::TREE_EVERGREEN,
            Tool::Surface => icons::BOUNDING_BOX,
            Tool::Link => icons::LINK_SIMPLE,
            Tool::Token => icons::USER_CIRCLE_PLUS,
        }
    }
}

/// The colours the property bar offers for text, lines and shapes
/// (transparent = the theme's text colour).
pub const INKS: [Rgba; 8] = [Rgba::TRANSPARENT, Rgba::rgb(230, 80, 80), Rgba::rgb(240, 160, 60), Rgba::rgb(230, 210, 70), Rgba::rgb(90, 190, 110), Rgba::rgb(80, 160, 240), Rgba::rgb(170, 110, 230), Rgba::rgb(140, 140, 140)];

/// A token sliding to where it now is: through `pts`, from `t0` (seconds)
/// for `dur`.
struct Anim {
    pts: Vec<World>,
    t0: f64,
    dur: f64,
}

impl Anim {
    /// Where it is at time `t` (eased), and whether it is done.
    fn at(&self, t: f64) -> (World, bool) {
        let k = ((t - self.t0) / self.dur).clamp(0.0, 1.0);
        let e = k * k * (3.0 - 2.0 * k);
        let lens: Vec<f64> = self.pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
        let total: f64 = lens.iter().sum();
        let mut go = e * total;
        for (i, l) in lens.iter().enumerate() {
            if go <= *l || i + 1 == lens.len() {
                let f = if *l > 0.0 { (go / l).min(1.0) } else { 1.0 };
                let (a, b) = (self.pts[i], self.pts[i + 1]);
                return ([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f], k >= 1.0);
            }
            go -= l;
        }
        (*self.pts.last().expect("points"), true)
    }
}

/// A token's walk (metres a combat turn; its run is twice that) and how
/// far it has moved in the scene's turn.
fn token_reach(scene: &Scene, o: &Object, info: Option<&draw::TokenInfo>) -> Option<(f64, f64)> {
    let Kind::Token { walk, moved, moved_turn, .. } = &o.kind else { return None };
    let walk = if *walk > 0.0 { *walk as f64 } else { info.and_then(|i| i.agility).map(|a| a as f64 * 2.0)? };
    let moved = if scene.turn > 0 && *moved_turn == scene.turn { *moved as f64 } else { 0.0 };
    Some((walk, moved))
}

enum Drag {
    Pan,
    /// Moving the selection; `stops`: a token's corners on the way (the
    /// moves to each, snapped), dropped with Space.
    Move { ids: Vec<ObjectId>, start: World, now: World, stops: Vec<World> },
    Resize { handle: usize, orig: Box<Object>, now: Box<Object> },
    Marquee { start: Pos2, now: Pos2 },
    Create { tool: Tool, start: World, now: World },
    Pen { points: Vec<World> },
    Ruler { start: World, now: World },
    Sight { start: World, now: World },
    Fog { reveal: bool, start: World, now: World },
}

struct Edit {
    id: ObjectId,
    text: String,
    /// Made by this edit: an empty one is taken out again.
    new: bool,
    focused: bool,
}

/// What a frame of the canvas did.
#[derive(Default)]
pub struct Out {
    /// The commands applied to the scene, in order.
    pub applied: Vec<SceneCmd>,
    /// A message for the status bar.
    pub status: Option<(String, bool)>,
    /// The user pinged here (Alt+click).
    pub ping: Option<World>,
    /// A click (Select tool) that hit nothing: here.
    pub clicked_empty: Option<World>,
    /// A selection box was dragged (Select tool): its corners.
    pub marquee: Option<[World; 2]>,
    /// Entries to put in the campaign's library (an entry of the same id,
    /// or of the same member, is replaced).
    pub library_put: Vec<chummer_core::campaign::scene::Asset>,
    /// Entries to take out of it (ids).
    pub library_drop: Vec<u64>,
}

/// One canvas's view and editing state (the scene itself is the caller's).
pub struct Canvas {
    pub cam: Camera,
    pub tool: Tool,
    pub selection: Vec<ObjectId>,
    drag: Option<Drag>,
    editing: Option<Edit>,
    undo: Vec<Vec<SceneCmd>>,
    redo: Vec<Vec<SceneCmd>>,
    /// The view was fitted to the scene once.
    fitted: bool,
    /// The scene the undo history belongs to.
    scene: Option<chummer_core::campaign::SceneId>,
    /// A picture was pasted: ignore the text paste the same key may bring.
    pasted_at: f64,
    /// The last click on the canvas (time, place), for double-clicks.
    last_click: Option<(f64, Pos2)>,
    pub note_color: Rgba,
    pub ink: Rgba,
    /// What tokens show, by their character (member id); set by the
    /// caller each frame.
    pub token_info: std::collections::HashMap<String, draw::TokenInfo>,
    /// A measurement begun with a click: its start (the next click
    /// leaves it on the map).
    measuring: Option<World>,
    fog_tex: Option<draw::FogTexture>,
    /// Where the canvas was drawn last frame.
    pub view: Rect,
    /// Pings to show: where, how many seconds ago, who. Set by the caller.
    pub pings: Vec<(World, f64, String)>,
    /// The tools offered (else those of the scene's kind).
    pub tools: Option<&'static [Tool]>,
    /// No background of its own (the caller's underlay draws one).
    pub plain: bool,
    /// What tokens can attack with, by their character: set by the caller.
    pub token_weapons: std::collections::HashMap<String, Vec<WeaponInfo>>,
    /// A blast to place with the next Blast click (a grenade picked).
    armed: Option<chummer_core::campaign::scene::Blast>,
    /// A route being clicked out.
    route: Vec<World>,
    /// The plan step shown (0: everything).
    pub step_view: u32,
    /// What the Surface tool lays.
    pub surface: chummer_core::campaign::scene::Surface,
    /// Walk and run rings shown around this token.
    moves: Option<ObjectId>,
    /// The tool the clicked points (`route`) belong to.
    route_tool: Tool,
    /// Shift is held (tools stay after placing).
    shift: bool,
    /// The place menu (battle maps).
    pub place: place::PlaceMenu,
    /// Where the second floater (add, undo, zoom) was drawn last frame:
    /// the add menu opens out of it.
    tools2: Option<Rect>,
    /// The campaign's library (set by the caller each frame).
    pub library: Vec<chummer_core::campaign::scene::Asset>,
    /// A picture from the library, to put down this frame.
    pending_picture: Option<chummer_core::campaign::scene::Asset>,
    /// The campaign's characters the place menu offers: set by the caller.
    pub members: Vec<place::Member>,
    /// What the template tools make next (from the place menu).
    pending_kind: Option<chummer_core::campaign::scene::TemplateKind>,
    /// The token the Token tool places.
    pending_token: Option<place::TokenSpec>,
    /// Where each token was last drawn, and the moves being shown (a token
    /// whose place changed slides there, along its path).
    shown_at: std::collections::HashMap<ObjectId, World>,
    anims: std::collections::HashMap<ObjectId, Anim>,
    /// Tokens the GM wants in the encounter (the caller adds them).
    pub join_wanted: Vec<ObjectId>,
    /// The tokens a picture being chosen is for.
    picture_for: Vec<ObjectId>,
    /// Tokens to give their character's portrait (token, member): the
    /// caller has the characters.
    pub portrait_wanted: Vec<(ObjectId, String)>,
    /// Looking only (the GM viewing as the players): nothing can be changed.
    pub read_only: bool,
    /// The place menu's "Search the app…": the text typed (the caller opens
    /// the app's search).
    pub want_search: Option<String>,
}

/// A weapon a token's character has, for range rings and blasts.
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponInfo {
    pub name: String,
    /// The far end of short, medium, long and extreme, in metres (0: none).
    pub bands: [f64; 4],
    pub blast: Option<chummer_core::campaign::scene::Blast>,
}

impl WeaponInfo {
    /// From a weapon's stats: its ranges ("0-5", "6-20"...) and blast.
    pub fn of(name: &str, st: &chummer_core::items::weapon::WeaponStats) -> WeaponInfo {
        let top = |s: &str| s.rsplit('-').next().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let r = &st.ranges;
        WeaponInfo { name: name.to_owned(), bands: [top(&r.short), top(&r.medium), top(&r.long), top(&r.extreme)], blast: chummer_core::campaign::scene::Blast::parse(name, &st.damage) }
    }
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas { cam: Camera::default(), tool: Tool::Select, selection: Vec::new(), drag: None, editing: None, undo: Vec::new(), redo: Vec::new(), fitted: false, scene: None, pasted_at: -10.0, last_click: None, note_color: Rgba::TRANSPARENT, ink: Rgba::TRANSPARENT, token_info: Default::default(), measuring: None, fog_tex: None, view: Rect::NOTHING, pings: Vec::new(), tools: None, plain: false, token_weapons: Default::default(), armed: None, route: Vec::new(), step_view: 0, surface: Default::default(), moves: None, route_tool: Tool::Select, shift: false, place: Default::default(), tools2: None, library: Vec::new(), pending_picture: None, members: Vec::new(), pending_kind: None, pending_token: None, want_search: None, read_only: false, picture_for: Vec::new(), portrait_wanted: Vec::new(), shown_at: Default::default(), anims: Default::default(), join_wanted: Vec::new() }
    }
}

/// Size of things the tools make, in world units per board unit: boards
/// are in free units (a note is 220), battle scenes in metres.
pub fn unit(scene: &Scene) -> f64 {
    match scene.kind {
        SceneKind::Board => 1.0,
        SceneKind::Battle => 1.5 / 60.0,
    }
}

/// The theme text colour stands in for "transparent" (automatic) ink.
fn ink(c: Rgba, ws: &theme::WsPalette) -> Rgba {
    if c.0[3] == 0 {
        draw::rgba(ws.text)
    } else {
        c
    }
}

impl Canvas {
    /// A tool other than selecting is at work (placing, measuring, a
    /// blast to put down): the combat wheel stays away from the clicks.
    pub fn picking(&self) -> bool {
        self.tool != Tool::Select || self.armed.is_some() || self.measuring.is_some() || !self.route.is_empty()
    }

    /// Look at `at` with `zoom` on `scene` (the GM pulled the view).
    pub fn show(&mut self, scene: chummer_core::campaign::SceneId, at: World, zoom: f64) {
        if self.scene != Some(scene) {
            *self = Canvas { tool: self.tool, note_color: self.note_color, ink: self.ink, ..Canvas::default() };
            self.scene = Some(scene);
        }
        self.fitted = true;
        self.cam = Camera { center: at, zoom: zoom.clamp(camera::MIN_ZOOM, camera::MAX_ZOOM) };
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Whether a token is sliding to where it moved.
    #[cfg(test)]
    pub fn sliding(&self) -> bool {
        !self.anims.is_empty()
    }

    /// Apply `cmds` as one step (one undo), stopping at the first refused.
    fn exec_all(&mut self, scene: &mut Scene, cmds: Vec<SceneCmd>, who: Author, out: &mut Out) -> bool {
        let mut undo: Vec<SceneCmd> = Vec::new();
        for c in cmds {
            match scene.apply(&c, who) {
                Ok(u) => {
                    // Undone last first.
                    let mut u = u;
                    u.extend(undo);
                    undo = u;
                    out.applied.push(c);
                }
                Err(e) => {
                    out.status = Some((e.to_string(), true));
                    break;
                }
            }
        }
        if undo.is_empty() {
            return false;
        }
        self.undo.push(undo);
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Apply `cmd`, remembering how to undo it.
    fn exec(&mut self, scene: &mut Scene, mut cmd: SceneCmd, who: Author, out: &mut Out) -> bool {
        if let SceneCmd::Add { object, .. } = &mut cmd {
            stamp(object, who);
        }
        match scene.apply(&cmd, who) {
            Ok(undo) => {
                self.undo.push(undo);
                if self.undo.len() > 500 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                out.applied.push(cmd);
                true
            }
            Err(e) => {
                out.status = Some((e.to_string(), true));
                false
            }
        }
    }

    /// Apply one history step; returns its opposite.
    fn replay(scene: &mut Scene, cmds: Vec<SceneCmd>, who: Author, out: &mut Out) -> Option<Vec<SceneCmd>> {
        let mut back = Vec::new();
        for c in cmds {
            match scene.apply(&c, who) {
                Ok(mut u) => {
                    u.reverse();
                    back.push(u);
                    out.applied.push(c);
                }
                Err(e) => out.status = Some((e.to_string(), true)),
            }
        }
        if back.is_empty() {
            return None;
        }
        back.reverse();
        Some(back.into_iter().flatten().collect())
    }

    pub fn undo(&mut self, scene: &mut Scene, who: Author, out: &mut Out) {
        if let Some(step) = self.undo.pop() {
            if let Some(r) = Canvas::replay(scene, step, who, out) {
                self.redo.push(r);
            }
            self.selection.retain(|id| scene.get(*id).is_some());
        }
    }

    pub fn redo(&mut self, scene: &mut Scene, who: Author, out: &mut Out) {
        if let Some(step) = self.redo.pop() {
            if let Some(u) = Canvas::replay(scene, step, who, out) {
                self.undo.push(u);
            }
            self.selection.retain(|id| scene.get(*id).is_some());
        }
    }

    /// The top object at `w`, if any (`tol`: how near counts, world units).
    #[cfg(test)]
    pub fn hit(scene: &Scene, w: World, tol: f64) -> Option<ObjectId> {
        scene.drawing_order().into_iter().rev().find(|o| hits(o, w, tol)).map(|o| o.id)
    }

    /// [`Canvas::hit`], among the objects the plan step shows.
    /// The topmost object at `w` that is not locked.
    fn hit_in(&self, scene: &Scene, w: World, tol: f64) -> Option<ObjectId> {
        self.hit_any(scene, w, tol, false)
    }

    /// The topmost object at `w`; locked ones too when `locked` (Ctrl or
    /// Shift + click, a double-click: locked things do not get in the way
    /// of selecting and dragging over them).
    /// Of everything there, the smallest wins (a sign drawn inside a
    /// room, a token on a surface); the same size: the topmost.
    fn hit_any(&self, scene: &Scene, w: World, tol: f64, locked: bool) -> Option<ObjectId> {
        let mut best: Option<(f64, ObjectId)> = None;
        for o in scene.drawing_order().into_iter().rev().filter(|o| self.shows(o) && (locked || !o.locked)) {
            if hits(o, w, tol) {
                let size = hit_size(o, tol);
                if best.is_none_or(|(b, _)| size < b * 0.999) {
                    best = Some((size, o.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// Whether the plan step shown includes `o`.
    fn shows(&self, o: &Object) -> bool {
        self.step_view == 0 || o.step <= self.step_view
    }

    /// Fit the view to everything in the scene.
    pub fn fit(&mut self, scene: &Scene, view: Rect) {
        match bounds(scene.objects.iter()) {
            Some(b) => self.cam.fit(view, b, 1.0 / unit(scene) * 1.0),
            None => {
                self.cam = Camera { center: [0.0, 0.0], zoom: 1.0 / unit(scene) };
            }
        }
    }

    /// Draw the canvas into `ui`'s whole space and handle its input.
    /// `who` decides what may be changed; a player is given the players'
    /// copy of the scene.
    pub fn ui(&mut self, ui: &mut egui::Ui, scene: &mut Scene, who: Author, lang: &Language) -> Out {
        self.ui_with(ui, scene, who, lang, &mut |_, _, _| {})
    }

    /// The tools offered here.
    fn tool_list(&self, scene: &Scene) -> &'static [Tool] {
        self.tools.unwrap_or_else(|| Tool::of(scene.kind))
    }

    /// [`Canvas::ui`], with `underlay` drawing under the objects (a city
    /// map): given the painter, the camera and the view.
    pub fn ui_with(&mut self, ui: &mut egui::Ui, scene: &mut Scene, who: Author, lang: &Language, underlay: &mut dyn FnMut(&egui::Painter, &Camera, Rect)) -> Out {
        let mut out = Out::default();
        if self.scene != Some(scene.id) {
            // Another scene: its own history and view.
            *self = Canvas { tool: self.tool, note_color: self.note_color, ink: self.ink, tools: self.tools, plain: self.plain, ..Canvas::default() };
            self.scene = Some(scene.id);
        }
        let ws = theme::ws(ui);
        let view = ui.available_rect_before_wrap();
        self.view = view;
        let id = ui.id().with("canvas");
        let resp = ui.interact(view, id, Sense::click_and_drag());
        if !self.fitted {
            self.fit(scene, view);
            self.fitted = true;
        }
        let images = Images::of(ui.ctx());
        let mut images = images.lock().expect("images");
        images.poll(ui.ctx());
        let u = unit(scene);
        // A battle map's square, for the measurements.
        let sq = (scene.kind == SceneKind::Battle && scene.grid.size > 0.0).then_some(scene.grid.size);
        if self.tool != Tool::Ruler {
            self.measuring = None;
        }
        self.shift = ui.input(|i| i.modifiers.shift);
        // Points clicked out with another tool are dropped, and what the
        // place menu chose for it.
        if self.tool != self.route_tool {
            self.route.clear();
            if !matches!(self.tool, Tool::Blast | Tool::Cone | Tool::Strip) {
                self.pending_kind = None;
            }
            if self.tool != Tool::Token {
                self.pending_token = None;
            }
            self.route_tool = self.tool;
        }
        // A player: where they may add things, or own something here.
        let editable = !self.read_only && (who.is_gm() || scene.may_add(who) || scene.objects.iter().any(|o| scene.may_edit(who, o)));

        // ----- input -----
        if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
            resp.request_focus();
        }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        }
        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| view.contains(*p));
        if let Some(p) = hover {
            if resp.hovered() || resp.dragged() {
                let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
                if zoom != 1.0 {
                    self.cam.zoom_at(view, p, zoom as f64);
                } else if scroll != Vec2::ZERO {
                    if ui.input(|i| i.modifiers.shift) {
                        self.cam.pan(Vec2::new(scroll.x + scroll.y, 0.0));
                    } else {
                        self.cam.zoom_at(view, p, (scroll.y as f64 * 0.0025).exp());
                        if scroll.x != 0.0 {
                            self.cam.pan(Vec2::new(scroll.x, 0.0));
                        }
                    }
                }
            }
        }
        let space = resp.has_focus() && ui.input(|i| i.key_down(Key::Space));
        let pointer = resp.interact_pointer_pos().or(hover);
        let world_at = |cam: &Camera, p: Pos2| cam.to_world(view, p);

        // Panning: the Pan tool, the middle button, or Space held.
        // (Not while moving: there Space drops a corner of the path.)
        let moving_now = matches!(self.drag, Some(Drag::Move { .. }));
        if moving_now && space && ui.input(|i| i.key_pressed(Key::Space)) {
            if let Some(Drag::Move { ids, start, now, stops }) = &mut self.drag {
                let d = move_delta(scene, ids, *start, *now);
                if stops.last() != Some(&d) && d != [0.0, 0.0] {
                    stops.push(d);
                }
            }
        }
        if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) || (resp.dragged_by(egui::PointerButton::Primary) && space && !moving_now) {
            self.cam.pan(resp.drag_delta());
            if self.drag.is_none() {
                self.drag = Some(Drag::Pan);
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) && !space && self.editing.is_none() {
            if let Some(p) = resp.interact_pointer_pos() {
                let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                let w = world_at(&self.cam, press);
                self.drag = self.start_drag(scene, view, press, w, editable, ui.input(|i| i.modifiers.shift), who);
            }
        }
        if let (Some(p), true) = (pointer, resp.dragged_by(egui::PointerButton::Primary)) {
            let w = world_at(&self.cam, p);
            let shift = ui.input(|i| i.modifiers.shift);
            let snap = scene.grid.snap && scene.kind == SceneKind::Battle;
            let grid = scene.grid.size;
            match &mut self.drag {
                Some(Drag::Move { now, .. }) => *now = w,
                Some(Drag::Resize { handle, orig, now }) => **now = resized(orig, *handle, w, shift || scene.kind == SceneKind::Battle),
                Some(Drag::Marquee { now, .. }) => *now = p,
                Some(Drag::Create { now, .. }) | Some(Drag::Ruler { now, .. }) | Some(Drag::Sight { now, .. }) | Some(Drag::Fog { now, .. }) => *now = w,
                Some(Drag::Pen { points }) => {
                    let last = *points.last().expect("starts with a point");
                    let min = 2.0 / self.cam.zoom;
                    if (w[0] - last[0]).hypot(w[1] - last[1]) >= min {
                        points.push(w);
                    }
                }
                _ => {}
            }
            let _ = (snap, grid);
        }
        if resp.drag_stopped() || (self.drag.is_some() && !ui.input(|i| i.pointer.any_down())) {
            if let Some(d) = self.drag.take() {
                self.finish_drag(scene, d, view, who, u, &ws, &mut out);
            }
        }

        // Clicks. A double-click is two on the canvas, close in time and place
        // (egui's would count a click elsewhere just before).
        let mut double = false;
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let now = ui.input(|i| i.time);
                double = self.last_click.is_some_and(|(t, q)| now - t < 0.35 && q.distance(p) < 6.0);
                self.last_click = if double { None } else { Some((now, p)) };
            }
        }
        let alt = ui.input(|i| i.modifiers.alt);
        if resp.clicked() && alt {
            if let Some(p) = resp.interact_pointer_pos() {
                out.ping = Some(world_at(&self.cam, p));
            }
        }
        if resp.clicked() && self.editing.is_none() && !double && !alt {
            if let Some(p) = resp.interact_pointer_pos() {
                let w = world_at(&self.cam, p);
                let shift = ui.input(|i| i.modifiers.shift);
                match self.tool {
                    Tool::Note | Tool::Text if editable => self.create_text(scene, w, who, u, &mut out),
                    Tool::Route if editable => self.route.push(w),
                    t if editable && t.clicks_points() => {
                        let q = snap(scene, w, ui.input(|i| i.modifiers.command));
                        self.route.push(q);
                    }
                    Tool::Token if editable => {
                        if let Some(spec) = self.pending_token.clone() {
                            let obj = token_object(scene, &spec, w);
                            let id = obj.id;
                            // A character with a portrait: its picture.
                            let kept_picture = matches!(&spec.asset, Some(chummer_core::campaign::scene::Asset { kind: chummer_core::campaign::scene::AssetKind::Token { image: Some(_), .. }, .. }));
                            if let Some((m, _)) = spec.member.as_ref().filter(|(m, _)| !kept_picture && self.token_info.get(m).is_some_and(|i| i.portrait)) {
                                self.portrait_wanted.push((id, m.clone()));
                            }
                            if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, &mut out) {
                                self.selection = vec![id];
                                self.placed();
                            }
                        }
                    }
                    Tool::Tree | Tool::Bush | Tool::Door | Tool::Window if editable => {
                        let q = snap(scene, w, ui.input(|i| i.modifiers.command));
                        let obj = place_feature(scene, self.tool, q, None);
                        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, &mut out) {
                            self.placed();
                        }
                    }
                    Tool::Ruler => match self.measuring.take() {
                        None => self.measuring = Some(w),
                        // The second click leaves the measurement on the map.
                        Some(a) if editable && self.cam.len((w[0] - a[0]).hypot(w[1] - a[1])) >= CLICK_SLOP => {
                            let c = [(a[0] + w[0]) / 2.0, (a[1] + w[1]) / 2.0];
                            let obj = Object::new(Layer::Objects, c[0], c[1], (w[0] - a[0]).abs(), (w[1] - a[1]).abs(), Kind::Measure { points: [[a[0] - c[0], a[1] - c[1]], [w[0] - c[0], w[1] - c[1]]] });
                            if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, &mut out) {
                                self.placed();
                            }
                        }
                        Some(_) => {}
                    },
                    Tool::Blast if editable && self.armed.is_some() => {
                        let b = self.armed.take().expect("armed");
                        let r = b.reach();
                        let obj = Object::new(Layer::Objects, w[0], w[1], 2.0 * r, 2.0 * r, Kind::Template { shape: chummer_core::campaign::scene::TemplateShape::Circle, points: [[0.0, 0.0], [r, 0.0]], color: Rgba::TRANSPARENT, blast: Some(b), kind: chummer_core::campaign::scene::TemplateKind::Blast, label: String::new() });
                        let id = obj.id;
                        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, &mut out) {
                            self.selection = vec![id];
                        }
                        self.placed();
                    }
                    Tool::Pin if editable => {
                        let obj = Object::new(Layer::Objects, w[0], w[1], 0.0, 0.0, Kind::Pin { label: String::new(), color: Rgba::TRANSPARENT });
                        let id = obj.id;
                        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, &mut out) {
                            self.selection = vec![id];
                            self.editing = Some(Edit { id, text: String::new(), new: true, focused: false });
                            self.placed();
                        }
                    }
                    _ => {
                        let tol = 4.0 / self.cam.zoom;
                        let modded = shift || ui.input(|i| i.modifiers.command);
                        match self.hit_any(scene, w, tol, modded) {
                            Some(h) if shift => {
                                if let Some(i) = self.selection.iter().position(|s| *s == h) {
                                    self.selection.remove(i);
                                } else {
                                    self.selection.push(h);
                                }
                            }
                            Some(h) => self.selection = vec![h],
                            None if !shift => {
                                self.selection.clear();
                                out.clicked_empty = Some(w);
                            }
                            None => {}
                        }
                    }
                }
            }
        }
        if double && self.tool.clicks_points() {
            // The double-click's first click added the last point.
            self.finish_route(scene, who, &mut out);
        } else if double && editable && self.editing.is_none() {
            if let Some(p) = resp.interact_pointer_pos() {
                let w = world_at(&self.cam, p);
                match self.hit_any(scene, w, 4.0 / self.cam.zoom, true).and_then(|h| scene.get(h)) {
                    // A locked one: selected (a plain click passes it by).
                    Some(o) if o.locked => self.selection = vec![o.id],
                    Some(o) if o.kind.text().is_some() && !matches!(o.kind, Kind::Token { .. }) && editable && who_may(scene, who, o) => {
                        self.editing = Some(Edit { id: o.id, text: o.kind.text().unwrap_or_default().to_owned(), new: false, focused: false });
                        self.selection = vec![o.id];
                    }
                    None => {
                        // Double-click on empty space: a text box there.
                        self.create_note(scene, w, who, u, &mut out);
                    }
                    _ => {}
                }
            }
        }

        // Keys.
        // Keys: the canvas has the keyboard, or the pointer is over it and
        // no text box wants the keys (after clicking a header control).
        let keyboard = resp.has_focus() || (resp.hovered() && !ui.ctx().wants_keyboard_input() && ui.memory(|m| m.focused().is_none_or(|f| f == id)));
        if keyboard && self.editing.is_none() {
            self.keys(ui, scene, view, who, u, editable, hover, &mut out);
        }
        // Pictures dropped on the canvas.
        let dropped: Vec<std::path::PathBuf> = ui.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).filter(|p| images::is_picture(p)).collect());
        if editable && !dropped.is_empty() {
            let at = hover.map_or(self.cam.center, |p| world_at(&self.cam, p));
            for (n, path) in dropped.iter().enumerate() {
                match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| images::import_file(&b)) {
                    Ok(img) => {
                        let off = n as f64 * 30.0 * u;
                        self.add_picture(scene, img, [at[0] + off, at[1] + off], who, u, &mut out);
                    }
                    Err(e) => out.status = Some((format!("{}: {e}", crate::app_io::shown_name(path)), true)),
                }
            }
        }

        // ----- paint -----
        let painter = ui.painter_at(view);
        if !self.plain {
            painter.rect_filled(view, 0.0, ws.ground);
        }
        underlay(&painter, &self.cam, view);
        match scene.kind {
            SceneKind::Board if self.plain => {}
            SceneKind::Board => draw::dots(&painter, &self.cam, view, 40.0, ws.divider),
            SceneKind::Battle if scene.grid.kind != chummer_core::campaign::scene::GridKind::None => draw::grid_lines(&painter, &self.cam, view, scene.grid.size, scene.grid.origin, grid_color(scene.grid.color, &ws)),
            SceneKind::Battle => {}
        }
        let moving: Vec<ObjectId> = match &self.drag {
            Some(Drag::Move { ids, .. }) => ids.clone(),
            _ => Vec::new(),
        };
        // Tokens whose place changed (here, by someone else, by undo)
        // slide there, along the way they went when it is known.
        let t_now = ui.input(|i| i.time);
        let mut slide: std::collections::HashMap<ObjectId, World> = Default::default();
        {
            let mut seen = std::collections::HashSet::new();
            for o in &scene.objects {
                let Kind::Token { path, .. } = &o.kind else { continue };
                seen.insert(o.id);
                let cur = [o.x, o.y];
                if let Some(prev) = self.shown_at.insert(o.id, cur) {
                    let near = |a: World, b: World| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
                    if !near(prev, cur) {
                        // The path holds the whole combat turn: its part
                        // from where the token was.
                        let from = path.iter().rposition(|q| near(*q, prev)).filter(|i| *i + 1 < path.len());
                        let pts = match from {
                            Some(i) if near(*path.last().expect("two"), cur) => path[i..].to_vec(),
                            _ => vec![prev, cur],
                        };
                        let len: f64 = pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
                        // About 10 m a second, a quarter to one and a half seconds.
                        self.anims.insert(o.id, Anim { pts, t0: t_now, dur: (len / 10.0).clamp(0.25, 1.5) });
                    }
                }
            }
            self.shown_at.retain(|id, _| seen.contains(id));
            self.anims.retain(|id, a| {
                let Some(o) = scene.get(*id) else { return false };
                let (p, done) = a.at(t_now);
                if !done {
                    slide.insert(*id, [p[0] - o.x, p[1] - o.y]);
                }
                !done
            });
            if !self.anims.is_empty() {
                ui.ctx().request_repaint();
            }
        }
        let acting_tokens: Vec<ObjectId> = scene.tracker.rows.iter().filter(|r| r.acting).filter_map(|r| r.token).collect();
        let delta = match &self.drag {
            Some(Drag::Move { ids, start, now, .. }) => move_delta(scene, ids, *start, *now),
            _ => [0.0, 0.0],
        };
        let resizing = match &self.drag {
            Some(Drag::Resize { now, .. }) => Some((**now).clone()),
            _ => None,
        };
        let editing = self.editing.as_ref().map(|e| e.id);
        {
            let mut cx = draw::Cx { painter: &painter, ctx: ui.ctx(), cam: self.cam, view, images: &mut images, ws: &ws, unit: u, grid: sq, lang };
            let order = scene.drawing_order();
            let split = order.iter().position(|o| o.layer != Layer::Map).unwrap_or(order.len());
            for (n, o) in order.iter().enumerate() {
                if n == split {
                    // The fog lies over the map, under everything else.
                    draw::fog(&cx, &mut self.fog_tex, scene, who == Author::Gm);
                }
                if !self.shows(o) {
                    continue;
                }
                let shown = resizing.as_ref().filter(|r| r.id == o.id).unwrap_or(o);
                let is_token = matches!(o.kind, Kind::Token { .. });
                // A token being dragged stays where it is (its ghost goes
                // with the pointer); a moved one slides.
                let off = if moving.contains(&o.id) && !is_token { delta } else { slide.get(&o.id).copied().unwrap_or([0.0, 0.0]) };
                let mut info = match &o.kind {
                    Kind::Token { member: Some(m), .. } => self.token_info.get(m).cloned(),
                    _ => None,
                };
                if acting_tokens.contains(&o.id) {
                    info.get_or_insert_with(Default::default).acting = true;
                }
                draw::object(&mut cx, shown, off, editing == Some(o.id), info.as_ref());
                if moving.contains(&o.id) && is_token && delta != [0.0, 0.0] {
                    // The ghost where it will land.
                    let mut ghost = (*cx.painter).clone();
                    ghost.multiply_opacity(0.55);
                    let mut gx = draw::Cx { painter: &ghost, ctx: cx.ctx, cam: cx.cam, view: cx.view, images: &mut *cx.images, ws: cx.ws, unit: cx.unit, grid: cx.grid, lang: cx.lang };
                    draw::object(&mut gx, shown, delta, false, None);
                }
                if o.step > 0 {
                    // Its plan step, in a badge at the top left.
                    let b = shown.bounds();
                    let at = self.cam.to_screen(view, [b[0] + off[0], b[1] + off[1]]) + Vec2::new(-4.0, -4.0);
                    let now = self.step_view == o.step;
                    painter.circle_filled(at, 9.0, if now { ws.primary } else { ws.chrome });
                    painter.circle_stroke(at, 9.0, Stroke::new(1.0_f32, ws.primary));
                    painter.text(at, egui::Align2::CENTER_CENTER, o.step.to_string(), egui::FontId::monospace(10.5), if now { ws.on_primary } else { ws.text });
                }
            }
            if split == order.len() {
                draw::fog(&cx, &mut self.fog_tex, scene, who == Author::Gm);
            }
        }
        // Selection and handles.
        let single = self.selection.len() == 1;
        for sid in &self.selection {
            let Some(o) = scene.get(*sid) else { continue };
            let o = resizing.as_ref().filter(|r| r.id == o.id).unwrap_or(o);
            let off = if moving.contains(&o.id) { delta } else { [0.0, 0.0] };
            let b = o.bounds();
            let r = self.cam.rect_to_screen(view, [b[0] + off[0], b[1] + off[1], b[2] + off[0], b[3] + off[1]]).expand(3.0);
            painter.rect_stroke(r, 3.0, Stroke::new(1.5_f32, ws.primary), StrokeKind::Outside);
            if o.locked {
                icons::paint(&painter, Rect::from_center_size(r.left_top() + Vec2::new(8.0, -10.0), Vec2::splat(14.0)), icons::LOCK_SIMPLE, 12.0, ws.primary);
            }
            if single && editable && !o.locked && who_may(scene, who, o) {
                // Battle maps: corners only (things keep their shape).
                for (n, h) in handles(r).into_iter().enumerate() {
                    if scene.kind == SceneKind::Battle && n % 2 == 1 {
                        continue;
                    }
                    let hr = Rect::from_center_size(h, Vec2::splat(HANDLE));
                    painter.rect(hr, 2.0, ws.chrome, Stroke::new(1.5_f32, ws.primary), StrokeKind::Middle);
                }
            }
        }
        // What a drag is making.
        match &self.drag {
            Some(Drag::Marquee { start, now }) => {
                let r = Rect::from_two_pos(*start, *now);
                painter.rect(r, 2.0, ws.primary.gamma_multiply(0.12), Stroke::new(1.0_f32, ws.primary), StrokeKind::Middle);
            }
            Some(Drag::Create { tool: Tool::Room, start, now }) => {
                let now = snap(scene, *now, false);
                let r = Rect::from_two_pos(self.cam.to_screen(view, *start), self.cam.to_screen(view, now));
                painter.rect_stroke(r, 0.0, Stroke::new(2.0_f32, ws.accent), StrokeKind::Middle);
                tactical::label(&painter, r.center_top() - Vec2::new(0.0, 6.0), egui::Align2::CENTER_BOTTOM, &format!("{} × {}", tactical::metres((now[0] - start[0]).abs()), tactical::metres((now[1] - start[1]).abs())), 12.0, ws.accent, true);
            }
            Some(Drag::Create { tool: Tool::Link, start, now }) => tactical::link(&painter, &self.cam, view, *start, *now, false),
            Some(Drag::Create { tool: t @ (Tool::Tree | Tool::Bush), start, now }) => {
                let r = (now[0] - start[0]).hypot(now[1] - start[1]).max(if *t == Tool::Bush { 1.0 } else { 2.5 });
                tactical::tree(&painter, &self.cam, view, *start, r, *t == Tool::Bush, true);
            }
            Some(Drag::Create { tool: t @ (Tool::Blast | Tool::Cone | Tool::Strip), start, now }) => {
                let shape = match t {
                    Tool::Blast => chummer_core::campaign::scene::TemplateShape::Circle,
                    Tool::Cone => chummer_core::campaign::scene::TemplateShape::Cone { angle: 45.0 },
                    _ => chummer_core::campaign::scene::TemplateShape::Line { width: scene.grid.size.max(0.5) },
                };
                let kind = self.pending_kind.filter(|k| chummer_core::campaign::scene::TemplateKind::for_shape(shape).contains(k)).unwrap_or_else(|| default_kind(shape));
                let t = tactical::TemplateDraw { kind, shape, a: *start, b: *now, color: tactical::template_color(kind, None), label: &lang.tr(kind.noun()).to_uppercase(), faint: false };
                tactical::template(&painter, &self.cam, view, &t);
            }
            Some(Drag::Create { tool, start, now }) => {
                let a = self.cam.to_screen(view, *start);
                let b = self.cam.to_screen(view, *now);
                let st = Stroke::new(2.0_f32, draw::color(ink(self.ink, &ws)));
                match tool {
                    Tool::Rect => {
                        painter.rect_stroke(Rect::from_two_pos(a, b), 2.0, st, StrokeKind::Middle);
                    }
                    Tool::Ellipse => {
                        let r = Rect::from_two_pos(a, b);
                        painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() / 2.0, st));
                    }
                    Tool::Arrow => {
                        painter.line_segment([a, b], st);
                        draw::arrow_head(&painter, a, b, 2.0, st.color);
                    }
                    _ => {}
                }
            }
            Some(Drag::Ruler { start, now }) => tactical::ruler(&painter, &self.cam, view, &[*start, *now], sq, false),
            Some(Drag::Fog { reveal, start, now }) => {
                let r = Rect::from_two_pos(self.cam.to_screen(view, *start), self.cam.to_screen(view, *now));
                let c = if *reveal { ws.success } else { ws.error };
                painter.rect(r, 2.0, c.gamma_multiply(0.15), Stroke::new(1.5_f32, c), StrokeKind::Middle);
            }
            Some(Drag::Pen { points }) => {
                let pts: Vec<Pos2> = points.iter().map(|p| self.cam.to_screen(view, *p)).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(self.cam.len(3.0 * u).max(1.5), draw::color(ink(self.ink, &ws)))));
            }
            _ => {}
        }
        // A measurement begun with a click: to the pointer, until the
        // next click leaves it on the map.
        if let (None, Some(a), Some(h)) = (&self.drag, self.measuring, hover) {
            tactical::ruler(&painter, &self.cam, view, &[a, self.cam.to_world(view, h)], sq, false);
        }
        // The route or outline being clicked out, to the pointer.
        if !self.route.is_empty() {
            let mut pts: Vec<World> = self.route.clone();
            if let Some(p) = hover {
                pts.push(snap(scene, self.cam.to_world(view, p), ui.input(|i| i.modifiers.command)));
            }
            if self.tool == Tool::Route {
                tactical::waypoints(&painter, &self.cam, view, &pts, tactical::rgb(chummer_map::style::AMBER));
            } else {
                let mut scr: Vec<Pos2> = pts.iter().map(|q| self.cam.to_screen(view, *q)).collect();
                if matches!(self.tool, Tool::Building | Tool::Surface) && scr.len() > 2 {
                    scr.push(scr[0]);
                }
                painter.extend(egui::Shape::dashed_line(&scr, Stroke::new(2.0_f32, ws.accent), 8.0, 5.0));
                for q in &scr {
                    painter.circle_filled(*q, 3.5, ws.accent);
                }
                // Each side's length while drawing.
                tactical::ruler(&painter, &self.cam, view, &pts[pts.len().saturating_sub(2)..], sq, true);
            }
        }
        // The map data's credit, in the corner, for everyone.
        if !scene.credit.is_empty() {
            let at = view.right_bottom() - Vec2::new(8.0, 6.0);
            tactical::label(&painter, at, egui::Align2::RIGHT_BOTTOM, &scene.credit, 10.5, ws.muted, false);
        }
        // The token about to be placed, under the pointer.
        if let (Tool::Token, Some(spec), Some(hp)) = (self.tool, &self.pending_token, hover) {
            let o = token_object(scene, spec, self.cam.to_world(view, hp));
            let cell = self.cam.len(o.w) / 0.92;
            tactical::symbol(&painter, self.cam.to_screen(view, [o.x, o.y]), cell, spec.side, spec.domain, spec.icon, spec.member.as_ref().map_or("", |m| m.1.as_str()), true);
        }
        // Line of sight while dragging.
        if let Some(Drag::Sight { start, now }) = &self.drag {
            tactical::sight(&painter, &self.cam, view, *start, *now, tactical::sight_blocked(scene, *start, *now));
        }
        // Moving a token: where it came from, the path, how far, and its
        // walk and run rings round where it started.
        if let Some(Drag::Move { ids, start, now, stops }) = &self.drag {
            if let Some(o) = ids.iter().filter_map(|id| scene.get(*id)).find(|o| matches!(o.kind, Kind::Token { .. })) {
                let d = move_delta(scene, ids, *start, *now);
                let mut pts = vec![[o.x, o.y]];
                pts.extend(stops.iter().chain(std::iter::once(&d)).map(|s| [o.x + s[0], o.y + s[1]]));
                let info = match &o.kind {
                    Kind::Token { member: Some(m), .. } => self.token_info.get(m),
                    _ => None,
                };
                let reach = token_reach(scene, o, info);
                if let Some((walk, moved)) = reach {
                    tactical::movement(&painter, &self.cam, view, [o.x, o.y], walk, moved);
                }
                if d != [0.0, 0.0] || !stops.is_empty() {
                    tactical::move_path(&painter, &self.cam, view, &pts, self.cam.len(o.w.max(o.h)) / 2.0, reach);
                }
            }
        }
        // Walk and run rings round a token (its Agility × 2 and × 4).
        if let Some(tid) = self.moves.filter(|_| !matches!(self.drag, Some(Drag::Move { .. }))) {
            match scene.get(tid).and_then(|o| {
                let info = match &o.kind {
                    Kind::Token { member: Some(m), .. } => self.token_info.get(m),
                    _ => None,
                };
                token_reach(scene, o, info).map(|r| ([o.x, o.y], r))
            }) {
                Some((c, (walk, moved))) => tactical::movement(&painter, &self.cam, view, c, walk, moved),
                None => self.moves = None,
            }
        }
        // Pings: rings that grow and fade, and who.
        let mut live = false;
        for (w, age, who) in &self.pings {
            if *age > 2.5 {
                continue;
            }
            live = true;
            let at = self.cam.to_screen(view, *w);
            let col = Color32::from_rgb(255, 200, 60);
            for k in 0..3 {
                let t = ((*age as f32) * 1.2 - k as f32 * 0.25).clamp(0.0, 1.0);
                if t > 0.0 {
                    painter.circle_stroke(at, 6.0 + t * 44.0, Stroke::new(3.0 * (1.0 - t), col.gamma_multiply(1.0 - t)));
                }
            }
            painter.circle_filled(at, 5.0, col);
            if !who.is_empty() {
                let g = draw::galley(&painter, who, 12.0, Color32::WHITE, 200.0);
                let p = draw::keep_in(view, at + Vec2::new(10.0, 8.0), g.size(), 4.0);
                painter.rect_filled(Rect::from_min_size(p, g.size()).expand(3.0), 3.0, Color32::from_black_alpha(170));
                painter.galley(p, g, Color32::WHITE);
            }
        }
        if live {
            ui.ctx().request_repaint();
        }
        drop(images);

        // ----- text editing -----
        if self.edit_text(ui, scene, view, who, u, &mut out) {
            // Back to the canvas, so its keys work at once.
            ui.memory_mut(|m| m.request_focus(id));
        }

        // ----- the floating bars -----
        self.toolbar(ui, view, scene, who, editable, u, lang, &mut out);
        // Shift+A: the add menu, whatever has the keys but a text box (no
        // click on the map first).
        // (Any focused widget "wants the keys" in egui, the map too: only a
        // text box in focus keeps Shift+A as a capital A.)
        let typing = ui.ctx().memory(|m| m.focused()).is_some_and(|f| egui::TextEdit::load_state(ui.ctx(), f).is_some());
        if editable && scene.kind == SceneKind::Battle && !typing && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::A)) {
            if self.place.open {
                self.place.open = false;
            } else {
                self.place.show();
            }
        }
        // Shift+R: the selected tokens turned a quarter (as Shift+A, no
        // click on the map first).
        if editable && scene.kind == SceneKind::Battle && !typing && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::R)) {
            let cmds: Vec<SceneCmd> = self.selection.iter().filter_map(|id| scene.get(*id)).filter(|o| matches!(o.kind, Kind::Token { .. }) && !o.locked && who_may(scene, who, o)).map(|o| SceneCmd::Replace { object: turned(scene, o) }).collect();
            if !cmds.is_empty() {
                self.exec_all(scene, cmds, who, &mut out);
            }
        }
        if editable {
            let members = self.members.clone();
            // Out of the right side of the second floater.
            let at = self.tools2.map(|r| egui::pos2(r.right() + 6.0, r.top()));
            let library = self.library.clone();
            match self.place.ui(ui.ctx(), &members, &library, lang, at) {
                Some(place::Chosen::DropAsset(id)) => {
                    self.library.retain(|a| a.id != id);
                    out.library_drop.push(id);
                }
                Some(c) => self.chosen(c),
                None => {}
            }
            // A picture from the library: in the middle of the view.
            if let Some(a) = self.pending_picture.take() {
                if let chummer_core::campaign::scene::AssetKind::Picture { image, w, h } = a.kind {
                    let c = self.cam.center;
                    let obj = Object::new(Layer::Objects, c[0], c[1], w, h, Kind::Image { image });
                    let id = obj.id;
                    if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, &mut out) {
                        self.selection = vec![id];
                    }
                }
            }
        }
        self.zoom_bar(ui, view, scene, lang);
        if scene.kind == SceneKind::Battle && !scene.tracker.rows.is_empty() {
            self.tracker_strip(ui, view, scene, lang);
        }
        if !self.selection.is_empty() && editable && self.editing.is_none() {
            self.property_bar(ui, view, scene, who, lang, &mut out);
        }
        // A right-click while placing something cancels it (as Esc does);
        // otherwise it opens the menu.
        let placing = !self.route.is_empty() || self.measuring.is_some() || self.armed.is_some();
        if placing && resp.secondary_clicked() {
            self.route.clear();
            self.measuring = None;
            self.armed = None;
        } else if !placing {
            let menu_at = resp.interact_pointer_pos();
            resp.context_menu(|ui| self.context_menu(ui, scene, view, who, editable, u, menu_at, lang, &mut out));
        }

        // The cursor.
        if resp.hovered() {
            let icon = match (&self.drag, self.tool) {
                (Some(Drag::Pan), _) => egui::CursorIcon::Grabbing,
                (_, Tool::Select) if space => egui::CursorIcon::Grab,
                (_, Tool::Select) => match hover.map(|p| world_at(&self.cam, p)).and_then(|w| self.hit_in(scene, w, 4.0 / self.cam.zoom)) {
                    Some(_) => egui::CursorIcon::Move,
                    None => egui::CursorIcon::Default,
                },
                (_, Tool::Text) => egui::CursorIcon::Text,
                _ => egui::CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(icon);
        }
        self.selection.retain(|id| scene.get(*id).is_some());
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn start_drag(&mut self, scene: &Scene, view: Rect, press: Pos2, w: World, editable: bool, shift: bool, who: Author) -> Option<Drag> {
        match self.tool {
            Tool::Select => {
                // A handle of the one selected object.
                if self.selection.len() == 1 && editable {
                    if let Some(o) = scene.get(self.selection[0]) {
                        if !o.locked {
                            let r = self.cam.rect_to_screen(view, o.bounds()).expand(3.0);
                            let battle = scene.kind == SceneKind::Battle;
                            if let Some(h) = handles(r).iter().enumerate().position(|(n, h)| !(battle && n % 2 == 1) && Rect::from_center_size(*h, Vec2::splat(HANDLE + 4.0)).contains(press)) {
                                return Some(Drag::Resize { handle: h, orig: Box::new(o.clone()), now: Box::new(o.clone()) });
                            }
                        }
                    }
                }
                match self.hit_in(scene, w, 4.0 / self.cam.zoom) {
                    Some(h) => {
                        if !self.selection.contains(&h) {
                            if shift {
                                self.selection.push(h);
                            } else {
                                self.selection = vec![h];
                            }
                        }
                        let ids: Vec<ObjectId> = self.selection.iter().copied().filter(|id| scene.get(*id).is_some_and(|o| !o.locked && who_may(scene, who, o))).collect();
                        (editable && !ids.is_empty()).then_some(Drag::Move { ids, start: w, now: w, stops: Vec::new() })
                    }
                    None => {
                        if !shift {
                            self.selection.clear();
                        }
                        Some(Drag::Marquee { start: press, now: press })
                    }
                }
            }
            Tool::Rect | Tool::Ellipse | Tool::Arrow if editable => Some(Drag::Create { tool: self.tool, start: w, now: w }),
            Tool::Pen if editable => Some(Drag::Pen { points: vec![w] }),
            Tool::Ruler => {
                self.measuring = None;
                Some(Drag::Ruler { start: w, now: w })
            }
            Tool::Blast | Tool::Cone | Tool::Strip if editable => Some(Drag::Create { tool: self.tool, start: w, now: w }),
            Tool::Reveal | Tool::Darken => Some(Drag::Fog { reveal: self.tool == Tool::Reveal, start: w, now: w }),
            Tool::Sight => Some(Drag::Sight { start: w, now: w }),
            Tool::Room | Tool::Link | Tool::Tree | Tool::Bush if editable => Some(Drag::Create { tool: self.tool, start: snap(scene, w, false), now: w }),
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_drag(&mut self, scene: &mut Scene, d: Drag, view: Rect, who: Author, u: f64, ws: &theme::WsPalette, out: &mut Out) {
        match d {
            Drag::Pan => {}
            // A dragged measurement or sight line is a quick look: gone on release.
            Drag::Ruler { .. } | Drag::Sight { .. } => {}
            Drag::Fog { reveal, start, now } => {
                let b = [start[0].min(now[0]), start[1].min(now[1]), start[0].max(now[0]), start[1].max(now[1])];
                let cells: Vec<[i32; 2]> = scene.cells_in(b).collect();
                self.exec(scene, SceneCmd::Fog { reveal, cells }, who, out);
            }
            Drag::Move { ids, start, now, stops } => {
                let [dx, dy] = move_delta(scene, &ids, start, now);
                if self.cam.len(dx.hypot(dy)) > 0.5 && ids.iter().any(|id| scene.get(*id).is_some_and(|o| matches!(o.kind, Kind::Token { .. }))) {
                    let lead = ids.iter().filter_map(|id| scene.get(*id)).find(|o| matches!(o.kind, Kind::Token { .. })).map(|o| o.id);
                    let mut cmds = Vec::new();
                    let others: Vec<ObjectId> = ids.iter().copied().filter(|id| scene.get(*id).is_some_and(|o| !matches!(o.kind, Kind::Token { .. }))).collect();
                    if !others.is_empty() {
                        cmds.push(SceneCmd::Translate { ids: others, dx, dy });
                    }
                    for id in &ids {
                        let Some(mut o) = scene.get(*id).cloned() else { continue };
                        let from = [o.x, o.y];
                        let corners: Vec<World> = if Some(*id) == lead { stops.iter().map(|s| [from[0] + s[0], from[1] + s[1]]).collect() } else { Vec::new() };
                        let mut way = vec![from];
                        way.extend(corners);
                        way.push([from[0] + dx, from[1] + dy]);
                        let len: f64 = way.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
                        let turn = scene.turn;
                        if let Kind::Token { moved, moved_turn, path, .. } = &mut o.kind {
                            // In a fight the path is the whole combat turn's
                            // (its action plan on the map); else this move's.
                            let goes_on = turn > 0 && *moved_turn == turn && path.last().is_some_and(|l| (l[0] - from[0]).hypot(l[1] - from[1]) < 0.05);
                            if turn > 0 {
                                *moved = if *moved_turn == turn { *moved } else { 0.0 } + len as f32;
                                *moved_turn = turn;
                            }
                            if goes_on {
                                path.extend(way.into_iter().skip(1));
                                let extra = path.len().saturating_sub(64);
                                path.drain(..extra);
                            } else {
                                *path = way;
                            }
                            o.x += dx;
                            o.y += dy;
                            cmds.push(SceneCmd::Replace { object: o });
                        }
                    }
                    self.exec_all(scene, cmds, who, out);
                } else if self.cam.len(dx.hypot(dy)) > 0.5 {
                    self.exec(scene, SceneCmd::Translate { ids, dx, dy }, who, out);
                }
            }
            Drag::Resize { orig, now, .. } => {
                if orig != now {
                    self.exec(scene, SceneCmd::Replace { object: *now }, who, out);
                }
            }
            Drag::Marquee { start, now } => {
                let a = self.cam.to_world(view, start);
                let b = self.cam.to_world(view, now);
                out.marquee = Some([a, b]);
                let sel = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
                for o in scene.objects.iter().filter(|o| !o.locked) {
                    let ob = o.bounds();
                    let inside = ob[0] < sel[2] && ob[2] > sel[0] && ob[1] < sel[3] && ob[3] > sel[1];
                    if inside && !self.selection.contains(&o.id) {
                        self.selection.push(o.id);
                    }
                }
            }
            Drag::Create { tool: tool @ (Tool::Room | Tool::Link | Tool::Tree | Tool::Bush), start, now } => {
                let now = snap(scene, now, false);
                let tiny = self.cam.len((now[0] - start[0]).hypot(now[1] - start[1])) < CLICK_SLOP;
                let obj = match tool {
                    Tool::Room => {
                        let (a, b) = if tiny { (start, [start[0] + 8.0, start[1] + 6.0]) } else { (start, now) };
                        let pts = vec![[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]];
                        feature_object(Layer::Objects, &pts, |p| Kind::Building { points: p, floors: 2.0 })
                    }
                    Tool::Link => {
                        let b = if tiny { [start[0] + 10.0, start[1]] } else { now };
                        let c = [(start[0] + b[0]) / 2.0, (start[1] + b[1]) / 2.0];
                        Object::new(Layer::Objects, c[0], c[1], (b[0] - start[0]).abs(), (b[1] - start[1]).abs(), Kind::Link { points: [[start[0] - c[0], start[1] - c[1]], [b[0] - c[0], b[1] - c[1]]] })
                    }
                    _ => place_feature(scene, tool, start, (!tiny).then(|| (now[0] - start[0]).hypot(now[1] - start[1]))),
                };
                let id = obj.id;
                if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
                    self.selection = vec![id];
                    self.placed();
                }
            }
            Drag::Create { tool, start, now } => {
                let tiny = self.cam.len((now[0] - start[0]).hypot(now[1] - start[1])) < CLICK_SLOP;
                // Stored as chosen: "automatic" follows each viewer's theme.
                let ink = self.ink;
                let _ = ws;
                let obj = match tool {
                    Tool::Blast | Tool::Cone | Tool::Strip => {
                        let e = if tiny { [start[0] + 3.0, start[1]] } else { now };
                        let shape = match tool {
                            Tool::Blast => chummer_core::campaign::scene::TemplateShape::Circle,
                            Tool::Cone => chummer_core::campaign::scene::TemplateShape::Cone { angle: 45.0 },
                            _ => chummer_core::campaign::scene::TemplateShape::Line { width: scene.grid.size.max(0.5) },
                        };
                        let r = (e[0] - start[0]).hypot(e[1] - start[1]);
                        // Its box: the whole circle, or the reach.
                        let (c, w, h) = match shape {
                            chummer_core::campaign::scene::TemplateShape::Circle => (start, 2.0 * r, 2.0 * r),
                            _ => ([(start[0] + e[0]) / 2.0, (start[1] + e[1]) / 2.0], (e[0] - start[0]).abs().max(r * 0.8), (e[1] - start[1]).abs().max(r * 0.8)),
                        };
                        let mut o = Object::new(Layer::Objects, c[0], c[1], w, h, Kind::Template { shape, points: [[start[0] - c[0], start[1] - c[1]], [e[0] - c[0], e[1] - c[1]]], color: Rgba::TRANSPARENT, blast: None, kind: self.pending_kind.filter(|k| chummer_core::campaign::scene::TemplateKind::for_shape(shape).contains(k)).unwrap_or_else(|| default_kind(shape)), label: String::new() });
                        if who == Author::Gm {
                            o.layer = Layer::Objects;
                        }
                        o
                    }
                    Tool::Arrow => {
                        let (s, e) = if tiny { (start, [start[0] + 160.0 * u, start[1]]) } else { (start, now) };
                        let c = [(s[0] + e[0]) / 2.0, (s[1] + e[1]) / 2.0];
                        Object::new(Layer::Objects, c[0], c[1], (e[0] - s[0]).abs(), (e[1] - s[1]).abs(), Kind::Line { points: vec![[s[0] - c[0], s[1] - c[1]], [e[0] - c[0], e[1] - c[1]]], color: ink, width: 3.0 * u, arrow: true })
                    }
                    _ => {
                        let (a, b) = if tiny { (start, [start[0] + 160.0 * u, start[1] + 110.0 * u]) } else { (start, now) };
                        let shape = if tool == Tool::Ellipse { ShapeKind::Ellipse } else { ShapeKind::Rect };
                        Object::new(Layer::Objects, (a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (b[0] - a[0]).abs(), (b[1] - a[1]).abs(), Kind::Shape { shape, stroke: ink, fill: Rgba::TRANSPARENT, width: 3.0 * u })
                    }
                };
                let id = obj.id;
                if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
                    self.selection = vec![id];
                    self.placed();
                }
            }
            Drag::Pen { points } => {
                if points.len() < 2 {
                    return;
                }
                let b = points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
                let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                let pts = points.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect();
                let obj = Object::new(Layer::Objects, c[0], c[1], b[2] - b[0], b[3] - b[1], Kind::Line { points: pts, color: self.ink, width: 3.0 * u, arrow: false });
                self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out);
            }
        }
    }

    /// The selection box being dragged, in the world.
    pub fn marquee_world(&self) -> Option<[World; 2]> {
        match &self.drag {
            Some(Drag::Marquee { start, now }) => Some([self.cam.to_world(self.view, *start), self.cam.to_world(self.view, *now)]),
            _ => None,
        }
    }

    /// Something was placed: back to Select, unless Shift is held (to place
    /// another).
    fn placed(&mut self) {
        if !self.shift {
            self.tool = Tool::Select;
            self.pending_kind = None;
            self.pending_token = None;
        }
    }

    /// Act on what the place menu chose.
    fn chosen(&mut self, c: place::Chosen) {
        use place::Chosen;
        self.measuring = None;
        self.route.clear();
        match c {
            Chosen::Tool(t) => self.tool = t,
            Chosen::Template(t, k) => {
                self.tool = t;
                self.pending_kind = Some(k);
            }
            Chosen::Token(spec) => {
                self.tool = Tool::Token;
                self.pending_token = Some(spec);
            }
            Chosen::Surface(sf) => {
                self.surface = sf;
                self.tool = Tool::Surface;
            }
            Chosen::SearchApp(q) => self.want_search = Some(q),
            Chosen::Picture(a) => self.pending_picture = Some(a),
            Chosen::DropAsset(_) => {}
        }
        // The tool's own change does not drop what was just chosen.
        self.route_tool = self.tool;
    }

    /// The next Blast click places `b` (tests: a grenade picked elsewhere).
    #[cfg(test)]
    pub fn arm(&mut self, b: chummer_core::campaign::scene::Blast) {
        self.armed = Some(b);
        self.tool = Tool::Blast;
    }


    /// The clicked points become a route, a building, a wall, a fence, a
    /// hedge or a surface (by the tool).
    fn finish_route(&mut self, scene: &mut Scene, who: Author, out: &mut Out) {
        use chummer_core::campaign::scene::BarrierKind;
        let mut pts = std::mem::take(&mut self.route);
        // A double-click adds its point twice.
        pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6);
        let need = if matches!(self.tool, Tool::Building | Tool::Surface) { 3 } else { 2 };
        if pts.len() < need {
            return;
        }
        let surface = self.surface;
        let obj = match self.tool {
            Tool::Building => feature_object(Layer::Objects, &pts, |p| Kind::Building { points: p, floors: 2.0 }),
            Tool::Surface => {
                let mut o = feature_object(Layer::Map, &pts, |p| Kind::Area { points: p, surface });
                o.layer = Layer::Map;
                o
            }
            Tool::Wall => feature_object(Layer::Objects, &pts, |p| Kind::Barrier { points: p, kind: BarrierKind::Wall, thick: 0.3, material: None }),
            Tool::Fence => feature_object(Layer::Objects, &pts, |p| Kind::Barrier { points: p, kind: BarrierKind::Fence, thick: 0.1, material: None }),
            Tool::Hedge => feature_object(Layer::Objects, &pts, |p| Kind::Barrier { points: p, kind: BarrierKind::Hedge, thick: 1.2, material: None }),
            _ => feature_object(Layer::Objects, &pts, |p| Kind::Path { points: p, color: Rgba::TRANSPARENT }),
        };
        let id = obj.id;
        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
            self.selection = vec![id];
        }
        self.placed();
    }

    fn create_note(&mut self, scene: &mut Scene, w: World, who: Author, u: f64, out: &mut Out) {
        let obj = Object::new(Layer::Objects, w[0], w[1], 260.0 * u, 120.0 * u, Kind::Note { text: String::new(), color: self.note_color });
        let id = obj.id;
        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
            self.selection = vec![id];
            self.editing = Some(Edit { id, text: String::new(), new: true, focused: false });
            self.placed();
        }
    }

    fn create_text(&mut self, scene: &mut Scene, w: World, who: Author, u: f64, out: &mut Out) {
        if self.tool == Tool::Note {
            return self.create_note(scene, w, who, u, out);
        }
        let size = 24.0 * u;
        let obj = Object::new(Layer::Objects, w[0] + 150.0 * u, w[1], 300.0 * u, size * 1.4, Kind::Text { text: String::new(), size, color: self.ink });
        let id = obj.id;
        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
            self.selection = vec![id];
            self.editing = Some(Edit { id, text: String::new(), new: true, focused: false });
            self.placed();
        }
    }

    fn add_picture(&mut self, scene: &mut Scene, img: chummer_core::blob::BlobRef, at: World, who: Author, u: f64, out: &mut Out) {
        // At most 600 units on its longer side to start with.
        let long = (img.width.max(img.height).max(1)) as f64;
        let s = (600.0 * u / long).min(u.max(1.0e-9) * 1.0);
        let (w, h) = (img.width.max(1) as f64 * s, img.height.max(1) as f64 * s);
        let obj = Object::new(Layer::Objects, at[0], at[1], w, h, Kind::Image { image: img });
        let id = obj.id;
        if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
            self.selection = vec![id];
        }
    }

    /// Paste: objects copied from a board, a picture, or text as a note.
    #[allow(clippy::too_many_arguments)]
    fn paste(&mut self, scene: &mut Scene, text: Option<&str>, at: World, who: Author, u: f64, out: &mut Out, now: f64) {
        if let Some(t) = text {
            if let Some(json) = t.strip_prefix(CLIP_MARK) {
                if let Ok(mut objs) = serde_json::from_str::<Vec<Object>>(json) {
                    let b = bounds(objs.iter()).unwrap_or([0.0; 4]);
                    let (dx, dy) = (at[0] - (b[0] + b[2]) / 2.0, at[1] - (b[1] + b[3]) / 2.0);
                    self.selection.clear();
                    let mut step = Vec::new();
                    for o in &mut objs {
                        o.id = ObjectId::random();
                        o.x += dx;
                        o.y += dy;
                        stamp(o, who);
                        if who.is_player() {
                            o.hidden = false;
                            o.locked = false;
                            if o.layer == Layer::Gm {
                                o.layer = Layer::Objects;
                            }
                        }
                        if let Ok(undo) = scene.apply(&SceneCmd::Add { object: o.clone(), index: None }, who) {
                            step.extend(undo);
                            out.applied.push(SceneCmd::Add { object: o.clone(), index: None });
                            self.selection.push(o.id);
                        }
                    }
                    if !step.is_empty() {
                        self.undo.push(step);
                        self.redo.clear();
                    }
                    return;
                }
            }
        }
        if now - self.pasted_at < 0.6 {
            return;
        }
        match images::paste_from_clipboard() {
            Some(Ok(img)) => {
                self.pasted_at = now;
                self.add_picture(scene, img, at, who, u, out);
            }
            Some(Err(e)) => out.status = Some((e, true)),
            None => {
                if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                    let mut obj = Object::new(Layer::Objects, at[0], at[1], 260.0 * u, 120.0 * u, Kind::Note { text: t.to_owned(), color: self.note_color });
                    obj.h = obj.h.max(note_height(t, obj.w, u));
                    let id = obj.id;
                    if self.exec(scene, SceneCmd::Add { object: obj, index: None }, who, out) {
                        self.selection = vec![id];
                    }
                }
            }
        }
    }

    fn copy(&self, ui: &egui::Ui, scene: &Scene) {
        let objs: Vec<&Object> = scene.objects.iter().filter(|o| self.selection.contains(&o.id)).collect();
        if !objs.is_empty() {
            ui.ctx().copy_text(format!("{CLIP_MARK}{}", serde_json::to_string(&objs).unwrap_or_default()));
        }
    }

    fn remove_selection(&mut self, scene: &mut Scene, who: Author, out: &mut Out) {
        let ids: Vec<ObjectId> = self.selection.iter().copied().filter(|id| scene.get(*id).is_some_and(|o| who_may(scene, who, o) && (who.is_gm() || !o.locked))).collect();
        if !ids.is_empty() && self.exec(scene, SceneCmd::Remove { ids }, who, out) {
            self.selection.clear();
        }
    }

    fn duplicate(&mut self, scene: &mut Scene, who: Author, u: f64, out: &mut Out) {
        let objs: Vec<Object> = scene.objects.iter().filter(|o| self.selection.contains(&o.id)).cloned().collect();
        let mut step = Vec::new();
        let mut sel = Vec::new();
        for mut o in objs {
            o.id = ObjectId::random();
            o.x += 24.0 * u;
            o.y += 24.0 * u;
            stamp(&mut o, who);
            let cmd = SceneCmd::Add { object: o.clone(), index: None };
            if let Ok(undo) = scene.apply(&cmd, who) {
                step.extend(undo);
                out.applied.push(cmd);
                sel.push(o.id);
            }
        }
        if !step.is_empty() {
            self.undo.push(step);
            self.redo.clear();
            self.selection = sel;
        }
    }

    /// Hide the selection from the players, or show it to them (one undo
    /// step).
    fn set_hidden(&mut self, scene: &mut Scene, hidden: bool, who: Author, out: &mut Out) {
        let mut step = Vec::new();
        for id in self.selection.clone() {
            let Some(mut o) = scene.get(id).cloned() else { continue };
            if o.hidden == hidden {
                continue;
            }
            o.hidden = hidden;
            let cmd = SceneCmd::Replace { object: o };
            if let Ok(undo) = scene.apply(&cmd, who) {
                step.extend(undo);
                out.applied.push(cmd);
            }
        }
        if !step.is_empty() {
            self.undo.push(step);
            self.redo.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn keys(&mut self, ui: &egui::Ui, scene: &mut Scene, view: Rect, who: Author, u: f64, editable: bool, hover: Option<Pos2>, out: &mut Out) {
        let (events, mods, now) = ui.input(|i| (i.events.clone(), i.modifiers, i.time));
        let at = hover.map_or(self.cam.center, |p| self.cam.to_world(view, p));
        for e in events {
            match e {
                egui::Event::Copy => self.copy(ui, scene),
                egui::Event::Cut if editable => {
                    self.copy(ui, scene);
                    self.remove_selection(scene, who, out);
                }
                egui::Event::Paste(t) if editable => self.paste(scene, Some(&t), at, who, u, out, now),
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    let cmd = modifiers.command;
                    match key {
                        // Shift+Insert (Omarchy's Super+V): a picture, if the clipboard has one.
                        Key::Insert if modifiers.shift && editable => self.paste(scene, None, at, who, u, out, now),
                        Key::Z if cmd && modifiers.shift => self.redo(scene, who, out),
                        Key::Z if cmd => self.undo(scene, who, out),
                        Key::Y if cmd => self.redo(scene, who, out),
                        Key::A if cmd => self.selection = scene.objects.iter().map(|o| o.id).collect(),
                        Key::D if cmd && editable => self.duplicate(scene, who, u, out),
                        Key::H if cmd && who == Author::Gm && !self.selection.is_empty() => {
                            let hidden = self.selection.iter().filter_map(|id| scene.get(*id)).all(|o| o.hidden);
                            self.set_hidden(scene, !hidden, who, out);
                        }
                        Key::Delete | Key::Backspace if editable => self.remove_selection(scene, who, out),
                        Key::Escape if !self.route.is_empty() || self.armed.is_some() || self.measuring.is_some() => {
                            self.route.clear();
                            self.armed = None;
                            self.measuring = None;
                        }
                        Key::Escape => {
                            if self.drag.take().is_none() {
                                if self.selection.is_empty() {
                                    self.tool = Tool::Select;
                                }
                                self.selection.clear();
                            }
                        }
                        Key::Enter if !self.route.is_empty() => self.finish_route(scene, who, out),
                        Key::Enter if self.selection.len() == 1 && editable => {
                            if let Some(o) = scene.get(self.selection[0]) {
                                if matches!(o.kind, Kind::Note { .. } | Kind::Text { .. }) {
                                    self.editing = Some(Edit { id: o.id, text: o.kind.text().unwrap_or_default().to_owned(), new: false, focused: false });
                                }
                            }
                        }
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if editable && !self.selection.is_empty() => {
                            let step = if modifiers.shift { 10.0 } else { 1.0 } * u;
                            let (dx, dy) = match key {
                                Key::ArrowLeft => (-step, 0.0),
                                Key::ArrowRight => (step, 0.0),
                                Key::ArrowUp => (0.0, -step),
                                _ => (0.0, step),
                            };
                            let ids: Vec<ObjectId> = self.selection.iter().copied().filter(|id| scene.get(*id).is_some_and(|o| !o.locked && who_may(scene, who, o))).collect();
                            if !ids.is_empty() {
                                self.exec(scene, SceneCmd::Translate { ids, dx, dy }, who, out);
                            }
                        }
                        Key::Num1 if modifiers.shift => self.fit(scene, view),
                        Key::Plus | Key::Equals if !cmd => self.cam.zoom_at(view, view.center(), 1.25),
                        Key::Minus if !cmd => self.cam.zoom_at(view, view.center(), 0.8),
                        k if !cmd && !mods.alt && !modifiers.shift => {
                            if let Some(&t) = self.tool_list(scene).iter().find(|t| t.key() == k) {
                                if (editable || t.reads_only()) && (!t.gm_only() || who == Author::Gm) {
                                    self.tool = t;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    /// The text box of the note or text being written; true when writing ended.
    fn edit_text(&mut self, ui: &mut egui::Ui, scene: &mut Scene, view: Rect, who: Author, u: f64, out: &mut Out) -> bool {
        let Some(ed) = &mut self.editing else { return false };
        let Some(o) = scene.get(ed.id).cloned() else {
            self.editing = None;
            return true;
        };
        let ws = theme::ws(ui);
        if matches!(o.kind, Kind::Pin { .. }) {
            // A pin's label: one line beside its marker.
            let at = self.cam.to_screen(view, [o.x, o.y]) + Vec2::new(10.0, -26.0);
            let tid = egui::Id::new(("canvas_edit", o.id.0));
            let mut done = false;
            egui::Area::new(egui::Id::new(("canvas_edit_area", o.id.0))).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
                let resp = ui.add(egui::TextEdit::singleline(&mut ed.text).id(tid).desired_width(200.0).hint_text("Name the place"));
                if !ed.focused {
                    resp.request_focus();
                    ed.focused = true;
                } else if resp.lost_focus() {
                    done = true;
                }
            });
            if !done {
                return false;
            }
            let ed = self.editing.take().expect("editing");
            let mut changed = o.clone();
            if let Kind::Pin { label, .. } = &mut changed.kind {
                *label = ed.text.trim().to_owned();
            }
            if ed.new {
                if scene.apply(&SceneCmd::Replace { object: changed.clone() }, who).is_ok() {
                    out.applied.push(SceneCmd::Replace { object: changed });
                }
            } else if changed != o {
                self.exec(scene, SceneCmd::Replace { object: changed }, who, out);
            }
            return true;
        }
        let (size, pad, color) = match &o.kind {
            Kind::Note { .. } => (draw::NOTE_TEXT * u, draw::NOTE_PAD * u, Color32::from_gray(30)),
            Kind::Text { size, color, .. } => (*size, 0.0, draw::color(ink(*color, &ws))),
            _ => {
                self.editing = None;
                return true;
            }
        };
        let r = self.cam.rect_to_screen(view, o.bounds()).shrink(self.cam.len(pad));
        let px = self.cam.len(size).clamp(6.0, 200.0);
        let tid = egui::Id::new(("canvas_edit", o.id.0));
        let mut done = false;
        egui::Area::new(egui::Id::new(("canvas_edit_area", o.id.0))).order(egui::Order::Foreground).fixed_pos(r.min).show(ui.ctx(), |ui| {
            ui.set_width(r.width().max(40.0));
            let te = egui::TextEdit::multiline(&mut ed.text).id(tid).frame(false).font(egui::FontId::proportional(px)).text_color(color).desired_width(r.width().max(40.0)).desired_rows(1).background_color(Color32::TRANSPARENT);
            let resp = ui.add(te);
            if !ed.focused {
                resp.request_focus();
                ed.focused = true;
            } else if resp.lost_focus() {
                done = true;
            }
            if ui.input(|i| i.key_pressed(Key::Escape) || (i.modifiers.command && i.key_pressed(Key::Enter))) {
                done = true;
            }
        });
        if !done {
            return false;
        }
        let ed = self.editing.take().expect("editing");
        let text = ed.text.trim_end().to_owned();
        if text.is_empty() && ed.new {
            // Nothing written: no note. Its making and removal undo together.
            if scene.apply(&SceneCmd::Remove { ids: vec![o.id] }, who).is_ok() {
                out.applied.push(SceneCmd::Remove { ids: vec![o.id] });
                self.undo.pop();
            }
            self.selection.clear();
            return true;
        }
        if o.kind.text() == Some(text.as_str()) {
            return true;
        }
        let mut changed = o.clone();
        match &mut changed.kind {
            Kind::Note { text: t, .. } => {
                *t = text.clone();
                // A note grows to show its text.
                let need = note_height(&text, changed.w, u);
                if need > changed.h {
                    changed.y += (need - changed.h) / 2.0;
                    changed.h = need;
                }
            }
            Kind::Text { text: t, size, .. } => {
                *t = text.clone();
                let g = draw::galley(ui.painter(), &text, *size as f32 / u as f32, Color32::WHITE, (changed.w / u) as f32);
                let h = g.size().y as f64 * u;
                changed.y += (h - changed.h) / 2.0;
                changed.h = h.max(*size);
            }
            _ => {}
        }
        if ed.new {
            // Made and written in one step for undo.
            if scene.apply(&SceneCmd::Replace { object: changed.clone() }, who).is_ok() {
                out.applied.push(SceneCmd::Replace { object: changed });
            }
        } else {
            self.exec(scene, SceneCmd::Replace { object: changed }, who, out);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn toolbar(&mut self, ui: &mut egui::Ui, view: Rect, scene: &mut Scene, who: Author, editable: bool, u: f64, lang: &Language, out: &mut Out) {
        let ws = theme::ws(ui);
        let at = view.left_top() + Vec2::new(12.0, 12.0);
        let mut undo: Option<bool> = None;
        egui::Area::new(ui.id().with("canvas_tools")).order(egui::Order::Middle).fixed_pos(at).show(ui.ctx(), |ui| {
            widgets::card(&ws, None).inner_margin(egui::Margin::same(5)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                ui.vertical(|ui| {
                    for &t in self.tool_list(scene) {
                        if (!editable && !t.reads_only()) || (t.gm_only() && who != Author::Gm) {
                            continue;
                        }
                        let on = self.tool == t;
                        let tip = format!("{} ({})", lang.tr(t.label()), t.key().name());
                        if tool_button(ui, t.icon(), on).on_hover_text(tip).clicked() {
                            self.tool = t;
                        }
                    }
                });
            });
        });
        // Under the tools: adding things, undo, and the view (zoom); Add
        // (Shift+A) opens the add menu out of its right side.
        let tools_rect = ui.ctx().memory(|m| m.area_rect(ui.id().with("canvas_tools")));
        let at2 = tools_rect.map_or(at + Vec2::new(0.0, 330.0), |r| r.left_bottom() + Vec2::new(0.0, 8.0));
        let mut zoom: Option<f64> = None;
        let mut fit = false;
        let mut quick: Option<&str> = None;
        let r = egui::Area::new(ui.id().with("canvas_tools2")).order(egui::Order::Middle).fixed_pos(at2).show(ui.ctx(), |ui| {
            widgets::card(&ws, None).inner_margin(egui::Margin::same(5)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                ui.vertical(|ui| {
                    if editable {
                        if scene.kind == SceneKind::Battle {
                            if tool_button(ui, icons::PLUS, self.place.open).on_hover_text(lang.tr("Add: a token, a tree, a building, a blast… (Shift+A)")).clicked() {
                                quick = Some("");
                            }
                            if tool_button(ui, icons::USER_CIRCLE, false).on_hover_text(lang.tr("Add a token")).clicked() {
                                quick = Some("token ");
                            }
                            if tool_button(ui, icons::CIRCLE_DASHED, false).on_hover_text(lang.tr("Add a blast")).clicked() {
                                quick = Some("blast ");
                            }
                        }
                        if tool_button(ui, icons::IMAGE, false).on_hover_text(lang.tr("Add a picture (or paste one, or drop files here)")).clicked() {
                            crate::bg::dialog(ui.ctx(), "canvas:picture", || rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]).pick_files());
                        }
                        ui.add_space(4.0);
                        let (can_undo, can_redo) = (self.can_undo(), self.can_redo());
                        if ui.add_enabled_ui(can_undo, |ui| tool_button(ui, icons::ARROW_COUNTER_CLOCKWISE, false)).inner.on_hover_text(format!("{} (Ctrl+Z)", lang.tr("Undo"))).clicked() {
                            undo = Some(true);
                        }
                        if ui.add_enabled_ui(can_redo, |ui| tool_button(ui, icons::ARROW_CLOCKWISE, false)).inner.on_hover_text(format!("{} (Ctrl+Shift+Z)", lang.tr("Redo"))).clicked() {
                            undo = Some(false);
                        }
                        ui.add_space(4.0);
                    }
                    if tool_button(ui, icons::MAGNIFYING_GLASS_PLUS, false).on_hover_text(lang.tr("Zoom in")).clicked() {
                        zoom = Some(1.25);
                    }
                    let pct = (self.cam.zoom * unit(scene) * 100.0).round();
                    if ui.add(egui::Button::new(widgets::mono(format!("{pct}%"), 10.5, ws.muted)).frame(false).min_size(egui::vec2(28.0, 22.0))).on_hover_text(lang.tr("Actual size")).clicked() {
                        zoom = Some(1.0 / unit(scene) / self.cam.zoom);
                    }
                    if tool_button(ui, icons::MAGNIFYING_GLASS_MINUS, false).on_hover_text(lang.tr("Zoom out")).clicked() {
                        zoom = Some(0.8);
                    }
                    if tool_button(ui, icons::CORNERS_OUT, false).on_hover_text(format!("{} (Shift+1)", lang.tr("Show everything"))).clicked() {
                        fit = true;
                    }
                });
            });
        });
        self.tools2 = Some(r.response.rect);
        if let Some(f) = zoom {
            self.cam.zoom_at(view, view.center(), f);
        }
        if fit {
            self.fit(scene, view);
        }
        match quick {
            Some("") if self.place.open => self.place.open = false,
            Some(q) => self.place.show_with(q),
            None => {}
        }
        match undo {
            Some(true) => self.undo(scene, who, out),
            Some(false) => self.redo(scene, who, out),
            None => {}
        }
        // A token's picture, chosen: theirs, shown in a circle unless a
        // square was chosen.
        if let Some(Some(file)) = crate::bg::take::<Option<std::path::PathBuf>>("canvas:token-picture") {
            match std::fs::read(&file).map_err(|e| e.to_string()).and_then(|b| images::import_file(&b)) {
                Ok(img) => {
                    for id in std::mem::take(&mut self.picture_for) {
                        if let Some(mut o) = scene.get(id).cloned() {
                            if let Kind::Token { image, look, .. } = &mut o.kind {
                                *image = Some(img.clone());
                                if *look == chummer_core::campaign::scene::TokenLook::Symbol {
                                    *look = chummer_core::campaign::scene::TokenLook::Round;
                                }
                            }
                            self.exec(scene, SceneCmd::Replace { object: o }, who, out);
                        }
                    }
                }
                Err(e) => out.status = Some((e, true)),
            }
        }
        if let Some(Some(files)) = crate::bg::take::<Option<Vec<std::path::PathBuf>>>("canvas:picture") {
            for (n, f) in files.iter().enumerate() {
                match std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| images::import_file(&b)) {
                    Ok(img) => {
                        let off = n as f64 * 30.0 * u;
                        let c = self.cam.center;
                        self.add_picture(scene, img, [c[0] + off, c[1] + off], who, u, out);
                    }
                    Err(e) => out.status = Some((e, true)),
                }
            }
        }
    }

    /// The fight's initiative order along the bottom of a battle map: who
    /// acts now, who has acted; a click shows that token.
    fn tracker_strip(&mut self, ui: &mut egui::Ui, view: Rect, scene: &Scene, lang: &Language) {
        let ws = theme::ws(ui);
        let t = &scene.tracker;
        // Along the bottom: the selection's bar is along the top.
        let at = egui::pos2(view.center().x, view.bottom() - 12.0);
        egui::Area::new(ui.id().with("canvas_tracker")).order(egui::Order::Middle).pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(at).show(ui.ctx(), |ui| {
            widgets::card(&ws, None).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.set_max_width(view.width() - 140.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let head = if t.round == 0 { lang.tr("Not rolled yet") } else if t.pass > 1 { lang.tr_fmt("Turn {0} · pass {1}", &[&t.round, &t.pass]) } else { lang.tr_fmt("Turn {0}", &[&t.round]) };
                    ui.label(RichText::new(head).size(11.5).color(ws.muted));
                    ui.add_space(4.0);
                    for r in &t.rows {
                        let (fill, text) = if r.acting { (ws.accent, ws.on_primary) } else { (ws.well, if r.acted { ws.muted } else { ws.text }) };
                        let name: String = r.name.chars().take(18).collect();
                        let label = if t.round > 0 { format!("{} {}", r.score, name) } else { name };
                        let resp = egui::Frame::new().fill(fill).corner_radius(10).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                            let rt = RichText::new(label).size(12.0).color(text);
                            ui.label(if r.acted && !r.acting { rt.strikethrough() } else { rt });
                        }).response.interact(Sense::click());
                        let resp = resp.on_hover_text(if r.acting { lang.tr("Acting now") } else if r.acted { lang.tr("Has acted") } else { lang.tr("Show its token") });
                        if resp.clicked() {
                            if let Some(o) = r.token.and_then(|id| scene.get(id)) {
                                self.selection = vec![o.id];
                                self.cam.center = [o.x, o.y];
                            }
                        }
                    }
                });
            });
        });
    }

    fn zoom_bar(&mut self, ui: &mut egui::Ui, view: Rect, scene: &Scene, lang: &Language) {
        let ws = theme::ws(ui);
        // Only the plan's steps now (the zoom is under the tools).
        if scene.objects.iter().all(|o| o.step == 0) {
            return;
        }
        // Bottom left: the app's notices come up bottom right.
        let at = view.left_bottom() + Vec2::new(12.0, -12.0);
        egui::Area::new(ui.id().with("canvas_zoom")).order(egui::Order::Middle).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(at).show(ui.ctx(), |ui| {
            widgets::card(&ws, None).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // The plan, step by step (when it has steps).
                    let last = scene.objects.iter().map(|o| o.step).max().unwrap_or(0);
                    if last == 0 {
                        return;
                    }
                    {
                        let label = if self.step_view == 0 { lang.tr("Whole plan") } else { lang.tr_fmt("Step {0} of {1}", &[&self.step_view, &last]) };
                        if tool_button(ui, icons::CARET_LEFT, false).on_hover_text(lang.tr("The step before")).clicked() {
                            self.step_view = self.step_view.saturating_sub(1);
                        }
                        if ui.add(egui::Button::new(widgets::mono(label, 11.5, ws.text)).frame(false).min_size(egui::vec2(90.0, 26.0))).on_hover_text(lang.tr("Show the whole plan")).clicked() {
                            self.step_view = 0;
                        }
                        if tool_button(ui, icons::CARET_RIGHT, false).on_hover_text(lang.tr("The next step")).clicked() {
                            self.step_view = (self.step_view + 1).min(last);
                        }
                        widgets::divider(ui, Some(20.0));
                    }
                });
            });
        });
    }

    fn property_bar(&mut self, ui: &mut egui::Ui, view: Rect, scene: &mut Scene, who: Author, lang: &Language, out: &mut Out) {
        let ws = theme::ws(ui);
        let objs: Vec<Object> = scene.objects.iter().filter(|o| self.selection.contains(&o.id)).cloned().collect();
        if objs.is_empty() {
            return;
        }
        let at = view.center_top() + Vec2::new(0.0, 12.0);
        let mut changes: Vec<Object> = Vec::new();
        let mut action: Option<&str> = None;
        // Inside the map, wrapping when the map is narrower than the bar
        // (it covered the chat beside the map).
        egui::Area::new(ui.id().with("canvas_props")).order(egui::Order::Middle).pivot(egui::Align2::CENTER_TOP).fixed_pos(at).constrain_to(view.shrink(8.0)).show(ui.ctx(), |ui| {
            widgets::card(&ws, None).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.set_max_width((view.width() - 40.0).max(200.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let notes = objs.iter().all(|o| matches!(o.kind, Kind::Note { .. }));
                    let inked = objs.iter().all(|o| matches!(o.kind, Kind::Text { .. } | Kind::Shape { .. } | Kind::Line { .. }));
                    // A pinned card: back to where it came from.
                    if let [o] = objs.as_slice() {
                        // A sticky's [[page]] links: open the page in the
                        // campaign's notes.
                        if let Kind::Note { text, .. } = &o.kind {
                            let pages: Vec<String> = chummer_core::campaign::notes::links(text).into_iter().filter_map(|l| if let chummer_core::campaign::notes::NoteLink::Page { target, .. } = l { Some(target) } else { None }).collect();
                            for t in pages.iter().take(3) {
                                if widgets::button(ui, Some(icons::NOTEBOOK), t, widgets::Look::Ghost, 26.0).on_hover_text(lang.tr("Open the page in the notes")).clicked() {
                                    crate::notes_ui::request_open(ui.ctx(), t);
                                }
                            }
                            if !pages.is_empty() {
                                widgets::divider(ui, Some(20.0));
                            }
                        }
                        if let Kind::Card { link, .. } = &o.kind {
                            if let Some(key) = link.strip_prefix("kb:") {
                                if widgets::button(ui, Some(icons::BOOKS), &lang.tr("Open the source"), widgets::Look::Ghost, 26.0).on_hover_text(lang.tr("The entry in the knowledge base")).clicked() {
                                    crate::knowledge_ui::request(ui.ctx(), crate::knowledge_ui::Request::Show(key.to_owned()));
                                }
                                widgets::divider(ui, Some(20.0));
                            } else if let Some(guid) = link.strip_prefix("item:") {
                                if widgets::button(ui, Some(icons::ARROW_SQUARE_OUT), &lang.tr("Open the source"), widgets::Look::Ghost, 26.0).on_hover_text(lang.tr("The item on its character's page")).clicked() {
                                    crate::gm_screen::boards::request_open_item(ui.ctx(), guid);
                                }
                                widgets::divider(ui, Some(20.0));
                            }
                        }
                    }
                    if notes {
                        // The frame's colour (automatic: the theme's).
                        for c in INKS {
                            let shown = if c.0[3] == 0 { ws.divider } else { draw::color(c) };
                            if swatch(ui, shown, objs.iter().all(|o| matches!(o.kind, Kind::Note { color, .. } if color == c))).on_hover_text(if c.0[3] == 0 { lang.tr("Automatic (the theme's)") } else { String::new() }).clicked() {
                                self.note_color = c;
                                changes = objs.iter().cloned().map(|mut o| {
                                    if let Kind::Note { color, .. } = &mut o.kind {
                                        *color = c;
                                    }
                                    o
                                }).collect();
                            }
                        }
                    } else if inked {
                        for c in INKS {
                            let shown = draw::color(ink(c, &ws));
                            if swatch(ui, shown, false).on_hover_text(if c.0[3] == 0 { lang.tr("Automatic (the theme's text colour)") } else { String::new() }).clicked() {
                                self.ink = c;
                                changes = objs.iter().cloned().map(|mut o| {
                                    match &mut o.kind {
                                        Kind::Text { color, .. } | Kind::Line { color, .. } => *color = c,
                                        Kind::Shape { stroke, .. } => *stroke = c,
                                        _ => {}
                                    }
                                    o
                                }).collect();
                            }
                        }
                        // Text: its size, in steps (the box follows).
                        if objs.iter().all(|o| matches!(o.kind, Kind::Text { .. })) {
                            let u = unit(scene);
                            let now = objs.iter().find_map(|o| if let Kind::Text { size, .. } = o.kind { Some(size / u) } else { None }).unwrap_or(24.0);
                            widgets::divider(ui, Some(20.0));
                            let items: Vec<(&str, &str)> = TEXT_SIZES.iter().map(|(l, _)| (*l, "")).collect();
                            let at = TEXT_SIZES.iter().position(|(_, s)| (*s - now).abs() < 0.5).unwrap_or(usize::MAX);
                            if let Some(k) = ui.push_id("text_size", |ui| widgets::segmented(ui, &items, at, 26.0)).inner {
                                let want = TEXT_SIZES[k].1 * u;
                                changes = objs.iter().map(|o| text_sized(o, want)).collect();
                            }
                        }
                        if objs.iter().all(|o| matches!(o.kind, Kind::Shape { .. })) {
                            let filled = objs.iter().all(|o| matches!(o.kind, Kind::Shape { fill, .. } if fill.0[3] > 0));
                            if tool_button(ui, icons::PAINT_BUCKET, filled).on_hover_text(lang.tr("Fill")).clicked() {
                                changes = objs.iter().cloned().map(|mut o| {
                                    if let Kind::Shape { stroke, fill, .. } = &mut o.kind {
                                        let base = ink(*stroke, &ws);
                                        *fill = if filled { Rgba::TRANSPARENT } else { Rgba([base.0[0], base.0[1], base.0[2], 60]) };
                                    }
                                    o
                                }).collect();
                            }
                        }
                    }
                    // (A token's weapons are on its action wheel: `crate::combat`.)
                    // Tokens: side (the colour), domain (the frame), what it is (the icon).
                    if objs.iter().all(|o| matches!(o.kind, Kind::Token { .. })) {
                        use chummer_core::campaign::scene::{Domain, Icon, Side};
                        let first = |f: &dyn Fn(&Kind) -> Option<String>| objs.iter().filter_map(|o| f(&o.kind)).next().unwrap_or_default();
                        for sd in Side::ALL {
                            let on = objs.iter().all(|o| matches!(o.kind, Kind::Token { side, .. } if side == sd));
                            if swatch(ui, tactical::MapTheme::of(ui.ctx()).sem(tactical::side_color(sd)), on).on_hover_text(lang.tr(sd.noun())).clicked() {
                                let c = tactical::side_color(sd);
                                changes = objs.iter().cloned().map(|mut o| {
                                    if let Kind::Token { side, color, .. } = &mut o.kind {
                                        *side = sd;
                                        *color = Rgba::rgb(c.r(), c.g(), c.b());
                                    }
                                    o
                                }).collect();
                            }
                        }
                        let dom = first(&|k| if let Kind::Token { domain, .. } = k { Some(lang.tr(domain.noun())) } else { None });
                        ui.menu_button(dom, |ui| {
                            for d in Domain::ALL {
                                if ui.button(lang.tr(d.noun())).clicked() {
                                    ui.close();
                                    changes = objs.iter().cloned().map(|mut o| {
                                        if let Kind::Token { domain, .. } = &mut o.kind {
                                            *domain = d;
                                        }
                                        o
                                    }).collect();
                                }
                            }
                        }).response.on_hover_text(lang.tr("Where it is: the frame (air open at the bottom, astral dashed, Matrix dotted)"));
                        let ic = first(&|k| if let Kind::Token { icon, .. } = k { Some(lang.tr(icon.noun())) } else { None });
                        ui.menu_button(ic, |ui| {
                            for i in Icon::ALL {
                                if ui.button(lang.tr(i.noun())).clicked() {
                                    ui.close();
                                    changes = objs.iter().cloned().map(|mut o| {
                                        if let Kind::Token { icon, .. } = &mut o.kind {
                                            *icon = i;
                                        }
                                        o
                                    }).collect();
                                }
                            }
                        }).response.on_hover_text(lang.tr("What it is: the icon in its frame"));
                        widgets::divider(ui, Some(20.0));
                        // How it looks: the symbol, or a picture in a circle or square.
                        use chummer_core::campaign::scene::TokenLook;
                        for (lk, glyph) in [(TokenLook::Symbol, icons::SHIELD), (TokenLook::Round, icons::CIRCLE), (TokenLook::Square, icons::SQUARE)] {
                            let on = objs.iter().all(|o| matches!(o.kind, Kind::Token { look, .. } if look == lk));
                            if tool_button(ui, glyph, on).on_hover_text(lang.tr(lk.noun())).clicked() {
                                changes = objs.iter().cloned().map(|mut o| {
                                    if let Kind::Token { look, .. } = &mut o.kind {
                                        *look = lk;
                                    }
                                    o
                                }).collect();
                            }
                        }
                        // Its size in squares (a car 2×3, a large drone 2×2).
                        if scene.kind == SceneKind::Battle {
                            if let [o] = &objs[..] {
                                let sq = scene.grid.size.max(0.5);
                                let (mut w, mut h) = (((o.w / 0.92) / sq).round().max(1.0) as i32, ((o.h / 0.92) / sq).round().max(1.0) as i32);
                                let (w0, h0) = (w, h);
                                widgets::divider(ui, Some(20.0));
                                ui.label(egui::RichText::new(lang.tr("Size")).size(11.5).color(theme::ws(ui).muted)).on_hover_text(lang.tr("Squares it takes, across and down"));
                                widgets::num_stepper(ui, ("token_w", o.id), &mut w, 1, 12, &lang.tr("Narrower"), &lang.tr("Wider"));
                                ui.label(egui::RichText::new("×").color(theme::ws(ui).muted));
                                widgets::num_stepper(ui, ("token_h", o.id), &mut h, 1, 12, &lang.tr("Shorter"), &lang.tr("Longer"));
                                if (w, h) != (w0, h0) {
                                    let mut n = o.clone();
                                    n.w = f64::from(w) * sq * 0.92;
                                    n.h = f64::from(h) * sq * 0.92;
                                    // Its centre moves to fit the squares it now takes.
                                    let (gx, gy) = (scene.grid.origin[0], scene.grid.origin[1]);
                                    let fit = |at: f64, g: f64, k: i32| if k % 2 == 1 { ((at - g) / sq).floor() * sq + g + sq / 2.0 } else { ((at - g) / sq).round() * sq + g };
                                    // Turned a quarter, it covers them the other way.
                                    let (fw, fh) = if footprint(&n).0 == n.w { (w, h) } else { (h, w) };
                                    n.x = fit(o.x, gx, fw);
                                    n.y = fit(o.y, gy, fh);
                                    changes = vec![n];
                                }
                                // Turned a quarter (a car along a road): R.
                                if tool_button(ui, icons::ARROW_CLOCKWISE, false).on_hover_text(lang.tr("Turn 90° (Shift+R)")).clicked() {
                                    changes = vec![turned(scene, o)];
                                }
                                widgets::divider(ui, Some(20.0));
                            }
                        }
                        if tool_button(ui, icons::IMAGE_SQUARE, false).on_hover_text(lang.tr("Choose its picture…")).clicked() {
                            self.picture_for = objs.iter().map(|o| o.id).collect();
                            crate::bg::dialog(ui.ctx(), "canvas:token-picture", || rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]).pick_file());
                        }
                        let portraits: Vec<(ObjectId, String)> = objs.iter().filter_map(|o| match &o.kind {
                            Kind::Token { member: Some(m), .. } if self.token_info.get(m).is_some_and(|i| i.portrait) => Some((o.id, m.clone())),
                            _ => None,
                        }).collect();
                        if !portraits.is_empty() && tool_button(ui, icons::USER_SQUARE, false).on_hover_text(lang.tr("Use the character's portrait")).clicked() {
                            self.portrait_wanted = portraits;
                        }
                        // Into the fight: tokens not in the initiative order yet.
                        let out_of_it: Vec<ObjectId> = objs.iter().map(|o| o.id).filter(|id| !scene.tracker.rows.iter().any(|r| r.token == Some(*id))).collect();
                        if who.is_gm() && !out_of_it.is_empty() && tool_button(ui, icons::SWORD, false).on_hover_text(lang.tr("Join the encounter")).clicked() {
                            self.join_wanted = out_of_it;
                        }
                        widgets::divider(ui, Some(20.0));
                    }
                    // A token with a character: its walk and run rings.
                    if let [o] = &objs[..] {
                        if let Kind::Token { member: Some(m), .. } = &o.kind {
                            if self.token_info.get(m).and_then(|i| i.agility).is_some() {
                                let on = self.moves == Some(o.id);
                                if tool_button(ui, icons::PERSON_SIMPLE_RUN, on).on_hover_text(lang.tr("Movement: walk (Agility × 2) and run (Agility × 4)")).clicked() {
                                    self.moves = if on { None } else { Some(o.id) };
                                }
                                widgets::divider(ui, Some(20.0));
                            }
                        }
                    }
                    // Drawn map features: floors, what a barrier is and how
                    // thick, a surface, a door or window.
                    if let [o] = &objs[..] {
                        use chummer_core::campaign::scene::{BarrierKind, OpeningKind, Surface};
                        let mut n = o.clone();
                        let mut changed = false;
                        match &mut n.kind {
                            Kind::Building { floors, .. } => {
                                if tool_button(ui, icons::MINUS, false).on_hover_text(lang.tr("Fewer floors")).clicked() && *floors > 1.0 {
                                    *floors -= 1.0;
                                    changed = true;
                                }
                                ui.label(egui::RichText::new(lang.tr_fmt("{0} floors", &[&floors.round()])).size(11.5).color(ws.text));
                                if tool_button(ui, icons::PLUS, false).on_hover_text(lang.tr("More floors")).clicked() {
                                    *floors += 1.0;
                                    changed = true;
                                }
                                widgets::divider(ui, Some(20.0));
                            }
                            Kind::Barrier { kind, thick, material, .. } => {
                                let cur = *kind;
                                ui.menu_button(lang.tr(cur.noun()), |ui| {
                                    for b in BarrierKind::ALL {
                                        if ui.button(lang.tr(b.noun())).clicked() {
                                            ui.close();
                                            *kind = b;
                                            changed = true;
                                        }
                                    }
                                });
                                // What shots meet in it (SR5 p. 197).
                                let m = material.unwrap_or(cur.material());
                                let (st, ar) = m.rating();
                                ui.menu_button(lang.tr(m.short()), |ui| {
                                    for x in chummer_core::combat::tactics::Material::ALL {
                                        let (s2, a2) = x.rating();
                                        if ui.selectable_label(x == m, format!("{}  {s2}/{a2}", lang.tr(x.label()))).clicked() {
                                            ui.close();
                                            *material = (x != cur.material()).then_some(x);
                                            changed = true;
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(lang.tr_fmt("Structure {0}, Armor {1}: what a shot through it meets", &[&st, &ar]));
                                if tool_button(ui, icons::MINUS, false).on_hover_text(lang.tr("Thinner")).clicked() && *thick > 0.15 {
                                    *thick = ((*thick - 0.1) * 10.0).round() / 10.0;
                                    changed = true;
                                }
                                ui.label(egui::RichText::new(tactical::metres(*thick)).size(11.5).color(ws.text));
                                if tool_button(ui, icons::PLUS, false).on_hover_text(lang.tr("Thicker")).clicked() {
                                    *thick = ((*thick + 0.1) * 10.0).round() / 10.0;
                                    changed = true;
                                }
                                widgets::divider(ui, Some(20.0));
                            }
                            Kind::Area { surface, .. } => {
                                let cur = *surface;
                                ui.menu_button(lang.tr(cur.noun()), |ui| {
                                    for sf in Surface::ALL {
                                        if ui.button(lang.tr(sf.noun())).clicked() {
                                            ui.close();
                                            *surface = sf;
                                            changed = true;
                                        }
                                    }
                                });
                                widgets::divider(ui, Some(20.0));
                            }
                            Kind::Opening { kind } => {
                                let other = if *kind == OpeningKind::Door { OpeningKind::Window } else { OpeningKind::Door };
                                if ui.button(lang.tr(if other == OpeningKind::Door { "Make it a door" } else { "Make it a window" })).clicked() {
                                    *kind = other;
                                    changed = true;
                                }
                                if tool_button(ui, icons::ARROW_CLOCKWISE, false).on_hover_text(lang.tr("Turn 90°")).clicked() {
                                    n.rot += std::f64::consts::FRAC_PI_2;
                                    changed = true;
                                }
                                widgets::divider(ui, Some(20.0));
                            }
                            _ => {}
                        }
                        if changed {
                            changes = vec![n];
                        }
                    }
                    // A template: what it is (its colour, stripes when it hurts) and its label.
                    if let [o] = &objs[..] {
                        if let Kind::Template { shape, kind, label, .. } = &o.kind {
                            let kinds = chummer_core::campaign::scene::TemplateKind::for_shape(*shape);
                            let cur = *kind;
                            ui.menu_button(lang.tr(cur.noun()), |ui| {
                                for k in kinds {
                                    if ui.add(egui::Button::new(egui::RichText::new(lang.tr(k.noun())).color(tactical::MapTheme::of(ui.ctx()).sem(tactical::template_color(*k, None)))).selected(*k == cur)).clicked() {
                                        ui.close();
                                        let mut n = o.clone();
                                        if let Kind::Template { kind, .. } = &mut n.kind {
                                            *kind = *k;
                                        }
                                        changes = vec![n];
                                    }
                                }
                            }).response.on_hover_text(lang.tr("What it is: its colour, and stripes when it does damage"));
                            let id = ui.id().with(("template_label", o.id));
                            let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| label.clone());
                            let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text(lang.tr("Label")).desired_width(130.0));
                            if r.changed() {
                                ui.data_mut(|d| d.insert_temp(id, text.clone()));
                            }
                            if r.lost_focus() {
                                ui.data_mut(|d| d.remove::<String>(id));
                                if text != *label {
                                    let mut n = o.clone();
                                    if let Kind::Template { label, .. } = &mut n.kind {
                                        *label = text.trim().to_owned();
                                    }
                                    changes = vec![n];
                                }
                            }
                            widgets::divider(ui, Some(20.0));
                        }
                    }
                    // Kept in the campaign's library, to place again (a GM's
                    // asset: a token as set up, a picture).
                    // (A character's token, or their drone's, is kept on its
                    // own: its prototype, R42.)
                    if who.is_gm() && objs.iter().all(|o| matches!(o.kind, Kind::Token { member: None, .. } | Kind::Image { .. })) {
                        let kept = objs.iter().all(|o| self.library.iter().any(|a| chummer_core::campaign::scene::Asset::of(o, scene.grid.size, a.id).is_some_and(|x| a.same_as(&x))));
                        let tip = if kept { lang.tr("In the library (Shift+A lists it)") } else { lang.tr("Keep in the library, to place again (Shift+A)") };
                        if tool_button(ui, icons::BOOKMARK_SIMPLE, kept).on_hover_text(tip).clicked() && !kept {
                            for o in &objs {
                                let have = match &o.kind {
                                    Kind::Token { member: Some(m), .. } => self.library.iter().find(|a| a.member.as_deref() == Some(m.as_str())).map(|a| a.id),
                                    _ => None,
                                };
                                let id = have.unwrap_or_else(|| chummer_core::campaign::now_ms() as u64 ^ o.id.0);
                                if let Some(a) = chummer_core::campaign::scene::Asset::of(o, scene.grid.size, id) {
                                    self.library.retain(|x| x.id != a.id);
                                    self.library.push(a.clone());
                                    out.library_put.push(a);
                                }
                            }
                            out.status = Some((lang.tr("Kept in the library: Shift+A lists it"), false));
                        }
                        widgets::divider(ui, Some(20.0));
                    }
                    if scene.kind == SceneKind::Battle {
                        // The plan step these belong to.
                        let step = objs[0].step;
                        let same = objs.iter().all(|o| o.step == step);
                        let label = if !same { "–".to_owned() } else if step == 0 { lang.tr("No step") } else { lang.tr_fmt("Step {0}", &[&step]) };
                        if tool_button(ui, icons::MINUS, false).on_hover_text(lang.tr("An earlier plan step")).clicked() && step > 0 {
                            changes = objs.iter().cloned().map(|mut o| {
                                o.step = step - 1;
                                o
                            }).collect();
                        }
                        ui.label(egui::RichText::new(label).size(11.5).color(ws.text)).on_hover_text(lang.tr("Plan steps: show the plan one step at a time (bottom right)"));
                        if tool_button(ui, icons::PLUS, false).on_hover_text(lang.tr("A later plan step")).clicked() {
                            changes = objs.iter().cloned().map(|mut o| {
                                o.step = if same { step + 1 } else { o.step + 1 };
                                o
                            }).collect();
                        }
                        widgets::divider(ui, Some(20.0));
                    }
                    if tool_button(ui, icons::ARROW_LINE_UP, false).on_hover_text(lang.tr("Bring to front")).clicked() {
                        action = Some("front");
                    }
                    if tool_button(ui, icons::ARROW_LINE_DOWN, false).on_hover_text(lang.tr("Send to back")).clicked() {
                        action = Some("back");
                    }
                    if who == Author::Gm {
                        let locked = objs.iter().all(|o| o.locked);
                        if tool_button(ui, if locked { icons::LOCK_SIMPLE } else { icons::LOCK_SIMPLE_OPEN }, locked).on_hover_text(lang.tr(if locked { "Unlock" } else { "Lock (players cannot move it)" })).clicked() {
                            changes = objs.iter().cloned().map(|mut o| {
                                o.locked = !locked;
                                o
                            }).collect();
                        }
                        // Seen by the players or not, said in words.
                        let hidden = objs.iter().all(|o| o.hidden);
                        let (glyph, label, color) = if hidden { (icons::EYE_SLASH, lang.tr("Hidden"), ws.warning) } else { (icons::EYE, lang.tr("Visible"), ws.text) };
                        let b = egui::Button::new(egui::RichText::new(format!("{glyph}  {label}")).size(12.5).color(color)).selected(hidden).min_size(egui::vec2(0.0, 26.0));
                        let tip = format!("{} (Ctrl+H)", lang.tr(if hidden { "Hidden from the players: click to show it to them" } else { "The players see it: click to hide it from them" }));
                        if ui.add(b).on_hover_text(tip).clicked() {
                            changes = objs.iter().cloned().map(|mut o| {
                                o.hidden = !hidden;
                                o
                            }).collect();
                        }
                    }
                    widgets::divider(ui, Some(20.0));
                    if tool_button(ui, icons::COPY, false).on_hover_text(format!("{} (Ctrl+D)", lang.tr("Duplicate"))).clicked() {
                        action = Some("dup");
                    }
                    if ui.add(egui::Button::new(icons::icon(icons::TRASH, 15.0, ws.error)).frame(false).min_size(egui::vec2(26.0, 26.0))).on_hover_text(format!("{} (Delete)", lang.tr("Delete"))).clicked() {
                        action = Some("delete");
                    }
                });
            });
        });
        let u = unit(scene);
        if !changes.is_empty() {
            let mut step = Vec::new();
            for o in changes {
                let cmd = SceneCmd::Replace { object: o };
                if let Ok(undo) = scene.apply(&cmd, who) {
                    step.extend(undo);
                    out.applied.push(cmd);
                }
            }
            if !step.is_empty() {
                self.undo.push(step);
                self.redo.clear();
            }
        }
        match action {
            Some("front") | Some("back") => {
                let front = action == Some("front");
                let mut step = Vec::new();
                let ids: Vec<ObjectId> = scene.objects.iter().filter(|o| self.selection.contains(&o.id)).map(|o| o.id).collect();
                let list: Vec<ObjectId> = if front { ids } else { ids.into_iter().rev().collect() };
                for id in list {
                    let cmd = SceneCmd::Reorder { id, index: if front { usize::MAX } else { 0 } };
                    if let Ok(undo) = scene.apply(&cmd, who) {
                        step.push(undo);
                        out.applied.push(cmd);
                    }
                }
                if !step.is_empty() {
                    step.reverse();
                    self.undo.push(step.into_iter().flatten().collect());
                    self.redo.clear();
                }
            }
            Some("dup") => self.duplicate(scene, who, u, out),
            Some("delete") => self.remove_selection(scene, who, out),
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn context_menu(&mut self, ui: &mut egui::Ui, scene: &mut Scene, view: Rect, who: Author, editable: bool, u: f64, at: Option<Pos2>, lang: &Language, out: &mut Out) {
        let w = at.map_or(self.cam.center, |p| self.cam.to_world(view, p));
        let now = ui.input(|i| i.time);
        if editable {
            if ui.button(lang.tr("Paste")).clicked() {
                ui.close();
                self.paste(scene, None, w, who, u, out, now);
            }
            if ui.button(lang.tr("Add a text box here")).clicked() {
                ui.close();
                self.create_note(scene, w, who, u, out);
            }
        }
        if !self.selection.is_empty() {
            ui.separator();
            if ui.button(lang.tr("Copy")).clicked() {
                ui.close();
                self.copy(ui, scene);
            }
            if editable {
                if ui.button(lang.tr("Duplicate")).clicked() {
                    ui.close();
                    self.duplicate(scene, who, u, out);
                }
                if ui.button(lang.tr("Delete")).clicked() {
                    ui.close();
                    self.remove_selection(scene, who, out);
                }
            }
            if who == Author::Gm {
                ui.separator();
                let hidden = self.selection.iter().filter_map(|id| scene.get(*id)).all(|o| o.hidden);
                let label = if hidden { "Show to players" } else { "Hide from players" };
                if ui.add(egui::Button::new(lang.tr(label)).shortcut_text("Ctrl+H")).clicked() {
                    ui.close();
                    self.set_hidden(scene, !hidden, who, out);
                }
                ui.menu_button(lang.tr("Layer"), |ui| {
                    for l in Layer::ALL {
                        if ui.button(lang.tr(l.label())).clicked() {
                            ui.close();
                            let mut step = Vec::new();
                            for id in self.selection.clone() {
                                let Some(mut o) = scene.get(id).cloned() else { continue };
                                o.layer = l;
                                let cmd = SceneCmd::Replace { object: o };
                                if let Ok(undo) = scene.apply(&cmd, who) {
                                    step.extend(undo);
                                    out.applied.push(cmd);
                                }
                            }
                            if !step.is_empty() {
                                self.undo.push(step);
                                self.redo.clear();
                            }
                        }
                    }
                });
            }
        }
        ui.separator();
        if ui.button(lang.tr("Show everything")).clicked() {
            ui.close();
            self.fit(scene, view);
        }
        if who == Author::Gm {
            let shared = scene.visibility == Visibility::Players;
            let label = if shared { "Keep for the GM only" } else { "Share with the players" };
            if ui.button(lang.tr(label)).clicked() {
                ui.close();
                let v = if shared { Visibility::Gm } else { Visibility::Players };
                self.exec(scene, SceneCmd::SetMeta(Meta { visibility: Some(v), ..Default::default() }), who, out);
            }
        }
    }
}

/// How far a drag from `start` to `now` moves `ids`: on a battle map a
/// token among them lands in the middle of a square.
fn move_delta(scene: &Scene, ids: &[ObjectId], start: World, now: World) -> World {
    let (mut dx, mut dy) = (now[0] - start[0], now[1] - start[1]);
    if scene.kind == SceneKind::Battle && scene.grid.snap && scene.grid.kind != chummer_core::campaign::scene::GridKind::None {
        if let Some(o) = ids.iter().filter_map(|id| scene.get(*id)).find(|o| matches!(o.kind, Kind::Token { .. })) {
            let s = scene.grid.size;
            let (gx, gy) = (scene.grid.origin[0], scene.grid.origin[1]);
            // A token an odd number of squares across lands in the middle
            // of a square; an even one on the lines between (2×2: on a
            // corner).
            let snap = |at: f64, g: f64, size: f64| {
                let n = (size / s).round().max(1.0) as i64;
                if n % 2 == 1 { ((at - g) / s).floor() * s + g + s / 2.0 } else { ((at - g) / s).round() * s + g }
            };
            let (fw, fh) = footprint(o);
            dx = snap(o.x + dx, gx, fw) - o.x;
            dy = snap(o.y + dy, gy, fh) - o.y;
        }
    }
    [dx, dy]
}

/// How much of the map `o` covers, across and down: its own width and
/// height, swapped when it is turned a quarter (a 2×3 car turned: 3×2).
pub fn footprint(o: &Object) -> (f64, f64) {
    let q = (o.rot / std::f64::consts::FRAC_PI_2).round() as i64;
    if q.rem_euclid(2) == 1 { (o.h, o.w) } else { (o.w, o.h) }
}

/// Token `o` turned a quarter clockwise, its centre moved to fit the
/// squares it now covers on a battle map.
fn turned(scene: &Scene, o: &Object) -> Object {
    let mut n = o.clone();
    let q = ((o.rot / std::f64::consts::FRAC_PI_2).round() as i64 + 1).rem_euclid(4);
    n.rot = q as f64 * std::f64::consts::FRAC_PI_2;
    if scene.kind == SceneKind::Battle {
        let sq = scene.grid.size.max(0.5);
        let (fw, fh) = footprint(&n);
        let (gx, gy) = (scene.grid.origin[0], scene.grid.origin[1]);
        let fit = |at: f64, g: f64, size: f64| {
            let k = (size / 0.92 / sq).round().max(1.0) as i64;
            if k % 2 == 1 { ((at - g) / sq).floor() * sq + g + sq / 2.0 } else { ((at - g) / sq).round() * sq + g }
        };
        n.x = fit(o.x, gx, fw);
        n.y = fit(o.y, gy, fh);
    }
    n
}

/// A token from the place menu at `w`: in the middle of its square on a
/// battle map, a square wide.
fn token_object(scene: &Scene, spec: &place::TokenSpec, w: World) -> Object {
    let (s, o) = (scene.grid.size.max(0.5), scene.grid.origin);
    let c = if scene.kind == SceneKind::Battle { [((w[0] - o[0]) / s).floor() * s + o[0] + s / 2.0, ((w[1] - o[1]) / s).floor() * s + o[1] + s / 2.0] } else { w };
    let sc = tactical::side_color(spec.side);
    let (member, label) = match &spec.member {
        Some((id, name)) => (Some(id.clone()), name.clone()),
        None => (None, String::new()),
    };
    let mut o = Object::new(Layer::Tokens, c[0], c[1], s * 0.92, s * 0.92, Kind::Token { label, color: Rgba::rgb(sc.r(), sc.g(), sc.b()), image: None, member, side: spec.side, domain: spec.domain, icon: spec.icon, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: None });
    // From the library: its look, picture, colour and size (and its name
    // when it is no character's).
    if let Some(chummer_core::campaign::scene::Asset { name, member: am, kind: chummer_core::campaign::scene::AssetKind::Token { look: lk, color: cl, image: im, size, vehicle: vh, .. }, .. }) = &spec.asset {
        o.w = f64::from(size[0].max(1)) * s * 0.92;
        o.h = f64::from(size[1].max(1)) * s * 0.92;
        // Its squares: an even size sits on the lines.
        if scene.kind == SceneKind::Battle {
            let (gx, gy) = (scene.grid.origin[0], scene.grid.origin[1]);
            let fit = |at: f64, g: f64, k: u8| if k % 2 == 1 { ((at - g) / s).floor() * s + g + s / 2.0 } else { ((at - g) / s).round() * s + g };
            o.x = fit(w[0], gx, size[0].max(1));
            o.y = fit(w[1], gy, size[1].max(1));
        }
        if let Kind::Token { label, color, image, look, vehicle, .. } = &mut o.kind {
            *look = *lk;
            *color = *cl;
            *image = im.clone();
            if am.is_none() {
                *label = name.clone();
                *vehicle = vh.clone();
            }
        }
    }
    o
}

/// A point snapped to half a grid square on a battle map (Ctrl: free).
fn snap(scene: &Scene, w: World, free: bool) -> World {
    if free || scene.kind != SceneKind::Battle || scene.grid.kind == chummer_core::campaign::scene::GridKind::None || scene.grid.size <= 0.0 {
        return w;
    }
    let s = scene.grid.size / 2.0;
    let o = scene.grid.origin;
    [((w[0] - o[0]) / s).round() * s + o[0], ((w[1] - o[1]) / s).round() * s + o[1]]
}

/// An object holding `pts` (world) relative to their centre.
fn feature_object(layer: Layer, pts: &[World], kind: impl FnOnce(Vec<[f64; 2]>) -> Kind) -> Object {
    let b = pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let rel = pts.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect();
    Object::new(layer, c[0], c[1], (b[2] - b[0]).max(0.1), (b[3] - b[1]).max(0.1), kind(rel))
}

/// A tree, bush, door or window at `at` (a tree's radius when dragged;
/// doors and windows along the nearest wall or building side).
fn place_feature(scene: &Scene, tool: Tool, at: World, radius: Option<f64>) -> Object {
    use chummer_core::campaign::scene::OpeningKind;
    match tool {
        Tool::Tree | Tool::Bush => {
            let r = radius.unwrap_or(if tool == Tool::Bush { 1.0 } else { 2.5 }).clamp(0.4, 15.0);
            Object::new(Layer::Objects, at[0], at[1], 2.0 * r, 2.0 * r, Kind::Tree { bush: tool == Tool::Bush })
        }
        _ => {
            let (kind, width) = if tool == Tool::Window { (OpeningKind::Window, 1.5) } else { (OpeningKind::Door, 1.0) };
            let mut o = Object::new(Layer::Objects, at[0], at[1], width, 0.7, Kind::Opening { kind });
            o.rot = nearest_side(scene, at).unwrap_or(0.0);
            o
        }
    }
}

/// The direction (radians) of the wall or building side nearest `at`,
/// within 2 m.
fn nearest_side(scene: &Scene, at: World) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    let mut side = |a: World, b: World| {
        let d = seg_dist(a, b, at);
        if d <= 2.0 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, (b[1] - a[1]).atan2(b[0] - a[0])));
        }
    };
    for bl in &scene.blockers {
        for w in bl.points.windows(2) {
            side(w[0], w[1]);
        }
        if let (true, Some(f), Some(l)) = (bl.closed, bl.points.first(), bl.points.last()) {
            side(*l, *f);
        }
    }
    for o in &scene.objects {
        let pts: Vec<World> = match &o.kind {
            Kind::Building { points, .. } => points.iter().chain(points.first()).map(|q| [o.x + q[0], o.y + q[1]]).collect(),
            Kind::Barrier { points, .. } => points.iter().map(|q| [o.x + q[0], o.y + q[1]]).collect(),
            _ => continue,
        };
        for s in pts.windows(2) {
            side(s[0], s[1]);
        }
    }
    best.map(|(_, a)| a)
}

fn tactical_point_in(q: World, pts: &[World]) -> bool {
    let mut inside = false;
    let n = pts.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (pts[i], pts[j]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The kind a template tool makes: a blast, a shotgun's cone, a zone.
fn default_kind(shape: chummer_core::campaign::scene::TemplateShape) -> chummer_core::campaign::scene::TemplateKind {
    use chummer_core::campaign::scene::{TemplateKind, TemplateShape};
    match shape {
        TemplateShape::Circle => TemplateKind::Blast,
        TemplateShape::Cone { .. } => TemplateKind::Cone,
        TemplateShape::Line { .. } => TemplateKind::Zone,
    }
}

/// The grid's colour: the theme's accent, unless the scene sets its own.
fn grid_color(c: Rgba, ws: &theme::WsPalette) -> Color32 {
    if c.0[3] == 0 || c == chummer_core::campaign::scene::Grid::default().color {
        ws.accent
    } else {
        draw::color(c)
    }
}

/// May `who` change `o` at all (ignoring locks)?
/// May `who` change `o`: the GM anything; a player what the scene lets them.
fn who_may(scene: &Scene, who: Author, o: &Object) -> bool {
    who.is_gm() || scene.may_edit(who, o)
}

/// What a player adds is theirs.
fn stamp(o: &mut Object, who: Author) {
    if let Author::Player(me) = who {
        o.owner = (me != chummer_core::campaign::scene::PlayerKey::NONE).then(|| me.hex());
    }
}

/// The bounds of some objects.
pub fn bounds<'a>(objs: impl Iterator<Item = &'a Object>) -> Option<[f64; 4]> {
    objs.map(|o| o.bounds()).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// The height a note needs for `text` at width `w`.
fn note_height(text: &str, w: f64, u: f64) -> f64 {
    // About 0.5 em per character, 1.3 em per line.
    let em = draw::NOTE_TEXT * u;
    let per_line = ((w - 2.0 * draw::NOTE_PAD * u) / (em * 0.5)).max(1.0) as usize;
    let lines: usize = text.lines().map(|l| l.chars().count().div_ceil(per_line).max(1)).sum::<usize>().max(1);
    lines as f64 * em * 1.3 + 2.0 * draw::NOTE_PAD * u
}

/// Does `w` touch `o`?
fn hits(o: &Object, w: World, tol: f64) -> bool {
    // A pin: its marker stands 16 points above its point (tol is 4 points).
    if matches!(o.kind, Kind::Pin { .. }) {
        return (w[0] - o.x).hypot(w[1] + tol * 4.0 - o.y) <= tol * 3.5;
    }
    let b = o.bounds();
    if w[0] < b[0] - tol || w[0] > b[2] + tol || w[1] < b[1] - tol || w[1] > b[3] + tol {
        return false;
    }
    match &o.kind {
        Kind::Line { points, width, .. } => {
            let t = tol + width / 2.0;
            points.windows(2).any(|s| seg_dist([o.x + s[0][0], o.y + s[0][1]], [o.x + s[1][0], o.y + s[1][1]], w) <= t)
        }
        Kind::Measure { points: [a, b] } | Kind::Link { points: [a, b] } => seg_dist([o.x + a[0], o.y + a[1]], [o.x + b[0], o.y + b[1]], w) <= tol * 2.0,
        Kind::Barrier { points, thick, .. } => points.windows(2).any(|s| seg_dist([o.x + s[0][0], o.y + s[0][1]], [o.x + s[1][0], o.y + s[1][1]], w) <= tol + thick / 2.0),
        Kind::Building { points, .. } | Kind::Area { points, .. } => {
            let pts: Vec<World> = points.iter().map(|q| [o.x + q[0], o.y + q[1]]).collect();
            tactical_point_in(w, &pts) || pts.iter().zip(pts.iter().cycle().skip(1)).any(|(a, b)| seg_dist(*a, *b, w) <= tol)
        }
        Kind::Path { points, .. } => points.windows(2).any(|s| seg_dist([o.x + s[0][0], o.y + s[0][1]], [o.x + s[1][0], o.y + s[1][1]], w) <= tol * 2.0),
        // An outline only (no fill): its line.
        Kind::Shape { shape, fill, width, .. } if fill.0[3] == 0 => {
            let t = tol + width / 2.0;
            match shape {
                ShapeKind::Ellipse => {
                    let (rx, ry) = ((o.w / 2.0).abs().max(1e-9), (o.h / 2.0).abs().max(1e-9));
                    let (s, c) = (-o.rot).sin_cos();
                    let (px, py) = (w[0] - o.x, w[1] - o.y);
                    let (lx, ly) = (px * c - py * s, px * s + py * c);
                    // Near the ring: within `t` of the edge (roughly, in the
                    // smaller radius' units).
                    let d = ((lx / rx).powi(2) + (ly / ry).powi(2)).sqrt();
                    (d - 1.0).abs() * rx.min(ry) <= t
                }
                _ => {
                    let (s, c) = o.rot.sin_cos();
                    let (hw, hh) = (o.w.abs() / 2.0, o.h.abs() / 2.0);
                    let corner = |x: f64, y: f64| [o.x + x * c - y * s, o.y + x * s + y * c];
                    let pts = [corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)];
                    (0..4).any(|i| seg_dist(pts[i], pts[(i + 1) % 4], w) <= t)
                }
            }
        }
        Kind::Shape { shape: ShapeKind::Ellipse, .. } | Kind::Token { .. } => {
            // In its own frame (it may be turned).
            let (rx, ry) = ((o.w / 2.0).abs() + tol, (o.h / 2.0).abs() + tol);
            let (s, c) = (-o.rot).sin_cos();
            let (px, py) = (w[0] - o.x, w[1] - o.y);
            let (dx, dy) = ((px * c - py * s) / rx, (px * s + py * c) / ry);
            dx * dx + dy * dy <= 1.0
        }
        _ => true,
    }
}

/// How much of the plane `o` takes up, for choosing among things under
/// the pointer: a line its length times its width, anything else its
/// box.
fn hit_size(o: &Object, tol: f64) -> f64 {
    let len = |pts: &[[f64; 2]]| pts.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f64>();
    let stroke = |l: f64, w: f64| l * (w + tol * 2.0);
    match &o.kind {
        Kind::Line { points, width, .. } => stroke(len(points), *width),
        Kind::Path { points, .. } => stroke(len(points), tol),
        Kind::Barrier { points, thick, .. } => stroke(len(points), *thick),
        Kind::Measure { points } | Kind::Link { points } => stroke(len(points), tol),
        Kind::Shape { fill, width, .. } if fill.0[3] == 0 => stroke(2.0 * (o.w.abs() + o.h.abs()), *width),
        _ => (o.w.abs() * o.h.abs()).max(1e-9),
    }
}

fn seg_dist(a: World, b: World, p: World) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

/// The eight resize handles of `r`: corners and edge middles, clockwise
/// from the top left.
fn handles(r: Rect) -> [Pos2; 8] {
    [r.left_top(), r.center_top(), r.right_top(), r.right_center(), r.right_bottom(), r.center_bottom(), r.left_bottom(), r.left_center()]
}

/// A board text's sizes: (the step's label, letter height in units of
/// the board).
const TEXT_SIZES: [(&str, f64); 4] = [("S", 16.0), ("M", 24.0), ("L", 36.0), ("XL", 54.0)];

/// Text `o` with letters `size` high: its box scales with them (the top
/// left stays where it is).
fn text_sized(o: &Object, size: f64) -> Object {
    let mut n = o.clone();
    if let Kind::Text { size: s, .. } = &mut n.kind {
        let k = if *s > 0.0 { size / *s } else { 1.0 };
        *s = size;
        let (left, top) = (o.x - o.w / 2.0, o.y - o.h / 2.0);
        n.w = o.w * k;
        n.h = o.h * k;
        n.x = left + n.w / 2.0;
        n.y = top + n.h / 2.0;
    }
    n
}

/// `o` resized by dragging handle `h` to `w`. Pictures and tokens keep
/// their shape at the corners; Shift keeps it for everything else. Text
/// scales its letters with the box's height.
fn resized(o: &Object, h: usize, w: World, shift: bool) -> Object {
    let b = o.bounds();
    let (mut x0, mut y0, mut x1, mut y1) = (b[0], b[1], b[2], b[3]);
    match h {
        0 => (x0, y0) = (w[0], w[1]),
        1 => y0 = w[1],
        2 => (x1, y0) = (w[0], w[1]),
        3 => x1 = w[0],
        4 => (x1, y1) = (w[0], w[1]),
        5 => y1 = w[1],
        6 => (x0, y1) = (w[0], w[1]),
        _ => x0 = w[0],
    }
    let min = 1.0e-3;
    if x1 - x0 < min {
        if matches!(h, 0 | 6 | 7) {
            x0 = x1 - min;
        } else {
            x1 = x0 + min;
        }
    }
    if y1 - y0 < min {
        if matches!(h, 0..=2) {
            y0 = y1 - min;
        } else {
            y1 = y0 + min;
        }
    }
    let keep = (shift || matches!(o.kind, Kind::Image { .. } | Kind::Token { .. })) && matches!(h, 0 | 2 | 4 | 6);
    if keep && o.w > 0.0 && o.h > 0.0 {
        let aspect = o.w / o.h;
        let (w2, h2) = (x1 - x0, y1 - y0);
        let (nw, nh) = if w2 / h2 > aspect { (h2 * aspect, h2) } else { (w2, w2 / aspect) };
        // Keep the opposite corner where it is.
        match h {
            0 => (x0, y0) = (x1 - nw, y1 - nh),
            2 => (x1, y0) = (x0 + nw, y1 - nh),
            4 => (x1, y1) = (x0 + nw, y0 + nh),
            _ => (x0, y1) = (x1 - nw, y0 + nh),
        }
    }
    let mut n = o.clone();
    let (nw, nh) = (x1 - x0, y1 - y0);
    let (sx, sy) = (if o.w > 0.0 { nw / o.w } else { 1.0 }, if o.h > 0.0 { nh / o.h } else { 1.0 });
    let points: &mut [[f64; 2]] = match &mut n.kind {
        Kind::Line { points, .. } => points,
        Kind::Measure { points } | Kind::Link { points } => points,
        Kind::Building { points, .. } | Kind::Barrier { points, .. } | Kind::Area { points, .. } => points,
        _ => &mut [],
    };
    for p in points.iter_mut() {
        p[0] *= sx;
        p[1] *= sy;
    }
    n.x = (x0 + x1) / 2.0;
    n.y = (y0 + y1) / 2.0;
    n.w = nw;
    n.h = nh;
    if let Kind::Text { size, .. } = &mut n.kind {
        // The letters follow the height (a wider box only rewraps).
        if sy.is_finite() && sy > 0.0 && (sy - 1.0).abs() > 1e-9 {
            *size = (*size * sy).max(1.0e-3);
        }
    }
    n
}

/// A square tool button, highlighted when `on`.
pub fn tool_button(ui: &mut egui::Ui, glyph: &str, on: bool) -> egui::Response {
    let ws = theme::ws(ui);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    let fill = if on {
        ws.primary.gamma_multiply(0.22)
    } else if resp.hovered() {
        ws.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r, 6.0, fill);
    icons::paint(ui.painter(), r, glyph, 17.0, if on { ws.primary } else { ws.text });
    resp
}

/// A colour swatch.
fn swatch(ui: &mut egui::Ui, c: Color32, on: bool) -> egui::Response {
    let ws = theme::ws(ui);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::click());
    ui.painter().circle_filled(r.center(), 8.0, c);
    ui.painter().circle_stroke(r.center(), 8.0, Stroke::new(1.0_f32, ws.divider));
    if on || resp.hovered() {
        ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(1.5_f32, if on { ws.primary } else { ws.muted }));
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Object {
        Object::new(Layer::Objects, x, y, w, h, Kind::Shape { shape: ShapeKind::Rect, stroke: Rgba::WHITE, fill: Rgba::TRANSPARENT, width: 2.0 })
    }

    #[test]
    fn the_top_object_is_hit_and_lines_only_near_them() {
        let mut s = Scene::new("b", SceneKind::Board);
        let (a, b) = (rect(0.0, 0.0, 100.0, 100.0), rect(20.0, 0.0, 100.0, 100.0));
        let filled = Object::new(Layer::Objects, 0.0, 400.0, 100.0, 100.0, Kind::Shape { shape: ShapeKind::Rect, stroke: Rgba::WHITE, fill: Rgba::WHITE, width: 2.0 });
        let line = Object::new(Layer::Objects, 0.0, 200.0, 100.0, 100.0, Kind::Line { points: vec![[-50.0, -50.0], [50.0, 50.0]], color: Rgba::WHITE, width: 2.0, arrow: false });
        for o in [&a, &b, &filled, &line] {
            s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).unwrap();
        }
        // An outline-only rectangle takes clicks on its lines only (e20bdc1).
        assert_eq!(Canvas::hit(&s, [-40.0, 0.0], 1.0), None, "inside an unfilled rectangle, away from its lines");
        assert_eq!(Canvas::hit(&s, [-50.0, 0.0], 1.0), Some(a.id), "on its outline");
        assert_eq!(Canvas::hit(&s, [70.0, 10.0], 1.0), Some(b.id), "on the other's outline");
        // A filled one: anywhere inside.
        assert_eq!(Canvas::hit(&s, [0.0, 400.0], 1.0), Some(filled.id));
        assert_eq!(Canvas::hit(&s, [0.0, 200.0], 1.0), Some(line.id));
        assert_eq!(Canvas::hit(&s, [40.0, 160.0], 1.0), None, "inside the line's box but far from it");
    }

    #[test]
    fn text_sizes_scale_letters_and_box() {
        let t = Object::new(Layer::Objects, 150.0, 0.0, 300.0, 33.6, Kind::Text { text: "Hi".into(), size: 24.0, color: Rgba::WHITE });
        let l = text_sized(&t, 48.0);
        assert!(matches!(l.kind, Kind::Text { size, .. } if size == 48.0));
        assert_eq!((l.w, l.h), (600.0, 67.2));
        assert_eq!((l.x - l.w / 2.0, l.y - l.h / 2.0), (t.x - t.w / 2.0, t.y - t.h / 2.0), "the top left stays");
        // Dragging the bottom edge down to twice the height: twice the letters.
        let b = t.bounds();
        let d = resized(&t, 5, [t.x, b[1] + 2.0 * t.h], false);
        assert!(matches!(d.kind, Kind::Text { size, .. } if (size - 48.0).abs() < 1e-9), "{:?}", d.kind);
        // Only wider: the letters stay.
        let w = resized(&t, 3, [b[2] + 100.0, t.y], false);
        assert!(matches!(w.kind, Kind::Text { size, .. } if size == 24.0));
    }

    #[test]
    fn resizing_keeps_the_opposite_corner_and_pictures_keep_their_shape() {
        let o = rect(0.0, 0.0, 100.0, 50.0);
        let n = resized(&o, 4, [100.0, 100.0], false);
        assert_eq!(n.bounds(), [-50.0, -25.0, 100.0, 100.0]);
        let mut pic = o.clone();
        pic.kind = Kind::Image { image: Default::default() };
        let n = resized(&pic, 4, [150.0, 100.0], false);
        assert!(((n.w / n.h) - 2.0).abs() < 1.0e-9, "{} x {}", n.w, n.h);
        assert_eq!([n.bounds()[0], n.bounds()[1]], [-50.0, -25.0]);
    }
}
