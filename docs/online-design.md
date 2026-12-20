# Online campaigns: design

How chummer-rs syncs characters between a GM and players. Agreed with the
project owner on 2026-10-06; this file is the reference for the work.

## Decisions

- Desktop only (Linux, Windows, macOS). No web or browser client yet.
- A campaign runs on an **authority server** (`chummer-authority serve`,
  or the same server inside the GM's app). The GM sets one up once (a
  container, or any machine that stays on) and controls everything from
  the app. Decided on 2026-12-13 for the delta channel: the relay, its
  mailbox and peer-to-peer connections are retired.
- Apps reach the server over one WebSocket, through the operator's TLS
  proxy (`https://` → `wss://`), or plain on a LAN. Self-hosters already
  run such proxies (Traefik, Caddy, Coolify); UDP and hole punching are
  not needed.
- No accounts: a device is its ed25519 key, proven against a fresh
  challenge on every connection. The setup key makes a device a server
  admin; an invite link's member key makes it a campaign member. Sign-in
  through an identity provider (OIDC, e.g. Authentik) was considered and
  left for later: it would give the GM accounts to manage for every
  player, while a pasted link is all a player needs now. It can be added
  as a second way to become a member.
- One server, many campaigns. Every admin is GM of every campaign on it.
- Logging, not anti-cheat. Every change is recorded and shown; nothing
  a player does is blocked for being "not allowed". Every change can be
  taken back.
- Players see and edit only their own characters. The GM sees and edits
  every character in the campaign.
- Characters save themselves: every change is on the server at once,
  with its full history. Changes made offline wait in the app's outbox
  and are sent when the server can be reached.
- `.chum5`/`.chum5lz` import and export stay. The storage format does not
  have to match Chummer's (it is `.chumrs`, docs/file-format.md).

## Building blocks

### 1. Commands

Every change to a character is a `Command`: a serialisable value that
describes the intent ("raise Pistols by 1", "add gear X with rating 4",
"set notes", "GM: add 100 karma, note N"). All edits, in the GUI and the
CLI, run through one function:

```text
apply(character, command) -> Result<Applied, Rejected>
```

- Commands are deterministic. Anything random or time-based (new item
  GUIDs, timestamps, dice) is created by the client and stored in the
  command, so every machine gets the same result.
- `Applied` holds what undo needs. Local undo/redo comes from this
  before any networking exists.
- The karma/nuyen ledger stays as it is; commands that spend karma or
  nuyen still write ledger entries.

Implemented in `chummer_core::command` (local part, no networking):

- `Command` is a serde enum (about 100 variants; `Command::examples()`
  has one of each). It names things by stable identifiers: item, skill,
  contact and ledger guids, data records by `<id>` with the name as a
  fallback (`RecordRef`), improvements by index plus `<sourcename>`
  (refused when they no longer match). Kits and imported contact files
  travel as their XML text, so a command does not depend on files on
  the sender's disk.
- A command travels in an `Envelope { cmd, seed: u64, at: i64 (Unix
  ms), author: String }`. JSON (`to_json`) is for debugging and logs;
  postcard (`to_bytes`) is the compact wire form.
- `apply(ch, engine, &Envelope) -> Result<Applied, Rejected>`. While it
  runs, `items::new_guid()` draws from the envelope's seed and
  `chargen::now_iso()` returns the envelope's time (a thread-local scope,
  `dice::deterministic`); outside `apply` both behave as before. After a
  successful command the essence-loss improvements are refreshed as the
  GUI used to do after every edit (creation: always; career: when the
  essence or the essence at special start changed; plain-text edits
  skip it).
- A rejected command leaves the character byte-identical to before
  (`apply` restores its copy). `Rejected.confirm` marks a reason that
  is a question for the user (firing with too few rounds); the UI then
  sends a follow-up command.
- `Applied` holds the character before the command (for undo), a
  description for the log ("Raised Pistols to 5 (10 karma)"), an optional
  status message and a count for bulk commands. `changed: false` means
  there was nothing to do; nothing is recorded.
