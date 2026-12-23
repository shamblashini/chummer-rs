//! The Workspace's GM screen: the campaign chat on the left (rolls land
//! there; the GM asks players for rolls), in the middle the party strip,
//! the encounter board and the combatant's card, and on the right a
//! drawer: the characters (search, filters, players' first, NPCs by kind
//! and folder; a click opens one as a tab), the players and invites, the
//! activity feed, and the GM's award and notes. The encounter and the card
//! pop out ([`Panel`]).
//!
//! A child module of `gm_screen` (declared there with `#[path]`) so it
//! can use the screen's state: it draws the same campaign through the
//! same steps as the Classic GM screen (`GmScreen::roll_initiative`,
//! `damage_member`, `feed_rows`, `revert`, …).

use std::sync::Arc;

use chummer_core::campaign::damage::Attack;
use chummer_core::campaign::{MemberId, MemberKind, RosterGroup};
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::settings::CharacterSettings;
use chummer_core::lang::Language;
use chummer_core::play::{matrix, vehicle};
use eframe::egui::{self, RichText};

use super::{doc_mut, doc_ref, Action, Card, DragMember, GmRoll, GmScreen, RenameAt};
use crate::pdf_ui::Status;
use crate::theme;
use crate::view::CharacterView;
use crate::workspace::popout::{self, Panel as Block, PopKey, PopOuts};
use crate::workspace::widgets::{self, CmClick, Look, Track};
use crate::workspace::{controls, icons, DocKey, PanelId};

/// A part of the GM screen that can pop out (the activity feed is
/// `PanelId::Activity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The encounter board.
    Encounter,
    /// The combatant's card.
    Card,
    /// Online: hosting, per-player invites, the members and the mailbox.
    Players,
    Award,
    Notes,
    /// The chat (the sidebar).
    Chat,
    /// The characters (the right drawer).
    Roster,
    /// A page tab in its own window.
    Page(super::drawer::GmPage),
}

impl Panel {
    /// The title (English; goes through `lang.tr`).
    pub fn title(self) -> &'static str {
        match self {
            Panel::Encounter => "Encounter",
            Panel::Card => "Combatant",
            Panel::Players => "Players & invites",
            Panel::Award => "GM award",
            Panel::Notes => "GM Notes",
            Panel::Chat => "Chat",
            Panel::Roster => "Characters",
            Panel::Page(p) => p.label(),
        }
    }
}

/// What the GM screen's Workspace drawing needs from the app.
pub struct Env<'a> {
    pub engine: &'a Arc<Engine>,
    pub lang: &'a Language,
    pub views: &'a mut [CharacterView],
    pub status: &'a mut Status,
    pub net: &'a mut crate::online::Online,
    pub pops: &'a mut PopOuts,
}

fn key(p: Panel) -> PopKey {
    PopKey::new(DocKey::Campaign, PanelId::Gm(p))
}


/// Encounter row actions.
enum RowDo {
    Select,
    Acted(bool),
    Delayed(bool),
    Seize,
    Blitz,
    Score(i32),
    /// Add an initiative adjustment.
    Adjust(chummer_core::campaign::InitAdjust),
    /// Take adjustment `k` away.
    Unadjust(usize),
    Remove,
    /// Start renaming it in place.
    Rename,
}

/// What the card asks for, done after drawing.
enum CardDo {
    Physical(i32),
    Stun(i32),
    EdgeUsed(i32),
    Damage(Attack),
    Matrix(String, i32),
    Vehicle(String, i32),
    /// A weapon's attack roll: the GM may then ask for a Defense roll.
    Attack(String, i32),
    /// Set or clear a shotgun's choke.
    Choke(String, Option<chummer_core::play::choke::Choke>),
    /// Push the Limit on the next roll, or not.
    Push(bool),
    /// Show the next roll to players, or not.
    RollOpenly(bool),
    Open,
    Improve,
    /// Start renaming the member on the card's title.
    Rename,
    /// The card title's name editor finished (commit or not).
    Renamed(bool),
}

/// What a roster row asks for, done after drawing.
enum RosterDo {
    /// Archive (true) or bring back.
    Archive(bool),
    /// Ask to delete.
    Delete,
    Select,
    Open,
    Join,
    Rename,
    /// The row's name editor finished (commit or not).
    Renamed(bool),
    /// Into a group ("": none).
    Group(String),
    /// To a player (id on the server if they have one, name), or back to
    /// the GM.
    Assign(Option<(Option<String>, String)>),
    /// Ask for a new group's or a player's name.
    Name(super::drawer::Naming),
}

impl GmScreen {
    // ----- sidebar -----

    /// The left column: the campaign's name and state, then the chat.
    /// `height` is what it may use.
    /// How many lines and rolls the chat has (the folded rail's unread
    /// count).
    pub fn chat_count(&self) -> usize {
        let server = self.online.as_ref().and_then(|o| o.session.try_replica().map(|r| r.chat().len())).unwrap_or(0);
        server + self.rolls.len() + self.chat.local.len()
    }

