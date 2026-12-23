//! The GM's stash and what the GM hides: an item moves exactly once, and
//! no byte sent to a player names anything hidden from them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use chummer_core::character::Character;
use chummer_core::command::{self, Command};
use chummer_core::engine::Engine;
use chummer_core::hidden;
use chummer_core::xml::Element;
use chummer_net::invite::{CampaignId, Role};
use chummer_net::wire::Frame;
use chummer_net::{EndpointId, SecretKey};
use chummer_sync::hub::{Caller, CampaignHub, AUTHORITY_FILE};
use chummer_sync::msg::{self, AdminReply, AdminRequest, ChatBody, ClientMessage, PushBody, ResyncRequest, ServerMessage, STASH};
use chummer_sync::{Authority, CharacterId, Replica};

fn engine() -> &'static Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| Arc::new(Engine::load().expect("game data")))
}

fn fixture(name: &str) -> Character {
    Character::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures").join(name)).unwrap()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-hidden-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A member's app: its copy, and everything it was sent.
struct Dev {
    caller: Caller,
    rx: tokio::sync::mpsc::UnboundedReceiver<Frame>,
    r: Replica,
    got: Vec<Vec<u8>>,
    /// Characters sent whole, and changes sent as they are.
    whole: usize,
    steps: usize,
}

impl Dev {
    fn new(device: EndpointId, conn: u64) -> Dev {
        let (outbox, rx) = tokio::sync::mpsc::unbounded_channel();
        Dev { caller: Caller { device, admin: false, admin_name: String::new(), conn, outbox }, rx, r: Replica::new(), got: Vec::new(), whole: 0, steps: 0 }
    }

    fn take(&mut self, bytes: Vec<u8>) -> ServerMessage {
        let m: ServerMessage = msg::decode(&bytes).unwrap();
        self.got.push(bytes);
        let pushes: Vec<&msg::Push> = match &m {
            ServerMessage::Joined { pushes, .. } => pushes.iter().collect(),
            ServerMessage::Ack(a) => vec![&a.update],
            ServerMessage::Push(p) => vec![p],
            _ => Vec::new(),
        };
        let mut open = Vec::new();
        for p in pushes {
            match &p.body {
                PushBody::Snapshot { bytes, .. } => {
                    self.whole += 1;
                    open.push(chummer_core::chum5lz::decompress(bytes).unwrap());
                }
                PushBody::Entries(e) => self.steps += e.len(),
            }
            for e in p.entries() {
                if let Command::Revert { snapshot, .. } = &e.env.cmd {
                    if !snapshot.is_empty() {
                        open.push(chummer_core::chum5lz::decompress(snapshot).unwrap());
                    }
                }
            }
        }
        self.got.extend(open);
        self.r.handle(engine(), m.clone());
        m
    }

    fn pump(&mut self) {
        while let Ok(f) = self.rx.try_recv() {
            if let Frame::Push { payload, .. } = f {
                self.take(payload);
            }
        }
    }

    fn ask(&mut self, hub: &CampaignHub, m: ClientMessage) -> ServerMessage {
        self.pump();
        let bytes = hub.request(&self.caller, &msg::encode(&m));
        let m = self.take(bytes);
        self.pump();
        m
    }

    fn join(&mut self, hub: &CampaignHub) {
        let m = self.r.join_message(engine(), "", None);
        assert!(matches!(self.ask(hub, m), ServerMessage::Joined { .. }));
    }

    /// Makes a change and sends it; what the server refused.
    fn edit(&mut self, hub: &CampaignHub, c: &CharacterId, cmd: Command) -> Result<(), String> {
        self.pump();
        self.r.edit(engine(), c, cmd).map_err(|e| format!("here: {}", e.reason))?;
        let batch = self.r.batch(c).ok_or("nothing to send")?;
        match self.ask(hub, ClientMessage::Submit(batch)) {
            ServerMessage::Ack(a) => a.rejected.first().map_or(Ok(()), |r| Err(r.reason.clone())),
            m => Err(format!("{m:?}")),
        }
    }

    fn admin(&mut self, hub: &CampaignHub, req: AdminRequest) -> Result<AdminReply, String> {
        match self.ask(hub, ClientMessage::Admin(req)) {
            ServerMessage::Admin(r) => Ok(r),
            ServerMessage::Error(e) => Err(e),
            m => panic!("{m:?}"),
        }
    }
}

struct Table {
    dir: PathBuf,
    hub: CampaignHub,
    gm: Dev,
    anna: Dev,
    c: CharacterId,
    /// What was hidden so far.
    past: hidden::Secrets,
    /// How many messages the player had by each check.
    seen: Vec<(usize, String)>,
}

/// A campaign with a GM's device, a player and their character.
fn table(name: &str, ch: Character) -> Table {
    let dir = tmp(name);
    let id = || SecretKey::generate().public();
    let (gm, anna) = (id(), id());
    let mut a = Authority::new(CampaignId::random(), id(), "Server");
    a.add_member(gm, Role::Gm, "GM");
    a.add_member(anna, Role::Player, "Anna");
    let c = CharacterId::new("c1");
    a.save(&dir.join(AUTHORITY_FILE)).unwrap();
    let hub = CampaignHub::open(&dir, engine().clone()).unwrap();
    let mut t = Table { dir, hub, gm: Dev::new(gm, 1), anna: Dev::new(anna, 2), c, past: Default::default(), seen: Vec::new() };
    t.gm.join(&t.hub);
    t.anna.join(&t.hub);
    let stash = chummer_core::items::bundle::stash(engine()).unwrap();
    for (id, ch) in [(t.c.clone(), ch), (CharacterId::new(STASH), stash)] {
        t.gm.admin(&t.hub, AdminRequest::AddCharacter { id, owner: None, snapshot: command::snapshot(&ch) }).unwrap();
    }
    t
}

impl Table {
    /// Both copies are the server's: the GM's whole, the player's view.
    fn agree(&mut self, when: &str) {
        self.gm.pump();
        self.anna.pump();
        self.seen.push((self.anna.got.len(), when.to_owned()));
        let a = self.hub.authority();
        let full = a.character(&self.c).unwrap();
        assert_eq!(self.gm.r.confirmed_hash(&self.c), a.hash(&self.c), "{when}: the GM's copy");
        let mine = self.anna.r.confirmed(&self.c).unwrap_or_else(|| panic!("{when}: no copy"));
        assert!(!self.anna.r.needs_resync(&self.c), "{when}");
        let view = match hidden::view_after(full, engine(), &self.past) {
            Some(v) => {
                self.past.update(Some(&v.secrets), &v.ch);
                v.ch
            }
            None => full.clone(),
        };
        assert_eq!(command::state_hash(mine), command::state_hash(&view), "{when}: the player's copy");
        assert_eq!(hidden::check(full, mine, engine()), Ok(()), "{when}: the player's numbers");
    }
}

/// Puts a uniquely named thing of every kind on the character, copied
/// from the sample characters: (list, guid, name, record id).
fn plant(ch: &mut Character) -> Vec<(&'static str, String, String, String)> {
    let mut out = Vec::new();
    let donors = [fixture("Munin_Career.chum5"), fixture("Barrett.chum5"), fixture("Soma (Career).chum5"), fixture("Serpent.chum5")];
    for (list, tag) in hidden::KINDS {
        let e = donors.iter().flat_map(|d| d.items(list, tag)).find(|e| e.get("parentid").is_empty()).unwrap_or_else(|| panic!("a {tag}"));
        let mut e: Element = e.clone();
        let n = out.len();
        let (guid, name, record) = (format!("deadbeef-{n:04}-4000-8000-00000000feed"), format!("Qzx{tag} Zanzibar"), format!("cafebabe-{n:04}-4000-8000-00000000f00d"));
        e.set_child_text("guid", guid.clone());
        e.set_child_text("name", name.clone());
        e.set_child_text(if e.child("sourceid").is_some() { "sourceid" } else { "id" }, record.clone());
        for k in ["children", "mods", "accessories"] {
            e.remove_children(k);
        }
        ch.items_mut(list).push(e);
        // Each makes the character better at something.
        let kind = ["Initiative", "Armor", "Memory", "Composure"][n % 4];
        ch.improvements.list.push(chummer_core::improvement::Improvement { kind: kind.into(), source: "Gear".into(), source_name: guid.clone(), val: 1.0, rating: 1, enabled: true, ..Default::default() });
        out.push((list, guid, name, record));
    }
    ch.nuyen = 100_000.0;
    ch.karma = 200;
    out
}

fn dice(name: &str) -> chummer_core::dice::RollRecord {
    chummer_core::dice::RollRecord { at: 1_000, label: name.into(), pool: 4, dice: vec![1, 5, 6, 2], ..Default::default() }
}

#[test]
fn nothing_hidden_reaches_a_player() {
    let mut ch = fixture("Soma (Career).chum5");
    let secrets = plant(&mut ch);
    let mut t = table("leaks", ch);
    let c = t.c.clone();
    let (gm, hub) = (&mut t.gm, &t.hub);
    for (list, guid, name, _) in &secrets {
        let hint = if *list == "cyberwares" { "An itch behind the left ear" } else { "" };
        gm.edit(hub, &c, Command::SetHidden { container: (*list).into(), guid: guid.clone(), hidden: Some(hint.into()) }).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    // The character goes to its player only now: they never knew.
    gm.admin(hub, AdminRequest::SetOwner { id: c.clone(), owner: Some(t.anna.caller.device) }).unwrap();
    t.agree("given to the player");
    let first = (t.anna.whole, t.anna.steps);
    assert_eq!(first, (1, 0));

    // The player plays: their own changes need no fresh copy.
    let mine = t.anna.r.character(&c).unwrap().clone();
    let of = |list: &str, tag: &str| mine.items(list, tag)[0].get("guid");
    let (gear, weapon, spell) = (of("gears", "gear"), of("weapons", "weapon"), of("spells", "spell"));
    let expense = |karma, gain, amount: f64| Command::ManualExpense { karma, gain, expense: chummer_core::career::ManualExpense { amount, reason: "Groceries".into(), ..Default::default() } };
    let skill = mine.skills.iter().find(|s| s.karma + s.base > 0).unwrap().guid.clone();
    let examples = Command::examples();
    let mut made = 0;
    let mut own = vec![
        expense(false, true, 500.0),
        expense(true, true, 20.0),
        expense(false, false, 100.0),
        Command::SetField { key: "alias".into(), value: "Raven".into() },
        Command::SetItemText { guid: gear.clone(), field: "notes".into(), value: "mine".into() },
        Command::SetImprovementEnabled { at: command::ImprovementRef { index: mine.improvements.list.iter().position(|i| i.source != hidden::UNKNOWN).unwrap() as u32, source: mine.improvements.list.iter().find(|i| i.source != hidden::UNKNOWN).unwrap().source_name.clone() }, on: false },
        Command::RemoveItem { container: "gears".into(), guid: gear.clone() },
    ];
    // One of every command there is, on what the player has.
    let json = serde_json::to_string(&examples).unwrap();
    let on = |guid: &str| serde_json::from_str::<Vec<Command>>(&json.replace("6a4d1c2e-0000-4000-8000-000000000001", guid)).unwrap();
    for g in [&weapon, &spell, &skill] {
        own.extend(on(g).into_iter().filter(|c| !c.gm_only() && !matches!(c, Command::Revert { .. })));
    }
    for cmd in own {
        if t.anna.edit(&t.hub, &c, cmd).is_ok() {
            made += 1;
        }
    }
    t.agree("the player's changes");
    assert!(made > 25, "{made}");
    let (whole, steps) = (t.anna.whole - first.0, t.anna.steps);
    println!("the player's {made} changes: {steps} as they are, {whole} fresh copies");
    assert!(whole * 5 <= made, "{whole} fresh copies for {made} changes");

    // The player reaches for what is hidden (they can't, and learn nothing).
    for (list, guid, name, _) in &secrets {
        for cmd in [Command::SetItemText { guid: guid.clone(), field: "notes".into(), value: "?".into() }, Command::RemoveItem { container: (*list).into(), guid: guid.clone() }, Command::SetHidden { container: (*list).into(), guid: guid.clone(), hidden: None }] {
            let id = msg::OpId { origin: [7; 16], seq: 1000 + t.anna.got.len() as u64 };
            let a = t.hub.authority();
            let (base_version, base_hash) = (t.anna.r.version(&c).unwrap(), t.anna.r.confirmed_hash(&c).unwrap());
            drop(a);
            let batch = msg::SubmitBatch { character: c.clone(), base_version, base_hash, ops: vec![msg::Op { id, env: command::Envelope::new(cmd, 1, 1_800_000_000_000, "") }] };
            let ServerMessage::Ack(ack) = t.anna.ask(&t.hub, ClientMessage::Submit(batch)) else { panic!() };
            assert!(ack.rejected.len() == 1 || ack.accepted.iter().all(|a| !a.changed), "{name}");
            assert!(t.hub.authority().character(&c).unwrap().items(list, hidden::KINDS.iter().find(|k| k.0 == *list).unwrap().1).iter().any(|e| e.get("guid") == *guid && e.get("notes") != "?"), "{name}: untouched");
            // (They named the guid themselves; the answer must not say more.)
            let last = t.anna.got.pop().unwrap();
            assert!(!String::from_utf8_lossy(&last).contains("Zanzibar"), "{name}");
        }
    }

    // The GM works on it, hidden things and others.
    let mut n = 0;
    for (list, guid, ..) in &secrets {
        if *list == "gears" {
            // Bought, noted in the ledger, and gone.
            let item = t.hub.authority().character(&c).unwrap().clone();
            let bundle = chummer_core::items::bundle::pack(&item, guid).unwrap();
            t.gm.edit(&t.hub, &c, Command::ReceiveItem { item: bundle, hidden: Some("".into()) }).unwrap();
        }
        for cmd in on(guid) {
            if matches!(cmd, Command::Revert { .. } | Command::SetHidden { .. } | Command::RemoveItem { .. } | Command::TakeItem { .. } | Command::SellItem { .. }) {
                continue;
            }
            let what = format!("the GM's {cmd:?}");
            if t.gm.edit(&t.hub, &c, cmd).is_err() {
                continue;
            }
            if hidden::thing(t.hub.authority().character(&c).unwrap(), list, guid).is_none() {
                // Sold, moved into another, given up: taken back.
                let version = t.hub.authority().version(&c).unwrap();
                t.gm.admin(&t.hub, AdminRequest::Revert { id: c.clone(), version }).unwrap_or_else(|e| panic!("{what}: {e}"));
                assert!(hidden::thing(t.hub.authority().character(&c).unwrap(), list, guid).is_some(), "{what}");
            }
            n += 1;
            if n % 9 == 0 {
                t.agree(&what);
            }
        }
    }
    t.gm.edit(&t.hub, &c, expense(false, true, 250.0)).unwrap();
    t.agree("the GM's changes");

    // From the catalog, hidden from the start.
    let add = Command::AddHidden { tag: "quality".into(), record: command::RecordRef { id: String::new(), name: "Catlike".into() }, purchase: chummer_core::items::Purchase { qty: 1.0, ..Default::default() }, spell: None, hint: "Light feet".into() };
    let karma = t.hub.authority().character(&c).unwrap().karma;
    t.gm.edit(&t.hub, &c, add).unwrap();
    t.agree("added hidden");
    assert_eq!(t.hub.authority().character(&c).unwrap().karma, karma);
    assert!(command::snapshot(t.anna.r.character(&c).unwrap()).len() > 100 && t.anna.r.character(&c).unwrap().improvements.list.iter().any(|i| i.custom_name == "Light feet"));

    // From the stash, hidden; and one taken back to it.
    let ware = fixture("Munin_Career.chum5");
    let g = ware.items("cyberwares", "cyberware").into_iter().map(|e| e.get("guid")).find(|g| chummer_core::items::bundle::can_move(&ware, g)).unwrap();
    let mut item = chummer_core::items::bundle::pack(&ware, &g).unwrap();
    let real = chummer_core::items::bundle::name(&item);
    item = item.replace(&format!("<name>{real}</name>"), "<name>Qzxgiven Zanzibar</name>");
    let stash = CharacterId::new(STASH);
    t.gm.edit(&t.hub, &stash, Command::ReceiveItem { item, hidden: None }).unwrap();
    t.gm.admin(&t.hub, AdminRequest::MoveItem { from: stash.clone(), to: c.clone(), guid: g.clone(), hidden: Some("A scar".into()) }).unwrap();
    t.agree("given hidden");
    let taken = {
        let a = t.hub.authority();
        let ch = a.character(&c).unwrap();
        secrets.iter().find(|s| chummer_core::items::bundle::can_move(ch, &s.1)).unwrap().clone()
    };
    t.gm.admin(&t.hub, AdminRequest::MoveItem { from: c.clone(), to: stash.clone(), guid: taken.1.clone(), hidden: None }).unwrap();
    t.agree("taken back");
    assert!(hidden::thing(t.hub.authority().character(&stash).unwrap(), taken.0, &taken.1).is_some());
    assert!(t.anna.admin(&t.hub, AdminRequest::MoveItem { from: stash.clone(), to: c.clone(), guid: taken.1.clone(), hidden: None }).is_err(), "the GM's to give");
    t.anna.got.pop();

    // Rolls and chat: the GM rolls for the character.
    let named = format!("{} attack", secrets[4].2);
    for name in [named.as_str(), "Pistols"] {
        let rep = t.gm.r.roll_as(Some(c.clone()), None, dice(name), false, None);
        t.gm.ask(&t.hub, ClientMessage::Rolls(vec![rep]));
    }
    let post = t.gm.r.post(Some(c.clone()), false, ChatBody::Text("Hello".into()));
    t.gm.ask(&t.hub, ClientMessage::Chat(post));
    t.anna.pump();
    assert_eq!(t.anna.r.table_rolls().iter().map(|r| r.roll.label.as_str()).collect::<Vec<_>>(), ["Pistols"], "the other roll names what is hidden");
    // The GM is told; the player is not.
    fn told(d: &mut Dev) -> Vec<String> {
        d.pump();
        let line = |l: &msg::ChatLine| if let ChatBody::System(s) = &l.body { Some(s.clone()) } else { None };
        d.r.chat().iter().filter_map(line).filter(|s| s.contains("hidden")).collect()
    }
    let who = t.hub.authority().character(&c).unwrap().display_name();
    let unseen = format!("{who}'s player can't see this: it names something hidden");
    assert_eq!(told(&mut t.gm), [unseen.as_str()]);
    let ask = |label: &str| ChatBody::Request(msg::RollAsk { characters: vec![c.clone()], key: "attr:AGI".into(), label: label.into(), modifier: 0, note: String::new(), threshold: None, limit: None, damage: None });
    for label in ["Agility", named.as_str()] {
        let post = t.gm.r.post(None, false, ask(label));
        t.gm.ask(&t.hub, ClientMessage::Chat(post));
    }
    assert_eq!(told(&mut t.gm), [unseen.as_str(), unseen.as_str()]);
    t.anna.pump();
    assert_eq!(t.anna.r.chat().iter().filter(|l| matches!(l.body, ChatBody::Request(_))).count(), 1);

    // A battle map: the GM's token of a hidden drone, and one that holds
    // a hidden weapon.
    {
        use chummer_core::campaign::scene::{Kind, Layer, Object, Scene, SceneKind, Visibility};
        let of = |list: &str| secrets.iter().find(|s| s.0 == list).unwrap();
        let token = |label: &str, vehicle: Option<String>, ready: &str| {
            let mut state = chummer_core::combat::TokenState { ready: ready.to_owned(), ..Default::default() };
            state.recoil = 2;
            let mut o = Object::new(Layer::Tokens, 0.0, 0.0, 1.0, 1.0, serde_json::from_value(serde_json::json!({ "Token": { "label": label, "color": [1, 2, 3, 255], "image": null, "member": c.0 } })).unwrap());
            let Kind::Token { state: s, vehicle: v, .. } = &mut o.kind else { panic!("a token") };
            (*s, *v) = (state, vehicle);
            o
        };
        let mut scene = Scene::new("Docks", SceneKind::Battle);
        let docks = scene.id;
        scene.visibility = Visibility::Players;
        let (drone, gun) = (of("vehicles"), of("weapons"));
        scene.objects = vec![token(&format!("{} 1", drone.2), Some(drone.1.clone()), ""), token("Soma", None, &gun.1)];
        t.gm.ask(&t.hub, ClientMessage::Scenes(vec![chummer_sync::scenes::SceneOp { op: 1, change: chummer_sync::scenes::SceneChange::Put(Box::new(scene)) }]));
        t.anna.pump();
        let seen: Vec<String> = t
            .anna
            .got
            .iter()
            .filter_map(|b| match chummer_sync::msg::decode::<ServerMessage>(b) {
                Ok(ServerMessage::Scenes(s)) => Some(s),
                _ => None,
            })
            .flat_map(|s| s.updates)
            .filter_map(|u| match u {
                chummer_sync::scenes::SceneUpdate::Snapshot(s) => Some(s.objects),
                _ => None,
            })
            .flatten()
            .filter_map(|o| match o.kind {
                Kind::Token { label, .. } => Some(label),
                _ => None,
            })
            .collect();
        assert_eq!(seen, ["Unknown 1", "Soma"]);
        // Attack cards, with the hidden weapon and with another.
        let post = t.gm.r.post(None, false, ChatBody::Text("Roll for initiative".into()));
        t.gm.ask(&t.hub, ClientMessage::Chat(post));
        for (id, weapon, guid) in [(1, gun.2.as_str(), gun.1.as_str()), (2, "Club", "")] {
            let mut x = chummer_core::combat::Exchange { id, log: vec![format!("Soma attacks with {weapon}")], ..Default::default() };
            (x.attack.weapon, x.attack.weapon_name) = (guid.to_owned(), weapon.to_owned());
            let cmd = chummer_core::campaign::scene::SceneCmd::PutExchange(Box::new(x));
            t.gm.ask(&t.hub, ClientMessage::Scenes(vec![chummer_sync::scenes::SceneOp { op: 1 + id, change: chummer_sync::scenes::SceneChange::Cmd { scene: docks, cmd } }]));
        }
        assert_eq!(told(&mut t.gm)[2..], [format!("{who}'s player sees \"Unknown\" on this attack: it names something hidden")]);
        t.anna.pump();
        let cards = t.anna.got.iter().filter(|b| String::from_utf8_lossy(b).contains("Soma attacks with")).count();
        assert_eq!(cards, 2, "both cards are there");
    }

    // Older versions: what is hidden stays.
    let hides = |t: &Table| t.hub.authority().character(&c).map(|ch| hidden::KINDS.iter().flat_map(|(l, k)| ch.items(l, k)).filter(|e| hidden::hint(e).is_some()).count()).unwrap();
    let n = hides(&t);
    let page = |t: &mut Table| match t.anna.ask(&t.hub, ClientMessage::History { character: c.clone(), before: None, limit: 500 }) {
        ServerMessage::History(p) => p.entries,
        m => panic!("{m:?}"),
    };
    let seen = page(&mut t);
    assert!(seen.len() > 20 && seen.iter().any(|e| e.text.contains("500")), "their own changes are there");
    let now = t.hub.authority().version(&c).unwrap();
    for v in (0..now).step_by(17) {
        let was = t.anna.r.version(&c);
        let ok = t.anna.admin(&t.hub, AdminRequest::Revert { id: c.clone(), version: v });
        if ok.is_ok() {
            assert_ne!(was, t.anna.r.version(&c));
        }
        t.seen.push((t.anna.got.len(), format!("reverted {v}: {ok:?}")));
        if v % 85 == 0 {
            t.agree(&format!("reverted {v}: {ok:?}"));
            assert_eq!(hides(&t), n, "what is hidden stays (reverted {v})");
        }
    }
    for v in [0, 3, 12, now / 2, now - 1] {
        if let Err(e) = t.anna.admin(&t.hub, AdminRequest::Restore { id: c.clone(), version: v }) {
            assert_eq!(e, "going back to that version changes nothing", "{v}");
        }
        t.agree(&format!("back to {v}"));
        assert_eq!(hides(&t), n, "what is hidden stays (back to {v})");
    }
    page(&mut t);

    // Rejoining, with a copy and without; a drifted copy; a restart.
    t.anna.join(&t.hub);
    t.hub.save_now().unwrap();
    t.anna.edit(&t.hub, &c, expense(false, true, 7.0)).unwrap();
    t.hub.disconnect(&t.gm.caller.device, 1);
    let dir = t.dir.clone();
    let hub = CampaignHub::open(&dir, engine().clone()).unwrap();
    t.hub = hub;
    t.gm.join(&t.hub);
    t.anna.join(&t.hub);
    t.agree("after a restart");
    t.anna.r = Replica::new();
    t.anna.join(&t.hub);
    t.anna.ask(&t.hub, ClientMessage::Resync(ResyncRequest { character: c.clone(), have_version: 3 }));
    t.anna.edit(&t.hub, &c, expense(false, true, 8.0)).unwrap();
    t.agree("a new copy");

    assert_eq!(told(&mut t.anna), [] as [&str; 0], "the GM's notes are the GM's");

    // Every byte the player was sent.
    let mut words: Vec<String> = secrets.iter().flat_map(|(_, g, n, r)| [g.clone(), n.clone(), r.clone()]).collect();
    words.extend([g, "Zanzibar".into(), "Catlike".into(), "gmhidden".into()]);
    let mut size = 0;
    for (n, b) in t.anna.got.iter().enumerate() {
        size += b.len();
        let text = String::from_utf8_lossy(b).to_lowercase();
        for w in &words {
            if let Some(at) = text.find(&w.to_lowercase()) {
                let from = text.floor_char_boundary(at.saturating_sub(200));
                let when = t.seen.iter().find(|s| s.0 > n);
                panic!("the player was sent {w} (by {when:?}): …{}…", &text[from..text.floor_char_boundary((at + 200).min(text.len()))]);
            }
        }
    }
    println!("searched {} messages, {} kB", t.anna.got.len(), size / 1024);

    // Revealed: there, and said.
    let (list, guid, name, _) = secrets.iter().find(|s| hidden::thing(t.hub.authority().character(&c).unwrap(), s.0, &s.1).is_some()).unwrap();
    t.gm.edit(&t.hub, &c, Command::SetHidden { container: (*list).into(), guid: guid.clone(), hidden: None }).unwrap();
    t.agree("revealed");
    assert!(t.anna.r.character(&c).unwrap().doc.child(list).unwrap().elements().any(|e| e.get("name") == *name));
    assert!(t.anna.r.feed().iter().any(|f| f.text.contains(name) && f.text.starts_with("Found out")), "{:?}", t.anna.r.feed().back());
    let _ = std::fs::remove_dir_all(&t.dir);
}

/// The server's files as they are on disk.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for f in std::fs::read_dir(from).unwrap().flatten() {
        let at = to.join(f.file_name());
        if f.path().is_file() {
            std::fs::copy(f.path(), at).unwrap();
        } else if f.file_name() == "history" {
            copy(&f.path(), &at);
        }
    }
}