- `Session` (one per open character) holds the log, the undo stack (100
  steps) and the redo stack. Undo restores the state before the last
  command exactly and takes its entry off the log; redo puts it back. Undo
  steps store only the top-level parts of the document that changed, so
  large mugshots are not copied 100 times. Commands with the same
  `coalesce_key` (one text box, one spinner) less than 1.5 s apart merge
  into one log entry and one undo step; this is safe because those
  commands set a value outright.
- The career ledger's own "Undo" (refund an expense) is a command,
  `UndoExpense`, and can itself be undone.

### 2. Versions, hashes and snapshots

- Each character in a campaign has a version: the number of commands
  the authority has applied to it.
- After each command the authority sends the new version and a hash of
  the character's canonical form.
- A snapshot is the whole character (compressed). Snapshots are taken
  every N commands so logs stay short, and they are what a client loads
  to resync.

### 3. Concurrent edits

A client sends `(command, base_version, base_hash)`.

1. `base_version` is the current version: apply the command.
2. Otherwise the authority rebases: it runs the command against the
   current state. Commands are intents, so most still apply (the GM gave
   karma while the player raised a skill: both happen).
3. If the command no longer passes (not enough karma any more), it is
   rejected with the reason and the client shows it.
4. The client compares its own hash after applying with the authority's.
   A mismatch means its copy drifted: it loads the authority's snapshot.

### 4. Offline

- Each member keeps a full local copy of their characters and can play
  and level up offline. Their commands go into an outbox (journaled, so
  a crash loses none).
- When the server is reachable, the outbox is sent and rebased as
  above. Rejected commands are listed for the player.
- The server is always on, so play-by-post needs nothing more: changes
  wait on the server for whoever is offline.

### 5. The log

The authority's command log is the audit trail and the activity feed:
who did what, when, with the karma or nuyen it cost, and whether it was
an override (a change outside the normal rules, which the GM can look
at). The GM can revert any entry.

### 6. Identity and invites

- Each installation has a device key (`node.key`, ed25519). Its public
  half (`EndpointId`) is its identity everywhere; there are no accounts
  or passwords.
- **Connecting** (`chummer_net::wire`): the server sends a challenge
  (JSON: its protocol and app version, a random nonce); the app answers
  with its versions, its device key and the key's signature over the
  nonce (under a domain of its own); the server accepts (saying whether
  the device is an admin) or refuses with a `DenyReason`. Another
  protocol version is refused here, with both app versions, so the
  message says whose app is older. Then binary messages: requests with
  ids, their replies, and the server's pushes.
