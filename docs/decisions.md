# Decisions, rejections and lessons

What the owner settled, what was turned down, and mistakes that cost a round of fixes. Read the lines your work touches before proposing something; don't propose a rejected idea again.

Only the owner adds or changes a line under Decided and Rejected, in their own words where possible. An agent may suggest one in its report; it writes it only when the owner says so. If the owner says otherwise now, the owner wins: update the line. Under Traps and lessons an agent adds a line itself, and the owner strikes what isn't right. Each line has a date and links to its longer home, if it has one.

## Decided

- 2026-10-03: **GPL-3.0-or-later** (the plugin SDK MIT OR Apache-2.0), so proven GPL algorithms can be ported. [SCOPE.md](SCOPE.md)
- 2026-10-03: **Mobile is out of scope.** The engine stays free of UI dependencies, so an Android app stays possible. [SCOPE.md](SCOPE.md)
- **The UI is plain HTML, CSS and JS:** no npm, no build step. [AGENTS.md](../AGENTS.md)
- 2026-11-30: **AI-free mode is a promise, and its purpose decides:** with it on, no AI model makes or changes a photo's pixels, and nothing in an exported file marks it as AI, so a photo edited here doesn't get an "AI" label from us. Every rule and gate is read against that purpose: what can't change pixels or mark the file (a model that only looks, the assistant seeing a thumbnail) is allowed. [design/ai-free.md](design/ai-free.md)
- **Models that imitate Lightroom are ours:** black-box measurement only, never Adobe code or data files. [legal.md](legal.md)
- **AI models we offer to install are freely licensed** (Apache-2.0, MIT). [design/masks.md](design/masks.md)
- **No third-party code, another repo's content, skills or plugins** added to the project without asking first. [CLAUDE.md](../CLAUDE.md)
- 2026-10-16: **Third-party agent tools** (RepoMapper, a rust-analyzer LSP plugin) may be used in sessions but stay out of the repo. [design/agent-navigation.md](design/agent-navigation.md)
- 2026-11-04: **Plugin kinds:** action, effect and task. [design/plugin-kinds.md](design/plugin-kinds.md)
- **The Fuji preset group** keeps that name, so people find their recipes. [ai/film-recipes.md](ai/film-recipes.md)
- 2026-12-26: **A picture too big for the memory is refused, not lowered for everyone:** the largest picture we make stays 512 megapixels, but making one first asks how much memory is free, and says so when it isn't enough. The owner took the suggested one of two ways (the other: a lower limit). `crates/amb-export/src/memory.rs`, audit Z1-237.

## Rejected (don't propose again)

None recorded yet. Format: `- <date>: Rejected: <idea>. "<owner's words>". Why.`

## Traps and lessons

A mistake that a test can catch becomes a test ([codestyle.md](codestyle.md) §7). The rest go here, one or two lines each: what happened, then the rule.

Format: `- <date>: <what happened>. Lesson: <the rule>.`

- 2026-12-31: The release steps had an agent push a tag and delete branches. A cloud chat can do neither: Claude's connection to GitHub refuses both. Lesson: try a step from a cloud chat before it becomes a rule, or write that it is untried.
- 2026-12-31: Half of the macOS jobs were cancelled, and the blame went to commits that ran twice. GitHub's own note on the job said that it had no machine. Lesson: read a cancelled job's note before naming a cause.
