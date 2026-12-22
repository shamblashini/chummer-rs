# Inventory organisation: containers, order, loadouts, a rigger's garage

**Status:** design, for review before it is built (December 2026).

Players asked for four things: bags and rigs that hold gear, their own
order in the lists, named loadouts, and a clear picture of a rigger's
drones. This document says how each one is stored, how it works, how it
looks, and what it changes in the rules. The UI rules R15 to R46
(ui-guidelines.md §6) apply throughout.

## 1. What is there already

- The character is Chummer's XML. Every item has a guid; gear nests in
  gear (`<children>`), and every item kind has `<sortorder>` (Chummer saves
  it; chummer-rs writes 0 and ignores it).
- `Command::MoveItem` moves an item into another item, to the top level
  or into a location, under the purchase rules (`items::place`). The
  inventory tables already drag a row onto a row (`Event::Drop`), with
  valid targets outlined.
- `equipped` is what every rule reads: armor worn (`calc::armor_rating`,
  `armor_encumbrance`), carried weight (`print::total_carried_weight`),
  and bonuses (`edit::set_equipped` switches an item's improvements).
- Since Part 1, custom gear can hold items (`<holdsitems>`), with an
  optional capacity that counts items, and commlinks take only what runs
  on them.
- Where a thing is kept is a **place** (`items::place::Place`, R37): a
  location of its list, a lifestyle (a home), or for gear a vehicle it is
  stowed in. This design keeps that one notion of "where" and adds no
  second one (§5, §6).
- The battle map's rigger console deploys a drone: "Deploy" puts its
  token by the rigger, and a drone with a token is out.
- Vehicles are a flat list. A drone rack is a vehicle mod ("Standard
  Drone Rack (Small)", "Landing Drone Rack (Medium)"). R5 p. 160: each
  rack carries one drone up to its size; deploying takes a Complex Action
  (Simple when wireless); a landing rack takes its drone back without
  anyone handling it, a standard rack needs someone to do it by hand.

## 2. Save files and sync

- Every new piece of state is an XML element that is absent in old
  files. Absent means the old behaviour, so old saves load unchanged and
  read the same. Nothing is renamed or moved.
- Chummer5a ignores elements it does not know. It drops them when it
  saves the file again. `docs/deviations.md` says so, per element.
- Each new action is a `Command` variant, appended at the end of the
  enum, with an `examples` entry, a description, and a protocol note in
  `chummer-sync/src/msg.rs`. The variants ship together in one protocol
  version. Campaign players replay them like any other command.
- New elements:

| Element | On | Meaning |
|---|---|---|
| `<holdsitems>True` | gear | A container (exists for custom gear; may be set on any gear). |
| `<sortorder>n` | any item, location | Its place among its siblings (Chummer's own field). |
| `<loadouts active="guid">` with `<loadout guid name icon>`, `<on>guid</on>` and `<off>guid</off>` | character root | The named loadouts and which one is active. |
| `<dock>guid</dock>` | a drone (vehicle) | The rack mod it sits in, or a vehicle's guid for "in the vehicle, no rack". |
| `<deployed>True` | a drone | Out in the field, with no battle map to show it. |

## 3. Containers

**Model.** A container is gear that holds gear: a custom item with
"Holds items", data gear with a list (`addoncategory`) or room
(capacity), or any gear a player marks "Holds items" in its details. The
contents are ordinary children (`<children>`), so cost, availability,
weight and bonuses already roll up through the existing code.

**Interactions.**
- Drag a row onto a container row: it goes in (`MoveItem`). The target
  lights in the accent colour; a target it cannot go into shows nothing
  (R46), and the chip under the pointer says why ("Commlink takes
  programs, modules and accessories").
- Drag it out onto the list's empty space or a location: it leaves.
- Right-click a container row (R46): "Holds items" on or off, and
  "Empty it here" (everything moves up one level). The row's ⋯ menu
  stays the home of rare actions (R15).
- A container folds like a folder. Folding is per table, as now.
- In the catalog, a selected container is the target (R36): "+ Add" puts
  the purchase in it.

**Visuals.**
- A container row has a small fill bar in its Cap cell: "4/6" with a
  bar under it. It is amber at 80 % or more and red when over. With no
  capacity it shows the count ("7 items").
- While a row is dragged, a folded container held under the pointer for
  half a second opens (R46).
- A container that is not carried (§5) is dimmed, and so is what it
  holds.

## 4. Drag to reorder

- A drop *between* rows reorders: a line at the drop point, indented to
  the depth it lands at (R46). A drop *on* a row nests (§3). The upper
  and lower quarter of a row mean "between"; the middle means "into".
- The order is stored in `<sortorder>`, numbered 10, 20, 30… among
  siblings, so a move usually rewrites one number. When there is no gap
  left, the siblings are numbered again. One command,
  `Command::ReorderItem { item, before: Option<String> }`, does both.
- The tables show `sortorder` order when no column sort is on. While a
  column sort, a search or a filter hides or reorders rows, dragging
  between rows is off (R46). Nesting by drop stays on.
- Files chummer-rs wrote have all zeros, so their order is the file order,
  as now. Imported Chummer5a files carry the order their player set in
  Chummer, and it shows as it did there. Ties keep the file order.

## 5. Loadouts

**What a loadout is.** It is a saved state of what is equipped: the
top-level items it turns on and those it turns off. Items it names
neither way keep their state when it is applied, so a commlink bought
while "Heavy" is active stays with you in "Infiltration" until you take it
out there. Everything the rules read is already
`equipped`, so a loadout needs no new rule path. It changes the same flag
the Equipped toggle does, with the same improvement switching. Gear
the active loadout turns off is unequipped, so it is "at home". *Where*
at home stays its place (a location or a lifestyle, R37): a loadout says
only whether it is with you.

**Reasoning.** A separate "carried" flag beside "equipped" would need
every rule (armor, encumbrance, weight, bonuses, foci, the play screen)
to read two flags. Players would also have to keep two meanings apart
(a spare jacket in the bag is carried but not worn). Chummer's own
meaning of equipped for gear is "with me and in use". A loadout is a
preset of that state, and the existing calculations stay the single
source of truth.

**Interactions.**
- A loadout switcher sits in the inventory pages' head, as a segmented
  pill per loadout ("Street", "Infiltration", "Heavy") with a "+" part
  that saves the current state as a new loadout (R22, R37). It is in the
  same place on every item page (R16).
- Picking a loadout applies it in one command,
  `Command::ApplyLoadout { loadout }`. It can be undone as one step.
- While a loadout is active, the Equipped toggles edit that loadout
  (it follows you); there is no separate "edit loadout" mode.
- Right-click a loadout pill to rename or delete it (R46). The delete
  asks first. Renaming happens in the pill.
- Commands: `SaveLoadout { name }`, `ApplyLoadout { loadout }`,
  `RenameLoadout`, `RemoveLoadout`. Toggling equipped while one is active
  also updates it in the same command, so undo stays one step.

**Visuals.**
- Rows the active loadout turns off show a small house glyph in the
  Equipped cell, with the place in its tooltip ("At home: Safehouse"),
  and they are dimmed. The footer shows
  "Carrying 14.5 kg (Infiltration)".
- On switching, the armor and the encumbrance chips in the top bar
  animate to their new values (the stats bar already animates changes).

**Effect on calculations.** None of their own: armor, armor
encumbrance, carried weight, bonuses and the play screen all follow
`equipped`. Ware, qualities and lifestyles are not in loadouts.
Vehicles and drones are not in loadouts either (§6).

## 6. A rigger's drones

**What a rigger actually does.** Before a run the rigger decides which
drones ride along and in which vehicle. On the run they launch drones
from the van (a Complex Action, Simple when wireless) and recover them
later (a landing rack does this on its own, a standard rack needs
someone to do it by hand). At the table the questions are always the
same: what is in the van, what is out, and what stayed home. The vehicle
is the frame of reference. The drone list alone does not answer these
questions, and drones nested under racks hide the drone (its stats, its
autosofts) inside a vehicle's tree, which is where the earlier idea got
clumsy.

**Design: the garage strip.** The drones stay a flat list (top-level
vehicles, as in Chummer). A drone's `<dock>` is its place: a vehicle, as
stowed gear has one (§1), shown in the same place picker (R37) with
the vehicle's racks under it. Each vehicle that has racks gets a **rack
strip** in its details dock (R34), and only there: one socket per rack, sized by the rack ("S", "M", "Mi", "L"), each with a landing
or standard mark.
- An empty socket is a dashed outline. A filled socket shows the drone's
  icon and short name.
- Drag a drone row onto a socket to rack it (`dock` = that rack). A
  socket that is too small refuses the drop and says "Medium rack:
  takes drones up to Medium". A drone dropped on the vehicle's row, as
  gear is dropped into a container, takes the first free rack it fits;
  the strip then shows which one, and a drag between sockets changes it.
- Drag it off the socket to the list to leave it at home.
- The vehicle's row shows "Racked 2/4" in its Cap cell.

Deploying and recovering are play actions, so they stay where play
happens. On a battle map, the rigger console's Deploy is the only home
(it exists): a drone with a token is out, and taking the token off the map
recovers it. `<deployed>` is not written then; the map is the truth.
Away from a map (a run told, not mapped), the drone's right-click menu in
the list offers "Launch" or "Recover", which set `<deployed>`. A socket
whose drone is out shows it faded with an outward arrow, and the socket
stays reserved. A standard rack's Recover says "by hand" in its tooltip.

**The drone list** has three group rows (R31), filled from the same
state:
- In vehicles: racked or in a vehicle's cargo, each with its vehicle's
  name as a tag.
- Deployed.
- At home.

These are views, not places: dragging a drone between the groups does
what the strip does.

**Why this is the clearest.** The questions the table asks are answered
in one glance at the van (its sockets). Each drone keeps one row with
all its stats. The racks' rules (one drone each, size, landing or
standard) are visible in the sockets themselves, not in a "Where" field
someone has to keep up to date.

**Rules and data.**
- Rack size comes from the mod's name (Micro < Mini < Small < Medium <
  Large; "Interchangeable Bed: …" racks too). Drone size comes from the
  category ("Drones: Small"). Anthro, Huge and Missile drones fit no
  rack.
- A drone in a vehicle without a rack (cargo) is allowed. The vehicle is
  its dock, and there is no size check.
- `<dock>` that names a removed rack or vehicle is ignored, so the drone
  is at home.
- A docked drone keeps its own location (if any) for when it is home.
- Commands: `DockDrone { drone, dock: Option<String> }`,
  `DeployDrone { drone, out: bool }`.

## 7. Phasing

1. Containers: "Holds items" on any gear, the fill bar, drag into and
   out of containers.
2. Reorder: `ReorderItem`, between-row drop lines, sortorder order.
3. Loadouts: the switcher, the apply, save, rename and remove commands,
   and the at-home dimming.
4. Rigger: dock and deploy, the rack strip, the drone groups, and the
   console's Launch and Recover.

Each phase ships on its own, with one UI test per phase and screenshots
in both themes (R24).

## 8. Open questions for review

- Should loadouts cover weapons' and armor's locations too (where an
  item is kept at home), or only what is equipped?
- Is "Holds items" on data gear wanted, or only on custom gear?
- Should drones in a vehicle count toward the vehicle's cargo or weight?
  The book gives no rule; the proposal is no.
