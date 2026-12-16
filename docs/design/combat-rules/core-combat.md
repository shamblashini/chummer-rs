# SR5 Combat Rules Digest: ranged, melee and movement for characters

Scope: initiative, actions, ranged and melee attacks, defense, damage, movement, Edge, glitches. Magic, Matrix and vehicle/rigging rules are out of scope; they are mentioned only where they touch character combat.

**Sources**
- **SR5**: *Shadowrun 5e Core Rulebook, 2nd Printing*. Citations use the printed book page. PDF page = book page + 2.
- **Errata**: *E-CAT2700E SR5 Errata* (current as of 02/07/2014).
- **SRM FAQ**: *Shadowrun Missions Combined FAQ v1.3* (27 Jan 2019). It says itself that these are Missions organised-play rulings, NOT official errata (FAQ p.4). Its rulings are labelled "SRM ruling".

**Conventions**
- "DP" means dice pool.
- "[X]" means a limit of X.
- "(N)" after a test means threshold N.
- "ceil" means round up; "floor" means round down.
- "AMBIGUOUS:" marks a place where the text is unclear or contradicts itself; the best reading follows it.

---

## 0. General test mechanics that combat relies on

| Rule | Mechanic | Cite |
|---|---|---|
| Hit | Each die showing 5 or 6. | SR5 p.44-45 |
| Limit | Hits counted cannot exceed the limit. Weapon attacks use the weapon's Accuracy as the limit. Unarmed attacks, and tests that add a skill to a defense, use the Physical limit. Tests made of attributes only (standard defense, damage resistance, surprise) have no limit. | SR5 p.46-47, 168, 173-174, 191 |
| Inherent limits | Physical = ceil((STR×2 + BOD + REA) / 3). Mental = ceil((LOG×2 + INT + WIL) / 3). Social = ceil((CHA×2 + WIL + Essence rounded up) / 3). | SR5 p.101 |
| Defaulting (no skill) | Roll the attribute only, with −1 DP. Combat skills can default. | SR5 p.130, example p.57 |
| Opposed test | The attacker wins only with more hits than the defender. A tie goes to the defender, except for a grazing hit (see §5.1). | SR5 p.172-173 |
| Glitch / critical glitch | See §9. | SR5 p.45-46 |

---

## 1. Initiative

### 1.1 Combat Turn structure (SR5 p.158-160)
- One Combat Turn lasts 3 seconds; 20 Combat Turns make 1 minute.
- **Step 1:** everyone rolls Initiative.
- **Step 2:** start an Initiative Pass. The highest score acts first.
- **Step 3:** the acting character declares (3A) and then resolves (3B) its actions. A character holding a Delayed Action may cut in at this point.
- **Step 4:** continue down the order until everyone with a score above 0 has acted. Then subtract 10 from every score. Anyone still above 0 acts in another pass.
- **Step 5:** when every score is 0 or less, start a new Combat Turn and roll again.

### 1.2 Score (SR5 p.159, table p.159, p.101)
- Physical Initiative = (REA + INT) + Initiative Dice d6. The base is 1D6; augmentations add dice.
- For reference only: Astral = INT×2 + 2D6. Matrix AR = REA+INT + 1D6. Cold-sim VR = DP+INT + 3D6. Hot-sim VR = DP+INT + 4D6. Rigging AR = REA+INT + 1D6.
- **Maximum dice:**
  - Edge "Blitz" sets the dice to 5D6 for one Combat Turn (SR5 p.56, 159, 161).
  - SRM ruling: Initiative Dice can never exceed 5D6. Drugs can raise them up to that cap unless an item says it cannot be stacked (SRM FAQ p.78).
- **Ties:** compare Edge, then Reaction, then Intuition; the higher acts first. If still tied, flip a coin. The GM may instead let tied characters act at the same time (SR5 p.159).
- **Timed items** (grenade timers and similar) always act last on a tied score (SR5 p.161).

### 1.3 Passes and the −10 rule (SR5 p.159-160)
- Everyone acts in pass 1, even with a score of 0 or less.
- After each pass, every score goes down by 10. Only characters with a score above 0 get an Action Phase in later passes.
- A character at 0 or below still gets one Free Action per pass and may still defend, including the free standard Defense test (SR5 p.160).
  - AMBIGUOUS: this conflicts with interrupt defenses; see §1.6.

### 1.4 Changing Initiative mid-turn (SR5 p.160-161)
- **Initiative attribute changes** (augmentation switched on, spell, and so on): add or subtract the difference to the current score immediately.
- **Initiative Dice increase:** roll the extra dice now and add them to the current score.
- **Initiative Dice decrease:** roll the lost dice now and subtract them from the current score.
- **Wound modifiers** apply to the Initiative attribute, so the score drops at once when the wound is taken. This can reorder the current pass, but it never gives anyone an extra action (SR5 p.160, 170).
- **Late entry:** a character joining an ongoing fight rolls normally, then subtracts 10 for each Initiative Pass already completed (SR5 p.161).
- **Score loss from attacks:**
  - Electricity damage: −5 (§5.9).
  - Called Shot "Shake Up": −5 (§5.7).
  - If a reduction takes the score below 0, the victim loses its last Action Phase for that pass. If the victim has no score left, the reduction applies at the start of the next turn (SR5 p.171, 196).

### 1.5 Delaying (SR5 p.161)
- **Declaring:** a Delayed Action is declared in Step 3A of any of the character's passes, and can be carried over into later passes.
- **Acting at another score:** the character declares it is acting at a specific lower score when that score comes up. It may act before, after, or at the same time as the character whose score that is.
  - **Every action taken this way gets −1 DP.**
  - AMBIGUOUS: the text attaches the −1 to cutting in at another character's score. Best reading: apply −1 DP to every action taken from a Delayed Action. The book's example does this.
- **Ties among delayers** are broken like Initiative ties.
- **Score while delaying:** the delayer keeps its original score. If it has not acted by the end of the pass, its score still drops by 10.
- **Acting after the last character:** this is allowed as long as it happens before the pass ends. If several characters want to go last, they act in reverse score order (the highest score goes last). On a tie they act at the same time or keep delaying.
- **Delaying into the next pass:** the character may act first in the next pass. Its own score still decides how many Action Phases it has.
- **Charge defense:** a defender with a Delayed Action ready against a charging attacker gets +1 to its defense (SR5 p.189).

### 1.6 Interrupt actions and their Initiative costs (SR5 p.167-168, 188, 191-192)

| Interrupt | Score cost | Effect | Usable against |
|---|---|---|---|
| Full Defense | −10 | +WIL to **every** Defense test for the rest of the Combat Turn. Stacks with Dodge, Parry and Block. Also adds to the Reaction+Edge test against Suppressive Fire. | Any attack, ranged or melee (SR5 p.168, 188, 191) |
| Dodge | −5 | Defense = REA+INT+Gymnastics [Physical], for one Defense test only. | Melee (SR5 p.188, 191) |
| Parry | −5 | Defense = REA+INT+melee weapon skill [Physical], for one test. Needs a weapon of that skill in hand. Bonus dice such as a weapon focus may be added (Errata moved this sentence from Block to Parry; already in the 2nd printing). | Melee (SR5 p.168, 191-192) |
| Block | −5 | Defense = REA+INT+Unarmed Combat [Physical], for one test. Hands must be empty. | Unarmed or melee attacks (SR5 p.192) |
| Hit the Dirt | −5 | Under Suppressive Fire, after the Free Action is used up: go prone and skip the Reaction+Edge test. The character counts as prone on its next Action Phase. | Suppressive Fire (SR5 p.168, 180) |
| Intercept | −5 | Make a melee attack out of turn against an opponent moving past within 1 m + 1 m per point of Reach, or leaving melee (§6.6). | Movement (SR5 p.168, 194) |

**Interrupt rules**
- An interrupt happens outside the normal order and does not use up the character's Action Phase. The score drops at the moment the interrupt is taken (SR5 p.167).
- The character "must have enough Initiative Score left" to pay the cost (SR5 p.167, 168).
- Interrupts can be taken before the character's first Action Phase only if it is not surprised (SR5 p.167).
- AMBIGUOUS: "enough Initiative Score left" sits beside "unless they reduce their Initiative Score below 0". The p.191 example shows a character at −9 who cannot Parry.
  - Best reading for code: allow an interrupt only if current score ≥ cost. Paying the cost can take the score to exactly 0, which ends the character's remaining Action Phases.
  - Offer a GM option for "score > 0 is enough", which lets the score go negative.
- AMBIGUOUS: the Dodge entry on p.168 says "incoming attacks". However, Ranged Defense on p.188 lists only standard defense and Full Defense against ranged attacks, and p.191 calls Dodge a melee defense. Best reading: Dodge, Parry and Block are melee-only.

### 1.7 Seizing the Initiative (Edge)
- Spend 1 Edge. The character goes to the top of the order for the whole Combat Turn, in every pass.
- If several characters seize, they act first among themselves in score order.
- The character returns to normal order at the start of the next turn (SR5 p.56, 160-161).

---

## 2. Actions

### 2.1 Action economy (SR5 p.158, 163-167)
- **In each Action Phase:** two Simple Actions OR one Complex Action, plus one Free Action.
- **Free Action timing:** the Free Action can be used during the character's own phase or later in the same pass. It can be used before the character's first Action Phase only if it is not surprised (SR5 p.163-164). The GM may allow more than one Free Action if reasonable.
- **One attack per phase:** of two Simple Actions, only one may be an attack action (SR5 p.165).
  - Fire Weapon, Throw Weapon and Fire Bow cannot be combined with another attack action in the same phase (SR5 p.165-166, 178-179).
  - SRM ruling: "one attack action" means any offensive act against anyone (gun, grenade, spell, poison and so on). The only way to make more attacks is the Multiple Attacks Free Action (SRM FAQ p.32).