    /// The chat column; `fold` (docked, not in its own window) is set
    /// when its fold button is clicked.
    pub fn ws_sidebar(&mut self, ui: &mut egui::Ui, env: &mut Env, height: f32, fold: Option<&mut bool>) -> Option<Action> {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let view = self.online_view(env.net);
        let start = ui.cursor().top();
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 10, bottom: 6 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let name = self.title(env.views);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(f) = fold {
                        if widgets::icon_button(ui, icons::CARET_DOUBLE_LEFT, 22.0).on_hover_text(lang.tr("Fold the chat")).clicked() {
                            *f = true;
                        }
                    }
                    let r = widgets::icon_button(ui, icons::DOTS_THREE, 22.0).on_hover_text(lang.tr("Campaign"));
                    let out = env.pops.is_out(key(Panel::Chat));
                    let tip = lang.tr(if out { "Back into the main window" } else { "Open the chat in its own window" });
                    if widgets::icon_button(ui, if out { icons::ARROW_SQUARE_IN } else { icons::ARROW_SQUARE_OUT }, 22.0).on_hover_text(tip).clicked() {
                        env.pops.toggle(key(Panel::Chat), ui.ctx());
                    }
                    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        ui.label(lang.tr("Campaign"));
                        if widgets::text_field(ui, &mut self.campaign.name, &lang.tr("Campaign name"), 220.0).changed() {
                            self.changed = true;
                        }
                        if let Some(p) = &self.path {
                            ui.label(RichText::new(p.display().to_string()).size(11.0).color(ws.muted));
                        }
                        ui.separator();
                        // (Who sees rolls lives on the Players page, R15.)
                        // (A remote campaign's: the server serves the
                        // assistant.)
                        let remote = view.online && !view.local;
                        let r = ui.add_enabled(remote, egui::Button::new(lang.tr("AI access…")));
                        let r = if remote { r.on_hover_text(lang.tr("Keys for an AI assistant to work on the campaign's notes")) } else { r.on_disabled_hover_text(lang.tr("AI access needs the campaign online: Put online… first")) };
                        if r.clicked() {
                            self.ai_access = Some(Default::default());
                            ui.close();
                        }
                    });
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(icons::icon(icons::CHAT_CIRCLE_DOTS, 15.0, ws.accent));
                        ui.add(egui::Label::new(RichText::new(name).font(widgets::bold(13.5)).color(ws.text)).truncate());
                    });
                });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let connected = view.players.iter().filter(|p| p.connected).count();
                let (color, text) = if view.local {
                    (ws.accent, lang.tr("On this computer"))
                } else if view.connected {
                    (ws.primary, lang.tr_fmt("Online: {0} of {1} players here", &[&connected, &view.players.len()]))
                } else if view.online {
                    (ws.warning, view.error.clone().unwrap_or_else(|| lang.tr("Connecting to the campaign's server…")))
                } else {
                    (ws.muted, lang.tr("Only on this computer"))
                };
                // The state as a chip that opens the Players page, where
                // the campaign is put online (one place for that).
                let chip = egui::Frame::new().fill(ws.well).stroke(egui::Stroke::new(1.0_f32, ws.divider)).corner_radius(10).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        widgets::dot(ui, color, 7.0);
                        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(ws.text)).truncate().selectable(false));
                        if !view.online && crate::bg::busy(&super::online::put_online_job(&self.campaign.id)) {
                            ui.spinner();
                        }
                    });
                });
                let tip = if view.online { lang.tr("Players and invites") } else { lang.tr("Put it online and invite players: the Players page") };
                if ui.interact(chip.response.rect, ui.id().with("ws_gm_online_chip"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                    self.page = crate::gm_screen::drawer::GmPage::Players;
                }
            });
        });
        let used = ui.cursor().top() - start;
        let action = egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 0, bottom: 6 }).show(ui, |ui| self.ws_chat(ui, env, (height - used - 6.0).max(160.0))).inner;
        self.drag_chip(ui.ctx());
        action
    }

    /// The chat and what it asks for.
    fn ws_chat(&mut self, ui: &mut egui::Ui, env: &mut Env, height: f32) -> Option<Action> {
        let lang = env.lang;
        let online = self.online.as_ref();
        // The server's lines (copied once per change).
        if let Some(o) = online {
            if let Some(r) = o.session.try_replica() {
                if r.chat_rev() != self.chat_cache.0 {
                    self.chat_cache = (r.chat_rev(), r.chat().iter().cloned().collect(), r.chat_outbox().len());
                }
            }
        }
        // Who can roll: every loaded character; those of players who are
        // here can be asked (else every player's character, by the GM).
        let here = online.is_some();
        let views: &[crate::view::CharacterView] = env.views;
        let live = &self.live;
        let actors: Vec<super::command::Actor> = self
            .campaign
            .members
            .iter()
            .filter(|m| !m.archived)
            .filter_map(|m| {
                let l = live.get(&m.id)?;
                let doc = super::doc_ref(live, views, m.id)?;
                let (left, rating) = super::rolls::edge_left(live, m.id, views);
                Some(super::command::Actor { name: m.name.clone(), ch: doc, sheet: &l.sheet, rev: l.seen.unwrap_or(0), edge: (rating as u32, left as u32), played: m.is_player(), asked: here && m.owner.is_some() })
            })
            .collect();
        let cast = super::command::Cast {
            own: self.selected.and_then(|id| self.campaign.member(id)).map(|m| m.name.clone()).filter(|n| actors.iter().any(|a| a.name == *n)),
            fighting: self.campaign.encounters.get(self.encounter).map(|e| e.combatants.iter().filter_map(|c| c.member).filter_map(|id| self.campaign.member(id)).map(|m| m.name.clone()).collect()).unwrap_or_default(),
            actors,
            cache: self.chat.targets.clone(),
        };
        let asked: Vec<String> = cast.actors.iter().filter(|a| a.asked).map(|a| a.name.clone()).collect();
        let names: Vec<(chummer_sync::CharacterId, String)> = self.campaign.members.iter().map(|m| (super::online::character_id(m.id), m.name.clone())).collect();
        let (edge_ats, soaks) = (self.edge_ready(env.views), self.soaks());
        let rolls = std::mem::take(&mut self.rolls);
        let ctx = super::chat::ChatCtx {
            lang,
            gm: true,
            online: self.online.is_some(),
            lines: &self.chat_cache.1,
            rolls: &rolls,
            pending: self.chat_cache.2,
            cast: &cast,
            mine: Vec::new(),
            names,
            members: self.chat.members_or_known(self.online.as_ref().map(|o| super::chat::members(&o.session)).unwrap_or_default()),
            players: self.online.as_ref().map(|o| super::chat::players(&o.session)).unwrap_or_default(),
            edge_ats,
            soaks,
        };
        // An attack that wants a counter roll.
        let mut ask_defense: Option<Vec<String>> = None;
        if let Some((who, label, hits)) = self.counter.clone() {
            let ws = theme::ws(ui);
            egui::Frame::new().fill(ws.accent.gamma_multiply(0.10)).stroke(egui::Stroke::new(1.0_f32, ws.accent.gamma_multiply(0.5))).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(icons::icon(icons::SHIELD_CHECKERED, 14.0, ws.accent));
                    ui.add(egui::Label::new(RichText::new(lang.tr_fmt("{0}: {1}, {2} hits. Ask for a Defense roll from:", &[&who, &label, &hits])).size(12.0).color(ws.text)).wrap());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, icons::X, 20.0).clicked() {
                            self.counter = None;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    for n in &asked {
                        if widgets::button(ui, Some(icons::USER), n, Look::Secondary, 22.0).clicked() {
                            ask_defense = Some(vec![n.clone()]);
                        }
                    }
                    if asked.len() > 1 && widgets::button(ui, Some(icons::USERS), &lang.tr("Everyone"), Look::Ghost, 22.0).clicked() {
                        ask_defense = Some(asked.clone());
                    }
                });
            });
            ui.add_space(4.0);
        }
        let used = if self.counter.is_some() { 70.0 } else { 0.0 };
        if let Some(p) = &self.path {
            self.chat.keyed(format!("gm:{}", p.display()));
        }
        let todo = super::chat::chat_ui(ui, &mut self.chat, &ctx, height - used);
        self.rolls = rolls;
        if let (Some(chars), Some((who, label, hits))) = (ask_defense, self.counter.take()) {
            self.chat_do(super::chat::ChatDo::Ask { characters: chars, ask: chummer_sync::msg::RollAsk { characters: Vec::new(), key: "test:defense".into(), label: "Defense".into(), modifier: 0, note: lang.tr_fmt("against {0}'s {1} ({2} hits)", &[&who, &label, &hits]), threshold: None, limit: None, damage: None }, here: Vec::new() }, env);
        }
        if let Some(d) = todo {
            self.chat_do(d, env);
        }
        None
    }

    /// Does what the GM's chat asked for.
    fn chat_do(&mut self, d: super::chat::ChatDo, env: &mut Env) {
        use super::chat::{ChatDo, LocalLine};
        use chummer_sync::msg::{ChatBody, RollAsk};
        let (private, to) = (self.chat.private, self.chat.to.clone());
        let me = env.net.display_name();
        let me = if me.is_empty() { "GM".to_owned() } else { me };
        let now = chummer_core::campaign::now_ms();
        match d {
            ChatDo::Text(t) => match &self.online {
                Some(o) => {
                    o.session.post_to(None, private, to, ChatBody::Text(t));
                }
                None => self.chat.local.push(LocalLine { at: now, who: me, body: ChatBody::Text(t) }),
            },
            ChatDo::Expr(r) => match &self.online {
                Some(o) => {
                    o.session.post_to(None, private, to, ChatBody::Dice(r));
                }
                None => self.chat.local.push(LocalLine { at: now, who: me, body: ChatBody::Dice(r) }),
            },
            ChatDo::Roll { round: true, .. } => self.roll_initiative(env.views),
            ChatDo::Roll { orders, .. } => {
                for o in orders {
                    self.roll_order(&me, &o, private, to.clone(), env.views);
                }
            }
            ChatDo::Ask { characters, ask, here } => {
                if let (Some(o), false) = (&self.online, characters.is_empty()) {
                    let ids: Vec<chummer_sync::CharacterId> = characters.iter().filter_map(|n| self.campaign.members.iter().find(|m| m.name.eq_ignore_ascii_case(n))).map(|m| super::online::character_id(m.id)).collect();
                    o.session.post(None, false, ChatBody::Request(RollAsk { characters: ids, ..ask }));
                }
                for o in here {
                    self.roll_order(&me, &o, private, to.clone(), env.views);
                }
            }
            ChatDo::Answer { .. } | ChatDo::ToGm(_) => {}
            ChatDo::Whisper { to, text } => {
                if let Some(o) = &self.online {
                    o.session.post(None, false, ChatBody::Whisper { to, text });
                }
            }
            ChatDo::Emote(t) => match &self.online {
                Some(o) => {
                    o.session.post_to(None, private, to, ChatBody::Emote(t));
                }
                None => self.chat.local.push(LocalLine { at: now, who: me, body: ChatBody::Emote(t) }),
            },
            ChatDo::Edge { at, kind } => self.edge_after(at, kind, env.views),
            ChatDo::Apply(at) => self.apply_soak(at, env.views, env.status),
        }
    }

    /// The right drawer's Characters tab: search, filters, and the
    /// characters by group (players' first). Clicking one opens it as a
    /// tab; one dragged onto a group moves there.
    fn ws_drawer_characters(&mut self, ui: &mut egui::Ui, env: &mut Env) -> Option<Action> {
        use super::drawer::Filter;
        let ws = theme::ws(ui);
        let lang = env.lang;
        let mut action = None;
        // One row: search (opens to the right), the filter, Add.
        controls::toolbar(ui, |ui| {
            let on = (self.drawer.filter != Filter::All).then(|| lang.tr(self.drawer.filter.label()));
            let filter_w = controls::filter_menu_width(ui, on.as_deref());
            let room = ui.available_width() - filter_w - 2.0 * controls::H - 3.0 * controls::GAP;
            controls::search_toggle(ui, "ws_gm_drawer_search", &mut self.drawer.search, &lang.tr("Search characters"), room);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pop_button(ui, env.pops, key(Panel::Roster), lang);
                let r = controls::tool_button(ui, icons::PLUS, &lang.tr("Add characters, critters or NPCs"));
                egui::Popup::menu(&r).show(|ui| self.add_menu(ui, env.engine, lang, env.views, env.status));
                let options: Vec<(Filter, String)> = Filter::ALL.iter().map(|f| (*f, lang.tr(f.label()))).collect();
                controls::filter_menu(ui, &mut self.drawer.filter, Filter::All, &options, &lang.tr("Show only some characters"));
            });
        });
        ui.add_space(2.0);
        let rows = self.roster_rows(env.views);
        let search = self.drawer.search.trim().to_lowercase();
        let filter = self.drawer.filter;
        let enc = self.campaign.encounters.get(self.encounter).cloned();
        let played_ids: std::collections::BTreeSet<MemberId> = self.campaign.members.iter().filter(|m| m.owner.is_some()).map(|m| m.id).collect();
        let played = |id: MemberId| played_ids.contains(&id);
        let archived_ids: std::collections::BTreeSet<MemberId> = self.campaign.members.iter().filter(|m| m.archived).map(|m| m.id).collect();
        let shows = |g: &RosterGroup, r: &super::RosterRow| {
            (search.is_empty() || [&r.name, &r.who, &group_title(g, lang)].iter().any(|t| t.to_lowercase().contains(&search)))
                // Archived ones only under their filter.
                && archived_ids.contains(&r.id) == (filter == Filter::Archived)
                && match filter {
                    Filter::All | Filter::Archived => true,
                    Filter::Players => *g == RosterGroup::Players,
                    Filter::Mine => *g != RosterGroup::Players,
                    Filter::Fighting => enc.as_ref().is_some_and(|e| e.has_member(r.id)),
                    Filter::Hurt => r.physical.is_some_and(|p| p.0 > 0) || r.stun.is_some_and(|s| s.0 > 0),
                }
        };
        let mut groups: Vec<(RosterGroup, Vec<super::RosterRow>)> = rows
            .into_iter()
            .map(|(g, list)| {
                let list = list.into_iter().filter(|r| shows(&g, r)).collect();
                (g, list)
            })
            .filter(|(_, list): &(_, Vec<_>)| !list.is_empty())
            .collect();
        // Dragging onto a group moves there; off while the list is cut
        // down (R46: what is hidden can't be a target).
        let dragged = egui::DragAndDrop::payload::<DragMember>(ui.ctx()).map(|p| p.0).filter(|_| search.is_empty() && filter == Filter::All);
        if dragged.is_some_and(|id| self.campaign.member(id).is_some_and(|m| m.roster_group() != RosterGroup::Others)) && !groups.iter().any(|(g, _)| *g == RosterGroup::Others) {
            groups.push((RosterGroup::Others, Vec::new()));
        }
        let mut todo: Option<(MemberId, RosterDo)> = None;
        if let Some(id) = self.selected.filter(|_| self.renaming.is_none() && super::widgets::keys_free(ui.ctx()) && !ui.ctx().is_popup_open()) {
            if ui.input(|i| i.key_pressed(egui::Key::F2)) && self.live.contains_key(&id) {
                todo = Some((id, RosterDo::Rename));
            }
        }
        let mut join_ids: Vec<MemberId> = Vec::new();
        egui::ScrollArea::vertical().id_salt("ws_gm_drawer_chars").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (group, list) in &groups {
                let title = &group_title(group, lang);
                let folded = self.drawer.folded.contains(group);
                ui.add_space(6.0);
                let top = ui.cursor().top();
                let target = dragged.map(|id| (id, ui.painter().add(egui::Shape::Noop)));
                let head = ui.horizontal(|ui| {
                    ui.set_height(20.0);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(icons::icon(if folded { icons::CARET_RIGHT } else { icons::CARET_DOWN }, 11.0, ws.muted));
                    ui.label(widgets::overline(title, &ws));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(8.0);
                        ui.label(widgets::mono(list.len().to_string(), 11.0, ws.muted));
                        let joinable: Vec<MemberId> = list.iter().filter(|r| self.can_join(r.id)).map(|r| r.id).collect();
                        if !joinable.is_empty() && widgets::icon_button(ui, icons::PLUS_CIRCLE, 20.0).on_hover_text(lang.tr_fmt("Add all {0} to the encounter ({1})", &[title, &joinable.len()])).clicked() {
                            join_ids = joinable;
                        }
                    });
                });
                if head.response.interact(egui::Sense::click()).clicked() {
                    if folded {
                        self.drawer.folded.remove(group);
                    } else {
                        self.drawer.folded.insert(group.clone());
                    }
                }
                for r in list.iter().filter(|_| !folded) {
                    let remote = played(r.id) && self.is_online();
                    let look = RosterLook { selected: self.selected == Some(r.id), joinable: self.can_join(r.id), fighting: enc.as_ref().is_some_and(|e| e.has_member(r.id)), remote };
                    let loaded = self.live.contains_key(&r.id) || env.views.iter().any(|v| v.campaign_member == Some(r.id));
                    let out = roster_row(ui, r, look, self.renaming_at(RenameAt::Roster(r.id)), lang);
                    let resp = if r.notes.is_empty() { out.resp } else { controls::tip(out.resp, &r.notes) };
                    if let Some(commit) = out.renamed {
                        todo = Some((r.id, RosterDo::Renamed(commit)));
                    } else if out.join {
                        todo = Some((r.id, RosterDo::Join));
                    } else if out.rename {
                        todo = Some((r.id, RosterDo::Rename));
                    } else if resp.clicked() && loaded {
                        todo = Some((r.id, RosterDo::Open));
                    } else if resp.clicked() {
                        todo = Some((r.id, RosterDo::Select));
                    }
                    if resp.drag_started() {
                        egui::DragAndDrop::set_payload(ui.ctx(), DragMember(r.id));
                    }
                    resp.context_menu(|ui| {
                        if ui.add_enabled(loaded, egui::Button::new(format!("{}  {}", icons::ARROW_SQUARE_OUT, lang.tr("Open as a tab")))).clicked() {
                            todo = Some((r.id, RosterDo::Open));
                        }
                        if ui.button(format!("{}  {}", icons::IDENTIFICATION_CARD, lang.tr("Show on the card"))).clicked() {
                            todo = Some((r.id, RosterDo::Select));
                        }
                        let add = ui.add_enabled(look.joinable, egui::Button::new(format!("{}  {}", icons::PLUS_CIRCLE, lang.tr("Add to encounter"))));
                        let add = if look.fighting { add.on_disabled_hover_text(lang.tr("In the encounter already")) } else { add };
                        if add.clicked() {
                            todo = Some((r.id, RosterDo::Join));
                        }
                        if ui.add_enabled(loaded, egui::Button::new(format!("{}  {}", icons::PENCIL_SIMPLE, lang.tr("Rename")))).on_hover_text("F2").clicked() {
                            todo = Some((r.id, RosterDo::Rename));
                        }
                        ui.separator();
                        if let Some(d) = self.places_menu(ui, lang, r.id) {
                            todo = Some((r.id, d));
                        }
                        ui.separator();
                        let archived = archived_ids.contains(&r.id);
                        let (glyph, text, tip) = if archived {
                            (icons::ARROW_U_UP_LEFT, lang.tr("Back from the archive"), lang.tr("Show it in the roster again"))
                        } else {
                            (icons::ARCHIVE, lang.tr("Archive"), lang.tr("Put it away: it shows only under the Archived filter, and nothing is lost"))
                        };
                        if ui.button(format!("{glyph}  {text}")).on_hover_text(tip).clicked() {
                            todo = Some((r.id, RosterDo::Archive(!archived)));
                        }
                        if ui.button(RichText::new(format!("{}  {}", icons::TRASH, lang.tr("Delete…"))).color(ws.error)).on_hover_text(lang.tr("Remove it from the campaign")).clicked() {
                            todo = Some((r.id, RosterDo::Delete));
                        }
                    });
                }
                if let Some((id, shape)) = target {
                    let rect = egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), top), egui::pos2(ui.min_rect().right(), ui.cursor().top()));
                    if let Some(to) = self.group_drop(ui, rect, shape, id, group, lang) {
                        todo = Some((id, to));
                    }
                }
            }
            if self.campaign.members.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(lang.tr("No characters yet: use Add to bring in player characters, critters and NPCs.")).size(11.5).color(ws.muted));
            } else if groups.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(lang.tr("No character matches.")).size(11.5).color(ws.muted));
            }
        });
        for id in join_ids {
            self.add_to_encounter(id, env.views, false);
        }
        match todo {
            Some((id, RosterDo::Select)) => self.select_member(id),
            Some((id, RosterDo::Open)) => {
                self.select_member(id);
                action = Some(Action::Open(id));
            }
            Some((id, RosterDo::Join)) => self.add_to_encounter(id, env.views, true),
            Some((id, RosterDo::Rename)) => {
                self.select_member(id);
                self.start_rename(RenameAt::Roster(id));
            }
            Some((_, RosterDo::Renamed(commit))) => self.finish_rename(commit, env.views, env.status),
            Some((id, RosterDo::Archive(on))) => {
                if let Some(m) = self.campaign.member_mut(id) {
                    m.archived = on;
                    self.changed = true;
                }
                if on && self.selected == Some(id) {
                    self.selected = None;
                }
                let name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
                *env.status = Some((if on { lang.tr_fmt("Archived {0} (the Archived filter shows it)", &[&name]) } else { lang.tr_fmt("{0} is back in the roster", &[&name]) }, false));
            }
            Some((id, RosterDo::Delete)) => self.delete_asked = Some(id),
            Some((id, RosterDo::Name(what))) => self.drawer.naming = Some((id, what, String::new())),
            Some((id, RosterDo::Group(g))) => self.move_to_group(id, &g),
            Some((id, RosterDo::Assign(to))) => self.assign_member(id, to),
            None => {}
        }
        self.naming_dialog(ui.ctx(), lang);
        // Delete: asked first (it cannot be undone).
        if let Some(id) = self.delete_asked {
            let name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
            let fighting = self.campaign.encounters.iter().any(|e| e.has_member(id));
            let mut choice = None;
            super::super::workspace::dialog::modal(ui.ctx(), "ws_gm_delete_member", 400.0, |ui| {
                super::super::workspace::dialog::heading(ui, &lang.tr_fmt("Delete {0}?", &[&name]));
                ui.label(lang.tr("It leaves the campaign for good (a player's character leaves the server too; their own copy stays theirs). To only put it away, archive it."));
                if fighting {
                    ui.label(RichText::new(lang.tr("It is in an encounter: it leaves that too.")).color(ws.warning));
                }
                super::super::workspace::dialog::buttons(ui, |ui| {
                    if super::super::workspace::dialog::button(ui, &lang.tr("Delete"), true).clicked() {
                        choice = Some(true);
                    }
                    if super::super::workspace::dialog::button(ui, &lang.tr("Archive instead"), false).clicked() {
                        choice = Some(false);
                    }
                    if super::super::workspace::dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                        self.delete_asked = None;
                    }
                });
            });
            match choice {
                Some(true) => {
                    for e in &mut self.campaign.encounters {
                        if self.combatant.is_some_and(|c| e.combatants.iter().any(|x| x.id == c && x.member == Some(id))) {
                            self.combatant = None;
                        }
                        e.combatants.retain(|c| c.member != Some(id));
                    }
                    self.remove(id, env.views);
                    *env.status = Some((lang.tr_fmt("Deleted {0}", &[&name]), false));
                    self.delete_asked = None;
                }
                Some(false) => {
                    if let Some(m) = self.campaign.member_mut(id) {
                        m.archived = true;
                        self.changed = true;
                    }
                    self.delete_asked = None;
                }
                None => {}
            }
        }
        action
    }

    /// The row menu's "Move to group" and "Played by".
    fn places_menu(&self, ui: &mut egui::Ui, lang: &Language, id: MemberId) -> Option<RosterDo> {
        use super::drawer::Naming;
        let m = self.campaign.member(id)?;
        let mut out = None;
        // A player's character stands under Players whatever its group.
        ui.menu_button(format!("{}  {}", icons::FOLDER_SIMPLE, lang.tr("Move to group")), |ui| {
            ui.set_width(200.0);
            let now = m.group.trim();
            for g in self.campaign.groups() {
                if widgets::menu_entry(ui, g == now, None, &g, "", true) {
                    out = Some(RosterDo::Group(g));
                }
            }
            if widgets::menu_entry(ui, now.is_empty(), None, &lang.tr("No group"), "", true) {
                out = Some(RosterDo::Group(String::new()));
            }
            ui.separator();
            if widgets::menu_entry(ui, false, Some(icons::PLUS), &lang.tr("New group…"), "", true) {
                out = Some(RosterDo::Name(Naming::Group));
            }
        });
        ui.menu_button(format!("{}  {}", icons::USER, lang.tr("Played by")), |ui| {
            ui.set_width(200.0);
            if widgets::menu_entry(ui, !m.is_player(), None, &lang.tr("The GM"), "", true) {
                out = Some(RosterDo::Assign(None));
            }
            for (to, on) in self.player_choices(m) {
                let note = if to.0.is_some() { String::new() } else { lang.tr("name only") };
                if widgets::menu_entry(ui, on, None, &to.1, &note, true) {
                    out = Some(RosterDo::Assign(Some(to)));
                }
            }
            ui.separator();
            if widgets::menu_entry(ui, false, Some(icons::PLUS), &lang.tr("Someone else…"), "", true) {
                out = Some(RosterDo::Name(Naming::Player));
            }
        });
        out
    }

    /// Everyone who can have character `m`: the players on the server,
    /// then the names written down on this or another character. With
    /// each, whether they have it now.
    fn player_choices(&self, m: &chummer_core::campaign::Member) -> Vec<((Option<String>, String), bool)> {
        let mut out: Vec<((Option<String>, String), bool)> = self.joined_players().into_iter().map(|(k, n)| ((Some(k.clone()), n), m.owner.as_ref() == Some(&k))).collect();
        for x in &self.campaign.members {
            let name = x.player.trim();
            if x.owner.is_none() && !name.is_empty() && !out.iter().any(|((_, n), _)| n == name) {
                out.push(((None, name.to_owned()), m.owner.is_none() && m.player.trim() == name));
            }
        }
        out
    }

    fn move_to_group(&mut self, id: MemberId, group: &str) {
        if let Some(m) = self.campaign.member_mut(id) {
            m.group = group.trim().to_owned();
            self.changed = true;
        }
    }

    fn assign_member(&mut self, id: MemberId, to: Option<(Option<String>, String)>) {
        if let Some(m) = self.campaign.member_mut(id) {
            m.assign(to);
            self.changed = true;
        }
    }

    /// The card's rows for who has the character and its group (the row
    /// menu's choices, as fields).
    pub(super) fn member_places(&mut self, ui: &mut egui::Ui, lang: &Language, id: MemberId) {
        let Some(m) = self.campaign.member(id) else { return };
        let gm = lang.tr("The GM");
        let choices = self.player_choices(m);
        let name_only = lang.tr("name only");
        let mut options = vec![widgets::PickOption { label: &gm, icon: icons::USER, note: "" }];
        options.extend(choices.iter().map(|((k, n), _)| widgets::PickOption { label: n, icon: icons::USER, note: if k.is_some() { "" } else { &name_only } }));
        let current = if m.is_player() { m.player.clone() } else { gm.clone() };
        ui.label(lang.tr("Played by"));
        let width = ui.available_width();
        let assign = widgets::pick_or_create(ui, egui::Id::new(("gm_member_player", id)), icons::USER, &current, &options, &lang.tr("Write down"), width, 26.0).map(|p| match p {
            widgets::Picked::Option(0) => None,
            widgets::Picked::Option(i) => Some(choices[i - 1].0.clone()),
            widgets::Picked::Create(n) => Some((None, n)),
        });
        ui.end_row();
        let none = lang.tr("No group");
        let groups = self.campaign.groups();
        let mut options = vec![widgets::PickOption { label: &none, icon: icons::FOLDER_SIMPLE, note: "" }];
        options.extend(groups.iter().map(|g| widgets::PickOption { label: g, icon: icons::FOLDER_SIMPLE, note: "" }));
        let current = if m.group.trim().is_empty() { none.clone() } else { m.group.trim().to_owned() };
        ui.label(lang.tr("Group"));
        let group = widgets::pick_or_create(ui, egui::Id::new(("gm_member_group", id)), icons::FOLDER_SIMPLE, &current, &options, &lang.tr("New group"), width, 26.0).map(|p| match p {
            widgets::Picked::Option(0) => String::new(),
            widgets::Picked::Option(i) => groups[i - 1].clone(),
            widgets::Picked::Create(n) => n,
        });
        ui.end_row();
        if let Some(to) = assign {
            self.assign_member(id, to);
        }
        if let Some(g) = group {
            self.move_to_group(id, &g);
        }
    }

    /// The group (heading and rows, `rect`) as a drop target for the
    /// dragged member: lit while over it, with what a drop does.
    fn group_drop(&self, ui: &egui::Ui, rect: egui::Rect, shape: egui::layers::ShapeIdx, id: MemberId, group: &RosterGroup, lang: &Language) -> Option<RosterDo> {
        let ws = theme::ws(ui);
        let over = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p));
        let m = self.campaign.member(id).filter(|m| over && m.roster_group() != *group)?;
        let hint = match group {
            RosterGroup::Players => Err(lang.tr("Right-click it: Played by")),
            _ if m.is_player() => Err(lang.tr("A player's character stays under Players")),
            g => Ok(lang.tr_fmt("Move to {0}", &[&group_title(g, lang)])),
        };
        let ok = hint.is_ok();
        ui.data_mut(|d| d.insert_temp(egui::Id::new(super::DROP_HINT), hint));
        if !ok {
            return None;
        }
        ui.painter().set(shape, egui::Shape::Rect(egui::epaint::RectShape::new(rect, egui::CornerRadius::same(6), ws.accent.gamma_multiply(0.12), egui::Stroke::new(1.0_f32, ws.accent), egui::StrokeKind::Inside)));
        if !ui.input(|i| i.pointer.any_released()) {
            return None;
        }
        egui::DragAndDrop::clear_payload(ui.ctx());
        Some(RosterDo::Group(match group {
            RosterGroup::Named(g) => g.clone(),
            _ => String::new(),
        }))
    }

    /// The name of a new group, or of a player without an account.
    fn naming_dialog(&mut self, ctx: &egui::Context, lang: &Language) {
        use super::super::workspace::dialog;
        use super::drawer::Naming;
        let Some((id, what, mut text)) = self.drawer.naming.take() else { return };
        let Some(name) = self.campaign.member(id).map(|m| m.name.clone()) else { return };
        let mut done = None;
        dialog::modal(ctx, "ws_gm_roster_naming", 320.0, |ui| {
            let (head, hint, go) = match what {
                Naming::Group => ("New group for {0}", "Its name", "Move"),
                Naming::Player => ("Who plays {0}?", "The player's name", "Assign"),
            };
            dialog::heading(ui, &lang.tr_fmt(head, &[&name]));
            let field = dialog::text_input(ui, &mut text, &lang.tr(hint), ui.available_width());
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if what == Naming::Player && self.is_online() {
                dialog::note(ui, lang.tr("Only their name, for your list. To let them open it themselves, invite them on the Players page and pick them under Played by."));
            }
            dialog::buttons(ui, |ui| {
                let ok = ui.add_enabled_ui(!text.trim().is_empty(), |ui| dialog::button(ui, &lang.tr(go), true)).inner;
                if ok.clicked() || (enter && !text.trim().is_empty()) {
                    done = Some(true);
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        });
        match (done, what) {
            (None, _) => self.drawer.naming = Some((id, what, text)),
            (Some(false), _) => {}
            (Some(true), Naming::Group) => self.move_to_group(id, &text),
            (Some(true), Naming::Player) => self.assign_member(id, Some((None, text.trim().to_owned()))),
        }
    }

    /// The right drawer: its tabs and the tab's contents.
    /// The drawer: the campaign's characters (the roster).
    fn ws_drawer(&mut self, ui: &mut egui::Ui, env: &mut Env) -> Option<Action> {
        let mut action = None;
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 10, bottom: 8 }).show(ui, |ui| {
            action = self.ws_drawer_characters(ui, env);
        });
        action
    }

    /// A page of the campaign other than the Table: Players, Activity or
    /// Notes, in a column of readable width.
    fn ws_page(&mut self, ctx: &egui::Context, env: &mut Env) {
        let ws = theme::current(ctx).ws;
        let lang = env.lang;
        // The notes and the commlinks take the whole page (their own
        // columns scroll).
        if matches!(self.page, super::drawer::GmPage::Notes | super::drawer::GmPage::Commlink) {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 16, right: 8, top: 12, bottom: 4 })).show(ctx, |ui| {
                ui.label(RichText::new(lang.tr(self.page.label())).font(widgets::bold(17.0)).color(ws.text));
                ui.add_space(6.0);
                self.page_body(ui, self.page, env);
            });
            return;
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 24, right: 24, top: 16, bottom: 8 })).show(ctx, |ui| {
            crate::workspace::page_scroll(ui, ("ws_gm_page", self.page), |ui| {
                let w = ui.available_width().min(760.0);
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w);
                    ui.label(RichText::new(lang.tr(self.page.label())).font(widgets::bold(17.0)).color(ws.text));
                    ui.add_space(10.0);
                    self.page_body(ui, self.page, env);
                });
            });
        });
    }

    /// A page's contents (Players, Activity, Notes; the Table and the
    /// Encounter are laid out by `ws_ui`).
    fn page_body(&mut self, ui: &mut egui::Ui, page: super::drawer::GmPage, env: &mut Env) {
        use super::drawer::GmPage;
        let lang = env.lang;
        match page {
            GmPage::Table | GmPage::Encounter | GmPage::Scene(..) | GmPage::City => {}
            GmPage::Players => {
                self.ws_rules(ui, env);
                ui.add_space(14.0);
                self.ws_players(ui, env);
            }
            GmPage::Activity => self.ws_activity(ui, env),
            GmPage::Commlink => self.ws_commlink(ui, env),
            GmPage::Notes => {
                // The award folds away above the vault.
                if widgets::fold_line(ui, egui::Id::new("ws_gm_award"), &lang.tr("GM award")) {
                    ui.add_space(6.0);
                    self.ws_award(ui, env);
                }
                ui.add_space(6.0);
                self.ws_notes(ui, env);
            }
        }
    }

    /// The Add menu: character files, a critter, PACKS
    /// NPCs, open characters.
    pub(super) fn add_menu(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, views: &mut [CharacterView], _status: &mut Status) {
        if ui.button(lang.tr("Character file (copy into the campaign)…")).clicked() {
            ui.close();
            crate::campaign_ui::pick_characters(ui.ctx(), false);
        }
        if ui.button(lang.tr("Character file (link to the file)…")).clicked() {
            ui.close();
            crate::campaign_ui::pick_characters(ui.ctx(), true);
        }
        if ui.button(lang.tr("New character…")).on_hover_text(lang.tr("Make a character for the campaign, with its settings file for new characters")).clicked() {
            ui.close();
            self.wizard = Some(crate::wizard::Wizard::with_preset(engine, &self.campaign.default_settings, self.rules_scope(), self.campaign.settings_required));
        }
        if ui.button(lang.tr("New Critter…")).clicked() {
            ui.close();
            self.critter = Some(crate::gm_ui::CritterWizard::with_preset(engine, &self.campaign.default_settings, self.rules_scope(), self.campaign.settings_required));
        }
        if ui.button(lang.tr("NPC from PACKS Kit…")).clicked() {
            ui.close();
            self.kit = Some(crate::campaign_ui::KitForm::new(engine));
        }
        let open: Vec<usize> = (0..views.len()).filter(|&i| views[i].campaign_member.is_none()).collect();
        if !open.is_empty() {
            ui.separator();
            ui.weak(lang.tr("Add an open character"));
            for i in open {
                if ui.button(views[i].ch().display_name()).clicked() {
                    ui.close();
                    self.adopt(&mut views[i]);
                }
            }
        }
    }

    /// The campaign's rules: the settings preset (books, house rules) its
    /// characters are made with, and whether every character must use it.
    fn ws_rules(&mut self, ui: &mut egui::Ui, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        widgets::card(&ws, None).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(widgets::text(lang.tr("Campaign rules"), widgets::Role::Title, ws.text));
            ui.label(widgets::text(lang.tr("The settings (sourcebooks, house rules) the campaign's characters are made with. Online, they reach the players with the campaign."), widgets::Role::Caption, ws.muted));
            let scope = self.rules_scope();
            let current = if self.campaign.default_settings.is_empty() {
                lang.tr("None chosen")
            } else {
                let lib = env.engine.settings();
                let found = match &scope {
                    Some(s) => lib.find_in(&self.campaign.default_settings, Some(s)),
                    None => lib.find(&self.campaign.default_settings),
                };
                found.map_or_else(|| self.campaign.default_settings.clone(), CharacterSettings::name)
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let engine = env.engine.clone();
                crate::combo::Combo::from_id_salt("gm_campaign_rules").selected_text(current).width(340.0).show_ui(ui, |ui| self.default_settings_menu(ui, &engine, scope.as_deref(), lang)).response.on_hover_text(lang.tr("Choose the campaign's settings"));
            });
            ui.add_enabled_ui(!self.campaign.default_settings.is_empty(), |ui| {
                let mut req = self.campaign.settings_required;
                if widgets::check(ui, &mut req, &lang.tr("Required for every character")).on_hover_text(lang.tr("Every character in the campaign uses these settings: characters players bring are switched to them, and they cannot switch away.")).changed() {
                    let preset = self.campaign.default_settings.clone();
                    self.set_rules(env.engine, preset, req);
                }
            });
            if scope.is_some() {
                ui.label(widgets::text(lang.tr("The campaign keeps its own copy of its settings. Edit them in Settings under House rules, at this campaign: every player gets your changes at once."), widgets::Role::Caption, ws.muted));
            }
        });
    }

    /// The campaign's settings preset for new characters (the wizards
    /// start on it; online, it reaches the players with their characters).
    /// Online: the campaign's own rulesets, then the GM's presets (picking
    /// one gives the campaign a copy), then the built-ins.
    fn default_settings_menu(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, scope: Option<&str>, lang: &Language) {
        let ws = theme::ws(ui);
        let mut chosen = None;
        let mut pick = |ui: &mut egui::Ui, key: String, label: String, on: bool| {
            if crate::combo::selectable_label(ui, on, label).clicked() {
                ui.close();
                if !on {
                    chosen = Some(key);
                }
            }
        };
        let current = self.campaign.default_settings.clone();
        pick(ui, String::new(), lang.tr("None chosen"), current.is_empty());
        let lib = engine.settings();
        let creation = |p: &&CharacterSettings| matches!(p.build_method().as_str(), "Priority" | "SumtoTen" | "Karma" | "LifeModule");
        let campaign: Vec<&CharacterSettings> = scope.map(|s| lib.campaign_presets(s).filter(creation).collect()).unwrap_or_default();
        let group = |ui: &mut egui::Ui, title: String| {
            ui.add_space(4.0);
            ui.label(widgets::text(title, widgets::Role::Caption, ws.muted));
        };
        if scope.is_some() {
            group(ui, lang.tr("This campaign's"));
            for p in &campaign {
                pick(ui, p.key(), p.name(), p.key() == current);
            }
        }
        let yours: Vec<&CharacterSettings> = lib.presets.iter().filter(|p| p.is_user()).filter(creation).filter(|p| !campaign.iter().any(|c| c.key() == p.key())).collect();
        if !yours.is_empty() {
            group(ui, if scope.is_some() { lang.tr("Yours (the campaign gets a copy)") } else { lang.tr("Yours") });
            for p in yours {
                pick(ui, p.key(), p.name(), scope.is_none() && p.key() == current);
            }
        }
        group(ui, lang.tr("Built-in"));
        for p in lib.presets.iter().filter(|p| p.is_builtin()).filter(creation) {
            pick(ui, p.key(), p.name(), p.key() == current);
        }
        if let Some(key) = chosen {
            let required = self.campaign.settings_required;
            self.set_rules(engine, key, required);
        }
    }

    // ----- the page -----

    /// The GM screen's panels (the sidebar is drawn by the shell with
    /// [`GmScreen::ws_sidebar`]), and its dialogs.
    pub fn ws_ui(&mut self, ctx: &egui::Context, env: &mut Env) -> Option<Action> {
        let ws = theme::current(ctx).ws;
        let mut action = None;
        self.put_dialog(ctx, env);
        self.ai_dialog(ctx, env);
        if let Some(n) = self.notice.take() {
            *env.status = Some(n);
        }
        // A page asked for (a board sticky's link, Ctrl+K): the Notes page.
        if let Some(target) = crate::notes_ui::take_open(ctx) {
            if let Some(s) = self.online.as_ref().map(|o| o.session.clone()) {
                if self.notes.open_target(&s, &target) {
                    self.page = super::drawer::GmPage::Notes;
                } else {
                    *env.status = Some((env.lang.tr_fmt("No page \"{0}\" yet", &[&target]), true));
                }
            }
        }
        if let Some(p) = self.notes.take_problem() {
            *env.status = Some((p, true));
        }
        if let Some(p) = self.notes.take_notice() {
            *env.status = Some((p, false));
        }
        self.take_picked(env.engine, env.status);
        if self.campaign.encounters.is_empty() {
            self.campaign.encounters.push(chummer_core::campaign::Encounter::new("Encounter 1"));
        }
        self.encounter = self.encounter.min(self.campaign.encounters.len() - 1);
        if self.page == super::drawer::GmPage::City {
            self.ws_city(ctx, env);
            if self.ws_dialogs.here(ctx) {
                self.windows(ctx, env.engine, env.lang, env.views, env.status);
            }
            return action;
        }
        if let super::drawer::GmPage::Scene(kind, id) = self.page {
            self.ws_boards(ctx, env, kind, id);
            if self.ws_dialogs.here(ctx) {
                self.windows(ctx, env.engine, env.lang, env.views, env.status);
            }
            return action;
        }
        if !matches!(self.page, super::drawer::GmPage::Table | super::drawer::GmPage::Encounter) {
            self.ws_page(ctx, env);
            if self.ws_dialogs.here(ctx) {
                self.windows(ctx, env.engine, env.lang, env.views, env.status);
            }
            return action;
        }
        if !env.pops.is_out(key(Panel::Roster)) {
            egui::SidePanel::right("ws_gm_drawer").exact_width(280.0).resizable(false).frame(egui::Frame::new().fill(ws.chrome)).show(ctx, |ui| {
                controls::contain(ui, |ui| {
                    if let Some(a) = self.ws_drawer(ui, env) {
                        action = Some(a);
                    }
                })
            });
        }
        if self.page == super::drawer::GmPage::Table {
            // The dashboard: empty for now.
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 24, right: 24, top: 40, bottom: 8 })).show(ctx, |ui| {
                widgets::empty_state(ui, icons::USERS_THREE, &env.lang.tr("The table"), &env.lang.tr("The campaign's dashboard is still to come. The encounter, initiative and combatants are on the Encounter tab; the chat is on the left."));
            });
            if self.ws_dialogs.here(ctx) {
                self.windows(ctx, env.engine, env.lang, env.views, env.status);
            }
            return action;
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 8 })).show(ctx, |ui| {
            self.encounter_view(ui, env, &mut action);
        });
        if self.ws_dialogs.here(ctx) {
            self.windows(ctx, env.engine, env.lang, env.views, env.status);
        }
        action
    }

    /// The Encounter tab (and its window): the board and, beside it on a
    /// wide page (else under it), the selected combatant's card. The
    /// card is a sheet the selected row opens into, like a tab into its
    /// page, so it reads as that row's.
    pub(crate) fn encounter_view(&mut self, ui: &mut egui::Ui, env: &mut Env, action: &mut Option<Action>) {
        let ws = theme::ws(ui);
        let h = ui.available_height();
        let w = ui.available_width();
        let wide = w >= 820.0;
        let enc = if wide { egui::vec2((w * 0.38).clamp(300.0, 420.0), h) } else { egui::vec2(w, (h * 0.42).max(180.0)) };
        let layout = if wide { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
        let row_id = egui::Id::new("ws_gm_selected_row");
        ui.ctx().data_mut(|d| d.remove::<Option<egui::Rect>>(row_id));
        let mut sheet = egui::Rect::NOTHING;
        let mut bg = None;
        ui.with_layout(layout, |ui| {
            let gap = ui.spacing().item_spacing;
            ui.allocate_ui_with_layout(enc, egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_gm_encounter_scroll").auto_shrink(false).max_height(enc.y).show(ui, |ui| {
                    // Room on the right for the row's join to the sheet.
                    egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 2, top: 0, bottom: 0 }).show(ui, |ui| self.block(ui, Panel::Encounter, env, action));
                });
            });
            ui.add_space(if wide { (10.0 - gap.x).max(0.0) } else { (8.0 - gap.y).max(0.0) });
            let rest = egui::vec2(ui.available_width(), ui.available_height());
            let (rect, _) = ui.allocate_exact_size(rest, egui::Sense::hover());
            sheet = rect;
            bg = Some(ui.painter().add(egui::Shape::Noop));
            let inner = rect.shrink2(egui::vec2(14.0, 12.0));
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            cui.set_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect()));
            if env.pops.is_out(key(Panel::Card)) {
                if popout::placeholder(&mut cui, env.lang) {
                    env.pops.dock(key(Panel::Card));
                }
            } else {
                egui::ScrollArea::vertical().id_salt("ws_gm_card_scroll").auto_shrink(false).show(&mut cui, |ui| {
                    ui.set_max_width(ui.available_width());
                    if let Some(a) = self.ws_card(ui, env, true) {
                        *action = Some(a);
                    }
                });
            }
        });
        let row = ui.ctx().data(|d| d.get_temp::<Option<egui::Rect>>(row_id)).flatten();
        let joined = wide && self.combatant.is_some() && row.is_some_and(|r| r.top() >= sheet.top() && r.bottom() <= sheet.bottom());
        let edge = if joined { ws.primary } else { ws.divider };
        if let Some(i) = bg {
            ui.painter().set(i, egui::Shape::rect_filled(sheet, egui::CornerRadius::same(8), ws.raised));
        }
        let p = ui.painter();
        p.rect_stroke(sheet, egui::CornerRadius::same(8), egui::Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
        if let (true, Some(r)) = (joined, row) {
            // The row runs into the sheet: one shape, open between them.
            let join = egui::Rect::from_min_max(egui::pos2(r.right() - 6.0, r.top()), egui::pos2(sheet.left() + 1.5, r.bottom()));
            p.rect_filled(join, egui::CornerRadius::ZERO, ws.raised);
            let line = egui::Stroke::new(1.0_f32, ws.primary);
            p.hline(join.x_range(), r.top() + 0.5, line);
            p.hline(join.x_range(), r.bottom() - 0.5, line);
        }
    }

    /// Whether a dialog (new critter, PACKS kit, improvement) is open.
    pub fn ws_has_dialog(&self) -> bool {
        self.critter.is_some() || self.kit.is_some() || self.improvement_for.is_some()
    }

    /// Note a press in the window `ctx` draws (see
    /// [`popout::DialogHome`]).
    pub fn ws_track_dialogs(&mut self, ctx: &egui::Context) {
        let open = self.ws_has_dialog();
        self.ws_dialogs.track(ctx, open);
    }

    /// Which window the dialogs show in.
    pub fn ws_dialog_home(&mut self) -> &mut popout::DialogHome {
        &mut self.ws_dialogs
    }

    /// The dialogs, when they belong to the pop-out `ctx` draws.
    pub fn ws_dialogs_in(&mut self, ctx: &egui::Context, env: &mut Env) {
        if self.ws_dialogs.here(ctx) && ctx.viewport_id() != egui::ViewportId::ROOT {
            self.windows(ctx, env.engine, env.lang, env.views, env.status);
        }
    }

    /// A popped-out part's contents (`None`: the activity feed).
    pub fn ws_panel(&mut self, ui: &mut egui::Ui, panel: Option<Panel>, env: &mut Env) -> Option<Action> {
        let mut action = None;
        match panel {
            None => self.ws_activity(ui, env),
            Some(Panel::Encounter) => {
                self.ws_encounter_select(ui, env.lang);
                ui.add_space(8.0);
                self.ws_encounter(ui, env);
            }
            Some(p) => self.body(ui, p, env, &mut action),
        }
        action
    }

    /// An inspector or encounter block with its pop-out button.
    fn block(&mut self, ui: &mut egui::Ui, p: Panel, env: &mut Env, action: &mut Option<Action>) {
        let enc = &self.campaign.encounters[self.encounter];
        let title = if p == Panel::Encounter && enc.round > 0 { env.lang.tr_fmt("Round {0}", &[&enc.round]) } else { env.lang.tr(p.title()) };
        if p == Panel::Encounter {
            self.ws_encounter_select(ui, env.lang);
            ui.add_space(8.0);
        }
        let b = match p {
            Panel::Encounter => Block::bare(key(p), &title),
            _ => Block::inspector(key(p), &title),
        };
        let ws = theme::ws(ui);
        let lang = env.lang;
        let mut roll = false;
        let mut invite = false;
        let online = self.is_online();
        let enc = &self.campaign.encounters[self.encounter];
        let (round, pass) = (enc.round, enc.pass);
        // The block borrows the pop-outs; the body gets the rest.
        let mut none = PopOuts::default();
        let mut inner = Env { engine: env.engine, lang: env.lang, views: &mut *env.views, status: &mut *env.status, net: &mut *env.net, pops: &mut none };
        b.show(
            ui,
            env.pops,
            lang,
            |ui| match p {
                Panel::Encounter => {
                    roll = widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr("Roll initiative"), Look::Secondary, 24.0).on_hover_text(lang.tr("Start the next combat round: everyone rolls")).clicked();
                    if round > 0 {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(RichText::new(lang.tr_fmt("Pass {0}", &[&pass])).size(12.0).color(ws.muted));
                        });
                    }
                }
                Panel::Players if online => {
                    invite = widgets::button(ui, Some(icons::LINK), &lang.tr("Invite"), Look::Ghost, 22.0).on_hover_text(lang.tr("A link for one player")).clicked();
                }
                _ => {}
            },
            |ui| self.body(ui, p, &mut inner, action),
        );
        if roll {
            self.roll_initiative(env.views);
        }
        if invite {
            self.new_invite(env.net);
        }
    }

    /// A part's contents.
    fn body(&mut self, ui: &mut egui::Ui, p: Panel, env: &mut Env, action: &mut Option<Action>) {
        match p {
            Panel::Encounter => self.ws_encounter(ui, env),
            Panel::Card => {
                if let Some(a) = self.ws_card(ui, env, false) {
                    *action = Some(a);
                }
            }
            Panel::Players => self.ws_players(ui, env),
            Panel::Award => self.ws_award(ui, env),
            Panel::Notes => self.ws_notes(ui, env),
            Panel::Chat => {
                let h = ui.available_height();
                if let Some(a) = self.ws_sidebar(ui, env, h, None) {
                    *action = Some(a);
                }
            }
            Panel::Roster => {
                if let Some(a) = self.ws_drawer(ui, env) {
                    *action = Some(a);
                }
            }
            Panel::Page(super::drawer::GmPage::Encounter) => {
                egui::Frame::new().inner_margin(egui::Margin::same(4)).show(ui, |ui| self.encounter_view(ui, env, action));
            }
            Panel::Page(super::drawer::GmPage::Notes) => self.page_body(ui, super::drawer::GmPage::Notes, env),
            Panel::Page(p) => {
                egui::ScrollArea::vertical().id_salt(("ws_gm_page_window", p)).auto_shrink(false).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| self.page_body(ui, p, env));
                });
            }
        }
    }

    /// Whether the panel scrolls by itself in its window (the chat, the
    /// characters and the pages do).
    pub fn scrolls_itself(panel: Option<Panel>) -> bool {
        matches!(panel, Some(Panel::Chat | Panel::Roster | Panel::Page(_)))
    }

    // ----- encounter -----

    /// The encounter: pick one; rename, new, delete and reset in a menu.
    pub(crate) fn ws_encounter_select(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        // The encounter: pick, rename, new, delete, reset.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let names: Vec<String> = self.campaign.encounters.iter().map(|e| e.name.clone()).collect();
            let mut new = false;
            let mut delete = false;
            let mut reset = false;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = widgets::icon_button(ui, icons::DOTS_THREE, 26.0).on_hover_text(lang.tr("Encounter"));
                egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    let e = &mut self.campaign.encounters[self.encounter];
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(widgets::overline(&lang.tr("Name"), &ws));
                    self.changed |= widgets::text_field(ui, &mut e.name, &lang.tr("Encounter name"), 200.0).changed();
                    ui.add_space(2.0);
                    new = widgets::wide_button(ui, Some(icons::PLUS), &lang.tr("New encounter"), Look::Ghost, 26.0).clicked();
                    let round = self.campaign.encounters[self.encounter].round > 0;
                    reset = ui.add_enabled_ui(round, |ui| widgets::wide_button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr("Reset to round 1"), Look::Ghost, 26.0)).inner.clicked();
                    if self.campaign.encounters.len() > 1 {
                        // Not a command (no undo): a second click confirms.
                        let cid = egui::Id::new(("ws_gm_delete_encounter", self.encounter));
                        let armed: bool = ui.data(|d| d.get_temp(cid)).unwrap_or(false);
                        let label = if armed { lang.tr("Click again to delete") } else { lang.tr("Delete encounter") };
                        if widgets::wide_button(ui, Some(icons::TRASH), &label, Look::Danger, 26.0).clicked() {
                            delete = armed;
                            ui.data_mut(|d| d.insert_temp(cid, !armed));
                        }
                    }
                });
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let w = ui.available_width();
                    crate::combo::Combo::from_id_salt("ws_gm_encounter").selected_text(names[self.encounter].clone()).width(w).show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            crate::combo::selectable_value(ui, &mut self.encounter, i, n);
                        }
                    });
                });
            });
            if new {
                let n = self.campaign.encounters.len() + 1;
                self.campaign.encounters.push(chummer_core::campaign::Encounter::new(format!("Encounter {n}")));
                self.encounter = n - 1;
                self.changed = true;
            }
            if delete {
                self.campaign.encounters.remove(self.encounter);
                self.encounter = 0;
                self.changed = true;
            }
            if reset {
                self.campaign.encounters[self.encounter].reset();
                self.changed = true;
            }
        });
    }

    pub(crate) fn ws_encounter(&mut self, ui: &mut egui::Ui, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        ui.spacing_mut().item_spacing.y = 8.0;
        let order = self.campaign.encounters[self.encounter].order();
        let current = self.campaign.encounters[self.encounter].current();
        let mut todo: Option<(usize, RowDo)> = None;
        let mut renamed = None;
        // The list is where a member dragged from the roster drops.
        self.encounter_drop_zone(ui, lang, env.views, |gm, ui, _| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if order.is_empty() {
                    ui.label(RichText::new(lang.tr("Add combatants: drag characters here from the roster, use their + button, or add quick ones by name.")).size(11.5).color(ws.muted));
                }
                for i in order {
                    let e = &gm.campaign.encounters[gm.encounter];
                    let c = &e.combatants[i];
                    let kind = c.member.and_then(|m| gm.campaign.member(m)).map(|m| lang.tr(m.kind.as_str())).unwrap_or_else(|| lang.tr("Other"));
                    let roll = c.member.and_then(|m| gm.rolls.iter().find(|r| r.member == Some(m)));
                    let look = RowLook { current: current == Some(i), selected: gm.combatant == Some(c.id), pass: e.pass };
                    let rename = gm.renaming.as_mut().filter(|(a, _)| *a == RenameAt::Combatant(c.id)).map(|(_, t)| t);
                    let boosts = c.member.and_then(|m| gm.live.get(&m)).map_or(&[][..], |l| l.boosts.as_slice());
                    let (d, r) = encounter_row(ui, c, kind, look, roll, rename, (boosts, &mut gm.adjust_form), lang);
                    if let Some(d) = d {
                        todo = Some((i, d));
                    }
                    renamed = renamed.or(r);
                }
            });
        });
        if let Some(commit) = renamed {
            self.finish_rename(commit, env.views, env.status);
        }
        if let Some((i, d)) = todo {
            let e = &mut self.campaign.encounters[self.encounter];
            match d {
                RowDo::Select => {
                    let (cid, m) = (e.combatants[i].id, e.combatants[i].member);
                    self.select_combatant(cid, m);
                }
                RowDo::Acted(on) => {
                    e.combatants[i].acted = on;
                    self.changed = true;
                }
                RowDo::Delayed(on) => {
                    e.combatants[i].delayed = on;
                    self.changed = true;
                }
                RowDo::Score(s) => {
                    e.combatants[i].score = s;
                    self.changed = true;
                }
                RowDo::Adjust(a) => self.adjust(i, a),
                RowDo::Unadjust(k) => self.unadjust(i, k),
                RowDo::Seize => self.seize(i, env.views),
                RowDo::Blitz => self.blitz(i, env.views),
                RowDo::Remove => self.remove_combatant(i),
                RowDo::Rename => {
                    let cid = e.combatants[i].id;
                    self.start_rename(RenameAt::Combatant(cid));
                }
            }
        }
        // Next and next pass.
        let e = &self.campaign.encounters[self.encounter];
        let (has_current, has_pass) = (e.current().is_some(), e.round > 0 && e.has_next_pass());
        let mut next = false;
        let mut pass = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pass = ui.add_enabled_ui(has_pass, |ui| widgets::button(ui, None, &format!("{} −10", lang.tr("Next pass")), Look::Secondary, 28.0)).inner.on_hover_text(lang.tr("Everyone loses 10")).clicked();
                next = ui.add_enabled_ui(has_current, |ui| widgets::wide_button(ui, Some(icons::SKIP_FORWARD), &lang.tr("Next"), Look::Primary, 28.0)).inner.on_hover_text(lang.tr("Mark the current combatant as acted")).clicked();
            });
        });
        if next {
            self.campaign.encounters[self.encounter].advance();
            self.changed = true;
        }
        if pass {
            self.campaign.encounters[self.encounter].next_pass();
            self.changed = true;
        }
        // Adding combatants.
        let mut add = None;
        let mut add_group = None;
        let mut adhoc = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            widgets::flush(ui);
            let r = widgets::button(ui, Some(icons::PLUS), &lang.tr("Add to encounter"), Look::Ghost, 24.0);
            egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).width(300.0).show(|ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                // A search over the roster, then by heading, each with an All entry.
                let sid = egui::Id::new("ws_gm_add_search");
                let mut needle: String = ui.data(|d| d.get_temp(sid)).unwrap_or_default();
                let field = crate::workspace::dialog::search(ui, &mut needle, &lang.tr("Search the roster"), 300.0);
                if r.clicked() {
                    field.request_focus();
                }
                let pick_first = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let n = needle.trim().to_lowercase();
                let mut first = true;
                egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (group, ms) in self.campaign.roster() {
                        let ms: Vec<_> = ms.into_iter().filter(|m| !m.archived && self.can_join(m.id) && (n.is_empty() || crate::combo::matches(&m.name, &n))).collect();
                        if ms.is_empty() {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.label(widgets::overline(&group_title(&group, lang), &ws));
                            if ms.len() > 1 && n.is_empty() && widgets::button(ui, None, &lang.tr_fmt("All {0}", &[&ms.len()]), Look::Ghost, 20.0).clicked() {
                                add_group = Some(group.clone());
                                ui.close();
                            }
                        });
                        for m in ms {
                            if crate::combo::selectable_label(ui, false, &m.name).clicked() || (first && pick_first) {
                                add = Some(m.id);
                                ui.close();
                            }
                            first = false;
                        }
                    }
                    if first {
                        ui.label(RichText::new(lang.tr("Nobody matches.")).size(11.5).color(ws.muted));
                    }
                });
                ui.data_mut(|d| d.insert_temp(sid, if add.is_some() { String::new() } else { needle }));
                // The players' drones on autopilot act on their own
                // initiative (Pilot × 2 + 4D6); jumped-in ones act on their rigger's.
                let drones: Vec<(String, i32, i32, i32)> = self
                    .campaign
                    .members
                    .iter()
                    .filter_map(|m| self.live.get(&m.id).map(|l| (m, l)))
                    .flat_map(|(m, l)| {
                        l.sheet
                            .drones
                            .iter()
                            .filter(|p| p.test == chummer_core::play::rigging::Test::Initiative && p.mode == chummer_core::play::rigging::Mode::Autopilot)
                            .map(|p| (format!("{} ({})", p.vehicle_name, m.name), p.dice, p.init_dice, 0))
                            .collect::<Vec<_>>()
                    })
                    .filter(|(n, ..)| !self.campaign.encounters.get(self.encounter).is_some_and(|e| e.combatants.iter().any(|c| c.name == *n)))
                    .collect();
                if !drones.is_empty() {
                    ui.label(widgets::overline(&lang.tr("Drones on autopilot"), &ws));
                    for (n, score, dice, _) in drones {
                        if crate::combo::selectable_label(ui, false, format!("{n} ({score} + {dice}d6)")).clicked() {
                            self.adhoc = (n, score, dice.max(1) as u32);
                            adhoc = true;
                            ui.close();
                        }
                    }
                }
                widgets::rule(ui);
                ui.label(RichText::new(lang.tr("A combatant without a character sheet")).size(11.5).color(ws.muted));
                widgets::text_field(ui, &mut self.adhoc.0, &lang.tr("Name"), 300.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(lang.tr("Initiative")).size(11.5).color(ws.muted));
                    widgets::num_stepper(ui, "ws_gm_adhoc_init", &mut self.adhoc.1, 0, 40, &lang.tr("Lower"), &lang.tr("Raise"));
                    ui.label("+");
                    let mut dice = self.adhoc.2 as i32;
                    widgets::num_stepper(ui, "ws_gm_adhoc_dice", &mut dice, 1, 5, &lang.tr("Fewer dice"), &lang.tr("More dice"));
                    self.adhoc.2 = dice as u32;
                    ui.label("d6");
                    if ui.add_enabled_ui(!self.adhoc.0.trim().is_empty(), |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("Add"), Look::Secondary, 24.0)).inner.clicked() {
                        adhoc = true;
                    }
                });
            });
            // (All of a group, or one character: the roster's ⊕ on its
            // heading or its row, or a drag; one place each.)
        });
        if let Some(m) = add {
            self.add_to_encounter(m, env.views, true);
        }
        if let Some(g) = add_group {
            self.add_group_to_encounter(&g, env.views);
        }
        if adhoc {
            self.add_adhoc();
        }
    }

    // ----- the card -----

    /// The combatant's card. `header`: with its title row (docked).
    fn ws_card(&mut self, ui: &mut egui::Ui, env: &mut Env, header: bool) -> Option<Action> {
        let ws = theme::ws(ui);
        let lang = env.lang;
        match self.card() {
            Card::AdHoc(i) => {
                if header {
                    let c = &self.campaign.encounters[self.encounter].combatants[i];
                    let (name, at) = (c.name.clone(), RenameAt::Combatant(c.id));
                    let mut text = self.renaming_at(at).cloned();
                    let t = card_title(ui, env.pops, lang, &name, &lang.tr("A combatant without a character sheet"), text.as_mut(), |_| {});
                    self.title_done(at, t, text, env);
                }
                self.ws_adhoc(ui, i, lang);
                None
            }
            Card::Member(id) => self.ws_member(ui, id, env, header),
            Card::None => {
                widgets::empty_state(ui, icons::CURSOR_CLICK, &lang.tr("Nothing selected"), &lang.tr("Select a combatant or a character to see its condition monitors and weapons."));
                let _ = ws;
                None
            }
        }
    }

    fn ws_adhoc(&mut self, ui: &mut egui::Ui, i: usize, lang: &Language) {
        let ws = theme::ws(ui);
        let mut attack = None;
        let mut dirty = false;
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let c = &mut self.campaign.encounters[self.encounter].combatants[i];
            let t = c.track.get_or_insert_with(Default::default);
            // The rest beside the monitors, or under them when narrow.
            let beside = ui.available_width() >= 400.0;
            let layout = if beside { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), layout, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(16.0, 10.0);
                let physical = Track { label: lang.tr("Physical"), color: ws.physical, boxes: t.physical, filled: t.physical_filled, threshold: 3 };
                let stun = Track { label: lang.tr("Stun"), color: ws.stun, boxes: t.stun, filled: t.stun_filled, threshold: 3 };
                let top = ui.cursor().top();
                match widgets::condition_monitor(ui, "ws_gm_adhoc", &physical, &stun, 0, &lang.tr("Overflow")) {
                    Some(CmClick::Physical(n)) => {
                        t.physical_filled = n;
                        dirty = true;
                    }
                    Some(CmClick::Stun(n)) => {
                        t.stun_filled = n;
                        dirty = true;
                    }
                    None => {}
                }
                let h = (ui.min_rect().bottom() - top).max(100.0);
                widgets::divider(ui, beside.then_some(h));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let wm = chummer_core::campaign::damage::wound_modifier(t.physical_filled, t.stun_filled, t.physical, 3);
                    ui.horizontal(|ui| {
                        let (color, edge) = if wm != 0 { (ws.warning, ws.warning) } else { (ws.muted, ws.divider) };
                        widgets::tag(ui, &format!("{} {wm}", lang.tr("CM Penalty:")), color, edge);
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(lang.tr("Physical")).size(11.5).color(ws.muted));
                        dirty |= widgets::num_stepper(ui, "gm_track_physical", &mut t.physical, 1, 30, &lang.tr("Fewer boxes"), &lang.tr("More boxes")).changed();
                        ui.label(RichText::new(lang.tr("Stun")).size(11.5).color(ws.muted));
                        dirty |= widgets::num_stepper(ui, "gm_track_stun", &mut t.stun, 0, 30, &lang.tr("Fewer boxes"), &lang.tr("More boxes")).changed();
                    });
                    ui.label(widgets::overline(&lang.tr("Damage"), &ws));
                    attack = damage_entry(ui, &mut self.damage, lang, &lang.tr("Apply"), false);
                });
            });
        });
        if let Some(a) = attack {
            self.damage_adhoc(i, a);
        }
        ui.add_space(8.0);
        ui.label(widgets::title(&lang.tr("Notes"), &ws));
        let c = &mut self.campaign.encounters[self.encounter].combatants[i];
        dirty |= super::dialog::notes_area(ui, ("ws_gm_cnotes", &c.id), &mut c.notes, 3, &lang.tr("Wounds, plans, what they know")).changed();
        self.changed |= dirty;
    }

    fn ws_member(&mut self, ui: &mut egui::Ui, id: MemberId, env: &mut Env, header: bool) -> Option<Action> {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let sheet = self.live.get(&id).map(|l| l.sheet.clone())?;
        let m = self.campaign.member(id).cloned()?;
        let doc = doc_ref(&self.live, env.views, id)?;
        let mut todo: Vec<CardDo> = Vec::new();
        // Everything the card shows, read before drawing.
        let (plabel, slabel) = crate::ai_ui::cm_labels(doc, lang);
        let physical = Track { label: plabel, color: ws.physical, boxes: sheet.physical_cm, filled: chummer_core::play::ai::physical_filled(doc), threshold: sheet.cm_threshold };
        let stun = Track { label: slabel, color: ws.stun, boxes: sheet.stun_cm, filled: chummer_core::play::ai::stun_filled(doc), threshold: if doc.is_ai() { 0 } else { sheet.cm_threshold } };
        let created = doc.created;
        // A portrait of the build (natural filled, augmented outlined).
        let radar_axes = crate::workspace::radar::axes(doc, &sheet, None);
        let edge_total = sheet.attr("EDG").max(0);
        let edge_used = doc.doc.get_i32("edgeused").unwrap_or(0).clamp(0, edge_total);
        let device = matrix::shown_device(doc).cloned();
        let vehicles: Vec<_> = doc.items("vehicles", "vehicle").into_iter().take(4).cloned().collect();
        // Name, stats, guid, whether it has a choke and the choke set.
        type Choke = Option<chummer_core::play::choke::Choke>;
        let mut weapons: Vec<(String, chummer_core::items::weapon::WeaponStats, String, bool, Choke)> = doc
            .items("weapons", "weapon")
            .into_iter()
            .map(|w| ({ let n = w.get("weaponname"); if n.is_empty() { w.get("name") } else { n } }, chummer_core::items::weapon::stats(doc, &sheet, w), w.get("guid"), chummer_core::play::choke::has_choke(w), chummer_core::play::choke::choke(w)))
            .collect();
        // The same weapon again (a critter's four spurs) is one row.
        let mut n = 0;
        while n < weapons.len() {
            let (name, st, _, _, set) = weapons[n].clone();
            let mut at = 0;
            weapons.retain(|w| {
                at += 1;
                at <= n + 1 || !(w.0 == name && w.1 == st && w.4 == set)
            });
            n += 1;
        }
        let more_weapons = weapons.len().saturating_sub(5);
        weapons.truncate(5);
        let mut rated: Vec<_> = sheet.skills.iter().filter(|s| s.rating > 0 && !s.disabled).collect();
        rated.sort_by(|a, b| b.rating.cmp(&a.rating).then(a.name.cmp(&b.name)));
        // A list cut short says how many more there are.
        let more = |v: Vec<(String, String)>, total: usize| {
            let rest = total - v.len();
            (v, (rest > 0).then(|| lang.tr_fmt("+{0} more", &[&rest])))
        };
        let rated_n = rated.len();
        let skills = more(rated.into_iter().take(6).map(|s| (lang.data_name("skills.xml", "", &s.name), s.rating.to_string())).collect(), rated_n);
        // Custom names, as the player sees them.
        let named = |e: &chummer_core::xml::Element, field: &str| {
            let n = e.get(field);
            if n.is_empty() { e.get("name") } else { n }
        };
        let gear: Vec<(String, String)> = doc
            .items("armors", "armor")
            .into_iter()
            .filter(|a| a.get_bool("equipped").unwrap_or(false))
            .map(|a| (named(a, "armorname"), format!("{} {}", lang.tr("Armor"), a.get("armor"))))
            .chain(doc.items("gears", "gear").into_iter().map(|g| (named(g, "gearname"), g.get_f64("qty").filter(|q| *q > 1.0).map(|q| format!("×{}", chummer_core::improvement::fmt_num(q))).unwrap_or_default())))
            .collect();
        let gear_n = gear.len();
        let gear = more(gear.into_iter().take(6).collect(), gear_n);
        let all_q = doc.items("qualities", "quality");
        let qualities = more(all_q.iter().take(6).map(|q| (q.get("name"), String::new())).collect(), all_q.len());
        let tag = if m.group.is_empty() { lang.tr(m.kind.as_str()) } else { format!("{} ({})", lang.tr(m.kind.as_str()), m.group) };
        let mut rename = self.renaming.as_ref().filter(|(a, _)| *a == RenameAt::Card(id)).map(|(_, t)| t.clone());
        let mut title = TitleOut::default();
        if !header {
            // In its own window: who it is (the window follows the card).
            ui.horizontal(|ui| {
                title = name_title(ui, &m.name, 15.0, rename.as_mut(), lang);
                widgets::tag(ui, &tag, ws.muted, ws.divider);
            });
            ui.add_space(6.0);
        }
        if header {
            // Narrow: the buttons are their icons.
            let words = ui.available_width() >= 420.0;
            let (open, improve) = (lang.tr("Open"), lang.tr("Add Improvement"));
            let word = |t: &'_ str| if words { t.to_owned() } else { String::new() };
            title = card_title(ui, env.pops, lang, &m.name, if words { &tag } else { "" }, rename.as_mut(), |ui| {
                if widgets::button(ui, Some(icons::ARROW_SQUARE_OUT), &word(&open), Look::Ghost, 24.0).on_hover_text(lang.tr("Open the character in its own tab")).clicked() {
                    todo.push(CardDo::Open);
                }
                if widgets::button(ui, Some(icons::PLUS), &word(&improve), Look::Ghost, 24.0).on_hover_text(lang.tr("A custom improvement: the GM allows it")).clicked() {
                    todo.push(CardDo::Improve);
                }
            });
        }
        if title.start {
            todo.push(CardDo::Rename);
        }
        if let Some(commit) = title.renamed {
            todo.push(CardDo::Renamed(commit));
        }
        // Condition monitors, Edge and damage.
        widgets::card_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The rest beside the monitors, or under them when narrow.
            let beside = ui.available_width() >= 400.0;
            let layout = if beside { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), layout, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(16.0, 10.0);
                let top = ui.cursor().top();
                match widgets::condition_monitor(ui, ("ws_gm_cm", id), &physical, &stun, sheet.cm_overflow, &lang.tr("Overflow")) {
                    Some(CmClick::Physical(n)) => todo.push(CardDo::Physical(n)),
                    Some(CmClick::Stun(n)) => todo.push(CardDo::Stun(n)),
                    None => {}
                }
                let h = (ui.min_rect().bottom() - top).max(100.0);
                widgets::divider(ui, beside.then_some(h));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let penalty = format!("{} {}", lang.tr("CM Penalty:"), sheet.wound_modifier);
                        if sheet.wound_modifier != 0 {
                            widgets::tag(ui, &penalty, ws.warning, ws.warning);
                        } else {
                            ui.label(RichText::new(penalty).size(11.5).color(ws.muted));
                        }
                        crate::view::play::sustain_tag(ui, &sheet, lang);
                        ui.label(RichText::new(format!("{} {}", lang.tr("Armor"), sheet.armor)).size(11.5).color(ws.muted));
                    });
                    if created {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(RichText::new(lang.tr("Edge")).font(widgets::bold(12.0)).color(ws.text));
                            let available = edge_total - edge_used;
                            let tip = |n: i32, on: bool| format!("{} {n} / {edge_total}: {}", lang.tr("Edge"), if on { lang.tr("available") } else { lang.tr("spent") });
                            if let Some(a) = widgets::edge_boxes(ui, ("ws_gm_edge", id), edge_total, available, tip) {
                                todo.push(CardDo::EdgeUsed(edge_total - a));
                            }
                            ui.label(widgets::mono(format!("{available}/{edge_total}"), 11.0, ws.muted));
                        });
                    }
                    ui.label(widgets::overline(&lang.tr("Damage"), &ws));
                    if let Some(a) = damage_entry(ui, &mut self.damage, lang, &lang.tr_fmt("Apply to {0}", &[&m.name]), true) {
                        todo.push(CardDo::Damage(a));
                    }
                });
                if beside && ui.available_width() >= 100.0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let _ = crate::workspace::radar::show(ui, ("gm", id), &radar_axes, 96.0, false);
                    });
                }
            });
            // Matrix and vehicles (as on the Classic card).
            if device.is_some() || !vehicles.is_empty() {
                ui.add_space(8.0);
                widgets::divider(ui, None);
                ui.add_space(6.0);
                // Blocks of one width, a track of 12 boxes to a row.
                let block = 190.0_f32.min(ui.available_width());
                let caption = |ui: &mut egui::Ui, text: &str, ink: egui::Color32| {
                    let shown = widgets::fit_text(ui, &text.to_uppercase(), &egui::FontId::proportional(10.5), block);
                    let cut = shown.ends_with('…');
                    let r = ui.label(widgets::overline(&shown, &ws).color(ink));
                    if cut { r.on_hover_text(text) } else { r }
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(18.0, 6.0);
                    if let Some(dev) = &device {
                        ui.vertical(|ui| {
                            ui.set_width(block);
                            caption(ui, &format!("{}: {}", lang.tr("Matrix"), dev.get("name")), ws.muted);
                            if let Some(f) = widgets::small_track(ui, ("ws_gm_mcm", id), matrix::condition_monitor(dev), matrix::filled(dev), 12, 14.0, ws.accent, &lang.tr("Matrix Condition Monitor")) {
                                todo.push(CardDo::Matrix(dev.get("guid"), f));
                            }
                        });
                    }
                    for v in &vehicles {
                        widgets::wrap_for(ui, block);
                        ui.vertical(|ui| {
                            ui.set_width(block);
                            // Its name, how it is controlled, and the
                            // rigger's dice for it on hover.
                            use chummer_core::play::rigging;
                            let mode = rigging::mode_of(v);
                            let vname = { let n = v.get("vehiclename"); if n.is_empty() { v.get("name") } else { n } };
                            let pools: Vec<String> = sheet.drones.iter().filter(|p| p.vehicle == v.get("guid") && p.test != rigging::Test::Initiative).map(|p| match p.limit { Some(l) => format!("{} {} [{l}]", lang.tr(p.test.label()), p.dice), None => format!("{} {}", lang.tr(p.test.label()), p.dice) }).collect();
                            let color = if mode.jumped_in() { ws.accent } else { ws.muted };
                            caption(ui, &format!("{vname} ({})", lang.tr(mode.label())), color).on_hover_text(pools.join("\n"));
                            let boxes = vehicle::condition_monitor(v, &sheet.vehicle_rules);
                            if let Some(f) = widgets::small_track(ui, ("ws_gm_vcm", v.get("guid")), boxes, vehicle::filled(v), 12, 14.0, ws.physical, &lang.tr("Damage")) {
                                todo.push(CardDo::Vehicle(v.get("guid"), f));
                            }
                        });
                    }
                });
            }
        });
        ui.add_space(12.0);
        // The member's last roll.
        if let Some(r) = self.last_roll(id) {
            ui.add_space(6.0);
            super::rolls::roll_card(ui, lang, r, true, None, super::rolls::SoakDo::Shown, None);
        }
        // Weapons, with how they roll (Edge, shown to players).
        let (edge_left, _) = self.edge_left(id, env.views);
        let pushing = self.push == Some(id);
        let open = self.open_state();
        if !weapons.is_empty() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(widgets::title(&lang.tr("Weapons"), &ws));
                if sheet.wound_modifier != 0 {
                    ui.label(RichText::new(format!("{} {}", lang.tr("CM Penalty:"), sheet.wound_modifier)).size(11.5).color(ws.muted));
                }
                crate::view::play::sustain_tag(ui, &sheet, lang);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut on = pushing;
                    let tip = lang.tr_fmt("The next roll adds Edge ({0}) with the Rule of Six, and spends 1 Edge", &[&edge_total]);
                    let r = ui.add_enabled_ui(edge_left > 0 || on, |ui| widgets::check(ui, &mut on, &format!("{} {}", icons::LIGHTNING, lang.tr("Push the Limit")))).inner;
                    let r = r.on_hover_text(tip).on_disabled_hover_text(lang.tr("No Edge left"));
                    if r.changed() {
                        todo.push(CardDo::Push(on));
                    }
                    if let Some(o) = open.and_then(|o| super::rolls::open_check(ui, lang, o)) {
                        todo.push(CardDo::RollOpenly(o));
                    }
                });
            });
            ui.add_space(2.0);
            for (k, (name, st, guid, has_choke, set)) in weapons.iter().enumerate() {
                let note = set.map(|c| crate::play_ui::choke_note(lang, c, None));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::hover());
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0_f32, ws.divider));
                let mut row = ui.new_child(egui::UiBuilder::new().id_salt(("ws_gm_weapon", k)).max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
                row.spacing_mut().item_spacing.x = 8.0;
                let marked = if st.spec.is_some() { format!("{}*", st.dice_pool) } else { st.dice_pool.to_string() };
                let r = widgets::button(&mut row, Some(icons::DICE_FIVE), &format!("{} {marked}", lang.tr("Roll")), Look::Secondary, 22.0);
                let r = match &st.spec {
                    Some(s) => r.on_hover_text(crate::campaign_ui::spec_tip(lang, s)),
                    None => r,
                };
                if r.clicked() {
                    // The specialization and the choke's note go with the roll.
                    let base = crate::campaign_ui::weapon_roll_label(name, st.spec.as_deref());
                    let label = note.as_ref().map_or_else(|| base.clone(), |n| format!("{base} ({n})"));
                    todo.push(CardDo::Attack(label, st.dice_pool));
                }
                if *has_choke {
                    let ranges = crate::play_ui::choke_ranges(st);
                    let tips: Vec<String> = chummer_core::play::choke::Choke::ALL.iter().map(|c| crate::play_ui::choke_tip(lang, *c, Some(&ranges))).collect();
                    let items: Vec<(&str, &str)> = chummer_core::play::choke::Choke::ALL.iter().zip(&tips).map(|(c, t)| (crate::play_ui::choke_code(*c), t.as_str())).collect();
                    let at = set.map_or(usize::MAX, |c| c as usize);
                    if let Some(i) = widgets::segmented(&mut row, &items, at, 22.0) {
                        todo.push(CardDo::Choke(guid.clone(), crate::play_ui::choke_click(*set, i)));
                    }
                }
                let ap = if st.ap.is_empty() { "-".to_owned() } else { st.ap.clone() };
                row.label(RichText::new(format!("{} ({} {ap})", st.damage, lang.tr("AP"))).size(11.5).color(ws.muted));
                row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(name).size(12.5).color(ws.text)).truncate());
                });
                if let Some(n) = &note {
                    ui.label(RichText::new(n).size(11.0).color(ws.muted));
                }
            }
        }
        if more_weapons > 0 {
            ui.add_space(4.0);
            ui.label(RichText::new(lang.tr_fmt("+{0} more", &[&more_weapons])).size(11.5).color(ws.muted));
        }
        // Skills, gear and qualities.
        ui.add_space(12.0);
        // (Equally wide and, by the longest list, equally high.)
        let gap = 10.0;
        let lists = [(lang.tr("Skills"), &skills), (lang.tr("Gear"), &gear), (lang.tr("Qualities"), &qualities)];
        let lines = lists.iter().map(|(_, (v, rest))| v.len() + usize::from(rest.is_some())).max().unwrap_or(0).max(1);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for ((title, (rows, rest)), w) in lists.into_iter().zip(widgets::even_widths(ui.available_width(), 3, gap)) {
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    widgets::card_frame(&ws).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width((w - 22.0).max(0.0));
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(widgets::overline(&title, &ws));
                        ui.add_space(4.0);
                        for (n, v) in rows {
                            fact_row(ui, n, v, ws.text);
                        }
                        let mut free = lines - rows.len();
                        if let Some(t) = rest.as_deref().or(rows.is_empty().then_some("—")) {
                            fact_row(ui, t, "", ws.muted);
                            free -= 1;
                        }
                        ui.add_space(free as f32 * FACT_H);
                    });
                });
            }
        });
        if !m.notes.trim().is_empty() {
            ui.add_space(12.0);
            ui.label(widgets::title(&lang.tr("Notes"), &ws));
            ui.label(RichText::new(&m.notes).size(12.0).color(ws.muted));
        }
        // The member's campaign entry (type, player, group, copies, …).
        ui.add_space(12.0);
        let mut action = None;
        if widgets::fold_line(ui, egui::Id::new("ws_gm_member_fields"), &lang.tr("Campaign")) {
            ui.add_space(6.0);
            self.member_fields(ui, env.engine, lang, env.views, env.status, &mut action);
        }
        // Do what was asked.
        for d in todo {
            match d {
                CardDo::Damage(a) => self.damage_member(id, a, env.views, env.status),
                CardDo::Attack(label, pool) => {
                    self.roll_for(Some(id), &m.name, &label, pool, env.views);
                    // An NPC attacking: offer to ask the players for Defense.
                    let npc = self.campaign.member(id).is_some_and(|x| !x.is_player());
                    if let (true, Some(r)) = (npc, self.last_roll(id)) {
                        self.counter = Some((m.name.clone(), label, r.roll.hits as i32));
                        self.chat_focus = true;
                    }
                }
                CardDo::Open => action = Some(Action::Open(id)),
                CardDo::Push(on) => self.push = on.then_some(id),
                CardDo::RollOpenly(on) => self.set_next_open(on),
                CardDo::Rename => self.start_rename(RenameAt::Card(id)),
                CardDo::Renamed(commit) => {
                    self.keep_rename(RenameAt::Card(id), rename.take());
                    self.finish_rename(commit, env.views, env.status);
                }
                CardDo::Improve => self.add_improvement(id, env.engine, env.views, lang),
                CardDo::Physical(n) => self.run_for(id, Command::SetPhysicalDamage { filled: n }, env),
                CardDo::Stun(n) => self.run_for(id, Command::SetStunDamage { filled: n }, env),
                CardDo::EdgeUsed(n) => self.run_for(id, Command::SetEdgeUsed { used: n }, env),
                CardDo::Matrix(g, f) => self.run_for(id, Command::SetMatrixDamage { device: g, filled: f }, env),
                CardDo::Vehicle(g, f) => self.run_for(id, Command::SetVehicleDamage { vehicle: g, filled: f }, env),
                CardDo::Choke(g, c) => self.run_for(id, Command::SetChoke { weapon: g, choke: c }, env),
            }
        }
        self.keep_rename(RenameAt::Card(id), rename);
        action
    }

    /// Keep the text typed in an in-place name editor drawn from a copy.
    fn keep_rename(&mut self, at: RenameAt, text: Option<String>) {
        if let (Some(t), Some(cur)) = (text, self.renaming_at(at)) {
            *cur = t;
        }
    }

    /// After a card title: start, keep or finish renaming at `at`.
    fn title_done(&mut self, at: RenameAt, t: TitleOut, text: Option<String>, env: &mut Env) {
        self.keep_rename(at, text);
        if t.start {
            self.start_rename(at);
        }
        if let Some(commit) = t.renamed {
            self.finish_rename(commit, env.views, env.status);
        }
    }

    /// Run a command on member `id`'s character.
    fn run_for(&mut self, id: MemberId, cmd: Command, env: &mut Env) {
        if let Some(doc) = doc_mut(&mut self.live, env.views, id) {
            doc.run(cmd, env.status);
        }
    }

    // ----- inspector -----

    // ----- drawer -----

    /// The Put online dialog: which server the campaign goes on.
    fn put_dialog(&mut self, ctx: &egui::Context, env: &mut Env) {
        let Some(mut pick) = self.put_form.clone() else { return };
        let lang = env.lang;
        let busy = crate::bg::busy(&super::online::put_online_job(&self.campaign.id));
        // Open (over everything) until the move is done: nothing changes
        // here meanwhile.
        if self.putting && !busy {
            self.putting = false;
            self.put_form = None;
            return;
        }
        let mut close = false;
        let mut go = None;
        let mut open_settings = false;
        crate::workspace::dialog::modal(ctx, "gm_put_online", 500.0, |ui| {
            let ws = theme::ws(ui);
            ui.label(RichText::new(lang.tr("Put the campaign online")).font(widgets::bold(16.0)).color(ws.text));
            ui.label(RichText::new(lang.tr("The campaign is made on an authority server and every character is uploaded. From then on each change is saved there at once (with its full history), and players join with the links you make.")).size(12.0).color(ws.muted));
            ui.add_space(6.0);
            for s in &env.net.settings.servers {
                if ui.radio(pick.as_ref() == Some(&s.url), format!("{}  ({})", s.title(), s.url)).clicked() {
                    pick = Some(s.url.clone());
                }
            }
            if env.net.settings.servers.is_empty() {
                ui.label(RichText::new(lang.tr("No server yet. Set one up (a container on your server, see the guide), then add it in Online Settings with its address and setup key.")).size(11.5).color(ws.muted));
                if widgets::button(ui, Some(icons::CLOUD_CHECK), &lang.tr("Online settings…"), Look::Ghost, 24.0).clicked() {
                    open_settings = true;
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = pick.is_some() && !busy;
                if ui.add_enabled_ui(ready, |ui| widgets::button(ui, Some(icons::CLOUD_ARROW_UP), &lang.tr("Put online"), Look::Primary, 28.0)).inner.clicked() {
                    go = pick.clone();
                }
                if ui.add_enabled_ui(!busy, |ui| widgets::button(ui, None, &lang.tr("Cancel"), Look::Secondary, 28.0)).inner.clicked() {
                    close = true;
                }
                if busy {
                    ui.spinner();
                    ui.label(RichText::new(lang.tr("Moving the campaign there…")).size(11.5).color(ws.muted));
                }
            });
        });
        if let Some(t) = go {
            match self.put_online(env.net, env.engine, env.views, t) {
                Ok(()) => self.putting = true,
                Err(e) => {
                    *env.status = Some((e, true));
                    close = true;
                }
            }
        }
        if open_settings {
            env.net.show_settings = true;
            close = true;
        }
        self.put_form = if close { None } else { Some(pick) };
    }

    /// The AI access dialog: the campaign's AI keys (label, made, last
    /// used, Revoke) and New key; a new key shown once, with the
    /// `claude mcp add` command.
    fn ai_dialog(&mut self, ctx: &egui::Context, env: &mut Env) {
        let Some(mut st) = self.ai_access.clone() else { return };
        let lang = env.lang;
        let (keys, server) = self.ai_keys();
        let connected = self.online_view(env.net).connected;
        let mut close = false;
        let mut ask: Option<chummer_sync::msg::AdminRequest> = None;
        let when = |s: u64| crate::history_ui::short_time(s as i64 * 1000);
        crate::workspace::dialog::modal(ctx, "gm_ai_access", 560.0, |ui| {
            let ws = theme::ws(ui);
            let small = |t: String, c| RichText::new(t).size(11.5).color(c);
            ui.label(RichText::new(lang.tr("AI access")).font(widgets::bold(16.0)).color(ws.text));
            ui.label(RichText::new(lang.tr("An AI assistant (Claude, for one) works on the campaign's notes with a key: it reads every page, your secret blocks too, and writes your pages, never the players'. Each change it makes can be undone on the Notes page.")).size(12.0).color(ws.muted));
            ui.add_space(6.0);
            ui.label(widgets::overline(&lang.tr("Keys"), &ws));
            if keys.is_empty() {
                ui.label(small(lang.tr("No keys yet."), ws.muted));
            }
            for k in &keys {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(icons::icon(icons::KEY, 14.0, ws.muted));
                    ui.add(egui::Label::new(RichText::new(&k.label).font(widgets::bold(12.5)).color(ws.text)).truncate());
                    let used = match k.last_used {
                        Some(t) => lang.tr_fmt("used {0}", &[&when(t)]),
                        None => lang.tr("never used"),
                    };
                    ui.label(small(format!("{} ({used})", lang.tr_fmt("made {0}", &[&when(k.created)])), ws.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if st.revoke.as_deref() == Some(k.id.as_str()) {
                            if widgets::button(ui, None, &lang.tr("Keep"), Look::Secondary, 22.0).clicked() {
                                st.revoke = None;
                            }
                            if widgets::button(ui, None, &lang.tr("Revoke now"), Look::Danger, 22.0).on_hover_text(lang.tr("The assistant loses access at once")).clicked() {
                                ask = Some(chummer_sync::msg::AdminRequest::RevokeAiKey(k.id.clone()));
                                st.revoke = None;
                            }
                        } else if ui.add_enabled_ui(connected, |ui| widgets::button(ui, None, &lang.tr("Revoke"), Look::Ghost, 22.0)).inner.clicked() {
                            st.revoke = Some(k.id.clone());
                        }
                    });
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                widgets::text_field(ui, &mut st.label, &lang.tr("Name the assistant (Claude)"), 240.0);
                let r = ui.add_enabled_ui(connected && st.asked.is_none(), |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("New key"), Look::Secondary, 24.0)).inner;
                let r = if connected { r } else { r.on_disabled_hover_text(lang.tr("Not connected to the campaign's server")) };
                if r.clicked() {
                    let label = if st.label.trim().is_empty() { "Claude".to_owned() } else { st.label.trim().to_owned() };
                    ask = Some(chummer_sync::msg::AdminRequest::CreateAiKey { label });
                    st.label.clear();
                }
                if st.asked.is_some() {
                    ui.spinner();
                }
            });
            if let (Some((label, key)), Some(server)) = (&st.made, &server) {
                ui.add_space(6.0);
                crate::workspace::dialog::list_frame(ui).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(RichText::new(lang.tr_fmt("The key for {0}. Copy it now: it is shown only once.", &[label])).size(12.0).color(ws.accent));
                    let copy_row = |ui: &mut egui::Ui, text: &str, what: &str, status: &mut crate::pdf_ui::Status| {
                        ui.horizontal(|ui| {
                            let mut t = text.to_owned();
                            ui.add(egui::TextEdit::singleline(&mut t).desired_width((ui.available_width() - 80.0).max(60.0)).font(egui::TextStyle::Monospace));
                            if widgets::button(ui, Some(icons::COPY), &lang.tr("Copy"), Look::Secondary, 24.0).clicked() {
                                ui.ctx().copy_text(text.to_owned());
                                *status = Some((what.to_owned(), false));
                            }
                        });
                    };
                    copy_row(ui, key, &lang.tr("AI key copied."), env.status);
                    ui.label(small(lang.tr("For Claude Code, run this in a terminal:"), ws.muted));
                    copy_row(ui, &super::online::mcp_command(server, key), &lang.tr("Command copied."), env.status);
                    ui.label(small(lang.tr_fmt("Other assistants: the server is {0} (MCP over HTTP), with the key as a Bearer token.", &[&format!("{}/mcp", server.as_str().trim_end_matches('/'))]), ws.muted));
                });
            }
            crate::workspace::dialog::buttons(ui, |ui| {
                if crate::workspace::dialog::button(ui, &lang.tr("Done"), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
        });
        // (The answer fills `made` in the online tick.)
        self.ai_access = if close { None } else { Some(st) };
        if let Some(r) = ask {
            self.ai_request(r);
        }
    }

    fn ws_players(&mut self, ui: &mut egui::Ui, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let v = self.online_view(env.net);
        ui.spacing_mut().item_spacing.y = 6.0;
        let small = |t: String, c| RichText::new(t).size(11.5).color(c);
        if let Some(e) = &self.online_error {
            ui.label(small(e.clone(), ws.error));
        }
        if !v.online {
            ui.label(small(lang.tr("This campaign is on this computer only. Put it online to invite players: their characters then live on the campaign's server, save themselves there, and every change shows here."), ws.muted));
            let busy = crate::bg::busy(&super::online::put_online_job(&self.campaign.id));
            if ui.add_enabled_ui(!busy, |ui| widgets::button(ui, Some(icons::CLOUD_ARROW_UP), &lang.tr("Put online…"), Look::Primary, 26.0)).inner.clicked() {
                self.put_form = Some(env.net.settings.servers.first().map(|s| s.url.clone()));
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(small(lang.tr("Putting the campaign online…"), ws.muted));
                });
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            widgets::dot(ui, if v.connected { ws.primary } else { ws.warning }, 7.0);
            let t = if v.connected { lang.tr("Connected to the campaign's server") } else { lang.tr("Not connected: changes wait here") };
            ui.label(small(t, if v.connected { ws.accent } else { ws.warning }));
        });
        if let Some(s) = &v.server {
            ui.label(small(lang.tr_fmt("Server: {0}", &[s]), ws.muted));
        }
        if let Some(e) = &v.error {
            ui.label(small(e.clone(), ws.error));
        }
        if !v.connected {
            if let Some(o) = &self.online {
                if widgets::button(ui, Some(icons::ARROWS_CLOCKWISE), &lang.tr("Try again"), Look::Secondary, 24.0).clicked() {
                    o.session.sync_soon();
                }
            }
        }
        ui.add_space(4.0);
        ui.separator();
        self.invites_ui(ui, env.net, lang, env.status);
        ui.add_space(6.0);
        self.learning_ui(ui, lang);
        ui.add_space(6.0);
        ui.separator();
        ui.label(widgets::overline(&lang.tr("Who sees rolls"), &ws));
        self.roll_settings_ui(ui, lang);
    }

    /// The notes vault, on the campaign's server. The old one-box notes
    /// become its first page, "Campaign notes".
    fn ws_notes(&mut self, ui: &mut egui::Ui, env: &mut Env) {
        let session = self.online.as_ref().map(|o| o.session.clone());
        if let Some(s) = &session {
            let ready = s.try_replica().is_some_and(|r| r.membership().is_some());
            if ready && !self.campaign.gm_notes.trim().is_empty() {
                let mut p = chummer_core::campaign::notes::NotePage::new(env.lang.tr("Campaign notes"), None);
                p.body = std::mem::take(&mut self.campaign.gm_notes);
                s.edit_notes(|n| n.put(p));
                self.changed = true;
            }
        }
        if let Some(a) = self.notes.ui(ui, session.as_ref(), env.lang) {
            self.notes_action(ui.ctx(), a, env);
        }
    }

    /// An embed clicked in a page: the member's card, the knowledge
    /// entry, the board.
    fn notes_action(&mut self, ctx: &egui::Context, a: crate::notes_ui::NotesAction, env: &mut Env) {
        use chummer_core::campaign::notes::EmbedKind;
        let crate::notes_ui::NotesAction::Embed(kind, name) = a;
        let same = |a: &str| a.trim().eq_ignore_ascii_case(name.trim());
        let found = match kind {
            EmbedKind::Member => match self.campaign.members.iter().find(|m| same(&m.name)) {
                Some(m) => {
                    self.selected = Some(m.id);
                    self.combatant = None;
                    self.page = super::drawer::GmPage::Table;
                    true
                }
                None => false,
            },
            EmbedKind::Item | EmbedKind::Rule => crate::knowledge_ui::show_named(ctx, &name, kind == EmbedKind::Rule),
            EmbedKind::Board => match self.campaign.scenes.iter().find(|s| same(&s.name)) {
                Some(s) => {
                    self.page = super::drawer::GmPage::Scene(s.kind, s.id);
                    true
                }
                None => false,
            },
        };
        if !found {
            *env.status = Some((env.lang.tr_fmt("Nothing called \"{0}\" in the campaign", &[&name]), true));
        }
    }

    fn ws_award(&mut self, ui: &mut egui::Ui, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let target = match self.card() {
            Card::Member(m) => doc_ref(&self.live, env.views, m).map(|d| (m, d.created, d.display_name())),
            _ => None,
        };
        let career = target.as_ref().is_some_and(|t| t.1);
        let mut give = None;
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_enabled_ui(career, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let karma = lang.tr("Karma");
                let nuyen = lang.tr("Nuyen");
                if let Some(i) = widgets::segmented(ui, &[(karma.as_str(), karma.as_str()), (nuyen.as_str(), nuyen.as_str())], usize::from(!self.award.karma), widgets::CONTROL_H) {
                    self.award.karma = i == 0;
                }
                let (step, max) = if self.award.karma { (1.0, 1000.0) } else { (100.0, 10_000_000.0) };
                widgets::qty_stepper(ui, "gm_award_amount", &mut self.award.amount, 0.0, max, step, 0, &lang.tr("Less"), &lang.tr("More"));
            });
            widgets::text_field(ui, &mut self.award.note, &lang.tr("Reason"), ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let ok = self.award.amount > 0.0;
                let name = target.as_ref().map(|t| t.2.clone()).unwrap_or_default();
                if ui.add_enabled_ui(ok, |ui| widgets::button(ui, Some(icons::GIFT), &lang.tr_fmt("Give to {0}", &[&name]), Look::Primary, widgets::CONTROL_H)).inner.clicked() {
                    give = Some(true);
                }
                if ui.add_enabled_ui(ok, |ui| widgets::button(ui, None, &lang.tr("Take"), Look::Secondary, widgets::CONTROL_H)).inner.clicked() {
                    give = Some(false);
                }
            });
        });
        let note = if target.is_none() {
            lang.tr("Select a character to give it karma or nuyen.")
        } else if !career {
            lang.tr("Awards are for characters in Career Mode.")
        } else {
            lang.tr("Shown in the character's Karma & Nuyen log.")
        };
        ui.label(RichText::new(note).size(11.0).color(ws.muted));
        if let (Some(gain), Some((m, _, _))) = (give, target) {
            self.award_member(m, gain, env.views, env.status);
        }
    }

    /// The activity feed: the GM's rolls, every change with its author,
    /// by day; Revert where the campaign is online.
    fn ws_activity(&mut self, ui: &mut egui::Ui, env: &mut Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let id = egui::Id::new("gm_activity_filter");
        let (mut kind, mut find) = ui.data(|d| d.get_temp::<(usize, String)>(id)).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let names = lang.tr_all(["All", "Changes", "Rolls"]);
            let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
            if let Some(i) = widgets::segmented(ui, &items, kind, widgets::CONTROL_H) {
                kind = i;
            }
            let w = ui.available_width().min(260.0);
            crate::workspace::dialog::search(ui, &mut find, &lang.tr("Search"), w);
        });
        ui.add_space(8.0);
        // (Whether it is a roll, and the line.)
        let mut rows: Vec<(bool, super::FeedRow)> = Vec::new();
        if kind != 2 {
            rows.extend(self.feed_rows().into_iter().map(|r| (false, r)));
        }
        if kind != 1 {
            rows.extend(self.rolls.iter().map(|r| (true, super::FeedRow { at: r.at(), who: lang.tr("Dice"), text: r.line(lang), refused: false, note: true, revert: None })));
        }
        let any = !rows.is_empty();
        let want = find.trim().to_lowercase();
        if !want.is_empty() {
            rows.retain(|(_, r)| r.who.to_lowercase().contains(&want) || r.text.to_lowercase().contains(&want));
        }
        ui.data_mut(|d| d.insert_temp(id, (kind, find)));
        rows.sort_by_key(|(_, r)| std::cmp::Reverse(r.at));
        rows.truncate(200);
        if rows.is_empty() {
            let (title, hint) = if any { (lang.tr("Nothing found"), String::new()) } else { (lang.tr("Nothing yet"), lang.tr("Changes to the campaign's characters and the rolls show here.")) };
            widgets::empty_state(ui, icons::CLOCK_COUNTER_CLOCKWISE, &title, &hint);
            return;
        }
        let mut revert = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut rest = rows.as_slice();
        while let Some((_, first)) = rest.first() {
            let (day, _) = day_and_time(first.at);
            let n = rest.iter().position(|(_, r)| day_and_time(r.at).0 != day).unwrap_or(rest.len());
            let (today, later) = rest.split_at(n);
            rest = later;
            widgets::heading(ui, &if day.is_empty() { lang.tr("Today") } else { day }, "", 13.0, |_| {});
            ui.add_space(4.0);
            widgets::table_frame(&ws).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (k, (roll, r)) in today.iter().enumerate() {
                    if k > 0 {
                        widgets::hline(ui, ws.divider);
                    }
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let line = |ui: &mut egui::Ui, w: f32, text: egui::RichText, wrap: bool| {
                                ui.allocate_ui_with_layout(egui::vec2(w, 18.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                    ui.set_width(w);
                                    ui.add_space(1.0);
                                    let l = egui::Label::new(text);
                                    ui.add(if wrap { l.wrap() } else { l.truncate() });
                                });
                            };
                            line(ui, 38.0, widgets::mono(day_and_time(r.at).1, 11.5, ws.muted), false);
                            let (who, ink) = if *roll { (r.who.as_str(), ws.muted) } else if r.who.is_empty() { (if r.note { "GM" } else { "" }, ws.accent) } else { (r.who.as_str(), ws.text) };
                            line(ui, 130.0, RichText::new(who).font(widgets::bold(12.5)).color(ink), false);
                            let revert_w = if r.revert.is_some() { 70.0 } else { 0.0 };
                            let w = (ui.available_width() - revert_w).max(60.0);
                            line(ui, w, RichText::new(&r.text).size(12.5).color(if r.refused { ws.error } else { ws.text }), true);
                            if let Some(v) = &r.revert {
                                if widgets::button(ui, None, &lang.tr("Revert"), Look::Ghost, 20.0).on_hover_text(lang.tr("Take this change back; later changes are re-applied on top")).clicked() {
                                    revert = Some(v.clone());
                                }
                            }
                        });
                    });
                }
            });
            ui.add_space(12.0);
        }
        if let Some((c, v)) = revert {
            self.revert(&c, v, env.views, env.status);
        }
    }
}

