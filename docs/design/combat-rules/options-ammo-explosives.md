# SR5 optional and advanced combat rules: digest for battle-map automation

Sources, with the printed page numbers used in every citation:

| Tag | Book | Printed page = PDF page minus |
|---|---|---|
| SR5 | Core Rulebook, 2nd printing | 2 |
| RG | Run & Gun | 2 |
| RG-E | Run & Gun errata, 23 Sep 2014. Already folded into the entries below. | n/a |
| HT | Hard Targets | 1 |
| BB | Bullets & Bandages | 0 |

Markers:

- **[OPT]**: the book says the rule is optional or at GM discretion.
- **[CORE]**: baseline rule that the options change.
- **[MA]**: needs Martial Arts training. Without it, the Lucky Move Edge (RG p.126) or the One Trick Pony quality (RG p.127) still gives access.
- **AMBIGUOUS:** the text is unclear or contradicts itself. The automation needs a house decision there.

What the books say is optional:

- RG1–RG6 are opt-in and off by default (RG p.107).
- Combat Maneuvers are optional at GM discretion (RG p.98).
- RG "More Actions" are explicitly *not* optional (RG p.119), but many of them need [MA].
- Each table chooses which core Called Shots to allow (SR5 p.195).
- Care Under Fire is optional (BB p.14).
- HT concealment rules are guidelines only (HT p.196).

Magic and Matrix are left out.

---

## 0. Glossary of status effects

These are the effects the called-shot tables refer to. Durations are in Combat Turns (CT) unless stated. DV means the *original* DV of the attack unless stated.

| Status | Mechanical effect | Source |
|---|---|---|
| Stunned (X, −N) | Target rolls Body + Willpower (X). On a failure, Initiative Score −N (N is 5 or 10). The Knee variant uses Composure (2) instead. | RG p.112–115 |
| Slowed | Walk and Run rates halved. No Sprint tests. | RG p.112 |
| Winded | No Complex Actions for DV CT. | RG p.112 |
| Deafened | One ear: −2 to hearing actions. Both ears: −4 to all actions and no hearing Perception, for DV CT. | RG p.113 |
| Blinded (location) | One eye: −4 to sight actions. Both eyes: −8 to all actions and no visual Perception, for DV CT. | RG p.113 |
| Blinded (Flash Blind) | −8 on the next Action Phase. No visual Perception for 10 CT. | RG p.116 |
| Broken Grip | Drops the held item and cannot grip with that limb for DV CT. −1 per injured arm or hand to Subduing and Clinch attacks. | RG p.113–114 |
| Weak Side | −1 to melee Defense while Broken Grip lasts. The Shoulder version is −2 while the arm is useless. | RG p.113–114 |
| One-Armed Bandit | Arm unusable for DV CT. −6 dice "until the arm is healed". AMBIGUOUS: does the −6 apply to all actions or only arm actions? | RG p.114 |
| Knockdown (location) | Strength + Agility (DV + 3) test or fall prone. | RG p.114 |
| Nauseous (location) | Body + Willpower (4). Each hit short of 4 = 1 CT of vomiting at −4 to all actions. Not the same as toxin Nausea below. | RG p.113 |
| Buckled | Body (DV) test, or fall prone and stay down for (DV − hits) CT. | RG p.113 |
| Slow Death | Physical damage from a piercing weapon only. 2S unresisted every minute until stopped by Medicine + Logic [Mental] (16, 1 min) extended, First Aid + Logic [Mental] (16, 1 min) extended, or a Heal spell that removes ≥1 box. | RG p.113 |
| Bleedout | 1P unresisted per Action that is not First Aid, until First Aid + Logic [Mental] (4) succeeds or Heal removes ≥1 box. | RG p.114, 117 |
| Fatigued | A second Damage Resistance test (Body only) against Stun = ½ of the original DV. | RG p.115 |
| Unable to Speak | No intelligible speech for DV hours. | RG p.114 |
| Electrocuted (secondary) | See §5.1. | SR5 p.171 |
| Burning | See §5.2. | SR5 p.171 |
| Disorientation (toxin) | −2 to all actions for 10 minutes. | SR5 p.409 |
| Nausea (toxin) | If remaining Power > Willpower: incapacitated for 3 CT. In all cases wound modifiers are doubled for 10 minutes. | SR5 p.409 |
| Paralysis (toxin) | If remaining Power > Reaction: no physical actions for 1 hour. Otherwise −2 for 1 hour. | SR5 p.409 |
| Prone | Attacker prone −1. Opponent prone gives the attacker +1 in melee. Defender prone −2, but against ranged attacks only within 5 m. A prone target ≥20 m away counts as in Good Cover. | SR5 p.187, 189–190 |

---

## 1. Called shots

### 1.1 General mechanics

| Item | Rule | Source |
|---|---|---|
| Cost | Free Action (Call a Shot) combined with the attack action. | SR5 p.163, 178, 187 |
| Default penalty | −4 dice on the attack. Specific-location and ammo-specific shots use their own modifier *instead of* −4. | SR5 p.195; RG p.111, 112 |
| Shotgun spread | Medium and wide choke cannot be combined with a called shot. | SR5 p.181, 189 |
| Miracle Shot (Edge) | Spend 1 Edge to cancel 4 points of called-shot penalty. | RG p.126 |
| Sharpshooter quality (−4 Karma) | Called-shot penalties reduced by 2. All other ranged attacks −1. | RG p.127 |
| Martial-arts techniques | A technique that matches an everyone-can-use called shot reduces its penalty by 1. A technique that matches an [MA]-only called shot grants access with no reduction. The same technique bought in two styles never gives more than ±2 in total. | RG p.135, 128 |

### 1.2 Core called shots [CORE; the GM chooses which are allowed] (SR5 p.195–196)

| Shot | Mod | Applies to | Effect |
|---|---|---|---|
| Blast out of Hands | −4 | ranged or melee | No damage. The item lands (net hits − 1) m from the target, away from the shooter. |
| Dirty Trick | −4 | any | No damage. With ≥1 net hit, the target is at −4 on its next action. |
| Harder Knock | −4 | Stun weapons | Damage becomes Physical with the same DV. |
| Knock Down | −4 | melee only, declared in advance | Needs more hits than the defender, and Strength + net hits > target's Physical limit. Then the target is prone, with no damage. The attacker may drop prone too (free). On an attacker glitch the attacker also falls. On a critical glitch only the attacker falls. |
| Shake Up | −4 | any | Normal damage plus Initiative Score −5. The −5 applies even if all damage is resisted, as long as the attack hit. Below 0 means the target loses its last Action Phase. |
| Splitting the Damage | −4 | armored target | The weapon's AP must be "less than" the armor. AMBIGUOUS: read it as AP magnitude < armor; APDS against armor clothing is the book's example of when the shot is not allowed. Damage is split evenly between Stun and Physical, and an odd box goes to Stun. If the modified DV < modified Armor, the attack does half damage, all Stun. |
| Trick Shot | −4 | out of combat | Hits on the test become bonus dice on Intimidation by the shooter or a known ally. |
| Vitals | −4 | any | +2 DV. |

Changing the damage type in melee (SR5 p.186): against an armored target, use a called shot. Against an unarmored target, use the weapon as a club (Clubs skill, Accuracy 3). A blade used as a club loses its Reach.

### 1.3 Additional called shots (RG p.111–112)

The RG intro says these "do not all have the same −4", but Disarm, Break Weapon, Entanglement, Feint, Pin and Reversal list no modifier. **AMBIGUOUS:** suggested default is −4.

| Shot | Req. | Trigger and test | Effect |
|---|---|---|---|
| Disarm (RG p.111) | [MA], unarmed only | Unarmed attack. | On a success where STR + net hits > target's Physical limit: the attacker takes the weapon and needs a Ready Weapon action to use it. On a success that does not exceed the limit: the target suffers −(net hits) when using that weapon next Action Phase. On a failure: the target gets +2 dice to attack the attacker with that weapon this Action Phase. |
| Break Weapon (RG p.111) | [MA], close combat only | The target weapon resists as a barrier (SR5 p.197). Most weapons, guns included, count as Heavy material (Structure 6, Armor 8). | If damaged, choose one: Accuracy −1 (not below 3), or Reach −1 (not below 0). Repeatable. A cyber-weapon loses 1 AP instead, and after the second hit can no longer retract (RG p.136). Repairs are in RG p.143 with RG-E costs. |
| Entanglement (RG p.111) | [MA], exotic melee: chain whip, leather whip, manrike, kusarigama, rope dart, lariat | Armed attack. | Net hits reduce the target's Agility for that Action Phase instead of dealing damage. With any net hits, the target cannot move farther away than the weapon's range. At Agility 0 the target can only try to break free: Escape Artist + Agility [Physical], Complex, threshold = hits used. |
| Feint (RG p.111–112) | [MA], close combat only | Attack that deals no damage. | On a success, the target's Defense against the character's real attack next Action Phase is reduced by the feint's net hits. Only the most recent feint counts. |
| Pin (RG p.112) | [MA], archery or thrown | Ranged attack. | If the DV > the Armor of the target's *clothing* (augmentations not counted), the target is pinned. While pinned: −2 to all Defense tests. To escape: Body + Strength [Physical] as a Simple Action, threshold = net hits. Or rip free as a Free Action, taking 1 unresisted P per net hit. Both can be tried in the same phase. A failed Simple attempt adds (threshold − hits) to the rip damage. |
| Reversal (RG p.112) | [MA], unarmed, while held without superior position | Unarmed attack. | On a success the roles swap: the character gains superior position. If the hold was a grapple, the character may Subdue on the next phase. The Interrupt version is in §2.3. |

