# Orchestrating lanes

Status (2026-12-10): how the lead runs a round of work on the Chromium tree in parallel lanes, with the rules rounds
1 to 4 taught. The commands and checks are [AGENTS.md](../AGENTS.md)'s.

## Roles

- **The lead** scopes each lane (one area, from the roadmap or the 0.6.6 index), makes the integration branch and the
  lane worktrees, answers product questions, keeps the integration notes, gives the go for the build, and pushes.
- **A lane** writes one area's code, tests, decision rows and report in its own worktree. It never builds the engine
  or runs a browser.
- **The integrator** merges the lanes and folds their duplicates (phase A), then builds once and checks with real
  input (phase B).
- **A tester**, when the lead sets one up, owns the build tree and the display while it checks; nobody else builds or
  runs a browser then.

The owner's user-level `lane-batch` workflow automates the same steps (scope, implement, reviews, refix, integrate);
give it AGENTS.md as the rules and its checks as the test commands.

## A round

1. The lead makes `integ/round<N>` from the last integrated round and a worktree per lane on it:
   `git worktree add .local/wire/<lane> -b lane/<lane> integ/round<N-1>`. Lanes start from the integration branch, not
   from an older `chromium`, so they build on what the last round made (one Menu surface, one toast, one sheet, one
   popover, one pane) instead of writing a second copy.
2. The lanes write in parallel and report.
3. The integrator merges them (phase A), reports, and waits for the lead's go.
4. The integrator fast-forwards `chromium`, builds and checks (phase B). What fails goes to a `polish` lane of the next
   round, merged last.

The lead's integration notes (local, not committed) rule where reports disagree: merge order, which of two copies
stays, the folds each merge owes.

## Every lane

- Read AGENTS.md and the earlier rounds' reports for your area; load `caveman-code`. Reuse what exists.
- Look: the design repo; where it is silent, 0.6.6 ([port-from-066.md](port-from-066.md)); where 0.6.6 had nothing,
  the shell's kit (the φ scale in `shell/src/core/tokens.ts`, lucide icons through `browser/icons.tsx`, the one popover,
  the springs).
- No engine build, no browser run, no network. Read Chromium's headers in the build tree
  (`.local/engine/helium-linux/build/src`, read-only, our patches applied); check a new patch with `patch --dry-run -p1`
  on scratch copies of the files it touches. Name what you are least sure compiles.
- Cargo only through `~/Dev/wubble/.local/bin/cargo.sh`, with `CARGO_TARGET_DIR=$PWD/target` (a shared target dir runs
  another lane's test binaries), one invocation at a time. No `unsafe` (Chromium's Rust build forbids it). If
  `shell/node_modules` is missing, symlink the real tree's; never commit it.
