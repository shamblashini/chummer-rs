//! Boards and battle scenes on the authority server, and their copies in
//! the members' apps.
//!
//! The server holds every scene of a campaign ([`SceneStore`]) and applies
//! the members' [`SceneOp`]s to them, checking what each may change
//! ([`Scene::apply`]). What a member is sent is worked out from what they
//! may see: the GM every scene whole, a player only the scenes the GM
//! shares with them (every player, or the ones chosen), without hidden
//! objects ([`Scene::for_member`]).
//! The store remembers the copy each device was last sent and sends the
//! difference ([`diff`]), so a player is never sent what they may not see,
//! even in a command.
//!
//! An app shows its own changes at once ([`SceneCopies`]): they wait as
//! pending ops on top of the server's copy, and are put back on top
//! whenever the server's copy moves on.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use chummer_core::blob::BlobId;
use chummer_core::campaign::scene::{Author, Meta, ObjectId, Scene, SceneCmd};
use chummer_core::campaign::SceneId;
use chummer_net::invite::Role;
use chummer_net::EndpointId;
use serde::{Deserialize, Serialize};

/// The most scenes one campaign holds.
pub const MAX_SCENES: usize = 500;
/// Op ids remembered so a resent op is taken once.
const SEEN_OPS: usize = 4096;

/// A change a member sends: `op` is unique per device (a resend after a
/// lost answer is taken once).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneOp {
    pub op: u64,
    pub change: SceneChange,
}

impl SceneOp {
    /// The attack it puts on a scene.
    pub fn attack(&self) -> Option<(SceneId, &chummer_core::combat::Exchange)> {
        match &self.change {
            SceneChange::Cmd { scene, cmd: SceneCmd::PutExchange(x) } => Some((*scene, x)),
            _ => None,
        }
    }
}

/// What a [`SceneOp`] does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum SceneChange {
    /// A command on one scene.
    Cmd { scene: SceneId, cmd: SceneCmd },
    /// A new scene, or one replaced whole (the GM's: a board made offline
    /// is put on the server this way).
    Put(Box<Scene>),
    /// A scene taken out (the GM's).
    Delete(SceneId),
}

/// How a member's copy of one scene changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SceneUpdate {
    /// The scene as the member may see it (new to them, or too changed for commands).
    Snapshot(Box<Scene>),
    /// Commands that bring the member's copy up to date.
    Ops { scene: SceneId, ops: Vec<SceneCmd> },
    /// The member no longer sees the scene (deleted, or no longer shared).
    Gone(SceneId),
}

/// The server's answer to a member's ops, and its pushes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ScenesReply {
    pub updates: Vec<SceneUpdate>,
    /// Ops taken (applied, or seen before).
    pub acked: Vec<u64>,
    /// Ops refused, with why.
    pub refused: Vec<(u64, String)>,
}

impl ScenesReply {
    pub fn is_empty(&self) -> bool {
        self.updates.is_empty() && self.acked.is_empty() && self.refused.is_empty()
    }
}

/// A ping on a scene: "look here" (Alt+click), or the GM pulling every
/// player's view to `at` (`pull`: the zoom). Sent to who sees the scene,
/// never kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ping {
    pub scene: SceneId,
    pub at: [f64; 2],
    pub pull: Option<f64>,
    /// Who pinged (the server fills it in).
    pub who: String,
}

