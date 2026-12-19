//! The History side tab.
//!
//! A local character: this session's changes, newest first, with Undo and
//! Redo. Undone changes stay listed (greyed) until a new change replaces
//! them. Below them, the changes of earlier sessions a `.chumrs` kept
//! (read-only).
//!
//! An online character: its campaign log instead. A player sees their
//! character's log (their own changes and the GM's, "GM gave you 100
//! karma: note"), how it is synced and the changes the GM's app refused;
//! the GM sees every change to the character with its author, and can
//! revert one.

use chummer_core::command::{LogEntry, Session};
use chummer_core::lang::Language;
use chummer_sync::SyncMode;
use eframe::egui::{self, RichText};

use crate::doc::{Doc, ONLINE_UNDO};
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// The time of day an entry was made (UTC), "14:05:09".
fn time_of(e: &LogEntry) -> String {
    let iso = e.envelope.at_iso();
    iso.split_once('T').map_or(iso.clone(), |(_, t)| t.to_owned())
}

/// "10-06 14:05" for Unix milliseconds (UTC).
pub fn short_time(at_ms: i64) -> String {
    let iso = chummer_core::chargen::iso_from_unix(at_ms.div_euclid(1000));
    iso.get(5..16).unwrap_or("").replace('T', " ")
}

/// Draws the panel; returns whether the character changed.
pub fn panel(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language) -> bool {
    match doc.session() {
        Some(_) => local(ui, doc, lang),
        None => online(ui, doc, lang),
    }
}

fn local(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language) -> bool {
    use crate::workspace::{icons, widgets};
    let mut changed = false;
    let Some(session): Option<&Session> = doc.session() else { return changed };
    if session.log().is_empty() && !session.can_redo() {
        // Nothing to undo or redo: one line, no buttons that do nothing.
        ui.weak(lang.tr("No changes yet this session."));
        earlier(ui, doc, lang);
        return changed;
    }
    let count = session.version();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if doc.can_undo() && widgets::button(ui, Some(icons::ARROW_U_UP_LEFT), &lang.tr("Undo"), widgets::Look::Secondary, 24.0).on_hover_text(doc.undo_label().unwrap_or_default()).clicked() {
            changed |= doc.undo().is_some();
        }
        if doc.can_redo() && widgets::button(ui, Some(icons::ARROW_U_UP_RIGHT), &lang.tr("Redo"), widgets::Look::Secondary, 24.0).on_hover_text(doc.redo_label().unwrap_or_default()).clicked() {
            changed |= doc.redo().is_some();
        }
        ui.weak(lang.tr_fmt("Changes this session: {0}", &[&count]));
    });
    ui.weak(lang.tr("Every change is saved as it is made. Back to this sets the character to how it was right after that change; it is a change of its own, so Undo takes it back."));
    let Some(session): Option<&Session> = doc.session() else { return changed };
    ui.add_space(4.0);
    let mut back: Option<(usize, String)> = None;
    let n = session.log().len();
    egui::Grid::new("history").num_columns(3).striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
        // Undone entries first (the next Redo nearest the live ones).
        for e in session.redo_entries() {
            ui.weak(time_of(e));
            ui.label(RichText::new(&e.description).weak().strikethrough()).on_hover_text(lang.tr("Undone"));
            ui.label("");
            ui.end_row();
        }
        for (k, e) in session.log().iter().enumerate().rev() {
            ui.weak(time_of(e));
            let r = ui.label(&e.description);
            if !e.envelope.author.is_empty() {
                r.on_hover_text(&e.envelope.author);
            }
            // (The newest is how it is now.)
            if k + 1 < n && session.state_at(k + 1).is_some() {
                if widgets::button(ui, None, &lang.tr("Back to this"), Look::Ghost, 22.0).on_hover_text(lang.tr("Set the character to how it was right after this change")).clicked() {
                    back = Some((k + 1, lang.tr_fmt("Back to: {0}", &[&e.description])));
                }
            } else {
                ui.label("");
            }
            ui.end_row();
        }
        ui.weak("");
        ui.label(RichText::new(lang.tr("When it was opened")).italics());
        if n > 0 && widgets::button(ui, Some(icons::CLOCK_COUNTER_CLOCKWISE), &lang.tr("Back to this"), Look::Ghost, 22.0).on_hover_text(lang.tr("Set the character to how it was when it was opened")).clicked() {
            back = Some((0, lang.tr("Restored to when it was opened")));
        }
        ui.end_row();
    });
    if let Some((v, what)) = back {
        changed |= if v == 0 { doc.restore_opened() } else { doc.restore_version(v, &what) };
    }
    earlier(ui, doc, lang);
    changed
}