### 1.4 Specific Target / "Location, Location, Location" (RG p.112–115)

How it resolves (RG p.112):

1. The location modifier *replaces* −4.
2. Net hits do **not** add DV.
3. The DV limit caps the damage the hit can deal.
4. After the attack and before Damage Resistance, the attacker picks **one listed effect per net hit after the first**. AMBIGUOUS: this means 1 net hit gives no effects; that is the literal reading.
5. If Damage Resistance leaves no damage, no effects apply.
6. Effects from different locations add, but the same effect does not double. Repeated hits extend durations.
7. Ear and Eye can each be hit twice (one per side). Further hits deal only the 1 DV maximum with no effect.
8. Up the Ante ammo doubles the DV limit (§1.6).
9. Healing at Eye or Ear locations: +1 threshold. The injury is repaired once boxes equal to the DV limit have been healed (RG p.143).

| Location | Mod | DV limit | Effects (details in §0) |
|---|---|---|---|
| Ankle | −8 | 1 | Slowed, Winded |
| Ear | −10 | 1 | Deafened; Stunned (B+W 2 / −10) |
| Eye | −10 | 1 | Blinded; Stunned (B+W 3 / −10) |
| Foot | −8 | 1 | Stunned (B+W 3 / −5), Slowed, Winded |
| Forearm | −6 | 2 | Broken Grip (arm), Weak Side −1 |
| Genitals | −10 | 4 | Stunned (B+W 4 / −10), Nauseous, Buckled |
| Gut | −6 | 8 | Stunned (B+W 2 / −5), Nauseous, Slow Death |
| Hand | −8 | 1 | Stunned (B+W 2 / −5), Broken Grip (hand), Weak Side −1 |
| Hip | −6 | 3 | Knockdown (STR+AGI, DV+3; may stand next phase), Slowed |
| Jaw | −8 | 2 | Stunned (B+W 2 / −5), Unable to Speak |
| Knee | −8 | 1 | Stunned (**Composure 2** / −10), Knockdown (DV+3), Slowed, Winded. AMBIGUOUS: the p.115 summary table omits Knockdown and the text includes it. |
| Neck | −8 | 10 | Stunned (B+W 3 / −10), Bleedout |
| Shin | −6 | 2 | Knockdown (DV+3), Slowed, Winded |
| Shoulder / Upper Arm | −6 | 3 | Stunned (B+W 1 / −5), One-Armed Bandit, Weak Side −2 |
| Sternum | −10 | 10 | Stunned (B+W 3 / −10), Fatigued, Winded |
| Thigh | −6 | 3 | Slowed, Winded |

### 1.5 Vehicle called shots

- **Core (SR5 p.205):** use the normal called-shot rules. The attacker may target a specific component (window, sensor, tire and so on). The GM sets the effect from the DV, usually destroyed. Each flat tire: −2 dice to Vehicle tests.
- **RG table (RG p.115):** effects apply only if the vehicle takes damage after its Damage Resistance test.

| Component | Mod | DV limit | Effect |
|---|---|---|---|
| Engine block | −4 | none | Vehicle disabled |
| Fuel tank / battery | −6 | none | Disabled, plus fuel or battery leak |
| Axle | −6 | 6 | Speed reduced to 1 |
| Antenna | −8 | 2 | Communications and wireless disabled |
| Door lock | −6 | 0 | Door cannot be opened |
| Window motor | −4 | 0 | Window cannot be opened |

### 1.6 Ammo-specific called shots ("Ammo Whammy!", RG p.115–118; RG-E corrections applied)

