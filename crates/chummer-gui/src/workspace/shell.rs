//! The Workspace shell: top bar (logo, menu, open documents, search,
//! sync state), sidebar (sections, undo/redo, settings, dark/light),
//! budget strip, page, inspector, status bar, pop-out windows and the
//! command palette. `App::workspace_update` draws a frame; the tool
//! windows and dialogs are `App::windows`.

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke};

use super::game_time::Room;
use super::palette::{self, Cmd, Entry, Kind, Target};
use super::popout::{self, Panel, PopKey};
use super::widgets::{self, Look};
use super::{icons, DocKey, NavGroup, NavItem, PanelId, Section, Space};
use crate::theme::{self, ThemeKind};
use crate::view::CharacterView;
use crate::{App, Home, Mdi};

const SIDEBAR_WIDTH: f32 = 200.0;
/// The chat panel of a character page, open.
const CHAT_WIDTH: f32 = 300.0;
/// The chat panel folded: a rail.
const RAIL_WIDTH: f32 = 40.0;
/// The palette's game-data index job (`bg`).
const PALETTE_INDEX: &str = "palette-index";
/// The undo/redo/settings/theme row under the sidebar, with its line.
const CLUSTER_HEIGHT: f32 = 43.0;

/// A tab of the top bar.
struct DocTab {
    doc: DocKey,
    /// A page tab (the campaign's Table, Players...): the section it
    /// shows; `None`: the document's tab.
    section: Option<Section>,
    icon: &'static str,
    name: String,
    /// Small text after the name ("Creation", "Career").
    note: String,
    closable: bool,
}

