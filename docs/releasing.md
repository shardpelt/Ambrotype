# Releasing

The `Release` workflow (`.github/workflows/release.yml`) builds installers for every OS with Tauri's bundler.

Which branch a release comes from, and how work reaches it: [branches.md](branches.md).

## Making a release

1. On `develop`: set the version in `crates/amb-gui/tauri.conf.json` and the crates' `Cargo.toml` (they share it).
2. Write the notes in `docs/release-notes/<tag>.md` (like `v0.1.0.md`); the draft release starts with them.
3. The release pull request, `release/<tag>` into `main`: CI, the installers, a try by hand, the owner's merge ([branches.md](branches.md), "A release"). Open it into `main` from the start: one that is switched to `main` later gets its installers only after it is closed and reopened.
4. After the merge, `.github/workflows/draft-release.yml` makes a **draft** GitHub release with the notes and the installers that were tried on the pull request. Nothing is built again.
5. The owner checks the draft and publishes it. That makes the tag, on the merge commit. (An agent in a cloud chat can't push a tag: Claude's connection to GitHub refuses it.)

**Step 4 fails with 403 or 404** when `.github/workflows/` on `develop` has changed since the release branch was made: GitHub doesn't let a workflow make a release then. The owner makes it by hand: **Releases → Draft a new release**, the tag `v0.2.0` ("create new tag"), target `main`, the notes, and the installers from the pull request.

To try a build without a release, run the `Release` workflow on any branch, from the Actions tab or with `gh api -X POST repos/shardpelt/Ambrotype/actions/workflows/release.yml/dispatches -f ref=<branch>`. The installers are kept as build artifacts.

## What gets built

| Platform | Runner | Installers |
|---|---|---|
| Linux x64 | ubuntu-22.04 | `.deb`, `.rpm`, `.AppImage` |
| Windows x64 and ARM64 | windows-latest, windows-11-arm | `.msi`, `-setup.exe` (NSIS) |
| macOS Apple Silicon and Intel | macos-latest (Intel cross-built) | `.dmg` |

Every installer also carries the `amb` command-line tool, next to the editor's own program (Tauri's `externalBin`): in `/usr/bin` with the `.deb`, in the install folder on Windows, and in `Ambrotype.app/Contents/MacOS` on macOS. That is the `amb` to point an AI app at for `amb mcp` ([ai/mcp.md](ai/mcp.md)).

The release settings are in `crates/amb-gui/tauri.release.conf.json`, merged over `tauri.conf.json` only for releases (`cargo tauri build --config tauri.release.conf.json`), so everyday builds don't need the bundled `amb`.

## Building installers yourself

```sh
cargo install tauri-cli --version "^2" --locked
cargo build --release -p amb-cli
cp target/release/amb crates/amb-gui/binaries/amb-$(rustc -vV | sed -n 's/host: //p')   # add .exe on Windows
cd crates/amb-gui && cargo tauri build --config tauri.release.conf.json
```

The installers land in `target/release/bundle/`. On Linux, the webview packages from [desktop-setup.md](desktop-setup.md) are needed, plus `patchelf` for the AppImage.

## Signing

Unsigned installers work, but macOS Gatekeeper and Windows SmartScreen warn about them.

- **macOS:** set the repository secrets `APPLE_CERTIFICATE` (the base64 `.p12` of a Developer ID Application certificate), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, and for notarisation `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`. Tauri signs and notarises when they are set.
- **Windows:** not set up yet. The plan is SignPath's free signing for open-source projects (see [GAPS.md](GAPS.md)).
- **Linux:** packages are unsigned.
