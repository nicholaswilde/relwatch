# Usage

## :wrench: Global Flags

| Flag | Environment Variable | Default | Description |
|---|---|---|---|
| `-C, --config <PATH>` | `RELWATCH_CONFIG` | auto | Explicit config file path |
| `-o, --output <FORMAT>` | `RELWATCH_OUTPUT` | `table` | `table`, `json`, `markdown`, or `plain` |
| `--token <TOKEN>` | `RELWATCH_GITHUB_TOKEN` | auto | GitHub API token (fallback: `GITHUB_TOKEN`, `GH_TOKEN`, `gh auth token`) |
| `--concurrency <N>` | `RELWATCH_CONCURRENCY` | `8` | Max concurrent probes and upstream lookups |
| `--timeout <SECS>` | `RELWATCH_TIMEOUT` | `15` | Per-probe and HTTP timeout in seconds |
| `--outdated-only` | - | `false` | Show only outdated, floating, or errored items |
| `--fail-on-outdated` | - | `false` | Exit with code `2` when outdated or floating items exist |
| `--fail-on-error` | - | `false` | Exit with code `3` when any probe or upstream lookup errors |
| `--include-prereleases` | - | `false` | Include pre-release OCI tags (`-alpha`, `-beta`, `-rc`) |

## :rocket: Subcommands

### `relwatch check`

Check installed vs upstream versions for all or selected targets (matches target names and configured `aliases`, shows a `LOCATION` column when `node`/`vmid` are set, and displays 7-character commit SHAs in text formats while preserving full SHAs in JSON):

```bash
relwatch check
relwatch check ripgrep zensical
relwatch check --group apps --node pve04
relwatch check --output json --outdated-only --fail-on-outdated
```

### `relwatch upgrade`

Check targets (supporting target names, `aliases`, `--group`, and `--node`) and execute each `outdated` target's configured `upgrade_cmd`. Prompts interactively (`[y/N]`) by default and errors in non-interactive shells unless `-y`/`--yes` or `--dry-run` is passed; targets without `upgrade_cmd` are skipped with a clear note:

```bash
relwatch upgrade
relwatch upgrade ripgrep zensical --yes
relwatch upgrade --group apps --node pve04 --dry-run
```

### `relwatch notify`

Fetch unread (or `--all`) GitHub notifications filtered to `Release` reasons, match `repository.full_name` against configured targets (or opt into `--discover-local` to match `$PATH` binaries and `uv tool list` with inferred `upgrade_cmd` and `bin_path` visibility), probe installed versions, and optionally mark matched threads as read (`--mark-read` marks only `up-to-date` or `ahead` threads; `--mark-read-all` marks all matched threads unconditionally):

```bash
relwatch notify
relwatch notify --all --group tools
relwatch notify --discover-local
relwatch notify --mark-read
relwatch notify --mark-read-all
```

### `relwatch compose`

Recursively scan `compose.yaml` / `docker-compose.yml` files (respecting `.gitignore` and `[compose]` ignore rules), detect floating tags (`latest`, unpinned, and compound forms like `latest-*`, `*-latest`, `stable-*`, `edge-*`), and check upstream OCI tags matching tag flavors (`-alpine`, `-s6`, `-pg16`) using GHCR or `~/.docker/config.json` credentials when present:

```bash
relwatch compose .
relwatch compose /srv/docker --fail-on-outdated
relwatch compose /srv/docker --fail-on-error
relwatch compose /srv/docker --ignore-floating
relwatch compose /srv/docker --include-prereleases
```

### `relwatch list`

List configured targets without running probes or network requests:

```bash
relwatch list
relwatch list --group apps --output markdown
```

### `relwatch init`

Scaffold a starter `.relwatch.toml` in the current directory:

```bash
relwatch init
relwatch init --force
```

### `relwatch doctor`

Inspect GitHub token resolution, configuration files, and external binaries (`ssh`, `gh`, `pvectl`, `uv`, `brew`):

```bash
relwatch doctor
```

### `relwatch update` (`self-update`)

Check for or install a new `relwatch` release from GitHub Releases (see [Installation](./installation.md#github-releases-self-update) for flags and examples).

### `relwatch completions` & `relwatch man`

Print shell completion scripts (`bash`, `zsh`, `fish`, `powershell`, `elvish`) or the UNIX roff man page to stdout (see [Installation](./installation.md#shell-completions)).

## :vertical_traffic_light: Exit Codes

| Code | Meaning |
|---|---|
| `0` | Clean (all checks succeeded) |
| `1` | Configuration or fatal runtime error |
| `2` | Outdated target or floating Compose tag found with `--fail-on-outdated` |
| `3` | Target probe or upstream lookup error found with `--fail-on-error` |