/// The commands that turn `old` into `new` (two copies of one scene), or
/// `None` when the order of the objects both have changed (then a
/// snapshot is simpler).
pub fn diff(old: &Scene, new: &Scene) -> Option<Vec<SceneCmd>> {
    let mut ops = Vec::new();
    let meta = Meta {
        name: (old.name != new.name).then(|| new.name.clone()),
        visibility: (old.visibility != new.visibility).then(|| new.visibility.clone()),
        players_edit: (old.players_edit != new.players_edit).then_some(new.players_edit),
        grid: (old.grid != new.grid).then_some(new.grid),
        fog: (old.fog.enabled != new.fog.enabled).then_some(new.fog.enabled),
        turn: (old.turn != new.turn).then_some(new.turn),
        tracker: (old.tracker != new.tracker).then(|| new.tracker.clone()),
        mods: (old.mods != new.mods).then(|| new.mods.clone()),
        conditions: (old.conditions != new.conditions).then_some(new.conditions),
        chase: (old.chase != new.chase).then(|| new.chase.clone()),
    };
    if meta != Meta::default() {
        ops.push(SceneCmd::SetMeta(meta));
    }
    let lit: Vec<[i32; 2]> = new.fog.revealed.difference(&old.fog.revealed).copied().collect();
    let dark: Vec<[i32; 2]> = old.fog.revealed.difference(&new.fog.revealed).copied().collect();
    if !lit.is_empty() {
        ops.push(SceneCmd::Fog { reveal: true, cells: lit });
    }
    if !dark.is_empty() {
        ops.push(SceneCmd::Fog { reveal: false, cells: dark });
    }
    let new_ids: HashSet<ObjectId> = new.objects.iter().map(|o| o.id).collect();
    let old_ids: HashSet<ObjectId> = old.objects.iter().map(|o| o.id).collect();
    let gone: Vec<ObjectId> = old.objects.iter().map(|o| o.id).filter(|id| !new_ids.contains(id)).collect();
    if !gone.is_empty() {
        ops.push(SceneCmd::Remove { ids: gone });
    }
    let kept_old: Vec<ObjectId> = old.objects.iter().map(|o| o.id).filter(|id| new_ids.contains(id)).collect();
    let kept_new: Vec<ObjectId> = new.objects.iter().map(|o| o.id).filter(|id| old_ids.contains(id)).collect();
    if kept_old != kept_new {
        return None;
    }
    // The attacks: those gone, then the new and changed ones.
    for e in old.combat.iter().filter(|e| !new.combat.iter().any(|n| n.id == e.id)) {
        ops.push(SceneCmd::DropExchange(e.id));
    }
    for e in &new.combat {
        if old.combat.iter().find(|o| o.id == e.id) != Some(e) {
            ops.push(SceneCmd::PutExchange(Box::new(e.clone())));
        }
    }
    for (i, o) in new.objects.iter().enumerate() {
        if !old_ids.contains(&o.id) {
            ops.push(SceneCmd::Add { object: o.clone(), index: Some(i) });
        } else if old.get(o.id) != Some(o) {
            ops.push(SceneCmd::Replace { object: o.clone() });
        }
    }
    Some(ops)
}

/// The scene as `peer` (a `role`) may see it.
pub fn view_for(scene: &Scene, role: Role, peer: &EndpointId) -> Option<Scene> {
    match role {
        Role::Gm => Some(scene.clone()),
        _ => scene.for_member(player_key(peer)),
    }
}

fn player_key(peer: &EndpointId) -> chummer_core::campaign::scene::PlayerKey {
    chummer_core::campaign::scene::PlayerKey(*peer.as_bytes())
}

fn author(role: Role, peer: EndpointId) -> Author {
    if role == Role::Gm {
        Author::Gm
    } else {
        Author::Player(player_key(&peer))
    }
}

/// A campaign's scenes on the server (`<campaign>/scenes/<id>.json`).
#[derive(Debug)]
pub struct SceneStore {
    dir: PathBuf,
    scenes: BTreeMap<SceneId, Scene>,
    /// The copy each device was last sent of each scene it sees.
    sent: BTreeMap<(EndpointId, SceneId), Scene>,
    seen: VecDeque<(EndpointId, u64)>,
    seen_set: HashSet<(EndpointId, u64)>,
}

