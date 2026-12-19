//! The Workspace's Play screen ("At the table") for a character in
//! career mode: the condition monitor and Edge, initiative, quick rolls,
//! weapons with their ammunition, the Matrix device, vehicles, gear at
//! hand and the session notes; in the inspector, the character's dice
//! roller and its recent rolls. Every block can pop out ([`Panel`]).
//!
//! A child module of `view` (declared there with `#[path]`) so it can
//! use the view's state. It only draws: changes are the commands the
//! Classic tabs and the item pane run (`play_ui` for ammunition), rolls
//! go to the character's own [`DiceRoller`].
//!
//! A character of an online campaign reports every roll to the GM's app
//! ([`CharacterView::report_rolls`]: with what it was rolled for, the
//! dice, the limit and the Rule of Six), and its inspector shows the
//! table's rolls ([`Panel::Table`]): the player's own, the GM's open ones
//! and, when the GM allows it, the other players'.

use std::collections::HashMap;

use chummer_core::campaign::boosts::{self, Suggestion};
use chummer_core::campaign::damage::Attack;
use chummer_core::campaign::Combatant;
use chummer_core::command::Command;
use chummer_core::lang::Language;
use chummer_core::play::{ammo, choke, matrix, vehicle};
use chummer_core::sections;
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

use super::{CharacterView, Tab};
use crate::campaign_ui::{self, DamageForm};
use crate::dice_ui::{DiceRoller, Outcome};
use crate::doc::Backend;
use crate::gm_screen::rolls::GmRoll;
use crate::pdf_ui::Status;
use crate::theme;
use crate::workspace::popout::{Panel as Block, PopKey, PopOuts};
use crate::workspace::widgets::{self, CmClick, Look, Track};
use crate::workspace::{icons, DocKey, PanelId, Section};

/// A block of the Play screen; each can pop out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The condition monitor, damage and Edge (pops out as
    /// `PanelId::Condition`).
    Condition,
    Initiative,
    /// The quick-roll tiles.
    Rolls,
    Weapons,
    /// Consumables.
    AtHand,
    /// The spells the character sustains.
    Sustaining,
    Matrix,
    Vehicles,
    Notes,
    /// Inspector: the dice roller.
    Roller,
    /// Inspector: the recent rolls.
    Log,
    /// Inspector, online campaigns: the rolls at the table.
    Table,
}

impl Panel {
    /// The title (English; goes through `lang.tr`).
    pub fn title(self) -> &'static str {
        match self {
            Panel::Condition => "Condition Monitor",
            Panel::Initiative => "Initiative",
            Panel::Rolls => "Quick rolls",
            Panel::Weapons => "Weapons",
            Panel::AtHand => "At hand",
            Panel::Sustaining => "Sustaining",
            Panel::Matrix => "Matrix",
            Panel::Vehicles => "Drones & Vehicles",
            Panel::Notes => "Session notes",
            Panel::Roller => "Dice Roller",
            Panel::Log => "Recent rolls",
            Panel::Table => "Campaign chat",
        }
    }

    /// Its pop-out id.
    pub fn id(self) -> PanelId {
        match self {
            Panel::Condition => PanelId::Condition,
            p => PanelId::Play(p),
        }
    }
}

/// Initiative rolled at the table: the character as a combatant (its
/// score, dice and initiative adjustments), the combat turn and the pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Init {
    c: Combatant,
    /// Combat turns rolled; 0 before the first roll.
    round: u32,
    pass: u32,
}

impl Init {
    /// Whether there is another pass.
    fn has_next(&self) -> bool {
        self.round > 0 && self.c.score - 10 > 0
    }

    fn next_pass(&mut self) {
        self.c.next_pass();
        self.pass += 1;
    }

    /// A new combat turn with the sheet's `base` and `dice`: adjustments
    /// that ran out go. Returns the score bonus of those left and the
    /// dice to roll (the character's, then the adjustments').
    fn start_turn(&mut self, base: i32, dice: u32) -> (i32, u32) {
        self.round += 1;
        self.pass = 1;
        self.c.base = base;
        self.c.dice = dice;
        self.c.start_round(self.round);
        let (own, extra) = self.c.dice_plan();
        (self.c.adjust.iter().map(|a| a.score).sum(), own + extra.iter().sum::<u32>())
    }
}

/// The Play screen's state of a character, for this session.
#[derive(Default)]
pub struct PlayState {
    /// The character's own roller and roll log.
    pub roller: DiceRoller,
    init: Init,
    /// The typed-in initiative adjustment.
    adjust_form: crate::init_adjust::AdjustForm,
    /// The character's conditional initiative bonuses, per revision.
    boosts: crate::memo::Memo<(), Vec<Suggestion>>,
    /// The weapon last rolled or fired (highlighted).
    weapon: Option<String>,
    /// Fire mode picked per weapon.
    modes: HashMap<String, ammo::FireMode>,
    /// Range band picked per shotgun with a medium or wide choke (per
    /// shot, so not saved; short by default).
    bands: HashMap<String, choke::Band>,
    /// Ammunition choices and the fire question (`play_ui`).
    ammo: crate::play_ui::PlayPanel,
    /// The weapon whose reload choices are open.
    reloading: Option<String>,
    damage: DamageForm,
    /// What the weapon cards show of each weapon's ammunition, by guid,
    /// once per revision.
    ammo_info: crate::memo::Memo<String, AmmoInfo>,
    /// The revision for which every card's `ammo_info` was worked out in
    /// one go (`play_weapons`).
    ammo_filled: std::cell::Cell<Option<u64>>,
    /// The table's rolls as last read from the campaign replica, with the
    /// replica's roll revision.
    table: Option<(u64, Vec<GmRoll>)>,
    /// Online: the next rolls are shown to the GM only.
    pub roll_private: bool,
    /// Online: the next roll only: private or not (a request's buttons).
    pub next_private: Option<bool>,
    /// Online: the GM's roll request (its chat line) the next roll
    /// answers.
    pub answering: Option<u64>,
    /// The campaign chat's composer.
    pub chat: crate::gm_screen::chat::ChatState,
    /// Biofeedback to resist after a jumped-in vehicle took damage:
    /// (vehicle name, DV, Physical).
    biofeedback: Option<(String, i32, bool)>,
    /// Which initiative the block rolls: 0 physical, 1 astral, 2 Matrix
    /// cold-sim, 3 Matrix hot-sim.
    init_kind: usize,
    /// The chat lines as last copied: (chat revision, lines, pending).
    chat_lines: (u64, Vec<chummer_sync::msg::ChatLine>, usize),
}

/// A weapon's ammunition as its card shows it.
#[derive(Clone)]
struct AmmoInfo {
    capacity: i32,
    modes: Vec<ammo::FireMode>,
    loaded: Option<String>,
    loose: f64,
}

impl CharacterView {
    pub(super) fn play_memo_clear(&self) {
        self.play.ammo_info.clear();
        self.play.ammo_filled.set(None);
    }

    fn ammo_info(&self, w: &Element) -> AmmoInfo {
        let work = || AmmoInfo {
            capacity: ammo::capacity(&self.doc, w),
            modes: ammo::FireMode::ALL.into_iter().filter(|m| ammo::allows(&self.doc, w, *m)).collect(),
            loaded: ammo::loaded(&self.doc, w).map(|g| g.get("name")),
            loose: ammo::reloadable(&self.doc, Some(&self.store), &w.get("guid")).iter().map(|c| c.2).sum(),
        };
        let guid = w.get("guid");
        if guid.is_empty() {
            return work();
        }
        self.play.ammo_info.get(self.doc.revision(), guid, work)
    }
}

/// Gear categories shown "at hand": what is used up at the table.
const CONSUMABLES: &[&str] = &["Biotech", "Drugs", "Toxins", "Chemicals", "Explosives", "Custom Drug"];

/// Short fire-mode labels for the segmented switch.
fn mode_code(m: ammo::FireMode) -> &'static str {
    match m {
        ammo::FireMode::SingleShot => "SS",
        ammo::FireMode::ShortBurst => "SB",
        ammo::FireMode::LongBurst => "LB",
        ammo::FireMode::FullBurst => "FB",
        ammo::FireMode::Suppressive => "SF",
    }
}

/// The time of a log entry ("20:41").
fn clock(at: i64) -> String {
    let t = crate::history_ui::short_time(at);
    t.get(t.len().saturating_sub(5)..).unwrap_or("").to_owned()
}

/// What a header button asks for.
enum Ask {
    Skills,
    ResetEdge,
    ClearLog,
}

impl CharacterView {
    fn play_key(&self, p: Panel) -> PopKey {
        PopKey::new(DocKey::Character(self.ws_id), p.id())
    }

    /// The Play screen. Returns true if the character changed.
    pub fn ws_play(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, pops: &mut PopOuts) -> bool {
        let mut changed = false;
        egui::ScrollArea::vertical().id_salt("ws_play").auto_shrink([false, false]).show(ui, |ui| {
            let total = ui.available_width();
            let right = 330.0_f32.min((total * 0.4).max(240.0));
            let left = (total - right - 12.0).max(300.0);
            let top = ui.cursor().min;
            // Two columns, each clipped to its own width.
            let column = |ui: &mut egui::Ui, x: f32, w: f32, gap: f32| {
                let rect = egui::Rect::from_min_size(egui::pos2(top.x + x, top.y), egui::vec2(w, f32::INFINITY));
                let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("ws_play_column", x as i32)).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                c.set_clip_rect(ui.clip_rect().intersect(rect.expand2(egui::vec2(1.0, 0.0))));
                c.set_width(w);
                c.spacing_mut().item_spacing.y = gap;
                c
            };
            let mut l = column(ui, 0.0, left, 12.0);
            for p in [Panel::Condition, Panel::Initiative, Panel::Rolls] {
                changed |= self.play_block(&mut l, p, lang, status, pops);
            }
            let side: Vec<Panel> = [Panel::Sustaining, Panel::AtHand, Panel::Matrix].into_iter().filter(|p| self.play_has(*p, lang)).collect();
            if !side.is_empty() {
                let w = ((left - 12.0 * (side.len() as f32 - 1.0)) / side.len() as f32).floor();
                let row_top = l.cursor().min;
                let mut bottom = row_top.y;
                for (k, p) in side.into_iter().enumerate() {
                    let rect = egui::Rect::from_min_size(egui::pos2(row_top.x + k as f32 * (w + 12.0), row_top.y), egui::vec2(w, f32::INFINITY));
                    let mut c = l.new_child(egui::UiBuilder::new().id_salt(("ws_play_side", k)).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    c.set_width(w);
                    changed |= self.play_block(&mut c, p, lang, status, pops);
                    bottom = bottom.max(c.min_rect().bottom());
                }
                l.allocate_space(egui::vec2(left, bottom - row_top.y));
            }
            changed |= self.play_block(&mut l, Panel::Notes, lang, status, pops);
            let mut r = column(ui, left + 12.0, right, 8.0);
            changed |= self.play_block(&mut r, Panel::Weapons, lang, status, pops);
            if self.play_has(Panel::Vehicles, lang) {
                r.add_space(4.0);
                changed |= self.play_block(&mut r, Panel::Vehicles, lang, status, pops);
            }
            let height = l.min_rect().bottom().max(r.min_rect().bottom()) - top.y;
            ui.allocate_space(egui::vec2(total, height));
        });
        self.report_rolls();
        changed
    }

