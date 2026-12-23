//! The GM screen's online side: putting the campaign on an authority
//! server, per-player invites and members ("Players & invites"), the
//! campaign's activity feed with Revert, and the table's rolls.
//!
//! Every campaign runs on a server: a local one on the server in this
//! app, which "Put online…" moves to one of the GM's servers (everything
//! it keeps, in parts; the copy here goes once the server has it all).
//! Where it runs is noted in the state root
//! ([`super::campaign_doc::Record`]); opening its file connects the GM's
//! session: every member's document is backed by it, every change goes to
//! the server, which keeps the full history, and the GM's own data
//! (roster, encounters, notes) is its document there. The file is only
//! read once, to import it.

use std::sync::Arc;

use chummer_core::campaign::{MemberId, ServerLink};
use chummer_core::character::Character;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_net::invite::{CampaignId, InviteId, InviteLink, MemberSecret, Role, ServerUrl};
use chummer_net::EndpointId;
use chummer_sync::msg::{self, AdminReply, AdminRequest, SharedPreset};
use chummer_sync::{CharacterId, Event, PlayerSession};
use eframe::egui::{self, Color32, RichText};

use super::{FeedRow, GmScreen, Live, AUTHOR};
use crate::doc::{Backend, Doc};
use crate::online::Online;
use crate::view::CharacterView;

/// The Put online job of campaign `id` (`bg`).
pub(crate) fn put_online_job(id: &chummer_core::campaign::CampaignId) -> String {
    format!("gm-put-online:{id}")
}

/// What a campaign's server says of it (an older file naming it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ServerCheck {
    /// It has the campaign: opened there.
    Has,
    /// It does not: imported here.
    Lacks,
    /// This device may not ask (not one of its admins).
    NotAdmin,
    /// Not reachable now: opened there all the same (changes wait here).
    Unreachable,
}

/// Asks the server `link` names whether it has its campaign (on another
/// thread: [`crate::bg`], job `job`).
pub(crate) fn check_server(net: &mut Online, link: &ServerLink, ctx: &egui::Context, job: &str, label: String) {
    let (Ok(url), Ok(id)) = (link.url.parse::<ServerUrl>(), link.campaign.parse::<CampaignId>()) else {
        crate::bg::spawn(ctx, job, label, || ServerCheck::Lacks);
        return;
    };
    let connect = net.connect_job(url);
    let rt = net.handle();
    crate::bg::spawn(ctx, job, label, move || {
        let Ok(connect) = connect else { return ServerCheck::Unreachable };
        rt.block_on(async move {
            let r = tokio::time::timeout(std::time::Duration::from_secs(20), async move {
                let c = connect.await.map_err(|_| ServerCheck::Unreachable)?;
                if !c.is_admin() {
                    return Err(ServerCheck::NotAdmin);
                }
                match c.server_request(chummer_net::wire::ServerRequest::Campaigns).await {
                    Ok(chummer_net::wire::ServerReply::Campaigns(list)) => Ok(if list.iter().any(|x| x.id == id) { ServerCheck::Has } else { ServerCheck::Lacks }),
                    _ => Err(ServerCheck::Unreachable),
                }
            })
            .await;
            match r {
                Ok(Ok(c)) | Ok(Err(c)) => c,
                Err(_) => ServerCheck::Unreachable,
            }
        })
    });
}

/// The server's character id of a member.
pub fn character_id(m: MemberId) -> CharacterId {
    if m == chummer_core::campaign::STASH {
        return CharacterId::new(msg::STASH);
    }
    CharacterId::new(m.to_string())
}

/// The member a server character id names.
pub fn member_id(c: &CharacterId) -> Option<MemberId> {
    c.0.parse().ok()
}

/// A member's owner as the campaign file has it (a player's device id).
fn owner_of(m: &chummer_core::campaign::Member) -> Option<EndpointId> {
    m.owner.as_deref().and_then(|o| o.parse().ok())
}

/// A player of an online campaign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlayerRow {
    pub name: String,
    /// The device id, in full (for the tooltip).
    pub id: String,
    pub connected: bool,
}

/// The online section, worked out for drawing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OnlineView {
    /// Connected to the campaign's server now.
    pub connected: bool,
    /// The campaign is online (on a server).
    pub online: bool,
    /// On the server in this app: on this computer only (no invites).
    pub local: bool,
    /// The server's address (players reach it there).
    pub server: Option<String>,
    /// Why the server is not reachable, when it is not.
    pub error: Option<String>,
    pub players: Vec<PlayerRow>,
    /// Every invite and every member added by device id.
    pub invites: Vec<InviteRow>,
}

/// How long an unclaimed invite works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Expiry {
    #[default]
    Never,
    Day,
    Week,
    Month,
}

impl Expiry {
    pub const ALL: [Expiry; 4] = [Expiry::Never, Expiry::Day, Expiry::Week, Expiry::Month];

    /// English; goes through `lang.tr`.
    pub fn label(self) -> &'static str {
        match self {
            Expiry::Never => "Until claimed",
            Expiry::Day => "1 day",
            Expiry::Week => "7 days",
            Expiry::Month => "30 days",
        }
    }

    /// Unix seconds when it ends, from `now`.
    pub fn at(self, now: u64) -> Option<u64> {
        let days = match self {
            Expiry::Never => return None,
            Expiry::Day => 1,
            Expiry::Week => 7,
            Expiry::Month => 30,
        };
        Some(now + days * 86_400)
    }
}

/// The New invite form.
#[derive(Debug, Clone, Default)]
pub(crate) struct InviteForm {
    pub label: String,
    /// The character to give the player when they claim the invite.
    pub assign: Option<MemberId>,
    pub expires: Expiry,
}

