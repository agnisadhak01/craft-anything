# Using OpenClaude as the builder

Craft Anything can build with the person's own local [OpenClaude](https://github.com/Twigpine/openclaude)
(`openclaude`). OpenClaude is a Claude Code–compatible CLI harness with its own config home and
provider sign-in (including ChatGPT Codex OAuth). It is a **separate** brain from Claude Code:
both can be installed and configured side by side.

## How it works

- Craft Anything finds the `openclaude` program on PATH (including the Windows npm shim under
  `%AppData%\Roaming\npm\`) and runs it headless with the same documented flags Claude Code uses:
  `openclaude -p --output-format stream-json --verbose`, with `--resume <session>` to continue a
  project. The prompt is sent on stdin (not in argv), so long builder briefs work on Windows.
- Config home defaults to `~/.openclaude` (`%USERPROFILE%\.openclaude` on Windows). Craft Anything
  sets `OPENCLAUDE_CONFIG_DIR` only when you choose another folder in Settings → AI, or under
  Flatpak when a writable app data folder is required. It does **not** point OpenClaude at
  `~/.claude` / `CLAUDE_CONFIG_DIR`, so Claude Code's sign-in stays untouched.
- MCP, Clean room / Deep tools, approvals (`core_action_approve`), mid-turn notes, and
  `core_person_ask` match the Claude Code integration: see [claude-code.md](claude-code.md).
- Before a build starts, `openclaude auth status --json` is checked. Sign-in stays inside
  OpenClaude; Craft Anything never reads credential files' contents.

## Models and effort

- With no model chosen in Craft Anything, no `--model` is passed, so OpenClaude uses the model in
  its own `settings.json` (on a machine signed in with ChatGPT Codex OAuth, that is often
  `gpt-6-luna`).
- Settings → AI offers **default** (OpenClaude's own settings) and **`gpt-6-luna`** as a verified
  Codex OAuth choice. Other ids can be typed; Anthropic-only aliases such as `codexplan` are not
  forced as defaults for Codex accounts.
- Effort uses the same Claude effort levels as Claude Code (`CLAUDE_CODE_EFFORT_LEVEL` in the
  process environment). OpenClaude also accepts `--effort` when you run it yourself.

## Desktop

1. Open **Settings → AI → Detect** (or first-run **Look again**), then add **OpenClaude** when it
   is found, or add a Coding agent with model `openclaude`.
2. Optionally set **Program**, **OpenClaude folder (`OPENCLAUDE_CONFIG_DIR`)**, **Model**, and
   **Effort**.
3. Press **Check** to confirm the CLI is installed and signed in against that config folder.
4. Use / Build as with any other coding agent.

## CLI

```sh
craft-anything-cli ai detect
craft-anything-cli ai add OpenClaude --kind agent_cli --model openclaude
craft-anything-cli ai folder OpenClaude ~/.openclaude
craft-anything-cli ai model OpenClaude gpt-6-luna
craft-anything-cli ai model OpenClaude --default
craft-anything-cli ai effort OpenClaude high
craft-anything-cli ai check OpenClaude
```

## Windows notes

- Global npm installs expose `openclaude.cmd` / `openclaude.ps1` under
  `%AppData%\Roaming\npm`. Craft Anything's PATH lookup finds those shims the same way a terminal
  does.
- Prefer setting the config folder in Settings (or `ai folder`) rather than exporting
  `OPENCLAUDE_CONFIG_DIR` globally if you also use Claude Code, so the two homes stay separate.

## Install

```sh
npm install -g @twigpine/openclaude
openclaude   # complete provider sign-in (e.g. ChatGPT Codex OAuth)
openclaude auth status --json
```

## Remaining incompatibilities / not verified live in-app

- OpenClaude's `--effort` values include `max` and `ultracode`; Craft Anything's effort picker
  uses the shared Claude levels and the `CLAUDE_CODE_EFFORT_LEVEL` environment variable rather
  than passing `--effort` on every run.
- Provider login UX differs from `claude auth login` (Codex OAuth is completed inside OpenClaude's
  own UI/commands). Check messages point at OpenClaude, not Anthropic's login.
- Live end-to-end builder smoke through the Craft Anything UI against OpenClaude should be
  re-checked after install on each machine; argument and discovery coverage is in
  `craft-anything-ai` tests.
