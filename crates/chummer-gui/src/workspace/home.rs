//! Home in the Workspace layout: what to continue (the recent
//! characters as cards), every character of the roster folders with a
//! filter, the rulesets, the tools, and on the right the online
//! campaigns (sync state, characters, Sync now, Leave), the open
//! campaign, a field for an invite link and the campaigns' recent
//! activity.
//!
//! Everything runs through the app's own actions: `App::open`,
//! `App::open_player`, the wizards, the settings windows and the Join
//! Campaign window (`online::Online::join`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use chummer_core::lang::Language;
use chummer_core::roster::{self, Entry};
use chummer_sync::SyncMode;
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke};

use super::palette::Cmd;
use super::widgets::{self, Look};
use super::icons;
use crate::theme;
use crate::App;

/// Continue cards shown.
const CONTINUE: usize = 4;
/// Feed lines shown under Recent activity.
const ACTIVITY: usize = 8;
const CAMPAIGNS_WIDTH: f32 = 340.0;

/// Home's state between frames.
#[derive(Default)]
pub struct HomeState {
    /// The recent files the summaries are for.
    recent_for: Vec<PathBuf>,
    recent: Vec<Entry>,
    /// Modification times of the recent and roster files.
    modified: HashMap<PathBuf, Option<SystemTime>>,
    /// Roster entries the times were read for.
    roster_for: usize,
    filter: String,
    /// 0 all, 1 creation, 2 career.
    status: usize,
    /// The invite link typed in the Join card.
    link: String,
    /// Leave was clicked once for this campaign key.
    leave: Option<String>,
    /// Remove was clicked once for this character (a joined campaign's).
    remove: Option<chummer_sync::CharacterId>,
}

/// The Save a copy file dialog (`bg`).
const SAVE_COPY_DIALOG: &str = "dialog:save-copy";

/// What the joined campaign's page asked for.
enum JoinedDo {
    Bring,
    /// A new character, made with the campaign's rules, into it.
    New,
    /// Save a copy of this character to a file.
    SaveCopy(chummer_sync::CharacterId, String),
    ConfirmRemove(chummer_sync::CharacterId),
    Remove(chummer_sync::CharacterId),
}

/// The Add a character dialog of joined campaign `campaign`.
pub struct BringForm {
    pub campaign: usize,
    pub search: String,
}

/// A character the dialog offers.
enum Offer {
    /// An open tab.
    View(usize),
    /// A file of the roster or the recent files.
    File(PathBuf),
}

/// "3 min ago", "yesterday", "12 days ago" or the date, for `then`
/// seen at `now`.
fn ago(lang: &Language, then: SystemTime, now: SystemTime) -> String {
    let secs = now.duration_since(then).map(|d| d.as_secs()).unwrap_or(0);
    match secs {
        0..60 => lang.tr("just now"),
        60..3600 => lang.tr_fmt("{0} min ago", &[&(secs / 60)]),
        3600..86_400 => lang.tr_fmt("{0} hours ago", &[&(secs / 3600)]),
        86_400..172_800 => lang.tr("yesterday"),
        172_800..2_592_000 => lang.tr_fmt("{0} days ago", &[&(secs / 86_400)]),
        _ => {
            let unix = then.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
            chummer_core::chargen::iso_from_unix(unix).get(..10).unwrap_or("").to_owned()
        }
    }
}

fn initials(name: &str) -> String {
    let mut out: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
    if out.chars().count() < 2 {
        out = name.chars().filter(|c| c.is_alphanumeric()).take(2).collect();
    }
    out.to_uppercase()
}

/// "Elf, Street samurai".
fn about(e: &Entry) -> String {
    let concept = e.concept.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    [e.metatype.as_str(), concept].into_iter().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(", ")
}

/// "Career · 14 karma" or "Creation · Priority".
fn mode(lang: &Language, e: &Entry) -> String {
    if e.career {
        format!("{} ({})", lang.tr("Career"), lang.tr_fmt("{0} karma", &[&e.karma]))
    } else if e.build_method.is_empty() {
        lang.tr("Creation")
    } else {
        // The build method as the app names it ("Sum-to-Ten", not the
        // file's "SumtoTen").
        format!("{} ({})", lang.tr("Creation"), crate::settings_ui::build_method_label(&e.build_method, lang))
    }
}

/// A section heading on Home: title and a muted note.
fn heading(ui: &mut egui::Ui, title: &str, note: &str) {
    widgets::heading(ui, title, note, 13.0, |_| {});
}

/// A campaign card's frame.
fn card(ws: &theme::WsPalette) -> egui::Frame {
    egui::Frame::new().fill(ws.raised).stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(7)).inner_margin(Margin::same(12))
}

/// A character of yours in a campaign, in a line and four facts.
struct Brief {
    about: String,
    facts: Vec<(&'static str, String, bool)>,
}

impl Brief {
    fn of(lang: &Language, ch: &chummer_core::character::Character) -> Brief {
        use chummer_core::play::ai;
        let metatype = ch.field("metatype");
        let metatype = if metatype.is_empty() { metatype } else { lang.data_name("metatypes.xml", "", &metatype) };
        let concept = ch.field("concept");
        let concept = concept.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned();
        let stage = if ch.created { String::new() } else { lang.tr("in creation") };
        let (p, s) = (ai::physical_filled(ch), ai::stun_filled(ch));
        let mut facts = vec![("Karma", ch.karma.to_string(), false), ("Nuyen", chummer_core::format::nuyen(ch.nuyen), false)];
        // Only what hurts.
        if p > 0 {
            facts.push(("Physical damage", p.to_string(), true));
        }
        if s > 0 {
            facts.push(("Stun damage", s.to_string(), true));
        }
        Brief { about: [metatype, concept, stage].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "), facts }
    }

    fn ui(&self, ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &Language) {
        if !self.about.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.about).size(12.0).color(ws.muted)).truncate());
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(18.0, 4.0);
            for (label, value, hurt) in &self.facts {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(lang.tr(label)).size(12.0).color(ws.muted));
                    ui.label(widgets::mono(value.clone(), 12.5, if *hurt { ws.warning } else { ws.text }));
                });
            }
        });
    }
}

/// What Home asks the app for this frame.
enum Do {
    Open(PathBuf),
    Player(usize, chummer_sync::CharacterId),
    Run(Cmd),
    Campaign,
    AddFolder,
    Refresh,
    RemoveFolder(usize),
    Join(String),
    Leave(usize),
    Initiative,
}

/// The job reading the recent files' summaries (`bg`).
const HOME_RECENT: &str = "home-recent";

