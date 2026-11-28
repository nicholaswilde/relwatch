# About

`relwatch` is a declarative, concurrent CLI written in Rust for tracking installed software versions across workstations, homelab containers, HTTP endpoints, and Docker Compose stacks against upstream releases.

## :sparkles: Features

- **Multiple Probe Backends:**
  - `local`: Runs local binaries (`--version`, `-V`, or custom args) with `uv tool` and Homebrew fallbacks.
  - `ssh`: Runs remote commands over OpenSSH (`BatchMode=yes`).
  - `pct`: Inspects Proxmox LXC containers via `ssh <node> pct exec <vmid>` or `pvectl exec`.
  - `http`: Scrapes HTML/text endpoints with regexes or extracts JSON values via JSON pointer.
  - `compose`: Recursively scans `compose.yaml` / `docker-compose.yml` files respecting `.gitignore`.
- **Multiple Upstream Providers:**
  - GitHub REST API (`release`, `tag`, `commit`, and `notify`).
  - OCI Distribution v2 registries (`Docker Hub`, `GHCR`, `LSCR`, `Quay`) with automatic Bearer token challenge handling.
- **Bounded Async Concurrency & Deduplication:** Executes probes and upstream lookups concurrently with `tokio::sync::Semaphore` and `tokio::time::timeout`, deduplicating upstream queries per `(provider, repo, mode)` and isolating per-target failures.
- **Flexible Version Comparison:** Normalizes `v`/`V` and tag prefixes (`app-v1.2.3`), compares SemVer via `semver`, falls back to dotted-numeric tuples (`1.2`, `2026.1.2.3`), and matches short/full commit SHAs.
- **Automation-Friendly Output & Exit Codes:** Outputs `table`, `json`, `markdown`, or `plain` and exits with `2` when `--fail-on-outdated` detects outdated targets or floating Compose tags.