impl SceneStore {
    /// The scenes saved in `dir` (unreadable files are skipped, and said).
    pub fn open(dir: &Path) -> SceneStore {
        let mut scenes = BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) != Some("json") {
                    continue;
                }
                match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Scene>(&b).map_err(|e| e.to_string())) {
                    Ok(s) => {
                        scenes.insert(s.id, s);
                    }
                    Err(e) => tracing::warn!("{}: {e}", p.display()),
                }
            }
        }
        SceneStore { dir: dir.to_owned(), scenes, sent: BTreeMap::new(), seen: VecDeque::new(), seen_set: HashSet::new() }
    }

    pub fn scenes(&self) -> impl Iterator<Item = &Scene> {
        self.scenes.values()
    }

    fn save(&self, id: &SceneId) -> std::io::Result<()> {
        let path = self.dir.join(format!("{id}.json"));
        match self.scenes.get(id) {
            Some(s) => {
                std::fs::create_dir_all(&self.dir)?;
                crate::persist::write_atomic(&path, &serde_json::to_vec(s).expect("scenes serialise"))
            }
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }

    /// Apply a member's ops in order. Returns the ops taken and refused,
    /// and whether anything changed.
    pub fn apply(&mut self, peer: EndpointId, role: Role, ops: Vec<SceneOp>) -> (Vec<u64>, Vec<(u64, String)>, bool) {
        let (mut acked, mut refused, mut changed) = (Vec::new(), Vec::new(), false);
        for op in ops {
            if self.seen_set.contains(&(peer, op.op)) {
                acked.push(op.op);
                continue;
            }
            match self.apply_one(peer, role, &op.change) {
                Ok(id) => {
                    if let Err(e) = self.save(&id) {
                        tracing::warn!("could not save scene {id}: {e}");
                    }
                    acked.push(op.op);
                    changed = true;
                }
                Err(e) => refused.push((op.op, e)),
            }
            self.seen.push_back((peer, op.op));
            self.seen_set.insert((peer, op.op));
            while self.seen.len() > SEEN_OPS {
                if let Some(old) = self.seen.pop_front() {
                    self.seen_set.remove(&old);
                }
            }
        }
        (acked, refused, changed)
    }

    fn apply_one(&mut self, peer: EndpointId, role: Role, change: &SceneChange) -> Result<SceneId, String> {
        match change {
            SceneChange::Cmd { scene, cmd } => {
                let s = self.scenes.get_mut(scene).ok_or("the board is no longer there")?;
                // A player may only touch a scene they see.
                if role != Role::Gm && !s.seen_by(player_key(&peer)) {
                    return Err("the board is no longer there".into());
                }
                s.apply(cmd, author(role, peer)).map_err(|e| e.to_string())?;
                Ok(*scene)
            }
            SceneChange::Put(scene) => {
                if role != Role::Gm {
                    return Err("only the GM adds boards".into());
                }
                if !self.scenes.contains_key(&scene.id) && self.scenes.len() >= MAX_SCENES {
                    return Err("too many boards".into());
                }
                // Checked the way commands are: rebuilt object by object.
                scene.check_extras().map_err(|e| e.to_string())?;
                let mut s = Scene { objects: Vec::new(), ..(**scene).clone() };
                for o in &scene.objects {
                    s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).map_err(|e| e.to_string())?;
                }
                s.version = scene.version.max(s.version);
                self.scenes.insert(s.id, s);
                Ok(scene.id)
            }
            SceneChange::Delete(id) => {
                if role != Role::Gm {
                    return Err("only the GM deletes boards".into());
                }
                self.scenes.remove(id).ok_or("the board is no longer there")?;
                Ok(*id)
            }
        }
    }

    /// Forget what `peer` was sent (it joined again: it gets snapshots).
    pub fn forget(&mut self, peer: &EndpointId) {
        self.sent.retain(|(p, _), _| p != peer);
    }

    /// What `peer` (a `role`) has not been sent yet; marks it sent.
    pub fn outgoing(&mut self, peer: EndpointId, role: Role) -> Vec<SceneUpdate> {
        self.outgoing_but(peer, role, &[])
    }

    /// [`SceneStore::outgoing`], without what is hidden from the players:
    /// a hidden drone's token and an attack with a hidden weapon show,
    /// not what they are.
    pub fn outgoing_but(&mut self, peer: EndpointId, role: Role, secrets: &[chummer_core::hidden::Secrets]) -> Vec<SceneUpdate> {
        let mut out = Vec::new();
        let mut visible = BTreeSet::new();
        for (id, s) in &self.scenes {
            let Some(mut view) = view_for(s, role, &peer) else { continue };
            for s in secrets {
                view.objects.retain_mut(|o| !matches!(o.kind, chummer_core::campaign::scene::Kind::Token { .. }) || s.scrub(o));
                view.combat.retain_mut(|e| s.scrub(e));
                view.tracker.rows.retain_mut(|r| s.scrub(r));
            }
            visible.insert(*id);
            match self.sent.get(&(peer, *id)) {
                Some(old) if *old == view => {}
                Some(old) => match diff(old, &view) {
                    Some(ops) if !ops.is_empty() => out.push(SceneUpdate::Ops { scene: *id, ops }),
                    Some(_) => {}
                    None => out.push(SceneUpdate::Snapshot(Box::new(view.clone()))),
                },
                None => out.push(SceneUpdate::Snapshot(Box::new(view.clone()))),
            }
            self.sent.insert((peer, *id), view);
        }
        let gone: Vec<SceneId> = self.sent.keys().filter(|(p, id)| *p == peer && !visible.contains(id)).map(|(_, id)| *id).collect();
        for id in gone {
            self.sent.remove(&(peer, id));
            out.push(SceneUpdate::Gone(id));
        }
        out
    }

    /// Whether `peer` (a `role`) may ping `scene` (and pull views: the GM only).
    pub fn may_ping(&self, peer: &EndpointId, role: Role, p: &Ping) -> bool {
        p.at.iter().all(|v| v.is_finite()) && p.pull.is_none_or(|z| z.is_finite() && z > 0.0) && (role == Role::Gm || p.pull.is_none()) && self.sees(peer, role, &p.scene)
    }

    /// Whether `scene` has the attack `id`.
    pub fn has_attack(&self, scene: &SceneId, id: u64) -> bool {
        self.scenes.get(scene).is_some_and(|s| s.combat.iter().any(|x| x.id == id))
    }

    /// Whether `peer` (a `role`) sees `scene`.
    pub fn sees(&self, peer: &EndpointId, role: Role, scene: &SceneId) -> bool {
        self.scenes.get(scene).is_some_and(|s| role == Role::Gm || s.seen_by(player_key(peer)))
    }

    /// Whether `peer` may fetch `blob`: it is shown in a scene they see.
    pub fn may_fetch(&self, peer: &EndpointId, role: Role, blob: &BlobId) -> bool {
        self.scenes.values().filter_map(|s| view_for(s, role, peer)).any(|v| v.blobs().iter().any(|b| b.id == *blob))
    }
}

