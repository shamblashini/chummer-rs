//! The Workspace layout: a top bar with the open documents and the
//! command palette, a sidebar of sections grouped by domain, a budget
//! strip, the page, an inspector on the right and a status bar. Pages not
//! rebuilt yet are the older tab pages of `crate::view`.
//!
//! # Adding a screen
//!
//! * A **section** is an entry of the sidebar: add a [`Section`] variant,
//!   give it a label and icon ([`Section::label`], [`Section::icon`]),
//!   list it in the sidebar model (`CharacterView::ws_nav` in
//!   `character.rs` for characters, `App::ws_nav` in `shell.rs` for Home
//!   and the campaign) and draw it in `CharacterView::ws_page`
//!   (characters) or the shell (`App::ws_home`, `App::ws_campaign`; the
//!   GM screen is `gm_screen::workspace`, `workspace/gm.rs`).
//!   Until a screen is rebuilt, `Section::Page(tab)` draws the Classic
//!   tab page; [`Section::Play`] (`workspace/play.rs`, drawn by
//!   `CharacterView::ws_play`) is the first rebuilt one.
//!   `CharacterView::ws_tab_page` (`build.rs`) draws the rebuilt tab pages
//!   (attributes, skills, magic, story and records; the selected-stat
//!   inspector and the career ledger and palette advances are its
//!   sibling files) and falls back to the Classic page for the rest.
//! * A **panel** that can pop out is drawn with [`popout::Panel`]
//!   (`Panel::card` in a page, `Panel::inspector` in the inspector); give
//!   it a [`PanelId`] and draw the same contents in `App::ws_panel`
//!   (`shell.rs`) so its window shows them. [`popout::window`] makes the
//!   native window; [`popout::PopOuts`] remembers what is out.
//! * **Inspector** sections are `Panel::inspector` panels drawn in
//!   `App::ws_inspector`.
//! * Menu actions are [`palette::Cmd`]s, run by `App::ws_run`; the
//!   palette's entries come from `App::ws_entries`.
//! * Widgets in the mockups' style are in [`widgets`] (buttons, badge,
//!   nav item, card frame, budget chip, segmented switch, check box,
//!   condition monitor, Edge boxes, `clip_to`), icons in [`icons`],
//!   colours in `crate::theme::ws`.
//! * Rebuilt pages so far: Play (`character.rs`); the item pages
//!   (`items.rs`: the inventory beside the inline catalog that replaces
//!   the selection dialog, `catalog.rs`; their rows and events are
//!   `inventory.rs`) and the Workspace item inspector (`inspector.rs`),
//!   all child modules of `view` like `character.rs`; and Home
//!   (`home.rs`, `App::ws_home_page`).
//! * Item lists use the item [`table`] (columns with priorities, a tree
//!   with groups and subtotals, sorting, row states and actions).

pub mod commlink;
mod commlink_gm;
mod commlink_when;
pub(crate) mod game_time;
pub mod controls;
pub mod dialog;
mod home;
mod player_boards;
pub mod icons;
pub mod palette;
pub mod pool_diff;
pub mod radar;
pub mod popout;
pub mod share;
mod shell;
pub mod table;
pub mod widgets;

use std::collections::HashMap;

use eframe::egui;

use crate::theme::Badge;
use crate::view::Tab;

/// An open document: Home (roster and Master Index), the campaign (GM
/// screen), or a character tab (by `CharacterView::ws_id`, which stays
/// the same while the tab is open).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocKey {
    Home,
    Campaign,
    Character(u64),
    /// A campaign joined as a player: its overview ([`space_key`]).
    Joined(u64),
}

/// The number a joined campaign's key is known by in [`DocKey::Joined`].
pub fn space_key(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

/// Where a document belongs: the spaces the top bar switches between.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Space {
    /// Home and the characters outside any campaign.
    Library,
    /// The campaign open on the GM screen, its pages and members.
    Gm,
    /// A campaign joined as a player (its [`space_key`]).
    Player(u64),
}

