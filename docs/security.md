# Security

## :key: Token Handling

- `relwatch` never stores GitHub tokens in `.relwatch.toml` or `~/.config/relwatch/config.toml`.
- Tokens are resolved in order from:
    1. `--token` / `RELWATCH_GITHUB_TOKEN`
    2. `GITHUB_TOKEN`
    3. `gh auth token` (via GitHub CLI)
- `relwatch doctor` reports only which source resolved a token, never the token value.

## :shield: Transport & Remote Execution

- HTTP and OCI registry lookups use `rustls` TLS (`reqwest` with `rustls-tls`, `default-features = false`) and `self_update` with `ureq` + `rustls` — no OpenSSL runtime dependency.
- SSH and Proxmox `pct` probes invoke OpenSSH with `-o BatchMode=yes` and `-o ConnectTimeout=<timeout>` and POSIX-escaped command arguments so probes never hang waiting on interactive password prompts.

## :bug: Reporting Vulnerabilities

Please report security issues privately via [GitHub Security Advisories](https://github.com/nicholaswilde/relwatch/security/advisories/new) rather than public issues.
