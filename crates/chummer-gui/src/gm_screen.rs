//! The GM screen: a campaign as its own MDI tab, next to the character
//! tabs.
//!
//! Left: the roster, members grouped by kind, with quick-add, copies and
//! the selected member's campaign fields. Middle: the encounter board
//! (initiative order and passes) and the selected combatant's card
//! (condition monitors, Edge, armor, dice pools, quick damage, GM awards
//! and overrides). Right: the activity feed and the GM's notes.
//!
//! Every member's character is a [`Doc`], so every change to it is a
//! command with the GM as author, and the feed is filled from the
//! sessions' logs (`Campaign::absorb`). Opening a member as a full tab
//! lends its `Doc` to a [`CharacterView`] (`campaign_member` set) and gets
//! it back when the tab closes, so edits there keep their history and are
//! saved with the campaign.
//!
//! An online campaign (hosted at least once, `online`) backs every
//! member's `Doc` by the campaign authority instead, and the feed is the
//! authority's, with Revert.

pub(crate) mod boards;
pub(crate) mod campaign_doc;
pub(crate) mod chat;
pub(crate) mod city;
pub(crate) mod drawer;
pub(crate) mod online;
pub(crate) mod rolls;
// The Workspace layout's GM screen; a child module so it can use the
// screen's state.
#[path = "workspace/gm.rs"]
pub(crate) mod workspace;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chummer_core::calc::Sheet;
use chummer_core::campaign::damage::{Attack, Defender, Tracks};
use chummer_core::campaign::boosts::{self, Suggestion};
use chummer_core::campaign::{self, Campaign, Combatant, CombatantId, Encounter, FeedCursor, InitAdjust, InitStats, Member, MemberId, MemberKind};
use chummer_core::character::Character;
use chummer_core::command::Command;
use chummer_core::dice::Rng;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use eframe::egui::{self, RichText};

use crate::campaign_ui::{self, AwardForm, DamageForm, KitForm};
use crate::doc::Doc;
use crate::pdf_ui::Status;
use crate::view::CharacterView;
use crate::workspace::dialog;
use crate::workspace::widgets::{self, Look};

/// Height of the member pane's buttons.
const BUTTON_H: f32 = 24.0;

pub(crate) use rolls::GmRoll;

/// The author of the GM's commands.
pub const AUTHOR: &str = "GM";

/// A member's character while the campaign is open.
struct Live {
    /// `None` while a character tab has it.
    doc: Option<Doc>,
    sheet: Sheet,
    /// The session revision `sheet` and the feed were taken at.
    seen: Option<u64>,
    cursor: FeedCursor,
    /// The character's conditional initiative bonuses, taken with `sheet`.
    boosts: Vec<Suggestion>,
}

/// What the app should do for the GM screen.
pub enum Action {
    /// Open the member as a character tab.
    Open(MemberId),
}

/// A member as the roster shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RosterRow {
    pub id: MemberId,
    pub name: String,
    /// Player and group.
    pub who: String,
    /// Filled and total boxes of the Physical and Stun tracks, once the
    /// character is loaded.
    pub physical: Option<(i32, i32)>,
    pub stun: Option<(i32, i32)>,
    /// Why the character did not load.
    pub error: Option<String>,
    pub notes: String,
}

impl RosterRow {
    /// "P 3/10  S 0/11".
    pub fn condition(&self) -> String {
        match (self.physical, self.stun) {
            (Some((pf, pcm)), Some((sf, scm))) => format!("P {pf}/{pcm}  S {sf}/{scm}"),
            _ => String::new(),
        }
    }
}

/// Where a name is being edited in place (Workspace).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenameAt {
    /// The member's roster row.
    Roster(MemberId),
    /// The card's title.
    Card(MemberId),
    /// A combatant's encounter row (or the card of one without a
    /// character).
    Combatant(CombatantId),
}

/// Where the encounter's drop zone leaves its hint for the drag chip.
const DROP_HINT: &str = "gm_encounter_drop_hint";

/// The drag payload of a roster member being dragged onto the encounter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DragMember(pub MemberId);

/// A line of the activity feed, newest first.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FeedRow {
    /// Unix ms.
    pub at: i64,
    /// Who or what it is about (shown in bold); may be empty.
    pub who: String,
    pub text: String,
    /// The authority refused the change.
    pub refused: bool,
    /// A note of the GM's (online campaigns show them in italics).
    pub note: bool,
    /// What Revert takes back (online campaigns): the character and the
    /// version.
    pub revert: Option<(chummer_sync::CharacterId, u64)>,
}

/// What the combatant card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Card {
    /// Combatant `i` of the encounter, without a character.
    AdHoc(usize),
    Member(MemberId),
    None,
}

/// The campaign's Save As dialog job (`bg`).
pub const SAVE_DIALOG: &str = "dialog:campaign-save";

/// Linked members a campaign save wrote: (member, file, `Doc::revision`
/// when the copy was taken).
pub type SavedLinked = Vec<(MemberId, PathBuf, u64)>;

/// The file writing of a campaign save ([`GmScreen::save_job`]).
pub type SaveJob = Box<dyn FnOnce() -> Result<SavedLinked, String> + Send>;

pub struct GmScreen {
    pub campaign: Campaign,
    pub path: Option<PathBuf>,
    /// Campaign-level changes (roster, encounters, notes) not yet saved.
    pub(crate) dirty: bool,
    live: BTreeMap<MemberId, Live>,
    /// Members whose character could not be loaded.
    errors: BTreeMap<MemberId, String>,
    pub(crate) selected: Option<MemberId>,
    encounter: usize,
    pub(crate) combatant: Option<CombatantId>,
    rng: Rng,
    copies: u32,
    confirm_remove: bool,
    /// The member whose Delete is being confirmed.
    pub(crate) delete_asked: Option<MemberId>,
    adhoc: (String, i32, u32),
    award: AwardForm,
    damage: DamageForm,
    pub(crate) kit: Option<KitForm>,
    critter: Option<crate::gm_ui::CritterWizard>,
    /// New character for the campaign (Add → New character).
    wizard: Option<crate::wizard::Wizard>,
    improvements: crate::improvement_ui::ImprovementsPanel,
    /// Member the improvement dialog is for.
    improvement_for: Option<MemberId>,
    /// Which window the dialogs show in (Workspace pop-outs).
    ws_dialogs: crate::workspace::popout::DialogHome,
    /// The dice rolls at the table (the GM's, and online the players'),
    /// newest first.
    rolls: Vec<GmRoll>,
    /// The last of the authority's rolls taken into `rolls`.
    rolls_seq: u64,
    /// The GM's next roll is shown to players (`Some`) or not, against
    /// the campaign's setting.
    next_open: Option<bool>,
    /// The member whose next roll pushes the limit.
    push: Option<MemberId>,
    /// The name being edited in place (Workspace), with the text typed
    /// so far.
    renaming: Option<(RenameAt, String)>,
    /// The online side, once the campaign is on a server.
    online: Option<online::GmOnline>,
    /// Why an online campaign opened without its online state.
    online_error: Option<String>,
    /// Where a local campaign runs: the server in this app (never saved
    /// in the file: its port changes each start).
    pub(crate) hosted: Option<chummer_core::campaign::ServerLink>,
    /// What the online side has to say (shown in the status bar).
    pub(crate) notice: Option<(String, bool)>,
    /// The Put online dialog, while open: the server picked.
    pub(crate) put_form: Option<Option<chummer_net::invite::ServerUrl>>,
    /// The chat's composer and its state.
    pub(crate) chat: crate::gm_screen::chat::ChatState,
    /// The right drawer's tab and filters.
    pub(crate) drawer: crate::gm_screen::drawer::DrawerState,
    /// The campaign page shown (a tab of the campaign's space).
    pub(crate) page: crate::gm_screen::drawer::GmPage,
    /// The server's chat lines as last copied: (the replica's chat
    /// revision, the lines, posts not taken yet).
    chat_cache: (u64, Vec<chummer_sync::msg::ChatLine>, usize),
    /// An NPC's attack just rolled: (who, what, hits), for the "ask for
    /// Defense" prompt above the chat.
    pub(crate) counter: Option<(String, String, i32)>,
    pub(crate) chat_focus: bool,
    /// Save the campaign file at the next frame (it now names a server).
    pub(crate) save_now: bool,
    /// The encounter's typed-in initiative adjustment.
    adjust_form: crate::init_adjust::AdjustForm,
    /// The boards' tabs (the open one's canvas, the others' kept).
    pub(crate) boards: boards::BoardsState,
    /// The battle maps' tabs.
    pub(crate) battle: boards::BoardsState,
    /// The side panel of the boards, maps and city is shown (else folded
    /// to a strip on the right).
    pub(crate) side_open: bool,
    /// Boards and battle maps shown as the players see them (to look only).
    pub(crate) view_players: bool,
    /// A page to go to (and open as a tab): a board just duplicated.
    pub(crate) go_page: Option<crate::gm_screen::drawer::GmPage>,
    /// The City map tab: the city, once its folder is known.
    pub(crate) city: Option<crate::citymap::CityMap>,
    pub(crate) city_error: Option<String>,
    /// Combat on the battle maps: the action wheel, targeting, the tray.
    pub(crate) combat: crate::combat::CombatUi,
}

