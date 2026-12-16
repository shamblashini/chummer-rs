# Combat on the battle map

**Status:** being built (December 2026). This covers ranged combat,
melee, movement, drones and riggers, and vehicles and passengers. Magic
and the Matrix come later.

The rules the code follows are in [`combat-rules.md`](combat-rules.md).
That file is a digest of SR5 Core, Run & Gun and Rigger 5.0, with
citations.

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