    /// The session of the character's online campaign, for a player.
    /// The label of the newest roll in the Play screen's roller.
    /// Set the roller's pool as if typed.
    #[cfg(test)]
    pub(crate) fn ws_roller_typed(&mut self) {
        self.play.roller.manual = true;
    }

    #[cfg(test)]
    pub(crate) fn ws_last_roll_label(&self) -> Option<String> {
        self.play.roller.last().map(|e| e.label.clone())
    }

    fn player_session(&self) -> Option<(chummer_sync::PlayerSession, chummer_sync::CharacterId)> {
        match self.doc.backend() {
            Some(Backend::Player { session, id }) => Some((session.clone(), id.clone())),
            _ => None,
        }
    }

    /// Rolls made since the last call go to the GM's app when the
    /// character is in an online campaign (a log next to the character:
    /// nothing about it changes). Made here, so the GM takes them on
    /// trust; the hits are worked out from the dice. On the GM's own app
    /// (a member's tab) they join the campaign's roll log as the GM's.
    pub fn report_rolls(&mut self) {
        let new = self.play.roller.take_new();
        if new.is_empty() {
            return;
        }
        for rec in new.iter().filter_map(|e| e.record()) {
            if let Some(b) = self.doc.backend() {
                // The GM rolling on a member's own tab: shown to the
                // players only when the campaign shows the GM's rolls.
                let private = b.is_gm() && !b.session().try_replica().and_then(|r| r.gm_state().map(|g| g.roll_settings.show_gm_rolls)).unwrap_or(false);
                let private = private || self.play.next_private.take().unwrap_or(self.play.chat.private || self.play.roll_private);
                b.session().roll_as(Some(b.id().clone()), None, rec, private, self.play.answering.take());
            }
        }
    }

    /// Whether a block has something to show.
    fn play_has(&self, p: Panel, lang: &Language) -> bool {
        match p {
            Panel::AtHand => !self.at_hand(lang).is_empty(),
            Panel::Sustaining => !self.sheet.sustained.is_empty() || !chummer_core::play::sustain::sustainable(&self.doc).is_empty(),
            Panel::Matrix => self.play_device().is_some(),
            Panel::Vehicles => !self.doc.items("vehicles", "vehicle").is_empty(),
            Panel::Table => self.player_session().is_some(),
            _ => true,
        }
    }

    /// One block, docked: its header and, unless it is out, its body.
    fn play_block(&mut self, ui: &mut egui::Ui, p: Panel, lang: &Language, status: &mut Status, pops: &mut PopOuts) -> bool {
        let ws = theme::ws(ui);
        let key = self.play_key(p);
        let title = lang.tr(p.title());
        let block = match p {
            Panel::Rolls | Panel::Notes | Panel::Weapons | Panel::Vehicles => Block::bare(key, &title),
            Panel::Roller | Panel::Log | Panel::Table => Block::inspector(key, &title),
            _ => Block::card(key, &title),
        };
        // Header contents, worked out before the body borrows the view.
        let s = &self.sheet;
        let note = match p {
            Panel::Condition => Some(lang.tr("Click a box to mark it; click again to clear.")),
            Panel::Initiative => (self.play.init.round > 0).then(|| lang.tr_fmt("Pass {0}", &[&self.play.init.pass])),
            Panel::Rolls => Some(match (s.wound_modifier, s.sustain_modifier) {
                (0, 0) => lang.tr("click to roll"),
                (w, 0) => format!("{} · {} {}", lang.tr("click to roll"), lang.tr("CM Penalty:"), w),
                (0, sus) => format!("{} · {}", lang.tr("click to roll"), lang.tr_fmt("Sustaining {0}", &[&sus])),
                (w, sus) => format!("{} · {} {} · {}", lang.tr("click to roll"), lang.tr("CM Penalty:"), w, lang.tr_fmt("Sustaining {0}", &[&sus])),
            }),
            Panel::Sustaining => (s.sustain_modifier != 0).then(|| lang.tr_fmt("{0} dice on all tests", &[&s.sustain_modifier])),
            _ => None,
        };
        let mono = (p == Panel::Initiative).then(|| format!("{} + {}d6", s.initiative, s.initiative_dice));
        let has_log = !self.play.roller.history().is_empty();
        let mut ask = None;
        let mut asked = None;
        let mut changed = false;
        block.show(
            ui,
            pops,
            lang,
            |ui| {
                match p {
                    Panel::Rolls => {
                        if widgets::button(ui, Some(icons::LIGHTNING), &lang.tr("Skills"), Look::Ghost, 22.0).clicked() {
                            asked = Some(Ask::Skills);
                        }
                    }
                    Panel::Log if has_log => {
                        // The log has no undo: a second click clears it.
                        let cid = egui::Id::new("ws_play_clear_log");
                        let armed: bool = ui.data(|d| d.get_temp(cid)).unwrap_or(false);
                        let (label, look) = if armed { (lang.tr("Click again to clear"), Look::Danger) } else { (lang.tr("Clear"), Look::Ghost) };
                        let r = widgets::button(ui, Some(icons::TRASH), &label, look, 22.0);
                        if r.clicked() {
                            if armed {
                                asked = Some(Ask::ClearLog);
                            }
                            ui.data_mut(|d| d.insert_temp(cid, !armed));
                        } else if armed && !r.hovered() && ui.input(|i| i.pointer.any_click()) {
                            ui.data_mut(|d| d.insert_temp(cid, false));
                        }
                    }
                    _ => {}
                }
                if let Some(n) = &note {
                    ui.label(RichText::new(n).size(11.5).color(ws.muted));
                }
                if let Some(m) = &mono {
                    ui.add_space(4.0);
                    ui.label(widgets::mono(m, 12.0, ws.muted));
                }
            },
            |ui| changed |= self.ws_play_body(ui, p, lang, status, &mut ask),
        );
        match ask.or(asked) {
            Some(Ask::Skills) => self.tab = Tab::Skills,
            Some(Ask::ResetEdge) => changed |= self.doc.set(Command::RefreshEdge),
            Some(Ask::ClearLog) => self.play.roller = DiceRoller::default(),
            None => {}
        }
        changed
    }

    /// A block's contents (docked or in its own window). Returns true if
    /// the character changed.
    fn ws_play_body(&mut self, ui: &mut egui::Ui, p: Panel, lang: &Language, status: &mut Status, ask: &mut Option<Ask>) -> bool {
        let _s = crate::trace::span(p.title());
        match p {
            Panel::Condition => self.play_condition(ui, lang, ask),
            Panel::Initiative => {
                self.play_initiative(ui, lang);
                false
            }
            Panel::Rolls => {
                self.play_rolls(ui, lang);
                false
            }
            Panel::Weapons => self.play_weapons(ui, lang, status),
            Panel::AtHand => self.play_at_hand(ui, lang),
            Panel::Sustaining => self.play_sustaining(ui, lang),
            Panel::Matrix => self.play_matrix(ui, lang),
            Panel::Vehicles => self.play_vehicles(ui, lang, status),
            Panel::Notes => self.play_notes(ui, lang),
            Panel::Roller => {
                self.play_roller(ui, lang);
                false
            }
            Panel::Log => {
                self.play_log(ui, lang);
                false
            }
            Panel::Table => {
                self.play_chat(ui, lang);
                false
            }
        }
    }

    /// A block in its own window. Returns true if the character changed.
    pub fn ws_play_panel(&mut self, ui: &mut egui::Ui, p: Panel, lang: &Language, status: &mut Status) -> bool {
        let mut ask = None;
        let changed = self.ws_play_body(ui, p, lang, status, &mut ask);
        self.report_rolls();
        match ask {
            Some(Ask::ResetEdge) => self.doc.set(Command::RefreshEdge) || changed,
            Some(Ask::ClearLog) => {
                self.play.roller = DiceRoller::default();
                changed
            }
            Some(Ask::Skills) | None => changed,
        }
    }

    /// The Play screen's inspector: the dice roller and the recent rolls.
    pub fn ws_play_inspector(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, pops: &mut PopOuts) -> bool {
        let mut changed = false;
        for p in [Panel::Roller, Panel::Log, Panel::Table] {
            if self.play_has(p, lang) {
                changed |= self.play_block(ui, p, lang, status, pops);
            }
        }
        self.report_rolls();
        changed
    }

    // ----- condition -----