/// A time's day (empty: today) and its clock time.
fn day_and_time(at: i64) -> (String, String) {
    let t = crate::history_ui::short_time(at);
    let now = crate::history_ui::short_time(chummer_core::campaign::now_ms());
    let (day, clock) = t.split_once(' ').unwrap_or(("", &t));
    (if now.starts_with(day) { String::new() } else { day.to_owned() }, clock.to_owned())
}

// ----- drawing helpers -----

/// A roster heading's text.
pub(crate) fn group_title(g: &RosterGroup, lang: &Language) -> String {
    match g {
        RosterGroup::Players => lang.tr("Players"),
        RosterGroup::Named(n) => n.clone(),
        RosterGroup::Others => lang.tr("Other characters"),
    }
}

/// The type's icon.
pub(crate) fn kind_icon(kind: &MemberKind) -> &'static str {
    match kind {
        MemberKind::Character => icons::USER,
        MemberKind::Npc => icons::USER_CIRCLE,
        MemberKind::Critter => icons::PAW_PRINT,
        MemberKind::Enemy => icons::SKULL,
        MemberKind::Spirit => icons::FLAME,
        MemberKind::Drone => icons::ROBOT,
        MemberKind::Other(_) => icons::USER,
    }
}

/// Fraction of a track filled.
fn fraction(t: Option<(i32, i32)>) -> f32 {
    match t {
        Some((f, b)) if b > 0 => f as f32 / b as f32,
        _ => 0.0,
    }
}

