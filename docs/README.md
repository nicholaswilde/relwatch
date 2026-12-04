# :telescope: relwatch :package:

![GitHub tag (latest SemVer)](https://img.shields.io/github/v/tag/nicholaswilde/relwatch?style=for-the-badge)
[![ci](https://img.shields.io/github/actions/workflow/status/nicholaswilde/relwatch/ci.yml?label=ci&style=for-the-badge&branch=main&logo=github-actions)](https://github.com/nicholaswilde/relwatch/actions/workflows/ci.yml)
[![Coveralls](https://img.shields.io/coveralls/github/nicholaswilde/relwatch/main?style=for-the-badge&logo=coveralls)](https://coveralls.io/github/nicholaswilde/relwatch?branch=main)
[![task](https://img.shields.io/badge/Task-Enabled-brightgreen?style=for-the-badge&logo=task&logoColor=white)](https://taskfile.dev/#/)
[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg?style=for-the-badge)](../LICENSE)

Declarative, concurrent release and version checker written in Rust. `relwatch` compares installed versions of local developer tools, custom scripts, SSH/Proxmox LXC apps, HTTP endpoints, and Docker Compose images against upstream GitHub releases, tags, commits, notifications, and OCI registries.

> [!WARNING]
> This project is currently in a `v0.X.X` development stage. Features and configurations are subject to change, and breaking changes may be introduced at any time.

---

## :rocket:&nbsp; TL;DR

### :floppy_disk:&nbsp; Installation

```bash
# Homebrew
brew install nicholaswilde/homebrew-tap/relwatch
```

```powershell
# Scoop (Windows)
scoop bucket add nicholaswilde https://github.com/nicholaswilde/scoop-bucket
scoop install nicholaswilde/relwatch
```

```bash
# Cargo (from source)
cargo install --git https://github.com/nicholaswilde/relwatch
```

Debian/Ubuntu `.deb` packages are also published via [`nicholaswilde/apt`](https://nicholaswilde.io/apt) — see [Installation](https://nicholaswilde.io/relwatch/installation/).

### :gear:&nbsp; Usage

```bash
# Scaffold a starter .relwatch.toml
relwatch init

# Check installed vs upstream versions for all targets
relwatch check

# Check only outdated targets and fail with exit code 2 if any are behind (use --fail-on-error for exit code 3)
relwatch check --outdated-only --fail-on-outdated

# Preview or run upgrade commands for outdated targets (and verify installed versions)
relwatch upgrade --dry-run
relwatch upgrade --verify --yes

# Match unread GitHub release notifications against installed targets (or upgrade and mark read)
relwatch notify
relwatch notify --upgrade --mark-read

# Scan Docker Compose files for floating tags and check OCI registries
relwatch compose /srv/stacks

# Validate token resolution, config schema, and external tools
relwatch doctor
```

---

## :book:&nbsp; Documentation

Documentation can be found on the [relwatch documentation site](https://nicholaswilde.io/relwatch).

---

## :star:&nbsp; Contributing

See [Contributing](https://nicholaswilde.io/relwatch/CONTRIBUTING/).

---

## :sparkles:&nbsp; Code of Conduct

See [Code of Conduct](https://nicholaswilde.io/relwatch/CODE_OF_CONDUCT/).

---

## :balance_scale:&nbsp; License

[Apache License 2.0](../LICENSE)

---

## :pencil:&nbsp; Author

This project was started in 2026 by [Nicholas Wilde](https://github.com/nicholaswilde/).