/// A sidebar entry: what the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// Character, career mode: the table view (condition monitor, Edge).
    Play,
    /// Character of a campaign: its messages.
    Commlink,
    /// Character: a Classic tab page.
    Page(Tab),
    /// Character: a Street Gear sub-tab (Gear, Clothing & Armor, Weapons,
    /// Drugs, Lifestyles).
    Gear(usize),
    /// Character: this session's changes.
    History,
    /// Character, guided creation: everything left, and Finish creation.
    Review,
    /// Home: recent characters, the roster, online campaigns.
    Home,
    /// Home: the Master Index.
    DataBrowser,
    /// Campaign: the GM screen (the Table page).
    Campaign,
    /// Campaign: another page (Players, Activity, Notes).
    GmPage(crate::gm_screen::drawer::GmPage),
    /// A joined campaign's overview.
    Joined,
    /// Home: the app's settings, one part of them.
    Settings(crate::settings_page::Part),
}

impl Section {
    /// The sidebar label (English; goes through `lang.tr`).
    pub fn label(self) -> &'static str {
        match self {
            Section::Play => "At the table",
            Section::Commlink => "Commlink",
            Section::Page(Tab::Common) => "Attributes & Qualities",
            Section::Page(t) => crate::view::TABS.iter().find(|(x, _)| *x == t).map_or("", |(_, l)| l),
            Section::Gear(i) => crate::view::workspace::gear_label(i),
            Section::History => "Versions",
            Section::Review => "Review & Finish",
            Section::Home => "Home",
            Section::DataBrowser => "Master Index",
            Section::Campaign => "Table",
            Section::GmPage(p) => p.label(),
            Section::Joined => "Campaign",
            Section::Settings(p) => p.label(),
        }
    }

    pub fn icon(self) -> &'static str {
        use icons::*;
        match self {
            Section::Play => HEARTBEAT,
            Section::Commlink => DEVICE_MOBILE,
            Section::Page(t) => match t {
                Tab::Common => USER_CIRCLE,
                Tab::Skills => LIGHTNING,
                Tab::Limits => GRAPH,
                Tab::MartialArts => HAND_FIST,
                Tab::Magician => MAGIC_WAND,
                Tab::Adept => FLAME,
                Tab::Technomancer => CPU,
                Tab::AdvancedPrograms => ROBOT,
                Tab::Critter => PAW_PRINT,
                Tab::Initiation => EYE,
                Tab::Cyberware => BRAIN,
                Tab::StreetGear => PACKAGE,
                Tab::Vehicles => CAR,
                Tab::CharacterInfo => IDENTIFICATION_CARD,
                Tab::Karma => COINS,
                Tab::Calendar => CALENDAR_BLANK,
                Tab::Notes => NOTEBOOK,
                Tab::Improvements => SLIDERS,
                Tab::Relationships => ADDRESS_BOOK,
            },
            Section::Gear(i) => match i {
                0 => PACKAGE,
                1 => T_SHIRT,
                2 => CROSSHAIR,
                3 => PILL,
                _ => HOUSE_LINE,
            },
            Section::History => CLOCK_COUNTER_CLOCKWISE,
            Section::Review => FLAG_CHECKERED,
            Section::Home => HOUSE,
            Section::DataBrowser => DATABASE,
            Section::Campaign => USERS_THREE,
            Section::GmPage(p) => p.icon(),
            Section::Joined => CLOUD,
            Section::Settings(p) => p.icon(),
        }
    }
}

/// A panel that can pop out into its own window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    /// A sidebar section's page.
    Section(Section),
    /// Inspector: creation issues.
    Issues,
    /// Inspector: the selected item.
    Item,
    /// Inspector: the Karma Summary (creation) or Other Info (career).
    Summary,
    /// Inspector: recent changes.
    Recent,
    /// Inspector: the selected attribute, skill or skill group.
    Selected,
    /// Inspector, career: karma and nuyen, and the ledger.
    Ledger,
    /// Play: the condition monitor and Edge.
    Condition,
    Dice,
    Initiative,
    /// The GM screen's activity feed.
    Activity,
    /// A block of the Play screen (`crate::view::play`).
    Play(crate::view::play::Panel),
    /// A part of the GM screen (`crate::gm_screen::workspace`).
    Gm(crate::gm_screen::workspace::Panel),
}

/// One sidebar entry.
#[derive(Debug, Clone)]
pub struct NavItem {
    pub section: Section,
    /// Translated.
    pub label: String,
    pub badge: Option<Badge>,
    /// Guided creation's checklist mark, shown when there is no badge:
    /// `Some(true)` done, `Some(false)` not visited yet.
    pub check: Option<bool>,
}

