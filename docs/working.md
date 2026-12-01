# Working on the code

## Commands

Run them from the repository root in a POSIX shell (on Windows: Git Bash).

- `cargo test` — the Rust tests alone; quick, use it while working.
- `node --test scripts/check-settings.mjs` — the tests of the settings and welcome windows alone, in
  headless Chrome.
- `sh scripts/check.sh` — every automated check, then the checklist. Run it before you say you
  are done.
- `sh scripts/checklist.sh` — the checklist alone. What a script can check fails the run. The
  rest it asks, only for what the change touched: answer each question in your final reply,
  one line each, and say plainly what you could not do or see.
- `cargo test --test golden` — `src/capsule` against the record; `-- --stage 1` or
  `-- page/carrying` for some of it.
- `cargo test --test capsule` — `src/capsule` where the record does not reach.
- `python scripts/shots-diff.py <folder>` — the stand's pictures of the record's scenes against the
  record's, the pairs in `target/pairs`.
- `cargo run --example stand -- --shots <folder>` — those scenes drawn by the capsule, for the
  line above and the only pictures of the capsule; `-- --measures` holds the sizes of texts to the
  record's. With `--release`,
  `-- --frames` times a frame of everything at once and `-- --idle` tells the private memory.
- `cargo run --example stand -- --window` — the capsule's real window with a recorded scene at the
  left edge for 60 s (`--seconds N`), for a finger, a pen and a mouse; what it asks for is only
  written down, the click sounds.
- `cargo run --example stand -- --probe` — ten checks of that window with an injected finger and
  pen, two more with an injected mouse and wheel, and the times of its frames (built with
  `--release` for those). It waits until nobody has used the machine for 120 s, stops at
  the first real input, presses only over its own windows, and takes under 20 s; run it in the
  background.
- `node scripts/shot.mjs` — pictures of the settings and welcome windows in `target/shots`, no
  Windows calls.
- `sh scripts/preview.sh` — build and start on a throwaway data folder (a first run). It is a
  release build, heavy on memory: once, at the end, not after every small change.
- `powershell -File scripts/windows-of.ps1` — the running panel's windows, their styles, and
  whether the taskbar shows a button for it (should be none).

`scripts/make-release.sh` and `scripts/publish-sync.sh` build and publish a release. The owner
runs them on their machine, with the project's update key. Do not run them.

## Recipes

Step-by-step recipes are skills in `.agents/skills`, one folder each with its SKILL.md
(Claude Code reads the pointers in `.claude/skills`): adding a ready-made Windows action,
adding a built-in icon, running the checks, starting a preview.

`tapka-setup` is of another kind: it is for an agent on a user's machine, not for work on the code.
It installs Tapka and adds the user's programs as keys and meters; `docs/install.txt` hands it to
the agent and names its files by the release tag, so a new file of the skill goes into that list
too. It names no other program and no path of the owner's machine, like the code.

## What holds everywhere

- No paths, package names or names of other products in the code. Users add those themselves.
- Code and comments in English. Interface texts in both `ru` and `en`.
- A comment says why, where the code would otherwise be "fixed" back into a bug. What a line
  does is not a comment.
- When a change adds a command, an event, a file or a settings field, or changes what leads to
  what, `docs/map.md` changes with it. When it finds a new way to break something,
  `docs/traps.md` gets a line.
