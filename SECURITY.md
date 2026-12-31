# Security

Ambrotype runs plugins, downloads AI models, layouts and presets from the internet, and reads files from cameras and other apps, so security problems matter. Thanks for reporting them.

## Reporting a problem

Please **don't open a public issue.** Report it privately through GitHub: [Security → Report a vulnerability](https://github.com/shardpelt/Ambrotype/security/advisories/new). Include what you found, how to reproduce it, and what it lets an attacker do.

You'll get a reply within a week. Once it's fixed, the advisory is published with credit to you, unless you'd rather not be named.

## What's in scope

- A plugin escaping its sandbox (more than its permissions allow), or a plugin running without the user's approval.
- A crafted photo, sidecar, preset, layout, theme, LUT, collage or catalogue that crashes the app in a way that could be exploited, or reads or writes files it shouldn't.
- Downloads (AI models, hub items, the lens database) that could be swapped without the checksum check catching it.
- API keys for the assistant leaking from the system keychain or into logs.

## The agent control port

With "Let AI agents drive the editor" on (Settings → AI models; off by default), the editor listens on 127.0.0.1 only, on a free port, so that an AI agent on this computer can run its menu and key actions. Every request must carry a 128-bit token that the editor writes to `agent-control.json` in its config folder (readable by its owner only, mode 0600 on Linux and macOS), requests are capped at 64 KiB and handled one at a time, and the port and file are gone when the setting is off or the editor quits. Quitting, closing and starting other programs are not offered to agents, and every delete asks the person in a dialog first (a test holds it). The top bar shows "AI agent on" while the port is open. A way to reach the port from another computer, to run an action without the token, or to read the token as another user is in scope. Design: [docs/design/ai-control.md](docs/design/ai-control.md).

## Supported versions

There are no releases yet; fixes go into `develop`. Once there are, a fix goes into the newest release as a new version ([docs/branches.md](docs/branches.md)).
