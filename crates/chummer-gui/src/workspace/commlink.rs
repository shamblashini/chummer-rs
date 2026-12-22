//! The commlink: a phone-shaped drawer on a campaign character's page,
//! an in-world device (it never looks like the table chat). Its skin
//! follows the character's commlink; its status bar says the signal and
//! holds the Wireless switch. Screens: the threads (Party, groups,
//! direct), a thread (bubbles, photos, files, transfers, the composer),
//! and the address book (the character's contacts, the party). The GM
//! reads every thread; the drawer says so.
//!
//! Every action is in one place: the composer's send button sends; the
//! attach and pay buttons open their own forms beside it.

use chummer_core::blob::{BlobId, BlobRef};
use chummer_sync::commlink::{Body, CommChange, Ident, Message, ThreadId, ThreadKind, PARTY};
use chummer_sync::{CharacterId, PlayerSession};
use eframe::egui::{self, Color32, RichText};

use super::{icons, widgets};
use crate::theme;
use crate::App;

/// Which screen the drawer shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Screen {
    #[default]
    Threads,
    Thread(ThreadId),
    /// The address book (a new message).
    Contacts,
    /// To a contact (the NPC being found or made: its name).
    To(String),
    /// To someone with no thread yet: the first message makes it.
    Compose(Ident),
    /// A new group: its name, the characters ticked.
    NewGroup(String, Vec<CharacterId>),
}

/// The drawer of one character tab.
#[derive(Default)]
pub struct CommUi {
    /// The character tab it belongs to.
    pub view: u64,
    pub screen: Screen,
    pub draft: String,
    /// The pay form: amount, note, to whom (in a group).
    pub pay: Option<(String, String, Option<Ident>)>,
    /// The picture and file transfers of its session.
    blobs: crate::canvas::remote::BlobSync,
    /// Opened at (app time), for the slide.
    opened: f64,
    /// The view last read (a frame where the session is busy shows it).
    seen: Option<(Option<chummer_net::EndpointId>, chummer_sync::commlink::CommCopies)>,
    /// Read marks asked for, per thread (each once).
    asked_read: std::collections::BTreeMap<ThreadId, u64>,
}

/// What the drawer asks of the app this frame.
pub(crate) enum Do {
    Queue(CommChange),
    Screen(Screen),
    Close,
    Photo,
    File,
    Save(BlobId, String),
}

/// The skin of a device: its frame colour, by its rating.
/// The skin of a device, by its rating (its tier): the frame's colour
/// (from the app's theme), how thick and how round it is, and its tier's
/// name on the frame. A cheap one is chunky and plain; an elite one thin,
/// with a trim.
pub(crate) struct Skin {
    pub frame: Color32,
    pub bezel: i8,
    pub radius: u8,
    pub trim: Option<Color32>,
    pub tier: &'static str,
}

pub(crate) fn skin(ws: &theme::WsPalette, rating: i32) -> Skin {
    match rating {
        r if r >= 6 => Skin { frame: ws.ground, bezel: 6, radius: 26, trim: Some(ws.warning), tier: "Elite" },
        r if r >= 4 => Skin { frame: ws.primary.gamma_multiply(0.8), bezel: 8, radius: 30, trim: Some(ws.on_primary.gamma_multiply(0.5)), tier: "Premium" },
        r if r >= 2 => Skin { frame: ws.accent.gamma_multiply(0.6), bezel: 10, radius: 30, trim: None, tier: "Mid-range" },
        _ => Skin { frame: ws.muted.gamma_multiply(0.7), bezel: 13, radius: 22, trim: None, tier: "Basic" },
    }
}

/// "¥2,500".
pub(crate) fn nuyen(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("¥{out}")
}

fn clock(at: i64) -> String {
    crate::gm_screen::rolls::clock(at)
}

impl App {
    /// The session and character of tab `view`, when it is a player's
    /// campaign character.
    fn comm_target(&self, view: u64) -> Option<(PlayerSession, CharacterId)> {
        let v = self.views.iter().find(|v| v.ws_id() == view)?;
        let crate::doc::Backend::Player { session, id } = v.doc().backend()?;
        (session.role() == Some(chummer_net::invite::Role::Player)).then(|| (session.clone(), id.clone()))
    }

