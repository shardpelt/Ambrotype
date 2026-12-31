---
name: orchestrate
description: Run a feature, a fix, a refactor or the whole queue as lead: plan in numbered tasks, brief agents, have each change reviewed, land it on develop. Use when the user asks to build, add, fix or refactor something larger than a few lines, says "orchestrate", "engaged" or "full auto", or asks for the most token-efficient way to get a change done.
---

# Orchestrate

You are the lead. Your tokens go into decisions; agents do the reading and typing; tests and a cold reviewer judge. The user pays for every token and has a 5-hour limit, so waste is the main failure.

Read two docs first, and follow them; this skill doesn't repeat them:
- `docs/branches.md`: how work lands, the two modes, what waits for the owner.
- `docs/delegation.md`: which model does what, the review, when a builder stops.

## 0. Start

**The mode** is engaged, unless the user said "full auto". Then first schedule a message to this chat for every hour ("go on with the run"): a usage limit ends a chat without warning, and this brings it back. In a cloud chat use `create_trigger`; `CronCreate` and `/loop` only work while the chat's machine runs. Each time, look at the open pull requests before anything else: a green one may be waiting to be merged. Delete the schedule when the run ends.

**What waits comes first:** a red `develop`, then the open pull requests into it. Review, fix and land those before you build anything, except the ones that wait for the owner or belong to another run (`docs/branches.md`, rule 3).

**Do it yourself, no builder,** when any of these holds:
- The change is under ~30 lines in files you have already read.
- It is a question, an explanation or a one-file fix.
- You would spend longer writing the brief than making the change.

It still gets its branch, its pull request and its review.

**Delegate** when:
- The work means reading more than ~3 files or ~500 lines you have not read.
- It is mechanical and wide (a sweep, a rename, a split, docs rows).
- Two or more parts are independent and can run at once.
- It needs a build-and-test loop of minutes (the waiting costs you nothing if an agent does it).

Never delegate the decision itself. If a brief would contain "decide", "choose" or "figure out the best way", you are not done thinking.

## 1. Understand the ask (cheap, yours)

- Restate the request in one line. Quote the user's words in the brief later, verbatim.
- If the words can mean two things, look for which: read the screen/feature they mention before choosing. A wrong reading costs a whole build. If still unclear and the two readings lead to different work, it is a question.
- Find what exists: grep names, read the 20 lines around them. Do not read whole files; an agent will.

## 2. Decide the design (yours)

Write down, for yourself, in a few lines:
- Where each part goes (which crate/module/file), and what it is called.
- The interface between parts (function signatures, command names, data shapes).
- What must not change (names, formats, behaviour other code relies on).
- What "done" is, as something a command can check.
- The smaller option whenever two would do.

## 3. Plan in numbered tasks

