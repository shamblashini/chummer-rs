# SR5 Vehicle, Drone and Rigger Combat: Rules Digest for Automation

## Sources, citation keys and scope

| Key | Book | Page offset used when reading the PDF |
|---|---|---|
| **R5** | Rigger 5.0 (CAT27007) | book page = PDF page − 1 |
| **SR5** | Core Rulebook, 2nd printing | book page = PDF page − 2 |
| **ERR** | SR5 errata (E-CAT2700E) | its vehicle fixes are already in the 2nd printing (see §10) |
| **FAQ** | Shadowrun Missions Combined FAQ v1.3 | these are **Missions rulings, not errata**. Use them as tie-breakers. |

- The folder has **no Rigger 5.0 errata**. `E-CAT27002E_RG-Errata.pdf` is Run & Gun.
- Precedence: R5 beats SR5 where R5 says it replaces something. R5's *Advanced Driving Rules* (R5 p.173–180) are labelled **optional**. The FAQ (p.60) says the R5 chase-range table replaces only the SR5 **Speed-environment** range table. The Handling-environment table stays.
- General Matrix hacking is out of scope. Only rigger-relevant Matrix actions are covered.
- Conventions: `Skill + Attribute [Limit] (Threshold)`, `v.` = opposed. "Vehicle skill" = the matching Pilot skill (Ground Craft, Aircraft, Walker, Watercraft, …; linked attribute Reaction). Gunnery is linked to Agility (SR5 p.146–147).

### Corrections to the task's guesses

| Guess | Actual rule |
|---|---|
| Vehicle CM "8 + Body/2" | **Vehicles 12 + ⌈Body/2⌉, drones 6 + ⌈Body/2⌉** (SR5 p.199). R5 does not change this. The 8 + X form is the Matrix CM (8 + DR/2). |
| RCC shares autosofts up to "Data Processing" | Sharing is **its own rating**: Noise Reduction + Sharing ≤ RCC Device Rating (SR5 p.267). Data Processing is the VR initiative and the limit on Command tests. |
| "Subscription list" | SR5 has none. An RCC slaves up to **Device Rating × 3** drones (SR5 p.267; R5 p.31). |
| Drone initiative Pilot×2 + 4D6 | Confirmed: Pilot×2 + 4D6 (SR5 p.270). |
| A "Command" action | SR5 has **no action named Command**. Riggers command drones with **Send Message** (Simple; SR5 p.242, example p.270–271) or the RCC group command (Simple; SR5 p.267), and operate remotely with **Control Device** (SR5 p.238). |
| "Hardened" vehicle armour | Vehicle armour is **not** Hardened: no automatic hits (FAQ p.34). There is a damage gate instead (§3.6). |

---

## 1. Control modes and the test matrix

### 1.1 The four control modes (SR5 p.265)

| Mode | How it is obtained | Override priority |
|---|---|---|
| **Rigger control (jumped in)** | Control rig + rigger interface + owner or 3 marks; always VR | 1 (highest) |
| **Remote control** | **Control Device** Matrix action from commlink/RCC/deck, in AR or VR (SR5 p.238) | 2 |
| **Manual** | Physical controls in the vehicle (wheel, door-gun grips, AR display in the cab) | 3 |
| **Autopilot** | The vehicle's or drone's Pilot program, acting on its own | 4 (lowest) |

- A device has one controller at a time. A higher method overrides a lower one.
- Once overridden, the device cannot be controlled by an equal or lower method until the Initiative Pass after the current controller lets go (SR5 p.265).
- R5 mods change this (R5 p.154–155):
  - **Manual Control Override**: manual controls always take precedence.
  - **Removed Manual Controls**: no manual mode at all.
  - **Secondary Manual Controls**: a second manual station.
- Drones built with a rigger interface: all drones (SR5 p.265; R5 p.171). Vehicles need the **Rigger Interface** mod: SR5 p.461 (Avail 4, 1,000¥); R5 p.171 (Kit, 1,000¥).

### 1.2 Getting in, jumping in and out

| Action | Type | Requirements | Source |
|---|---|---|---|
| Jump in from AR | Complex | control rig; owner or 3 marks; rigger interface | SR5 p.266 |
| Jump in when already in VR | **Simple** (p.266) | same | SR5 p.266 |
| Jump in from the meat body over a direct cable to the vehicle or RCC | Simple | wired connection | SR5 p.266 |
| "Rigger Jump In" combat action | Complex | VCR + rigger-adapted vehicle | SR5 p.167 |
| **Jump Into Rigged Device** Matrix action | **Complex**. Test EW + Logic [DP] v. Willpower + Firewall; no test if you are the owner or have the owner's permission | 3 marks, VR, rigger adaptation, control rig. Fails if someone else is already jumped in. | SR5 p.241, p.246 |
| Hop drone to drone via RCC | Jump Into Rigged Device; no need to jump out first | slaved to the RCC | SR5 p.266–267 |
| Jump out | Switch Interface Mode (to VR or AR) | — | SR5 p.266 |

- **AMBIGUOUS (jump-in action type):** p.266 says Simple from VR, but p.167 and p.241/246 say Complex. Best reading: **Complex from AR, Simple from VR or over a direct cable** (the specific rigging text); use the p.241 test only for devices you do not own.

### 1.3 Limits by control mode

The FAQ (p.34) gives the limit for each mode; SR5 p.201 adds the AR/VR bonuses.

| Mode | Limit on vehicle and gunnery tests |
|---|---|
| Manual, no AR | vehicle Handling (or Speed) / weapon Accuracy |
| Manual with AR display | +1 to the limit (SR5 p.201 "+1 Handling") |
| Manual or remote in VR (not jumped) | +2 to the limit (SR5 p.201) |
| Remote (Control Device) | **lower of** (normal limit incl. AR/VR bonus) and the controlling device's **Data Processing** (SR5 p.238; FAQ p.34) |
| Jumped in | normal limit **+ control rig rating**. Applies to Handling, Speed, Sensor and mounted-weapon Accuracy (SR5 p.266, p.452). |
| Autopilot | normal limit (Handling / Sensor / Accuracy) |

- AMBIGUOUS: whether the VR +2 Handling (p.201) stacks with the control-rig bonus when jumped in. RAW lists both separately and does not forbid it. Best reading: **stack**, as most tables do; make it a toggle.

### 1.4 Control rig bonuses when jumped in (SR5 p.452, p.266, p.201)

| Bonus | Value |
|---|---|
| Dice | **+Rating dice on all Vehicle skill tests** (p.452) |
| Limits | +Rating to Handling and Speed (p.452). p.266 adds Sensor and the Accuracy of mounted weapons used by the rigger. |
| Thresholds | **Vehicle Test thresholds − Rating, minimum 1** (p.452; p.201; table p.199). R5 vehicle actions also subtract it (R5 p.174). |
| Matrix bonuses | When jumped in, vehicle actions count as Matrix actions, so any Matrix-action bonus applies to Vehicle Control, Gunnery and Sensor tests (SR5 p.266). |
| Noise | none over a direct cable (SR5 p.266–267) |

| Control rig rating | Essence | Avail | Cost |
|---|---|---|---|
| 1 | 1 | 5R | 43,000¥ |
| 2 | 2 | 10R | 97,000¥ |
| 3 | 3 | 15R | 208,000¥ |

Source: SR5 p.452.

### 1.5 Initiative

| Situation | Initiative | Dice | Source |
|---|---|---|---|
| Physical driver, or rigger in AR (remote control in AR) | Reaction + Intuition (+augments) | 1D6 + augments | SR5 p.229 |
| Rigger in VR / jumped in, **cold-sim** | **Data Processing + Intuition** | **3D6** | SR5 p.229–230, p.266 |
| Rigger in VR / jumped in, **hot-sim** | Data Processing + Intuition | **4D6** | same |
| Drone or vehicle acting **autonomously** | **Pilot × 2** | **4D6** | SR5 p.270 |
| Drone with a rigger jumped in | the rigger's VR initiative; the drone has no initiative of its own | — | SR5 p.270 |
| Vehicle in tactical combat | the driver's initiative ("resolved as normal") | — | SR5 p.202 |

- Maximum is 5D6 initiative dice.
- Data Processing in VR is the DP of the device the persona runs on. For an RCC: "Data Processing is used to determine Initiative when running in VR" (SR5 p.267).
- Autopilot that joins mid-turn: it rolls and subtracts 10 for each pass already gone (example, SR5 p.271).
- Swarm (R5 p.31): acts as one drone, so it gets one initiative using the swarm's Pilot.
- **Hot-sim vs cold-sim** (SR5 p.229–230, p.266):
  - Biofeedback is Stun in cold-sim and Physical in hot-sim.
  - Hot-sim adds a dice bonus to Matrix actions, which includes vehicle actions when jumped in.
  - **AMBIGUOUS (hot-sim bonus):** p.266 (rigging) says **+1** die to all Matrix tests including vehicle actions; p.230 (Matrix) says **+2**. Best reading: rigging-specific **+1** for jumped-in vehicle actions and **+2** for ordinary Matrix actions. Make it a config value.

### 1.6 The test matrix

DP = Data Processing of the controlling commlink/RCC. CR = control rig rating. Pilot = Pilot rating. Bonus abbreviations:

- **NR** = Noise penalty (wireless only; §2.6).
- **HS** = hot-sim bonus.

