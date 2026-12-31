# Notes for AI coding agents (Claude Code, Codex, …)

Ambrotype is a free, open-source Lightroom alternative in Rust. Start with [docs/WHATS-NEXT.md](docs/WHATS-NEXT.md) (the running short list) and [docs/ROADMAP.md](docs/ROADMAP.md) (everything planned, in order), then [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Before changing code, read [docs/codestyle.md](docs/codestyle.md): where each part of a feature goes, the lists a feature is added to, and the checks that hold the rules. [docs/README.md](docs/README.md) says which doc holds what; [docs/delegation.md](docs/delegation.md) which tier of model does which work and how a task is handed over.

## Layout
- `crates/amb-presets`: Lightroom XMP/preset reader and the tag registry (`data/tags.json`).
- `crates/amb-engine`: the raw pipeline.
- `crates/amb-lens` (lens profiles: lensfun and `.lcp`), `crates/amb-color` (Temperature/Tint, colour spaces, ICC) and `crates/amb-testkit` (synthetic test photos, the Lightroom measuring kit).
- `crates/amb-ai`: local AI models for the Subject, Background and People masks: a list of freely licensed models to install (`data/models.json`), the user's choice per task, and their own ONNX models; run with `tract`, or on the GPU with our own kernels (`amb-gpu`'s `nn`).
- `crates/amb-gpu`: the pipeline's stages as wgpu compute shaders, for the editor's preview; each checked against its CPU stage ([docs/design/gpu.md](docs/design/gpu.md)).
- `crates/amb-protocol`: undoable edit commands. **Every edit from the GUI, CLI or an AI goes through these commands.**
- `crates/amb-export`: file writing.
- `crates/amb-library`: library operations on folders and sidecars (import, collections).
- `crates/amb-ops`: operations that render photos (convert raws, edit replay, merges, objects, bursts, dust, negatives); uses `amb-library`.
- `crates/amb-gui`: Tauri 2 editor. Its UI is plain HTML/CSS/JS in `crates/amb-gui/ui/` (no npm, no build step), the scripts in folders by part: `core/`, `looks/`, `develop/`, `tools/`, `library/`, `collage/`, `dialogs/`, `help/`.
- `crates/amb-cli`: the `amb` tool.
- `crates/amb-plugin` (the sandboxed plugin host) and `crates/amb-plugin-sdk` (what plugins are written with); example and built-in plugins in `plugins/` (rebuild a changed one with `amb plugin build plugins/<id>` and commit its `plugin.wasm`). Guide: [docs/ai/plugins.md](docs/ai/plugins.md).
- `tools/`: `sync-hub.py` (copy the hub repo in) and `lightroom-kit/` (test raws, session folders and our Lightroom Classic plug-in for a Lightroom trial, [docs/lightroom-trial-plan.md](docs/lightroom-trial-plan.md); test the plug-in with `lua5.1 tools/lightroom-kit/test-plugin.lua`).
- Built-in layouts, themes and starter presets live in the hub repo (`Ambrotypehq/ambrotype-hub`); `crates/amb-gui/data/hub/` is a copy. Change them there, then run `tools/sync-hub.py <hub checkout>`.
- Design notes in `docs/design/`, known gaps in `docs/GAPS.md`.

## Common changes
[docs/recipes.md](docs/recipes.md) lists, step by step, what adding a setting, a toolbar button, a CLI or protocol command, or a hub item kind touches. **Done means the commands the request names work as written: run them.**