    /// The header's commlink button (a player's campaign character): the
    /// unread count as a badge; it opens and closes the drawer.
    pub(crate) fn comm_button(&mut self, ui: &mut egui::Ui, view: u64) {
        let Some((session, _)) = self.comm_target(view) else { return };
        let me = session.try_replica().and_then(|r| r.me());
        let unread: usize = session.try_replica().map(|r| r.commlink().threads.keys().map(|t| r.commlink().unread(*t, me)).sum()).unwrap_or(0);
        let ws = theme::ws(ui);
        let open = self.ws.comm.as_ref().is_some_and(|c| c.view == view);
        let r = widgets::icon_button(ui, icons::DEVICE_MOBILE, 22.0).on_hover_text(self.lang.tr("Commlink"));
        if unread > 0 && !open {
            // The badge, pulsing a little (a message came in).
            let t = ui.input(|i| i.time);
            let pulse = 1.0 + 0.12 * ((t * 4.0).sin() as f32).max(0.0);
            let c = r.rect.right_top() + egui::vec2(-3.0, 4.0);
            ui.painter().circle_filled(c, 7.0 * pulse, ws.error);
            ui.painter().text(c, egui::Align2::CENTER_CENTER, unread.min(99).to_string(), egui::FontId::proportional(9.5), ws.on_badge);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        if r.clicked() {
            if open {
                self.ws.comm = None;
            } else {
                let now = ui.input(|i| i.time);
                self.ws.comm = Some(CommUi { view, opened: now, ..Default::default() });
            }
        }
    }

    /// The drawer, when open (each frame).
    pub(crate) fn comm_drawer(&mut self, ctx: &egui::Context) {
        let Some(view) = self.ws.comm.as_ref().map(|c| c.view) else { return };
        let Some((session, me_char)) = self.comm_target(view) else {
            self.ws.comm = None;
            return;
        };
        // The character's tab in front only.
        if self.views.get(self.active).map(|v| v.ws_id()) != Some(view) || self.home.is_some() {
            return;
        }
        let ws = theme::current(ctx).ws;
        let lang = self.lang.clone();
        let names: std::collections::BTreeMap<CharacterId, String> = session.try_replica().map(|r| r.characters().filter_map(|c| r.character(c).map(|ch| (c.clone(), ch.display_name()))).collect()).unwrap_or_default();
        let contacts: Vec<(String, String)> = self.views.iter().find(|v| v.ws_id() == view).map(|v| v.ch().items("contacts", "contact").into_iter().filter(|c| chummer_core::contacts::ContactType::of(c) == chummer_core::contacts::ContactType::Contact).map(|c| (c.get("name"), c.get("role"))).filter(|(n, _)| !n.trim().is_empty()).collect()).unwrap_or_default();
        if let Some(r) = session.try_replica() {
            let seen = (r.me(), r.commlink().clone());
            drop(r);
            if let Some(st) = self.ws.comm.as_mut() {
                st.seen = Some(seen);
            }
        }
        let Some((me, copies)) = self.ws.comm.as_ref().and_then(|s| s.seen.clone()) else { return };
        let device = copies.devices.get(&me_char).cloned().unwrap_or_default();
        let st = self.ws.comm.as_mut().expect("open");
        let now = ctx.input(|i| i.time);
        // Slides in from the right.
        let t = ((now - st.opened) / 0.22).clamp(0.0, 1.0) as f32;
        let ease = 1.0 - (1.0 - t).powi(3);
        if t < 1.0 {
            ctx.request_repaint();
        }
        let screen = ctx.content_rect();
        let size = egui::vec2(360.0, (screen.height() - 90.0).clamp(420.0, 760.0));
        let x = screen.right() - size.x - 18.0 + (1.0 - ease) * (size.x + 30.0);
        let pos = egui::pos2(x, screen.top() + 56.0);
        let name_of = |i: &Ident| copies.name(i, |c| names.get(c).cloned());
        let mine = Ident::Pc(me_char.clone());
        let mut todo: Vec<Do> = Vec::new();
        let sk = skin(&ws, device.rating);
        egui::Area::new(egui::Id::new("commlink_drawer")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            // The device: a bezel, then the screen.
            let inner = size - egui::vec2(2.0 * sk.bezel as f32, 2.0 * sk.bezel as f32);
            let frame = egui::Frame::new().fill(sk.frame).corner_radius(sk.radius).inner_margin(egui::Margin::same(sk.bezel)).stroke(sk.trim.map_or(egui::Stroke::NONE, |c| egui::Stroke::new(1.5_f32, c))).shadow(egui::epaint::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(90) });
            frame.show(ui, |ui| {
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                egui::Frame::new().fill(ws.ground).corner_radius(22).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // Status bar: the device, the signal, the switch.
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(if device.name.is_empty() { lang.tr("No commlink") } else { device.name.clone() }).size(11.0).color(ws.muted)).truncate()).on_hover_text(lang.tr_fmt("{0} device (rating {1})", &[&lang.tr(sk.tier), &device.rating]));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, icons::X, 18.0).on_hover_text(lang.tr("Put it away")).clicked() {
                                todo.push(Do::Close);
                            }
                            let switch = ui.add(egui::Button::new(RichText::new(icons::POWER).size(13.0).color(if device.off { ws.muted } else { ws.success })).frame(false)).on_hover_text(if device.off { lang.tr("Switch the wireless on") } else { lang.tr("Switch the wireless off") });
                            if switch.clicked() {
                                todo.push(Do::Queue(CommChange::SetSwitch { character: me_char.clone(), on: device.off }));
                            }
                            if device.signal {
                                ui.label(RichText::new(icons::CELL_SIGNAL_FULL).size(14.0).color(ws.success));
                            } else {
                                ui.label(RichText::new(icons::CELL_SIGNAL_SLASH).size(14.0).color(ws.warning));
                            }
                        });
                    });
                    // No signal: its own line, with why.
                    if !device.signal {
                        egui::Frame::new().fill(ws.warning.gamma_multiply(0.15)).corner_radius(8).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(lang.tr_fmt("No signal ({0})", &[&lang.tr(&device.why)])).size(11.5).color(ws.warning));
                        });
                    }
                    // Jammed: static in a band of its own under the status
                    // (never over text), faint.
                    if device.network == Some(chummer_sync::commlink::Network::Jammed) {
                        let (band, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
                        let t = (now * 12.0) as u64;
                        for k in 0..10u64 {
                            let h = (t.wrapping_mul(6364136223846793005).wrapping_add(k.wrapping_mul(1442695040888963407)) >> 33) as f32;
                            let y = band.top() + 1.0 + (h % 8.0);
                            let x0 = band.left() + (h * 1.7) % band.width();
                            ui.painter().line_segment([egui::pos2(x0, y), egui::pos2((x0 + 20.0 + h % 50.0).min(band.right()), y)], egui::Stroke::new(1.0_f32, ws.warning.gamma_multiply(0.3)));
                        }
                        ctx.request_repaint_after(std::time::Duration::from_millis(80));
                    }
                    ui.add_space(4.0);
                    match st.screen.clone() {
                        Screen::Threads => threads_screen(ui, &ws, &lang, &copies, me, &mine, &name_of, &mut todo),
                        Screen::Thread(id) => thread_screen(ui, &ws, &lang, st, &copies, id, me, &mine, &name_of, device.signal, &mut todo),
                        Screen::Contacts => contacts_screen(ui, &ws, &lang, &copies, &names, &me_char, &contacts, &mut todo),
                        Screen::To(name) => {
                            // The NPC is being made: its thread opens once it is there.
                            ui.label(RichText::new(lang.tr_fmt("Calling {0}…", &[&name])).size(13.0).color(ws.muted));
                            ui.spinner();
                        }
                        Screen::NewGroup(title, ticked) => group_screen(ui, &ws, &lang, &names, &copies, &me_char, title, ticked, &mut todo),
                        Screen::Compose(who) => compose_screen(ui, &ws, &lang, st, &who, &mine, &name_of, device.signal, &mut todo),
                    }
                });
            });
        });
        // A contact asked for: once its NPC is there, their thread, or
        // the composer to them; a first message sent: its thread.
        let direct = |who: &Ident| copies.threads.values().find(|t| t.kind == ThreadKind::Direct && t.members.contains(who) && t.members.contains(&mine)).map(|t| t.id);
        match &st.screen {
            Screen::To(name) => {
                if let Some(n) = copies.npcs.values().find(|n| n.name.eq_ignore_ascii_case(name)) {
                    let who = Ident::Npc(n.id);
                    st.screen = direct(&who).map_or(Screen::Compose(who), Screen::Thread);
                }
            }
            Screen::Compose(who) => {
                if let Some(t) = direct(who) {
                    st.screen = Screen::Thread(t);
                }
            }
            _ => {}
        }
        let blobs = st.blobs.clone();
        crate::canvas::images::Images::of(ctx).lock().unwrap_or_else(|e| e.into_inner()).poll(ctx);
        // Pictures and files: those shown fetched, ours uploaded.
        let want: Vec<BlobId> = copies.messages.values().filter_map(|m| match &m.body {
            Body::Photo { picture, .. } => Some(picture.id.clone()),
            _ => None,
        }).collect();
        let ours: Vec<BlobId> = copies.waiting().filter_map(|o| match &o.change {
            CommChange::Send { body: Body::Photo { picture, .. }, .. } => Some(picture.id.clone()),
            CommChange::Send { body: Body::File { blob, .. }, .. } => Some(blob.clone()),
            _ => None,
        }).chain(copies.messages.values().filter(|m| Some(m.author) == me).filter_map(|m| match &m.body {
            Body::Photo { picture, .. } => Some(picture.id.clone()),
            Body::File { blob, .. } => Some(blob.clone()),
            _ => None,
        })).collect();
        blobs.tick(ctx, &session, &want, &ours);
        for d in todo {
            match d {
                Do::Queue(c) => {
                    session.edit_commlink(|x| x.queue(c));
                }
                Do::Screen(s) => {
                    if let Some(st) = self.ws.comm.as_mut() {
                        if let Screen::To(name) = &s {
                            session.edit_commlink(|x| x.queue(CommChange::Npc { name: name.clone() }));
                        }
                        st.screen = s;
                        st.pay = None;
                    }
                }
                Do::Close => self.ws.comm = None,
                Do::Photo | Do::File => {
                    let photo = matches!(d, Do::Photo);
                    let mut dialog = rfd::FileDialog::new();
                    if photo {
                        dialog = dialog.add_filter(lang.tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif", "bmp"]);
                    }
                    let Some(p) = dialog.pick_file() else { continue };
                    let Some(thread) = self.ws.comm.as_ref().and_then(|s| if let Screen::Thread(t) = s.screen { Some(t) } else { None }) else { continue };
                    let body = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|bytes| {
                        if photo {
                            crate::canvas::images::import_file(&bytes).map(|picture| Body::Photo { picture, caption: String::new() })
                        } else {
                            let store = chummer_core::blob::Store::user().ok_or("no folder for files")?;
                            let blob = store.put(&bytes).map_err(|e| e.to_string())?;
                            Ok(Body::File { blob, name: p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), size: bytes.len() as u64 })
                        }
                    });
                    match body {
                        Ok(body) => {
                            session.edit_commlink(|x| x.queue(CommChange::Send { thread: Some(thread), to: None, from: mine.clone(), body }));
                        }
                        Err(e) => self.status = Some((e, true)),
                    }
                }
                Do::Save(blob, name) => {
                    let Some(bytes) = chummer_core::blob::Store::user().and_then(|s| s.get(&blob)) else {
                        self.status = Some((lang.tr("The file is still on its way"), true));
                        continue;
                    };
                    if let Some(p) = rfd::FileDialog::new().set_file_name(&name).save_file() {
                        if let Err(e) = std::fs::write(&p, bytes) {
                            self.status = Some((e.to_string(), true));
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn threads_screen(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, c: &chummer_sync::commlink::CommCopies, me: Option<chummer_net::EndpointId>, mine: &Ident, name_of: &dyn Fn(&Ident) -> String, todo: &mut Vec<Do>) {
    ui.label(RichText::new(lang.tr("Messages")).font(widgets::bold(16.0)).color(ws.text));
    ui.add_space(4.0);
    let mut threads: Vec<_> = c.threads.values().collect();
    // The newest first (the Party on top when nothing was said).
    let last = |t: ThreadId| c.messages.values().filter(|m| m.thread == t).map(|m| m.at).max().unwrap_or(if t == PARTY { i64::MAX / 2 } else { 0 });
    threads.sort_by_key(|t| std::cmp::Reverse(last(t.id)));
    egui::ScrollArea::vertical().max_height(ui.available_height() - 62.0).show(ui, |ui| {
        for t in threads {
            let title = match t.kind {
                ThreadKind::Party => lang.tr("Party"),
                ThreadKind::Group => t.title.clone(),
                ThreadKind::Direct => t.members.iter().find(|m| *m != mine).map(name_of).unwrap_or_default(),
            };
            let glyph = match t.kind {
                ThreadKind::Party | ThreadKind::Group => icons::USERS_THREE,
                ThreadKind::Direct => icons::USER,
            };
            let preview = c.thread_messages(t.id).last().map(|m| preview(lang, m)).unwrap_or_default();
            let unread = c.unread(t.id, me);
            let r = egui::Frame::new().fill(ws.raised).corner_radius(12).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(icons::icon(glyph, 18.0, ws.accent));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).size(13.5).color(ws.text).strong());
                        ui.add(egui::Label::new(RichText::new(preview).size(11.5).color(ws.muted)).truncate());
                    });
                    if unread > 0 {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 9.0, ws.error);
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, unread.min(99).to_string(), egui::FontId::proportional(10.5), ws.on_badge);
                        });
                    }
                });
            });
            if ui.interact(r.response.rect, ui.id().with(("comm_thread", t.id)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                todo.push(Do::Screen(Screen::Thread(t.id)));
            }
            ui.add_space(4.0);
        }
    });
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.label(RichText::new(lang.tr("The GM can read every thread.")).size(10.5).color(ws.muted));
        if widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr("New message"), widgets::Look::Primary, 28.0).clicked() {
            todo.push(Do::Screen(Screen::Contacts));
        }
    });
}

