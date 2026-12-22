# Chat commands

One table declares every command and its arguments
(`chummer_core::chat_command::COMMANDS`). The parser, the suggestions, the
blocks above the composer and the help window all read it. To change a
command, change the table.

What can be rolled is one list too: `chummer_core::roll_targets::targets`.
It takes each pool from the code that works it out for its own page.

## Grammar

| Command | Arguments (`?` optional) | Who |
| --- | --- | --- |
| `/r` | what, damage?, who?, bonus?, threshold?, limit?, edge?, note? | everyone |
| `/ask` | who, what, damage?, bonus?, threshold?, limit?, note? | the GM |
| `/w` | to, message | online |
| `/gm` | message | players, online |
| `/me` | action | everyone |
| `/clear`, `/help` | none | everyone |

| Argument | Written | Meaning |
| --- | --- | --- |
| what | `12`, `2d6 + 3`, `Pistols`, `soak`, `initiative` | dice for hits, dice that add up, or a roll target by name |
| who | `@name`, `@everyone` | the characters that roll |
| damage | `8P -4`, `8P AP -4` | only with soak; the signed number right after the code is its AP |
| bonus | `+2`, `-2` | dice; several add up |
| threshold | `t3` | |
| limit | `l6` | in place of the sheet's limit |
| edge | `edge` | Push the Limit: spends 1 Edge |
| note | `"text"`, or loose words after what is rolled | |

The arguments of `/r` and `/ask` may come in any order.

## Decisions

- **Names.** The longest name after `@` wins, spaces included. The same
  goes for roll targets: `Defense: Dodge` before `Defense`.
- **A number first.** Words of digits and `d` are dice. Only plain numbers
  or only d6 count hits (`12`, `12+2`, `8d6+2d6`). A mix (`2d6 + 3`) and
  other dice add up; the signed terms after them belong to them. After a
  plain number, `+2` is a bonus.
- **Edge.** `edge` is the argument. `/r edge` alone rolls the attribute.
- **Nobody named.** A player's own character rolls. For the GM it is the
  selected one (roster, encounter or map token). The strip shows the name
  as a block before anything is sent. With nobody selected, a sheet roll
  is not sent.
- **`@everyone`.** For `/r` the encounter (without one, the players'
  characters); for `/ask` the players' characters. `/r initiative
  @everyone` starts a new round.
- **`/ask` and characters no player has.** The GM's app rolls them at once.
- **Initiative** of a combatant goes into the encounter, as its reroll
  button does. Others get a roll card.
- **Errors** stay on their block and the line stays typed. No chat line
  is written.
- **Old names** (`/sr`, `/rs`, `/rn`, `/rr`, `/init`, `/roll`, ...) read
  into the same commands. They are not suggested and not in the help.
  `/rn` and `/rr` still take bare names with commas.

## The blocks (strip)

It lies over the chat's lines, as wide as the composer. From the field up:
what Enter does (or what is wrong), the blocks, one line about the argument
at the cursor, the suggestions. What changes size is farthest from the
field, so the blocks do not move while you type.

Tab takes a suggestion. Enter takes it while the command is unfinished or
after the arrows chose one; else it sends. Esc hides the strip until the
text changes. While a word has suggestions, the bottom line says which one
Enter takes; it says what is wrong only when nothing matches. Several
characters are counted there ("3 characters: 5 to 8 dice"). A click on a block selects its text and shows every choice
for it. A click on a faint one adds it.

Each kind of argument has a muted tint turned from the theme's primary
colour, always with its caption. Red means wrong and nothing else.

Edge after the roll (Second Chance, Push the Limit) is not typed: it is in
the card's bottom row, beside the rule. Where both do not fit, one "Spend
Edge" button opens them.
