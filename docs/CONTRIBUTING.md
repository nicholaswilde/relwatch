# Contributing Guide

`relwatch` accepts change requests using [GitHub pull requests][1]. This document outlines the development workflow and quality gates.

## :test_tube: Development & Quality Gates

Use [`task`](https://taskfile.dev/) as the primary command runner:

```bash
task check        # Type check code
task test         # Run formatting, clippy lints, and unit/integration tests
task test:ci      # Run full suite using CI profile
task lint         # Run clippy with -D warnings
task fmt          # Auto-format with rustfmt
task lint:md      # Lint Markdown files with rumdl
task lint:toml    # Lint and check TOML formatting with taplo
task lint:yaml    # Lint YAML files with yamllint-rs
task coverage     # Run tests and output coverage summary
task build        # Build all multi-arch Linux targets via cross
task serve        # Serve local Zensical documentation site
task docs:build   # Build static Zensical documentation site
```

All pull requests should satisfy:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test`
- `rumdl check .`
- `taplo fmt --check && taplo lint`
- `yamllint-rs .`

## Issues

Feature requests and bug reports are tracked via GitHub issues at <https://github.com/nicholaswilde/relwatch/issues>.

## Pull Requests

All changes are made via GitHub [pull requests][1]. Open an issue first when proposing larger features or schema changes.

## Versioning

Versioning follows [Semantic Versioning 2.0.0][2].

[1]: https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/proposing-changes-to-your-work-with-pull-requests/about-pull-requests
[2]: https://semver.org/spec/v2.0.0.html
