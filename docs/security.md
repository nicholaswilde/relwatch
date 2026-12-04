# Security

## :key: Token Handling

- `relwatch` never stores GitHub tokens in `.relwatch.toml` or `~/.config/relwatch/config.toml`.
- Tokens are resolved in order from:
    1. `--token` / `RELWATCH_GITHUB_TOKEN`
    2. `GITHUB_TOKEN`
    3. `GH_TOKEN`
    4. `gh auth token` (via GitHub CLI)
- `relwatch doctor` reports only which source resolved a token, never the token value.
- OCI registry lookups read credentials locally from `~/.docker/config.json` (including Docker Hub `index.docker.io` and Quay) and use the resolved GitHub token for `ghcr.io` when available without logging or printing secrets; exchanged OCI Bearer tokens are cached in memory only.
- The local disk cache (`$XDG_CACHE_HOME/relwatch`) stores only upstream HTTP response bodies, status codes, and `ETag` headers — never authentication credentials or tokens.

## :shield: Transport & Remote Execution

- HTTP and OCI registry lookups use `rustls` TLS (`reqwest` with `rustls-tls`, `default-features = false`) and `self_update` with `ureq` + `rustls` — no OpenSSL runtime dependency.
- SSH and Proxmox `pct` probes invoke OpenSSH with `-o BatchMode=yes` and `-o ConnectTimeout=<timeout>` and POSIX-escaped command arguments so probes never hang waiting on interactive password prompts.
- Runtime `upgrade_cmd` placeholders (`{version}`, `{tag}`, `{installed}`) reject leading `-` and shell metacharacters before executing upgrade commands.
- Both `relwatch upgrade` and `relwatch notify --upgrade` prompt interactively before executing any upgrade command and fail closed in non-interactive shells unless `--yes` (`-y`) or `--dry-run` is explicitly passed.

## :bug: Reporting Vulnerabilities

Please report security issues privately via [GitHub Security Advisories](https://github.com/nicholaswilde/relwatch/security/advisories/new) rather than public issues.