- **Movement** is declared in the declare-actions step. The distance cannot be raised after declaring; it can be shortened or redirected. Movement penalties apply even if the full distance is not used (SR5 p.163).
- Interrupt actions: see §1.6.

### 2.2 Action list (combat-relevant)

| Action | Type | Notes | Cite |
|---|---|---|---|
| Call a Shot | Free | Must go with a Fire Weapon, Throw Weapon or Melee Attack. −4 DP. See §5.7. | SR5 p.163, 195 |
| Change Linked Device Mode | Free | Smartgun fire mode or choke through DNI or a smartlink. | SR5 p.163 |
| Eject Smartgun Clip | Free | Needs a smartgun. Inserting the new clip is still a Simple Action. | SR5 p.164 |
| Drop Object | Free | Both hands with one action. | SR5 p.163 |
| Drop Prone (or kneel) | Free | Not allowed while surprised. | SR5 p.164 |
| Gesture | Free | An observer unfamiliar with the gesture rolls Intuition (2). | SR5 p.164 |
| Multiple Attacks | Free | Split the DP. See §3.10. | SR5 p.164, 196 |
| Run | Free | Needed in each pass in which the character counts as running. | SR5 p.162, 164 |
| Speak/Text/Transmit Phrase | Free | One short phrase. | SR5 p.164 |
| Change Device Mode / Change Gun Mode | Simple | Fire mode or shotgun choke. Free with a linked smartgun (SR5 p.165), or with a wireless firearm plus DNI (SR5 p.424, 433). | SR5 p.164-165 |
| Fire Weapon: SS, SA, BF, FA(6) | Simple | No other attack action in the same phase. Two guns: add Multiple Attacks; off-hand penalty applies. BF = 3 rounds, FA simple = 6 rounds. | SR5 p.165, 178-179 |
| Fire Bow | Simple | Nocking is a separate Reload action (Simple). | SR5 p.165, 163 |
| Insert Clip | Simple | Only after the old clip is removed. | SR5 p.165 |
| Remove Clip | Simple | | SR5 p.166 |
| Observe in Detail | Simple | Perception test. | SR5 p.165 |
| Pick Up / Put Down Object | Simple | | SR5 p.165 |
| Quick Draw | Simple | See §2.4. | SR5 p.165 |
| Ready/Draw Weapon | Simple | Draw, unsheathe or pick up. Non-holstered weapons may need a Complex Action (GM). Small throwing weapons: ready ceil(AGI/2) per action. Wireless forearm snap-blades, extendable baton, telescoping staff and hidden arm slide make this a Free Action. | SR5 p.165, 181, 422-423, 432 |
| Reload, removable clip | Simple | See §2.3. | SR5 p.163 |
| Stand Up | Simple | A wounded character must pass Body+Willpower (2), with wound modifiers applied. | SR5 p.166 |
| Take Aim | Simple | See §2.5. | SR5 p.166 |
| Take Cover | Simple | Grants the cover defense bonus. Not allowed while surprised. | SR5 p.166, 190 |
| Throw Weapon | Simple | No other attack action. Several readied throwing weapons can be thrown with Multiple Attacks, at Short or Medium range only. | SR5 p.166 |
| Use Simple Device | Simple | Includes radio-detonating a device without DNI. | SR5 p.166, 161 |
| Fire Weapon: FA(10) | Complex | 10 rounds. Two guns: add Multiple Attacks. | SR5 p.167, 179 |
| Fire Semi-Auto Burst (SB) / Long Burst (LB) | Complex | SB = 3 rounds, LB = 6 rounds. Multiple Attacks only against targets at Short or Medium range. | SR5 p.167, 179 |
| Suppressive Fire | Complex | 20 rounds. See §3.8. | SR5 p.179 |
| Fire Mounted/Vehicle Weapon | Complex | Gunnery skill (out of scope). | SR5 p.167, 183 |
| Load and Fire Bow | Complex | Or the reverse order, if the bow was already readied. | SR5 p.167 |
| Melee Attack | Complex | Multiple Attacks against targets in melee range. | SR5 p.167 |
| Reload, other methods | Complex | See §2.3. | SR5 p.163, 167 |
| Sprint | Complex | See §7. | SR5 p.162, 167 |
| Use Skill | Complex | Includes Melee Teamwork, breaking a grapple, and dodging past interceptors. | SR5 p.167, 188, 194-195 |
| Block / Dodge / Parry / Hit the Dirt / Intercept / Full Defense | Interrupt | See §1.6. | SR5 p.168 |

### 2.3 Reloading table (SR5 p.163)

| Method (stat code) | Result | Action |
|---|---|---|
| Removable clip (c) | Remove OR insert a clip | Simple each |
| Speed loader | Fully load a revolver | Complex |
| Fill clip | Put AGI rounds into a clip | Complex |
| Break action (b) | Insert 2 rounds | Complex |
| Belt fed (belt) | Remove or insert a belt | Complex |
| Fill belt/drum | Put AGI rounds in | Complex |
| Internal magazine (m) | Insert AGI rounds | Complex |
| Muzzle-loader (ml) | Load 1 tube | Complex |
| Cylinder (cy) | Insert AGI rounds | Complex |
| Drum (d) | Remove or insert a drum | Complex |
| Bow | Nock 1 arrow | Simple |

- Modern crossbows reload themselves and hold 4 bolts in an internal magazine (SR5 p.183).
- A full clip swap is Remove (Simple) plus Insert (Simple), or Eject (Free with a smartgun or wireless+DNI) plus Insert (Simple) (SR5 p.164-166, 424).

### 2.4 Quick Draw (SR5 p.165, 432)
- **Eligible weapons:** pistol-sized weapons or small throwing weapons, in a holster, sheath or sling.
- **Test:** Simple Action, (Weapon skill) + REA [Physical] (3).
  - Quick-draw holster: threshold 2. It holds weapons up to machine-pistol size.
  - Hidden arm slide: threshold 2.