| Test | Physical driver / manual | Remote (Control Device) in AR or VR | Jumped in (VR) | Autonomous (Pilot) |
|---|---|---|---|---|
| **Vehicle Test / maneuver** (SR5 p.199) | Vehicle skill + Reaction [Handling], +1 limit with AR (+2 in VR) | Vehicle skill + Reaction [min(Handling(+1 AR / +2 VR), DP)] − NR | Vehicle skill + Reaction **+CR dice** (+HS) [Handling + CR (+2 VR?)], threshold − CR (min 1) − NR | **Pilot + [Model] Maneuvering** [Handling] (SR5 p.199: Pilot replaces Reaction and mental attributes) |
| **Gunnery, mounted weapon** (SR5 p.183) | manual mount (door gun): **Gunnery + Agility [Accuracy]**. Remote-operated mount fired from the cab (AR/DNI): Gunnery + Logic [Accuracy] | **Gunnery + Logic** [min(Accuracy, DP)] − NR (p.183). *See AMBIGUOUS below.* | **Gunnery + Logic** (+HS) [Accuracy + CR] − NR (p.183 remote-operated + p.266) | **Pilot + [Weapon] Targeting** [Accuracy] (SR5 p.183). **Cannot fire without a matching Targeting autosoft.** |
| **Gunnery with passive targeting** (SR5 p.184) | Gunnery + Logic **[Sensor]** + signature modifiers | Gunnery + Logic [min(Sensor, DP)] | Gunnery + Logic [Sensor + CR] | Pilot + Targeting **[Sensor]** (example p.184) |
| **Sensor / perception** (SR5 p.184, p.270) | Perception + Intuition [Sensor] using the vehicle's sensors | Perception + Intuition [min(Sensor, DP)] − NR | **Perception + Intuition [Sensor + CR]** (+HS) − NR | **Pilot + Clearsight [Sensor]** |
| **Active target lock** (Simple; SR5 p.184) | Sensor Test v. target's Sensor Defense (§3.3) | same, remote | same, jumped | Pilot + Clearsight [Sensor] v. Sensor Defense |
| **Infiltration / stealth vs sensors** (SR5 p.184, ERR) | **Infiltration(Vehicle) + Reaction [Handling]**; dice from the skill ≤ driver's Vehicle skill | AMBIGUOUS: treat as the driven-vehicle line with the DP cap | **Stealth + Intuition [Handling]** v. Perception + Intuition [Mental] (p.270). *See AMBIGUOUS below.* | **Pilot + [Model] Stealth [Handling]** v. Perception + Intuition [Mental] (p.270) |
| **Defence vs attacks** (SR5 p.205) | **Reaction + Intuition** (no limit stated) | AMBIGUOUS (see below) | AMBIGUOUS (see below) | **Pilot + Autosoft [Handling]**. *See AMBIGUOUS below.* |
| **Defence vs sensor lock** (Sensor Defense Table, SR5 p.184 with ERR) | vehicle: Infiltration(Vehicle) + Reaction [Handling] | as driven vehicle | as driven vehicle | drone: **Pilot + [Model] Evasion [Handling]** (ERR changed Stealth → Evasion) |
| **Damage resistance** (SR5 p.205) | vehicle Body + Armor (AP reduces Armor), any mode | same | same | same |
| **Evasive driving** (SR5 p.205) | Free Action; −10 Initiative Score; +Intuition dice to defence; not vs rams | the controller's Intuition | the rigger's Intuition | AMBIGUOUS: drone uses Pilot for Intuition (p.199 "Pilot replaces Mental attributes") |
| **Melee with an articulated arm** (R5 p.165) | — | — | rigger's melee skill (+ Agility?) [Accuracy] | **(Melee autosoft) + Pilot** |
| **Ram, tactical** (SR5 p.203) | Vehicle skill + Reaction v. target Reaction + Intuition (+[Handling] if the target is a vehicle) | as remote | as jumped | Pilot + Maneuvering |

**AMBIGUOUS notes for the matrix:**

