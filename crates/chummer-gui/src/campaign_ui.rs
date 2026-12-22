//! The GM screen's forms: quick-add (character files, critters, PACKS kit
//! NPCs), copies, GM awards, quick damage and dice rolls. `gm_screen`
//! lays them out; this file draws them and turns them into campaign
//! changes or commands.

use chummer_core::campaign::damage::{self, Attack, Defender, Tracks};
use chummer_core::career::ManualExpense;
use chummer_core::command::Command;
use chummer_core::dice::{self, Rng};
use chummer_core::engine::Engine;
use chummer_core::gm::packs;
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

/// Character files picked and loaded on another thread.
pub type Picked = Vec<(std::path::PathBuf, Result<chummer_core::character::Character, String>)>;

/// Pick character files and load them (on another thread); the answer
/// comes from [`picked_characters`] with the same `link`.
pub fn pick_characters(ctx: &egui::Context, link: bool) {
    crate::bg::dialog(ctx, format!("dialog:gm-add:{link}"), || -> Picked {
        let files = rfd::FileDialog::new().add_filter("Character", &["chumrs", "chum5", "chum5lz"]).add_filter("All files", &["*"]).pick_files().unwrap_or_default();
        files.into_iter().map(|p| {
            let ch = chummer_core::character::Character::load(&p).map_err(|e| e.to_string());
            (p, ch)
        }).collect()
    });
}

