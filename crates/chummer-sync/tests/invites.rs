//! Per-player invites at the authority: claims, re-issued links,
//! revocation and expiry. (Joining through a server: tests/server.rs.)

use std::path::Path;
use std::sync::{Arc, OnceLock};

use chummer_core::career::ManualExpense;
use chummer_core::character::Character;
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_net::invite::{CampaignId, Role};
use chummer_net::wire::DenyReason;
use chummer_net::{EndpointId, SecretKey};
use chummer_sync::invites::InviteState;
use chummer_sync::{Authority, CharacterId};

const NOW: u64 = 1_700_000_000;

#[allow(dead_code)]
fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| Arc::new(Engine::load().expect("game data"))).clone()
}

#[allow(dead_code)]
fn munin(karma: i32) -> Character {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
    let mut ch = Character::load(&p).unwrap();
    ch.karma = karma;
    ch
}

#[allow(dead_code)]
fn gain(amount: f64, reason: &str) -> Command {
    Command::ManualExpense { karma: true, gain: true, expense: ManualExpense { amount, reason: reason.into(), ..Default::default() } }
}

fn node() -> EndpointId {
    SecretKey::generate().public()
}

fn authority() -> (Authority, SecretKey) {
    let gm = SecretKey::generate();
    (Authority::new(CampaignId([5; 16]), gm.public(), "GM"), gm)
}

// ----- the authority alone -----

#[test]
fn first_join_claims_the_invite_and_binds_it_to_that_node() {
    let (mut a, _) = authority();
    let anna = a.create_invite(Role::Player, "Anna", None, None, NOW).clone();
    let (dev1, dev2) = (node(), node());
    let c = a.campaign();
    // No key, a wrong key, another campaign.
    assert_eq!(a.admit(dev1, c, None, NOW), Err(DenyReason::NotInvited));
    assert_eq!(a.admit(dev1, c, Some(node()), NOW), Err(DenyReason::NotInvited));
    assert_eq!(a.admit(dev1, CampaignId([6; 16]), Some(anna.key()), NOW), Err(DenyReason::NoSuchCampaign));
    // The first device claims it.
    let ok = a.admit(dev1, c, Some(anna.key()), NOW + 1).unwrap();
    assert_eq!((ok.role, ok.label.as_str(), ok.claimed), (Role::Player, "Anna", true));
    assert_eq!(a.invite(&anna.id).unwrap().state(NOW + 2), InviteState::Claimed { node: dev1, at: NOW + 1 });
    assert_eq!(a.members()[&dev1].invite, Some(anna.id));
    // Again from the same device: fine, not a new claim.
    assert!(!a.admit(dev1, c, Some(anna.key()), NOW + 5).unwrap().claimed);
    assert_eq!(a.members()[&dev1].last_seen, Some(NOW + 5));
    // The member must prove the key every time.
    assert_eq!(a.admit(dev1, c, None, NOW), Err(DenyReason::BadProof));
    // The forwarded link on another device.
    assert_eq!(a.admit(dev2, c, Some(anna.key()), NOW), Err(DenyReason::Claimed));
    assert!(a.role(&dev2).is_none());
    // The membership names the label.
    assert_eq!(a.membership(&dev1).unwrap().label, "Anna");
}

#[test]
fn reissue_supersedes_the_old_link_and_moves_the_characters() {
    let (mut a, _) = authority();
    let anna = a.create_invite(Role::Player, "Anna", None, None, NOW).clone();
    let (dev1, dev2) = (node(), node());
    let c = a.campaign();
    a.admit(dev1, c, Some(anna.key()), NOW).unwrap();
    let ch = CharacterId::new("anna-pc");
    a.add_character(&engine(), ch.clone(), Some(dev1), munin(5)).unwrap();
    a.take_owner_changes();

    // A new device: the GM issues a new link.
    assert_eq!(a.reissue_invite(&anna.id, None, NOW + 10).unwrap(), Some(dev1), "the old device is hung up on");
    let new_key = a.invite(&anna.id).unwrap().key();
    assert_ne!(new_key, anna.key());
    assert!(a.role(&dev1).is_none() && a.is_retired(&dev1));
    // The old link is refused everywhere, with a reason that says why.
    assert_eq!(a.admit(dev1, c, Some(anna.key()), NOW), Err(DenyReason::Superseded));
    assert_eq!(a.admit(dev2, c, Some(anna.key()), NOW), Err(DenyReason::Superseded));
    // The new device claims the new link and gets Anna's character.
    assert!(a.admit(dev2, c, Some(new_key), NOW + 20).unwrap().claimed);
    assert_eq!(a.owner(&ch), Some(dev2));
    assert_eq!(a.take_owner_changes().into_iter().collect::<Vec<_>>(), std::slice::from_ref(&ch));
    assert_eq!(a.visible(&dev2), [ch]);
    // The old device, even with the new link, is too late.
    assert_eq!(a.admit(dev1, c, Some(new_key), NOW), Err(DenyReason::Claimed));
}

