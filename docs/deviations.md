# Deviations from Chummer5a

chummer-rs ports Chummer5a 5.226 closely. This file lists every place
where it knowingly behaves differently:

- a Chummer bug that chummer-rs does not copy (it follows the rules or the
  evident intent instead),
- a feature done differently, or one that Chummer does not have,
- a simplification or an omission,
- a difference in what is written to `.chum5` / `.chum5lz` files.

Matching Chummer is the default; anything not listed here is meant to
behave as Chummer does.

[likely-bugs.md](likely-bugs.md) has the full analysis of each suspected
Chummer bug (`LB-xx`), with the C# code, the rules text and the tests.
Entries here that come from it give only the id and a summary. Some
likely-bugs entries are no longer deviations, because chummer-rs now does
what Chummer does: LB-30 (only the GUI differs, see below), LB-31 and
LB-33 (except for the karma clamp below). The "Checked, not bugs" entries
(LB-40..43) match Chummer.

Each table has these columns:

- **Chummer5a**: what Chummer 5.226 does.
- **chummer-rs**: what chummer-rs does instead.
- **Why**: a rules reference (book code and printed page, as in
  `books.xml`) or the reason.
- **File**: "yes" when the difference changes what is saved in the
  character file. All such files still load in Chummer 5.226
  ([interop.md](interop.md)).

## Rules fixes vs Chummer bugs

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Karma cost windows (Jack of All Trades): a window above the maximum counts negative levels, and a window is skipped unless the start level is inside it. 6 → 7 costs 17 and 3 → 7 costs 42. | Each window counts its overlap with the range, never less than 0: 16 and 46. This applies to attributes, active and knowledge skills and skill groups. (LB-03) | RF p. 147: −1 karma per level up to 5, +2 per level above 5. | yes (karma spent) |
| Weapon-specific DV, AP, Accuracy and Range improvements are added to the dice pool (AP is also counted as AP). | Only `WeaponSpecificDice` goes to the pool. DV, AP, Accuracy and Range go to their own stats. No stock data creates these. (LB-11) | A DV/AP/Accuracy bonus is not a dice pool bonus. | no |
| Vehicle off-road handling, speed and accel are upgraded from the on-road values. | Each of on-road and off-road is upgraded from its own value. No visible change with stock data. (LB-08) | R5 p. 123. | no |
| Critter attributes at a Force: every limit is at least 1, also a constant "0" in the data (spirit RES/DEP, ESS minimum). | Only a value that depends on the Force is raised to 1. A constant stays as it is. (LB-10) | SR5 p. 303: spirits have no Resonance or Depth. | yes (attribute limits) |

## Career mode

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Undo of "Fettered a Spirit" refunds the karma, but the spirit stays fettered and keeps its MAG −1. | Undo also releases the spirit and removes the MAG −1 improvement. (LB-01) | SG p. 192. Otherwise the fetter is free. | yes |
| Buying karma with nuyen logs the nuyen at `NuyenPerBPWftP` but deducts it at `NuyenPerBPWftM`. | Uses WftP for both, so the log matches the balance. Same result with the default settings (both 2,000). (LB-24) | Book-keeping. | yes (nuyen) |
| Career essence loss can lower an attribute's karma levels below 0. | Karma levels stop at 0. (LB-33) | Negative purchased levels have no meaning. | yes (karma levels) |
| Removing a quality with several levels books one karma entry for all of them (cost × levels). | One entry per level, each with its own undo. | Same karma; each level can be undone on its own. | yes (expense log) |
| Reload with a top-up that needs more rounds than the stack has: the loaded quantity becomes `Quantity − selected.Quantity`, so rounds disappear. A stack can stay at quantity 0. | The stacks merge, as Chummer's own comment says. A stack that reaches 0 is removed. (LB-20) | Book-keeping. | yes (ammo quantities) |
| Career: Add Specialization (`SelectSpec`) lists the data's `<specs>`, then for combat skills the weapons.xml weapons whose category is the skill or whose `spec`/`spec2` is one of those specs; "Custom" allows any text. The same name can be bought twice; placeholders such as `[Martial Art]` are offered as text. | One box on the skill's row (active and knowledge skills) takes any text, Enter or a pick buys it. Its list: the data's `<specs>` without the `[...]` placeholders, names offered by improvements (as Chummer's creation list), `[Martial Art]` expanded to the character's martial arts, the character's own weapons that use the skill, then Chummer's weapons.xml list. A name the skill already has (ignoring case) or an empty one is refused, in creation too. | A placeholder is a hint, not a name; the character's own weapons are the useful entries; a duplicate costs karma for nothing. Weapon pools still match a specialization exactly as Chummer does (weapon name, category, `spec`, `spec2`; case counts). | no |