/// One row of the Players & invites list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowKey {
    Invite(InviteId),
    /// A member without an invite (another GM device).
    Member(EndpointId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RowState {
    Unclaimed { expires: Option<String> },
    Expired,
    /// By which device and when.
    Claimed { by: String, on: String },
    Revoked { on: String },
    /// A member without an invite.
    Direct,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InviteRow {
    pub key: RowKey,
    /// The GM's name for the player ("Anna").
    pub label: String,
    pub state: RowState,
    /// The device id in full (tooltip).
    pub node: Option<String>,
    pub connected: bool,
    pub last_seen: Option<String>,
    /// The characters the player has.
    pub characters: Vec<String>,
    /// The character they get on claiming.
    pub assign: Option<String>,
    /// The link's member key (to copy the link again).
    pub member: Option<MemberSecret>,
}

/// A step that needs a yes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Confirm {
    Revoke(InviteId),
    Reissue(InviteId),
    Remove(RowKey),
}

/// What the Players & invites list asked for (done after drawing).
enum InviteDo {
    OpenForm,
    CloseForm,
    Create,
    Copy(String),
    Ask(Confirm),
    Do(Confirm),
    Cancel,
    Dismiss,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn when(secs: u64) -> String {
    crate::history_ui::short_time(secs as i64 * 1000)
}

/// The AI access dialog: the label of the next key, the key just made
/// (shown once), the key whose revoke waits for a yes.
#[derive(Debug, Clone, Default)]
pub(crate) struct AiAccess {
    pub label: String,
    /// (Label, key) of the key just made.
    pub made: Option<(String, String)>,
    /// The label asked for, while the server makes the key.
    pub asked: Option<String>,
    pub revoke: Option<String>,
}

/// The `claude mcp add` command for an AI key on the server `server`.
pub(crate) fn mcp_command(server: &ServerUrl, key: &str) -> String {
    format!("claude mcp add --transport http chummer-notes {}/mcp --header \"Authorization: Bearer {key}\"", server.as_str().trim_end_matches('/'))
}

/// What putting a campaign online made: where it runs.
pub(crate) type PutOnline = Result<ServerLink, String>;

pub struct GmOnline {
    pub session: PlayerSession,
    pub link: InviteLink,
    /// Where players reach the server (invite links).
    public: ServerUrl,
    /// The New invite form, while open.
    form: Option<InviteForm>,
    /// The link just made (for whom, the link), with Copy.
    shown: Option<(String, String)>,
    /// A step waiting for a yes.
    confirm: Option<Confirm>,
    /// The label of the invite being made or re-issued (for `shown`).
    asked: Option<String>,
    /// Members, owners and the name as last sent to the server.
    signature: Vec<(MemberId, Option<String>)>,
    name: String,
    /// The replica's roll revision last taken.
    rolls_rev: u64,
    /// When it went online here: players' initiative rolls since then
    /// reach the tracker (not the old ones in the log).
    since: i64,
    /// Members whose character the server has had: when one goes from
    /// it (its player took it out), it leaves the campaign here too.
    on_server: std::collections::BTreeSet<MemberId>,
    /// The campaign rules last sent to the server (`Some(None)`: none).
    /// The rules last sent, and when (sent again when the server still
    /// has others after a while: the request may have been lost).
    rules_sent: Option<(Option<msg::CampaignRules>, std::time::Instant)>,
    /// Characters on their way up: how far the document here was when
    /// it was sent. What is changed before the server's copy takes its place
    /// is done again on that.
    sent: std::collections::BTreeMap<MemberId, crate::doc::LogMark>,
    /// The engine scope of the campaign's rulesets here, once joined (it
    /// stays the same for the session).
    scope: std::cell::OnceCell<String>,
    /// The GM's campaign document on the server.
    pub(crate) doc: super::campaign_doc::DocSync,
    /// What the server said to things given and taken back.
    pub(super) moved: super::stash::Moved,
    /// When the document was last compared with the server's.
    compared: std::time::Instant,
}

impl GmScreen {
    fn signature(&self) -> Vec<(MemberId, Option<String>)> {
        self.campaign.members.iter().map(|m| (m.id, m.owner.clone())).collect()
    }

    pub fn is_online(&self) -> bool {
        self.online.is_some()
    }

    /// Whether the campaign is kept on its server (its document there):
    /// the file is no longer written.
    pub fn doc_mode(&self) -> bool {
        self.online.as_ref().is_some_and(|o| o.doc.imported)
    }

    /// A change to the campaign's document its server has not taken, and
    /// cannot now (it is kept here).
    pub fn doc_unsent(&self) -> bool {
        self.online.as_ref().is_some_and(|o| !o.session.is_online() && (self.changed || o.doc.pending()))
    }

    /// Why the campaign's document could not be written (the chip).
    pub fn doc_error(&self) -> Option<&str> {
        self.online.as_ref().and_then(|o| o.doc.error.as_deref())
    }

    /// Members the import left out (tests).
    #[cfg(test)]
    pub fn left_out(&self) -> Vec<String> {
        self.online.as_ref().map(|o| o.doc.left_out.clone()).unwrap_or_default()
    }

    /// Send the campaign's document now (Retry, Save).
    pub fn doc_send_now(&mut self) {
        if let Some(o) = self.online.as_mut() {
            o.doc.error = None;
            o.doc.touch();
        }
    }

    /// Before an export: what is on its way to the server goes now.
    pub(crate) fn flush_for_export(&self, rt: &tokio::runtime::Handle) {
        if let Some(o) = &self.online {
            let s = o.session.clone();
            let _ = rt.block_on(async move { tokio::time::timeout(std::time::Duration::from_secs(10), s.sync()).await });
        }
    }

    /// Where the campaign's document is kept here (per server).
    fn kept_key(&self) -> String {
        super::campaign_doc::kept_key(&self.campaign.id.to_string(), self.campaign.server.as_ref().map(|s| s.url.as_str()))
    }

    /// The campaign's document as it is now.
    pub(crate) fn doc_now(&self) -> Vec<u8> {
        let mut c = self.campaign.clone();
        c.rolls = self.rolls.iter().take(super::rolls::KEPT).map(super::rolls::GmRoll::to_logged).collect();
        super::campaign_doc::encode(&c)
    }

    /// The campaign's document, each frame: changes made here go to the
    /// server, the server's (another device of the GM's) come here; the
    /// file is imported when the server has none.
    fn doc_tick(&mut self, views: &mut [CharacterView], status: &mut crate::pdf_ui::Status) -> bool {
        // A change that did not say so: the document compared with the
        // server's now and then.
        if !self.changed && self.doc_mode() {
            let due = self.online.as_ref().is_some_and(|o| o.compared.elapsed() >= std::time::Duration::from_secs(1) && !o.doc.pending());
            if due {
                let now = self.doc_now();
                let o = self.online.as_mut().expect("online");
                o.compared = std::time::Instant::now();
                if o.doc.base.as_ref().is_some_and(|(_, b)| *b != now) {
                    self.changed = true;
                }
            }
        }
        if self.changed && self.doc_mode() {
            self.changed = false;
            self.online.as_mut().expect("online").doc.touch();
        }
        let snapshot = std::cell::OnceCell::new();
        let step = {
            let GmScreen { online, campaign, rolls, .. } = &mut *self;
            let o = online.as_mut().expect("online");
            let session = o.session.clone();
            super::campaign_doc::tick(&mut o.doc, &session, &mut || {
                snapshot
                    .get_or_init(|| {
                        let mut c = campaign.clone();
                        c.rolls = rolls.iter().take(super::rolls::KEPT).map(super::rolls::GmRoll::to_logged).collect();
                        super::campaign_doc::encode(&c)
                    })
                    .clone()
            })
        };
        match step {
            super::campaign_doc::Step::Nothing => false,
            super::campaign_doc::Step::Take(doc) => {
                if let Err(e) = super::campaign_doc::apply(&mut self.campaign, &doc) {
                    *status = Some((e, true));
                    return false;
                }
                self.rolls = self.campaign.rolls.iter().map(super::rolls::GmRoll::from_logged).collect();
                let sig = self.signature();
                let o = self.online.as_mut().expect("online");
                o.signature = sig;
                o.name = self.campaign.name.clone();
                true
            }
            super::campaign_doc::Step::Import => {
                self.import(views, status);
                true
            }
        }
    }

    /// The server has no document of the campaign yet: the file's goes
    /// up, with every member's character the server lacks (and, on the
    /// server in this app, the campaign's rules). The file is left as it
    /// is; the import is noted.
    fn import(&mut self, views: &[CharacterView], status: &mut crate::pdf_ui::Status) {
        let doc = self.doc_now();
        let local = self.hosted.is_some();
        let o = self.online.as_mut().expect("online");
        let session = o.session.clone();
        // (What the server has: its membership lists them before their
        // sheets arrive.)
        let have: Vec<CharacterId> = session.try_replica().map(|r| r.characters().cloned().chain(r.membership().into_iter().flat_map(|m| m.characters.iter().map(|c| c.id.clone()))).collect()).unwrap_or_default();
        let engine = session.engine().clone();
        let mut reqs = Vec::new();
        let mut failed = Vec::new();
        let mut chars = Vec::new();
        for m in &self.campaign.members {
            let id = character_id(m.id);
            if have.contains(&id) {
                continue;
            }
            match super::doc_ref(&self.live, views, m.id) {
                Some(d) => {
                    chars.push(d.ch().clone());
                    o.sent.insert(m.id, d.log_mark());
                    reqs.push(AdminRequest::AddCharacter { id, owner: owner_of(m), snapshot: chummer_core::command::snapshot(d.ch()) });
                }
                None => failed.push(m.name.clone()),
            }
        }
        if local {
            let presets = presets_for(&engine, chars.iter());
            let mut first = Vec::new();
            if !presets.is_empty() {
                first.push(AdminRequest::SetPresets(presets));
            }
            first.push(AdminRequest::SetRollSettings(self.campaign.roll_settings));
            let rules = (!self.campaign.default_settings.is_empty()).then(|| msg::CampaignRules { preset: self.campaign.default_settings.clone(), required: self.campaign.settings_required });
            if let Some(d) = rules.as_ref().and_then(|r| preset_doc(&engine, &r.preset)) {
                first.push(AdminRequest::SetPresets(vec![d]));
            }
            reqs.splice(0..0, first);
            if rules.is_some() {
                reqs.push(AdminRequest::SetRules(rules.clone()));
                o.rules_sent = Some((rules, std::time::Instant::now()));
            }
        }
        if !reqs.is_empty() {
            session.admin_in_order(reqs);
        }
        super::campaign_doc::put_first(&mut o.doc, &session, doc);
        // The boards (their pictures go up as the server asks for them,
        // as for any board of the GM's).
        if local {
            let known: Vec<chummer_core::campaign::SceneId> = session.try_replica().map(|r| r.scenes().confirmed().keys().copied().chain(r.scenes().shown().keys().copied()).collect()).unwrap_or_default();
            let missing: Vec<_> = self.campaign.scenes.iter().filter(|s| !known.contains(&s.id)).cloned().collect();
            if !missing.is_empty() {
                session.edit_scenes(|c| {
                    for s in missing {
                        c.put(s);
                    }
                });
            }
            self.boards.uploaded = true;
        }
        super::campaign_doc::note_runs(&self.campaign.id.to_string(), self.path.as_deref(), self.campaign.server.clone());
        if !failed.is_empty() {
            *status = Some((format!("Not on the campaign's server (their files could not be loaded): {}", failed.join(", ")), true));
        }
        o.doc.left_out = failed;
    }

    /// Connects the GM's session of a campaign that is on a server (the
    /// file names it); every member's document is then backed by it.
    pub fn go_online(&mut self, net: &mut Online, engine: &Arc<Engine>, views: &mut [CharacterView]) -> Result<(), String> {
        if self.online.is_some() {
            return Ok(());
        }
        let Some(s) = self.campaign.server.clone().or_else(|| self.hosted.clone()) else { return Ok(()) };
        let url: ServerUrl = s.url.parse().map_err(|e| format!("The campaign's server address is not valid: {e}"))?;
        let public: ServerUrl = if s.public_url.trim().is_empty() { url.clone() } else { s.public_url.parse().map_err(|e| format!("{e}"))? };
        let campaign: CampaignId = s.campaign.parse().map_err(|e| format!("{e}"))?;
        let link = InviteLink { server: url, campaign, member: None };
        let session = net.gm_session(&link, engine)?;
        self.online = Some(GmOnline { session, link, public, form: None, shown: None, confirm: None, asked: None, signature: self.signature(), name: self.campaign.name.clone(), rolls_rev: u64::MAX, since: chummer_core::campaign::now_ms(), on_server: Default::default(), rules_sent: None, sent: Default::default(), scope: Default::default(), doc: Default::default(), moved: Default::default(), compared: std::time::Instant::now() });
        // The document as last known here (the server may not be
        // reachable now), with changes not sent yet.
        if let Some(k) = super::campaign_doc::kept(&self.kept_key()) {
            if super::campaign_doc::apply(&mut self.campaign, &k.mine).is_ok() {
                self.rolls = self.campaign.rolls.iter().map(super::rolls::GmRoll::from_logged).collect();
                let o = self.online.as_mut().expect("online");
                o.signature = self.campaign.members.iter().map(|m| (m.id, m.owner.clone())).collect();
                o.name = self.campaign.name.clone();
                // (The server's document is asked for all the same: the
                // changes kept here are made on it.)
                o.doc.kept = Some((k.version, k.base.clone()));
                // Kept on its server already (reachable or not): the file
                // is not written; changes wait here until it answers.
                o.doc.imported = true;
                if k.mine != k.base {
                    o.doc.touch();
                }
            }
        }
        self.online_docs(engine, views);
        Ok(())
    }

    /// Puts the campaign on the server at `url`: a move from the server
    /// in this app, everything it keeps (characters with their history,
    /// boards and pictures, chat, rolls, rulesets, knowledge base, the
    /// GM's document), sent in parts (`ServerRequest::ImportCampaign`) on
    /// another thread. [`GmScreen::take_put_online`] takes the answer; the
    /// copy here goes only once the server has it all.
    pub(crate) fn put_online(&mut self, net: &mut Online, engine: &Arc<Engine>, _views: &[CharacterView], url: ServerUrl) -> Result<(), String> {
        if self.hosted.is_none() {
            return Err("The campaign is online already.".into());
        }
        let id: CampaignId = self.campaign.id.to_string().parse().map_err(|e| format!("{e}"))?;
        // Not while it is still coming in here (its document, every sheet).
        let have = self.online.as_ref().map(|o| {
            let r = o.session.replica();
            // (The stash is no member.)
            let stash = character_id(chummer_core::campaign::STASH);
            r.membership().map_or(0, |m| m.characters.iter().filter(|c| c.id != stash).count()).max(r.characters().filter(|c| **c != stash).count())
        }).unwrap_or(0);
        let want = self.campaign.members.iter().filter(|m| !self.errors.contains_key(&m.id)).count();
        if !self.doc_mode() || have < want {
            return Err("The campaign is still coming in here: try again in a moment.".into());
        }
        // What is still on its way here goes first.
        let rt = net.handle();
        if self.changed {
            self.changed = false;
            if let Some(o) = self.online.as_mut() {
                o.doc.touch();
            }
        }
        let mine = self.doc_now();
        if let Some(o) = self.online.as_mut() {
            let s = o.session.clone();
            rt.block_on(async move { tokio::time::timeout(std::time::Duration::from_secs(10), s.sync()).await }).map_err(|_| "the campaign's server here did not answer".to_owned())?;
            if o.doc.pending() {
                super::campaign_doc::flush(&mut o.doc, &o.session, &rt, mine)?;
            }
        }
        let host = net.host(engine)?.server().clone();
        let connect = net.connect_job(url.clone())?;
        let characters = have as u32;
        crate::bg::run(put_online_job(&self.campaign.id), "Putting the campaign online…", move || -> PutOnline {
            let files = host.export_campaign(&id)?;
            rt.block_on(async move {
                let c = connect.await?;
                if !c.is_admin() {
                    return Err(format!("This device is not an admin of {}: add the server in Online Settings with its setup key.", url.host()));
                }
                let parts = chummer_sync::archive::parts(files);
                let n = parts.len();
                for (i, files) in parts.into_iter().enumerate() {
                    let req = chummer_net::wire::ServerRequest::ImportCampaign { id, part: i as u32, files, done: i + 1 == n, replace: false };
                    match c.server_request(req).await {
                        Ok(_) => {}
                        Err(chummer_net::NetError::Remote(e)) if e == chummer_sync::server::ALREADY_ON_SERVER => return Err(format!("{} has this campaign already.", url.host())),
                        Err(chummer_net::NetError::Remote(e)) => return Err(e),
                        // An older server reads no such request: it hangs up.
                        Err(e) => return Err(format!("{} did not take the campaign ({e}); it may be an older version: update it, then try again.", url.host())),
                    }
                }
                // Checked there before the copy here goes.
                match c.server_request(chummer_net::wire::ServerRequest::Campaigns).await.map_err(|e| e.to_string())? {
                    chummer_net::wire::ServerReply::Campaigns(list) if list.iter().any(|x| x.id == id && x.characters >= characters) => {}
                    _ => return Err(format!("{} does not list the campaign after taking it.", url.host())),
                }
                Ok(ServerLink { url: url.to_string(), public_url: String::new(), campaign: id.to_string() })
            })
        });
        Ok(())
    }

    /// A finished [`GmScreen::put_online`]: the file names the server, and
    /// the GM's session connects.
    pub(crate) fn take_put_online(&mut self, net: &mut Online, engine: &Arc<Engine>, views: &mut [CharacterView]) -> Option<Result<(), String>> {
        let r = crate::bg::take::<PutOnline>(&put_online_job(&self.campaign.id))?;
        Some(r.and_then(|link| {
            // From the server in this app to the one picked: its copy here
            // goes (kept in its deleted/ folder).
            if self.hosted.take().is_some() {
                self.close_online(net);
                if let Ok(id) = self.campaign.id.to_string().parse::<CampaignId>() {
                    if let Err(e) = net.host(engine).and_then(|h| h.server().delete_campaign(&id)) {
                        eprintln!("chummer-rs: the campaign's copy here stays: {e}");
                    }
                }
                // The members' documents leave its session (as they are
                // now): the new server's back them once it has them.
                for l in self.live.values_mut() {
                    if let Some(d) = l.doc.as_mut().filter(|d| d.is_online()) {
                        *d = Doc::with_author(d.ch().clone(), engine.clone(), AUTHOR);
                    }
                }
                for v in views.iter_mut().filter(|v| v.campaign_member.is_some() && v.doc().is_online()) {
                    let ch = v.ch().clone();
                    *v.doc_mut() = Doc::with_author(ch, engine.clone(), AUTHOR);
                }
            }
            super::campaign_doc::note_runs(&self.campaign.id.to_string(), self.path.as_deref(), Some(link.clone()));
            self.campaign.server = Some(link);
            self.go_online(net, engine, views)
        }))
    }

    /// Every member's document backed by the GM's session (those the
    /// server has).
    fn online_docs(&mut self, engine: &Arc<Engine>, views: &mut [CharacterView]) {
        let Some(o) = &mut self.online else { return };
        let session = o.session.clone();
        let have: Vec<CharacterId> = match session.try_replica() {
            Some(r) => r.characters().cloned().collect(),
            None => return,
        };
        let sent = &mut o.sent;
        // The server's copy, with what was changed here since it was sent.
        let mut take = |m: MemberId, old: Option<&Doc>, backend: Backend| -> Option<Doc> {
            let mut d = Doc::online(backend, engine.clone())?;
            if let (Some(from), Some(old)) = (sent.remove(&m), old) {
                for cmd in old.commands_since(from) {
                    d.set(cmd);
                }
            }
            Some(d)
        };
        for m in self.campaign.members.iter().map(|m| m.id).chain([chummer_core::campaign::STASH]) {
            let id = character_id(m);
            if !have.contains(&id) {
                continue;
            }
            let backend = || Backend::Player { session: session.clone(), id: id.clone() };
            if let Some(v) = views.iter_mut().find(|v| v.campaign_member == Some(m)) {
                if !v.doc().is_online() {
                    if let Some(d) = take(m, Some(v.doc()), backend()) {
                        *v.doc_mut() = d;
                    }
                }
                continue;
            }
            match self.live.get_mut(&m) {
                Some(l) if l.doc.as_ref().is_some_and(Doc::is_online) => {}
                Some(l) => {
                    if let Some(d) = take(m, l.doc.as_ref(), backend()) {
                        l.doc = Some(d);
                        l.seen = None;
                    }
                }
                None => {
                    if let Some(d) = take(m, None, backend()) {
                        let sheet = engine.sheet(&d);
                        self.errors.remove(&m);
                        self.live.insert(m, Live { doc: Some(d), sheet, seen: None, cursor: Default::default(), boosts: Vec::new() });
                    }
                }
            }
        }
    }

    /// Each frame: what the server said, roster and owner changes to the
    /// server, and documents not on screen take what arrived.
    pub(super) fn online_tick(&mut self, net: &mut Online, engine: &Arc<Engine>, views: &mut [CharacterView], status: &mut crate::pdf_ui::Status) {
        if let Some(r) = self.take_put_online(net, engine, views) {
            *status = Some(match r {
                Ok(()) => ("The campaign is online. Invite your players from Players & invites.".into(), false),
                Err(e) => (format!("Could not put the campaign online: {e}"), true),
            });
        }
        self.stash_answers(status);
        let Some(o) = &mut self.online else { return };
        // What the server answered.
        let mut docs = false;
        for ev in o.session.events() {
            match ev {
                Event::Admin(AdminReply::Invite { member, .. }) => {
                    let link = InviteLink { server: o.public.clone(), campaign: o.link.campaign, member: Some(member) };
                    // (Never a link to the server in this app.)
                    if self.hosted.is_some() {
                        continue;
                    }
                    o.shown = Some((o.asked.take().unwrap_or_default(), link.to_string()));
                }
                Event::Admin(AdminReply::AiKey { secret, .. }) => {
                    if let Some(a) = &mut self.ai_access {
                        a.made = Some((a.asked.take().unwrap_or_default(), secret.0));
                    }
                }
                Event::Admin(AdminReply::Reverted { dropped, stayed, .. }) => {
                    let mut said = if dropped.is_empty() { "Reverted.".to_owned() } else { format!("Reverted; dropped: {}.", dropped.join("; ")) };
                    if let Some(s) = chummer_sync::stayed(&stayed) {
                        said = format!("{said} {s}");
                    }
                    *status = Some((said, false));
                }
                Event::Admin(AdminReply::Rules { unswitched }) if !unswitched.is_empty() => {
                    *status = Some((format!("Some characters could not switch to the campaign's settings: {}", unswitched.join("; ")), true));
                }
                // Added here while the campaign's file, which has it, was
                // still going up: it is where it should be.
                Event::Error(e) if e.starts_with(chummer_sync::hub::ALREADY) => {}
                Event::Error(e) => {
                    *status = Some((e, true));
                    // A ruleset edit the server refused: back to its copy.
                    if let Some(r) = o.session.try_replica() {
                        r.install_presets(o.session.engine());
                    }
                }
                Event::Denied(d) => *status = Some((format!("The campaign's server refused: {d}"), true)),
                Event::Membership | Event::Updated(_) | Event::Removed(_) => docs = true,
                _ => {}
            }
        }
        docs |= self.doc_tick(views, status);
        // Who plays what, as the server says (a claimed invite, a change
        // from another GM device): into the campaign file, unless a change
        // made here is still on its way (that one wins).
        {
            let GmScreen { online, campaign, changed: dirty, notice, .. } = &mut *self;
            let o = online.as_mut().expect("online");
            if let Some(r) = o.session.try_replica() {
                if let Some(ms) = r.membership() {
                    // A character taken out on the server (by its player).
                    let now: std::collections::BTreeSet<MemberId> = ms.characters.iter().filter_map(|c| member_id(&c.id)).collect();
                    let gone: Vec<MemberId> = o.on_server.iter().filter(|m| !now.contains(m)).copied().collect();
                    for m in gone {
                        if let Some(name) = campaign.member(m).map(|x| x.name.clone()) {
                            campaign.members.retain(|x| x.id != m);
                            o.signature.retain(|(x, _)| *x != m);
                            *notice = Some((format!("{name} was taken out of the campaign."), false));
                            *dirty = true;
                        }
                    }
                    o.on_server = now;
                    // A character a player brought: a new member, theirs.
                    for info in &ms.characters {
                        let Some(mid) = member_id(&info.id) else { continue };
                        if campaign.member(mid).is_some() || o.signature.iter().any(|(x, _)| *x == mid) {
                            continue;
                        }
                        let (Some(owner), Some(ch)) = (info.owner, r.character(&info.id)) else { continue };
                        let mut m = chummer_core::campaign::Member::embedded(chummer_core::campaign::MemberKind::Character, ch);
                        m.id = mid;
                        m.assign(Some((Some(owner.to_string()), ms.members.iter().find(|x| x.id == owner).map(|x| x.name.clone()).unwrap_or_default())));
                        campaign.members.push(m);
                        o.signature.push((mid, Some(owner.to_string())));
                        *dirty = true;
                        docs = true;
                    }
                    for info in &ms.characters {
                        let Some(mid) = member_id(&info.id) else { continue };
                        let server = info.owner.map(|p| p.to_string());
                        let Some(slot) = o.signature.iter_mut().find(|(x, _)| *x == mid) else { continue };
                        let Some(m) = campaign.member_mut(mid) else { continue };
                        if m.owner == slot.1 && server != slot.1 {
                            m.assign(info.owner.map(|p| (server.clone(), ms.members.iter().find(|x| x.id == p).map(|x| x.name.clone()).unwrap_or_default())));
                            slot.1 = server;
                            *dirty = true;
                            docs = true;
                        }
                    }
                }
            }
        }
        // The campaign's rules are the server's: the campaign file takes
        // them (a change made on another device, or before), unless a
        // change made here is still on its way ([`GmScreen::set_rules`]).
        // (Not before a local campaign's file is imported: its rules go up
        // with it.)
        if self.hosted.is_none() || self.doc_mode() {
            let GmScreen { online, campaign, changed: dirty, .. } = &mut *self;
            let o = online.as_mut().expect("online");
            let has = o.session.try_replica().and_then(|r| r.membership().map(|m| m.rules.clone()));
            if let Some(has) = has {
                let waiting = o.rules_sent.as_ref().is_some_and(|(r, at)| *r != has && at.elapsed() < std::time::Duration::from_secs(10));
                let here = (!campaign.default_settings.is_empty()).then(|| msg::CampaignRules { preset: campaign.default_settings.clone(), required: campaign.settings_required });
                if !waiting && here != has {
                    campaign.default_settings = has.as_ref().map(|r| r.preset.clone()).unwrap_or_default();
                    campaign.settings_required = has.as_ref().is_some_and(|r| r.required);
                    *dirty = true;
                }
                if o.rules_sent.as_ref().is_some_and(|(r, _)| *r == has) {
                    o.rules_sent = None;
                }
            }
        }
        // The roster changed here: tell the server.
        let sig = self.signature();
        let o = self.online.as_mut().expect("online");
        if (sig != o.signature || self.campaign.name != o.name) && o.session.is_online() {
            {
                let have: Vec<CharacterId> = o.session.try_replica().map(|r| r.characters().cloned().collect()).unwrap_or_default();
                let old: std::collections::BTreeMap<MemberId, Option<String>> = o.signature.iter().cloned().collect();
                for m in &self.campaign.members {
                    let id = character_id(m.id);
                    if !have.contains(&id) && !old.contains_key(&m.id) {
                        if let Some(d) = super::doc_ref(&self.live, views, m.id) {
                            let snapshot = chummer_core::command::snapshot(d.ch());
                            o.sent.insert(m.id, d.log_mark());
                            o.session.admin_now(AdminRequest::AddCharacter { id, owner: owner_of(m), snapshot });
                        }
                    } else if old.get(&m.id).is_some_and(|ow| *ow != m.owner) {
                        o.session.admin_now(AdminRequest::SetOwner { id, owner: owner_of(m) });
                    }
                }
                for gone in old.keys().filter(|k| self.campaign.member(**k).is_none()) {
                    o.session.admin_now(AdminRequest::RemoveCharacter(character_id(*gone)));
                }
                if self.campaign.name != o.name {
                    o.session.admin_now(AdminRequest::SetName(self.campaign.name.clone()));
                }
                o.signature = sig;
                o.name = self.campaign.name.clone();
                docs = true;
            }
        }
        // Members whose character arrived since (or that a busy replica
        // kept from being swapped before).
        let local_left = self.live.values().any(|l| l.doc.as_ref().is_some_and(|d| !d.is_online())) || views.iter().any(|v| v.campaign_member.is_some() && !v.doc().is_online());
        if docs || local_left {
            self.online_docs(engine, views);
        }
        for l in self.live.values_mut() {
            if let Some(d) = l.doc.as_mut() {
                d.refresh();
            }
        }
        for v in views.iter_mut().filter(|v| v.campaign_member.is_some()) {
            v.doc_mut().refresh();
        }
        self.take_table_rolls();
    }

    /// The settings presets changed: members recompute. (A preset file
    /// of the GM's is not the campaign's: the campaign's rulesets change
    /// through [`GmScreen::send_ruleset`].)
    pub fn settings_changed(&mut self, _engine: &Arc<Engine>) {
        self.resync();
    }

    /// The engine scope of the campaign's rulesets at this GM's app (its
    /// campaign presets), once joined.
    pub fn rules_scope(&self) -> Option<String> {
        let o = self.online.as_ref()?;
        if let Some(s) = o.scope.get() {
            return Some(s.clone());
        }
        let s = o.session.try_replica()?.presets_scope()?;
        Some(o.scope.get_or_init(|| s).clone())
    }

    /// The GM sets the campaign's rules (`preset` empty: none). Online,
    /// the server is told at once: a preset of the GM's own goes to the
    /// campaign first (it keeps a copy; the file here stays the GM's).
    pub fn set_rules(&mut self, engine: &Engine, preset: String, required: bool) {
        let required = required && !preset.is_empty();
        if self.campaign.default_settings == preset && self.campaign.settings_required == required {
            return;
        }
        self.campaign.default_settings = preset.clone();
        self.campaign.settings_required = required;
        self.changed = true;
        let scope = self.rules_scope();
        let Some(o) = self.online.as_mut() else { return };
        let rules = (!preset.is_empty()).then(|| msg::CampaignRules { preset: preset.clone(), required });
        let mut reqs = Vec::new();
        let campaigns = scope.is_some_and(|s| engine.settings().campaign_presets(&s).any(|p| p.key() == preset));
        if !campaigns {
            if let Some(d) = preset_doc(engine, &preset) {
                reqs.push(AdminRequest::SetPresets(vec![d]));
            }
        }
        reqs.push(AdminRequest::SetRules(rules.clone()));
        o.session.admin_in_order(reqs);
        o.rules_sent = Some((rules, std::time::Instant::now()));
    }

    /// The GM saved one of the campaign's rulesets in Character Settings:
    /// to the server, with the version the edit started from (`base`).
    pub fn send_ruleset(&mut self, key: String, xml: String, base: Option<msg::Hash>) -> bool {
        let Some(o) = self.online.as_ref() else { return false };
        o.session.admin_now(AdminRequest::PutRuleset { key, xml, base });
        true
    }

    /// The campaign closes: its session ends (a change to its document
    /// not sent yet first goes, or is kept here for the next time).
    pub fn close_online(&mut self, net: &mut Online) {
        if self.online.as_ref().is_some_and(|o| o.doc.imported) {
            if self.changed {
                self.changed = false;
                self.online.as_mut().expect("online").doc.touch();
            }
            let mine = self.doc_now();
            let o = self.online.as_mut().expect("online");
            if o.doc.pending() {
                if let Err(e) = super::campaign_doc::flush(&mut o.doc, &o.session, &net.handle(), mine.clone()) {
                    eprintln!("chummer-rs: the campaign's last change stays here until it opens again: {e}");
                }
            }
            if let Some((version, base)) = o.doc.base.clone().or_else(|| o.doc.kept.clone()) {
                let key = self.kept_key();
                super::campaign_doc::keep(&key, &super::campaign_doc::Kept { version, base, mine });
            }
        } else if self.online.is_some() && self.changed {
            // Changed before its server answered at all (not reachable):
            // kept here, to go up when it is.
            let mine = self.doc_now();
            let key = self.kept_key();
            super::campaign_doc::keep(&key, &super::campaign_doc::Kept { version: 0, base: Vec::new(), mine });
        }
        if let Some(o) = self.online.take() {
            net.close_gm_session(&o.link.campaign);
        }
        self.rolls_seq = 0;
    }

    /// What the online section shows.
    pub(crate) fn online_view(&self, _net: &Online) -> OnlineView {
        let Some(o) = &self.online else { return OnlineView { online: self.campaign.server.is_some(), ..Default::default() } };
        let connected = o.session.is_online();
        let error = if connected { None } else { o.session.denied().map(|d| d.to_string()).or_else(|| o.session.last_error()) };
        if self.hosted.is_some() {
            return OnlineView { connected, online: false, local: true, error, ..Default::default() };
        }
        let mut v = OnlineView { connected, online: true, server: Some(o.public.to_string()), error, ..Default::default() };
        let Some(r) = o.session.try_replica() else { return v };
        let Some(g) = r.gm_state() else { return v };
        let now = now_secs();
        let char_name = |c: &CharacterId| member_id(c).and_then(|m| self.campaign.member(m)).map(|m| m.name.clone()).or_else(|| r.name(c).map(str::to_owned)).unwrap_or_else(|| c.to_string());
        let plays = |node: &EndpointId| r.membership().map(|m| m.characters.iter().filter(|c| c.owner == Some(*node)).map(|c| char_name(&c.id)).collect::<Vec<_>>()).unwrap_or_default();
        let me = r.me();
        v.players = g.members.iter().filter(|m| m.role == Role::Player).map(|m| PlayerRow { name: m.name.clone(), id: m.id.to_string(), connected: m.online }).collect();
        let mut list: Vec<&msg::InviteInfo> = g.invites.iter().collect();
        list.sort_by_key(|i| (i.created, i.label.clone()));
        v.invites = list
            .into_iter()
            .map(|i| {
                let node = i.claimed.map(|(n, _)| n);
                let member = node.and_then(|n| g.members.iter().find(|m| m.id == n));
                let state = match (i.revoked, i.claimed, i.expires) {
                    (Some(at), _, _) => RowState::Revoked { on: when(at) },
                    (None, Some((n, at)), _) => {
                        let name = member.map(|m| m.name.clone()).filter(|x| !x.is_empty() && *x != i.label);
                        RowState::Claimed { by: name.map_or_else(|| n.fmt_short().to_string(), |x| format!("{x} ({})", n.fmt_short())), on: when(at) }
                    }
                    (None, None, Some(e)) if e <= now => RowState::Expired,
                    (None, None, e) => RowState::Unclaimed { expires: e.map(when) },
                };
                InviteRow {
                    key: RowKey::Invite(i.id),
                    label: i.label.clone(),
                    state,
                    node: node.map(|n| n.to_string()),
                    connected: member.is_some_and(|m| m.online),
                    last_seen: member.and_then(|m| m.last_seen).map(when),
                    characters: node.map(|n| plays(&n)).unwrap_or_default(),
                    assign: i.assign.as_ref().map(char_name),
                    member: Some(i.member.clone()),
                }
            })
            .collect();
        v.invites.extend(g.members.iter().filter(|m| m.invite.is_none() && Some(m.id) != me).map(|m| InviteRow {
            key: RowKey::Member(m.id),
            label: m.name.clone(),
            state: RowState::Direct,
            node: Some(m.id.to_string()),
            connected: m.online,
            last_seen: m.last_seen.map(when),
            characters: plays(&m.id),
            assign: None,
            member: None,
        }));
        v
    }

    /// The campaign's AI keys (none: not online, or not told yet), and
    /// where the server is.
    pub(crate) fn ai_keys(&self) -> (Vec<msg::AiKeyInfo>, Option<ServerUrl>) {
        let Some(o) = self.online.as_ref().filter(|_| self.hosted.is_none()) else { return (Vec::new(), None) };
        let keys = o.session.try_replica().and_then(|r| r.gm_state().map(|g| g.ai_keys.clone())).unwrap_or_default();
        (keys, Some(o.public.clone()))
    }

    /// Asks the server for a new AI key, or to revoke one.
    pub(crate) fn ai_request(&mut self, req: AdminRequest) {
        if self.hosted.is_some() {
            return;
        }
        if let (Some(o), AdminRequest::CreateAiKey { label }) = (&self.online, &req) {
            if let Some(a) = &mut self.ai_access {
                a.asked = Some(label.clone());
                a.made = None;
            }
            o.session.admin_now(req);
        } else if let Some(o) = &self.online {
            o.session.admin_now(req);
        }
    }

    /// Opens the New invite form (the Invite buttons).
    pub(crate) fn new_invite(&mut self, _net: &Online) {
        if self.hosted.is_some() {
            return;
        }
        if let Some(o) = &mut self.online {
            o.form.get_or_insert_with(InviteForm::default);
            o.confirm = None;
        }
    }

    /// Players & invites: one invite (link) per player, with its state and
    /// actions.
    /// The GM's suggestion for each player's "Learning the rules" switch
    /// (hints, game terms, rule chips): the player's default until they
    /// flip it themselves.
    pub(crate) fn learning_ui(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let Some(o) = &self.online else { return };
        let members: Vec<(chummer_net::EndpointId, String, Option<bool>)> = o
            .session
            .try_replica()
            .and_then(|r| r.membership().map(|m| m.members.iter().filter(|x| x.role != chummer_net::invite::Role::Gm).map(|x| (x.id, x.name.clone(), x.learning)).collect()))
            .unwrap_or_default();
        if members.is_empty() {
            return;
        }
        let ws = crate::theme::ws(ui);
        ui.label(crate::workspace::widgets::overline(&lang.tr("Learning the rules"), &ws));
        ui.label(RichText::new(lang.tr("Suggest the learning aids (hints, game terms, rule chips) to a player. It is their default; their own switch wins.")).size(11.5).color(ws.muted));
        for (id, name, on) in members {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.allocate_ui_with_layout(egui::vec2(150.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_width(150.0);
                    ui.add(egui::Label::new(RichText::new(name).size(12.5).color(ws.text)).truncate());
                });
                let names = [lang.tr("Player decides"), lang.tr("On"), lang.tr("Off")];
                let values = [None, Some(true), Some(false)];
                let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
                let at = values.iter().position(|v| *v == on).unwrap_or(0);
                if let Some(i) = crate::workspace::widgets::segmented(ui, &items, at, 22.0).filter(|i| *i != at) {
                    o.session.admin_now(AdminRequest::SetLearning { member: id, on: values[i] });
                }
            });
        }
    }

    pub(crate) fn invites_ui(&mut self, ui: &mut egui::Ui, net: &mut Online, lang: &Language, status: &mut crate::pdf_ui::Status) {
        let Some(o) = &self.online else { return };
        // The server in this app: no player reaches it (never a link to
        // 127.0.0.1).
        if self.hosted.is_some() {
            return;
        }
        let v = self.online_view(net);
        let (form, shown, confirm) = (o.form.clone(), o.shown.clone(), o.confirm);
        let (public, campaign) = (o.public.clone(), o.link.campaign);
        let pal = crate::theme::ws(ui);
        let (muted, accent, error, text) = (pal.muted, pal.accent, pal.error, pal.text);
        let small = |t: String, c: Color32| RichText::new(t).size(11.5).color(c);
        let button = |ui: &mut egui::Ui, glyph: &str, label: &str| -> egui::Response { crate::workspace::widgets::button(ui, Some(glyph), label, crate::workspace::widgets::Look::Ghost, 22.0) };
        let mut todo: Option<InviteDo> = None;
        let mut form = form;

        ui.label(small(lang.tr("Each player gets their own link. The first device that opens it joins as that player; the link then works for nobody else."), muted));
        if form.is_none() && button(ui, crate::workspace::icons::USER_PLUS, &lang.tr("New invite…")).on_hover_text(lang.tr("A link for one player")).clicked() {
            todo = Some(InviteDo::OpenForm);
        }
        if let Some(f) = form.as_mut() {
            let frame = crate::workspace::widgets::card_frame(&pal);
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("gm_invite_form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label(lang.tr("Player"));
                    let hint = lang.tr("Name, e.g. Anna");
                    let r = crate::workspace::widgets::text_field(ui, &mut f.label, &hint, 170.0);
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !f.label.trim().is_empty() {
                        todo = Some(InviteDo::Create);
                    }
                    ui.end_row();
                    ui.label(lang.tr("Character"));
                    let none = lang.tr("None yet");
                    let current = f.assign.and_then(|m| self.campaign.member(m)).map(|m| m.name.clone()).unwrap_or_else(|| none.clone());
                    crate::combo::Combo::from_id_salt("gm_invite_assign").width(170.0).selected_text(current).show_ui(ui, |ui| {
                        if crate::combo::selectable_label(ui, f.assign.is_none(), &none).clicked() {
                            f.assign = None;
                        }
                        for m in &self.campaign.members {
                            let taken = owner_of(m).is_some();
                            let name = if taken { format!("{} ({})", m.name, lang.tr("played")) } else { m.name.clone() };
                            if crate::combo::selectable_label(ui, f.assign == Some(m.id), name).clicked() {
                                f.assign = Some(m.id);
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(lang.tr("Link works"));
                    crate::combo::Combo::from_id_salt("gm_invite_expiry").width(170.0).selected_text(lang.tr(f.expires.label())).show_ui(ui, |ui| {
                        for e in Expiry::ALL {
                            if crate::combo::selectable_label(ui, f.expires == e, lang.tr(e.label())).clicked() {
                                f.expires = e;
                            }
                        }
                    });
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    let ok = !f.label.trim().is_empty() && v.connected;
                    let create = ui.add_enabled_ui(ok, |ui| crate::workspace::widgets::button(ui, Some(crate::workspace::icons::LINK), &lang.tr("Create link"), crate::workspace::widgets::Look::Primary, 24.0)).inner;
                    let create = if v.connected { create } else { create.on_disabled_hover_text(lang.tr("Not connected to the campaign's server")) };
                    if create.clicked() {
                        todo = Some(InviteDo::Create);
                    }
                    if button(ui, crate::workspace::icons::X, &lang.tr("Cancel")).clicked() {
                        todo = Some(InviteDo::CloseForm);
                    }
                });
            });
        }
        if let Some((who, link)) = &shown {
            ui.label(small(lang.tr_fmt("Link for {0}: send it to that player only.", &[who]), accent));
            let mut t = link.clone();
            ui.add(egui::TextEdit::singleline(&mut t).desired_width((ui.available_width() - 16.0).max(60.0)).font(egui::TextStyle::Monospace));
            ui.horizontal(|ui| {
                if button(ui, crate::workspace::icons::COPY, &lang.tr("Copy")).clicked() {
                    ui.ctx().copy_text(link.clone());
                    *status = Some((lang.tr("Invite link copied."), false));
                }
                if button(ui, crate::workspace::icons::X, &lang.tr("Hide")).clicked() {
                    todo = Some(InviteDo::Dismiss);
                }
            });
        }
        if v.invites.is_empty() {
            ui.label(small(lang.tr("No invites yet."), muted));
        }
        for row in &v.invites {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let dot = match (&row.state, row.connected) {
                    (_, true) => accent,
                    (RowState::Revoked { .. } | RowState::Expired, _) => error,
                    _ => muted,
                };
                crate::workspace::widgets::dot(ui, dot, 7.0);
                let name = ui.label(RichText::new(&row.label).strong().color(text));
                if let Some(n) = &row.node {
                    name.on_hover_text(n);
                }
                let (tag, c) = match &row.state {
                    _ if row.connected => (lang.tr("online"), accent),
                    RowState::Unclaimed { .. } => (lang.tr("waiting for the player"), muted),
                    RowState::Expired => (lang.tr("expired"), error),
                    RowState::Claimed { .. } | RowState::Direct => (lang.tr("offline"), muted),
                    RowState::Revoked { .. } => (lang.tr("revoked"), error),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(small(tag, c));
                });
            });
            let mut facts: Vec<String> = Vec::new();
            match &row.state {
                RowState::Unclaimed { expires: Some(e) } => facts.push(lang.tr_fmt("not used yet; expires {0}", &[e])),
                RowState::Unclaimed { expires: None } => facts.push(lang.tr("not used yet")),
                RowState::Expired => facts.push(lang.tr("expired before anyone used it")),
                RowState::Claimed { by, on } => facts.push(lang.tr_fmt("joined from {0} on {1}", &[by, on])),
                RowState::Revoked { on } => facts.push(lang.tr_fmt("revoked {0}", &[on])),
                RowState::Direct => facts.push(lang.tr("GM device")),
            }
            if let (Some(seen), false) = (&row.last_seen, row.connected) {
                facts.push(lang.tr_fmt("last seen {0}", &[seen]));
            }
            if !row.characters.is_empty() {
                facts.push(lang.tr_fmt("plays {0}", &[&row.characters.join(", ")]));
            } else if let Some(a) = &row.assign {
                facts.push(lang.tr_fmt("gets {0} on joining", &[a]));
            }
            ui.label(small(facts.join(", "), muted));
            let here = |c: Confirm| confirm == Some(c);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let RowKey::Invite(id) = row.key {
                    let live = !matches!(row.state, RowState::Revoked { .. } | RowState::Expired);
                    if live && button(ui, crate::workspace::icons::COPY, &lang.tr("Copy link")).on_hover_text(lang.tr("The current link of this invite")).clicked() {
                        if let Some(m) = &row.member {
                            todo = Some(InviteDo::Copy(InviteLink { server: public.clone(), campaign, member: Some(m.clone()) }.to_string()));
                        }
                    }
                    if button(ui, crate::workspace::icons::ARROWS_CLOCKWISE, &lang.tr("New link")).on_hover_text(lang.tr("For a new device: the old link and the device that used it stop working")).clicked() {
                        todo = Some(InviteDo::Ask(Confirm::Reissue(id)));
                    }
                    if live && button(ui, crate::workspace::icons::PROHIBIT, &lang.tr("Revoke")).on_hover_text(lang.tr("Cut this player off: their link and device stop working")).clicked() {
                        todo = Some(InviteDo::Ask(Confirm::Revoke(id)));
                    }
                }
                let remove = crate::workspace::widgets::icon_button(ui, crate::workspace::icons::TRASH, 22.0);
                if remove.on_hover_text(lang.tr("Remove: take this player out of the campaign and the list")).clicked() {
                    todo = Some(InviteDo::Ask(Confirm::Remove(row.key)));
                }
            });
            let asked = match row.key {
                RowKey::Invite(id) => [Confirm::Revoke(id), Confirm::Reissue(id), Confirm::Remove(row.key)].into_iter().find(|c| here(*c)),
                RowKey::Member(_) => here(Confirm::Remove(row.key)).then_some(Confirm::Remove(row.key)),
            };
            if let Some(c) = asked {
                let (q, yes) = match c {
                    Confirm::Revoke(_) => (lang.tr_fmt("Revoke {0}? Their device is cut off at once and the link stops working.", &[&row.label]), lang.tr("Revoke")),
                    Confirm::Reissue(_) => (lang.tr_fmt("Give {0} a new link? The old link and the device that used it stop working; the new device gets their characters.", &[&row.label]), lang.tr("New link")),
                    Confirm::Remove(_) => (lang.tr_fmt("Remove {0} from the campaign? Their characters stay; give them to someone else.", &[&row.label]), lang.tr("Remove")),
                };
                ui.label(small(q, error));
                ui.horizontal(|ui| {
                    let go = crate::workspace::widgets::button(ui, None, &yes, crate::workspace::widgets::Look::Primary, 22.0);
                    let id = egui::Id::new("gm_invite_confirm_shown");
                    if ui.ctx().data(|d| d.get_temp::<Confirm>(id)) != Some(c) {
                        ui.ctx().data_mut(|d| d.insert_temp(id, c));
                        go.scroll_to_me(Some(egui::Align::Center));
                    }
                    if go.clicked() {
                        todo = Some(InviteDo::Do(c));
                    }
                    if button(ui, crate::workspace::icons::X, &lang.tr("Cancel")).clicked() {
                        todo = Some(InviteDo::Cancel);
                    }
                });
            }
        }
        // Do it.
        let labels: Vec<(RowKey, String)> = v.invites.iter().map(|r| (r.key, r.label.clone())).collect();
        let Some(o) = self.online.as_mut() else { return };
        o.form = form;
        match todo {
            None => {}
            Some(InviteDo::OpenForm) => o.form = Some(InviteForm::default()),
            Some(InviteDo::CloseForm) => o.form = None,
            Some(InviteDo::Dismiss) => o.shown = None,
            Some(InviteDo::Cancel) => o.confirm = None,
            Some(InviteDo::Ask(c)) => o.confirm = Some(c),
            Some(InviteDo::Create) => {
                if let Some(f) = o.form.take() {
                    o.asked = Some(f.label.trim().to_owned());
                    o.session.admin_now(AdminRequest::CreateInvite { label: f.label.trim().to_owned(), assign: f.assign.map(character_id), expires: f.expires.at(now_secs()) });
                }
            }
            Some(InviteDo::Copy(link)) => {
                ui.ctx().copy_text(link);
                *status = Some((lang.tr("Invite link copied."), false));
            }
            Some(InviteDo::Do(c)) => {
                o.confirm = None;
                let label = |k: RowKey| labels.iter().find(|(x, _)| *x == k).map(|(_, l)| l.clone()).unwrap_or_default();
                let msg = match c {
                    Confirm::Revoke(id) => {
                        o.session.admin_now(AdminRequest::RevokeInvite(id));
                        lang.tr_fmt("Revoked {0}.", &[&label(RowKey::Invite(id))])
                    }
                    Confirm::Reissue(id) => {
                        let who = label(RowKey::Invite(id));
                        o.asked = Some(who.clone());
                        o.session.admin_now(AdminRequest::ReissueInvite { id, expires: None });
                        lang.tr_fmt("New link for {0}; the old one no longer works.", &[&who])
                    }
                    Confirm::Remove(k @ RowKey::Invite(id)) => {
                        o.session.admin_now(AdminRequest::RemoveInvite(id));
                        lang.tr_fmt("Removed {0}.", &[&label(k)])
                    }
                    Confirm::Remove(k @ RowKey::Member(p)) => {
                        o.session.admin_now(AdminRequest::RemoveMember(p));
                        lang.tr_fmt("Removed {0}.", &[&label(k)])
                    }
                };
                *status = Some((msg, false));
            }
        }
    }

    /// The players who joined the campaign on its server: id and name.
    pub(super) fn joined_players(&self) -> Vec<(String, String)> {
        let Some(o) = &self.online else { return Vec::new() };
        o.session.try_replica().and_then(|r| r.gm_state().map(|g| g.members.iter().filter(|m| m.role == Role::Player).map(|m| (m.id.to_string(), m.name.clone())).collect())).unwrap_or_default()
    }

    /// The activity feed of an online campaign: the server's (every
    /// player's changes and the GM's, with authors; Revert on those that
    /// can be) and the GM's own notes, newest first. `None` offline.
    pub(super) fn online_rows(&self) -> Option<Vec<FeedRow>> {
        let o = self.online.as_ref()?;
        let r = o.session.try_replica()?;
        let g = r.gm_state()?;
        let oldest = |c: &CharacterId| g.revertible_from.iter().find(|(x, _)| x == c).map_or(u64::MAX, |(_, v)| *v);
        let mut rows: Vec<FeedRow> = g.feed.iter().rev().take(300).map(|f| FeedRow { at: f.at, who: f.character_name.clone(), text: f.to_string(), refused: f.rejected.is_some(), note: false, revert: f.version.filter(|v| *v >= oldest(&f.character)).map(|v| (f.character.clone(), v)) }).collect();
        rows.extend(self.campaign.log.iter().rev().take(100).filter(|i| !i.author.is_empty() || i.member.is_none()).map(|i| {
            let who = i.member.and_then(|m| self.campaign.member(m)).map(|m| m.name.as_str()).unwrap_or("");
            let text = if who.is_empty() || i.description.contains(who) { i.description.clone() } else { format!("{who} {}", i.description) };
            FeedRow { at: i.at, who: String::new(), text, refused: false, note: true, revert: None }
        }));
        rows.sort_by_key(|r| std::cmp::Reverse(r.at));
        Some(rows)
    }

    /// Revert: take a change back on the server; later changes are applied
    /// again on top. The answer arrives with the next frames.
    pub(crate) fn revert(&mut self, c: &CharacterId, v: u64, _views: &mut [CharacterView], status: &mut crate::pdf_ui::Status) -> bool {
        let Some(o) = &self.online else { return false };
        if !o.session.is_online() {
            *status = Some(("Not connected to the campaign's server.".into(), true));
            return false;
        }
        o.session.admin_now(AdminRequest::Revert { id: c.clone(), version: v });
        true
    }

    /// Who sees which rolls, on the server too.
    pub(crate) fn send_roll_settings(&self) {
        if let Some(o) = &self.online {
            o.session.admin_now(AdminRequest::SetRollSettings(self.campaign.roll_settings));
        }
    }

    /// The rolls the server sent since the last call (the players', and
    /// the GM's own once taken), each kept once.
    pub(crate) fn take_table_rolls(&mut self) {
        let Some(o) = &mut self.online else { return };
        let Some(r) = o.session.try_replica() else { return };
        if r.rolls_rev() == o.rolls_rev {
            return;
        }
        o.rolls_rev = r.rolls_rev();
        let names: std::collections::BTreeMap<EndpointId, String> = r.gm_state().map(|g| g.members.iter().map(|m| (m.id, m.name.clone())).collect()).unwrap_or_default();
        let new: Vec<super::GmRoll> = r
            .table_rolls()
            .iter()
            .map(|t| {
                let player = (t.author_role == Role::Player).then(|| names.get(&t.author).cloned().filter(|l| !l.is_empty()).unwrap_or_else(|| t.author_name.clone()));
                super::GmRoll::from_table(t, player, r.membership(), None)
            })
            .collect();
        drop(r);
        let since = o.since;
        for mut r in new {
            if self.rolls.iter().any(|x| x.id == r.id) {
                continue;
            }
            if let Some(m) = r.member.and_then(|m| self.campaign.member(m)) {
                r.who = m.name.clone();
            }
            // A player's own initiative roll (/init, their Initiative
            // card): the tracker takes it for their character.
            if let (true, Some(m), Some(score)) = (r.player.is_some() && r.rec.at >= since, r.member, r.rec.score()) {
                if let Some(e) = self.campaign.encounters.get_mut(self.encounter) {
                    if e.take_player_roll(m, score, r.rec.dice.clone()) {
                        self.changed = true;
                    }
                }
            }
            self.rolls.insert(0, r);
        }
        self.rolls.sort_by_key(|r| std::cmp::Reverse(r.at()));
        self.rolls.truncate(super::rolls::KEPT);
    }
}

/// The GM's own presets (not built-ins) the characters use, for the
/// server.
/// A settings preset to share (`None`: a built-in, which everyone has).
pub(crate) fn preset_doc(engine: &Engine, key: &str) -> Option<SharedPreset> {
    let lib = engine.settings();
    let p = lib.find(key)?;
    (!p.is_builtin()).then(|| SharedPreset { key: p.key(), name: p.name(), hash: p.content_hash(), xml: Some(p.raw.to_xml_string()) })
}

pub(crate) fn presets_for<'a>(engine: &Engine, chars: impl Iterator<Item = &'a Character>) -> Vec<SharedPreset> {
    let lib = engine.settings();
    let mut out: Vec<SharedPreset> = Vec::new();
    for ch in chars {
        let Some(p) = lib.find(&ch.field("settings")) else { continue };
        if p.is_builtin() || out.iter().any(|o| o.key == p.key()) {
            continue;
        }
        out.push(SharedPreset { key: p.key(), name: p.name(), hash: p.content_hash(), xml: Some(p.raw.to_xml_string()) });
    }
    out
}