- **Setup key.** A server makes one on its first start (or takes the
  operator's, `CHUMMER_SETUP_KEY`) and prints it. A device that sends it
  (`ServerRequest::Claim`, compared in constant time) becomes an admin.
  Admins make and delete campaigns and are GM in all of them.
- **Invites.** The GM makes **one invite per player**, labelled ("Anna"),
  with an optional character to give on claim and an expiry. Each has its
  own member key; the link carries it:
  `https://<server>/join/<campaign>/<member>`. Opened in a browser, the
  server's page says how to join with the app.
- **Claim.** The first device that joins with the member key claims the
  invite and becomes a member bound to its device key. The same link on
  another device is refused ("already used on another device").
- **Re-issue, revoke, remove** as before: a new link moves the
  characters to the new device and refuses the old key; a revoked or
  removed member's connection is closed at once (it is told why).
- The server keeps the invites with their member keys, so the GM can
  copy an unclaimed link again.
- A link travels over TLS on the internet. Without TLS (a LAN) a member
  key can be seen on the wire; the device key's proof cannot be reused.

### 7. Processes

- `chummer-gui`: the app, for players and GMs.
- `chummer-authority`: the server (`serve`, `setup-key`, `status`), in
  a container (`packaging/authority/`) or under systemd.

### 8. Sync (implemented: `chummer-sync`)

Work-order steps 5 and 7 and the messages for step 6.

- Messages (`chummer_sync::msg`): one version byte (`SYNC_VERSION`,
  always equal to the campaign protocol version, see "App versions"
  below; 5
  since settings presets (the membership's campaign id and presets,
  `Join`'s built-ins; see "Settings presets" below); 4 since dice rolls (`ClientMessage::Rolls`, `ServerMessage::RollsTaken`
  and `Rolls`, see "Dice rolls" below); 3 since the item commands changed (`MoveItem`, `Purchase::location`); 2
  since member keys: `Join` carries an optional `ClaimProof`, the
  membership names the invite's label and the GM's campaign keys, and
  `ServerMessage::Denied` tells a join why it was refused), then
  postcard. `ClientMessage` (Join with the versions the client has,
  Submit, Resync) travels as chummer-net's `Request::Submit` payload and
  `ServerMessage` (Joined, Ack, Push, Membership, Error) as its answer
  or as a server push.
- Every command travels as an `Op { id: OpId, env: Envelope }`. `OpId`
  is a random per-replica origin plus a counter; the authority remembers
  the outcome of the last 20000 per character, so a resubmitted outbox
  or a replayed mail runs once and gets the same answer. The envelope's
  `author` is replaced by the proven sender's node id.
- `Authority`: per character the live state, version, hash, the last
  256 log entries with the hash after each (the compaction: a client
  further behind gets a snapshot) and the op-id outcomes. A submit
  applies each command to the current state (this is the rebase);
  engine refusals are rejected with the reason; a player may only
  submit for characters they own. The `Ack` carries the authority's
  log from the batch's base (or a snapshot when the base is too old or
  its hash does not match), so the client never orders an ack against
  pushes. GM edits (`apply_local`) are logged with the GM as author and
  pushed to the owner. The activity feed holds every applied and refused
  command ("<author>: <text>").
- `Replica`: per character the confirmed state, version and hash, and
  the outbox. What the user sees is the confirmed state with the outbox
  applied. Every Ack or Push moves the confirmed state forward by the
  authority's entries, drops answered commands from the outbox, applies
  the rest again and compares hashes; a mismatch asks for a snapshot.
  Refused commands are kept for the UI until dismissed.
- Offline members: the server sends a member, when it connects, the
  membership and everything it was not sent (pushes since the version
  last sent, rolls and chat lines after its cursor).
- Files: `Authority::save` and `Replica::save` write a 4-byte magic
  (`CRSA`, `CRSR`), a u16 format version and postcard; characters are
  stored as snapshots. Written through a temporary file and a rename.
- Transport: the server's `CampaignHub` (one per campaign: admits
  joins, runs requests off the async workers, pushes what changed to the
  connected members, journals and saves) and the app's `PlayerSession`
  (one WebSocket per campaign; saves the replica after every change).
  `PlayerSession::edit_now` applies an edit at once and leaves sending
  it to a background task (for a UI thread); `keep_synced` connects on
  start and again whenever the connection drops.
- Feed lines merge a burst of edits of one value (same author, same
  `coalesce_key`, less than 1.5 s apart, consecutive versions) into one
  line, in the authority and in replicas, as the local `Session` does
  for undo steps. The commands themselves stay separate.

### Revert (implemented)

The GM can take back any change still in a character's log window (the
last 256): `Authority::revert(engine, id, version)`.

- The authority keeps the character at the window's base (`base`, saved
  as a snapshot; the file format is 2). When the window drops an entry,
  the base takes it (commands are deterministic).
- Reverting version *v* takes back *v* and the earlier entries of its
  burst (`revert_range`). The state is rebuilt from the base: every
  entry in the window is applied again in order, except the reverted
  ones and those of earlier reverts still in force (a revert of a
  revert brings its entries back). An entry that no longer applies is
  dropped and named ("…, and 1 later change that needed it").
- The result is logged as a new version with `Command::Revert {
  snapshot, what, from, to }` and the GM as author. Versions only go
  forward, so replicas apply it like any other entry (the command sets
  the whole character from the snapshot) and the hashes agree. A revert
  that changes nothing is refused. `from..=to` is what later reverts read
  to rebuild around it; a revert whose range fell out of the window is
  replayed as its snapshot.
