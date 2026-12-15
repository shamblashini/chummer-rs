//! The campaign's pages (tabs of its space) and the GM screen's right
//! drawer: the character search and filters (drawn in `workspace/gm.rs`).

/// The pages of a campaign's space, shown as its first tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GmPage {
    /// The table's dashboard (the chat is in the sidebar).
    #[default]
    Table,
    /// The encounter: initiative, the combatants and the selected one's
    /// card.
    Encounter,
    /// Players and invites, where the campaign runs.
    Players,
    /// Every change, with Revert.
    Activity,
    /// The GM award and the GM's notes.
    Notes,
    /// Boards: notes, text and pictures, kept or shared.
    Boards,
    /// Battle maps: a map, tokens, measuring, templates, fog.
    Battle,
    /// The city map (the GM's).
    City,
}

impl GmPage {
    pub const ALL: [GmPage; 8] = [GmPage::Table, GmPage::Encounter, GmPage::Battle, GmPage::Boards, GmPage::City, GmPage::Players, GmPage::Activity, GmPage::Notes];

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            GmPage::Table => "Table",
            GmPage::Encounter => "Encounter",
            GmPage::Players => "Players",
            GmPage::Activity => "Activity",
            GmPage::Notes => "Notes",
            GmPage::Boards => "Boards",
            GmPage::Battle => "Battle maps",
            GmPage::City => "City map",
        }
    }

    pub fn icon(self) -> &'static str {
        use crate::workspace::icons;
        match self {
            GmPage::Table => icons::USERS_THREE,
            GmPage::Encounter => icons::SWORD,
            GmPage::Players => icons::IDENTIFICATION_CARD,
            GmPage::Activity => icons::CLOCK_COUNTER_CLOCKWISE,
            GmPage::Notes => icons::NOTE_PENCIL,
            GmPage::Boards => icons::CHALKBOARD_SIMPLE,
            GmPage::Battle => icons::GRID_FOUR,
            GmPage::City => icons::MAP_TRIFOLD,
        }
    }
}

/// Which characters the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Filter {
    #[default]
    All,
    /// Player characters (and those a player plays).
    Players,
    /// Everyone else: NPCs, critters, spirits...
    Npcs,
    /// In the current encounter.
    Fighting,
    /// Hurt (any damage).
    Hurt,
    /// Put away (the others leave these out).
    Archived,
}

impl Filter {
    pub const ALL: [Filter; 6] = [Filter::All, Filter::Players, Filter::Npcs, Filter::Fighting, Filter::Hurt, Filter::Archived];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Players => "Players",
            Filter::Npcs => "NPCs",
            Filter::Fighting => "In combat",
            Filter::Hurt => "Hurt",
            Filter::Archived => "Archived",
        }
    }
}

/// The drawer's search and filters.
#[derive(Debug, Default)]
pub(crate) struct DrawerState {
    pub search: String,
    pub filter: Filter,
    /// Groups folded shut (by title).
    pub folded: std::collections::BTreeSet<String>,
}
