# Handing work to models

Which model does which work, how a change is reviewed, and when a builder stops. The other parts have their own home:

- the steps of a run, from the ask to the merge: the `orchestrate` skill (`.claude/skills/orchestrate/SKILL.md`);
- the task card: the `brief` skill (`.claude/skills/brief/SKILL.md`);
- how work lands, and what waits for the owner: [branches.md](branches.md).

## Who does what

A model is named by its family, never with a version: `opus` always means the newest Opus (owner, 2026-12-31). Commits and code name no model at all (AGENTS.md).

| Tier | Model | Give it | Don't give it |
|---|---|---|---|
| **Small** | `haiku` | Reading and summarising; collecting todos; checking links and paths; a docs row; regenerating generated docs; running the checks and reporting | Anything with a choice to make |
| **Medium** | `opus` | A change that follows a recipe ([recipes.md](recipes.md)) or has a brief; splitting a file; tests; a bug with a failing test; a review | Work whose design isn't settled |
| **Large** | `opus`, in a chat of its own | Writing a brief; a new algorithm, pipeline stage or crate; a refactor across crates; a change to a file format; a bug with no way to reproduce it yet; the monthly research recheck | Routine work a recipe covers |
| **Top** | The newest model above Opus, when the owner starts the chat on it | An audit of the whole codebase; a decision that changes the architecture; briefs for many items at once; the hardest algorithm and speed problems | Anything a lower tier can do from a brief |

Medium and large are the same model. The tier says how much is still to be decided: medium builds what is settled, large settles it first. Each item in [ROADMAP.md](ROADMAP.md) carries its tier and whether it is ready.

## The review

Every task gets one, and it comes next: before CI and before new work ([branches.md](branches.md), rule 3). Only a small-tier task with nothing to choose (a docs row, a generated file, a link) goes in on its checks alone: its pull request opens ready.

The reviewer is a fresh agent or chat that built none of it. It gets the card, or the owner's words, and the pull request; never the builder's reasoning.

1. **Say what "done" means, before opening the diff:** for each thing asked, the case that would show it.
2. **Try to break it.**
   - Run the case. Then the same thing through the other callers and sibling paths.
   - Is it a special case where the general fix was needed?
   - Does it hold on Windows and macOS: paths, line endings, a file another program has open, names that differ only in capitals?
   - Did it add a problem: a new panic, a cap too small for real photos, something that changed for another caller, a guard count that rose?
   - Does its test fail on the old code? Check out the commit before and run it.
3. **Look at how it is built.**
   - A second copy of something that exists: search for the shape, not the name. Then use the part, or extend it.
   - The right layer ([codestyle.md](codestyle.md) §1), so that every front end reaches it.
   - A growing list as data, not an `if` chain. Each fact, text and number in one place.
   - One state object per feature, listeners attached in one place, nothing left running when the view closes.
   - Could it be smaller (codestyle §10)?
4. **Write the result into the pull request,** under "How it was checked": each thing passed or failed, with its case. A UI change shows a before and after screenshot (Xvfb, [recipes.md](recipes.md)). The reviewer changes no code but a failing test that proves a hole.

What failed goes back to a builder once, and is reviewed again. There is no third round. If the change still makes `develop` better, what is left becomes a row in [GAPS.md](GAPS.md) and the review counts as passed. If not, the pull request stays a draft and waits for the owner, with the question's number in its title ("Q12: …").

**A card that says `owner reads`,** in full auto: a second fresh reviewer looks only at what happens to people's photos, edits and settings when a step fails half-way, a file can't be read, or two programs write at once.

## When to stop and hand up

A builder stops, writes down the question (in the card, or as a row in [GAPS.md](GAPS.md)) and leaves the tree clean when:

- the card doesn't say which of two ways to go;
- a check fails and two tries don't fix it;
- the change would rename a public item, a setting, a command, an element id or a file format;
- the change spreads to files the card doesn't list;
- a file would pass the size budget.

A wrong guess costs more than the question.

## An audit

How an audit runs, the brief a slice gets, the plan and the findings to fix: [audits/README.md](audits/README.md).

## Spending fewer tokens

- **One task, one session.** Start a new session (or `/clear`) for the next task. A long session re-reads everything it has seen, and compacting is itself a large request.
- **Hand off through the repo, not the chat:** WHATS-NEXT.md, the card, the pull request and the commit message carry what the next session needs.
- **Let small models read.** Send a subagent to read long files, logs or docs and report the few lines that matter. Its reading stays out of the main context.
- **Search before reading:** grep for the name, then read the part of the file around it.
- **Don't switch model mid-task:** each model has its own cache, so a switch re-reads the conversation at full price.
- **Keep AGENTS.md short.** It is read every session. Detail belongs in the doc it links to, or in `.claude/rules/`, where it loads with the files it is about.

## Setting it up in Claude Code

From the Claude Code docs (2026-12); check them, since this changes.

- The session's model: `/model opus`.
- A subagent's model: the `model` given when it is started, else `model:` in its definition (`.claude/agents/NAME.md`), else the `CLAUDE_CODE_SUBAGENT_MODEL` environment variable, else the session's model. Without one of these, subagents run on the session's model.
- The built-in Explore agent uses the session's model, not a small one.
- A subagent in a worktree starts with the main folder's CLAUDE.md, but the worktree's own `.claude/rules/` don't load as it opens files: its brief names the one to read.
- A scheduled task has its own model, chosen where it is made.
- `/usage` shows what is left and what used it.