impl App {
    /// A frame of the Workspace layout.
    pub(crate) fn workspace_update(&mut self, ctx: &egui::Context) {
        // Ctrl+K: the app's search, everywhere (a battle map adds with
        // Shift+A).
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            if self.ws.palette.open {
                self.ws.palette.close();
            } else {
                self.ws.palette.show();
            }
        }
        if let Some(q) = self.gm.as_mut().and_then(|g| g.battle.canvas.want_search.take()) {
            self.ws.palette.show_with(&q);
        }
        self.shortcuts(ctx);
        self.ws_follow_join();
        self.ws_open_arrived();
        self.ws_navigate(ctx);
        self.ws_load_logo(ctx);
        let open = self.ws_docs();
        self.ws.pops.retain_docs(|d| open.contains(&d));
        let doc = self.ws_doc();
        self.ws_dialog_homes(doc);
        self.ws_restore_pops(ctx);
        // The open campaign follows its server whatever is in front (its
        // characters' tabs too); its sheets and feed when it is shown.
        {
            let engine = self.engine.clone();
            if let Some(gm) = self.gm.as_mut() {
                let _s = crate::trace::span("gm screen begin_frame");
                gm.begin_frame(&engine, &mut self.views, &mut self.online, doc == DocKey::Campaign);
            }
        }
        // A commlink message, said where the messenger is not on screen.
        let news = match doc {
            DocKey::Character(id) => self.ws_index(id).and_then(|i| self.views[i].comm_news(&self.lang)),
            _ => self.gm.as_mut().and_then(|g| g.comm_news(&self.lang)),
        };
        if let Some(line) = news {
            self.status = Some((line, false));
        }
        crate::trace::time("top bar", || self.ws_top_bar(ctx, doc));
        crate::trace::time("toasts", || self.ws_toasts(ctx));
        // The GM's chat in its own window: no sidebar.
        if !(doc == DocKey::Campaign && self.ws_gm_out(crate::gm_screen::workspace::Panel::Chat)) {
            crate::trace::time("sidebar", || self.ws_sidebar(ctx, doc));
        }
        // The Book pane, at the right of every page.
        self.book.pane(ctx, &self.lang, &self.pdfs, &mut self.status);
        match doc {
            // (The book has the whole window.)
            _ if self.book.fills() => {}
            DocKey::Character(id) => crate::trace::time("character page", || self.ws_character(ctx, id)),
            DocKey::Campaign => crate::trace::time("gm screen", || self.ws_campaign(ctx)),
            DocKey::Home => crate::trace::time("home", || self.ws_home(ctx)),
            DocKey::Joined(k) => self.ws_joined(ctx, k),
        }
        crate::trace::time("pop-outs", || self.ws_popped(ctx));
        crate::trace::time("palette", || self.ws_palette(ctx));
        self.ws_bring_dialog(ctx);
        self.ws_pin_dialog(ctx);
        if let Some(guid) = crate::gm_screen::boards::take_open_item(ctx) {
            self.ws_open_item_anywhere(&guid);
        }
    }

    /// Show item `guid` where it is: its character's tab (opening a
    /// campaign member when needed), on its page, selected.
    pub(crate) fn ws_open_item_anywhere(&mut self, guid: &str) {
        let find = |app: &Self| (0..app.views.len()).find_map(|i| app.views[i].ws_items(&app.lang).into_iter().find(|it| it.guid == guid).map(|it| (i, it.section)));
        let mut found = find(self);
        if found.is_none() {
            if let Some(m) = self.gm.as_ref().and_then(|g| g.member_with_item(&self.views, guid)) {
                self.open_member(m);
                found = find(self);
            }
        }
        match found {
            Some((i, section)) => {
                let id = self.views[i].ws_id();
                self.ws_select(DocKey::Character(id));
                self.ws.special.remove(&id);
                self.views[i].ws_show_item(section, guid);
            }
            None => self.status = Some((self.lang.tr("That item is not in an open character or the campaign any more."), true)),
        }
    }

    /// The Dice Roller: the chat in roll-log mode (no character): the
    /// rolls made here, `/r` and `/help`.
    pub(crate) fn dice_chat(&mut self, ui: &mut egui::Ui, height: f32) {
        use crate::gm_screen::chat::{self, ChatCtx, ChatDo, LocalLine};
        use crate::gm_screen::GmRoll;
        use chummer_sync::msg::ChatBody;
        let rolls: Vec<GmRoll> = self.dice.history().iter().filter_map(|e| e.record().map(|r| GmRoll { open: true, ..GmRoll::new("", None, r) })).collect();
        // (Nobody's sheet: just dice.)
        let cast = crate::gm_screen::command::Cast::default();
        let ctx = ChatCtx { lang: &self.lang, gm: false, online: false, lines: &[], rolls: &rolls, pending: 0, cast: &cast, mine: Vec::new(), names: Vec::new(), members: Vec::new(), players: Vec::new(), edge_ats: Vec::new(), soaks: Vec::new() };
        let now = chummer_core::campaign::now_ms();
        match chat::chat_ui(ui, &mut self.dice_chat, &ctx, height) {
            Some(ChatDo::Roll { orders, .. }) => {
                for o in orders {
                    let rec = o.ready.roll(self.dice.rng(), now, None);
                    self.dice.log_record(rec);
                }
            }
            Some(ChatDo::Expr(r)) => self.dice_chat.local.push(LocalLine { at: now, who: String::new(), body: ChatBody::Dice(r) }),
            Some(ChatDo::Text(t)) => self.dice_chat.local.push(LocalLine { at: now, who: String::new(), body: ChatBody::Text(t) }),
            Some(ChatDo::Emote(t)) => self.dice_chat.local.push(LocalLine { at: now, who: String::new(), body: ChatBody::Emote(t) }),
            _ => {}
        }
    }

    /// "Pin to board…": which of the campaign's boards (or a new one).
    fn ws_pin_dialog(&mut self, ctx: &egui::Context) {
        use crate::gm_screen::boards::{clear_pin, pending_pin};
        use chummer_core::campaign::scene::SceneKind;
        let Some(card) = pending_pin(ctx) else { return };
        let boards: Vec<(chummer_core::campaign::SceneId, String)> = self.gm.as_ref().map(|g| g.scene_names().into_iter().filter(|(k, _, _)| *k == SceneKind::Board).map(|(_, id, n)| (id, n)).collect()).unwrap_or_default();
        let has_gm = self.gm.is_some();
        let mut pick = None;
        let mut new = false;
        let mut close = false;
        let lang = &self.lang;
        crate::workspace::dialog::modal(ctx, "pin_to_board", 380.0, |ui| {
            let ws = theme::ws(ui);
            crate::workspace::dialog::heading(ui, &lang.tr("Pin to board"));
            ui.label(RichText::new(&card.title).font(widgets::bold(13.0)).color(ws.text));
            ui.label(RichText::new(lang.tr("A card with its title, key facts and text; who sees it is who sees the board.")).size(11.5).color(ws.muted));
            ui.add_space(6.0);
            if !has_gm {
                crate::workspace::dialog::note(ui, lang.tr("Open your campaign (as its GM) to pin to its boards."));
            } else {
                for (id, name) in &boards {
                    if widgets::list_row(ui, name, "", 28.0, true).clicked() {
                        pick = Some(*id);
                    }
                }
                if widgets::button(ui, Some(icons::PLUS), &lang.tr("New board"), Look::Secondary, 26.0).clicked() {
                    new = true;
                }
            }
            ui.add_space(6.0);
            crate::workspace::dialog::buttons(ui, |ui| {
                if crate::workspace::dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    close = true;
                }
            });
        });
        if new {
            if let Some(g) = self.gm.as_mut() {
                pick = Some(g.board_create(SceneKind::Board, &self.lang));
            }
        }
        if let (Some(id), Some(g)) = (pick, self.gm.as_mut()) {
            let name = g.scene_names().into_iter().find(|(_, i, _)| *i == id).map(|(_, _, n)| n).unwrap_or_default();
            g.board_pin(id, card);
            self.status = Some((self.lang.tr_fmt("Pinned to {0}", &[&name]), false));
            close = true;
        }
        if close {
            clear_pin(ctx);
        }
    }

    // ----- documents -----

    /// Every open document.
    fn ws_docs(&self) -> Vec<DocKey> {
        let mut out = vec![DocKey::Home];
        if self.gm.is_some() {
            out.push(DocKey::Campaign);
        }
        out.extend(self.online.joined.iter().filter(|c| !c.gm).map(|c| DocKey::Joined(super::space_key(&c.key))));
        out.extend(self.views.iter().map(|v| DocKey::Character(v.ws_id())));
        out
    }

    /// What to reopen at the next start: `library`, `gm:<campaign file>`
    /// or `player:<campaign key>` (the space shown now).
    pub(crate) fn ws_space_saved(&self) -> String {
        match self.ws_space_of(self.ws_doc()) {
            Space::Library => "library".into(),
            Space::Gm => self.gm.as_ref().and_then(|g| g.path.as_ref()).map_or_else(|| "library".into(), |p| format!("gm:{}", p.display())),
            Space::Player(k) => self.joined_index(k).map_or_else(|| "library".into(), |i| format!("player:{}", self.online.joined[i].key)),
        }
    }

    /// Back to the space saved by [`App::ws_space_saved`] (at start).
    pub(crate) fn ws_space_restore(&mut self, saved: &str) {
        if let Some(key) = saved.strip_prefix("player:") {
            let k = super::space_key(key);
            if self.joined_index(k).is_some() {
                self.home = Some(Home::Joined(k));
            }
        } else if let Some(p) = saved.strip_prefix("gm:") {
            let p = std::path::PathBuf::from(p);
            if p.is_file() {
                self.open_campaign(&p);
            }
        }
    }

    /// Each frame: a campaign just joined comes to the front.
    pub(crate) fn ws_follow_join(&mut self) {
        if let Some(key) = self.online.just_joined.take() {
            self.home = Some(Home::Joined(super::space_key(&key)));
        }
    }

    /// The space a document belongs to.
    fn ws_space_of(&self, doc: DocKey) -> Space {
        match doc {
            DocKey::Home => Space::Library,
            DocKey::Campaign => Space::Gm,
            DocKey::Joined(k) => Space::Player(k),
            DocKey::Character(id) => match self.ws_index(id).map(|i| &self.views[i]) {
                Some(v) if v.campaign_member.is_some() => Space::Gm,
                Some(v) => match v.doc().player_key() {
                    Some((key, _)) => Space::Player(super::space_key(&key)),
                    None => Space::Library,
                },
                None => Space::Library,
            },
        }
    }

    /// The space's own page to show when switching to it.
    fn ws_space_home(space: &Space) -> DocKey {
        match space {
            Space::Library => DocKey::Home,
            Space::Gm => DocKey::Campaign,
            Space::Player(k) => DocKey::Joined(*k),
        }
    }

    /// The document in front.
    fn ws_doc(&self) -> DocKey {
        match self.mdi() {
            Mdi::Home(Home::Campaign) => DocKey::Campaign,
            Mdi::Home(Home::Joined(k)) => DocKey::Joined(k),
            Mdi::Home(_) => DocKey::Home,
            Mdi::Character(i) => DocKey::Character(self.views[i].ws_id()),
        }
    }

    fn ws_index(&self, id: u64) -> Option<usize> {
        self.views.iter().position(|v| v.ws_id() == id)
    }

    /// Back and Forward (the mouse's side buttons, Alt+Left and
    /// Alt+Right) move through the places visited; the place shown now
    /// is recorded.
    fn ws_navigate(&mut self, ctx: &egui::Context) {
        // (Over the Book pane, Back and Forward are the book's.)
        let typing = ctx.wants_keyboard_input() || crate::book_viewer::hovered(ctx);
        let (back, forward) = ctx.input_mut(|i| {
            let back = !typing && (i.pointer.button_pressed(egui::PointerButton::Extra1) || i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft));
            let forward = !typing && (i.pointer.button_pressed(egui::PointerButton::Extra2) || i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight));
            (back, forward)
        });
        let open = self.ws_docs();
        let exists = |p: &super::Place| open.contains(&p.0);
        let to = if back {
            self.ws.nav.back(exists)
        } else if forward {
            self.ws.nav.forward(exists)
        } else {
            None
        };
        if let Some((doc, section)) = to {
            self.ws_select(doc);
            self.ws_go(doc, section);
        }
        // Ctrl+1..9: the space's tabs.
        let n = ctx.input_mut(|i| {
            let keys = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9];
            keys.iter().position(|k| i.consume_key(egui::Modifiers::COMMAND, *k))
        });
        if let Some(n) = n {
            let doc = self.ws_doc();
            let space = self.ws_space_of(doc);
            if let Some(t) = self.ws_tabs(&space).into_iter().nth(n) {
                self.ws_select(t.doc);
                if let Some(s) = t.section {
                    self.ws_go(t.doc, s);
                }
            }
        }
        let doc = self.ws_doc();
        self.ws.nav.visit((doc, self.ws_section(doc)));
        let space = self.ws_space_of(doc);
        self.ws.last_in.insert(space, doc);
    }

    /// Bring a document to the front.
    pub(crate) fn ws_select(&mut self, d: DocKey) {
        match d {
            DocKey::Home => {
                self.home = Some(match self.ws.home {
                    Some(Section::DataBrowser) => Home::MasterIndex,
                    Some(Section::Settings(_)) => Home::Settings,
                    _ => Home::Roster,
                })
            }
            DocKey::Campaign => self.home = Some(Home::Campaign),
            DocKey::Joined(k) => self.home = Some(Home::Joined(k)),
            DocKey::Character(id) => {
                if let Some(i) = self.ws_index(id) {
                    self.select(Mdi::Character(i));
                }
            }
        }
    }

    /// The tabs of `space`: its own pages first, then its characters.
    fn ws_tabs(&self, space: &Space) -> Vec<DocTab> {
        let mut out = Vec::new();
        match space {
            Space::Library => {
                out.push(DocTab { doc: DocKey::Home, section: None, icon: icons::HOUSE, name: self.lang.tr("Home"), note: String::new(), closable: false });
                // Settings, while open: a tab of its own.
                if let Some(p) = self.ws.settings_part {
                    out.push(DocTab { doc: DocKey::Home, section: Some(Section::Settings(p)), icon: icons::GEAR_SIX, name: self.lang.tr("Settings"), note: String::new(), closable: true });
                }
            }
            Space::Gm => {
                if self.gm.is_some() {
                    use crate::gm_screen::drawer::GmPage;
                    let scenes = self.gm.as_ref().map(|g| g.scene_names()).unwrap_or_default();
                    let shared = self.gm.as_ref().map(|g| g.shared_scenes()).unwrap_or_default();
                    for &p in &self.ws.gm_tabs.0 {
                        // A page in its own window is not a tab.
                        if p.pops_out() && self.ws.pops.is_out(PopKey::new(DocKey::Campaign, PanelId::Gm(crate::gm_screen::workspace::Panel::Page(p)))) {
                            continue;
                        }
                        // A board's tab is named after it (one of another
                        // campaign, or deleted, is not shown).
                        let name = match p {
                            GmPage::Scene(_, id) => match scenes.iter().find(|s| s.1 == id) {
                                Some(s) => s.2.clone(),
                                None => continue,
                            },
                            _ => self.lang.tr(p.label()),
                        };
                        let section = if p == GmPage::Table { Section::Campaign } else { Section::GmPage(p) };
                        // A board players see says so (R45).
                        let note = if matches!(p, GmPage::Scene(_, id) if shared.contains(&id)) { self.lang.tr("Shared") } else { String::new() };
                        // The commlink's says what is unread.
                        let unread = if p == GmPage::Commlink { self.gm.as_ref().map_or(0, |g| g.comm_unread()) } else { 0 };
                        let note = if unread > 0 { self.lang.tr_fmt("{0} new", &[&unread]) } else { note };
                        out.push(DocTab { doc: DocKey::Campaign, section: Some(section), icon: p.icon(), name, note, closable: p != GmPage::Table });
                    }
                }
            }
            Space::Player(k) => out.push(DocTab { doc: DocKey::Joined(*k), section: None, icon: icons::CLOUD, name: self.lang.tr("Campaign"), note: String::new(), closable: false }),
        }
        for v in &self.views {
            let doc = DocKey::Character(v.ws_id());
            if self.ws_space_of(doc) != *space {
                continue;
            }
            let mut name = v.doc().display_name();
            // (A local character is written as it changes: no mark.)
            if v.ch().dirty && v.campaign_member.is_some() {
                name.push_str(" •");
            }
            // A character that lives on a campaign's server (the GM's view
            // of a player's character, or a player's own): a cloud, and
            // "Live" (its changes show as they happen).
            let (icon, note) = if v.doc().is_online() { (icons::CLOUD, self.lang.tr("Live")) } else { (icons::USER, self.lang.tr(if v.ch().created { "Career" } else { "Creation" })) };
            // (Where the stash's things are prepared.)
            let (icon, name, note) = if v.is_stash() { (icons::PACKAGE, self.lang.tr("Prepare"), String::new()) } else { (icon, name, note) };
            out.push(DocTab { doc, section: None, icon, name, note, closable: true });
        }
        // The order the tabs were dragged into (new ones at the end).
        let order = &self.ws.tab_order;
        out.sort_by_key(|t| order.iter().position(|k| *k == (t.doc, t.section)).unwrap_or(usize::MAX));
        out
    }

    /// A space's name and icon, for the switcher.
    fn ws_space_title(&self, space: &Space) -> (&'static str, String) {
        match space {
            Space::Library => (icons::BOOKS, self.lang.tr("Library")),
            Space::Gm => (icons::USERS_THREE, self.gm.as_ref().map(|g| g.campaign.name.clone()).unwrap_or_default()),
            Space::Player(k) => (icons::CLOUD, self.joined_index(*k).map(|i| self.online.joined[i].name()).unwrap_or_default()),
        }
    }

    /// The GM's campaign files in the Campaigns folder, newest first.
    fn ws_campaign_files() -> Vec<std::path::PathBuf> {
        let Some(dir) = chummer_core::paths::user_dir(chummer_core::paths::UserDir::Campaigns) else { return Vec::new() };
        let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == chummer_core::campaign::EXTENSION))
            .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        files.into_iter().map(|(_, p)| p).collect()
    }

    /// The space switcher's menu: the library, the campaigns (yours as GM,
    /// joined ones), and making, opening or joining one.
    fn ws_space_menu(&self, ui: &mut egui::Ui, now: &Space) -> Option<SpaceDo> {
        let mut out = None;
        let ws = theme::ws(ui);
        ui.set_min_width(240.0);
        let item = |ui: &mut egui::Ui, on: bool, glyph: &str, text: &str, note: &str| {
            // (The note in a muted slot of its own, at the right.)
            let label = format!("{glyph}  {text}");
            let r = ui.add(egui::Button::selectable(on, RichText::new(label).size(12.5)).min_size(egui::vec2(ui.available_width(), 24.0)));
            if !note.is_empty() {
                ui.painter().text(egui::pos2(r.rect.right() - 8.0, r.rect.center().y), egui::Align2::RIGHT_CENTER, note, egui::FontId::proportional(11.5), ws.muted);
            }
            r
        };
        if item(ui, *now == Space::Library, icons::BOOKS, &self.lang.tr("Library"), "").clicked() {
            out = Some(SpaceDo::Go(Space::Library));
        }
        ui.separator();
        ui.label(widgets::overline(&self.lang.tr("Your campaigns (GM)"), &ws));
        let open = self.gm.as_ref().and_then(|g| g.path.clone());
        if let Some(gm) = &self.gm {
            if item(ui, *now == Space::Gm, icons::USERS_THREE, &gm.campaign.name, &self.lang.tr("open")).clicked() {
                out = Some(SpaceDo::Go(Space::Gm));
            }
        }
        for p in Self::ws_campaign_files().into_iter().filter(|p| Some(p) != open.as_ref()).take(12) {
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if item(ui, false, icons::USERS_THREE, &name, "").clicked() {
                out = Some(SpaceDo::OpenFile(p));
            }
        }
        let joined: Vec<(u64, String)> = self.online.joined.iter().filter(|c| !c.gm).map(|c| (super::space_key(&c.key), c.name())).collect();
        if !joined.is_empty() {
            ui.separator();
            ui.label(widgets::overline(&self.lang.tr("Joined (player)"), &ws));
            for (k, name) in joined {
                if item(ui, *now == Space::Player(k), icons::CLOUD, &name, "").clicked() {
                    out = Some(SpaceDo::Go(Space::Player(k)));
                }
            }
        }
        ui.separator();
        for c in [Cmd::NewCampaign, Cmd::OpenCampaign, Cmd::JoinCampaign] {
            if ui.add(egui::Button::new(format!("{}  {}", c.icon(), self.lang.tr(c.label()))).frame(false).min_size(egui::vec2(ui.available_width(), 24.0))).clicked() {
                out = Some(SpaceDo::Run(c));
            }
        }
        // The GM campaign: a backup of it, close.
        if self.gm.is_some() {
            let row = |ui: &mut egui::Ui, glyph: &str, text: String, short: &str| ui.add(egui::Button::new(format!("{glyph}  {text}")).shortcut_text(short).frame(false).min_size(egui::vec2(ui.available_width(), 24.0)));
            if row(ui, icons::EXPORT, self.lang.tr("Export the campaign…"), "").on_hover_text(self.lang.tr("A backup of everything: characters with their history, boards, chat, rolls, rules; Open Campaign brings it back")).clicked() {
                out = Some(SpaceDo::ExportCampaign);
            }
            if row(ui, icons::FOLDER_OPEN, self.lang.tr("Show backups folder"), "").on_hover_text(self.lang.tr("The copies of your campaigns kept on this computer")).clicked() {
                out = Some(SpaceDo::BackupsFolder);
            }
            if row(ui, icons::X, self.lang.tr("Close the GM campaign"), "").clicked() {
                out = Some(SpaceDo::CloseCampaign);
            }
        }
        if out.is_some() {
            ui.close();
        }
        out
    }

    /// Switch to `space`: its page last shown, else its own page.
    fn ws_go_space(&mut self, space: &Space) {
        let last = self.ws.last_in.get(space).copied().filter(|d| self.ws_docs().contains(d));
        self.ws_select(last.unwrap_or_else(|| Self::ws_space_home(space)));
    }

    /// Close a document's tab (asks first when it has unsaved changes).
    fn ws_close(&mut self, d: DocKey) {
        match d {
            DocKey::Home | DocKey::Joined(_) => {}
            DocKey::Campaign => {
                self.close_campaign(false);
            }
            DocKey::Character(id) => {
                if let Some(i) = self.ws_index(id) {
                    self.close_tab(i, false);
                }
            }
        }
    }

    fn ws_load_logo(&mut self, ctx: &egui::Context) {
        if self.ws.logo.is_some() {
            return;
        }
        if let Ok(img) = image::load_from_memory(super::logo_png(false)) {
            let img = img.into_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            self.ws.logo = Some(ctx.load_texture("chummer-rs logo", image, egui::TextureOptions::LINEAR));
        }
    }

    // ----- sections -----

    /// The section shown now (of the document in front).
    #[cfg(test)]
    pub(crate) fn ws_shown_section(&self) -> Section {
        self.ws_section(self.ws_doc())
    }

    /// The section the document shows.
    fn ws_section(&self, doc: DocKey) -> Section {
        match doc {
            DocKey::Home => match self.home {
                Some(Home::MasterIndex) => Section::DataBrowser,
                Some(Home::Settings) => Section::Settings(self.ws.settings_part.unwrap_or(crate::settings_page::Part::Appearance)),
                _ => Section::Home,
            },
            DocKey::Campaign => match self.gm.as_ref().map(|g| g.page) {
                Some(p) if p != crate::gm_screen::drawer::GmPage::Table => Section::GmPage(p),
                _ => Section::Campaign,
            },
            DocKey::Joined(_) => Section::Joined,
            DocKey::Character(id) => self.ws_index(id).map_or(Section::Page(crate::view::Tab::Common), |i| self.views[i].ws_current(self.ws.special.get(&id).copied())),
        }
    }

    /// Go to a section of a document.
    pub(crate) fn ws_go(&mut self, doc: DocKey, s: Section) {
        match doc {
            DocKey::Home => {
                self.home = Some(match s {
                    Section::DataBrowser => Home::MasterIndex,
                    Section::Settings(p) => {
                        self.ws.settings_part = Some(p);
                        Home::Settings
                    }
                    _ => Home::Roster,
                });
                self.ws.home = Some(s);
            }
            DocKey::Campaign => {
                if let Some(gm) = self.gm.as_mut() {
                    gm.page = match s {
                        Section::GmPage(p) => p,
                        _ => crate::gm_screen::drawer::GmPage::Table,
                    };
                    // Going to a closed page opens its tab again.
                    self.ws.gm_tabs.open(gm.page);
                    let page = gm.page;
                    self.ws.gm_recent.retain(|p| *p != page);
                    self.ws.gm_recent.insert(0, page);
                    self.ws.gm_recent.truncate(16);
                }
            }
            DocKey::Joined(_) => {}
            DocKey::Character(id) => {
                let Some(i) = self.ws_index(id) else { return };
                self.views[i].ws_go(s);
                if matches!(s, Section::Play | Section::Commlink | Section::History) {
                    self.ws.special.insert(id, (s, self.views[i].ws_tab()));
                } else {
                    self.ws.special.remove(&id);
                }
            }
        }
    }

    /// The sidebar's sections for a document.
    fn ws_nav(&self, doc: DocKey) -> Vec<NavGroup> {
        let item = |s: Section| NavItem { section: s, label: self.lang.tr(s.label()), badge: None, check: None };
        match doc {
            // On the Settings page: its parts (those the search finds).
            DocKey::Home if self.home == Some(Home::Settings) => {
                let dirty = self.settings_editor.dirty;
                let items = self
                    .settings_parts()
                    .into_iter()
                    .map(|p| NavItem { section: Section::Settings(p), label: self.lang.tr(p.label()), badge: None, check: (p == crate::settings_page::Part::HouseRules && dirty).then_some(false) })
                    .collect();
                vec![NavGroup { title: self.lang.tr("Settings"), items }]
            }
            DocKey::Home => vec![NavGroup { title: self.lang.tr("Library"), items: vec![item(Section::Home)] }, NavGroup { title: self.lang.tr("Reference"), items: vec![item(Section::DataBrowser)] }],
            DocKey::Campaign => vec![NavGroup { title: self.lang.tr("Campaign"), items: vec![item(Section::Campaign)] }],
            DocKey::Joined(_) => Vec::new(),
            DocKey::Character(id) => self.ws_index(id).map(|i| self.views[i].ws_nav(&self.lang)).unwrap_or_default(),
        }
    }

    // ----- top bar -----

    fn ws_top_bar(&mut self, ctx: &egui::Context, doc: DocKey) {
        let ws = theme::current(ctx).ws;
        let mut pick = None;
        let mut close = None;
        let mut pop_page = None;
        // Picked from the + menu's Recent.
        let mut open_target: Option<Target> = None;
        // A board's or battle map's tab menu: rename, duplicate, delete.
        let mut scene_do: Option<(&str, crate::gm_screen::drawer::GmPage)> = None;
        let mut run = None;
        let mut space_do = None;
        egui::TopBottomPanel::top("ws_top").exact_height(40.0).frame(egui::Frame::new().fill(ws.chrome).inner_margin(Margin::symmetric(10, 0))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let start = ui.cursor().min.x;
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(tex) = &self.ws.logo {
                    ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(24.0, 24.0)));
                }
                // The space switcher (where the app's name was: the window
                // title has it): the library or a campaign.
                let space = self.ws_space_of(doc);
                let (glyph, title) = self.ws_space_title(&space);
                let r = space_button(ui, glyph, &title).on_hover_text(format!("{}: {}", chummer_brand::DISPLAY, self.lang.tr("Switch between your library and your campaigns")));
                egui::Popup::menu(&r).show(|ui| space_do = self.ws_space_menu(ui, &space));
                // The tabs start over the page, past the sidebar.
                let sidebar = if doc == DocKey::Campaign && self.ws_gm_out(crate::gm_screen::workspace::Panel::Chat) {
                    0.0
                } else if matches!(doc, DocKey::Campaign | DocKey::Joined(_)) {
                    300.0
                } else {
                    SIDEBAR_WIDTH - 10.0
                };
                let used = ui.cursor().min.x - start;
                if used < sidebar {
                    ui.add_space(sidebar - used);
                }
                ui.spacing_mut().item_spacing.x = 2.0;
                let section = self.ws_section(doc);
                let tabs = self.ws_tabs(&space);
                let mut rects = Vec::new();
                // The tabs scroll in what the + button, the search and the
                // state leave; nothing is drawn over them.
                let (state_glyph, state_text, state_color) = self.ws_sync_state(doc);
                let state_w = widgets::text_width(ui, &state_text, &FontId::proportional(12.0)) + 30.0;
                // The in-game time of the campaign shown.
                let seat = self.ws_clock_seat(doc);
                if let Some((session, _)) = &seat {
                    self.ws.clock.read(session);
                }
                let clock_w = |ui: &egui::Ui, room| seat.as_ref().and_then(|(_, gm)| self.ws.clock.width(ui, &self.lang, *gm, room)).map_or(0.0, |w| w + 8.0);
                let clocks = [Room::Full, Room::Short, Room::Icon].map(|r| (r, clock_w(ui, r)));
                let whole = ui.available_width();
                // Before a tab is cut, the state's words go, then the field.
                let tabs_id = egui::Id::new("ws_tabs_width");
                let tabs_w = ui.data(|d| d.get_temp::<f32>(tabs_id)).unwrap_or(0.0) + PLUS_ROOM;
                // (The state's words go before the clock's.)
                let (clock_room, clock_w) = clocks.into_iter().find(|c| tabs_w + SEARCH_MIN + STATE_ICON + c.1 <= whole).unwrap_or(clocks[2]);
                let all = whole - clock_w;
                let words = tabs_w + SEARCH_MIN + state_w <= all;
                let field = tabs_w + SEARCH_MIN + STATE_ICON <= all;
                let reserve = PLUS_ROOM + if field { SEARCH_MIN } else { SEARCH_ICON } + if words { state_w } else { STATE_ICON };
                let shown = egui::Id::new("ws_tab_shown");
                let moved = ui.data(|d| d.get_temp::<(DocKey, Section)>(shown)) != Some((doc, section));
                ui.data_mut(|d| d.insert_temp(shown, (doc, section)));
                let mut tab_scroll = egui::ScrollArea::horizontal().id_salt("ws_tabs").max_width((all - reserve).max(60.0)).auto_shrink([true, true]);
                tab_scroll = tab_scroll.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL);
                let out = tab_scroll.show(ui, |ui| {
                    ui.style_mut().always_scroll_the_only_direction = true;
                    for t in &tabs {
                        // (Home's own tab is not on while Settings shows.)
                        let on = t.doc == doc
                            && match t.section {
                                None => !matches!(section, Section::Settings(_)),
                                Some(Section::Settings(_)) => matches!(section, Section::Settings(_)),
                                Some(s) => s == section,
                            };
                        let (r, closed) = doc_tab(ui, t, on, &self.lang.tr("Close"));
                        let k = (t.doc, t.section);
                        // The × or a middle click: the same close (it asks
                        // about unsaved changes).
                        if closed || (t.closable && r.middle_clicked()) {
                            close = Some(k);
                        } else if r.clicked() {
                            pick = Some(k);
                        }
                        if r.drag_started() {
                            self.ws.tab_drag = Some(k);
                        }
                        // Right click: a window of its own (a campaign page
                        // but the Table), close.
                        let page = match t.section {
                            Some(Section::GmPage(p)) if p.pops_out() => Some(p),
                            _ => None,
                        };
                        if page.is_some() || t.closable {
                            r.context_menu(|ui| {
                                if let Some(p) = page {
                                    if ui.button(format!("{}  {}", icons::ARROW_SQUARE_OUT, self.lang.tr("Open in a window"))).clicked() {
                                        pop_page = Some(p);
                                        ui.close();
                                    }
                                }
                                if let Some(Section::GmPage(sp @ crate::gm_screen::drawer::GmPage::Scene(..))) = t.section {
                                    if ui.button(format!("{}  {}", icons::PENCIL_SIMPLE, self.lang.tr("Rename"))).clicked() {
                                        scene_do = Some(("rename", sp));
                                        ui.close();
                                    }
                                    if ui.button(format!("{}  {}", icons::COPY, self.lang.tr("Duplicate"))).clicked() {
                                        scene_do = Some(("duplicate", sp));
                                        ui.close();
                                    }
                                    // Delete: confirmed in its own submenu.
                                    let red = crate::theme::ws(ui).error;
                                    ui.menu_button(RichText::new(format!("{}  {}", icons::TRASH, self.lang.tr("Delete…"))).color(red), |ui| {
                                        if ui.add(egui::Button::new(RichText::new(self.lang.tr("Delete for everyone (no undo)")).color(red))).clicked() {
                                            scene_do = Some(("delete", sp));
                                            ui.close();
                                        }
                                    });
                                    ui.separator();
                                }
                                if t.closable && ui.button(format!("{}  {}", icons::X, self.lang.tr("Close"))).clicked() {
                                    close = Some(k);
                                    ui.close();
                                }
                            });
                        }
                        if on && moved {
                            r.scroll_to_me(None);
                        }
                        rects.push((k, r.rect));
                    }
                });
                ui.data_mut(|d| d.insert_temp(tabs_id, out.content_size.x));
                // Dragging a tab over another moves it there.
                if let Some(k) = self.ws.tab_drag {
                    if ui.input(|i| i.pointer.any_down()) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if let Some(x) = ui.ctx().pointer_interact_pos().map(|p| p.x) {
                            let from = rects.iter().position(|(t, _)| *t == k);
                            let to = rects.iter().position(|(_, r)| x >= r.left() && x <= r.right());
                            if let (Some(from), Some(to)) = (from, to) {
                                if from != to {
                                    let mut order: Vec<_> = rects.iter().map(|(t, _)| *t).collect();
                                    let t = order.remove(from);
                                    order.insert(to, t);
                                    // Other spaces' tabs keep their places after.
                                    let rest: Vec<_> = self.ws.tab_order.iter().filter(|o| !order.contains(o)).copied().collect();
                                    order.extend(rest);
                                    self.ws.tab_order = order;
                                    // The page tabs' order is kept between sessions.
                                    let pages: Vec<_> = self.ws.tab_order.iter().filter_map(|(d, s)| match (d, s) {
                                        (DocKey::Campaign, Some(Section::Campaign)) => Some(crate::gm_screen::drawer::GmPage::Table),
                                        (DocKey::Campaign, Some(Section::GmPage(p))) => Some(*p),
                                        _ => None,
                                    }).collect();
                                    let mut open = self.ws.gm_tabs.0.clone();
                                    open.sort_by_key(|p| pages.iter().position(|q| q == p).unwrap_or(usize::MAX));
                                    self.ws.gm_tabs.0 = open;
                                }
                            }
                        }
                    } else {
                        self.ws.tab_drag = None;
                    }
                }
                ui.add_space(4.0);
                let r = widgets::icon_button(ui, icons::PLUS, 24.0).on_hover_text(self.lang.tr("Open or create"));
                egui::Popup::menu(&r).show(|ui| {
                    use crate::gm_screen::drawer::GmPage;
                    // New: a board or battle map (in a tab of its own), a
                    // character, a critter.
                    if space == Space::Gm {
                        use chummer_core::campaign::scene::SceneKind;
                        for (kind, label) in [(SceneKind::Board, "New board"), (SceneKind::Battle, "New battle map")] {
                            if ui.button(format!("{}  {}", GmPage::Scene(kind, Default::default()).icon(), self.lang.tr(label))).clicked() {
                                if let Some(gm) = self.gm.as_mut() {
                                    let id = gm.board_create(kind, &self.lang);
                                    pick = Some((DocKey::Campaign, Some(Section::GmPage(GmPage::Scene(kind, id)))));
                                }
                            }
                        }
                    }
                    if let Space::Player(k) = space {
                        if ui.button(format!("{}  {}", icons::USER_PLUS, self.lang.tr("Add a character to this campaign…"))).clicked() {
                            space_do = self.joined_index(k).map(SpaceDo::Bring);
                        }
                    }
                    for c in [Cmd::NewCharacter, Cmd::NewCritter] {
                        if ui.add(egui::Button::new(format!("{}  {}", c.icon(), self.lang.tr(c.label()))).shortcut_text(c.shortcut())).clicked() {
                            run = Some(c);
                        }
                    }
                    // Recent: pages and boards shown lately and files
                    // opened lately, that are not open now.
                    let recent = self.ws_recent(&space, 8);
                    if !recent.is_empty() {
                        ui.separator();
                        ui.label(widgets::overline(&self.lang.tr("Recent"), &crate::theme::ws(ui)));
                        for e in &recent {
                            if ui.button(format!("{}  {}", e.icon, e.title)).on_hover_text(&e.detail).clicked() {
                                open_target = Some(e.target.clone());
                            }
                        }
                    }
                    ui.separator();
                    if ui.add(egui::Button::new(format!("{}  {}", Cmd::Open.icon(), self.lang.tr(Cmd::Open.label()))).shortcut_text(Cmd::Open.shortcut())).on_hover_text(self.lang.tr("Search what the app knows, or open a file")).clicked() {
                        run = Some(Cmd::Open);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (glyph, text, color) = (state_glyph, state_text, state_color);
                    // No room for the words: the icon has them on hover.
                    let line = |a: &str, b: &str| if words { format!("{a}  {b}") } else { glyph.to_owned() };
                    match space {
                        // A character's or the campaign's problem (a joined one's too): a
                        // short chip; what happened and what to do in its popover.
                        _ if matches!(doc, DocKey::Character(_) | DocKey::Campaign) && glyph == icons::WARNING => {
                            let chip = egui::Button::new(RichText::new(line(glyph, &text)).size(12.0).color(color)).fill(color.gamma_multiply(0.12)).stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(0.6))).corner_radius(10.0);
                            let r = ui.add(chip).on_hover_text(self.lang.tr("What happened, and what to do"));
                            egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| match doc {
                                DocKey::Character(view) if self.ws_index(view).is_some_and(|i| self.views[i].doc().is_online()) => self.sync_popover(ui, view),
                                DocKey::Character(view) => self.autosave_popover(ui, view),
                                _ => self.campaign_doc_popover(ui),
                            });
                        }
                        // A joined campaign: the state opens its actions.
                        Space::Player(k) => {
                            let r = ui.add(egui::Button::new(RichText::new(line(&text, glyph)).size(12.0).color(color)).frame(false)).on_hover_text(self.lang.tr("Sync now, your invite link, leave"));
                            egui::Popup::menu(&r).show(|ui| {
                                if let Some(i) = self.joined_index(k) {
                                    let c = &self.online.joined[i];
                                    if ui.button(format!("{}  {}", icons::ARROWS_CLOCKWISE, self.lang.tr("Sync now"))).clicked() {
                                        c.session.sync_soon();
                                    }
                                    if ui.button(format!("{}  {}", icons::LINK, self.lang.tr("Copy invite link (it only works on this device)"))).clicked() {
                                        ui.ctx().copy_text(c.session.link().to_string());
                                    }
                                    ui.separator();
                                    let sure = self.ws.leave_sure == Some(k);
                                    let text = if sure { self.lang.tr("Click again to leave") } else { self.lang.tr("Leave the campaign…") };
                                    if ui.button(format!("{}  {text}", icons::SIGN_OUT)).on_hover_text(self.lang.tr("Stop syncing it here; your copy file stays")).clicked() {
                                        if sure {
                                            space_do = Some(SpaceDo::Leave(i));
                                            ui.close();
                                        } else {
                                            self.ws.leave_sure = Some(k);
                                        }
                                    }
                                }
                            });
                        }
                        _ => {
                            if words {
                                ui.label(RichText::new(text).size(12.0).color(color));
                                ui.label(icons::icon(glyph, 14.0, color));
                            } else {
                                ui.label(icons::icon(glyph, 14.0, color)).on_hover_text(text);
                            }
                        }
                    }
                    if let Some((session, gm)) = &seat {
                        self.ws.clock.ui(ui, &self.lang, session, *gm, clock_room);
                    }
                    ui.add_space(4.0);
                    if search_field(ui, &self.lang.tr("Search or run a command"), &self.lang.tr("Search"), field).clicked() {
                        self.ws.palette.show();
                    }
                });
            });
        });
        if let (Some((what, page)), Some(gm)) = (scene_do, self.gm.as_mut()) {
            if let crate::gm_screen::drawer::GmPage::Scene(kind, id) = page {
                match what {
                    "rename" => {
                        gm.board_rename_start(kind, id);
                        self.ws_go(DocKey::Campaign, Section::GmPage(page));
                    }
                    "duplicate" => {
                        if let Some(copy) = gm.board_duplicate(id, &self.lang) {
                            self.ws_go(DocKey::Campaign, Section::GmPage(crate::gm_screen::drawer::GmPage::Scene(kind, copy)));
                        }
                    }
                    _ => {
                        gm.board_delete(id);
                        self.ws.gm_tabs.close(page);
                        if self.gm.as_ref().is_some_and(|g| g.page == page) {
                            self.ws_go(DocKey::Campaign, Section::Campaign);
                        }
                    }
                }
            }
        }
        if let Some(t) = open_target {
            self.ws_target(ctx, t);
        }
        if let Some(p) = pop_page {
            self.ws.gm_tabs.open(p);
            self.ws.pops.pop_out_near(PopKey::new(DocKey::Campaign, PanelId::Gm(crate::gm_screen::workspace::Panel::Page(p))), ctx);
            if self.gm.as_ref().is_some_and(|g| g.page == p) {
                self.ws_go(DocKey::Campaign, Section::Campaign);
            }
        }
        if let Some((d, section)) = close {
            match section {
                // A page tab: it goes (+ brings it back).
                Some(Section::GmPage(p)) => {
                    self.ws.gm_tabs.close(p);
                    if self.gm.as_ref().is_some_and(|g| g.page == p) {
                        self.ws_go(DocKey::Campaign, Section::Campaign);
                    }
                }
                // Settings: the tab goes (a draft of house rules stays).
                Some(Section::Settings(_)) => {
                    self.ws.settings_part = None;
                    if self.home == Some(Home::Settings) {
                        self.ws_go(DocKey::Home, Section::Home);
                    }
                }
                _ => self.ws_close(d),
            }
        } else if let Some((d, section)) = pick {
            self.ws_select(d);
            if let Some(s) = section {
                self.ws_go(d, s);
            }
        }
        if let Some(c) = run {
            self.ws_run(ctx, c);
        }
        match space_do {
            Some(SpaceDo::Go(s)) => self.ws_go_space(&s),
            Some(SpaceDo::OpenFile(p)) => self.open_campaign(&p),
            Some(SpaceDo::Run(c)) => self.ws_run(ctx, c),
            Some(SpaceDo::CloseCampaign) => {
                self.close_campaign(false);
            }
            Some(SpaceDo::ExportCampaign) => self.export_campaign(),
            Some(SpaceDo::BackupsFolder) => self.open_folder(crate::backups::backups_dir()),
            Some(SpaceDo::Bring(i)) => self.ws.bring = Some(super::home::BringForm { campaign: i, search: String::new() }),
            Some(SpaceDo::Leave(i)) => {
                self.ws.leave_sure = None;
                self.online.leave(i);
                self.home = Some(Home::Roster);
            }
            None => {}
        }
    }

    /// Whose in-game time the top bar shows: the campaign's session, and
    /// whether we are its GM.
    fn ws_clock_seat(&self, doc: DocKey) -> Option<(chummer_sync::PlayerSession, bool)> {
        match doc {
            DocKey::Character(id) => self.views[self.ws_index(id)?].comm_seat().map(|(s, _, gm)| (s, gm)),
            DocKey::Campaign => self.gm.as_ref()?.notes_session().map(|s| (s, true)),
            DocKey::Joined(k) => self.joined_index(k).map(|i| (self.online.joined[i].session.clone(), self.online.joined[i].gm)),
            DocKey::Home => None,
        }
    }

    /// The top bar's sync line: an icon, text and colour.
    fn ws_sync_state(&self, doc: DocKey) -> (&'static str, String, Color32) {
        let ws = theme::Theme::of(self.appearance.kind()).ws;
        match doc {
            DocKey::Character(id) => {
                let Some(v) = self.ws_index(id).map(|i| &self.views[i]) else { return (icons::FILE, String::new(), ws.muted) };
                match v.doc().sync_state() {
                    Some(s) if s.refused > 0 => (icons::WARNING, self.lang.tr("Refused"), ws.warning),
                    Some(s) if matches!(s.mode, Some(chummer_sync::SyncMode::Offline) | None) && s.pending > 0 => (icons::WARNING, self.lang.tr_fmt("Offline ({0} waiting)", &[&s.pending]), ws.warning),
                    Some(s) if s.pending > 0 => (icons::CLOUD_ARROW_UP, self.lang.tr_fmt("Sending {0}", &[&s.pending]), ws.accent),
                    Some(s) if matches!(s.mode, Some(chummer_sync::SyncMode::Offline) | None) => (icons::CLOUD_SLASH, self.lang.tr("Offline"), ws.muted),
                    Some(_) => (icons::CLOUD_CHECK, self.lang.tr("Synced"), ws.accent),
                    None if v.campaign_member.is_some() => (icons::USERS_THREE, self.lang.tr("Campaign"), ws.muted),
                    None => {
                        let (text, problem) = self.autosave_chip(id);
                        if problem {
                            (icons::WARNING, text, ws.warning)
                        } else {
                            (icons::CHECK_CIRCLE, text, ws.muted)
                        }
                    }
                }
            }
            DocKey::Campaign => match self.gm.as_ref() {
                Some(g) if g.doc_error().is_some() => (icons::WARNING, self.lang.tr("Couldn't save"), ws.warning),
                // Where it lives: this computer, or its server.
                Some(g) => match g.campaign.server.as_ref() {
                    Some(s) => (icons::CLOUD, self.lang.tr_fmt("{0} on {1}", &[&g.title(&self.views), &s.url.parse::<chummer_net::invite::ServerUrl>().map(|u| u.host().to_owned()).unwrap_or_else(|_| s.url.clone())]), ws.muted),
                    None => (icons::DESKTOP, self.lang.tr_fmt("{0} on this computer", &[&g.title(&self.views)]), ws.muted),
                },
                None => (icons::USERS_THREE, String::new(), ws.muted),
            },
            DocKey::Home => (icons::INFO, format!("chummer-rs {}", env!("CARGO_PKG_VERSION")), ws.muted),
            DocKey::Joined(k) => match self.joined_index(k) {
                Some(i) => match self.online.joined[i].session.last_mode() {
                    Some(chummer_sync::SyncMode::Online) => (icons::CLOUD_CHECK, self.lang.tr("Online"), ws.accent),
                    Some(chummer_sync::SyncMode::Offline) => (icons::CLOUD_SLASH, self.lang.tr("Offline"), ws.muted),
                    None => (icons::CLOUD_ARROW_UP, self.lang.tr("Connecting…"), ws.muted),
                },
                None => (icons::CLOUD_SLASH, String::new(), ws.muted),
            },
        }
    }

    // ----- status bar -----

    /// What the app says (a purchase, a save, an error) and the jobs
    /// running, as a toast at the bottom right over the page: a message
    /// goes after a few seconds (an error after longer, or with its ×);
    /// hovering keeps it. (There is no status bar: the file and its state
    /// are in the top bar.)
    fn ws_toasts(&mut self, ctx: &egui::Context) {
        let ws = theme::current(ctx).ws;
        let now = ctx.input(|i| i.time);
        // A new message (or the same one said again) starts its timer.
        let key = self.status.clone();
        if key != self.ws.toast.0 {
            self.ws.toast = (key.clone(), now);
        }
        let running = crate::bg::running();
        let shown = self.status.clone();
        if shown.is_none() && running.is_empty() {
            return;
        }
        let screen = ctx.content_rect();
        let mut close = false;
        let mut hovered = false;
        // Above the battle map's exchange tray when it is up (the cards
        // must stay readable), and the commlink's writing.
        let tray: Option<(egui::Rect, u64)> = ctx.data(|d| d.get_temp(egui::Id::new(crate::combat::TRAY_RECT)));
        // (Right-aligned with the tray, inside the map: not over the side
        // panel beside it.)
        let (dx, lift) = tray.filter(|(_, pass)| *pass + 1 >= ctx.cumulative_pass_nr()).map_or((16.0, 16.0), |(r, _)| ((screen.right() - r.right()).max(16.0), (screen.bottom() - r.top() + 8.0).max(16.0)));
        egui::Area::new(egui::Id::new("ws_toasts")).order(egui::Order::Foreground).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-dx, -lift)).interactable(true).show(ctx, |ui| {
            ui.set_max_width((screen.width() * 0.4).clamp(260.0, 480.0));
            ui.spacing_mut().item_spacing.y = 6.0;
            let frame = |ui: &mut egui::Ui, stroke: Color32, add: &mut dyn FnMut(&mut egui::Ui)| {
                egui::Frame::new()
                    .fill(ws.raised)
                    .stroke(egui::Stroke::new(1.0_f32, stroke))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(70) })
                    .show(ui, |ui| add(ui))
                    .response
            };
            if !running.is_empty() {
                frame(ui, ws.divider, &mut |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(12.0));
                        ui.label(widgets::text(running.join("\n"), widgets::Role::Caption, ws.text));
                    });
                });
            }
            if let Some((msg, error)) = &shown {
                let r = frame(ui, if *error { ws.error } else { ws.divider }, &mut |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(icons::icon(if *error { icons::WARNING } else { icons::INFO }, 14.0, if *error { ws.error } else { ws.accent }));
                        ui.add(egui::Label::new(widgets::text(msg.clone(), widgets::Role::Caption, ws.text)).wrap().selectable(false));
                    });
                });
                // A click puts it away.
                let r = ui.interact(r.rect, egui::Id::new("ws_toast_click"), egui::Sense::click());
                close = r.clicked();
                hovered = r.contains_pointer();
            }
        });
        // Gone after a while (longer for errors), unless the pointer is on it.
        if let Some((_, error)) = &shown {
            let life = if *error { 10.0 } else { 4.0 };
            if hovered {
                self.ws.toast.1 = now;
            }
            // (Tests keep it: their frames run faster than the clock.)
            let expired = now - self.ws.toast.1 > life && !crate::dice_anim::still();
            if close || expired {
                self.status = None;
                self.ws.toast = (None, now);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
    }

    // ----- sidebar -----

    fn ws_sidebar(&mut self, ctx: &egui::Context, doc: DocKey) {
        let ws = theme::current(ctx).ws;
        let current = self.ws_section(doc);
        let nav = self.ws_nav(doc);
        let mut go = None;
        let mut open_member = None;
        // The campaign chats (GM screen, a joined campaign) are wider; folded,
        // a rail.
        let chat_side = matches!(doc, DocKey::Campaign | DocKey::Joined(_));
        let rail = chat_side && self.ws.campaign_chat_folded;
        let width = if rail { RAIL_WIDTH } else if chat_side { 310.0 } else { SIDEBAR_WIDTH };
        let mut fold = false;
        let mut gm_action = None;
        // Exactly its width: a chat card a few pixels too wide would
        // otherwise widen the panel past its fill (an unpainted strip).
        egui::SidePanel::left("ws_sidebar").exact_width(width).resizable(false).frame(egui::Frame::new().fill(ws.chrome)).show(ctx, |ui| super::controls::contain(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 1.0);
            if rail {
                self.ws_chat_rail(ctx, ui, doc, true);
                return;
            }
            if let (DocKey::Campaign, Some(gm)) = (doc, self.gm.as_mut()) {
                let height = (ui.available_height() - CLUSTER_HEIGHT).max(40.0);
                let engine = self.engine.clone();
                let mut env = gm_env(&engine, &self.lang, &mut self.views, &mut self.status, &mut self.online, &mut self.ws.pops);
                gm_action = gm.ws_sidebar(ui, &mut env, height, Some(&mut fold));
                rule(ui, ws.divider);
                self.ws_cluster(ctx, ui);
                self.ws_chat_seen(doc);
                return;
            }
            if let DocKey::Joined(k) = doc {
                // A joined campaign: its chat, as on the GM screen.
                let height = (ui.available_height() - CLUSTER_HEIGHT).max(40.0);
                self.ws_joined_chat(ui, k, height);
                rule(ui, ws.divider);
                self.ws_cluster(ctx, ui);
                self.ws_chat_seen(doc);
                return;
            }
            self.ws_sidebar_header(ui, doc);
            // The sections scroll; the cluster stays at the bottom.
            let nav_height = (ui.available_height() - CLUSTER_HEIGHT).max(40.0);
            {
                {
                    egui::ScrollArea::vertical().id_salt("ws_nav").auto_shrink(false).max_height(nav_height).show(ui, |ui| {
                        egui::Frame::new().inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| {
                            for g in &nav {
                                if g.items.is_empty() {
                                    continue;
                                }
                                widgets::nav_heading(ui, &g.title);
                                for it in &g.items {
                                    let r = widgets::nav_item(ui, it.section == current, it.section.icon(), &it.label, it.badge);
                                    if let (Some(done), None) = (it.check, it.badge) {
                                        crate::view::paint_step_mark(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.rect.right() - 16.0, r.rect.center().y), egui::Vec2::splat(14.0)), done);
                                    }
                                    if r.clicked() {
                                        go = Some(it.section);
                                    }
                                }
                            }
                            match doc {
                                DocKey::Home if self.home != Some(Home::Settings) => {
                                    if widgets::nav_item(ui, false, icons::BOOKS, &self.lang.tr("Knowledge base"), None).on_hover_text(self.lang.tr("Definitions and rules from your books, and your house rules")).clicked() {
                                        crate::knowledge_ui::request(ui.ctx(), crate::knowledge_ui::Request::Open);
                                    }
                                }
                                DocKey::Campaign => {
                                    if let Some(gm) = &self.gm {
                                        widgets::nav_heading(ui, &self.lang.tr("Members"));
                                        for m in &gm.campaign.members {
                                            if widgets::nav_item(ui, false, crate::gm_screen::workspace::kind_icon(&m.kind), &m.name, None).on_hover_text(self.lang.tr("Open")).clicked() {
                                                open_member = Some(m.id);
                                            }
                                        }
                                    }
                                }
                                DocKey::Character(_) | DocKey::Joined(_) | DocKey::Home => {}
                            }
                            ui.add_space(6.0);
                        });
                    });
                }
            }
            rule(ui, ws.divider);
            self.ws_cluster(ctx, ui);
        }));
        if fold {
            self.ws.campaign_chat_folded = true;
        }
        if let Some(s) = go {
            self.ws_go(doc, s);
        }
        if let Some(id) = open_member {
            self.open_member(id);
        }
        self.gm_action(gm_action);
    }

    // ----- the chat panel -----

    /// Whether the chat panel is a rail: as the user left it, else on
    /// narrow windows.
    fn ws_chat_folded(&self, ctx: &egui::Context) -> bool {
        self.ws.chat_folded.unwrap_or(ctx.content_rect().width() < super::CHAT_AUTO_WIDTH)
    }

    /// The key of `doc`'s chat (for its unread count).
    fn ws_chat_key(doc: DocKey) -> u64 {
        match doc {
            DocKey::Campaign => 1,
            DocKey::Joined(k) => k,
            DocKey::Character(id) => id ^ 0x5eed_c4a7,
            DocKey::Home => 0,
        }
    }

    /// How many lines and rolls `doc`'s chat has.
    fn ws_chat_total(&self, doc: DocKey) -> usize {
        match doc {
            DocKey::Campaign => self.gm.as_ref().map_or(0, |g| g.chat_count()),
            DocKey::Joined(k) => {
                let local = self.ws.joined_chat.get(&k).map_or(0, |c| c.local.len());
                let server = self.joined_index(k).and_then(|i| self.online.joined[i].session.try_replica().map(|r| r.chat().len() + r.table_rolls().len())).unwrap_or(0);
                local + server
            }
            DocKey::Character(id) => self.ws_index(id).map_or(0, |i| self.views[i].ws_chat_count()),
            DocKey::Home => 0,
        }
    }

    /// The chat was shown: what it has now is read.
    fn ws_chat_seen(&mut self, doc: DocKey) {
        let n = self.ws_chat_total(doc);
        self.ws.chat_seen.insert(Self::ws_chat_key(doc), n);
    }

    /// The folded chat: a rail with the chat's button (its unread count
    /// on it); `cluster`: undo, redo, Settings and the theme under it
    /// (the GM screen's and a joined campaign's sidebar).
    fn ws_chat_rail(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, doc: DocKey, cluster: bool) {
        let ws = theme::current(ctx).ws;
        let total = self.ws_chat_total(doc);
        let seen = *self.ws.chat_seen.entry(Self::ws_chat_key(doc)).or_insert(total);
        let unread = total.saturating_sub(seen);
        let mut run = None;
        ui.vertical_centered(|ui| {
            ui.add_space(10.0);
            let r = widgets::icon_button(ui, icons::CHAT_CIRCLE_DOTS, 28.0);
            if unread > 0 {
                let text = if unread > 99 { "99+".to_owned() } else { unread.to_string() };
                let g = ui.painter().layout_no_wrap(text, egui::FontId::proportional(10.0), ws.on_primary);
                let c = r.rect.right_top() + egui::vec2(-3.0, 4.0);
                let half = egui::vec2((g.size().x / 2.0 + 4.0).max(8.0), 8.0);
                ui.painter().rect_filled(egui::Rect::from_center_size(c, half * 2.0), 8.0, ws.primary);
                ui.painter().galley(c - g.size() / 2.0, g, ws.on_primary);
            }
            let tip = if unread > 0 { self.lang.tr_fmt("Open the chat ({0} new)", &[&unread]) } else { self.lang.tr("Open the chat") };
            if r.on_hover_text(tip).clicked() {
                if cluster {
                    self.ws.campaign_chat_folded = false;
                } else {
                    self.ws.chat_folded = Some(false);
                }
            }
            if cluster {
                // Undo, redo, Settings and the theme, at the bottom.
                let room = ui.available_height() - 4.0 * 30.0 - 8.0;
                ui.add_space(room.max(8.0));
                let d = self.current().map(|i| self.views[i].doc());
                let (undo, redo) = (d.and_then(|d| d.undo_label()).map(str::to_owned), d.and_then(|d| d.redo_label()).map(str::to_owned));
                if ui.add_enabled_ui(undo.is_some(), |ui| widgets::icon_button(ui, icons::ARROW_U_UP_LEFT, 26.0)).inner.on_hover_text(self.lang.tr("Undo")).clicked() {
                    run = Some(Cmd::Undo);
                }
                if ui.add_enabled_ui(redo.is_some(), |ui| widgets::icon_button(ui, icons::ARROW_U_UP_RIGHT, 26.0)).inner.on_hover_text(self.lang.tr("Redo")).clicked() {
                    run = Some(Cmd::Redo);
                }
                if widgets::icon_button(ui, icons::GEAR_SIX, 26.0).on_hover_text(self.lang.tr("Settings")).clicked() {
                    run = Some(Cmd::Preferences);
                }
                let light = self.appearance.kind() == ThemeKind::Light;
                let (glyph, tip, cmd) = if light { (icons::MOON, self.lang.tr("Dark"), Cmd::Dark) } else { (icons::SUN, self.lang.tr("Light"), Cmd::Light) };
                if widgets::icon_button(ui, glyph, 26.0).on_hover_text(tip).clicked() {
                    run = Some(cmd);
                }
            }
        });
        if let Some(c) = run {
            self.ws_run(ctx, c);
        }
    }

    /// A character's chat panel, left of its page: its campaign's chat,
    /// or its roll log when it is in none; a rail when folded.
    fn ws_character_chat(&mut self, ctx: &egui::Context, i: usize) {
        let ws = theme::current(ctx).ws;
        let doc = DocKey::Character(self.views[i].ws_id());
        let folded = self.ws_chat_folded(ctx);
        let width = if folded { RAIL_WIDTH } else { CHAT_WIDTH };
        let mut fold = false;
        egui::SidePanel::left("ws_chat").exact_width(width).resizable(false).frame(egui::Frame::new().fill(ws.chrome)).show(ctx, |ui| super::controls::contain(ui, |ui| {
            if folded {
                self.ws_chat_rail(ctx, ui, doc, false);
                return;
            }
            let title = self.views[i].ws_chat_title(&self.lang);
            egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 10, bottom: 6 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, icons::CARET_DOUBLE_LEFT, 22.0).on_hover_text(self.lang.tr("Fold the chat")).clicked() {
                            fold = true;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(icons::icon(icons::CHAT_CIRCLE_DOTS, 15.0, ws.accent));
                            ui.add(egui::Label::new(RichText::new(title).font(widgets::bold(13.5)).color(ws.text)).truncate());
                        });
                    });
                });
            });
            let height = (ui.available_height() - 8.0).max(160.0);
            egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 6 }).show(ui, |ui| {
                self.views[i].ws_chat_body(ui, &self.lang, height);
            });
        }));
        if fold {
            self.ws.chat_folded = Some(true);
        }
        if !folded {
            self.ws_chat_seen(doc);
        }
    }

    /// The sidebar header: who or what the document is.
    fn ws_sidebar_header(&mut self, ui: &mut egui::Ui, doc: DocKey) {
        let ws = theme::ws(ui);
        let (avatar, name, about, mode) = match doc {
            DocKey::Character(id) => match self.ws_index(id) {
                Some(i) => {
                    let h = self.views[i].ws_header(&self.lang);
                    (h.initials, h.name, h.about, h.mode)
                }
                None => return,
            },
            DocKey::Campaign => match &self.gm {
                Some(gm) => (icons::USERS_THREE.to_owned(), gm.title(&self.views), self.lang.tr_fmt("{0} members", &[&gm.campaign.members.len()]), self.lang.tr("GM Screen")),
                None => return,
            },
            DocKey::Home if self.home == Some(Home::Settings) => (icons::GEAR_SIX.to_owned(), self.lang.tr("Settings"), self.lang.tr("This app on this computer"), String::new()),
            DocKey::Home => (icons::HOUSE.to_owned(), self.lang.tr("Home"), self.lang.tr("Your library"), String::new()),
            DocKey::Joined(k) => match self.joined_index(k) {
                Some(i) => (icons::CLOUD.to_owned(), self.online.joined[i].name(), self.lang.tr("Joined campaign"), self.lang.tr("Player")),
                None => return,
            },
        };
        let mut pop = false;
        let mut run = None;
        // The rules ignored for this character: (now, what to set).
        let ignoring = match doc {
            DocKey::Character(id) => self.ws_index(id).filter(|i| !self.views[*i].is_stash()).map(|i| self.views[i].ch().flag("ignorerules")),
            _ => None,
        };
        let mut set_ignore: Option<bool> = None;
        let ignored_tip = {
            let list: Vec<String> = chummer_core::command::IGNORED_BY_RULES_OFF.iter().map(|w| format!("• {}", self.lang.tr(w))).collect();
            format!("{}\n{}\n{}", self.lang.tr("Ignoring the rules switches off:"), list.join("\n"), self.lang.tr("Costs still count. Critters and NPCs made on the GM screen start this way."))
        };
        egui::Frame::new().inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(6), ws.well);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, &avatar, widgets::bold(12.0), ws.accent);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // Room for the campaign's pop-out button, a character's
                    // file menu.
                    ui.set_width(ui.available_width() - if matches!(doc, DocKey::Campaign | DocKey::Character(_)) { 26.0 } else { 0.0 });
                    ui.add(egui::Label::new(RichText::new(&name).font(widgets::bold(13.5)).color(ws.text)).truncate()).on_hover_text(&name);
                    if !about.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&about).size(11.5).color(ws.muted)).truncate()).on_hover_text(&about);
                    }
                    if !mode.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&mode).size(11.0).color(ws.accent)).truncate());
                    }
                    // Rules ignored: a chip that says so, with what that
                    // means on hover, and × to apply them again.
                    if ignoring == Some(true) {
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let r = widgets::tag(ui, &format!("{}  {}", icons::PROHIBIT, self.lang.tr("Rules ignored")), ws.warning, ws.warning);
                            r.on_hover_text(&ignored_tip);
                            if widgets::icon_button(ui, icons::X, 18.0).on_hover_text(self.lang.tr("Apply the rules again")).clicked() {
                                set_ignore = Some(false);
                            }
                        });
                    }
                });
                if doc == DocKey::Campaign {
                    let key = PopKey::new(DocKey::Campaign, PanelId::Activity);
                    let out = self.ws.pops.is_out(key);
                    let (glyph, tip) = if out { (icons::ARROW_SQUARE_IN, self.lang.tr("Dock back")) } else { (icons::ARROW_SQUARE_OUT, self.lang.tr("Pop out the activity feed")) };
                    pop = widgets::icon_button(ui, glyph, 22.0).on_hover_text(tip).clicked();
                }
                // A character's file: save, print, export, close (each
                // once, here; their shortcuts work anywhere).
                if let DocKey::Character(_) = doc {
                    let r = widgets::icon_button(ui, icons::DOTS_THREE_VERTICAL, 22.0).on_hover_text(self.lang.tr("Save, print, export, close"));
                    egui::Popup::menu(&r).show(|ui| {
                        let local = self.current().is_some_and(|i| !self.views[i].doc().is_online() && self.views[i].campaign_member.is_none());
                        for c in [Cmd::Save, Cmd::SaveAs, Cmd::RestoreOpened, Cmd::MoveToCampaign, Cmd::LocalCopy, Cmd::Print, Cmd::Export, Cmd::ExportChummer, Cmd::Close] {
                            // Local characters move to a campaign; a
                            // campaign's are copied out of it.
                            if (matches!(c, Cmd::RestoreOpened | Cmd::MoveToCampaign) && !local) || (c == Cmd::LocalCopy && local) {
                                continue;
                            }
                            if c == Cmd::Close {
                                ui.separator();
                                // Turned off from the chip it shows.
                                if ignoring == Some(false) && ui.button(format!("{}  {}", icons::PROHIBIT, self.lang.tr("Ignore the rules"))).on_hover_text(&ignored_tip).clicked() {
                                    set_ignore = Some(true);
                                }
                                ui.separator();
                            }
                            if ui.add(egui::Button::new(format!("{}  {}", c.icon(), self.lang.tr(c.label()))).shortcut_text(c.shortcut())).clicked() {
                                run = Some(c);
                            }
                        }
                    });
                }
            });
        });
        rule(ui, ws.divider);
        if pop {
            self.ws.pops.toggle(PopKey::new(DocKey::Campaign, PanelId::Activity), ui.ctx());
        }
        if let Some(c) = run {
            let ctx = ui.ctx().clone();
            self.ws_run(&ctx, c);
        }
        if let (Some(on), DocKey::Character(id)) = (set_ignore, doc) {
            if let Some(i) = self.ws_index(id) {
                self.views[i].doc_mut().set(chummer_core::command::Command::SetIgnoreRules { on });
            }
        }
    }

    /// The bottom-left cluster: Undo, Redo, Settings and the dark/light
    /// switch.
    fn ws_cluster(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let mut run = None;
        egui::Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let doc = self.current().map(|i| self.views[i].doc());
                let undo = doc.and_then(|d| d.undo_label()).map(str::to_owned);
                let redo = doc.and_then(|d| d.redo_label()).map(str::to_owned);
                let online = doc.is_some_and(crate::doc::Doc::is_online);
                let r = ui.add_enabled_ui(undo.is_some(), |ui| widgets::icon_button(ui, icons::ARROW_U_UP_LEFT, 26.0)).inner;
                let r = match &undo {
                    Some(w) => r.on_hover_text(format!("{}  (Ctrl+Z)", self.lang.tr_fmt("Undo: {0}", &[w]))),
                    None if online => r.on_disabled_hover_text(self.lang.tr(crate::doc::ONLINE_UNDO)),
                    None => r.on_disabled_hover_text(self.lang.tr("Undo")),
                };
                if r.clicked() {
                    run = Some(Cmd::Undo);
                }
                let r = ui.add_enabled_ui(redo.is_some(), |ui| widgets::icon_button(ui, icons::ARROW_U_UP_RIGHT, 26.0)).inner;
                let r = match &redo {
                    Some(w) => r.on_hover_text(format!("{}  (Ctrl+Y)", self.lang.tr_fmt("Redo: {0}", &[w]))),
                    None => r.on_disabled_hover_text(self.lang.tr("Redo")),
                };
                if r.clicked() {
                    run = Some(Cmd::Redo);
                }
                // Settings: the page (shown pressed while it shows).
                let on = self.ws_doc() == DocKey::Home && self.home == Some(Home::Settings);
                let r = widgets::icon_toggle(ui, icons::GEAR_SIX, on, 26.0).on_hover_text(self.lang.tr("Settings"));
                if r.clicked() {
                    run = Some(Cmd::Preferences);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let light = self.appearance.kind() == ThemeKind::Light;
                    let dark_tip = self.lang.tr("Dark");
                    let light_tip = self.lang.tr("Light");
                    if let Some(i) = widgets::segmented(ui, &[(icons::MOON, &dark_tip), (icons::SUN, &light_tip)], usize::from(light), 26.0) {
                        run = Some(if i == 0 { Cmd::Dark } else { Cmd::Light });
                    }
                });
            });
        });
        if let Some(c) = run {
            self.ws_run(ctx, c);
        }
    }

    // ----- a character -----

    fn ws_character(&mut self, ctx: &egui::Context, id: u64) {
        let Some(i) = self.ws_index(id) else { return };
        let ws = theme::current(ctx).ws;
        let engine = self.engine.clone();
        self.views[i].ws_track_dialogs(ctx);
        // The chat (its campaign's, or its roll log), left of the page.
        self.ws_character_chat(ctx, i);
        let mut changed = crate::trace::time("begin (online refresh)", || self.views[i].ws_begin());
        let mut roll = None;
        // Inspector (folded into the catalog's details strip on narrow
        // windows while the catalog is open).
        // (Less the Book pane's room when it is open.)
        let width = crate::book_viewer::room(ctx);
        let folded = self.views[i].ws_inspector_folded(width);
        // Narrow windows: hidden until asked for (its button is at the
        // end of the strip): opening by itself it left the page a strip.
        // At the table it waits for something picked that it shows (its
        // rolls are in the chat panel).
        let v = &self.views[i];
        let at_table = self.ws.special.get(&v.ws_id()).is_some_and(|(s, t)| matches!(s, Section::Play | Section::Commlink) && *t == v.ws_tab());
        let roomy = width >= super::INSPECTOR_AUTO_WIDTH;
        let picked = v.ws_has_item() || v.ws_selected().is_some() || (v.ws_creating() && !v.guided());
        // The item pages show the selected item under its row: the side
        // panel waits to be asked for.
        let item_page = v.ws_item_page(v.ws_tab()).is_some() && !at_table;
        let shown = if item_page { self.ws.inspector_items.unwrap_or(false) } else if at_table { self.ws.inspector.unwrap_or(false) || (picked && roomy) } else { self.ws.inspector.unwrap_or(roomy) };
        // The page's own buttons (pop it out, the side panel) sit at the
        // right end of the budget strip: no title row that only says
        // which section the sidebar already marks.
        let section = self.ws_section(DocKey::Character(id));
        let key = PopKey::new(DocKey::Character(id), PanelId::Section(section));
        let out = self.ws.pops.is_out(key);
        let mut toggle = false;
        let mut side = false;
        let panel_shown = shown;
        // Budget strip.
        egui::TopBottomPanel::top("ws_budget").exact_height(44.0).frame(egui::Frame::new().fill(ws.ground).inner_margin(Margin::symmetric(16, 0))).show(ctx, |ui| {
            let lang = &self.lang;
            budget_strip(ui, &mut self.views[i], &engine, lang, &self.pdfs, &mut self.status, 64.0, true, |ui| {
                let (glyph, tip) = if out { (icons::ARROW_SQUARE_IN, lang.tr("Dock back")) } else { (icons::ARROW_SQUARE_OUT, lang.tr("Pop this page out into its own window")) };
                toggle = widgets::icon_button(ui, glyph, 24.0).on_hover_text(tip).clicked();
                if !folded {
                    let tip = if panel_shown { lang.tr("Hide the side panel") } else if item_page { lang.tr("Show the side panel (karma, issues, history)") } else { lang.tr("Show the side panel (karma, issues, the selected item)") };
                    side = widgets::icon_toggle(ui, icons::SIDEBAR_SIMPLE, panel_shown, 24.0).on_hover_text(tip).clicked();
                }
            });
        });
        if !folded && shown {
        egui::SidePanel::right("ws_inspector").default_width(320.0).min_width(240.0).max_width(560.0).resizable(true).frame(egui::Frame::new().fill(ws.chrome)).show(ctx, |ui| {
            super::controls::contain(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ws_inspector_scroll").auto_shrink(false).show(ui, |ui| {
                    changed |= crate::trace::time("inspector", || self.ws_inspector(ui, i, &mut roll));
                });
            });
        });
        }
        if side {
            if item_page {
                self.ws.inspector_items = Some(!shown);
            } else {
                self.ws.inspector = Some(!shown);
            }
        }
        // The page.
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 8 })).show(ctx, |ui| {
            if out {
                widgets::card_frame(&ws).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle |= popout::placeholder(ui, &self.lang);
                });
            } else {
                // (With its scroll bar, in the margin.)
                let mut page = ui.max_rect();
                page.max.x += super::PAGE_BAR + 1.0;
                let _s = crate::trace::span(section.label());
                changed |= widgets::clip_to(ui, page, |ui| self.views[i].ws_page(ui, section, &engine, &self.lang, &self.pdfs, &mut self.status, &mut roll, &mut self.ws.pops));
            }
        });
        if toggle {
            self.ws.pops.toggle(key, ctx);
        }
        crate::trace::time("end (dialogs, recompute)", || self.views[i].ws_end(ctx, &engine, &self.lang, &self.pdfs, &mut self.status, changed));
        self.ws_after_character(ctx, i, roll);
    }

    /// What a character page asks the app for: the dice roller, opening
    /// a linked character, turning the guide off.
    fn ws_after_character(&mut self, ctx: &egui::Context, i: usize, roll: Option<u32>) {
        if let Some(card) = self.views[i].take_pin_request() {
            crate::gm_screen::boards::request_pin(ctx, card);
        }
        if let (Some(item), Some(m)) = (self.views[i].take_stash_request(), self.views[i].campaign_member) {
            if let Some(gm) = self.gm.as_mut() {
                gm.stash_take(&self.engine, m, &item, &self.lang);
            }
        }
        if let Some(pool) = roll {
            self.views[i].ws_roll_pool("", pool);
        }
        // A roll while the chat is folded: its result as a toast (the
        // rail counts it too); the page does not move.
        let n = self.views[i].ws_roll_count();
        let key = Self::ws_chat_key(DocKey::Character(self.views[i].ws_id()));
        let last = self.ws.chat_rolls.insert(key, n);
        if self.ws_chat_folded(ctx) && last.is_some_and(|l| n > l) {
            if let Some(line) = self.views[i].ws_last_roll_line(&self.lang) {
                self.status = Some((line, false));
            }
        }
        if let Some(p) = crate::relationships_ui::take_open_request(ctx) {
            self.open(&p);
        }
        if let Some(id) = crate::relationships_ui::take_open_member(ctx) {
            let key = self.views[i].doc().player_key().map(|k| k.0);
            if self.views[i].campaign_member.is_some() {
                if let Some(m) = crate::gm_screen::online::member_id(&id) {
                    self.open_member(m);
                }
            } else if let Some(n) = self.online.joined.iter().position(|c| Some(&c.key) == key.as_ref()) {
                self.open_player(n, id);
            }
        }
        if self.views.get_mut(i).is_some_and(CharacterView::take_guide_hidden) {
            self.set_guided(false);
        }
    }

    /// The inspector's sections for character `i`. Returns true if the
    /// character changed.
    fn ws_inspector(&mut self, ui: &mut egui::Ui, i: usize, roll: &mut Option<u32>) -> bool {
        let engine = self.engine.clone();
        let doc = DocKey::Character(self.views[i].ws_id());
        let key = |p| PopKey::new(doc, p);
        let on_versions_page = self.ws_section(doc) == Section::History;
        let lang = &self.lang;
        let mut changed = false;
        let v = &mut self.views[i];
        // Guided creation lists them on its Review & Finish page.
        if v.ws_creating() && !v.guided() {
            let (errors, warnings) = v.ws_issue_counts();
            Panel::inspector(key(PanelId::Issues), &lang.tr("Issues")).show(
                ui,
                &mut self.ws.pops,
                lang,
                |ui| {
                    if warnings > 0 {
                        widgets::badge(ui, theme::Badge { count: warnings, error: false });
                    }
                    if errors > 0 {
                        widgets::badge(ui, theme::Badge { count: errors, error: true });
                    }
                },
                |ui| v.ws_issues(ui, lang),
            );
        }
        // The item pages show it under its row instead.
        if v.ws_has_item() && v.ws_item_page(v.ws_tab()).is_none() {
            let mut close = false;
            Panel::inspector(key(PanelId::Item), &lang.tr("Item")).show(
                ui,
                &mut self.ws.pops,
                lang,
                |ui| close = widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Close")).clicked(),
                |ui| changed |= v.ws_item(ui, &engine, lang, &self.pdfs, &mut self.status),
            );
            if close {
                v.ws_close_item();
            }
        }
        if v.ws_selected().is_some() {
            let mut close = false;
            let title = v.ws_selected_title(lang);
            Panel::inspector(key(PanelId::Selected), &title).show(
                ui,
                &mut self.ws.pops,
                lang,
                |ui| close = widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Close")).clicked(),
                |ui| changed |= v.ws_selected_ui(ui, &engine, lang, &self.pdfs, &mut self.status, roll),
            );
            if close {
                v.ws_clear_selected();
            }
        }
        // The Karma & Nuyen page shows the same, larger.
        let on_karma_page = v.ws_tab() == crate::view::Tab::Karma;
        if !v.ws_creating() && !on_karma_page && !v.is_stash() {
            Panel::inspector(key(PanelId::Ledger), &lang.tr("Karma & Nuyen")).show(ui, &mut self.ws.pops, lang, |_| {}, |ui| changed |= v.ws_ledger_panel(ui, &engine, lang));
        }
        let title = if v.ws_creating() { lang.tr("Karma Summary") } else { lang.tr("Stats") };
        // (The stash is nobody: it has no numbers.)
        if !v.is_stash() {
            Panel::inspector(key(PanelId::Summary), &title).show(ui, &mut self.ws.pops, lang, |_| {}, |ui| changed |= v.ws_summary(ui, lang, roll));
        }
        // (Not beside its own page.)
        if !on_versions_page {
            Panel::inspector(key(PanelId::Recent), &lang.tr("Versions")).show(ui, &mut self.ws.pops, lang, |_| {}, |ui| changed |= v.ws_history(ui, lang));
        }
        changed
    }

    // ----- campaign and home -----

    fn ws_campaign(&mut self, ctx: &egui::Context) {
        let engine = self.engine.clone();
        let action = match self.gm.as_mut() {
            Some(gm) => {
                gm.ws_track_dialogs(ctx);
                let a = gm.ws_ui(ctx, &mut gm_env(&engine, &self.lang, &mut self.views, &mut self.status, &mut self.online, &mut self.ws.pops));
                if let Some(p) = gm.go_page.take() {
                    let s = if p == crate::gm_screen::drawer::GmPage::Table { Section::Campaign } else { Section::GmPage(p) };
                    self.ws_go(DocKey::Campaign, s);
                }
                a
            }
            None => {
                self.home = Some(Home::Roster);
                None
            }
        };
        self.gm_action(action);
    }

    /// What the GM screen asked for.
    fn gm_action(&mut self, action: Option<crate::gm_screen::Action>) {
        match action {
            Some(crate::gm_screen::Action::Open(id)) => self.open_member(id),
            Some(crate::gm_screen::Action::Stash(item)) => {
                self.open_member(chummer_core::campaign::STASH);
                if let Some(g) = item {
                    self.ws_open_item_anywhere(&g);
                } else if let Some(v) = self.views.iter_mut().find(|v| v.is_stash()) {
                    // (Its other pages are a character's.)
                    if v.ws_item_page(v.ws_tab()).is_none() {
                        v.ws_go(Section::Gear(0));
                    }
                }
            }
            None => {}
        }
    }

    fn ws_home(&mut self, ctx: &egui::Context) {
        if self.home == Some(Home::Settings) {
            let part = self.ws.settings_part.unwrap_or(crate::settings_page::Part::Appearance);
            self.settings_page(ctx, part);
        } else if self.home == Some(Home::MasterIndex) {
            let ws = theme::current(ctx).ws;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(Margin::symmetric(16, 12))).show(ctx, |ui| {
                ui.label(RichText::new(self.lang.tr("Master Index")).font(widgets::bold(17.0)).color(ws.text));
                ui.add_space(8.0);
                self.browser.ui(ui, &self.engine.store, &self.lang, &self.pdfs, &mut self.status);
            });
        } else {
            self.ws_home_page(ctx);
        }
    }

    // ----- pop-outs -----

    /// The title of a popped-out panel's window.
    fn ws_panel_title(&self, key: PopKey) -> String {
        let panel = match key.panel {
            PanelId::Section(s) => self.lang.tr(s.label()),
            PanelId::Issues => self.lang.tr("Issues"),
            PanelId::Item => self.lang.tr("Item"),
            PanelId::Summary => self.lang.tr("Summary"),
            PanelId::Recent => self.lang.tr("Versions"),
            PanelId::Selected => self.lang.tr("Selected"),
            PanelId::Ledger => self.lang.tr("Karma & Nuyen"),
            PanelId::Condition => self.lang.tr("Condition Monitor"),
            PanelId::Dice => self.lang.tr("Dice Roller"),
            PanelId::Initiative => self.lang.tr("Initiative tracker"),
            PanelId::Activity => self.lang.tr("Activity"),
            PanelId::Play(p) => self.lang.tr(p.title()),
            PanelId::Gm(p) => self.lang.tr(p.title()),
        };
        let doc = match key.doc {
            DocKey::Character(id) => self.ws_index(id).map(|i| self.views[i].doc().display_name()),
            DocKey::Campaign => self.gm.as_ref().map(|g| g.campaign.name.clone()),
            DocKey::Home | DocKey::Joined(_) => None,
        };
        match doc {
            Some(d) if !d.is_empty() => format!("{panel} ({d})"),
            _ => panel,
        }
    }

    /// The pop-outs as kept between sessions (eframe storage).
    pub(crate) fn ws_popouts_text(&self) -> String {
        self.ws.pops.to_text(|d| self.ws_saved_doc(d))
    }

    /// A document as named between sessions (`None`: never saved).
    fn ws_saved_doc(&self, d: DocKey) -> Option<popout::SavedDoc> {
        match d {
            DocKey::Home => Some(popout::SavedDoc::Home),
            DocKey::Joined(_) => None,
            DocKey::Campaign => self.gm.as_ref().and_then(|g| g.path.clone()).map(|p| popout::SavedDoc::Campaign(absolute(p))),
            DocKey::Character(id) => self.ws_index(id).and_then(|i| self.views[i].path()).map(|p| popout::SavedDoc::Character(absolute(p))),
        }
    }

    /// Pop out again what was out when the app last closed: the tools at
    /// once, a character's or campaign's panels when its file opens.
    fn ws_restore_pops(&mut self, ctx: &egui::Context) {
        // Only when documents open (and at start, for the tools).
        let docs = self.ws_docs();
        if !self.ws.pops.has_pending() || docs == self.ws.restored_for {
            return;
        }
        self.ws.restored_for = docs.clone();
        for d in docs {
            let Some(saved) = self.ws_saved_doc(d) else { continue };
            for panel in self.ws.pops.take_pending(&saved) {
                match panel {
                    PanelId::Dice => self.show_dice = true,
                    PanelId::Initiative => self.show_initiative = true,
                    _ => {}
                }
                self.ws.pops.pop_out_near(PopKey::new(d, panel), ctx);
            }
        }
    }

    /// Check each document's dialogs still have a window: a docked
    /// pop-out's dialogs come back to the main window (or, behind
    /// another document, to the document's first pop-out).
    fn ws_dialog_homes(&mut self, active: DocKey) {
        let keys = self.ws_shown_pops();
        let homes = |doc: DocKey| {
            let windows: Vec<egui::ViewportId> = keys.iter().filter(|k| k.doc == doc).map(|k| popout::viewport_id(*k)).collect();
            let main = doc == active;
            let fallback = if main { egui::ViewportId::ROOT } else { windows.first().copied().unwrap_or(egui::ViewportId::ROOT) };
            (move |vp: egui::ViewportId| (main && vp == egui::ViewportId::ROOT) || windows.contains(&vp), fallback)
        };
        for v in &mut self.views {
            let (shown, fallback) = homes(DocKey::Character(v.ws_id()));
            v.ws_dialog_home().resolve(shown, fallback);
        }
        if let Some(gm) = self.gm.as_mut() {
            let (shown, fallback) = homes(DocKey::Campaign);
            gm.ws_dialog_home().resolve(shown, fallback);
        }
    }

    /// The panels out whose windows show (the dice roller and the
    /// initiative tracker only while they are open).
    fn ws_shown_pops(&self) -> Vec<PopKey> {
        self.ws
            .pops
            .keys()
            .into_iter()
            .filter(|k| match k.panel {
                PanelId::Dice => self.show_dice,
                PanelId::Initiative => self.show_initiative,
                _ => true,
            })
            .collect()
    }

    /// Draw every popped-out panel in its window.
    fn ws_popped(&mut self, ctx: &egui::Context) {
        if self.ws.pops.is_empty() {
            return;
        }
        // A closed tool's window goes away (docked).
        let keys = self.ws_shown_pops();
        for k in self.ws.pops.keys() {
            if !keys.contains(&k) {
                self.ws.pops.dock(k);
            }
        }
        let dock = self.lang.tr("Dock back");
        let icon = super::app_icon();
        let active = self.ws_doc();
        let mut seen: Vec<DocKey> = Vec::new();
        for key in keys {
            // A background character's first window runs its frame
            // (taking what arrived, its dialogs, recomputing).
            let own_frame = key.doc != active && !seen.contains(&key.doc);
            seen.push(key.doc);
            let title = self.ws_panel_title(key);
            let (at, size) = (self.ws.pops.origin(key), self.ws.pops.first_size(key));
            let shown = popout::window(ctx, key, &title, at, size, icon.clone(), &dock, |vctx, ui| self.ws_panel(vctx, ui, key, own_frame));
            if let Some(g) = shown.geometry {
                self.ws.pops.remember(key, g);
            }
            if shown.docked {
                self.ws.pops.dock(key);
                // The main window was drawn with the placeholder.
                ctx.request_repaint();
            }
        }
    }

    /// A popped-out panel's contents.
    fn ws_panel(&mut self, vctx: &egui::Context, ui: &mut egui::Ui, key: PopKey, own_frame: bool) {
        let engine = self.engine.clone();
        let scroll = |ui: &mut egui::Ui, f: &mut dyn FnMut(&mut egui::Ui)| {
            egui::ScrollArea::vertical().id_salt("popout scroll").auto_shrink(false).show(ui, |ui| f(ui));
        };
        match key.doc {
            DocKey::Character(id) => {
                let Some(i) = self.ws_index(id) else { return };
                self.views[i].ws_track_dialogs(vctx);
                let mut changed = own_frame && self.views[i].ws_begin();
                let mut roll = None;
                let lang = &self.lang;
                let v = &mut self.views[i];
                match key.panel {
                    PanelId::Section(s) => {
                        // A popped Street Gear sub-tab must not move the
                        // main window's page to it.
                        let gear = v.ws_gear_tab();
                        // Its budgets too (an item page's before → after is
                        // only there).
                        let w = ui.available_width();
                        ui.allocate_ui_with_layout(egui::vec2(w, 44.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_size(egui::vec2(w, 44.0));
                            budget_strip(ui, v, &engine, lang, &self.pdfs, &mut self.status, 0.0, false, |_| {});
                        });
                        changed |= v.ws_page(ui, s, &engine, lang, &self.pdfs, &mut self.status, &mut roll, &mut self.ws.pops);
                        v.ws_set_gear_tab(gear);
                    }
                    PanelId::Condition => scroll(ui, &mut |ui| changed |= v.ws_play_panel(ui, crate::view::play::Panel::Condition, lang, &mut self.status)),
                    PanelId::Play(p) => scroll(ui, &mut |ui| changed |= v.ws_play_panel(ui, p, lang, &mut self.status)),
                    PanelId::Issues => scroll(ui, &mut |ui| v.ws_issues(ui, lang)),
                    PanelId::Item => scroll(ui, &mut |ui| {
                        if v.ws_has_item() {
                            changed |= v.ws_item(ui, &engine, lang, &self.pdfs, &mut self.status);
                        } else {
                            ui.label(RichText::new(lang.tr("Select an item to see its details.")).color(theme::ws(ui).muted));
                        }
                    }),
                    PanelId::Summary => scroll(ui, &mut |ui| changed |= v.ws_summary(ui, lang, &mut roll)),
                    PanelId::Recent => scroll(ui, &mut |ui| changed |= v.ws_history(ui, lang)),
                    PanelId::Selected => scroll(ui, &mut |ui| {
                        if v.ws_selected().is_some() {
                            changed |= v.ws_selected_ui(ui, &engine, lang, &self.pdfs, &mut self.status, &mut roll);
                        } else {
                            ui.label(RichText::new(lang.tr("Select an attribute or skill to see its details.")).color(theme::ws(ui).muted));
                        }
                    }),
                    PanelId::Ledger => scroll(ui, &mut |ui| changed |= v.ws_ledger_panel(ui, &engine, lang)),
                    _ => {}
                }
                if own_frame {
                    v.ws_end(vctx, &engine, lang, &self.pdfs, &mut self.status, changed);
                } else {
                    // Dialogs opened from this window show here.
                    v.ws_dialogs_in(vctx, &engine, lang, &self.pdfs, &mut self.status);
                }
                if let Some(pool) = roll {
                    // Into the character's roll log (its chat).
                    self.views[i].ws_roll_pool("", pool);
                }
            }
            DocKey::Campaign => {
                let mut action = None;
                if let Some(gm) = self.gm.as_mut() {
                    gm.ws_track_dialogs(vctx);
                    // Behind another document, the first popped panel
                    // brings the sheets and the feed up to date (the
                    // server's side runs every frame).
                    if own_frame {
                        gm.sheets_frame(&engine, &mut self.views);
                    }
                    let panel = match key.panel {
                        PanelId::Gm(p) => Some(p),
                        _ => None,
                    };
                    let mut env = gm_env(&engine, &self.lang, &mut self.views, &mut self.status, &mut self.online, &mut self.ws.pops);
                    if crate::gm_screen::GmScreen::scrolls_itself(panel) {
                        action = gm.ws_panel(ui, panel, &mut env);
                    } else {
                        scroll(ui, &mut |ui| action = gm.ws_panel(ui, panel, &mut env));
                    }
                    gm.ws_dialogs_in(vctx, &mut env);
                }
                self.gm_action(action);
            }
            DocKey::Home => match key.panel {
                PanelId::Dice => {
                    let h = ui.available_height();
                    self.dice_chat(ui, h);
                }
                PanelId::Initiative => {
                    let chars = self.initiative_characters();
                    scroll(ui, &mut |ui| self.initiative.ui(ui, &self.lang, &chars));
                }
                _ => {}
            },
            DocKey::Joined(_) => {}
        }
    }

    /// Whether a part of the GM screen is in its own window.
    pub(crate) fn ws_gm_out(&self, p: crate::gm_screen::workspace::Panel) -> bool {
        self.ws.pops.is_out(PopKey::new(DocKey::Campaign, PanelId::Gm(p)))
    }

    /// Whether an app-wide tool panel (dice, initiative) is in its own
    /// window.
    pub(crate) fn ws_out(&self, panel: PanelId) -> bool {
        self.ws.pops.is_out(PopKey::new(DocKey::Home, panel))
    }

    /// Pop a tool panel out when its button was clicked.
    pub(crate) fn ws_pop(&mut self, ctx: &egui::Context, panel: PanelId, clicked: bool) {
        if clicked {
            self.ws.pops.pop_out_near(PopKey::new(DocKey::Home, panel), ctx);
        }
    }

    // ----- palette and commands -----

    /// The books the character in front may use, for the palette.
    fn ws_palette_books(&self) -> Option<crate::workspace::palette::Books> {
        let v = &self.views[self.current()?];
        let settings = self.engine.settings();
        let preset = settings.find(&v.ch().field("settings"))?;
        let names: std::collections::HashMap<String, String> = self
            .engine
            .store
            .doc("books.xml")
            .ok()
            .map(|d| d.child("books").map(|b| b.children_named("book").map(|k| (k.get("code"), k.get("name"))).collect()).unwrap_or_default())
            .unwrap_or_default();
        Some(crate::workspace::palette::Books { who: v.doc().display_name(), enabled: preset.books().into_iter().collect(), names })
    }

    fn ws_palette(&mut self, ctx: &egui::Context) {
        if !self.ws.palette.open {
            return;
        }
        // The game-data index is built on another thread when the palette
        // opens; searches use it once it is there.
        if let Some(records) = crate::bg::take::<Vec<Entry>>(PALETTE_INDEX) {
            self.ws.palette.set_records(records);
        }
        if self.ws.palette.needs_records() && !crate::bg::busy(PALETTE_INDEX) {
            let (engine, lang) = (self.engine.clone(), self.lang.clone());
            crate::bg::spawn(ctx, PALETTE_INDEX, self.lang.tr("Indexing game data…"), move || crate::trace::time("palette index build", || palette::record_entries(&engine.store, &lang)));
        }
        let entries = crate::trace::time("palette entries", || if self.ws.palette.opening { self.ws_open_entries() } else { self.ws_entries() });
        self.ws.palette.books = self.ws_palette_books();
        self.ws.palette.character = self.current().is_some();
        self.ws.palette.notes = self.ws_notes_session().is_some();
        let picked = self.ws.palette.ui(ctx, &entries, &self.lang);
        if self.ws.palette.wants_records() {
            ctx.request_repaint();
        }
        if let Some(t) = picked {
            self.ws_target(ctx, t);
        }
    }

    /// What the Open dialog lists: a file first, then the campaign's
    /// boards, maps and pages, recent files, and its characters.
    fn ws_open_entries(&self) -> Vec<Entry> {
        use crate::gm_screen::drawer::GmPage;
        let lang = &self.lang;
        let entry = |kind: Kind, icon: &'static str, title: String, detail: String, target: Target| Entry { kind, icon, title, detail, hint: String::new(), keywords: String::new(), enabled: true, target };
        let mut out = vec![Entry { hint: String::new(), ..entry(Kind::Command, Cmd::OpenFile.icon(), lang.tr("From a file…"), lang.tr("A character file: .chumrs, .chum5, .chum5lz"), Target::Command(Cmd::OpenFile)) }];
        if let Some(gm) = &self.gm {
            let open_now = |p: GmPage| self.ws.gm_tabs.0.contains(&p);
            let note = |p: GmPage, what: String| if open_now(p) { format!("{what} ({})", lang.tr("open")) } else { what };
            // Shown lately first.
            let mut scenes = gm.scene_names();
            scenes.sort_by_key(|(k, id, _)| self.ws.gm_recent.iter().position(|p| *p == GmPage::Scene(*k, *id)).unwrap_or(usize::MAX));
            for (k, id, name) in scenes {
                let p = GmPage::Scene(k, id);
                out.push(entry(Kind::Navigate, p.icon(), name, note(p, lang.tr(p.label())), Target::Page(p)));
            }
            for p in GmPage::ALL {
                out.push(entry(Kind::Navigate, p.icon(), lang.tr(p.label()), note(p, lang.tr("Campaign page")), Target::Page(p)));
            }
            for m in &gm.campaign.members {
                out.push(entry(Kind::Item, icons::USER, m.name.clone(), lang.tr("Character in the campaign"), Target::Member(m.id)));
            }
        }
        for p in &self.recent {
            let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
            out.push(entry(Kind::Document, icons::FILE, name, dir, Target::File(p.clone())));
        }
        out.push(entry(Kind::Record, Cmd::OpenCampaign.icon(), lang.tr(Cmd::OpenCampaign.label()), lang.tr("A campaign file"), Target::Command(Cmd::OpenCampaign)));
        out
    }

    /// The + menu's Recent: in the GM's space, pages and boards shown
    /// lately whose tabs are closed; everywhere, files opened lately that
    /// are not open. At most `n`.
    fn ws_recent(&self, space: &Space, n: usize) -> Vec<Entry> {
        use crate::gm_screen::drawer::GmPage;
        let mut out = Vec::new();
        if *space == Space::Gm {
            if let Some(gm) = &self.gm {
                let scenes = gm.scene_names();
                for &p in &self.ws.gm_recent {
                    if self.ws.gm_tabs.0.contains(&p) || p == GmPage::Table {
                        continue;
                    }
                    let title = match p {
                        GmPage::Scene(_, id) => match scenes.iter().find(|s| s.1 == id) {
                            Some(s) => s.2.clone(),
                            None => continue,
                        },
                        _ => self.lang.tr(p.label()),
                    };
                    out.push(Entry { kind: Kind::Navigate, icon: p.icon(), title, detail: String::new(), hint: String::new(), keywords: String::new(), enabled: true, target: Target::Page(p) });
                }
            }
        }
        // Not what is open: characters, and the campaign.
        let open: Vec<std::path::PathBuf> = self.views.iter().filter_map(|v| v.path()).chain(self.gm.as_ref().and_then(|g| g.path.clone())).collect();
        for p in self.recent.iter().filter(|p| !open.contains(p)) {
            let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(Entry { kind: Kind::Document, icon: icons::FILE, title: name, detail: p.display().to_string(), hint: String::new(), keywords: String::new(), enabled: true, target: Target::File(p.clone()) });
        }
        out.truncate(n);
        out
    }

    /// What the palette searches (besides the game data).
    fn ws_entries(&self) -> Vec<Entry> {
        let lang = &self.lang;
        let mut out = Vec::new();
        let doc = self.current().map(|i| self.views[i].doc());
        let has = doc.is_some();
        let undo = doc.and_then(|d| d.undo_label());
        let redo = doc.and_then(|d| d.redo_label());
        let kind = self.appearance.kind();
        for c in Cmd::ALL {
            let enabled = match c {
                Cmd::Save => has || self.home == Some(Home::Campaign),
                Cmd::SaveAs | Cmd::Print | Cmd::Export | Cmd::ExportChummer | Cmd::Close => has,
                Cmd::RestoreOpened | Cmd::MoveToCampaign => has && self.current().is_some_and(|i| !self.views[i].doc().is_online() && self.views[i].campaign_member.is_none()),
                Cmd::LocalCopy => has && self.current().is_some_and(|i| self.views[i].doc().is_online() || self.views[i].campaign_member.is_some()),
                Cmd::Undo => undo.is_some(),
                Cmd::Redo => redo.is_some(),
                Cmd::Dark => kind != ThemeKind::Dark,
                Cmd::Light => kind != ThemeKind::Light,
                _ => true,
            };
            let title = match (c, undo, redo) {
                (Cmd::Undo, Some(w), _) => lang.tr_fmt("Undo: {0}", &[&w]),
                (Cmd::Redo, _, Some(w)) => lang.tr_fmt("Redo: {0}", &[&w]),
                _ => lang.tr(c.label()),
            };
            let (detail, keywords) = match c {
                Cmd::Dark | Cmd::Light => (lang.tr("Appearance"), "theme workspace view"),
                _ => (lang.tr(c.menu()), ""),
            };
            out.push(Entry { kind: Kind::Command, icon: c.icon(), title, detail, hint: c.shortcut().to_owned(), keywords: keywords.to_owned(), enabled, target: Target::Command(c) });
        }
        let active = self.ws_doc();
        // Every space's documents (page tabs share their document).
        let mut spaces = vec![Space::Library, Space::Gm];
        spaces.extend(self.online.joined.iter().filter(|c| !c.gm).map(|c| Space::Player(super::space_key(&c.key))));
        let tabs: Vec<DocTab> = spaces.iter().flat_map(|s| self.ws_tabs(s)).filter(|t| t.section.is_none_or(|s| s == Section::Campaign)).collect();
        for t in tabs.into_iter().filter(|t| t.doc != active) {
            out.push(Entry { kind: Kind::Document, icon: t.icon, title: t.name, detail: t.note, hint: String::new(), keywords: String::new(), enabled: true, target: Target::Document(t.doc) });
        }
        for g in self.ws_nav(active) {
            for it in g.items {
                out.push(Entry { kind: Kind::Navigate, icon: it.section.icon(), title: it.label, detail: g.title.clone(), hint: String::new(), keywords: String::new(), enabled: true, target: Target::Section(it.section) });
            }
        }
        if let Some(i) = self.current() {
            for it in self.views[i].ws_items(lang) {
                out.push(Entry {
                    kind: Kind::Item,
                    icon: it.section.icon(),
                    title: it.name,
                    detail: format!("{} ({})", it.list, lang.tr(it.section.label())),
                    hint: String::new(),
                    keywords: String::new(),
                    enabled: true,
                    target: Target::Item { section: it.section, guid: it.guid },
                });
            }
            out.extend(self.views[i].ws_raise_entries(&self.engine, lang));
        }
        // The campaign's notes pages.
        if let Some(s) = self.ws_notes_session() {
            for p in crate::notes_ui::pages(&s) {
                let detail = if p.folder.is_empty() { lang.tr("Note") } else { lang.tr_fmt("Note in {0}", &[&p.folder]) };
                let keywords: String = p.body.chars().take(300).collect();
                out.push(Entry { kind: Kind::Note, icon: icons::NOTEBOOK, title: p.title.clone(), detail, hint: String::new(), keywords, enabled: true, target: Target::NotePage(p.path()) });
            }
        }
        out
    }

    /// The campaign in front's session, for its notes: the GM's campaign,
    /// or a campaign joined as a player.
    fn ws_notes_session(&self) -> Option<chummer_sync::PlayerSession> {
        match self.ws_doc() {
            DocKey::Campaign => self.gm.as_ref().and_then(|g| g.notes_session()),
            DocKey::Joined(k) => self.joined_index(k).map(|i| self.online.joined[i].session.clone()),
            _ => None,
        }
    }

    fn ws_target(&mut self, ctx: &egui::Context, t: Target) {
        match t {
            Target::Command(c) => self.ws_run(ctx, c),
            Target::Section(s) => self.ws_go(self.ws_doc(), s),
            Target::Item { section, guid } => {
                if let Some(i) = self.current() {
                    self.ws.special.remove(&self.views[i].ws_id());
                    self.views[i].ws_show_item(section, &guid);
                }
            }
            Target::Document(d) => self.ws_select(d),
            Target::Page(p) => {
                self.ws_select(DocKey::Campaign);
                let s = if p == crate::gm_screen::drawer::GmPage::Table { Section::Campaign } else { Section::GmPage(p) };
                self.ws_go(DocKey::Campaign, s);
            }
            Target::Member(id) => self.gm_action(Some(crate::gm_screen::Action::Open(id))),
            Target::File(path) => self.open(&path),
            Target::Knowledge(key) => crate::knowledge_ui::request(ctx, crate::knowledge_ui::Request::Show(key)),
            Target::BookPage { path, book, pdf_page, label, query } => crate::books_ui::open(&self.pdfs, &path, &book, pdf_page, &label, &query, &mut self.status),
            Target::SearchBooks(q) => self.books_view.show(&q),
            Target::NotePage(t) => {
                let here = self.ws_doc() == DocKey::Campaign;
                if let Some(g) = self.gm.as_mut().filter(|_| here) {
                    g.page = crate::gm_screen::drawer::GmPage::Notes;
                }
                crate::notes_ui::request_open(ctx, &t);
            }
            Target::NewNote(t) => {
                let here = self.ws_doc() == DocKey::Campaign;
                if let Some(g) = self.gm.as_mut().filter(|_| here) {
                    g.page = crate::gm_screen::drawer::GmPage::Notes;
                }
                crate::notes_ui::request_new(ctx, &t);
            }
            Target::Raise { raise, .. } => {
                if let Some(i) = self.current() {
                    self.views[i].ws_raise(raise);
                }
            }
            Target::Record { kind, index } => {
                // From a book the character in front cannot use: say how.
                let picked_entry = self.ws.palette.books.as_ref().and_then(|b| {
                    let rec = crate::workspace::palette::Entry { kind: crate::workspace::palette::Kind::Record, hint: self.ws.palette.last_hint.clone(), ..crate::workspace::palette::Entry::blank() };
                    b.outside(&rec).map(|book| (b.who.clone(), book))
                });
                // Something the character in front buys: its catalog, at it.
                if let (Some(i), Some(tag)) = (self.current(), crate::workspace::palette::buy_tag(kind)) {
                    let (_, file, container, item) = chummer_core::data::BROWSABLE[kind];
                    let rec = self.engine.store.doc(file).ok().and_then(|d| chummer_core::data::records(&d, container, item).get(index).map(|r| (r.id(), r.name())));
                    if let Some((id, name)) = rec {
                        self.ws.special.remove(&self.views[i].ws_id());
                        let shown = self.lang.data_name(file, &id, &name);
                        if self.views[i].ws_buy_record(tag, &id, &shown) {
                            if let Some((who, book)) = picked_entry {
                                self.status = Some((self.lang.tr_fmt("This is from {0}, which {1}'s settings do not enable, so the menus do not offer it. Turn the book on in Character Settings → Sourcebooks (or use a settings file that has it).", &[&book, &who]), true));
                            }
                            return;
                        }
                    }
                }
                if let Some((who, book)) = picked_entry {
                    self.status = Some((self.lang.tr_fmt("This is from {0}, which {1}'s settings do not enable, so the menus do not offer it. Turn the book on in Character Settings → Sourcebooks (or use a settings file that has it).", &[&book, &who]), true));
                }
                self.home = Some(Home::MasterIndex);
                self.ws.home = Some(Section::DataBrowser);
                self.browser.show_record(&self.engine.store, kind, index);
            }
        }
    }

    /// Run a menu action (palette, buttons).
    pub(super) fn ws_run(&mut self, ctx: &egui::Context, c: Cmd) {
        let has = self.current().is_some();
        match c {
            // In a joined campaign: made with its rules, into it.
            Cmd::NewCharacter => match self.ws_space_of(self.ws_doc()) {
                Space::Player(k) => match self.joined_index(k) {
                    Some(i) => self.joined_new_character(i),
                    None => self.wizard = Some(crate::wizard::Wizard::new()),
                },
                _ => self.wizard = Some(crate::wizard::Wizard::new()),
            },
            Cmd::NewCritter => self.critter = Some(crate::gm_ui::CritterWizard::new()),
            Cmd::Open => self.ws.palette.show_open(),
            Cmd::OpenFile => self.open_dialog(),
            // Characters are written as they change: Save writes what is
            // pending now and says so.
            Cmd::Save if has => {
                self.status = Some(if self.autosave_flush(None) { (self.lang.tr("Everything is saved"), false) } else { (self.lang.tr("Could not save everything: see the character's header"), true) });
            }
            Cmd::Save if self.home == Some(Home::Campaign) => {
                self.save_campaign();
            }
            Cmd::SaveAs if has => self.save_copy(self.active),
            Cmd::MoveToCampaign if has => self.ws.move_form = Some(self.views[self.active].ws_id()),
            Cmd::LocalCopy if has => self.local_copy(self.active),
            Cmd::RestoreOpened if has => {
                let i = self.active;
                let engine = self.engine.clone();
                if self.views[i].ws_restore_opened(&engine) {
                    self.status = Some((self.lang.tr("Restored to when it was opened (Undo takes it back)"), false));
                } else {
                    self.status = Some((self.lang.tr("Nothing changed since it was opened"), false));
                }
            }
            Cmd::Print if has => self.show_print = true,
            Cmd::Export if has => self.show_export = true,
            Cmd::ExportChummer if has => self.export_chummer(self.active),
            Cmd::Close if has => self.close_tab(self.active, false),
            Cmd::NewCampaign => self.new_campaign(),
            Cmd::OpenCampaign => self.open_campaign_dialog(),
            Cmd::JoinCampaign => self.online.join = Some((String::new(), self.online.display_name())),
            Cmd::Undo => self.undo(),
            Cmd::Redo => self.redo(),
            // The roll log in its own window (the chat, rolling here).
            Cmd::DiceRoller => {
                self.show_dice = true;
                self.ws_pop(ctx, PanelId::Dice, true);
            }
            Cmd::Initiative => self.show_initiative = true,
            Cmd::MasterIndex => self.ws_go(DocKey::Home, Section::DataBrowser),
            Cmd::Roster => self.ws_go(DocKey::Home, Section::Home),
            Cmd::CharacterSettings => self.open_settings(crate::settings_page::Part::HouseRules),
            Cmd::Sourcebooks => self.open_settings(crate::settings_page::Part::Sourcebooks),
            Cmd::Knowledge => crate::knowledge_ui::request(ctx, crate::knowledge_ui::Request::Open),
            Cmd::NewRule => crate::knowledge_ui::request(ctx, crate::knowledge_ui::Request::NewRule),
            Cmd::OnlineSettings => self.open_settings(crate::settings_page::Part::Online),
            Cmd::Preferences => self.open_settings(self.ws.settings_part.unwrap_or(crate::settings_page::Part::Appearance)),
            Cmd::UserFolder => self.open_user_data_folder(),
            Cmd::CrashLogs => self.show_crash_logs(),
            Cmd::Dark => self.set_appearance(ctx, self.appearance.with_kind(ThemeKind::Dark)),
            Cmd::Light => self.set_appearance(ctx, self.appearance.with_kind(ThemeKind::Light)),
            Cmd::GuidedCreation => self.set_guided(!crate::view::guided_preference()),
            Cmd::About => self.open_settings(crate::settings_page::Part::About),
            Cmd::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cmd::Save | Cmd::SaveAs | Cmd::RestoreOpened | Cmd::MoveToCampaign | Cmd::LocalCopy | Cmd::Print | Cmd::Export | Cmd::ExportChummer | Cmd::Close => {}
        }
    }
}

