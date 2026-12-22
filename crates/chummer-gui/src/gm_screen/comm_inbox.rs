//! The GM's commlink inbox (the Commlink page): every thread, the GM
//! speaking as one of the NPCs (never as a player's character), unread
//! counts, new NPCs and groups, and each character's network (online, out
//! of network, jammed, or as their device says).

use chummer_sync::commlink::{Body, CommChange, CommCopies, Ident, Network, NpcId, ThreadId, ThreadKind, PARTY};
use chummer_sync::CharacterId;
use eframe::egui::{self, RichText};

use super::GmScreen;
use crate::theme;
use crate::workspace::commlink::{bubble, preview, Do};
use crate::workspace::{icons, widgets};

/// Each character's network: as its device says, or as the GM sets it.
fn network(ui: &mut egui::Ui, lang: &chummer_core::lang::Language, c: &CommCopies, todo: &mut Vec<Do>) {
    let ws = theme::ws(ui);
    ui.label(widgets::overline(&lang.tr("Network"), &ws));
    for (pc, d) in &c.devices {
        egui::Frame::new().fill(ws.raised).corner_radius(8).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(icons::icon(if d.signal { icons::CELL_SIGNAL_FULL } else { icons::CELL_SIGNAL_SLASH }, 14.0, if d.signal { ws.success } else { ws.warning }));
                ui.add(egui::Label::new(RichText::new(name_of(c, &Ident::Pc(pc.clone()))).size(12.5).color(ws.text).strong()).truncate());
            });
            let device = if d.name.is_empty() { lang.tr("No commlink") } else { d.name.clone() };
            ui.add(egui::Label::new(RichText::new(device).size(11.0).color(ws.muted)).truncate());
            if !d.signal {
                ui.label(RichText::new(lang.tr_fmt("No signal ({0})", &[&lang.tr(&d.why)])).size(11.0).color(ws.warning));
            }
            let label = |n: Option<Network>| match n {
                None => lang.tr("As their device says"),
                Some(Network::Online) => lang.tr("Online"),
                Some(Network::OutOfNetwork) => lang.tr("Out of network"),
                Some(Network::Jammed) => lang.tr("Jammed"),
            };
            let mut pick = d.network;
            crate::combo::Combo::from_id_salt(("gm_comm_net", pc.to_string())).selected_text(label(pick)).width(ui.available_width()).show_ui(ui, |ui| {
                for n in [None, Some(Network::Online), Some(Network::OutOfNetwork), Some(Network::Jammed)] {
                    crate::combo::selectable_value(ui, &mut pick, n, label(n));
                }
            });
            if pick != d.network {
                todo.push(Do::Queue(CommChange::SetNetwork { character: pc.clone(), state: pick }));
            }
        });
        ui.add_space(3.0);
    }
    if c.devices.is_empty() {
        ui.label(RichText::new(lang.tr("No character is played yet.")).size(11.5).color(ws.muted));
    }
}

/// The page's state.
#[derive(Default)]
pub struct Inbox {
    pub thread: Option<ThreadId>,
    pub draft: String,
    /// Speaking as.
    pub as_npc: Option<NpcId>,
    /// The New NPC field.
    pub new_npc: String,
    /// A new conversation: the NPC and the character.
    pub new_to: Option<(Option<NpcId>, Option<CharacterId>)>,
    /// A new group: its name, its members.
    pub new_group: Option<(String, Vec<Ident>)>,
    /// The pay form (an NPC paying a character): amount, what for.
    pub pay: Option<(String, String)>,
    /// The view last read (a frame where the session is busy shows it).
    seen: Option<(Option<chummer_net::EndpointId>, CommCopies)>,
    /// Read marks asked for, per thread (each once: never again from a
    /// view drawn before the answer).
    asked_read: std::collections::BTreeMap<ThreadId, u64>,
}

fn name_of(c: &CommCopies, i: &Ident) -> String {
    c.name(i, |_| None)
}