/// How a roster row looks.
#[derive(Debug, Clone, Copy)]
struct RosterLook {
    selected: bool,
    /// It can join the encounter (loaded, not in it).
    joinable: bool,
    /// It is in the encounter.
    fighting: bool,
    /// A player's character on the campaign's server: a cloud in the
    /// first slot (the buttons sit left of it).
    remote: bool,
}

/// What a roster row did.
struct RosterOut {
    resp: egui::Response,
    /// Its Add to encounter button was clicked.
    join: bool,
    /// Its Rename button was clicked.
    rename: bool,
    /// Its name editor finished: commit (Enter, clicking away) or not
    /// (Esc).
    renamed: Option<bool>,
}

/// A small icon button painted at `rect` (on a painted row).
fn row_icon(ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, glyph: &str, color: egui::Color32, tip: &str) -> bool {
    let ws = theme::ws(ui);
    let resp = ui.interact(rect, id, egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(4), ws.hover);
    }
    icons::paint(ui.painter(), rect, glyph, 13.0, if resp.hovered() { ws.text } else { color });
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The in-place name editor in `rect`: `Some(true)` on Enter or clicking
/// away, `Some(false)` on Esc.
/// A name edited in place: it takes the focus once; Enter or a click (or
/// anything else) elsewhere keeps the name, Escape drops it.
fn rename_field(ui: &mut egui::Ui, rect: egui::Rect, text: &mut String, size: f32) -> Option<bool> {
    let te = ui.put(rect, egui::TextEdit::singleline(text).font(egui::FontId::proportional(size)).margin(egui::vec2(4.0, 1.0)));
    let started = te.id.with("rename-started");
    if !ui.data(|d| d.get_temp::<bool>(started).unwrap_or(false)) {
        te.request_focus();
        ui.data_mut(|d| d.insert_temp(started, true));
        return None;
    }
    let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    let done = if esc {
        Some(false)
    } else if enter || te.lost_focus() || !te.has_focus() {
        Some(true)
    } else {
        None
    };
    if done.is_some() {
        ui.data_mut(|d| d.remove::<bool>(started));
    }
    done
}

