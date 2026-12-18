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

/// Show a record's fields: its plain values in a two-column grid
/// (readable names, Yes/No for booleans), then each group under its
/// name, a list (`<gears><gear>…`, `<mods><name>…`) one entry per line
/// ("Sensor Array · Rating 1").
pub fn record_fields(ui: &mut egui::Ui, el: &Element, depth: usize) {
    let ws = crate::theme::ws(ui);
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    let skip = |c: &Element| depth == 0 && matches!(c.name.as_str(), "id" | "name" | "source" | "page");
    let leaves: Vec<&Element> = el.elements().filter(|c| c.elements().next().is_none() && !skip(c)).collect();
    if !leaves.is_empty() {
        egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing([16.0, 4.0]).min_row_height(16.0).show(ui, |ui| {
            for c in leaves {
                ui.add(egui::Label::new(egui::RichText::new(field_label(&c.name)).size(12.0).color(ws.muted)).extend());
                ui.add(egui::Label::new(egui::RichText::new(value_text(c)).size(12.5).color(ws.text)).wrap());
                ui.end_row();
            }
        });
    }
    for c in el.elements().filter(|c| c.elements().next().is_some() && !skip(c)) {
        ui.add_space(4.0);
        ui.label(crate::workspace::widgets::overline(&field_label(&c.name), &ws));
        let kids: Vec<&Element> = c.elements().collect();
        let list = kids.iter().all(|k| k.name == kids[0].name) || kids.iter().all(|k| k.elements().next().is_none());
        ui.indent(ui.next_auto_id(), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if list {
                for k in kids {
                    ui.add(egui::Label::new(egui::RichText::new(entry_line(k)).size(12.5).color(ws.text)).wrap());
                }
            } else {
                record_fields(ui, c, depth + 1);
            }
        });
    }
}