/// What went with another item: taken apart and put together since, it is
/// where it is now.
#[test]
fn parts_of_a_moved_item_stay_where_they_are() {
    let mut ch = fixture("Soma (Career).chum5");
    let gear = |n: u32| {
        let donor = fixture("Soma (Career).chum5");
        let mut e = donor.items("gears", "gear").into_iter().find(|e| e.get("parentid").is_empty()).unwrap().clone();
        e.remove_children("children");
        e.set_child_text("guid", format!("deadbeef-{n:04}-4000-8000-00000000feed"));
        e.set_child_text("name", format!("Part {n}"));
        e
    };
    let (bag, a, b) = (gear(1), gear(2), gear(3));
    let of = |e: &Element| e.get("guid");
    let (bg, ag, bgg) = (of(&bag), of(&a), of(&b));
    let mut full = bag;
    full.child_or_insert("children").push(a);
    ch.items_mut("gears").push(full);
    ch.items_mut("gears").push(b);
    let mut t = table("parts", ch);
    let (c, stash) = (t.c.clone(), CharacterId::new(STASH));
    let has = |t: &Table, id: &CharacterId, g: &str| t.hub.authority().character(id).unwrap().to_xml_string().matches(&format!("<guid>{g}</guid>")).count();
    let once = |t: &Table, when: &str| {
        for g in [&bg, &ag, &bgg] {
            assert_eq!(has(t, &c, g) + has(t, &stash, g), 1, "{when}: {g}");
        }
    };
    // One part comes out and the other goes in; the bag goes away.
    let out = |t: &mut Table, item: &str, to| t.gm.edit(&t.hub, &c, Command::MoveItem { item: item.into(), to });
    use chummer_core::items::place::Dest;
    out(&mut t, &ag, Dest::Top).unwrap();
    out(&mut t, &bgg, Dest::Item(bg.clone())).unwrap();
    t.gm.admin(&t.hub, AdminRequest::MoveItem { from: c.clone(), to: stash.clone(), guid: bg.clone(), hidden: None }).unwrap();
    once(&t, "moved");
    let AdminReply::Reverted { stayed, .. } = t.gm.admin(&t.hub, AdminRequest::Restore { id: c.clone(), version: 0 }).unwrap() else { panic!() };
    assert_eq!(stayed, ["Part 3", "Part 1"]);
    once(&t, "back to the start");
    assert_eq!((has(&t, &c, &ag), has(&t, &c, &bg), has(&t, &c, &bgg)), (1, 0, 0));
    let _ = std::fs::remove_dir_all(&t.dir);
}

