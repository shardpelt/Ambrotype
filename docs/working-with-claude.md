# Working with Claude: a short guide for the owner

One page, things to do. How work lands and what is yours to decide is in [branches.md](branches.md); this page is what to type.

## 1. Pick a mode

| You want | Type | You get |
|---|---|---|
| **To steer** (engaged) | "orchestrate: I want X" | A numbered plan (T1, T2, …) and its questions (a, b, …). Answer by number and letter: "go, without T2; a yes". Each finished task comes back reviewed: "accept T1", or say what's wrong with it |
| **It to run by itself** (full auto) | "orchestrate, full auto: finish the audit. Start from develop, push each task to its own claude/ branch, and merge every pull request of this run into develop without my review." Or "work through Up next" in place of "finish the audit" | Work built, reviewed and merged into `develop` while you're away. At the end: what landed, what to try, its questions |
| **To answer what's waiting** | "what waits on me?", then "Q3 yes, Q4 leave it" | The questions in [WHATS-NEXT.md](WHATS-NEXT.md) and in the open pull requests, answered and turned into tasks |
| **A release** | "prepare the release v0.1.0" | A pull request with installers to try, and a list of what to try. You merge it: that is the only way into `main` |
| **An answer, a summary** | just ask | An answer; nothing is built |

## 2. Before you press send

- **Start the chat from `develop`:** at claude.ai/code, pick the branch right after the repository. Not needed once `develop` is GitHub's default branch.
- **Full auto needs the "Auto" permission mode** (the menu beside the message box), and the sentence about merging in your own message: Auto blocks merging a pull request that nobody approved, unless you wrote that it may.
- **The model is Opus:** `/model opus`, always the newest one. Reading and small chores go to Haiku by themselves ([delegation.md](delegation.md)). Never pick a version.

## 3. When to start a new chat

- **New task: new chat.**
- **The chat has compacted once: new chat.**
- **Back after an hour: new chat.** The saved context has expired, so the first message pays to read everything again.
- **Stay only** for the same task in the same sitting, or a full-auto run that is still going.
- Favourite chats are bookmarks to read, not places to keep typing.

## 4. Before you leave a chat

If the state is in the repo (`docs/WHATS-NEXT.md`, `docs/ROADMAP.md`, an open pull request), there is nothing to summarise. Just leave.

If something lives only in the chat, say "write what is only in this chat into the pull request's text" (no pull request: "into docs/WHATS-NEXT.md"), then start fresh.

- `/clear` starts fresh in the same window.
- `/compact` keeps a summary but costs a large request. Prefer `/clear` plus the repo.

## 5. What makes it cheap or expensive

Cheap:
- One task per chat.
- A tight ask (section 6).
- Small models read; tests judge.
- State kept in the repo.

Expensive:
- Long chats.
- Vague asks.
- Several agents at once near the limit.
- Switching model in the middle of a task.
- Resuming day-old chats.

## 6. Asking well

Say: one outcome; what done looks like; what already exists; what is yours to decide; where to stop.

| Weak | Better |
|---|---|
| "side scroll is acting weird in map view" | "The row of photos under the map doesn't scroll with the wheel or by dragging, like the filmstrip does. Make it scroll the same way. Done when both work in the UI test. Stop after the row; leave the map alone." |
| "make export better" | "Export to JPEG keeps the sidecar's crop but ignores Resize in the dialog. Make `amb export --long-edge 2000` and the dialog agree. Reuse the existing resize in `amb-export`; ask me before changing the sidecar format." |
| "clean up the docs" | "Add a row for each doc in docs/ missing from docs/README.md, and fix links that don't resolve. Don't rewrite any doc's text. Stop when the docs test passes." |

## 7. The 5-hour limit

All models share one 5-hour window. A big parallel run can use it up in under an hour, so plan large runs at the start of a window. `/usage` shows what is left.

Near the limit, say "land safely": running work is stopped cleanly and pushed, and the pull request's text says where it stands. Full auto does that by itself and goes on after the reset.
