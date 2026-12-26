# Sarvam Desktop

An **unofficial** desktop chat app for [Sarvam AI](https://www.sarvam.ai/)'s models, with MCP servers, skills,
plugins, a code graph for your projects, and [Sarvam Studio](https://github.com/soorajshaji/sarvam-studio)
built in for designing teams of agents.

> **Not affiliated with Sarvam AI.** This project is not made, endorsed or supported by Sarvam AI.
> "Sarvam" and the model names are theirs. It needs your own Sarvam API key, and you pay Sarvam for what
> you use.

## How it fits together

| Repository | What Desktop takes from it |
| --- | --- |
| [sarvam-sdk](https://github.com/soorajshaji/sarvam-sdk) | The API client (`sarvam-sdk`) and agent building blocks (`sarvam-agent-kit`): MCP, skills, keychain |
| [sarvam-studio](https://github.com/soorajshaji/sarvam-studio) | The Studio tab: the `sarvam-studio-tauri` crate, the `sarvam-studio` npm package, and the `sarvam-studio` server |
| this one | Chat, settings, connectors, plugins, code graph, and the app around them |

There is no Studio or SDK source here. Both are pinned to release tags, and one command upgrades Studio
(see [Versions](#versions)).

| Path | What it is |
| --- | --- |
| `src-tauri` | Tauri 2 runtime: keychain, SQLite, MCP host, approval gate, IPC, and Studio's commands |
| `src` | React + TypeScript + Tailwind UI (view only) |
| `studio.version` | The Studio release this Desktop uses |
| `scripts/` | Fetch, upgrade, link and release scripts (PowerShell 7, any OS), and `dev-mock.mjs` |

## Build and run

Needs Rust 1.88+, Node 22+, pnpm and PowerShell 7 (`pwsh`).

```powershell
pnpm install
./scripts/fetch-studio.ps1    # Studio's server for this OS (and the Linux ones for exports), checked against SHA256SUMS
pnpm tauri dev
```

Installer: `pnpm tauri build` (output in `target/release/bundle/nsis/`).

### Against the mock

```powershell
pnpm dev:mock        # starts sarvam-mock on :8787 and `tauri dev`, with SARVAM_API_KEY=dev
```

The mock comes from sarvam-sdk (installed once into `target/tools`). Any non-empty key works except `bad`
(403). Magic prompts: `!quota` (402), `!overload` (503), `!ratelimit` (429), `!long` (long reply, for Stop),
`make an html bouncing ball` (artifact), `use tool echo hello` (tool call).

### Against the real API

Start the app and paste your key in Settings. It is checked with a 1-token request and stored in the OS
keychain (service `sarvam`, user `api-key`; Windows Credential Manager on Windows). A key saved by older
versions under `sarvam-desktop` is picked up automatically. `SARVAM_API_KEY` is used only when the keychain
is empty.

## MCP servers

Everything lives in `~/.sarvam/` (override with `SARVAM_HOME`): `sarvam.db`, `settings.json`, `mcp.json`,
`skills/`, `plugins/`, `exports/`, and Studio's `studio/`.

Config: `~/.sarvam/mcp.json`, Claude Desktop's format (or use Settings > Connectors):

```json
{
  "mcpServers": {
    "filesystem": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:/some/dir"] }
  }
}
```

Every tool call asks for approval unless the tool is listed in that server's `autoApprove`.

## Plugins and skills

Settings > Plugins adds Claude-compatible marketplaces (`owner/repo`, a git URL or a local folder) and
installs plugins with the system `git`. A plugin's skills are listed to the model, which loads one with
`load_skill`. A plugin's MCP servers show in Connectors and stay off until you turn them on. Commands,
agents and hooks are shown but not run. Your own skills go in `~/.sarvam/skills/<name>/SKILL.md`.

## Code graph

Projects with a folder get a code graph from [CodeGraph](https://github.com/colbymchenry/codegraph). The
index lives on the project's drive in `<drive>:\.sarvam\codegraph\<name>-<hash>\` (with `registry.json`
listing every indexed project on that drive), and `<project>\.codegraph` is a junction to it. If that folder
can't be written, chats run without the graph and the chat header says why.

Desktop doesn't ship CodeGraph. It finds an install in `%LOCALAPPDATA%\codegraph\current` or on PATH, or
installs the pinned release itself (checked against the release's `SHA256SUMS`) from the card in the chat.
Opening a project builds or updates its graph. In each run the agent gets `codegraph_explore` without
approval, a rule to use it before reading or editing code, and `codegraph context` output for the request.
A per-project `codegraph serve --mcp` keeps the index current while files change.

Tests against a real CodeGraph (installed, or `CODEGRAPH_BUNDLE` set to an unpacked release folder):

```powershell
cargo test -p sarvam-desktop --test codegraph_junction -- --ignored
cargo test -p sarvam-desktop --lib -- --ignored real_release
```

## Checks

```powershell
./scripts/fetch-studio.ps1 -SkipLinux
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm test
pnpm build
```

## Versions

Desktop's own version is in [`Cargo.toml`](Cargo.toml) (`[workspace.package] version`);
`scripts/release.ps1` copies it into `package.json` and `tauri.conf.json`. Releases are tags `vX.Y.Z`
([semantic versioning](https://semver.org/)); see [`CHANGELOG.md`](CHANGELOG.md).

**Studio** is pinned in three places that must match: the `sarvam-studio-tauri` tag in `Cargo.toml`, the
`sarvam-studio` package URL in `package.json`, and `studio.version` (the server binaries). Change all three
at once:

```powershell
./scripts/upgrade-studio.ps1 0.2.0
```

It updates them, refreshes `Cargo.lock` and `pnpm-lock.yaml`, downloads and checks that release's servers,
and stops if Studio's sarvam-sdk tag differs from the one in `Cargo.toml` (the build would otherwise carry
two SDKs). Read Studio's changelog "Upgrading" notes first.

**Working on Studio or the SDK at the same time:**

```powershell
./scripts/link-local.ps1             # use ../sarvam-studio and ../sarvam-sdk
./scripts/link-local.ps1 -Unlink     # back to the pinned releases
```

Linking packs Studio's npm package the way a release does and points `package.json` at it, so don't commit
while linked; the release and upgrade scripts refuse to run until you unlink.

### Release

```powershell
./scripts/release.ps1 0.2.0          # versions, checks, commit and tag; never pushes
git push origin main v0.2.0          # the release workflow builds the installer
```

## License

MIT or Apache-2.0, at your option.