- **Remote gunnery.** SR5 p.183 says remote-operated systems use Gunnery + **Logic**. The Control Device example (p.238) says "Gunnery + Agility". Best reading: **Gunnery + Logic** (the specific vehicle rule; ERR p.183 only fixed "Weapon Skill" → "Gunnery" for manual).
- **Jumped-in defence.** p.205 points to p.266 for jumped-in tests, but p.266 gives no defence formula. Best reading: the rigger defends with **Reaction + Intuition**, using the rigger's own attributes as the "driver". Many tables use Vehicle skill + Reaction [Handling]. Make it configurable.
- **Remote-controlled drone defence** (rigger not jumped in) is not covered. Best reading: a drone under Control Device but not jumped into still defends with **Pilot + autosoft**, because the rigger is not "the driver". If the rigger is physically driving it, use Reaction + Intuition.
- **Drone defence autosoft.** p.205 names no autosoft. The candidates are **Evasion** (the defence autosoft per ERR's Sensor Defense fix) and Maneuvering. Best reading: **Pilot + Evasion [Handling]**, with Maneuvering as an option.
- **Jumped-in stealth pool.** Three versions exist:
  1. SR5 p.184: Infiltration(Vehicle) + Reaction [Handling].
  2. SR5 p.270: "Stealth + Intuition [Handling]". SR5 has no Stealth or Infiltration skill; it is Sneaking.
  3. R5 p.178 example: "Sneaking + Reaction [Handling]".

  Best reading: **Sneaking + Reaction [Handling + CR]**, with dice from Sneaking capped at the Vehicle skill (p.184 cap).

**Untrained drones:** SR5 p.183 says drones "cannot fire a weapon untrained". For other autosoft tests without the autosoft, AMBIGUOUS: best reading is the standard defaulting rule (Pilot − 1, where defaulting is allowed).

**Pilot program "confusion"** (SR5 p.269): when something novel or complex happens, roll **Pilot × 2** against a GM threshold. On failure the drone carries on with what it was doing, or stops and asks for orders. R5's Confuse Pilot action forces this test (§5.4).

---

## 2. Pilots, autosofts, RCC, commands, noise

### 2.1 Pilot program (SR5 p.199, p.269; R5 p.126–127)

- Pilot is used in place of **all Mental attributes and Reaction** when no metahuman is actively driving (SR5 p.199).
- Drone **Device Rating = Pilot**, and every Matrix attribute = Pilot (SR5 p.269).
- Pilot programs are device-specific: after about a week in a device they cannot be moved to another (SR5 p.269).
- R5 Pilot prices (p.127):

| Pilot rating | Avail | Cost |
|---|---|---|
| 1 | 4 | 100¥ |
| 2 | — | 400¥ |
| 3 | 8R | 1,800¥ |
| 4 | 12R | 3,200¥ |
| 5 | 16F | 10,000¥ |
| 6 | 24F | 20,000¥ |

- Typical ratings: civilian 1–2, security 3–4, military 5–6.
- Vehicle **Pilot Enhancement** mod **replaces** Pilot (R5 p.167–169). Ratings 1–3 cost [Rating] slots, threshold R×3, Kit; ratings 4–6 cost threshold R×4, Shop.

### 2.2 Autosofts (SR5 p.269–270; R5 p.127)

| Autosoft | Acts as | Model / weapon specific? |
|---|---|---|
| Clearsight | Perception skill | no (but R5 p.127 says every autosoft is made for one drone model) |
| Electronic Warfare | EW skill | no |
| [Model] Evasion | avoiding sensor locks; drone Sensor Defense (ERR) and best reading for defence | model |
| [Model] Maneuvering | Pilot [vehicle type] skill for one drone model | model |
| [Model] Stealth | Infiltration (Sneaking) skill | model |
| [Weapon] Targeting | Gunnery for one specific weapon model | weapon |
| **Smartsoft** (R5 p.127, Restricted) | a smartlink built into the sensors; full smart-weapon use | treated as rating 3 |
| **Group** (R5 p.127) | lets drones answer one command together **without an RCC** (FAQ p.59) | treated as rating 2 |
| **Skillset** (R5 p.127) | gives a listed skill, rating 1–6 | e.g. Demolitions, EW, Lockpicking, Medicine (Restricted); Navigation, First Aid, Mechanic, Hardware, Language, Melee (as Targeting but for one melee weapon), Knowledge |
| Linguistics tweak (R5 p.128) | — | a Pilot holds up to Pilot-rating languages |

- **Rating** is 1–6. The rating is used as the **skill rating**; Pilot is the attribute (test = **Pilot + autosoft rating**).
- **Price:** Avail Rating×2, cost Rating×500¥ (R5 p.127, from ERR).
- **Cap:** a Pilot cannot run an autosoft rated above its own Pilot (R5 p.127). **Exception:** an RCC may run a higher-rated autosoft and share it, and the drone uses it at full rating (R5 p.127).
- **Slots on the drone:** ⌈Device Rating / 2⌉ autosofts plus cyberprograms. Swapping one is a **Complex** Matrix action (SR5 p.269).
- Model lock: an autosoft for model X does nothing on model Y (SR5 p.269; R5 p.127).

### 2.3 Rigger Command Console (SR5 p.266–268)

| Feature | Rule |
|---|---|
| Slaves | up to **Device Rating × 3** drones/devices in its PAN (p.267) |
| **Noise Reduction** rating | straight noise reduction; stacks with other NR (p.267) |
| **Sharing** rating | number of autosofts **running on the RCC** that run on **all slaved drones at once** (p.267) |
| Budget | **NR + Sharing ≤ Device Rating**. Set at boot; change with **Change Device Mode** (Simple; SR5 p.163). DR 1 means only one of the two. |
| Data Processing | VR initiative; **limit for all Command tests** done through the RCC (p.267) |
| Firewall | defends the whole slaved network (p.267) |
| Slave defence | a slaved drone defending in the Matrix uses, **for each rating**, the better of its own or the master's: e.g. the rigger's Willpower for DR, the RCC Firewall (p.267) |
| Marks | a mark on a slave also marks the master. A direct connection to the slave stops it using the master's ratings (p.267). |
| Programs | runs rigger cyberprograms (p.269), e.g. **Signal Scrub = Noise Reduction 2**, Toolbox +1 DP, Encryption +1 Firewall, Biofeedback Filter +2 dice vs biofeedback |
| Spider / WAN | an RCC slaved to a host treats the physical distance to the host's drones as 0 (p.268) |

**Sharing caveats (AMBIGUOUS):**

- SR5 p.267: "if a drone is running **any of its own autosofts**, it cannot benefit from the RCC's autosofts".
- SR5 p.270: "if a drone … isn't running any of its own **programs**, it uses the programs running on the RCC", and this can exceed its slot limit.
- Best reading: the choice is **all or nothing**. A drone with zero local autosofts uses every shared autosoft; a drone with one or more local autosofts uses only its own.
- This differs from **Swarms** (R5 p.31), where the swarm takes the highest of each autosoft across members and the RCC.

**Command Console table** (SR5 p.267):

| Model | DR | Avail | Cost | DP | FW |
|---|---|---|---|---|---|
| Scratch-Built Junk | 1 | 2R | 1,400¥ | 3 | 2 |
| Radio Shack Remote Controller | 2 | 6R | 8,000¥ | 3 | 3 |
| Essy Motors DroneMaster | 3 | 6R | 16,000¥ | 4 | 4 |
| CompuForce TaskMaster | 4 | 8R | 32,000¥ | 5 | 4 |
| Maersk Spider | 4 | 8R | 34,000¥ | 4 | 5 |
| Maser Industrial Electronics | 5 | 8R | 64,000¥ | 3 | 4 |
| Vulcan Liegelord | 5 | 10R | 66,000¥ | 5 | 6 |
| Proteus Poseidon | 5 | 12R | 68,000¥ | 5 | 6 |
| Lone Star Remote Commander | 6 | 14R | 75,000¥ | 6 | 5 |
| MCT Drone Web | 6 | 16R | 95,000¥ | 7 | 6 |
| Triox UberMensch | 6 | 18R | 140,000¥ | 8 | 7 |

### 2.4 Commanding drones

- **Group command** (SR5 p.267): an RCC can give **one command to one, some or all slaved drones with a single Simple Action**.
- **Send Message** (Simple, SR5 p.242) is the action the rules example uses for each command (SR5 p.270–271).
- **Timing:** commands are carried out **on the drone's own Action Phase**, not the rigger's (p.267). A drone with no current command does nothing (example p.270).
- **Contradictory commands** at the same control level, received before the drone acts: it does **none** of them and sends an error back (p.267).
- **Without an RCC:** commlink/deck users command drones as a group only if the drones run the **Group autosoft** (R5 p.127; FAQ p.59).
- **Who rolls:** a commanded, autonomous drone uses **its own Pilot + autosoft** for its tests. The rigger's skills are used **only** under Control Device (remote) or when jumped in. Remote tests use the rigger's skill + attribute, limited by DP (SR5 p.238; FAQ p.34).
- **Control Device** (SR5 p.238):
  - Action type = the type of the action performed through the device. Marks: 1 for Free, 2 for Simple, 3 for Complex (owner has them).
  - Pool = the rigger's normal skill + attribute for the action. Limit = min(normal limit, DP).
  - If the action has no test: EW + Intuition [Sleaze] v. Intuition + Firewall (non-owners only, in practice).
  - **Several devices with one action:** free if you own all of them and they all do **exactly the same thing**. Otherwise split the dice pool into one group per device.
- **Teamwork** (FAQ p.34):
  - Drones on the same RCC can assist each other in teamwork tests.
  - A rigger-controlled drone can assist a metahuman.
  - A suitable drone assistant gives +2 dice on technical tasks.
  - A drone is in a swarm **or** a team, not both (FAQ p.58).

### 2.5 Swarms (R5 p.31)

- **Setup:** an RCC running the **Swarm** program (600¥), with drones slaved to it. Up to DR × 3 drones, split across any number of swarms.
- **Pilot:** max(highest member Pilot, RCC Device Rating).
- **Autosofts:** the highest of each autosoft on any member drone or the RCC. **Sensor:** the highest member Sensor.
- **Handling, Speed, Acceleration:** the **lowest** among the members.
- **Bonus:** +(N − 1) to dice pool **and** limit on the swarm's actions, where N = number of drones.
- **Attacks:** use one weapon's stats; roll scatter separately for each explosive. Weapons out of range do not count (FAQ p.58). Attackers target drones individually, and losses change the swarm's stats at once.

### 2.6 Noise (SR5 p.230–231, p.266)

- **What it affects:** wireless rigging gives every rigger action a dice penalty equal to the net Noise. **Direct connection = no Noise** (SR5 p.266–267).
- Noise **never applies to defence or resistance tests** (SR5 p.231).
- **Net Noise** = distance noise + situational noise − noise reduction. Only a positive remainder is a penalty.

| Physical distance rigger ↔ device | Noise |
|---|---|
| Direct connection (any distance) | 0 |
| ≤ 100 m | 0 |
| 101–1,000 m | 1 |
| 1,001–10,000 m | 3 |
| 10,001–100,000 m | 5 |
| > 100 km | 8 |

| Situation | Noise |
|---|---|
| Dense foliage | 1 per 5 m |
| Faraday cage | no signal; action blocked |
| Fresh water | 1 per 10 cm |
| Jamming | 1 per hit on Jam Signals (or the jammer rating) |
| Metal-laced earth or wall | 1 per 5 m |
| Salt water | 1 per cm |
| Spam or static zone | its rating, 1–6+ |
| Wireless negation (paint, wallpaper) | its rating |

| Spam / static zone rating | Spam zone examples | Static zone examples |
|---|---|---|
| 1 | city downtown | abandoned building |
| 2 | sprawl downtown | barrens, abandoned neighbourhood |
| 3 | — | rural area, abandoned underground, heavy rain or snow |
| 4 | commercial area in a city | wilderness, severe storm |
| 5 | commercial area in a sprawl | remote place, satellite only |
| 6+ | massive gathering, widespread emergency | — |

**Noise reduction sources:**

| Source | Reduction | Notes |
|---|---|---|
| RCC Noise Reduction rating | its rating | SR5 p.267 |
| Signal Scrub program | 2 | SR5 p.269 |
| EW suppression | hits on **EW + Logic [DP]** | Complex. Lasts the rest of the Combat Turn and stacks (SR5 p.268). R5 calls it **Suppress Noise** (R5 p.30); FAQ p.58: it is **the same action, no double-dipping**. |
| **Retrans Unit** vehicle mod | — | distance noise uses the larger of source→unit or unit→destination instead of the full distance (R5 p.168) |

- **Faraday cage:** **Electromagnetic Shielding** mod makes an enclosed vehicle one (R5 p.166). Only wired links cross it.
- **Distance measured from:** the rigger's device to the drone. If the rigger is in a host the drone is slaved to, the distance is 0 (SR5 p.268).
- AMBIGUOUS: whether Noise reduces an autonomous drone acting on orders it already has. RAW applies Noise to the rigger's actions. Best reading: **no Noise on autonomous Pilot tests**, but sending commands is subject to Noise. A Faraday cage or a lost signal blocks new commands.

---

## 3. Combat

### 3.1 Actions in vehicle combat (SR5 p.167, p.202–203; R5 p.174–179)

| Action | Type | Notes |
|---|---|---|
| Change Linked Device Mode | **Free** | rigging or DNI driver toggles sensors, ECM, weapons; status report. Activated systems come online at the start of the next Action Phase (SR5 p.202) |
| Use Sensors | Simple | detect or lock targets (SR5 p.202) |
| Use Simple Device | Simple | manually toggle onboard systems (SR5 p.202) |
| **Control Vehicle** | **Complex** | needed **once per Combat Turn**, at any point in the turn (SR5 p.203; R5 p.175) |
| Fire a (mounted or) Vehicle Weapon | **Complex** in **any firing mode** | SR5 p.167, p.183, p.203 |
| Make Vehicle Test | Complex | Glitch: almost always a crash. Critical glitch: always a crash (SR5 p.203). |
| Ramming | (melee attack) | SR5 p.203 |
| Most other on-board accessories | Complex unless stated (some Free/Simple) | SR5 p.202 |

**Uncontrolled vehicles** (SR5 p.202; R5 p.174):

- If no Control Vehicle action is taken in a turn, the vehicle is **uncontrolled** (R5: "Out of Control") at the end of the turn.
- Everyone in it takes **−2 dice** on all actions until control is regained.
- If control is not regained during the next turn: the autopilot takes over (Pilot program, GridGuide or autonav) and drives with traffic. R5: it obeys traffic law, takes **no evasive action**, and if damaged heads somewhere safe.
- With no Pilot, it keeps its heading, **cannot defend**, and only slows (or holds speed if the throttle is locked) until it crashes.

**R5 Edge options** (Rigger only, jumped in):

- **Zen Control** (R5 p.177): spend 1 Edge in one action per turn instead of the Control Vehicle action.
- **Hold It Together Baby** (R5 p.176): with a full CM, spend 1 Edge each turn to keep operating. Wound penalties stay.

### 3.2 Attacking from vehicles

- Mounted weapon tests: §1.6.
- **Handheld weapon from a moving vehicle: −2 dice** (SR5 p.176 modifier table, p.183, p.205 chase passengers). Stationary vehicles: no penalty, but the firer may get the firing-from-cover modifier (p.183).
- **Mounts.** SR5 core (p.461–462) vs R5 (p.162–163, replaces core for vehicles):

| Topic | SR5 core | R5 |
|---|---|---|
| Number of mounts | ⌊unaugmented Body ÷ 3⌋ | limited by modification slots |
| Standard mount | assault rifle or smaller + 250 rounds | Light / Standard / Heavy sizes (below) |
| Heavy mount | counts as 2 mounts; any weapon + 500 belted rounds or Body rockets/missiles | — |
| Arc | all core mounts are remote with a **90° arc** (horizontal and vertical) | set by flexibility (below) |
| Manual operation | +1 Avail, +500¥, vehicles only (not drones) | set by control (below) |

**R5 vehicle mount options** (R5 p.162–163). The Slots, Threshold, Avail and Cost columns are modifiers added to the base mount.

| Option | Slots | Threshold | Tools | Avail | Cost | Effect |
|---|---|---|---|---|---|---|
| Size **Light** | 1 | 4 | Kit | 6F | 750¥ | melee, tasers, hold-outs, light/heavy/machine pistols, SMGs |
| Size **Standard** | 2 | 6 | Shop | 8F | 1,500¥ | tasers, pistols, assault rifles, sniper rifles, shotguns, exotic ranged weapons, flamethrowers, special weapons |
| Size **Heavy** | 4 | 10 | Shop | 12F | 4,000¥ | all of the above + machine guns, cannons, launchers, lasers |
| Visibility External | — | — | — | — | — | obvious |
| Visibility Internal | +2 | +6 | Shop | +2 | +1,500¥ | hidden until deployed (**Simple** action) |
| Visibility Concealed | +4 | +10 | Shop | +4 | +4,000¥ | internal + hidden; Perception + Intuition [Intuition] (4) to find |
| Flexibility **Fixed** | — | — | — | — | — | aims only where the vehicle points; the **driver aims** |
| Flexibility **Flexible** | +1 | +4 | Shop | +2 | +2,000¥ | 90° horizontal and vertical |
| Flexibility **Turret** | +2 | +12 | Facility | +6 | +5,000¥ | 360°, depending on placement |
| Control **Remote** | — | — | — | — | — | fired by **Control Device** (owner succeeds automatically) |
| Control **Manual** | +1 | +4 | Shop | +1 | +500¥ | no remote firing; an operator must be at the weapon |
| Control **Armored Manual** | +2 | +6 | Shop | +4 | +1,500¥ | manual, with **+6 Armor vs ranged attacks** for the operator |

**R5 drone mounts** (R5 p.124). Each costs Mod Points, Restricted or Forbidden.

| Mount | MP | Avail | Holds |
|---|---|---|---|
| Micro | 0 | 8R | single-shot bullet or dart |
| Mini | 1 | 4R | hold-out, light pistol, reach-0 melee, single-shot grenade |
| Small | 2 | 8R | heavy pistol, machine pistol |
| Standard | 3 | 10F | SMG, underbarrel grenade launcher |
| Large | 4 | 12F | shotgun, hunting rifle, assault rifle, grenade launcher |
| Huge | 5 | 16F | sniper rifle, LMG/MMG |
| Heavy | 6 | 20F | HMG, rocket launcher, assault cannon |

- **Drone mount size limits** (FAQ p.59): drone mount size ≤ drone size (micro drone → micro mount; medium drone → up to Standard; large → any). Price is MP × 500¥, minimum 500¥.
- **Disguises:**
  - Blow-away panel: 25¥ × MP; spotted with Perception (2); single use.
  - Pop-out: deploy and retract each a **Free** action; +1 MP; Perception (4) to spot; 100¥ × MP.
- **Drone ammo** (R5 p.124–125): weapons on drones keep the weapon's **normal** magazine, not the vehicle's expanded capacity.
  - Second bin: +1 magazine with auto-switch; 1 MP, 50¥.
  - Belt feed: 100-round belt; 2 MP, 500¥, Shop.
  - Each extra bay: +100 rounds.
  - Vehicle **Ammo Bin**: 1 slot, threshold 4, Shop, 6R, 200¥ (R5 p.162).
- **Driveby/Broadside** (R5 p.176): the driver's net hits go to the passengers' attack pools as Teamwork dice.
- **Strafe** (R5 p.179): net hits add to this vehicle's later Fire Vehicle Weapon actions this turn.
- **Swarm** drone action (R5 p.179): see §4.

### 3.3 Sensor combat (SR5 p.184; R5 p.30)

**Sensor Test (to detect):**

- Characters roll Perception + Intuition [Sensor]; vehicles and drones roll Pilot + Clearsight [Sensor].
- If the target tries to evade, it is opposed by the target's Sensor Defense.
- **Signature modifiers** apply to the detecting pool:

| Target | Signature modifier |
|---|---|
| Large or oversized vehicle (trains, construction vehicles, zeppelins, tractor-trailers, airliners) | +3 |
| Electric vehicle | −3 |
| Metahuman or critter | −3 |
| Drone | −3 |
| Micro-drone | −6 |

| Defender | Sensor Defense test (SR5 p.184 + ERR) |
|---|---|
| Metahuman or critter | Infiltration (Sneaking) + Agility [Physical] |
| Vehicle | Infiltration(Vehicle) + Reaction [Handling] |
| Drone | **Pilot + [Model] Evasion [Handling]** |

- **Passive targeting:** Gunnery + Logic **[Sensor]** instead of [Accuracy]. Signature modifiers apply to the attack pool.
- **Active targeting (lock):**
  - A Simple Action Sensor Test opposed by Sensor Defense.
  - **Net hits = minus dice on the target's Defence Test** against attacks from that locker.
  - 0 hits = no lock and no active-targeting attack.
  - A lock persists until broken. The target breaks it with **Evade Detection**, an opposed Sensor Defense test, and the locker must then lock again.
- **R5 EW actions** (Matrix actions, usable by anyone; R5 p.30–31). Each says "add RCC Noise Reduction as dice"; **FAQ p.58 (Missions) deletes that bonus**.

| Action | Type | Marks | Test | Effect |
|---|---|---|---|---|
| Break Target Lock | Simple | none | EW + Intuition [DP] v. Logic + Sensor | each net hit removes 1 hit from the enemy's lock |
| Confuse Pilot | Complex | none | EW + Logic [Attack] v. Pilot + Firewall | the target makes a Pilot × 2 test, threshold = ⌈net hits / 2⌉ (AMBIGUOUS rounding) |
| Detect Target Lock | **Free** | owner | Computer + Logic [DP] (2) | detects an **active** lock on you; device must be wireless |
| Suppress Noise | Complex | owner | EW + Logic [DP] | hits = Noise reduction for the turn (same as SR5 p.268) |
| Target Device | Complex | none | EW + Logic [DP] v. Willpower + Firewall | for the turn, **slaved** attackers (Sensor or smartlink) get +net hits dice vs that device |

### 3.4 Defence of vehicles and occupants (SR5 p.189, p.205)

**The vehicle defends:**

- Driver: **Reaction + Intuition**. Drone: **Pilot + Autosoft [Handling]** (see the §1.6 AMBIGUOUS note).
- **Evasive driving:** see §1.6. Not usable against rams.

**Moving vehicles as targets:**

- **Defender inside a moving vehicle: +3 dice** to defence (SR5 p.189).
- R5 (p.181): a stationary attacker (turret, pedestrian) shooting at a vehicle or drone moving at Speed > 0 takes **−Speed dice**. AMBIGUOUS: whether the **R5 Speed scale** (rotor ×3, jet ×4 for other actions) applies here. RAW says use plain Speed for this penalty.
- **R5 target size modifiers** (R5 p.181). They apply to attacks on, and perception of, the vehicle:

| Size | Modifier | Applies to |
|---|---|---|
| Minuscule | −3 | micro drones |
| Tiny | −2 | mini drones |
| Small | −1 | small drones |
| Average | 0 | Body ≤ 8 |
| Bulky | +1 | Body 9–14 |
| Large | +2 | Body 15–20 |
| Huge | +3 | Body > 20 |

  Add +2 Body per 10 seats when finding the size. The R5 example uses "−2 for Speed and −2 for drone size" together.

**Passengers** (SR5 p.205; ERR):

- An attack targets **either** the vehicle **or** the passengers. Exceptions that hit **both**: **ramming, suppressive fire, area effect** (grenades, rockets). Shotguns too, per the second sentence of p.205; the ERR changed the first sentence's "full-auto" to "suppressive fire".
- Passengers attacked count as being in **Good Cover (+4 defence; SR5 p.189)**, plus **+3 for being inside a moving vehicle**. Blind fire may apply to the attacker.
- Passengers defend at **−2 dice** (cramped).
- Passengers add **vehicle Armor to their personal armour** when resisting.
- R5 **Personal Armor** mod (rating 1–10) is extra armour for passengers vs outside attacks (R5 p.159).

**Suppressive fire on vehicles** (SR5 p.200 sidebar):

- All passengers get the vehicle-cover defence bonus.
- "Hit the dirt" does not avoid the attack but adds vehicle Armor to damage resistance.
- If DV ≤ vehicle Armor it does not penetrate.
- The driver can roll **Reaction + Edge** to take the whole vehicle out of the zone.

**Called shots on vehicles** (SR5 p.205): pick a component (window, sensor, tire…); usually destroyed. **Each flat tire: −2 dice to Vehicle Tests.**

### 3.5 Weapon AP vs vehicles

- AP reduces vehicle Armor as usual.
- **Anti-vehicle rockets and missiles: AP −10 vs vehicles and barriers, −4 vs others.** AV missile in the table: 24P, AP −4/−10 (SR5 p.436).
- R5 **Armored Manual** mount: +6 Armor for the gunner vs ranged attacks (R5 p.163).
- Drone wearing body armour (FAQ p.34): use the higher rating; AP applies to both.

### 3.6 Damage resistance and damage effects

- **Resistance:** vehicle Body + Armor (SR5 p.205). The GM may buy hits at 4 dice = 1 hit.
- **Damage gate:**
  - SR5 p.199: an attack whose modified DV "**does not exceed**" vehicle Armor does nothing.
  - SR5 p.205: no damage if DV is "**less than**" modified Armor.
  - **AMBIGUOUS** where DV = Armor. FAQ p.34: "the attack's modified DV **must exceed** the vehicle's modified Armor". Use **DV > modified Armor** to damage. Not Hardened armour.
- **Stun:** vehicles **ignore Stun**. **Electricity counts as Physical** for vehicles (SR5 p.199; FAQ p.34).
- **Condition monitor** (SR5 p.199):
  - **Vehicles 12 + ⌈Body/2⌉. Drones 6 + ⌈Body/2⌉.**
  - Some R5 drones list their own CM (e.g. "Physical CM of 8", R5 p.145).
  - Drone legs or arms do **not** add boxes (R5 p.126).
- **Matrix CM** (drones and all devices): **8 + ⌈DR/2⌉**, DR = Pilot (SR5 p.228). AMBIGUOUS: the text says "/2" with no rounding; use **round up**, as for other monitors. Matrix damage is resisted with DR + Firewall.
- **Destroyed / bricked:** Physical CM full = destroyed; Matrix CM full = bricked (SR5 p.270). A vehicle with a full CM cannot be driven (R5 p.176), except under Hold It Together.
- **Damage penalties:**
  - The pilot applies the **vehicle's damage modifier to Handling** (minimum 1) (SR5 p.201).
  - The pilot also applies their **own** wound modifiers to Vehicle Tests (SR5 p.201).
  - AMBIGUOUS: the vehicle's damage modifier is not defined. Best reading: **−1 per 3 boxes**, as for characters.
  - AMBIGUOUS: whether drones take that modifier on all their dice pools. Best reading: **yes** (R5 p.176 implies vehicles have "dice pool penalties").
- **Damage passed to a jumped-in rigger** (SR5 p.266):
  - Whenever the vehicle takes **boxes of Physical damage**, the rigger resists **⌈boxes/2⌉** as **biofeedback**.
  - Resisted with **Willpower + Firewall** (SR5 p.229). Stun in cold-sim, Physical in hot-sim.
  - AMBIGUOUS: Firewall of the persona device (RCC/commlink), or the vehicle's when directly connected. Best reading: the persona device.
  - Biofeedback Filter: +2 dice. **Touch Sensors** mod: −2 dice (R5 p.169).
- **Dumpshock** (SR5 p.229, p.266, p.269):
  - Triggers when:
    - the jumped-in vehicle is **destroyed or bricked**;
    - the commlink or RCC is destroyed or bricked;
    - the cable is pulled.
  - Damage: **6S (cold) / 6P (hot)**, resisted with Willpower + Firewall. Willpower only if the device is bricked.
  - Plus **−2 dice for (10 − Willpower) minutes**.
  - The vehicle is **uncontrolled**. A Pilot takes over at the start of the next Combat Turn.
  - A reboot while in VR also causes dumpshock (SR5 p.242).
- **Matrix damage to a jumped-in rigger** (SR5 p.266): it goes to the device running the persona (RCC or commlink). If the rigger is directly connected to the vehicle, the vehicle takes it.
- **Matrix targeting** (SR5 p.269): when jumped in, hackers can target only the rigger's persona and device, **not the drone**.

### 3.7 Ramming and crashes

**Tactical ram** (SR5 p.203):

- A melee attack. The target must be within the vehicle's Walking or Running rate; running = −3 dice.
- **Attack:** Vehicle skill + Reaction. AMBIGUOUS limit: best reading [Handling].
- **Defence:** a pedestrian rolls Reaction + Intuition (may Full Defense or Dodge, not Block or Parry). A vehicle rolls Reaction + Intuition [Handling].
- On a hit:
  - DV comes from the Body/speed table below.
  - The **rammer resists half (round up)**.
  - Characters resist with Body + Armor, **−6 AP**.
  - Then both drivers make Vehicle Tests: **rammer threshold 2, rammed threshold 3**. Failure = uncontrolled; no actions until control is regained.

| Speed (m/turn), SR5 p.203 | DV | R5 Speed value (R5 p.177) |
|---|---|---|
| 1–10 | Body/2 | 1–2 |
| 11–50 | Body | 3–4 |
| 51–200 | Body × 2 | 5–6 |
| 201–300 | Body × 3 | 7–8 |
| 301–500 | Body × 5 | 9–10 |
| 501+ | Body × 10 | 11+ |

**Chase ram:**

- SR5 p.204 (core): opposed (Vehicle skill) + Reaction [Speed in a Speed environment / Handling in a Handling environment]. Target takes **rammer Body + net hits**; rammer takes Body/2.
- **R5 Ram** (R5 p.177; replaces core if R5 chase is in use):
  - Opposed Vehicle skill + Reaction [Handling] (terrain); Short range only.
  - DV = the R5 table by **Speed** + net hits.
  - Which Speed:
    - **from behind:** the Speed difference;
    - **from the side:** the attacker's Speed;
    - **head-on:** the two Speeds added.
  - The attacker takes **half (round up)** unless head-on, in which case it takes **full** damage.
  - **Aircraft: ×3 Speed** for ram damage.
- **Ram Plate** (R5 p.161): the rammer's damage goes one speed category higher; damage taken by the rammer is unchanged.
- **PPS** (R5 p.159): +Rating dice (1–6) for passengers resisting crash and ram damage (not weapon attacks).

**Crash** (SR5 p.201–202):

- The vehicle and all passengers resist **DV = vehicle Body**, with **Body + Armor, −6 AP**.
- For a character: **Stun if vehicle Body < the character's Armor, else Physical**.
- Then **Composure (4)**: −(threshold shortfall) dice for that many Combat Turns.
- A crash happens on a failed Vehicle Test on a collision course, a glitch (usually) or critical glitch (always), or a failed stunt (R5).

---

## 4. Movement, vehicle tests and chases

### 4.1 Vehicle stats (SR5 p.199, p.463)

| Stat | Meaning |
|---|---|
| Handling | limit for maneuvering tests. "X/Y" = on-road / off-road (SR5 p.463). |
| Speed | top speed; limit for raw-speed tests |
| Acceleration | the most range categories the vehicle can change per Combat Turn |
| Body | used in resistance, ram DV and CM |
| Armor | used in resistance |
| Pilot | the autopilot's rating |
| Sensor | limit for perception and detection |

- R5 drone Speed codes: G = ground, R = rotor, J = jet, W = water. Slowest to fastest: Water, Ground, Rotor, Jet (R5 p.124).

### 4.2 Vehicle tests (SR5 p.199–201)

- **Test:** Vehicle skill + Reaction [Handling]. No test is needed for ordinary driving.

| Difficulty | Threshold | Examples |
|---|---|---|
| Easy | 1 | merging, passing, sudden stop, gentle turn under 75° |
| Average | 2 | avoiding an obstacle, narrow spot, 75–130° turn |
| Hard | 3 | hairpin over 130°, stoppie, driving through a mall |
| Extreme | 4+ | jumps, exact-fit gaps |
| Jumped in with control rig | −CR (minimum 1) | — |

| Terrain (SR5 p.201; R5 p.173 expanded) | Threshold modifier | Examples |
|---|---|---|
| Open | +0 | highways, flat plains, open sea, clear sky |
| Light | +1 | main streets, rolling hills, docks, intracity air traffic |
| Restricted | +2 | side streets, light woods, light traffic, shallow water, heavy air traffic |
| Obstructed (R5 only) | +3 | low-altitude flying over heavy terrain, high traffic, riptides |
| Tight | +4 | back alleys, heavy woods, steep slopes, against traffic, swamp, rapids, winding canyons or cityscape |
| Impossible (R5 only) | +6 | street-level flying in a city, ten-metre waves, inside an office building |

**Dice / limit modifiers** (SR5 p.201):

| Situation | Effect |
|---|---|
| Impaired visibility / light | Visibility / Light column of the Environmental table (SR5 p.175) |
| Pilot unaware (surprised) | no test possible |
| Pilot wounded | −wound modifier |
| Damaged vehicle | −damage modifier to **Handling** (minimum 1) |
| Pilot using AR | +1 Handling (limit) |
| Pilot using VR | +2 Handling (limit) |
| Jumped in | threshold −CR |

### 4.3 Tactical movement (SR5 p.202)

- In mixed combat (vehicles plus pedestrians) a vehicle is an extension of its driver.
- The driver picks the movement rate **at the start of each Combat Turn**, not each pass. The GM decides how fast speed can change.

| Speed attribute | Walking (m/turn) | Running (m/turn) |
|---|---|---|
| 1 | 5 | 10 |
| 2 | 10 | 20 |
| 3 | 20 | 40 |
| 4 | 40 | 80 |
| 5 | 80 | 160 |
| 6 | 160 | 320 |
| 7 | 320 | 640 |
| 8 | 640 | 1,280 |
| 9 | 1,280 | 2,560 |
| 10 | 2,560 | 5,120 |

### 4.4 Core chase combat (SR5 p.203–205)

**Turn order:**

1. The GM sets the environment for the turn: **Speed** or **Handling**.
2. Set the range between vehicles. Groups may share a leader for range-change tests.
3. Roll initiative.
4. Act in initiative order.
   - **Drivers:** chase actions (all **Complex**) or ordinary actions.
   - **Passengers:** ordinary actions only; **−2** with non-mounted weapons.

| Range | Speed environment (m) | Handling environment (m) |
|---|---|---|
| Short | 0–10 | 0–5 |
| Medium | 11–50 | 6–20 |
| Long | 51–150 | 21–80 |
| Extreme | 151–300 | 81–150 |

| Chase action | Range | Test | Effect |
|---|---|---|---|
| Catch-Up / Break Away | any | Reaction + Vehicle [Speed or Handling, by environment] (maneuver threshold) | each hit over the threshold = 1 range shift, up to Acceleration. If this takes the target past Extreme, the pursuer rolls the same test to keep it in sight. |
| Cut-Off | Short | opposed Reaction + Vehicle [Handling] | if the attacker wins, the target makes a Vehicle Test (threshold = net hits) or crashes |
| Ram | Short | opposed Vehicle + Reaction [Speed/Handling] | target takes rammer Body + net hits; rammer takes Body/2 |
| Stunt | any | Vehicle + Reaction [Speed/Handling] (GM threshold from the test + terrain tables) | **Fail:** out of control (crash, slow down = pursuers gain 1 range, …). **Success:** each pursuer makes a Vehicle Test at the same threshold; failure = falls back 1 range; at Extreme = the target escapes. |

### 4.5 Rigger 5.0 Advanced Driving Rules (optional; R5 p.173–180)

**Chase end conditions:**

1. One side escapes beyond Extreme (or beyond Spotter vs aircraft).
2. A vehicle's Handling is reduced to 0 (pinned).
3. Speed **and** Acceleration are reduced to 0.
4. A vehicle's CM is full.

**Speed:**

- An abstract value, relative to vehicle class.
- **Change Speed:** **Simple** action. Up by at most Acceleration per Combat Turn; **down by only 1 per turn**.
- Pilots may adjust Speed toward an action's optimum (+ up to Acceleration or −1 in a turn).
- **Off-optimum:** if an action has an **optimum Speed**, add **|current − optimum|** to the threshold.
- **Cross-mode:** for aircraft, use **Speed × 3** in speed modifiers (R5 p.180). For other vehicle actions (Ram, Chase…), multiply Speed by **0.8 water, 1 ground, 3 rotor, 4 jet** (R5 p.181).
- AMBIGUOUS: the two aircraft multipliers (×3 flat, or rotor 3 / jet 4). Best reading: use the per-mode multipliers when vehicles of **different** modes interact; ×3 for aircraft ram damage.

**Terrain:**

- The GM sets it from the expanded table (§4.2).
- **Every vehicle action's threshold includes terrain.**
- Scale terrain by size: the GM sets it for the most common vehicle, then reduces it for smaller ones. Example: car in heavy traffic +3, small drone chasing it +2 (R5 p.181).

**Control:**

- One Control Vehicle Complex action per turn, or Zen Control (Edge).
- Missing it means **Out of Control**: −2 dice for everyone inside until a Control action is taken. If still not taken while out of control, the autopilot takes over at the **end** of the turn (R5 p.174).

**Base vehicle-action test** (all except passenger actions):

- **Vehicle skill + Reaction [Handling] (terrain + action modifiers − CR, minimum 1).**
- SR5 p.201 modifiers still apply. Complex unless stated.

**R5 chase ranges.** Replace the **Speed-environment** table only. The Handling-environment table stays (SR5 p.204) and has **no Close or Spotter** (FAQ p.60).

| Range | Approx. m |
|---|---|
| Close | 0–2 |
| Short | 2–10 |
| Medium | 11–50 |
| Long | 51–150 |
| Extreme | 151–300 |
| Spotter (aircraft only) | 301–500 |

**R5 vehicle actions.** Threshold = terrain + the listed extras; the speed term is added when the action has an optimum Speed.

| Action | Range / optimum Speed | Type | Test and threshold | Effect |
|---|---|---|---|---|
| Change Linked Device Mode | — | Free | — | as SR5 |
| Change Speed | any | Simple | — | +≤Accel or −1 |
| Bootleg Turn | any / any | Complex | Vehicle + Rea [Hand] (terrain + **target's Speed**). Must be in the turn the vehicles pass each other (FAQ p.60). | 1 net hit = behind the target at Extreme; each extra net hit = 1 range closer, down to Close |
| Catch Up / Break Away | any / any | Complex | **opposed** Vehicle + Rea [Hand] (terrain + Speed difference; terrain only if the actor is fastest of all) | each hit over the threshold = 1 range shift, up to Accel. A chaser may end right behind or even in front. Leaving Extreme: each pursuer gets a final test (terrain + Speed difference) and each net hit cancels 1 shift. Still out = escaped. |
| Control Vehicle | — | Complex | — | keeps control for the turn |
| Crazy Ivan | any / any | Complex | Vehicle + Rea [Hand] (terrain) | each net hit lowers the threshold of Sensor/Perception tests to spot pursuers |
| Cut Off | Short | Complex | opposed [Hand] (terrain) | target makes a Vehicle Test (terrain + net hits) or crashes |
| Discreet Pursuit | any / any | Complex | Vehicle + Rea [Hand] (terrain + range value: Close 5, Short 3, Medium 2, Long 1, Extreme 0) | net hits raise the threshold to detect the actor, up to 1 + terrain (max 1 if terrain is 0) |
| Driveby / Broadside | Medium or Short / opt 2 | Complex | (terrain + Speed) | net hits become Teamwork dice for passengers firing burst or full-auto; split among them, each up to that passenger's skill |
| Fire a Vehicle Weapon | — | Complex | SR5 p.203 | — |
| End Run | — | — | Like a Glove with threshold +2 when the vehicles differ in size or type | success ends the pursuit |
| Hold It Together Baby | Rigger, jumped in | with an action | 1 Edge per turn | keeps operating with a full CM |
| Like a Glove | any / any | Complex | (new terrain value), new terrain > old | **Fail:** ram damage (Speed + chosen terrain), old terrain stays. **Success:** opponents make a Vehicle Test at the new terrain; failure = +2 range (AMBIGUOUS: "distance +2" read as 2 range categories) and −2 dice on their Catch Up/Break Away until the terrain changes |
| Pickup | Close / opt 2 | Complex | (terrain + Speed) | target is now inside. Unwilling target: opposed Gymnastics, needing more net hits and a threshold = Speed. Failure = ram rules. |
| PIT | Short / any | Complex | opposed Rea + Vehicle [Hand] (terrain) | **Win:** target Handling − net hits; 0 = pinned (actor may spend a Complex action to keep it pinned). **Fail:** actor's Speed − shortfall. |
| Ram | Short / any | Complex | §3.7 | — |
| Shake Things Up | any / any | Complex | (terrain) | terrain +1 for the rest of the turn for followers within 100 m; once per turn |
| Switch the Six | any / any | Complex | opposed [Hand]; target +1 die per range step above Close | **Success:** the actor is behind the target at Extreme; each net hit = 1 range closer. Ground and water vehicles can use it too (FAQ p.60). |
| Zen Control | Rigger, jumped in | — | 1 Edge in one action per turn | replaces the Control Vehicle action |
| Use Sensors | — | Simple | — | — |
| Use Simple Device | — | Simple | — | — |

**Ground actions:**

| Action | Range / optimum Speed | Type | Test and threshold | Effect |
|---|---|---|---|---|
| Clear Exit | any / opt 1 | Complex | (Speed + terrain) | exit on the ground and take one Simple Combat action. Failure = Bailout. |
| Drift | any / opt 2 | Complex | (Speed + terrain) | +1 die to Catch Up/Break Away this turn |
| Make a Hole | Medium / opt 4 | Complex | (Speed + terrain) | each net hit = −1 terrain this turn for followers at Medium or Short. Actor takes **⌈Body/2⌉ + terrain** damage. |

**Aircraft actions:**

| Action | Range / optimum Speed | Type | Test and threshold | Effect |
|---|---|---|---|---|
| Leaf on the Wind | any / opt 0 | Edge spent (not burnt) | (terrain + damage penalty) | when downed or at Speed 0: net hits reduce the damage penalty on the control test when landing |
| Falling Leaf | any / opt 2 | Complex | (Speed + terrain) | stall out of the fight; net hits add distance; Speed becomes 0. Glitch = out of control: Vehicle + Rea [Hand] (Handling); each net **miss** = −1 Handling; critical glitch = −4 dice. |
| Strafe | Medium or Short / opt 2 | Complex | (terrain + Speed) | net hits add to this vehicle's Fire Vehicle Weapon actions this turn; no Catch Up/Break Away this turn |

**Drone action:**

| Action | Range / optimum Speed | Type | Test and threshold | Effect |
|---|---|---|---|---|
| **Swarm** | Close or Short / any | Complex | rigger **jumped into one drone**: (terrain + number of drones) | **Success:** net hits added as Teamwork dice to every involved drone's attacks this turn. **Failure:** each drone takes −(threshold − hits). Needs 2+ drones. |

**Passenger / pilot actions:**

| Action | Range / optimum Speed | Type | Test and threshold | Effect |
|---|---|---|---|---|
| Bailout | any / any (FAQ) | **Simple**; **Complex** if taking someone else | — | resist **(Speed × 3) Stun** (land or water), plus GM extra damage |
| Fire Weapon | — | — | SR5 p.203 | — |
| Grapple / Board | Close / any | — | Gymnastics + Strength [Physical] (terrain) | Hanging on: Strength test each turn end; a Break Away forces Strength (threshold = net hits). Falling = resist **(Speed × 3) Physical**. |
| Melee Attack | Close / any | — | normal melee; damage **+Speed** | if Speed ≥ attacker's Strength, Strength test (threshold Speed) or lose the weapon. Vehicle-mounted melee weapons use ⌈Body/2⌉ as Strength + Speed. |

**Watercraft action:**

| Action | Range / optimum Speed | Type | Test and threshold | Effect |
|---|---|---|---|---|
| Capsize | Close or Short / any | — | opposed [Hand] | target Speed and Accel − net hits; both 0 = swamped. Against land or air vehicles near deep water: the target gets +2 dice. |

**Stunts** (R5 p.180):

- Only riggers or drivers; **Pilot programs cannot do stunts**.
- **On its own:** a Complex action, Vehicle + Rea [Hand] (stunt rating + terrain).
- **Added to another action:** + stunt rating to that action's threshold.
- **On failure:** an immediate Vehicle Test at −rating dice, or crash.
- **Benefits, choose one:**
  - +rating hits to a range change (may exceed Acceleration);
  - +rating dice to soak vehicle damage;
  - −rating to another vehicle's Speed or Handling this turn;
  - +rating hits to avoid an attack;
  - +rating Handling this turn;
  - +rating dice to one Social test (audience must see it);
  - a custom benefit that costs 1 Edge.
- **Cap:** +4 dice to a test at most, and a limit at most ×2, per turn.

**Countermeasure mods** (R5 p.161–163):

- **Oil Slick:** Free; 6 charges. Ground pursuers at Short roll Rea + Vehicle [Hand] (2) or crash.
- **Road Strip Ejector:** Free; 6 strips.
- **Smoke Projector:** Free. Vehicles up to 100 m behind take Moderate Smoke visibility (SR5 p.175).
- **Missile Defense System:** Sensor ≥ 5; remote turret with full-auto or laser weapons. Each ballistic weapon gives +2 defence dice vs missiles and rockets (uses 20 rounds per activation); each laser gives +4.

**Other R5 rules:**

- **Operational time** (R5 p.31): 6 h of normal running per refuel or charge.
- **Takeoff / landing distance** (R5 p.31), metres:

| Aircraft profile | Takeoff | Landing |
|---|---|---|
| Long | 2,000 | 1,800 |
| Short | 200 | 300 |
| VTOL | — | — |

---

## 5. Rigger 5.0 specifics

### 5.1 What R5 changes or adds

- R5 restates no control-rig numbers. The jumped-in bonuses stay as in SR5 (§1.4).
- R5's additions:
  - control-rig threshold reduction applies to every advanced vehicle action (R5 p.174);
  - Zen Control and Hold It Together for jumped-in riggers only;
  - stunts barred to Pilot programs (R5 p.180).
- **Touch Sensors** (R5 p.169): jumped in, +2 dice to Perception and Sensor tests, +1 Handling, **−2 dice to resist biofeedback** when the vehicle is damaged.
- **Interior Cameras** (R5 p.171): normal Perception of the vehicle interior while in full VR.
- **Rigger Cocoon** (R5 p.155–156): treated as a barrier, Armor 12, Structure 8. The occupant gets **+6 dice** to resist damage from crashes and other vehicle maneuvers.

### 5.2 Autosoft and RCC changes

- The autosoft cap is now Pilot rating, with the RCC exception that lets a shared autosoft go above Pilot (R5 p.127).
- New autosofts: Smartsoft (rating 3), Group (rating 2), Skillset (R5 p.127).
- Swarm program (R5 p.31).
- The R5 EW actions add RCC Noise Reduction as dice; Missions FAQ removes that bonus (§3.3).

### 5.3 Drone modifications (R5 p.122–126)

- **Mod Points** = Body.
- **Attribute increases:** at most ×2 the stock value. For Body 0, use 0.5 in cost maths.
  - Handling: cost new Handling × Body × 200¥.
  - Speed: cost new Speed × Body × 2 × 200¥.
  - Sensor: cost Rating × 1,000¥, or 100¥ × Rating for one sensor.
- **Armor** (R5 p.123):
  - Above 6 is Restricted; above 12 is Forbidden.
  - Weight: carrying more than **3 × Body** armour costs −1 Handling and −1 Speed per 3 points over, and −1 Accel per 6 over. Handling below 1 or Speed/Accel below 0 = immobile.
  - FAQ MP cost: the first 3 armour points are free, then 1 MP per 3 points or part.
- **Drone arm** (R5 p.125): Strength = Body, Agility = Pilot. Agility tests use the arm's Agility.
- **Immobile** (R5 p.126): +2 MP; Speed and Accel 0.
- **SkyGuide** (R5 p.126): Navigation 6 + Maneuver 6 autosofts, but SkyGuide can take control of the drone.
- **Gridlink** (R5 p.167): the GridGuide host has 3 marks on, or owns, the connected vehicle.

### 5.4 R5 Matrix-side actions for riggers

- See the table in §3.3 (R5 p.30–31).
- **Hackers vs drones** (SR5 p.268):
  - Full Matrix Defense: Interrupt; −10 Initiative Score; adds Willpower to Matrix defence.
  - Reboot Device: back at the end of the next Combat Turn; clears marks; airborne drones need to glide or autorotate.

### 5.5 Repairs (R5 p.29)

- **Parts:** 5 % of the vehicle cost per box.
- **Test:** Mechanic + Logic [Mental], Extended, threshold = boxes, interval **4 h**.
- **Short of parts:** interval 1 day, and −4 dice per box of parts missing.
- **Scavenging:** inflict N boxes on a donor vehicle, then Mechanic + Logic [N]. Every **2 hits = 1 box** of parts.
- **Repair table modifiers:**

| Condition | Dice |
|---|---|
| Distracting | −1 |
| Poor | −2 |
| Bad | −3 |
| Terrible | −4 |
| Superior | +1 |
| Tools/parts unavailable | −4, or not allowed |
| Tools/parts superior | +1 or more |

- **Nanomaintenance** (R5 p.165): autonomous, roll the system's Rating; each hit = 1 box per hour. Or +Rating dice to a normal repair.

---

### 5.6 Biodrones (HS p. 181-183)

A biodrone is a critter with cyberware that lets a rigger control it. In
the app it is a character of its own, linked to the rigger as a pet;
`chummer_core::play::biodrone` holds the rules.

| Cyberware | What the rigger can do |
|---|---|
| CAST | Direct it by AR commands, or jump in |
| Stirrup Interface | Jump in: the rigger's skills at −1 die, the critter's limits |
| Orientation Goad | Direct it only (100 m, Simple Action); not for combat |
| TRACES | +2 dice in melee and defense |
| SEIS | +2 dice on Surprise tests |
| Chameleon Pelt | −(rating + 2) dice to spot it by sight |

Where the book gives no rule, the app takes these readings:

- CAST uses the stirrup's rule for whose skills apply.
- Jumped in, Body, Agility, Reaction and Strength are the critter's;
  Charisma, Intuition, Logic and Willpower are the rigger's.
- The wounds of both count.
- Jumping in needs a control rig, and hot-sim gives +1 die, as with a
  drone. Biofeedback and dumpshock are a drone's too.

Not automated: a specialised Pilot program in a stirrup, and activesofts
in the critter's skilljack without the −1 die.

---

## 6. Transports, passengers, getting in and out

**Firing from inside:**

- Passengers fire hand weapons at **−2** from a moving vehicle (SR5 p.176, p.183, p.205).
- Firing out of a window without a port: the attacker may gain firing-from-cover. AMBIGUOUS: the GM decides whether the shooter keeps Good Cover.
- **Gun Port** (R5 p.160):
  - 1 slot, threshold 4, Kit, 6R, 500¥.
  - One passenger fires a hand weapon while **fully protected** by the vehicle armour, in a **90° cone**.
  - The harness gives **4 Recoil Compensation**. Putting the harness on or off takes a Complex action; without it there is no RC (FAQ p.59).
  - Number of ports: as many as fit, but no benefit beyond the passenger count.
- **Armored Manual mount:** gunner +6 Armor vs ranged attacks (R5 p.163).

**Cover for occupants:**

- Good Cover (+4) + moving vehicle (+3) on defence, −2 cramped.
- Vehicle Armor added to personal armour.
- Area, suppressive and ram attacks hit both the vehicle and the occupants (SR5 p.205; ERR). Suppressive-fire specifics: SR5 p.200.

**Getting in and out:**

- **SR5 core has no dedicated board or exit action.** Use ordinary movement plus Simple actions at the GM's ruling.
- **R5 actions:**
  - **Bailout:** Simple, or Complex when also taking someone; (Speed × 3) Stun.
  - **Clear Exit:** Complex; (Speed + terrain); you exit and get one Simple action.
  - **Pickup:** Close, optimum 2.
  - **Grapple/Board.**
  - (All R5 p.178–179.)
- **Extra Entry/Exit Points** mod (R5 p.164): every occupant always has an exit, even upside down.
- **Ejection seats** (FAQ p.59): 2 slots, threshold 10, Shop, Armorer, 8R, 800¥. With parachute: +1 slot, +2 threshold, +200¥.
- **Drone racks** (R5 p.160):
  - Deploying: **Complex** action, or **Simple** if wireless.
  - Standard racks: re-embarking takes about 1 minute by hand.
  - **Landing racks:** re-embark automatically with a Complex action, even while moving, if the drone can match speed.
  - Sizes: micro (10 drones) / mini / small / medium / large.
  - FAQ p.59: a rack on a drone must be 2 size steps smaller than the drone.
- **Seating** (SR5 p.461): seats may be exceeded up to 150 %, at −1 Speed and −1 Handling.
- **Increased Seating** mod: up to +50 % (R5 p.164).

---

## 7. Per-drone and per-vehicle state for the rigger console

### 7.1 Static (from stats and gear)

- Identity: model; type (micro, mini, small, medium, large, huge; or a vehicle class); movement mode G/R/J/W.
- Handling (on/off-road), Speed, Acceleration, Body, Armor, Pilot (= Device Rating = Matrix attributes), Sensor. Seats, Mod Points or slots.
- Derived:
  - Physical CM max (vehicle 12 + ⌈B/2⌉, drone 6 + ⌈B/2⌉);
  - Matrix CM max (8 + ⌈Pilot/2⌉);
  - autosoft slots (⌈Pilot/2⌉);
  - R5 size class (signature and target-size modifiers).
- **Weapon mounts**, each with:
  - mount size, visibility, flexibility (fixed, flexible or turret, with arc), control (remote, manual or armoured manual);
  - weapon (Accuracy, DV, AP, modes, RC);
  - Targeting autosoft required.
- Installed mods that matter in play: rigger interface, touch sensors, ECM rating, retrans, EM shielding, ram plate, PPS, smoke, oil, strips, MDS, drone racks, gun ports, manual control override.

### 7.2 Dynamic, per entity

| Field | Values / notes |
|---|---|
| Physical damage boxes | → Handling penalty, dice penalty, destroyed |
| Matrix damage boxes | → bricked |
| Status flags | destroyed, bricked, **rebooting** (until end of the next Combat Turn), out of control or uncontrolled, pinned |
| **Controller / mode** | autonomous, remote (who, via which device), jumped in (who), manual (who) |
| Control priority | for the override rules (§1.1) |
| Controlled this turn? | whether Control Vehicle (or Zen Control) was spent this Combat Turn |
| Initiative score and passes | autonomous Pilot×2 + 4D6; jumped in = the rigger's |
| **Current command** | text or enum + target. Acted on in the drone's own Action Phase. Pending-command conflict flag (→ error). |
| Autosofts loaded locally | name, rating, model or weapon |
| Effective autosofts | local **or** RCC-shared (all or nothing); capped at Pilot unless shared by the RCC |
| Slaved to | which RCC; swarm membership (swarm ID) |
| **Sensor mode / locks** | sensors on or off; active locks held (target, net hits); locks on this drone (if detected); passive targeting on or off |
| Target Device bonus | from an R5 Target Device action (+net hits, this turn) |
| Wireless | on/off; silent running; direct-cable flag (Noise 0) |
| **Distance to controller** | → distance noise band |
| Situational noise | jamming, spam/static, Faraday, terrain |
| Noise reduction | RCC NR + Signal Scrub + Suppress Noise hits this turn |
| Net Noise | applied to the rigger's tests on this drone |
| **Ammo per mount** | rounds left per magazine or bin; spare bins or belts; rockets left; current fire mode |
| Pop-out or internal mount state | deployed or retracted |
| Marks | marks held by others on the drone (and therefore on its master) |
| Movement (tactical) | position, heading, current movement rate (walk/run, fixed per turn) |
| Movement (R5 chase) | current Speed, Speed change used this turn, range category to each other vehicle, terrain modifier in effect, environment (Speed/Handling) |
| Temporary modifiers | stunt effects (Handling or Speed changes this turn), PIT or Capsize reductions to Handling/Speed/Accel, flat tires (−2 per tire), evasive driving active (−10 Initiative, +Intuition) |
| Swarm or Teamwork bonus | dice this turn |
| Pinned flag | — |

### 7.3 Per rigger / RCC

- RCC: Device Rating, Data Processing, Firewall, **Noise Reduction**, **Sharing** (NR + Sharing ≤ DR), shared autosoft list, slave list (≤ DR × 3), swarms, Matrix CM, running programs.
- Rigger:
  - user mode (AR, cold VR, hot VR);
  - jumped-in target;
  - control rig rating;
  - initiative;
  - dumpshock penalty timer (−2 for 10 − Willpower minutes);
  - Physical and Stun boxes (biofeedback goes here).
- When a jumped-in vehicle takes N boxes: the rigger rolls Willpower + Firewall vs ⌈N/2⌉; Stun if cold-sim, Physical if hot-sim.

---

## 8. Quick formula sheet

```
VehicleTest           = VehicleSkill + Reaction [Handling ± mods] (threshold = situation + terrain − CR(min 1))
JumpedIn bonus        = +CR dice (vehicle skill tests), +CR to Handling/Speed/Sensor/weapon Accuracy limits,
                        −CR threshold (min 1), + hot-sim dice (AMBIGUOUS: +1 per p.266, +2 per p.230)
Remote limit          = min(normal limit, DP of controlling device)
AR / VR limit bonus   = +1 / +2 Handling
Autonomous test       = Pilot + autosoft [limit]; Targeting is required to shoot
Drone gunnery         = Pilot + Targeting [Accuracy]  | passive: [Sensor]
Rigger gunnery        = Gunnery + Logic [Accuracy (+CR if jumped)]  | manual mount: Gunnery + Agility
Sensor test           = Perception + Intuition [Sensor] | Pilot + Clearsight [Sensor]; + signature modifiers
Active lock           = Simple; opposed; net hits = −dice on the target's defence vs you
Defence               = Reaction + Intuition (driver) | Pilot + Evasion? [Handling] (drone); evasive: +Intuition dice, −10 Initiative
Resist                = Body + (Armor − AP); damage only if DV > modified Armor; no Stun; electricity = Physical
CM                    = vehicle 12 + ceil(Body/2); drone 6 + ceil(Body/2); Matrix 8 + ceil(DR/2)
Initiative            = AR: Rea+Int+1D6 | cold VR: DP+Int+3D6 | hot VR: DP+Int+4D6 | drone: Pilot×2+4D6 (max 5D6)
Biofeedback           = ceil(boxes/2), Willpower + Firewall; Stun cold / Physical hot
Dumpshock             = 6S cold / 6P hot; −2 dice for (10 − Willpower) minutes
RCC                   = slaves ≤ DR×3; NR + Sharing ≤ DR; one Simple action commands any subset
Noise                 = distance band (0/0/1/3/5/8) + situational − NR; not on defence or resistance; 0 if wired
Ram DV                = Body × {½,1,2,3,5,10} by speed band; rammer takes half (R5: full if head-on)
Crash                 = DV Body, resisted Body + Armor −6 AP; Composure (4)
```

## 9. Open questions to expose as house-rule toggles

1. Hot-sim dice for jumped-in actions: +1 or +2.
2. Drone defence autosoft: Evasion or Maneuvering. Jumped-in defence: Reaction + Intuition or Vehicle skill + Reaction.
3. Remote gunnery: Logic or Agility.
4. Jumped-in stealth pool.
5. Whether VR +2 Handling stacks with control rig.
6. Vehicle damage modifier step (per 3 boxes) and whether drones apply it as a dice penalty.
7. Whether RCC NR is a dice bonus on R5 EW actions (R5 says yes; Missions FAQ says no).
8. Use the R5 optional chase rules or core chase.
9. Rounding of Matrix CM and Confuse Pilot threshold.

## 10. Errata applied (ERR, already in the 2nd-printing text read here)

- p.183: manual mounted weapons use Gunnery + Agility [Accuracy], not "Weapon Skill".
- p.184: drone Sensor Defense is Pilot + [Model] **Evasion** [Handling], not Stealth.
- p.205: the passengers-and-vehicle exceptions are ramming, **suppressive fire** and area effect (was "full-automatic bursts").
- p.441–442: autosoft reference and prices (Avail R×2, R×500¥), reprinted in R5 p.127.
