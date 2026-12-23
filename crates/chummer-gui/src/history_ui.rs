//! Versions: the character's changes (a page, and a panel beside the
//! sheet). Undo and Redo are in the app's footer.
//!
//! A local character: this session's changes, newest first. Undone changes stay listed (greyed) until a new change replaces
//! them. Below them, the changes of earlier sessions a `.chumrs` kept
//! (read-only).
//!
//! An online character: its campaign log instead. A player sees their
//! character's log (their own changes and the GM's, "GM gave you 100
//! karma: note"), how it is synced and the changes the GM's app refused;
//! the GM sees every change to the character with its author, and can
//! revert one.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use chummer_core::command::Session;
use chummer_core::lang::Language;
use chummer_sync::SyncMode;
use eframe::egui::{self, RichText};

use crate::doc::Doc;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// "10-06 14:05" for Unix milliseconds, in this computer's time zone.
pub fn short_time(at_ms: i64) -> String {
    use chrono::{Local, Offset, TimeZone};
    let secs = at_ms.div_euclid(1000);
    let offset = Local.timestamp_opt(secs, 0).single().map_or(0, |t| i64::from(t.offset().fix().local_minus_utc()));
    let iso = chummer_core::chargen::iso_from_unix(secs + offset);
    iso.get(5..16).unwrap_or("").replace('T', " ")
}

/// Draws the panel; returns whether the character changed. `file`: the
/// local character's, to list the copies kept of it.
pub fn panel(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language, file: Option<&Path>) -> bool {
    match doc.session() {
        Some(_) => {
            let changed = local(ui, doc, lang);
            let back = file.is_some_and(|f| copies(ui, doc, lang, f));
            earlier(ui, doc, lang);
            changed || back
        }
        None => online(ui, doc, lang),
    }
}

/// One line of a history: when, what, and what can be done with it.
#[derive(Default)]
struct Line {
    at: Option<i64>,
    text: String,
    /// Who did it (the hover).
    by: String,
    /// Undone, or refused by the server.
    undone: bool,
    refused: bool,
    revert: bool,
    back: bool,
    /// A kept copy of the file, not a change.
    copy: bool,
}

/// What a line was asked to do, by its place in the list.
enum Act {
    Revert(usize),
    Back(usize),
}

/// The lines, newest first; their buttons are icons where the panel is
/// narrow.
fn lines(ui: &mut egui::Ui, id: &str, rows: &[Line], lang: &Language) -> Option<Act> {
    let ws = crate::theme::ws(ui);
    let wide = ui.available_width() >= 460.0;
    let mut act = None;
    ui.push_id(id, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (n, l) in rows.iter().enumerate() {
            if n > 0 {
                widgets::hline(ui, ws.divider);
            }
            egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 4)).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let block = |ui: &mut egui::Ui, w: f32, text: RichText| {
                        ui.allocate_ui_with_layout(egui::vec2(w, 22.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(w);
                            ui.add_space(3.0);
                            ui.add(egui::Label::new(text).wrap())
                        })
                        .inner
                    };
                    let clock = l.at.map(crate::gm_screen::rolls::clock).unwrap_or_default();
                    let r = block(ui, if wide { 84.0 } else { 40.0 }, widgets::mono(clock, 11.0, ws.muted));
                    if let Some(at) = l.at {
                        r.on_hover_text(short_time(at));
                    }
                    let mut buttons = Vec::new();
                    if l.revert {
                        buttons.push((icons::ARROW_U_UP_LEFT, lang.tr("Revert"), lang.tr("Take this change back; later changes that needed it are dropped"), true));
                    }
                    if l.back {
                        buttons.push((icons::CLOCK_COUNTER_CLOCKWISE, lang.tr("Back to this"), if l.copy { lang.tr("Make the character what this copy is (Undo takes it back)") } else { lang.tr("Set the character to how it was right after this change") }, false));
                    }
                    let taken: f32 = buttons.iter().map(|b| 8.0 + if wide { widgets::button_width(ui, None, &b.1, 22.0) } else { 22.0 }).sum();
                    let ink = if l.refused { ws.error } else if l.undone { ws.muted } else { ws.text };
                    let mut text = RichText::new(&l.text).size(12.5).color(ink);
                    if l.undone {
                        text = text.strikethrough();
                    }
                    let w = (ui.available_width() - taken).max(60.0);
                    let r = block(ui, w, text);
                    if l.undone {
                        r.on_hover_text(lang.tr("Undone"));
                    } else if !l.by.is_empty() {
                        r.on_hover_text(&l.by);
                    }
                    for (glyph, name, tip, revert) in buttons {
                        let r = if wide { widgets::button(ui, None, &name, Look::Ghost, 22.0).on_hover_text(tip) } else { widgets::icon_button(ui, glyph, 22.0).on_hover_text(format!("{name}\n{tip}")) };
                        if r.clicked() {
                            act = Some(if revert { Act::Revert(n) } else { Act::Back(n) });
                        }
                    }
                });
            });
        }
    });
    act
}

