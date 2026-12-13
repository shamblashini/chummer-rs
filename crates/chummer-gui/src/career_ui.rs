//! Career-mode actions shown above the karma and nuyen log: Edge spent
//! and regained, burning Edge and street cred, and magical group
//! membership. The rules are in `chummer_core::career::actions`.

use chummer_core::calc;
use chummer_core::career;
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use eframe::egui::{self, RichText};

use crate::doc::Doc;

/// Draw the row. Returns true if the character changed.
pub fn actions_ui(ui: &mut egui::Ui, ch: &mut Doc, engine: &Engine, lang: &Language) -> bool {
    let msg_id = egui::Id::new("career_actions_msg");
    let confirm_id = egui::Id::new("career_burn_edge_confirm");
    let mut result: Option<Command> = None;
    let rules = career::CareerRules::for_character(engine, ch).rules;
    let edge = calc::attribute_values(ch, "EDG", &rules);
    let used = ch.doc.get_i32("edgeused").unwrap_or(0);
    use crate::workspace::{icons, widgets};
    let ws = crate::theme::ws(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(lang.tr("Edge")).size(12.0).color(ws.muted));
        ui.label(widgets::mono(format!("{}/{}", (edge.total - used).max(0), edge.total), 13.0, ws.accent));
        if ui.add_enabled_ui(used < edge.total, |ui| widgets::icon_button(ui, icons::MINUS, 24.0)).inner.on_hover_text(lang.tr("Spend Edge")).clicked() {
            result = Some(Command::SpendEdge);
        }
        if ui.add_enabled_ui(used > 0, |ui| widgets::icon_button(ui, icons::PLUS, 24.0)).inner.on_hover_text(lang.tr("Regain Edge")).clicked() {
            result = Some(Command::RegainEdge);
        }
        let confirming = ui.data(|d| d.get_temp::<bool>(confirm_id)).unwrap_or(false);
        if confirming {
            ui.label(RichText::new(lang.tr("Burn a point of Edge for good?")).size(12.0).color(ws.warning));
            if widgets::button(ui, Some(icons::FIRE), &lang.tr("Burn it"), widgets::Look::Primary, 24.0).clicked() {
                result = Some(Command::BurnEdge);
                ui.data_mut(|d| d.insert_temp(confirm_id, false));
            }
            if widgets::button(ui, None, &lang.tr("Cancel"), widgets::Look::Ghost, 24.0).clicked() {
                ui.data_mut(|d| d.insert_temp(confirm_id, false));
            }
        } else if ui.add_enabled_ui(edge.value > 0, |ui| widgets::button(ui, Some(icons::FIRE), &lang.tr("Burn a point of Edge"), widgets::Look::Secondary, 24.0)).inner.clicked() {
            ui.data_mut(|d| d.insert_temp(confirm_id, true));
        }
        ui.add_space(8.0);
        let rep = career::reputation_for(engine, ch);
        let r = ui.add_enabled_ui(rep.street_cred >= 2, |ui| widgets::button(ui, Some(icons::FIRE), &lang.tr("Burn Street Cred"), widgets::Look::Secondary, 24.0)).inner;
        if r.on_hover_text(lang.tr_fmt("Burnt Street Cred: {0}", &[&rep.burnt_street_cred])).on_disabled_hover_text(lang.tr("Needs at least 2 Street Cred")).clicked() {
            result = Some(Command::BurnStreetCred);
        }
        if ch.mag_enabled() || ch.res_enabled() {
            ui.add_space(8.0);
            let member = ch.flag("groupmember");
            let cost = career::group_karma_cost(engine, ch, !member);
            let mut on = member;
            let label = if cost > 0 { format!("{} ({})", lang.tr("Join Group"), lang.tr_fmt("{0} karma", &[&cost])) } else { lang.tr("Join Group") };
            if widgets::check(ui, &mut on, &label).changed() {
                result = Some(Command::SetGroupMember { member: on });
            }
        }
    });
    let changed = match result.map(|c| ch.apply(c)) {
        Some(Ok(_)) => {
            ui.data_mut(|d| d.remove::<String>(msg_id));
            true
        }
        Some(Err(e)) => {
            ui.data_mut(|d| d.insert_temp(msg_id, e.to_string()));
            false
        }
        None => false,
    };
    if let Some(msg) = ui.data(|d| d.get_temp::<String>(msg_id)) {
        ui.colored_label(ui.visuals().error_fg_color, msg);
    }
    changed
}