- **Success:** draw and fire in the same Simple Action.
- **Failure:** the weapon is drawn but not fired.
- **Glitch:** the weapon sticks or is dropped, and no further actions are allowed.
- **Critical glitch:** the weapon is fumbled out of reach or discharges in the holster (GM's call).
- **Two weapons:** split the pool and apply the off-hand penalty.

### 2.5 Take Aim (SR5 p.166, 176, 178)
- Each Take Aim (Simple) gives +1 DP **or** +1 Accuracy on the next attack.
- **Stacking:** aims stack up to ceil(WIL/2) in total, and can carry across phases and turns.
- **Losing the aim:** all aim bonuses are lost if the character takes any other action, even a Free Action, before attacking.
- **Image magnification or scope:** the first Take Aim only switches the device on; it gives no other bonus. The Range category then shifts by one (§3.3).
- **With a smartgun:** each aim action grants both bonuses (SR5 p.178).
  - AMBIGUOUS: this probably means +1 DP **and** +1 Accuracy per aim action, still capped at ceil(WIL/2) actions.
- A Take Aim resets progressive recoil (see §3.5).

---

## 3. Ranged attacks

### 3.1 The test (SR5 p.173)
- **Attack:** Weapon Skill + AGI ± modifiers [Accuracy, modified].
- **Defense:** REA + INT ± modifiers (no limit).
- **Order of resolution:**
  1. Declare (attack, and the defender's defense choice).
  2. Attack roll.
  3. Defense roll.
  4. Net hits are added to DV.
  5. Resist damage.
  6. Apply damage (SR5 p.173).
- **Accuracy modifiers:**
  - Take Aim: +1 each.
  - Smartgun with a smartlink: +2 (SR5 p.433).
  - Laser sight: +1, not cumulative with a smartlink (SR5 p.432).
  - Tracer: +1 when firing more than one round in a phase. Cumulative with a laser sight, not with a smartgun (SR5 p.434).
  - Shotgun spread at Long or Extreme range: −1 (§3.9).
  - Broken or damaged weapon: −1, minimum 1 (SR5 p.168).
  - Improvised ranged weapon: Accuracy 3 (SR5 p.168).
- **Ammo:** the ammo modifiers add to the weapon's DV and AP (SR5 p.434). See §5.8.

### 3.2 Range categories and modifiers (Range Table, SR5 p.185)

The modifier is +0 at Short, −1 at Medium, −3 at Long and −6 at Extreme. Range is an *environmental* modifier and is combined under the rule in §3.3. Distances are in meters.

| Weapon | Short | Medium | Long | Extreme |
|---|---|---|---|---|
| Taser | 0–5 | 6–10 | 11–15 | 16–20 |
| Hold-out pistol | 0–5 | 6–15 | 16–30 | 31–50 |
| Light pistol | 0–5 | 6–15 | 16–30 | 31–50 |
| Heavy pistol | 0–5 | 6–20 | 21–40 | 41–60 |
| Machine pistol | 0–5 | 6–15 | 16–30 | 31–50 |
| SMG | 0–10 | 11–40 | 41–80 | 81–150 |
| Assault rifle | 0–25 | 26–150 | 151–350 | 351–550 |
| Shotgun (flechette/shot) | 0–15 | 16–30 | 31–45 | 45–60 (AMBIGUOUS: typo; use 46–60) |
| Shotgun (slug) | 0–10 | 11–40 | 41–80 | 81–150 |
| Sniper rifle | 0–50 | 51–350 | 351–800 | 801–1,500 |
| Light machinegun | 0–25 | 26–200 | 201–400 | 401–800 |
| Medium/Heavy machinegun | 0–40 | 41–250 | 251–750 | 751–1,200 |
| Assault cannon | 0–50 | 51–300 | 301–750 | 751–1,500 |
| Grenade launcher | 5–50 (min. 5) | 51–100 | 101–150 | 151–500 |
| Missile launcher | 20–70 (min. 20) | 71–150 | 151–450 | 451–1,500 |
| Bow | 0–X | to X×10 | to X×30 | to X×60 |
| Light crossbow | 0–6 | 7–24 | 25–60 | 61–120 |
| Medium crossbow | 0–9 | 10–36 | 37–90 | 91–150 |
| Heavy crossbow | 0–15 | 16–45 | 46–120 | 121–180 |
| Thrown knife | 0–STR | to STR×2 | to STR×3 | to STR×5 |
| Shuriken | 0–STR | to STR×2 | to STR×5 | to STR×7 |
| Standard grenade (thrown) | 0–STR×2 | to STR×4 | to STR×6 | to STR×10 |
| Aerodynamic grenade (thrown) | 0–STR×2 | to STR×4 | to STR×8 | to STR×15 |

**Notes on the table**
- **Machine pistol row:** the raw text extraction jumbles it, but it reads the same as the pistol rows.
- **Bow:** X = the lowest of STR, bow Rating and arrow Rating (SR5 p.423). p.183 says only "the lower of bow or arrow rating" for damage. Use the p.423 version, which is the more specific.
- **Launcher arming distance:** projectiles arm only after 5 m and do not detonate before that. Disabling the safety is Armorer + Logic [Mental] (4, 10 min) Extended (SR5 p.182). Minigrenades: (4, 5 min) (SR5 p.435).
- **Missile launcher minimum:** the table puts it at 20 m with a "*" pointing to the 5 m arming rule.
  - AMBIGUOUS: best reading is that 20 m is the start of Short range and the arming rule (5 m) is what stops detonation.
- **Beyond Extreme:** no shot is possible (implied by the table).

### 3.3 Environmental modifiers (SR5 p.173-175)

| Visibility | Light/Glare | Wind | Range | DP mod |
|---|---|---|---|---|
| Clear | Full light / no glare | None or light breeze | Short | 0 |
| Light rain/fog/smoke | Partial light / weak glare | Light winds | Medium | −1 |
| Moderate rain/fog/smoke | Dim light / moderate glare | Moderate winds | Long | −3 |
| Heavy rain/fog/smoke | Total darkness / blinding glare | Strong winds | Extreme | −6 |
| Two or more conditions at the −6 level | | | | −10 |

**Combining rule (SR5 p.173)**
- Do NOT add the columns together. Take the single most severe condition.
- If two or more conditions are tied for the most severe, move the result up one row (−1 to −3, −3 to −6, −6 to −10).
- Range counts as one of the conditions.
- Conditions are judged at the attacker's position, the target's position and the space between them. For example, a target in total darkness gives −6 even if the attacker stands in light.
- Book examples: Light Fog −1, Dim −3, Moderate Wind −3, Medium Range −1 gives two −3 conditions, so the result moves up to −6. After compensation, two −1 conditions remain, which moves up to −3 (SR5 p.176).
- AMBIGUOUS: whether three or more tied conditions move up more than one row. Text: "bump the modifier up a category" (one row). The −10 row covers "two or more at −6".

**Compensation, applied before combining (SR5 p.175)**

| Gear | Effect |
|---|---|
| Flare compensation | Glare moves two rows up. |
| Image magnification | Range moves one category closer. Needs Take Aim (SR5 p.178). |
| Low-light vision | Partial and Dim light count as Full light. |
| Thermographic vision | Visibility and Light move one row up. Does not help in thermal smoke (SR5 p.174). |
| Tracer rounds (FA only) | Wind below Light winds and Range below Short move one row up. |
| Smartlink | Wind moves one row up. |
| Sunglasses | Glare moves one row up; Light moves one row DOWN. |
| Ultrasound | Visibility moves one row up and Light conditions are ignored, within 50 m. |

**Other conditions**
- Blind fire is −6, the same as Total Darkness, and does not stack with it. If Strong Winds or Extreme range also apply, an additional −4 may be added, which makes −10 (SR5 p.178).
- Melee uses only the Light and Visibility columns. The GM may call it a wash if both sides suffer equally (SR5 p.187).
- SRM ruling: targeting someone through an AR icon you cannot otherwise see counts as −6 blind fire (SRM FAQ p.35).

### 3.4 Situational modifiers, attacker (SR5 p.176-178)

| Situation | DP modifier |
|---|---|
| Firing from cover with an imaging device (smartgun camera around a corner) | −3. With a periscope: −2, or −1 if the periscope is wireless (SR5 p.432; the errata −1 value is already in the 2nd printing). |
| Firing an unmounted weapon from a moving vehicle | −2. A stationary vehicle gives no penalty but may give cover (SR5 p.183). |
| Attacker in melee combat (making a ranged attack) | −3 |
| Attacker running | −2. No penalty when the attacker is sprinting, because sprinting is itself the action (SR5 p.162). |
| Off-hand weapon. Also applies to the whole pool when firing two weapons at once. | −2. Ambidextrous removes it (SR5 p.187). |
| Attacker wounded | −wound modifier |
| Blind fire | −6 (see §3.3) |
| Called shot | −4, plus a Free Action |
| Previously aimed (Take Aim) | +1 DP or +1 Accuracy per aim (§2.5) |
| Wireless smartgun | +1 with a gear smartlink, +2 with an implanted (Essence-paid) smartlink (SR5 p.176, 433) |
| Wireless laser sight | +1 DP, not cumulative with a smartlink (SR5 p.432) |
| Delayed action used | −1 (§1.5) |
| Defaulting (no skill) | −1 |
| Bow, STR below the bow's Rating | −3 per point short (SR5 p.183, 423) |
| Wireless throwing knives or shuriken plus a smartlink | +1 per knife already thrown this turn at the same target. The first throw gets +0 (SR5 p.424). |
| Suppressive-fire zone (anyone in or next to it) | −(suppressor's hits) on all actions (§3.8) |
| Electricity secondary effect | −1 (§5.9) |
| Flash-pak strobe in view | −4. Flare compensation gear: −2. Flare compensation implant: −1. Wireless-subscribed allies take half, rounded down (SR5 p.435). |
| Recoil | see §3.5 |

### 3.5 Recoil (SR5 p.175-176; Errata wording already in the 2nd printing)

**Recoil Compensation (RC)**
- RC = 1 (free point) + ceil(STR/3) + the RC of every gun the character is "prepared to shoot". A gun counts if it is loaded and in hand.
- Weapon RC includes:
  - built-in RC
  - gas-vent rating (1–3)
  - shock pad +1 (rifle, shotgun or heavy weapon stock)
  - bipod +2 when deployed (deploying or folding is Simple; Free if wireless)
  - tripod +6 when deployed
  - folding or other stocks as listed
  - smart firing platform 5
  - gyro mount, which "neutralizes up to 6 points of recoil **and movement** modifiers"
  - (SR5 p.431-433)
- Vehicle-mounted weapon: RC = vehicle Body + the weapon's RC (SR5 p.176).

**Penalty**
- Keep a running count of bullets fired, B. Before rolling, add the bullets about to be fired.
- Recoil penalty = min(0, RC − B).
- With Multiple Attacks, compute the whole recoil penalty from all bullets in the phase, then subtract it **before** splitting the pool (SR5 p.175-176).
- **Two guns:** bullets from both guns count against one shared RC (which includes both guns' RC). Recoil belongs to the character, not to a weapon (SR5 p.175-176).

**Progressive recoil**
- B carries over across Action Phases **and across Combat Turns**.
- B resets to 0 when the character "takes, or is forced into, a Simple or Complex Action other than shooting" (Errata p.2; already in the 2nd-printing text on p.175).
- AMBIGUOUS: the one-gun example on p.176 has a phase of Shoot plus Take Cover, and recoil still carries on; only a later Take Aim resets it.
  - Best reading per the errata text: any non-firing Simple or Complex Action resets B to 0. Apply the reset after that phase's shots are resolved.
  - Free Actions (for example Run) do not reset B.
- **Single Shot (SS) mode:**
  - No progressive recoil: SS shots never carry over between phases (SR5 p.176).
  - Recoil does apply when Multiple Attacks is used, for example SS with two guns: 2 bullets that phase against RC.
  - AMBIGUOUS: whether SS shots add to a B already built up by another gun. Best reading: SS bullets add only within the phase in which they are fired.
- **Suppressive Fire** ignores recoil (SR5 p.179).
- Book examples:
  - RC 5, LB (6 rounds) gives −1; then BF gives −4.
  - Two guns, RC 5: two BF (6 rounds) gives −1; next phase two LB (12 more rounds) gives −13 (SR5 p.177).

### 3.6 Firing modes (SR5 p.178-180, Firing Mode Table p.180)

| Mode | Action | Rounds | Target's defense mod | Notes |
|---|---|---|---|---|
| Single-Shot (SS) | Simple | 1 | 0 | No progressive recoil. Two SS weapons can use Multiple Attacks. |
| Semi-Auto (SA) | Simple | 1 | 0 | Two SA weapons can use Multiple Attacks. |
| Semi-Auto Burst (SB) | Complex | 3 | −2 | SA weapons only. Multiple Attacks at Short/Medium range. |
| Burst Fire (BF) | Simple | 3 | −2 | Multiple Attacks allowed (no range limit stated on p.179). |
| Long Burst (LB) | Complex | 6 | −5 | Multiple Attacks at Short/Medium range (p.167). |
| Full-Auto, Simple | Simple | 6 | −5 | Multiple Attacks allowed. |
| Full-Auto, Complex | Complex | 10 | −9 | Multiple Attacks allowed. |
| Suppressive Fire | Complex | 20 | "Duck or cover" (§3.8) | Ignores recoil. Needs a Full-Auto weapon (implied by p.179). |

**Burst rules**
- Bursts add NO DV in SR5 core. They only give the defense penalty in the table.
- LB and FA-Simple share the −5 row, but LB is a Complex Action.
- Only one firing action is allowed per phase (§2.1).
- **Not enough bullets:**
  - Each bullet short reduces the mode's defense modifier by 1. For example, FA-Complex with 7 rounds gives −6; LB with 5 rounds gives −4.
  - Suppressive Fire that is short loses 1 m of zone width per 2 bullets short, rounded down. For example, 13 rounds is 7 short, so width −3 m, leaving 7 m (SR5 p.180).
- AMBIGUOUS: when a burst is split by Multiple Attacks, the book does not say how rounds and the defense penalty divide between targets.
  - Best reading: total rounds as declared count for recoil. Each target gets the mode's full defense modifier, reduced by bullets short if the rounds per target are fewer than the mode's count.
  - Example: a 6-round LB split over 2 targets gives 3 rounds each, so −5+3 = −2 each.
  - Flag this as a GM option.

### 3.7 Defense-side ranged modifiers

See §4.2.

### 3.8 Suppressive Fire (SR5 p.179-180, p.200 vehicles)

**Zone and attack**
- Complex Action, 20 rounds, ignores recoil.
- The zone is a triangle from the shooter out to a distance the shooter chooses, up to the weapon's maximum range. It is 10 m wide at the far end and 2 m high.
- Attack: Weapon Skill + AGI [Accuracy]. Smartlink, laser sight, tracer and other GM-approved modifiers count. Record the hits; there is no opposed roll.
- **Duration:** until the end of the Combat Turn, as long as the shooter does not move or commit to any other action.

**Effects**
- **Everyone in or next to the zone** takes −(hits) DP on ALL actions, unless they are completely unaware of it (for example an astrally projecting magician).
- **Who must test:** anyone in the zone who is not behind (full) cover or prone, and anyone who moves into or out of it while it lasts.
  - Test: Reaction + Edge (+ WIL if on Full Defense), threshold = the suppressor's hits.
  - Use the **full Edge rating** even if Edge points have been spent this session (but not burned points).
  - On failure the character is hit for the weapon's **base DV** modified by special ammo. Net hits do not add. Resist with Body + Armor as normal.
- **Who is safe:** anyone who stays behind full cover or goes prone. Prone characters still suffer the usual prone modifiers.
- **Avoiding the test:** a character may skip the test by spending its Free Action to go prone. If the Free Action is gone, it can use Hit the Dirt (Interrupt, −5 Initiative).
- **Standing up or moving again** before the suppression ends requires a new test.
- **Overlapping zones:**
  - Only the single highest DP penalty applies.
  - The target tests against every zone and takes damage from each one it fails.
  - The tests suffer the "multiple attacks" defense decay: −1 die per roll after the first.
- **Vehicles (SR5 p.200; Errata p.2 "suppressive fire" wording already in the 2nd printing, p.205):**
  - Passengers get the vehicle's cover bonus.
  - Hit the Dirt does not avoid the attack; it adds the vehicle's Armor to the passenger's resistance.
  - If the DV does not exceed the vehicle's Armor, the passengers are safe.
  - The driver can roll Reaction + Edge to drive the whole vehicle out of the zone.

### 3.9 Shotguns, shot and choke (SR5 p.180-181, 429)
- Listed shotgun stats are for slug rounds, using the Shotgun (slug) range.
- **Shot rounds** use the flechette ammo modifiers (+2 DV, +5 AP) and the Shotgun (flechette) range.
- Changing the choke is a Simple Action, or a Free Action if smartlinked.

| Choke | Range | DV mod | Accuracy mod | Target defense | Max targets / spread |
|---|---|---|---|---|---|
| Narrow | all | 0 | 0 | −1 | 1 |
| Medium | Short | −1 | 0 | −3 | 2 within 2 m |
| Medium | Medium | −3 | 0 | −3 | 3 within 4 m |
| Medium | Long | −5 | −1 | −3 | 4 within 6 m |
| Medium | Extreme | −7 | −1 | −3 | 6 within 8 m |
| Wide | Short | −3 | 0 | −5 | 2 within 3 m |
| Wide | Medium | −5 | 0 | −5 | 3 within 6 m |
| Wide | Long | −7 | −1 | −5 | 4 within 9 m |
| Wide | Extreme | −9 | −1 | −5 | 6 within 12 m |

- Medium and Wide spreads cannot be combined with Called Shots.
- One attack roll covers all the targets.
- AMBIGUOUS: each target presumably makes its own Defense test against that single roll.

### 3.10 Multiple Attacks / split pool (SR5 p.164, 196; Errata p.2 already in the 2nd-printing text)
- Free Action, combined with Fire Weapon, Throw Weapon, Melee Attack or a spell action.
- **Pool:** build the full pool with all modifiers, including wounds, environment, situation and the **total recoil** of every bullet fired. Then split it as evenly as possible between the attacks. Each attack is resolved separately.
- **Edge:** Edge dice are added before the split. One Edge use can re-roll dice in every sub-pool.
- **Maximum attacks per phase** = ½ of the attacker's Combat Skill.
  - AMBIGUOUS: rounding is not stated. Use floor, minimum 1 if the skill ≥ 1. Note that a skill of 1 then allows only 1 attack.
- **What it covers:** one weapon making several attacks, two weapons, or several thrown weapons (thrown only at Short or Medium range).
- **Two-weapon attacks:** apply −2 off-hand to the total pool (SR5 p.178).
- Glitch chances rise as the sub-pools get smaller, because the glitch rule is checked per roll.

### 3.11 Grenades, launchers, rockets and scatter (SR5 p.181-183, 435)

**Attack tests**
- **Thrown grenade:** Throw Weapon (Simple). Throwing Weapons + AGI [Physical] (3). Range, environmental and situational modifiers apply.
- **Launched grenade, rocket or missile:** Fire Weapon (Simple). Heavy Weapons + AGI [Accuracy] (3).
- **Hitting the spot:** 3 or more hits means the projectile lands exactly where intended.
  - AMBIGUOUS: the text says "three hits ... no scatter" and also uses "(xD6 − hits)" for scatter. Best reading: hits ≥ 3 means no scatter. Otherwise roll scatter and subtract ALL hits from the distance. If the distance is ≤ 0, it lands on target.
  - Extra hits never add DV.

**Scatter**
- Direction: roll 2D6 on the Scatter Diagram. 7 means straight on past the target, along the line of fire. 2 or 12 means back toward the attacker. The other results fan out around the clock.
  - Layout: 6 and 8 at about ±30°, 5 and 9 at ±60°, 4 and 10 at ±90°, 3 and 11 at ±120–150°.
  - AMBIGUOUS: exact angles. Best reading: 11 directions spaced evenly, about 32.7° apart, with 7 forward, 2 and 12 both pointing straight back, odd values on one side and even on the other in sequence.
- Distance:

| Projectile | Scatter distance |
|---|---|
| Standard grenade | 1D6 − hits meters |
| Aerodynamic grenade | 2D6 − hits |
| Grenade launcher | 3D6 − hits |
| Missile launcher | 4D6 − hits |
| Rocket launcher | 5D6 − hits |

- **Airburst link** (a launcher accessory; needs wireless and the wireless trigger): each net hit removes 2 m of scatter instead of 1 (SR5 p.431).
- **Wireless link trigger** "also reduces scatter" by an amount that is not given (SR5 p.181-182).
  - AMBIGUOUS: no number is given. Best reading: the airburst ×2 applies only with an airburst link. Otherwise the wireless trigger gives no number; leave it as a GM option.

**Triggers (SR5 p.181-182)**
- **Timer:** detonates "in the next Combat Turn on the Initiative Score in which it was thrown minus 10", whatever happens to the thrower's score afterwards.
  - AMBIGUOUS: "next Combat Turn" contradicts "score − 10", which is the next pass. Best reading: it detonates at (thrower's score at the time of the throw − 10), in the next pass if that score is above 0; otherwise at the start or end of the next turn (GM). Timed items lose ties.
- **Motion sensor or impact:**
  - Uses the normal ranged attack rules. On a miss (no net hits), it scatters the full amount and explodes.
  - Glitch: no detonation on impact; double the scatter, then explode.
  - Critical glitch: detonates on the thrower (it misfires at launch).
- **Wireless link:**
  - With DNI: detonate with a Free Action (called "Change Wireless/Linked Device Mode"). This reduces scatter.
  - Without DNI: a Simple Action in the next or a later Action Phase, with no scatter reduction.
  - All grenades, rockets and missiles allow the wireless trigger even without DNI (SR5 p.435-436).
  - Radio detonation counts as a Use Item action (SR5 p.161).

**Blast (SR5 p.182-183, table p.435)**

| Item | DV | AP | Blast |
|---|---|---|---|
| Flash-bang grenade | 10S | −4 | 10 m radius, no fall-off |
| Fragmentation grenade | 18P (f) | +5 | −1 DV per meter |
| High-explosive grenade | 16P | −2 | −2 per meter |
| Gas grenade | as chemical | — | 10 m radius, lasts about 4 turns |
| Smoke / thermal smoke | — | — | 10 m (radius in the table; the text says diameter). Visibility smoke penalties; thermal smoke also defeats thermographic vision. About 4 turns. |
| Anti-vehicle rocket | 24P | −4 (−10 vs vehicles and barriers) | −4 per meter |
| Fragmentation rocket | 23P (f) | +5 | −1 per meter |
| HE rocket | 21P | −2 | −2 per meter |
| Missile | as rocket | | |

- The DV at a target = base DV − (Blast × distance in meters from the blast point).
- **Defense against area attacks:** the Defense Modifiers table gives "Targeted by area-effect attack −2" (grenades, rockets, missiles, area spells) (SR5 p.189-190).
  - AMBIGUOUS: core never states what a Defense test against a location-targeted blast achieves.
  - Best reading: each character in the blast may roll REA+INT −2 (plus other modifiers) against the attacker's hits. Each net defense hit... is not described anywhere.
  - Simplest consistent implementation: there is no defense test for characters caught in a blast; damage = DV at distance, resisted by Body + Armor (AP applies).
  - Offer a GM option: a Defense test at −2 versus the attack hits; success halves or avoids the damage.
- **Confined space ("chunky salsa"):**
  - If the walls hold (check Destroying Barriers), the blast rebounds.
  - A character hit by both the outgoing and the rebounding wave takes the **sum** of the two DVs.
  - This can repeat off every surface (SR5 p.183). It is complex; GM territory.
- **Multiple simultaneous blasts** (same Initiative Score, same target):
  - DV = highest DV + ½ of the lower DV(s).
  - AP = the best AP, improved by 1 for each additional explosion (SR5 p.183).
  - SRM ruling for 3+ blasts (for example an SB from a grenade launcher): full + ½ + ¼ + … (each halved, rounded down, until 0). AP improves by 1 per explosion that still adds damage.
    - Example: 3× HE = 16+8+4 = 28P, AP −4.
    - Example: 5× HE = 16+8+4+2+1 = 31P, AP −6. A 6th adds nothing.
    - Grenade types cannot be mixed (SRM FAQ p.78-79).
- **Explosives touching their target:** the target's armor is halved; otherwise the explosive has AP −2 (SR5 p.436).
- **Barrier destroyed by an explosion:** it creates shrapnel with DV = explosive DV − Structure and Blast −1 per meter (SR5 p.436).

### 3.12 Other projectiles
- **Bows (SR5 p.183, 423):**
  - DV (R+2)P, AP −(R/4), Accuracy 6.
  - R = the lowest of bow Rating, arrow Rating and STR (p.423).
  - −3 DP per point of STR below the bow Rating.
  - Maximum Rating 10.
- **Crossbows:** Light Accuracy 7, 5P, AP −1. Medium Accuracy 6, 7P, AP −2. Heavy Accuracy 5, 10P, AP −3. Internal magazine of 4 (SR5 p.183, 423-424).
- **Throwing knife / shuriken:** Accuracy = Physical limit, (STR+1)P, AP −1. Ready ceil(AGI/2) per action (SR5 p.165, 424).
- **Tasers:** flat AP −5, electricity damage (§5.9), Pistols skill (SR5 p.424). Defiance EX Shocker in melee: Accuracy 3, 8S(e), Reach 0.

### 3.13 Shooting into melee (SR5 p.190)
- The target in melee gets −3 defense (§4.2). The attacker takes no penalty for firing into the melee.
- If the target out-rolls the attacker, each of the **attacker's allies** in that melee must make a Defense test against the attacker's original hits, with the same penalties (including −3).
- If several are hit, resolve damage separately.
- In a free-for-all, the GM picks who is hit, either at random or by judgment.

### 3.14 Barriers and shooting through cover (SR5 p.190, 197-198)

**Tie against a target in cover:** the attack hits the cover. If it penetrates the barrier, damage still goes through to the target.

**Target completely hidden behind a barrier**
- The attacker takes −6 blind fire.
- The defender counts as **unaware**: no Defense test. Its defense pool is only the cover bonus (SR5 p.189).
- A transparent barrier gives no cover and no blind fire penalty, but the shot must still penetrate it.

**Penetration**
- If modified DV ≤ barrier Armor (after AP), the shot is stopped and does nothing.
  - The "does not exceed" wording appears on p.197. The p.198 example has DV 12 against Armor 12 punching through.
  - AMBIGUOUS: best reading per the p.198 worked example: the shot penetrates if DV ≥ Armor.
- If it penetrates:
  - The barrier first rolls Structure + Armor against the DV and takes the unresisted damage. If that exceeds its Structure, the rest goes through (SR5 p.197).
  - For penetrating weapons (bullets, pointed swords), the barrier instead takes 1 box: 2 boxes for 3 bullets, 3 for 6, 4 for 10. Subtract that from the DV that reaches the target (SR5 p.198).
- **Barrier ratings (Structure / Armor):**

| Barrier | Structure | Armor |
|---|---|---|
| Fragile (glass) | 1 | 2 |
| Cheap (drywall, door) | 2 | 4 |
| Average (furniture, ballistic glass) | 4 | 6 |
| Heavy (tree, hardwood, light post) | 6 | 8 |
| Reinforced (security door, armored glass) | 8 | 12 |
| Structural (brick, plascrete) | 10 | 16 |
| Heavy structural (concrete, metal beam) | 12 | 20 |
| Armored/reinforced (reinforced concrete) | 14 | 24 |
| Hardened (blast bunker) | 16+ | 32+ |

- A barrier has Structure boxes per m² (about 10 cm thick).
- **Destroying barriers:**
  - The attack is unopposed; hits add DV. It can only miss on a critical glitch.
  - DV adjustment: melee and spells unchanged; explosives in contact ×2; AV rocket ×2; bullets use the penetration rule.
  - Barriers ignore Stun.
  - Damage ≥ Structure makes a hole of 1 m² per full Structure increment (SR5 p.197-198).
- **Body as a shield:** use Body as Structure, with its own Armor. The holder takes −(the shield's Body − holder STR) to AGI and REA (SR5 p.198).
  - AMBIGUOUS: the text says "difference". Use max(0, the shield's Body − holder STR).

---

## 4. Defense

### 4.1 Options (SR5 p.173, 188, 190-192)
- **Standard:** REA + INT. It is free, has no limit, and can be used any number of times. It is also available at a score ≤ 0.
- **Full Defense:** +WIL for the rest of the turn. Interrupt, −10 (§1.6). Works against ranged and melee, and stacks with Dodge, Parry and Block.
- **Dodge / Parry / Block:** add the skill to one Defense test; the Physical limit then applies. −5 Initiative. Melee only.
  - AMBIGUOUS: the Physical limit with Full Defense plus a skill. Apply the limit whenever a skill is in the pool (as in the p.191 example).
- **Unaware / surprised:** no Defense test; treat the attack as a Success Test (§4.3).
- **Stationary or inanimate targets** still get a defense pool equal to their cover bonus if in Partial or Good cover (SR5 p.188).

### 4.2 Defense Modifiers Table (SR5 p.189-190)

| Situation | Defense DP |
|---|---|
| Defender inside a moving vehicle | +3 |
| Defender prone | −2. Applies against melee, and against ranged attacks **only** from 5 m or closer. |
| Defender unaware of the attack | No defense |
| Defender wounded | −wound modifier |
| Attacker has longer Reach | −1 per point of net Reach (melee) |
| Defender has longer Reach | +1 per point of net Reach (melee) |
| Defender receiving a charge (has a Delayed Action ready) | +1 |
| Defender has already defended since its last Action Phase | −1 per previous defense (cumulative) |
| Flechette shotgun, narrow spread | −1 |
| Flechette shotgun, medium spread | −3 |
| Flechette shotgun, wide spread | −5 |
| Full-Auto (Complex, 10 rounds) | −9 |
| Long Burst, or Full-Auto (Simple, 6 rounds) | −5 |
| Burst Fire or Semi-Auto Burst | −2 |
| Defender in melee targeted by a ranged attack | −3 |
| Defender running | +2 |
| Defender/target has Good Cover (more than 50% hidden; Take Cover action) | +4 |
| Defender/target has Partial Cover (25–50% hidden; Take Cover action) | +2 |
| Targeted by an area-effect attack | −2 |
| Electricity secondary effect | −1 (§5.9) |
| On Full Defense | +WIL |
| Dodge / Parry / Block | +Gymnastics / weapon skill / Unarmed Combat |

**Notes on the table**
- **Previous attacks:** the −1 counts defenses made **since the defender's last Action Phase**, not per Combat Turn: "a –1 cumulative modifier for each additional defense roll" (SR5 p.189). The first defense in that window gets 0, the second −1, the third −2, and so on. The count resets when the defender takes its next Action Phase.
  - AMBIGUOUS: a character with no Action Phase left this turn (score ≤ 0) keeps accumulating into the next turn until it acts.
- **Good Cover** also applies to **prone** targets at least 20 m from the attacker, even without the Take Cover action. It applies to ranged attacks and spells.
- Partial cover also applies against Indirect Combat spells.
- **Cover and blind fire** stack against a target that is 100% concealed: the target gets the cover bonus and the attacker gets −6 (SR5 p.190).
- **Defender running vs. p.162:** the Running Modifiers text on p.162-163 instead gives the *attacker* −2 when shooting at a running target and −4 at a sprinting target. The sprint example on p.162 says the sprinter "gains ... Sprinting (−4)".
  - AMBIGUOUS: the two pages describe the same effect from opposite sides. Do not apply both.
  - Best reading: use the Defense table: +2 to a running defender's Defense test, and +4 if it sprinted (taking the p.162 sprint value) against ranged attacks.
  - "Running" here means the defender ran in its previous action, or counts as running this turn (SR5 p.190).
- **Tie against a covered target:** see §3.14.

### 4.3 Surprise (SR5 p.192-194)

**The test**
- Everyone involved rolls Reaction + Intuition (3), no limit.
  - +3 if alerted (for example by a secret Perception test).
  - +6 for ambushers who planned and delayed while lying in wait.
  - Ambushers who can see their targets are automatically not surprised.
- **Failure:**
  - −10 to the Initiative Score, applied when Initiative is rolled, or immediately if the surprise happens mid-turn.
  - The character is surprised until its next Action Phase.
  - It gets **no Defense test** against characters who are not surprised.
  - Spending 1 Edge restores the ability to defend; the −10 still applies (SR5 p.192).
- **Glitch:** a visible startle, such as dropping something (GM's call).
- **Critical glitch:** the character does not act in its first Action Phase. If it enters later, it takes −10 for failing plus −10 for each pass already elapsed.

**Effects of surprise**
- A surprised character cannot attack, defend against, or react to non-surprised characters. This also blocks friendly warnings.
- It may take undirected actions such as readying a weapon (but not firing it).
- It cannot use a Free Action or an Interrupt before its first Action Phase.
- It cannot Take Cover (SR5 p.164, 166-167, 194).
- AMBIGUOUS: p.164 says a surprised character cannot Drop Prone, but p.194 lists "dropping prone" as an allowed undirected action. Best reading: no Drop Prone (the specific action rule) until the character's first Action Phase.
- **Mid-combat surprise:** when unexpected newcomers appear, everyone rolls Surprise again (SR5 p.193-194).

---

## 5. Damage

### 5.1 Resolution (SR5 p.173-174)
1. **Hit check:** if attacker hits > defender hits, the attack hits.
   - On a tie it is a **grazing hit**: no damage, but contact-only effects still apply (poisons, shock gloves, touch spells).
   - Exception: a touch-only melee attack wins ties (SR5 p.187).
2. **Modified DV** = weapon DV (with ammo modifiers) + net hits + Called Shot bonuses (+2 Vitals) + other modifiers.
3. **Modified Armor** = armor value + armor accessories + AP.
   - AP is negative or positive. A positive AP raises armor only if the target is wearing armor.
   - If modified Armor ≤ 0, the armor gives no dice, but Body is never reduced (SR5 p.169).
4. **Damage type:**
   - If the attack is Physical and **modified DV < modified Armor**, it becomes Stun.
   - DV ≥ Armor stays Physical (SR5 p.168, 173).
   - This does not apply to vehicles, which take no Stun (SR5 p.199).
5. **Resistance:** Body + modified Armor (Body only if Armor ≤ 0), plus situational dice (for example nonconductivity against electricity).
   - No limit.
   - Wound modifiers do NOT apply to resistance tests (SR5 p.170).
   - Each hit −1 DV. If DV ≤ 0, there is no damage.
6. **Apply:** 1 box per point of DV. Then check knockdown (§5.6) and special effects.

**Worked examples (SR5 p.174)**
- 8P + 2 net hits = 10P against armor 12 − 1 AP = 11. 10 < 11, so it becomes 10S. Resist with BOD + 11.
- Hand razors (STR 3 + 1 = 4P) + 4 net hits = 8P against armor 9 − 3 = 6. It stays Physical.

### 5.2 Armor (SR5 p.169)
- **Body armor:** only the single highest body-armor piece counts. Body-armor pieces do not stack.
- **Accessories** listed as "+N" (helmet +2, full helmet +3, ballistic or riot shield +6, and so on) add to it.
  - The total accessory bonus is capped at STR.
  - For every 2 full points by which the accessory total exceeds STR: −1 AGI and −1 REA.
  - Example: STR 2 with +6 gives an excess of 4, so −2 AGI and −2 REA. STR 5 with +8 gives an excess of 3, so −1.
  - AMBIGUOUS: whether the excess above STR still counts as armor. Best reading: the bonus that counts is capped at STR, and the penalty applies on top.
- **Specialized protection** adds its full rating only against its own element: Fire Resistance vs fire, Insulation vs cold, Nonconductivity vs electricity, Chemical Protection vs contact chemicals (SR5 p.169, 437).
- **Critter armor (SRM ruling, FAQ p.34):**
  - Armor of the same type as a natural ability adds together, then AP applies.
  - With Hardened Armor plus worn armor, AP comes off the Hardened Armor first, then any remainder off the worn armor.

### 5.3 Condition monitors (SR5 p.101, 169)
- Physical boxes = ceil(BOD/2) + 8.
- Stun boxes = ceil(WIL/2) + 8.
- Augmented Body or Willpower counts; round the final result up (SR5 p.101).
- Overflow capacity = BOD (plus augmentation bonuses) (SR5 p.101).

### 5.4 Wound modifiers (SR5 p.169-170)
- −1 for every 3 filled boxes on **each** track: floor(physical boxes/3) + floor(stun boxes/3). The two tracks are added together and stack with other penalties.
- **Applied to:** every test except those that reduce incoming boxes (damage resistance, toxin resistance, resisting direct combat spells, and so on). Also applied to the Initiative attribute and therefore the score (§1.4).
- **Wounded tests that call for it:** Stand Up (§2.2), stabilization, attacks, defenses, Sprint.

### 5.5 Overflow, unconsciousness and death (SR5 p.101, 170, 197, 209)
- **Stun track full:** each further 2 full boxes of Stun overflow add 1 box of Physical damage.
  - AMBIGUOUS: a full Stun track causing unconsciousness is only implied: "how much Physical and Stun damage they can take before falling unconscious" (SR5 p.101; Dead Man's Trigger p.197). Best reading: a full Stun track = unconscious; a full Physical track = unconscious and dying.
- **Physical track full:** extra boxes go into overflow.
  - If overflow is greater than BOD, the character dies instantly. BOD boxes of overflow is still alive; BOD+1 is dead.
  - While in overflow and not stabilized, take +1 box every BOD minutes.
  - **Stabilize:** First Aid + Logic [Mental] (3) or Medicine + Logic [Mental] (3), with situational modifiers. Each retry is at a cumulative −2 (SR5 p.209).
- **Edge:**
  - Dead Man's Trigger (§8).
  - Burn Edge "Not Dead Yet": the character survives a hit that would kill it, but is badly hurt (SR5 p.57).
- Healing rates are out of scope.

### 5.6 Knockdown (SR5 p.194)
- The character is knocked down automatically if **the boxes of damage taken from one attack, after resistance (Stun or Physical), exceed its Physical limit**, or if it takes **10 or more boxes** from one attack.
  - Knockdown is a forced, free Drop Prone.
  - It does NOT use Body.
- **Gel rounds:** the Physical limit counts as 2 lower for this comparison (SR5 p.194, 434).
- Deliberate knockdown in melee: the Knock Down called shot (§5.7).

### 5.7 Called shots (SR5 p.178, 186-187, 195-196)

Every called shot costs −4 DP plus a Free Action. The GM picks which options are allowed.

| Option | Effect |
|---|---|
| Blast out of Hands | No damage. The item lands (net hits − 1) m away, in a direction away from the shooter. |
| Dirty Trick | With ≥ 1 net hit, the target takes −4 on its next action. |
| Harder Knock | Stun weapon deals Physical; DV unchanged. |
| Knock Down (melee only) | Declare it in Declare Actions. On a hit, if STR + net hits > the defender's Physical limit, the defender falls prone; no damage. The attacker may choose to follow it down (free Drop Prone). On a glitch the attacker also falls. On a critical glitch only the attacker falls. |
| Shake Up | Normal damage, plus the target loses 5 Initiative even if all damage is resisted (as long as it hit). If this takes its score below 0, it loses its last Action Phase this pass. |
| Splitting the Damage | Target must be armored, and the attack's AP must be "less than" the armor (AMBIGUOUS: read it as "the AP does not reduce the armor to ≤ 0"). Damage is split evenly between Physical and Stun, with the odd box going to Stun. If modified DV < modified Armor, the attack deals ½ DV, all Stun. |
| Trick Shot | Out of combat only. Hits become +DP on a later Intimidation test by the attacker or an ally. |
| Vitals | +2 DV. |
| Changing damage type, melee | Against an armored target, use a called shot (Harder Knock or Splitting). Against an unarmored target, use the weapon as a club: Clubs skill, Accuracy 3. A blade used as a club loses all Reach (SR5 p.186). |

- Called shots are not allowed with a Medium or Wide shotgun spread (SR5 p.181).

### 5.8 Ammunition (SR5 p.433-434)

| Ammo | DV mod | AP mod | Special |
|---|---|---|---|
| Regular | — | — | |
| APDS | — | −4 | |
| Explosive | +1 | −1 | On a critical glitch: the shot misses, the shooter resists the weapon's full DV (including +1), and the weapon is destroyed. |
| Flechette | +2 | +5 | Also used for shotgun shot. |
| Gel | +0, Stun | +1 | Damage is Stun. Knockdown limit −2. |
| Hollow point | +1 | +2 | |
| Stick-n-Shock | −2, Stun, electrical | flat −5 (replaces the weapon AP) | Electricity effects (§5.9). |
| Tracer | — | — | Full-Auto weapons only, loaded as every 3rd round. +1 Accuracy when firing more than 1 round in a phase (stacks with a laser sight, not a smartgun). Environmental compensation in §3.3. |
| Injection dart | — | — | Must get ≥ 1 net hit against an unarmored target, or ≥ 3 net hits against an armored one, to deliver the toxin. |
| Assault cannon | — | — | Cannon only. |

- One ammo type per clip, except tracer. Ammo is shared within a firearm class (SR5 p.433).

### 5.9 Special damage types (SR5 p.170-172)

**Electricity**
- Damage is Stun or Physical depending on the weapon ("e" weapons are usually S). It is always Physical against drones and electronics.
- Nonconductivity adds its full rating to Armor.
- **Secondary effect** if at least 1 box is taken:
  - −1 DP on all actions and Defense tests (not resistance) for 1 Combat Turn.
  - Initiative Score −5 immediately.
- **Further damaging hits** during the effect: they do not stack the −1 or the −5, but each one extends the duration by 1 turn.
- **Initiative loss:** if the −5 takes the score to ≤ 0, the character loses its last action. If it has no score left, the −5 applies at the start of the next turn.
- **Electronics and drones:** also take Matrix damage equal to ½ the Physical damage taken, rounded down.
- **Vehicles:** no secondary effect.

**Fire**
- Physical damage.
- **Catching fire:** roll Armor + Fire Resistance − fire AP against a threshold of the attack's net hits; success means no ignition.
  - Fire AP: open flame −2, flame weapon −6, fire spell −Force.
- **Burning:** a burning item deals 3 DV at the end of each turn, and the DV goes up by 1 at the start of each later turn.
- **Putting it out:** Agility + Intuition; each hit −1 fire DV. The example treats stop-drop-roll as a Complex Action plus Drop Prone.

**Acid**
- Physical damage, and the armor hit loses 1 rating.
- If not removed, it repeats each turn at base DV −1, and keeps reducing armor by 1, until it is removed or reaches DV 0.

**Cold**
- Physical damage.
- Make a plain Armor test for anything directly hit. 0 hits means the armor breaks (repairable). A glitch means it is destroyed. A critical glitch means it is destroyed dangerously.

**Falling**
- Falls of more than 3 m deal DV = meters fallen, Physical, AP −4. Resist with Body + Armor.
- Falling distance: 50 m in the first turn, 150 m in the second, then 200 m per turn.

**Fatigue**
- Stun damage, resisted with Body + WIL, no armor.
- Running fatigue: see §7.
- Environment fatigue intervals: Mild 6 h, Moderate 3 h, Harsh 60 min, Extreme 1 min, Deadly 2 Combat Turns. Damage starts at 1S and grows by 1 each interval.

---

## 6. Melee

### 6.1 The test (SR5 p.168, 184-187)
- **Attack:** Combat Skill (Blades, Clubs, Unarmed Combat, and so on) + AGI ± modifiers [Accuracy of the weapon]. Unarmed, and anything used as part of an unarmed attack (knucks, shock gloves), uses the [Physical] limit.
  - AMBIGUOUS: the task brief said "Physical unless weapon Accuracy". The book says [Accuracy] for weapons and [Physical] for unarmed. Follow the book.
- **Defense:** REA + INT, plus options (§4.1).
- **Damage:** net hits add to DV.
- **Many situational modifiers can be skipped** because they affect both fighters equally (SR5 p.186).
- **Accuracy without stats:**
  - Combat-made melee weapons average 5.
  - Improvised weapons (golf club, frying pan): 4.
  - Unwieldy objects (chair, barstool): 3.
  - Poor condition: −1 (SR5 p.168).

### 6.2 Damage values (SR5 p.187, 422-425)
- **Unarmed:** (STR)S, AP 0, Reach 0, [Physical].
- **Melee weapon table** (Accuracy, Reach, DV, AP), SR5 p.423; ballistic shield SR5 p.438:

| Weapon | Acc | Reach | DV | AP |
|---|---|---|---|---|
| Combat axe | 4 | 2 | (STR+5)P | −4 |
| Combat knife | 6 | — | (STR+2)P | −3 |
| Forearm snap-blades | 4 | — | (STR+2)P | −2 |
| Katana | 7 | 1 | (STR+3)P | −3 |
| Knife | 5 | — | (STR+1)P | −1 |
| Pole arm | 5 | 3 | (STR+3)P | −2 |
| Survival knife | 5 | — | (STR+2)P | −1 |
| Sword | 6 | 1 | (STR+3)P | −2 |
| Club | 4 | 1 | (STR+3)P | — |
| Extendable baton | 5 | 1 | (STR+2)P | — |
| Sap | 5 | — | (STR+2)P | — |
| Staff | 6 | 2 | (STR+3)P | — |
| Stun baton | 4 | 1 | 9S(e) | −5 |
| Telescoping staff | 4 | 2 | (STR+2)P | — |
| Knucks | Physical | — | (STR+1)P | — |
| Monofilament whip | 5 (7) | 2 | 12P | −8 |
| Shock gloves | Physical | — | 8S(e) | −5 |
| Ballistic shield (as weapon) | 4 | — | (STR+2)S | — |

- **Implanted weapons:** hand razors are (STR+1)P, AP −3 (SR5 p.174 example; full table SR5 p.458).
- Electrical weapons, marked (e), use the electricity rules (§5.9).

### 6.3 Reach (SR5 p.186, 189)
- Weapon Reach is 0–4. Trolls have natural Reach +1, which stacks with weapon Reach (SR5 p.65, 186).
- Net Reach = attacker Reach − defender Reach. It is applied **only to the defender's Defense test**:
  - −net if the attacker's Reach is longer.
  - +net if the defender's Reach is longer.
- Reach never changes the attack pool.
- Reach also widens the interception radius (1 m + Reach) (§6.6).
- A blade used as a club has Reach 0.

### 6.4 Melee Modifiers Table (SR5 p.186-187)

| Situation | Attacker DP |
|---|---|
| Attacker making a charging attack | +2. Charging = attacking while counting as running. The attacker also ignores the −2 running penalty, so the net is +2 (p.162 describes it as +4 on top of −2). |
| Attacker prone | −1. Cancels against "opponent prone" if both are down. |
| Called shot | −4, plus a Free Action |
| Attacking multiple targets | Split the pool (§3.10) |
| Superior position (behind, above, stable footing vs unstable, sitting on a grappled foe) | +2 |
| Off-hand weapon | −2 |
| Attacker wounded | −wound modifier |
| Defender receiving a charge | +1 to the defender (§4.2) |
| Environmental | Light and Visibility columns only (§3.3) |
| Attacker has friends in the melee | +1 flat, however many allies, OR Melee Teamwork instead |
| Opponent prone (knocked down, voluntarily prone, or subdued) | +1 |
| Touch-only attack | +2, and the attacker wins ties |
| Delayed action used | −1 (§1.5) |

### 6.5 Melee Teamwork (SR5 p.188)
- The helper spends a Complex Action on an opposed test: its Combat Skill + AGI [Accuracy], with all modifiers including friends +1, against the target's **Intuition**.
- The helper's hits become +DP for the next ally attacking the same target.
- That ally may instead use the bonus on its own teamwork test to pass on a bigger bonus.
- At most 3 teamwork tests can be chained before a real attack must be made.
- AMBIGUOUS: whether the bonus is the helper's hits or net hits. The text says "hits"; the example says "net hits". Use net hits over the target's Intuition roll.

### 6.6 Interception (SR5 p.168, 194)
- **Trigger:** a character moves within 1 m + 1 m per point of the opponent's Reach without attacking that opponent, or tries to leave melee with it.
- **Response:** the opponent may Intercept (Interrupt, −5 Initiative) with a melee attack. It uses its ready melee weapon's skill, or Unarmed Combat. A firearm can be used as a club with the Clubs skill.
- **Result:** if the mover, **after resistance**, takes damage ≥ its BOD, it is stopped and cannot continue moving.
  - AMBIGUOUS: the text says "equal to their Body". Read it as ≥ BOD.
- **Restrictions:** prone characters cannot intercept. A character without enough score left cannot intercept.
- **Slipping past:** spend a Complex Action with the movement and roll Agility + Gymnastics (1) [Physical]. Each hit above the threshold lets the mover pass one interceptor without an Intercept attempt.

### 6.7 Subduing / grappling (SR5 p.195)
- **Starting a grapple:** make an Unarmed Combat attack. On a hit, if STR + net hits > the defender's Physical limit, the defender is grappled. No damage.
- **The grappled character:**
  - Counts as prone for attacks against it.
  - Cannot take any action that needs physical movement.
  - To escape: Complex Action, Unarmed Combat + STR [Physical], threshold = the grappler's net hits.
- **The grappler** must spend a Complex Action each Action Phase to hold the grapple; no test is needed. In each of those Complex Actions it may also choose one of:
  - **Tighten:** another Unarmed attack with Superior Position +2. Net hits add to the stored net hits. If the defender wins, its net hits are subtracted.
  - **Squeeze:** STR S damage; no attack test, armor applies.
  - **Knock down:** follow the Knock Down called-shot rules, with +2.

### 6.8 Melee defense specifics
- Parry needs a weapon of the right skill in hand. Block needs empty hands. Dodge has neither requirement (SR5 p.191-192).
- A charge gives the defender +1 only if it has a Delayed Action ready (SR5 p.189).

---

## 7. Movement (SR5 p.161-163, 172)

**Rates**

| Metatype | Walk per Combat Turn | Run per Combat Turn | Sprint gain per hit |
|---|---|---|---|
| Dwarf, Troll | AGI × 2 m | AGI × 4 m | +1 m |
| Elf, Human, Ork | AGI × 2 m | AGI × 4 m | +2 m |

**Movement over a turn**
- These rates are totals for the whole Combat Turn, spread across all the character's passes. They are not per pass.
- Movement is declared in Step 3A and can only be shortened afterwards.
- **Running:**
  - Once the turn's total movement passes the Walk rate, the character counts as Running until the end of the turn, even in later passes where it does not move.
  - It must spend a **Free Action (Run) in every pass** in which it counts as running.
  - Book example: AGI 5, so Walk 10 and Run 20. After moving 11 m it is running for the rest of the turn and has 9 m left before it must sprint.
- **Run rate cap:** the Run rate cannot be exceeded without Sprinting.

**Running modifiers**
- −2 DP to **all** actions while running, except the Sprint test itself (SR5 p.162). The Situational table repeats this for ranged attacks.
- Charging into melee: see §6.4.
- Defense bonus while running or sprinting: see §4.2.
- A gyro mount neutralizes up to 6 points of recoil plus movement penalties (SR5 p.432).

**Sprint**
- Complex Action. Roll Running + STR [Physical]. Each hit adds +1 m (dwarf, troll) or +2 m (others) to this turn's Run rate.
- At most ½ the Running skill sprint tests per Combat Turn, minimum 1.
  - AMBIGUOUS: rounding. Use floor(Running/2), minimum 1.
- **Running not learned:** default to STR −1, still allowed 1 sprint test.
- **Fatigue:**
  - Sprinting in consecutive Action Phases or consecutive turns causes cumulative fatigue: 1S the first time, then 2S, 3S, and so on. Resist with BOD + WIL, no armor.
  - Running (without sprinting) causes the same fatigue every 3 minutes.
  - The counter resets when the character stops sprinting.

**Prone and standing**
- Drop Prone (or kneel) is a Free Action.
- Stand Up is a Simple Action. A wounded character must pass Body + WIL (2) with wound modifiers (SR5 p.164, 166).
- Prone modifiers: see §4.2 and §6.4.
- AMBIGUOUS: core sets no crawl rate. Leave it as a GM option.

**Climbing and swimming** are skill rules (SR5 p.133-134), out of scope.

---

## 8. Edge (SR5 p.56-57, 160-161, 192, 196-197)

**General rules**
- Edge can only be spent on the character's own tests or actions.
- **At most 1 Edge point per test or action.** Close Call therefore cannot be used on a test that already had Edge spent on it.
- Edge points come back through rest (1 per 8 hours of sleep plus a meal) or GM awards. Spent points cannot raise Edge above its rating.

| Use | Cost | When | Effect |
|---|---|---|---|
| Push the Limit | 1 | Before or after the roll | Add Edge rating dice. Rule of Six: each 6 is a hit and is re-rolled, and re-rolls can explode again. Ignore the limit. If added after the roll, only the Edge dice explode. Allows rolling when the pool would be ≤ 0. Works when defaulting. |
| Second Chance | 1 | After the roll | Re-roll every die that did not hit. Cannot remove a glitch, no Rule of Six, no effect on the limit. |
| Seize the Initiative | 1 | At the start of the turn (implied) | Act first in every pass of this turn (§1.7). |
| Blitz | 1 | On the Initiative roll | Roll 5D6 Initiative Dice for one Combat Turn. |
| Close Call | 1 | After a glitch | Negate a glitch, OR turn a critical glitch into a normal glitch. Spending 2 to cancel a critical glitch completely is not allowed. |
| Dead Man's Trigger | 1 | When about to fall unconscious or die | Needs Initiative Score ≥ 1. Then roll BOD + WIL (3). On success, take one final action of any kind (no movement), which a Free Action may modify. p.56 phrasing: "spend any remaining actions ... on a single action". The 1 point only activates it; more Edge may be spent on that action's test as normal. |
| Avoid surprise effects | 1 | When surprised | The character may defend normally; the −10 Initiative still applies (SR5 p.192). |
| Burn: Smackdown | Burn 1 permanently | Instead of rolling | Automatic success with 4 net hits, ignoring limits. The action must be one the character can attempt, including by defaulting. Example: a gun with 7P + 4 = 11P with no rolls. |
| Burn: Not Dead Yet | Burn 1 permanently | On a lethal outcome | The character survives, barely. The GM narrates it. |

- **Multiple Attacks:** Edge dice are added before the split. One Edge use re-rolls all the sub-pools (Errata p.2; already in the 2nd printing).
- SRM rulings: Edge may reach 0 by burning (SRM FAQ p.32); Edge cannot be spent in downtime (SRM FAQ p.28).

---

## 9. Glitches and critical glitches (SR5 p.45-46)

**Definitions**
- **Glitch:** more than half of all dice rolled show 1, that is count(1s) > pool/2, including Edge dice.
- **Critical glitch:** a glitch with 0 hits.
- A glitch does **not** cancel successes: the test can succeed and glitch at once.
- **Fixing it:** Close Call (Edge), §8. Enduring a critical glitch without Close Call is one reason a GM may refresh 1 Edge (SR5 p.56).

**Combat-specific consequences**

| Situation | Glitch | Critical glitch | Cite |
|---|---|---|---|
| Quick Draw | Gun stuck in holster or dropped; no more actions | Blade fumbled out of reach, or gun fires in the holster | SR5 p.165 |
| Motion-sensor grenade/projectile | No detonation on impact; double the scatter, then explode | Detonates at the thrower | SR5 p.181-182 |
| Explosive rounds | — | Misfire: the attack misses, the shooter resists the weapon DV (+1), weapon destroyed | SR5 p.434 |
| Knock Down called shot | The attacker falls as well | The attacker falls; the defender stays standing | SR5 p.196 |
| Destroying a barrier | — | The only way to miss | SR5 p.197 |
| Surprise test | Startles and fumbles something | Does not act in the first Action Phase (§4.3) | SR5 p.192 |
| Cold vs armor | Armor destroyed | Armor destroyed dangerously | SR5 p.170 |
| Other | GM's choice. A glitch is a complication; a critical glitch is a disaster. | | SR5 p.45-46 |

- Multiple-attack sub-pools are smaller, so they glitch more easily (SR5 p.196).

---

## 10. Errata and FAQ corrections

**Official errata (E-CAT2700E, current 02/07/2014).** The 2nd-printing core text read for this digest **already contains** every combat-relevant item below (each was checked against the text). Do not apply them twice.

| Errata item | Status in the 2nd printing |
|---|---|
| Progressive recoil (p.175): resets on "a Simple or Complex Action other than shooting" | Already in the text (p.175) |
| Gunnery (p.183): Gunnery + Agility [Accuracy] for manual mounted weapons | Already in the text |
| Sensor defense (p.184): drones use Pilot + Evasion [Handling] | Already in the text |
| "Order … during the Combat Turn" (p.158) | Already in the text |
| Multiple Attacks and Edge (p.196) | Already in the text |
| Weapon-focus bonus dice moved from Block to Parry (p.168) | Already in the text |
| Fire example (p.172) | Already in the text |
| Vehicle passengers hit by suppressive fire (not full-auto) (p.205) | Already in the text |
| Periscope wireless: −1 (p.432) | Already in the text |
| Troll +1 Reach clarified (p.65) | Rules unchanged |
| Natural Weapon power: Action "Auto" (p.399) | Critters; out of scope |

**SRM FAQ v1.3 (Missions rulings, not errata)**

| Topic | Ruling | Cite |
|---|---|---|
| One attack action per phase | Any offensive act counts. The only exception is the Multiple Attacks split. | SRM FAQ p.32-33 |
| Initiative dice | Hard cap of 5D6. Drugs may raise dice up to the cap unless the item forbids stacking. | SRM FAQ p.78 |
| 3+ simultaneous blasts | Halving chain; +1 AP improvement per explosion that adds damage; no mixing of grenade types. | SRM FAQ p.78-79 |
| AR icon targeting | Counts as −6 blind fire. | SRM FAQ p.35 |
| Hardened and regular armor | AP comes off Hardened Armor first. Same-type critter armor adds together. | SRM FAQ p.34 |
| Drone wearing worn armor | Use the higher armor value. AP applies to both. Stun has no effect and electricity counts as Physical. | SRM FAQ p.35 |
| Vehicle armor | Not Hardened Armor, but modified DV must exceed modified Armor to do damage. | SRM FAQ p.35 |
| Edge | Burning can take Edge to 0. Edge cannot be spent in downtime. | SRM FAQ p.28, 32 |

---

## 11. Implementation checklist: the AMBIGUOUS calls in one place

1. **Interrupt eligibility:** allow if score ≥ cost. GM option: allow if score > 0 (§1.6).
2. **Dodge, Parry and Block** are melee-only. Ranged attacks allow only the standard defense or Full Defense (§1.6, §4.1).
3. **Delayed action:** −1 DP on all actions taken from it (§1.5).
4. **Recoil reset:** after any non-firing Simple or Complex Action; the errata text wins over the p.176 example (§3.5).
5. **SS recoil:** SS bullets count only within the phase they are fired (§3.5).
6. **Split bursts:** rounds divided between targets; each target's defense modifier is reduced per bullet short (GM option) (§3.6).
7. **Multiple Attacks cap:** floor(skill/2), minimum 1 (§3.10).
8. **Grenades:**
   - 3 or more hits means no scatter; otherwise roll dice and subtract all hits.
   - No numeric reduction for the wireless trigger without an airburst link.
   - Timer detonates at the throw score −10 in the next pass.
   - Blast defense is a GM option (§3.11).
9. **Shotgun extreme range:** 46–60 m (§3.2).
10. **Barrier penetration:** the shot penetrates if DV ≥ barrier Armor, per the p.198 example (§3.14).
11. **Running target:** use the defense-side bonus, +2 running and +4 sprinting. Do not also give the attacker −2/−4 (§4.2).
12. **Previous-defense penalty** resets at the defender's next Action Phase (§4.2).
13. **Surprised characters** cannot Drop Prone before their first Action Phase (§4.3).
14. **Armor accessories:** counted bonus capped at STR; −1 AGI and −1 REA per 2 full points over (§5.2).
15. **Full Stun track** means unconscious. **Full Physical track** means unconscious and dying (§5.5).
16. **Knockdown:** boxes > Physical limit (gel −2), or ≥ 10 boxes (§5.6).
17. **Splitting the Damage** is allowed when AP does not reduce armor to ≤ 0 (§5.7).
18. **Melee limit:** weapon Accuracy; Physical for unarmed (§6.1).
19. **Interception** stops the mover if damage after resistance ≥ BOD (§6.6).
20. **Sprint tests:** floor(Running/2), minimum 1 (§7).
21. **Melee Teamwork bonus** = net hits (§6.5).
22. **Smartgun plus Take Aim:** +1 DP and +1 Accuracy per aim, still capped at ceil(WIL/2) aims (§2.5).