/// A titled group of sidebar entries ("Build", "Story", "Records").
#[derive(Debug, Clone)]
pub struct NavGroup {
    /// Translated.
    pub title: String,
    pub items: Vec<NavItem>,
}

/// The eframe storage key of the pop-outs kept between sessions
/// ([`popout::PopOuts::to_text`]).
pub const POPOUTS_KEY: &str = "workspace_popouts";
/// The GM's open page tabs (`GmTabs::to_text`).
pub const GM_TABS_KEY: &str = "gm_tabs";
/// The campaign pages shown last, newest first (`GmTabs`' format).
pub const GM_RECENT_KEY: &str = "gm_recent";

/// The campaign's page tabs that are open, in order. The Table is always
/// there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmTabs(pub Vec<crate::gm_screen::drawer::GmPage>);

impl Default for GmTabs {
    fn default() -> Self {
        use crate::gm_screen::drawer::GmPage;
        GmTabs(vec![GmPage::Table, GmPage::Encounter, GmPage::Players])
    }
}

impl GmTabs {
    pub fn to_text(&self) -> String {
        self.0.iter().map(|p| p.code()).collect::<Vec<_>>().join(",")
    }

    pub fn from_text(t: &str) -> GmTabs {
        use crate::gm_screen::drawer::GmPage;
        let mut v: Vec<GmPage> = t.split(',').filter_map(GmPage::from_code).collect();
        v.dedup();
        if !v.contains(&GmPage::Table) {
            v.insert(0, GmPage::Table);
        }
        GmTabs(v)
    }

    pub fn open(&mut self, p: crate::gm_screen::drawer::GmPage) {
        if !self.0.contains(&p) {
            self.0.push(p);
        }
    }

    pub fn close(&mut self, p: crate::gm_screen::drawer::GmPage) {
        if p != crate::gm_screen::drawer::GmPage::Table {
            self.0.retain(|q| *q != p);
        }
    }
}

/// The Workspace's state (in `App`).
#[derive(Default)]
pub struct Workspace {
    pub pops: popout::PopOuts,
    /// The documents open when the pop-outs of the last session were
    /// last looked for (`shell::ws_restore_pops`).
    restored_for: Vec<DocKey>,
    pub palette: palette::Palette,
    /// The logo for the top bar, once loaded.
    logo: Option<egui::TextureHandle>,
    /// Characters showing a section that is not a tab page (Play,
    /// History): the section, and the tab the view was on when it was
    /// picked (going to a tab, e.g. from an issue, leaves the section).
    special: HashMap<u64, (Section, Tab)>,
    /// Home's section (Home, the Master Index or Settings).
    home: Option<Section>,
    /// The part of Settings shown last (its tab goes when closed).
    pub settings_part: Option<crate::settings_page::Part>,
    /// The Home page's filters and cached file summaries (`home`).
    home_page: home::HomeState,
    /// The character inspector shown (true) or hidden (false) by the
    /// user; None: shown when the window is wide enough
    /// ([`INSPECTOR_AUTO_WIDTH`]).
    pub inspector: Option<bool>,
    /// The same on the item pages (Cyberware, Street Gear, Vehicles),
    /// where the selected item's details are under its row: None, hidden.
    pub inspector_items: Option<bool>,
    /// Where the user has been, for Back and Forward.
    pub nav: NavHistory,
    /// The document last shown in each space (switching back shows it).
    pub last_in: HashMap<Space, DocKey>,
    /// The campaign's page tabs that are open, in their order (the
    /// others come back from +); kept between sessions.
    pub gm_tabs: GmTabs,
    /// The campaign pages shown last, newest first (for the + menu's
    /// Recent).
    pub gm_recent: Vec<crate::gm_screen::drawer::GmPage>,
    /// A joined campaign's boards (the player's view).
    pub(crate) boards: player_boards::PlayerBoards,
    /// The tabs' order where it was changed by dragging.
    pub tab_order: Vec<(DocKey, Option<Section>)>,
    /// The tab being dragged.
    /// The in-game time in the top bar.
    pub clock: game_time::ClockChip,
    pub tab_drag: Option<(DocKey, Option<Section>)>,
    /// The message shown as a toast, and since when (`ws_toasts`).
    pub toast: (Option<(String, bool)>, f64),
    /// The chat composer of each joined campaign's page.
    pub joined_chat: HashMap<u64, crate::gm_screen::chat::ChatState>,
    /// The chat panel folded to a rail (true) or open (false), as the
    /// user left it (kept between sessions); None: folded on narrow
    /// windows ([`CHAT_AUTO_WIDTH`]).
    pub chat_folded: Option<bool>,
    /// The campaign chat column (the GM screen, a joined campaign) folded
    /// to a rail (kept between sessions; open until folded).
    pub campaign_chat_folded: bool,
    /// How many lines and rolls each chat had when last seen open (the
    /// rail's unread count).
    pub chat_seen: HashMap<u64, usize>,
    /// How many rolls each character's roll log had last frame (a new
    /// roll while the chat is folded is shown as a toast).
    pub chat_rolls: HashMap<u64, usize>,
    /// The Add a character dialog, while open.
    pub bring: Option<home::BringForm>,
    /// The campaign (key) a character being made goes to when done.
    pub bring_new: Option<String>,
    /// The character a Save a copy dialog is for (campaign, id).
    pub save_copy: Option<(usize, chummer_sync::CharacterId)>,
    /// Leave was clicked once in this joined campaign's menu.
    pub leave_sure: Option<u64>,
    /// A character brought into a campaign, opened once it arrives.
    pub open_on_arrival: Option<(String, chummer_sync::CharacterId)>,
    /// An older campaign file's server being asked about it.
    pub server_check: Option<ServerCheckState>,
    /// A backup of a campaign that exists, asked about.
    pub restore_ask: Option<RestoreAsk>,
    /// A campaign restored as a copy takes its new name once opened.
    pub rename_restored: Option<(chummer_core::campaign::CampaignId, String)>,
    /// The Move to campaign dialog, for this character tab.
    pub move_form: Option<u64>,
    /// A character moved into a joined campaign: once it arrives there,
    /// its tab closes and its file goes to the archive.
    /// (The tab, its file, and the campaign and id it goes to there.)
    pub archive_on_arrival: Option<(u64, std::path::PathBuf, (String, chummer_sync::CharacterId))>,
}

