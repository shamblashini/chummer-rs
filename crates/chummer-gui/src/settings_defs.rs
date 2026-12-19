//! What each house rule of a settings preset is, for the settings
//! editor: its label, one line of help, its section and its default (the
//! core rules). Every option the app reads is here; Chummer5a's others
//! are dropped when a preset is read (`settings::DROPPED`).

/// What kind of value an option holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// True / False.
    Flag,
    /// A whole number in a range.
    Int(i32, i32),
    /// A formula or format text.
    Text,
}

/// One option.
#[derive(Debug, Clone, Copy)]
pub struct Opt {
    /// Its tag in the preset (in `<karmacost>` for karma costs).
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub section: &'static str,
    pub kind: Kind,
    /// The core rules' value; `None` where presets differ on purpose
    /// (a budget), so no "changed" mark is shown.
    pub default: Option<&'static str>,
    /// Shown under, and only used with, this flag on.
    pub needs: Option<&'static str>,
}

const fn opt(key: &'static str, label: &'static str, help: &'static str, section: &'static str, kind: Kind, default: Option<&'static str>) -> Opt {
    Opt { key, label, help, section, kind, default, needs: None }
}

const fn sub(key: &'static str, label: &'static str, help: &'static str, section: &'static str, kind: Kind, default: Option<&'static str>, needs: &'static str) -> Opt {
    Opt { key, label, help, section, kind, default, needs: Some(needs) }
}

use Kind::{Flag, Int, Text};

const BIG: i32 = 999_999;

/// The General page's creation budget.
pub const BUDGET: &[Opt] = &[
    opt("buildpoints", "Starting karma", "Karma to build with: all of it in karma builds, what is left after the priorities otherwise.", "Budget", Int(0, BIG), None),
    opt("qualitykarmalimit", "Quality karma limit", "The most karma positive qualities may cost, and negative ones may give, at creation.", "Budget", Int(0, BIG), None),
    opt("sumtoten", "Sum-to-Ten total", "The priority points a Sum-to-Ten build shares out.", "Budget", Int(0, 30), None),
    opt("availability", "Maximum availability", "The highest availability an item may have at creation (Ignore availability on Add allows more, marked).", "Budget", Int(0, 99), None),
    opt("nuyenmaxbp", "Most karma for nuyen", "How much starting karma may buy nuyen.", "Budget", Int(0, BIG), None),
    opt("maxnumbermaxattributescreate", "Attributes at their maximum", "How many attributes may be at their natural maximum at creation.", "Budget", Int(0, 10), Some("1")),
    opt("maxskillratingcreate", "Highest skill rating", "The highest rating a skill may have at creation.", "Budget", Int(1, 12), Some("6")),
    opt("maximummartialarts", "Martial arts", "How many martial arts may be learnt at creation.", "Budget", Int(0, 10), Some("1")),
    opt("maximummartialtechniques", "Martial art techniques", "How many techniques may be learnt at creation.", "Budget", Int(0, 50), Some("5")),
    opt("nuyencarryover", "Nuyen kept after creation", "The most unspent nuyen carried into play.", "Budget", Int(0, BIG), Some("5000")),
];

