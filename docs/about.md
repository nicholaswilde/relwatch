# About

`relwatch` is a declarative, concurrent CLI written in Rust for tracking installed software versions across workstations, homelab containers, HTTP endpoints, and Docker Compose stacks against upstream releases.

## :sparkles: Features

- **Multiple Probe Backends:**
  - `local`: Runs local binaries (`--version`, `-V`, or custom args) with per-run cached `uv tool list` and Homebrew fallbacks (including Cellar formula extraction) plus automatic local `upgrade_cmd` inference (`brew`, `uv`, `pipx`, `mise`, `cargo-binstall`, `cargo`, and `dpkg`/`rpm` system packages).
  - `script`: Executes custom local commands/scripts (`cmd`, optional `regex`) for multi-step version scraping and `fallback_probe`.
  - `ssh`: Runs remote commands over OpenSSH (`BatchMode=yes`).
  - `pct`: Inspects Proxmox LXC containers via `ssh <node> pct exec <vmid>` or `pvectl exec`, with dynamic VMID discovery via cached `pct list` when `vmid` is omitted (matching `hostname` or target `name`).
  - `http`: Scrapes HTML/text endpoints with regexes or extracts JSON values via JSON pointer.
  - `compose`: Recursively scans `compose.yaml` / `docker-compose.yml` files respecting `.gitignore`, `[compose]` ignore rules, `.env` variable interpolation (`${VAR:-default}`), skipping local `build:`-only services without an explicit registry, compound floating tags, and tag flavor tracks.
- **Multiple Upstream Providers:**
  - GitHub REST API (`release` with automatic HTTP 404 tag fallback, SemVer/dotted `tag`, `commit`, `GH_TOKEN` support, and paginated `notify` preferring Release API `tag_name`, filtering prerelease notifications by default, with `--discover-local`, `--scan-compose` / `compose.scan_paths` GHCR auto-mapping, `--upgrade`, `--mark-read`, and `--mark-read-all`).
  - OCI Distribution v2 registries (`Docker Hub`, `GHCR`, `LSCR`, `Quay`) with Link header pagination, partial-semver (`1.2`) and prefix-flavored tag matching, default pre-release filtering (`--include-prereleases`), HTTP `429`/`5xx` retries with `Retry-After` backoff, in-memory Bearer token caching, per-registry concurrency limiting, GHCR `GITHUB_TOKEN`/`GH_TOKEN` auth, Docker Hub (`index.docker.io`) & `~/.docker/config.json` credentials, and Quay v1 fallback error reporting.
- **Bounded Async Concurrency, Deduplication & Caching:** Executes probes and upstream lookups concurrently with `tokio::sync::Semaphore` and `tokio::time::timeout`, deduplicating upstream queries per `(provider, repo, mode)`, isolating per-target failures, and caching upstream metadata in a short-TTL XDG disk cache (`$XDG_CACHE_HOME/relwatch`, default `300s`, `--cache-ttl`, `--no-cache`) with `ETag` / `If-None-Match` revalidation.
- **Flexible Version Comparison:** Normalizes `v`/`V` and tag prefixes (`app-v1.2.3`), rejects non-release prefixes (`pr-`, `issue-`, `sha-`, `dev-`, `build-`), compares SemVer via `semver`, falls back to `>=2`-segment dotted-numeric tuples (`1.2`, `2026.1.2.3`), matches short/full commit SHAs (shortened to 7 chars in text output, full in JSON), and supports group defaults, static/runtime `upgrade_cmd` templates (`{version}`, `{tag}`, `{installed}`) with safe-token validation, and target `aliases`.
- **Automation-Friendly Output, Upgrades & Exit Codes:** Outputs `table`, `json`, `markdown`, or `plain`, executes configured or inferred local upgrades via `relwatch upgrade` (with `--verify` post-upgrade re-probing) and `relwatch notify --upgrade`, and supports CI exit codes (`0` clean, `1` fatal/config error, `2` outdated/floating with `--fail-on-outdated`, `3` target errors with `--fail-on-error`).