- Dedup is unaffected: a replayed copy of a reverted op is answered from
  the seen set and does not run again.

### Dice rolls (implemented)

Rolls at the table are a log next to the characters, not changes to
them: no versions, no rebase, no conflicts, nothing in a character's
log.

- A roll is a `dice::RollRecord`: when, what it was rolled for
  ("Pistols · Ares Predator V", "Soak", "Initiative"; empty for a free
  roll), the pool, the Edge dice of Push the Limit, the Rule of Six, the
  limit, an initiative base, and the dice. Hits, ones and glitches are
  always worked out from the dice (`outcome`), never sent, so the dice and
  the result agree. `check` refuses dice that do not fit the pool.
- **Players' rolls are made on the player's machine.** The GM's app
  takes the dice as sent; there is no anti-cheat. The GM screen says so
  under the tray.
- A player's roll (`PlayerSession::roll_now`, from every roll of the
  Play screen of an online campaign's character) gets a `RollId` (the
  replica's origin and a counter of its own) and waits in the replica's
  roll outbox, journaled to `<replica>.rolls` until a save has it (as
  edits are to `.outbox`). It travels the way edits do, on a path of its
  own: with the outbox flush (`ClientMessage::Rolls`), sent again on
  the next connection until answered. The answer
  `RollsTaken` names every roll the authority has (also those it
  dropped as not fitting, or for a character not theirs, so none is sent
  forever); only then does the roll leave the outbox and join the
  replica's table rolls. The authority remembers the last 10000 roll ids,
  so a roll resent after a lost answer is
  logged once. It writes the rolls it took to its journal (records of
  `journal::Record`) before answering, as it does changes.
- Why not the command outbox: a roll has no base version or hash and
  must not make a log entry or a refusal; putting it in a `SubmitBatch`
  would tie it to a character's versions and the rebase. A separate
  outbox keeps every delivery guarantee of edits (persisted, journaled,
  resent until answered, deduplicated by id) without that.
- The authority keeps the last 200 rolls (`ROLL_LOG`) with who rolled,
  the character (its name as the GM has it), and for the GM's rolls
  whether they were shown (`open`). The GM's rolls are reported by the
  GM's session like a player's (for an NPC, with the name it goes by). Members are sent the rolls they may see with
  everything else they were not sent (`outgoing_for`,
  a cursor per member): a GM every roll, a player the GM's open rolls
  and, with the campaign's `players_see_each_other` (on by default), the
  other players' (without the id of a character they do not see).
  Nobody is sent their own rolls back.
- Settings (`campaign::RollSettings`, in the `.chummercampaign` file and
  copied into the authority by `reconcile`): `show_gm_rolls` (off by
  default) and `players_see_each_other` (on). The GM screen has both
  (the Players page's "Who sees rolls")
  and the "Roll for everyone" / "Roll for the GM" chip next to the
  card's dice pools, which flips the setting for the next roll only.
- The GM screen shows the players' rolls like its own (card, tray rows
  with the filter by person, the chip on the encounter row, the
  activity), marked with the player's name. The campaign file keeps the
  last 200 rolls (`Campaign::rolls`) when saved; the authority's log
  (saved every couple of seconds) fills in what came after.
- The Play screen's inspector shows the table's rolls (Table rolls): the
  player's own (those not at the GM's app yet marked), the GM's open
  rolls and the other players'.
- Formats: authority file 4 (the roll log, the ids taken, the cursors,
  the settings), replica file 3 (the roll outbox and the table's rolls).

### Settings presets (implemented)

A character names its settings preset (house rules) by key: the GM's
file name for the GM's own presets, the GUID for built-ins. The campaign
carries the presets, so a player never has to import the GM's file.

- **What is sent.** Each member's `Membership` has `presets`: a
  `SharedPreset { key, name, hash, xml }` for every preset the characters
  that member sees use, as the GM's app has it (the GM's characters are
  never looked at for a player). `hash` is BLAKE3 of the preset's XML
  (`CharacterSettings::content_hash`). `Join` names the player's built-in
  presets (`builtins`: key and hash); a built-in the player has with the
  same hash goes without its XML. Everything else carries its XML (a few
  KiB).