impl App {
    /// Refresh the cached file summaries when the lists changed.
    fn ws_home_cache(&mut self) {
        let h = &mut self.ws.home_page;
        // Reading the recent files takes a while (each is parsed): on
        // another thread.
        type Recent = (Vec<Entry>, Vec<(PathBuf, Option<std::time::SystemTime>)>);
        if let Some((recent, modified)) = crate::bg::take::<Recent>(HOME_RECENT) {
            h.recent = recent;
            h.modified.extend(modified);
        }
        if h.recent_for != self.recent && !crate::bg::busy(HOME_RECENT) {
            h.recent_for = self.recent.clone();
            let list = self.recent.clone();
            crate::bg::spawn(&self.ctx, HOME_RECENT, self.lang.tr("Reading recent files…"), move || -> Recent {
                // Campaign files are in the list too; Continue shows characters.
                let campaign = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(chummer_core::campaign::EXTENSION));
                // The same file may be in the list as a relative and an absolute path.
                let mut seen = std::collections::HashSet::new();
                let recent = list.iter().filter(|p| p.exists() && !campaign(p) && seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()))).take(CONTINUE).map(|p| roster::summarize(p)).collect();
                let modified = list.iter().map(|p| (p.clone(), std::fs::metadata(p).and_then(|m| m.modified()).ok())).collect();
                (recent, modified)
            });
        }
        if h.roster_for != self.roster.len() || self.roster.iter().any(|e| !h.modified.contains_key(&e.path)) {
            h.roster_for = self.roster.len();
            for e in &self.roster {
                h.modified.insert(e.path.clone(), std::fs::metadata(&e.path).and_then(|m| m.modified()).ok());
            }
        }
    }

    /// The Home page (Workspace): the library in the middle, the
    /// campaigns on the right.
    pub(super) fn ws_home_page(&mut self, ctx: &egui::Context) {
        self.ws_home_cache();
        let ws = theme::current(ctx).ws;
        let mut todo: Vec<Do> = Vec::new();
        // Narrow (the Book pane open, a small window): the campaigns go
        // under the library instead of beside it.
        let beside = ctx.available_rect().width() >= CAMPAIGNS_WIDTH + 640.0;
        if beside {
            egui::SidePanel::right("ws_home_campaigns").exact_width(CAMPAIGNS_WIDTH).resizable(false).frame(egui::Frame::new().fill(ws.chrome).inner_margin(Margin::same(12))).show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("ws_home_campaigns").auto_shrink(false).show(ui, |ui| self.ws_home_campaigns(ui, &mut todo));
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 8 })).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_salt("ws_home").auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                self.ws_home_library(ui, &mut todo);
                if !beside {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(4.0);
                    self.ws_home_campaigns(ui, &mut todo);
                }
            });
        });
        self.ws_home_do(ctx, todo);
    }

    /// A joined campaign's index from its [`super::space_key`].
    pub(crate) fn joined_index(&self, k: u64) -> Option<usize> {
        self.online.joined.iter().position(|c| !c.gm && super::space_key(&c.key) == k)
    }

    /// A joined campaign's page (the chat is in the sidebar): your
    /// characters in it (Open, Remove), and bringing or making one.
    pub(super) fn ws_joined(&mut self, ctx: &egui::Context, k: u64) {
        let ws = theme::current(ctx).ws;
        let Some(i) = self.joined_index(k) else {
            self.home = Some(crate::Home::Roster);
            return;
        };
        // The GM's shared boards, when there are any.
        if self.ws_joined_boards_bar(ctx, i) {
            return;
        }
        let mut todo: Vec<Do> = Vec::new();
        let mut act: Option<JoinedDo> = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 8 })).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_salt("ws_joined").auto_shrink(false).show(ui, |ui| {
                let w = ui.available_width().min(640.0);
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let lang = &self.lang;
                    let c = &self.online.joined[i];
                    ui.label(RichText::new(c.name()).font(widgets::bold(17.0)).color(ws.text));
                    let r = c.session.replica();
                    let me = r.me();
                    let gm = r.membership().and_then(|m| m.members.iter().find(|x| x.role == chummer_net::invite::Role::Gm).map(|x| x.name.clone()));
                    let chars: Vec<(chummer_sync::CharacterId, String, Option<Brief>)> = r.membership().map(|m| m.characters.iter().filter(|x| x.owner.is_some() && x.owner == me).map(|x| (x.id.clone(), x.name.clone(), r.character(&x.id).map(|ch| Brief::of(lang, ch)))).collect()).unwrap_or_default();
                    let others: Vec<String> = r.membership().map(|m| m.members.iter().filter(|x| Some(x.id) != me && x.role != chummer_net::invite::Role::Gm).map(|x| x.name.clone()).collect()).unwrap_or_default();
                    let rules = r.membership().and_then(|m| m.rules.clone());
                    drop(r);
                    let who: Vec<String> = gm.filter(|g| g != "GM").map(|g| lang.tr_fmt("GM {0}", &[&g])).into_iter().chain(c.session.label().map(|l| lang.tr_fmt("you joined as {0}", &[&l]))).collect();
                    if !who.is_empty() {
                        ui.label(RichText::new(who.join(", ")).size(12.0).color(ws.muted));
                    }
                    // The GM's rules: what characters here are made with.
                    if let Some(r) = &rules {
                        let name = preset_name(&self.engine, &r.preset);
                        let text = if r.required { lang.tr_fmt("Rules: {0} (every character here uses them)", &[&name]) } else { lang.tr_fmt("Rules: {0} (new characters start with them)", &[&name]) };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(icons::icon(icons::BOOKS, 14.0, ws.accent));
                            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ws.text)).wrap());
                        });
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(widgets::overline(&lang.tr("Your characters"), &ws));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, Some(icons::PLUS), &lang.tr("Add a character…"), Look::Secondary, 24.0).on_hover_text(lang.tr("One you have, or a new one")).clicked() {
                                act = Some(JoinedDo::Bring);
                            }
                            let tip = if rules.is_some() { lang.tr("Make a character with the campaign's rules; it joins the campaign") } else { lang.tr("Make a character; it joins the campaign") };
                            if widgets::button(ui, Some(icons::USER_PLUS), &lang.tr("New character"), if chars.is_empty() { Look::Primary } else { Look::Secondary }, 24.0).on_hover_text(tip).clicked() {
                                act = Some(JoinedDo::New);
                            }
                        });
                    });
                    if chars.is_empty() {
                        ui.label(RichText::new(lang.tr("None yet. Add one of yours or make a new one, or ask the GM to give you one.")).size(12.0).color(ws.muted));
                    }
                    let confirm = self.ws.home_page.remove.clone();
                    for (id, name, brief) in chars {
                        card(&ws).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(icons::icon(icons::USER, 15.0, ws.accent));
                                let r = ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(13.0)).color(ws.text)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                                if r.clicked() {
                                    todo.push(Do::Player(i, id.clone()));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let sure = confirm.as_ref() == Some(&id);
                                    let text = if sure { lang.tr("Click again to remove") } else { lang.tr("Remove") };
                                    if widgets::button(ui, Some(icons::TRASH), &text, if sure { Look::Outline } else { Look::Ghost }, 24.0).on_hover_text(lang.tr("Take this character out of the campaign (for good)")).clicked() {
                                        act = Some(if sure { JoinedDo::Remove(id.clone()) } else { JoinedDo::ConfirmRemove(id.clone()) });
                                    }
                                    if widgets::icon_button(ui, icons::DOWNLOAD_SIMPLE, 24.0).on_hover_text(lang.tr("Save a copy to a file (as it is on the server now)")).clicked() {
                                        act = Some(JoinedDo::SaveCopy(id.clone(), name.clone()));
                                    }
                                    if widgets::button(ui, Some(icons::ARROW_SQUARE_OUT), &lang.tr("Open"), Look::Primary, 24.0).clicked() {
                                        todo.push(Do::Player(i, id.clone()));
                                    }
                                });
                            });
                            if let Some(b) = &brief {
                                b.ui(ui, &ws, lang);
                            }
                        });
                    }
                    if !others.is_empty() {
                        ui.add_space(8.0);
                        ui.label(widgets::overline(&lang.tr("Also at this table"), &ws));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                            for n in &others {
                                widgets::small_chip(ui, n, ws.text);
                            }
                        });
                    }
                });
            });
        });
        // A copy's file picked: written from the campaign's copy now.
        if let Some(Some(path)) = crate::bg::take::<Option<PathBuf>>(SAVE_COPY_DIALOG) {
            if let Some((ci, id)) = self.ws.save_copy.take() {
                let ch = self.online.joined.get(ci).and_then(|c| c.session.try_replica().and_then(|r| r.character(&id).cloned()));
                match ch.map(|mut ch| self.engine.save(&mut ch, &path)) {
                    Some(Ok(())) => self.status = Some((self.lang.tr_fmt("Saved a copy to {0}", &[&crate::app_io::shown_name(&path)]), false)),
                    Some(Err(e)) => self.status = Some((format!("{}: {e}", crate::app_io::shown_name(&path)), true)),
                    None => self.status = Some((self.lang.tr("The character is not here yet; try again in a moment."), true)),
                }
            }
        }
        match act {
            Some(JoinedDo::SaveCopy(id, name)) => {
                self.ws.save_copy = Some((i, id));
                let file = format!("{name}.{}", chummer_core::chumrs::EXTENSION);
                crate::bg::dialog(ctx, SAVE_COPY_DIALOG, move || rfd::FileDialog::new().add_filter("chummer-rs character", &[chummer_core::chumrs::EXTENSION]).set_file_name(file).save_file());
            }
            Some(JoinedDo::Bring) => self.ws.bring = Some(BringForm { campaign: i, search: String::new() }),
            Some(JoinedDo::New) => self.joined_new_character(i),
            Some(JoinedDo::ConfirmRemove(id)) => self.ws.home_page.remove = Some(id),
            Some(JoinedDo::Remove(id)) => {
                self.ws.home_page.remove = None;
                // Its tab closes; the server takes it out for everyone.
                let key = (self.online.joined[i].key.clone(), id.clone());
                if let Some(v) = self.views.iter().position(|v| v.doc().player_key().as_ref() == Some(&key)) {
                    self.close_tab(v, true);
                }
                let c = &self.online.joined[i];
                c.session.admin_now(chummer_sync::msg::AdminRequest::RemoveCharacter(id));
                c.session.sync_soon();
            }
            None => {}
        }
        self.ws_home_do(ctx, todo);
    }

    /// A joined campaign's chat (the sidebar): what the table says and
    /// rolls, the GM's requests with Roll buttons, and the composer.
    pub(super) fn ws_joined_chat(&mut self, ui: &mut egui::Ui, k: u64, height: f32) {
        use crate::gm_screen::chat::{self, ChatCtx, ChatDo};
        use crate::gm_screen::command::{Actor, Cast, Order};
        use crate::gm_screen::GmRoll;
        use chummer_sync::msg::ChatBody;
        let Some(i) = self.joined_index(k) else { return };
        // The chat.
        let session = self.online.joined[i].session.clone();
        let (mut lines, mut rolls, mut pending, mut mine, mut names) = (Vec::new(), Vec::new(), 0, Vec::new(), Vec::new());
        if let Some(r) = session.try_replica() {
            let me = r.me();
            rolls = r
                .table_rolls()
                .iter()
                .map(|t| {
                    let player = (t.author_role == chummer_net::invite::Role::Player && Some(t.author) != me).then(|| t.author_name.clone());
                    GmRoll::from_table(t, player, r.membership(), Some(&self.lang))
                })
                .collect();
            rolls.extend(r.roll_outbox().iter().map(|p| {
                let who = p.report.character.as_ref().and_then(|c| r.name(c)).unwrap_or_default();
                GmRoll { waiting: true, request: p.report.request, private: p.report.private, to: crate::gm_screen::rolls::member_names(r.membership(), &p.report.to, Some(&self.lang)), ..GmRoll::new(who, None, p.report.roll.clone()) }
            }));
            lines = r.chat().iter().cloned().collect();
            pending = r.chat_outbox().len();
            if let Some(m) = r.membership() {
                names = m.characters.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
                mine = m.characters.iter().filter(|c| c.owner.is_some() && c.owner == me).map(|c| (c.id.clone(), c.name.clone())).collect();
            }
        }
        // Your characters roll here (the first when none is named).
        let own: Vec<(String, u64, chummer_core::calc::Sheet, chummer_core::character::Character)> = session
            .try_replica()
            .map(|r| {
                let version = |id: &chummer_sync::CharacterId| r.membership().and_then(|m| m.characters.iter().find(|c| c.id == *id)).map_or(0, |c| c.version);
                mine.iter().filter_map(|(id, n)| r.character(id).map(|ch| (n.clone(), version(id), self.engine.sheet(ch), ch.clone()))).collect()
            })
            .unwrap_or_default();
        let lang = &self.lang;
        let chat_key = format!("campaign:{}", session.link().campaign);
        let st = self.ws.joined_chat.entry(k).or_default();
        st.keyed(chat_key);
        let edge = |s: &chummer_core::calc::Sheet, ch: &chummer_core::character::Character| {
            let rating = s.attr("EDG").max(0);
            (rating as u32, (rating - ch.doc.get_i32("edgeused").unwrap_or(0)).clamp(0, rating) as u32)
        };
        let actors = own.iter().map(|(name, rev, sheet, ch)| Actor { name: name.clone(), ch, sheet, rev: *rev, edge: edge(sheet, ch), played: true, asked: false }).collect();
        let cast = Cast { actors, own: own.first().map(|o| o.0.clone()), fighting: Vec::new(), cache: st.targets.clone() };
        let mut todo_chat = None;
        let title = self.online.joined[i].name();
        let ws = theme::ws(ui);
        let mut fold = false;
        let bottom = ui.cursor().top() + height;
        egui::Frame::new().inner_margin(Margin { left: 12, right: 10, top: 10, bottom: 6 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::CARET_DOUBLE_LEFT, 22.0).on_hover_text(lang.tr("Fold the chat")).clicked() {
                        fold = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(icons::icon(icons::CHAT_CIRCLE_DOTS, 15.0, ws.accent));
                        ui.add(egui::Label::new(RichText::new(&title).font(widgets::bold(13.5)).color(ws.text)).truncate());
                    });
                });
            });
        });
        egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 6 }).show(ui, |ui| {
            let ctx_chat = ChatCtx { lang, gm: false, online: true, lines: &lines, rolls: &rolls, pending, cast: &cast, mine: mine.clone(), names, members: chat::members(&session), players: chat::players(&session), edge_ats: Vec::new(), soaks: rolls.iter().filter(|r| r.rec.soak.is_some() && r.player.is_none()).map(GmRoll::at).collect() };
            todo_chat = chat::chat_ui(ui, st, &ctx_chat, (bottom - ui.cursor().top() - 6.0).max(160.0));
        });
        if fold {
            self.ws.campaign_chat_folded = true;
        }
        let st = self.ws.joined_chat.entry(k).or_default();
        let (private, to) = (st.private, st.to.clone());
        let mut rng = chummer_core::dice::Rng::from_time();
        // Rolled for one of your characters (or just dice): Push the
        // Limit spends its Edge, as an edit of yours.
        let mut roll = |o: &Order, private: bool, to: Vec<chummer_net::EndpointId>, request: Option<u64>| {
            let id = o.who.as_ref().and_then(|n| mine.iter().find(|m| m.1 == *n)).map(|m| m.0.clone());
            let rating = o.who.as_ref().and_then(|n| cast.actor(n)).filter(|a| o.ready.edge && a.edge.1 > 0).map(|a| a.edge.0);
            let edge = rating.filter(|_| id.as_ref().is_some_and(|id| session.edit_now(id, chummer_core::command::Command::SpendEdge).is_ok()));
            let rec = o.ready.roll(&mut rng, chummer_core::campaign::now_ms(), edge);
            session.roll_to(id, None, rec, private, to, request);
        };
        match todo_chat {
            Some(ChatDo::Text(t)) => {
                session.post_to(None, private, to, ChatBody::Text(t));
            }
            Some(ChatDo::Expr(r)) => {
                session.post_to(None, private, to, ChatBody::Dice(r));
            }
            Some(ChatDo::Roll { orders, .. }) => {
                for o in &orders {
                    roll(o, private, to.clone(), None);
                }
            }
            Some(ChatDo::Answer { seq, character, ask, private }) => {
                let name = mine.iter().find(|m| m.0 == character).map(|m| m.1.clone()).unwrap_or_default();
                if let Some(o) = cast.answer(&name, &ask) {
                    roll(&o, private, Vec::new(), Some(seq));
                }
            }
            Some(ChatDo::Whisper { to, text }) => {
                session.post(None, false, ChatBody::Whisper { to, text });
            }
            Some(ChatDo::ToGm(t)) => {
                session.post(None, true, ChatBody::Text(t));
            }
            Some(ChatDo::Emote(t)) => {
                session.post_to(None, private, to, ChatBody::Emote(t));
            }
            Some(ChatDo::Ask { .. } | ChatDo::Edge { .. }) | None => {}
            Some(ChatDo::Apply(at)) => {
                // Onto the character, as an edit of its player.
                let found = rolls.iter().find(|r| r.at() == at).and_then(|r| Some((mine.iter().find(|(_, n)| *n == r.who)?.0.clone(), crate::gm_screen::rolls::soak_left(r, None)?)));
                if let Some((id, (boxes, physical))) = found {
                    let cmds = session.try_replica().and_then(|r| r.character(&id).map(|ch| crate::campaign_ui::boxes_commands(ch, &self.engine.sheet(ch), boxes, physical))).unwrap_or_default();
                    for c in cmds {
                        if let Err(e) = session.edit_now(&id, c) {
                            self.status = Some((format!("{e:?}"), true));
                        }
                    }
                }
            }
        }
    }

    /// Sends a copy of `ch` to joined campaign `i` as the player's own;
    /// its tab opens once the server has it.
    /// Joined campaign `i`'s rules (its settings preset), as the server
    /// said.
    pub(crate) fn joined_rules(&self, i: usize) -> Option<chummer_sync::msg::CampaignRules> {
        self.online.joined.get(i)?.session.try_replica()?.membership()?.rules.clone()
    }

    /// A new character for joined campaign `i`: the wizard with the
    /// campaign's rules; the character joins the campaign when made.
    pub(crate) fn joined_new_character(&mut self, i: usize) {
        let Some(c) = self.online.joined.get(i) else { return };
        self.ws.bring_new = Some(c.key.clone());
        let scope = c.session.try_replica().and_then(|r| r.presets_scope());
        self.wizard = Some(match self.joined_rules(i) {
            Some(r) => crate::wizard::Wizard::with_preset(&self.engine, &r.preset, scope, r.required),
            None => crate::wizard::Wizard::new(),
        });
    }

    pub(crate) fn bring_to(&mut self, i: usize, ch: &chummer_core::character::Character) {
        // Required campaign rules: the server switches it to them (a
        // logged change, or a refusal saying why).
        let switched = self.joined_rules(i).is_some_and(|r| r.required && ch.field("settings") != r.preset);
        let me = match self.online.secret() {
            Ok(k) => k.public(),
            Err(e) => {
                self.status = Some((e, true));
                return;
            }
        };
        let Some(c) = self.online.joined.get(i) else { return };
        let id = chummer_sync::CharacterId::new(chummer_core::campaign::MemberId::random().to_string());
        // Its house rules go first (the server calculates with them).
        let presets = crate::gm_screen::online::presets_for(&self.engine, std::iter::once(ch));
        let mut reqs = Vec::new();
        if !presets.is_empty() && !switched {
            reqs.push(chummer_sync::msg::AdminRequest::SetPresets(presets));
        }
        reqs.push(chummer_sync::msg::AdminRequest::AddCharacter { id: id.clone(), owner: Some(me), snapshot: chummer_core::command::snapshot(ch) });
        c.session.admin_in_order(reqs);
        c.session.sync_soon();
        self.ws.open_on_arrival = Some((c.key.clone(), id));
        // Custom data of the player's own is not on the server.
        let own_dir = chummer_core::paths::user_dir(chummer_core::paths::UserDir::CustomData);
        let mine: Vec<String> = self
            .engine
            .settings()
            .find(&ch.field("settings"))
            .map(|s| self.engine.enabled_custom_data(s).into_iter().filter(|d| own_dir.as_ref().is_some_and(|o| d.path.starts_with(o))).map(|d| d.name.clone()).collect())
            .unwrap_or_default();
        self.status = Some(if switched {
            (self.lang.tr_fmt("{0} is on its way to {1}, switched to the campaign's settings (the GM requires them).", &[&ch.display_name(), &c.name()]), false)
        } else if mine.is_empty() {
            (self.lang.tr_fmt("{0} is on its way to {1}; its tab opens once the server has it.", &[&ch.display_name(), &c.name()]), false)
        } else {
            (self.lang.tr_fmt("{0} is on its way to {1}, but it uses your own custom data ({2}): the campaign's server does not have it, so it calculates without it.", &[&ch.display_name(), &c.name(), &mine.join(", ")]), true)
        });
    }

    /// Each frame: a character brought into a campaign opens once it
    /// arrived.
    pub(crate) fn ws_open_arrived(&mut self) {
        let Some((key, id)) = self.ws.open_on_arrival.clone() else { return };
        let Some(i) = self.online.joined.iter().position(|c| c.key == key) else {
            self.ws.open_on_arrival = None;
            self.ws.archive_on_arrival = None;
            return;
        };
        let here = self.online.joined[i].session.try_replica().is_some_and(|r| r.character(&id).is_some());
        if here {
            self.ws.open_on_arrival = None;
            // Moved there: the local tab closes, the file is archived
            // (only this character's arrival does it).
            if self.ws.archive_on_arrival.as_ref().is_some_and(|(_, _, to)| *to == (key.clone(), id.clone())) {
                let (view, path, _) = self.ws.archive_on_arrival.take().expect("checked");
                self.finish_move(view, &path);
            } else {
                self.ws.archive_on_arrival = None;
            }
            self.open_player(i, id);
        }
    }

    /// The Add a character dialog: your characters (open tabs, the
    /// roster and recent files), searched; or a new one made for it.
    pub(crate) fn ws_bring_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.ws.bring.take() else { return };
        let Some(c) = self.online.joined.get(form.campaign) else { return };
        let title = self.lang.tr_fmt("Add a character to {0}", &[&c.name()]);
        let mut open = true;
        let mut pick: Option<Offer> = None;
        let mut new = false;
        let q = form.search.trim().to_lowercase();
        // What to offer: open characters first, then files (once each).
        let mut offers: Vec<(Offer, String, String)> = Vec::new();
        let mut seen: Vec<PathBuf> = Vec::new();
        for (n, v) in self.views.iter().enumerate().filter(|(_, v)| v.campaign_member.is_none() && !v.doc().is_online()) {
            if let Some(p) = v.path() {
                seen.push(p.to_owned());
            }
            offers.push((Offer::View(n), v.doc().display_name(), self.lang.tr("open")));
        }
        for e in self.ws.home_page.recent.iter().chain(self.roster.iter()) {
            if e.error.is_some() || seen.contains(&e.path) {
                continue;
            }
            seen.push(e.path.clone());
            let name = if e.alias.is_empty() { e.name.clone() } else { e.alias.clone() };
            offers.push((Offer::File(e.path.clone()), name, format!("{} ({})", e.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), e.metatype)));
        }
        offers.retain(|(_, n, d)| q.is_empty() || n.to_lowercase().contains(&q) || d.to_lowercase().contains(&q));
        let lang = &self.lang;
        super::dialog::window(ctx, "bring_character", &title, &mut open, egui::vec2(480.0, 460.0), true, |ui| {
            let ws = theme::ws(ui);
            super::controls::toolbar(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, Some(icons::PLUS), &lang.tr("New character…"), Look::Secondary, super::controls::H).on_hover_text(lang.tr("Make a new character for this campaign")).clicked() {
                        new = true;
                    }
                    let w = ui.available_width() - 8.0;
                    super::dialog::search(ui, &mut form.search, &lang.tr("Search your characters"), w);
                });
            });
            ui.add_space(4.0);
            super::dialog::note(ui, lang.tr("A copy goes to the campaign's server and is yours there; the GM sees it at once. Your file stays as it is."));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("bring_list").auto_shrink(false).show(ui, |ui| {
                if offers.is_empty() {
                    ui.label(RichText::new(lang.tr("No characters found. Make a new one, or add a folder of characters on Home.")).size(12.0).color(ws.muted));
                }
                for (k, (_, name, detail)) in offers.iter().enumerate() {
                    if super::dialog::list_row(ui, false, name, detail, false).on_hover_text(lang.tr("Add a copy to the campaign")).clicked() {
                        pick = Some(k).map(|k| match &offers[k].0 {
                            Offer::View(n) => Offer::View(*n),
                            Offer::File(p) => Offer::File(p.clone()),
                        });
                    }
                }
            });
        });
        let i = form.campaign;
        if new {
            // Made with the campaign's rules, when it has some.
            self.joined_new_character(i);
            return;
        }
        match pick {
            Some(Offer::View(n)) => {
                let ch = self.views[n].ch().clone();
                self.bring_to(i, &ch);
                return;
            }
            Some(Offer::File(p)) => match chummer_core::character::Character::load(&p) {
                Ok(ch) => {
                    self.bring_to(i, &ch);
                    return;
                }
                Err(e) => self.status = Some((format!("{}: {e}", crate::app_io::shown_name(&p)), true)),
            },
            None => {}
        }
        if open {
            self.ws.bring = Some(form);
        }
    }

    fn ws_home_do(&mut self, ctx: &egui::Context, todo: Vec<Do>) {
        for d in todo {
            match d {
                Do::Open(p) => self.open(&p),
                Do::Player(c, id) => self.open_player(c, id),
                Do::Run(c) => self.ws_run(ctx, c),
                Do::Campaign => self.home = Some(crate::Home::Campaign),
                Do::AddFolder => self.add_roster_folder(),
                Do::Refresh => self.rescan_roster(),
                Do::RemoveFolder(i) => {
                    if i < self.roster_folders.len() {
                        self.roster_folders.remove(i);
                        self.rescan_roster();
                    }
                }
                Do::Join(link) => self.online.join = Some((link, self.online.display_name())),
                Do::Leave(i) => self.online.leave(i),
                Do::Initiative => self.show_initiative = true,
            }
        }
    }

    /// The middle: welcome, Continue, All characters, Rulesets, Tools.
    fn ws_home_library(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let ws = theme::ws(ui);
        let lang = &self.lang;
        let now = SystemTime::now();
        // Welcome and the main actions (under it when narrow).
        let name = self.online.settings.name.trim().to_owned();
        let hello = if name.is_empty() { lang.tr("Welcome back") } else { lang.tr_fmt("Welcome back, {0}", &[&name]) };
        let narrow = ui.available_width() < 640.0;
        if narrow {
            ui.label(RichText::new(&hello).font(widgets::bold(18.0)).color(ws.text));
        }
        ui.horizontal_wrapped(|ui| {
            if !narrow {
                ui.label(RichText::new(&hello).font(widgets::bold(18.0)).color(ws.text));
            }
            let layout = if narrow { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::right_to_left(egui::Align::Center) };
            ui.with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if widgets::button(ui, Some(icons::FOLDER_OPEN), &lang.tr("Open"), Look::Secondary, 28.0).on_hover_text("Ctrl+O").clicked() {
                    todo.push(Do::Run(Cmd::Open));
                }
                if widgets::button(ui, Some(icons::PAW_PRINT), &lang.tr("New critter or NPC"), Look::Secondary, 28.0).clicked() {
                    todo.push(Do::Run(Cmd::NewCritter));
                }
                if widgets::button(ui, Some(icons::USER_PLUS), &lang.tr("New character"), Look::Primary, 28.0).on_hover_text("Ctrl+N").clicked() {
                    todo.push(Do::Run(Cmd::NewCharacter));
                }
            });
        });
        ui.add_space(4.0);

        // Continue.
        let h = &self.ws.home_page;
        heading(ui, &lang.tr("Continue"), &lang.tr("most recent first"));
        if h.recent.is_empty() {
            widgets::card_frame(&ws).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(lang.tr("No recent files. Create a character, or open one (.chum5 files can be dropped onto this window).")).size(12.0).color(ws.muted));
            });
        } else {
            let widths = widgets::even_widths(ui.available_width(), h.recent.len().max(2), 8.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (e, &w) in h.recent.iter().zip(&widths) {
                    let open = self.views.iter().any(|v| v.path().as_deref() == Some(e.path.as_path()));
                    let (r, _) = widgets::click_card(ui, ("continue", &e.path), w, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 9.0;
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::hover());
                            ui.painter().rect_filled(rect, CornerRadius::same(6), ws.well);
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initials(&e.display_name()), widgets::bold(11.5), ws.accent);
                            // A portrait of the build, at the right.
                            let axes = super::radar::saved_axes(&e.attributes);
                            let room = ui.available_width() - if axes.len() >= 3 { 54.0 } else { 0.0 };
                            ui.allocate_ui_with_layout(egui::vec2(room.max(40.0), 30.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_min_width(room.max(40.0));
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.add(egui::Label::new(RichText::new(e.display_name()).font(widgets::bold(13.5)).color(ws.text)).truncate());
                                ui.add(egui::Label::new(RichText::new(about(e)).size(11.5).color(ws.muted)).truncate());
                            });
                            if axes.len() >= 3 {
                                super::radar::show(ui, ("home", &e.path), &axes, 44.0, false);
                            }
                        });
                        match &e.error {
                            Some(err) => {
                                ui.add(egui::Label::new(RichText::new(err).size(12.0).color(ws.error)).truncate());
                            }
                            None => {
                                ui.add(egui::Label::new(RichText::new(mode(lang, e)).size(12.0).color(ws.text)).truncate());
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let (glyph, text, color) = if open { (icons::CIRCLE, lang.tr("Open now"), ws.accent) } else { (icons::FILE, lang.tr("Local file"), ws.muted) };
                            ui.label(icons::icon(glyph, 11.0, color));
                            ui.label(RichText::new(text).size(11.5).color(color));
                            if let Some(Some(t)) = h.modified.get(&e.path) {
                                ui.add_space(6.0);
                                ui.label(RichText::new(ago(lang, *t, now)).size(11.5).color(ws.muted));
                            }
                        });
                    });
                    if r.on_hover_text(e.path.display().to_string()).clicked() {
                        todo.push(Do::Open(e.path.clone()));
                    }
                }
            });
        }
        ui.add_space(6.0);

        // All characters.
        let note = if self.roster_folders.is_empty() { lang.tr("no roster folder yet") } else { lang.tr_fmt("{0} files", &[&self.roster.len()]) };
        let h = &mut self.ws.home_page;
        heading(ui, &lang.tr("All characters"), &note);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            super::dialog::search(ui, &mut h.filter, &lang.tr("Filter by name, metatype, concept"), 260.0);
            let labels = [lang.tr("All statuses"), lang.tr("Creation"), lang.tr("Career")];
            let options: Vec<(usize, String)> = labels.iter().cloned().enumerate().collect();
            super::controls::filter_menu(ui, &mut h.status, 0, &options, &lang.tr("Show characters in creation or in career"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if !self.roster_folders.is_empty() && widgets::button(ui, Some(icons::ARROWS_CLOCKWISE), &lang.tr("Refresh"), Look::Ghost, 26.0).clicked() {
                    todo.push(Do::Refresh);
                }
                if widgets::button(ui, Some(icons::FOLDER_PLUS), &lang.tr("Add folder…"), Look::Secondary, 26.0).clicked() {
                    todo.push(Do::AddFolder);
                }
            });
        });
        if !self.roster_folders.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (i, f) in self.roster_folders.iter().enumerate() {
                    egui::Frame::new().stroke(Stroke::new(1.0_f32, ws.divider)).corner_radius(CornerRadius::same(9)).inner_margin(Margin { left: 8, right: 2, top: 0, bottom: 0 }).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.label(icons::icon(icons::FOLDER, 11.0, ws.muted));
                        ui.label(RichText::new(f.display().to_string()).size(11.5).color(ws.muted));
                        if widgets::icon_button(ui, icons::X, 18.0).on_hover_text(lang.tr("Remove folder")).clicked() {
                            todo.push(Do::RemoveFolder(i));
                        }
                    });
                }
            });
        }
        let needle = h.filter.trim().to_lowercase();
        let rows: Vec<&Entry> = self
            .roster
            .iter()
            .filter(|e| match h.status {
                1 => !e.career,
                2 => e.career,
                _ => true,
            })
            .filter(|e| needle.is_empty() || crate::combo::matches(&format!("{} {} {} {}", e.display_name(), e.metatype, e.concept, e.player), &needle))
            .collect();
        widgets::card_frame(&ws).inner_margin(Margin::same(0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            let cols: [(String, f32); 6] = [
                (lang.tr("Name"), 0.22),
                (lang.tr("Metatype and concept"), 0.32),
                (lang.tr("Status"), 0.14),
                (lang.tr("Karma"), 0.08),
                (lang.tr("Essence"), 0.1),
                (lang.tr("Modified"), 0.14),
            ];
            // Narrow (a pane beside it): the least needed columns go
            // first, so the rest keep their room.
            const MIN: [f32; 6] = [120.0, 150.0, 72.0, 52.0, 58.0, 84.0];
            const DROP: [usize; 4] = [5, 4, 2, 3];
            let mut shown = [true; 6];
            for i in DROP {
                if (0..6).filter(|j| shown[*j]).map(|j| MIN[j]).sum::<f32>() + 20.0 <= width {
                    break;
                }
                shown[i] = false;
            }
            let total: f32 = (0..6).filter(|j| shown[*j]).map(|j| cols[j].1).sum();
            // Each column's x (hidden ones: none).
            let mut xs: Vec<Option<f32>> = Vec::new();
            let mut x = 10.0;
            for (j, (_, f)) in cols.iter().enumerate() {
                if shown[j] {
                    xs.push(Some(x));
                    x += (width - 20.0) * f / total;
                } else {
                    xs.push(None);
                }
            }
            let end_of = |i: usize, right: f32, left: f32| xs[i + 1..].iter().flatten().next().map_or(right - 10.0, |n| left + n - 8.0);
            let (head, _) = ui.allocate_exact_size(egui::vec2(width, if rows.is_empty() { 1.0 } else { 24.0 }), Sense::hover());
            // (No captions over nothing.)
            for (i, ((t, _), x)) in cols.iter().zip(&xs).enumerate().filter(|_| !rows.is_empty()) {
                let Some(x) = x else { continue };
                let font = egui::FontId::proportional(10.5);
                let t = widgets::fit_text(ui, t, &font, end_of(i, head.right(), head.left()) - head.left() - x);
                ui.painter().text(egui::pos2(head.left() + x, head.center().y), egui::Align2::LEFT_CENTER, t, font, ws.muted);
            }
            if !rows.is_empty() {
                ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, ws.divider));
            }
            if rows.is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let text = if self.roster.is_empty() { lang.tr("Add a folder with .chum5 files to list its characters here.") } else { lang.tr("No character matches the filter.") };
                    ui.label(RichText::new(text).size(12.0).color(ws.muted));
                });
                ui.add_space(6.0);
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            for e in rows {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(rect, 0.0, ws.hover);
                }
                let cell = |i: usize, t: String, color: Color32, mono: bool| {
                    let Some(x) = xs[i].map(|x| rect.left() + x) else { return };
                    let end = end_of(i, rect.right(), rect.left());
                    let font = if mono { egui::FontId::monospace(12.0) } else { egui::FontId::proportional(12.5) };
                    let t = widgets::fit_text(ui, &t, &font, end - x);
                    p.text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, t, font, color);
                };
                cell(0, e.display_name(), ws.text, false);
                cell(1, about(e), ws.muted, false);
                match &e.error {
                    Some(err) => cell(2, err.clone(), ws.error, false),
                    None if e.career => cell(2, lang.tr("Career"), ws.text, false),
                    None => cell(2, lang.tr("Creation"), ws.warning, false),
                }
                cell(3, e.karma.clone(), ws.text, true);
                cell(4, e.essence.clone(), ws.text, true);
                let when = h.modified.get(&e.path).copied().flatten().map(|t| ago(lang, t, now)).unwrap_or_default();
                cell(5, when, ws.muted, false);
                if resp.on_hover_text(e.path.display().to_string()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    todo.push(Do::Open(e.path.clone()));
                }
            }
        });
        ui.add_space(6.0);

        // Tools.
        heading(ui, &lang.tr("Tools"), "");
        // (The Master Index and Sourcebooks are in the sidebar.)
        // House rules: the presets are listed in Settings (one place);
        // here the way there, with how many are yours.
        let own = self.engine.settings().presets.iter().filter(|s| s.file.is_some()).count();
        let rules_note = if own == 0 { lang.tr("Presets of options, karma costs and books") } else { lang.tr_fmt("{0} of your own", &[&own]) };
        let tools: [(&str, String, String, Do); 3] = [
            (icons::DICE_FIVE, lang.tr("Dice Roller"), lang.tr("Quick pools, glitches and Edge"), Do::Run(Cmd::DiceRoller)),
            (icons::TIMER, lang.tr("Initiative tracker"), lang.tr("Combat turns and passes"), Do::Initiative),
            (icons::SLIDERS, lang.tr("House rules"), rules_note, Do::Run(Cmd::CharacterSettings)),
        ];
        // (Fewer per row when narrow: a card keeps room for its words.)
        let per_row = (ui.available_width() / 220.0).floor().clamp(1.0, 3.0) as usize;
        let widths = widgets::even_widths(ui.available_width(), per_row, 8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let mut tools = tools.into_iter().peekable();
            while tools.peek().is_some() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for ((glyph, title, note, action), &w) in tools.by_ref().take(per_row).zip(&widths) {
                        let (r, _) = widgets::click_card(ui, ("tool", &title), w, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 9.0;
                                ui.label(icons::icon(glyph, 18.0, ws.accent));
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.add(egui::Label::new(RichText::new(&title).size(12.5).color(ws.text)).truncate());
                                    ui.add(egui::Label::new(RichText::new(&note).size(11.0).color(ws.muted)).truncate());
                                });
                            });
                        });
                        if r.clicked() {
                            todo.push(action);
                        }
                    }
                });
            }
        });
        ui.add_space(6.0);

    }

    /// A joined campaign's card: its state, your characters (Open), Sync
    /// now, the invite link and Leave. Returns a click on Leave.
    fn ws_joined_card(&self, ui: &mut egui::Ui, i: usize, todo: &mut Vec<Do>) -> Option<(usize, String, bool)> {
        let ws = theme::ws(ui);
        let lang = &self.lang;
        let mut leave_click = None;
        let c = &self.online.joined[i];
        let name = c.name();
        let r = c.session.replica();
        let pending = r.outbox_len();
        let refused = r.refused().len();
        let gm = r.membership().and_then(|m| m.members.iter().find(|x| x.role == chummer_net::invite::Role::Gm).map(|x| x.name.clone()));
        let chars: Vec<(chummer_sync::CharacterId, String)> = r.characters().map(|id| (id.clone(), r.name(id).unwrap_or_default().to_owned())).collect();
        drop(r);
        let (glyph, mut state, color) = match c.session.last_mode() {
            Some(SyncMode::Online) => (icons::CLOUD_CHECK, lang.tr("Online"), ws.accent),
            Some(SyncMode::Offline) => (icons::CLOUD_SLASH, lang.tr("Offline"), ws.muted),
            None => (icons::CLOUD_ARROW_UP, lang.tr("Connecting…"), ws.muted),
        };
        let mut color = color;
        let label = c.session.label();
        let denied = c.session.denied();
        if let Some(d) = &denied {
            state = lang.tr(&d.to_string());
            color = ws.error;
        } else if refused > 0 {
            state = format!("{state} ({})", lang.tr_fmt("{0} refused", &[&refused]));
            color = ws.error;
        } else if pending > 0 {
            state = format!("{state} ({})", lang.tr_fmt("{0} pending", &[&pending]));
            color = ws.warning;
        } else if c.session.last_mode() == Some(SyncMode::Online) {
            state = format!("{state} ({})", lang.tr("all synced"));
        }
        card(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(13.0)).color(ws.text)).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::tag(ui, &lang.tr("Player"), ws.muted, ws.divider);
                });
            });
            let who: Vec<String> = gm.filter(|g| g != "GM").map(|g| lang.tr_fmt("GM {0}", &[&g])).into_iter().chain(label.as_ref().map(|l| lang.tr_fmt("you joined as {0}", &[l]))).collect();
            if !who.is_empty() {
                ui.label(RichText::new(who.join(", ")).size(11.5).color(ws.muted));
            }
            let glyph = if denied.is_some() { icons::PROHIBIT } else { glyph };
            widgets::icon_line(ui, glyph, &state, color, color);
            if denied.as_ref().is_some_and(|d| d.is_version()) {
                ui.label(RichText::new(lang.tr("It connects again once you and the GM use the same version of chummer-rs.")).size(11.5).color(ws.muted));
            } else if denied.is_some() {
                ui.label(RichText::new(lang.tr("Ask your GM for a new invite link, then join with it.")).size(11.5).color(ws.muted));
            } else if chars.is_empty() {
                ui.label(RichText::new(lang.tr("The GM has not given you a character yet.")).size(11.5).color(ws.muted));
            }
            for (id, n) in chars {
                let r = ui.add(egui::Label::new(RichText::new(format!("{n}  ›")).size(12.0).color(ws.accent)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(lang.tr("Open"));
                if r.clicked() {
                    todo.push(Do::Player(i, id));
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if widgets::button(ui, Some(icons::ARROWS_CLOCKWISE), &lang.tr("Sync now"), Look::Secondary, 24.0).clicked() {
                    c.session.sync_soon();
                }
                if widgets::icon_button(ui, icons::LINK, 24.0).on_hover_text(lang.tr("Copy invite link (it only works on this device)")).clicked() {
                    ui.ctx().copy_text(c.session.link().to_string());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let confirm = self.ws.home_page.leave.as_deref() == Some(c.key.as_str());
                    let text = if confirm { lang.tr("Click again to leave") } else { lang.tr("Leave") };
                    let r = widgets::button(ui, Some(icons::SIGN_OUT), &text, if confirm { Look::Outline } else { Look::Ghost }, 24.0);
                    if r.on_hover_text(lang.tr("Stop syncing it here; your copy file stays")).clicked() {
                        leave_click = Some((i, c.key.clone(), confirm));
                    }
                });
            });
        });
        leave_click
    }

    /// The right column: campaigns, joining one, recent activity.
    fn ws_home_campaigns(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let ws = theme::ws(ui);
        let lang = &self.lang;
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang.tr("Campaigns")).font(widgets::bold(15.0)).color(ws.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if widgets::icon_button(ui, icons::FOLDER_OPEN, 24.0).on_hover_text(lang.tr("Open campaign…")).clicked() {
                    todo.push(Do::Run(Cmd::OpenCampaign));
                }
                if widgets::button(ui, Some(icons::PLUS), &lang.tr("New campaign"), Look::Secondary, 24.0).clicked() {
                    todo.push(Do::Run(Cmd::NewCampaign));
                }
            });
        });

        // The open campaign (this app is its GM).
        if let Some(gm) = &self.gm {
            card(&ws).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(gm.title(&self.views)).font(widgets::bold(13.0)).color(ws.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        widgets::tag(ui, &lang.tr("GM"), ws.muted, ws.divider);
                    });
                });
                ui.label(RichText::new(lang.tr_fmt("{0} members", &[&gm.campaign.members.len()])).size(11.5).color(ws.muted));
                for m in gm.campaign.members.iter().take(5) {
                    ui.label(RichText::new(&m.name).size(11.5).color(ws.muted));
                }
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, Some(icons::USERS_THREE), &lang.tr("Open GM screen"), Look::Secondary, 24.0).clicked() {
                            todo.push(Do::Campaign);
                        }
                    });
                });
            });
        }

        // Joined campaigns.
        let mut leave_click = None;
        // (The GM's own campaigns are on the GM screen.)
        for i in (0..self.online.joined.len()).filter(|&i| !self.online.joined[i].gm) {
            if let Some(l) = self.ws_joined_card(ui, i, todo) {
                leave_click = Some(l);
            }
        }
        if let Some((i, key, confirm)) = leave_click {
            if confirm {
                self.ws.home_page.leave = None;
                todo.push(Do::Leave(i));
            } else {
                self.ws.home_page.leave = Some(key);
            }
        }
        if self.online.joined.iter().all(|c| c.gm) && self.gm.is_none() {
            ui.label(RichText::new(lang.tr("No campaigns joined. Ask your GM for an invite link.")).size(12.0).color(ws.muted));
        }

        // Join.
        card(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new(lang.tr("Join a campaign")).font(widgets::bold(12.5)).color(ws.text));
            ui.label(RichText::new(lang.tr("Paste the invite link your GM sent you:")).size(11.5).color(ws.muted));
            let link = &mut self.ws.home_page.link;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let join = lang.tr("Join");
                let w = ui.available_width() - widgets::button_width(ui, None, &join, 24.0) - 2.0 - 6.0;
                widgets::text_field(ui, link, "chummer-rs://join/…", w);
                let ok = link.trim().parse::<chummer_net::invite::InviteLink>().is_ok();
                let r = ui.add_enabled_ui(ok, |ui| widgets::button(ui, None, &join, Look::Primary, 24.0)).inner;
                if r.clicked() {
                    todo.push(Do::Join(std::mem::take(link)));
                }
            });
            if let Err(e) = link.trim().parse::<chummer_net::invite::InviteLink>().map(|_| ()).or_else(|e| if link.trim().is_empty() { Ok(()) } else { Err(e) }) {
                ui.label(RichText::new(e.to_string()).size(11.5).color(ws.error));
            }
        });

        // Online identity.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let on = self.online.active();
            let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, if on { ws.primary } else { ws.muted });
            let text = if on { lang.tr_fmt("Online as {0}", &[&self.online.display_name()]) } else { {
                let name = self.online.display_name();
                if name.trim().is_empty() { lang.tr("Offline") } else { lang.tr_fmt("Offline as {0}", &[&name]) }
            } };
            ui.label(RichText::new(text).size(12.0).color(ws.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, None, &lang.tr("Online settings"), Look::Ghost, 22.0).clicked() {
                    todo.push(Do::Run(Cmd::OnlineSettings));
                }
            });
        });

        // Recent activity of the joined campaigns.
        widgets::rule(ui);
        widgets::heading(ui, &lang.tr("Recent activity"), "", 13.0, |_| {});
        let mut feed: Vec<(i64, String, String, bool)> = Vec::new();
        for c in self.online.joined.iter().filter(|c| !c.gm) {
            let name = c.name();
            let r = c.session.replica();
            for e in r.feed().iter().rev().take(ACTIVITY) {
                feed.push((e.at, name.clone(), chummer_sync::feed::for_owner(e), e.rejected.is_some()));
            }
        }
        feed.sort_by_key(|a| std::cmp::Reverse(a.0));
        if feed.is_empty() {
            ui.label(RichText::new(lang.tr("Nothing yet. Changes in your campaigns show here.")).size(11.5).color(ws.muted));
        }
        for (at, campaign, text, refused) in feed.into_iter().take(ACTIVITY) {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(widgets::mono(crate::history_ui::short_time(at), 10.5, ws.muted));
                    ui.label(RichText::new(campaign).size(11.0).color(ws.muted));
                });
                ui.add(egui::Label::new(RichText::new(text).size(12.0).color(if refused { ws.error } else { ws.text })).wrap());
            });
        }
    }
}

