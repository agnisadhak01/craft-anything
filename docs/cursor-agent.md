# Using Cursor Agent as the builder

Craft Anything can build with the person's own local [Cursor Agent CLI](https://cursor.com/docs/cli/installation)
(`cursor-agent` / `agent`). This is **not** the Cursor editor (`cursor` under
`resources/app/bin`), which only opens windows and files.

## How it works

- Craft Anything finds `cursor-agent` on PATH (falling back to `agent`, and the common Windows
  install under `%LOCALAPPDATA%\cursor-agent\`). The editor `cursor` is never treated as a builder.
- Runs are headless: `agent -p --output-format stream-json --approve-mcps --trust`, with `--force`
  on deep builds so print mode is not stuck on Cursor-native approvals, `--mode ask` for questions
  about a build, and `--resume <session>` to continue. The prompt goes on stdin.
- MCP is loaded from the **project** `.cursor/mcp.json`. Each builder/question run merges a stdio
  server named `craft-anything` pointing at `craft-anything-cli mcp` (Clean room / Deep args
  included). Craft Anything does **not** rewrite the global `~/.cursor/mcp.json`.
- Permissions are merged into the **project** `.cursor/cli.json`: always allow
  `Mcp(craft-anything:*)` so print/ask mode does not stall on MCP approval, and in Clean room also
  deny `Shell(*)` / `Read(*)` / `Write(*)` / `WebFetch(*)` (deny still wins under `--force`). A
  deep run clears those Clean room denials again and leaves the person's other rules alone.
- Before a build starts, `agent status` is checked. Sign-in stays in the CLI (`agent login`) or via
  `CURSOR_API_KEY` already set for the Craft Anything process. Craft Anything never stores a Cursor
  API key in its own settings.

## Models

- With no model chosen in Craft Anything, no `--model` is passed, so Cursor Agent uses its own
  default / plan models.
- Settings → AI offers **default**. Other model ids can be typed (`--model`).

## Desktop

1. Open **Settings → AI → Detect** (or first-run **Look again**), then add **Cursor Agent** when it
   is found, or add a Coding agent with model `cursor-agent`.
2. Optionally set **Program** (path to `cursor-agent` / `agent`) and **Model**.
3. Press **Check** to confirm the CLI is installed and signed in.
4. Use / Build as with any other coding agent.

## CLI

```sh
craft-anything-cli ai detect
craft-anything-cli ai add "Cursor Agent" --kind agent_cli --model cursor-agent
craft-anything-cli ai model "Cursor Agent" --default
craft-anything-cli ai check "Cursor Agent"
```

## Auth

Preferred:

```sh
agent login
agent status
```

Or set `CURSOR_API_KEY` in the environment that launches Craft Anything (Dashboard API key). That
key is for Agent CLI / Cloud REST (`https://api.cursor.com`); it is **not** an OpenAI-compatible
Custom LLM base URL. Pointing Custom LLM at `https://api.cursor.com` returns 404 on
`/chat/completions`.

## Install

```sh
# Windows
irm 'https://cursor.com/install?win32=true' | iex

cursor-agent --version
agent status
```

## Limits vs Claude Code / OpenClaude

- No `--permission-prompt-tool`: Cursor-native edits under `--force` are not gated by Craft
  Anything's approval UI the way Claude Code's are. Deep builds can still use native tools;
  Clean room blocks them via `.cursor/cli.json` deny rules and routes work through Craft MCP
  (`--clean-room`). Prefer MCP tools for project changes; residual risk remains if denials are
  edited by hand or a newer Cursor Agent ignores project `cli.json`.
- No mid-turn notes hook (Claude's PostToolUse). Notes during a turn are not pushed into Cursor.
- Live Detect → Check → short builder smoke should be re-checked after install on each machine;
  argument and stream-parser coverage is in `craft-anything-ai` tests.
