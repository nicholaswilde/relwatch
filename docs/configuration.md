# Configuration

## :layers: Precedence

`relwatch` resolves settings in the following order (highest priority first):

1. CLI flags (`--output`, `--concurrency`, `--timeout`, `--cache-ttl`, `--no-cache`, `--config`, `--token`)
2. Environment variables (`RELWATCH_OUTPUT`, `RELWATCH_CONCURRENCY`, `RELWATCH_TIMEOUT`, `RELWATCH_CACHE_TTL`, `RELWATCH_NO_CACHE`, `RELWATCH_CONFIG`, `RELWATCH_GITHUB_TOKEN`)
3. Explicit `--config <PATH>` (replaces global/local file discovery when specified)
4. Project-local `./.relwatch.toml`
5. User-global `~/.config/relwatch/config.toml` (`$XDG_CONFIG_HOME/relwatch/config.toml`)
6. Built-in defaults (`output = "table"`, `concurrency = 8`, `timeout_secs = 15`, `pve_exec = "ssh-pct"`, `cache_ttl_secs = 300`)

When both global and project-local configs exist without `--config`, project-local defaults override global defaults and targets with matching `name` values replace global entries while distinct targets are merged.

## :page_facing_up: Schema (`assets/config.example.toml`)

```toml
[defaults]
output = "table"
concurrency = 8
timeout_secs = 15
pve_exec = "ssh-pct" # or "pvectl"
cache_ttl_secs = 300

[[targets]]
name = "ripgrep"
group = "tools"
repo = "BurntSushi/ripgrep"
probe = "local"
bin = "rg"
upgrade_cmd = "brew upgrade ripgrep"

[[targets]]
name = "stirling-pdf"
group = "apps"
repo = "Stirling-Tools/Stirling-PDF"
probe = "pct"
node = "pve04"
vmid = 133 # optional; omit to discover VMID via cached `pct list` (uses `hostname` or `name`)
# hostname = "stirling-pdf"
cmd = ["unzip", "-q", "-c", "/opt/Stirling-PDF/Stirling-PDF.jar", "META-INF/MANIFEST.MF"]
regex = 'Implementation-Version:\s*([^\r\n]+)'

[[targets]]
name = "localsend"
group = "apps"
repo = "localsend/web"
upstream = "commit"
probe = "pct"
node = "pve04"
vmid = 103
cmd = ["git", "-C", "/opt/localsend", "rev-parse", "--short", "HEAD"]

[[targets]]
name = "homepage"
group = "apps"
repo = "gethomepage/homepage"
probe = "http"
url = "http://192.168.1.47:3000"
regex = 'v?([0-9]+\.[0-9]+\.[0-9]+)'

[targets.fallback_probe]
probe = "pct"
node = "pve04"
vmid = 110
cmd = ["cat", "/opt/homepage_version.txt"]
regex = '([0-9.]+)'
```

## :jigsaw: Probe & Upstream Modes

- **Probes:** `local` (`bin`, optional `args`, `regex`), `script` (`cmd`, optional `regex` applied to stdout; works as primary or `fallback_probe`), `ssh` (`host`, optional `user`, `cmd`, `regex`), `pct` (`node`, optional `vmid` or `hostname` — omitting `vmid` discovers it via cached `pct list` matching `hostname` or target `name` — `cmd`, `regex`), `http` (`url`, optional `regex` or `json_pointer`), `compose` (supports `.env` variable interpolation and skips local `build:`-only services).
- **Upstreams:** `release` (default, GitHub latest release with automatic tag fallback on HTTP 404), `tag` (highest valid SemVer/dotted GitHub tag), `commit` (GitHub default-branch HEAD SHA), `oci` (OCI registry tag lookup via `image` or `repo`; uses `RELWATCH_GITHUB_TOKEN` / `GITHUB_TOKEN` / `GH_TOKEN` for `ghcr.io`, Docker Hub `index.docker.io` & `~/.docker/config.json` credentials for private registries, Bearer token caching, per-registry concurrency limiting, `429`/`5xx` retries, and Quay v1 fallback).

Example `script` probe for multi-step extraction:

```toml
[[targets]]
name = "homepage"
group = "apps"
repo = "gethomepage/homepage"
probe = "script"
cmd = ["sh", "-c", "curl -fsSL http://192.168.1.47:3000 | ..."]
regex = 'v?([0-9]+\.[0-9]+\.[0-9]+)'
```

## :label: Group Defaults, Templates, & Aliases

- **`[groups.<name>]`:** Define shared `probe`, `upstream`, `timeout_secs`, `host`, `user`, `node`, and `upgrade_cmd` defaults inherited by `[[targets]]` with matching `group`.
- **`upgrade_cmd` placeholders:** Static placeholders (`{name}`, `{node}`, `{vmid}`, `{repo}`) and runtime placeholders (`{version}`, `{tag}`, `{installed}`) are interpolated automatically; runtime values are validated (`[A-Za-z0-9._+-/:@]`, no leading `-`) before execution. When `upgrade_cmd` is omitted on a `local` target, `relwatch` infers one automatically when possible (`brew`, `uv`, `pipx`, `mise`, `cargo-binstall` / `cargo`, `dpkg` / `rpm`).
- **`aliases`:** Add `aliases = ["pocketid"]` on `[[targets]]` to select targets by alias in `relwatch check <target>` and `relwatch upgrade <target>`.
- **`node` / `vmid` output:** Targets with `node` or `vmid` include `node`/`vmid` in JSON output and a `LOCATION` column in `check` / `notify` tables.

## :floppy_disk: Upstream Disk Cache

`relwatch` caches upstream GitHub and OCI HTTP metadata under `$XDG_CACHE_HOME/relwatch` (falling back to the platform cache directory) for `cache_ttl_secs = 300` seconds by default and revalidates expired entries using `ETag` / `If-None-Match`. Set `cache_ttl_secs = 0` in `[defaults]`, pass `--cache-ttl 0`, or pass `--no-cache` (`RELWATCH_NO_CACHE=true`) to disable caching.

## :package: Compose Scanning & Ignores (`[compose]`)

Configure default Compose paths for `relwatch notify` (`ghcr.io` images are auto-mapped without duplicating configured targets) and exclude locally built images or stack directories from `relwatch compose`:

```toml
[compose]
scan_paths = ["/srv/stacks"]
ignore_images = ["fluent-bit-16k:*", "local-app"]
ignore_paths = ["stacks/experimental"]
```