    fn play_condition(&mut self, ui: &mut egui::Ui, lang: &Language, ask: &mut Option<Ask>) -> bool {
        let ws = theme::ws(ui);
        let s = self.sheet.clone();
        let mut changed = false;
        let (plabel, slabel) = crate::ai_ui::cm_labels(&self.doc, lang);
        let physical = Track { label: plabel, color: ws.physical, boxes: s.physical_cm, filled: chummer_core::play::ai::physical_filled(&self.doc), threshold: s.cm_threshold };
        let stun = Track { label: slabel, color: ws.stun, boxes: s.stun_cm, filled: chummer_core::play::ai::stun_filled(&self.doc), threshold: if self.doc.is_ai() { 0 } else { s.cm_threshold } };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let top = ui.cursor().top();
            match widgets::condition_monitor(ui, "ws_cm", &physical, &stun, s.cm_overflow, &lang.tr("Overflow")) {
                Some(CmClick::Physical(n)) => changed |= self.doc.set(Command::SetPhysicalDamage { filled: n }),
                Some(CmClick::Stun(n)) => changed |= self.doc.set(Command::SetStunDamage { filled: n }),
                None => {}
            }
            let height = (ui.min_rect().bottom() - top).max(100.0);
            widgets::divider(ui, Some(height));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let penalty = format!("{} {}", lang.tr("CM Penalty:"), s.wound_modifier);
                    if s.wound_modifier != 0 {
                        widgets::tag(ui, &penalty, ws.warning, ws.warning);
                    } else {
                        ui.label(RichText::new(penalty).size(11.5).color(ws.muted));
                    }
                    sustain_tag(ui, &s, lang);
                    ui.label(RichText::new(format!("{} {}", lang.tr("Armor"), s.armor)).size(11.5).color(ws.muted));
                });
                changed |= self.play_damage(ui, lang);
                if self.doc.created {
                    widgets::divider(ui, None);
                    let total = s.attr("EDG").max(0);
                    let used = self.doc.doc.get_i32("edgeused").unwrap_or(0).clamp(0, total);
                    let available = total - used;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(RichText::new(lang.tr("Edge")).font(widgets::bold(12.5)).color(ws.text));
                        let tip = |n: i32, on: bool| format!("{} {n} / {total}: {}", lang.tr("Edge"), if on { lang.tr("available") } else { lang.tr("spent") });
                        if let Some(a) = widgets::edge_boxes(ui, "ws_edge", total, available, tip) {
                            changed |= self.doc.set(Command::SetEdgeUsed { used: total - a });
                        }
                        ui.label(widgets::mono(format!("{available}/{total}"), 11.5, ws.muted));
                        if widgets::icon_button(ui, icons::ARROWS_CLOCKWISE, 24.0).on_hover_text(lang.tr("Reset")).clicked() {
                            *ask = Some(Ask::ResetEdge);
                        }
                    });
                }
            });
        });
        changed
    }

    /// Damage taken: a code like 6P or 4S AP-2, soaked (rolled or not) as
    /// on the GM screen.
    fn play_damage(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(widgets::overline(&lang.tr("Damage"), &ws));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let r = ui.add(egui::TextEdit::singleline(&mut self.play.damage.code).hint_text("6P").desired_width(80.0).font(egui::TextStyle::Monospace));
                let parsed = Attack::parse(&self.play.damage.code);
                if parsed.is_none() {
                    r.on_hover_text(lang.tr("Damage code, e.g. 8P AP-2 or 6S"));
                }
                widgets::check(ui, &mut self.play.damage.soak_roll, &lang.tr("Soak roll"));
                let apply = ui.add_enabled_ui(parsed.is_some(), |ui| widgets::button(ui, None, &lang.tr("Apply"), Look::Secondary, 26.0)).inner.clicked();
                if let (true, Some(a)) = (apply, parsed) {
                    let (t, r) = campaign_ui::damage_character(self.play.roller.rng(), a, &self.doc, &self.sheet, self.play.damage.soak_roll);
                    if let Some((pool, roll)) = r.soak.clone() {
                        self.play.roller.logged(&lang.tr("Soak"), pool, roll);
                    }
                    self.play.roller.note(&lang.tr("Damage"), r.text.clone());
                    for c in campaign_ui::damage_commands(&t, &r) {
                        changed |= self.doc.set(c);
                    }
                }
            });
        });
        changed
    }

    // ----- initiative -----

    fn play_initiative(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        // Which initiative: physical, astral (awakened), Matrix (with a device).
        let s = &self.sheet;
        let mut kinds: Vec<(usize, String, i32, i32)> = vec![(0, lang.tr("Physical"), s.initiative, s.initiative_dice)];
        if s.attr("MAG") > 0 {
            kinds.push((1, lang.tr("Astral"), s.astral_initiative, s.astral_initiative_dice));
        }
        if matrix::shown_device(&self.doc).is_some() || self.doc.is_ai() {
            kinds.push((2, lang.tr("Cold-sim"), s.matrix_cold_initiative, s.matrix_cold_dice));
            kinds.push((3, lang.tr("Hot-sim"), s.matrix_hot_initiative, s.matrix_hot_dice));
        }
        if !kinds.iter().any(|k| k.0 == self.play.init_kind) {
            self.play.init_kind = 0;
        }
        if kinds.len() > 1 {
            let tips: Vec<String> = kinds.iter().map(|k| format!("{} + {}d6", k.2, k.3)).collect();
            let items: Vec<(&str, &str)> = kinds.iter().zip(&tips).map(|(k, t)| (k.1.as_str(), t.as_str())).collect();
            let at = kinds.iter().position(|k| k.0 == self.play.init_kind).unwrap_or(0);
            if let Some(i) = ui.push_id("init_kind", |ui| widgets::segmented(ui, &items, at, 22.0)).inner {
                self.play.init_kind = kinds[i].0;
            }
        }
        let kind = kinds.iter().find(|k| k.0 == self.play.init_kind).cloned().unwrap_or_else(|| kinds[0].clone());
        let (base, dice) = (kind.2, kind.3.max(1) as u32);
        let mut roll = false;
        let mut next = false;
        let mut reset = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let i = &self.play.init;
            if i.round > 0 {
                ui.label(widgets::mono(i.c.score.to_string(), 28.0, ws.accent));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let d: Vec<String> = i.c.rolled.iter().map(u8::to_string).collect();
                    let extra: i32 = i.c.adjust.iter().map(|a| a.applied).sum();
                    let shown = if extra == 0 { format!("{} + [{}]", i.c.base, d.join(" ")) } else { format!("{} + [{}] {:+}", i.c.base, d.join(" "), extra) };
                    ui.label(RichText::new(shown).size(11.5).color(ws.muted));
                    let after = if i.has_next() { lang.tr_fmt("next pass at {0}", &[&(i.c.score - 10)]) } else { lang.tr("last pass") };
                    ui.label(RichText::new(after).size(11.5).color(ws.muted));
                });
            } else {
                ui.label(widgets::mono("—", 28.0, ws.muted));
                ui.label(RichText::new(lang.tr("Roll at the start of each combat turn.")).size(11.5).color(ws.muted));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let any = self.play.init.round > 0;
                if ui.add_enabled_ui(any, |ui| widgets::icon_button(ui, icons::ARROW_COUNTER_CLOCKWISE, 26.0)).inner.on_hover_text(lang.tr("Reset")).clicked() {
                    reset = true;
                }
                let can_next = self.play.init.has_next();
                if ui.add_enabled_ui(can_next, |ui| widgets::button(ui, None, &format!("{} −10", lang.tr("Next pass")), Look::Secondary, 26.0)).inner.on_hover_text(lang.tr("Everyone loses 10")).clicked() {
                    next = true;
                }
                if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr("Roll"), Look::Primary, 26.0).clicked() {
                    roll = true;
                }
            });
        });
        // The bonuses the sheet does not count: chips, and the menu that
        // adds one (the character's own, or typed in).
        let boosts = self.play.boosts.get(self.doc.revision(), (), || boosts::suggestions(&self.doc, &self.sheet, &self.store));
        let mut add = None;
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            remove = crate::init_adjust::chips(ui, lang, &self.play.init.c.adjust);
            ui.push_id("play_adjust", |ui| {
                add = crate::init_adjust::button(ui, lang, &mut self.play.adjust_form, &boosts, &self.play.init.c.adjust, format!("{} {}", icons::LIGHTNING, lang.tr("Adjust")));
            });
        });
        if roll {
            let i = &mut self.play.init;
            let (bonus, n) = i.start_turn(base, dice);
            let what = if kind.0 == 0 { lang.tr("Initiative") } else { format!("{} · {}", lang.tr("Initiative"), kind.1) };
            let label = if i.c.adjust.is_empty() { what } else { format!("{what} ({})", i.c.adjust.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join(", ")) };
            // One roll for the log (and the GM): every die, every bonus.
            let (_, rolled) = self.play.roller.initiative(&label, base.saturating_add(bonus), n);
            self.play.init.c.take_roll(rolled);
        }
        if next {
            self.play.init.next_pass();
        }
        if reset {
            self.play.init.round = 0;
            self.play.init.pass = 0;
            // As the GM's Reset: those until removed stay (× takes them).
            self.play.init.c.reset();
        }
        if let Some(k) = remove {
            self.play.init.c.remove_adjust(k);
        }
        if let Some(a) = add {
            let i = &mut self.play.init;
            let before = i.c.score;
            let text = crate::init_adjust::chip_text(&a, lang);
            i.c.add_adjust(a, i.round, i.pass, self.play.roller.rng());
            if i.round > 0 {
                let after = i.c.score;
                self.play.roller.note(&lang.tr("Initiative"), format!("{text}: {before} → {after}"));
            }
        }
    }

    // ----- quick rolls -----

    /// The tiles: the table's pools, the best skills, the weapons, as
    /// (label, pool, pool with the specialization, limit).
    fn play_pools(&self, lang: &Language) -> Vec<(String, i32, Option<i32>, Option<i32>)> {
        // (A weapon's roll is its card's Roll, under Weapons: one place.)
        campaign_ui::quick_pools(&self.doc, &self.sheet, lang, 8).into_iter().map(|p| (p.label, p.pool, p.spec, None)).collect()
    }

    fn play_rolls(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let pools = self.play_pools(lang);
        let gap = 5.0;
        let cols = if ui.available_width() < 420.0 { 2 } else { 4 };
        let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let mut roll = None;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
            for row in pools.chunks(cols) {
                ui.horizontal(|ui| {
                    for (label, pool, spec, limit) in row {
                        let shown = match (spec, limit) {
                            (Some(s), _) => format!("{pool} ({s})"),
                            (None, Some(l)) => format!("{pool} [{l}]"),
                            _ => pool.to_string(),
                        };
                        let mut tip = lang.tr_fmt("Roll {0} dice", &[pool]);
                        if let Some(l) = limit {
                            tip = format!("{tip}, {}", lang.tr_fmt("limit {0}", &[l]));
                        }
                        if let Some(s) = spec {
                            tip = format!("{tip}\n{}", lang.tr_fmt("Shift+click: {0} dice, with your specialization", &[s]));
                        }
                        let r = widgets::roll_tile(ui, label, &shown, w, 28.0).on_hover_text(tip);
                        if r.clicked() {
                            let with_spec = ui.input(|i| i.modifiers.shift);
                            let n = if with_spec { spec.unwrap_or(*pool) } else { *pool };
                            let label = if with_spec && spec.is_some() { format!("{label} · {}", lang.tr("Specialization")) } else { label.clone() };
                            roll = Some((label, n, *limit));
                        }
                    }
                });
            }
        });
        if let Some((label, pool, limit)) = roll {
            self.play.roller.roll_as(&label, pool.max(0) as u32, limit.map(|l| l.max(0) as u32));
        }
    }

    // ----- weapons -----

    fn play_weapons(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status) -> bool {
        let ws = theme::ws(ui);
        let mut changed = false;
        let weapons: Vec<Element> = self.doc.items("weapons", "weapon").into_iter().cloned().collect();
        if weapons.is_empty() {
            ui.label(RichText::new(lang.tr("No weapons.")).size(12.0).color(ws.muted));
        }
        // The cards' ammunition (memoized), worked out in one go with an
        // index of the items: each weapon's otherwise searches the whole
        // character a few times.
        // Once per revision: the index is a walk of the whole character.
        if self.doc.created && self.play.ammo_filled.get() != Some(self.doc.revision()) {
            self.play.ammo_filled.set(Some(self.doc.revision()));
            chummer_core::items::edit::with_index(&self.doc, || {
                for w in weapons.iter().filter(|w| ammo::uses_ammo(w) && !ammo::clips(w).is_empty()) {
                    self.ammo_info(w);
                }
            });
        }
        for w in &weapons {
            // Each card has its own ids (two of the same weapon look alike).
            changed |= ui.push_id(("ws_weapon", w.get("guid")), |ui| self.play_weapon(ui, lang, status, w)).inner;
        }
        self.play_armor(ui, lang);
        self.play_ammunition(ui, lang);
        changed
    }

    fn play_weapon(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, w: &Element) -> bool {
        self.play_weapon_as(ui, lang, status, w, None)
    }

    /// A weapon's card; a drone's weapon rolls `drone`'s attack pool (the
    /// drone's or the rigger's, by its control mode) instead of the
    /// character's own.
    fn play_weapon_as(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, w: &Element, drone: Option<&chummer_core::play::rigging::DronePool>) -> bool {
        let ws = theme::ws(ui);
        let guid = w.get("guid");
        let st = self.weapon_stats(w, false);
        let name = super::display_name(&sections::WEAPONS, w, lang);
        let selected = self.play.weapon.as_deref() == Some(guid.as_str());
        let melee = st.ranges.short.is_empty();
        let mut changed = false;
        // A shotgun's choke: the DV, Accuracy and roll note at the band picked.
        let has_choke = choke::has_choke(w);
        let set = choke::choke(w);
        let band = self.play.bands.get(&guid).copied().unwrap_or_default();
        let effect = set.map(|c| c.effect(band));
        let accuracy = st.accuracy + effect.map_or(0, |e| e.accuracy);
        let damage = effect.map_or_else(|| st.damage.clone(), |e| choke::adjust_damage(&st.damage, e.dv));
        let note = set.map(|c| crate::play_ui::choke_note(lang, c, Some(band)));
        let frame = egui::Frame::new()
            .fill(if selected { ws.selection } else { ws.raised })
            .stroke(egui::Stroke::new(1.0_f32, if selected { ws.primary } else { ws.divider }))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(10, 9));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(13.0)).color(ws.text)).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let look = if selected { Look::Primary } else { Look::Secondary };
                    if let Some(d) = drone {
                        // The drone's attack: its pool and limit, the breakdown on hover.
                        let limit = d.limit.unwrap_or(accuracy);
                        let label = format!("{} {} [{limit}]", lang.tr("Roll"), d.dice);
                        let mut tip: Vec<String> = d.parts.iter().map(|x| format!("{:+}  {}", x.value, lang.tr(&x.label))).collect();
                        tip.push(format!("{}: {}", lang.tr("Limit"), d.limit_parts.iter().map(|x| format!("{} {}", lang.tr(&x.label), x.value)).collect::<Vec<_>>().join(" + ")));
                        tip.extend(d.notes.iter().map(|n| lang.tr(n)));
                        if let Some(b) = &d.blocked {
                            tip.push(lang.tr(b));
                        }
                        let look = if d.blocked.is_some() { Look::Outline } else { look };
                        if widgets::button(ui, Some(icons::DICE_FIVE), &label, look, 24.0).on_hover_text(tip.join("\n")).clicked() {
                            let mut what = d.label.clone();
                            if let Some(n) = &note {
                                what = format!("{what} · {n}");
                            }
                            self.play.roller.roll_as(&what, d.dice.max(0) as u32, Some(limit.max(0) as u32));
                            self.play.weapon = Some(guid.clone());
                        }
                        return;
                    }
                    let label = format!("{} {}", lang.tr("Roll"), st.dice_pool);
                    let mut tip = lang.tr_fmt("Limit {0}", &[&accuracy]);
                    if let Some(spec) = &st.spec {
                        tip = format!("{tip}\n{}", lang.tr_fmt("With the specialization {0}", &[spec]));
                    }
                    if widgets::button(ui, Some(icons::DICE_FIVE), &label, look, 24.0).on_hover_text(tip).clicked() {
                        let mut what = if st.skill.is_empty() { name.clone() } else { format!("{} · {name}", lang.data_name("skills.xml", "", &st.skill)) };
                        // The choke's note goes with the roll to the GM.
                        if let Some(n) = &note {
                            what = format!("{what} · {n}");
                        }
                        self.play.roller.roll_as(&what, st.dice_pool.max(0) as u32, Some(accuracy.max(0) as u32));
                        self.play.weapon = Some(guid.clone());
                    }
                });
            });
            let ap = if st.ap.is_empty() { "-".to_owned() } else { st.ap.clone() };
            let mut parts = vec![damage, format!("{} {ap}", lang.tr("AP")), format!("{} {}", lang.tr("Acc"), accuracy)];
            if let Some(spec) = &st.spec {
                parts.push(format!("{} {spec}", lang.tr("Specialization")));
            }
            if melee {
                parts.push(format!("{} {}", lang.tr("Reach"), st.reach));
            } else {
                let mode = w.get("mode");
                if !mode.is_empty() {
                    parts.push(mode);
                }
                parts.push(format!("{} {}", lang.tr("RC"), st.rc));
            }
            ui.label(RichText::new(parts.join(" · ")).size(11.5).color(ws.muted));
            if has_choke {
                changed |= self.play_choke(ui, lang, status, w, &st, set, band);
            }
            if self.doc.created && ammo::uses_ammo(w) && !ammo::clips(w).is_empty() {
                changed |= self.play_ammo(ui, lang, status, w);
            }
        });
        changed
    }

    /// A shotgun's choke (Narrow / Medium / Wide, saved with the
    /// character) and, for a medium or wide spread, the range band of the
    /// shot (S / M / L / E); each with a tooltip of what it does. The
    /// note below says what the GM applies.
    #[allow(clippy::too_many_arguments)]
    fn play_choke(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, w: &Element, st: &chummer_core::items::weapon::WeaponStats, set: Option<choke::Choke>, band: choke::Band) -> bool {
        let ws = theme::ws(ui);
        let guid = w.get("guid");
        let ranges = crate::play_ui::choke_ranges(st);
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(lang.tr("Choke")).size(11.5).color(ws.muted)).on_hover_text(lang.tr("Click the setting again to clear it (slugs)."));
            let names: Vec<String> = choke::Choke::ALL.iter().map(|c| lang.tr(c.short_label())).collect();
            let tips: Vec<String> = choke::Choke::ALL.iter().map(|c| crate::play_ui::choke_tip(lang, *c, Some(&ranges))).collect();
            let items: Vec<(&str, &str)> = names.iter().zip(&tips).map(|(n, t)| (n.as_str(), t.as_str())).collect();
            let at = set.map_or(usize::MAX, |c| c as usize);
            // Own ids: `segmented` keys its parts by `ui.id()`, which the
            // fire modes' row on this card shares.
            if let Some(i) = ui.push_id("choke", |ui| widgets::segmented(ui, &items, at, 22.0)).inner {
                let cmd = Command::SetChoke { weapon: guid.clone(), choke: crate::play_ui::choke_click(set, i) };
                changed |= self.doc.run(cmd, status).is_some_and(|r| r.changed);
            }
        });
        // Its own row: a card is too narrow for both.
        if set.is_some_and(choke::Choke::by_range) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(lang.tr("Range")).size(11.5).color(ws.muted));
                let tips: Vec<String> = choke::Band::ALL.iter().map(|b| if ranges[*b as usize].is_empty() { lang.tr(b.label()) } else { format!("{}: {} m", lang.tr(b.label()), ranges[*b as usize]) }).collect();
                let items: Vec<(&str, &str)> = choke::Band::ALL.iter().zip(&tips).map(|(b, t)| (&b.label()[..1], t.as_str())).collect();
                if let Some(i) = ui.push_id("choke_band", |ui| widgets::segmented(ui, &items, band as usize, 22.0)).inner {
                    self.play.bands.insert(guid.clone(), choke::Band::ALL[i]);
                }
            });
        }
        if let Some(c) = set {
            ui.label(RichText::new(crate::play_ui::choke_note(lang, c, Some(band))).size(11.0).color(ws.muted));
        }
        changed
    }

    /// Rounds, fire modes, Fire and Reload of a weapon (career mode).
    fn play_ammo(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status, w: &Element) -> bool {
        let ws = theme::ws(ui);
        let guid = w.get("guid");
        let mut changed = false;
        let left = ammo::remaining(w);
        let info = self.ammo_info(w);
        let capacity = info.capacity.max(left);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if capacity > 0 && capacity <= 48 {
                widgets::ammo_pips(ui, left, capacity);
            }
            ui.label(widgets::mono(format!("{left}/{capacity}"), 11.5, ws.muted));
        });
        let modes = info.modes;
        let mode = self.play.modes.get(&guid).copied().filter(|m| modes.contains(m)).or_else(|| modes.first().copied());
        let asking = self.play.ammo.is_for(&guid) && self.play.ammo.asking();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !modes.is_empty() {
                let tips: Vec<String> = modes
                    .iter()
                    .map(|m| {
                        let n = ammo::rounds(w, *m);
                        lang.tr_fmt(m.label(), &[&n, &lang.tr(if n == 1 { "Bullet" } else { "Bullets" })])
                    })
                    .collect();
                let items: Vec<(&str, &str)> = modes.iter().zip(&tips).map(|(m, t)| (mode_code(*m), t.as_str())).collect();
                let at = mode.and_then(|m| modes.iter().position(|x| *x == m)).unwrap_or(0);
                if let Some(i) = widgets::segmented(ui, &items, at, 24.0) {
                    self.play.modes.insert(guid.clone(), modes[i]);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let open = self.play.reloading.as_deref() == Some(guid.as_str());
                let look = if open { Look::Outline } else { Look::Secondary };
                if widgets::button(ui, Some(icons::ARROWS_CLOCKWISE), &lang.tr("Reload"), look, 24.0).clicked() {
                    self.play.reloading = if open { None } else { Some(guid.clone()) };
                    self.play.ammo.for_weapon(&guid);
                }
                let can = left > 0 && mode.is_some() && !asking;
                if ui.add_enabled_ui(can, |ui| widgets::button(ui, Some(icons::CROSSHAIR), &lang.tr("Fire"), Look::Secondary, 24.0)).inner.clicked() {
                    if let Some(m) = mode {
                        self.play.ammo.for_weapon(&guid);
                        changed |= self.play.ammo.fire(&mut self.doc, lang, &guid, m, status);
                        self.play.weapon = Some(guid.clone());
                    }
                }
            });
        });
        if self.play.ammo.is_for(&guid) {
            changed |= self.play.ammo.confirm_ui(ui, &mut self.doc, lang, &guid);
        }
        // What is loaded and what is left to load.
        let slot = ammo::active_slot(w);
        let loaded = info.loaded.unwrap_or_else(|| lang.tr(if left > 0 { "Fed from outside" } else { "Nothing loaded" }));
        let spare = ammo::clips(w).iter().enumerate().filter(|(i, c)| i + 1 != slot && c.count > 0).count();
        let loose = info.loose;
        let mut line = vec![loaded];
        if spare > 0 {
            line.push(lang.tr_fmt("{0} spare clips", &[&spare]));
        }
        if loose > 0.0 {
            line.push(lang.tr_fmt("{0} rounds to reload", &[&chummer_core::improvement::fmt_num(loose)]));
        }
        ui.label(RichText::new(line.join(" · ")).size(11.0).color(ws.muted));
        if self.play.reloading.as_deref() == Some(guid.as_str()) {
            self.play.ammo.for_weapon(&guid);
            let w = w.clone();
            changed |= if ammo::requires_ammo(&w) { self.play.ammo.reload_ui(ui, &mut self.doc, &self.store, lang, &w, status) } else { self.play.ammo.charges_ui(ui, &mut self.doc, lang, &w) };
            if let Some(b) = self.play.ammo.buy_ammo.take() {
                self.ws_buy_ammo(b, lang);
            }
            if changed {
                self.play.reloading = None;
            }
        }
        changed
    }

    /// The armor worn and its total.
    fn play_armor(&self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let worn: Vec<String> = self.doc.items("armors", "armor").into_iter().filter(|a| a.get_bool("equipped").unwrap_or(false)).map(|a| super::display_name(&sections::ARMOR, a, lang)).collect();
        widgets::card_frame(&ws).inner_margin(egui::Margin::same(9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(icons::icon(icons::SHIELD, 14.0, ws.muted));
                let text = if worn.is_empty() { lang.tr("Armor") } else { worn.join(" + ") };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(widgets::mono(self.sheet.armor.to_string(), 13.0, ws.accent));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(ws.text)).truncate());
                    });
                });
            });
        });
    }

    /// Ammunition carried, with the rounds of each.
    fn play_ammunition(&self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        // One line per kind of round, the lots of it added up (six "Spare
        // Clip" lines read as one with their total).
        let mut sums: Vec<(String, f64)> = Vec::new();
        for g in self.doc.items("gears", "gear").into_iter().filter(|g| g.get("category") == "Ammunition") {
            let n = super::display_name(&sections::GEAR, g, lang);
            let q = g.get_f64("qty").unwrap_or(0.0);
            match sums.iter_mut().find(|(x, _)| *x == n) {
                Some(s) => s.1 += q,
                None => sums.push((n, q)),
            }
        }
        let rounds: Vec<(String, String)> = sums.into_iter().map(|(n, q)| (n, chummer_core::improvement::fmt_num(q))).collect();
        if rounds.is_empty() {
            return;
        }
        widgets::card_frame(&ws).inner_margin(egui::Margin::same(9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.label(icons::icon(icons::PACKAGE, 14.0, ws.muted));
                ui.label(RichText::new(lang.tr("Ammunition")).size(12.5).color(ws.text));
            });
            ui.add_space(3.0);
            for (n, q) in rounds {
                widgets::list_row(ui, &n, &q, 20.0, false);
            }
        });
    }

    // ----- sustaining -----

    /// The spells the character sustains, each with its Force (and the
    /// focus that holds it) and a one-click release; under them, a spell
    /// to sustain, its Force and Sustain.
    fn play_sustaining(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        use chummer_core::play::sustain;
        let ws = theme::ws(ui);
        let mut cmd = None;
        // Each on two lines: its name and ×; its Force, what it costs and
        // on whom (a note saved with it).
        for (i, s) in self.sheet.sustained.clone().into_iter().enumerate() {
            let w = ui.available_width();
            if i > 0 {
                let y = ui.cursor().top() + 1.0;
                ui.painter().hline(ui.cursor().left()..=ui.cursor().left() + w, y, egui::Stroke::new(1.0_f32, ws.divider));
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.set_width(w);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr_fmt("Release {0}", &[&s.name])).clicked() {
                        cmd = Some(Command::ReleaseSpell { entry: s.guid.clone() });
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(lang.data_name("spells.xml", "", &s.name)).size(12.5).color(ws.text)).truncate());
                    });
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                let left = ui.cursor().left();
                widgets::small_chip(ui, &lang.tr_fmt("Force {0}", &[&s.force]), ws.text);
                match &s.focus {
                    Some((_, f)) => {
                        widgets::small_chip(ui, &lang.tr("on a focus"), ws.accent).on_hover_text(format!("{f}\n{}", lang.tr_fmt("A sustaining focus holds it: no dice lost ({0}).", &[&sustain::FOCUS_CITE])));
                    }
                    None if s.concentration => {
                        widgets::small_chip(ui, &lang.tr(sustain::CONCENTRATION), ws.accent).on_hover_text(lang.tr_fmt("Focused Concentration sustains one spell up to its rating without a penalty ({0}).", &[&sustain::CONCENTRATION_CITE]));
                    }
                    None => {
                        widgets::small_chip(ui, &format!("\u{2212}{}", sustain::PENALTY), ws.warning).on_hover_text(lang.tr_fmt("{0} dice on all tests while you sustain it ({1}).", &[&-sustain::PENALTY, &sustain::CITE]));
                    }
                }
                let mut note = s.note.clone();
                // Too little room after the chips: on its own line.
                // (The card's width: the wrapped row may offer more.)
                let mut room = w - (ui.cursor().left() - left);
                if room < 90.0 {
                    ui.end_row();
                    room = w;
                }
                let nw = (room - 2.0).clamp(60.0, 220.0);
                if ui.push_id(("ws_sustained_note", &s.guid), |ui| widgets::text_field(ui, &mut note, &lang.tr("on whom"), nw)).inner.changed() {
                    cmd = Some(Command::SetSustainedNote { entry: s.guid.clone(), note });
                }
            });
            ui.add_space(2.0);
        }
        // A spell to sustain: the known Sustained spells, its Force (Magic
        // to start), a focus that can hold it, and Sustain.
        let spells: Vec<(String, String)> = sustain::sustainable(&self.doc).into_iter().map(|e| (e.get("guid"), lang.data_name("spells.xml", "", &e.get("name")))).collect();
        if !spells.is_empty() {
            if !self.sheet.sustained.is_empty() {
                ui.add_space(4.0);
            }
            let id = egui::Id::new(("ws_sustain_pick", self.ws_id()));
            let magic = self.sheet.attr("MAG").max(1);
            let (mut spell, mut force, mut on_focus): (String, i32, bool) = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| (spells[0].0.clone(), magic, false));
            if !spells.iter().any(|(g, _)| *g == spell) {
                spell = spells[0].0.clone();
            }
            let el = self.doc.items("spells", "spell").into_iter().find(|e| e.get("guid") == spell).cloned();
            let foci = el.as_ref().map(|e| sustain::foci_for(&self.doc, e, force)).unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let shown = spells.iter().find(|(g, _)| *g == spell).map(|(_, n)| n.clone()).unwrap_or_default();
                crate::combo::Combo::from_id_salt(("ws_sustain_spell", self.ws_id())).selected_text(shown).width((ui.available_width() - 150.0).clamp(120.0, 220.0)).show_ui(ui, |ui| {
                    for (g, n) in &spells {
                        if crate::combo::selectable_label(ui, *g == spell, n).clicked() {
                            spell = g.clone();
                        }
                    }
                });
                widgets::num_stepper(ui, "ws_sustain_force", &mut force, 1, magic * 2, &lang.tr("Lower Force"), &lang.tr("Raise Force"));
                if let Some((_, fname, _)) = foci.first() {
                    if widgets::toggle_pill(ui, on_focus, &lang.tr("On a focus")).on_hover_text(fname.clone()).clicked() {
                        on_focus = !on_focus;
                    }
                }
                let tip = if on_focus && !foci.is_empty() { lang.tr("A sustaining focus holds it: no dice lost") } else { lang.tr_fmt("{0} dice on all tests while you sustain it ({1}).", &[&-sustain::PENALTY, &sustain::CITE]) };
                if widgets::button(ui, Some(icons::PLUS), &lang.tr("Sustain"), Look::Secondary, 24.0).on_hover_text(tip).clicked() {
                    let focus = foci.first().filter(|_| on_focus).map(|(g, _, _)| g.clone());
                    cmd = Some(Command::SustainSpell { spell: spell.clone(), force, focus });
                    on_focus = false;
                }
            });
            ui.data_mut(|d| d.insert_temp(id, (spell, force, on_focus)));
        } else if self.sheet.sustained.is_empty() {
            ui.label(RichText::new(lang.tr("No spell with a Sustained duration.")).size(11.5).color(ws.muted));
        }
        cmd.is_some_and(|c| self.doc.set(c))
    }

    // ----- at hand -----

    /// Consumables (name, quantity, where they are listed, guid): gear in
    /// the consumable categories, and drugs.
    fn at_hand(&self, lang: &Language) -> Vec<(String, String, Section, String)> {
        let qty = |e: &Element| chummer_core::improvement::fmt_num(e.get_f64("qty").unwrap_or(1.0));
        let mut out: Vec<(String, String, Section, String)> =
            self.doc.items("gears", "gear").into_iter().filter(|g| CONSUMABLES.contains(&g.get("category").as_str())).map(|g| (super::display_name(&sections::GEAR, g, lang), qty(g), Section::Gear(0), g.get("guid"))).collect();
        out.extend(self.doc.items("drugs", "drug").into_iter().map(|d| (d.get("name"), qty(d), Section::Gear(3), d.get("guid"))));
        out
    }

    fn play_at_hand(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let mut show = None;
        let mut used: Option<(String, f64)> = None;
        for (i, (name, qty, section, guid)) in self.at_hand(lang).into_iter().enumerate() {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
                let mut row = ui.new_child(egui::UiBuilder::new().id_salt(("ws_at_hand", i)).max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let ws = theme::ws(&row);
                if i > 0 {
                    row.painter().hline(rect.x_range(), rect.top() + 0.5, egui::Stroke::new(1.0_f32, ws.divider));
                }
                row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if widgets::icon_button(ui, icons::ARROW_RIGHT, 22.0).on_hover_text(lang.tr("Open the item")).clicked() {
                        show = Some((section, guid.clone()));
                    }
                    // Use one: the last one goes (a second click confirms).
                    let n: f64 = qty.parse().unwrap_or(1.0);
                    let cid = egui::Id::new(("ws_use_last", &guid));
                    let armed: bool = ui.data(|d| d.get_temp(cid)).unwrap_or(false);
                    let (label, look) = if n <= 1.0 && armed { (lang.tr("Use the last"), Look::Danger) } else { (lang.tr("Use one"), Look::Secondary) };
                    let tip = if n <= 1.0 { lang.tr("The last one: it is removed (click again)") } else { lang.tr("One fewer") };
                    if widgets::button(ui, Some(icons::MINUS), &label, look, 22.0).on_hover_text(tip).clicked() {
                        if n > 1.0 {
                            used = Some((guid.clone(), n - 1.0));
                        } else if armed {
                            used = Some((guid.clone(), 0.0));
                            ui.data_mut(|d| d.remove::<bool>(cid));
                        } else {
                            ui.data_mut(|d| d.insert_temp(cid, true));
                        }
                    }
                    ui.label(widgets::mono(format!("×{qty}"), 11.5, ws.muted));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&name).size(12.5).color(ws.text)).truncate());
                    });
                });
            });
        }
        if let Some((section, guid)) = show {
            self.ws_show_item(section, &guid);
        }
        match used {
            Some((guid, q)) if q >= 1.0 => self.doc.set(Command::SetItemQuantity { guid, qty: q }),
            Some((guid, _)) => self.doc.set(Command::DeleteItem { guid }),
            None => false,
        }
    }

    // ----- matrix -----

    /// The device shown: the active commlink, else the first commlink.
    fn play_device(&self) -> Option<&Element> {
        matrix::shown_device(&self.doc)
    }

    fn play_matrix(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let Some(dev) = self.play_device().cloned() else { return false };
        let guid = dev.get("guid");
        let s = &self.sheet;
        let mut changed = false;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let w = (ui.available_width() - 70.0).max(100.0);
            ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 3.0;
                let small = |ui: &mut egui::Ui, t: String| ui.add(egui::Label::new(RichText::new(t).size(11.5).color(ws.muted)).truncate());
                ui.add(egui::Label::new(RichText::new(super::display_name(&sections::GEAR, &dev, lang)).size(12.5).color(ws.text)).truncate());
                let attr = |l: &str| matrix::total(&dev, l);
                small(ui, format!("{} {} · A{} S{} D{} F{}", lang.tr("Device Rating"), attr("Device Rating"), attr("Attack"), attr("Sleaze"), attr("Data Processing"), attr("Firewall")));
                small(ui, format!("{} {} + {}d6", lang.tr("Matrix cold-sim"), s.matrix_cold_initiative, s.matrix_cold_dice));
                small(ui, format!("{} {} + {}d6", lang.tr("Matrix hot-sim"), s.matrix_hot_initiative, s.matrix_hot_dice));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let mut wireless = dev.get_bool("wirelesson").unwrap_or(false);
                    if widgets::check(ui, &mut wireless, &lang.tr("Wireless")).changed() {
                        changed |= self.doc.set(Command::SetItemWireless { guid: guid.clone(), on: wireless });
                    }
                    if matrix::is_commlink(&dev) {
                        let mut on = dev.get_bool("active").unwrap_or(false);
                        if widgets::check(ui, &mut on, &lang.tr("Active Commlink")).changed() {
                            changed |= self.doc.set(Command::SetActiveCommlink { device: guid.clone(), on });
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add(egui::Label::new(widgets::overline(&lang.tr("Matrix CM"), &ws)).extend());
                let label = lang.tr("Matrix Condition Monitor");
                if let Some(f) = widgets::small_track(ui, ("ws_mcm", &guid), matrix::condition_monitor(&dev), matrix::filled(&dev), 3, 16.0, ws.accent, &label) {
                    changed |= self.doc.set(Command::SetMatrixDamage { device: guid.clone(), filled: f });
                }
            });
        });
        changed
    }

    // ----- vehicles -----

    fn play_vehicles(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status) -> bool {
        use chummer_core::play::rigging::{self, Mode, Test};
        let ws = theme::ws(ui);
        let mut changed = false;
        let mut open = None;
        let vehicles: Vec<Element> = self.doc.items("vehicles", "vehicle").into_iter().cloned().collect();
        let rig = rigging::rig(&self.doc, self.rules.simple_drones);
        let pools = self.sheet.drones.clone();
        // What the character rigs with, and the rules the pools follow.
        let slaved_n = vehicles.iter().filter(|v| rigging::slaved(v)).count();
        widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(9, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 4.0);
                let rig_text = if rig.control_rig > 0 { lang.tr_fmt("Control rig {0}", &[&rig.control_rig]) } else { lang.tr("No control rig") };
                ui.label(RichText::new(rig_text).size(12.0).color(if rig.control_rig > 0 { ws.text } else { ws.muted })).on_hover_text(lang.tr("Jumped in, the rig adds its rating to the vehicle's limits and lowers Vehicle Test thresholds (SR5 p. 199, 266)."));
                match &rig.rcc {
                    Some(r) => {
                        let t = format!("{} · DP {} · FW {} · {}", r.name, r.data_processing, r.firewall, lang.tr_fmt("{0}/{1} slaved", &[&slaved_n, &r.max_slaved()]));
                        let tip = if r.autosofts.is_empty() { lang.tr("No autosofts running on it.") } else { r.autosofts.iter().map(|a| if a.target.is_empty() { format!("{} {}", a.kind.label(), a.rating) } else { format!("{} {} ({})", a.kind.label(), a.rating, a.target) }).collect::<Vec<_>>().join("\n") };
                        let color = if slaved_n as i32 > r.max_slaved() { ws.warning } else { ws.text };
                        ui.label(RichText::new(t).size(12.0).color(color)).on_hover_text(format!("{}\n{tip}", lang.tr("Shared autosofts (slaved drones that run none of their own use these):")));
                    }
                    None => {
                        ui.label(RichText::new(lang.tr("No rigger command console")).size(12.0).color(ws.muted));
                    }
                }
            });
            // The drone rules are a house rule (Settings › House rules):
            // nothing said by the book; a chip that opens it when simplified.
            if rig.simple {
                let r = widgets::tag(ui, &format!("{}  {}", icons::SLIDERS_HORIZONTAL, lang.tr("Simplified drone rules")), ws.accent, ws.accent.gamma_multiply(0.6));
                let r = ui.interact(r.rect, ui.id().with("ws_simple_drones"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.on_hover_text(lang.tr("An autosoft works for any model or weapon, and a drone without one rolls its Pilot −1. A house rule: click to see it.")).clicked() {
                    crate::settings_ui::request_option(ui.ctx(), "simpledronerules");
                }
            }
        });
        // Biofeedback waiting to be resisted.
        if let Some((name, dv, physical)) = self.play.biofeedback.clone() {
            let pool = rigging::biofeedback_pool(&self.sheet, &rig);
            let dice: i32 = pool.iter().map(|p| p.value).sum();
            widgets::card_frame(&ws).stroke(egui::Stroke::new(1.0_f32, ws.warning)).inner_margin(egui::Margin::symmetric(9, 7)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let kind = if physical { "P" } else { "S" };
                widgets::icon_line(ui, icons::LIGHTNING, &lang.tr_fmt("Biofeedback from {0}: resist {1}{2} with Willpower + Firewall ({3} dice).", &[&name, &dv, &kind, &dice]), ws.warning, ws.text);
                ui.horizontal(|ui| {
                    if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr_fmt("Roll {0}", &[&dice]), Look::Primary, 24.0).clicked() {
                        self.play.roller.roll_as(&format!("{} · {}{} {}", lang.tr("Biofeedback"), dv, kind, name), dice.max(0) as u32, None);
                        self.play.biofeedback = None;
                    }
                    if widgets::button(ui, None, &lang.tr("Dismiss"), Look::Ghost, 24.0).clicked() {
                        self.play.biofeedback = None;
                    }
                });
            });
        }
        for v in &vehicles {
            let guid = v.get("guid");
            let st = chummer_core::items::vehicle::stats_with(v, &self.sheet.vehicle_rules);
            let mode = rigging::mode_of(v);
            let name = super::display_name(&sections::VEHICLES, v, lang);
            let mine: Vec<&rigging::DronePool> = pools.iter().filter(|p| p.vehicle == guid).collect();
            let jumped = mode.jumped_in();
            let frame = widgets::card_frame(&ws).inner_margin(egui::Margin::same(9));
            let frame = if jumped { frame.stroke(egui::Stroke::new(1.0_f32, ws.primary)) } else { frame };
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(icons::icon(if st.is_drone { icons::ROBOT } else { icons::CAR }, 14.0, if jumped { ws.accent } else { ws.muted }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, icons::ARROW_RIGHT, 22.0).on_hover_text(lang.tr("Show it in Vehicles & Drones")).clicked() {
                            open = Some(guid.clone());
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(12.5)).color(ws.text)).truncate());
                        });
                    });
                });
                // How it is controlled.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                    let tips: Vec<String> = Mode::ALL
                        .iter()
                        .map(|m| match m {
                            Mode::Autopilot => lang.tr("Its own Pilot and autosofts (SR5 p. 269)."),
                            Mode::Manual => lang.tr("You drive it with physical controls: your skill + Reaction; Gunnery + Agility."),
                            Mode::Remote => lang.tr("Control Device through your commlink or RCC, in AR: your skill + Reaction; Gunnery + Logic."),
                            Mode::Cold => lang.tr("Jumped in, cold-sim: the control rig adds to every limit; biofeedback is Stun."),
                            Mode::Hot => lang.tr("Jumped in, hot-sim: as cold-sim, +1 die to vehicle actions; biofeedback is Physical."),
                        })
                        .collect();
                    let labels: Vec<String> = Mode::ALL.iter().map(|m| lang.tr(m.short())).collect();
                    let items: Vec<(&str, &str)> = labels.iter().zip(&tips).map(|(l, t)| (l.as_str(), t.as_str())).collect();
                    let at = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
                    if let Some(i) = ui.push_id(("rig_mode", &guid), |ui| widgets::segmented(ui, &items, at, 22.0)).inner {
                        let m = Mode::ALL[i];
                        if m.jumped_in() && rig.control_rig == 0 {
                            *status = Some((lang.tr("Jumping in takes a control rig."), true));
                        } else {
                            // Jumping into one drone jumps you out of the others.
                            if m.jumped_in() {
                                for o in vehicles.iter().filter(|o| o.get("guid") != guid && rigging::mode_of(o).jumped_in()) {
                                    changed |= self.doc.set(Command::SetItemText { guid: o.get("guid"), field: rigging::MODE_FIELD.into(), value: Mode::Remote.key().into() });
                                }
                            }
                            changed |= self.doc.set(Command::SetItemText { guid: guid.clone(), field: rigging::MODE_FIELD.into(), value: m.key().into() });
                        }
                    }
                    if rig.rcc.is_some() {
                        let mut on = rigging::slaved(v);
                        if widgets::check(ui, &mut on, &lang.tr("Slaved")).on_hover_text(lang.tr("Slaved to your RCC: it uses the RCC's autosofts when it runs none of its own, and the RCC's Firewall to defend (SR5 p. 267).")).changed() {
                            changed |= self.doc.set(Command::SetItemText { guid: guid.clone(), field: rigging::SLAVED_FIELD.into(), value: if on { "True".into() } else { "False".into() } });
                        }
                    }
                });
                let dm = rigging::damage_modifier(v);
                let line = format!(
                    "{} {} · {} {} · {} {} · {} {} · {} {} · {} {} · {} {}",
                    lang.tr("Handling"),
                    st.handling_text,
                    lang.tr("Speed"),
                    st.speed_text,
                    lang.tr("Accel"),
                    st.accel_text,
                    lang.tr("Body"),
                    st.body,
                    lang.tr("Armor"),
                    st.armor,
                    lang.tr("Pilot"),
                    st.pilot,
                    lang.tr("Sensor"),
                    st.sensor
                );
                ui.label(RichText::new(line).size(11.5).color(ws.muted));
                // The skill you drive it with (picked on the vehicle's item
                // panel; a guess from its type until then).
                if mode.rigger_rolls() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new(lang.tr("Driven with")).size(11.5).color(ws.muted));
                        ui.label(RichText::new(lang.data_name("skills.xml", "", rigging::skill_of(v))).size(11.5).color(ws.text)).on_hover_text(lang.tr("Pick the pilot skill on the vehicle's item panel"));
                    });
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(widgets::overline(&lang.tr("Condition"), &ws));
                    let boxes = vehicle::condition_monitor(v, &self.sheet.vehicle_rules);
                    let filled = vehicle::filled(v);
                    let per_row = ((ui.available_width() - 90.0) / 16.0).floor().max(4.0) as i32;
                    if let Some(f) = widgets::small_track(ui, ("ws_vcm", &guid), boxes, filled, per_row, 14.0, ws.physical, &lang.tr("Condition Monitor")) {
                        if self.doc.set(Command::SetVehicleDamage { vehicle: guid.clone(), filled: f }) {
                            changed = true;
                            // Jumped in: the rigger feels it (SR5 p. 266).
                            if f >= boxes && jumped {
                                self.play.biofeedback = Some((name.clone(), rigging::DUMPSHOCK_DV, mode == Mode::Hot));
                                *status = Some((lang.tr_fmt("{0} is destroyed: dumpshock.", &[&name]), true));
                            } else if let Some((dv, physical)) = rigging::biofeedback(mode, f - filled) {
                                self.play.biofeedback = Some((name.clone(), dv, physical));
                            }
                        }
                    }
                    ui.label(widgets::mono(format!("{filled}/{boxes}"), 11.0, ws.muted));
                    if dm != 0 {
                        ui.label(RichText::new(lang.tr_fmt("Handling {0}", &[&dm])).size(11.0).color(ws.warning));
                    }
                });
                // Its Matrix track: a full one bricks it (SR5 p. 270).
                if matrix::has_matrix(v) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(widgets::overline(&lang.tr("Matrix"), &ws));
                        let boxes = matrix::condition_monitor(v);
                        let filled = matrix::filled(v);
                        let per_row = ((ui.available_width() - 90.0) / 16.0).floor().max(4.0) as i32;
                        if let Some(f) = widgets::small_track(ui, ("ws_vmcm", &guid), boxes, filled, per_row, 14.0, ws.accent, &lang.tr("Matrix Condition Monitor")) {
                            changed |= self.doc.set(Command::SetMatrixDamage { device: guid.clone(), filled: f });
                        }
                        ui.label(widgets::mono(format!("{filled}/{boxes}"), 11.0, ws.muted));
                        if filled >= boxes && boxes > 0 {
                            ui.label(RichText::new(lang.tr("Bricked")).size(11.0).color(ws.error));
                        }
                    });
                }
                // The tests, as tiles: click to roll; the breakdown on hover.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    let tile_w = ((ui.available_width() - 6.0) / 2.0).floor().max(120.0);
                    for p in mine.iter().filter(|p| p.test != Test::Attack) {
                        if let Some(r) = self.drone_tile(ui, lang, p, tile_w) {
                            changed |= r;
                        }
                    }
                });
                // Its weapons: the attack with the drone's or your pool,
                // and the ammunition.
                for w in rigging::weapons_of(v) {
                    let wg = w.get("guid");
                    let attack = mine.iter().find(|p| p.test == Test::Attack && p.weapon.as_ref().is_some_and(|(g, _)| *g == wg)).copied().cloned();
                    let w = w.clone();
                    changed |= ui.push_id(("ws_drone_weapon", &wg), |ui| self.play_weapon_as(ui, lang, status, &w, attack.as_ref())).inner;
                }
            });
        }
        if let Some(g) = open {
            self.ws_show_item(Section::Page(Tab::Vehicles), &g);
        }
        changed
    }

    /// A drone test as a tile: its pool and limit; click rolls it (or,
    /// for initiative, rolls the dice and adds the score). The breakdown
    /// and the rules notes are in its tooltip.
    fn drone_tile(&mut self, ui: &mut egui::Ui, lang: &Language, p: &chummer_core::play::rigging::DronePool, width: f32) -> Option<bool> {
        use chummer_core::play::rigging::Test;
        let ws = theme::ws(ui);
        let value = match (p.test, p.limit) {
            (Test::Initiative, _) => format!("{} + {}d6", p.dice, p.init_dice),
            (_, Some(l)) => format!("{} [{l}]", p.dice),
            _ => p.dice.to_string(),
        };
        let mut tip: Vec<String> = p.parts.iter().map(|x| format!("{:+}  {}", x.value, lang.tr(&x.label))).collect();
        if !p.limit_parts.is_empty() {
            tip.push(format!("{}: {}", lang.tr("Limit"), p.limit_parts.iter().map(|x| format!("{} {}", lang.tr(&x.label), x.value)).collect::<Vec<_>>().join(" + ")));
        }
        for n in &p.notes {
            tip.push(lang.tr(n));
        }
        if let Some(b) = &p.blocked {
            tip.push(lang.tr(b));
        }
        let label = lang.tr(p.test.short());
        let r = widgets::roll_tile(ui, &label, &value, width, 26.0).on_hover_text(tip.join("\n"));
        if p.blocked.is_some() {
            ui.painter().rect_stroke(r.rect, egui::CornerRadius::same(6), egui::Stroke::new(1.0_f32, ws.warning), egui::StrokeKind::Inside);
        }
        if r.clicked() {
            if p.test == Test::Initiative {
                self.play.roller.initiative(&p.label, p.dice, p.init_dice.max(0) as u32);
            } else {
                self.play.roller.roll_as(&p.label, p.dice.max(0) as u32, p.limit.map(|l| l.max(0) as u32));
            }
            return Some(false);
        }
        None
    }

    // ----- notes -----

    /// The session notes: the character's Game Notes.
    fn play_notes(&mut self, ui: &mut egui::Ui, lang: &Language) -> bool {
        let mut v = self.doc.field("gamenotes");
        let r = super::dialog::notes_area(ui, "ws_play_notes", &mut v, 3, &lang.tr("Game Notes"));
        r.changed() && self.doc.set(Command::SetField { key: "gamenotes".into(), value: v })
    }

    // ----- inspector -----

    fn play_roller(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        ui.spacing_mut().item_spacing.y = 8.0;
        let (modifier, wound, sustain) = (self.sheet.dice_modifier(), self.sheet.wound_modifier.min(0), self.sheet.sustain_modifier);
        let roller = &mut self.play.roller;
        if let Some(e) = roller.last().cloned() {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let title = match chummer_core::dice::label_title(&e.label) {
                    "" => lang.tr("Roll"),
                    t => t.to_owned(),
                };
                ui.add(egui::Label::new(RichText::new(title).font(widgets::bold(12.5)).color(ws.text)).wrap());
                let mut detail = format!("{}d6", e.pool);
                if let Some(l) = e.limit {
                    detail = format!("{detail} · {}", lang.tr_fmt("Limit {0}", &[&l]));
                }
                if !matches!(e.outcome, Outcome::Note(_)) {
                    ui.label(RichText::new(detail).size(11.5).color(ws.muted));
                }
            });
            match &e.outcome {
                Outcome::Hits(r) => {
                    let key = ("play-roller", e.at, r.dice.len());
                    crate::dice_anim::sr_dice(ui, key, &r.dice, 24.0, e.at, true);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        crate::dice_anim::result(ui, key, r.dice.len(), &r.hits.to_string(), 24.0, ws.accent, e.at);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(widgets::text(if r.hits == 1 { lang.tr("hit") } else { lang.tr("hits") }, widgets::Role::Caption, ws.muted));
                            let glitch = match r.glitch {
                                chummer_core::dice::Glitch::None => lang.tr("no glitch"),
                                chummer_core::dice::Glitch::Glitch => lang.tr("Glitch"),
                                chummer_core::dice::Glitch::Critical => lang.tr("Critical glitch"),
                            };
                            let color = if r.glitch == chummer_core::dice::Glitch::None { ws.muted } else { ws.error };
                            ui.label(RichText::new(format!("{} · {glitch}", lang.tr_fmt(if r.ones == 1 { "{0} one" } else { "{0} ones" }, &[&r.ones]))).size(11.5).color(color));
                        });
                    });
                    if let Some(t) = chummer_core::dice::label_threshold(&e.label) {
                        let v = chummer_core::dice::verdict(r.hits, t, r.glitch);
                        if !crate::dice_anim::rolling(ui.ctx(), key, r.dice.len()) {
                            let text = crate::gm_screen::rolls::verdict_text(lang, v, t);
                            let (word, detail) = text.split_once(": ").unwrap_or((text.as_str(), ""));
                            widgets::status_pill(ui, crate::gm_screen::rolls::verdict_status(v), word, detail);
                        }
                    }
                }
                Outcome::Initiative { score, dice } => {
                    let key = ("play-init", e.at, dice.len());
                    crate::dice_anim::sr_dice(ui, key, dice, 24.0, e.at, false);
                    crate::dice_anim::result(ui, key, dice.len(), &score.to_string(), 24.0, ws.accent, e.at);
                }
                Outcome::Note(t) => {
                    ui.label(RichText::new(t).size(12.0).color(ws.text));
                }
            }
        } else {
            ui.label(RichText::new(lang.tr("Click a pool or a weapon's Roll to roll it here.")).size(11.5).color(ws.muted));
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new(lang.tr("Dice")).size(11.5).color(ws.muted));
            let mut pool = roller.pool as i32;
            if widgets::num_stepper(ui, "play_roller_pool", &mut pool, 1, 100, &lang.tr("Fewer dice"), &lang.tr("More dice")).changed() {
                roller.manual = true;
            }
            roller.pool = pool.max(1) as u32;
            widgets::check(ui, &mut roller.use_limit, &lang.tr("Limit"));
            let mut limit = roller.limit as i32;
            ui.add_enabled_ui(roller.use_limit, |ui| widgets::num_stepper(ui, "play_roller_limit", &mut limit, 0, 50, &lang.tr("Lower"), &lang.tr("Raise")));
            roller.limit = limit.max(0) as u32;
        });
        widgets::check(ui, &mut roller.rule_of_six, &lang.tr("Rule of Six (Edge)"));
        // A typed pool: the character's wounds and sustained spells, on
        // unless switched off (a quick roll's pool holds them already).
        let applied = if modifier != 0 && roller.manual {
            let mut parts = Vec::new();
            if wound != 0 {
                parts.push(format!("{} {wound}", lang.tr("Wounds")));
            }
            if sustain != 0 {
                parts.push(format!("{} {sustain}", lang.tr("Sustained spells")));
            }
            let text = parts.join(", ");
            if widgets::toggle_pill(ui, roller.with_modifiers, &text).on_hover_text(lang.tr("Take the character's modifiers off the typed pool (SR5 p. 169, p. 281). Quick rolls include them already.")).clicked() {
                roller.with_modifiers = !roller.with_modifiers;
            }
            if roller.with_modifiers { modifier } else { 0 }
        } else {
            0
        };
        let label = lang.tr_fmt("Roll {0} dice", &[&(roller.pool as i32 + applied).max(0)]);
        if widgets::wide_button(ui, Some(icons::DICE_FIVE), &label, Look::Primary, 28.0).clicked() {
            if roller.manual {
                roller.roll_modified(applied);
            } else {
                roller.roll();
            }
            // Edge is spent on one roll.
            roller.rule_of_six = false;
        }
    }

    /// The campaign chat (online campaigns): what the table says and
    /// rolls (ours, the GM's open ones and, when the GM allows it, the
    /// other players'), the GM's roll requests with Roll buttons, and a
    /// composer (text, /r, /sr; the lock sends to the GM only).
    fn play_chat(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let height = ui.available_height().clamp(260.0, 520.0);
        self.chat_online(ui, lang, height);
    }

    /// The campaign's chat (the character online, the player's or the
    /// GM's copy), `height` high.
    fn chat_online(&mut self, ui: &mut egui::Ui, lang: &Language, height: f32) {
        use crate::gm_screen::chat::{self, ChatDo, ChatCtx};
        use chummer_sync::msg::ChatBody;
        let Some((session, me_char)) = self.chat_session() else { return };
        let mut mine = Vec::new();
        let mut names = Vec::new();
        if let Some(r) = session.try_replica() {
            let rev = r.rolls_rev();
            if self.play.table.as_ref().map(|t| t.0) != Some(rev) {
                let me = r.me();
                let mut list: Vec<GmRoll> = r
                    .table_rolls()
                    .iter()
                    .map(|t| {
                        let player = (t.author_role == chummer_net::invite::Role::Player && Some(t.author) != me).then(|| t.author_name.clone());
                        GmRoll::from_table(t, player)
                    })
                    .collect();
                list.extend(r.roll_outbox().iter().map(|p| {
                    let who = p.report.character.as_ref().and_then(|c| r.name(c)).unwrap_or_default();
                    GmRoll { waiting: true, request: p.report.request, private: p.report.private, ..GmRoll::new(who, None, p.report.roll.clone()) }
                }));
                self.play.table = Some((rev, list));
            }
            if r.chat_rev() != self.play.chat_lines.0 {
                self.play.chat_lines = (r.chat_rev(), r.chat().iter().cloned().collect(), r.chat_outbox().len());
            }
            if let Some(m) = r.membership() {
                names = m.characters.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
                // Requests for this tab's character get buttons here.
                mine = m.characters.iter().filter(|c| c.id == me_char).map(|c| (c.id.clone(), c.name.clone())).collect();
            }
        }
        let rolls = self.play.table.as_ref().map(|t| t.1.clone()).unwrap_or_default();
        // This character's roll types, for /rs.
        let targets: Vec<(String, String)> = chummer_core::roll_targets::targets(&self.sheet).into_iter().map(|t| (t.key, t.label)).collect();
        let ctx = ChatCtx { lang, gm: false, online: true, lines: &self.play.chat_lines.1, rolls: &rolls, pending: self.play.chat_lines.2, characters: Vec::new(), npcs: Vec::new(), targets, mine, names };
        self.play.chat.keyed(format!("campaign:{}", session.link().campaign));
        let todo = chat::chat_ui(ui, &mut self.play.chat, &ctx, height);
        let private = self.play.chat.private;
        match todo {
            Some(ChatDo::Text(t)) => {
                session.post(Some(me_char), private, ChatBody::Text(t));
            }
            Some(ChatDo::Expr(r)) => {
                session.post(Some(me_char), private, ChatBody::Dice(r));
            }
            Some(ChatDo::Pool { pool, limit, edge, label, threshold }) => {
                let keep = self.play.roller.rule_of_six;
                self.play.roller.rule_of_six = edge;
                self.play.roller.roll_as(&chummer_core::dice::label_with_threshold(&label, threshold), pool, limit);
                self.play.roller.rule_of_six = keep;
            }
            Some(ChatDo::SkillRoll { key, label, roll }) => {
                let t = Some(chummer_core::roll_targets::resolve_any(&self.sheet, &key));
                let pool = (t.as_ref().map_or(0, |t| t.pool) + roll.modifier).max(0) as u32;
                let limit = roll.limit.or_else(|| t.and_then(|t| t.limit).map(|l| l.max(0) as u32));
                let text = if roll.note.is_empty() { label } else { format!("{label} · {}", roll.note) };
                let keep = self.play.roller.rule_of_six;
                self.play.roller.rule_of_six = roll.edge;
                self.play.next_private = Some(private);
                self.play.roller.roll_as(&chummer_core::dice::label_with_threshold(&text, roll.threshold), pool, limit);
                self.play.roller.rule_of_six = keep;
            }
            Some(ChatDo::Answer { seq, key, modifier, label, private, .. }) => {
                let t = Some(chummer_core::roll_targets::resolve_any(&self.sheet, &key));
                let pool = (t.as_ref().map_or(0, |t| t.pool) + modifier).max(0) as u32;
                let limit = t.and_then(|t| t.limit).map(|l| l.max(0) as u32);
                self.play.answering = Some(seq);
                self.play.next_private = Some(private);
                self.play.roller.roll_as(&label, pool, limit);
            }
            Some(ChatDo::Request { .. } | ChatDo::NpcRoll { .. }) | None => {}
        }
    }

    /// The character's chat session: its campaign's, on the player's or
    /// the GM's copy.
    fn chat_session(&self) -> Option<(chummer_sync::PlayerSession, chummer_sync::CharacterId)> {
        self.doc.backend().map(|b| (b.session().clone(), b.id().clone()))
    }

    /// The chat panel's title: the campaign's name, or "Rolls" (a local
    /// character's roll log).
    pub fn ws_chat_title(&self, lang: &Language) -> String {
        match self.chat_session() {
            Some((s, _)) => s.try_replica().and_then(|r| r.membership().map(|m| m.campaign_name.clone())).filter(|n| !n.is_empty()).unwrap_or_else(|| lang.tr("Campaign chat")),
            None => lang.tr("Rolls"),
        }
    }

    /// How many lines and rolls the chat panel has (the rail's unread
    /// count).
    pub fn ws_chat_count(&self) -> usize {
        match self.chat_session() {
            Some((s, _)) => s.try_replica().map_or(0, |r| r.chat().len() + r.table_rolls().len() + r.roll_outbox().len()) + self.play.chat.local.len(),
            None => self.play.roller.history().len() + self.play.chat.local.len(),
        }
    }

    /// The chat panel's body, `height` high: the campaign's chat when the
    /// character is in one; else its roll log, where the chat's commands
    /// roll here.
    pub fn ws_chat_body(&mut self, ui: &mut egui::Ui, lang: &Language, height: f32) {
        if self.chat_session().is_some() {
            self.chat_online(ui, lang, height);
        } else {
            self.chat_local(ui, lang, height);
        }
        self.report_rolls();
    }

    /// A local character's roll log as a chat: its rolls, initiative and
    /// damage notes; what is typed stays here.
    fn chat_local(&mut self, ui: &mut egui::Ui, lang: &Language, height: f32) {
        use crate::gm_screen::chat::{self, ChatCtx, ChatDo, LocalLine};
        use chummer_sync::msg::ChatBody;
        let who = self.doc.display_name();
        let rolls: Vec<GmRoll> = self.play.roller.history().iter().filter_map(|e| e.record().map(|r| GmRoll::new(&who, None, r))).collect();
        // Notes (damage taken) as lines, for now; then the typed ones.
        let keep = self.play.chat.local.len();
        let notes: Vec<LocalLine> = self.play.roller.history().iter().filter_map(|e| match &e.outcome {
            Outcome::Note(t) => Some(LocalLine { at: e.at, who: who.clone(), body: ChatBody::System(format!("{}: {t}", e.label)) }),
            _ => None,
        }).collect();
        self.play.chat.local.extend(notes);
        let targets: Vec<(String, String)> = chummer_core::roll_targets::targets(&self.sheet).into_iter().map(|t| (t.key, t.label)).collect();
        let ctx = ChatCtx { lang, gm: false, online: false, lines: &[], rolls: &rolls, pending: 0, characters: Vec::new(), npcs: Vec::new(), targets, mine: Vec::new(), names: Vec::new() };
        self.play.chat.keyed(format!("local:{}", self.ws_id()));
        let todo = chat::chat_ui(ui, &mut self.play.chat, &ctx, height);
        self.play.chat.local.truncate(keep.min(self.play.chat.local.len()));
        let now = chummer_core::campaign::now_ms();
        match todo {
            Some(ChatDo::Text(t)) => self.play.chat.local.push(LocalLine { at: now, who, body: ChatBody::Text(t) }),
            Some(ChatDo::Expr(r)) => self.play.chat.local.push(LocalLine { at: now, who, body: ChatBody::Dice(r) }),
            Some(ChatDo::Pool { pool, limit, edge, label, threshold }) => {
                let keep = self.play.roller.rule_of_six;
                self.play.roller.rule_of_six = edge;
                self.play.roller.roll_as(&chummer_core::dice::label_with_threshold(&label, threshold), pool, limit);
                self.play.roller.rule_of_six = keep;
            }
            Some(ChatDo::SkillRoll { key, label, roll }) => {
                let t = Some(chummer_core::roll_targets::resolve_any(&self.sheet, &key));
                let pool = (t.as_ref().map_or(0, |t| t.pool) + roll.modifier).max(0) as u32;
                let limit = roll.limit.or_else(|| t.and_then(|t| t.limit).map(|l| l.max(0) as u32));
                let text = if roll.note.is_empty() { label } else { format!("{label} · {}", roll.note) };
                let keep = self.play.roller.rule_of_six;
                self.play.roller.rule_of_six = roll.edge;
                self.play.roller.roll_as(&chummer_core::dice::label_with_threshold(&text, roll.threshold), pool, limit);
                self.play.roller.rule_of_six = keep;
            }
            _ => {}
        }
    }

    fn play_log(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let history = self.play.roller.history();
        if history.is_empty() {
            ui.label(RichText::new(lang.tr("No rolls yet.")).size(11.5).color(ws.muted));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        for e in history {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let painter = ui.painter();
            painter.hline(rect.x_range(), rect.top() + 0.5, egui::Stroke::new(1.0_f32, ws.divider));
            let time = painter.layout_no_wrap(clock(e.at), egui::FontId::monospace(11.0), ws.muted);
            let what = match &e.outcome {
                Outcome::Hits(_) => {
                    let l = if e.label.is_empty() { lang.tr("Roll") } else { e.label.clone() };
                    format!("{l} {}", e.pool)
                }
                _ => e.label.clone(),
            };
            let result = painter.layout_no_wrap(e.result(lang), egui::FontId::monospace(11.5), ws.text);
            let tx = rect.right() - time.size().x;
            let rx = tx - 8.0 - result.size().x;
            let label = painter.layout_no_wrap(what, egui::FontId::proportional(12.0), ws.text);
            let y = |h: f32| rect.center().y - h / 2.0;
            painter.with_clip_rect(egui::Rect::from_min_max(rect.min, egui::pos2(rx - 8.0, rect.bottom()))).galley(egui::pos2(rect.left(), y(label.size().y)), label, ws.text);
            painter.with_clip_rect(egui::Rect::from_min_max(egui::pos2(rect.left() + 60.0, rect.top()), rect.max)).galley(egui::pos2(rx, y(result.size().y)), result, ws.text);
            painter.galley(egui::pos2(tx, y(time.size().y)), time, ws.muted);
            resp.on_hover_text(e.line(lang));
        }
    }
}

