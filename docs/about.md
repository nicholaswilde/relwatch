# About

`relwatch` is a declarative, concurrent CLI written in Rust for tracking installed software versions across workstations, homelab containers, HTTP endpoints, and Docker Compose stacks against upstream releases.

## :sparkles: Features

- **Multiple Probe Backends:**
  - `local`: Runs local binaries (`--version`, `-V`, or custom args) with per-run cached `uv tool list` and Homebrew fallbacks.
  - `script`: Executes custom local commands/scripts (`cmd`, optional `regex`) for multi-step version scraping and `fallback_probe`.
  - `ssh`: Runs remote commands over OpenSSH (`BatchMode=yes`).
  - `pct`: Inspects Proxmox LXC containers via `ssh <node> pct exec <vmid>` or `pvectl exec`.
  - `http`: Scrapes HTML/text endpoints with regexes or extracts JSON values via JSON pointer.
  - `compose`: Recursively scans `compose.yaml` / `docker-compose.yml` files respecting `.gitignore`, `[compose]` ignore rules, compound floating tags, and tag flavor tracks.
- **Multiple Upstream Providers:**
  - GitHub REST API (`release` with automatic HTTP 404 tag fallback, SemVer/dotted `tag`, `commit`, `GH_TOKEN` support, and paginated `notify` with `--discover-local`, `--mark-read`, and `--mark-read-all`).
  - OCI Distribution v2 registries (`Docker Hub`, `GHCR`, `LSCR`, `Quay`) with Link header pagination, default pre-release filtering (`--include-prereleases`), Bearer token challenges, GHCR `GITHUB_TOKEN`/`GH_TOKEN` auth, and `~/.docker/config.json` credentials.
- **Bounded Async Concurrency & Deduplication:** Executes probes and upstream lookups concurrently with `tokio::sync::Semaphore` and `tokio::time::timeout`, deduplicating upstream queries per `(provider, repo, mode)` and isolating per-target failures.
- **Flexible Version Comparison:** Normalizes `v`/`V` and tag prefixes (`app-v1.2.3`), rejects non-release prefixes (`pr-`, `issue-`, `sha-`, `dev-`, `build-`), compares SemVer via `semver`, falls back to `>=2`-segment dotted-numeric tuples (`1.2`, `2026.1.2.3`), matches short/full commit SHAs (shortened to 7 chars in text output, full in JSON), and supports group defaults, templated `upgrade_cmd`, and target `aliases`.
- **Automation-Friendly Output, Upgrades & Exit Codes:** Outputs `table`, `json`, `markdown`, or `plain`, executes configured upgrades via `relwatch upgrade`, and supports CI exit codes (`0` clean, `1` fatal/config error, `2` outdated/floating with `--fail-on-outdated`, `3` target errors with `--fail-on-error`).