/// A settings preset's name (the campaign's or one of ours); its key
/// when it is not here.
fn preset_name(engine: &chummer_core::engine::Engine, key: &str) -> String {
    let lib = engine.settings();
    lib.presets.iter().chain(&lib.campaign).find(|p| p.key() == key).map_or_else(|| key.to_owned(), |p| p.name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn ago_reads_like_a_person() {
        let lang = Language::default();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let before = |s: u64| now - Duration::from_secs(s);
        assert_eq!(ago(&lang, before(5), now), "just now");
        assert_eq!(ago(&lang, before(180), now), "3 min ago");
        assert_eq!(ago(&lang, before(7_200), now), "2 hours ago");
        assert_eq!(ago(&lang, before(90_000), now), "yesterday");
        assert_eq!(ago(&lang, before(5 * 86_400), now), "5 days ago");
        assert_eq!(ago(&lang, before(400 * 86_400), now).len(), 10, "a date");
        // A file from the future (clock skew) is "just now".
        assert_eq!(ago(&lang, now + Duration::from_secs(60), now), "just now");
    }

    #[test]
    fn initials_and_lines() {
        assert_eq!(initials("Davis Jones"), "DJ");
        let e = Entry { metatype: "Elf".into(), concept: "Street samurai".into(), career: true, karma: "14".into(), ..Default::default() };
        assert_eq!(about(&e), "Elf, Street samurai");
        assert_eq!(mode(&Language::default(), &e), "Career (14 karma)");
    }
}