#[test]
fn revoke_cuts_the_member_and_leaves_the_others() {
    let (mut a, _) = authority();
    let anna = a.create_invite(Role::Player, "Anna", None, None, NOW).clone();
    let bert = a.create_invite(Role::Player, "Bert", None, None, NOW).clone();
    let (da, db) = (node(), node());
    let c = a.campaign();
    a.admit(da, c, Some(anna.key()), NOW).unwrap();
    a.admit(db, c, Some(bert.key()), NOW).unwrap();
    let (ca, cb) = (CharacterId::new("a"), CharacterId::new("b"));
    a.add_character(&engine(), ca.clone(), Some(da), munin(5)).unwrap();
    a.add_character(&engine(), cb.clone(), Some(db), munin(5)).unwrap();

    assert_eq!(a.revoke_invite(&anna.id, NOW + 1).unwrap(), Some(da));
    assert_eq!(a.invite(&anna.id).unwrap().state(NOW + 2), InviteState::Revoked { at: NOW + 1 });
    assert_eq!(a.admit(da, c, Some(anna.key()), NOW + 2), Err(DenyReason::Revoked));
    assert_eq!(a.admit(node(), c, Some(anna.key()), NOW + 2), Err(DenyReason::Revoked));
    assert!(a.membership(&da).is_none());
    assert!(a.submit(&engine(), da, chummer_sync::msg::SubmitBatch { character: ca.clone(), base_version: 0, base_hash: [0; 32], ops: Vec::new() }).is_err());
    // Bert goes on as before.
    assert!(!a.admit(db, c, Some(bert.key()), NOW + 2).unwrap().claimed);
    assert_eq!(a.visible(&db), [cb]);
    assert!(a.membership(&db).unwrap().members.iter().all(|m| m.id != da), "Anna is gone from the member list");
    // Revoked stays listed; removing deletes it.
    assert!(a.invites().contains_key(&anna.id));
    a.remove_invite(&anna.id);
    assert!(!a.invites().contains_key(&anna.id));
    assert_eq!(a.admit(da, c, Some(anna.key()), NOW + 3), Err(DenyReason::Revoked), "still refused as a retired node");
}

#[test]
fn unclaimed_invites_expire() {
    let (mut a, _) = authority();
    let i = a.create_invite(Role::Player, "Late", None, Some(NOW + 100), NOW).clone();
    assert_eq!(a.admit(node(), a.campaign(), Some(i.key()), NOW + 100), Err(DenyReason::Expired));
    // Claimed before it expires: it stays.
    let j = a.create_invite(Role::Player, "Early", None, Some(NOW + 100), NOW).clone();
    let d = node();
    a.admit(d, a.campaign(), Some(j.key()), NOW + 50).unwrap();
    assert!(a.admit(d, a.campaign(), Some(j.key()), NOW + 5000).is_ok());
}

#[test]
fn invites_and_retired_nodes_survive_a_save() {
    let (mut a, _) = authority();
    let anna = a.create_invite(Role::Player, "Anna", Some(CharacterId::new("x")), Some(NOW + 9), NOW).clone();
    let bert = a.create_invite(Role::Player, "Bert", None, None, NOW).clone();
    let (da, db) = (node(), node());
    a.admit(da, a.campaign(), Some(anna.key()), NOW).unwrap();
    a.admit(db, a.campaign(), Some(bert.key()), NOW).unwrap();
    a.revoke_invite(&bert.id, NOW).unwrap();
    let back = Authority::from_bytes(&a.to_bytes()).unwrap();
    assert_eq!(back.invites(), a.invites());
    assert!(back.is_retired(&db));
    assert_eq!(back.members()[&da].invite, Some(anna.id));
}