- Merge-friendly: new code in new files; in shared tables (`action.rs`, `reduce.rs`, `surface.rs`, `store.cc`'s
  `kEffects`, `host_view.cc`'s `kShellActions`, `BUILD.gn`, `settings.tsx`, `command.tsx`) append self-contained blocks;
  never reformat, move or rename shared code. Every new core file gets its line in `engine/src/wubble/BUILD.gn`. A new
  field on a shared `Action` variant takes a serde default.
- A new patch goes at the end of `engine/patches/series` (above the Windows-only block), with its target if it has
  one; never change a patch already in `series`: add one after it.
- Test pages and fixture servers go in `scripts/fixtures/`, never `site/` (the public website).
- Shell actions are allowlisted (`kShellActions`); an action carrying a URL goes through `kOpenable`. Nothing phones
  home by default.
- Commit as you go: small commits, one change each, `area: what it does`, each leaving the checks green; decision rows in
  `docs/decisions.md` in their own commit; never attribution lines or session links. Don't push, merge or rebase.
- Checks before the last commit: AGENTS.md's (test, fmt, clippy, tsc).

## The lane's report

Its final message, in this order:
1. Files changed or added, one line each.
2. New actions, effects, surfaces and settings; the shell allowlist's additions.
3. Chromium APIs used (header paths) and each patch with why; what it is least sure compiles; anything that forces a
   long rebuild (a mojom or web-preferences change rebuilds content and Blink for hours).
4. Test counts and the checks run.
5. Decision rows and third-party credits (the integrator adds the `THIRD_PARTY_NOTICES.md` rows).
6. A `scripts/shot.py` test plan per feature: the fixture pages, the steps with real input (`pointer`, `nudge`,
   `button`, `wheel`, `key`), and what each shot must show.

## The integrator

Its own worktree (`.local/wire/integ<N>`, branch `integ/round<N>`), the same cargo rules as a lane.

### Phase A: merge, no build

- `git merge --no-ff lane/<lane>`, one at a time, in the lead's order: a lane that owns a shared table (as win-build
  owned `apply.py`'s targets) or that another lane builds on goes first.
- Resolve conflicts keeping both lanes' intent. `series` keeps every line, each lane's new patches at the end in merge
  order; already applied lines never move.
- Fold the duplicates into one each, in small commits apart from the merge commit. Rounds 3 and 4 folded: one Toast
  type, one Menu surface with the union of variants, one `StopAgents`, one input guard (`useArmed`), one Space-naming
  rule, one settings `spaces` list, one Reload effect row, one autofill products table, one window seam (`frame.h`), one
  restart-to-update check. A test that counts a table's rows derives the count from the table.
- After each merge: test, fmt, clippy and tsc pass before the next merge.
- After the last: fixtures out of `site/`; each lane's decision rows once, none contradicting another (a row a later one
  supersedes says so); the credits; the roadmaps ticked with the merge commit's hash. Then a phase-A report to the lead
  (commits, conflicts and how they were resolved, folds, what could not be folded) and wait for the go.

### Phase B: one build, real input

- With the real tree clean, fast-forward `chromium` to the integration branch; `engine/apply.py`, then
  `engine/build-linux.sh` in the background under `timeout` (hours when a patch rebuilds Blink), nothing else heavy
  meanwhile. A branding change rebrands once on the next apply (`brand.py`'s stamp hashes itself).
- Fix compile and link errors small, by area (`//wubble: fix <file> to build`). A patch already applied that needs a fix
  gets a new patch after it (`apply.py` stamps patches by name and hash).
- A smoke shot of the plain window first; then each lane's test plan with real input, shots under
  `.local/integ/shots/r<N>-*`, every PNG looked at. Report pass or fail with the shot paths; failures go to the next
  round's polish lane.
- Linux only here: keep `apply.py --check` clean on the Linux tree; the Windows reviewer builds Windows.
- Don't push: the lead does.

## Reviews

The caveman review runs first and shapes the code (declarative, explicit state, no duplication, no single-use helpers);
the adversarial review runs after it and is the one that finds bugs. A security review is queued for anything that
writes the user's files, handles credentials or widens what an agent reaches. Findings never wait on a measurement.

## Rules learned

- **One owner per fact across lanes.** What Chromium knows (registrable site, URL resolution) the host hands the store as
  an `impl Fn` or a fact; the store has one URL reader (`url.rs`). A C++ copy of a shell token lives once, in
  `//wubble/skin.h`, citing `tokens.ts`.
- **Small hook headers.** A hook that Chromium files include gets a small header of its own area (`sheet_hooks.h`,
  `prompt_hooks.h`, `picker_hooks.h`), not the heavy `hooks.h`.
- **Two lanes, one action.** When two lanes add the same action with different meanings, the lead keeps one, records
  it as a decision row, and the other lane's callers dispatch it.
- **Real input.** DevTools' synthetic mouse never reproduces a hover loop; every hover, drag and click plan uses
  shot.py's seat steps.
- **A scratch HOME** for any run that turns on Settings > Agents (MCP): it writes the agent apps' config files.
- **Re-run after a merge.** A lane's test count from before the per-worktree target dirs may be another lane's binary.
- **Look inside a long step** (its last actions, commits, processes, load) instead of relaying "still running". A lane
  that finishes with no commits has failed: relaunch it.
- **The machine.** Builds and runs go through `cargo.sh` and `run.sh` (one memory slice, one heavy job at a time: the
  engine build and cargo share one lock); nothing large in `/tmp` (it is RAM); never a browser window on the desktop;
  no `pgrep -f` wait loops; never rewrite a running script in place (write a new file and `mv` it over).