/// One member of the roster: name, player in small text, damage bars;
/// struck through when the Physical track is full. On hover (and when
/// selected): Add to encounter (+) and Rename buttons; a sword marks members
/// in the encounter. Drag it onto the encounter to add it there.
/// `rename`: the name being edited in place.
fn roster_row(ui: &mut egui::Ui, r: &super::RosterRow, look: RosterLook, rename: Option<&mut String>, lang: &Language) -> RosterOut {
    let ws = theme::ws(ui);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
    let id = ui.id().with(("ws_gm_roster_row", r.id));
    let resp = ui.interact(rect, id, egui::Sense::click_and_drag());
    let hot = look.selected || ui.rect_contains_pointer(rect);
    let mut out = RosterOut { resp: resp.clone(), join: false, rename: false, renamed: None };
    let x = rect.left() + 26.0;
    let bars_x = rect.right() - 8.0 - 40.0;
    // What it is, or that it couldn't be read, in the first slot.
    let kind_at = egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), egui::vec2(16.0, 16.0));
    ui.interact(kind_at, id.with("kind"), egui::Sense::hover()).on_hover_text(match &r.error {
        Some(e) => e.clone(),
        None => lang.tr(r.kind.as_str()),
    });
    // Buttons right to left from the bars: Add to encounter, Rename.
    let icon = |k: f32| egui::Rect::from_center_size(egui::pos2(bars_x - 14.0 - k * 24.0, rect.center().y), egui::vec2(22.0, 22.0));
    let mut name_end = bars_x - 6.0;
    // Slots right to left; a player's character keeps its cloud in the
    // first, so the buttons never sit on it.
    let first = if look.remote { 1.0 } else { 0.0 };
    if look.remote {
        let at = icon(0.0);
        ui.interact(at, id.with("remote"), egui::Sense::hover()).on_hover_text(lang.tr("A player's character on the campaign's server"));
        name_end = at.left() - 4.0;
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if look.selected {
            painter.rect_filled(rect, egui::CornerRadius::same(5), ws.selection);
            let bar = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 4.0), egui::pos2(rect.left() + 2.0, rect.bottom() - 4.0));
            painter.rect_filled(bar, egui::CornerRadius::ZERO, ws.primary);
        } else if resp.hovered() {
            painter.rect_filled(rect, egui::CornerRadius::same(5), ws.hover);
        }
        let (glyph, ink) = if r.error.is_some() { (icons::WARNING, ws.warning) } else { (kind_icon(&r.kind), ws.muted) };
        icons::paint(painter, kind_at, glyph, 13.0, ink);
        if look.remote {
            icons::paint(painter, icon(0.0), icons::CLOUD, 12.0, ws.accent);
        }
        if r.physical.is_some() {
            for (k, (f, c)) in [(fraction(r.physical), ws.physical), (fraction(r.stun), ws.stun)].into_iter().enumerate() {
                let bar = egui::Rect::from_min_size(egui::pos2(bars_x, rect.center().y - 4.0 + k as f32 * 5.0), egui::vec2(40.0, 3.0));
                painter.rect_filled(bar, egui::CornerRadius::same(2), ws.control);
                if f > 0.0 {
                    let mut fill = bar;
                    fill.set_width(40.0 * f.clamp(0.0, 1.0));
                    painter.rect_filled(fill, egui::CornerRadius::same(2), c);
                }
            }
        }
    }
    if let Some(text) = rename {
        let field = egui::Rect::from_min_max(egui::pos2(x - 4.0, rect.top() + 2.0), egui::pos2(bars_x - 6.0, rect.bottom() - 2.0));
        out.renamed = rename_field(ui, field, text, 12.5);
        return out;
    }
    if hot && r.error.is_none() {
        let mut k = first;
        if look.joinable {
            out.join = row_icon(ui, icon(k), id.with("join"), icons::PLUS_CIRCLE, ws.accent, &lang.tr("Add to the encounter (or drag it there)"));
            k += 1.0;
        }
        out.rename = row_icon(ui, icon(k), id.with("rename"), icons::PENCIL_SIMPLE, ws.muted, &lang.tr("Rename (F2)"));
        name_end = icon(k).left() - 4.0;
    } else if look.fighting {
        let at = icon(first);
        icons::paint(ui.painter(), at, icons::SWORD, 12.0, ws.muted);
        ui.interact(at, id.with("fighting"), egui::Sense::hover()).on_hover_text(lang.tr("In the encounter"));
        name_end = at.left() - 4.0;
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let down = r.physical.is_some_and(|(f, b)| b > 0 && f >= b);
        let name = painter.layout_no_wrap(r.name.clone(), egui::FontId::proportional(12.5), if down { ws.muted } else { ws.text });
        let y = rect.center().y - name.size().y / 2.0;
        let clip = egui::Rect::from_min_max(rect.min, egui::pos2(name_end, rect.bottom()));
        let name_w = name.size().x;
        painter.with_clip_rect(clip).galley(egui::pos2(x, y), name, ws.text);
        if down {
            painter.with_clip_rect(clip).hline(x..=x + name_w, rect.center().y, egui::Stroke::new(1.0_f32, ws.muted));
        }
        if !r.who.is_empty() {
            let who = painter.layout_no_wrap(r.who.clone(), egui::FontId::proportional(11.0), ws.muted);
            painter.with_clip_rect(clip).galley(egui::pos2(x + name_w + 6.0, rect.center().y - who.size().y / 2.0 + 1.0), who, ws.muted);
        }
    }
    let resp = match (&r.error, r.physical) {
        (Some(e), _) => controls::tip(resp, e),
        (None, Some(_)) => controls::tip(resp, r.condition()),
        _ => resp,
    };
    out.resp = resp.on_hover_cursor(if resp_dragging(ui) { egui::CursorIcon::Grabbing } else { egui::CursorIcon::PointingHand });
    out
}