- **GM side.** The GM's app uploads the presets its characters use
  (`AdminRequest::SetPresets`, when the campaign goes online and when
  the presets change); the server writes them into its settings folder,
  reloads, and hands the authority its library (`Authority::set_presets`)
  whenever `Engine::settings_rev` moved (checked before every request),
  sweeping the connected members. The authority remembers the presets each
  member's last membership carried (`presets_sent`, saved); a membership
  is stale when that differs from what the member's characters use now, so
  a saved preset and a character switched to another preset both reach
  the member like any membership change.
- **Player side.** The replica puts the membership's presets into the
  engine (`Engine::set_campaign_presets`) under its scope
  (`<campaign id>/<own node id>`), before it applies any push, and marks
  each of its characters with that scope (`Character::settings_scope`,
  not saved and not hashed). Campaign presets live apart from the user's
  (`SettingsLibrary::campaign`) and are never written to the settings
  folder. `SettingsLibrary::find_in(key, scope)` looks in that campaign's
  presets, then the built-ins, never in the player's own files: a player
  preset of the same file name is neither replaced nor used for campaign
  characters, and campaign presets are never used for other characters.
  The membership is saved in the replica, so the presets come back at the
  next start (installed before the outbox is applied again).
- **Leaving.** Leaving a campaign (`PlayerSession::forget_presets`), the
  GM refusing the member (`Denied`), or the member no longer seeing the
  characters that used a preset takes the presets out of the engine.
- **UI.** A campaign character finds its preset, so there is no "Cannot
  Find Settings File"; the Settings File row says "(from campaign
  <name>)". Change Settings File offers that campaign's presets and the
  built-ins (the GM's app runs `SwitchSettings` against its own library,
  which has both). The Character Settings window lists them under "From
  campaign <name> (read-only)"; Save is off and Duplicate makes the
  player's own copy.
- **Custom data** folders a preset enables are not sent. Where a preset
  enables custom data this app does not have, the character's settings
  row and the Character Settings window name the missing folders (for a
  campaign's preset: ask the GM for them); their content is simply not
  loaded meanwhile.
- **New characters.** The campaign file's `default_settings` (Add →
  "Settings file for new characters" on the GM screen) is where the GM
  screen's New character and New Critter wizards start, and what PACKS
  NPCs use when it is a karma build. Players do not make campaign
  characters; the GM gives them characters, and their presets follow.