/// One entry of a list on a line: its name (or value), then its other
/// values ("Grenade: Flash-Pak · Qty 200"); nested groups in brackets.
pub fn entry_line(e: &Element) -> String {
    if e.elements().next().is_none() {
        let v = value_text(e);
        return if matches!(e.name.as_str(), "name" | "spec" | "category") || e.name.ends_with("name") { v } else { format!("{} {v}", field_label(&e.name)) };
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(n) = e.child_text("name") {
        parts.push(n);
    }
    // A weapon mount reads best as its values: "Standard · Fixed · Remote".
    if e.name == "weaponmount" {
        let mut v: Vec<String> = ["size", "flexibility", "control", "visibility"].iter().filter_map(|k| e.child_text(k)).collect();
        if let Some(w) = e.child_text("allowedweapons") {
            v.push(format!("{} {w}", field_label("allowedweapons")));
        }
        return v.join("  ·  ");
    }
    for c in e.elements().filter(|c| c.name != "name") {
        if c.elements().next().is_none() {
            parts.push(format!("{} {}", field_label(&c.name), value_text(c)));
        } else {
            let inner: Vec<String> = c.elements().map(entry_line).collect();
            parts.push(format!("{}: {}", field_label(&c.name), inner.join(", ")));
        }
    }
    parts.join("  ·  ")
}

/// A data field's name for people: Chummer's tags ("modslots",
/// "maxrating") spelled out, others with spaces and a capital.
pub fn field_label(tag: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("accel", "Acceleration"),
        ("avail", "Availability"),
        ("modslots", "Mod slots"),
        ("maxrating", "Max rating"),
        ("minrating", "Min rating"),
        ("ratinglabel", "Rating label"),
        ("costfor", "Cost for"),
        ("weaponmounts", "Weapon mounts"),
        ("weaponmount", "Weapon mount"),
        ("allowedweapons", "Allowed weapons"),
        ("allowgear", "Takes gear"),
        ("addweapon", "Comes with weapon"),
        ("armorcapacity", "Armor capacity"),
        ("devicerating", "Device rating"),
        ("ess", "Essence"),
        ("rc", "Recoil comp."),
        ("ap", "AP"),
        ("dv", "DV"),
        ("useskill", "Skill"),
        ("ammocategory", "Ammo category"),
        ("hide", "Hidden"),
        ("qty", "Qty"),
        ("weaponmountcategories", "Takes weapons"),
        ("freecost", "Free cost"),
        ("included", "Included"),
        ("allowsubsystems", "Takes subsystems"),
        ("bonus", "Bonus"),
        ("wirelessbonus", "Wireless bonus"),
        ("required", "Requires"),
        ("forbidden", "Not with"),
    ];
    if let Some((_, n)) = NAMES.iter().find(|(t, _)| t.eq_ignore_ascii_case(tag)) {
        return (*n).to_owned();
    }
    // Chummer's tags are words run together ("addtoparentess"): split
    // them where every piece is a known word.
    let spaced = if tag.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) { split_words(tag).unwrap_or_else(|| tag.to_owned()) } else { crate::workspace::widgets::humanize(tag) };
    let mut c = spaced.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A run-together lower-case tag as words ("addtoparentess" is "add to
/// parent essence"), in as few known words as possible; `None` when some
/// part is no known word.
fn split_words(tag: &str) -> Option<String> {
    // Words of the data's tags, and how a short one reads.
    const WORDS: &[(&str, &str)] = &[
        ("add", "add"), ("added", "added"), ("addon", "add-on"), ("to", "to"), ("parent", "parent"), ("ess", "essence"), ("essence", "essence"), ("capacity", "capacity"),
        ("cost", "cost"), ("rating", "rating"), ("max", "max"), ("min", "min"), ("mod", "mod"), ("mods", "mods"), ("slots", "slots"), ("slot", "slot"), ("weapon", "weapon"),
        ("weapons", "weapons"), ("mount", "mount"), ("mounts", "mounts"), ("allow", "allow"), ("allowed", "allowed"), ("gear", "gear"), ("category", "category"),
        ("categories", "categories"), ("sub", "sub"), ("systems", "systems"), ("system", "system"), ("armor", "armor"), ("bonus", "bonus"), ("wireless", "wireless"),
        ("limit", "limit"), ("limb", "limb"), ("count", "count"), ("inherit", "inherit"), ("attributes", "attributes"), ("attribute", "attribute"), ("required", "required"),
        ("forbidden", "forbidden"), ("source", "source"), ("for", "for"), ("ammo", "ammo"), ("damage", "damage"), ("accuracy", "accuracy"), ("mode", "mode"), ("modes", "modes"),
        ("reach", "reach"), ("conceal", "conceal"), ("range", "range"), ("spec", "specialization"), ("skill", "skill"), ("use", "use"), ("extra", "extra"),
        ("multiplier", "multiplier"), ("additive", "additive"), ("multiplicative", "multiplicative"), ("discount", "discount"), ("grade", "grade"), ("grades", "grades"),
        ("force", "force"), ("forced", "forced"), ("plugs", "plugs"), ("into", "into"), ("modular", "modular"), ("blocks", "blocks"), ("has", "has"), ("device", "device"),
        ("attack", "attack"), ("sleaze", "sleaze"), ("data", "data"), ("processing", "processing"), ("firewall", "firewall"), ("program", "program"), ("programs", "programs"),
        ("handling", "handling"), ("speed", "speed"), ("accel", "acceleration"), ("body", "body"), ("pilot", "pilot"), ("sensor", "sensor"), ("seats", "seats"),
        ("power", "power"), ("points", "points"), ("per", "per"), ("level", "level"), ("levels", "levels"), ("karma", "karma"), ("type", "type"), ("duration", "duration"),
        ("target", "target"), ("free", "free"), ("rc", "RC"), ("group", "group"), ("deploy", "deploy"), ("deployable", "deployable"), ("can", "can"), ("is", "is"),
        ("prototype", "prototype"), ("transhuman", "transhuman"), ("weight", "weight"), ("pair", "pair"), ("include", "include"), ("suite", "suite"), ("unique", "unique"),
        ("select", "select"), ("text", "text"), ("accessory", "accessory"), ("accessories", "accessories"), ("alternate", "alternate"), ("size", "size"),
        ("require", "require"), ("requires", "requires"), ("slots", "slots"), ("replace", "replace"), ("multiply", "multiply"), ("firing", "firing"), ("fire", "fire"),
        ("full", "full"), ("burst", "burst"), ("suppressive", "suppressive"), ("details", "details"), ("lifestyle", "lifestyle"), ("quality", "quality"),
        ("qualities", "qualities"), ("comforts", "comforts"), ("security", "security"), ("area", "area"), ("months", "months"), ("roommates", "roommates"),
        ("percentage", "percentage"), ("base", "base"), ("off", "off"), ("road", "road"), ("walk", "walk"), ("run", "run"), ("sprint", "sprint"), ("contains", "contains"),
        ("cyberware", "cyberware"), ("bioware", "bioware"), ("geneware", "geneware"), ("drone", "drone"), ("optional", "optional"), ("vehicle", "vehicle"),
        ("vehicles", "vehicles"), ("powertrain", "powertrain"), ("protection", "protection"), ("electromagnetic", "electromagnetic"), ("cosmetic", "cosmetic"),
        ("smartlink", "smartlink"), ("modify", "modify"), ("increment", "increment"), ("cm", "CM"), ("filled", "filled"), ("matrix", "matrix"), ("physical", "physical"),
        ("stun", "stun"), ("condition", "condition"), ("monitor", "monitor"), ("overclocked", "overclocked"), ("equipped", "equipped"), ("active", "active"),
        ("home", "home"), ("node", "node"), ("rename", "rename"), ("bonded", "bonded"), ("dice", "dice"), ("lp", "LP"), ("bp", "BP"), ("dv", "DV"), ("fv", "FV"),
        ("ap", "AP"), ("label", "label"), ("location", "location"), ("locations", "locations"), ("value", "value"), ("custom", "custom"), ("name", "name"),
        ("id", "ID"), ("action", "action"), ("descriptors", "descriptors"), ("spell", "spell"), ("augmented", "augmented"), ("aug", "augmented"), ("applied", "applied"),
        ("apply", "apply"), ("on", "on"), ("in", "in"), ("of", "of"), ("with", "with"), ("double", "double"), ("career", "career"), ("first", "first"),
        ("stack", "stack"), ("stacked", "stacked"), ("integrated", "integrated"), ("under", "under"), ("barrel", "barrel"), ("underbarrel", "underbarrel"),
        ("markup", "markup"), ("discounted", "discounted"), ("total", "total"), ("special", "special"), ("contribute", "contribute"), ("visibility", "visibility"),
        ("flexibility", "flexibility"), ("control", "control"), ("vectors", "vectors"), ("crash", "crash"), ("unarmed", "unarmed"), ("override", "override"),
    ];
    let n = tag.len();
    // best[i]: the fewest words for tag[..i], and where the last starts.
    let mut best: Vec<Option<(usize, usize, &str)>> = vec![None; n + 1];
    best[0] = Some((0, 0, ""));
    for i in 0..n {
        let Some((k, _, _)) = best[i] else { continue };
        for (w, shown) in WORDS {
            if tag[i..].starts_with(w) {
                let j = i + w.len();
                if best[j].is_none_or(|(kj, _, _)| k + 1 < kj) {
                    best[j] = Some((k + 1, i, shown));
                }
            }
        }
    }
    best[n]?;
    let mut words = Vec::new();
    let mut j = n;
    while j > 0 {
        let (_, i, shown) = best[j]?;
        words.push(shown);
        j = i;
    }
    words.reverse();
    Some(words.join(" "))
}

/// A leaf's value: Yes / No for booleans, ✓ for an empty flag.
fn value_text(c: &Element) -> String {
    let mut t = c.text();
    match t.trim() {
        "True" | "true" => t = "Yes".into(),
        "False" | "false" => t = "No".into(),
        _ => {}
    }
    if t.is_empty() {
        t = "✓".into();
    }
    t
}

#[cfg(test)]
mod label_tests {
    use super::field_label;

    #[test]
    fn run_together_tags_are_split() {
        for (tag, want) in [
            ("addtoparentess", "Add to parent essence"),
            ("plugsintomodularmount", "Plugs into modular mount"),
            ("extraessmultiplicativemultiplier", "Extra essence multiplicative multiplier"),
            ("limbslotcount", "Limb slot count"),
            ("offroadspeed", "Off road speed"),
            ("modslots", "Mod slots"),
            ("zzqx", "Zzqx"),
        ] {
            assert_eq!(field_label(tag), want);
        }
    }
}
