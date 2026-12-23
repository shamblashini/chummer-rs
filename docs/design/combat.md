# Combat on the battle map

**Status:** being built (December 2026). This covers ranged combat,
melee, movement, drones and riggers, and vehicles and passengers. Magic
and the Matrix come later.

The rules the code follows are digested, with page citations, in
[`combat-rules/`](combat-rules/):
[core combat](combat-rules/core-combat.md),
[vehicles and rigging](combat-rules/vehicles-and-rigging.md), and
[options, ammo and explosives](combat-rules/options-ammo-explosives.md).
Each digest ends with its AMBIGUOUS calls and the reading the code takes.

## 1. What it does

A player's character token or drone token can act on the map:

- shoot, strike, run, take aim, reload, take cover and defend;
- pick a weapon, then click the target on the map.

The app then works out every roll the exchange needs and asks the person
who has to make it:

- **the attacker:** the attack;
- **the defender:** the defense, then the damage resistance;
  - the GM, for an NPC;
  - the player, for their character or drone.

The app applies the result to the target's condition monitor.

Each number is a **formula**: named terms that can be switched off, with
custom terms added by hand (`chummer_core::combat::Formula`). The GM can
also add standing scene modifiers ("Acid rain +2 to soak") that apply to
every matching roll on that map, and switch them on or off.

## 2. The parts

| Part | Where | What it holds |
|---|---|---|
| Rules engine | `chummer-core/src/combat/` | Pools, limits, modifiers, resolution. Pure functions of sheet, weapon, map and choices. |
| Exchange | `Scene.combat` (synced with the map) | One attack from start to finish: who, with what, the formulas, the dice rolled, the damage applied. |
| Action wheel | canvas overlay | A radial menu around the selected own token. |
| Targeting | canvas overlay | Range bands, the line of fire, cover and a preview of the odds. |
| Combat tray | battle map, bottom right | The exchanges in progress, each as a card with its next roll. |
| Rigger console | a pop-out window | Every deployed drone: control mode, condition, ammo, autosofts, actions. |

## 3. Flow of one attack

1. **Select** your token. The action wheel opens around it.
2. **Attack → a weapon.** The weapon's range bands appear as rings
   (short to extreme, darker as they get worse). Firing-mode chips
   (SS · SA · BF · FA) sit by the cursor; the mouse wheel changes the
   mode.
3. **Hover a target.** The line of fire is drawn. A tag by the target
   shows the expected numbers, e.g. "Medium −1 · partial cover · 11 vs
   7". These come from the same engine that rolls them.
4. **Click.** An exchange is created and its card opens in the tray:
   - the attack formula as chips;
   - Roll, and Edge (Push the Limit).
5. **The defender gets their card.** It lists the defense choices with
   their pools: normal, dodge, block, parry, full defense (with its
   initiative cost).
   - For the player's own character, the card appears on the player's
     screen with a sound and a highlight on the token.
   - For an NPC, it goes to the GM.
6. **Damage resistance** is the same kind of card. The AP and the
   modified armor are worked out for the defender.
7. **Applied.** The boxes go on the condition monitor. A floating number
   on the token shows the damage. The card shows the whole exchange and
   offers Undo.

Every card has **Edit**. Chips can be switched off, and **+ Add** types a
custom term ("Homebrew wind −2").

## 4. UI rules this follows

From `ui-guidelines.md` section 6:

- **R16, nothing shifts.** The tray has a fixed place. Targeting draws
  over the map; it adds no strip above it.
- **R15, one home per action.** Attacking happens on the map, through the
  wheel. The Play screen's weapon list keeps its plain roll for rolls
  without a map.
- **R17, colour.** The selection colour marks only the selected token.
  Range bands use the map theme's semantic colours. Damage uses the
  physical and stun colours.
- **R18, gestures.** A click selects a token. The wheel belongs to the
  selection. Double-click or Enter repeats the last action.
- **R22, one-off options.** Called shot and similar options are toggles on
  the attack card. They reset after the attack.
- **R21, the numbers that decide.** The hover tag shows the odds before
  you commit.

## 5. Who may do what

- **Players** may start exchanges from tokens they own: their character
  and their drones. They roll the steps that belong to them.
- **The GM** may do everything, and roll any step for anyone. That is the
  offline case too: the GM's local battle map, with no server.
- **The dice** are rolled on the device of whoever makes the step, and
  sent with the exchange. The trust level is the same as the existing
  table rolls (`rolls.rs`).

## 6. What is built

**The action wheel** offers:
- attack (a weapon fan; grenades and rockets arm their blast);
- take aim;
- take cover (none, partial or good);
- drop prone or stand;
- full defense;
- reload;
- sprint;
- get into or out of a vehicle;
- the rigger console.

**Targeting** shows the range bands, the line of fire with what blocks
it (a blocked line sets blind fire), and the hover tag with range,
problems, dice [limit], expected hits, the defense dice when the sheet
is known, and the DV.

The bar at the bottom holds the firing modes (Shift + mouse wheel
cycles them) and the one-off options: called shot, vitals, blind, moving
vehicle, off hand, charge, superior position and friends in melee.