/// Given and taken back: there once, whatever is asked again.
#[test]
fn an_item_moves_exactly_once() {
    let mut t = table("move", fixture("Soma (Career).chum5"));
    let (c, stash) = (t.c.clone(), CharacterId::new(STASH));
    t.gm.admin(&t.hub, AdminRequest::SetOwner { id: c.clone(), owner: Some(t.anna.caller.device) }).unwrap();
    let from = fixture("Barrett.chum5");
    let g = from.items("weapons", "weapon").into_iter().map(|e| e.get("guid")).find(|g| chummer_core::items::bundle::can_move(&from, g)).unwrap();
    let item = chummer_core::items::bundle::pack(&from, &g).unwrap();
    let name = chummer_core::items::bundle::name(&item);
    t.gm.edit(&t.hub, &stash, Command::ReceiveItem { item, hidden: None }).unwrap();
    assert!(t.anna.r.character(&stash).is_none(), "the stash is the GM's");
    let count = |t: &Table, id: &CharacterId| t.hub.authority().character(id).unwrap().items("weapons", "weapon").iter().filter(|w| w.get("guid") == g).count();
    let give = AdminRequest::MoveItem { from: stash.clone(), to: c.clone(), guid: g.clone(), hidden: None };
    let nuyen = t.hub.authority().character(&c).unwrap().nuyen;
    for _ in 0..3 {
        // (The answer was lost: asked again.)
        t.gm.admin(&t.hub, give.clone()).unwrap();
        assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
    }
    t.agree("given");
    assert_eq!(t.hub.authority().character(&c).unwrap().nuyen, nuyen);
    assert!(t.anna.r.feed().iter().any(|f| f.text == format!("Received {name}")), "{:?}", t.anna.r.feed());
    // The server stops at once: both sides are on disk.
    let crash = t.dir.join("crash");
    copy(&t.dir, &crash);
    let back = CampaignHub::open(&crash, engine().clone()).unwrap();
    assert!(back.authority().character(&stash).unwrap().items("weapons", "weapon").is_empty());
    assert_eq!(back.authority().character(&c).unwrap().items("weapons", "weapon").iter().filter(|w| w.get("guid") == g).count(), 1);
    // And back to the stash.
    for _ in 0..2 {
        t.gm.admin(&t.hub, AdminRequest::MoveItem { from: c.clone(), to: stash.clone(), guid: g.clone(), hidden: None }).unwrap();
        assert_eq!((count(&t, &stash), count(&t, &c)), (1, 0));
    }
    t.agree("taken back");
    assert!(t.gm.admin(&t.hub, AdminRequest::MoveItem { from: c.clone(), to: stash.clone(), guid: "nothing".into(), hidden: None }).is_err());

    // Older versions put back: the item stays where it is.
    let take = AdminRequest::MoveItem { from: c.clone(), to: stash.clone(), guid: g.clone(), hidden: None };
    let version = |t: &Table, id: &CharacterId| t.hub.authority().version(id).unwrap();
    // The server stops without saving; the journal gives the same.
    let root = t.dir.clone();
    let restart = |t: &mut Table, n: usize| {
        let to = root.join(format!("crash{n}"));
        copy(&t.dir, &to);
        let back = CampaignHub::open(&to, engine().clone()).unwrap();
        for id in [&c, &stash] {
            assert_eq!(back.authority().hash(id), t.hub.authority().hash(id), "{id} from the journal");
            assert_eq!(back.authority().version(id), t.hub.authority().version(id));
        }
        (t.hub, t.dir) = (back, to);
        t.gm.join(&t.hub);
        t.anna.join(&t.hub);
    };
    let back = |t: &mut Table, gm: bool, id: &CharacterId, version: u64| {
        let dev = if gm { &mut t.gm } else { &mut t.anna };
        match dev.admin(&t.hub, AdminRequest::Restore { id: id.clone(), version }) {
            Ok(AdminReply::Reverted { stayed, .. }) => stayed,
            Err(e) if e.starts_with("going back to that version changes nothing") => e.contains(&name).then(|| name.clone()).into_iter().collect(),
            r => panic!("{r:?}"),
        }
    };
    let note = |t: &mut Table, text: &str| t.gm.edit(&t.hub, &c, Command::SetField { key: "notes".into(), value: text.into() }).unwrap();
    let cash = || Command::ManualExpense { karma: false, gain: true, expense: chummer_core::career::ManualExpense { amount: 100.0, reason: "Tips".into(), ..Default::default() } };
    let before = version(&t, &c);
    note(&mut t, "one");
    let stocked = version(&t, &stash);
    t.gm.admin(&t.hub, give.clone()).unwrap();
    let given = version(&t, &c);
    t.anna.edit(&t.hub, &c, cash()).unwrap();
    for gm in [false, true] {
        assert_eq!(back(&mut t, gm, &c, before), [name.as_str()], "it was given since");
        assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
        assert_eq!(t.hub.authority().character(&c).unwrap().nuyen, nuyen, "their own changes are taken back");
        t.anna.edit(&t.hub, &c, cash()).unwrap();
    }
    t.agree("back to before it was given");
    assert_eq!(back(&mut t, true, &stash, stocked), [name.as_str()], "the stash gave it since");
    assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
    restart(&mut t, 1);
    t.gm.admin(&t.hub, give.clone()).unwrap();
    assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
    // One change taken back after a whole version was.
    let tips = version(&t, &c);
    t.anna.admin(&t.hub, AdminRequest::Revert { id: c.clone(), version: tips }).unwrap();
    assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
    t.agree("one change after a restore");
    let had = version(&t, &c);
    t.gm.admin(&t.hub, take.clone()).unwrap();
    assert_eq!((count(&t, &stash), count(&t, &c)), (1, 0));
    t.anna.edit(&t.hub, &c, cash()).unwrap();
    assert_eq!(back(&mut t, false, &c, before), [] as [&str; 0], "neither had it then nor has it now");
    assert_eq!((count(&t, &stash), count(&t, &c)), (1, 0));
    restart(&mut t, 2);
    for v in [given, had] {
        t.anna.edit(&t.hub, &c, cash()).unwrap();
        assert_eq!(back(&mut t, false, &c, v), [name.as_str()], "it was taken back since");
        assert_eq!((count(&t, &stash), count(&t, &c)), (1, 0));
    }
    t.agree("back to when it was theirs");
    // Sold after it was given: the sale is taken back, not the gift.
    let empty = version(&t, &stash);
    t.gm.admin(&t.hub, give.clone()).unwrap();
    let mine = version(&t, &c);
    t.anna.edit(&t.hub, &c, Command::RemoveItem { container: "weapons".into(), guid: g.clone() }).unwrap();
    assert_eq!(count(&t, &c), 0);
    back(&mut t, false, &c, before);
    assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
    // Older than what the server keeps in memory.
    for i in 0..chummer_sync::authority::LOG_WINDOW + 5 {
        note(&mut t, &format!("day {i}"));
    }
    assert!(t.hub.authority().window_base(&c).unwrap() > mine);
    assert_eq!(back(&mut t, false, &c, before), [name.as_str()]);
    assert_eq!((count(&t, &stash), count(&t, &c)), (0, 1));
    t.agree("back to long before");
    // Handed out hidden, then shown to the player: so it stays.
    t.gm.admin(&t.hub, take.clone()).unwrap();
    back(&mut t, true, &stash, empty);
    assert_eq!((count(&t, &stash), count(&t, &c)), (1, 0));
    t.gm.admin(&t.hub, AdminRequest::MoveItem { from: stash.clone(), to: c.clone(), guid: g.clone(), hidden: Some("Heavy bag".into()) }).unwrap();
    let hidden_now = |t: &Table| hidden::hint(hidden::thing(t.hub.authority().character(&c).unwrap(), "weapons", &g).unwrap()).is_some();
    t.agree("given hidden");
    t.anna.edit(&t.hub, &c, cash()).unwrap();
    assert_eq!(back(&mut t, false, &c, before), [] as [&str; 0], "the player is not told");
    assert_eq!((count(&t, &c), hidden_now(&t)), (1, true));
    t.gm.edit(&t.hub, &c, Command::SetHidden { container: "weapons".into(), guid: g.clone(), hidden: None }).unwrap();
    for gm in [false, true] {
        t.anna.edit(&t.hub, &c, cash()).unwrap();
        back(&mut t, gm, &c, before);
        assert_eq!((count(&t, &c), hidden_now(&t)), (1, false));
    }
    t.agree("shown, and back to before it was given");
    restart(&mut t, 3);
    t.agree("after the last restart");
    let _ = std::fs::remove_dir_all(&root);
}

