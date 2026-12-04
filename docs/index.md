# relwatch

![GitHub tag (latest SemVer)](https://img.shields.io/github/v/tag/nicholaswilde/relwatch?style=for-the-badge)
[![ci](https://img.shields.io/github/actions/workflow/status/nicholaswilde/relwatch/ci.yml?label=ci&style=for-the-badge&branch=main&logo=github-actions)](https://github.com/nicholaswilde/relwatch/actions/workflows/ci.yml)
[![Coveralls](https://img.shields.io/coveralls/github/nicholaswilde/relwatch/main?style=for-the-badge&logo=coveralls)](https://coveralls.io/github/nicholaswilde/relwatch?branch=main)
[![task](https://img.shields.io/badge/Task-Enabled-brightgreen?style=for-the-badge&logo=task&logoColor=white)](https://taskfile.dev/#/)
[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg?style=for-the-badge)](https://github.com/nicholaswilde/relwatch/blob/main/LICENSE)

Declarative, concurrent release and version checker written in Rust. `relwatch` compares installed versions of local developer tools, custom scripts, SSH/Proxmox LXC apps, HTTP endpoints, and Docker Compose images against upstream GitHub releases, tags, commits, notifications, and OCI registries.

!!! warning
    This project is currently in a `v0.X.X` development stage. Features and configurations are subject to change, and breaking changes may be introduced at any time.

## :rocket: TL;DR

### :floppy_disk: Installation

=== "Homebrew"

    ```bash
    brew install nicholaswilde/homebrew-tap/relwatch
    ```

=== "APT"

    ```bash
    # After adding https://nicholaswilde.io/apt (see Installation page)
    sudo apt update && sudo apt install relwatch
    ```

=== "Scoop"

    ```powershell
    scoop bucket add nicholaswilde https://github.com/nicholaswilde/scoop-bucket
    scoop install nicholaswilde/relwatch
    ```

=== "Cargo"

    ```bash
    cargo install --git https://github.com/nicholaswilde/relwatch
    ```

### :gear: Usage

```bash title="Quickstart commands"
# Generate a starter .relwatch.toml in the current directory
relwatch init

# Check installed vs upstream versions concurrently
relwatch check

# Preview or run upgrade commands and re-verify installed versions
relwatch upgrade --dry-run
relwatch upgrade --verify --yes

# List configured targets without running probes or network requests
relwatch list

# Match GitHub release notifications against installed targets (optionally scanning Compose stacks or upgrading)
relwatch notify
relwatch notify --scan-compose . --upgrade --mark-read

# Scan Docker Compose files for floating tags and check upstream OCI tags
relwatch compose .

# Verify GitHub token resolution, config schema, and external tools
relwatch doctor
```

## :star: Contributing

See [Contributing](./CONTRIBUTING.md).

## :sparkles: Code of Conduct

See [Code of Conduct](./CODE_OF_CONDUCT.md).

## :scales: License

[Apache License 2.0][1]

## :pencil: Author

This project was started in 2026 by [Nicholas Wilde].

[Nicholas Wilde]: https://github.com/nicholaswilde/
[1]: https://github.com/nicholaswilde/relwatch/blob/main/LICENSE