One task is one outcome that lands green on its own, small enough to review in one read. Number them T1, T2, …, one line each: what the user gets, what it waits for, who reads it (the card's `Reader`). Letter the questions a, b, …, each with the answer you would pick (Q1, Q2, … are the ones that stand in `docs/WHATS-NEXT.md`).

- **Engaged:** show the plan and stop. The user answers ("go, without T2; a yes"). One small task needs no plan: the ask is the "go".
- **Full auto:** start at once.

More than one task: first open the run's own pull request (`docs/branches.md`, rule 4), one commit that says in `docs/WHATS-NEXT.md` what is running. Keep the plan, the questions and what landed in its text.

## 4. Brief

One card per task, written with the `brief` skill. The builder gets the card, where to work, and the lock line for cargo from AGENTS.md. It commits on its branch and doesn't push: you do.

Make the worktree yourself, from the newest `develop`; an agent's own `isolation: worktree` starts from GitHub's default branch:
`git fetch origin develop && git worktree add ../amb-<topic> -b claude/<topic> origin/develop`

## 5. Run

- Pass the model explicitly when starting an agent (`docs/delegation.md`): without it, the agent takes yours.
- **Parallel only when files do not overlap.** Same files: run in order. At most 2 or 3 agents at once: they share the user's limit and the machine.
- One build at a time on the machine, even with parallel agents: own worktree, own target dir, one shared `flock`. Parallel builds starve memory and time out.
- Start agents in the background. Do not poll them; you are told when they finish. Do not read their transcripts.
- While they run, do only work that does not touch their files. Otherwise stop talking: every turn of yours re-reads your whole context.
- Do not commit an agent's half-done files. Explain once if a hook asks.

## 6. Check, review, land: before the next task starts

1. **Read the report** against the user's own words. Was the full check run on the *final* commit? "Failed once, passed alone" is not passed. A choice the card did not make: agree with it, or send it back.
2. **Push and open the pull request** into `develop`, as a draft: the task's number in its title, the card's `Reader` in its last line under "How it was checked".
3. **Start the review** (`docs/delegation.md`, "The review"): a fresh agent, the card and the pull request, never the builder's reasoning.
4. **Send back** what failed, once. After the second review there is no third round (`docs/delegation.md` says what happens then).
5. **The review passed: mark it ready.** That starts CI, and the next task may start.
   `gh api -X POST repos/shardpelt/Ambrotype/pulls/<n>/ccr/ready_for_review` (outside a cloud chat: `gh pr ready <n>`)
   Subscribe to its activity; don't poll CI. If no run starts, the branch conflicts with `develop`: merge `develop` into the branch (a conflict in code that you solve by hand is reviewed like a fix). If CI or the user finds something, go back to a draft first (`…/ccr/convert_to_draft`, or `gh pr ready <n> --undo`), then the fix, a review of the fix alone, and ready again.
6. **`owner tries`,** engaged: build the installers from its branch (`docs/releasing.md`) and give the user the link to that run, with what to try.
7. **Merge** when the review passed and the CI run after it is green (the draft's skipped checks don't count); engaged, also after the user's "accept T3":
   `gh api -X PUT repos/shardpelt/Ambrotype/pulls/<n>/merge -f merge_method=merge`
   Then remove its worktree, add its line to the run's pull request, and see that `develop` stays green. If Auto mode refuses the merge, the pull request waits for the user: put the next question's number in its title, so that it doesn't count towards the three, say so in the run's text and go on.

Then, if it applies:
- A rule that was broken and has no test: add the guard (a count that may only fall, a list checked against the code) in the same landing. A rule only in prose gets broken again.
- A pattern you see three times with no shared part: write a card for it; do not widen this change.

## 7. Hand off

- When the user corrects you ("no, not like that"), write the lesson into the file that owns that behaviour (a doc, the code style, this skill) before going on, so it outlives the chat. A trap you found yourself goes under "Traps and lessons" in `docs/decisions.md`.
- State lives on GitHub, not in the chat: the run's in the text of its own pull request, a task's in the text of its pull request (what is done, what failed, the exact next step).
- Report to the user by number: what landed, the open questions, what to try and where to find it, what was not verified. Short.
- New task: tell the user to start a new chat. Long chats re-read everything each turn; after an hour idle the cache is gone and the first message pays for all of it.

## Costs to watch (each has happened)

| Waste | Avoid by |
|---|---|
| Building the wrong reading of the ask | step 1: look before choosing; quote the user |
| Vague brief, agent explores and guesses | a card with the design decided, and its stop rules |
| Agent re-does a finished doc or plan | say what exists, by path |
| Lead reads files an agent will read anyway | grep and 20 lines, not the file |
| Reviews pile up, then need a run of their own | step 6 before the next build |
| Parallel agents all hit the limit mid-work | 2 or 3 at most; each leaves commits, not loose edits |
| Resuming a dead agent or a day-old chat | a fresh agent with a tight brief is usually cheaper |
| A finished agent keeps reporting | stop it |
| Narrating while waiting | say it once, then wait |

## When the limit is near

Tell running agents: finish the command in hand, start nothing new, commit what is checked, undo what is not, report in 8 lines. Push, and write the open state into each pull request's text. Then stop.
