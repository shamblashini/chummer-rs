# UI guidelines: hierarchy, cards and text

**Adopted** (December 2026). The rules below are the app's rules. The
primitives that carry them are in `workspace/widgets.rs` (`Role`/`font`,
`status_pill`, `card_meta`, `card`, `count`), the `success` colour in
`theme::WsPalette`, and the toolbar rules in `workspace/controls.rs`.
Applied so far: the roll card (chat and the GM's roll tray), the free
roll card, the roll request card, chat messages and help. Other screens
move to the type scale (R6) and spacing (R7) as they are touched.

It sets rules for dense cards in chummer-rs. The dice roll
card in the campaign chat is the worked example. The live wrong and right
examples are in [`roll-card-examples.html`](roll-card-examples.html). Open it in
a browser. Red callouts there (M1 to M16) point to the mistakes in section 2.
Blue callouts (R1 to R14) point to the rules in section 3. Section 6
(R15 to R24) has the rules for screens, tables and actions.

Scope: the chat cards (`gm_screen/chat.rs`, `gm_screen/rolls.rs`,
`dice_anim.rs`), and through the rules, every other card and list row.

---

## 1. Research in short

What current tools and design systems agree on, and what we take from each.

**Hierarchy and scale.** NN/g lists scale, visual hierarchy, contrast,
balance and Gestalt as the main visual design principles. Its guidance is to
make the most important element the biggest and to use about three sizes in
one design. It also warns against low-contrast text as a way to de-emphasise,
because it costs legibility. ([NN/g, 5 Principles of Visual
Design](https://www.nngroup.com/articles/principles-visual-design/))
*Takeaway:* one focal element per card, three sizes per card at most, and
de-emphasise with size and position before colour.

**Type roles, not sizes.** Material 3 names its type scale by role: display,
headline, title, body, label. It reserves headline styles for "short,
important text or numerals" and uses label styles sparingly for annotations.
([Compose Material 3
`Typography`](https://developer.android.com/reference/kotlin/androidx/compose/material3/Typography),
[M3 typography](https://m3.material.io/styles/typography/overview)) Apple's
HIG also asks apps to use a fixed set of text styles and gives a minimum text
size per platform. ([Apple HIG,
Typography](https://developer.apple.com/design/human-interface-guidelines/typography))
*Takeaway:* a few named sizes, a big number is a role of its own, and do not
pick a size per call site.

**Spacing on a base unit.** Atlassian builds all spacing on an 8 px base
(`space.100`). Its tokens are 2, 4, 6, 8, 12, 16, 20 and 24 px, and the small
ones are for compact UI such as badges and icon buttons. ([Atlassian,
Spacing](https://atlassian.design/foundations/spacing)) *Takeaway:* our 6 px
gap and 26 px control height (`workspace/controls.rs`) fit this scale. Card
padding and inner gaps should use the same steps.

**Card anatomy.** shadcn/ui splits a card into Header (Title, Description,
Action), Content and Footer. The header's Action sits in the top-right corner.
([shadcn/ui Card](https://ui.shadcn.com/docs/components/card)) Slack Block Kit
has a separate *context* block for small supplementary text and images, apart
from the message content. ([Slack Block Kit
blocks](https://docs.slack.dev/reference/block-kit/blocks)) *Takeaway:* fixed
slots. Content gets the room and metadata goes in one small, quiet place.

**Status needs more than colour.** Carbon's status indicators combine shape,
colour and symbol, add a text label, and do not mix outlined and filled
indicators on one page. ([Carbon, Status
indicators](https://carbondesignsystem.com/patterns/status-indicator-pattern))
WCAG 1.4.1 says colour must not be the only way information is shown.
([W3C, Understanding 1.4.1 Use of
Color](https://www.w3.org/WAI/WCAG21/Understanding/Use-of-Color.html))
*Takeaway:* success, failure and glitch each get a word, an icon and a colour.
Two states must not share one colour.

**Slashes.** Google's developer style guide says to avoid slashes except in
code, paths and URLs, and to use "or" instead of a slash for alternatives.
([Google, Slashes](https://developers.google.com/style/slashes)) Microsoft
allows a slash for combinations (client/server, On/Off) and for fractions, but
not as a substitute for "or". ([Microsoft Writing Style Guide,
Slashes](https://learn.microsoft.com/en-us/style-guide/punctuation/slashes))

**Middle dot as a separator.** There is no formal standard for it. Penn
Libraries' design system uses " · " (space, middle dot, space) for title
segments because it is light and easy to scan.
([Penn Libraries, Page title](https://designsystem.library.upenn.edu/patterns/page-title/))
Iterable's Aurora uses a dot (the dot operator, ⋅) between metadata items and
avoids pipes and bullets. ([Aurora, Text
separators](https://aurora.iterable.com/latest/content/text-separators-b4FZO0oo))
Observed practice (not from a guideline): YouTube, GitHub, LinkedIn and Google
search results all use a spaced dot between metadata items such as views and
age.

**Dice logs.** D&D Beyond's Game Log entries show the action, the result with
its modifiers and the dice. Selecting an entry expands it to show more detail.
([D&D Beyond, Game
Log](https://dndbeyond-support.wizards.com/hc/en-us/articles/46385444116372-Game-Log))
In Foundry VTT, clicking a roll in chat shows the individual dice behind the
total. ([Foundry VTT, Dice](https://foundryvtt.com/article/dice/))
*Observed (not documented):* Roll20, Owlbear Rodeo and Discord dice bots show
the total as the largest text. The formula and the single dice are smaller or
hidden behind a hover, and the roller's name is small. Discord and Slack show
the author and time once for a run of messages by the same author.
*Takeaway:* the result is the focal point. The dice are the evidence: always
present, but second. Detail goes behind a hover.

---

## 2. Our mistakes

These come from the screenshots (the roll card, the request card,
`docs/screenshots/workspace-gm-chat-dark.png`) and from the code.

1. **The eye lands on the wrong thing.** The author's name is the first bold
   text (`header`, `chat.rs:447`, bold 12). "hits · 1 dice" is the second
   (`dice_block`, `rolls.rs:457`, bold 12). The roll label ("Willpower") is
   the smallest and most muted text (11.5 muted, `roll_ui`, `chat.rs:536`),
   but it says what the roll was for.
2. **Redundant and empty text.** "asked by the GM" (`chat.rs:534`) repeats
   what the request card above it already says. "0 ones"
   (`rolls.rs:460`) prints a zero that means nothing. "hits" sits next to a
   number that is clearly the hits. A free roll is labelled "Roll"
   (`GmRoll::label`, `rolls.rs:98`).
3. **Grammar of counts.** "1 dice" (`rolls.rs:451`), "1 hits"
   (`chat.rs:589`, `GmRoll::result` at `rolls.rs:108`), "waiting for 1"
   (`chat.rs:613`). Only "ones" has a singular form.
4. **The limit is shown twice, and never explained.** `roll_ui` adds
   "· Limit 4" to the label line (`chat.rs:530`), and `dice_block` adds it
   again to the result line (`rolls.rs:454`). When the limit cut the hits,
   the dice show 5 hits highlighted and the number says 4, but nothing says
   why.
5. **Three separators in one line.** "Willpower · Limit 4 · asked by the GM",
   "hits · 12 dice · Limit 4", "SUCCESS · 2 net vs 3". The middle dot is
   correct, but when a line needs three of them, the items should be in
   separate slots. The `HELP` text (`chat.rs:176`) is a paragraph joined by
   " · " that should be a list.
6. **One colour, two meanings.** A private card is tinted `ws.warning`
   (`roll_ui` `tint`, `chat.rs:522`, and the lock icon, `chat.rs:449`).
   `tone()` uses the same amber for a glitch (`rolls.rs:181`). A private roll
   that glitched cannot be told apart from a public one that did.
7. **Success has no colour of its own.** `verdict_colors` (`rolls.rs:167`)
   paints SUCCESS in `ws.primary`. That is the colour of hit dice, of the
   primary button and of selection. FAILED uses `ws.error`, so failure looks
   like an app error. `WsPalette` has no green. (`Palette.good` exists in
   the classic palette, `theme.rs:263`.)
8. **The status shouts.** "GLITCH", "CRITICAL GLITCH", "SUCCESS", "FAILED"
   are all caps (`rolls.rs:151`, `rolls.rs:160`). The glitch pill sits
   inline next to the number. The verdict pill sits on its own row. Two
   status styles share one card.
9. **The request card shows an ID.** "for Sam, c35b2a10498a…" comes from the
   fallback `unwrap_or_else(|| c.to_string())` in `request_ui`
   (`chat.rs:579`). It runs when a character is not in `ctx.names`. Users
   must never see an internal ID.
10. **The answer is shown twice, in two styles.** The request card lists
    "Sam: 1 hits" (`chat.rs:589`), and the answer also comes as a full roll
    card. The two use different formats, and the request card stays
    accent-tinted after every answer is in.
11. **States the card does not show.** A roll that is still sending has no
    mark on its chat card (`roll_ui` ignores `GmRoll::waiting`, which
    `roll_card` shows with a clock at `rolls.rs:397`). The chat has only a
    global "N sending…" line. Edge (Rule of Six, Push the Limit) is shown in
    the tray card (`roll_card`, `rolls.rs:423`) but not in the chat card.
12. **The chat drops the date.** `chat.rs::clock` (`chat.rs:297`) keeps only
    "HH:MM". `rolls.rs::clock_at` (`rolls.rs:197`) shows "MM-DD HH:MM" for
    older rolls. A play-by-post roll from yesterday looks like today's.
13. **Too many text sizes.** About 20 distinct sizes are in use across
    `chummer-gui` (`.size(…)` and `bold(…)`: 9.5, 10, 10.5, 11, 11.5, 12,
    12.5, 13, 13.5, 14, 15, 16, 17, 18, 19, 20, plus 22/26/28 for numbers).
    One roll card uses six: 10.5, 11, 11.5, 12, 26, and the 22 px dice.
14. **Padding off the grid.** The chat bubble pads 9 × 6 (`bubble`,
    `chat.rs:461`). The tray card pads 10 (`roll_card`, `rolls.rs:388`).
    Controls use a 6 px gap. The bubble's 9 is not on any step.
15. **Misalignment.** The big number's baseline does not line up with the
    two-line text block beside it. The number is centred and the text sits
    on top (`dice_block`, `rolls.rs:445`). The dice row starts at the card
    edge, while the result row is indented by the number's width.
16. **Player and character in one string.** "Raven (Anna)" (`roll_ui`,
    `chat.rs:525`) makes the header the widest thing on the card and pushes
    the time out of a narrow column.

---

## 3. Rules

Each rule has a number. The HTML callouts use these numbers.

### R1. One focal point per card, and it is the answer

**Rule.** Every card has exactly one focal element. It is the thing the
reader came for. For a roll that is the result: hits, total or initiative
score. It is the largest text on the card and the first thing in reading
order (top-left).
**Why.** NN/g: the biggest element reads as the most important, and without
a clear order users do not know where to look. VTT logs agree that the total
leads.
**Do:** `3` at 28 px, top-left, then everything else.
**Don't:** start the card with the author's name in bold.

### R2. Order the slots: focal, primary, secondary, meta

**Rule.** Lay out every card in four slots, always in the same places:

| Slot | What | Where | Style |
|---|---|---|---|
| Focal | the answer (a number, a state) | top-left, spans two lines | Display |
| Primary | what it is ("Willpower") | right of the focal point, line 1 | Title |
| Secondary | the evidence (dice, formula, pool size) | right of the focal point, line 2 | dice + Caption |
| Meta | who, when, flags (private, edge, reply, sending) | top-right | Caption, muted, icons |
| Status (optional) | the verdict or glitch | bottom, full width | pills |

**Why.** This follows shadcn (Header, Action top-right, Content) and Slack
(context apart from content). The eye learns where to look, so scanning a
long log is fast.
**Do:** put the name and time in the top-right corner, small and muted.
**Don't:** move things between slots per variant.

### R3. Name things once

**Rule.** If the reader can see a fact in the card or right next to it, do
not write it again. Do not print zero counts. Do not label a value whose
meaning is clear from its slot.
**Why.** Every extra word costs scan time and pushes the focal point down.
**Do:** drop "asked by the GM". The reply icon and the request card say it.
Drop "0 ones". Drop "Roll" as a label.
**Don't:** write "hits · 1 dice" under a number next to one die.

### R4. Secondary facts become an icon with a tooltip

**Rule.** A fact that is true for only some cards, and that the reader seldom
needs, is a 12 px icon in the meta slot with a tooltip that says it in full.
Use one icon per fact and the same icon everywhere. Never use an icon
without a tooltip.

| Fact | Icon (Phosphor) | Tooltip |
|---|---|---|
| answers a GM request | `ARROW_BEND_DOWN_RIGHT` | "Answers the GM's Willpower request (13:46)" |
| private (GM only) | `LOCK` | "Only the GM sees this" |
| Edge used | `LIGHTNING` | "Rule of Six" / "Push the Limit +2 (Rule of Six)" |
| still sending | `CLOCK` | "Sending: shown to the table once the server has it" |
| player's own dice | `USER` | the `PLAYER_DICE` text |

**Why.** The fact is still there for anyone who looks, but it costs no line.
Carbon pairs a symbol with a label. The tooltip is the label.
**Don't:** use an icon for something every reader needs (the result, the
verdict). Those get words.

### R5. Separators and punctuation

**Decision: keep " · " (spaced middle dot) as the only inline separator. Do
not switch to "/".** Reduce how often a separator is needed by giving facts
their own slots.

| Mark | Use for | Example |
|---|---|---|
| layout (slot, line break) | facts of different priority | label on one line, dice on the next |
| ` · ` (U+00B7, spaced) | 2 or 3 peer facts of equal weight on one line | `Quality · Hawk Eye`, `Edit · Ctrl+Z` |
| `/` (no spaces) | "x of y" only, and chat commands | `Physical 3/10`, `12/15`, `2/4 Edge`, `/r 12` |
| `:` | name and value in a compact row | `Sam: 3 hits` |
| `→` | before and after | `karma 14 → 0` |
| `–` (en dash, no spaces) | ranges | `2–4` |
| `( )` | qualifies the word before it | `Agility (+2)` |
| `—` (em dash) | an empty value in a table cell | `—` |

**Why not "/".**
1. In this app "/" already means "x of y" in many places, for example
   `"Physical {0}/{1}"` (`workspace/gm.rs:607`), `{available}/{total}`
   (`workspace/play.rs:499`) and `{cur}/{max}` (`workspace/table.rs:1616`).
   As a separator it makes strings that read as fractions. `"{title} ·
   {done}/{total}"` (`workspace/character.rs:224`) would become
   "Build / 3/7". "hits / 12 dice" reads as "hits per 12 dice".
2. Every chat command starts with "/". The help text would read
   "… / /rs <roll type> …", and the composer hint "Message, /r 2d6" would
   mix both meanings.
3. Google and Microsoft both keep "/" for combinations, paths and fractions,
   and say not to use it loosely as "or".

**Design the separator out first (2026-12-20).** Before writing " · ",
try in order:
1. a layout slot: its own line, its own column, or a muted trailing slot;
2. brackets that qualify the word before them: `Specialization (7 karma)`;
3. a short sentence: `Bought for 7 karma`.
Use " · " only when two peer facts truly share one line and none of these
fit. A label in a field, button, combo or placeholder never carries one.

**What the request is really about,** too many separators, is fixed by R2
and R3. The new roll card has no separator at all. The rule that stops it
coming back: **at most one " · " per line. If you need two, split the line
into slots.**
**Don't:** use "|" or "•" as separators. Don't put a separator at the start
or end of a line. Don't join long lists with " · " (use a list).

### R6. A small, named type scale

**Rule.** Use five sizes, by role. No other sizes in new code.

| Role | Size | Weight | Font | For |
|---|---|---|---|---|
| Display | 28 | regular | mono (tabular digits) | the focal number on a card |
| Title | 14.5 | semibold (regular when mono) | proportional; mono for a formula title or a compact result number | card titles, the roll label |
| Body | 13 | regular | proportional | chat text, rows, buttons |
| Caption | 11.5 | regular | proportional (mono for times and dice notation) | metadata, secondary lines, pills |
| Overline | 10.5 | semibold, upper case | proportional | section captions only (`widgets::overline`) |

A card uses at most three of them, not counting the overline. Only one mono
face is loaded (`Theme::fonts`), so mono text is always regular weight.
**Why.** M3 and Apple both work from a fixed set of named roles. NN/g's
advice is about three sizes per design.
**How.** Add `widgets::font(Role)` (or constants `DISPLAY`, `TITLE`, `BODY`,
`CAPTION`) and move call sites to it over time. 11, 12 and 12.5 fold into
Caption or Body.

### R7. Spacing on a 2/4/6/8/12/16 scale

**Rule.** Every padding and gap is one of 2, 4, 6, 8, 12, 16. Cards pad
8 px top and bottom and 10 px left and right (10 is the only exception, kept
for the existing tray card). Dice in a row: 20 px with a 4 px gap. The gap inside a card is 4 (tight, inside a
slot) or 8 (between slots). The gap between cards is 6 (same as
`controls::GAP`). Corner radius: 8 for cards (`frame_radius`), 6 for
controls (`controls::RADIUS`), 10 for pills.
**Why.** Atlassian's scale. Fewer values means things line up without
trying.
**Don't:** use 9 × 6 (the current bubble).

### R8. Align to two edges and one baseline

**Rule.** In a card everything aligns either to the left content edge, or to
the left edge of the primary column (right of the focal point), or to the
right edge. The title's top lines up with the top of the focal number. The
dice row starts at the primary column, not at the card edge. Text in the meta
slot is right-aligned and vertically centred on the title line.
**Why.** Gestalt proximity and alignment. A slot reads as a group when its
parts share an edge.
**How in egui:** `ui.horizontal_top` with a fixed-width focal column (the
number's galley width, at least 32 px), then `ui.vertical` for primary and
secondary. Lay out the meta slot first in a `right_to_left` layout, so the
title truncates and the meta never wraps.

### R9. Colour means state, one colour per state, always with a word or icon

**Rule.** Colours have fixed meanings:

| Meaning | Token | Shown as |
|---|---|---|
| a hit (die 5 or 6) | `primary` | filled die |
| a one | `error` | red outline die |
| success | **new `success`** (dark `#7FD1A8`, light `#1E7A4C`) | tinted pill: check icon and "Success" |
| critical success | `success` | filled pill: star icon and "Critical success" |
| failed | `muted` text, `control` outline | outline pill: x icon and "Failed" |
| glitch | `warning` | tinted pill: warning icon and "Glitch" |
| critical glitch | `error` | filled pill: warning icon and "Critical glitch" |
| private | no colour | `LOCK` icon in meta |
| needs your action | `accent` | tinted card (request card, only while you still have to roll) |

The focal number takes the colour of the verdict when there is one (success
green, failed muted, critical glitch red, glitch amber). Otherwise it is
`text`.
**Why.** WCAG 1.4.1 and Carbon: never colour alone, and never one colour for
two meanings. A failed test is a normal game outcome, not an app error. Red
is kept for ones and critical glitches, which are the dangerous outcomes.
**Don't:** tint private cards amber. Don't use `primary` for success.

### R10. Numbers: the number leads, the noun follows, counts agree

**Rule.**
- The focal number is a bare number in Display. Its unit goes directly under
  it in Caption: "hit" or "hits", "total", "initiative".
- Pick singular or plural from the count. In translations use a plural-aware
  key (`"{0} hit"` / `"{0} hits"`, as `"{0} one"` / `"{0} ones"` already
  does at `rolls.rs:460`).
- Write dice counts in dice notation, which has no plural: `12d6`, `1d6`,
  `9 + 2d6`. This is how players already write pools, and `GmRoll::line`
  uses it too.
- When a limit capped the hits, show the capped number and say so in the
  secondary line: "limit 4 (5 rolled)". Show the limit only once.
- Net hits and threshold go in the status pill: the word in semibold, then
  the detail in regular: **Success** 2 net, threshold 3. No separator is
  needed, because the weight change does the separating.
- Monospace for numbers that are compared or line up (results, times,
  notation). Proportional for words.
**Don't:** write "1 dice", "1 hits", or "waiting for 1" (write "Waiting for
Raven" or "1 waiting").

### R11. Sentence case, no shouting

**Rule.** All text is in sentence case: "Critical glitch", "Roll requested".
Upper case only in the Overline role.
**Why.** All caps is slower to read and is louder than the number it sits
beside. The pill's colour and icon already carry the weight.

### R12. Metadata: who and when, small and consistent

**Rule.**
- The meta slot holds icons (R4), then the author, then the time. Caption
  size, `muted`.
- Show the character's name. Put the player in the tooltip ("Raven, rolled
  by Anna"), not "Raven (Anna)". A GM-role author gets the small "GM" badge
  only when the name is not already "GM".
- Time: "HH:MM" today, "MM-DD HH:MM" before today. Use one function for the
  whole app (`rolls::clock_at`). The full date and time go in the tooltip.
- In chat, a run of messages (not rolls) by the same author within 5
  minutes shows the header once (Discord and Slack do the same).
**Don't:** make the author bold, or show the author in `accent` (accent is
for links and values).

### R13. Never show internal IDs; name a fallback in words

**Rule.** If a name is missing, show a word ("a character", "someone"), not
an ID. Better: a request should carry the names it was made with
(`RollAsk`), so every client can show them.
**Why.** An ID is noise and leaks implementation details. It also makes the
card wider than the column.

### R14. Show every state on the card itself

**Rule.** A card in a list shows its own state: sending (a clock icon and
"sending" in place of the time; text keeps full contrast), private (lock), answered (reply icon), done (a
request card drops its tint once every answer is in). When a request is
answered, the request card lists each answer as one compact row in the same
number style as the roll card (`Sam  1 hit`). The full roll card follows in
the log.
**Why.** A global "2 sending…" line does not say *which* card is sending.

---

## 4. Proposed anatomy

### 4.1 Roll card (pool, initiative and free sum)

```
┌──────────────────────────────────────────────────┐  pad 8 / 10, radius 8
│ ┌────┐  Willpower     [reply][lock] Sam  13:48   │  line 1: Title, Meta right (Caption, muted)
│ │  3 │  ■ ■ ■ ▢+9  12d6                          │  line 2: dice (20 px) + notation (Caption, mono)
│ │hits│                                           │
│ └────┘                                           │
│ [check Success  2 net, threshold 1]              │  status row (optional), pills 20 px high
└──────────────────────────────────────────────────┘
  focal   primary / secondary                 meta
```

| Slot | Plain pool | Threshold | Glitch | Initiative | Free sum (`1d6+10`) |
|---|---|---|---|---|---|
| Focal | hits, `text` | hits, verdict colour | hits, amber or red | score, `text` | total, `text` |
| Unit | "hit"/"hits" | "hits" | "hits" | "initiative" | "total" |
| Primary | label ("Perception") | label | label | "Initiative" | label, or the formula in mono when there is none |
| Secondary | folded dice + `9d6` (+ `limit 4 (5 rolled)`) | same | same | every die + `9 + 2d6` | numbered dice + `4 + 10` |
| Meta | icons, author, time | same | same | same | same |
| Status | none | one verdict pill | one glitch pill | none | none |

Variants:

- **Plain pool:** no status row. If there are no hits, the number is "0" in
  `muted`, and the dice show the ones.
- **With threshold:** one pill. Success (tinted green), critical success
  (filled green and star), failed (outline, muted). The number takes the
  pill's colour.
- **Glitch / critical glitch:** a glitch pill (amber, tinted) or a critical
  glitch pill (red, filled). A glitch can come with a verdict: then two
  pills, verdict first. A critical glitch is always a failure, so the
  critical glitch pill replaces the "Failed" pill (it says more).
- **Private:** the lock icon first in meta. No tint.
- **Answer to a request:** the reply icon in meta. The tooltip names the
  request. No "asked by the GM" text.
- **Edge:** the lightning icon in meta. The ghost die counts extra dice
  normally. The tooltip says "Rule of Six" or "Push the Limit +2".
- **Initiative:** no fold (every die counts). No glitch. The secondary line
  is the formula `9 + 2d6`.
- **Free sum:** numbered dice (the current polygons). The breakdown
  `4 + 10` replaces the tooltip-only breakdown.
- **Still sending:** a clock icon and "sending" in place of the time. Do not
  fade the card: faded text fails the 4.5:1 contrast the theme tests for.
  The dice animate once the server has taken the roll.

### 4.2 Roll request card

```
┌──────────────────────────────────────────────────┐  accent tint while you still have to roll
│ [dice] Willpower +2                  GM  13:46   │  Title, Meta
│        Requested from Sam, Raven and Kim         │  Caption, muted
│        "against the spirit's gaze"               │  the GM's note, Body italic (if any)
│        ─────────────────────────────────────     │
│        Sam                  [dice Roll] [lock]   │  your character: Roll (primary) + private (icon button)
│        Raven                          1 hit      │  answered: the number in the card's style
│        Kim                    [clock] waiting    │  GM view: who has not rolled yet
└──────────────────────────────────────────────────┘
```

- Title: the roll type and modifier ("Willpower +2"), not "Willpower roll
  requested". The dice icon and the tint already say it is a request.
- One row per character asked. The row is the name, then its state: buttons
  (yours), the result (answered), "waiting" (GM view).
- The button says "Roll". The row already names the character. The private
  choice is an icon button with the tooltip "Roll privately: only the GM
  sees the result".
- Once every character has answered, the tint goes and the card is a plain
  card.

---

## 5. Applying this elsewhere

Check these first, using the same rules:

- `HELP` (`chat.rs:176`): a list, one command per line (R5).
- `roll_row` (`rolls.rs:476`): the result is already right-aligned. Fix
  "1 hits" (R10), and give the author and label one style each (R12).
- `verdict_text`, `GmRoll::glitch`: sentence case and the new pills (R9,
  R11).
- `theme.rs`: add `success` to `WsPalette` (dark `#7FD1A8`, light
  `#1E7A4C`, taken from `Palette.good`) and add it to the contrast test.
- `widgets.rs`: a `font(Role)` helper (R6), a `status_pill(kind, text)`
  helper (R9), and a `card_meta(ui, icons, who, at)` helper (R12) that every
  card uses.

---

## 6. Screens, tables and actions (R15 to R49)

**Adopted** (December 2026). These rules come from a review of the item
pages (catalog, inventory, item details) and the battle map. Each one names
the mistake it stops. They apply to every screen.

### R15. One home per action

Every action and every fact has one place on a screen. Do not add a second
button, menu entry or strip for something the screen already offers.
Rare or risky actions (Sell, Remove without refund) go in the row's ⋯ menu
and open a dialog.

*Mistake:* the book of an item could be opened from the catalog card, the
item's details, the ⋯ menu and the table. Now the Source cell is the link.
When a narrow table hides that column, the details show the link instead
(R23).

### R16. The layout does not change with the mode

A mode (adding into an item, viewing as a player, an online session) changes
what controls *say*, not where they are. Morph a control in place. Do not
add or remove a strip or a line that pushes the content below it.

*Mistake:* adding into a vehicle put an extra line on the catalog with
another switch. Now the kind switch next to the search shows the kinds sold
or the kinds the item takes. The line over the list is always there: it
gives the count, and in the mode it is tinted and says "Only what fits
X" with "Show everything". (A small icon in the head was not noticed:
people did not see why their choices were limited.)

### R17. The selection colour means "selected"

`ws.selection` and `ws.primary` mark the selected row, the active segment
and the primary button. Nothing else. Panels, details, cards and open rows
use neutral surfaces (`ground`, `raised`, `well`) and `divider` lines.

*Mistake:* the details under a row and the catalog's purchase card were
filled with the selection colour, so the whole panel looked selected.

### R18. Select and open are different gestures

A click selects. A double click, Enter or a named button opens (details,
an editor). Esc steps back one level at a time: it closes what is open,
then drops the selection. A click on the selected row lets it go, but only
once the double-click time has passed with no second click: a double click
never lets go and selects again on the way. The whole row answers the same
way, name or any other cell, selected before or not.

Where what a row shows follows the selection (the item pages' details
dock, R34), there is nothing to open: a click selects, a click on the
selected row lets it go at once, and the second click of a double click
changes nothing (a habitual double click selects). The catalog keeps its
double click: it adds.

*Mistake:* every click on a vehicle opened its large details panel.

### R19. Do not restate what the screen already shows

If the selection already shows where something goes, a button does not say
"Add to Ares Roadmaster" and no strip says "Adding into". Do not show a
count or capacity twice. Do not make a group that every item is in
("Selected Vehicles"). Hint at a mode with an icon in unused space, and put
the words in its tooltip.

### R20. What looks clickable is clickable all over

A button, chip or link takes clicks across its whole visible area. In
egui, a widget registered later lies on top and takes the click. So draw
content that spans other cells after those cells. When things overlap,
pick the smallest one under the pointer.

*Mistakes:* the source chips under a row only worked over the first column.
A large wall on the battle map hid the small shapes drawn inside it.

### R21. Show what matters when it is decided

When people choose (buying, picking), show the values that decide it at a
glance: a vehicle's stats with its mod slots and weapon mounts, a weapon's
DV, AP and modes. Show what a thing comes with, one entry per line. After
it is bought, all of its data stays reachable: the choices made (a mount's
visibility) in its details, and the rest folded under "All data".

Format the data. Use readable field names (`modslots` is "Mod slots"),
lists one entry per line, no raw tags or attributes, and no nested grids
that wrap letter by letter.

### R22. Options of one action live on that action

An option that changes one action (buy it free, ignore availability) is a
toggle part of that action's button, an icon with a tooltip. It resets after
the action. Do not leave sticky checkboxes on screen.

These toggle parts are **inbuilt button switches** (`widgets::InbuiltSwitch`):
icon-only parts joined to a button or field, filled with the selection colour
when on. The same widget serves a few on/off conditions joined to a field
(the catalog's Fits this build and Affordable on its search), and a short set
of options chained on their own (`widgets::switch_chain`, the legality).
Icon-only parts are for space shared with something else. A chain that has
a row to itself has room, so each part shows its word next to the icon.

### R23. Every way stays open

Removing a control removes a route. Before you remove one, list what it did
and give each job a new home: leaving a target, a drop target, an "Add"
button. Keep the route at every width. If a column folds away, its action
moves somewhere that stays (R15).

### R24. Check the change in the real screen

Render the screen (the UI test harness's `shot`, or the debug build) and
look at it before you report a layout change done. Check both themes and a
narrow width when the change is about space.

### R25. A control does not take a row of its own

Do not give one small control a whole line. Put it in a row that already
exists, or behind the button that owns its group. A line that appears only
to show state (chips) is allowed while it has something to show.

*Mistake:* the catalog's category field sat alone on a line under the
search, and pushed the results down for one control.

### R26. Joined parts share one height

Parts joined into one control (a field and its inbuilt switches, a split
button) take their height from the same measure, so no edge sticks out.
Measure the field and size the parts from it; do not guess a constant.

*Mistake:* the switches on the catalog search were a few pixels shorter
than the field.

### R27. A popup uses its width and fits the window

A popup with several groups lays them out in columns before it grows
down. It has a fixed size that fits the window, so nothing is cut off at
the bottom and it does not jump when the content changes. A long list
scrolls inside its own column; the popup does not.

*Mistake:* the Filters popup was a narrow single column, ran past the
bottom of the window, and kept a smaller page's height.

### R28. "All" is a box beside the heading

In a pick list where nothing picked means everything shown (categories,
books, legality), "All" is a small box to the right of the list's
heading, not the first row of the list. It is on while nothing is picked.
Picking one entry from "All" shows that entry alone; then each click adds
or removes one; removing the last returns to "All". A click on the box
clears the picks.

### R29. Group the filters by how often they change

Filters people switch all the time sit on the search as inbuilt switches
(R22). The rest sit behind one Filters button, with the long list (the
categories, with a find field on top) in the left column and the short
groups beside it. What a filter is set to shows as a chip with ×. Values
that change what is shown but hide nothing (a grade, a rating) are not
filters: they belong to the purchase, on its card. Sorting is by the
column heads; where a column may not fit (a vehicle's stats in a narrow
catalog), Filters also offers Sort by (R23).

### R30. Cut text shows whole; deciding values are never cut

A name or cell that is too long for its column ends in "…" and shows the
whole text on hover (before the row's own hover text, if any). A value
people decide on (R21: a weapon's DV, a vehicle's stats) is never cut: its
tile takes as many grid columns as it needs, so its edges stay on the grid
(R8), and wraps inside the row only when even a whole row is too short.

In a label and value row, a value too long for the line goes under its
label and wraps (`widgets::value_row`); it never runs over the label.

*Mistakes:* long item names in the catalog could not be read anywhere. An
ammo value ran past its tile ("External So"). A weapon's free mounts were
written over their label.

### R31. Group rows label; they do not compete

A group row in a table (a category, a kind) only labels the rows under it.
It is a thin overline: small, muted, upper case, with its count and a
hairline to the cell's end. No fill, no bands, no bold text. Folding it is
rare, so its chevron stays small and muted.

*Mistake:* category rows had a filled band and bold text, so they looked
more important than the items in them.

### R32. A target's limits are a scope, not ticked filters

When the screen works on a target (adding into a weapon mount), what the
target cannot take is not offered at all, and the counts are of what it
can take. Do not show the target's limits as ticked filters: the person's
own filters start from "All" of what is offered (R28), so picking one
category is one click.

*Mistake:* adding into a weapon mount ticked every category it takes, so
seeing only lasers meant unticking all the others.

### R33. Where something is missing, offer the way to get it

When the screen says something is missing or used up (no ammunition, no
room), show what would fix it and the action that gets it, in the same
place: what the weapon takes, and "Buy ammunition…" that opens the
catalog offering only that (a scope, R32, named on the line over the list
with "Show everything" to leave it), with its choices preset.

*Mistake:* a weapon's details said there was no ammunition, but not which
ammunition it takes, and gave no way to buy any.

### R34. Nothing moves under the pointer

A click must not move what is under the pointer, or the next click lands
on something else. What a selection shows goes in a place of its own size
that is always there, not in a block that opens between rows: on the item
pages, the details dock under the table. It shows the selected item (or
says to select one), shows all of it without scrolling, has one height
for nearly every item (it grows by whole bands when an item has more), and
folds to its head line only when the person folds it. Its head line holds the
item's name and what can be bought into it ("+ Accessory…"), so those
stay in view however tall the details are.

*Mistake:* the details opened under the selected row. Selecting another
row closed them, every row below moved up, and the second click of a
double click landed on a different row.

### R35. Surfaces: a fill is a level, a line is a part

Each surface colour means one level, and only that level:

- `ground`: the page behind the content.
- `chrome`: the app's frame, docked to the window's edges: the top bar,
  the sidebar, side panels and drawers, the bar over a board.
- `raised`: what sits on the page: cards, panels, menus, popups and
  dialogs, and every part inside them.
- `well`: sunken fields that take input.

Inside a card, popup or dialog, its parts (head, body, footer, key hints,
a dock) stay on its surface and are split by one `divider` line. Do not
paint a part in another surface to set it apart; weight comes from type
(R6), not from a band. Selection and state colours stay with R9 and R17.

*Mistake:* a table's footer and the catalog's key hints were painted in
the frame colour, so with the details dock's drag handle (now gone) they read as a thick
dark border inside the card.


### R36. The order of steps does not change the result

The same state gives the same screen, whichever came first. An item
selected and then the catalog opened is the same as the catalog open and
then the item selected: the catalog adds into the item. A click on empty
ground (the blank part of the table, the page) drops the selection, as Esc
does.

*Mistake:* opening the catalog with a vehicle already selected bought at
the top level; selecting it with the catalog open bought into it.

### R37. Pick or make, in one field

Where a value is picked from a list the person can add to (a location),
one field does both (`widgets::pick_or_create`): it shows the value now;
typing finds in the list under it; a "+" joined to its right (an inbuilt
part, R22) is on only when the text names nothing in the list, and makes
it. Enter takes the highlighted entry, which is the first match, or
"Create …" when nothing matches; ↑/↓ move it, so making a name that
partly matches is ↓ then Enter (or the "+"). Do not add a second "New …"
field and "Add" button under a dropdown (R25).

Lists like this are the character's, not one screen's: a location is
offered for every kind of item, with the lifestyles (homes) and, for
gear, the vehicles it can be stowed in.

*Mistake:* each kind of item had its own location list, with a dropdown
and a separate "New location / Add" line under it.

### R38. Actions around a thing are named, and what is on can be taken back

A ring of actions round a token shows each action's name next to its icon
(the rules and costs stay in the tooltip). An action that sets a state
shows the state ("Take aim +2", "Sprint +4 m") and a × that takes it
back; a state with levels is one control with them as parts (the shield,
then Partial and Good, and a × while it is on),
not a button that cycles. The ring grows until no pill lies on another
token, and leaves out what a window lies over.

*Mistakes:* the wheel had icons only; cover changed by cycling a button
nobody knew cycled; a Take Aim made by mistake could not be undone.

### R39. A turn leaves its record

In a fight, what each token did this combat turn stays on the map until
the turn ends: the way it moved, each shot (a red arrow while it is being
rolled, then a faint line with ✕ for a hit or a ring for a miss) and where
each blast landed with its reach. An attack reads as hostile: red, with
its head at the target; one that cannot be made is muted and dashed, its
reason in the tag.

*Mistake:* moves and shots vanished at once, and a blast mark faded after
30 seconds, so nobody could see how a turn went.

### R40. A toggle looks like a toggle

An on/off option is a check box (`widgets::check_box`, or `check`, which
flips the value itself): one 20 px box with the check square as its left
end and the name joined to it. The square is empty when off, filled with a
check when on, and the width stays the same. Everywhere the same, alone or
in a row; icon-only ones are inbuilt switches (R22).
The square means on or off, nothing else. One of several is the joined
strip (`widgets::segmented`), or, where they wrap or are not known ahead
(loadouts, tags), `widgets::choice_box`: the same box without the square.
Never plain text that changes colour. A button that does something is a
button (`Look::Secondary`); ghost buttons are for minor actions beside a
primary one.

*Mistakes:* the aiming bar's Blind, Moving vehicle and Off hand read as
labels; the chase actions in the rigger console read as text. On/off
options were pills: off, only an outline round a word, with nothing to say
it could be on; the check made them wider and moved their neighbours; and
the same pill picked one of several.

### R41. Make your own where you buy

Custom items are made in the catalog, as its first row ("Make a custom
vehicle…"), and bought with its card: the card shows the kind's
parameters to fill in (a weapon's damage and modes, a vehicle's stats and
mod slots, a mod's slots), with the price, rating, Free, Ignore
availability, the preview and the target's checks as for any record. A
custom item is a record of its own and takes its place in what it goes
into (a custom mod takes a vehicle's slots). Where a kind is picked in a dialog
(qualities), the dialog has "Make a custom quality…" with the same form.
No separate dialog of its own, no
"Custom Item" that is only a name and a price.

### R42. What is set up once is kept

What the GM sets up to use again is kept, not lost with the map: a token
with its picture, look and size goes in the campaign's library ("Keep in
the library"), and a character's token is kept there on its own, so it is
placed again as it was. The library is listed where things are added
(Shift+A), each entry with a × that takes it out.

A character's token, and each of their drones and vehicles, has one
prototype (as a VTT's prototype or default token): a change to one of its
tokens (a picture, a size) changes the prototype, and every other token
of it follows, on every map and however it was put there (the add menu,
the roster, a drone deployed from the rigger console).

*Mistake:* a player's token, its picture and size had to be set up again
on every map.

### R43. A shortcut works without a click first

A screen's own shortcut works whenever its screen is shown and no text
box has the keys; nobody should have to click the screen first to "give
it focus". It does not take over an app-wide shortcut (Ctrl+K is the
app's search everywhere; a battle map adds with Shift+A). What a shortcut
opens appears by the control that opens it (the add menu out of the
floater with its "+").

*Mistake:* Ctrl+K opened the battle map's add menu only after a click on
the map, and the app's search not at all there; the menu opened in the
middle of the screen.

### R44. The app's settings live on one page

Every setting of the app is on the Settings page (the gear at the foot
of the sidebar): appearance and language, files and backups, house
rules, sourcebooks, online, updates, about and help. Its parts are the
sidebar's entries while it shows, as a character's sections are; a
search on top finds a setting in any part. A preference applies at once
and says "Saved"; what is a file others use (house rules, the online
servers' certificates) keeps an explicit Save. No menu bar and no small
windows of settings: an action is in the place it acts on (a
character's ⋯ menu: save, print, export, close; the space switcher:
campaigns; the + menu: new and open), and everything is in the command
palette too.

*Mistake:* a ☰ button held Chummer's whole menu bar (File, Edit, Tools,
Special, View, Window, Help): a second home for most actions, and five
settings windows (Preferences, Character Settings, Sourcebooks, Online
Settings, About) that each opened on top of the page.

### R45. Who sees a thing: one chip, and a confirm before more people see it

Every item that players may or may not see has one chip that says who
sees it (`widgets::visibility_chip`): "GM only" (eye-slash, muted),
"All players" (amber), or the chosen players' names ("Anna, Bob", or
"3 players" when the names do not fit). On a player's own item, "GM only"
is "You and the GM". The chip is amber whenever players see the item; the
colours are the theme's. A click opens one popover, the same everywhere:
GM only, All players, Choose players (a tick per player). Ticks are
staged in the popover; one primary button at the bottom takes them ("Show
to Anna, Bob", or "Save" when it only narrows), so choosing three players
asks once. Closing the popover without it changes nothing. Where room is
short (the chat composer under about 320 px), the chip is its icon and
caret, with the words on hover and in the popover. Each choice has
hover text that says what it means for this kind of item ("Secret blocks
stay hidden").

- Showing a whole item (a notes page, a board, the knowledge base) to more
  people asks first, in a small dialog that names who will see what, with
  a "View as player" link, then "Show to them" and Cancel. Hiding it, or
  narrowing who sees it, never asks.
- What is explicit already does not ask: a chat message (the chip, "To
  everyone", "To the GM" or "To Anna", shows its audience before you send),
  a single roll ("Roll for everyone", "Roll for the GM"), and hiding or
  showing an object on a board that is already shared ("Hidden from
  players", "Players see it", with Ctrl+H).
- One way to hide a thing: an object is hidden or not; there is no
  separate GM layer.
- A list marks what players see (an amber dot on a shared notes page, a
  "Shared" tab note on a board).
- Use these words only. Not "Only me", "Everyone", "Seen by", "Share with
  the players", or a bare globe or lock icon.

*Mistake:* a notes page said "Only me / Everyone / Choose…", a board
"Seen by: GM only / Players" (and again in the canvas menu), the chat a
globe and a lock, a roll an eye checkbox, the knowledge base a "Share
with" checkbox, and the roster had a "Visible to players" box that did
nothing. A click shared a page or a board at once, without a look at what
the players would get.

### R46. Trees and lists: item actions in the right-click menu

What acts on one item of a tree or a list (rename, delete, "New page
here" in a folder) lives in that item's right-click menu, and only there.
The panel keeps one visible primary button for making a thing ("+ New
page"), so the way in shows without a right-click. A menu's "New … here"
is not a second home for that button (R15): it makes the thing in that
place, which the button cannot. The empty space under the rows has the
menu of the top level. Renaming happens in the row itself (Enter takes
it, Esc leaves it); a delete asks first, and a folder's delete says how
many pages go with it.

- Drag and drop moves an item: the dragged row stays in place, dimmed,
  and a chip with its name follows the pointer. Where it lands is always
  shown: a line between two rows (indented to the depth it lands at), or
  the folder it goes into, lit in the accent colour. A place it cannot go
  (a folder into itself) shows nothing, and a release there changes
  nothing. A folded folder held under the pointer opens.
- While a search or a filter hides rows, dragging is off: the order is
  only changed where all of it shows.

*Mistake:* a notes page had its Delete in a ⋯ menu in the page header and
its folder in a text field under the title. Now the tree's right-click
menu renames and deletes, and a drag moves a page or a folder.

### R47. Facts and controls side by side are blocks

What a detail panel holds sits in a row of blocks (`widgets::BlockRow`): a
small caption, and its content under it. All captions of a band share one
line, all contents start on one line, and tiles, tracks and fields are one
height (`TILE_H`; a control in a title line is 24). Blocks that do not fit
start a second band on the same grid. The left edge is the text edge of
the list above, the right edge its end (`table::INSET`). Values are tiles
(`widgets::tiles`), choices are drop-downs (`widgets::dropdown`), so the
same thing looks the same in every block.

### R48. Everything ends on the edge, and nothing is cut at it

- **Ink on the edge.** A card, a heading and a button under each other
  start and end at one x. A frameless button puts its glyph or words on
  the edge, not its padding; only its hover fill goes past
  (`widgets::flush`; from the right it is automatic).
- **Columns fill the width.** Equal cards or tiles in a row come from
  `widgets::even_widths` (`tile_rows`, `mini_cards`): the last one ends on
  the edge, and all are as tall as the tallest.
- **One height per line.** Controls on a page or in a card are 24
  (`CONTROL_H`), in a toolbar 26 (`controls::H`). A width given to a field
  is its outer width.
- **One label column per form** (`widgets::form_label`), so every field
  starts at one x.
- **One heading.** Every section heading is `widgets::heading`: one row
  height, and what follows starts 8 under it (`HEAD_GAP`).
- **Tracks in rows of ten.** Condition boxes wrap at ten when ten fit, and
  each row starts at one x (`widgets::small_track`).
- **Nothing is cut at an edge.** Text that is longer than its room ends in
  "…" with the whole on hover (`widgets::fit_text`); a table on a narrow
  page makes its wide columns smaller and leaves out the least needed ones
  (`table_columns_room`); a button that does not fit goes to the next row
  (`wrap_for`).
- **The scroll bar is in the margin.** A page or side panel that scrolls
  uses `workspace::page_scroll`, so the bar does not lie over its cards.

*Test:* `pages_cut_nothing` (a character's pages) and
`gm_pages_cut_nothing` (the GM's) open the pages at 853 (1280 at 150 %), 1000,
1280 and 1600 px. They fail on text or a box cut at the left or right, and
on edges in one card that miss each other by 1 to 3 px.

### R49. What gives way, and what is never covered

- **The top bar gives way in order.** With too little room the words of
  the online state go first (its icon stays), then the search field
  becomes an icon, and only then the tabs scroll. Nothing is drawn over
  anything else.
- **A toast never covers a place to write or to send.** A page with a
  writing line at its bottom keeps the toasts above it.
- **A setup asks on one page what fits on one page.** A step of its own is
  for a question that needs explaining or takes a while.
- **Every script is readable.** Text in Japanese or Chinese needs the
  computer's own font: call `cjk::want` where such text is certain to
  come (the app's language, a list of languages).

### R50. A book button does one thing

- **It opens its card, always.** A button or link that names a book and page
  (`knowledge_ui::book_menu`) opens the same card whether there is a text
  for it, a linked PDF, both or neither. It never opens the book by itself.
- **The card's main button is about the book.** "Open the book", or "Choose
  its PDF…" when none is linked. The card shows the text, or the part of
  the page as printed; with neither it says so.