/// Whether a roster member is being dragged.
fn resp_dragging(ui: &egui::Ui) -> bool {
    egui::DragAndDrop::has_payload_of_type::<DragMember>(ui.ctx())
}

/// One combatant of the encounter: a marker on the current one, the
/// score, the name and roll, a tag and a menu (acted, delay, seize,
/// blitz, interrupt, score, remove).
/// How an encounter row looks.
#[derive(Debug, Clone, Copy)]
struct RowLook {
    current: bool,
    selected: bool,
    pass: u32,
}

/// `roll`: the member's last roll, shown as a chip; `rename`: the name
/// being edited in place. Returns what the row asks for and, when its
/// name editor finished, whether to commit.
/// `adjust`: the character's suggested initiative bonuses and the
/// typed-in adjustment, for the row's adjust menu; the adjustments in
/// effect show as chips under the row.
#[allow(clippy::too_many_arguments)]
fn encounter_row(ui: &mut egui::Ui, c: &chummer_core::campaign::Combatant, kind: String, look: RowLook, roll: Option<&GmRoll>, rename: Option<&mut String>, adjust: (&[chummer_core::campaign::boosts::Suggestion], &mut crate::init_adjust::AdjustForm), lang: &Language) -> (Option<RowDo>, Option<bool>) {
    let RowLook { current, selected, pass } = look;
    let ws = theme::ws(ui);
    let mut out = None;
    let mut renamed = None;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
    let resp = ui.interact(rect, ui.id().with(("ws_gm_row", c.id)), egui::Sense::click());
    if resp.clicked() {
        out = Some(RowDo::Select);
    }
    let dim = (pass > 0 && !c.in_pass()) || c.acted;
    // The selected row has the selection colour; whose turn it is, a bar.
    let fill = if selected { ws.selection } else if resp.hovered() { ws.hover } else { ws.raised };
    let edge = if selected { ws.primary } else { ws.divider };
    ui.painter().rect(rect, egui::CornerRadius::same(5), fill, egui::Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
    if current {
        ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, rect.top() + 4.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 4.0)), egui::CornerRadius::same(2), ws.accent);
    }
    if selected {
        // Where the card beside comes from (`ws_ui` draws the link).
        let clip = ui.clip_rect();
        let shown = clip.intersects(rect);
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("ws_gm_selected_row"), shown.then_some(rect)));
    }
    let mut row = ui.new_child(egui::UiBuilder::new().id_salt(("ws_gm_row_ui", c.id)).max_rect(rect.shrink2(egui::vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    // A click anywhere on the row selects it: the labels must not take it.
    row.style_mut().interaction.selectable_labels = false;
    if dim {
        row.set_opacity(0.6);
    }
    row.spacing_mut().item_spacing.x = 8.0;
    // Fixed columns: the scores end on one line, the names start on one.
    let (caret, _) = row.allocate_exact_size(egui::vec2(12.0, 20.0), egui::Sense::hover());
    if current {
        icons::paint(row.painter(), caret, icons::CARET_RIGHT, 11.0, ws.accent);
    }
    let (score_rect, _) = row.allocate_exact_size(egui::vec2(24.0, 20.0), egui::Sense::hover());
    row.painter().text(score_rect.right_center(), egui::Align2::RIGHT_CENTER, c.score.to_string(), egui::FontId::monospace(15.0), if current { ws.accent } else { ws.text });
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let menu = widgets::icon_button(ui, icons::DOTS_THREE_VERTICAL, 22.0).on_hover_text(lang.tr("Delay, seize or remove"));
        egui::Popup::menu(&menu).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            let mut acted = c.acted;
            if widgets::check(ui, &mut acted, &lang.tr("Acted")).changed() {
                out = Some(RowDo::Acted(acted));
            }
            let mut delayed = c.delayed;
            if widgets::check(ui, &mut delayed, &lang.tr("Delay")).changed() {
                out = Some(RowDo::Delayed(delayed));
            }
            let mut seized = c.seized;
            if ui.add_enabled_ui(!c.seized, |ui| widgets::check(ui, &mut seized, &lang.tr("Seize"))).inner.on_hover_text(lang.tr("Seize the Initiative (spends 1 Edge)")).changed() && seized {
                out = Some(RowDo::Seize);
            }
            let mut blitzed = c.blitzed;
            if ui.add_enabled_ui(pass > 0 && !c.blitzed, |ui| widgets::check(ui, &mut blitzed, &lang.tr("Blitz"))).inner.on_hover_text(lang.tr("Blitz: roll 5d6 (spends 1 Edge)")).changed() && blitzed {
                out = Some(RowDo::Blitz);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(lang.tr("Score"));
                let mut score = c.score;
                if widgets::num_stepper(ui, "gm_init_score", &mut score, -40, 60, &lang.tr("Lower"), &lang.tr("Raise")).changed() {
                    out = Some(RowDo::Score(score));
                }
                if widgets::button(ui, None, "−5", Look::Ghost, 22.0).on_hover_text(lang.tr("Interrupt action")).clicked() {
                    out = Some(RowDo::Score(c.score - 5));
                }
                if widgets::button(ui, None, "−10", Look::Ghost, 22.0).on_hover_text(lang.tr("Interrupt action (−10)")).clicked() {
                    out = Some(RowDo::Score(c.score - 10));
                }
            });
            ui.separator();
            if ui.button(format!("{}  {}", icons::PENCIL_SIMPLE, lang.tr("Rename"))).clicked() {
                out = Some(RowDo::Rename);
                ui.close();
            }
            if ui.button(lang.tr("Remove")).clicked() {
                out = Some(RowDo::Remove);
                ui.close();
            }
        });
        let (boosts, form) = adjust;
        let bolt = widgets::icon_button(ui, icons::LIGHTNING, 22.0).on_hover_text(lang.tr("Add to the Initiative Score or dice"));
        egui::Popup::menu(&bolt).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            if let Some(a) = crate::init_adjust::menu(ui, lang, form, boosts, &c.adjust) {
                out = Some(RowDo::Adjust(a));
            }
        });
        let tag = if c.acted {
            lang.tr("Acted")
        } else if c.delayed {
            lang.tr("Delay")
        } else {
            kind
        };
        widgets::tag(ui, &tag, ws.muted, ws.divider);
        if let Some(r) = roll {
            super::rolls::roll_chip(ui, lang, r);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(text) = rename {
                let w = ui.available_width().max(60.0);
                let (r, _) = ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::hover());
                renamed = rename_field(ui, r, text, 12.5);
                return;
            }
            let name = ui.add(egui::Label::new(RichText::new(&c.name).size(12.5).color(ws.text)).truncate().sense(egui::Sense::click()));
            if name.double_clicked() {
                out = Some(RowDo::Rename);
            } else if name.clicked() {
                out = Some(RowDo::Select);
            }
            name.on_hover_text(lang.tr("Double-click to rename"));
            let rolled = if c.rolled.is_empty() { format!("{} + {}d6", c.base, c.dice) } else { format!("{} + [{}]", c.base, c.rolled.iter().map(u8::to_string).collect::<Vec<_>>().join(" ")) };
            ui.add(egui::Label::new(widgets::mono(rolled, 10.5, ws.muted)).truncate());
        });
    });
    if !c.adjust.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
            ui.add_space(30.0);
            if let Some(k) = crate::init_adjust::chips(ui, lang, &c.adjust) {
                out = Some(RowDo::Unadjust(k));
            }
        });
    }
    (out, renamed)
}

