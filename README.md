# chummer-rs

A Rust rewrite of [Chummer5a](https://github.com/chummer5a/chummer5a), the
Shadowrun 5th Edition character manager. It runs natively on Linux,
Windows and macOS: no Wine, no .NET, no Internet Explorer.

> **Derived from Chummer5a.** chummer-rs is an independent port of
> [chummer5a/chummer5a](https://github.com/chummer5a/chummer5a)
> (GPL-3.0). The rules logic was ported from Chummer5a's C# source. The
> game data, translations, custom data, character sheets and export
> templates in `resources/` are copied from Chummer5a unchanged. Its test
> characters are used as test fixtures. All credit for the original
> program and its data goes to the Chummer5a authors. chummer-rs is not
> affiliated with or endorsed by the Chummer5a project.

chummer-rs uses Chummer5a's own game data, custom data and character
sheets. It saves characters in its own `.chumrs` file (smaller, checked
for damage, with the change history; see
[docs/file-format.md](docs/file-format.md)), and it opens and writes
Chummer5a's `.chum5` (and compressed `.chum5lz`) files. Characters move
between the two programs: files exported by chummer-rs load in
Chummer5a 5.226 without warnings (see [docs/interop.md](docs/interop.md)).

## Download

Prebuilt packages for Linux, Windows and macOS are on the
[Releases](../../releases) page.

- **Windows**: run `chummer-rs-<version>-windows-x86_64-setup.exe`. It
  installs for your user only (no administrator rights; the first page
  lets you install for all users instead) to
  `%LOCALAPPDATA%\Programs\chummer-rs`, adds a Start menu entry (and,
  if you tick it, a desktop shortcut), opens `.chumrs` and
  `.chummercampaign` files and `chummer-rs://` invite links with
  chummer-rs, and offers it in "Open with" for `.chum5`/`.chum5lz`.
  Making it the default for `.chum5`/`.chum5lz` is a checkbox, off by
  default, so an installed Chummer5a keeps them. Uninstall it from
  Settings → Apps. The installer and the program are not code-signed, so
  SmartScreen may warn the first time ("More info" → "Run anyway"). The
  `windows-x86_64.zip` is the same program without installing: unpack
  and run `chummer-rs.exe`.
- **macOS**: open `chummer-rs-<version>-macos-universal.dmg` and drag
  `chummer-rs.app` onto Applications (or unzip the `.zip`). The app is
  not notarised by Apple, so the first time right-click it and choose
  Open (or run `xattr -dr com.apple.quarantine /Applications/chummer-rs.app`).
  `chummer-cli` is inside the bundle, in `chummer-rs.app/Contents/MacOS/`.
  Nothing inside the app needs editing (no "Show Package Contents"):
  your custom data, sheets and kits go in
  `~/Library/Application Support/chummer-rs` (see
  [Where your files live](#where-your-files-live)).
- **Linux**: unpack `chummer-rs-<version>-linux-x86_64.tar.gz` and run
  `chummer-rs`. Keep the `resources` folder next to the program.

Every release has a `SHA256SUMS` file: `sha256sum -c SHA256SUMS
--ignore-missing` checks what you downloaded.

Character sheets need `xsltproc`:
- Windows: the installer and the zip include it (MSYS2's build of
  libxslt, in the `xsltproc` folder, with its licences).
- macOS: it comes with the system.
- Linux: install the `xsltproc` (Debian, Ubuntu) or `libxslt` (Fedora,
  Arch) package. Without it, printing says so.

Sourcebook PDFs open in the app's Book pane, drawn by
[pdfium](https://pdfium.googlesource.com/pdfium/) (BSD-3-Clause, with
its parts under their own permissive licences, all in
`resources/pdfium/licenses`; built by
[pdfium-binaries](https://github.com/bblanchon/pdfium-binaries), MIT).
Every package includes it. A build from source fetches it with
`tools/fetch-pdfium` (pinned and checked against
`packaging/pdfium.sha256`), or finds it through `CHUMMER_PDFIUM` (the
library or its folder). Without it, books open in your PDF viewer.

The Book pane has the linked books to switch between, contents, search
with a list of what it found, the book's own links and "see p. N", two
pages side by side, and a button that fills the window. With the pointer
over it: Page Up and Down, the arrows, Home and End, Ctrl with + − 0 or
the wheel (zoom) and Ctrl+F. A double click selects a word, a triple
click a paragraph.

### Channels: stable, delta and dev

chummer-rs comes in three channels that install side by side, each with
its own programs, launcher, folders and updates:

| Channel | Name | Programs | From |
|---|---|---|---|
| stable | chummer-rs | `chummer-rs` | releases (`master`) |
| delta | chummer-rs (delta) | `chummer-rs-delta` | pre-releases (`delta`, the experimental branch) |
| dev | chummer-rs (dev) | `chummer-rs-dev` | `./install.sh` from a checkout (never updates itself) |

A delta or dev build starts with a copy of the stable app's settings and
your custom data, sheets and kits (not its identity, online settings or
campaigns: online versions do not mix before 1.0).

### Updates

At start chummer-rs asks GitHub (in the background) whether there is a
newer release. If there is, a card in the bottom-right corner offers
**What's new**, **Update now** and **Later**. **Settings → Updates → Check now**
asks at any time; **Check for updates when the app starts** (same place) turns the check
off (`check_updates=false` in `gui.ini`).

**Update now** downloads the package for your system, checks it against
the release's `SHA256SUMS`, and installs it:
- Windows (installed with the installer): runs the new installer
  silently; chummer-rs closes and the new version starts.
- macOS: replaces the `chummer-rs.app` it runs from (when that folder is
  writable), then offers a restart.
- Linux: an `./install.sh` install in your home folder (`~/.local`) or an
  unpacked release archive is replaced in place (programs and
  resources), then chummer-rs offers a restart.
- Anything else (a package manager, a read-only folder, the Windows zip,
  a build from source) gets a link to the release page instead.

If characters have unsaved changes, chummer-rs asks before updating.
The checksum file comes from the same release as the package, so it
detects damaged downloads, not a compromised release; signing it is
planned.

## Build from source

You need a Rust toolchain (1.85 or newer) and, for character sheets,
`xsltproc` (package `libxslt`).

```bash
./install.sh
```

This installs to `~/.local`:

- `chummer-rs`: the desktop application.
- `chummer-cli`: the command-line tool.
- The game data, in `~/.local/share/chummer-rs/resources` (replaced on
  every install and update; your own files next to it are kept).
- A desktop entry, so `.chumrs`, `.chummercampaign` and `.chum5` files
  open with chummer-rs.

The GUI is called `chummer-rs` so that it never replaces a `chummer`
launcher you may have for Chummer5a under Wine.

To run from the source tree:

```bash
cargo run --release -p chummer-gui -- path/to/character.chum5
```

## Features

### Characters

**Creation.** New Character (the + menu, Ctrl+N) supports these build methods:

| Build method | How it works |
|---|---|
| Priority | Five priorities, each letter used once. |
| Sum-to-Ten | Priority values must add up to the preset's total. |
| Point Buy | Everything is bought with karma. |
| Life Modules | Karma build plus life modules added by stage. |

The wizard covers:
- Metatype and metavariant.
- Magic or resonance talent, with its free skills.

During creation, **Change Priority Selection…** (Point Buy and Life
Modules: **Change Metatype…**), next to the metatype on the Common tab
or the Attributes page, opens the same choices again on the character,
as Chummer's menu item does: a new metatype replaces the racial
qualities and attribute limits (points and karma already spent stay, cut
to the new maximums), new priorities move their budgets, and a new
talent replaces its qualities and free skills. The priorities are a
5 × 5 grid (in the wizard, the dialog and on the Attributes page): a row
per category, a column per letter, each cell what that letter gives
under the preset. Click a cell (or Tab to the grid, move with the
arrows, press Enter) to give the row that letter; the row that had it
takes the old one, and both marks slide over. Letters the preset does
not have (Street Scum's BCDEE has no A) are shown but not taken.
Sum-to-Ten lets letters repeat and shows the sum against the preset's
total; on the Attributes page a sum that does not add up stays a draft.
When the metatype or talent is not offered at its new letter, the dialog
opens with the change and says why. Each change is one command (Undo,
History).

![The priority grid in the New Character wizard](docs/screenshots/workspace-priority-grid-dark.png)
![Change Priority Selection, Workspace dark](docs/screenshots/workspace-change-priorities-dark.png)

A Creation panel shows what is left of each budget:
- Karma.
- Attribute and special attribute points.
- Skill and skill group points.
- Knowledge and contact points.
- Spells and power points.
- Nuyen, including karma converted to nuyen.
- Quality limits.

**Creation issues.** While a character is in creation, chummer-rs checks
it all the time with Chummer's finish-creation rules, so the problems do
not wait for a pop-up at the end:
- Errors block Finish creation: overspent attribute, special, skill and
  skill group points, karma or nuyen; too many attributes at their
  maximum; more than one specialization per skill; quality limits; adept
  power points; no tradition for a magician; Essence at 0; too many native
  languages, martial arts or techniques; a contact worth more than 7
  points; items above the allowed Availability (Restricted Gear is
  counted); banned ware grades; items over their capacity.
- Warnings are reminders: unspent points of any pool, free spells and
  power points left, more karma or nuyen than carries over, a mentor
  spirit not chosen yet, no technomancer stream.
- Each sidebar entry with issues has a badge with the count. The page
  shows its first issue in one line at the top, with "+n" for the rest; click
  one to go to the row or item. ✖ hides the line until something
  changes. Rows with a problem have a warning mark.
- The Karma Summary lists every issue, and Finish creation shows the
  full list before it switches to career mode, carrying over at most 7
  karma and 5,000¥.

**Guided creation.** For new players, the character's sidebar becomes
the build checklist; there is no extra
bar. Turn it on in the New Character wizard (checked by default) or with
Settings → Appearance & language → Guided creation, and off with ✕ (saved in `gui.ini`). A new
character opens on its first real step, e.g. "Attributes · 24 Attribute
points left to spend · Next: Special Attributes →".

- **Checklist**: each sidebar entry with steps shows a tick when
  they are done (visited, no errors or warnings left), an empty ring when
  not visited yet, or the usual issue count. The Build
  heading counts the steps done ("Build · 6/11") and ends with **Review
  & Finish**.
- **One hint** in the budget strip, for the step the page is about: a
  chip with its name and how much is left ("Qualities · 1 left"); a
  click opens its line: the first thing left (click to go there), "+n"
  for the rest, and **Next** to the next unfinished step. Nothing above
  the page comes and goes with it. The step follows
  wherever you go (sidebar, issue links), so nothing is locked.
- **Rules on demand**: ⓘ opens the step's rule in plain words with a 📖
  link to the rulebook page (SR5 or Run Faster); hovering the name shows
  the progress.
- **Review & Finish** lists everything Finish creation would, grouped by
  page, with Finish creation. Steps without checks (cyberware,
  vehicles) count as done once visited.

The steps follow the build method:

| Build method | Steps |
|---|---|
| Priority, Sum-to-Ten | Concept & metatype → attributes → special attributes → qualities → active skills → knowledge skills → spells / adept powers / complex forms (if the character has them) → cyberware → street gear → vehicles → contacts → character info → review & finish |
| Point Buy | Concept & metatype → qualities (magic and resonance are qualities here) → attributes → special attributes → skills → … as above |
| Life Modules | Concept & metatype → life modules → qualities → attributes → … as above |

The current step and the steps visited are saved in the `.chumrs`; for a
Chummer5a file they are remembered in `guide.ini` in the config folder,
not in the .chum5.

| | Start | Mid-way | Review |
|---|---|---|---|
| Workspace, dark | ![Guided creation start, Workspace dark](docs/screenshots/guided-creation-dark-start.png) | ![Guided creation mid-way, Workspace dark](docs/screenshots/guided-creation-dark-mid.png) | ![Review & Finish, Workspace dark](docs/screenshots/guided-creation-dark-review.png) |
| Workspace, light | ![Guided creation start, Workspace light](docs/screenshots/guided-creation-light-start.png) | ![Guided creation mid-way, Workspace light](docs/screenshots/guided-creation-light-mid.png) | ![Review & Finish, Workspace light](docs/screenshots/guided-creation-light-review.png) |

**Career mode.**
- Raise attributes, skills, skill groups and knowledge skills for karma at Chummer's costs.
- Buy specializations, qualities and spells. Qualities with levels (Focused Concentration, Gremlins, Infirm …) take a Level on the catalog's card and a level stepper on their row; each level costs its karma.
- Buy off negative qualities.
- Initiate or submerge (group, ordeal and schooling discounts). A mystic adept with the second-MAG house rule is also limited by MAGAdept.
- Learn martial arts and their techniques.
- Learn metamagics and echoes at a chosen grade (the lowest grade without one is preselected). The first one at a grade is free; each further one costs karma.
- Buy critter powers.
- Buy A.I. programs and Advanced Programs. Undo refunds the karma and removes the program (Chummer keeps it); it is refused while another program the character has requires it.
- Bind foci, up to MAG foci and MAG × 5 total force.
- Fetter a spirit (Force × 3 karma) or a sprite (Force karma). A fettered spirit lowers MAG by 1 and gains Banishing Resistance (Street Grimoire p. 192; Chummer does not add it). Undoing the fettering expense releases the spirit again.
- Join or leave a magical group, and quicken spells.
- Spend and regain Edge, burn a point of Edge and burn street cred.

Every purchase is written to the karma/nuyen ledger. The Karma & Nuyen tab:
- Lists the ledger with Undo.
- Takes manual income and expenses.
- Shows career karma, street cred, notoriety and public awareness.

The calendar tracks in-game weeks.

**At the table** (career mode), as in Chummer5a's career form:
- Edge boxes in the sidebar: click a box to mark Edge spent up to it, or reset it all for a new session (`<edgeused>`).
- Weapon ammunition: clips per slot (accessories add slots), reload from
  the ammunition the character or vehicle carries (split off the stack,
  spare clips and speed loaders, external sources), unload back onto the
  stack, and fire single shots, bursts, full bursts and suppressive fire.
  Weapons with charges reload to their capacity.
- Devices (commlinks, decks, cyberware, vehicles) show their matrix
  attributes and a matrix condition monitor, and one can be the active
  commlink, which sets matrix initiative. An A.I. can make a device its
  home node (Program Limit 2 when Depth is above the device rating).
- Vehicles and drones have a damage track.

**Rules.** The following are computed:
- Attributes, with improvement stacking and cyberlimbs.
- Essence and essence loss, in creation and career mode (in career mode, loss beyond the minimum burns MAG/RES/DEP karma levels, as in Chummer).
- Initiative, condition monitors and limits.
- Derived pools and armor.
- Skill dice pools.
- Weapon stats: DV with STR, AP, accuracy, recoil, ranges and dice pool.
- Vehicle and drone stats after mods.
- Drain and fading.
- Adept power points.

### Equipment and magic

You can add items from the game data with:
- Rating, quantity and grade choices.
- Availability checked against the creation limit.
- A cost preview.

Supported kinds:
- Gear, with nested gear.
- Cyberware and bioware, with grades, cyberlimbs and subsystems.
- Armor and armor mods.
- Weapons, with accessories and underbarrels.
- Vehicles and drones, with mods and weapon mounts.
- Lifestyles, with lifestyle qualities.
- Custom drugs, priced by their grade.
- Spells (limited, extended, alchemical), adept powers, complex forms, spirits and sprites.
- Metamagics and echoes, mentor spirits with their choices, martial arts and techniques, and critter powers.
- A.I.s: programs and Advanced Programs (creation karma with the free program slots, requirements), Edge maximum equal to Depth, a Core or vehicle track and the home node's Matrix track, limits, matrix initiative and spell defense from the home node.

Click an item to edit its rating, quantity, equipped and wireless state,
custom name, location and notes, add things inside it, or sell it.

The "bonus" of every quality, piece of ware, power and item applies, just
as in Chummer5a. Every bonus type in the game data is handled.

**Custom improvements.** On the Improvements tab (career mode; in
creation, as in Chummer, the tab only shows once a character has custom
improvements), a GM can add one-off modifiers of any type in `improvements.xml`
(Add Improvement), for example +1 Agility or an extra condition monitor
box. They can be edited, deleted, turned on and off, sorted into groups
(with Enable All / Disable All), and given notes. They are saved in
Chummer5a's format (`<custom>`, `<customname>`, `<customgroup>`,
`<improvementgroups>`). The tab also lists every automatic improvement.

Item requirements (`<required>`/`<forbidden>`) are checked.

**Relationships.** The Relationships tab has Chummer's Contacts, Enemies
and Pets & Cohorts sub-tabs. Contacts and enemies have name, location,
archetype, connection, loyalty, the Free/Group/Blackmail/Family flags and
an expandable stat block (type, metatype, gender, age, personal life,
preferred payment, hobbies/vice) with `contacts.xml`'s lists; pets have a
name and a `critters.xml` metatype. Those fields take free text, with the
list behind a chevron inside the field; typing filters the list. Contacts can also be added from a
Chummer contacts XML file (Add from File). **Sort** (in place of
Chummer's "Swap Ordering", which only switched the panel between
left-to-right and top-to-bottom flow) sorts the list once by name,
connection, loyalty or role; the order is saved, and Undo takes it back. Any entry can be linked to
another `.chumrs`, `.chum5` or `.chum5lz` (Attach Character): its name, metatype,
gender, age and mugshot then come from that file, on screen and on
printed sheets, and Open Character opens it in a new tab. The link is
saved as Chummer saves it (`<file>` as picked, `<relative>` from the
program directory); a link made on Windows also works when the linked
file sits next to the character's own save. A missing linked file shows
a warning and nothing else.

To reorder entries, drag a row by its ☰ handle or use the ⏶/⏷ buttons.
The order is saved as the order of the `<contact>` elements, which is
the order Chummer loads them in. The notes button opens a notes dialog
with Chummer's notes colour (Select Colour). The colour is saved as
Chummer saves it (`ColorTranslator.ToHtml`: a colour name such as
`Chocolate` or `#RRGGBB`), the notes text is shown in it, and in dark
themes it is shown the way Chummer's dark mode shows it. A contact's
`<colour>` tints its row, as Chummer paints the contact control with it.

**Character files.** Characters are saved as `.chumrs`: a ZIP container
with a manifest (format version, checksums of every entry), the
character's XML, its mugshots as image files instead of base64 (a
character with a big mugshot is about half the size of its `.chum5`),
the change history (the History panel lists earlier sessions' changes)
and where guided creation was. Saving writes a temporary file and
renames it, so a crash never leaves half a file. A damaged file or one
from a newer chummer-rs fails to open with a message saying so. The
format is specified in [docs/file-format.md](docs/file-format.md).

`.chum5` and `.chum5lz` files open as before. The first Save of one asks:
Save as .chumrs (the default, through Save As; the Chummer5a file is left
untouched) or Keep saving as Chummer5a. Export to Chummer5a (a character's ⋯ menu)
(.chum5) writes a `.chum5` or `.chum5lz` copy at any time without
changing which file the character is; `chummer-cli convert` converts
either way. `.chumrs` files show in the roster and recent lists, open by
drag and drop and from the command line, and work as linked contacts and
in every `chummer-cli` command.

**Compressed saves.** `.chum5lz` files (Chummer's LZMA-compressed saves)
open, save, show in the roster and recent lists, and work as linked
contacts and in every `chummer-cli` command. Save As offers `.chumrs`,
`.chum5` and `.chum5lz`. The file is the `.chum5` XML in the
`.lzma` format with Chummer's default "Balanced" settings (16 MiB
dictionary, lc 3, lp 0, pb 2, end marker). Files saved with any of
Chummer's compression levels open. Files written by Chummer
5.225 open in chummer-rs, and files written by chummer-rs open in
Chummer 5.225.

### More

- **Undo and redo.** Undo (Ctrl+Z) and Redo (Ctrl+Shift+Z or
  Ctrl+Y), at the foot of the sidebar, work on every change to a character, in creation and career
  mode. Their tooltips name the change ("Undo: Raised Pistols to 5 (10
  karma)"). Each open character keeps 100 steps. Typing in one text box
  or dragging one spinner is one step. Undo puts the character back
  exactly as it was, and takes back the karma and nuyen too. This is
  not the Undo button on Karma & Nuyen entries: that one refunds an
  expense by Chummer's rules, and is itself a step you can undo.
  While a text box has the keyboard, Ctrl+Z undoes typing in the box.
- **History.** The History page (sidebar) and the inspector's History
  panel list this session's changes, newest first, with the time
  and the karma or nuyen they cost. Undone changes stay greyed out until
  a new change replaces them.
- **Commands.** Every change, in the GUI and in `chummer-cli apply`, is a
  command that `chummer_core::command::apply` runs. The same command on
  the same character gives the same file on every machine (new GUIDs and
  dates come from the command). This is the base for GM/player sync
  ([docs/online-design.md](docs/online-design.md)).
- **Sourcebook PDFs.**
  - 📖 links on items, skills and data entries open your PDF at the rule's page, in evince, zathura, okular or another viewer.
  - Settings → Sourcebooks can import your Chummer5a links from a Wine or Proton prefix, scan a folder, and detect page offsets with `pdftotext`.
  - A folder scan matches PDFs by title (`&` and "and" are the same), then, with `pdftotext`, by each book's known text. That finds errata, books printed inside another book's PDF (Data Trails' Dissonant Echoes) and files with odd names. Files it can't link are listed with the reason: another edition, errata with no book of its own, a duplicate, or a book Chummer has no data for.
- **Character sheets** (Print in a character's ⋯ menu, Ctrl+P): Chummer's own XSLT sheets, in all six languages, opened in your browser to view or print. Your own sheets (`*.xsl`) go in the `sheets` user folder (the dialog's Open folder button; other languages in a `de-de`, `fr-fr`, ... subfolder) and are listed with the bundled ones; one with a bundled sheet's file name replaces it. A user sheet may import the bundled helper files (`Shadowrun 5 set.xslt` ...) without copying them.
- **Export** to XML, JSON (Chummer's format) and Squad Manager.
- **Custom data:**
  - All of Chummer5a's optional rule packs can be applied through house-rule presets.
  - Your own Chummer5a-style custom data folders go in the `customdata` user folder (Character Settings → Custom data → Open folder) and are merged like the bundled ones.
  - Settings → House rules duplicates and edits presets: build method, budgets, books, karma costs, options and custom data.
  - Share house rules: Export saves a preset as a Chummer settings file (Chummer5a reads it too); Import installs one, and asks before it replaces a different file of the same name.
  - A character whose settings file is not installed shows a warning with an Import button; its budgets use Standard, and its `<settings>` stays as it was until you pick another file with "Change Settings File" (Common tab).
  - Online campaigns carry the settings files their characters use: a player's campaign characters use the GM's presets (listed in Character Settings as "From campaign <name>", read-only, with Duplicate) without importing anything, and the player's own presets of the same name stay untouched. The GM's later changes to a preset reach the players live or by mail.
- **Tools:**
  - A data browser (the Master Index, on Home) that searches every item, quality and spell.
  - Searchable drop-downs: lists with more than 8 entries filter as you type (words in any order); Enter picks the first match.
  - A dice roller (click any skill pool) and an initiative tracker.
  - A character roster (on Home).
- **GM screen** (New Campaign / Open Campaign… in the space switcher): a campaign opens
  as its own tab next to the character tabs (see the
  [Workspace's GM screen](#workspace-layout) for the layout).
  - **Roster** (left): players, NPCs, enemies, critters, spirits and drones, grouped by kind, with player, group or faction, notes and each member's damage. Add characters from files: copied into the campaign, or linked so they stay in their own `.chumrs`, `.chum5` or `.chum5lz`. Add critters with the critter builder, NPCs from a PACKS kit (a karma-build character of the chosen metatype with the kit applied, one or several), or an open character tab. Duplicate makes "Halloweener Ganger 1…4": copies with new GUIDs and numbered names.
  - **Open** a member as a full character tab. The tab edits the same character, with the same undo history; closing it hands it back to the GM screen. Saving the campaign (Ctrl+S on the GM screen or on a member's tab) stores copied characters in the campaign file and saves linked ones to their own files.
  - **Encounters** (middle): initiative order from each sheet's initiative (or a score you type), Roll initiative starts the next combat round, Next pass takes 10 from everyone, Next marks the current combatant as acted. Acted, delay, Seize the Initiative and Blitz (5d6) per combatant (Seize and Blitz spend the character's Edge), −5/−10 for interrupts, and quick combatants without a sheet (name, initiative, dice, their own damage tracks). Ties go to Edge, then Reaction, then Intuition.
  - **Combatant card:** physical (with overflow), stun, matrix and vehicle condition monitors, wound modifier, armor, Edge boxes, and dice pools (defense, damage resistance, composure, judge intentions, the best skills, weapons): click a pool to roll it. Quick damage: "8P AP-2" with an optional soak roll; Physical below the modified armor becomes Stun, extra Stun carries over into Physical, and the boxes are set through commands.
  - **GM awards and overrides:** give or take karma or nuyen with a note (a career ledger entry, shown as "GM gave Ghost 100 karma: great run"), and Add Improvement for a custom improvement the GM allows.
  - **Activity** (right): the campaign's feed of every change to its characters (from the command logs, with undos), awards, damage and dice rolls, and the GM's notes.
  - The format is chummer-rs's own: one `.chummercampaign` file, the same container as a `.chumrs` (a JSON document, each copied character as its own XML entry with its mugshots as images; see [docs/file-format.md](docs/file-format.md#chummercampaign-a-campaign)). Older LZMA-compressed campaign files still open. `chummer-cli campaign new|add|list` makes and reads them.
- **GM tools:**
  - New Critter… (the + menu) builds a critter or NPC from `critters.xml`, as Chummer does. Spirits, sprites and other Force creatures are built at a chosen Force: attributes, skills and powers follow from it. Spirits get their optional powers and Materialization (or Possession or Inhabitation). Critters open in career mode with rules ignored.
  - Special → Add PACKS Kit… applies a kit from `packs.xml` to a character in creation: qualities, attributes, skills, skill groups, knowledge skills, adept powers, martial arts, complex forms, A.I. programs, spells, spirits, lifestyles, armor, weapons, cyberware, bioware, gear, vehicles and karma for nuyen. Attribute and skill levels use creation points first, then karma, within the creation maximums. Chummer 5.226 applies no attributes, skills or powers from a kit.
  - Special → Create PACKS Kit… saves the character's things as a Custom kit in the `kits` user folder (`custom_*_packs.xml`). Custom kits can also be deleted there.
  - Spells & Spirits tab → Create Spell… designs a custom spell (Street Grimoire). Chummer's rules compute its drain value and descriptors. In career mode it costs spell karma.
- **Languages:** English, German, French, Japanese, Portuguese and Chinese data names and sheets.
- **Online campaigns:** a campaign runs on an authority server the GM
  sets up once (a container) and controls from the
  GM screen; each player joins with their own invite link and edits
  their own characters, which save themselves on the server with their
  full history. Every change is logged with its author and can be taken
  back. The GM screen has a campaign chat with dice (`/r 12` counts hits), roll
  requests to players (`/ask`), a character drawer and a party strip.
  Before 1.0 the server and the apps must use the same version of
  chummer-rs; the app warns when they do not. See
  [Online campaigns](#online-campaigns).

### Layout and themes

The main window is the [Workspace layout](#workspace-layout): a top bar
with the menu and one tab per open document, a sidebar with the
document's sections, the page, and an inspector on the right.

Item lists are tree tables, grouped and nested the way Chummer5a's tree
views are: gear, armor, weapons and vehicles under "Selected Gear" (etc.)
and their locations; ware in cyberlimbs; mods and gear in armor;
underbarrel weapons and accessories on weapons; locations, mods by
category, weapon mounts, weapons and gear in vehicles; qualities under
Positive / Negative Qualities; spells by category; metamagics by grade;
critter powers and weaknesses; martial arts and their techniques. The
columns stay aligned at every depth. Click ▸ / ▾ (or press Left / Right
on the selected row) to close or open a node; the window remembers it.
Skills and attributes stay flat tables.

There are two themes, Dark (the default) and Light, with colours from
the chummer-rs logo. The switch at the foot of the sidebar, Settings → Appearance & language and the command
palette switch between them. The choice is saved in `gui.ini` in the
config folder as `workspace=dark` or `workspace=light`; `--theme
dark|light` overrides it. New users pick one in the
[first-start setup](#first-start-setup). The `layout=` and `theme=`
lines of older versions are ignored: a gui.ini that used the removed
Classic layout opens in its saved Workspace theme, or Dark.

For comparison, Chummer5a 5.226 under Wine:
[creation](docs/screenshots/chummer5a-create-common.png),
[career](docs/screenshots/chummer5a-career-common.png).

The fonts (IBM Plex Sans and Plex Mono) are in
`crates/chummer-gui/assets/fonts/` with their SIL Open Font License file
(IBM). The icons are [Phosphor](https://phosphoricons.com) (MIT licence),
through the `egui-phosphor` crate (MIT or Apache-2.0). The app icon is
the chummer-rs logo (`crates/chummer-gui/assets/logo/`, also
`packaging/chummer-rs.svg`).

### Workspace layout

![Workspace, dark, a character in creation](docs/screenshots/workspace-dark-creation.png)
![Workspace, dark, a career character at the table](docs/screenshots/workspace-play-dark.png)

The parts of the window, for characters, campaigns and data:

- **Top bar**: the logo and the space switcher (the library or a
  campaign: new, open, join, save and close campaigns), one tab per open
  document (Home, Settings while open, the campaign, each character with
  its mode), + to open or create, the search field and the sync state (local file saved or not, or an online
  character's sync).
- **Sidebar**: the open document's sections. A character's are grouped
  as Session (career: At the table), Build or Character, Story and
  Records, with the creation-issue counts as badges; Street Gear's
  sub-tabs are entries of their own. Home has the roster and the Master
  Index; the campaign has its roster (see the GM screen below). At the bottom:
  Undo and Redo (the tooltip names the change; online characters keep
  Undo off with the usual explanation), Settings (the Settings page) and
  the dark/light switch. A character's header has a ⋯ menu: Save, Save
  as, Print, Export, Export to Chummer5a, Close.
- **Budget strip**: creation budgets (attributes, special, skills, skill
  groups, knowledge, contacts, karma, nuyen, essence) with bars, or in
  career karma, nuyen, essence, limits, initiative and armor. When the
  window is too narrow for all of them, karma, nuyen and essence stay
  and the others go behind a "+N" button (a dot when one of them is over
  or under budget) that lists them.
- **Attribute radar**: beside the attribute table (above it on a
  narrow page), a spider chart of BOD, AGI, REA, STR, WIL, LOG, INT, CHA
  and Magic, Resonance or Depth. Each axis is scaled to the metatype's
  own maximum, so the outer ring is a regular polygon and the gap to it
  is room left on every axis alike (a troll's 10 Strength and an elf's 6
  the same distance out). The natural values are filled, the augmented
  ones an outline that ware and powers push out past the ring, and while
  a catalog record is picked what they were before, dashed. In creation
  a vertex drags: it snaps to whole values with a little pulse, spends
  attribute points while there are any (special points for Magic and
  the like) else karma, gives back karma first, and one undo takes back
  the drag; hovering it says the values, the maximum and the next
  point's cost. Edge is left out (luck, not a capability). Home's
  Continue cards and the GM screen's member cards show it small, as a
  portrait of the build.

  ![The radar beside a troll's attribute table: augmented Agility and Strength past the ring](docs/screenshots/workspace-radar-troll-dark.png)
  ![Dragging Agility out two points (light)](docs/screenshots/workspace-radar-drag-light.png)
- **Page**: the section (in creation the budget strip carries its hint:
  the guide's step and what is left, or "2 to fix here"). The build,
  story and record pages are the Workspace's own: tables with steppers in
  creation (points and karma), rating pips, pools you can click to roll,
  issue marks on the rows, and in career a "+1 · cost" button on every
  attribute, skill, skill group and knowledge skill, greyed when the
  karma is not there. Attributes & Qualities adds the priorities (the
  grid, during creation), the derived values as cards and the qualities; Skills ends with
  "Other advances" in career (the cheapest attribute raises, initiation,
  new qualities and martial arts). Magic, resonance, critter, A.I. and
  martial arts pages show their summary (tradition and drain, power
  points, stream, initiation with its options and cost) above each
  list, and their editors (the spell picker and quickening, the mentor
  spirit and its choices, foci, adept powers, spirits and sprites,
  metamagics and echoes, martial art techniques) use Workspace buttons,
  check boxes, steppers and tables. Character Info, Game Notes,
  Calendar, Improvements (custom improvements as group headings over
  tables), Relationships (a segmented switch for Contacts, Enemies and
  Pets, icon buttons for link, notes and delete) and Karma & Nuyen (with
  the whole ledger) are restyled the same way, and so is the warning for
  a missing settings file. The dialogs these pages open (the
  metamagic and mentor pickers, Create Spell, Create Improvement, contact notes, Change Priority Selection, the New
  Character wizard and the confirmations) are Workspace cards with their
  own header and close button (Esc closes them), a search field, list
  rows and Workspace buttons.


  Qualities, adept powers, complex forms, spells, an A.I.'s programs,
  martial art styles and critter powers come from the same catalog as
  gear: the section's Add button opens it as a drawer beside the page
  (or under it on a narrow one), which stays where it is. The results
  show what decides each kind (karma and levels; PP, levels and action;
  target, duration and fading; type, range, duration and drain), the
  card asks the choices (a quality's selection and level, a power's
  level, a spell's Limited, Extended and Alchemical Preparation) and
  shows what it costs: karma before → after in the budget strip, and in
  creation the quality karma, free spells or power points against their
  limits; Free is the Add button's switch. Spirits and sprites have a
  card of their own where they are listed: the tradition's five spirits
  (or the sprites), Force, the services as pips to click, Bound, Summon.

  ![Qualities from the catalog beside Attributes & Qualities, light](docs/screenshots/workspace-catalog-qualities-light.png)
  ![A spell picked: its tiles, Limited / Extended / Alchemical, free spells before → after](docs/screenshots/workspace-catalog-spells-dark.png)
  ![The summon card: the tradition's spirits, Force, services as pips, Bound](docs/screenshots/workspace-summon-card-dark.png)
  ![Edit Improvement, Workspace light](docs/screenshots/workspace-dialog-improvement-light.png)
  ![Contact notes](docs/screenshots/workspace-contact-notes-dark.png)
  ![Relationships: Sort](docs/screenshots/workspace-relationships-sort-dark.png)
- **Number steppers**: a small − and + inside the border and a value
  field as wide as the range needs (up to four digits; a longer value
  widens it), so nothing spills out at any value. Drag the value, or
  click it and type (arrow keys step while typing). Used for points,
  karma, ratings, quantities, connection and loyalty, spirit force and
  services, power levels and lifestyle months.
- **Text with presets**: a free-text field with a chevron inside its
  right edge that opens the presets (contact archetype, type, metatype,
  gender, age and the other contact fields, a custom improvement's
  selected value, the PDF viewer command, a new knowledge skill, whose
  type is set from the preset picked). Typing filters the presets, Up,
  Down and Enter pick one, Esc closes the list; any other text is kept.
- **At the table** (career): the condition monitor as box grids (rows of
  the wound threshold, the wound modifier in the last box of a row,
  Physical and Stun side by side, overflow under Physical), damage taken
  by code (6P, 8P AP-2, soaked or not, as on the GM screen) and Edge as
  boxes (filled = available); initiative rolled with its passes; quick
  rolls (Defense, Damage Resistance, Composure, Judge Intentions, the
  best skills with their specialization pool, the weapons); every weapon
  with its stats, rounds as pips, fire modes, Fire and Reload (the item
  pane's ammunition choices); the armor worn, ammunition carried, gear at
  hand (drugs, slap patches and other consumables; Show opens the item),
  the Matrix device (attributes, cold/hot-sim initiative, wireless,
  active commlink, its condition monitor), vehicles with their damage
  track, and the session notes (Game Notes). The inspector has the
  character's dice roller (the last roll's dice, hits and glitch; pool,
  limit, Rule of Six) and its recent rolls. Every block pops out.
- **GM screen** (a campaign): the roster in the sidebar, grouped by kind
  with Physical and Stun bars, a filter, Add (files, critters, PACKS
  NPCs, open characters) and Invite; the encounter board (round and pass,
  Roll initiative, each combatant's score and roll, a menu for acted,
  delay, seize, blitz, interrupt, the score and remove; Next and Next
  pass; add from the roster or by name); the combatant's card (condition
  monitors, Edge, damage, Matrix and vehicle tracks, dice pools and
  weapons to roll, skills, gear, qualities, notes, the campaign entry,
  Open, Add Improvement); the campaign chat on the left (rolls land
  there; `/r` rolls, `/ask` requests to players); a party strip; and a
  drawer on the right with the characters (search, filters, players
  first, NPCs by kind and folder; a click opens a tab). The campaign's
  other pages are tabs beside the Table: Players (invites, Put
  online…), Activity (every change, with Revert) and Notes (the GM
  award and notes). The encounter and the card pop out.
- **Item pages** (Cyberware & Bioware, Gear, Clothing & Armor, Weapons,
  Drugs, Lifestyles, Vehicles & Drones): one item table for every page.
  Each page has its columns (ware: rating, grade, essence, capacity,
  wireless, availability, cost, source; gear: rating, quantity; armor:
  armor value, capacity, equipped; weapons: dice pool, DV, AP, accuracy,
  mode, RC, the ammunition left as a bar in career, equipped and
  wireless, ranges; vehicles: handling, speed, acceleration, body, armor,
  pilot, sensor, seats, slots; lifestyles: base lifestyle, months, roommates). The
  Name column holds the tree (16 px steps, guide lines, a chevron; ← and
  → fold, a folded container says "3 mods"). Groups (locations, types)
  show their count and the sums of essence and cost and a "+" that buys
  into them; an empty location shows a card with Buy…. Numbers are
  right-aligned monospace. A header click sorts (stable, among siblings
  only, groups stay; again for the other way, a third time off); the
  header and the totals line (count, essence left, sums, the purchase
  value) stay put while the rows scroll. Columns that do not fit a
  narrow page go lowest priority first (source, then wireless and
  equipped, availability, capacity, grade, quantity, rating; rating and
  grade then go into the name: "Wired Reflexes 1 Alpha"); the Columns
  button turns any of them on or off, and Group by shows the items by
  Chummer's groups (locations; on the Cyberware page Cyberware and
  Bioware), by category or without groups (remembered per page). A
  hovered or selected row shows its actions (Edit, Remove, or in career
  Sell at a percentage). Every row with actions also has a ⋯ at the end,
  muted until the row is hovered or selected, that opens all of them as
  a menu (Edit, Move to a location, Move out of the item it is in,
  Remove, Sell, the sourcebook); a right-click on the row and Shift+F10
  on the selected row open the same menu, which stays open until a
  click elsewhere or Escape. Drag a row onto another item to put it
  inside, onto a location to move it there, or onto the page's top
  group ("Selected Gear", "Cyberware") to take it out: the same rules
  as buying it there (what the container takes, the free capacity at
  the item's rating, a weapon's free mounts, a cyberlimb's subsystems
  and the ware's `parentdetails`), see `Command::MoveItem`. While a row
  is dragged the rows it can go into are outlined, and the chip under
  the pointer says what a drop does or why it cannot ("Glasses is full
  (2/2 capacity used; Flare Compensation needs 1)"); Escape cancels.
  Ratings and quantities get steppers on that row
  during creation, wireless and equipped are toggle buttons (the
  details under the table offer the same control only when its column
  is folded away), F2 renames,
  Space toggles wireless, + and − change the rating, Del asks before
  removing. Issue marks sit before the name. Every change runs the same
  command as the inspector. The rows are built once per change of the
  character.

  ![Cyberware with the catalog to its right, a record previewed: the budget strip's Nuyen and Essence before → after](docs/screenshots/workspace-inventory-dark.png)
  ![A narrow window: the catalog risen under the inventory, the handle between them, the budget strip's "+3"](docs/screenshots/workspace-inventory-stacked-dark.png)
  ![Adding into the selected glasses (the catalog to the right): the Target, what does not fit dimmed with the reason, the details docked under the table](docs/screenshots/workspace-inventory-target-dark.png)
  ![The item table in career: the selected glasses, the catalog folded into its strip, the ⋯ on every row](docs/screenshots/workspace-inventory-table-dark.png)
  ![A row's menu in career: Sell, Remove without refund](docs/screenshots/workspace-inventory-menu-dark.png)
  ![Dragging a catalog record onto the glasses: the targets outlined, the chip says why the drop cannot go there](docs/screenshots/workspace-inventory-drag-dark.png)
  ![Weapons: dice pool, damage, ammunition and the equipped toggles](docs/screenshots/workspace-inventory-weapons-dark.png)
  ![Light: full glasses as the target (2/2 capacity), what does not fit dimmed with the reason](docs/screenshots/workspace-inventory-light.png)
- **Catalog beside the inventory**: the catalog's strip (down the
  right of the page, or across its bottom when the page is narrow) opens
  the game data next to the inventory, and the inventory stays where it
  is: the catalog slides out to its right, or rises under it with a
  handle to drag; its rows never move, only its far edge gives way. The
  catalog's » (or ⌄) and Esc fold it back into the strip.
  The catalog has the search with the kind (All, Cyber, Bio), the active
  filters as chips with × and every filter behind Filters (category with
  counts, grade, the rating the table shows, what fits the build:
  availability within the creation limit, essence, affordable,
  requirements met; legality, books), and the results in the same table
  (the header sorts): rating, the kind's own columns as room allows,
  essence, availability, cost. A record the character has says
  "Installed R2"; one that cannot be added is dimmed with the reason in
  amber. ↑ ↓ move, Enter adds and hands the keys to the inventory (where
  the new row is), Shift+Enter adds and stays, Tab switches between the
  catalog and the inventory. A record can also be dragged from the
  results onto an inventory row or a location: it is bought into that
  place, the same as Add. The budget strip shows essence and nuyen
  before → after for the selected record (they are not repeated on the
  page; an eye in the strip says which record on hover), and the
  purchase card the record: rating, grade, quantity, and a preview made
  by applying the purchase to a copy of the character: cost,
  availability against the limit, short of nuyen (by how much), and
  initiative, attributes, armor, limits and condition monitor
  where they change; the dice pools it changes ("Pistols 5 → 7": Defense,
  Damage Resistance, Composure, Judge Intentions, Memory, Lift/Carry,
  astral and Matrix initiative, the active skills with their
  specialization pool, and each weapon's dice pool, DV, AP and accuracy;
  a new weapon shows its values); the checks (requirements,
  availability, money); "Add" (or "Add to Hermes Ikon"), which runs the
  same command as the dialog (career mode pays for it), with the same
  question for bonus selections; and a comparison of up to three records
  (essence, initiative, cost). Below 1180 px of window the inspector
  folds into a strip under the selected row (rating, grade,
  availability, the source, Add).
  What was bought shows in the inventory at once: the latest with a teal
  bar, an "Added" chip and an inline Undo (the normal undo while it is
  the latest change, else a Remove of that item, as its tooltip says;
  online characters keep Undo off and Remove works), earlier ones this
  visit with the bar; the inventory's head counts them ("2 added on this
  page") with Undo all. Nothing grows under the table.
  Selecting an inventory row that takes other items makes the catalog
  add into it at once and sell what it takes (`items::place::accepts`,
  the same list the inspector's "Add …" offers): an accent outline and a
  "Target" chip on its row, an "Adding into Ford Americar" bar over the
  results with its capacity ("3/11 capacity"), Change and ×, and under
  it a switch between the kinds it takes: a vehicle Mods, Weapon mounts
  and Gear; a weapon mount Weapons; a weapon Accessories and, with an
  under-barrel slot, Underbarrel weapons; armor Armor mods and Gear;
  ware its subsystems (Cyberware or Bioware) and the gear it allows
  (`allowgear`: a commlink implant takes commlinks, cybereyes sensors);
  a commlink, a deck or other gear container Plugins. It opens on the
  most natural kind (mods, accessories, armor mods, the ware's
  subsystems), or on the kind last chosen for that type of item this
  session, with the categories the item takes as the category filter;
  the filters, columns and preview are the chosen kind's, and Add (or a
  drop) is the same `AddItem` with the item as the parent. × in the
  catalog's bar goes back to the top level and the page's own kinds
  (Cyberware, Vehicles…). With the catalog closed, the details' head
  offers what the selected item takes ("+ Gear (plugin)…"), each
  opening the catalog adding into it. A row that takes nothing keeps the catalog at
  the top level, on the page's kinds. A selected record that does not go
  into the target is refused with the reason in the bar (Add does not
  fall back to the top level). What does not go into the target is
  listed last, dimmed, with the reason: the purchase rules of
  `items::place` (the container's `addoncategory` or `allowgear` list,
  ware subsystems and `requireparent`, `parentdetails`, free mounts,
  free capacity at the rating shown). A location group's "+" adds into
  that location.

  ![A vehicle selected: the catalog adds into it, on Weapon mounts (beside Mods and Gear); a mod bought onto it shows in the inventory](docs/screenshots/workspace-add-into-vehicle-dark.png)
  ![A commlink implant selected on the Cyberware page: the catalog sells the commlinks it takes](docs/screenshots/workspace-add-into-cyberware-dark.png)
- **Inspector**: creation issues with Finish creation, the selected
  item in the Workspace style (rating, quantity, equipped and wireless,
  custom name, location, cost, availability, essence, capacity,
  ammunition, matrix and vehicle panels, notes, contents with their
  "Add …" commands, which open the catalog adding into the item on that
  kind (weapon mounts included), Sell or Delete), the selected attribute (range, what modifies it, the
  skills and limits that use it, the raise button), skill (pool,
  specializations, rule) or skill group, in career Karma & Nuyen (karma
  and nuyen, career karma and reputation, Add karma or nuyen, and the
  latest ledger entries filtered All / Karma / Nuyen with Undo on the
  entries that can be undone; not shown on the Karma & Nuyen page), the
  Karma Summary (creation, spent / available) or Stats and Spell Defense
  (career), and this session's history. In windows narrower than
  1180px the inspector starts hidden (it shows when an item or stat is
  picked, at the table and in creation); the page header's side-panel
  button shows or hides it.
- **Home**: Continue cards for the recent characters (mode, karma or
  build method, when the file changed), every character of the roster
  folders with a filter and a status filter, the tools (Master Index,
  sourcebooks, dice roller, initiative tracker), the rulesets (character
  settings), and on the right the campaigns: the open one (GM screen),
  the joined ones with their sync state (online, offline,
  pending and refused changes), their characters, Sync now, the invite
  link and Leave; a field for an invite link (opens Join Campaign with
  it); and the campaigns' recent activity.
- **Command palette** (Ctrl+K or the search field): menu actions, the
  document's sections, the character's items, the open documents and
  every game-data record (opens in the Master Index), and in career the
  advances: "Raise Pistols 6 → 7", new specializations, with the karma
  cost (greyed when not affordable). Arrow keys select, Enter runs; the
  line under the list says what it will do ("Pistols 7 · karma 14 →
  0").
- **Pop-out windows**: the button in a panel's header (page, inspector
  section, every block of At the table and the GM screen, dice roller,
  initiative tracker) moves it into its own window; "Dock back" or
  closing the window puts it back. Dialogs opened from a popped-out
  panel (confirmations, the selection dialog, the editors, pickers,
  menus) show in its window; the inline catalog shows wherever its page
  is. Each kind of window opens where it was last and as big (kept
  between sessions), and the panels that were out when the app closed
  come back out when their character or campaign opens again (the dice
  roller and initiative tracker at once). On Wayland the system places
  windows (only the size is kept); on X11, Windows and macOS a new
  window opens next to the main window.

![Command palette](docs/screenshots/workspace-palette.png)
![At the table, light](docs/screenshots/workspace-play-light.png)
![The recent rolls in their own window](docs/screenshots/workspace-play-popout.png)
![A confirmation inside a popped-out Weapons page](docs/screenshots/workspace-popout-dialog.png)
![The catalog's preview with the dice pools a Muscle Toner changes, beside the inventory](docs/screenshots/workspace-catalog-pools.png)
![The GM screen with an encounter, dark](docs/screenshots/workspace-gm-dark.png)
![The GM screen, light](docs/screenshots/workspace-gm-light.png)
![Workspace, light, Skills during creation](docs/screenshots/workspace-light-creation.png)
![Workspace, dark, Attributes & Qualities during creation](docs/screenshots/workspace-build-dark.png)
![Workspace, light, Skills during creation, a skill in the inspector](docs/screenshots/workspace-build-light.png)
![Workspace, career, Skills with the +1 buttons and the ledger](docs/screenshots/workspace-career-skills.png)
![Workspace, career, knowledge skills and other advances](docs/screenshots/workspace-career-advances.png)
![Workspace, light, career attributes, Agility in the inspector](docs/screenshots/workspace-career-light.png)
![Workspace, the palette offering advances](docs/screenshots/workspace-career-palette.png)
![Home, dark](docs/screenshots/workspace-home-dark.png)
![Steppers at 1, 12 and 128, dark](docs/screenshots/workspace-stepper-dark.png)
![Steppers at 1, 12 and 128, light](docs/screenshots/workspace-stepper-light.png)
![A contact's archetype: the presets opened with the chevron, and filtered by typing, dark](docs/screenshots/workspace-preset-input-dark.png)
![The same, light](docs/screenshots/workspace-preset-input-light.png)
![Relationships, dark](docs/screenshots/workspace-relationships-dark.png)
![Relationships, light](docs/screenshots/workspace-relationships-light.png)
![Spells & Spirits with the spirits editor, dark](docs/screenshots/workspace-magic-dark.png)
![Spells & Spirits with the spirits editor, light](docs/screenshots/workspace-magic-light.png)
![Improvements with a custom improvement, dark](docs/screenshots/workspace-improvements-dark.png)
![Improvements with a custom improvement, light](docs/screenshots/workspace-improvements-light.png)
![Home, light](docs/screenshots/workspace-home-light.png)

### Command line

Every command reads `.chumrs`, `.chum5` and `.chum5lz` characters, and
writes the format the output file's extension names.

```bash
chummer-cli info character.chum5          # sheet summary
chummer-cli skills character.chum5        # skills with dice pools
chummer-cli items character.chum5         # everything the character owns
chummer-cli check ~/characters/           # load and verify many files
chummer-cli new out.chum5 --metatype Elf --priorities BACDE --talent Magician --skills Spellcasting,Summoning
chummer-cli sheet character.chum5 -o sheet.html [--sheet NAME] [--lang de-de]
chummer-cli export character.chum5 JSON -o character.json
chummer-cli roster ~/characters/
chummer-cli search "ares" gear
chummer-cli settings list | export "House rules" -o house.xml | import house.xml
chummer-cli sources import-wine | scan <dir> | detect | open SR5 143
chummer-cli hash character.chum5          # state hash (BLAKE3 of the saved XML)
chummer-cli commands                      # every command as JSON, for scripts
chummer-cli apply character.chum5 log.json -o out.chum5   # run commands
chummer-cli convert ghost.chum5 ghost.chumrs   # or .chumrs -> .chum5 / .chum5lz
chummer-cli campaign new seattle.chummercampaign "Seattle Nights"
chummer-cli campaign add seattle.chummercampaign ghost.chum5 --player Anna [--link]
chummer-cli campaign add seattle.chummercampaign ganger.chum5 --kind Enemy --copies 4 --group Halloweeners
chummer-cli campaign list seattle.chummercampaign
```

`apply` reads a JSON array of commands (as `chummer-cli commands`
prints them) or of envelopes (command, seed, time, author). It prints
what each command did and the final version and hash.

Settings are stored in the config folder; `chummer-cli folders` prints
every folder (see [Where your files live](#where-your-files-live)).

### Where your files live

The program and its game data are read-only: nothing in the
installation folder (or inside `chummer-rs.app`) needs editing. Your own
files go in per-user folders, in the place each system expects:

| Folder | Linux | macOS | Windows |
|---|---|---|---|
| User data (root) | `~/.local/share/chummer-rs` | `~/Library/Application Support/chummer-rs` | `%APPDATA%\chummer-rs` |
| `customdata/`: custom data folders | `~/.local/share/chummer-rs/customdata` | `…/Application Support/chummer-rs/customdata` | `%APPDATA%\chummer-rs\customdata` |
| `sheets/`: your XSLT character sheets | `~/.local/share/chummer-rs/sheets` | `…/Application Support/chummer-rs/sheets` | `%APPDATA%\chummer-rs\sheets` |
| `kits/`: PACKS kits | `~/.local/share/chummer-rs/kits` | `…/Application Support/chummer-rs/kits` | `%APPDATA%\chummer-rs\kits` |
| `settings/`: character settings (rulesets) | `~/.config/chummer-rs/settings` | `…/Application Support/chummer-rs/settings` | `%APPDATA%\chummer-rs\settings` |
| `gui.ini`, `guide.ini`, `sourcebooks.xml`, `online.json`, `node.key`, `campaigns/` | `~/.config/chummer-rs` | `…/Application Support/chummer-rs` | `%APPDATA%\chummer-rs` |
| `app.ron` (window state, recent files) | `~/.local/share/chummer-rs` | `…/Application Support/chummer-rs` | `%APPDATA%\chummer-rs` |
| `backups/`, `crashes/`, `recovery/`, `sessions/` | `~/.local/share/chummer-rs` | `…/Application Support/chummer-rs` | `%LOCALAPPDATA%\chummer-rs` |

- `XDG_DATA_HOME` (data, backups, crash logs) and `XDG_CONFIG_HOME`
  (config) move them on every system when set to an absolute path.
- The folders are made at the first start, each with a `README.txt`
  saying what goes there.
- Settings → Files & backups lists every folder with Open and Copy path;
  Settings → About & help → Show crash logs opens `crashes/`; the Print dialog and Settings → House rules → Custom
  data have an Open folder button; the first-start setup's last page
  says where the root is.
- `./install.sh` puts the game data in `~/.local/share/chummer-rs/resources`;
  that one folder belongs to the program and is replaced on update.
- Moving from 0.4: on macOS and Windows, files that older versions kept
  in `~/.local/share/chummer-rs` and `~/.config/chummer-rs` are moved to
  the new folders once at start (a file already at the new place is
  kept; the old folder gets a `MOVED.txt`). On every system the old
  `packs/` folder becomes `kits/`. Each move is listed in
  `migration.log` in the user data root.

![Settings → Files & backups, dark](docs/screenshots/preferences-folders-dark.png)

### First-start setup

The very first start (no `gui.ini` yet) opens a short setup. Every step
can be skipped, and Settings → About & help → Run the first-start setup again…
opens it again. Choices apply at once, so the dialog takes on the
picked theme:

1. Language, from the language files. A language other than English
   shows a notice that chummer-rs's own texts are only partly
   translated (Chummer's data names and sheets are translated).
2. Theme: Dark or Light.
3. Sourcebooks: import the PDF links from a Chummer5a Wine or Proton
   prefix, or scan a folder (in the background, with progress).
4. Online name for campaigns (optional).
5. Updates: `check_updates=true` in gui.ini, read by the updater.
6. Shortcuts: New Character, Open, Join Campaign.

Starting with `--theme` skips the setup;
`setup_done=false` in gui.ini asks for it again.

![Setup: language, with the translation notice](docs/screenshots/setup-language-dark.png)
![Setup: theme](docs/screenshots/setup-theme-dark.png)

More steps: [sourcebooks](docs/screenshots/setup-sources-dark.png),
[online name](docs/screenshots/setup-online-dark.png),
[updates](docs/screenshots/setup-updates-dark.png),
[finish](docs/screenshots/setup-finish-dark.png).

Switching Settings → Appearance & language → Language to a language other than English shows the
same translation notice in a corner of the window; once dismissed it
stays away for that language (`translation_notice_seen=` in gui.ini).

![Translation notice](docs/screenshots/translation-notice-dark.png)

### Crash recovery, autosave and backups

Everything here is written by background threads, under
`~/.local/share/chummer-rs/` (macOS: `~/Library/Application Support/chummer-rs/`,
Windows: `%LOCALAPPDATA%\chummer-rs\`; `$XDG_DATA_HOME/chummer-rs` when set):

- **Autosave.** Every 2 minutes, and whenever the window loses focus,
  each character with unsaved changes is copied to
  `recovery/<process id>/`. The copy never goes over your file. It is
  deleted when you save or close the character, and at a normal exit.
- **Crash log.** If chummer-rs panics, it writes
  `crashes/crash-<time>-<pid>.log` (message, backtrace, version,
  operating system, the last actions) and copies every unsaved
  character to the recovery folder once more before it exits.
- **Next start.** When the last run did not exit normally and left
  copies or a crash log, a dialog "chummer-rs closed unexpectedly"
  lists the recovered characters: reopen the ticked ones (they open as
  unsaved changes to their original file), discard them, or decide
  later. It also opens the crash log folder and copies the report for a
  bug report.
- **Backups.** Saving over an existing file first keeps the previous
  version in `backups/<file>-<hash>/`, the newest 5 per file. Settings →
  Files & backups → Restore a backup… lists them by file and opens one as a modified copy
  of the file (save to replace it).

Settings → Files & backups sets the autosave interval (`autosave_minutes=2`,
0 turns the timer off; focus loss still saves), the backups per file
(`backup_count=5`, 0 keeps none) and opens the
recovery and backups folders. Two windows at once each have their own
recovery folder.

![Recovery dialog after a crash](docs/screenshots/recovery-dialog-dark.png)
![Restore a backup…](docs/screenshots/restore-backup-dark.png)

## Online campaigns

A campaign goes online on an **authority server**: the GM runs one (a
container, set up once, see [docs/authority-server.md](docs/authority-server.md),
or the server built into the app for a local game) and does everything
else from the app. Every change to every character is saved on the
server at once, with its full history: nothing to remember to save, and
any change can be taken back. There are no accounts: each installation
has a device key (`node.key` in the config folder), which the server
checks on every connection.

> Before 1.0, the server and the apps must run the same version of
> chummer-rs. If they differ, the app says whose is older ("Your
> chummer-rs is older than the campaign's server … Update chummer-rs.").

**The GM puts a campaign online**

1. Once: **Settings → Online → Your servers**: the server's
   address and its setup key → **Add server**.
2. **The space switcher → New Campaign**: a name and the server (picked already) →
   **Create**. The campaign is made on the server and saved in your
   Campaigns folder; the file names the server and connects when
   opened. Add the characters on the GM screen.
3. A campaign made "Only on this computer" (or an older file) goes
   online with **Put online…** under its name on the GM screen.
4. **New invite…** asks for the player's name ("Anna"), optionally a
   character to give them when they join, and how long an unused link
   works. **Create link** makes a link (`https://<server>/join/…`) for
   that one player. The first device that joins with it claims it.
5. The list shows every invite: not used yet, joined from which device,
   online or last seen, the characters the player has. Per row: **Copy
   link**, **New link** (for a new device: the old link and device stop
   working), **Revoke** (cut the player off at once) and **Remove**;
   each asks first. Characters you keep (NPCs, critters) are never sent
   to players.
6. Edit characters as usual; the players see your changes as they
   happen, and you see theirs (the Activity tab, a character's History).
   **Revert** takes one change back (later changes are applied again on
   top); **Back to this** in History sets a character to how it was
   after any change, even long ago. Both are new changes, so nothing is
   ever lost.

**The GM screen**

![GM screen: chat on the left, the party, the encounter and the card in the middle, the character drawer on the right](docs/screenshots/workspace-gm-chat-dark.png)

- **Chat** (left): messages and every roll at the table land here. Type
  to talk; commands start with `/`. While you type one, coloured blocks
  over the field show its arguments, what the current one means, what
  may go there and what Enter will do. **Tab** takes a suggestion; a
  click on a block changes or adds it. The arguments go in any order:
  - `/r 12` or `/r 12 +2 l4 edge`: a Shadowrun pool: hits on 5+,
    glitches, the limit, Edge's Rule of Six;
  - `/r 2d6 + 3`, `/r 2d20kh1`, `/r d100`: dice with a number, or dice
    that are not d6, add up;
  - `/r Pistols +2 t3 "in the dark"`: anything the character's sheet
    works out: skills, attributes, weapons, defense, drain, matrix and
    vehicle tests. A player's own character rolls; the GM's roll is for
    the selected one, or for the names given: `/r Pistols @Nick @Ganger`,
    `@everyone`;
  - `/r initiative`: goes into the encounter; `/r soak 8P -4`: the card
    offers the damage left with **Apply**;
  - `t3`: a threshold: the card says SUCCESS with the net hits, FAILED,
    or CRITICAL SUCCESS at 4 or more net hits (a critical glitch fails);
  - `/ask @Munin Perception t2` (GM): asks the player for a roll; a
    character no player has rolls at once;
  - `/w @Anna text`, `/gm text`, `/me text`, `/clear`;
  - `/help` or the **?** button: every command with its arguments, and
    examples to click. ↑ brings back what you sent.

  The chip next to the field says who gets what you send: "To
  everyone", "To the GM", or chosen players ("To Anna"). A roll request
  goes only to the players asked: they get a card with **Roll** (for
  everyone) and an eye button (for the GM: only the GM sees the
  result); the GM's card fills in with
  each answer. When an NPC attacks (a weapon's Roll on the card), the
  chat offers to ask the players for a Defense roll.
- **Party** (top): each player character's Physical and Stun, Edge, its
  last roll and whether its player is online.
- **Encounter** and **card** (middle): initiative, damage, dice pools,
  weapons, as before.
- **Drawer** (right): the characters (search, a filter button: players,
  NPCs, in combat, hurt; player characters first, then NPCs by kind
  and by folder, the member's *Group*); a click opens the character as
  a tab (a cloud and "Live" on the tab mark one that lives on the
  server), right click for the card, the encounter, Rename.
- **Spaces.** The switcher at the top left picks the library or a
  campaign; the tabs beside it are that space's. A campaign you run
  has the pages **Table** (this screen), **Players** (the server,
  invites, who sees rolls), **Activity** (every change, with Revert)
  and **Notes** (GM award and notes), then its characters' tabs. A
  campaign you joined has its overview and your characters. Ctrl+1–9
  picks a tab; the mouse's back and forward buttons (Alt+←/→) go back
  and forward through where you were.

**A player joins**

1. The space switcher → **Join Campaign…** and paste the link. Enter the name the GM
   sees.
2. The campaign shows under **Campaigns** on Home with its state
   (online or offline), the name the GM gave your invite, and changes
   not saved on the server yet. Your characters appear there when the
   GM gives them to you. If the server refuses the link, the reason
   shows there (used on another device, revoked, expired, replaced).
3. Your character saves itself. **Undo my last change** (History) takes
   back your last change on the server; **Back to this** goes back
   further. The Play screen's **Campaign chat** has the table's chat,
   rolls and the GM's roll requests (with Roll buttons).

Changes made while offline wait on your computer and are sent when the
server can be reached again.

**Settings.** Settings → Online: your name, your servers, and
trusted certificates for servers with a self-signed certificate. They
are stored in `online.json` in the config folder.

**Testing on one machine.** `scripts/try-online.sh` starts a server, a
GM app and a player app with profiles of their own and says what to
click.

## Troubleshooting

### "chummer-rs closed unexpectedly"

The next start offers the characters that were not saved (see
[Crash recovery](#crash-recovery-autosave-and-backups)). Please attach
the crash log ("Copy the report" in the dialog, or the newest file in
the crash logs folder: Settings → About & help → Show crash logs) to a bug report. Debug builds can
try the recovery with `CHUMMER_CRASH_AFTER=<seconds>`, which panics in a
frame after that many seconds.

### "chummer-rs is not responding"

The desktop shows this when the window does not answer for a few
seconds. Saving, opening, printing, file dialogs, going online and
campaign saves run on their own threads (the status bar shows
a spinner and what is running), and the online sync no longer
compresses characters while it holds the campaign's state.

On Wayland (Hyprland and others) a window on a workspace you are not
looking at gets no frame callbacks from the compositor; with vsync on, a
repaint there blocked the app until the window was shown again, and the
compositor offered to terminate it. chummer-rs therefore runs without
vsync and paces its own frames at about 60 per second (`CHUMMER_VSYNC=1`
turns vsync back on). If the window still stalls, start chummer-rs from a terminal with frame timing on:

```bash
CHUMMER_TRACE_FRAMES=1 chummer-rs 2>trace.log
```

Every frame slower than 50 ms (`CHUMMER_TRACE_SLOW_MS` sets another
threshold, e.g. 10) is then written to stderr with the phases
that ran in it (sheet recompute, issues, catalog preview, palette index,
page drawing, online refresh and so on), time spent painting outside the
frame, waits for the online locks, long holds of those locks by network
tasks, and slow background jobs:

```
[trace    93.208] slow frame #240: update 93.5 ms (worst so far 93.5 ms)
    workspace layout: 93.5 ms
      character page: 93.4 ms
        At the table: 93.2 ms
          Weapons: 79.7 ms
[trace] background job save:3 took 1333.6 ms
[trace   167.842] held the authority lock 34.4 ms (thread chummer-net)
```

Attach the log to a bug report. Without the variable nothing is timed.

## How it is checked

The 34 test characters from Chummer5a's own test suite are oracles. Chummer
wrote values into them that the tests recompute and compare. Most of the
remaining differences come from game data that changed after those files
were saved (they date from Chummer 5.18x-5.202).

| Oracle | Result |
|---|---|
| Attribute totals and essence | 475 / 475 |
| Bonuses replayed into improvements | 653 / 656 |
| Items rebuilt from game data | ~2,300 of ~3,100 saved items |
| Nuyen left after creation | 8 / 27; all 27 with the old 5.202 lifestyle price formula |
| Karma left after creation | 17 / 27; 26 / 27 with the house rules the fixtures were made with |
| Character sheets rendered | every fixture × every sheet × 6 languages |

The items row breaks down by kind:

| Kind | Rebuilt / saved |
|---|---|
| Gear | 1236 / 1513 |
| Cyberware | 139 / 296 |
| Weapons | 67 / 163 |
| Accessories | 140 / 147 |
| Spells | 100 / 101 |
| Qualities | 291 / 379 |

Files written by chummer-rs were also opened in a real Chummer5a 5.226,
built from source and run under Wine. They load without warnings and with
the same budgets ([docs/interop.md](docs/interop.md)).

```bash
cargo test --workspace
```

Beyond the oracles: fuzzed and mutated character, `.chum5lz`, `.chumrs`, campaign
and settings files; random command sequences (determinism, round trips,
undo/redo); a headless run of the GUI over every fixture and
page; randomised sync with a lossy, reordering network and crashes; and
an authority server end to end over real WebSockets (claims, invites,
edits both ways, chat, roll requests, history, restarts). A
performance suite (`scripts/perf.sh`, run nightly by the "Performance"
workflow) times loading, edits, saves, printing, sync and GUI frames
against budgets and the previous run. See
[docs/testing.md](docs/testing.md).

## Not done yet

- The `.chumrs` and `.chummercampaign` formats may still change before
  1.0 (no upgrade steps exist yet; the upgrade mechanism is in place).
  A `.chumrs` does not hold an online character's campaign link: saving
  one writes an offline copy.
- Still on the UI thread, though short: opening a campaign file
  (~0.4 s for four big characters), a joined campaign's local copies at
  start (~0.2 s per big character), the first frame of the Play page
  with many weapons (~0.1 s). Compressing a character for the online
  sync (LZMA, ~2 s for one with big mugshots) runs on network and
  background threads, but costs that CPU on every change that is saved.
- Places where chummer-rs copies (or fixes) what looks like a Chummer5a
  bug are listed, with rules references, in
  [docs/likely-bugs.md](docs/likely-bugs.md). Every place where
  chummer-rs knowingly differs from Chummer5a (bug fixes, extra
  features, omissions, file differences) is in
  [docs/deviations.md](docs/deviations.md).
- Hero Lab import, ChummerHub and plugins.
- Autosave and recovery cover characters, not campaign files (a
  campaign's members are saved with the campaign); online characters
  are kept by the GM. A crash outside a frame (in the window system
  layer) recovers the copies taken up to 3 seconds before it. Backups
  are kept for character saves only. The setup and the translation
  notice are new texts, so they stay in English in other languages.
- Releases: the Windows installer and programs are not code-signed and the
  macOS app is not notarised; `SHA256SUMS` is not signed, so the updater
  checks downloads for damage only (see `update.rs`). Linux on arm64 and
  Windows on arm64 have no packages yet (the updater links to the
  release page there).
- Online campaigns:
  - Revert (one change) reaches back over the last 256 changes of a
    character; Back to this (any version) over its whole history. Undo
    on an online character takes back your own last change.
  - One GM device per campaign at a time is the tested case; every
    admin of a server is GM of all its campaigns. There is no sign-in
    with an identity provider (OIDC) yet: devices are their keys.
  - Campaigns from before the authority servers (relay era) cannot be
    put online with their old links; put the campaign online again and
    send new invites.
  - Typing in an online character's text box sends each keystroke as a
    change (the feed shows a burst as one line, and Revert takes the
    burst back together).
  - Players see only their own characters' activity.
  - Shared settings files do not bring their custom data folders: a
    player whose GM's preset enables custom data they lack sees which
    folders are missing and has to get them from the GM.
  - Dice rolls (see [docs/online-design.md](docs/online-design.md),
    "Dice rolls"):
    - Not sent to the table: the Dice Roller window (not tied
      to a character) and the GM's soak rolls from the GM
      screen's damage entry.
    - The GM's rolls made on a member's own tab follow the "Show my
      rolls to players" setting; there is no per-roll "Roll for
      everyone" chip there.
    - A co-GM's rolls are logged as hidden and never shown to players.
    - Rolling does not mark the campaign unsaved. A campaign that was
      never hosted loses its rolls on close unless it is saved; a hosted
      one also keeps them in the authority's file.
    - The roll settings are part of the campaign file: a change not
      saved is gone on reopen.
    - Players' rolls are made on their own machines; there is no
      anti-cheat beyond checking that the dice fit the roll.
    - The player's Campaign chat panel has no GUI test of its own (the
      GM's chat and the sync under both are tested).
  - The authority file keeps a compressed copy of each character plus
    the state 256 changes back, and the history a snapshot every 100
    changes, so characters with large mugshots make them large.
  - Until an invite is claimed, its link works for whoever uses it
    first. Invites are for players only.
- Some career-mode details:
  - Enchantments, rituals and enhancements learned at a grade.
  - Binding stacked foci (undo of a stacked focus binding works).
  - The Living Persona's matrix bonuses.
- PDF export needs a browser's Print to PDF; no converter is bundled.
- Settings files:
  - "Change Settings File" in creation mode only offers presets with the same build method. Chummer re-runs metatype and priority selection to switch build methods.
  - Chummer also finds a missing settings file by its `<settingshashcode>`; chummer-rs does not compute that hash.
- PACKS kits:
  - Create PACKS Kit does not write skills (Chummer 5.226 does not either).
  - "Select Martial Art" entries in kits are skipped.
  - Chummer reads custom kits from its own `packs` folder. To use a kit in both programs, copy the file.
- Custom data folders added to the `customdata` user folder are found at
  the next start (no rescan while running). An `./install.sh` install
  made by an older install.sh is not updated in place (the updater links the
  release page); run the new `./install.sh` once, which keeps your
  files.
- Tree differences from Chummer5a: multi-level qualities are one row per
  level, not one merged node; the one gear item whose data says
  `startcollapsed` starts open; vehicle mods are always grouped by
  category (Chummer's default; the option to turn it off is not read);
  Chummer's "Initiate Grade" nodes are plain "Grade N" groups.
- Relationships:
  - Chummer has no editor for a contact's `<colour>`; chummer-rs shows
    it but cannot change it either.
  - Locations and items have no notes colour editor.
- About 290 UI labels have no Chummer translation string and stay English.
- Undo/redo and the history are for the open session only. They are not
  saved; closing the character clears them. History descriptions are in
  English.
- GM screen: damage to vehicles and drones is set by clicking their
  boxes (no vehicle soak); quick combatants soak nothing; the feed's
  texts are in English; matrix initiative and astral initiative are not
  offered in the encounter (the sheet's physical initiative is used).
- Creation issues not checked yet: metagenic quality balance, the
  Prototype Transhuman bioware limit, vehicle and drone mod slots, cyberware
  grades whose requirements are not met, and Friends in High Places
  contact limits. A missing technomancer stream is only a warning,
  because there is no stream picker yet.
- Change Priority Selection keeps the build method (Chummer can also
  switch from karma to priorities there), and does not re-create a
  critter metatype's powers, natural weapons and skills.
- Workspace layout: the design's
  training time and "Saving for" goals are not there. The catalog's
  table shows essence, cost and availability from the data at the chosen
  rating and grade (the inspector's preview is exact). Item pages: the
  weapon ranges and vehicle seats are columns that a narrow page hides
  first (turn them on with Columns). Drag and drop moves items into
  other items and locations but does not reorder them, and a vehicle's
  own locations and mod categories are no drop targets. Home's recent
  activity lists joined campaigns only (the GM's own feed is on the GM
  screen). Pop-outs: on Wayland the system places the windows (only
  their size is kept); with an item page popped out, the catalog's
  record and preview stay in the main window's inspector (pop out its
  Item panel too); the app's own windows (Character Settings, Export,
  Character Sheet, Sourcebooks, the New Character wizard) open in the
  main window. At the table: rolls and the rolled initiative are
  kept for the session only; gear at hand is listed, not used up (career
  mode has no quantity change); the design's situational modifiers, Edge
  actions (Push the Limit, Second Chance) and "Share to GM" are not there
  because the app has no such rules or messages. GM screen: the design's
  scene notes and activity filters are left out.
- Custom improvements: no drag and drop between groups (use the 📁 menu,
  a folder icon in the Workspace),
  and disabling one only switches its modifiers and the special attribute
  and tab flags; objects it created (a free spell, say) stay until it is
  deleted.

## Layout

| Path | Contents |
|---|---|
| `crates/chummer-core` | Engine, with no UI dependencies |
| `xml.rs` | Owned XML tree; files round-trip losslessly |
| `data.rs`, `custom_data/` | Game data and custom data merge (`XmlManager`) |
| `lang.rs`, `settings.rs`, `sources.rs` | Translations, house rules, sourcebook PDFs |
| `expr.rs` | Data-file expressions (`EvaluateInvariantXPath`) |
| `improvement.rs`, `bonus/` | Improvements and the bonus processor (`ImprovementManager`) |
| `character.rs`, `attributes.rs`, `skills.rs`, `calc.rs` | The character and its rules math |
| `items/` | One module per item kind: build, add, cost, edit |
| `chargen.rs`, `career/`, `essence_loss.rs` | Creation, career ledger, essence loss |
| `command.rs`, `command/` | Commands: the one way a character changes; sessions with undo/redo and the log |
| `gm/` | Critters, PACKS kits, custom spells |
| `campaign.rs`, `campaign/` | Local campaigns: members, encounters (initiative, damage), the activity feed, the `.chummercampaign` file |
| `print.rs`, `export.rs`, `roster.rs`, `calendar.rs` | Sheets, export, roster, calendar |
| `tree.rs` | Item lists as Chummer's trees (root nodes, locations, nesting) |
| `crates/chummer-gui` | egui desktop application |
| `chummer-gui/src/workspace/` | The Workspace layout: shell, widgets, command palette, pop-out windows, At the table (`play.rs`), GM screen (`gm.rs`), build/story/career pages, item pages, inline catalog, item inspector, Home |
| `crates/chummer-cli` | Command-line tool |
| `crates/chummer-brand` | The app's name and release channel (stable, delta, dev) |
| `crates/chummer-net` | Online campaigns: device keys, invite links, the WebSocket protocol and its client |
| `crates/chummer-sync` | Online campaigns: the campaign authority (with revert), the authority server (`hub.rs`, `server.rs`, the history), member replicas with an outbox, the chat |
| `crates/chummer-authority` | The authority server program (`packaging/authority/`: Docker image, compose file, systemd unit; [docs/authority-server.md](docs/authority-server.md)) |
| `tools/gen_bonus_table.py` | Generates simple bonus handlers from Chummer5a's C# |
| `resources/` | Data, translations, custom data, sheets and export templates from Chummer5a |

## Releases

Releases are built by GitHub Actions (`.github/workflows/release.yml`)
when a version tag is pushed. The tag must match the workspace version in
`Cargo.toml` (the updater compares the two). There are two channels:

- **stable** (`master`, tags `vX.Y.Z`): releases;
- **delta** (`delta`, the experimental branch, tags `vX.Y.Z-delta.N`):
  pre-releases. Stable apps never see them; delta apps update from the
  newest one.

```bash
git tag v0.8.0-delta.1 && git push origin v0.8.0-delta.1
```

The workflow builds the Linux, Windows and macOS packages, the Windows
installer (Inno Setup, `packaging/windows/chummer-rs.iss`) and the macOS
disk image, checks that the packaged programs render character sheets
(on Windows with the bundled xsltproc, and the installer installs and
uninstalls cleanly), and publishes them with `SHA256SUMS` and the
server's `docker-compose.yml`. It also pushes the server image
`ghcr.io/shamblashini/chummer-authority:<version>` and `:stable`
(also `:latest`) or `:delta`, and gives the release a compose file that
names its channel's tag, for amd64 and arm64. Running the workflow
by hand (workflow_dispatch, with a channel) builds everything as
workflow artifacts without publishing.

## License

GPL-3.0-or-later, the same as Chummer5a. As a derivative work of Chummer5a, chummer-rs is distributed under the same license; see `LICENSE`. The game data and translations in
`resources/` come from Chummer5a; see `resources/xml_license.txt`.
Shadowrun is a trademark of The Topps Company, Inc. This project is not
affiliated with it or with Catalyst Game Labs.
