# The commlink, second version

Status: proposed 2026-12-23. Replaces the phone drawer and the GM inbox.

## What goes

- The phone drawer, its bezel and skins, and the header button.
- Signal: no signal, jammed, the wireless switch, held messages, the GM's
  Network column. Messages held when a server upgrades are delivered.
- The notice that the GM can read every thread.
- Making an NPC before writing as one.

## One messenger, two places

The same widget on a campaign character's page **Commlink** (that
character's conversations, with the unread count in the page list; the
player writes as them, the GM has the GM's tools there) and on the
campaign's Commlink page (everyone's, for the GM). Conversations left, the open one right; below 560 px the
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

- **Write as anyone.** Right of the field, in its row: who writes (the
  members, then everyone else or a new name: they join; the players'
  characters too; Alt+Up / Alt+Down switch), the in-game date, and the
  members (a list with a search and ticks, one size whatever their
  number). Under 590 px they show icons only, under 400 px they go
  below the field.
- **Write at any point.** Between two messages, "Write here" sets the
  place; the field says so until it is closed. A message can get its
  in-game date and time: typed, picked from the days of the conversation
  and the calendars, or stepped a week, a day, an hour or ten minutes.
  "Minutes later after each message sent" moves the time along by itself.
- **Move messages in time.** Ctrl+click picks a message, Shift+click all up
  to there, a click on a day's line that whole day, whoever wrote them.
  "Date…" sets when the first was: the others keep their distance (or a
  fixed number of minutes), and all go where those dates belong. "Move…"
  puts them between two others: dates that fit there stay, else they take
  the place's. The last move can be undone from the bar over the field.
  "Re-time" gives them the times of a real chat: one person's messages in
  a row within a minute of each other, an answer one to ten minutes later,
  by chance. A pause of three hours or more stays.
- **Rename a day.** The pencil on a day's line (or its right-click menu)
  gives all its messages another day, or any words; times and places stay.
- **In-game time.** One clock per campaign, in the top bar: the GM sets the
  day and time (a month to pick from), lets time go by, or takes it away;
  players see it. It runs as fast as real time while a GM is connected
  (when ticked) and stands still otherwise. A live message gets its date
  and time, "Today" and "Yesterday" are told from it, and a character's
  Calendar offers its week. Days read "Monday, 18 March 2080" whatever way
  they were written; words of one's own stay. Without a clock, or before
  it was set, a message shows the real day it was sent.
- **Quick icons.** While Shift is held, the message under the pointer shows
  its whole menu as icons beside it.
- **Paste a conversation.** Lines as `Name: text` become messages, with a
  preview before they go in.
- **Change what is there.** Edit, move, change the sender or the date,
  delete: any message. Rename conversations and people, set portraits (a
  character's picture is the Matrix icon on their Character Info),
  delete conversations.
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
  nothing), MoveMessages (places and dates of several, all or nothing;
  protocol 19), EditThread, RemoveThread, EditPerson. The server refuses all
  of them, and speaking as another's character, from anyone but a GM.
- The author device of a message is sent to GMs only (today it would tell
  a player's app who really wrote it).
- The clock is kept with the commlinks (`commlink.json`): in-game seconds
  since 1970, and since when it runs. `CommChange::Clock` changes it,
  `CommReply::clock` tells the apps (protocol 20).
- Protocol 18.
