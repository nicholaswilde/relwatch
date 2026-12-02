# Configuration

## :layers: Precedence

`relwatch` resolves settings in the following order (highest priority first):

1. CLI flags (`--output`, `--concurrency`, `--timeout`, `--config`, `--token`)
2. Environment variables (`RELWATCH_OUTPUT`, `RELWATCH_CONCURRENCY`, `RELWATCH_TIMEOUT`, `RELWATCH_CONFIG`, `RELWATCH_GITHUB_TOKEN`)
3. Explicit `--config <PATH>` (replaces global/local file discovery when specified)
4. Project-local `./.relwatch.toml`
5. User-global `~/.config/relwatch/config.toml` (`$XDG_CONFIG_HOME/relwatch/config.toml`)
6. Built-in defaults (`output = "table"`, `concurrency = 8`, `timeout_secs = 15`, `pve_exec = "ssh-pct"`)

When both global and project-local configs exist without `--config`, project-local defaults override global defaults and targets with matching `name` values replace global entries while distinct targets are merged.

## :page_facing_up: Schema (`assets/config.example.toml`)

```toml
[defaults]
output = "table"
concurrency = 8
timeout_secs = 15
pve_exec = "ssh-pct" # or "pvectl"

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
vmid = 133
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

- **Probes:** `local` (`bin`, optional `args`, `regex`), `script` (`cmd`, optional `regex` applied to stdout; works as primary or `fallback_probe`), `ssh` (`host`, optional `user`, `cmd`, `regex`), `pct` (`node`, `vmid`, `cmd`, `regex`), `http` (`url`, optional `regex` or `json_pointer`), `compose`.
- **Upstreams:** `release` (default, GitHub latest release with automatic tag fallback on HTTP 404), `tag` (highest valid SemVer/dotted GitHub tag), `commit` (GitHub default-branch HEAD SHA), `oci` (OCI registry tag lookup via `image` or `repo`; uses `RELWATCH_GITHUB_TOKEN` / `GITHUB_TOKEN` / `GH_TOKEN` for `ghcr.io` and `~/.docker/config.json` for private registries).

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
- **`upgrade_cmd` placeholders:** `{name}`, `{node}`, `{vmid}`, and `{repo}` are interpolated automatically.
- **`aliases`:** Add `aliases = ["pocketid"]` on `[[targets]]` to select targets by alias in `relwatch check <target>` and `relwatch upgrade <target>`.
- **`node` / `vmid` output:** Targets with `node` or `vmid` include `node`/`vmid` in JSON output and a `LOCATION` column in `check` / `notify` tables.

## :package: Compose Ignores (`[compose]`)

Exclude locally built images or stack directories from `relwatch compose`:

```toml
[compose]
ignore_images = ["fluent-bit-16k:*", "local-app"]
ignore_paths = ["stacks/experimental"]
```