/// What the GM screen's Workspace drawing needs from the app.
fn gm_env<'a>(
    engine: &'a std::sync::Arc<chummer_core::engine::Engine>,
    lang: &'a chummer_core::lang::Language,
    views: &'a mut [CharacterView],
    status: &'a mut crate::pdf_ui::Status,
    net: &'a mut crate::online::Online,
    pops: &'a mut popout::PopOuts,
) -> crate::gm_screen::workspace::Env<'a> {
    crate::gm_screen::workspace::Env { engine, lang, views, status, net, pops }
}

/// A 1px line across the `ui`.
fn rule(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::ZERO, color);
}

/// A document tab of the top bar: icon, name, a small note, and a close
/// button. Returns the response and whether the close button was clicked.
/// What the space switcher asked for.
enum SpaceDo {
    Go(Space),
    /// Leave joined campaign `i`.
    Leave(usize),
    /// The Add a character dialog of joined campaign `i`.
    Bring(usize),
    OpenFile(std::path::PathBuf),
    Run(Cmd),
    CloseCampaign,
    /// Save the GM campaign (true: under another name).
    ExportCampaign,
    BackupsFolder,
}

/// The space switcher's button: the space's icon and name, and a caret.
fn space_button(ui: &mut egui::Ui, glyph: &str, title: &str) -> egui::Response {
    let ws = theme::ws(ui);
    let name = ui.painter().layout_no_wrap(title.to_owned(), widgets::bold(12.5), ws.text);
    let w = (8.0 + 16.0 + 6.0 + name.size().x.min(180.0) + 6.0 + 12.0 + 8.0).max(120.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, super::controls::H + 2.0), Sense::click());
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(super::controls::RADIUS), if resp.hovered() { ws.hover } else { ws.well }, Stroke::new(1.0_f32, ws.control), egui::StrokeKind::Inside);
    icons::paint(painter, egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 8.0), egui::Vec2::splat(16.0)), glyph, 14.0, ws.accent);
    let clip = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 26.0, rect.bottom()));
    painter.with_clip_rect(clip).galley(egui::pos2(rect.left() + 30.0, rect.center().y - name.size().y / 2.0), name, ws.text);
    icons::paint(painter, egui::Rect::from_min_size(egui::pos2(rect.right() - 22.0, rect.center().y - 7.0), egui::Vec2::splat(14.0)), icons::CARET_DOWN, 12.0, ws.muted);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn doc_tab(ui: &mut egui::Ui, t: &DocTab, selected: bool, close_tip: &str) -> (egui::Response, bool) {
    let ws = theme::ws(ui);
    let painter = ui.painter();
    let name = painter.layout_no_wrap(t.name.clone(), FontId::proportional(12.5), Color32::PLACEHOLDER);
    let note = (!t.note.is_empty()).then(|| painter.layout_no_wrap(t.note.clone(), FontId::proportional(11.0), Color32::PLACEHOLDER));
    let close_w = if t.closable { 11.0 + 6.0 } else { 0.0 };
    let note_w = note.as_ref().map_or(0.0, |g| g.size().x + 6.0);
    let width = 10.0 + 14.0 + 6.0 + name.size().x + note_w + close_w + 10.0;
    let (slot, _) = ui.allocate_exact_size(egui::vec2(width, 40.0), Sense::hover());
    let rect = egui::Rect::from_min_max(egui::pos2(slot.left(), slot.bottom() - 30.0), egui::pos2(slot.right(), slot.bottom() + 1.0));
    // Drag to reorder (the strip moves it).
    let resp = ui.interact(rect, ui.id().with(("doc tab", t.doc, t.section)), Sense::click_and_drag());
    let close_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 10.0 - 5.5, rect.center().y), egui::vec2(16.0, 16.0));
    let over_close = t.closable && resp.hover_pos().is_some_and(|p| close_rect.contains(p));
    let closed = t.closable && resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| close_rect.contains(p));
    let painter = ui.painter();
    let radius = CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
    if selected {
        painter.rect(rect, radius, ws.ground, Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        // Open towards the page: no line along the bottom.
        painter.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, rect.bottom() - 2.0), egui::pos2(rect.right() - 1.0, rect.bottom() + 1.0)), CornerRadius::ZERO, ws.ground);
    } else if resp.hovered() {
        painter.rect_filled(rect.shrink2(egui::vec2(0.0, 1.0)), radius, ws.hover);
    }
    let ink = if selected || resp.hovered() { ws.text } else { ws.muted };
    let mut x = rect.left() + 10.0;
    icons::paint(painter, egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), egui::Vec2::splat(14.0)), t.icon, 14.0, if selected { ws.accent } else { ws.muted });
    x += 14.0 + 6.0;
    let y = |h: f32| rect.center().y - h / 2.0;
    painter.galley(egui::pos2(x, y(name.size().y)), name.clone(), ink);
    x += name.size().x + 6.0;
    if let Some(g) = note {
        painter.galley(egui::pos2(x, y(g.size().y) + 1.0), g, ws.muted);
    }
    if t.closable {
        if over_close {
            painter.rect_filled(close_rect, CornerRadius::same(3), ws.hover);
        }
        icons::paint(painter, close_rect, icons::X, 11.0, if over_close { ws.error } else { ws.muted });
    }
    let resp = if over_close { resp.on_hover_text(close_tip) } else { resp };
    (resp.on_hover_cursor(egui::CursorIcon::PointingHand), closed)
}