/// The member's document, wherever it is.
fn doc_mut<'a>(live: &'a mut BTreeMap<MemberId, Live>, views: &'a mut [CharacterView], id: MemberId) -> Option<&'a mut Doc> {
    if let Some(d) = live.get_mut(&id).and_then(|l| l.doc.as_mut()) {
        return Some(d);
    }
    views.iter_mut().find(|v| v.campaign_member == Some(id)).map(CharacterView::doc_mut)
}

impl GmScreen {
    /// A member's document (tests).
    #[cfg(test)]
    pub(crate) fn member_doc_mut<'a>(&'a mut self, views: &'a mut [CharacterView], id: MemberId) -> Option<&'a mut Doc> {
        doc_mut(&mut self.live, views, id)
    }

    /// The open battle map as shown (tests).
    #[cfg(test)]
    pub(crate) fn open_battle(&self) -> chummer_core::campaign::scene::Scene {
        let id = self.battle.open.expect("a battle map");
        self.board_scenes().into_iter().find(|s| s.id == id).expect("the battle map")
    }

    /// Change the open battle map as the app does (through the server
    /// when online; tests).
    #[cfg(test)]
    pub(crate) fn edit_battle<R>(&mut self, f: impl FnOnce(&mut chummer_core::campaign::scene::Scene) -> R) -> R {
        let old = self.open_battle();
        let mut s = old.clone();
        let r = f(&mut s);
        self.scene_replace(&old, s);
        r
    }
}

impl GmScreen {
    /// The campaign member whose character has item `guid`.
    pub(crate) fn member_with_item(&self, views: &[CharacterView], guid: &str) -> Option<MemberId> {
        self.campaign.members.iter().map(|m| m.id).find(|id| doc_ref(&self.live, views, *id).is_some_and(|d| chummer_core::items::edit::find(d, guid).is_some()))
    }
}

fn doc_ref<'a>(live: &'a BTreeMap<MemberId, Live>, views: &'a [CharacterView], id: MemberId) -> Option<&'a Doc> {
    live.get(&id).and_then(|l| l.doc.as_ref()).or_else(|| views.iter().find(|v| v.campaign_member == Some(id)).map(CharacterView::doc))
}

/// A new file for campaign `name` in the Campaigns folder (made if
/// missing): `<name>.chummercampaign`, numbered when taken.
pub(crate) fn campaign_file_for(name: &str) -> Result<PathBuf, String> {
    let dir = chummer_core::paths::user_dir(chummer_core::paths::UserDir::Campaigns).ok_or("no folder for campaigns")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not make {}: {e}", crate::app_io::shown_name(&dir)))?;
    Ok(free_file(&dir, name))
}

fn free_file(dir: &Path, name: &str) -> PathBuf {
    let clean: String = name.trim().chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let stem = if clean.trim_matches(['.', ' ']).is_empty() { "Campaign".to_owned() } else { clean };
    let mut p = dir.join(format!("{stem}.{}", campaign::EXTENSION));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} {n}.{}", campaign::EXTENSION));
        n += 1;
    }
    p
}

impl GmScreen {
    /// A member's character as the GM screen holds it (not one open in a
    /// tab).
    #[cfg(test)]
    pub(crate) fn test_doc_mut(&mut self, id: MemberId) -> Option<&mut Doc> {
        self.live.get_mut(&id).and_then(|l| l.doc.as_mut())
    }

    fn with(campaign: Campaign, path: Option<PathBuf>) -> GmScreen {
        GmScreen {
            campaign,
            path,
            dirty: false,
            live: BTreeMap::new(),
            errors: BTreeMap::new(),
            selected: None,
            encounter: 0,
            combatant: None,
            rng: Rng::from_time(),
            copies: 4,
            confirm_remove: false,
            delete_asked: None,
            adhoc: (String::new(), 8, 1),
            award: Default::default(),
            damage: Default::default(),
            kit: None,
            critter: None,
            wizard: None,
            improvements: Default::default(),
            improvement_for: None,
            ws_dialogs: Default::default(),
            rolls: Vec::new(),
            rolls_seq: 0,
            next_open: None,
            push: None,
            renaming: None,
            online: None,
            online_error: None,
            hosted: None,
            notice: None,
            put_form: None,
            chat: Default::default(),
            drawer: Default::default(),
            page: Default::default(),
            chat_cache: (u64::MAX, Vec::new(), 0),
            counter: None,
            chat_focus: false,
            save_now: false,
            adjust_form: Default::default(),
            boards: Default::default(),
            battle: Default::default(),
            side_open: true,
            view_players: false,
            go_page: None,
            city: None,
            city_error: None,
            combat: Default::default(),
        }
    }

    /// File → New Campaign.
    pub fn new_campaign(name: &str) -> GmScreen {
        let mut c = Campaign::new(name);
        c.encounters.push(Encounter::new("Encounter 1"));
        let mut s = GmScreen::with(c, None);
        s.dirty = true;
        s
    }

    /// File → Open Campaign. Members whose character does not load are
    /// listed with the reason. A campaign on a server connects to it; its
    /// members' documents are backed by the server once their characters
    /// arrive.
    pub fn open(path: &Path, engine: &Arc<Engine>, net: &mut crate::online::Online) -> Result<GmScreen, String> {
        let mut s = GmScreen::open_local(path, engine)?;
        // A local campaign runs on the server in this app.
        if s.campaign.server.is_none() && net.hosts() {
            let (id, name) = (s.campaign.id, s.campaign.name.clone());
            let link = net.host(engine).and_then(|h| {
                let cid: chummer_net::invite::CampaignId = id.to_string().parse().map_err(|e| format!("{e}"))?;
                h.ensure(cid, &name)?;
                Ok(chummer_core::campaign::ServerLink { url: h.url().to_string(), public_url: String::new(), campaign: id.to_string() })
            });
            match link {
                Ok(l) => s.hosted = Some(l),
                Err(e) => s.online_error = Some(e),
            }
        }
        if let Err(e) = s.go_online(net, engine, &mut []) {
            // Still open the file: the GM can look at it.
            s.online_error = Some(e);
        }
        Ok(s)
    }

    fn open_local(path: &Path, engine: &Arc<Engine>) -> Result<GmScreen, String> {
        let c = Campaign::load(path).map_err(|e| e.to_string())?;
        let mut s = GmScreen::with(c, Some(path.to_owned()));
        s.rolls = s.campaign.rolls.iter().map(GmRoll::from_logged).collect();
        let base = path.parent().map(Path::to_owned);
        for m in s.campaign.members.clone() {
            match m.load_character(base.as_deref()) {
                Ok(ch) => s.insert(m.id, ch, engine),
                Err(e) => {
                    s.errors.insert(m.id, e.to_string());
                }
            }
        }
        Ok(s)
    }

