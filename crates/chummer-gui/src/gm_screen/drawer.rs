//! The campaign's pages (tabs of its space) and the GM screen's right
//! drawer: the character search and filters (drawn in `workspace/gm.rs`).

/// The pages of a campaign's space, shown as its first tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GmPage {
    /// The party at a glance, the award, the last changes (the chat is in
    /// the sidebar).
    #[default]
    Table,
    /// The encounter: initiative, the combatants and the selected one's
    /// card.
    Encounter,
    /// Players and invites, where the campaign runs.
    Players,
    /// Every change, with Revert.
    Activity,
    /// The GM's notes.
    Notes,
    /// One board or battle map, in a tab of its own (opened and made
    /// from the tab bar's + menu).
    Scene(chummer_core::campaign::scene::SceneKind, chummer_core::campaign::SceneId),
    /// The city map (the GM's).
    City,
    /// Things prepared for the characters (nobody has them yet).
    Stash,
    /// The commlinks: every thread, the NPCs the GM speaks as, the
    /// characters' network.
    Commlink,
}

impl GmPage {
    /// The fixed pages (boards and battle maps come and go).
    pub const ALL: [GmPage; 8] = [GmPage::Table, GmPage::Encounter, GmPage::City, GmPage::Players, GmPage::Activity, GmPage::Notes, GmPage::Stash, GmPage::Commlink];

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            GmPage::Table => "Table",
            GmPage::Encounter => "Encounter",
            GmPage::Players => "Players",
            GmPage::Activity => "Activity",
            GmPage::Notes => "Notes",
            GmPage::Scene(chummer_core::campaign::scene::SceneKind::Board, _) => "Board",
            GmPage::Scene(chummer_core::campaign::scene::SceneKind::Battle, _) => "Battle map",
            GmPage::City => "City map",
            GmPage::Stash => "Stash",
            GmPage::Commlink => "Commlink",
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
            GmPage::Scene(chummer_core::campaign::scene::SceneKind::Board, _) => icons::CHALKBOARD_SIMPLE,
            GmPage::Scene(chummer_core::campaign::scene::SceneKind::Battle, _) => icons::GRID_FOUR,
            GmPage::City => icons::MAP_TRIFOLD,
            GmPage::Stash => icons::PACKAGE,
            GmPage::Commlink => icons::DEVICE_MOBILE,
        }
    }

    /// May it open in a window of its own? (The Table stays; boards, maps
    /// and the city need the whole page.)
    pub fn pops_out(self) -> bool {
        !matches!(self, GmPage::Table | GmPage::Scene(..) | GmPage::City | GmPage::Stash)
    }

    /// Its name in the saved tab list.
    pub fn code(self) -> String {
        match self {
            GmPage::Scene(k, id) => format!("{}:{id}", if k == chummer_core::campaign::scene::SceneKind::Battle { "battle" } else { "board" }),
            p => p.label().to_owned(),
        }
    }

    pub fn from_code(w: &str) -> Option<GmPage> {
        use chummer_core::campaign::scene::SceneKind;
        let w = w.trim();
        if let Some((k, id)) = w.split_once(':') {
            let kind = match k {
                "battle" => SceneKind::Battle,
                "board" => SceneKind::Board,
                _ => return None,
            };
            return id.parse().ok().map(|id| GmPage::Scene(kind, id));
        }
        GmPage::ALL.into_iter().find(|p| p.label() == w)
    }
}

/// Which characters the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Filter {
    #[default]
    All,
    /// The characters players have.
    Players,
    /// The GM's: everyone no player has.
    Mine,
    /// In the current encounter.
    Fighting,
    /// Hurt (any damage).
    Hurt,
    /// Put away (the others leave these out).
    Archived,
}

impl Filter {
    pub const ALL: [Filter; 6] = [Filter::All, Filter::Players, Filter::Mine, Filter::Fighting, Filter::Hurt, Filter::Archived];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Players => "Players",
            Filter::Mine => "The GM's",
            Filter::Fighting => "In combat",
            Filter::Hurt => "Hurt",
            Filter::Archived => "Archived",
        }
    }
}

/// What a small dialog asks a name for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Naming {
    /// A new group to move the character to.
    Group,
    /// A player who has it but no account here.
    Player,
}

/// The drawer's search and filters.
#[derive(Debug, Default)]
pub(crate) struct DrawerState {
    pub search: String,
    pub filter: Filter,
    /// Groups folded shut .
    pub folded: std::collections::BTreeSet<chummer_core::campaign::RosterGroup>,
    /// The name being written for a new group or a player without an
    /// account, and for whom.
    pub naming: Option<(chummer_core::campaign::MemberId, Naming, String)>,
}