/// The top bar's room: the + button, the search field at its narrowest or
/// as an icon, and the state as an icon.
const PLUS_ROOM: f32 = 34.0;
const SEARCH_MIN: f32 = 180.0;
const SEARCH_ICON: f32 = 40.0;
const STATE_ICON: f32 = 30.0;

/// The search field of the top bar (a button that opens the palette).
fn search_field(ui: &mut egui::Ui, hint: &str, short: &str, field: bool) -> egui::Response {
    let ws = theme::ws(ui);
    let width = 340.0_f32.min(ui.available_width() - 8.0);
    if !field {
        return widgets::icon_button(ui, icons::MAGNIFYING_GLASS, 28.0).on_hover_text(format!("{hint} (Ctrl K)"));
    }
    let kbd = ui.painter().layout_no_wrap("Ctrl K".into(), FontId::monospace(10.5), ws.muted);
    let kbd_w = kbd.size().x + 8.0;
    // Too narrow for the whole hint: the short one, never a cut one.
    let font = FontId::proportional(12.5);
    let room = width - 30.0 - 8.0 - kbd_w - 8.0;
    let hint = if widgets::text_width(ui, hint, &font) > room { short } else { hint };
    let hint = widgets::fit_text(ui, hint, &font, room);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(5), ws.well, Stroke::new(1.0_f32, if resp.hovered() { ws.primary } else { ws.control }), egui::StrokeKind::Inside);
    icons::paint(painter, egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 7.0), egui::Vec2::splat(14.0)), icons::MAGNIFYING_GLASS, 14.0, ws.muted);
    let k = egui::Rect::from_min_size(egui::pos2(rect.right() - 8.0 - kbd_w, rect.center().y - 8.0), egui::vec2(kbd_w, 16.0));
    let text = painter.layout_no_wrap(hint, font, ws.muted);
    painter.galley(egui::pos2(rect.left() + 30.0, rect.center().y - text.size().y / 2.0), text, ws.muted);
    painter.rect(k, CornerRadius::same(3), ws.well, Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
    painter.galley(k.center() - kbd.size() / 2.0, kbd, ws.muted);
    resp.on_hover_cursor(egui::CursorIcon::Text)
}