    fn insert(&mut self, id: MemberId, ch: Character, engine: &Arc<Engine>) {
        let sheet = engine.sheet(&ch);
        self.live.insert(id, Live { doc: Some(Doc::with_author(ch, engine.clone(), AUTHOR)), sheet, seen: None, cursor: FeedCursor::default(), boosts: Vec::new() });
    }

    /// Add a member with its character; selects it.
    pub(crate) fn add_member(&mut self, m: Member, ch: Character, engine: &Arc<Engine>) -> MemberId {
        let id = self.campaign.add(m);
        self.insert(id, ch, engine);
        self.select_member(id);
        self.dirty = true;
        id
    }

    pub fn title(&self, views: &[CharacterView]) -> String {
        let name = if self.campaign.name.trim().is_empty() { "GM Screen".to_owned() } else { self.campaign.name.clone() };
        if self.is_dirty(views) {
            format!("{name} •")
        } else {
            name
        }
    }

    pub fn is_dirty(&self, views: &[CharacterView]) -> bool {
        // (On a server: its document is sent as it changes.)
        (self.dirty && !self.doc_mode()) || self.campaign.members.iter().any(|m| doc_ref(&self.live, views, m.id).is_some_and(|d| d.dirty))
    }

    /// Hand a member's document to a character tab.
    pub fn lend(&mut self, id: MemberId) -> Option<Doc> {
        self.live.get_mut(&id)?.doc.take()
    }

    /// Take a member's document back from a closed tab.
    pub fn give_back(&mut self, id: MemberId, doc: Doc) {
        if let Some(l) = self.live.get_mut(&id) {
            l.doc = Some(doc);
        }
    }

    /// Save to `path`: embedded members store their character, linked
    /// members are saved to their own files. What is quick (taking the
    /// characters into the campaign) happens now; the returned job writes
    /// the files (seconds: the campaign file is compressed) and runs on
    /// another thread. Hand its answer to [`GmScreen::saved`].
    pub fn save_job(&mut self, path: &Path, views: &mut [CharacterView]) -> SaveJob {
        let file = path.to_owned();
        self.campaign.rolls = self.rolls.iter().take(rolls::KEPT).map(GmRoll::to_logged).collect();
        let base = path.parent().map(Path::to_owned);
        let mut linked = Vec::new();
        for m in &mut self.campaign.members {
            let Some(doc) = doc_mut(&mut self.live, views, m.id) else { continue };
            match m.linked_path(base.as_deref()) {
                Some(p) => {
                    if doc.dirty {
                        linked.push((m.id, p.clone(), doc.revision(), doc.save_job(p)));
                    }
                    m.name = doc.display_name();
                }
                None => {
                    m.store_character(doc.ch());
                    doc.mark_saved();
                }
            }
        }
        let campaign = self.campaign.clone();
        self.path = Some(path.to_owned());
        self.dirty = false;
        Box::new(move || {
            let mut saved = Vec::new();
            for (id, p, revision, job) in linked {
                job().map_err(|e| format!("Could not save {}: {e}", crate::app_io::shown_name(&p)))?;
                saved.push((id, p, revision));
            }
            campaign.save(&file).map_err(|e| e.to_string())?;
            Ok(saved)
        })
    }

    /// A [`GmScreen::save_job`] finished: linked members it saved are no
    /// longer modified; on an error the campaign stays modified.
    pub fn saved(&mut self, views: &mut [CharacterView], r: Result<SavedLinked, String>) -> Result<(), String> {
        match r {
            Ok(saved) => {
                for (id, p, revision) in saved {
                    if let Some(d) = doc_mut(&mut self.live, views, id) {
                        d.saved(&p, revision);
                    }
                }
                Ok(())
            }
            Err(e) => {
                self.dirty = true;
                Err(e)
            }
        }
    }