/// The history saved in the file, newest first.
fn earlier(ui: &mut egui::Ui, doc: &Doc, lang: &Language) {
    let items = doc.earlier_history();
    if items.is_empty() {
        return;
    }
    ui.separator();
    ui.strong(lang.tr("Earlier sessions"));
    ui.weak(lang.tr("What earlier sessions changed (the file keeps the list, not the versions)."));
    egui::Grid::new("history_earlier").num_columns(2).striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
        for e in items.iter().rev() {
            ui.weak(short_time(e.at));
            let r = ui.label(&e.description);
            if !e.author.is_empty() {
                r.on_hover_text(&e.author);
            }
            ui.end_row();
        }
    });
}

fn online(ui: &mut egui::Ui, doc: &mut Doc, lang: &Language) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui.add_enabled_ui(doc.can_undo(), |ui| widgets::button(ui, Some(icons::ARROW_U_UP_LEFT), &lang.tr("Undo my last change"), Look::Secondary, 24.0)).inner.on_hover_text(lang.tr(ONLINE_UNDO)).clicked() {
            changed |= doc.undo().is_some();
        }
    });
    if let Some(s) = doc.sync_state() {
        let mode = match s.mode {
            Some(SyncMode::Online) => lang.tr("Connected to the campaign's server: every change is saved there"),
            Some(SyncMode::Offline) => lang.tr("Offline: changes are kept here and sent when the server can be reached"),
            None => lang.tr("Connecting…"),
        };
        ui.label(mode);
        if s.pending > 0 {
            ui.weak(lang.tr_fmt("{0} changes not saved on the server yet", &[&s.pending]));
        } else if s.mode == Some(SyncMode::Online) {
            ui.weak(lang.tr("All changes are synced."));
        }
        let refused = doc.refused();
        if !refused.is_empty() {
            ui.add_space(4.0);
            ui.colored_label(ui.visuals().error_fg_color, lang.tr("The campaign refused these changes:"));
            for r in &refused {
                ui.label(format!("• {}: {}", r.description, r.reason));
            }
            if widgets::button(ui, None, &lang.tr("Dismiss"), Look::Secondary, 24.0).clicked() {
                doc.dismiss_refused();
            }
        }
    }
    ui.weak(lang.tr("Every change saves itself on the campaign's server. Revert takes one change back (later changes that needed it are dropped); Back to this sets the character to how it was right after that change. Neither loses anything: each is a new change you can take back too."));
    ui.separator();
    let log = doc.log();
    if log.is_empty() {
        ui.weak(lang.tr("No changes yet."));
        return changed;
    }
    let err_id = egui::Id::new("history_revert_error");
    if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    let mut act: Option<Result<String, String>> = None;
    egui::Grid::new("online_history").num_columns(3).striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
        for l in log.iter().take(500) {
            ui.weak(short_time(l.at));
            if l.refused {
                ui.label(RichText::new(&l.text).color(ui.visuals().error_fg_color));
            } else {
                ui.label(&l.text);
            }
            ui.horizontal(|ui| {
                if let Some(v) = l.revert {
                    if widgets::button(ui, None, &lang.tr("Revert"), Look::Ghost, 22.0).on_hover_text(lang.tr("Take this change back")).clicked() {
                        act = Some(doc.revert(v));
                    }
                }
                if let Some(v) = l.version {
                    if widgets::button(ui, None, &lang.tr("Back to this"), Look::Ghost, 22.0).on_hover_text(lang.tr("Set the character to how it was right after this change")).clicked() {
                        act = Some(doc.restore(v));
                    }
                }
            });
            ui.end_row();
        }
    });
    // The server's history goes back to the character's first version.
    ui.add_space(6.0);
    match doc.server_history() {
        None => {
            if widgets::button(ui, Some(icons::CLOCK_COUNTER_CLOCKWISE), &lang.tr("Load the full history from the server"), Look::Secondary, 24.0).clicked() {
                doc.load_history(None);
            }
        }
        Some(page) => {
            ui.label(RichText::new(lang.tr("Full history (from the server)")).strong());
            egui::Grid::new("server_history").num_columns(4).striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                for e in &page.entries {
                    ui.weak(format!("v{}", e.version));
                    ui.weak(short_time(e.at));
                    ui.label(format!("{}: {}", e.author_name, e.text));
                    if widgets::button(ui, None, &lang.tr("Back to this"), Look::Ghost, 22.0).on_hover_text(lang.tr("Set the character to how it was right after this change")).clicked() {
                        act = Some(doc.restore(e.version));
                    }
                    ui.end_row();
                }
            });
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