/// A file's path as kept between sessions (the same file opened from
/// another folder matches).
fn absolute(p: std::path::PathBuf) -> std::path::PathBuf {
    std::fs::canonicalize(&p).unwrap_or(p)
}

/// The budget strip: the character's budgets (or career resources) as
/// chips, Nuyen and Essence before → after while a catalog record is
/// picked (named on hover; nothing moves, R34), the page's hint (`hint_chip`),
/// and on the right whatever `right` adds (right to left). `reserve`:
/// the room `right` takes; `hint`: with the page's hint (not atop a
/// popped-out page, which may show another page). In the main window's
/// top bar and atop a popped-out page.
#[allow(clippy::too_many_arguments)]
pub(crate) fn budget_strip(ui: &mut egui::Ui, v: &mut crate::view::CharacterView, engine: &std::sync::Arc<chummer_core::engine::Engine>, lang: &chummer_core::lang::Language, pdfs: &chummer_core::sources::SourcebookLibrary, status: &mut crate::pdf_ui::Status, reserve: f32, hint: bool, right: impl FnOnce(&mut egui::Ui)) {
    let ws = theme::ws(ui);
    let chips = crate::trace::time("budget chips", || v.ws_budgets(lang));
    // The catalog's selected record: Essence and Nuyen before → after.
    v.ws_catalog_preview(engine);
    let after = v.ws_catalog_preview_after();
    let rules = v.rules.essence_decimals;
    let essence_now = v.sheet.essence;
    // What changes: Essence, Nuyen and Karma, as the chips write them.
    let (nuyen_now, karma_now) = match v.ws_budget() {
        Some(b) => (b.nuyen_left(), b.karma_left()),
        None => (v.ch().nuyen, v.ch().karma),
    };
    let nexts: Vec<Option<String>> = chips
        .iter()
        .map(|c| {
            after.as_ref().and_then(|a| {
                if c.label == lang.tr("Essence") && (a.essence - essence_now).abs() > 1e-9 {
                    Some(chummer_core::format::essence(a.essence, rules))
                } else if c.label == lang.tr("Nuyen") && (a.nuyen - nuyen_now).abs() > 1e-9 {
                    Some(chummer_core::format::nuyen(a.nuyen))
                } else if c.label == lang.tr("Karma") && a.karma != karma_now {
                    Some(a.karma.to_string())
                } else {
                    None
                }
            })
        })
        .collect();
    // What fits: Karma, Nuyen and Essence stay longest, then the
    // strip's order; the rest goes behind "+N".
    let gap = 18.0;
    let key = [lang.tr("Karma"), lang.tr("Nuyen"), lang.tr("Essence")];
    // What a pick can change has the room for "before → after" all the
    // time: a preview moves no chip.
    let after_of = |c: &crate::view::workspace::Chip| key.contains(&c.label).then(|| format!("\u{2212}{}", c.value.split(' ').next().unwrap_or_default()));
    let widths: Vec<f32> = chips.iter().map(|c| widgets::budget_chip_width(ui, &c.label, &c.value, after_of(c).as_deref())).collect();
    let n = chips.len();
    let prio: Vec<u8> = chips.iter().enumerate().map(|(k, c)| if key.contains(&c.label) { 255 } else { (n - k).min(200) as u8 }).collect();
    let hint_w = if hint { v.hint_chip_width(ui, lang) } else { 0.0 };
    let room = (ui.available_width() - reserve - hint_w).max(0.0);
    let shown = widgets::fit_chips(&widths, &prio, room, gap, 44.0);
    let hidden: Vec<usize> = (0..n).filter(|k| !shown[*k]).collect();
    // A chip; one that a pick changes says so on hover (the record is
    // picked in the catalog, in view).
    let chip = |ui: &mut egui::Ui, k: usize, c: &crate::view::workspace::Chip| match (&nexts[k], &after) {
        (Some(n), Some(a)) => {
            widgets::budget_chip_after(ui, &c.label, &c.value, n, c.fill, c.tone).on_hover_text(lang.tr_fmt("What the strip shows after adding {0}", &[&a.what]));
        }
        _ => {
            widgets::budget_chip(ui, &c.label, &c.value, c.fill, c.tone);
        }
    };
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (k, c) in chips.iter().enumerate().filter(|(k, _)| shown[*k]) {
            let (slot, _) = ui.allocate_exact_size(egui::vec2(widths[k], 36.0), Sense::hover());
            let mut at = ui.new_child(egui::UiBuilder::new().id_salt(("ws_chip", k)).max_rect(slot).layout(egui::Layout::left_to_right(egui::Align::Center)));
            chip(&mut at, k, c);
        }
        if !hidden.is_empty() {
            let worst = hidden.iter().map(|k| chips[*k].tone).fold(widgets::Tone::Normal, |a, t| match (a, t) {
                (widgets::Tone::Error, _) | (_, widgets::Tone::Error) => widgets::Tone::Error,
                (widgets::Tone::Warning, _) | (_, widgets::Tone::Warning) => widgets::Tone::Warning,
                _ => widgets::Tone::Normal,
            });
            let r = widgets::button(ui, None, &format!("+{}", hidden.len()), widgets::Look::Ghost, 24.0);
            let tip = hidden.iter().map(|k| format!("{} {}", chips[*k].label, chips[*k].value)).collect::<Vec<_>>().join("\n");
            let r = r.on_hover_text(tip);
            if worst != widgets::Tone::Normal {
                let c = if worst == widgets::Tone::Error { ws.error } else { ws.warning };
                ui.painter().circle_filled(r.rect.right_top() + egui::vec2(-3.0, 3.0), 3.0, c);
            }
            egui::Popup::menu(&r).show(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for k in &hidden {
                    chip(ui, *k, &chips[*k]);
                }
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            right(ui);
            // The page's hint: what is left to do here (the guide's step).
            if hint {
                ui.add_space(4.0);
                v.hint_chip(ui, lang, pdfs, status);
            }
        });
    });
}