pub(crate) fn preview(lang: &chummer_core::lang::Language, m: &Message) -> String {
    match &m.body {
        Body::Text(t) => t.lines().next().unwrap_or_default().to_owned(),
        Body::Photo { .. } => lang.tr("Photo"),
        Body::File { name, .. } => name.clone(),
        Body::Transfer { amount, .. } => nuyen(*amount),
    }
}

#[allow(clippy::too_many_arguments)]
fn contacts_screen(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, c: &chummer_sync::commlink::CommCopies, names: &std::collections::BTreeMap<CharacterId, String>, me: &CharacterId, contacts: &[(String, String)], todo: &mut Vec<Do>) {
    ui.horizontal(|ui| {
        if widgets::icon_button(ui, icons::ARROW_LEFT, 20.0).on_hover_text(lang.tr("Back")).clicked() {
            todo.push(Do::Screen(Screen::Threads));
        }
        ui.label(RichText::new(lang.tr("Address book")).font(widgets::bold(15.0)).color(ws.text));
    });
    let mine = Ident::Pc(me.clone());
    let party: Vec<CharacterId> = c.threads.get(&PARTY).map(|t| t.members.iter().filter_map(|m| if let Ident::Pc(x) = m { Some(x.clone()) } else { None }).filter(|x| x != me).collect()).unwrap_or_default();
    egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).show(ui, |ui| {
        let row = |ui: &mut egui::Ui, glyph: &str, name: &str, role: &str| -> bool {
            let r = egui::Frame::new().fill(ws.raised).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(icons::icon(glyph, 16.0, ws.accent));
                    ui.label(RichText::new(name).size(13.0).color(ws.text));
                    if !role.is_empty() {
                        ui.label(RichText::new(role).size(11.0).color(ws.muted));
                    }
                });
            });
            ui.add_space(3.0);
            ui.interact(r.response.rect, ui.id().with(("comm_contact", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        };
        if !party.is_empty() {
            ui.label(widgets::overline(&lang.tr("The party"), ws));
        }
        for p in &party {
            let who = Ident::Pc(p.clone());
            if row(ui, icons::USER, names.get(p).map_or(p.0.as_str(), String::as_str), "") {
                let found = c.threads.values().find(|t| t.kind == ThreadKind::Direct && t.members.contains(&who) && t.members.contains(&mine)).map(|t| t.id);
                // No thread yet: the first message makes it.
                todo.push(Do::Screen(found.map_or(Screen::Compose(who), Screen::Thread)));
            }
        }
        if !contacts.is_empty() {
            ui.label(widgets::overline(&lang.tr("Contacts"), ws));
        }
        for (name, role) in contacts {
            if row(ui, icons::DETECTIVE, name, role) {
                todo.push(Do::Screen(Screen::To(name.clone())));
            }
        }
        ui.add_space(6.0);
        if party.len() >= 2 && widgets::button(ui, Some(icons::USERS_THREE), &lang.tr("New group…"), widgets::Look::Ghost, 24.0).clicked() {
            todo.push(Do::Screen(Screen::NewGroup(String::new(), vec![me.clone()])));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn group_screen(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, names: &std::collections::BTreeMap<CharacterId, String>, c: &chummer_sync::commlink::CommCopies, me: &CharacterId, mut title: String, mut ticked: Vec<CharacterId>, todo: &mut Vec<Do>) {
    ui.horizontal(|ui| {
        if widgets::icon_button(ui, icons::ARROW_LEFT, 20.0).on_hover_text(lang.tr("Back")).clicked() {
            todo.push(Do::Screen(Screen::Contacts));
        }
        ui.label(RichText::new(lang.tr("New group")).font(widgets::bold(15.0)).color(ws.text));
    });
    ui.add(egui::TextEdit::singleline(&mut title).hint_text(lang.tr("Its name")).desired_width(f32::INFINITY));
    let party: Vec<CharacterId> = c.threads.get(&PARTY).map(|t| t.members.iter().filter_map(|m| if let Ident::Pc(x) = m { Some(x.clone()) } else { None }).collect()).unwrap_or_default();
    for p in &party {
        let mut on = ticked.contains(p) || p == me;
        let label = names.get(p).cloned().unwrap_or_else(|| p.to_string());
        if ui.add_enabled(p != me, egui::Checkbox::new(&mut on, label)).changed() {
            if on {
                ticked.push(p.clone());
            } else {
                ticked.retain(|x| x != p);
            }
        }
    }
    let ok = !title.trim().is_empty() && ticked.iter().filter(|x| *x != me).count() >= 1;
    let mut make = false;
    ui.add_enabled_ui(ok, |ui| {
        if widgets::button(ui, Some(icons::USERS_THREE), &lang.tr("Make the group"), widgets::Look::Primary, 26.0).clicked() {
            make = true;
        }
    });
    if make {
        let mut members: Vec<Ident> = ticked.iter().map(|c| Ident::Pc(c.clone())).collect();
        members.push(Ident::Pc(me.clone()));
        todo.push(Do::Queue(CommChange::NewGroup { title: title.trim().to_owned(), members }));
        todo.push(Do::Screen(Screen::Threads));
    } else {
        todo.push(Do::Screen(Screen::NewGroup(title, ticked)));
    }
}

#[allow(clippy::too_many_arguments)]
fn thread_screen(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, st: &mut CommUi, c: &chummer_sync::commlink::CommCopies, id: ThreadId, me: Option<chummer_net::EndpointId>, mine: &Ident, name_of: &dyn Fn(&Ident) -> String, signal: bool, todo: &mut Vec<Do>) {
    let thread = c.threads.get(&id);
    let title = match thread.map(|t| t.kind) {
        Some(ThreadKind::Party) => lang.tr("Party"),
        Some(ThreadKind::Group) => thread.map(|t| t.title.clone()).unwrap_or_default(),
        _ => thread.and_then(|t| t.members.iter().find(|m| *m != mine)).map(name_of).unwrap_or_default(),
    };
    ui.horizontal(|ui| {
        if widgets::icon_button(ui, icons::ARROW_LEFT, 20.0).on_hover_text(lang.tr("Back")).clicked() {
            todo.push(Do::Screen(Screen::Threads));
        }
        ui.label(RichText::new(title).font(widgets::bold(15.0)).color(ws.text));
    });
    let msgs = c.thread_messages(id);
    // Read up to the newest shown.
    if let Some(top) = msgs.iter().filter(|m| !m.queued).map(|m| m.seq).max() {
        if c.read.get(&id).copied().unwrap_or(0) < top && st.asked_read.get(&id).is_none_or(|a| *a < top) {
            st.asked_read.insert(id, top);
            todo.push(Do::Queue(CommChange::Read { thread: id, seq: top }));
        }
    }
    let composer_h = if st.pay.is_some() { 128.0 } else { 44.0 };
    egui::ScrollArea::vertical().max_height(ui.available_height() - composer_h).stick_to_bottom(true).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for m in &msgs {
            bubble(ui, ws, lang, m, m.from == *mine, name_of, todo);
        }
        // Ours on their way (not answered yet).
        for o in c.waiting() {
            if let CommChange::Send { thread: Some(t), body, .. } = &o.change {
                if *t == id {
                    let m = Message { id: 0, seq: 0, thread: id, from: mine.clone(), author: me.unwrap_or_else(|| chummer_net::SecretKey::generate().public()), at: chummer_core::campaign::now_ms(), game_date: None, body: body.clone(), queued: false };
                    bubble(ui, ws, lang, &m, true, name_of, todo);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| ui.label(RichText::new(lang.tr("sending…")).size(10.0).color(ws.muted)));
                }
            }
        }
    });
    // The pay form (its own send).
    let to_default = thread.and_then(|t| t.members.iter().find(|m| *m != mine).cloned());
    if let Some((amount, note, to)) = st.pay.as_mut() {
        egui::Frame::new().fill(ws.raised).corner_radius(10).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(icons::icon(icons::CURRENCY_JPY, 15.0, ws.accent));
                ui.add(egui::TextEdit::singleline(amount).hint_text(lang.tr("Amount")).desired_width(90.0));
                if thread.is_some_and(|t| t.kind != ThreadKind::Direct) {
                    let current = to.clone().or(to_default.clone());
                    crate::combo::Combo::from_id_salt(("comm_pay_to", id)).selected_text(current.as_ref().map(name_of).unwrap_or_default()).width(ui.available_width()).show_ui(ui, |ui| {
                        for m in thread.map(|t| t.members.clone()).unwrap_or_default().into_iter().filter(|m| m != mine) {
                            let n = name_of(&m);
                            crate::combo::selectable_value(ui, to, Some(m), n);
                        }
                    });
                }
            });
            ui.add(egui::TextEdit::singleline(note).hint_text(lang.tr("What for")).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                let n: Option<u64> = amount.trim().replace([',', '¥'], "").parse().ok().filter(|n| *n > 0);
                let who = to.clone().or(to_default.clone());
                let ready = n.is_some() && who.is_some() && signal;
                if ui.add_enabled_ui(ready, |ui| widgets::button(ui, Some(icons::CURRENCY_JPY), &lang.tr("Pay"), widgets::Look::Primary, 26.0)).inner.clicked() {
                    if let (Some(n), Some(who)) = (n, who) {
                        todo.push(Do::Queue(CommChange::Send { thread: Some(id), to: None, from: mine.clone(), body: Body::Transfer { amount: n, to: who, note: note.trim().to_owned() } }));
                        todo.push(Do::Screen(Screen::Thread(id)));
                    }
                }
                if widgets::button(ui, None, &lang.tr("Cancel"), widgets::Look::Ghost, 26.0).clicked() {
                    todo.push(Do::Screen(Screen::Thread(id)));
                }
            });
        });
    }
    // The composer: attach, pay, the text, send.
    ui.horizontal(|ui| {
        let attach = widgets::icon_button(ui, icons::PAPERCLIP, 20.0).on_hover_text(lang.tr("A photo or a file"));
        egui::Popup::menu(&attach).show(|ui| {
            if ui.button(format!("{}  {}", icons::IMAGE, lang.tr("Photo…"))).clicked() {
                todo.push(Do::Photo);
            }
            if ui.button(format!("{}  {}", icons::FILE, lang.tr("File…"))).clicked() {
                todo.push(Do::File);
            }
        });
        if st.pay.is_none() && widgets::icon_button(ui, icons::CURRENCY_JPY, 20.0).on_hover_text(lang.tr("Send nuyen")).clicked() {
            st.pay = Some((String::new(), String::new(), None));
        }
        let send_w = 30.0;
        let edit = ui.add(egui::TextEdit::singleline(&mut st.draft).hint_text(if signal { lang.tr("Message") } else { lang.tr("Message (sent once there is signal)") }).desired_width(ui.available_width() - send_w));
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let send = widgets::icon_button(ui, icons::PAPER_PLANE_RIGHT, 20.0).on_hover_text(lang.tr("Send"));
        if (send.clicked() || enter) && !st.draft.trim().is_empty() {
            todo.push(Do::Queue(CommChange::Send { thread: Some(id), to: None, from: mine.clone(), body: Body::Text(st.draft.trim().to_owned()) }));
            st.draft.clear();
            if enter {
                edit.request_focus();
            }
        }
    });
}

