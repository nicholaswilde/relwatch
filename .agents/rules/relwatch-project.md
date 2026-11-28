# Relwatch Project Rules

- **Stack Constraints**: Pure-Rust CLI using `clap` (`derive`/`env`), `tokio`, `reqwest` (`rustls-tls`), `semver`, `serde_yaml_ng`, `comfy-table`, `owo-colors`, and `self_update` (`ureq` + `rustls`). Keep `rustls` pure-Rust without OpenSSL dependencies.
- **Multi-Architecture**: Preserve cross-compilation compatibility via `cross` across `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `armv7-unknown-linux-musleabihf`, `arm-unknown-linux-musleabi`, macOS, and Windows. Guard `CARGO_BIN_EXE_relwatch` tests with a `--version` preflight check.
- **Standard Stack Tools**:
  - Task runner: `task` (`Taskfile.yml`).
  - Secret safety: Never commit `.env` or plaintext GitHub tokens (`RELWATCH_GITHUB_TOKEN`, `GITHUB_TOKEN`). `doctor` reports token source only, never token value.
  - Profiles: Keep `[profile.release]` size-optimized (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`).
- **Configuration Synchronization**: When modifying `.relwatch.toml` / `config.rs` fields, update `assets/config.example.toml` and `docs/configuration.md`.