/// The Options page, by section.
pub const OPTIONS: &[Opt] = &[
    // Creation
    opt("allowinitiationincreatemode", "Allow initiation in creation", "Initiate (or submerge) at creation; the grade's karma counts in the build.", "Creation", Flag, Some("False")),
    opt("unrestrictednuyen", "No cap on karma for nuyen", "Lift the limit on how much starting karma may buy nuyen.", "Creation", Flag, Some("False")),
    opt("nuyenperbpwftm", "Nuyen per karma", "What one karma buys, at creation and when karma is traded for nuyen in play (2,000¥ in the core rules).", "Creation", Int(0, BIG), Some("2000")),
    opt("nuyenperbpwftp", "Nuyen for one karma in play", "What one karma costs when nuyen is traded for karma in play.", "Creation", Int(0, BIG), Some("2000")),
    opt("metatypecostskarmamultiplier", "Metatype karma multiplier", "Karma builds: the metatype's karma cost is multiplied by this.", "Creation", Int(0, 100), Some("1")),
    opt("contactpointsexpression", "Free contact points", "A formula: {CHAUnaug} * 3 in the core rules.", "Creation", Text, Some("{CHAUnaug} * 3")),
    opt("knowledgepointsexpression", "Free knowledge skill points", "A formula: ({INTUnaug} + {LOGUnaug}) * 2 in the core rules.", "Creation", Text, Some("({INTUnaug} + {LOGUnaug}) * 2")),
    opt("unclampattributeminimum", "Attributes may fall below their minimum", "Penalties can take an attribute under its metatype minimum.", "Creation", Flag, Some("False")),
    opt("donotroundessenceinternally", "Keep essence unrounded", "Sum ware's essence exactly, rounding only what is shown.", "Creation", Flag, Some("False")),
    opt("essenceformat", "Essence format", "How essence is written: #,0.00 shows two decimals.", "Creation", Text, Some("#,0.00")),
    // Qualities
    opt("dontdoublequalities", "Qualities cost single karma in play", "Positive qualities bought in play are not doubled.", "Qualities", Flag, Some("False")),
    opt("dontdoublequalityrefunds", "Buying off negatives costs single karma", "Removing a negative quality in play is not doubled.", "Qualities", Flag, Some("False")),
    opt("exceedpositivequalities", "Allow positive qualities past the limit", "No error past the quality karma limit at creation.", "Qualities", Flag, Some("False")),
    sub("exceedpositivequalitiescostdoubled", "The karma past the limit costs double", "What positive qualities cost beyond the limit counts twice.", "Qualities", Flag, Some("False"), "exceedpositivequalities"),
    opt("exceednegativequalities", "Allow negative qualities past the limit", "No error past the quality karma limit at creation.", "Qualities", Flag, Some("False")),
    sub("exceednegativequalitiesnobonus", "The karma past the limit gives nothing", "Negative qualities beyond the limit give no more karma.", "Qualities", Flag, Some("False"), "exceednegativequalities"),
    opt("enableenemytracking", "Enemies count as negative qualities", "Enemies' karma counts toward the negative quality karma at creation.", "Qualities", Flag, Some("False")),
    // Skills & attributes
    opt("maxskillrating", "Highest skill rating in play", "The highest rating an active skill or group may reach.", "Skills & attributes", Int(1, 99), Some("12")),
    opt("maxknowledgeskillrating", "Highest knowledge skill rating in play", "The highest rating a knowledge skill may reach.", "Skills & attributes", Int(1, 99), Some("12")),
    opt("specializationsbreakskillgroups", "Specializations break skill groups", "A specialization on a skill of a group breaks the group.", "Skills & attributes", Flag, Some("True")),
    opt("compensateskillgroupkarmadifference", "Credit a group's skills raised before", "Raising a skill group costs less for skills already above it.", "Skills & attributes", Flag, Some("False")),
    opt("alternatemetatypeattributekarma", "Attribute karma from the metatype minimum", "Raising an attribute in play costs as if counted from the metatype's minimum.", "Skills & attributes", Flag, Some("False")),
    opt("specialkarmacostbasedonshownvalue", "Magic and Resonance karma uses the shown value", "After essence loss, raising them costs karma for the value shown, not the one before the loss.", "Skills & attributes", Flag, Some("False")),
    opt("usecalculatedpublicawareness", "Public awareness from street cred and notoriety", "Add a third of street cred plus notoriety to public awareness.", "Skills & attributes", Flag, Some("False")),
    // Gear & availability
    opt("enforcecapacity", "Enforce capacity", "Refuse what does not fit a container's capacity or a vehicle's mod slots.", "Gear & availability", Flag, Some("True")),
    opt("multiplyrestrictedcost", "Restricted items cost more", "Multiply the price of items with restricted (R) availability when bought.", "Gear & availability", Flag, Some("False")),
    sub("restrictedcostmultiplier", "Restricted price multiplier", "What a restricted item's price is multiplied by.", "Gear & availability", Int(1, 100), Some("1"), "multiplyrestrictedcost"),
    opt("multiplyforbiddencost", "Forbidden items cost more", "Multiply the price of items with forbidden (F) availability when bought.", "Gear & availability", Flag, Some("False")),
    sub("forbiddencostmultiplier", "Forbidden price multiplier", "What a forbidden item's price is multiplied by.", "Gear & availability", Int(1, 100), Some("1"), "multiplyforbiddencost"),
    opt("allowfreegrids", "Lifestyles include free grid subscriptions", "As in Hard Targets (always on with that book).", "Gear & availability", Flag, Some("False")),
    // Armor & combat
    opt("restrictrecoil", "One recoil accessory per group", "Accessories of one recoil group (stocks, bipods) do not stack; only the best counts.", "Armor & combat", Flag, Some("True")),
    opt("morelethalgameplay", "More lethal gameplay", "Every weapon deals +2 DV.", "Armor & combat", Flag, Some("False")),
    opt("unarmedimprovementsapplytoweapons", "Unarmed bonuses apply to unarmed weapons", "Bonuses to unarmed damage also apply to weapons used with Unarmed Combat.", "Armor & combat", Flag, Some("False")),
    opt("uncappedarmoraccessorybonuses", "Stacking armor is not capped", "Armor accessories (+N) add without the Strength cap.", "Armor & combat", Flag, Some("False")),
    opt("noarmorencumbrance", "No armor encumbrance", "Armor accessories past Strength do not lower Agility and Reaction.", "Armor & combat", Flag, Some("False")),
    opt("armordegredation", "Armor degrades", "Damage marked on armor lowers its value.", "Armor & combat", Flag, Some("False")),
    opt("limbcount", "Limbs", "The limbs a body has, for cyberlimbs replacing them.", "Armor & combat", Int(1, 12), Some("6")),
    opt("cyberlimbattributebonuscapoverride", "Own cap on cyberlimb enhancements", "Use the cap below instead of +4.", "Armor & combat", Flag, Some("False")),
    sub("cyberlimbattributebonuscap", "Cyberlimb enhancement cap", "The most enhancements add to a cyberlimb's attribute.", "Armor & combat", Int(0, 20), Some("4"), "cyberlimbattributebonuscapoverride"),
    // Initiative
    opt("mininitiativedice", "Initiative dice, at least", "Meat-space initiative dice.", "Initiative", Int(0, 10), Some("1")),
    opt("maxinitiativedice", "Initiative dice, at most", "Meat-space initiative dice.", "Initiative", Int(0, 10), Some("5")),
    opt("minastralinitiativedice", "Astral initiative dice, at least", "Initiative dice in astral space.", "Initiative", Int(0, 10), Some("3")),
    opt("maxastralinitiativedice", "Astral initiative dice, at most", "Initiative dice in astral space.", "Initiative", Int(0, 10), Some("5")),
    opt("mincoldsiminitiativedice", "Cold-sim dice, at least", "Matrix initiative dice in cold sim.", "Initiative", Int(0, 10), Some("3")),
    opt("maxcoldsiminitiativedice", "Cold-sim dice, at most", "Matrix initiative dice in cold sim.", "Initiative", Int(0, 10), Some("5")),
    opt("minhotsiminitiativedice", "Hot-sim dice, at least", "Matrix initiative dice in hot sim.", "Initiative", Int(0, 10), Some("4")),
    opt("maxhotsiminitiativedice", "Hot-sim dice, at most", "Matrix initiative dice in hot sim.", "Initiative", Int(0, 10), Some("5")),
    // Magic & resonance
    opt("esslossreducesmaximumonly", "Essence loss lowers only the maximum", "Ware lowers Magic's and Resonance's maximum, not their rating.", "Magic & resonance", Flag, Some("False")),
    opt("mysadeptsecondmagattribute", "Mystic adepts split Magic in two", "A mystic adept has a second Magic attribute for adept powers instead of buying power points.", "Magic & resonance", Flag, Some("False")),
    opt("priorityspellsasadeptpowers", "Free spells buy power points", "A mystic adept may spend free spells from the priorities on power points.", "Magic & resonance", Flag, Some("False")),
    // Vehicles & drones
    opt("simpledronerules", "Simplified drone rules", "An autosoft works for any model or weapon, and a drone without one rolls its Pilot −1 instead of not at all. Off: [Model] and [Weapon] autosofts work only for their model or weapon, and a drone cannot fire without a Targeting autosoft (SR5 p. 183, 269).", "Vehicles & drones", Flag, Some("False")),
    opt("dronemods", "Drone modification rules", "Drones take mods by their own mod slots (Rigger 5.0), with the maximums below.", "Vehicles & drones", Flag, Some("False")),
    sub("dronemodsmaximumpilot", "Pilot counts in the maximums", "Drone mods may raise Pilot only to twice its base too.", "Vehicles & drones", Flag, Some("False"), "dronemods"),
    opt("dronearmormultiplierenabled", "Drone armor maximum", "A drone's armor may reach (Body + Armor) times the number below.", "Vehicles & drones", Flag, Some("False")),
    sub("dronearmorflatnumber", "Drone armor multiplier", "What (Body + Armor) is multiplied by for a drone's armor maximum.", "Vehicles & drones", Int(1, 10), Some("2"), "dronearmormultiplierenabled"),
];