    /// Where Save writes: the campaign's file, or `None` when a file must
    /// be asked for (the first time, or with `save_as`; see
    /// [`GmScreen::ask_file`]).
    pub fn save_target(&self, save_as: bool) -> Result<Option<PathBuf>, String> {
        Ok(match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => None,
        })
    }

    /// The Save As dialog, on its own thread: the answer is
    /// `bg::take::<Option<PathBuf>>(SAVE_DIALOG)`.
    pub fn ask_file(&self, ctx: &egui::Context) {
        let name = format!("{}.{}", self.campaign.name, campaign::EXTENSION);
        crate::bg::dialog(ctx, SAVE_DIALOG, move || rfd::FileDialog::new().add_filter("chummer-rs campaign", &[campaign::EXTENSION]).set_file_name(name).save_file());
    }

    /// Recompute every member's sheet at the next frame.
    pub fn resync(&mut self) {
        for l in self.live.values_mut() {
            l.seen = None;
        }
    }

    /// Recompute sheets and take new log entries into the feed for
    /// members whose character changed.
    ///
    /// [`GmScreen::resync`] makes the next call recompute every member,
    /// e.g. after the settings presets were reloaded.
    fn sync(&mut self, engine: &Engine, views: &[CharacterView]) {
        let GmScreen { live, campaign, rolls, .. } = self;
        for (id, l) in live.iter_mut() {
            let doc = match l.doc.as_ref() {
                Some(d) => d,
                None => match views.iter().find(|v| v.campaign_member == Some(*id)) {
                    Some(v) => v.doc(),
                    None => continue,
                },
            };
            let rev = doc.revision();
            if l.seen == Some(rev) {
                continue;
            }
            l.sheet = engine.sheet(doc);
            l.boosts = boosts::suggestions(doc, &l.sheet, &engine.store_for_character(doc));
            // A rename (here, in the member's tab or by its player) reaches
            // the roster and the encounters.
            let name = doc.display_name();
            campaign.set_member_name(*id, &name);
            for r in rolls.iter_mut().filter(|r| r.member == Some(*id) && r.who != name) {
                r.who = name.clone();
            }
            // An online campaign's feed is the authority's.
            if let Some(s) = doc.session() {
                campaign.absorb(*id, s.log(), &mut l.cursor);
            }
            l.seen = Some(rev);
        }
    }

    fn initiative_stats(&self, views: &[CharacterView], member: MemberId) -> Option<InitStats> {
        let l = self.live.get(&member)?;
        doc_ref(&self.live, views, member)?;
        let s = &l.sheet;
        Some(InitStats { base: s.initiative, dice: s.initiative_dice.max(1) as u32, edge: s.attr("EDG"), reaction: s.attr("REA"), intuition: s.attr("INT") })
    }

    /// Start of a frame: what arrived online, the mailbox,
    /// sheets and the feed of members that changed.
    /// The members' sheets and the feed (a popped-out panel while the
    /// campaign is behind another document).
    pub fn sheets_frame(&mut self, engine: &Arc<Engine>, views: &mut [CharacterView]) {
        crate::trace::time("gm sheets + feed", || self.sync(engine, views));
    }

    pub fn begin_frame(&mut self, engine: &Arc<Engine>, views: &mut [CharacterView], net: &mut crate::online::Online, shown: bool) {
        let mut notice = self.notice.take();
        crate::trace::time("gm online tick", || self.online_tick(net, engine, views, &mut notice));
        self.notice = notice;
        if shown {
            crate::trace::time("gm sheets + feed", || self.sync(engine, views));
        }
    }

    // ----- roster -----

    /// The roster grouped by kind.
    pub(crate) fn roster_rows(&self, views: &[CharacterView]) -> Vec<(MemberKind, Vec<RosterRow>)> {
        self.campaign
            .grouped()
            .into_iter()
            .map(|(k, ms)| {
                let rows = ms
                    .into_iter()
                    .map(|m| {
                        let tracks = match (self.live.get(&m.id), doc_ref(&self.live, views, m.id)) {
                            (Some(l), Some(d)) => Some(((chummer_core::play::ai::physical_filled(d), l.sheet.physical_cm), (chummer_core::play::ai::stun_filled(d), l.sheet.stun_cm))),
                            _ => None,
                        };
                        RosterRow {
                            id: m.id,
                            name: m.name.clone(),
                            who: [m.player.as_str(), m.group.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                            physical: tracks.map(|t| t.0),
                            stun: tracks.map(|t| t.1),
                            error: self.errors.get(&m.id).cloned(),
                            notes: m.notes.clone(),
                        }
                    })
                    .collect();
                (k, rows)
            })
            .collect()
    }

    pub(crate) fn select_member(&mut self, id: MemberId) {
        if self.selected != Some(id) {
            self.confirm_remove = false;
        }
        self.selected = Some(id);
        if let Some(e) = self.campaign.encounters.get(self.encounter) {
            self.combatant = e.combatants.iter().find(|c| c.member == Some(id)).map(|c| c.id);
        }
    }

    /// Add the character files picked in the Add menu, once loaded.
    pub(crate) fn take_picked(&mut self, engine: &Arc<Engine>, status: &mut Status) {
        for link in [false, true] {
            for (p, ch) in crate::campaign_ui::picked_characters(link) {
                self.add_loaded(&p, ch, link, engine, status);
            }
        }
    }

    fn add_loaded(&mut self, path: &Path, ch: Result<Character, String>, link: bool, engine: &Arc<Engine>, status: &mut Status) {
        match ch {
            Ok(ch) => {
                let m = if link { Member::linked(MemberKind::Player, path, &ch) } else { Member::embedded(MemberKind::Player, &ch) };
                self.add_member(m, ch, engine);
            }
            Err(e) => *status = Some((format!("{}: {e}", crate::app_io::shown_name(path)), true)),
        }
    }

    /// Make an open character tab a member: the tab keeps editing it.
    fn adopt(&mut self, v: &mut CharacterView) {
        let ch = v.ch();
        let m = match v.path() {
            Some(p) => Member::linked(MemberKind::Player, &p, ch),
            None => Member::embedded(MemberKind::Player, ch),
        };
        let sheet = v.sheet.clone();
        let id = self.campaign.add(m);
        self.live.insert(id, Live { doc: None, sheet, seen: None, cursor: FeedCursor::default(), boosts: Vec::new() });
        v.campaign_member = Some(id);
        self.select_member(id);
        self.dirty = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn member_fields(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language, views: &mut [CharacterView], status: &mut Status, action: &mut Option<Action>) {
        let Some(id) = self.selected.filter(|id| self.campaign.member(*id).is_some()) else { return };
        ui.separator();
        let mut changed = false;
        let mut name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
        egui::Grid::new("gm_member").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label(lang.tr("Name"));
            let has_doc = doc_ref(&self.live, views, id).is_some();
            if ui.add_enabled_ui(has_doc, |ui| widgets::text_field(ui, &mut name, "", ui.available_width())).inner.changed() {
                if let Some(d) = doc_mut(&mut self.live, views, id) {
                    let cmd = campaign::rename_command(d.ch(), &name);
                    d.run(cmd, status);
                }
            }
            ui.end_row();
            let m = self.campaign.member_mut(id).expect("checked");
            ui.label(lang.tr("Type"));
            crate::combo::Combo::from_id_salt("gm_member_kind").selected_text(lang.tr(m.kind.as_str())).show_ui(ui, |ui| {
                for k in MemberKind::ALL {
                    let label = lang.tr(k.as_str());
                    changed |= crate::combo::selectable_value(ui, &mut m.kind, k, label).changed();
                }
            });
            ui.end_row();
            ui.label(lang.tr("Player"));
            changed |= widgets::text_field(ui, &mut m.player, "", ui.available_width()).changed();
            ui.end_row();
            changed |= self.owner_row(ui, lang, id);
            let m = self.campaign.member_mut(id).expect("checked");
            ui.label(lang.tr("Group"));
            changed |= widgets::text_field(ui, &mut m.group, "", ui.available_width()).changed();
            ui.end_row();
            ui.label(lang.tr("Notes"));
            let color = ui.visuals().text_color();
            changed |= dialog::text_area(ui, &mut m.notes, 2, color).changed();
            ui.end_row();
            ui.label("");
            changed |= widgets::check(ui, &mut m.visible_to_players, &lang.tr("Visible to players")).on_hover_text(lang.tr("For online campaigns")).changed();
            ui.end_row();
            ui.label(lang.tr("File"));
            match &m.character {
                campaign::MemberCharacter::Linked { path } => {
                    let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                    ui.add(egui::Label::new(RichText::new(file).weak()).truncate()).on_hover_text(path.display().to_string())
                }
                campaign::MemberCharacter::Embedded { .. } => ui.weak(lang.tr("In the campaign file")),
            };
            ui.end_row();
        });
        if let Some(e) = self.errors.get(&id) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        self.dirty |= changed;
        let loaded = self.live.contains_key(&id);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled_ui(loaded, |ui| widgets::button(ui, None, &lang.tr("Open"), Look::Secondary, BUTTON_H)).inner.clicked() {
                *action = Some(Action::Open(id));
            }
            let in_enc = self.campaign.encounters.get(self.encounter).is_some_and(|e| e.has_member(id));
            if ui.add_enabled_ui(loaded && !in_enc && !self.campaign.encounters.is_empty(), |ui| widgets::button(ui, None, &lang.tr("Add to encounter"), Look::Secondary, BUTTON_H)).inner.clicked() {
                self.add_to_encounter(id, views, true);
            }
        });
        ui.horizontal(|ui| {
            ui.label("×");
            let mut copies = i32::try_from(self.copies).unwrap_or(1);
            if widgets::num_stepper(ui, "gm_member_copies", &mut copies, 1, 20, &lang.tr("Fewer"), &lang.tr("More")).changed() {
                self.copies = u32::try_from(copies).unwrap_or(1);
            }
            let dup = ui.add_enabled_ui(loaded, |ui| widgets::button(ui, None, &lang.tr("Duplicate"), Look::Secondary, BUTTON_H)).inner;
            if dup.on_hover_text(lang.tr("Copies with new GUIDs and numbered names")).clicked() {
                self.duplicate(id, engine, views, status);
            }
        });
        ui.horizontal(|ui| {
            if !self.confirm_remove {
                if widgets::button(ui, Some(crate::workspace::icons::TRASH), &lang.tr("Remove"), Look::Danger, BUTTON_H).clicked() {
                    self.confirm_remove = true;
                }
            } else {
                ui.label(lang.tr("Remove from the campaign?"));
                if widgets::button(ui, None, &lang.tr("Yes"), Look::Danger, BUTTON_H).clicked() {
                    self.remove(id, views);
                }
                if widgets::button(ui, None, &lang.tr("No"), Look::Secondary, BUTTON_H).clicked() {
                    self.confirm_remove = false;
                }
            }
        });
    }

    pub(crate) fn duplicate(&mut self, id: MemberId, engine: &Arc<Engine>, views: &mut [CharacterView], status: &mut Status) {
        let Some(template) = self.campaign.member(id).cloned() else { return };
        let Some(ch) = doc_ref(&self.live, views, id).map(|d| d.ch().clone()) else { return };
        let ids = self.campaign.add_copies(engine, &template, &ch, self.copies);
        for nid in ids {
            if let Ok(c) = self.campaign.member(nid).expect("added").load_character(None) {
                self.insert(nid, c, engine);
            }
        }
        self.number_bare(&template.name, views, status);
        self.dirty = true;
    }

    /// Rename member `id` (its character's name, through a command, so
    /// it is undone, saved and synced as any edit). Returns whether it
    /// was renamed.
    pub(crate) fn rename_member(&mut self, id: MemberId, name: &str, views: &mut [CharacterView], status: &mut Status) -> bool {
        let name = name.trim();
        let Some(d) = doc_mut(&mut self.live, views, id) else { return false };
        if name.is_empty() || d.display_name() == name {
            return false;
        }
        let cmd = campaign::rename_command(d.ch(), name);
        if d.run(cmd, status).is_none() {
            return false;
        }
        let shown = d.display_name();
        self.campaign.set_member_name(id, &shown);
        self.dirty = true;
        true
    }

    /// Start editing a name in place, with the name it has now.
    pub(crate) fn start_rename(&mut self, at: RenameAt) {
        let name = match at {
            RenameAt::Roster(m) | RenameAt::Card(m) => self.campaign.member(m).map(|m| m.name.clone()),
            RenameAt::Combatant(c) => self.campaign.encounters.get(self.encounter).and_then(|e| e.index(c).map(|i| e.combatants[i].name.clone())),
        };
        self.renaming = name.map(|n| (at, n));
    }

    /// The text of the name being edited at `at`, if it is.
    pub(crate) fn renaming_at(&mut self, at: RenameAt) -> Option<&mut String> {
        self.renaming.as_mut().filter(|(a, _)| *a == at).map(|(_, t)| t)
    }

    /// The in-place name editor finished: `commit` (Enter, clicking
    /// away) renames, else (Esc) nothing changes.
    pub(crate) fn finish_rename(&mut self, commit: bool, views: &mut [CharacterView], status: &mut Status) {
        let Some((at, text)) = self.renaming.take() else { return };
        if !commit {
            return;
        }
        match at {
            RenameAt::Roster(m) | RenameAt::Card(m) => {
                self.rename_member(m, &text, views, status);
            }
            RenameAt::Combatant(c) => {
                if let Some(i) = self.campaign.encounters.get(self.encounter).and_then(|e| e.index(c)) {
                    self.rename_combatant(i, &text, views, status);
                }
            }
        }
    }

    /// Rename combatant `i` (one without a character; a member's
    /// combatant takes the member's name).
    pub(crate) fn rename_combatant(&mut self, i: usize, name: &str, views: &mut [CharacterView], status: &mut Status) {
        let Some(c) = self.campaign.encounters.get_mut(self.encounter).and_then(|e| e.combatants.get_mut(i)) else { return };
        match c.member {
            Some(m) => {
                self.rename_member(m, name, views, status);
            }
            None if !name.trim().is_empty() => {
                c.name = name.trim().to_owned();
                self.dirty = true;
            }
            None => {}
        }
    }

    /// Add a new character the GM made (a critter, a PACKS NPC) as a
    /// member, numbered when its name is taken: a second "Ganger" comes
    /// in as "Ganger 2" and the first becomes "Ganger 1". Selects it.
    pub(crate) fn add_numbered(&mut self, kind: MemberKind, ch: Character, engine: &Arc<Engine>, views: &mut [CharacterView], status: &mut Status) -> MemberId {
        let ch = self.unique_character(engine, ch);
        let name = ch.display_name();
        let id = self.add_member(Member::embedded(kind, &ch), ch, engine);
        self.number_bare(&name, views, status);
        id
    }

    /// A new member's character named so it can be told apart: a second
    /// "Ganger" comes in as "Ganger 2" (and the first becomes "Ganger
    /// 1", [`GmScreen::number_bare`]).
    fn unique_character(&mut self, engine: &Engine, mut ch: Character) -> Character {
        let name = ch.display_name();
        let unique = self.campaign.unique_name(&name);
        if unique != name {
            let env = chummer_core::command::Envelope::new(campaign::rename_command(&ch, &unique), self.rng.next_u64(), campaign::now_ms(), AUTHOR);
            // Setting a plain field cannot be refused.
            let _ = chummer_core::command::apply(&mut ch, engine, &env);
        }
        ch
    }

    /// Once numbered copies of `name` are in, the one still named just
    /// its base becomes "base 1" (an NPC, critter or the like in the
    /// campaign file; players and linked files keep their names).
    fn number_bare(&mut self, name: &str, views: &mut [CharacterView], status: &mut Status) {
        let base = campaign::strip_number(name).to_owned();
        let numbered = self.campaign.members.iter().any(|m| m.name.strip_prefix(base.as_str()).and_then(|r| r.strip_prefix(' ')).is_some_and(|n| n.parse::<u32>().is_ok()));
        if let Some(id) = self.campaign.unnumbered(&base).filter(|_| numbered) {
            self.rename_member(id, &format!("{base} 1"), views, status);
        }
    }

    fn remove(&mut self, id: MemberId, views: &mut [CharacterView]) {
        self.campaign.remove(id);
        self.live.remove(&id);
        self.errors.remove(&id);
        for v in views.iter_mut().filter(|v| v.campaign_member == Some(id)) {
            // The tab stays open as an ordinary character.
            v.campaign_member = None;
        }
        self.selected = None;
        self.confirm_remove = false;
        self.dirty = true;
    }

    /// Add a member to the current encounter; `select` shows its card.
    /// Members already in it are left out. During a round the member
    /// rolls initiative at once.
    pub(crate) fn add_to_encounter(&mut self, id: MemberId, views: &[CharacterView], select: bool) {
        if !self.can_join(id) {
            return;
        }
        let stats = self.initiative_stats(views, id);
        let name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
        let Some(e) = self.campaign.encounters.get_mut(self.encounter) else { return };
        let cid = e.join(Combatant::for_member(id, name), &mut self.rng, stats);
        if select {
            self.combatant = Some(cid);
            self.selected = Some(id);
        }
        self.dirty = true;
    }

    /// The encounter board (`body`) as the target of a roster member
    /// being dragged: outlined (no extra space, the layout stays), with a
    /// label over its foot saying what a drop does; a drop adds the member, as Add to encounter does.
    pub(crate) fn encounter_drop_zone(&mut self, ui: &mut egui::Ui, lang: &Language, views: &mut [CharacterView], body: impl FnOnce(&mut GmScreen, &mut egui::Ui, &mut [CharacterView])) {
        let Some(DragMember(id)) = egui::DragAndDrop::payload::<DragMember>(ui.ctx()).map(|p| *p) else {
            body(self, ui, views);
            return;
        };
        let th = crate::theme::current(ui.ctx());
        let (fill, edge, bad, text, chip) = (th.ws.well, th.ws.primary, th.ws.error, th.ws.text, th.ws.raised);
        let name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
        let hint: Result<String, String> = if self.can_join(id) {
            Ok(lang.tr_fmt("Add {0} to the encounter", &[&name]))
        } else if !self.live.contains_key(&id) {
            Err(lang.tr("The character did not load"))
        } else {
            Err(lang.tr_fmt("{0} is in the encounter already", &[&name]))
        };
        let back = ui.painter().add(egui::Shape::Noop);
        let inner = ui.scope(|ui| body(self, ui, views));
        let zone = inner.response.rect.expand(4.0);
        let over = ui.rect_contains_pointer(zone);
        let color = if !over { th.ws.divider } else if hint.is_ok() { edge } else { bad };
        ui.painter().set(back, egui::Shape::rect_filled(zone, egui::CornerRadius::same(6), fill));
        ui.painter().rect_stroke(zone, egui::CornerRadius::same(6), egui::Stroke::new(if over { 2.0_f32 } else { 1.0 }, color), egui::StrokeKind::Inside);
        let line = match &hint {
            Ok(t) => format!("{}  {t}", crate::workspace::icons::ARROW_BEND_DOWN_RIGHT),
            Err(t) => format!("{}  {t}", crate::workspace::icons::PROHIBIT),
        };
        // Over the zone's foot, on a chip of its own.
        let tc = if hint.is_ok() { text } else { bad };
        let g = ui.painter().layout_no_wrap(line, egui::FontId::proportional(12.5), tc);
        let pill = egui::Rect::from_center_size(egui::pos2(zone.center().x, zone.bottom() - 18.0), g.size() + egui::vec2(20.0, 10.0));
        let p = ui.painter().with_clip_rect(zone);
        p.rect(pill, egui::CornerRadius::same(5), chip, egui::Stroke::new(1.0_f32, color), egui::StrokeKind::Inside);
        p.galley(pill.center() - g.size() / 2.0, g, tc);
        if over {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(DROP_HINT), hint.clone()));
            if hint.is_ok() && ui.input(|i| i.pointer.any_released()) {
                egui::DragAndDrop::clear_payload(ui.ctx());
                self.add_to_encounter(id, views, true);
            }
        }
    }

    /// The dragged member's chip under the pointer, with what a drop on
    /// the encounter would do. Drawn by the roster.
    pub(crate) fn drag_chip(&self, ctx: &egui::Context) {
        let Some(DragMember(id)) = egui::DragAndDrop::payload::<DragMember>(ctx).map(|p| *p) else { return };
        let Some(pos) = ctx.pointer_hover_pos() else { return };
        let hint: Option<Result<String, String>> = ctx.data_mut(|d| {
            let id = egui::Id::new(DROP_HINT);
            let hint = d.get_temp(id);
            d.remove::<Result<String, String>>(id);
            hint
        });
        let name = self.campaign.member(id).map(|m| m.name.clone()).unwrap_or_default();
        crate::workspace::table::drag_chip(ctx, &crate::theme::current(ctx).ws, pos, &name, hint.as_ref());
    }

    /// Whether member `id` can join the current encounter: loaded and not
    /// in it yet.
    pub(crate) fn can_join(&self, id: MemberId) -> bool {
        self.live.contains_key(&id) && self.campaign.encounters.get(self.encounter).is_some_and(|e| !e.has_member(id))
    }

    /// Add every member of `kind` not in the encounter yet; returns how
    /// many joined.
    pub(crate) fn add_kind_to_encounter(&mut self, kind: &MemberKind, views: &[CharacterView]) -> usize {
        let ids: Vec<MemberId> = self.campaign.members.iter().filter(|m| m.kind == *kind).map(|m| m.id).filter(|id| self.can_join(*id)).collect();
        for id in &ids {
            self.add_to_encounter(*id, views, false);
        }
        ids.len()
    }

    // ----- feed -----

    /// The activity feed, newest first: an online campaign's is the
    /// authority's with the GM's notes; otherwise the campaign's log.
    pub(crate) fn feed_rows(&self) -> Vec<FeedRow> {
        if let Some(rows) = self.online_rows() {
            return rows;
        }
        self.campaign
            .log
            .iter()
            .rev()
            .take(300)
            .map(|item| {
                let who = item.member.and_then(|m| self.campaign.member(m)).map(|m| m.name.as_str()).unwrap_or("");
                let who = if !who.is_empty() && !item.description.contains(who) { who.to_owned() } else { String::new() };
                FeedRow { at: item.at, who, text: item.description.clone(), refused: false, note: false, revert: None }
            })
            .collect()
    }

    // ----- encounter board -----

    /// What the card shows: the selected combatant, or the selected member.
    pub(crate) fn card(&self) -> Card {
        let enc = self.campaign.encounters.get(self.encounter);
        let combatant = enc.and_then(|e| self.combatant.and_then(|c| e.index(c)).map(|i| (e.combatants[i].member, i)));
        match combatant {
            Some((None, i)) => Card::AdHoc(i),
            Some((Some(m), _)) => Card::Member(m),
            None => match self.selected {
                Some(m) if self.live.contains_key(&m) => Card::Member(m),
                _ => Card::None,
            },
        }
    }

    /// Start the next combat round: everyone rolls.
    pub(crate) fn roll_initiative(&mut self, views: &[CharacterView]) {
        let stats: BTreeMap<MemberId, InitStats> = self.live.keys().filter_map(|id| Some((*id, self.initiative_stats(views, *id)?))).collect();
        let Some(e) = self.campaign.encounters.get_mut(self.encounter) else { return };
        e.new_round(&mut self.rng, |c| c.member.and_then(|m| stats.get(&m).copied()));
        self.dirty = true;
    }

    /// Add the combatant without a character typed in `adhoc`.
    pub(crate) fn add_adhoc(&mut self) {
        let Some(e) = self.campaign.encounters.get_mut(self.encounter) else { return };
        let c = Combatant::ad_hoc(self.adhoc.0.trim(), self.adhoc.1, self.adhoc.2, 10, 10);
        self.combatant = Some(c.id);
        e.combatants.push(c);
        if e.round > 0 {
            let i = e.combatants.len() - 1;
            e.reroll(i, &mut self.rng, None);
        }
        self.adhoc.0.clear();
        self.dirty = true;
    }

    /// Spend a member's Edge (Seize the Initiative, Blitz).
    fn spend_edge(&mut self, member: Option<MemberId>, views: &mut [CharacterView]) {
        if let Some(d) = member.and_then(|m| doc_mut(&mut self.live, views, m)) {
            if d.created {
                let _ = d.apply(Command::SpendEdge);
            }
        }
    }

    /// Seize the Initiative for combatant `i` (spends 1 Edge).
    pub(crate) fn seize(&mut self, i: usize, views: &mut [CharacterView]) {
        let e = &mut self.campaign.encounters[self.encounter];
        e.combatants[i].seized = true;
        let m = e.combatants[i].member;
        self.spend_edge(m, views);
        self.dirty = true;
    }

    /// Blitz for combatant `i`: 5d6 (spends 1 Edge).
    pub(crate) fn blitz(&mut self, i: usize, views: &mut [CharacterView]) {
        let e = &mut self.campaign.encounters[self.encounter];
        e.blitz(i, &mut self.rng);
        let m = e.combatants[i].member;
        self.spend_edge(m, views);
        self.dirty = true;
    }

    /// The conditional initiative bonuses of combatant `i`'s character.
    #[cfg(test)]
    pub(crate) fn boosts_of(&self, i: usize) -> &[Suggestion] {
        let m = self.campaign.encounters.get(self.encounter).and_then(|e| e.combatants.get(i)).and_then(|c| c.member);
        m.and_then(|m| self.live.get(&m)).map_or(&[], |l| l.boosts.as_slice())
    }

    /// Add an initiative adjustment to combatant `i` (the order follows).
    pub(crate) fn adjust(&mut self, i: usize, a: InitAdjust) {
        let Some(e) = self.campaign.encounters.get_mut(self.encounter) else { return };
        e.adjust(i, a, &mut self.rng);
        self.dirty = true;
    }

    /// Take combatant `i`'s adjustment `k` away.
    pub(crate) fn unadjust(&mut self, i: usize, k: usize) {
        if self.campaign.encounters.get_mut(self.encounter).and_then(|e| e.unadjust(i, k)).is_some() {
            self.dirty = true;
        }
    }

    /// Show combatant `cid` on the card (and its member in the roster).
    pub(crate) fn select_combatant(&mut self, cid: CombatantId, member: Option<MemberId>) {
        self.combatant = Some(cid);
        if member.is_some() {
            self.selected = member;
        }
    }

    pub(crate) fn remove_combatant(&mut self, i: usize) {
        let e = &mut self.campaign.encounters[self.encounter];
        if self.combatant == Some(e.combatants[i].id) {
            self.combatant = None;
        }
        e.combatants.remove(i);
        self.dirty = true;
    }

    /// Damage to combatant `i` without a character: no soak.
    pub(crate) fn damage_adhoc(&mut self, i: usize, a: Attack) {
        let c = &mut self.campaign.encounters[self.encounter].combatants[i];
        let t = c.track.get_or_insert_with(Default::default);
        let tracks = Tracks { physical: t.physical, stun: t.stun, overflow: 0, physical_filled: t.physical_filled, stun_filled: t.stun_filled };
        let r = campaign_ui::resolve(&mut self.rng, a, Defender::default(), tracks, false);
        t.physical_filled = r.physical_filled;
        t.stun_filled = r.stun_filled;
        let line = format!("{} {}", c.name, r.text);
        self.campaign.note(None, AUTHOR, line);
        self.dirty = true;
    }

    /// Damage to member `id`, soaked as its sheet says, in the feed.
    pub(crate) fn damage_member(&mut self, id: MemberId, a: Attack, views: &mut [CharacterView], status: &mut Status) {
        let Some(sheet) = self.live.get(&id).map(|l| l.sheet.clone()) else { return };
        let GmScreen { live, rng, damage, campaign, .. } = self;
        let Some(doc) = doc_mut(live, views, id) else { return };
        let (t, r) = campaign_ui::damage_character(rng, a, doc, &sheet, damage.soak_roll);
        campaign.note(Some(id), AUTHOR, r.text.clone());
        for c in campaign_ui::damage_commands(&t, &r) {
            doc.run(c, status);
        }
    }

    /// Give or take karma or nuyen (the award form) to member `id`.
    pub(crate) fn award_member(&mut self, id: MemberId, gain: bool, views: &mut [CharacterView], status: &mut Status) {
        let cmd = self.award.command(gain);
        let Some(doc) = doc_mut(&mut self.live, views, id) else { return };
        if doc.run(cmd, status).is_some() {
            self.award.note.clear();
        }
    }

    /// Open the custom improvement dialog for member `id`.
    pub(crate) fn add_improvement(&mut self, id: MemberId, engine: &Arc<Engine>, views: &[CharacterView], lang: &Language) {
        let Some(doc) = doc_ref(&self.live, views, id) else { return };
        let store = engine.store_for_character(doc);
        self.improvements.open_create(&store, lang, "GM");
        self.improvement_for = Some(id);
    }

    // ----- windows -----

    fn windows(&mut self, ctx: &egui::Context, engine: &Arc<Engine>, lang: &Language, views: &mut [CharacterView], status: &mut Status) {
        if let Some(w) = self.wizard.as_mut() {
            match w.show(ctx, engine, lang) {
                crate::wizard::WizardResult::Open => {}
                crate::wizard::WizardResult::Cancel => self.wizard = None,
                crate::wizard::WizardResult::Created(ch) => {
                    self.add_numbered(MemberKind::Player, *ch, engine, views, status);
                    self.wizard = None;
                }
            }
        }
        if let Some(w) = self.critter.as_mut() {
            match w.show(ctx, engine, lang) {
                crate::gm_ui::CritterResult::Open => {}
                crate::gm_ui::CritterResult::Cancel => self.critter = None,
                crate::gm_ui::CritterResult::Created(ch) => {
                    let kind = if ch.field("metatypecategory").contains("Spirit") { MemberKind::Spirit } else { MemberKind::Critter };
                    self.add_numbered(kind, *ch, engine, views, status);
                    self.critter = None;
                }
            }
        }
        if let Some(k) = self.kit.as_mut() {
            match k.window(ctx, engine, lang) {
                None => {}
                Some(None) => self.kit = None,
                Some(Some(req)) => match campaign::kit_npc(engine, &req.metatype, &req.kit_xml, &req.name, &self.campaign.default_settings) {
                    Ok(ch) => {
                        let mut m = Member::embedded(MemberKind::Npc, &ch);
                        if req.count > 1 {
                            m.name = req.name.clone();
                            let ids = self.campaign.add_copies(engine, &m, &ch, req.count);
                            for nid in &ids {
                                if let Ok(c) = self.campaign.member(*nid).expect("added").load_character(None) {
                                    self.insert(*nid, c, engine);
                                }
                            }
                            if let Some(first) = ids.first() {
                                self.select_member(*first);
                            }
                            self.number_bare(&req.name, views, status);
                            self.dirty = true;
                        } else {
                            self.add_numbered(MemberKind::Npc, ch, engine, views, status);
                        }
                        self.kit = None;
                    }
                    Err(e) => k.fail(e),
                },
            }
        }
        if let Some(id) = self.improvement_for {
            let GmScreen { live, improvements, .. } = self;
            if let Some(doc) = doc_mut(live, views, id) {
                let store = engine.store_for_character(doc);
                let settings = engine.settings().resolve_for(doc).cloned();
                improvements.window(ctx, doc, &store, settings.as_ref(), lang);
            } else {
                self.improvement_for = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_feed_encounter_and_card() {
        let Ok(engine) = Engine::load() else { return };
        let engine = Arc::new(engine);
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
        let ch = Character::load(&p).unwrap();
        let mut gm = GmScreen::new_campaign("Test");
        let mut views: Vec<CharacterView> = Vec::new();
        assert_eq!(gm.card(), Card::None);
        let mut m = Member::embedded(MemberKind::Player, &ch);
        m.player = "Anna".into();
        let id = gm.add_member(m, ch.clone(), &engine);
        let npc = gm.add_member(Member::embedded(MemberKind::Npc, &ch), ch, &engine);
        assert_eq!(gm.card(), Card::Member(npc), "adding selects the member");
        // The roster: grouped by kind, with player and damage.
        doc_mut(&mut gm.live, &mut views, id).unwrap().apply(Command::SetPhysicalDamage { filled: 3 }).unwrap();
        gm.sync(&engine, &views);
        let rows = gm.roster_rows(&views);
        let (kind, players) = &rows[0];
        assert_eq!(*kind, MemberKind::Player);
        let r = &players[0];
        assert_eq!((r.name.as_str(), r.who.as_str()), ("Munin", "Anna"));
        assert_eq!(r.physical.map(|p| p.0), Some(3));
        assert!(r.condition().starts_with("P 3/"));
        // The feed: newest first, the member named once.
        let feed = gm.feed_rows();
        assert_eq!(feed[0].text, "Set physical damage to 3");
        assert_eq!(feed[0].who, "Munin");
        assert!(feed.iter().all(|f| f.revert.is_none()), "no Revert offline");
        // The encounter: players only, then an ad-hoc combatant on the card.
        gm.add_kind_to_encounter(&MemberKind::Player, &views);
        assert_eq!(gm.campaign.encounters[0].combatants.len(), 1);
        gm.roll_initiative(&views);
        assert_eq!(gm.campaign.encounters[0].round, 1);
        assert!(gm.campaign.encounters[0].combatants[0].score > 0);
        gm.adhoc = ("Ganger".into(), 8, 1);
        gm.add_adhoc();
        assert_eq!(gm.card(), Card::AdHoc(1));
        gm.damage_adhoc(1, Attack::parse("4P").unwrap());
        assert_eq!(gm.campaign.encounters[0].combatants[1].track.as_ref().unwrap().physical_filled, 4);
        // Seizing the initiative spends the player's Edge.
        let edge = |gm: &GmScreen| doc_ref(&gm.live, &[], id).unwrap().doc.get_i32("edgeused").unwrap_or(0);
        let before = edge(&gm);
        gm.seize(0, &mut views);
        assert!(gm.campaign.encounters[0].combatants[0].seized);
        assert_eq!(edge(&gm), before + 1);
        gm.remove_combatant(1);
        assert_eq!(gm.card(), Card::Member(npc), "the card falls back to the selected member");
        gm.roll_for(Some(id), "Munin", "Defense", 6, &mut views);
        assert!(gm.rolls[0].line(&Language::default()).starts_with("Munin: Defense 6d6 → "));
        assert_eq!(gm.last_roll(id).map(|r| r.roll.dice.len()), Some(6));
    }

    /// NPCs made from the same kit come in numbered; a rename goes
    /// through the character (undo, the feed) and reaches the encounter;
    /// members join the encounter once, rolling during a round.
    #[test]
    fn numbered_npcs_rename_and_join() {
        let Ok(engine) = Engine::load() else { return };
        let engine = Arc::new(engine);
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
        let ganger = campaign::named_copy(&engine, &Character::load(&p).unwrap(), "Ganger");
        let mut gm = GmScreen::new_campaign("Test");
        let mut views: Vec<CharacterView> = Vec::new();
        let mut status = None;
        let a = gm.add_numbered(MemberKind::Npc, ganger.clone(), &engine, &mut views, &mut status);
        assert_eq!(gm.campaign.member(a).unwrap().name, "Ganger", "the first keeps the kit's name");
        let b = gm.add_numbered(MemberKind::Npc, ganger.clone(), &engine, &mut views, &mut status);
        let c = gm.add_numbered(MemberKind::Npc, ganger, &engine, &mut views, &mut status);
        gm.sync(&engine, &views);
        let names: Vec<String> = [a, b, c].iter().map(|m| gm.campaign.member(*m).unwrap().name.clone()).collect();
        assert_eq!(names, ["Ganger 1", "Ganger 2", "Ganger 3"]);
        assert_eq!(doc_ref(&gm.live, &views, a).unwrap().display_name(), "Ganger 1", "renumbered on the character");
        // Joining: once each; Add all NPCs adds the rest.
        assert!(gm.can_join(a));
        gm.add_to_encounter(a, &views, true);
        gm.add_to_encounter(a, &views, true);
        assert_eq!(gm.campaign.encounters[0].combatants.len(), 1, "no member twice");
        assert_eq!(gm.card(), Card::Member(a), "a drop or a click shows the card");
        assert!(!gm.can_join(a));
        gm.roll_initiative(&views);
        assert_eq!(gm.add_kind_to_encounter(&MemberKind::Npc, &views), 2);
        assert!(gm.campaign.encounters[0].combatants.iter().all(|c| !c.rolled.is_empty()), "joining during a round rolls");
        // Rename: the character, the roster, the encounter and the feed.
        assert!(gm.rename_member(b, "  Ganger Boss ", &mut views, &mut status));
        assert!(!gm.rename_member(b, "   ", &mut views, &mut status), "no empty names");
        gm.sync(&engine, &views);
        assert_eq!(doc_ref(&gm.live, &views, b).unwrap().display_name(), "Ganger Boss");
        assert_eq!(gm.campaign.member(b).unwrap().name, "Ganger Boss");
        let row = gm.campaign.encounters[0].combatants.iter().find(|x| x.member == Some(b)).unwrap();
        assert_eq!(row.name, "Ganger Boss");
        assert!(gm.feed_rows().iter().any(|f| f.text.contains("Ganger Boss")), "{:?}", gm.feed_rows());
        gm.roll_for(Some(b), "Ganger Boss", "Defense", 4, &mut views);
        // In place: Esc keeps the name, Enter renames.
        gm.start_rename(RenameAt::Roster(c));
        *gm.renaming_at(RenameAt::Roster(c)).unwrap() = "Lookout".into();
        gm.finish_rename(false, &mut views, &mut status);
        assert_eq!(gm.campaign.member(c).unwrap().name, "Ganger 3");
        gm.start_rename(RenameAt::Combatant(gm.campaign.encounters[0].combatants[2].id));
        *gm.renaming.as_mut().map(|(_, t)| t).unwrap() = "Lookout".into();
        gm.finish_rename(true, &mut views, &mut status);
        assert_eq!(gm.campaign.member(c).unwrap().name, "Lookout", "a member's combatant renames the member");
        // Undo takes the rename back everywhere.
        doc_mut(&mut gm.live, &mut views, b).unwrap().undo();
        gm.sync(&engine, &views);
        assert_eq!(gm.campaign.member(b).unwrap().name, "Ganger 2");
        assert!(gm.campaign.encounters[0].combatants.iter().any(|x| x.name == "Ganger 2"));
        assert_eq!(gm.last_roll(b).unwrap().who, "Ganger 2", "its rolls follow the name");
        // Push the Limit: Edge added with the Rule of Six, 1 Edge spent.
        let (left, rating) = gm.edge_left(a, &views);
        assert!(rating > 0 && left > 0);
        gm.push = Some(a);
        gm.roll_for(Some(a), "Ganger 1", "Pistols", 6, &mut views);
        let r = &gm.rolls[0];
        assert_eq!(r.rec.edge, Some(rating as u32));
        assert!(r.roll.dice.len() >= (6 + rating) as usize);
        assert_eq!(gm.push, None, "for one roll");
        assert_eq!(gm.edge_left(a, &views).0, left - 1);
    }

    /// Initiative adjustments: suggested from the character, on the
    /// board, saved with the campaign.
    #[test]
    fn initiative_adjustments_save_with_the_campaign() {
        let Ok(engine) = Engine::load() else { return };
        let engine = Arc::new(engine);
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Ocelot2.0.chum5");
        let ch = Character::load(&p).unwrap();
        let mut gm = GmScreen::new_campaign("Test");
        let views: Vec<CharacterView> = Vec::new();
        gm.add_member(Member::embedded(MemberKind::Player, &ch), ch, &engine);
        gm.sync(&engine, &views);
        gm.add_kind_to_encounter(&MemberKind::Player, &views);
        gm.adhoc = ("Guard".into(), 8, 1);
        gm.add_adhoc();
        gm.roll_initiative(&views);
        assert!(gm.boosts_of(1).is_empty(), "no character, no suggestions");
        let boost = gm.boosts_of(0).iter().find(|s| s.adjust.label.starts_with("Adrenaline Boost")).cloned().unwrap();
        let before = gm.campaign.encounters[0].combatants[0].score;
        gm.dirty = false;
        gm.adjust(0, boost.adjust.clone());
        assert!(gm.dirty);
        assert_eq!(gm.campaign.encounters[0].combatants[0].score, before + boost.adjust.score);
        let dir = std::env::temp_dir().join(format!("chummer-rs-gm-adjust-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.chummercampaign");
        let mut views = views;
        let written = gm.save_job(&path, &mut views)();
        gm.saved(&mut views, written).unwrap();
        let back = Campaign::load(&path).unwrap();
        assert_eq!(back.encounters[0].combatants[0].adjust, gm.campaign.encounters[0].combatants[0].adjust);
        gm.unadjust(0, 0);
        assert_eq!(gm.campaign.encounters[0].combatants[0].score, before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn members_lent_to_tabs_save_with_the_campaign() {
        let Ok(engine) = Engine::load() else { return };
        let engine = Arc::new(engine);
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
        let ch = Character::load(&p).unwrap();
        let mut gm = GmScreen::new_campaign("Test");
        let id = gm.add_member(Member::embedded(MemberKind::Player, &ch), ch, &engine);
        // Edit on the GM screen, then in a tab.
        let mut views: Vec<CharacterView> = Vec::new();
        doc_mut(&mut gm.live, &mut views, id).unwrap().apply(Command::SetPhysicalDamage { filled: 2 }).unwrap();
        let mut v = CharacterView::from_doc(gm.lend(id).unwrap(), &engine);
        v.campaign_member = Some(id);
        views.push(v);
        doc_mut(&mut gm.live, &mut views, id).unwrap().apply(Command::SetStunDamage { filled: 4 }).unwrap();
        gm.sync(&engine, &views);
        assert!(gm.campaign.log.iter().any(|l| l.description == "Set stun damage to 4"));
        assert!(gm.is_dirty(&views));
        let dir = std::env::temp_dir().join(format!("chummer-rs-gm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.chummercampaign");
        // The files are written by the job (another thread in the app).
        gm.roll_for(Some(id), "Munin", "Defense", 6, &mut views);
        let written = gm.save_job(&path, &mut views)();
        gm.saved(&mut views, written).unwrap();
        assert!(!gm.is_dirty(&views));
        // The roll log is saved with the campaign and comes back.
        let reopened = GmScreen::open_local(&path, &engine).unwrap();
        assert_eq!(reopened.rolls(), gm.rolls());
        let hash = views[0].doc().session().unwrap().state_hash();
        gm.give_back(id, views.pop().unwrap().into_doc());
        let back = Campaign::load(&path).unwrap();
        let ch = back.member(id).unwrap().load_character(None).unwrap();
        assert_eq!((ch.physical_cm_filled, ch.stun_cm_filled), (2, 4));
        assert_eq!(chummer_core::command::state_hash(&ch), hash);
        assert!(gm.lend(id).is_some(), "the document came back from the tab");
    }
}
