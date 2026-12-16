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

**Blasts:** every token in a placed blast resists the DV for its
distance.

**The map** holds visibility, light, wind and glare, and standing
modifiers switched on and off.

**The rigger console** is its own window. Per vehicle it shows:
- the control mode and RCC slaving;
- the damage and matrix tracks;
- the pools with what blocks them;
- weapons with ammunition, Aim and Reload;
- Deploy.

A group attack sends the picked drones at one target.

## 7. Not yet

- **Suppressive fire:** the zone and its Reaction + Edge tests. The mode
  can be picked, but it resolves as a normal attack.
- **Multiple attacks:** split pools against several targets with one
  action.
- **Shotgun spreads, chokes and scatter for thrown grenades.** The blast
  lands where clicked.
- **Run & Gun options:** called-shot locations, combat maneuvers and
  ammo-specific called shots. A GM can add their effect as a term.
- **Vehicle maneuvers:** ramming, chases and crashes.
- **Barriers:** shooting through a barrier and its damage.
- **Interception and grappling.**