/// The card's title row: the name, a tag, `extra` buttons and the
/// pop-out button.
/// `rename`: the name being edited in place. Click the name to rename.
fn card_title(ui: &mut egui::Ui, pops: &mut PopOuts, lang: &Language, name: &str, tag: &str, rename: Option<&mut String>, extra: impl FnOnce(&mut egui::Ui)) -> TitleOut {
    let ws = theme::ws(ui);
    let mut toggle = false;
    let mut out = TitleOut::default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        out = name_title(ui, name, 17.0, rename, lang);
        if !tag.is_empty() {
            widgets::tag(ui, tag, ws.muted, ws.divider);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            toggle = widgets::icon_button(ui, icons::ARROW_SQUARE_OUT, 22.0).on_hover_text(lang.tr("Pop out into its own window")).clicked();
            extra(ui);
        });
    });
    ui.add_space(8.0);
    if toggle {
        pops.toggle(key(Panel::Card), ui.ctx());
    }
    out
}

/// What a name title did.
#[derive(Debug, Clone, Copy, Default)]
struct TitleOut {
    /// The name or its pencil was clicked: start renaming.
    start: bool,
    /// The name editor finished: commit or not.
    renamed: Option<bool>,
}

/// A card's name in bold `size`, with a pencil on hover; a click starts
/// renaming it in place (`rename`: the text being edited).
fn name_title(ui: &mut egui::Ui, name: &str, size: f32, rename: Option<&mut String>, lang: &Language) -> TitleOut {
    let ws = theme::ws(ui);
    let mut out = TitleOut::default();
    if let Some(text) = rename {
        let w = (ui.available_width() * 0.6).clamp(120.0, 320.0);
        let (r, _) = ui.allocate_exact_size(egui::vec2(w, size + 10.0), egui::Sense::hover());
        out.renamed = rename_field(ui, r, text, size);
        return out;
    }
    let tip = lang.tr("Click to rename");
    let label = ui.add(egui::Label::new(RichText::new(name).font(widgets::bold(size)).color(ws.text)).sense(egui::Sense::click())).on_hover_text(&tip).on_hover_cursor(egui::CursorIcon::Text);
    let hot = ui.rect_contains_pointer(label.rect.expand2(egui::vec2(30.0, 2.0)));
    let pencil = if hot {
        widgets::icon_button(ui, icons::PENCIL_SIMPLE, 20.0).on_hover_text(&tip).clicked()
    } else {
        ui.add_space(20.0);
        false
    };
    out.start = label.clicked() || pencil;
    out
}