pub(crate) fn bubble(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, m: &Message, mine: bool, name_of: &dyn Fn(&Ident) -> String, todo: &mut Vec<Do>) {
    let layout = if mine { egui::Layout::top_down(egui::Align::Max) } else { egui::Layout::top_down(egui::Align::Min) };
    ui.with_layout(layout, |ui| {
        let max = ui.available_width() * 0.8;
        let (fill, text) = if mine { (ws.primary, ws.on_primary) } else { (ws.raised, ws.text) };
        let corner = if mine { egui::CornerRadius { nw: 14, ne: 14, sw: 14, se: 4 } } else { egui::CornerRadius { nw: 14, ne: 14, sw: 4, se: 14 } };
        ui.with_layout(layout, |ui| {
            ui.set_max_width(max);
            if !mine {
                ui.label(RichText::new(name_of(&m.from)).size(10.5).color(ws.accent));
            }
            match &m.body {
                Body::Transfer { amount, to, note } => {
                    // A transfer card: the amount, from and to, what for.
                    egui::Frame::new().fill(ws.well).stroke(egui::Stroke::new(1.5_f32, ws.success)).corner_radius(12).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        // (A row on the right of the thread runs right to left.)
                        ui.horizontal(|ui| {
                            let icon = |ui: &mut egui::Ui| ui.label(icons::icon(icons::CURRENCY_JPY, 20.0, ws.success));
                            let amount_l = |ui: &mut egui::Ui| ui.label(RichText::new(nuyen(*amount)).font(widgets::bold(18.0)).color(ws.text));
                            if ui.layout().prefer_right_to_left() {
                                amount_l(ui);
                                icon(ui);
                            } else {
                                icon(ui);
                                amount_l(ui);
                            }
                        });
                        ui.label(RichText::new(lang.tr_fmt("{0} paid {1}", &[&name_of(&m.from), &name_of(to)])).size(11.5).color(ws.muted));
                        if !note.is_empty() {
                            ui.label(RichText::new(note).size(12.0).color(ws.text));
                        }
                    });
                }
                Body::Photo { picture, caption } => {
                    photo(ui, ws, lang, picture);
                    if !caption.is_empty() {
                        ui.label(RichText::new(caption).size(12.0).color(ws.text));
                    }
                }
                Body::File { blob, name, size } => {
                    egui::Frame::new().fill(fill).corner_radius(corner).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(icons::icon(icons::FILE, 16.0, text));
                            ui.label(RichText::new(format!("{name} ({} kB)", size.div_ceil(1024))).size(12.0).color(text));
                            if widgets::icon_button(ui, icons::DOWNLOAD_SIMPLE, 18.0).on_hover_text(lang.tr("Save…")).clicked() {
                                todo.push(Do::Save(blob.clone(), name.clone()));
                            }
                        });
                    });
                }
                Body::Text(t) => {
                    egui::Frame::new().fill(fill).corner_radius(corner).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(t).size(13.0).color(text)).wrap());
                    });
                }
            }
            // When (and, in the game, which day); queued: on its way once
            // there is signal.
            ui.horizontal(|ui| {
                if m.queued {
                    ui.label(icons::icon(icons::CLOCK, 11.0, ws.warning));
                    ui.label(RichText::new(lang.tr("queued")).size(10.0).color(ws.warning));
                } else if m.seq > 0 {
                    ui.label(RichText::new(clock(m.at)).size(10.0).color(ws.muted));
                }
                if let Some(d) = &m.game_date {
                    ui.label(RichText::new(format!("({d})")).size(10.0).color(ws.muted));
                }
            });
        });
    });
    ui.add_space(4.0);
}

