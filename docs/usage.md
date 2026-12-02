# Usage

## :wrench: Global Flags

| Flag | Environment Variable | Default | Description |
|---|---|---|---|
| `-C, --config <PATH>` | `RELWATCH_CONFIG` | auto | Explicit config file path |
| `-o, --output <FORMAT>` | `RELWATCH_OUTPUT` | `table` | `table`, `json`, `markdown`, or `plain` |
| `--token <TOKEN>` | `RELWATCH_GITHUB_TOKEN` | auto | GitHub API token (fallback: `GITHUB_TOKEN`, `gh auth token`) |
| `--concurrency <N>` | `RELWATCH_CONCURRENCY` | `8` | Max concurrent probes and upstream lookups |
| `--timeout <SECS>` | `RELWATCH_TIMEOUT` | `15` | Per-probe and HTTP timeout in seconds |
| `--outdated-only` | - | `false` | Show only outdated, floating, or errored items |
| `--fail-on-outdated` | - | `false` | Exit with code `2` when outdated or floating items exist |
| `--fail-on-error` | - | `false` | Exit with code `3` when any probe or upstream lookup errors |
| `--include-prereleases` | - | `false` | Include pre-release OCI tags (`-alpha`, `-beta`, `-rc`) |

## :rocket: Subcommands

### `relwatch check`

Check installed vs upstream versions for all or selected targets:

```bash
relwatch check
relwatch check ripgrep zensical
relwatch check --group apps --node pve04
relwatch check --output json --outdated-only --fail-on-outdated
```

### `relwatch upgrade`

Check targets and execute each `outdated` target's configured `upgrade_cmd` (prompts interactively for each command unless `-y`/`--yes` is passed; targets without `upgrade_cmd` are skipped with a note):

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

Recursively scan `compose.yaml` / `docker-compose.yml` files (respecting `.gitignore`), detect floating tags (`latest`, unpinned), and check upstream OCI tags:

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

## :vertical_traffic_light: Exit Codes

| Code | Meaning |
|---|---|
| `0` | Clean (all checks succeeded) |
| `1` | Configuration or fatal runtime error |
| `2` | Outdated target or floating Compose tag found with `--fail-on-outdated` |
| `3` | Target probe or upstream lookup error found with `--fail-on-error` |