fn note(ui: &mut egui::Ui, text: String) {
    let ws = crate::theme::ws(ui);
    ui.add(egui::Label::new(RichText::new(text).size(11.5).color(ws.muted)).wrap());
}

fn local(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language) -> bool {
    let mut changed = false;
    let Some(session): Option<&Session> = doc.session() else { return changed };
    if session.log().is_empty() && !session.can_redo() {
        note(ui, lang.tr("No changes yet this session."));
        return changed;
    }
    note(ui, lang.tr("Every change saves itself. Going back is a change too: Undo takes it back."));
    ui.add_space(4.0);
    let n = session.log().len();
    // Undone entries first (the next Redo nearest the live ones).
    let mut rows: Vec<Line> = session.redo_entries().map(|e| Line { at: Some(e.envelope.at), text: e.description.clone(), undone: true, ..Default::default() }).collect();
    let undone = rows.len();
    // (The newest is how it is now.)
    rows.extend(session.log().iter().enumerate().rev().map(|(k, e)| Line { at: Some(e.envelope.at), text: e.description.clone(), by: e.envelope.author.clone(), back: k + 1 < n && session.state_at(k + 1).is_some(), ..Default::default() }));
    rows.push(Line { text: lang.tr("When it was opened"), back: n > 0, ..Default::default() });
    if let Some(Act::Back(i)) = lines(ui, "history", &rows, lang) {
        // How many changes there were then.
        let version = n.saturating_sub(i - undone);
        changed |= if version == 0 { doc.restore_opened() } else { doc.restore_version(version, &lang.tr_fmt("Back to: {0}", &[&rows[i].text])) };
    }
    changed
}

/// The copies kept of its file (the newest first): going back to one is a
/// change like any other.
fn copies(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language, file: &Path) -> bool {
    let Some(root) = crate::backups::backups_dir() else { return false };
    // (Read again now and then: saves add to them.)
    let id = egui::Id::new(("history_copies", file));
    let now = ui.input(|i| i.time);
    let kept: Arc<Vec<crate::backups::Backup>> = match ui.data(|d| d.get_temp::<(f64, Arc<Vec<crate::backups::Backup>>)>(id)) {
        Some((at, v)) if now - at < 3.0 => v,
        _ => {
            let v = Arc::new(crate::backups::of_file(&root, file));
            ui.data_mut(|d| d.insert_temp(id, (now, v.clone())));
            v
        }
    };
    if kept.is_empty() {
        return false;
    }
    ui.add_space(10.0);
    widgets::heading(ui, &lang.tr("Saved copies"), "", 12.5, |_| {});
    note(ui, lang.tr("Kept from time to time while the file is saved."));
    let ms = |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let rows: Vec<Line> = kept.iter().map(|b| Line { at: Some(ms(b.modified)), text: crate::backups::age(b.modified, SystemTime::now(), lang), back: true, copy: true, ..Default::default() }).collect();
    let err = id.with("error");
    if let Some(e) = ui.data(|d| d.get_temp::<String>(err)) {
        ui.label(RichText::new(e).size(12.0).color(crate::theme::ws(ui).error));
    }
    let Some(Act::Back(i)) = lines(ui, "history_copies", &rows, lang) else { return false };
    match chummer_core::character::Character::load(&kept[i].path) {
        Ok(ch) => {
            ui.data_mut(|d| d.remove::<String>(err));
            doc.restore_copy(&ch, &lang.tr_fmt("Back to the copy of {0}", &[&short_time(ms(kept[i].modified))]))
        }
        Err(e) => {
            ui.data_mut(|d| d.insert_temp(err, e.to_string()));
            false
        }
    }
}