fn photo(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, picture: &BlobRef) {
    let images = crate::canvas::images::Images::of(ui.ctx());
    let shown = images.lock().unwrap_or_else(|e| e.into_inner()).get(ui.ctx(), picture);
    let w = ui.available_width().min(240.0);
    let h = if picture.width > 0 { w * picture.height as f32 / picture.width as f32 } else { w * 0.75 };
    match shown {
        crate::canvas::images::Shown::Ready(tiles) => {
            let (r, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
            for (t, uv) in &tiles.0 {
                let part = egui::Rect::from_min_max(r.min + uv.min.to_vec2() * r.size(), r.min + uv.max.to_vec2() * r.size());
                ui.painter().image(t.id(), part, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        _ => {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h.min(180.0)), egui::Sense::hover());
            ui.painter().rect_filled(rect, 10.0, ws.well);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, lang.tr("Photo on its way…"), egui::FontId::proportional(11.5), ws.muted);
        }
    }
}

/// The composer to someone with no thread yet.
#[allow(clippy::too_many_arguments)]
fn compose_screen(ui: &mut egui::Ui, ws: &theme::WsPalette, lang: &chummer_core::lang::Language, st: &mut CommUi, who: &Ident, mine: &Ident, name_of: &dyn Fn(&Ident) -> String, signal: bool, todo: &mut Vec<Do>) {
    ui.horizontal(|ui| {
        if widgets::icon_button(ui, icons::ARROW_LEFT, 20.0).on_hover_text(lang.tr("Back")).clicked() {
            todo.push(Do::Screen(Screen::Contacts));
        }
        ui.label(RichText::new(name_of(who)).font(widgets::bold(15.0)).color(ws.text));
    });
    ui.add_space((ui.available_height() - 44.0).max(0.0));
    ui.horizontal(|ui| {
        let send_w = 30.0;
        let edit = ui.add(egui::TextEdit::singleline(&mut st.draft).hint_text(if signal { lang.tr("Message") } else { lang.tr("Message (sent once there is signal)") }).desired_width(ui.available_width() - send_w));
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let send = widgets::icon_button(ui, icons::PAPER_PLANE_RIGHT, 20.0).on_hover_text(lang.tr("Send"));
        if (send.clicked() || enter) && !st.draft.trim().is_empty() {
            todo.push(Do::Queue(CommChange::Send { thread: None, to: Some(who.clone()), from: mine.clone(), body: Body::Text(st.draft.trim().to_owned()) }));
            st.draft.clear();
        }
    });
}