impl GmScreen {
    /// The Commlink page (an online campaign's GM).
    pub(crate) fn ws_commlink(&mut self, ui: &mut egui::Ui, env: &mut crate::gm_screen::workspace::Env) {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let Some(session) = self.online.as_ref().map(|o| o.session.clone()) else {
            ui.label(RichText::new(lang.tr("Commlinks work on a campaign's server.")).color(ws.muted));
            return;
        };
        if let Some(r) = session.try_replica() {
            self.inbox.seen = Some((r.me(), r.commlink().clone()));
        }
        let Some((me, c)) = self.inbox.seen.clone() else { return };
        let mut todo: Vec<Do> = Vec::new();
        let st = &mut self.inbox;
        ui.label(RichText::new(lang.tr("Every thread of the campaign. You write as one of your NPCs; players are told the GM can read every thread.")).size(11.5).color(ws.muted));
        ui.add_space(6.0);
        let h = ui.available_height();
        // Too narrow for three columns: the network goes under the NPCs.
        let wide = ui.available_width() >= 860.0;
        let list_w = if wide { 260.0 } else { 210.0 };
        ui.horizontal_top(|ui| {
            // Threads, NPCs, a new conversation or group.
            ui.allocate_ui_with_layout(egui::vec2(list_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(list_w);
                egui::ScrollArea::vertical().id_salt("gm_comm_threads").max_height(h * 0.55).show(ui, |ui| {
                    let mut threads: Vec<_> = c.threads.values().collect();
                    let last = |t: ThreadId| c.messages.values().filter(|m| m.thread == t).map(|m| m.at).max().unwrap_or(0);
                    threads.sort_by_key(|t| std::cmp::Reverse(last(t.id)));
                    for t in threads {
                        let title = match t.kind {
                            ThreadKind::Party => lang.tr("Party"),
                            ThreadKind::Group => t.title.clone(),
                            ThreadKind::Direct => t.members.iter().map(|m| name_of(&c, m)).collect::<Vec<_>>().join(", "),
                        };
                        let unread = c.unread(t.id, me);
                        let selected = st.thread == Some(t.id);
                        let r = egui::Frame::new().fill(if selected { ws.selection } else { ws.raised }).corner_radius(8).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.add(egui::Label::new(RichText::new(title).size(12.5).color(ws.text).strong()).truncate());
                                    let p = c.thread_messages(t.id).last().map(|m| preview(lang, m)).unwrap_or_default();
                                    ui.add(egui::Label::new(RichText::new(p).size(11.0).color(ws.muted)).truncate());
                                });
                                if unread > 0 {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                                        ui.painter().circle_filled(r.center(), 8.0, ws.error);
                                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, unread.min(99).to_string(), egui::FontId::proportional(10.0), ws.on_badge);
                                    });
                                }
                            });
                        });
                        if ui.interact(r.response.rect, ui.id().with(("gm_comm_thread", t.id)), egui::Sense::click()).clicked() {
                            st.thread = Some(t.id);
                            st.new_to = None;
                            st.new_group = None;
                        }
                        ui.add_space(3.0);
                    }
                });
                ui.add_space(6.0);
                ui.label(widgets::overline(&lang.tr("Your NPCs"), &ws));
                for n in c.npcs.values() {
                    ui.label(RichText::new(&n.name).size(12.0).color(ws.text));
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let add = lang.tr("Add");
                    let add_w = widgets::button_width(ui, None, &add, widgets::CONTROL_H);
                    widgets::text_field(ui, &mut st.new_npc, &lang.tr("A new NPC's name"), (ui.available_width() - add_w - 6.0).max(60.0));
                    if ui.add_enabled_ui(!st.new_npc.trim().is_empty(), |ui| widgets::button(ui, None, &add, widgets::Look::Secondary, widgets::CONTROL_H)).inner.clicked() {
                        todo.push(Do::Queue(CommChange::Npc { name: st.new_npc.trim().to_owned() }));
                        st.new_npc.clear();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    if widgets::button(ui, Some(icons::PENCIL_SIMPLE), &lang.tr("New conversation"), widgets::Look::Secondary, 24.0).clicked() {
                        st.new_to = Some((None, None));
                        st.new_group = None;
                        st.thread = None;
                    }
                    if widgets::button(ui, Some(icons::USERS_THREE), &lang.tr("New group"), widgets::Look::Secondary, 24.0).clicked() {
                        st.new_group = Some((String::new(), Vec::new()));
                        st.new_to = None;
                        st.thread = None;
                    }
                });
                if !wide {
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical().id_salt("gm_comm_network").show(ui, |ui| network(ui, lang, &c, &mut todo));
                }
            });
            ui.separator();
            // The thread, a new conversation or a new group.
            let w = if wide { ui.available_width() - 250.0 } else { ui.available_width() }.max(160.0);
            ui.allocate_ui_with_layout(egui::vec2(w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w);
                let pcs: Vec<CharacterId> = c.names.keys().cloned().collect();
                if let Some((title, members)) = st.new_group.as_mut() {
                    ui.label(RichText::new(lang.tr("New group")).font(widgets::bold(15.0)).color(ws.text));
                    widgets::text_field(ui, title, &lang.tr("Its name"), w.min(260.0));
                    let all: Vec<Ident> = pcs.iter().cloned().map(Ident::Pc).chain(c.npcs.keys().map(|n| Ident::Npc(*n))).collect();
                    for i in all {
                        let mut on = members.contains(&i);
                        if widgets::check(ui, &mut on, &name_of(&c, &i)).changed() {
                            if on {
                                members.push(i);
                            } else {
                                members.retain(|x| *x != i);
                            }
                        }
                    }
                    if ui.add_enabled_ui(!title.trim().is_empty() && members.len() >= 2, |ui| widgets::button(ui, None, &lang.tr("Make the group"), widgets::Look::Primary, widgets::CONTROL_H)).inner.clicked() {
                        todo.push(Do::Queue(CommChange::NewGroup { title: title.trim().to_owned(), members: members.clone() }));
                        st.new_group = None;
                    }
                } else if let Some((mut npc, mut pc)) = st.new_to.clone() {
                    ui.label(RichText::new(lang.tr("New conversation")).font(widgets::bold(15.0)).color(ws.text));
                    ui.horizontal(|ui| {
                        crate::combo::Combo::from_id_salt("gm_comm_new_npc").selected_text(npc.and_then(|n| c.npcs.get(&n)).map_or_else(|| lang.tr("As which NPC"), |n| n.name.clone())).show_ui(ui, |ui| {
                            for n in c.npcs.values() {
                                crate::combo::selectable_value(ui, &mut npc, Some(n.id), &n.name);
                            }
                        });
                        crate::combo::Combo::from_id_salt("gm_comm_new_pc").selected_text(pc.as_ref().map_or_else(|| lang.tr("To which character"), |p| name_of(&c, &Ident::Pc(p.clone())))).show_ui(ui, |ui| {
                            for p in &pcs {
                                crate::combo::selectable_value(ui, &mut pc, Some(p.clone()), name_of(&c, &Ident::Pc(p.clone())));
                            }
                        });
                    });
                    let ready = npc.is_some() && pc.is_some();
                    let mut sent = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        widgets::text_field(ui, &mut st.draft, &lang.tr("Message"), w - 40.0);
                        if ui.add_enabled_ui(ready && !st.draft.trim().is_empty(), |ui| widgets::icon_button(ui, icons::PAPER_PLANE_RIGHT, widgets::CONTROL_H)).inner.on_hover_text(lang.tr("Send")).clicked() {
                            if let (Some(n), Some(p)) = (npc, pc.clone()) {
                                todo.push(Do::Queue(CommChange::Send { thread: None, to: Some(Ident::Pc(p)), from: Ident::Npc(n), body: Body::Text(st.draft.trim().to_owned()) }));
                                st.draft.clear();
                                sent = true;
                            }
                        }
                    });
                    st.new_to = (!sent).then_some((npc, pc));
                } else if let Some(id) = st.thread.filter(|t| c.threads.contains_key(t)) {
                    let t = &c.threads[&id];
                    let title = match t.kind {
                        ThreadKind::Party => lang.tr("Party"),
                        ThreadKind::Group => t.title.clone(),
                        ThreadKind::Direct => t.members.iter().map(|m| name_of(&c, m)).collect::<Vec<_>>().join(", "),
                    };
                    ui.label(RichText::new(title).font(widgets::bold(15.0)).color(ws.text));
                    let msgs = c.thread_messages(id);
                    if let Some(top) = msgs.iter().filter(|m| !m.queued).map(|m| m.seq).max() {
                        if c.read.get(&id).copied().unwrap_or(0) < top && st.asked_read.get(&id).is_none_or(|a| *a < top) {
                            st.asked_read.insert(id, top);
                            todo.push(Do::Queue(CommChange::Read { thread: id, seq: top }));
                        }
                    }
                    let npcs_here: Vec<NpcId> = t.members.iter().filter_map(|m| if let Ident::Npc(n) = m { Some(*n) } else { None }).collect();
                    let as_npc = st.as_npc.filter(|n| npcs_here.contains(n)).or_else(|| npcs_here.first().copied());
                    let name = |i: &Ident| name_of(&c, i);
                    egui::ScrollArea::vertical().id_salt(("gm_comm_msgs", id)).max_height(h - 120.0).stick_to_bottom(true).show(ui, |ui| {
                        ui.set_width(w - 12.0);
                        for m in &msgs {
                            let ours = as_npc.is_some_and(|n| m.from == Ident::Npc(n));
                            bubble(ui, &ws, lang, m, ours, &name, &mut todo);
                        }
                    });
                    if t.kind == ThreadKind::Party || npcs_here.is_empty() {
                        ui.label(RichText::new(lang.tr("None of your NPCs is in this thread: you read it.")).size(11.5).color(ws.muted));
                    } else {
                        // The pay form (an NPC paying a character).
                        let to = t.members.iter().find(|m| matches!(m, Ident::Pc(_))).cloned();
                        if let Some((mut amount, mut note)) = st.pay.clone() {
                            let mut keep = true;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                ui.label(icons::icon(icons::CURRENCY_JPY, 15.0, ws.accent));
                                widgets::text_field(ui, &mut amount, &lang.tr("Amount"), 90.0);
                                widgets::text_field(ui, &mut note, &lang.tr("What for"), 160.0);
                                let n: Option<u64> = amount.trim().replace([',', '¥'], "").parse().ok().filter(|n| *n > 0);
                                if ui.add_enabled_ui(n.is_some() && to.is_some() && as_npc.is_some(), |ui| widgets::button(ui, None, &lang.tr("Pay"), widgets::Look::Primary, widgets::CONTROL_H)).inner.clicked() {
                                    if let (Some(n), Some(to), Some(a)) = (n, to.clone(), as_npc) {
                                        todo.push(Do::Queue(CommChange::Send { thread: Some(id), to: None, from: Ident::Npc(a), body: Body::Transfer { amount: n, to, note: note.trim().to_owned() } }));
                                    }
                                    keep = false;
                                }
                                if widgets::button(ui, None, &lang.tr("Cancel"), widgets::Look::Ghost, widgets::CONTROL_H).clicked() {
                                    keep = false;
                                }
                            });
                            st.pay = keep.then_some((amount, note));
                        }
                        ui.horizontal(|ui| {
                            // Speak as: the NPCs in this thread.
                            crate::combo::Combo::from_id_salt(("gm_comm_as", id)).selected_text(as_npc.and_then(|n| c.npcs.get(&n)).map(|n| n.name.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                                for n in &npcs_here {
                                    let label = c.npcs.get(n).map(|x| x.name.clone()).unwrap_or_default();
                                    crate::combo::selectable_value(ui, &mut st.as_npc, Some(*n), label);
                                }
                            });
                            if st.pay.is_none() && widgets::icon_button(ui, icons::CURRENCY_JPY, widgets::CONTROL_H).on_hover_text(lang.tr("Send nuyen")).clicked() {
                                st.pay = Some((String::new(), String::new()));
                            }
                            let edit = widgets::text_field(ui, &mut st.draft, &lang.tr("Message"), (ui.available_width() - widgets::CONTROL_H - ui.spacing().item_spacing.x).max(60.0));
                            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (widgets::icon_button(ui, icons::PAPER_PLANE_RIGHT, widgets::CONTROL_H).on_hover_text(lang.tr("Send")).clicked() || enter) && !st.draft.trim().is_empty() {
                                if let Some(a) = as_npc {
                                    todo.push(Do::Queue(CommChange::Send { thread: Some(id), to: None, from: Ident::Npc(a), body: Body::Text(st.draft.trim().to_owned()) }));
                                    st.draft.clear();
                                }
                            }
                        });
                    }
                } else {
                    ui.label(RichText::new(lang.tr("Pick a thread, or start a conversation as one of your NPCs.")).color(ws.muted));
                }
            });
            if wide {
                ui.separator();
                // The network, per character.
                ui.allocate_ui_with_layout(egui::vec2(230.0, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(230.0);
                    network(ui, lang, &c, &mut todo);
                });
            }
        });
        let _ = PARTY;
        for d in todo {
            match d {
                Do::Queue(ch) => {
                    session.edit_commlink(|x| x.queue(ch));
                }
                Do::Save(blob, name) => {
                    if let (Some(bytes), Some(p)) = (chummer_core::blob::Store::user().and_then(|s| s.get(&blob)), rfd::FileDialog::new().set_file_name(&name).save_file()) {
                        if let Err(e) = std::fs::write(&p, bytes) {
                            *env.status = Some((e.to_string(), true));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