**Biodrones** (a linked pet with cyberware for a rigger) are in the
rigger console below the drones. Deploy places the critter's own token.
While a rigger is jumped in, `Sheets::sheet` gives the critter the
rigger's skills (`biodrone::ridden`), damage goes to the critter, and the
biofeedback goes to the rigger. `Sheets::own` is always the critter's
own sheet.

**Exchanges** go through attack, defense, damage resistance, and
biofeedback for a jumped-in rigger.
- Every formula is chips that can be switched off, plus terms added by
  hand.
- Push the Limit is a toggle on the roll button.
- The GM may take over a player's roll.
- A miss with 0 hits needs no defense.
- Damage and knockdown are applied. Electricity shocks the target
  (−1 for the turn). Ammunition, recoil, aim and defenses already made
  are tracked on the token.
- Dodge and full defense cost initiative on the encounter.

**Melee** uses reach, charging, superior position, friends in the melee,
a prone opponent, and Dodge, Block and Parry when the defender has the
skill.

**Vehicles and drones** use their pools in their control mode
(`play::rigging`).
- Vehicle armor stops a DV that does not exceed it.
- Vehicles take no Stun.
- Vehicle Body compensates recoil.
- A passenger has good cover, +3 defense while the vehicle moves, and
  −2 to fire from it.

**Grenades and rockets** are aimed at a spot. The throw or launch is a
card: 3 hits put it on the spot. With fewer hits it scatters: 2D6 picks
the direction, then the launcher's D6s minus the hits give the metres
(SR5 p. 182). An airburst link takes 2 m off per hit. Everyone the blast
reaches gets a damage-resistance card at the DV for their distance.

**Several targets.** Shift-click adds targets:
- With a narrow choke (or any other weapon), the pool is split as
  evenly as it goes, up to half the skill. The recoil counts every round
  the action fires (SR5 p. 196).
- A shotgun's medium or wide choke makes one roll for every target
  inside its spread. The choke sets the DV, the accuracy and the
  defender's dice by range (SR5 p. 180).

**Suppressive fire** (mode SF) is aimed at a spot:
- The zone is a triangle out to it, 10 m wide at its end.
- Its roll sets the zone's hits. Everyone in or next to it takes −hits
  on their attacks.
- Each token in it rolls Reaction + Edge (+ Willpower on full defense)
  against the hits, or takes the weapon's base DV. Hit the Dirt goes
  prone instead.
- It tests again after moving. Prone tokens, tokens in good cover and
  tokens behind a wall are safe.
- The zone lasts the combat turn while the shooter stays put.

**Called shots** come from a menu:
- the core ones (vitals, harder knock, shake up, dirty trick, blast out
  of hands, knock down, splitting the damage);
- the body's spots from Run & Gun, with their modifier, DV cap and one
  effect per net hit after the first;
- a vehicle's parts.

Their effects land on the target: initiative lost, prone, a dice penalty
on its next action, split Stun and Physical, or marks shown under the
token.

**Maneuvers:** double-tap, aimed burst, brain blaster, haymaker, full
offense, touch only, grapple and push.

**Grappling** (SR5 p. 195):
- The hold is set when Strength + net hits beat the defender's Physical
  limit.
- The holder can tighten the grip, squeeze for Strength in Stun, or let
  go.
- The one held can break free against the grip, and counts as prone.

**Interception** (SR5 p. 194): when a hostile token's move passes within
reach of a token this side controls, a button offers the intercept. It
is a melee attack at −5 initiative. Its card says "stopped" when the
damage reaches the mover's Body.

**Barriers** (SR5 p. 197):
- Walls carry a material, by kind or set in the property bar. Buildings
  and city maps are brick.
- A shot through one gets through when its DV is at least the armor
  modified by AP. The DV then loses the boxes the barrier takes.
- A target hidden behind it gets no defense test, only its cover's dice.
- Glass does not hide the target.

**Rams and crashes** (SR5 p. 201-203):
- A vehicle on the map rams a token. The DV comes from its Body and the
  metres it moved this turn, at AP −6. The rammer gets its own card for
  half.
- The console's ⋯ menu crashes a vehicle: it and everyone aboard resist
  its Body at AP −6.

**Chases** (SR5 p. 203-205):
- The GM starts one in the side panel: Speed or Handling, the terrain,
  and each pursuer's range band.
- Drivers act from the rigger console: catch up, break away, cut off,
  ram and stunt.
- Each action is a card. The GM's app moves the ranges by the hits over
  the terrain, up to the vehicle's Acceleration.

**What only the GM's app applies:** initiative a maneuver or a shake-up
cost, chase ranges, and follow-up cards for tokens a player cannot see.
Every follow-up has a fixed id, so the attacker's app and the GM's never
make it twice, and one called off stays off.

## 7. Not yet

- A grenade's timer and the motion-sensor glitch; "chunky salsa" in a
  confined space; several blasts at once.
- Shooting into a melee hitting the attacker's friends.
- Run & Gun's ammo-specific called shots, martial-arts techniques and
  team maneuvers.
- Rigger 5.0's advanced chase rules (Speed values, off-optimum
  thresholds); the core chase is built.
- A specialised Pilot program for a biodrone's stirrup.
- The damage a barrier takes is not tracked: the GM draws the holes.
