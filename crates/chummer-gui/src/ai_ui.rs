//! Chummer's "Advanced Programs" tab: an A.I.'s programs and Advanced
//! Programs. Programs are added through the item selection dialog (kind
//! `aiprogram`); this lists them with their costs and lets the player
//! remove the ones they bought.

use chummer_core::career;
use chummer_core::character::Character;
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::items::aiprogram;
use chummer_core::lang::Language;
use chummer_core::play::matrix;
use eframe::egui::{self, RichText};

use crate::pdf_ui::Status;
use crate::theme;
use crate::workspace::{icons, widgets};

/// The program list with its summary. Returns whether the character
/// changed.
pub fn tab(ui: &mut egui::Ui, ch: &mut crate::doc::Doc, engine: &Engine, lang: &Language, status: &mut Status) -> bool {
    let ws = theme::ws(ui);
    let mut changed = false;
    let facts = if ch.created {
        vec![
            lang.tr_fmt("New program: {0} karma", &[&career::ai_program_karma_cost(engine, ch, false)]),
            lang.tr_fmt("New Advanced Program: {0} karma", &[&career::ai_program_karma_cost(engine, ch, true)]),
        ]
    } else {
        let rules = engine.rules_for(ch);
        let c = aiprogram::counts(ch);
        vec![
            lang.tr_fmt("Free programs used: {0} / {1}", &[&c.normal, &c.normal_limit]),
            lang.tr_fmt("Free Advanced Programs used: {0} / {1}", &[&c.advanced, &c.advanced_limit]),
            lang.tr_fmt("Programs cost {0} karma", &[&aiprogram::creation_karma(ch, &rules)]),
        ]
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.spacing_mut().interact_size.y = 16.0;
        ui.spacing_mut().item_spacing.y = 2.0;
        for f in facts {
            ui.add(egui::Label::new(RichText::new(f).size(12.0).color(ws.muted)).extend());
        }
    });
    let programs: Vec<_> = ch.items("aiprograms", "aiprogram").into_iter().cloned().collect();
    if programs.is_empty() {
        widgets::empty_state(ui, icons::TRAY, &lang.tr_fmt("No {0} yet", &[&lang.tr("Programs").to_lowercase()]), &lang.tr("The Add button above opens the catalog beside the page."));
        return false;
    }
    let mut remove: Option<String> = None;
    widgets::table_frame(&ws).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let widths = widgets::table_columns(ui, &[0.0, 72.0, 92.0, 80.0, 24.0]);
        let caps = lang.tr_all(["Name", "Advanced", "Requires", "Source"]);
        let caps = [&caps[0], &caps[1], &caps[2], &caps[3], ""];
        widgets::table_header(ui, &caps, &widths);
        for p in &programs {
            let id = p.get("sourceid");
            let mut name = lang.data_name("programs.xml", &id, &p.get("name"));
            let extra = p.get("extra");
            if !extra.is_empty() {
                name = format!("{name} ({extra})");
            }
            let can_delete = p.get_bool("candelete").unwrap_or(true);
            let req = p.get("requiresprogram");
            let guid = p.get("guid");
            let cells = [
                // Chummer greys out programs granted by an improvement.
                (name, 12.5, if can_delete { ws.text } else { ws.muted }),
                (if aiprogram::is_advanced(p) { lang.tr("yes") } else { "—".into() }, 12.0, ws.muted),
                (if req.is_empty() { "—".into() } else { req }, 12.0, ws.muted),
                (format!("{} {}", p.get("source"), p.get("page")), 12.0, ws.muted),
            ];
            widgets::table_row(ui, ("ai_program", &guid), false, 30.0, |ui| {
                for ((text, size, ink), w) in cells.into_iter().zip(&widths) {
                    widgets::cell(ui, *w, 30.0, |ui| ui.add(egui::Label::new(RichText::new(text).size(size).color(ink)).truncate()));
                }
                widgets::cell(ui, widths[4], 30.0, |ui| {
                    if can_delete && widgets::icon_button(ui, icons::TRASH, 22.0).on_hover_text(lang.tr("Delete")).clicked() {
                        remove = Some(guid.clone());
                    }
                });
            });
        }
        ui.add_space(4.0);
    });
    if let Some(g) = remove {
        changed = ch.run(Command::RemoveAiProgram { guid: g }, status).is_some();
    }
    changed
}

/// Condition monitor headings (`PhysicalCMLabelText`, `StunCMLabelText`):
/// an A.I. has a Core track unless it lives in a vehicle, and a Matrix
/// track in its home node.
pub fn cm_labels(ch: &Character, lang: &Language) -> (String, String) {
    if !ch.is_ai() {
        return (lang.tr("Physical"), lang.tr("Stun"));
    }
    let key = |k: &str| lang.s(k).trim_end_matches(':').to_owned();
    let home = matrix::home_node(ch);
    let physical = if home.is_some_and(|h| h.name == "vehicle") { lang.tr("Physical") } else { key("Label_OtherCoreCM") };
    let stun = if home.is_some() { key("Label_OtherMatrixCM") } else { String::new() };
    (physical, stun)
}