| Shot | Mod | DV limit | Effect | Ammo (after RG-E) |
|---|---|---|---|---|
| Bellringer | −8 | 4 | Stunned: Initiative −10, no test | Gel |
| Bulls-Eye Double-Tap/Burst | −4 | none | AP gain = base *weapon* AP × bullets in the burst (×3 max). AMBIGUOUS: unclear whether the gain is added to base AP or replaces it, and whether APDS's −4 counts. | APDS |
| Down the Gullet | −8 | 2 | Toxin Power +2. Secondary toxin effects stronger (GM). | Capsule |
| Extreme Intimidation! | −4 | 0 | Fear Factor: Composure (net hits) or Initiative −10 | Assault cannon |
| Finger Popper | −4 | 2 | Blast out of Hands that also deals base weapon DV, resisted with Body only, capped at 2. Item flies 1 m farther. | Explosive, Gel, Hollow Point |
| Flame On! | −6 | 1 | Ignites flammable materials (target loose cloth) | Tracer |
| Flash Blind | −6 | 2 | Blinded (Flash Blind) | Flare |
| Here's Muck in Your Eye! | −4 | 0 | Dirty Trick at −5 | Explosive, Frangible, Hollow Point |
| Hit 'em Where It Counts | −6 | 1 | Toxin Power +2, and Speed one category faster | Injection dart |
| Light 'em Up | −10 | 1 | Ignites flammable materials | Flare, Gyrojet |
| More Muck, Better Duck! | −4 | 0 | Dirty Trick at −6 | EX-Explosive |
| Nasty Finger Prick | −4 | 2 | Blast out of Hands plus base DV resisted with Body, capped at 2 | Flechette |
| On Pins and Needles | −4 | 0 | Rough terrain: 1 shot per m², movement through it halved. Barefoot targets take 3P resisted by Body. | Flechette |
| Ricochet Shot | −6 (visibility, environmental and situational modifiers still apply) | none | Bounce off a surface or person with Armor > 6 to hit another target. Intimidating Strike: Composure (2) or −1 (shaken). | Gel, Gyrojet |
| Shake, Rattle, and Pop! | −4 | 0 | Shake Up at Initiative −6 | Explosive |
| Shake, Rattle, and BOOM! | −4 | 0 | Shake Up at Initiative −8 | EX-Explosive |
| Shredded Flesh | −4 | 10 | Bleedout, if damaged | Flechette |
| Spinner | −4 | 2 | Dirty Trick −4 for the next Action Phase | Gel, Gyrojet |
| Tag! | −4 | 0 | No damage. The round embeds in the target's armor. | Tracker |
| That Hit the Spot! | varies | varies | Eye: Blinded. Ear: Deafened. Arm or hand: drops item. Leg or foot: Agility (2) or prone. AMBIGUOUS: no modifier or DV limit given; using the matching §1.4 location values is the natural choice. | AV, Gyrojet Taser (left unchanged by errata, though that ammo is not in the book), Stick-n-Shock, Taser dart |
| Through and Through… and Into | −(front target's Armor + ½ front Body) | 1 front, none rear | Both targets make Defense tests. The rear target takes all but 1 DV. If the front target is missed but the rear is hit, the −1 does not apply. | APDS, Gauss |
| Troll Finger Popper | −4 | 3 | Blast out of Hands plus base DV resisted with Body, capped at 3. Item flies 2 m farther. | EX-Explosive |
| Up the Ante | varies | varies | Doubles the DV limit of location shots | Assault cannon, AV |
| Warning Shot | −6 | 1 | Composure (4) or the target's attitude shifts toward the attacker | Injection dart |

RG-E removed these from the lists: Gyrojet Plus (Finger Popper, Muck, Pop), Gyrojet Tracker (Tag!), AV Assault Cannon (Up the Ante) and the Hi-C line.

---

## 2. Combat options and maneuvers

### 2.1 Optional rules RG1–RG6 [OPT] (RG p.107–110; cheat sheet RG p.213)

| Code | Rule | Mechanics |
|---|---|---|
| RG1 | No Action Phase attack limit | Ignore the one-attack-action-per-phase limit on ranged Simple-Action attacks. Melee is unaffected because it is Complex. Track progressive recoil. |
| RG2 | Target size modifier | Attacker dice modifier by target size. Minuscule (micro drones) −3. Tiny (mini drones, locks, hinges, keypads) −2. Small (metahuman with BOD+STR 2–4, small drones) −1. Average (BOD+STR 5–10, medium drones) 0. Bulky (BOD+STR 11–15, vehicles, large drones) +1. Large (BOD+STR ≥16) +2. Huge (jet engine) +3. Usable together with called shots. (RG p.108, 213) |
| RG3 | Movement penalties by speed | Distance moved this Action Phase → ranged attack penalty / Defense modifier: 0–6 m 0/0; 7–12 −1/0; 13–20 −2/−1; 21–30 −3/−2; 31–45 −4/−3; 46–70 −5/−4; 70+ −6/−5. AMBIGUOUS: not stated whether this replaces SR5's Running modifiers (attacker running, defender running +2). (RG p.108, 213) |
| RG4 | Alternate initiative | Highest Initiative Score acts, then drops by 10, and the next highest acts (possibly the same character). New Combat Turn when everyone is ≤0. |
| RG5 | Bullets around armor | AP is applied to Armor first. The modified Armor becomes a dice *penalty on the attack test*. Damage Resistance uses no armor. Damage type is unchanged, a miss is a miss and there are no grazing hits. Any hit by an injection weapon delivers its payload. |
| RG6 | Damage for no defense | If modifiers push the Defense pool below 0 dice, +1 DV per 2 dice below zero. |

### 2.2 Actions added by RG, not optional (RG p.119–124)

| Action | Cost | Req. | Mechanics |
|---|---|---|---|
| Aimed Burst | Complex | Burst Fire weapon (not semi-auto burst) | 3 rounds. The defender does *not* take the −2 burst modifier. +1 DV. Track recoil. |
| Ballestra | Complex | [MA], clubs or blades | +1 Reach on this attack. Then −1 to Defense and no active defenses until the next Action Phase. |
| Brain Blaster | Complex | Full-auto weapon | 6 rounds, +2 DV. AMBIGUOUS: no defense modifier stated; by analogy with Aimed Burst, none. |
| Clinch | Simple | [MA] | Opposed Gymnastics + Agility [Physical] vs Reaction + Intuition. Success: the clincher has superior position (+2). Both Reach bonuses are cancelled. Melee weapons take a penalty equal to their Reach. Firearm use by either party is at −(clinch net hits). Neither can move away, but they may move 2 m together per action. The inferior party may Escape. The superior party may release as a Free Action, and the inferior party can then Interrupt (−5 Initiative) to keep the clinch and take superior position: a new Gymnastics + Agility test at +1, with no superior-position bonus for the other side. Leads to Subdue, Knock Down or Throw. |
| Charge Attack | per SR5 p.186 | – | +2 to melee while running. Ignores the −2 running penalty. A defender with a Delayed Action gets +1. |
| Double-Tap | Complex | Semi-auto weapon | 2 rounds, +1 DV, no defense penalty. |
| Escape | Complex | held in a subdue or clinch | Unarmed Combat + Strength [Physical], threshold = holder's net hits. |
| Enhanced Suppression | Complex | suppressive fire | The zone is 5 m wide at the end instead of 10. Targets cannot avoid it by dropping prone. Lucky Cover still works, and the normal suppression penalties still apply. |
| Evade | Complex, with movement | – | Agility + Gymnastics [Physical] (1). Each hit above the threshold lets the character pass one opponent in interception range, unless that opponent has Shadow Block. |
| Finishing Move | Special Complex: −10 Initiative + 1 Edge | [MA], close combat | If the melee attack damages, make an immediate extra strike at +2 dice. Once per Combat Turn. |
| Flechette Suppressive Fire | Complex | flechette ammo | As Enhanced Suppression (no Drop Prone), but the zone gets *wider*. See §4.6 for the choke tables. |
| Flying Kick | Complex | [MA], ≥1 m from the target and able to move toward it | +1 Reach and +1 die. On a miss, −1 Defense until the next phase. |
| Full Offense | Complex | [MA] | +2 dice to the close-combat attack. No defensive Interrupts (Block, Dodge, Parry, Full Defense) this phase. Initiative −5. |
| Half Sword | Complex | [MA], blade with Reach ≥1, both hands, not two-weapon | Success: the weapon's AP improves by 2. Failure: −2 on the next non-defense action, and no Parry or Block until the next phase. Either way, a Ready Weapon action is needed before attacking again. |
| Haymaker | Complex | [MA], close combat | The opponent gets +2 to Defense. On a hit, +1 DV. |
| Herding | Complex | [MA] | No damage. Move the opponent 1 m per net hit in a chosen direction, up to the lower of the two Walk rates. The pool can be split across several opponents. |
| Iaijutsu | Simple | [MA] | Quick-draw any properly sheathed melee weapon. On a success, attack with it as a Simple Action this phase. |
| Kip-Up | Simple | [MA], prone | Agility + Gymnastics [Physical] (3). Success: stand up and make a close-combat attack as a Simple Action against a target within Reach. Failure: stay prone. |
| Playing Possum | Simple in the header, "Complex Action" in the text. AMBIGUOUS | – | Opposed Con + Charisma [Social] vs Con + Charisma [Social], or Performance + Charisma [Social] vs Charisma + Willpower. +1 die per 3 boxes of damage, and the wound modifier is ignored. Net hits become the Perception threshold for anyone the character then attacks; failing it makes them unaware, with no Defense test. |
| Pouncing Dragon | Complex | [MA], close combat, superior position (above, opponent prone or below, or on top in a ground clinch) | Superior-position +2, and +2 DV on a hit. Superior position is lost afterwards. |
| Pre-emptive Block / Dodge / Parry | Free, Initiative −5, own Action Phase only | – | That defense applies to every Defense test for the rest of the Combat Turn. |
| Push | Simple | unarmed, not in a grapple or clinch | Unarmed attack against a target within Reach. Success: the target is pushed out of Reach (≥1 m) to where the pusher chooses, no damage. The pusher may move up to Walk. Can be an Interrupt (−5 Initiative) when an opponent enters Reach. |
| Shove | Simple | unarmed, while running | Unarmed attack, no damage. Success with STR + net hits > target's Physical limit: the target is pushed net-hits metres along the shover's path. Success without exceeding: the target stays and the shover stops. Failure: the shover falls prone, and the GM places them. |
| Sacrifice Move | Complex | unarmed | As Shove, but compare STR + BOD + net hits. On a success both end prone. |
| Reading the Defense | Complex | melee, engaged | (Melee skill) + Intuition [Mental] (3). Success: +3 on the next melee attack against that opponent. Failure: −1. Glitch: worse. Critical glitch: −3 or more on the next Defense test against anyone. |
| Subduing | Complex each phase to hold | – | SR5 subdue rules (§2.8). The hold can end as a Free Action. Can be an Interrupt (−5 Initiative) against someone who just landed a touch-only attack on the character. |
| Throw Person | Simple, or Interrupt (−10 Initiative) after a successful Block | [MA], target clinched or subdued (Simple version) | Opposed unarmed attack. If STR + net hits > the target's Physical limit: throw up to net-hits metres, capped at (thrower STR − target BOD) m, minimum 0. Damage = net hits; the book's example resolves it as Stun with normal resistance. The target ends prone. Success without exceeding: no throw, hold kept. Failure: the target breaks the hold. |
| Touch-Only Attack | Complex | – | +2 dice. A tie goes to the attacker. No damage, but contact until the target moves. The toucher is at −2 to defend against a Grapple or Clinch from that target. Shock weapons may deal damage with a touch, without net-hit DV, and that is then the only attack that phase. |

### 2.3 Interrupt actions (RG p.124–126, with the SR5 ones)

| Interrupt | Initiative cost | Req. | Mechanics |
|---|---|---|---|
| Block | −5 | empty hands | Reaction + Intuition + Unarmed [Physical], for 1 Defense test (SR5 p.192) |
| Dodge | −5 | – | Reaction + Intuition + Gymnastics [Physical], for 1 test (SR5 p.191) |
| Parry | −5 | melee weapon in hand | Reaction + Intuition + weapon skill [Physical], for 1 test (SR5 p.191–192) |
| Full Defense | −10 | not surprised | +Willpower to all Defense tests for the Combat Turn. Stacks with Block, Dodge and Parry (SR5 p.191). The Acrobatic, Agile, Perceptive Defender and Too Pretty to Hit qualities swap in another stat (§2.5). |
| Hit the Dirt | −5 | caught in suppressive fire, Free Action already spent | Go prone instead of rolling. Prone until the next phase (SR5 p.168). |
| Interception | −5 | someone moves within 1 m (+1 per Reach) and does not attack | Melee attack, or use a gun as a club. If the mover takes damage ≥ Body after resistance, they are stopped. Prone characters cannot intercept (SR5 p.194). Imposing Stone adds +2 DV for this check only. |
| Counterstrike | −7 | [MA], unarmed | Replaces Defense with Unarmed + Reaction [Physical] against the attack's hits. More hits: the attack is avoided and the defender hits back for Unarmed DV + net hits, resisted normally. Otherwise the defender takes the attack as normal. |
| Dive for Cover | −5 | inside a suppressive-fire area | Drop prone behind cover within 4 m. |
| Reversal | −7 | [MA], held without superior position | Unarmed attack, threshold = opponent's hits on the clinch or subdue. Success: superior position swaps, and the character may Subdue next phase if it was a grapple. |
| Right Back at Ya! | −10 | grenade incoming | Needs enough remaining Movement to reach the grenade or its path. An over-ambitious GM may make the player commit before measuring; falling short leaves the character closer. Then Agility (2) to catch or grab it, then a Throwing Weapons attack at −2. A wireless trigger may fire first. A motion-sensor grenade explodes at 0 m on the character; it can be intercepted mid-path but not thrown back. |
| Run for Your Life / Dive on the Grenade | −5 | right after a Throwing Weapons attack or area spell | Flee using any remaining Movement in a chosen direction (the GM need not reveal the landing spot). Or move to the grenade and drop prone on it: the diver takes all the damage and the blast is eliminated. For gas grenades the radius is halved. |
| Sacrifice Throw | −10 | [MA] | STR + BOD + net hits vs the target's Physical limit. Throw 1 + net hits metres (max STR − BOD), damage = net hits, both end prone. Success without exceeding: both prone, no damage. Failure: the thrower is prone and takes (opponent net hits − own Physical limit) damage. |
| Riposte | −7 | [MA], armed melee | Replaces Defense with (weapon skill) + Reaction [Accuracy]. More hits: the attack is avoided and the defender hits back for weapon DV + net hits. Otherwise the defender takes the attack at +2 DV. |
| Protecting the Principal | −5 + 1 Edge | once per Combat Turn | Move up to 2 m into the line of an attack and take it. No Defense test, Body + Armor only. |
| Shadow Block | −5 | [MA] | Against a Dodge: Gymnastics + Agility [Physical], threshold = the dodger's net hits; the blocker's net hits come off the dodger's Defense hits. Against an Evade: the same, reducing the evader's net hits; the blocker picks who may attack, from those within 5 m of the evader's path. AMBIGUOUS: RG-E rewrote the example so Shadow Block counters a *Full Defense* Willpower + Reaction + Intuition roll, while the rule text only names Dodge and Evade. |

### 2.4 Combat Edge uses (RG p.126)

| Use | Cost | Effect |
|---|---|---|
| Lucky Move | 1 Edge | Use any martial-arts technique once this Combat Turn, trained or not. |
| Miracle Shot | 1 Edge | Cancel 4 points of called-shot penalty. |
| Lucky Duck | 2 Edge | After an attack on a teammate is declared, it misses. The teammate must be someone you can warn, including by commlink or video. |
| Sixth Sense | 1 Edge | Get a Defense test while unaware. |
| Lucky Cover | Edge, amount not given (AMBIGUOUS, assume 1) | Find cover: shelter from suppressive fire (works even against Enhanced or Flechette suppression), or the cover Defense bonus against a normal attack. |
| Dead Man's Trigger (SR5 p.197) | 1 Edge | Needs Initiative Score ≥1 and a successful Body + Willpower (3). Then one last action, no movement, plus Free Actions, before dropping. |

### 2.5 Qualities that change resolution (RG p.127)

| Quality | Karma | Effect |
|---|---|---|
| Acrobatic Defender | 4 | Full Defense adds Gymnastics instead of Willpower; the Physical limit applies. |
| Agile Defender | 3 | Full Defense adds Agility instead of Willpower. |
| Perceptive Defender | 4 | Full Defense adds Perception; the Mental limit applies. |
| Too Pretty to Hit | 3 | Full Defense adds Charisma. |
| Sharpshooter | 4 | Called-shot penalties −2 smaller. All other ranged attacks −1. |
| Brand Loyalty | 3 | +1 die with gear of the chosen brand or product. −1 with other brands (Manufacturer level) or other products of the same type (Product level). |
| Combat Junkie (negative) | +7 | Composure (4) or Intuition + Logic (4) to avoid starting a fight. |

### 2.6 Team combat maneuvers [OPT] (RG p.98–102)

**Test.** The leader rolls Small Unit Tactics + Intuition [Mental] (the [Mental] limit comes from RG-E). Participants roll as a teamwork test; without the skill they default to Intuition − 1. Leadership may direct one member.

**Cost and duration.** Ordering is a Free Action and the test is a Free Action. The result lasts one Combat Turn. An unfamiliar maneuver first needs a Complex Action of briefing. All participants act on the same Initiative.

**Failure.** Every participant is "out of position": a penalty equal to the maneuver's normal Defense bonus for that Initiative Pass. AMBIGUOUS: the size of that penalty for attack-only maneuvers such as Crossfire, Dynamic Entry and Marching Fire is not stated. A participant who glitches on a successful test gets the penalty alone. A critical glitch fails the maneuver, and the penalty lasts the rest of the Combat Turn.

**Counters.** Act first and break up the maneuver, or win an opposed Small Unit Tactics test (only possible when both sides share an Initiative Score).

| Maneuver | Hits | Bonus |
|---|---|---|
| Bounding Overwatch | 4 | If the covering suppressive fire succeeds: the moving members get +3 on defense, and enemies get −3 on offense. |
| Counter Peal | 5 | +2 to all Defense tests. Every member must make a ranged action. |
| Crossfire | 6, plus the leader's solo Small Unit Tactics + Intuition (Simple Action) to pick positions | Attackers +3. |
| Diamond Formation | 4 | +1 on surprise tests, +2 on the Initiative roll. |
| Dog Pile | varies | +1 attack per 3 leader hits (round down). AMBIGUOUS wording ("number +1"). |
| Dynamic Entry (standard) | 4 | +3 to attacks if the breach is unseen, +1 if it is known. |
| Dynamic Entry ("Chuck and Charge") | 4 | Same, plus the thrown explosive. |
| Fire Shield | the launcher's attack roll, with teamwork | +4 for friendlies moving under it, −2 for enemies. A glitch means a scatter roll near friendlies. A critical glitch drops the fire on them. |
| Marching Fire | 6 | +4 to SA, BF and FA attacks. The team leaves cover. |
| Slicing the Pie | varies | The searcher gets a Defense bonus equal to the successes; it carries over while the searcher stays still. 0 successes: nothing. Glitch: −2 Defense. Critical glitch: spotted. |
| Traveling Overwatch | 2 | +1 Perception. The overwatcher gets +2 Initiative if combat starts. |

### 2.7 Martial-arts techniques that change resolution (RG p.135–141)

Learning costs: style 7 Karma (includes 1 technique), each further technique 5 Karma. A style specialization gives +2 when using its techniques. The same technique from two styles never gives more than ±2 in total. The Multiple Attacks Free Action cannot be combined with a technique that needs its own action (Counterstrike, Iaijutsu, Flying Kick, Throw…) (RG p.139).

| Technique | Effect |
|---|---|
| Barbed Hooks | +1 die on Interception. |
| Bending of the Reed | +1 die on Dodge. |
| Broken Fang | Break Weapon penalty −1 smaller. |
| Chin Na | +2 Physical limit for Subduing. |
| Close Quarter Defense vs Firearms | +1 Defense against ranged attacks while in close combat. |
| Close Quarter Firearms (per skill) | Reduces the attacker-in-melee ranged penalty by 1. |
| Constrictor's Crush | +1 DV on damage dealt to a subdued opponent. |
| Crushing Jaws | Subduing deals Physical damage equal to STR. Once per Combat Turn. |
| Defiant Dance | Reversal called-shot penalty −1 or Reversal Interrupt threshold −1. |
| Dim Mak | Specific-location penalty −1, arms or legs only. |
| Grasping Vines | Entanglement penalty −1. |
| Hammerfist | Blast out of Hands penalty −1. |
| Imposing Stone | +2 DV only for the interception stopping check. |
| Jiao Di | +1 DV on a Charge, or Knock Down penalty −1 (set by the style). |
| Karmic Response | May use Reversal in place of Escape. |
| Kick Attack | +1 Reach for basic unarmed attacks (max +1). |
| Knucklebreaker | Disarm (or Blast out of Hands, chosen at purchase) also deals normal melee damage as Stun. RG-E removed the close-combat-only tag and changed Chakram's version to Disarm. |
| Multiple Opponent Combat | Pool +1 against 2–3 opponents, +2 against 4+, added before splitting. |
| Multiple Opponent Defense | Attackers' Friends-in-Melee bonus −1, or the defended-before penalty starts at the 3rd attack (set by the style). |
| Oaken Stance | +1 melee Defense against Knock Down, or against a Charge with a Delayed Action (set by the style). |
| Opposing Force | +1 Block or +1 Parry (set by the style). |
| Randori | −1 penalty on Dirty Trick, Vitals or Eye location (set by the style). |
| Releasing Talons | Disarm penalty −1. |
| Rolling Clouds | Falling damage DV −1. |
| Rooted Tree | +1 Physical limit when resisting Push, Shove or Sacrifice Move. |
| Silken Storm | Splitting the Damage penalty −1. |
| Soaring Shackles | Pin penalty −1. |
| Stagger | Shake Up penalty −1, or Eye, Ear or Sternum location penalty −1. |
| Strike the Darkness | Blind-fighting penalty −1. |
| Sweep | A successful Knock Down also deals melee damage, always Stun. |
| Thunder Strike | Harder Knock penalty −1. |
| Ti Khao | +1 DV while clinching. |
| Tricking | Trick Shot penalty −1. |
| Two-Headed Snake | Feint penalty −1. |
| Two-Weapon Style Attack | Two weapons with Reach ≤1, treated as one: use the lesser Reach and add +1 Accuracy and +1 DV to the longer weapon. |
| Two-Weapon Style Defense | +2 to Full Defense against close combat when holding two weapons. |
| Yielding Force | +1 to Riposte, Counterstrike, or Throw (Throw Person and Sacrifice Throw) (set by the style). |

Electricity with martial arts (RG p.140–141): see §5.1.

### 2.8 Core baseline the options build on [CORE]

**Firing modes (SR5 p.178–180)**

| Mode | Action | Rounds | Defense modifier | Notes |
|---|---|---|---|---|
| SS | Simple | 1 | 0 | No progressive recoil |
| SA | Simple | 1 | 0 | – |
| SB (semi-auto burst) | Complex | 3 | −2 | – |
| BF | Simple | 3 | −2 | – |
| LB | Complex | 6 | −5 | – |
| FA simple | Simple | 6 | −5 | – |
| FA complex | Complex | 10 | −9 | – |
| Suppressive | Complex | 20 | – | No recoil |

- Running short of ammo: each defense modifier shrinks by 1 per missing round. Suppressive fire loses 1 m of width per 2 missing rounds, rounded down (SR5 p.180).
- Recoil compensation = 1 + ⌈STR/3⌉ + the weapon's RC. Each round fired adds 1 recoil. Recoil persists until the shooter takes a Simple or Complex Action other than shooting. When splitting a pool, apply recoil first. RG-E also corrected RG's p.110 recoil summary to STR/3 (SR5 p.175).

**Suppressive fire (SR5 p.179–180)**

- The zone is a triangle from the shooter out to a chosen range (up to the weapon's maximum): 10 m wide at the far end, 2 m high.
- Test: Weapon skill + Agility [Accuracy]. Smartlink, laser and tracer bonuses count. Record the hits.
- The zone lasts until the end of the Combat Turn while the shooter neither moves nor takes another action.
- Anyone in or adjacent to the zone suffers −(hits) to all actions.
- Anyone in the zone who is not prone or behind full cover, or who enters or leaves it, rolls Reaction + Edge (full rating, plus Full Defense dice) against a threshold of the hits. On a failure they take the weapon's base DV plus ammo modifiers.
- Escapes: a Free Action Drop Prone, or Hit the Dirt. Standing up again means rolling again.
- Overlapping zones: only the highest penalty applies, but a target rolls against every zone, at −1 per previous roll.

**Shotgun chokes (SR5 p.180–181).** Switching choke is a Simple Action, Free with a smartlink. Narrow: Defense −1 at all ranges.

| Range | Medium: DV / Acc / Def / targets within spread | Wide: DV / Acc / Def / targets within spread |
|---|---|---|
| Short | −1 / 0 / −3 / 2 within 2 m | −3 / 0 / −5 / 2 within 3 m |
| Medium | −3 / 0 / −3 / 3 within 4 m | −5 / 0 / −5 / 3 within 6 m |
| Long | −5 / −1 / −3 / 4 within 6 m | −7 / −1 / −5 / 4 within 9 m |
| Extreme | −7 / −1 / −3 / 6 within 8 m | −9 / −1 / −5 / 6 within 12 m |

**Defense modifiers (SR5 p.189–190).** Defense tests:

| Situation | Modifier |
|---|---|
| Inside a moving vehicle | +3 |
| Prone | −2 (against ranged attacks only within 5 m) |
| Unaware | no Defense test; the attack becomes a Success test |
| Reach difference | ±1 per point |
| Receiving a Charge with a Delayed Action | +1 |
| Each previous defense since own last phase | −1 cumulative |
| Flechette narrow / medium / wide | −1 / −3 / −5 |
| FA complex | −9 |
| LB or FA simple | −5 |
| BF or SB | −2 |
| In melee, targeted by a ranged attack | −3 |
| Running | +2 |
| Good cover (>50% hidden; Take Cover action) | +4 |
| Partial cover (25–50%) | +2 |
| Targeted by an area-effect attack | −2 |

- A tie against a target in cover hits through the cover. The barrier rules then apply (SR5 p.190).
- Shooting into melee: if the target out-rolls the shot, the shooter's allies in that melee must defend against the original hits, with the same penalties (SR5 p.190).

**Melee modifiers (SR5 p.187).** Attacker:

| Situation | Modifier |
|---|---|
| Charging | +2 |
| Prone | −1 |
| Called shot | −4 |
| Superior position | +2 |
| Off-hand | −2 |
| Friends in melee (flat) | +1 |
| Opponent prone | +1 |
| Touch-only | +2 |

- Melee teamwork (SR5 p.188): a Complex Action; Combat skill + Agility [Accuracy] opposed by the target's Intuition. Hits pass to the next ally as bonus dice. At most 3 chained teamwork attacks.
- Multiple Attacks (SR5 p.196): a Free Action. Build the full pool, apply all modifiers and full recoil, then split. Maximum attacks = ½ Combat skill.

**Surprise (SR5 p.192–194).** Reaction + Intuition (3), with no limit. Alerted: +3. Lying in ambush: +6. Failure: Initiative −10 and no Defense test until the character's next phase; 1 Edge restores the Defense test. Critical glitch: no action in the first phase, plus the −10 for entering late. A surprised character cannot act against non-surprised characters. AMBIGUOUS: the Drop Prone and Take Cover action texts (SR5 p.166) forbid both while surprised, but Effects of Surprise (SR5 p.194) names dropping prone as allowed.

**Interception (SR5 p.194).** See §2.3. Evade is the counter.

**Knockdown (SR5 p.194).** Boxes taken from one attack *exceeding* the Physical limit cause a forced Drop Prone; 10+ boxes always do. Gel rounds count the Physical limit as 2 lower for this check. AMBIGUOUS: RG p.110 says "equal to or greater than". Standing while wounded takes Body + Willpower (2) with wound modifiers (SR5 p.166).

**Subduing (SR5 p.195).** Unarmed attack. If STR + net hits > the target's Physical limit, the target is grappled, with no damage. Escape: Complex Action, Unarmed + STR [Physical], threshold = net hits. A subdued target counts as prone. Holding costs a Complex Action each phase, plus one option:

- Re-roll to tighten the hold at +2. Net hits add; if the target wins, they subtract.
- Deal Stun DV = STR, resisted with armor.
- Knock Down at +2.

---

## 3. Ammunition

### 3.1 Core ammo (SR5 p.433–434)

Ammo modifiers add to the weapon's DV and AP.

| Ammo | DV | AP | Special |
|---|---|---|---|
| APDS | – | −4 | – |
| Assault cannon | – | – | Assault cannons only. |
| Explosive | +1 | −1 | Critical glitch = misfire: the target is missed, the shooter resists the weapon's DV + 1, and the weapon is destroyed. |
| Flechette | +2 | +5 | Better against unarmored targets. Weapons marked (f), such as the Tiffani Needler, already include it; do not apply it twice (SR5 p.425). Shotgun shot uses the flechette rules (SR5 p.180). |
| Gel | +0, becomes Stun | +1 | Physical limit −2 for the knockdown check. |
| Hollow point | +1 | +2 | – |
| Injection dart | – | – | Delivers its payload only with ≥1 net hit against an unarmored target or ≥3 net hits against an armored one. Injection vector. |
| Regular | – | – | – |
| Stick-n-Shock | base −2, Stun electricity | −5 flat, replacing the weapon's AP | Electricity (§5.1). |
| Tracer | – | – | Full-auto weapons only, loaded as every 3rd round. +1 Accuracy when firing >1 round in a phase (stacks with a laser sight, not with a smartgun). Shifts wind and range conditions one row up (SR5 p.175). |
| Taser dart | – | – | Taser ammo. |

### 3.2 Run & Gun ammo (RG p.55; RG-E additions)

| Ammo | DV | AP | Special |
|---|---|---|---|
| EX-Explosive | +2 | −1 | – |
| Frangible | −1 | +4 | Barriers count double armor against it. |
| Flare | −2 / +2 | +2 / −3 | First value under 60 m, second at 60–62 m. No effect beyond 62 m. May set the target alight (SR5 p.171). |
| Tracker | −2 | −2 | RFID tag. Stays in the body if the target is damaged; embeds in armor if all damage is resisted. On a grazing hit, roll the shooter's Edge: ≥1 hit means it is in the armor, 0 means it is lost. |
| Capsule | −4 | +4 | On any hit, grazing included, the capsule's chemical is delivered. Always uses Light Pistol ranges. One dose fills 5 rounds; loading is Logic + Armorer [Mental] (12, 1 min) per round. |
| AV (RG-E) | – | −1 personal / −5 vehicle | – |
| Gyrojet (RG-E) | −2S(e) as printed | −5 | AMBIGUOUS: electric-Stun notation on a rocket round looks like a typo. |
| Gauss (RG-E) | – | – | – |
| Flamethrower fuel canister (RG-E) | – | – | 4 charges. |

### 3.3 Hard Targets ammo (HT p.188–189)

| Ammo | DV | AP | Special |
|---|---|---|---|
| Depleted uranium | +1* | −5 | The target catches fire (SR5 p.171). AMBIGUOUS: the asterisk has no footnote. |
| Hand loads | +1 DV **or** −1 extra AP | – | Crafted with an Armorer extended test. Threshold/interval: regular firearm 4/30 min, special firearm 6/30 min, regular heavy 8/1 h, special heavy 10/1 h. |
| Hi-De | – | – | Undetectable by MAD. Uncompensated recoil doubled (stacks with the heavy-weapon multiplier). −1 DV at Long and Extreme range. |
| Silver bullets | – | "2" printed | Triggers the Allergy quality in allergic beings. AMBIGUOUS sign on the AP. |
| Subsonic | −1 | – | −1 on Perception tests to hear or locate the shot (−2 with a suppressor). Range penalties are 1 worse. |
| Wood pulp (capsule type) | −4 | "4" printed | Wood-allergy beings. AMBIGUOUS sign on the AP, probably +4 like capsule rounds. |

### 3.4 Arrowheads, arrows and bows

Arrowheads (RG p.24):

| Head | Acc | DV | AP | Special |
|---|---|---|---|---|
| Barbed | – | +1 | – | Removing it safely: First Aid + Logic [Mental] (3). Failure: (3 − hits) unresisted P. |
| Explosive | −1 | +2 | −1 | – |
| Hammerhead | −1 | +1, becomes Stun | +2 | – |
| Incendiary (white phosphorus) | −1 | special | – | Any hit, grazing included, deals 8P at AP −6, then burns for 3 CT at 6P AP −4 each turn as fire damage. Wireless: burst before impact across 2 targets within 1 m; each defends separately, and neither takes the 8P, only 6P AP −4 for 4 CT. AMBIGUOUS: 3 vs 4 CT. |
| Screamer | −2 | −2, becomes Stun | +6 | Signal sound. |
| Stick-n-Shock | −1 | 8S(e) | −5 | – |
| Static shaft | – | +4S(e) | – | Arrow shaft. |

Other arrows and bow rules:

- Ares Monotip arrows: AP −2 (HT p.186).
- Seeker shafts (HT p.187): need a bow smartlink. Lock on as a Simple Action (Free when wireless). +1 die, and up to 2 points of negative situational modifiers (wind, cover, movement) are cancelled.
- Bows (HT p.197): a traditional bow can Overdraw as a Free Action, dealing damage as Rating +1 (max 10); a critical glitch breaks it. Take Aim can be held for Body CT with a traditional bow, Body × 4 CT with a compound bow. Only compound bows can take a smartlink. Laser sights on bows and crossbows are useless beyond Short range.
- Core bows (SR5 p.183, 423): −3 dice per point of STR below the bow's minimum. Damage and range use the lowest of STR, bow rating and arrow rating.

---

## 4. Explosives and area effects

### 4.1 Grenades, rockets and missiles (SR5 p.435; RG p.102 with RG-E)

| Item | DV | AP | Blast |
|---|---|---|---|
| Flash-bang | 10S | −4 | 10 m radius, full strength throughout |
| Flash-pak | – | – | Anyone looking toward it: −4 on attacks (flare-compensation goggles −2, cyber or retinal −1). 10 charges, 1 per CT. |
| Fragmentation grenade | 18P(f) | +5 | −1/m |
| High-explosive grenade | 16P | −2 | −2/m |
| Gas | as the chemical | – | 10 m radius, about 4 CT |
| Smoke / thermal smoke | – | – | "10 m radius" in the table, "diameter of 10 meters" in the text (AMBIGUOUS). About 4 CT. Applies smoke or thermal-smoke visibility modifiers. |
| Paint grenade (RG p.102; RG-E sets 10 m radius) | – | – | Marks everyone in the radius. Defeats invisibility. |
| AV rocket | 24P | −4, or −10 vs vehicles and barriers | −4/m |
| Fragmentation rocket | 23P(f) | +5 | −1/m |
| HE rocket | 21P | −2 | −2/m |
| Missile | as rocket | as rocket | Guidance uses the Sensor rating. AMBIGUOUS: the pages read give no mechanic for how Sensor applies. |

### 4.2 Delivery (SR5 p.181–182)

**Throw.** Simple Action. Throwing Weapons + Agility [Physical] (3) at a *location*. Thrown ranges: standard grenades 2/4/6/10 × STR, aerodynamic 2/4/8/15 × STR (SR5 p.185).

**Launch.** Simple Action. Heavy Weapons + Agility [Accuracy] (3). Grenade launcher range 5–50/100/150/500 m; missile launcher 20–70/150/450/1,500 m.

**Arming.** Launched grenades arm after 5 m and do not detonate before that. Disarming the safety: Armorer + Logic [Mental] (4, 10 min) per SR5 p.182, or (4, 5 min) per SR5 p.434. Rockets and missiles arm at 10 m (SR5 p.435). AMBIGUOUS: the safety timings and arming distances conflict between pages.

**Scatter.** If the threshold of 3 is missed:

- Direction: 2D6 on the clock diagram. 7 = beyond the target along the line of fire; 2 or 12 = back toward the attacker.
- Distance:

| Weapon | Scatter |
|---|---|
| Standard grenade | 1D6 − hits m |
| Aerodynamic grenade | 2D6 − hits m |
| Grenade launcher | 3D6 − hits m |
| Missile | 4D6 − hits m |
| Rocket | 5D6 − hits m |

- A result ≤0 lands on target. Extra hits never add DV.
- Airburst link (wireless only, used with the wireless trigger): −2 m per net hit instead of −1 per hit (SR5 p.431).
- AMBIGUOUS: the wireless trigger "reduces scatter" by an unstated amount. The airburst link's "net hit" has no opposing roll to net against.

**Triggers (thrown and launched alike).**

- Timer: detonates "in the next Combat Turn on the Initiative Score it was thrown at, minus 10". AMBIGUOUS: this reads as "Init − 10" even though it says next turn; the likeliest intent is the next Initiative Pass at score − 10.
- Motion sensor / impact: a missed attack (0 net hits) scatters the full distance, then explodes at once. A glitch doubles the scatter. A critical glitch explodes on the thrower.
- Wireless: detonate with a Free Action with DNI, or a Simple Action without DNI on a later phase with no scatter reduction. The grenade and rocket wireless bonus allows the link trigger without DNI (SR5 p.435–436).

**Defense.** The table gives −2 when targeted by an area attack, but the grenade procedure (land, then apply blast) never states whether creatures in the blast get a Defense test or only Damage Resistance. **AMBIGUOUS.**

### 4.3 Blast resolution (SR5 p.182–183)

- **Falloff:** DV drops per metre from the blast point at the item's Blast rate.
- **Confined space ("chunky salsa"):** first check whether walls and doors survive (Destroying Barriers). If they hold, the wave reflects back. A character hit by both the outgoing and reflected waves takes the *sum* of the two DVs at those distances. Repeated reflections keep adding. The book's example sums every reflection until the wave's DV reaches 0.
- **Multiple simultaneous blasts** (same Initiative Score, same target): take the highest DV and add half of each lower DV. AMBIGUOUS: "half the value of the lower DVs" could mean half of their sum. AP = the best AP, improved by 1 per extra explosion.
- **Boom-bolas** (RG p.27): a bola hit puts the bound grenades at 0 m, using the multiple-blast rules.
- **Vehicles:** area attacks hit both the vehicle and its passengers (SR5 p.205, plus SR5 errata).

### 4.4 Responses to incoming explosives

See §2.3: Right Back at Ya!, Run for Your Life / Dive on the Grenade, Dive for Cover, Hit the Dirt, Lucky Cover.

### 4.5 Demolition charges (SR5 p.436; RG p.176–191)

**Charge DV.**

- DV = effective rating × √kg, rounded down (SR5 p.436). The effective rating rises by 1 per hit on Demolitions + Logic [Mental] ("shaping").
- RG p.176 gives a lookup table of rating × kg.
- Homemade explosives: rating varies ±0–15, set secretly by the GM. At 0 they do not explode (RG p.177).

**Blast falloff.**

- Circular: −2/m.
- Directional (shaped, ≤60° arc): −1/m.
- Shaping makes the blast directional and lets it target a component (RG p.183).

**Armor and AP.**

- Charge attached to the target: the target's armor is halved; RG states this as DV × 2 and AP = −½ Armor.
- Anything else near the blast: AP −2.
- Tamped charge: DV × 4 instead of × 2, AP −½ Armor. The tamping material must have Structure ≥ ½ the target's Structure (RG p.177, 181).

**Situational DV.**

- Gas leak: +20P.
- Ignited fuel: +20P (RG p.177).
- Secure buildings keep vehicles ≥10 m away, so a circular blast loses 20P before reaching the wall (RG p.185).

**Shrapnel.** A destroyed barrier throws shrapnel with DV = explosive DV − barrier Structure, falling off at −1/m (SR5 p.436).

**Vehicle bombs (RG p.186).**

1. The vehicle rolls Body + Armor, using its armor at half value against the internal explosion.
2. Outside DV = base DV − vehicle Body − current Armor − hits, plus 20P if a fuel-engine vehicle is destroyed.
3. That DV spreads as a circular blast at −2/m.

**Passenger bombs (RG p.187–188).**

- The charge must be shaped. Occupants inside the 60° arc take the directional damage first; others treat it as circular, −2/m.
- All of it is Physical regardless of armor.
- The vehicle then resists what is left (subtract the passengers' resistance hits), with AP −2 against vehicle armor.
- A vehicle that is damaged but not destroyed catches fire: 1 automatic box per CT. A fuel vehicle whose track fills explodes, and occupants resist 20P.

**Barrier and structure thresholds (RG p.179).** Minimum DV for a 1 m hole:

| Material | Fragile | Cheap | Average | Heavy | Reinforced | Structural | Heavy Structural | Armored | Hardened |
|---|---|---|---|---|---|---|---|---|---|
| Min DV | 2 | 3 | 6 | 9 | 13 | 16 | 20 | 23 | 28+ |

Vehicles: bike 9, car 14, boat 18, limousine 22, truck/van 26. For buildings see RG p.179.

**Breaching thin barriers (RG p.191).** Scale Structure and Armor by thickness / 1 m, rounding up. A breaching charge is always surface-placed: DV × 2, and Armor −½.

**Misc.** Nitroglycerin: if knocked down or dropped more than 0.5 m, roll 8 dice; a glitch detonates it (RG-E for RG p.194). Safety fuse burns 1 cm/s, which is 3 cm per CT (RG p.197).

### 4.6 Flechette suppressive fire (RG p.120–121)

Uses the flechette shotgun's choke. Targets cannot avoid it with Drop Prone. Narrow choke only grants the Enhanced Suppression property plus the normal narrow modifiers.

| Range | Medium: DV / Acc / Def / extra width | Wide: DV / Acc / Def / extra width |
|---|---|---|
| Short | −1 / 0 / −3 / +4 m | −3 / 0 / −5 / +6 m |
| Medium | −3 / 0 / −3 / +8 m | −5 / 0 / −5 / +12 m |
| Long | −5 / −1 / −3 / +12 m | −7 / −1 / −5 / +18 m |
| Extreme | −7 / −1 / −3 / +16 m | −9 / −1 / −5 / +24 m |

AMBIGUOUS:

- Whether "extra width" adds to the standard 10 m end width.
- Whether the Defense adjustment applies to the Reaction + Edge avoidance test.
- Which range band applies to a target inside a zone that spans several bands.

### 4.7 Other area weapons

**Flamethrowers (RG p.49).**

- Igniting takes a Complex Action; Simple with wireless to a PAN, Free with wireless DNI.
- Area attack: Complex. Up to 2 extra targets, each within 2 m of another target. One attack roll, separate Defense tests, DV −2 per extra target.
- Suppressive fire uses 4 shots and follows the Flechette Suppressive Fire rules (§4.6).
- Fire damage (§5.2); sets most items in the area alight.
- Taser ranges, but only −1 at Extreme and 0 at Long or closer.

**Ares Screech sonic rifle (RG p.26, RG-E).** 7S. Targets and DV follow the shotgun choke rules. Resisted with **Willpower, no armor**; damper earware gives +2. Hush or Silence: −1 DV per spell hit. Any target hit suffers Disorientation and Nausea (SR5 p.409), using the Damage Resistance test in place of a Toxin Resistance test. Spirits are immune.

**Gas, capsule rounds and injection darts.** Resolve through toxins (§5.6).

---

## 5. Special damage types (combat resolution only)

### 5.1 Electricity, marked (e) (SR5 p.170–171; RG p.124, 140–141)

**Damage and resistance.**

- Stun or Physical depending on the source. Against drones and electronics it is always Physical.
- Tasers and electric weapons have AP −5 flat (SR5 p.424).
- The Nonconductivity armor mod adds its full rating to Armor (SR5 p.438). The GM may add other factors, such as a soaked target.

**Secondary effect.** Only if at least 1 box gets through:

- −1 to all actions and Defense tests (not Damage Resistance) for 1 CT.
- Initiative Score −5 immediately.
- Further damaging hits do not stack the penalty or the Initiative loss; each extends the duration by 1 CT.
- If Initiative drops to ≤0, the last action is lost. If the character has no Initiative left, the loss applies at the start of the next turn.
- Drones and electronics: secondary Matrix damage = ½ the Physical taken, rounded down.
- Vehicles: no secondary effect.

**Weapons.**

| Weapon | Stats | Source |
|---|---|---|
| Stun baton | 9S(e), AP −5, Reach 1, 10 charges | SR5 p.422 |
| Shock gloves | 8S(e), AP −5, Unarmed skill, 10 charges | SR5 p.423 |
| Riot shield | 9S(e), AP −5 | SR5 p.438 |
| Yamaha Pulsar | 7S(e) | SR5 p.424 |
| Defiance EX Shocker | 9S(e); melee contacts Acc 3, 8S(e), Reach 0 | SR5 p.424 |
| Shock frills | electricity damage on touch, Unarmed skill, 10 charges. AMBIGUOUS: no DV printed in SR5. | SR5 p.438 |
| ShockNet | 8S(e), AP −5. Two charges: one on contact, one at the start of the next CT. | RG p.28 |
| Electro-shocker gun accessory | 5S(e) to an unauthorised user | RG p.50 |

**With touch attacks and martial arts.**

- A shock weapon may deal damage with a touch-only attack (+2, ties win), but net hits do not add DV (RG p.124).
- A martial artist chooses: normal damage with technique bonuses, *or* shock damage without net hits or technique boosts.
- While grappling or clinching, shocking costs a Free Action if the weapon is touching, otherwise a Simple Action. The target defends at −3, a tie succeeds, and there is no net-hit DV (RG p.140–141).

### 5.2 Fire (SR5 p.171–172)

- Damage is Physical.
- **Catch-fire test:** Armor + Fire Resistance − |Fire AP| (subtract the magnitude: the book's example is Armor 9 − 6), with threshold = the attack's net hits. A failure means the item or person is burning. Armor accessories are not included but may get their own test.

| Fire source | Fire AP |
|---|---|
| Open flame | −2 |
| Fire spell | −Force |
| Flame weapon | −6 |

- **Burning:** 3P at the end of each CT, rising by 1 at the start of each later turn until the fire is put out or the item is destroyed. Fire can spread to nearby flammables.
- **Extinguishing:** Agility + Intuition; each hit reduces the fire's DV by 1. The SR5 example treats stop-drop-roll as a Complex Action plus Drop Prone.
- Fire Resistance adds its rating to Armor both for resisting and for the catch-fire test (SR5 p.438).
- Other sources: depleted uranium rounds and flare rounds can ignite; white phosphorus is in §3.4; vehicle fire in §4.5.

### 5.3 Acid (SR5 p.170)

- Physical. Each hit reduces Armor by 1, applied to worn armor first.
- Until it is removed or neutralized, every CT: base DV −1, damage is applied again, and Armor drops another 1. It stops when the DV reaches 0.
- The GM may add Light Smoke around the target.

### 5.4 Cold (SR5 p.170)

- Physical. Directly hit armor rolls an Armor test (its rating in dice). 0 hits: it breaks and is repairable. Glitch: destroyed. Critical glitch: destroyed dangerously.
- Insulation adds its rating to Armor against cold (SR5 p.438).

### 5.5 Falling and fatigue (SR5 p.172)

- **Falling:** more than 3 m of fall deals DV = metres fallen, AP −4, resisted with Body + Armor. Distance fallen: 50 m in the 1st CT, 150 m in the 2nd, 200 m per CT after that. Rolling Clouds reduces the DV by 1.
- **Sprint fatigue:** sprinting in consecutive phases or turns deals 1S, 2S, 3S… resisted with Body + Willpower, no armor. Running alone deals it every 3 minutes.

### 5.6 Toxins delivered in combat (SR5 p.409–410)

- **Resistance test:** at the end of the CT set by the toxin's Speed, roll Body + Willpower + protective gear rating. Each hit reduces Power by 1. At 0 there is no effect; otherwise apply the effects at the remaining Power.
- Each extra dose: Power +1. Each re-exposure test: Power +1 cumulative.
- Penetration works like AP against protective gear.

| Toxin | Vector | Speed | Pen | Power | Effects |
|---|---|---|---|---|---|
| CS / tear gas | contact, inhalation | 1 CT | 0 | 8 | Disorientation, Nausea, Stun |
| Nausea gas | inhalation | 3 CT | 0 | 9 | Disorientation, Nausea |
| Neuro-Stun VIII / IX / X | contact, inhalation | 1 CT | 0 / 0 / −2 | 15 | Disorientation, Stun |
| Pepper Punch | contact, inhalation | 1 CT | 0 | 11 | Nausea, Stun |
| Narcoject | injection | immediate | 0 | 15 | Stun |
| Gamma-scopolamine | injection | immediate | 0 | 12 | Paralysis (+ truth serum) |

Delivery hooks:

- Injection darts need net hits: ≥1 against an unarmored target, ≥3 against an armored one (§3.1).
- Capsule rounds deliver on any hit (§3.2).
- RG5 makes every injection hit deliver.
- Called shots Hit 'em Where It Counts and Down the Gullet: §1.6.
- Blowgun: the toxin must target an unarmored location using the location rules (RG p.26).
- Run for Your Life / Dive on the Grenade halves a gas grenade's radius (§2.3).

### 5.7 Lasers (RG p.47)

- No recoil.
- DV −1 per range band beyond Short (Medium −1, Long −2, Extreme −3).
- DV −1 / −2 / −3 for Light / Moderate / Heavy visibility conditions. Both reductions stack.

### 5.8 Sonic

Screech (§4.7) is resisted with Willpower and no armor.

---

## 6. Other rules useful for automation

### 6.1 Barriers and cover (SR5 p.197–198)

**Shooting through a barrier.**

- If the target is completely hidden, the attacker is at −6 (blind fire) and the target counts as unaware.
- Transparent barriers give no cover but must still be penetrated.
- If the modified DV does not exceed the barrier's Armor (after AP), the attack stops completely. AMBIGUOUS: the rule says "does not exceed", but the SR5 p.198 example lets 12P go through Armor 12. Pick one convention for DV = Armor.
- Otherwise a penetrating weapon (bullet or thrust) does 1 box to the barrier, or 2 / 3 / 4 boxes for 3 / 6 / 10 rounds. That amount is subtracted from the damage to the person behind; the rest passes through.
- Non-penetrating attacks: the barrier rolls Structure + Armor, and damage beyond its Structure carries through.

**Barrier ratings (Structure / Armor):**

| Material | Structure / Armor |
|---|---|
| Fragile | 1/2 |
| Cheap | 2/4 |
| Average | 4/6 |
| Heavy | 6/8 |
| Reinforced | 8/12 |
| Structural | 10/16 |
| Heavy structural | 12/20 |
| Armored | 14/24 |
| Hardened | 16+/32+ |

Each m² at 10 cm thick has boxes equal to its Structure.

**Destroying a barrier.**

- The attack is unopposed; hits add DV.
- The barrier resists with Structure + Armor and ignores Stun.
- Contact explosives and AV rockets deal DV × 2. Melee and combat spells are unchanged.
- Each Structure-worth of damage opens 1 m² of hole.
- Frangible ammo faces double Armor from barriers (RG p.55).

**Body as a shield.** The held body's Body stands in for Structure, and its armor counts normally. The holder takes −(Body difference) on Agility and Reaction. AMBIGUOUS: the text says "difference between the holder's Strength and the shield's Body", sign unclear.

### 6.2 Vehicles and passengers (SR5 p.183, 205)

- An attack targets either the passengers or the vehicle. Ramming, suppressive fire, shotgun shot and area attacks hit both.
- Passengers count as in Good Cover (+4) on top of the +3 for a moving vehicle, but defend at −2. The vehicle's Armor adds to their personal armor.
- Firing a handheld weapon from a moving vehicle: −2.
- Vehicle-mounted weapons always need a Complex Action.

### 6.3 Dying and stabilization

**Core (SR5 p.170).**

- Stun beyond the track overflows into Physical at 1 box per 2 Stun.
- Physical overflow beyond Body means death.
- Untreated, the character takes +1 box every (Body) **minutes** until treated.
- First Aid in combat: Complex Action, threshold 2. It takes CT equal to the boxes healed (SR5 p.205–206).

**Care Under Fire [OPT] (BB p.14).**

- Any single attack dealing ≥5 Physical boxes makes the wound progressive: +1 box every (Body) **Combat Turns** until stabilized. The progression continues into overflow, and death comes at overflow > Body.
- Stabilization: First Aid + Logic, extended, one Complex Action per roll. Threshold = total Physical boxes, including overflow and any boxes gained during the attempt. Healing modifiers apply.
- Success stops progression but heals nothing.
- Each net hit cancels 1 point of wound modifier for (medic's First Aid rating) hours. The same test can cancel wound modifiers from non-progressive damage (Stun + Physical).
- Trauma patch or the drug Crash: the patient rolls a Body-only stabilization test at the end of each CT, or adds Body to the medic's next pool.
- AMBIGUOUS: BB describes core overflow as "1 box per (Body) combat turns", but SR5 p.170 says minutes.

**Dead Man's Trigger:** §2.4.

### 6.4 Nets, bolas and similar entangling weapons

| Weapon | Mechanics | Source |
|---|---|---|
| Thrown net | Resolved with the grazing-hit rule: a hit puts the target in subduing combat. To break free: Agility + Unarmed or Agility + Escape Artist (Complex), threshold = net hits. Range: half of throwing-knife range, rounded up. | RG p.25 |
| Net gun | Light-pistol ranges. A large net on a normal target gives −2 Agility; a normal net on a large target gives +2 Agility. ShockNet: §5.1. | RG p.28 |
| Standard bola | (STR+3)S, AP +4. The target rolls Agility + Gymnastics [Physical] against the net hits or falls prone. Removing it: Agility + Escape Artist [Physical] (6, 1 phase), or a knife and a Complex Action. Shuriken ranges. | RG p.27 |
| Monofilament bola | Hits as (STR+3)S AP +4, then the target must resist 12P AP −8 as well as the Agility + Gymnastics test. Every escape or move attempt calls for another Damage Resistance test. | RG p.27 |
| Underbarrel bola launcher | Heavy-pistol ranges, Exotic Ranged (Bola) skill. | RG p.53 |

### 6.5 Miscellaneous resolution notes

- **Grazing hit** (SR5 p.173): a tie in the opposed test deals no damage, but contact is made. Contact payloads (nets, capsules, tracker rolls, white phosphorus) key off it.
- **Monofilament whip** (SR5 p.423): glitch = entangled and must be freed before the next proper attack. Critical glitch = hits yourself for base damage. The wireless safety stops the glitch entanglement.
- **Ares S-III Super Squirt** (SR5 p.429): no damage. A successful hit delivers its chemical load as a contact-vector toxin. Light Pistol ranges.
- **Fichetti Pain Inducer** (SR5 p.430): resolve as a toxin with Power 8 and Speed Immediate, resisted with Body + Willpower. If the remaining Power > the target's Mental limit, the target spends its next Action Phase fleeing the pain. The shooter can keep the beam on the target with a Complex Action each time. A target that cannot leave the beam suffers a dice penalty equal to the remaining Power on all tests while the beam stays on. 10 charges, SMG ranges.
- **Garrote** (RG p.20): Exotic Melee (Garrote) skill. Standard (STR+4)S AP −6; monofilament (STR+6)P AP −8. The attack uses a called-shot location modifier (not specified which; AMBIGUOUS, Neck is the natural fit) and needs ≥1 net hit; it then works like subduing. On later phases the attacker deals the weapon's damage and may also tighten the hold with another attack or knock the target down. To break free: Agility + Unarmed Combat [Physical], threshold = the attacker's total net hits, or a Blast out of Hands-type called shot against the attacker's grip.
- **Bullwhip** (RG p.20): (STR+1)P, AP +3, Reach 2. Snatch a held item: Blast out of Hands plus an opposed Strength test, at +2 for the whip-wielder, which pulls the item toward the attacker. Trip: Knock Down called shot. Both need range ≤2 m.
- **Maul stun staff** (RG p.20): Reach 2, 9S(e), AP −5. Electricity (§5.1).
- **Wireless smartgun** (SR5 p.433): +1 die with a smartlink in gear, +2 with an implanted one. Accuracy +2.
- **Broken-weapon repair** (RG p.143, RG-E costs): Accuracy loss threshold 12, AP loss 18, Reach loss 24, each with a 1 h interval.
- **Environment** (SR5 p.175): two or more conditions at the −6 level give −10. The compensation-gear shifts are on the same page.
- **Ranges** (SR5 p.185): one table covers all weapon classes. Flamethrowers, lasers, capsule rounds, gun canes and net guns have their own overrides, noted above.

### 6.6 Not covered, deliberately

- RG underwater, low-gravity, zero-g and space combat modifiers (RG p.158–167).
- Environmental hazards (RG p.147–158).
- Remaining RG melee-weapon entries without special resolution rules (RG p.19–24); the garrote, bullwhip and stun staff are covered in §6.5.
- Armor-chapter item specials (RG p.56–90).
- HT weapon modifications (HT p.180–183).
- Building and vehicle demolition procedure details beyond the DV mathematics.
- Background count from explosions (a magic topic).
- Everything magic and Matrix.

---

## 7. AMBIGUOUS items, consolidated

1. No modifier stated for Disarm, Break Weapon, Entanglement, Feint, Pin and Reversal (§1.3).
2. Splitting the Damage: does "AP less than armor" compare magnitudes? (§1.2)
3. Specific-location effects are "one per net hit after the first", so 1 net hit gives no effect (§1.4).
4. Knee includes Knockdown in the text but not in the table (§1.4).
5. One-Armed Bandit: how far the −6 reaches (§0).
6. Bulls-Eye AP: added or replaced, and whether APDS's −4 counts (§1.6).
7. That Hit the Spot and Up the Ante say "varies" (§1.6).
8. RG3 movement penalties vs SR5 running modifiers (§2.1).
9. Brain Blaster's defense modifier (§2.2).
10. Playing Possum: Simple or Complex (§2.2).
11. Lucky Cover's Edge cost (§2.4).
12. Shadow Block vs Full Defense, per the errata example (§2.3).
13. Dog Pile bonus wording (§2.6).
14. Knockdown: "exceed" (SR5) or "equal to or greater" (RG p.110) (§2.8).
15. Gyrojet ammo "−2S(e)" (§3.2). Depleted uranium "+1*" (§3.3). Silver bullet AP sign (§3.3).
16. White phosphorus burns for 3 or 4 CT (§3.4).
17. Smoke grenade radius vs diameter (§4.1).
18. How missile Sensor rating applies (§4.1).
19. Launcher safety-disarm time (10 vs 5 min) and arming distance (5 vs 10 m) (§4.2).
20. Wireless-trigger scatter reduction amount, and airburst "net hits" (§4.2).
21. Timer-grenade timing (§4.2).
22. Whether a grenade or blast victim gets a Defense test (§4.2).
23. Multiple-blast "half the lower DVs" (§4.3).
24. Flechette suppression: extra-width baseline, whether the Defense adjustment hits the Reaction + Edge test, and which range band applies (§4.6).
25. Shock frills DV not printed (§5.1).
26. Body-shield penalty sign (§6.1).
27. Overflow interval: minutes (SR5) vs Combat Turns (BB) (§6.3).
28. Barrier penetration exactly at DV = Armor (§6.1).
29. Whether a surprised character may drop prone (§2.8).
30. Out-of-position penalty for attack-only maneuvers (§2.6).
31. Wood pulp AP sign (§3.3).
32. Which location modifier the garrote uses (§6.5).