/// An app's copies of the scenes it sees: the server's ([`Self::confirmed`])
/// and what it shows, with its own changes not yet taken on top.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneCopies {
    confirmed: BTreeMap<SceneId, Scene>,
    shown: BTreeMap<SceneId, Scene>,
    /// Ops not answered yet, oldest first.
    pending: Vec<SceneOp>,
    next_op: u64,
    /// Counts changes to what is shown.
    rev: u64,
}

impl SceneCopies {
    /// The scenes as shown (the server's with this app's changes on top).
    pub fn shown(&self) -> &BTreeMap<SceneId, Scene> {
        &self.shown
    }

    pub fn confirmed(&self) -> &BTreeMap<SceneId, Scene> {
        &self.confirmed
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Ops to send (all not answered: the server takes a resent one once).
    pub fn outbox(&self) -> &[SceneOp] {
        &self.pending
    }

    fn queue(&mut self, change: SceneChange) {
        if self.next_op == 0 {
            // Unique per device and run: start from the clock.
            self.next_op = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(1) as u64) << 8;
        }
        self.next_op += 1;
        self.pending.push(SceneOp { op: self.next_op, change });
        self.rev += 1;
    }

    /// Commands this app applied to `scene` (as shown): sent to the server.
    pub fn local(&mut self, scene: SceneId, cmds: Vec<SceneCmd>) {
        for cmd in cmds {
            if let Some(s) = self.shown.get_mut(&scene) {
                let _ = s.apply(&cmd, Author::Gm);
            }
            self.queue(SceneChange::Cmd { scene, cmd });
        }
    }

