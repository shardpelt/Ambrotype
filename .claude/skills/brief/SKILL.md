---
name: brief
description: Turn a rough ask into a task card that an agent or a new chat can build without questions. Use when the user says "brief" or "write a card", or describes a feature or fix they want handed to another session.
---

# Brief

Your output is one brief (or a few cards). You do not build. A good brief makes the build cheap; a vague one makes it expensive twice.

## 1. Pin the ask down

- Write the user's request down verbatim. It goes into the brief unchanged.
- Name the exact thing: which screen, which part, which command. If their words fit two things, look at the code or the feature first; if both still fit and lead to different work, ask one question. Never brief a guess.
- Say what "good" means as something checkable (a command's output, a test, a number).

## 2. Look, briefly

- Check the repo's rules: AGENTS.md, `docs/codestyle.md`, `docs/README.md` (which doc holds what).
- Find what exists: grep the names, read ~20 lines around each hit. List files by full path.
- Find the nearest finished example of the same kind of change. Name it in the brief as "the example to copy".
- Check for a shared part before designing a new one (a helper, a component, a table). If one exists, the brief says "use X". If two copies exist already, the brief says which becomes the one.
- Send a small model to read anything over ~300 lines and report the few facts you need.

## 3. Decide

Everything a builder could hesitate over is decided here:
- Where each piece goes and what it is called.
- Signatures, command names, data shapes, element ids.
- What must not change.
- Order of steps, and where commits split.
- The smaller option, unless the user asked for the larger.

If you cannot decide something, it is a question for the user, not a line in the brief.

## 4. Write it

```
### ID. Title
Tier: small | medium | large        Risk: low | medium | high
Reader: review | owner reads: what | owner tries: where to click, what should happen
Asked (verbatim): "…"
Why: one or two sentences.
Read first: 2–5 files, by path. The example to copy: path.
Files: every file to change or create, by path.
Design (decided): names, signatures, where things go.
Steps: numbered, exact.
Use: the shared parts and helpers that apply. Don't add: the patterns banned here.
Don't: what must not change (names, formats, behaviour).
Tests: what to add, where.
Docs: which rows or lines, in which files. In a run of several tasks: not WHATS-NEXT.md, CHANGELOG.md or audits/to-fix.md; those lines go in the report.
Checks: exact commands, and what a clean result prints.
Done when: what is true afterwards, checkable.
Stop and report if: a step doesn't match the code; a check fails twice; the change spreads past the files listed.
Report: at most N lines: commit, each check's result, choices the brief didn't make, what looked wrong but was left.
Commit: `area: summary`, no model named.
```

**Reader** says who looks at it besides the reviewer:
- `review`: nobody else. Most tasks.
- `owner reads`: it moves, deletes or overwrites people's files, writes sidecars, or changes a file format. Name the functions to read, not the whole diff.
- `owner tries`: it changes what people see or do in the editor. Write the steps.
- How a photo looks is judged by numbers, not by eye: name the check that measures it, and what it must print.

Rules:
- One brief, one outcome, one commit (or a short ordered list).
- **Read first** names the rule file for the code it touches: `.claude/rules/rust.md`, `.claude/rules/ui.md`. They don't load by themselves in a worktree.
- Exact names are grepped before they are written. A wrong name costs more than no name.
- No "decide", "choose", "consider", "as appropriate".
- Tier honestly (`docs/delegation.md`): small = no choices at all; medium = follows a recipe or this brief; large = needs judgement you could not remove.
- Big ask? Split into cards that each land green on their own, in order. Mark which can run in parallel (no shared files).

## 5. Check the brief before handing it over

- Could a model that has never seen this repo finish it? Read it as that model.
- Is every path real? Is every name real?
- Does "Done when" fail today and pass after?
- Does it add a second copy of something that exists?
- Is anything the user said missing?

## 6. Hand over

- The card goes with the work: in the message that starts the agent, or in the design doc a `docs/ROADMAP.md` row links. For a new chat, give the user a prompt to paste that says to start from `develop`.
- Tell the user in three lines: what it will build, what you decided for them, what to say to start it.