/// The files picked with [`pick_characters`], once there.
pub fn picked_characters(link: bool) -> Picked {
    crate::bg::take::<Picked>(&format!("dialog:gm-add:{link}")).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// NPC from a PACKS kit
// ---------------------------------------------------------------------------

pub struct KitForm {
    /// `packs.xml` with custom kits.
    doc: Element,
    category: String,
    kit: Option<(String, String)>,
    metatype: String,
    name: String,
    count: u32,
    error: Option<String>,
}

#[cfg(test)]
impl KitForm {
    /// Picks the first kit of the shown category (for screenshots).
    pub fn pick_first(&mut self) {
        let kits = packs::kits(&self.doc);
        self.kit = kits.into_iter().find(|(_, c)| *c == self.category || self.category.is_empty());
    }
}

/// What the kit window asks for.
pub struct KitRequest {
    pub kit_xml: String,
    pub metatype: String,
    pub name: String,
    pub count: u32,
}

impl KitForm {
    pub fn new(engine: &Engine) -> KitForm {
        KitForm {
            doc: packs::load(&engine.store, packs::packs_dir().as_deref()),
            category: String::new(),
            kit: None,
            metatype: "Human".into(),
            name: String::new(),
            count: 1,
            error: None,
        }
    }

    pub fn fail(&mut self, e: String) {
        self.error = Some(e);
    }

    /// Draw the window. `Some(None)` closes it; `Some(Some(r))` asks for
    /// NPCs.
    pub fn window(&mut self, ctx: &egui::Context, engine: &Engine, lang: &Language) -> Option<Option<KitRequest>> {
        let mut out = None;
        let mut open = true;
        let kits = packs::kits(&self.doc);
        let cats: Vec<String> = packs::categories(&self.doc).into_iter().filter(|c| kits.iter().any(|(_, k)| k == c)).collect();
        if !cats.contains(&self.category) {
            self.category = cats.first().cloned().unwrap_or_default();
        }
        use crate::workspace::{controls, dialog, icons, widgets};
        dialog::window(ctx, "gm_kit_npc", &lang.tr("Add NPCs from a PACKS kit"), &mut open, egui::vec2(720.0, 520.0), true, |ui| {
            let ws = crate::theme::ws(ui);
            let picked = self.kit.as_ref().map(|k| k.0.clone());
            // Name first: what the NPCs are called (the kit's name when empty).
            controls::toolbar(ui, |ui| {
                // Right to left: the count, then the name takes what is left.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut count = self.count as i32;
                    widgets::num_stepper(ui, "gm_kit_count", &mut count, 1, 20, &lang.tr("Fewer"), &lang.tr("More"));
                    self.count = count.clamp(1, 20) as u32;
                    ui.label(RichText::new(lang.tr("Count")).size(12.0).color(ws.muted));
                    let w = ui.available_width() - 16.0;
                    let hint = picked.clone().unwrap_or_else(|| lang.tr("Name of the NPCs"));
                    widgets::text_field(ui, &mut self.name, &hint, w);
                });
            });
            ui.add_space(controls::GAP);
            controls::toolbar(ui, |ui| {
                let half = ((ui.available_width() - controls::GAP) / 2.0).floor();
                crate::combo::Combo::from_id_salt("gm_kit_cat").selected_text(self.category.clone()).width(half).show_ui(ui, |ui| {
                    for c in &cats {
                        if crate::combo::selectable_label(ui, *c == self.category, c).clicked() {
                            self.category = c.clone();
                            self.kit = None;
                        }
                    }
                });
                crate::combo::Combo::from_id_salt("gm_kit_metatype").selected_text(self.metatype.clone()).width(half).show_ui(ui, |ui| {
                    for h in chummer_core::chargen::karma_metatypes(&engine.store) {
                        crate::combo::selectable_value(ui, &mut self.metatype, h.metatype.clone(), h.metatype);
                    }
                });
            });
            ui.add_space(controls::GAP * 1.5);
            let footer = 40.0 + if self.error.is_some() { 20.0 } else { 0.0 };
            let height = (ui.available_height() - footer).max(160.0);
            let kit_now = self.kit.as_ref().and_then(|(n, c)| packs::find_kit(&self.doc, n, c));
            let mut pick = None;
            controls::fold_picker(
                ui,
                "gm_kit_fold",
                height,
                picked.as_deref(),
                220.0,
                |ui| {
                    for (n, c) in kits.iter().filter(|(_, c)| *c == self.category) {
                        let sel = picked.as_deref() == Some(n.as_str());
                        if widgets::nav_item(ui, sel, icons::PACKAGE, n, None).clicked() {
                            pick = Some((n.clone(), c.clone()));
                        }
                    }
                    pick.is_some()
                },
                |ui| match kit_now {
                    None => {
                        ui.add_space(8.0);
                        dialog::note(ui, lang.tr("Choose a kit on the left: its contents show here."));
                    }
                    Some(kit) => {
                        let sections: Vec<(String, Vec<String>)> = packs::contents(kit).into_iter().map(|(h, l)| (lang.tr(h), l)).collect();
                        egui::ScrollArea::vertical().id_salt("gm_kit_contents").auto_shrink(false).show(ui, |ui| controls::flow_sections(ui, &sections, 190.0));
                    }
                },
            );
            if let Some(k) = pick {
                self.kit = Some(k);
            }
            if let Some(e) = &self.error {
                dialog::warning(ui, e.clone());
            }
            ui.add_space(controls::GAP);
            ui.horizontal(|ui| {
                let kit = self.kit.as_ref().and_then(|(n, c)| packs::find_kit(&self.doc, n, c));
                let n = self.count.max(1);
                let label = if n == 1 { lang.tr("Add") } else { lang.tr_fmt("Add {0}", &[&n]) };
                if ui.add_enabled_ui(kit.is_some(), |ui| widgets::button(ui, Some(icons::PLUS), &label, widgets::Look::Primary, controls::H)).inner.clicked() {
                    let kit = kit.expect("enabled");
                    let name = if self.name.trim().is_empty() { self.kit.as_ref().map(|k| k.0.clone()).unwrap_or_default() } else { self.name.trim().to_owned() };
                    out = Some(Some(KitRequest { kit_xml: kit.to_xml_string(), metatype: self.metatype.clone(), name, count: self.count }));
                }
                if widgets::button(ui, None, &lang.tr("Cancel"), widgets::Look::Secondary, controls::H).clicked() {
                    out = Some(None);
                }
            });
        });
        if !open {
            out = Some(None);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// GM awards
// ---------------------------------------------------------------------------

/// "GM gave you 100 karma: note".
pub struct AwardForm {
    pub karma: bool,
    pub amount: f64,
    pub note: String,
}

impl Default for AwardForm {
    fn default() -> Self {
        AwardForm { karma: true, amount: 5.0, note: String::new() }
    }
}

impl AwardForm {
    /// The command that gives (`gain`) or takes the amount: a karma or
    /// nuyen expense entry with the reason.
    pub fn command(&self, gain: bool) -> Command {
        Command::ManualExpense { karma: self.karma, gain, expense: ManualExpense { amount: self.amount, reason: self.note.trim().to_owned(), ..Default::default() } }
    }
}

// ---------------------------------------------------------------------------
// Quick damage
// ---------------------------------------------------------------------------

pub struct DamageForm {
    pub code: String,
    pub soak_roll: bool,
}

impl Default for DamageForm {
    fn default() -> Self {
        DamageForm { code: "6P".into(), soak_roll: true }
    }
}

/// What a damage entry did.
pub struct DamageResult {
    pub physical_filled: i32,
    pub stun_filled: i32,
    /// For the feed: "took 8P AP-2: soaked 3 (14 dice), 5 Stun".
    pub text: String,
    /// The soak roll, when rolled: the pool and the dice.
    pub soak: Option<(u32, dice::Roll)>,
}

impl DamageForm {
}

/// Resolve an attack against a defender and its tracks: soak (rolled or
/// not), conversion to Stun, overflow.
pub fn resolve(rng: &mut Rng, a: Attack, d: Defender, t: Tracks, roll_soak: bool) -> DamageResult {
    let inc = damage::incoming(a, d);
    let (hits, soak, roll) = if roll_soak {
        let pool = inc.soak_pool.max(0) as u32;
        let r = dice::roll(rng, pool, false, None);
        (r.hits, format!(", soaked {} of {} dice", r.hits, inc.soak_pool), Some((pool, r)))
    } else {
        (0, String::new(), None)
    };
    let boxes = damage::after_soak(inc, hits);
    let (p, s) = damage::apply(t, boxes, inc.physical);
    let kind = if inc.physical { "Physical" } else { "Stun" };
    let ap = if a.ap != 0 { format!(" AP{:+}", a.ap) } else { String::new() };
    let conv = if inc.converted { ", Stun (DV below armor)" } else { "" };
    let result = if boxes == 0 { "no damage".to_owned() } else { format!("{boxes} {kind}") };
    DamageResult { physical_filled: p, stun_filled: s, text: format!("took {}{}{ap}{conv}{soak}: {result}", a.dv, if a.physical { "P" } else { "S" }), soak: roll }
}

/// Damage to a character: soaked with its Body (an A.I.'s home node)
/// and armor, onto its condition monitors. Returns the tracks before and
/// what happened.
pub fn damage_character(rng: &mut Rng, a: Attack, ch: &chummer_core::character::Character, sheet: &chummer_core::calc::Sheet, roll_soak: bool) -> (Tracks, DamageResult) {
    let d = chummer_core::roll_targets::defender(ch, sheet);
    let t = tracks(ch, sheet);
    let r = resolve(rng, a, d, t, roll_soak);
    (t, r)
}

/// The commands that put `boxes` of damage on a character's condition
/// monitors (the damage a soak roll left).
pub fn boxes_commands(ch: &chummer_core::character::Character, sheet: &chummer_core::calc::Sheet, boxes: i32, physical: bool) -> Vec<Command> {
    let t = tracks(ch, sheet);
    let (physical_filled, stun_filled) = damage::apply(t, boxes, physical);
    damage_commands(&t, &DamageResult { physical_filled, stun_filled, text: String::new(), soak: None })
}

/// A character's condition monitors as they are.
fn tracks(ch: &chummer_core::character::Character, sheet: &chummer_core::calc::Sheet) -> Tracks {
    Tracks {
        physical: sheet.physical_cm,
        stun: sheet.stun_cm,
        overflow: sheet.cm_overflow,
        physical_filled: chummer_core::play::ai::physical_filled(ch),
        stun_filled: chummer_core::play::ai::stun_filled(ch),
    }
}

/// The commands that put a damage result on the condition monitors.
pub fn damage_commands(before: &Tracks, r: &DamageResult) -> Vec<Command> {
    let mut out = Vec::new();
    if r.physical_filled != before.physical_filled {
        out.push(Command::SetPhysicalDamage { filled: r.physical_filled });
    }
    if r.stun_filled != before.stun_filled {
        out.push(Command::SetStunDamage { filled: r.stun_filled });
    }
    out
}

/// "With the specialization X", the tooltip of a weapon pool it adds to.
pub fn spec_tip(lang: &Language, spec: &str) -> String {
    lang.tr_fmt("With the specialization {0}", &[&spec])
}

/// The label of a weapon roll: the weapon, and the specialization that
/// adds to it when that is not just the weapon's name.
pub fn weapon_roll_label(name: &str, spec: Option<&str>) -> String {
    match spec {
        Some(s) if s != name => format!("{name} ({s})"),
        _ => name.to_owned(),
    }
}

/// The roll log line of a roll.
pub fn roll_line(lang: &Language, who: &str, label: &str, pool: i32, r: &dice::Roll) -> String {
    let glitch = match r.glitch {
        dice::Glitch::None => String::new(),
        dice::Glitch::Glitch => format!(", {}", lang.tr("Glitch").to_lowercase()),
        dice::Glitch::Critical => format!(", {}", lang.tr("Critical glitch").to_lowercase()),
    };
    let dice: Vec<String> = r.dice.iter().map(u8::to_string).collect();
    format!("{who}: {label} {pool}d6 → {}{glitch}  [{}]", crate::workspace::widgets::count(lang, i64::from(r.hits), "{0} hit", "{0} hits"), dice.join(" "))
}

// ---------------------------------------------------------------------------
// Dice pools at the table
// ---------------------------------------------------------------------------

/// A dice pool to roll at the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    /// Translated.
    pub label: String,
    pub pool: i32,
    /// The pool with a specialization, for skills that have one.
    pub spec: Option<i32>,
}

/// The pools rolled most at the table (the GM screen's card, the
/// Workspace's Play screen): Defense (REA + INT, wound modifier
/// included), Damage Resistance (Body + armor), Composure, Judge
/// Intentions, then the `skills` active skills with the biggest pools.
pub fn quick_pools(ch: &chummer_core::character::Character, sheet: &chummer_core::calc::Sheet, lang: &Language, skills: usize) -> Vec<Pool> {
    // (The one list of everything to roll; a specialisation shows on its
    // skill's tile.)
    let mut out: Vec<Pool> = Vec::new();
    for t in chummer_core::roll_targets::quick(ch, sheet, skills) {
        match t.key.strip_prefix("skill:") {
            Some(k) if k.contains('/') => {
                if let Some(p) = out.last_mut() {
                    p.spec = Some(t.pool);
                }
            }
            Some(name) => out.push(Pool { label: lang.data_name("skills.xml", "", name), pool: t.pool, spec: None }),
            None => out.push(Pool { label: lang.tr(&t.label), pool: t.pool, spec: None }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_pools_lead_with_defense_and_soak() {
        let Ok(engine) = Engine::load() else { return };
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
        let ch = chummer_core::character::Character::load(&p).unwrap();
        let sheet = engine.sheet(&ch);
        let lang = Language::default();
        let pools = quick_pools(&ch, &sheet, &lang, 6);
        assert_eq!(pools[0], Pool { label: "Defense".into(), pool: sheet.attr("REA") + sheet.attr("INT") + sheet.dice_modifier(), spec: None });
        assert_eq!(pools[1].pool, sheet.attr("BOD") + sheet.armor + sheet.sustain_modifier);
        assert_eq!((pools[2].pool, pools[3].pool), (sheet.composure + sheet.dice_modifier(), sheet.judge_intentions + sheet.dice_modifier()));
        let skills = &pools[4..];
        assert!(skills.len() <= 6 && !skills.is_empty());
        assert!(skills.windows(2).all(|w| w[0].pool >= w[1].pool), "the biggest pools first");
        assert!(skills.iter().all(|s| s.spec.is_none_or(|x| x > s.pool)));
    }

    #[test]
    fn damage_goes_on_the_tracks() {
        let Ok(engine) = Engine::load() else { return };
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
        let ch = chummer_core::character::Character::load(&p).unwrap();
        let sheet = engine.sheet(&ch);
        let mut rng = Rng::from_time();
        // Not rolled: no soak hits, so a big DV always does damage.
        let (before, r) = damage_character(&mut rng, Attack::parse("30P").unwrap(), &ch, &sheet, false);
        assert_eq!(before.physical, sheet.physical_cm);
        assert!(r.physical_filled > before.physical_filled);
        let cmds = damage_commands(&before, &r);
        assert!(matches!(cmds.as_slice(), [Command::SetPhysicalDamage { filled }] if *filled == r.physical_filled), "{cmds:?}");
        let (before, r) = damage_character(&mut rng, Attack::parse("0S").unwrap(), &ch, &sheet, false);
        assert!(damage_commands(&before, &r).is_empty(), "no damage, no commands");
    }

    #[test]
    fn roll_lines() {
        let lang = Language::default();
        let r = dice::evaluate(vec![6, 5, 1, 2], 5);
        assert_eq!(roll_line(&lang, "Apex", "Pistols", 4, &r), "Apex: Pistols 4d6 → 2 hits  [6 5 1 2]");
        let r = dice::evaluate(vec![1, 1, 3], 5);
        assert_eq!(roll_line(&lang, "Apex", "Soak", 3, &r), "Apex: Soak 3d6 → 0 hits, critical glitch  [1 1 3]");
    }
}