/// The history saved in the file, newest first.
fn earlier(ui: &mut egui::Ui, doc: &Doc, lang: &Language) {
    let items = doc.earlier_history();
    if items.is_empty() {
        return;
    }
    ui.add_space(10.0);
    widgets::heading(ui, &lang.tr("Earlier sessions"), "", 12.5, |_| {});
    note(ui, lang.tr("What earlier sessions changed (the file keeps the list, not the versions)."));
    let rows: Vec<Line> = items.iter().rev().map(|e| Line { at: Some(e.at), text: e.description.clone(), by: e.author.clone(), ..Default::default() }).collect();
    lines(ui, "history_earlier", &rows, lang);
}

fn online(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language) -> bool {
    let ws = crate::theme::ws(ui);
    let mut changed = false;
    if let Some(s) = doc.sync_state() {
        note(ui, match (s.mode, s.pending) {
            (None, _) => lang.tr("Connecting…"),
            (Some(SyncMode::Online), 0) => lang.tr("Every change is saved on the campaign's server."),
            (Some(SyncMode::Online), n) => lang.tr_fmt("{0} changes on their way to the server", &[&n]),
            (Some(SyncMode::Offline), 0) => lang.tr("Offline: changes are kept here and sent when the server can be reached."),
            (Some(SyncMode::Offline), n) => lang.tr_fmt("Offline: {0} changes wait here until the server can be reached.", &[&n]),
        });
        let refused = doc.refused();
        if !refused.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(lang.tr("The campaign refused these changes:")).font(widgets::bold(12.5)).color(ws.error));
            for r in &refused {
                ui.add(egui::Label::new(RichText::new(format!("{}: {}", r.description, r.reason)).size(12.5).color(ws.text)).wrap());
            }
            if widgets::button(ui, None, &lang.tr("Dismiss"), Look::Secondary, 24.0).clicked() {
                doc.dismiss_refused();
            }
        }
    }
    ui.add_space(4.0);
    let log = doc.log();
    if log.is_empty() {
        note(ui, lang.tr("No changes yet."));
        return changed;
    }
    let err_id = egui::Id::new("history_revert_error");
    if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
        ui.label(RichText::new(e).size(12.0).color(ws.error));
    }
    let rows: Vec<Line> = log.iter().take(500).map(|l| Line { at: Some(l.at), text: l.text.clone(), refused: l.refused, revert: l.revert.is_some(), back: l.version.is_some(), ..Default::default() }).collect();
    let mut act: Option<Result<String, String>> = None;
    match lines(ui, "online_history", &rows, lang) {
        Some(Act::Revert(i)) => act = log[i].revert.map(|v| doc.revert(v)),
        Some(Act::Back(i)) => act = log[i].version.map(|v| doc.restore(v)),
        None => {}
    }
    // The server's history goes back to the character's first version.
    ui.add_space(8.0);
    match doc.server_history() {
        None => {
            if widgets::button(ui, Some(icons::CLOCK_COUNTER_CLOCKWISE), &lang.tr("Load the full history from the server"), Look::Secondary, 24.0).clicked() {
                doc.load_history(None);
            }
        }
        Some(page) => {
            widgets::heading(ui, &lang.tr("Full history (from the server)"), "", 12.5, |_| {});
            let rows: Vec<Line> = page.entries.iter().map(|e| Line { at: Some(e.at), text: format!("{}: {}", e.author_name, e.text), by: lang.tr_fmt("Version {0}", &[&e.version]), back: true, ..Default::default() }).collect();
            if let Some(Act::Back(i)) = lines(ui, "server_history", &rows, lang) {
                act = Some(doc.restore(page.entries[i].version));
            }
            if page.more && widgets::button(ui, None, &lang.tr("Load more"), Look::Secondary, 24.0).clicked() {
                doc.load_history(page.entries.last().map(|e| e.version));
            }
        }
    }
    match act {
        Some(Ok(_)) => {
            changed = true;
            ui.data_mut(|d| d.remove::<String>(err_id));
        }
        Some(Err(e)) => ui.data_mut(|d| d.insert_temp(err_id, e)),
        None => {}
    }
    changed
}