/// The height of a [`fact_row`].
const FACT_H: f32 = 21.0;

/// A line of the card's lists: `text` in `ink` ("…" where it is longer
/// than its room, whole on hover), a muted `value` on the right.
fn fact_row(ui: &mut egui::Ui, text: &str, value: &str, ink: egui::Color32) {
    let ws = theme::ws(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), FACT_H), egui::Sense::hover());
    let (font, mono) = (egui::FontId::proportional(12.0), egui::FontId::monospace(11.5));
    let vw = if value.is_empty() { 0.0 } else { widgets::text_width(ui, value, &mono) + 8.0 };
    let shown = widgets::fit_text(ui, text, &font, rect.width() - vw);
    if shown != text {
        resp.on_hover_text(text);
    }
    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, shown, font, ink);
    ui.painter().text(rect.right_center(), egui::Align2::RIGHT_CENTER, value, mono, ws.muted);
}

/// The damage entry: a code (6P, 8P AP-2, 4S), Soak roll (`soak`) and
/// the Apply button. `Some(attack)` when applied.
fn damage_entry(ui: &mut egui::Ui, form: &mut crate::campaign_ui::DamageForm, lang: &Language, apply: &str, soak: bool) -> Option<Attack> {
    let mut out = None;
    let parsed = Attack::parse(&form.code);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        let r = widgets::text_field(ui, &mut form.code, "6P", 84.0);
        if parsed.is_none() {
            r.on_hover_text(lang.tr("Damage code, e.g. 8P AP-2 or 6S"));
        }
        let look = if soak { Look::Primary } else { Look::Secondary };
        widgets::wrap_for(ui, widgets::button_width(ui, None, apply, widgets::CONTROL_H));
        if ui.add_enabled_ui(parsed.is_some(), |ui| widgets::button(ui, None, apply, look, widgets::CONTROL_H)).inner.clicked() {
            out = parsed;
        }
        if soak {
            widgets::wrap_for(ui, 90.0);
            widgets::check(ui, &mut form.soak_roll, &lang.tr("Soak roll"));
        }
    });
    out
}

/// A panel's button to its own window (and, in it, back).
fn pop_button(ui: &mut egui::Ui, pops: &mut PopOuts, k: PopKey, lang: &Language) {
    let out = pops.is_out(k);
    let tip = lang.tr(if out { "Back into the main window" } else { "Open in its own window" });
    if controls::tool_button(ui, if out { icons::ARROW_SQUARE_IN } else { icons::ARROW_SQUARE_OUT }, &tip).clicked() {
        pops.toggle(k, ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractions() {
        assert_eq!(fraction(Some((3, 10))), 0.3);
        assert_eq!(fraction(Some((0, 0))), 0.0);
        assert_eq!(fraction(None), 0.0);
        assert_eq!(Panel::Award.title(), "GM award");
    }
}

