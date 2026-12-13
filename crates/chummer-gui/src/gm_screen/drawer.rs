//! The GM screen's right drawer: its tab, the character search and the
//! filters (drawn in `workspace/gm.rs`).

/// The drawer's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum DrawerTab {
    #[default]
    Characters,
    Players,
    Activity,
    Notes,
}

impl DrawerTab {
    pub const ALL: [DrawerTab; 4] = [DrawerTab::Characters, DrawerTab::Players, DrawerTab::Activity, DrawerTab::Notes];

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            DrawerTab::Characters => "Characters",
            DrawerTab::Players => "Players",
            DrawerTab::Activity => "Activity",
            DrawerTab::Notes => "Notes",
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
}

impl Filter {
    pub const ALL: [Filter; 5] = [Filter::All, Filter::Players, Filter::Npcs, Filter::Fighting, Filter::Hurt];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Players => "Players",
            Filter::Npcs => "NPCs",
            Filter::Fighting => "In combat",
            Filter::Hurt => "Hurt",
        }
    }
}

/// The drawer's tab and filters.
#[derive(Debug, Default)]
pub(crate) struct DrawerState {
    pub tab: DrawerTab,
    pub search: String,
    pub filter: Filter,
    /// Groups folded shut (by title).
    pub folded: std::collections::BTreeSet<String>,
}