    /// The GM puts a scene on the server whole.
    pub fn put(&mut self, scene: Scene) {
        self.shown.insert(scene.id, scene.clone());
        self.queue(SceneChange::Put(Box::new(scene)));
    }

    /// The GM deletes a scene.
    pub fn delete(&mut self, id: SceneId) {
        self.shown.remove(&id);
        self.queue(SceneChange::Delete(id));
    }

    /// The server's answer or push. Returns the refusals (to show).
    pub fn take(&mut self, reply: &ScenesReply) -> Vec<String> {
        let mut touched: BTreeSet<SceneId> = BTreeSet::new();
        for u in &reply.updates {
            match u {
                SceneUpdate::Snapshot(s) => {
                    touched.insert(s.id);
                    self.confirmed.insert(s.id, (**s).clone());
                }
                SceneUpdate::Ops { scene, ops } => {
                    touched.insert(*scene);
                    if let Some(s) = self.confirmed.get_mut(scene) {
                        for op in ops {
                            if let Err(e) = s.apply(op, Author::Gm) {
                                tracing::warn!("scene {scene}: an update did not apply ({e})");
                            }
                        }
                    }
                }
                SceneUpdate::Gone(id) => {
                    touched.insert(*id);
                    self.confirmed.remove(id);
                }
            }
        }
        let answered: HashSet<u64> = reply.acked.iter().copied().chain(reply.refused.iter().map(|r| r.0)).collect();
        if !answered.is_empty() {
            for p in &self.pending {
                if answered.contains(&p.op) {
                    touched.extend(scene_of(&p.change));
                }
            }
            self.pending.retain(|p| !answered.contains(&p.op));
        }
        if touched.is_empty() {
            return Vec::new();
        }
        // What is shown: the server's copy with the ops still waiting on top.
        for id in &touched {
            match self.confirmed.get(id) {
                Some(s) => {
                    self.shown.insert(*id, s.clone());
                }
                None => {
                    self.shown.remove(id);
                }
            }
        }
        for p in &self.pending {
            match &p.change {
                SceneChange::Cmd { scene, cmd } if touched.contains(scene) => {
                    if let Some(s) = self.shown.get_mut(scene) {
                        let _ = s.apply(cmd, Author::Gm);
                    }
                }
                SceneChange::Put(s) if touched.contains(&s.id) => {
                    self.shown.insert(s.id, (**s).clone());
                }
                SceneChange::Delete(id) if touched.contains(id) => {
                    self.shown.remove(id);
                }
                _ => {}
            }
        }
        self.rev += 1;
        reply.refused.iter().map(|r| r.1.clone()).collect()
    }
}

