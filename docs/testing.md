# Testing

There are two layers:

1. **`cargo test --workspace`**: everything that runs in one process, with
   no Docker and no internet. CI runs it on every push. Online campaigns
   are tested end to end in it: an authority server on a local port and
   real WebSocket connections.
2. **`scripts/perf.sh`**: the performance suite. Release builds, timings
   of the main operations, budgets and a comparison with the previous
   run. The GitHub workflow "Performance" runs it every night
   ([Performance tests](#performance-tests)).

## In-process tests

Run everything:

    cargo test --workspace

The suites added for robustness, by crate:

| Where | What it checks |
|---|---|
| `chummer-sync/tests/chaos.rs` | Randomised: 2-3 players and one authority. The network delays, reorders, duplicates and loses messages. Players edit offline and restart. The GM edits and reverts. The authority restarts, cleanly or by crashing back to its last save. At the end all copies must have the authority's version and hash. Every command must have run exactly once (karma equals the start plus the accepted amounts) or have been reported as refused. Each message goes through the wire encoding. |
| `chummer-sync/tests/rolls.rs` | Dice rolls: a player's roll reaches the authority once (resent before its answer: logged once); dice that do not fit their pool, or a roll for someone else's character, are answered and dropped; private rolls reach only the GM, and a roll names the GM's request it answers; the GM's rolls reach players only when open; "players see each other's rolls"; the roll log is bounded and survives saves; journaled rolls come back after a crash. |
| `chummer-sync/tests/invites.rs` | Per-player invites at the authority: the first device claims an invite and the same link on another device is refused; a re-issued link refuses the old key and moves the characters to the new device; revoke cuts one member and leaves the others; unclaimed invites expire; invites and retired devices survive a save. |
| `chummer-sync/tests/server.rs` | The authority server end to end over real WebSockets: the GM's device claims the server with its setup key (a wrong key and a non-admin are refused) and makes a campaign; the GM's app joins as GM, uploads characters and makes invites; a player joins with her link (the same link on another device is refused as claimed) and sees only her character; live edits both ways; the chat (a private line reaches only the GM; a free dice roll); a roll request reaches only the player asked and her answer reaches the GM; the full history, and a player taking her own character back to an older version (as a new version; another player may not); revoking hangs up on the player; after a restart everything is there and the same device gets back in. A client of another protocol version is refused with a message saying whose app is older. |
| `chummer-sync/tests/regressions.rs` | Among others: every change a server acknowledged comes back after a crash (its journal), and is in the history. |
| `chummer-net` (unit) | Device keys (signatures, text and binary forms), server addresses and invite links, the hello signature, version refusals. |
| `chummer-core/src/dice_expr.rs`, `roll_targets.rs` (unit) | Free rolls in dice notation (`3d6 + 34`, `4d6kh3`, bad input, faked dice); what a character can be asked to roll. |
| `chummer-core/src/chat_command.rs` (unit), `chummer-gui` `gm_screen/command.rs` (unit) | Chat commands: arguments in any order, names with spaces, dice against pools, the old names, errors on their argument, suggestions; the rolls they make. |
| `chummer-core/tests/chumrs.rs` | Every fixture `.chum5` (and the `.chum5lz` from Chummer) → `.chumrs` → `.chum5`/`.chum5lz` keeps the same `state_hash`, mugshots byte for byte; history and guide state survive; damaged files, hash mismatches and newer schema versions fail with a clear message; campaigns use the container. |
| `chummer-core/tests/fuzz_*.rs`, `prop_commands.rs`, `roundtrip_saves.rs` | Mutated `.chum5`, `.chum5lz`, `.chumrs`, campaign and settings files never panic; forged `.chumrs` manifests, ZIP bombs and archives with thousands of entries are refused within their limits. All fixtures save and load to the same state. Random command sequences are deterministic and survive postcard and JSON round trips. Undo and redo restore the exact state. |
| `chummer-cli/tests/cli_robustness.rs` | The CLI on missing, empty, binary, deep, non-UTF-8 and odd inputs: an error and no panic. |
| `chummer-gui/src/ui_tests.rs` | Headless egui: opens every character fixture in the Workspace layout and draws every section for a few frames. Also the command palette, catalog add, undo/redo, and the GM's Players & invites panel (new invite, new link, revoke, new campaign key through its buttons); the catalog for qualities, powers, complex forms, spells, programs, martial arts and critter powers, the summon card, Change Priority Selection, the priority grid on the Attributes page and by keyboard, and the contact Sort menu. |

Tuning knobs (environment variables):

| Variable | Effect |
|---|---|
| `CHUMMER_CHAOS_SEEDS=n` | Runs n seeds per chaos test (the default is 1-2). |
| `CHUMMER_CHAOS_SEED=s` | Runs only seed s, to reproduce a failure. A failure prints its seed. |
| `CHUMMER_CHAOS_LOG=file` | On failure, writes the whole step log of the run to `file`. |
| `CHUMMER_FUZZ_ITERS=n` | Multiplies the fuzz rounds by n. `CHUMMER_FUZZ_SEED` sets the base seed. Failing inputs go to `/tmp/chummer-rs-fuzz-failures/`. |
| `CHUMMER_UI_FULL=1` | Runs the whole GUI matrix (every fixture × section × size). |

Tests marked `#[ignore = "BUG: ..."]` reproduce known bugs that are not
fixed yet (there are none at the moment; the remaining ignored tests are
timing benchmarks, and `perf_frames`, the performance suite's GUI part).
Run them with `cargo test -- --ignored`.

## Performance tests

    scripts/perf.sh --quick          # a quick check: 3 samples, short backlogs
    scripts/perf.sh                  # the full suite, as the workflow runs it
    scripts/perf.sh --only core,sync # a subset: core, sync, gui, or name prefixes

The script builds in release (the shipped profile), then runs two parts:

- `chummer-bench run` (`crates/chummer-bench`): the engine, character
  files, commands, saves, print and online sync, on Serpent (the most
  items) and Ghile Mear (the biggest file, mostly mugshots), and a large
  synthetic character. Engine start
  and peak memory are measured in a fresh child process.
- `cargo test --release -p chummer-gui perf_frames -- --ignored`
  (`chummer-gui/src/ui_tests/perf.rs`): headless frame times, as the
  other UI tests. No window opens.

The quick run takes about a minute after the build (the release build of
the GUI tests takes 5-10 minutes the first time). It uses `nice -n 19`
and 4 cargo jobs (`PERF_NICE`, `PERF_JOBS`). Settings and saved files go
to `target/perf/work`, not to your own folders. The results are in
`target/perf/`: `core.json` and `gui.json` from the two parts, and
`results.json`, which merges them and adds the check.

| Group | What is timed |
|---|---|
| `core.engine` | `Engine::load` in a fresh process; the first sheet after it |
| `core.load`, `core.compute` | loading a `.chum5` and a `.chumrs`; a full compute (`Engine::sheet`) |
| `core.command` | `SetField`, `AddItem` (a Medkit), `RaiseAttribute`, `RaiseSkill` and undo, on a fresh session each sample |
| `core.save` | the phases of `save_timing.rs` (clone, stamp, `to_document`, XML text, write, `.chum5lz`, `.chumrs` bytes) and whole saves to `.chum5` and `.chumrs`, written to a tmpfs (`/dev/shm`) so the disk's sync latency does not count; `disk_chum5` is one save to the disk, for the trend |
| `core.print` | the print XML; the default sheet through `xsltproc` (skipped with a note if there is none) |
| `core.memory` | peak RSS (VmHWM, Linux only) of a process with the engine and the 10 biggest fixtures |
| `sync.state_hash`, `sync.snapshot`, `sync.restore` | what the authority does per change and per resync |
| `sync.replica`, `sync.authority` | a player's edit, its submit and ack; a GM edit at the authority |
| `sync.catchup` | a replica that comes back after 200 changes (replayed, per change) and after 500 (beyond the log window, so a snapshot) |
| `sync.mail` | sealing and opening 20 offline edits, and a snapshot push |
| `gui.frame` | the mean, median and p95 frame of every Workspace page, and the GM screen with six members |
| `gui.switch` | the first frame after going to a page (from a light page, caches built); `first_visits` holds each page's first visit in one record, for the trend |
| `gui.first` | each page's first visit on its own, Play and History included: the first frame of the page on 3 (quick) or 5 fresh opens of the character, after its game data has loaded in the background (`CharacterView::wait_warm`). Play and History are timed from the click on their sidebar entry |
| `gui.catalog` | the gear catalog with a search shown, and the frame that takes a typed search |
| `core.large`, `gui.large` | a large synthetic character: Serpent plus about 400 items bought for free from the game data in a seeded order (`chummer_bench::synth`; built at run time, no file is checked in). Load and compute, `AddItem` and `SetField`; each page's first visit (`gui.large.first`, as `gui.first`); the Workspace Gear, Vehicles and Cyberware tables built cold (`ws_inventory_rows`), the first frame with the table to build, and steady frames. The table budgets fail on the quadratic lookups that commit 4125244 removed |

To see what a slow frame spends its time on, run the GUI part with the
frame tracer: `CHUMMER_TRACE_FRAMES=1 CHUMMER_TRACE_SLOW_MS=5` with
`scripts/perf.sh --quick --only gui` logs every frame over 5 ms with its
spans (`crate::trace::span`) to the test's output.

Each benchmark has a warm-up (at least 100 ms, at most 50 calls) and
then several samples (3 in quick mode). The report gives the median, mean, p95, minimum, maximum and the
median absolute deviation, and keeps the samples.

### Budgets

`perf/budgets.toml` gives each benchmark an absolute budget: the largest
median allowed. A key is a benchmark name or a prefix that ends in `*`;
the longest key that matches wins. A median over its budget fails the
run. A benchmark without a budget gives a warning only. The first
budgets are about 4 times the medians of a quick local run (the file
says which), because GitHub's runners are slower and noisier. Change a
budget only for a reason, and give the reason in the commit message.

### Regression check

`chummer-bench check` compares each median with the previous successful
run on master (the workflow downloads its `perf-results` artifact):

- A change smaller than the benchmark's `min_delta` (in its unit, from
  the budgets file) is noise and is ignored.
- +25 % or more (`warn_pct`): a warning.
- +50 % or more (`fail_pct`): marked "slow". When the next run is also
  +50 % or more, it fails.
- While a benchmark is flagged, the next run is compared with the
  baseline from before the slowdown, not with the slow run. So a lasting
  slowdown cannot become the new normal by itself, and a single slow run
  (a noisy runner) only warns.

A failed run is not used as a baseline. To accept a slowdown on purpose,
run the workflow by hand with `baseline: reset`; that run is then the
baseline. Locally, `--previous target/perf/results.json` (copied
somewhere first) compares with an earlier run.

### The workflow

`.github/workflows/perf.yml` runs every night at 03:23 UTC and by hand
(Actions → Performance → Run workflow, with a subset and the baseline
choice). It never runs twice at the same time. It does not run on
pushes, so the normal CI stays as fast as before.

The job summary has a table: each benchmark's median, p95, budget, the
baseline (the previous median, or the one from before a slowdown that
is still flagged), the change in percent, the trend over the last five
successful runs (oldest first, this run in bold), and the status
(passed, warning, slow, failed, new or skipped). Failures are listed
above the table, notes on what a benchmark measures below it. The JSON
files are kept as the artifact `perf-results` for 90 days; they are the
history.

On the first run there is no previous artifact. The summary says so,
only the budgets are checked, and that run becomes the baseline.

## End-to-end tests in Docker

The Docker suite of the relay era (`tests/e2e/`, the relay and mailbox
under network faults) was retired with the relay. The authority server
is tested in process (`chummer-sync/tests/server.rs`, the GUI tests
`gm_puts_a_campaign_online_and_invites` and
`gm_chat_with_a_player_and_a_roll_request`); its image is built and
started by the release workflow, and `scripts/try-online.sh` runs a
server, a GM app and a player app on one machine for trying it by hand.