/// The sustained spells' modifier beside the wound modifier: a tag with
/// the spells on hover (nothing when there are none).
pub(crate) fn sustain_tag(ui: &mut egui::Ui, s: &chummer_core::calc::Sheet, lang: &Language) {
    if s.sustain_modifier == 0 {
        return;
    }
    let ws = theme::ws(ui);
    let list: Vec<String> = s
        .sustained
        .iter()
        .map(|x| {
            let name = if x.note.is_empty() { lang.data_name("spells.xml", "", &x.name) } else { format!("{} → {}", lang.data_name("spells.xml", "", &x.name), x.note) };
            let force = lang.tr_fmt("Force {0}", &[&x.force]);
            match &x.focus {
                Some(_) => format!("{name} ({force}) · {}", lang.tr("on a focus")),
                None if x.concentration => format!("{name} ({force}) · {}", lang.tr(chummer_core::play::sustain::CONCENTRATION)),
                None => format!("{name} ({force}) {}", -chummer_core::play::sustain::PENALTY),
            }
        })
        .collect();
    let tip = format!("{}\n{}\n{}", lang.tr("Sustained spells, on all tests:"), list.join("\n"), chummer_core::play::sustain::CITE);
    widgets::tag(ui, &lang.tr_fmt("Sustaining {0}", &[&s.sustain_modifier]), ws.warning, ws.warning).on_hover_text(tip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_lose_ten() {
        let mut i = Init::default();
        assert!(!i.has_next(), "nothing rolled yet");
        assert_eq!(i.start_turn(5, 3), (0, 3));
        i.c.take_roll(vec![6, 6, 6]);
        assert_eq!(i.c.score, 23);
        assert!(i.has_next());
        i.next_pass();
        assert_eq!((i.c.score, i.pass), (13, 2));
        i.next_pass();
        assert_eq!(i.c.score, 3);
        assert!(!i.has_next(), "no pass at 0 or less");
    }

    #[test]
    fn play_adjustments_join_the_roll() {
        use chummer_core::campaign::{InitAdjust, Lasts};
        let mut rng = chummer_core::dice::Rng::seeded(1);
        let mut i = Init::default();
        // Added before the roll: counted by it, its dice rolled with it.
        i.c.add_adjust(InitAdjust::new("Adrenaline Boost 2", 4, 0, Lasts::Turn), i.round, i.pass, &mut rng);
        i.c.add_adjust(InitAdjust::new("Jazz", 1, 2, Lasts::Removed), i.round, i.pass, &mut rng);
        let (bonus, n) = i.start_turn(10, 1);
        assert_eq!((bonus, n), (5, 3));
        i.c.take_roll(vec![2, 3, 4]);
        assert_eq!(i.c.score, 10 + 2 + 4 + 3 + 1 + 4, "the score the roller logged: base + bonus + dice");
        // Turn 2: the boost is over, Jazz goes on.
        let (bonus, n) = i.start_turn(10, 1);
        assert_eq!((bonus, n), (1, 3));
        assert_eq!(i.c.adjust.len(), 1);
    }

    #[test]
    fn panels_pop_out_by_id() {
        assert_eq!(Panel::Condition.id(), PanelId::Condition);
        assert_eq!(Panel::Log.id(), PanelId::Play(Panel::Log));
        assert_eq!(clock(0), "00:00");
    }
}