## Proof, not "done"
- Before proposing a feature or a change of direction, check [docs/decisions.md](docs/decisions.md): don't bring back a rejected idea. Only the owner adds decisions there; suggest one in your report. A trap that cost a round of fixes, and that no test can catch, you add yourself under "Traps and lessons".
- A bug: find the cause before changing anything. The fix comes with a test that fails on the old code and passes on the new.
- Never change or delete a test just to make it pass. A test failing outside what you changed: stop and say so; don't fix it in passing (one that fails only now and then: [docs/branches.md](docs/branches.md), rule 7).
- Report which checks ran and what they gave (read a check's last line, not only its exit code), what you couldn't check, and when a bug didn't reproduce.
- Several agents in one folder: stage files by name, never `git add -A`; never `git stash` (it takes their work too).

Keeping it lean: [docs/codestyle.md](docs/codestyle.md) has the size budget and the standing rules. Before the first edit of Rust read [.claude/rules/rust.md](.claude/rules/rust.md), of the editor's UI [.claude/rules/ui.md](.claude/rules/ui.md). A test (`crates/amb-cli/tests/code_size.rs`) fails when a file passes the budget: split it along its sections ([docs/splitting.md](docs/splitting.md)) rather than raising the limit. `python3 tools/code-metrics.py` measures.

## Before you commit
**Where work lands** ([docs/branches.md](docs/branches.md), which wins over a tool's default):
- **Start from `develop`,** before the first change: `git fetch origin develop && git switch -C <your branch> origin/develop`. One task, one branch, one pull request into `develop`, a draft until its review has passed (only then CI runs); no need to ask for it.
- **Never push to `develop` or `main`.** Work is merged into `develop` when CI is green on every system and someone who didn't build it has reviewed it. `main` takes finished releases only, and only the owner merges into it.
- **Reviews come before new work:** look at the open pull requests first.
- **Two modes:** engaged (the default: the owner sees the plan and accepts each task) and full auto (the owner says so; questions are parked, never waited for).

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
- Added a guide under `docs/ai/`? List it in `crates/amb-protocol/src/guides.rs`, so `amb docs`, the MCP server and the editor have it (a test checks).
- Changed `amb`'s help text? Regenerate the man page with `cargo run -p amb-cli -- man > docs/man/amb.1` (a test checks it).
- Changed a tag's range, default or description? Regenerate the AI settings reference with `cargo run -p amb-cli -- settings reference > docs/ai/settings-reference.md` and the core card with `cargo run -p amb-cli -- ref > docs/ai/core.md` (tests check both are current).
- GUI changes: run the editor (`cargo run --release -p amb-gui -- photo.nef`) and try the change by hand. Without a screen (a cloud session), use Xvfb: [docs/recipes.md](docs/recipes.md).
- UI tests: scripts in `crates/amb-gui/tests/ui/` drive the editor itself (`ambrotype --ui-test SCRIPT.js photo.dng`; CI runs them on Linux with `tools/ui-tests.sh`). Add a step there for a UI fix, so the bug can't come back.
- Claude Code cloud sessions install the editor's system libraries (GTK, WebKit) when they start: `.claude/hooks/session-start.sh`.
- Running several agents at once: each works in its own worktree with its own target dir, and **only one cargo command runs at a time** on the machine. Several builds at once run out of memory and time out (a cloud session has 4 cores, 15 GB). Wrap every cargo call, and any run of a built binary, in one shared lock:
  `export CARGO_TARGET_DIR=$HOME/amb-target-<worktree> CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0; flock $HOME/amb-target.lock cargo test -p amb-ops` (the last two keep a target dir near 10 GB, so three fit the disk). Never share a target dir between worktrees: cargo hashes the workspace's crates without their path, so one branch's build picks up another's crates.

## Conventions
- Settings and panels are generated from the registry; don't hard-code ranges or labels in the UI.
- Tabs, modes, views, tools and dialogs: [docs/design/tabs.md](docs/design/tabs.md) says which a feature is. Prefer the smaller kind; a new tab needs a row there.
- The app teaches by showing: a new feature should be easy to stumble on where people already look (search, the features list, a tip, a button in the How to), not only in docs.
- AI-free mode is a promise: with it on, no AI model makes or changes a photo's pixels, and nothing in an exported file marks it as AI. That purpose decides every case. Any AI feature (a model load or run, an engine hook, a setting, a mask or spot kind that needs a model) passes the switch; see [docs/design/ai-free.md](docs/design/ai-free.md) for the gates and the rules.
- Models that imitate Lightroom are "ours, not Adobe's": black-box measurement only, never Adobe code or data files (see `docs/legal.md`).
- Match the surrounding code's style and comment density. Keep docs in plain, short sentences, and update `docs/WHATS-NEXT.md` (move what you finished to "Recently done"; in a run of several tasks the lead does that), `docs/ROADMAP.md`, `docs/GAPS.md` and `docs/ARCHITECTURE.md` when you change what exists. A feature people use goes in `docs/FEATURES.md` too, as what they'd want, where it is, and its `amb` command.
- Commit messages: a `area: summary` first line, then why. Don't put AI model names in commits or code. A co-author line says `Co-Authored-By: Claude <noreply@anthropic.com>`, never the model or its version; this rule wins over a tool's default attribution, and a brief to another agent repeats it.
- Licence: the project is GPL-3.0-or-later (the plugin SDK is MIT OR Apache-2.0). New source files start with an SPDX line (`// SPDX-License-Identifier: GPL-3.0-or-later`). Code ported from another project needs a compatible licence and a credit in the file and in `NOTICE`.
- Large raw files, Lightroom renders and preset collections are never committed.
