# Hidden things and the GM's stash

Status: built 2026-12-23 (`chummer-core/src/hidden.rs`, `items/bundle.rs`,
`chummer-sync/src/side.rs`; what it can't do is at the end). Two features, because they answer two
questions:

- **Hidden**: the character has it, the player doesn't know. It counts.
- **Stash**: nobody has it yet. It counts for nothing.

## Hidden

Any listed thing a character has can be hidden by the GM: ware, qualities,
gear, weapons, armor, vehicles and drones, spells, powers, martial arts,
contacts. (Not skill ratings and attributes: those are the numbers
themselves.) What it holds is hidden with it.

- The GM's sheet: the row stays, with a crossed eye. "Hide from the
  player" / "Reveal" in the row's menu. The catalog can add as hidden.
- The player's sheet: no row. Every number is the true one, so their dice
  are right. A breakdown says "Unknown" with the amount. The GM can write
  what stands there instead ("An itch behind the left ear").
- Something that changes no number leaves no trace.
- Reveal: it becomes an ordinary row, and the player's app says what was
  found.

### How it stays secret

The server never sends it. The player's app gets the character without
the thing; in its place stands an anonymous entry with only what it adds
up to (Essence, bonuses).

- The server keeps the full character and derives the player's view from
  it. The hash a player's app checks is that of the view.
- A player's change runs on the full character. Where the view after it
  is what the player's app computed, nothing else happens; where not, the
  app gets a fresh copy, as it does today when copies drift.
- GM changes to hidden things reach the player as the new view. No line in
  the feed, the history or the undo list names them.
- A player's return to an older version keeps what is hidden.
- A refusal caused by something hidden doesn't name it.
- A file the player saves is the view.

## Stash

A page of the campaign for the GM: things prepared from the catalog, or
taken from one of the GM's characters.

- Anything the catalog has, set up in full (a drone with its mods, a gun
  with its accessories and ammo), with notes.
- Groups by the GM ("Warehouse", "After the run"), and "for" a character
  when it is meant for one.
- **Give**: drag onto a character, or pick one. It moves to them free of
  charge, and the player's app says what they got. "Give hidden" is the
  same without the message.
- "Take back to the stash" from a character's row.
- Saved with the campaign, sent to GMs only.

## Order

1. Stash (small, separate).
2. Hidden: the server's view first, with tests that no byte of a hidden
   thing reaches a player; then the sheet.

## What it can't do

- A whole thing is hidden, with all it holds; not one mod of a gun the
  player knows of.
- A thing whose numbers the player's app could not match without knowing it
  is refused, with the number that would differ (some of what alchemists and
  technomancers have, a Pulse Wave's biofeedback).
- A roll or a roll request of the GM's that names a hidden thing is not shown
  to the players. On a battle map its token and its attacks show as
  "Unknown". A line in the GM's own chat says so each time.
- The stash takes what can change hands: gear, ware, weapons, armor,
  vehicles and drones.
- Giving and taking back are not undone from the versions list: the GM gives
  or takes back again. A character (or the stash) put back to an older
  version keeps what it received since, does not get back what it gave away
  since, and the app says so. An item is never lost or there twice.
