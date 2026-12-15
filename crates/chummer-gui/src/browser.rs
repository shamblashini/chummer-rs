//! Data browser: search and read every record in the game data.

use std::sync::Arc;

use chummer_core::data::{self, DataStore};
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use eframe::egui;

use crate::pdf_ui::{self, Status};

pub struct DataBrowser {
    kind: usize,
    search: String,
    selected: Option<usize>,
    doc: Option<Arc<Element>>,
    loaded_kind: Option<usize>,
    error: Option<String>,
}

impl Default for DataBrowser {
    fn default() -> Self {
        Self { kind: 18, search: String::new(), selected: None, doc: None, loaded_kind: None, error: None }
    }
}

impl DataBrowser {
    /// Show record `index` of kind `kind` (an index into
    /// `data::BROWSABLE`), as the Workspace's palette does.
    pub fn show_record(&mut self, store: &DataStore, kind: usize, index: usize) {
        self.kind = kind.min(data::BROWSABLE.len() - 1);
        self.search.clear();
        self.load(store);
        self.selected = Some(index);
    }

    fn load(&mut self, store: &DataStore) {
        let (_, file, _, _) = data::BROWSABLE[self.kind];
        if self.loaded_kind != Some(self.kind) {
            match store.doc(file) {
                Ok(d) => {
                    self.doc = Some(d);
                    self.error = None;
                }
                Err(e) => {
                    self.doc = None;
                    self.error = Some(e.to_string());
                }
            }
            self.loaded_kind = Some(self.kind);
            self.selected = None;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, store: &DataStore, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) {
        let (label, file, container, item) = data::BROWSABLE[self.kind];
        self.load(store);

        let ws = crate::theme::ws(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            crate::combo::Combo::from_id_salt("browser_kind").selected_text(lang.tr(label)).width(200.0).show_ui(ui, |ui| {
                for (i, (l, ..)) in data::BROWSABLE.iter().enumerate() {
                    crate::combo::selectable_value(ui, &mut self.kind, i, lang.tr(l));
                }
            });
            crate::workspace::widgets::text_field(ui, &mut self.search, &lang.tr("Search name, category or source"), 320.0);
            if !self.search.is_empty() && crate::workspace::widgets::button(ui, Some(crate::workspace::icons::X), &lang.tr("Clear"), crate::workspace::widgets::Look::Ghost, 24.0).clicked() {
                self.search.clear();
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        let Some(doc) = self.doc.clone() else { return };
        let _s = crate::trace::span("master index search");
        let recs = data::records(&doc, container, item);
        let needle = self.search.to_lowercase();
        let shown: Vec<(usize, String, String)> = recs
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let name = lang.data_name(file, &r.id(), &r.name());
                let cat = r.category();
                let hay = format!("{} {} {} {}", name, r.name(), cat, r.source()).to_lowercase();
                (needle.is_empty() || hay.contains(&needle)).then_some((i, name, cat))
            })
            .collect();
        drop(_s);
        ui.label(egui::RichText::new(lang.tr_fmt("{0} of {1} records", &[&shown.len(), &recs.len()])).size(11.5).color(ws.muted));
        ui.add_space(2.0);

        // The list and the record side by side, each in a card.
        let gap = 12.0;
        let h = ui.available_height();
        let list_w = (ui.available_width() * 0.4).clamp(280.0, 520.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            crate::workspace::widgets::card_frame(&ws).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.set_width(list_w - 10.0);
                ui.set_height(h - 10.0);
                egui::ScrollArea::vertical().id_salt("browser_list").auto_shrink([false; 2]).show_rows(ui, 24.0, shown.len(), |ui, range| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, name, cat) in &shown[range] {
                        let extra = if cat.is_empty() { String::new() } else { lang.data_name(file, "", cat) };
                        if crate::workspace::dialog::list_row(ui, self.selected == Some(*i), name, &extra, false).clicked() {
                            self.selected = Some(*i);
                        }
                    }
                    });
                });
            });
            crate::workspace::widgets::card_frame(&ws).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(h - 30.0);
                egui::ScrollArea::vertical().id_salt("browser_detail").auto_shrink([false; 2]).show(ui, |ui| ui.vertical(|ui| match self.selected.and_then(|i| recs.get(i)) {
                    Some(r) => {
                        ui.label(egui::RichText::new(lang.data_name(file, &r.id(), &r.name())).font(crate::workspace::widgets::bold(16.0)).color(ws.text));
                        pdf_ui::source_link(ui, pdfs, lang, SourceRef::of(r.el()), &crate::knowledge_ui::Find::record(file, &r.id(), &r.name()), status);
                        ui.add_space(6.0);
                        record_fields(ui, r.el(), 0);
                    }
                    None => {
                        crate::workspace::widgets::empty_state(ui, crate::workspace::icons::CURSOR_CLICK, &lang.tr("Nothing selected"), &lang.tr("Select a record on the left to see its details."));
                    }
                }));
            });
        });
    }
}

/// Show a record's fields as a nested key/value grid: readable field
/// names, Yes/No for booleans, and a list (one name over its values) for
/// repeated children such as `<specs><spec>…`.
pub fn record_fields(ui: &mut egui::Ui, el: &Element, depth: usize) {
    let ws = crate::theme::ws(ui);
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        for c in el.elements() {
            if depth == 0 && matches!(c.name.as_str(), "id" | "name" | "source" | "page") {
                continue;
            }
            ui.label(egui::RichText::new(crate::workspace::widgets::humanize(&c.name)).size(12.0).color(ws.muted));
            let kids: Vec<&Element> = c.elements().collect();
            let leaves = !kids.is_empty() && kids.iter().all(|k| k.elements().next().is_none()) && kids.iter().all(|k| k.name == kids[0].name);
            if leaves {
                // <specs><spec>A</spec><spec>B</spec></specs>: the values.
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for k in kids {
                        ui.label(value_text(k));
                    }
                });
            } else if !kids.is_empty() {
                ui.vertical(|ui| record_fields(ui, c, depth + 1));
            } else {
                ui.label(value_text(c));
            }
            ui.end_row();
        }
    });
}

/// A leaf's value: Yes / No for booleans, ✓ for an empty flag.
fn value_text(c: &Element) -> String {
    let mut t = c.text();
    match t.trim() {
        "True" | "true" => t = "Yes".into(),
        "False" | "false" => t = "No".into(),
        _ => {}
    }
    for (k, v) in &c.attrs {
        t.push_str(&format!("  [{k}={v}]"));
    }
    if t.is_empty() {
        t = "✓".into();
    }
    t
}
