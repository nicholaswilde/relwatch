# relwatch (AGENTS.md)

Entry point and operational guidelines for AI agents working in this repository.

---

## Project Overview

`relwatch` is a declarative, concurrent Rust CLI for tracking installed vs upstream versions across local developer tools, SSH/Proxmox LXC apps, HTTP endpoints, and Docker Compose images.

### Key Architecture & Modules

```text
src/
├── main.rs            # Thin binary entrypoint delegating to relwatch::run()
├── lib.rs             # Crate exports and CLI dispatch
├── cli.rs             # clap derive parser, global flags, subcommands
├── config.rs          # Layered config loader and .relwatch.toml schema
├── error.rs           # Domain errors (thiserror) and exit code mapping (0/1/2/3)
├── version.rs         # Version normalization, SemVer/numeric/SHA comparison, regex extraction
├── output.rs          # table / json / markdown / plain formatters
├── commands/          # Subcommand handlers (check, upgrade, notify, compose, list, init, doctor, completions, update)
├── probe/             # Installed version probes (local, script, ssh/pct, http, compose)
└── upstream/          # Upstream lookup providers + per-run deduplicated & XDG disk cache (github, oci)
```

### Tooling & Common Workflows

- **Check & test**: `task check`, `task test`, `task test:ci`
- **Format & lint**: `task fmt`, `task fmt:check`, `task lint`, `task clippy`, `task lint:md`, `task lint:toml`, `task lint:yaml`
- **Docs**: `task docs:build`, `task serve`
- **Completions & man page**: `task completions`, `task man`
- **Coverage**: `task coverage`, `task coverage:report`
- **Release**: `task release`, `task release:summary`

---

<!-- rtk-begin -->
## RTK Command Guidelines

- **Git Operations**: Prefix `git` commands with `rtk` (e.g., `rtk git status`, `rtk git diff`, `rtk git log`).
- **GitHub CLI**: Prefix `gh` commands with `rtk` and pipe to `cat` (e.g., `rtk gh issue list | cat`).
- **File Discovery & Search**: Use `rtk ls`, `rtk fd` over `find`, `rtk rg` over `grep`.
- **Ripwire Operations**: Prefix `ripwire` commands with `rtk` (e.g., `rtk ripwire . --for="<task>"`). Always invoke via CLI, never MCP.
- **Rust & Task**: Use `rtk test task test`, `rtk err cargo clippy`, `rtk rumdl check .`, `rtk taplo fmt --check`, `rtk npx <cmd>`.
- **Python**: Prefix Python commands with `rtk uv run <cmd>`.
- **Sandbox Exception**: Skip `rtk` inside `ctx_execute` / `ctx_batch_execute`.
<!-- rtk-end -->

<!-- context-mode-begin -->
## Context-Mode Routing Guidelines

- **Tool Call Surface**: Call `call_mcp_tool` with `ServerName: "context-mode_context-mode"` and `ToolName: "ctx_execute"`, `"ctx_execute_file"`, `"ctx_batch_execute"`, `"ctx_fetch_and_index"`, `"ctx_search"`, or `"ctx_index"`. Retain plugin MCP server; do not duplicate in `mcp_config.json`.
- **Derive, Do Not Dump**: Print only derived answers, counts, matches, or bounded ranges.
<!-- context-mode-end -->

<!-- ponytail-begin -->
## Ponytail (Lazy Senior Dev Mode) Guidelines

- **YAGNI & 7-Rung Minimalism**: Skip speculative code; stop at first rung (reuse -> stdlib -> platform -> existing dep -> one-liner -> minimum code).
- **Root Cause Over Symptom**: Fix shared path; shortest working diff wins.
- **Comments**: Mark deliberate simplifications with `// ponytail: [reason] -> [upgrade path]`.
<!-- ponytail-end -->

<!-- caveman-begin -->
## Caveman Guidelines

Respond terse like smart caveman. Drop articles/filler/pleasantries; keep 100% technical accuracy. Code/commits/PRs written normal.
<!-- caveman-end -->

<!-- codegraph-begin -->
## CodeGraph

If `.codegraph/` exists, call `codegraph_explore` first before grep/read loops. Skip if absent.
<!-- codegraph-end -->

<!-- serena-begin -->
## Serena Semantic Navigation & LSP Integration

Use Serena (`serena`) MCP tools (`get_symbols_overview`, `find_symbol`, `find_referencing_symbols`, `replace_symbol_body`, `get_diagnostics_for_file`) for symbol-level navigation and edits.
<!-- serena-end -->

<!-- headroom-begin -->
## Headroom MCP (Context Window Compression)

Use `headroom_compress`, `headroom_retrieve`, and `headroom_stats` for large payloads when needed.
<!-- headroom-end -->

<!-- ripwire-begin -->
## Ripwire CLI Guidelines

Use `rtk ripwire <dir> [flags]` via CLI (`--for`, `--pack-task`, `--impact`, `--quality-delta`, `--test-gate`). Never use MCP.
<!-- ripwire-end -->

<!-- context7-begin -->
## Context7 Live Docs CLI (`ctx7`)

Use `ctx7` CLI inside `ctx_execute` first for library/SDK docs before `search_web`; CLI-only, no MCP.
<!-- context7-end -->

<!-- ripgrep-guidelines-begin -->
## Ripgrep Guidelines

- **Pattern Searching**: Use `rtk rg` / `rg` over `grep`; keep context small (`-C 1`) and use `-l` for file lists.
<!-- ripgrep-guidelines-end -->

<!-- taplo-rules-begin -->
## Taplo TOML Rules

Prefix with `rtk`: `rtk taplo fmt`, `rtk taplo lint`.
<!-- taplo-rules-end -->

<!-- uv-rules-begin -->
## Python Tooling & Execution with `uv`

Use `rtk uv run <cmd>`, `rtk uv sync`, `rtk uv lock`. Keep `pyproject.toml` and `uv.lock` synchronized.
<!-- uv-rules-end -->

<!-- fd-rules-begin -->
## File Discovery (`fd`)

Prefer `rtk fd` over `find`.
<!-- fd-rules-end -->

<!-- sensitive-information-protection-begin -->
## Sensitive Information & Secrets Protection

- **Never Commit Secrets**: `.env`, plaintext tokens (`RELWATCH_GITHUB_TOKEN`, `GITHUB_TOKEN`), private keys, or credentials.
- **No Blanket Staging**: Never `git add .` / `git add -A`; stage files explicitly by name and review `git diff --staged`.
- **Encryption**: Repo holds no secrets; if ever needed, encrypt with SOPS/age, never commit plaintext.
<!-- sensitive-information-protection-end -->

<!-- issue-management-begin -->
## GitHub Issue Management

GitHub issues close automatically only when commits with `Fixes #<number>` are pushed.
<!-- issue-management-end -->

<!-- karpathy-begin -->
## Karpathy Guidelines

Think before coding, keep changes minimal and surgical, verify with explicit checks.
<!-- karpathy-end -->