/// A place in the app: a document and its section.
pub type Place = (DocKey, Section);

/// Back and Forward, as in a browser: every place the user went to.
#[derive(Debug, Default)]
pub struct NavHistory {
    back: Vec<Place>,
    forward: Vec<Place>,
    /// The place shown last frame.
    at: Option<Place>,
}

/// The most places kept behind.
const NAV_KEEP: usize = 100;

impl NavHistory {
    /// The place shown now: a new one goes on the Back list and drops the
    /// Forward list.
    pub fn visit(&mut self, p: Place) {
        match self.at {
            Some(a) if a == p => {}
            Some(a) => {
                self.back.push(a);
                if self.back.len() > NAV_KEEP {
                    self.back.remove(0);
                }
                self.forward.clear();
                self.at = Some(p);
            }
            None => self.at = Some(p),
        }
    }

    /// The place to go Back to (`exists`: still open), moving along.
    pub fn back(&mut self, exists: impl Fn(&Place) -> bool) -> Option<Place> {
        while let Some(p) = self.back.pop() {
            if exists(&p) && Some(p) != self.at {
                if let Some(a) = self.at.replace(p) {
                    self.forward.push(a);
                }
                return Some(p);
            }
        }
        None
    }

    /// The place to go Forward to.
    pub fn forward(&mut self, exists: impl Fn(&Place) -> bool) -> Option<Place> {
        while let Some(p) = self.forward.pop() {
            if exists(&p) && Some(p) != self.at {
                if let Some(a) = self.at.replace(p) {
                    self.back.push(a);
                }
                return Some(p);
            }
        }
        None
    }
}


/// The chat panel opens by itself from this window width (narrower: a
/// rail until opened).
pub const CHAT_AUTO_WIDTH: f32 = 1500.0;
/// The storage key of the chat panel's fold.
pub const CHAT_FOLD_KEY: &str = "chat_folded";
/// The storage key of the campaign chat column's fold.
pub const CAMPAIGN_CHAT_FOLD_KEY: &str = "campaign_chat_folded";

/// Below this window width the inspector starts hidden, so the page keeps
/// room for its tables; the page header's button brings it back.
pub const INSPECTOR_AUTO_WIDTH: f32 = 1180.0;