## Creation

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| The creation form has no Improvements tab. | The Improvements tab is shown in creation mode when the character has custom improvements, so they can still be edited. | Nothing becomes unreachable. | no |
| Creation problems show only as a popup when you click Finish. | Problems are listed all the time: a ⚠ badge with a count on each tab, a panel on the open tab, marks on the rows concerned, and the full list in Karma Summary. An optional guide walks through creation one step at a time. | Community request: don't dump everything at once, and say what's wrong before Finish. | no |
| Change Priorities after a new metatype with the same talent leaves MAG/RES/DEP at the metatype's minimum. | The talent's limits are applied again. (LB-46) | SR5 p. 65. | yes (attribute limits) |
| Change Priorities / Change Metatype can also switch build methods (karma-bought attributes become points, priority-only qualities go). | The same build method only (the dialog offers its own choices); critter metatypes' powers, natural weapons and skills are not re-created. | chummer-rs switches settings only within one build method. | no |
| A technomancer without a stream is an error. | It is a warning and does not block Finish. | chummer-rs has no stream picker yet, so it must not block finishing. | no |
| Creation: the specialization box (`cboSpec`) takes what is typed after one second; its list has the data's `<specs>` (with placeholders such as `[Martial Art]` as literal entries) and names offered by improvements (`SkillSpecializationOption`, e.g. each martial art for Unarmed Combat). | The box adds a specialization on Enter or on a pick from the list, then clears. The specialization shows on the skill's line (as all of a skill's specializations do), with × to remove it; while it is there, the box adds no second one (one per skill at creation, SR5 p. 129). The list is the one career uses (below). | One commit per change: no half-typed specialization in the undo history or online; the same place for specializations in creation and career. | no |
| Creation finishes only without errors, or with "Ignore Rules" for good. | Also once: the switch in Finish creation lets the GM (or the owner of an offline character) finish whatever is in red and carry over all the karma and nuyen left; the rules apply again after it. | A GM allows a character as it is. | no |

## Items & costs

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| The Vintage accessory cost multiplier is read from the data, but `Save` does not write it, so it is lost on reload. | The multiplier is written into the saved accessory (Chummer's `Load` reads it). Accessories from a Chummer save take it from the data. (LB-04) | GH3 p. 3: Vintage doubles the cost of physical upgrades. | yes (`<accessorycostmultiplier>`) |
| A custom drug's grade cost multiplier is read but not used. | The component total is multiplied by the grade's `<cost>`. (LB-05) | CF p. 190: Street Cooked 0.5, Pharmaceutical 2, Designer 6. | yes (nuyen) |
| A bonus that looks empty, such as `<bonus><unarmeddvphysical/></bonus>`, is dropped on save. | Such bonuses are kept, as 5.18x–5.20x saves did. (LB-25) | The bonus has an effect. | yes (Chummer drops it again on its next save) |
| A weapon's data names the mount an included accessory sits on (`<mount>Top</mount>` in its `<accessories>` entry), but Chummer saves the accessory record's options instead ("Top/Under"), which match no mount, so that mount shows free. | The entry's mount is saved; an old file's "Top/Under" takes the first of its mounts that is free (`weapon::mount_map`). Mounts are counted as `GetAccessoryMounts` does: rails an accessory adds, unequipped accessories and underbarrel weapons. | RG p. 50: a mount holds one accessory. | yes (`<mount>`) |
| Gear goes into any Matrix device (a commlink, a deck) with no list of its own (`addoncategory`): a medkit in a commlink. | A commlink, deck, RCC, cyberterminal or PI-Tac without a list takes what runs on it or fits it (programs, apps, modules, its accessories and modifications, autosofts, skillsofts, custom items: `edit::MATRIX_CONTENTS`). Other gear with a device rating (an RFID tag, a credstick) is no container unless it has room or a list. What an old file holds there stays. | SR5 p. 438: commlinks run programs and take accessories. | no |
| Gear holds gear only by its data (capacity, `addoncategory`). | Any gear may hold items ("Holds items", `<holdsitems>`, `<holdscapacity>`; a custom item from its form, others from the row's menu): it takes any gear, each item counting 1 against its capacity, if it has one, unless the item says what it takes (`[n]`). | A bought backpack or a rig holds what the player puts in it. | yes (`<holdsitems>`, `<holdscapacity>`; Chummer ignores them) |
| Item order in the trees comes from `<sortorder>`, set by Chummer's own moves. | A drag between rows moves the item in its list and numbers the list's `<sortorder>` 10, 20, 30… (Chummer shows the same order). | Players order their own lists. | yes (`<sortorder>`, order of elements) |
| No loadouts. | Named loadouts (`<loadouts>` on the character): each turns top-level gear, armor and weapons on or off; applying one sets `equipped`, so every rule follows. | Switching kit between runs in one click. | yes (`<loadouts>`; Chummer drops it on save) |
| Drones and vehicles are unrelated. | A drone may ride in a vehicle's drone rack (one per rack, up to its size, R5 p. 160) or in the vehicle (`<dock>`), and be out in the field (`<deployed>`). Drones in a vehicle add nothing to its cargo or weight. | What a rigger takes along; the book gives no cargo or weight rule for racked drones. | yes (`<dock>`, `<deployed>`; Chummer ignores them) |
| Print XML: top-level gear prints `<owncost>` as 1 / CostFor. | Prints its own cost / CostFor. (LB-07) | Null parent multiplier. | no (print only) |
| Drag and drop in the trees re-parents gear only (`MoveGearParent`, `MoveVehicleGearParent`: into any gear or location, with no check but cycles); armor, weapons and vehicles only change location; ware cannot be moved. | `Command::MoveItem` moves gear, ware, armor mods, accessories, underbarrel and mounted weapons, vehicle mods and weapon mounts into another item of the same list, to its top level or a location, under the rules of buying it there (`items::place`: kinds the parent takes, gear `addoncategory`, ware `requireparent`/`[capacity]`/`mountsto`/`allowsubsystems`, `parentdetails`, free mounts, underbarrel and mount weapon categories, free capacity at the item's rating when capacity is enforced). Gear goes only into gear that is a container (holds gear, holds items, has capacity or an addon list, or is a Matrix device that runs it), and into armor only when it fits armor capacity (`[n]`) or is custom, as `SelectGear.ShowArmorCapacityOnly`. Ware moved into ware takes the parent's grade and side, as bought there. The item keeps its guid and improvements; under unequipped items they are switched off as unequipping does. | Moving owned items without selling and rebuying; the same rules as buying. | yes (where the element is saved) |
| A Custom cybergun asks for its gun once, when it is bought, and keeps it for good. | The gun goes in like a commlink into its implant: bought into it or moved in, and out again (`<placed>` on the weapon). Selling or deleting the implant leaves the gun. | A gun is an item of its own. | yes (`<placed>`; Chummer drops it on save and keeps the gun with the implant) |
| A cyber holster and a cyberarm slide hold nothing; a Cybergland, a Skin Pocket and a Fingertip Compartment (2050) take nothing; a Hard Nanohive offers no nanoware. | A holster takes a taser or anything up to a pistol, or small gear; a slide a taser, hold-out or light pistol (one weapon each); a gland takes a drug, toxin or chemical; the pockets any gear; the nanohive its nanoware. | SR5 p. 457, 459; HT p. 186. | no |

## Magic

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Create Spell: an area combat spell never gets the "Area" descriptor, so Witness My Hate applies to a custom Manaball. | Area combat spells get "Area" after their other descriptors, as in the data. (LB-02) | SR5 p. 282; RF p. 151. | yes (spell descriptors) |
| Create Spell: "Extended Area needs Area" tests the Active box instead of Extended Area. | Tests the Extended Area box. (LB-21) | SG p. 108. | only through the spells it allows |
| A fettered spirit does not gain Banishing Resistance. | A fettered spirit (not a sprite) has Banishing Resistance. It is derived from `<fettered>`, shown next to the Fettered box and printed. (LB-32) | SG p. 192; KC p. 91 (sprites gain nothing). | no (print shows it) |
| Print: a "Special" drain value prints as "Special(Special)". | Prints "Special" (or "Special-2" with a modifier). (LB-12) | Cosmetic. | no (print only) |

## A.I.

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Undo of an A.I. program or Advanced Program purchase refunds the karma and keeps the program. | Undo removes the program. It is refused while another program on the character requires it. (LB-26) | DT p. 145. | yes |

## Contacts and relationships

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Dragging a contact only moves it on screen; the saved order does not change. | Drag (☰ handle) or ⏶/⏷ reorders the contacts, and the order is saved as the order of the `<contact>` elements, which Chummer loads in that order. | Keep the order the user chose. | yes (element order) |
| "Swap Ordering" switches the contact panel between left-to-right and top-to-bottom flow; it changes no data. | No Swap Ordering. **Sort** sorts the contacts, enemies or pets once by name, connection, loyalty or role (a command: one undo step); the order is saved as the element order. | A sort helps with long lists; the flow is fixed by the layout. | yes (element order) |
| `Contact.Load` never reads `<relative>`, so a linked file is found by `<file>` only, and a re-save writes `<relative>` empty. | Reads `<relative>`, and also looks for the linked file next to the owner's save (a link made on Windows works on Linux). (LB-22) | Links survive a move between machines. | yes (`<relative>` kept) |

## GM tools

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Add PACKS Kit lists the kit's attributes, skills, knowledge skills and adept powers but does not apply them. | Applies them: attributes set to kit value + (metatype minimum − 1); skill groups, skills (with specs), knowledge skills and powers added. Points are used first, then karma, within the creation maximums. (LB-09) | RF p. 63; SR5 p. 66 (one attribute at its maximum). Custom kits from Create PACKS Kit have attributes. | yes |
| Create PACKS Kit writes a kit with only negative qualities with none, and an empty `<negative/>` for a kit with only positive ones. | Writes each quality list that has qualities. (LB-06) | Evident intent. | no (kit file only) |
| A kit weapon goes into the first vehicle mod that is a weapon mount. Drones with built-in weapon mounts lose it. | Falls back to a free built-in weapon mount; with none, the weapon goes to the character and the report says so. (LB-23) | Nothing is lost. | yes |
| Custom kits are read from and written to Chummer's `packs` folder. | Uses the `kits` user folder (`~/.local/share/chummer-rs/kits`, `~/Library/Application Support/chummer-rs/kits`, `%APPDATA%\chummer-rs\kits`). Copy the file to use a kit in both programs. | Separate user data directory. | no |
| Editing a custom improvement opens the form with Augmented empty, so saving the edit loses it. | Restores Augmented from the improvement's AugmentedMaximum for Attribute and ReplaceAttribute types. | The value is not lost on edit. | yes (Augmented kept) |
| A critter's Natural Weapon power is only text; its attack is in no weapon list. | Adding the power also adds the weapon its text describes, rolled with Unarmed Combat. Critters made before get it from a notice on their Weapons. Removing the power removes the weapon. | The attack could not be rolled. | yes (a weapon and its improvement) |
| Critters with rigger cyberware (CAST, Stirrup Interface, Orientation Goad) are plain characters. | A rigger controls a linked pet with such cyberware beside their drones, at the table and on the battle map. TRACES and SEIS add their dice. | HS p. 181-183. | yes (`<riggermode>` on the contact) |
| No campaign or GM screen (only a simple initiative tracker). | New Campaign (the space switcher): a GM screen with a roster of players, NPCs, enemies and critters, encounters (initiative passes, Seize the Initiative, Blitz), condition monitors, dice pools, quick damage and GM awards, saved as a `.chummercampaign` file. | Extra (community request); groundwork for online campaigns (docs/online-design.md). | new format; `.chum5` unchanged |

## Settings and rulesets

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| When a character's settings file is missing, Chummer looks for a preset with the same `<settingshashcode>`. Failing that, it asks, takes the best-matching preset and opens the build method selection. | Shows a warning on the character with Import and Change Settings File. Budgets use Standard, and `<settings>` stays as it was until the user picks another file. | The file keeps its preset name, and the user can import the right preset. | no (until changed) |
| In creation, a settings file with another build method cannot be picked. | Priority and Sum-to-Ten count as one: a Priority character in creation may move to a Sum-to-Ten file and back (they pick the same priority letters; A to E once each always sum to ten, and the priorities grid checks the sum when they are changed). | A campaign's GM may move to Sum-to-Ten while characters are being made. | yes (`<buildmethod>`) |
| Writes `<settingshashcode>`. | New characters have no `<settingshashcode>`; chummer-rs does not compute the hash. Existing values are kept as loaded. | Not implemented; Chummer loads files without it. | yes |

## Files and interop

These differences are in files that chummer-rs writes. All of them load in
Chummer 5.226; the entries marked "yes" in the sections above are also
file differences.

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Saves characters as `.chum5` (or `.chum5lz`). | Saves characters as `.chumrs` by default: a ZIP container with a manifest (format version, BLAKE3 checksums), the canonical character XML, mugshots as image entries, the change history and the guide's place ([file-format.md](file-format.md)). `.chum5`/`.chum5lz` still open; the first Save of one asks whether to save as `.chumrs` (default, the Chummer5a file left untouched) or keep the Chummer5a file; Export to Chummer5a (a character's ⋯ menu) and `chummer-cli convert` write `.chum5`/`.chum5lz` at any time. | Owner decision: a format chummer-rs controls and can version, with integrity checks, faster saves (deflate, not LZMA) and room for what a `.chum5` cannot hold. Chummer's game data stays Chummer's. | new format by default (Chummer5a cannot open a `.chumrs`: export a `.chum5`); exported `.chum5` unchanged |
| Writes its own version as `<appversion>`. | Keeps `<appversion>` as loaded (new characters: 5.226.0) and writes `<chummerrsversion>`. Chummer drops `<chummerrsversion>` when it re-saves. | Chummer picks its load fix-ups by `<appversion>`. | yes |
| Re-saving rewrites the whole file in the current layout. | Writes back only what changed; other elements stay as loaded (lossless round trip). Old files keep old forms, for example `<sex>` instead of `<gender>`. | Nothing in the file is lost. | yes |
| Writes its calculated values (totals and similar) on save. | Does not write all of them. Chummer computes them again on load. | They are derived. | yes |
| Reads any `int` and does the rules math with it (an absurd value overflows). | Integers in a file are clamped to ±1,000,000 on load, and NaN or infinite decimals read as absent; a re-save writes the clamped value. Commands with numbers out of that range, NaN or an infinity are refused. (LB-44, LB-45) | Robustness against damaged files and hostile commands; real values are far below the limit. | only for absurd values |
| No shotgun choke setting. | Shotguns and the Remington Roomsweeper have a choke (Narrow, Medium or Wide spread, or not set for slugs) on the Play screen, the item pane and the GM screens. Its tooltip gives the defender's modifier and, per range band, the DV, Accuracy and the targets in the cone. The Play screen shows the DV and Accuracy at the range band picked there, and a roll's label carries the note for the GM. Saved as `<choke>` in the `<weapon>`; Chummer5a ignores it on load and drops it when it saves. Changing it is a command (undo, history, campaign sync). | Extra (tester request); SR5 p. 180, p. 189, p. 426. | yes (`<choke>`) |
| Saves only the clips that hold rounds; on load they are put into the slots in order. | Writes every slot up to the last loaded one, empty slots with the empty guid (Chummer loads them as empty clips). A loaded second magazine stays the second one. | Keep the slot the user loaded. | yes |

## GUI and layout

| Chummer5a | chummer-rs | Why | File |
|---|---|---|---|
| Drop-downs are plain lists. | Lists with more than 8 entries have a search field: words in any order, Enter picks the first match. | Long data lists. | no |
| Magic, resonance, A.I. and critter tabs follow the character's flags. | The same, but a tab also shows while the character has items that it lists. | Nothing becomes unreachable. | no |
| Item details are fields on each tab. | Clicking an item opens a detail pane on the right (rating, quantity, equipped, wireless, names, location, notes, children, sell). | Layout. | no |
| Selection dialogs ask where to install an item (the selected tree node). | Workspace: the selected inventory row is the catalog's target when it can hold the selected record, else the purchase goes to the top level and the bar says why; records can be dragged onto a row or a location to buy them there. No "Install in" list. | Layout. | no |
| Add Quality: the karma label is the quality's karma × the chosen Rating, also when some levels are already taken. | The Level stepper starts one above the levels already taken, and its karma is for the levels that Add adds. | Shows what Add costs. | no |
| Career: a new metamagic goes to the initiation grade node selected in the tree. | A Grade dropdown in the Metamagics section, with each grade's cost; the lowest grade without a metamagic is preselected. (LB-30) | Same result; no tree selection needed. | no |
| Tree views: multi-level qualities are one node; `startcollapsed` gear starts closed; vehicle mod grouping can be turned off; "Initiate Grade" nodes. | Multi-level qualities are one row per level; that gear starts open; vehicle mods are always grouped by category (Chummer's default); plain "Grade N" groups. | Simplification. | no |
| Character sheets are shown in the built-in sheet viewer. | Chummer's XSLT sheets run through `xsltproc` (on a copy with two libxslt fixes) and open in the web browser. Sheets that `sheets.xml` lists but that are not shipped are left out (Chummer shows "File not found"). | No .NET or embedded browser. | no |
| Light and dark mode. | The Workspace layout (sidebar, inspector, command palette) instead of Chummer's tabbed window, with a Dark and a Light theme. | Native look on Linux. | no |
| Sourcebook PDF scan. | The scan matches by title (`&` = "and"), then by each book's known text with `pdftotext`, and lists the PDFs it did not link with the reason. Links can be imported from Chummer in a Wine or Proton prefix. PDFs open in a native viewer (evince, zathura, okular, ...). | Linux; files with odd names. | no |
| — | `chummer-cli`: info, skills, items, check, new, sheet, export, roster, search, settings, sources, hash, apply, commands. | Extra. | no |
| No undo; a failed purchase can leave partial changes behind (Chummer rolls some back by hand). | Undo/Redo at the foot of the sidebar, Ctrl+Z/Ctrl+Y (100 steps per character) and a History tab. Every change is a command; a refused command leaves the character exactly as it was. Saving writes the export totals (`<totalvalue>`, `<totaless>`) into the file only, not into the open character. | Extra; groundwork for GM/player sync (docs/online-design.md). | no |
| Autosaves open characters to an `autosave` folder; opening a file whose autosave is newer offers the autosave instead. No crash log, no recovery dialog at start, no backups of saved files. | Autosave copies unsaved characters to a separate recovery folder (never over the file); a crash writes a crash log and emergency copies, offered on the next start. Saving over a file keeps the last 5 versions (Settings → Files & backups → Restore a backup…). | Never lose work; never damage the user's file. | no |
| No first-start setup. | A skippable first-start setup (language, theme, sourcebooks, online name, updates); a notice when the chosen language leaves app texts untranslated. | New users. | no |

## Not implemented

Not in chummer-rs yet, or left out on purpose (see also README "Not done
yet"):

- Hero Lab import, ChummerHub, plugins and the auto-updater.
- Career mode: enchantments, rituals and enhancements learned at a grade;
  binding stacked foci (undo of a stacked binding works); the Living
  Persona's matrix bonuses.
- PDF export: use the browser's Print to PDF.
- "Change Settings File" in creation mode only offers presets with the
  same build method. Chummer re-runs metatype and priority selection to
  switch build methods.
- PACKS kits: "Select Martial Art" entries without a fixed art are
  skipped (Chummer asks for one); Create PACKS Kit does not write skills
  (Chummer 5.226 does not either).
- Relationships: no notes colour editor for locations and items.
  Contact `<colour>` is shown but cannot be edited (Chummer has no editor
  either).
- About 290 UI labels have no Chummer translation string and stay English.
- Custom improvements: no drag and drop between groups (use the 📁 menu).
  Disabling one switches only its modifiers and the special attribute and
  tab flags; objects it created stay until it is deleted.