fn scene_of(c: &SceneChange) -> Option<SceneId> {
    match c {
        SceneChange::Cmd { scene, .. } => Some(*scene),
        SceneChange::Put(s) => Some(s.id),
        SceneChange::Delete(id) => Some(*id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_core::campaign::scene::{Kind, Layer, Object, Rgba, SceneKind, Visibility};

    fn note(t: &str) -> Object {
        Object::new(Layer::Objects, 0.0, 0.0, 100.0, 100.0, Kind::Note { text: t.into(), color: Rgba::NOTES[0] })
    }

    fn peer(n: u8) -> EndpointId {
        chummer_net::SecretKey::from_bytes(&[n; 32]).public()
    }

    fn store() -> (SceneStore, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("chummer-scenes-{}-{}", std::process::id(), SceneId::random()));
        (SceneStore::open(&dir), dir)
    }

    fn op(n: u64, change: SceneChange) -> SceneOp {
        SceneOp { op: n, change }
    }

    #[test]
    fn diff_turns_one_copy_into_the_other() {
        let mut a = Scene::new("x", SceneKind::Board);
        for t in ["1", "2", "3"] {
            a.apply(&SceneCmd::Add { object: note(t), index: None }, Author::Gm).unwrap();
        }
        let mut b = a.clone();
        b.apply(&SceneCmd::Remove { ids: vec![a.objects[1].id] }, Author::Gm).unwrap();
        b.apply(&SceneCmd::Add { object: note("4"), index: Some(1) }, Author::Gm).unwrap();
        let mut moved = b.objects[0].clone();
        moved.x = 9.0;
        b.apply(&SceneCmd::Replace { object: moved }, Author::Gm).unwrap();
        b.apply(&SceneCmd::SetMeta(Meta { name: Some("y".into()), ..Default::default() }), Author::Gm).unwrap();
        let ops = diff(&a, &b).unwrap();
        let mut c = a.clone();
        for o in &ops {
            c.apply(o, Author::Gm).unwrap();
        }
        assert_eq!((c.objects, c.name), (b.objects.clone(), b.name.clone()));
        // A new order of the same objects: a snapshot instead.
        let mut d = a.clone();
        d.apply(&SceneCmd::Reorder { id: a.objects[0].id, index: 2 }, Author::Gm).unwrap();
        assert_eq!(diff(&a, &d), None);
    }

    #[test]
    fn players_are_sent_only_what_they_may_see() {
        let (mut st, dir) = store();
        let (gm, anna) = (peer(1), peer(2));
        let mut s = Scene::new("Leads", SceneKind::Board);
        let open = note("open");
        let mut secret = note("secret");
        secret.hidden = true;
        s.objects = vec![open.clone(), secret.clone()];
        let id = s.id;
        let (acked, refused, _) = st.apply(gm, Role::Gm, vec![op(1, SceneChange::Put(Box::new(s)))]);
        assert_eq!((acked, refused), (vec![1], vec![]));
        assert!(st.outgoing(anna, Role::Player).is_empty(), "a GM board is sent to no player");
        assert!(matches!(&st.outgoing(gm, Role::Gm)[..], [SceneUpdate::Snapshot(_)]));
        // Shared: Anna gets it without the hidden note.
        st.apply(gm, Role::Gm, vec![op(2, SceneChange::Cmd { scene: id, cmd: SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Players), ..Default::default() }) })]);
        match &st.outgoing(anna, Role::Player)[..] {
            [SceneUpdate::Snapshot(v)] => assert_eq!(v.objects.iter().map(|o| o.id).collect::<Vec<_>>(), vec![open.id]),
            other => panic!("{other:?}"),
        }
        // Changing the hidden note sends Anna nothing; showing it sends an Add.
        let mut moved = secret.clone();
        moved.x = 50.0;
        st.apply(gm, Role::Gm, vec![op(3, SceneChange::Cmd { scene: id, cmd: SceneCmd::Replace { object: moved.clone() } })]);
        assert!(st.outgoing(anna, Role::Player).is_empty());
        moved.hidden = false;
        st.apply(gm, Role::Gm, vec![op(4, SceneChange::Cmd { scene: id, cmd: SceneCmd::Replace { object: moved } })]);
        assert!(matches!(&st.outgoing(anna, Role::Player)[..], [SceneUpdate::Ops { ops, .. }] if matches!(&ops[..], [SceneCmd::Add { .. }])));
        // Anna may not edit a read-only board; the GM back to GM-only: Gone.
        let (_, refused, _) = st.apply(anna, Role::Player, vec![op(1, SceneChange::Cmd { scene: id, cmd: SceneCmd::Remove { ids: vec![open.id] } })]);
        assert_eq!(refused.len(), 1);
        st.apply(gm, Role::Gm, vec![op(5, SceneChange::Cmd { scene: id, cmd: SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Gm), ..Default::default() }) })]);
        assert_eq!(st.outgoing(anna, Role::Player), vec![SceneUpdate::Gone(id)]);
        // Saved, and read back.
        assert_eq!(SceneStore::open(&dir).scenes.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn players_move_their_own_tokens_on_a_shared_battle_map() {
        let (mut st, dir) = store();
        let (gm, anna, ben) = (peer(1), peer(2), peer(3));
        let mut s = Scene::new("Fight", SceneKind::Battle);
        s.visibility = Visibility::Players;
        let mut hers = note("Anna's sam");
        hers.owner = Some(chummer_core::campaign::scene::PlayerKey(*anna.as_bytes()).hex());
        s.objects = vec![hers.clone()];
        let id = s.id;
        st.apply(gm, Role::Gm, vec![op(1, SceneChange::Put(Box::new(s)))]);
        let mv = |n| op(n, SceneChange::Cmd { scene: id, cmd: SceneCmd::Translate { ids: vec![hers.id], dx: 1.0, dy: 0.0 } });
        let (acked, refused, _) = st.apply(anna, Role::Player, vec![mv(1)]);
        assert_eq!((acked, refused.len()), (vec![1], 0), "hers to move");
        let (_, refused, _) = st.apply(ben, Role::Player, vec![mv(1)]);
        assert_eq!(refused.len(), 1, "not Ben's");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_resent_op_is_taken_once() {
        let (mut st, dir) = store();
        let gm = peer(1);
        let s = Scene::new("b", SceneKind::Board);
        let id = s.id;
        st.apply(gm, Role::Gm, vec![op(1, SceneChange::Put(Box::new(s)))]);
        let add = op(2, SceneChange::Cmd { scene: id, cmd: SceneCmd::Add { object: note("x"), index: None } });
        st.apply(gm, Role::Gm, vec![add.clone()]);
        let (acked, refused, changed) = st.apply(gm, Role::Gm, vec![add]);
        assert_eq!((acked, refused, changed), (vec![2], vec![], false));
        assert_eq!(st.scenes[&id].objects.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_app_shows_its_changes_at_once_and_on_top_of_others() {
        let (mut st, dir) = store();
        let (gm, anna) = (peer(1), peer(2));
        let mut s = Scene::new("b", SceneKind::Board);
        s.visibility = Visibility::Players;
        s.players_edit = true;
        let id = s.id;
        let mut app = SceneCopies::default();
        app.put(s);
        let (acked, refused, _) = st.apply(gm, Role::Gm, app.outbox().to_vec());
        app.take(&ScenesReply { updates: st.outgoing(gm, Role::Gm), acked, refused });
        assert!(app.outbox().is_empty());
        // The GM's app adds a note (shown at once); before the server takes
        // it, Anna's note arrives first.
        let mine = note("mine");
        app.local(id, vec![SceneCmd::Add { object: mine.clone(), index: None }]);
        assert_eq!(app.shown()[&id].objects.len(), 1);
        let theirs = note("theirs");
        st.apply(anna, Role::Player, vec![op(1, SceneChange::Cmd { scene: id, cmd: SceneCmd::Add { object: theirs.clone(), index: None } })]);
        app.take(&ScenesReply { updates: st.outgoing(gm, Role::Gm), ..Default::default() });
        assert_eq!(app.shown()[&id].objects.iter().map(|o| o.id).collect::<Vec<_>>(), vec![theirs.id, mine.id], "mine stays on top until taken");
        let (acked, refused, _) = st.apply(gm, Role::Gm, app.outbox().to_vec());
        app.take(&ScenesReply { updates: st.outgoing(gm, Role::Gm), acked, refused });
        assert!(app.outbox().is_empty());
        assert_eq!(app.shown()[&id], st.scenes[&id]);
        assert_eq!(app.confirmed()[&id], st.scenes[&id]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