impl Workspace {
    /// Leave Play or History for character `id` (as going to a tab page
    /// from the sidebar does), for tests that go to pages directly.
    #[cfg(test)]
    pub(crate) fn leave_special(&mut self, id: u64) {
        self.special.remove(&id);
    }
}

/// The logo as PNG bytes, 256px or 64px: red in dev builds, so they
/// are easy to tell from an installed app.
pub fn logo_png(big: bool) -> &'static [u8] {
    let dev = chummer_brand::CHANNEL == chummer_brand::Channel::Dev;
    match (big, dev) {
        (true, false) => include_bytes!("../../assets/logo/chummer-rs-256.png"),
        (true, true) => include_bytes!("../../assets/logo/chummer-rs-dev-256.png"),
        (false, false) => include_bytes!("../../assets/logo/chummer-rs-64.png"),
        (false, true) => include_bytes!("../../assets/logo/chummer-rs-dev-64.png"),
    }
}

/// The app icon (the logo at 256px), for the window and the pop-outs.
pub fn app_icon() -> Option<std::sync::Arc<egui::IconData>> {
    use std::sync::OnceLock;
    static ICON: OnceLock<Option<std::sync::Arc<egui::IconData>>> = OnceLock::new();
    ICON.get_or_init(|| {
        let img = image::load_from_memory(logo_png(true)).ok()?.into_rgba8();
        let (width, height) = img.dimensions();
        Some(std::sync::Arc::new(egui::IconData { rgba: img.into_raw(), width, height }))
    })
    .clone()
}

#[cfg(test)]
mod nav_tests {
    use super::*;

    #[test]
    fn back_and_forward_like_a_browser() {
        let mut n = NavHistory::default();
        let (a, b, c) = ((DocKey::Home, Section::Home), (DocKey::Campaign, Section::Campaign), (DocKey::Home, Section::DataBrowser));
        n.visit(a);
        n.visit(b);
        n.visit(b);
        n.visit(c);
        assert_eq!(n.back(|_| true), Some(b));
        assert_eq!(n.back(|_| true), Some(a));
        assert_eq!(n.back(|_| true), None);
        assert_eq!(n.forward(|_| true), Some(b));
        // Going somewhere new drops what was ahead.
        n.visit(c);
        n.visit(a);
        assert_eq!(n.forward(|_| true), None);
        // Closed documents are skipped.
        assert_eq!(n.back(|p| p.0 != DocKey::Home), Some(b));
    }
}

/// A backup whose campaign exists (here, or on its server).
#[derive(Clone, Debug)]
pub struct RestoreAsk {
    pub backup: std::path::PathBuf,
    pub name: String,
    pub remote: Option<chummer_core::campaign::ServerLink>,
    /// Replace was clicked once.
    pub sure: bool,
}

/// The job asking an older campaign file's server about it.
pub const SERVER_CHECK: &str = "gm-server-check:";

/// An older campaign file being opened: its server asked whether it has
/// the campaign.
#[derive(Clone, Debug)]
pub struct ServerCheckState {
    pub path: std::path::PathBuf,
    pub host: String,
    /// Its job (`bg`).
    pub job: String,
    /// Decided: `Some(true)` here, `Some(false)` there.
    pub answer: Option<bool>,
    /// The server said this device is not one of its admins.
    pub not_admin: bool,
}

/// A page's vertical scroll area: its bar is in the page's right margin
/// (over the page it covered the right edge of the cards).
pub(crate) fn page_scroll<R>(ui: &mut eframe::egui::Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut eframe::egui::Ui) -> R) -> R {
    use eframe::egui;
    let page = ui.max_rect().x_range();
    let clip = ui.clip_rect();
    let own = ui.spacing().scroll.bar_outer_margin;
    ui.scope(|ui| {
        ui.set_clip_rect(egui::Rect::from_min_max(clip.min, egui::pos2(page.max + PAGE_BAR + 1.0, clip.max.y)));
        ui.spacing_mut().scroll.bar_outer_margin = -PAGE_BAR;
        egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(egui::Rect::from_x_y_ranges(page.expand(1.0), clip.y_range())));
                ui.spacing_mut().scroll.bar_outer_margin = own;
                add(ui)
            })
            .inner
    })
    .inner
}

/// How far into its margin a page's scroll bar is.
pub(crate) const PAGE_BAR: f32 = 11.0;
