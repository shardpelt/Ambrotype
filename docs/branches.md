# Branches: from work to a release

How a change travels from a work branch to the people who use Ambrotype. In short: work lands on `develop`, reviewed and green. `main` holds releases, and only the owner merges into it.

```
claude/…  fix/…  feature/…      one task, started from `develop`
        |
        v   pull request: CI green on every system, reviewed by someone who didn't build it
     develop                    the next release, as it grows
        |
        v   a copy that stands still, so what is tried is what people get
  release/v0.2.0
        |
        v   pull request: CI green, installers built and tried by hand, merged by the owner
       main                     releases only, so people can trust it
        |
        v   tag (releasing.md)
     v0.2.0                     the installers people download
```

## The rules

1. **`develop` and `main` change by pull request only.** Nobody pushes to them, and a red pull request isn't merged ([what GitHub holds](#what-github-holds)).
2. **One task, one branch, one pull request.** Start the branch from `develop`: `git fetch origin develop && git switch -C <branch> origin/develop`. Open the pull request as soon as there is something to check (a draft is fine), without asking: CI runs on pull requests, not on a branch without one. Delete the branch after the merge.
3. **A review comes next, before any new work.** When a task is built, someone who didn't build it tries to break it ([delegation.md](delegation.md), "The review"). At most three pull requests are open at once: with three open, finish one. A session starts by looking at the open ones: `gh api 'repos/shardpelt/Ambrotype/pulls?base=develop' --jq '.[] | "\(.number) \(.title)"'`.
4. **A red `develop` comes before everything.** Two pull requests that were green alone can fail together. Fix it, or take the last merge back.
5. **Merge with a merge commit,** never a squash or a rebase: the commits that docs and findings name keep their hashes, and `develop` and `main` keep one history.
6. **A red check is read, not retried until it's green.** A job with no steps got no runner (macOS, mostly): run it again with `gh api -X POST repos/shardpelt/Ambrotype/actions/runs/<run>/rerun-failed-jobs`. A test that fails and then passes with nothing changed is a bug in the test: give it a row in [audits/to-fix.md](audits/to-fix.md), run it again, and fix it before new work, since it holds up everyone.

## Two modes

The owner names the mode when a run starts: **engaged** or **full auto**. Without a word it is engaged, and no agent switches to full auto by itself. The rules above are the same in both. What differs is who says go.

| | Engaged | Full auto |
|---|---|---|
| The plan | Numbered tasks (T1, T2, …) shown to the owner. Work starts at "go" | The same list in [WHATS-NEXT.md](WHATS-NEXT.md), "Up next". Work starts at once |
| A question | Asked at once | Never waited for. Take the choice that is easiest to undo, add the question and the choice to WHATS-NEXT.md with a number, go on |
| Merging into `develop` | When the owner says "accept T3" | By the lead, once the review passed and CI is green |
| A task for the owner to read or try | Before the merge | After it, from the release's list. What the owner would have read gets a second reviewer before the merge ([delegation.md](delegation.md)) |
| The run ends when | The plan is done | The queue is empty, or all that is left waits for the owner |

**Full auto's queue, in order:** a red `develop`, open pull requests, half-done work, then "Up next".

**What "full auto" allows:** agents that build and review, a work branch per task (`claude/<topic>`), its pull request, the merge into `develop` and deleting that branch, and a scheduled task that wakes the chat after a usage limit (deleted when the run ends).

**What waits for the owner in both modes.** In full auto it becomes a numbered question, and the run goes on with the next task:

- merging into `main`, tagging, publishing, and anything sent or posted outside this repository;
- a new dependency, someone else's code or data, a skill or plugin for the project, licences, money;
- what people's photos, edits or settings can't come back from: a file format the last release can't read, a setting or feature removed;
- going against a line in [decisions.md](decisions.md);
- a weaker gate: these rules, a CI job, a guard test or its number, a test deleted or skipped.

## A release

`main` gets its work in batches. Each batch is a new version, finished and tried.

1. **An agent prepares it** when the owner says "prepare the release v0.2.0":
   - on `develop`, by pull request: the version and its notes ([releasing.md](releasing.md)); and the `security-review` skill over everything new (`main..develop`), with what it finds in [audits/to-fix.md](audits/to-fix.md) and each Must fixed;
   - then the copy: `git fetch origin develop && git push origin origin/develop:refs/heads/release/v0.2.0`. Work on `develop` goes on meanwhile;
   - then the pull request from it into `main`. Its text lists what to try by hand: what the pull requests since the last release left for the owner.
2. **The pull request builds the installers** for every system. On its page: **Checks**, then **Release**, then **Artifacts**. Download the one for your computer (`ambrotype-macos-arm64`, `ambrotype-windows-x64`, …), unzip it and install the file inside.
3. **Try it on a Mac and on Windows:** open a photo, edit, undo, export, then the pull request's list.
4. **Something is wrong:** say what you saw. The fix lands on `develop` like any task, its commits are copied onto the release branch (`git cherry-pick -x`), and the installers build again.
5. **All good:** click **Merge pull request**, then say "tag v0.2.0" ([releasing.md](releasing.md)). The tag makes a draft release for you to check and publish.
6. **Afterwards** an agent brings what `main` has and `develop` doesn't back into `develop`, by pull request.

**A quick fix for a release that is out:** a branch `hotfix/v0.2.1` from `main`, with the fix, the new version and its notes, and a review like any task. Then steps 2 to 6.

## What GitHub holds

Two rulesets, one per branch, in [`.github/rulesets/`](../.github/rulesets). GitHub doesn't read them from there. The owner imports them once, and again when one changes: **Settings → Rules → Rulesets → New ruleset → Import a ruleset**, one file at a time. Which are on: `gh api repos/shardpelt/Ambrotype/rulesets --jq '.[].name'`.

- **Both branches:** changed by pull request only, with a merge commit; every CI job green (the four `test` jobs and `dependency licences`); no force push; can't be deleted; nobody can step around it, the owner included.
- **`main` also:** all five installers build, and the job `release ready` passes only a branch `release/v…` or `hotfix/v…` whose version is the app's, is new and has its notes.

GitHub can't tell an agent from the owner, because agents work through the owner's account. That only the owner merges into `main` is held by [AGENTS.md](../AGENTS.md).