- Formats: authority file 5 (`presets_sent`, members' built-ins), replica
  file 4 (the membership's presets).

### App versions (implemented)

Until 1.0, two versions of chummer-rs need not work together online.
The apps must say so clearly, and say whose app is older.

- The handshake compares `chummer_net::wire::PROTOCOL_VERSION`. It is
  always equal to `SYNC_VERSION` (a `const` assertion in chummer-sync's
  `lib.rs`). The challenge and hello are JSON, so every version reads
  them; a mismatch is refused there with
  `DenyReason::VersionGap { client, server, client_app, server_app }`
  ("Your chummer-rs is older than the campaign's server (version 0.9.0;
  yours is 0.8.0). Update chummer-rs.").
- A request in another sync format past the handshake is answered with
  the server's `msg::VersionNotice` (byte 0, then JSON), which the app
  keeps as the same refusal.
- Protocol 7 is the first of the authority servers; apps of the relay
  era (6 and older) cannot talk to them at all.

### Authority servers (implemented)

- **The server** (`chummer_sync::server::Server`): a folder with its key
  (`server.key`), setup key, admins (`server.json`), the GMs' presets
  (`settings/`) and one folder per campaign (`campaigns/<id>/`); deleted
  campaigns are moved to `deleted/`. HTTP: `/ws` (the protocol),
  `/health`, `/`, and `/join/...` (a page for a link opened in a
  browser). Server requests: claim, list, create and delete campaigns,
  list and remove admins.
- **A campaign** (`chummer_sync::hub::CampaignHub`): its `Authority` is
  hosted by the server's key (`Authority::me`); the server's admins
  join as GM members without an invite. `campaign.authority` is saved
  every couple of seconds; `campaign.authority.journal` takes every
  acknowledged change and roll first; `history/` keeps every change of
  every character for good (`<id>.log`, appended with the journal) and a
  snapshot every 100 versions (`<id>.<version>.snap`, and one when the
  character joins).
- **Administration** (`ClientMessage::Admin`, GMs only unless noted):
  invites (create, revoke, re-issue, remove), remove a member, add a
  character (a snapshot) or remove it, set its owner, revert a change,
  restore a version (also for a player's own character), roll settings,
  the campaign's name, and the GM's settings presets (house rules),
  which the server writes into `settings/`, loads, applies changes with
  and shares with players. GM devices get `ServerMessage::GmState`
  (invites, members and who is online, the feed, roll settings, how far
  back each character can be reverted) whenever it changed.
- **History and going back.** `ClientMessage::History` pages through a
  character's history (newest first). `AdminRequest::Restore { version }`
  rebuilds the character at that version (from the log window, else the
  newest snapshot before it and the entries after it) and applies it as
  a `Command::Revert` taking back `version+1..=current`: a new version,
  so nothing is lost and it can itself be reverted. Revert (one change)
  may now be asked by the character's owner too.
- **The app.** A campaign file names its server (`Campaign::server`:
  the address, the address players use, the campaign id). Put online
  creates the campaign, joins as GM, uploads every member's character
  (by member id) and the presets they use, and stores the link. Opening
  the file connects the GM's session (`Online::gm_session`); every
  member's document is then backed by it like a player's (`Doc` has one
  online backend). Roster changes on the GM screen go to the server
  (characters added or removed, owners); the file keeps the roster,
  encounters, notes and a local copy of the characters.
- **New campaigns** are made with their server (the space switcher → New Campaign:
  the name and the server, or this computer only) and saved in the
  Campaigns folder (`my-campaigns` in the data root), so putting one
  online never waits for a Save As.

### Chat and roll requests (implemented)

- `ClientMessage::Chat(ChatPost)`: text, a free dice roll
  (`dice_expr::ExprRoll`, `/r 3d6 + 34`, checked against its
  expression), or (GM only) a roll request (`RollAsk`: characters, a
  `roll_targets` key such as `attr:AGI`, `skill:Pistols`,
  `test:defense`, a modifier and a note). A post may be private (the GM
  only). The server keeps the last 500 lines (`ChatLine` with its
  audience: everyone, the GM, or the players of a request's characters)
  and sends each member the lines it may see; posts are de-duplicated
  by id.
- A request's answer is a pool roll (`RollReport::request` names the
  request's line); `RollReport::private` keeps a roll from the other
  players. The player's app works the pool out from its own character
  (`roll_targets::resolve`).
- Shadowrun pool rolls stay in the roll log (`TableRoll`); the app shows
  them in the chat with the chat lines, in time order.

### The GUI (implemented)

- `Doc` has two backends: a local `Session` and a campaign session's
  replica (a player's own character, or any character in the GM's
  session). Online documents keep a copy of the replica's state and take
  the new one when it changed. Undo on an online character reverts the
  user's own last change on the server; History has Revert, Back to
  this, and the server's full history (Load more).
- The GM screen: the chat (left), a party strip, the encounter and the
  card (middle), and a drawer (right) with the characters (search,
  filters, players first, NPCs by kind and folder; a click opens a tab,
  marked with a cloud and "Live" for online characters). The campaign
  is a space (the top-left switcher): its pages Table, Players
  (invites, Put online…, the server, who sees rolls), Activity (with
  Revert) and Notes (award and notes) are tabs, then its characters. An NPC's weapon attack offers to
  ask the players for a Defense roll.
- Players: the space switcher → Join Campaign (paste a link), the Campaigns list on
  Home, characters as tabs, and the Play screen's Campaign chat with
  Roll buttons on the GM's requests.
- Settings → Online: name, the GM's servers (address, setup key),
  trusted certificates (`online.json`).

## Campaigns

Implemented in `chummer_core::campaign` (work-order step 4, local only)
and shown by the GUI's GM screen (`gm_screen.rs`, `campaign_ui.rs`).

### Model

- `Campaign { id, name, created, gm_notes, members, encounters, log,
  roll_settings, rolls, default_settings }`.
  `id` is a `CampaignId`: 128 bits as 32 lower-case hex digits, the
  same text form as `chummer_net::invite::CampaignId`, so the two convert
  with `to_string()` / `parse()` (core does not depend on chummer-net).
- `Member { id: MemberId, kind, name, character, player, owner, group,
  notes, visible_to_players }`. `kind` is Player, NPC, Enemy, Critter,
  Spirit, Drone, or any other name (kept as `Other`). `character` is
  `Embedded { xml }` (the canonical form, `command::canonical`) or
  `Linked { path }` (a `.chumrs`/`.chum5`/`.chum5lz`; a relative path is resolved
  against the campaign file's folder). `owner` is the owning player's
  node id (hex) for online campaigns; `visible_to_players` is stored for
  later and not used locally.
- `Encounter { id, name, combatants, round, pass, notes }`. A `Combatant`
  is a member (`member: Some(MemberId)`) or a quick one with its own
  `AdHocTrack` (physical and stun boxes). It keeps the stats of its last
  roll (base, dice, Edge, Reaction, Intuition), the score, the rolled
  dice and the acted, delayed, seized and blitzed flags. Initiative and
  damage math (`campaign::initiative`, `campaign::damage`) run outside
  commands: dice are rolled by the GM's app and the results reach a
  character as commands with fixed values (`SetPhysicalDamage`,
  `SetStunDamage`, `SpendEdge`).
- `log: Vec<LogItem { at, author, member, description }>` is the GM's
  activity feed. Locally it is filled from each member's `Session` log
  by `Campaign::absorb` with a `FeedCursor` per member: new entries are
  added, an edit merged into the last entry (a burst of typing) rewrites
  that line, and undone entries add "Undone: …". GM awards read "GM
  gave Ghost 100 karma: note" (`feed_text`). The GM's commands carry
  `author: "GM"`.

### File

A `.chummercampaign` file is a ZIP container shared with `.chumrs`
characters ([file-format.md](file-format.md)): `manifest.json` (format
`"chummer-rs campaign"`, schema version, BLAKE3 checksums),
`campaign.json` with the Campaign's fields, and each embedded member's
canonical XML as `members/<id>.xml` (mugshots as images). Every field
has a default and unknown fields are ignored; a different `format` or a
newer schema version is refused. Older files (one LZMA stream of the
JSON, `"version": 1`) and plain JSON still load. Saving writes a
temporary file, syncs it and renames it. Loading an embedded member and
hashing it gives the `state_hash` it had when saved.

### What the sync (steps 5–8) builds on

- Member ids are stable for a member's life and are the key for
  per-member versions, command logs, snapshots and hashes. Those live in
  chummer-sync, not in the campaign file: the file holds the members'
  current characters only.
- The server is the authority for every member of an online campaign.
  In a local campaign each open member is a `Session` (in the GUI a
  `Doc` with author "GM"); once the campaign is online it is a character
  on the server, backed in the app by the GM's session.
- `owner` (device id) is where "players see and edit only their own
  characters" is checked; `visible_to_players` is stored for showing
  NPCs to players later.
- Encounters stay GM-side state. Players get the feed of their own
  characters through the pushes' log entries.

## Work order

1. Persistent creation warnings and guided creation.
2. macOS builds.
3. The command layer, with undo/redo (done).
4. Local GM screen and campaign file (players, NPCs, critters,
   initiative, damage), using commands (done; see Campaigns).
5. Sync between two local instances: rebasing, hashes, snapshots (done:
   `chummer-sync`).
6. Connections, invite links, the outbox (done; first through a relay,
   since delta through authority servers).
7. Authority servers, the GM's administration from the app, history and
   going back, the chat and roll requests (done on delta).
8. Next: the player dashboard, a VTT and a commlink on the same server
   connection (new message kinds next to `Chat`).