/// A player goes back to a version from before the GM hid something, then
/// the GM takes back one earlier change: what is hidden is still there,
/// and still hidden.
#[test]
fn a_revert_after_a_players_restore_keeps_what_is_hidden() {
    let mut t = table("restore-revert", fixture("Soma (Career).chum5"));
    let (c, stash) = (t.c.clone(), CharacterId::new(STASH));
    t.gm.admin(&t.hub, AdminRequest::SetOwner { id: c.clone(), owner: Some(t.anna.caller.device) }).unwrap();
    let version = |t: &Table| t.hub.authority().version(&c).unwrap();
    let note = |t: &mut Table, text: &str| t.anna.edit(&t.hub, &c, Command::SetField { key: "notes".into(), value: text.into() }).unwrap();
    note(&mut t, "first");
    let first = version(&t);
    t.anna.edit(&t.hub, &c, Command::SetField { key: "concept".into(), value: "second".into() }).unwrap();
    let before = version(&t);
    // One of the character's own things hidden, and one given hidden.
    let own = {
        let a = t.hub.authority();
        let ch = a.character(&c).unwrap();
        let g = ch.items("weapons", "weapon").into_iter().map(|e| e.get("guid")).find(|g| hidden::can_hide(ch, "weapons", g).is_ok()).unwrap();
        g
    };
    t.gm.edit(&t.hub, &c, Command::SetHidden { container: "weapons".into(), guid: own.clone(), hidden: Some(String::new()) }).unwrap();
    let from = fixture("Barrett.chum5");
    let given = from.items("weapons", "weapon").into_iter().map(|e| e.get("guid")).find(|g| chummer_core::items::bundle::can_move(&from, g)).unwrap();
    let item = chummer_core::items::bundle::pack(&from, &given).unwrap();
    t.gm.edit(&t.hub, &stash, Command::ReceiveItem { item, hidden: None }).unwrap();
    t.gm.admin(&t.hub, AdminRequest::MoveItem { from: stash, to: c.clone(), guid: given.clone(), hidden: Some(String::new()) }).unwrap();
    let kept = |t: &Table, when: &str| {
        let a = t.hub.authority();
        for g in [&own, &given] {
            assert!(hidden::thing(a.character(&c).unwrap(), "weapons", g).is_some_and(|e| hidden::hint(e).is_some()), "{when}: {g} is there and hidden");
            assert!(!t.anna.r.character(&c).unwrap().items("weapons", "weapon").iter().any(|w| w.get("guid") == *g), "{when}: {g} is not the player's to see");
        }
    };
    note(&mut t, "third");
    kept(&t, "hidden");
    t.anna.admin(&t.hub, AdminRequest::Restore { id: c.clone(), version: before }).unwrap();
    t.agree("the player went back");
    kept(&t, "the player went back");
    t.gm.admin(&t.hub, AdminRequest::Revert { id: c.clone(), version: first }).unwrap();
    t.agree("the GM took one change back");
    kept(&t, "the GM took one change back");
    assert_ne!(t.hub.authority().character(&c).unwrap().field("notes"), "first");
    let _ = std::fs::remove_dir_all(&t.dir);
}
