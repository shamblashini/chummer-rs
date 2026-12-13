//! The offline commands: invite create/list/revoke/reissue, assign and
//! status on a campaign file.

use std::path::Path;
use std::process::Command;

use chummer_core::campaign::{Campaign, Member, MemberKind};
use chummer_core::character::Character;
use chummer_net::invite::{InviteLink, Role};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_chummer-authority"));
    // Never touch the user's own config.
    c.env("XDG_CONFIG_HOME", std::env::temp_dir().join("chummer-authority-cli-none"));
    c
}

#[test]
fn invite_assign_status() {
    let dir = std::env::temp_dir().join(format!("chummer-authority-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let key = dir.join("gm.key");
    let gm = chummer_net::SecretKey::generate();
    chummer_net::identity::write_key(&key, &gm).unwrap();
    let file = dir.join("Seattle.chummercampaign");
    let mut c = Campaign::new("Seattle");
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin.chum5");
    let mut m = Member::embedded(MemberKind::Player, &Character::load(&p).unwrap());
    m.name = "Ghost".into();
    let id = c.add(m);
    c.save(&file).unwrap();

    // Without a key nothing is made up.
    let out = bin().args(["invite", "create", "--label", "Anna"]).arg(&file).output().unwrap();
    assert!(!out.status.success());

    let run = |args: &[&str]| {
        let out = bin().arg("--key").arg(&key).args(&args[..2]).arg(&file).args(&args[2..]).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let link: InviteLink = run(&["invite", "create", "--label", "Anna", "--assign", "ghost", "--expires", "7d"]).trim().parse().unwrap();
    // A new campaign's address is its own host key, not the GM's node.
    let host = chummer_net::invite::derive_host_key(&gm, link.campaign);
    assert_eq!(link.host, host.public());
    assert_eq!(link.campaign.0, c.id.0);
    assert_eq!(link.gm_key, Some(chummer_net::invite::derive_campaign_key(&host, link.campaign, 0).public()));
    let anna_key = link.member.clone().expect("a member key").public();
    let bert: InviteLink = run(&["invite", "create", "--label", "Bert"]).trim().parse().unwrap();
    assert_ne!(bert.member, link.member, "one key per invite");
    let list = run(&["invite", "list"]);
    assert!(list.contains("Anna") && list.contains("unclaimed, expires") && list.contains("gets Ghost on joining"), "{list}");
    assert!(list.contains("Bert"), "{list}");
    run(&["invite", "revoke", "bert"]);
    assert!(run(&["invite", "list"]).contains("revoked"));
    let again: InviteLink = run(&["invite", "reissue", "Anna"]).trim().parse().unwrap();
    assert_ne!(again.member.as_ref().unwrap().public(), anna_key);
    // Asking about an invite that is not there fails.
    let out = bin().arg("--key").arg(&key).args(["invite", "revoke"]).arg(&file).arg("Nobody").output().unwrap();
    assert!(!out.status.success());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("Seattle.invites")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "the invites file holds member keys");
    }
    // A host takes the changes in: Anna's re-issued link works, the first
    // one does not, Bert is revoked.
    let mut auth = chummer_sync::Authority::new(link.campaign, host.public(), "GM");
    assert_eq!(chummer_sync::hosted::merge_invites(&mut auth, &dir.join("Seattle.invites")), 4);
    let node = chummer_net::SecretKey::generate().public();
    assert_eq!(auth.admit(node, link.campaign, Some(anna_key), 0), Err(chummer_net::campaign::DenyReason::Superseded));
    assert_eq!(auth.admit(node, link.campaign, Some(bert.member.unwrap().public()), 0), Err(chummer_net::campaign::DenyReason::Revoked));
    let ok = auth.admit(node, link.campaign, Some(again.member.unwrap().public()), 0).unwrap();
    assert_eq!((ok.role, ok.label.as_str()), (Role::Player, "Anna"));
    chummer_sync::hosted::invite_ops_done(&dir.join("Seattle.invites"));

    let player = chummer_net::SecretKey::generate().public();
    let out = bin().arg("--key").arg(&key).args(["assign"]).arg(&file).args(["ghost", &player.to_string()]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(Campaign::load(&file).unwrap().member(id).unwrap().owner, Some(player.to_string()));
    let out = bin().arg("--key").arg(&key).args(["assign"]).arg(&file).args(["Ghost", "gm"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(Campaign::load(&file).unwrap().member(id).unwrap().owner.as_deref(), Some("gm"));
    let out = bin().arg("--key").arg(&key).args(["assign"]).arg(&file).args(["Nobody", "gm"]).output().unwrap();
    assert!(!out.status.success());

    let out = bin().arg("--key").arg(&key).args(["status"]).arg(&file).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("has not been hosted yet"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Moving a campaign to a server (`export`), managing its invites there
/// (on the server's `<id>.authority`) and taking it back.
#[test]
fn export_server_invites_take_back() {
    let dir = std::env::temp_dir().join(format!("chummer-authority-cli-srv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let key = dir.join("gm.key");
    let gm = chummer_net::SecretKey::generate();
    chummer_net::identity::write_key(&key, &gm).unwrap();
    let file = dir.join("Seattle.chummercampaign");
    let mut c = Campaign::new("Seattle");
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin.chum5");
    let mut m = Member::embedded(MemberKind::Player, &Character::load(&p).unwrap());
    m.name = "Ghost".into();
    let mid = c.add(m);
    c.save(&file).unwrap();
    let gm_cmd = |args: &[&str]| {
        let out = bin().arg("--key").arg(&key).args(args).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let f = file.to_str().unwrap();
    let out = dir.join("to-server");
    // Not hosted yet: nothing to move.
    let (ok, _, err) = gm_cmd(&["export", f, "--out", out.to_str().unwrap(), "--to", "table"]);
    assert!(!ok && err.contains("host the campaign once"), "{err}");
    // Its online state, as the app makes it when the GM goes online.
    let id = chummer_net::invite::CampaignId(c.id.0);
    let host = chummer_net::invite::derive_host_key(&gm, id);
    let mut a = chummer_sync::Authority::new(id, host.public(), "GM");
    chummer_sync::hosted::reconcile(&mut a, &c, file.parent(), |_| None);
    assert!(a.characters().any(|x| *x == chummer_sync::hosted::character_id(mid)));
    a.save(&chummer_sync::hosted::authority_path(&file)).unwrap();
    let (ok, link, err) = gm_cmd(&["export", f, "--out", out.to_str().unwrap(), "--to", "table", "--name", "Ana"]);
    assert!(ok, "{err}");
    let link: InviteLink = link.trim().parse().unwrap();
    assert_eq!((link.host, link.member.is_none()), (host.public(), true), "the GM's link: the campaign's address, no member key");
    assert_eq!(chummer_sync::hosted::moved_to(&file).as_deref(), Some("table"));
    let auth = out.join(format!("{id}.authority"));
    assert!(auth.exists() && out.join(format!("{id}.hostkey")).exists());
    // On the server: invites on its copy, with the host key next to it.
    let srv = |args: &[&str]| {
        let out = bin().args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let a_path = auth.to_str().unwrap();
    // The server knows the characters by their own names (the roster
    // stays with the GM).
    let anna: InviteLink = srv(&["invite", "create", a_path, "--label", "Anna", "--assign", "munin"]).trim().parse().unwrap();
    assert_eq!(anna.host, host.public());
    assert!(srv(&["invite", "list", a_path]).contains("gets Munin on joining"));
    let status = srv(&["status", a_path]);
    assert!(status.contains("Ana") && status.contains("Munin"), "{status}");
    // The GM's file is moved: invites are made on the server now.
    let (ok, _, err) = gm_cmd(&["invite", "list", f]);
    assert!(!ok && err.contains("moved to an authority server"), "{err}");
    // `run` is not for a server's copy.
    assert!(!bin().args(["run", a_path]).output().unwrap().status.success());
    // Back home.
    // Nothing happened on the server: it takes `--anyway`.
    let (ok, _, err) = gm_cmd(&["take-back", f, a_path]);
    assert!(!ok && err.contains("nothing newer"), "{err}");
    let (ok, _, err) = gm_cmd(&["take-back", f, a_path, "--anyway"]);
    assert!(ok, "{err}");
    assert_eq!(chummer_sync::hosted::moved_to(&file), None);
    let back = chummer_sync::Authority::load(&chummer_sync::hosted::authority_path(&file)).unwrap();
    assert!(!back.members().contains_key(&gm.public()), "the GM's node is no member at home");
    let _ = std::fs::remove_dir_all(&dir);
}
