# The commlink, second version

Status: proposed 2026-12-23. Replaces the phone drawer and the GM inbox.

## What goes

- The phone drawer, its bezel and skins, and the header button.
- Signal: no signal, jammed, the wireless switch, held messages, the GM's
  Network column. Messages held when a server upgrades are delivered.
- The notice that the GM can read every thread.
- Making an NPC before writing as one.

## One messenger, two places

The same widget for players (a page of the character, **Commlink**, with
the unread count in the page list) and for the GM (the Commlink page of
the campaign). Conversations left, the open one right; below 560 px the
list becomes the first screen and the conversation has a Back button.

- List: search on top, newest first. Avatar (portrait or initials), name,
  last line, time, unread count. "New" opens a picker: the party, the
  character's contacts, any name typed; several ticked make a group.
- Conversation: bubbles, consecutive ones of one sender grouped, date
  lines between days (the in-game date where there is one). Pictures,
  files and payments as they are, all under one "+" beside the field.
- Enter sends, Shift+Enter makes a new line; pictures can be pasted or
  dropped in.

## What the GM can do besides

- **Write as anyone.** Above the field stand the members of the
  conversation; the lit one is speaking. This includes the players'
  characters. Alt+Up / Alt+Down switch.
- **Write at any point.** Between two messages, "Write here" sets the
  place; the field says so until it is closed. A message can get its
  in-game date and time.
- **Paste a conversation.** Lines as `Name: text` become messages, with a
  preview before they go in.
- **Change what is there.** Edit, move, change the sender or the date,
  delete: any message. Rename conversations and people, set portraits,
  add or remove members, delete conversations.
- **Prepare unseen.** A conversation is "GM only" until it is shared
  (the app's usual sharing chip). A back-fill is written in peace and
  then shown as a whole.

A made-up message looks like any other to players; nothing marks it. The
GM sees a small pen on it. What is written into the past doesn't notify
players. A payment written into the past, or as a player's character, is
only a record: it moves no money unless "Move the money" is ticked.

## Data

- `Message` gets `pos` (its place, separate from the sync order `seq`),
  `written_by_gm`, and an in-game date the GM may set. Edits and removals
  get a new `seq`; a removal is a tombstone.
- `Thread` gets `shared` (default true for old ones), so the server sends
  an unshared one to GMs only.
- `CommChange` gets EditMessage, RemoveMessage, SendMany (pasted; all or
  nothing), EditThread, RemoveThread, EditPerson. The server refuses all
  of them, and speaking as another's character, from anyone but a GM.
- The author device of a message is sent to GMs only (today it would tell
  a player's app who really wrote it).
- Protocol 18.