/// Karma costs, by section (in `<karmacost>`).
pub const KARMA: &[Opt] = &[
    opt("karmaattribute", "Attribute (× new rating)", "Raising an attribute costs this times the new rating.", "Attributes & qualities", Int(0, BIG), Some("5")),
    opt("karmaquality", "Quality (× its karma)", "Per point of a quality's karma.", "Attributes & qualities", Int(0, BIG), Some("1")),
    opt("karmacontact", "Contact (× connection + loyalty)", "Per point of a contact bought with karma.", "Attributes & qualities", Int(0, BIG), Some("1")),
    opt("karmaenemy", "Enemy (× connection + loyalty)", "Per point of an enemy, when enemies count.", "Attributes & qualities", Int(0, BIG), Some("1")),
    opt("karmacarryover", "Karma kept after creation", "The most unspent karma carried into play.", "Attributes & qualities", Int(0, BIG), Some("7")),
    opt("karmanewactiveskill", "New active skill", "Learning an active skill.", "Skills", Int(0, BIG), Some("2")),
    opt("karmaimproveactiveskill", "Active skill (× new rating)", "Raising an active skill costs this times the new rating.", "Skills", Int(0, BIG), Some("2")),
    opt("karmanewknowledgeskill", "New knowledge skill", "Learning a knowledge skill or language.", "Skills", Int(0, BIG), Some("1")),
    opt("karmaimproveknowledgeskill", "Knowledge skill (× new rating)", "Raising a knowledge skill costs this times the new rating.", "Skills", Int(0, BIG), Some("1")),
    opt("karmanewskillgroup", "New skill group", "Learning a skill group.", "Skills", Int(0, BIG), Some("5")),
    opt("karmaimproveskillgroup", "Skill group (× new rating)", "Raising a skill group costs this times the new rating.", "Skills", Int(0, BIG), Some("5")),
    opt("karmaspecialization", "Specialization", "A specialization of an active skill.", "Skills", Int(0, BIG), Some("7")),
    opt("karmaknospecialization", "Knowledge specialization", "A specialization of a knowledge skill.", "Skills", Int(0, BIG), Some("7")),
    opt("karmatechnique", "Martial art technique", "A technique of a martial art (the first comes with the art).", "Skills", Int(0, BIG), Some("5")),
    opt("karmaspell", "Spell, ritual or preparation", "Learning a spell.", "Magic", Int(0, BIG), Some("5")),
    opt("karmaspirit", "Bound spirit (per service)", "Karma per service of a spirit bound at creation.", "Magic", Int(0, BIG), Some("1")),
    opt("karmaspiritfettering", "Spirit fettering (× force)", "Fettering a spirit costs this times its force.", "Magic", Int(0, BIG), Some("3")),
    opt("karmamysadpp", "Mystic adept power point", "One power point bought with karma.", "Magic", Int(0, BIG), Some("5")),
    opt("karmainitiation", "Initiation (× new grade)", "Initiating costs this times the new grade, plus the flat cost.", "Magic", Int(0, BIG), Some("3")),
    opt("karmainitiationflat", "Initiation (flat)", "Added to every initiation.", "Magic", Int(0, BIG), Some("10")),
    opt("karmametamagic", "Metamagic or echo", "An extra metamagic or echo beyond the one each grade gives.", "Magic", Int(0, BIG), Some("15")),
    opt("karmajoingroup", "Join a magical group", "Joining an initiatory group.", "Magic", Int(0, BIG), Some("5")),
    opt("karmaleavegroup", "Leave a magical group", "Leaving an initiatory group.", "Magic", Int(0, BIG), Some("1")),
    opt("karmanewcomplexform", "Complex form", "Learning a complex form.", "Resonance & AI", Int(0, BIG), Some("4")),
    opt("karmanewaiprogram", "AI program", "A program for an AI.", "Resonance & AI", Int(0, BIG), Some("5")),
    opt("karmanewaiadvancedprogram", "AI advanced program", "An advanced program for an AI.", "Resonance & AI", Int(0, BIG), Some("8")),
    opt("karmaalchemicalfocus", "Alchemical focus", "Bonding a focus costs its cost here times its force.", "Foci (× force)", Int(0, BIG), Some("3")),
    opt("karmabanishingfocus", "Banishing focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmabindingfocus", "Binding focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmacenteringfocus", "Centering focus", "", "Foci (× force)", Int(0, BIG), Some("3")),
    opt("karmacounterspellingfocus", "Counterspelling focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmadisenchantingfocus", "Disenchanting focus", "", "Foci (× force)", Int(0, BIG), Some("3")),
    opt("karmaflexiblesignaturefocus", "Flexible signature focus", "", "Foci (× force)", Int(0, BIG), Some("3")),
    opt("karmamaskingfocus", "Masking focus", "", "Foci (× force)", Int(0, BIG), Some("3")),
    opt("karmapowerfocus", "Power focus", "", "Foci (× force)", Int(0, BIG), Some("6")),
    opt("karmaqifocus", "Qi focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmaritualspellcastingfocus", "Ritual spellcasting focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmaspellcastingfocus", "Spellcasting focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmaspellshapingfocus", "Spell shaping focus", "", "Foci (× force)", Int(0, BIG), Some("3")),
    opt("karmasummoningfocus", "Summoning focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmasustainingfocus", "Sustaining focus", "", "Foci (× force)", Int(0, BIG), Some("2")),
    opt("karmaweaponfocus", "Weapon focus", "", "Foci (× force)", Int(0, BIG), Some("3")),
];

/// The sections of `list`, in order.
pub fn sections(list: &[Opt]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for o in list {
        if !out.contains(&o.section) {
            out.push(o.section);
        }
    }
    out
}
