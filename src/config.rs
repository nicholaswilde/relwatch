use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::cli::{Cli, OutputFormat};
use crate::error::{RelwatchError, Result};

pub const PROJECT_CONFIG_FILENAME: &str = ".relwatch.toml";
pub const DEFAULT_CONCURRENCY: usize = 8;
pub const DEFAULT_TIMEOUT_SECS: u64 = 15;

/// Proxmox LXC execution method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PveExecMode {
    #[default]
    SshPct,
    Pvectl,
}

impl fmt::Display for PveExecMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SshPct => write!(f, "ssh-pct"),
            Self::Pvectl => write!(f, "pvectl"),
        }
    }
}

/// Probe mechanism for inspecting an installed version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeKind {
    Local,
    Ssh,
    Pct,
    Http,
    Compose,
}

impl fmt::Display for ProbeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => write!(f, "local"),
            Self::Ssh => write!(f, "ssh"),
            Self::Pct => write!(f, "pct"),
            Self::Http => write!(f, "http"),
            Self::Compose => write!(f, "compose"),
        }
    }
}

/// Upstream source mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpstreamKind {
    #[default]
    Release,
    Tag,
    Commit,
    Oci,
}

impl fmt::Display for UpstreamKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Release => write!(f, "release"),
            Self::Tag => write!(f, "tag"),
            Self::Commit => write!(f, "commit"),
            Self::Oci => write!(f, "oci"),
        }
    }
}

/// Global defaults block in `.relwatch.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultsConfig {
    pub output: Option<OutputFormat>,
    pub concurrency: Option<usize>,
    pub timeout_secs: Option<u64>,
    pub pve_exec: Option<PveExecMode>,
}

/// Probe specification shared by primary targets and `fallback_probe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeSpec {
    pub probe: ProbeKind,
    pub bin: Option<String>,
    pub args: Option<Vec<String>>,
    pub host: Option<String>,
    pub user: Option<String>,
    pub node: Option<String>,
    pub vmid: Option<u32>,
    pub cmd: Option<Vec<String>>,
    pub url: Option<String>,
    pub regex: Option<String>,
    pub json_pointer: Option<String>,
}

/// Target entry in `[[targets]]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetConfig {
    pub name: String,
    pub group: Option<String>,
    pub repo: Option<String>,
    pub image: Option<String>,
    #[serde(default)]
    pub upstream: UpstreamKind,
    pub tag_prefix: Option<String>,
    #[serde(flatten)]
    pub probe_spec: ProbeSpec,
    pub upgrade_cmd: Option<String>,
    pub fallback_probe: Option<ProbeSpec>,
}

/// Raw deserialized TOML configuration file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawConfig {
    #[serde(default)]
    pub defaults: DefaultsConfig,
    #[serde(default)]
    pub targets: Vec<TargetConfig>,
}

/// Resolved runtime configuration with layered precedence applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedConfig {
    pub output: OutputFormat,
    pub concurrency: usize,
    pub timeout_secs: u64,
    pub pve_exec: PveExecMode,
    pub targets: Vec<TargetConfig>,
    pub loaded_paths: Vec<PathBuf>,
}

/// Return the default user-global configuration path (`~/.config/relwatch/config.toml`).
pub fn default_global_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("relwatch").join("config.toml"));
        }
    }
    ProjectDirs::from("", "", "relwatch").map(|dirs| dirs.config_dir().join("config.toml"))
}

/// Return the default project-local configuration path (`./.relwatch.toml`).
pub fn default_local_config_path() -> PathBuf {
    PathBuf::from(PROJECT_CONFIG_FILENAME)
}

/// Load and parse a single TOML configuration file.
pub fn load_raw_config(path: &Path) -> Result<RawConfig> {
    let contents = std::fs::read_to_string(path).map_err(|err| {
        RelwatchError::Config(format!("failed to read config '{}': {err}", path.display()))
    })?;
    let raw: RawConfig = toml::from_str(&contents).map_err(|err| {
        RelwatchError::Config(format!(
            "failed to parse config '{}': {err}",
            path.display()
        ))
    })?;
    validate_raw_config(&raw, path)?;
    Ok(raw)
}

/// Resolve layered configuration using CLI overrides and standard filesystem paths.
pub fn resolve_config(cli: &Cli) -> Result<ResolvedConfig> {
    let local_path = default_local_config_path();
    let global_path = default_global_config_path();
    resolve_config_from_paths(
        cli,
        cli.config.as_deref(),
        Some(local_path.as_path()),
        global_path.as_deref(),
    )
}

/// Resolve layered configuration from explicit paths (testable without process-global state).
///
/// Precedence: CLI / env flags > explicit `--config` (if given) OR project-local `.relwatch.toml`
/// > user global `~/.config/relwatch/config.toml` > built-in defaults.
pub fn resolve_config_from_paths(
    cli: &Cli,
    explicit_path: Option<&Path>,
    local_path: Option<&Path>,
    global_path: Option<&Path>,
) -> Result<ResolvedConfig> {
    let mut loaded_paths = Vec::new();
    let mut defaults = DefaultsConfig::default();
    let mut targets: Vec<TargetConfig> = Vec::new();

    if let Some(explicit) = explicit_path {
        if !explicit.exists() {
            return Err(RelwatchError::Config(format!(
                "config file not found: '{}'",
                explicit.display()
            )));
        }
        let raw = load_raw_config(explicit)?;
        defaults = raw.defaults;
        targets = raw.targets;
        loaded_paths.push(explicit.to_path_buf());
    } else {
        if let Some(global) = global_path.filter(|p| p.exists()) {
            let raw = load_raw_config(global)?;
            merge_defaults(&mut defaults, raw.defaults);
            merge_targets(&mut targets, raw.targets);
            loaded_paths.push(global.to_path_buf());
        }
        if let Some(local) = local_path.filter(|p| p.exists()) {
            let raw = load_raw_config(local)?;
            merge_defaults(&mut defaults, raw.defaults);
            merge_targets(&mut targets, raw.targets);
            loaded_paths.push(local.to_path_buf());
        }
    }

    let output = cli.output.or(defaults.output).unwrap_or_default();
    let concurrency = cli
        .concurrency
        .or(defaults.concurrency)
        .unwrap_or(DEFAULT_CONCURRENCY);
    let timeout_secs = cli
        .timeout
        .or(defaults.timeout_secs)
        .unwrap_or(DEFAULT_TIMEOUT_SECS);
    let pve_exec = defaults.pve_exec.unwrap_or_default();

    if concurrency == 0 {
        return Err(RelwatchError::Config(
            "concurrency must be greater than 0".to_string(),
        ));
    }
    if timeout_secs == 0 {
        return Err(RelwatchError::Config(
            "timeout_secs must be greater than 0".to_string(),
        ));
    }

    Ok(ResolvedConfig {
        output,
        concurrency,
        timeout_secs,
        pve_exec,
        targets,
        loaded_paths,
    })
}

fn merge_defaults(base: &mut DefaultsConfig, overlay: DefaultsConfig) {
    if overlay.output.is_some() {
        base.output = overlay.output;
    }
    if overlay.concurrency.is_some() {
        base.concurrency = overlay.concurrency;
    }
    if overlay.timeout_secs.is_some() {
        base.timeout_secs = overlay.timeout_secs;
    }
    if overlay.pve_exec.is_some() {
        base.pve_exec = overlay.pve_exec;
    }
}

fn merge_targets(base: &mut Vec<TargetConfig>, overlay: Vec<TargetConfig>) {
    let mut index_by_name: HashMap<String, usize> = base
        .iter()
        .enumerate()
        .map(|(idx, target)| (target.name.clone(), idx))
        .collect();

    for target in overlay {
        if let Some(&idx) = index_by_name.get(&target.name) {
            base[idx] = target;
        } else {
            index_by_name.insert(target.name.clone(), base.len());
            base.push(target);
        }
    }
}

/// Validate parsed configuration schema, regexes, and required per-probe fields.
pub fn validate_raw_config(raw: &RawConfig, path: &Path) -> Result<()> {
    if raw.defaults.concurrency == Some(0) {
        return Err(RelwatchError::Config(format!(
            "'{}': defaults.concurrency must be greater than 0",
            path.display()
        )));
    }
    if raw.defaults.timeout_secs == Some(0) {
        return Err(RelwatchError::Config(format!(
            "'{}': defaults.timeout_secs must be greater than 0",
            path.display()
        )));
    }

    let mut seen_names = HashSet::new();
    for target in &raw.targets {
        if target.name.trim().is_empty() {
            return Err(RelwatchError::Config(format!(
                "'{}': target name cannot be empty",
                path.display()
            )));
        }
        if !seen_names.insert(target.name.as_str()) {
            return Err(RelwatchError::Config(format!(
                "'{}': duplicate target name '{}'",
                path.display(),
                target.name
            )));
        }

        match target.upstream {
            UpstreamKind::Release | UpstreamKind::Tag | UpstreamKind::Commit => {
                let repo = target.repo.as_deref().unwrap_or("");
                if !is_valid_repo_slug(repo) {
                    return Err(RelwatchError::Config(format!(
                        "'{}': target '{}' requires 'repo' in 'owner/repo' format",
                        path.display(),
                        target.name
                    )));
                }
            }
            UpstreamKind::Oci => {
                if target.image.as_deref().unwrap_or("").trim().is_empty()
                    && target.repo.as_deref().unwrap_or("").trim().is_empty()
                {
                    return Err(RelwatchError::Config(format!(
                        "'{}': target '{}' with upstream = \"oci\" requires 'image' or 'repo'",
                        path.display(),
                        target.name
                    )));
                }
            }
        }

        validate_probe_spec(&target.probe_spec, &target.name, "probe", path)?;
        if let Some(ref fallback) = target.fallback_probe {
            validate_probe_spec(fallback, &target.name, "fallback_probe", path)?;
        }
    }

    Ok(())
}

fn validate_probe_spec(
    spec: &ProbeSpec,
    target_name: &str,
    label: &str,
    path: &Path,
) -> Result<()> {
    if let Some(ref pattern) = spec.regex {
        Regex::new(pattern).map_err(|err| {
            RelwatchError::Config(format!(
                "'{}': target '{target_name}' invalid {label}.regex: {err}",
                path.display()
            ))
        })?;
    }

    match spec.probe {
        ProbeKind::Local => {
            if spec.bin.as_deref().unwrap_or("").trim().is_empty() {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'local' requires 'bin'",
                    path.display()
                )));
            }
        }
        ProbeKind::Ssh => {
            if spec.host.as_deref().unwrap_or("").trim().is_empty() {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'ssh' requires 'host'",
                    path.display()
                )));
            }
            if spec.cmd.as_ref().is_none_or(|c| c.is_empty()) {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'ssh' requires non-empty 'cmd'",
                    path.display()
                )));
            }
        }
        ProbeKind::Pct => {
            if spec.node.as_deref().unwrap_or("").trim().is_empty() {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'pct' requires 'node'",
                    path.display()
                )));
            }
            if spec.vmid.is_none() {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'pct' requires 'vmid'",
                    path.display()
                )));
            }
            if spec.cmd.as_ref().is_none_or(|c| c.is_empty()) {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'pct' requires non-empty 'cmd'",
                    path.display()
                )));
            }
        }
        ProbeKind::Http => {
            let url = spec.url.as_deref().unwrap_or("");
            if url::Url::parse(url).is_err() {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'http' requires valid 'url'",
                    path.display()
                )));
            }
        }
        ProbeKind::Compose => {}
    }
    Ok(())
}

fn is_valid_repo_slug(repo: &str) -> bool {
    let parts: Vec<&str> = repo.trim().split('/').collect();
    parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use tempfile::tempdir;

    #[test]
    fn parse_scaffold_example_config() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join(".relwatch.toml");
        std::fs::write(
            &cfg_path,
            r#"
[defaults]
output = "table"
concurrency = 8
timeout_secs = 15
pve_exec = "ssh-pct"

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
"#,
        )
        .unwrap();

        let raw = load_raw_config(&cfg_path).unwrap();
        assert_eq!(raw.targets.len(), 4);
        assert_eq!(raw.defaults.pve_exec, Some(PveExecMode::SshPct));
        assert_eq!(raw.targets[2].upstream, UpstreamKind::Commit);
        assert!(raw.targets[3].fallback_probe.is_some());
    }

    #[test]
    fn layered_precedence_cli_over_local_over_global_over_defaults() {
        let dir = tempdir().unwrap();
        let global_path = dir.path().join("global.toml");
        let local_path = dir.path().join("local.toml");

        std::fs::write(
            &global_path,
            r#"
[defaults]
output = "plain"
concurrency = 4
timeout_secs = 20
pve_exec = "pvectl"

[[targets]]
name = "ripgrep"
group = "tools"
repo = "BurntSushi/ripgrep"
probe = "local"
bin = "rg"

[[targets]]
name = "fd"
group = "tools"
repo = "sharkdp/fd"
probe = "local"
bin = "fd"
"#,
        )
        .unwrap();

        std::fs::write(
            &local_path,
            r#"
[defaults]
output = "markdown"
concurrency = 12

[[targets]]
name = "ripgrep"
group = "cli"
repo = "BurntSushi/ripgrep"
probe = "local"
bin = "rg"
upgrade_cmd = "brew upgrade ripgrep"
"#,
        )
        .unwrap();

        let cli = Cli::try_parse_from(["relwatch", "--output", "json", "list"]).unwrap();
        let resolved =
            resolve_config_from_paths(&cli, None, Some(&local_path), Some(&global_path)).unwrap();

        assert_eq!(resolved.output, OutputFormat::Json);
        assert_eq!(resolved.concurrency, 12);
        assert_eq!(resolved.timeout_secs, 20);
        assert_eq!(resolved.pve_exec, PveExecMode::Pvectl);
        assert_eq!(resolved.targets.len(), 2);
        assert_eq!(resolved.targets[0].name, "ripgrep");
        assert_eq!(resolved.targets[0].group.as_deref(), Some("cli"));
        assert_eq!(
            resolved.targets[0].upgrade_cmd.as_deref(),
            Some("brew upgrade ripgrep")
        );
        assert_eq!(resolved.targets[1].name, "fd");
    }

    #[test]
    fn reject_invalid_target_fields_and_regex() {
        let dir = tempdir().unwrap();
        let bad_regex = dir.path().join("bad_regex.toml");
        std::fs::write(
            &bad_regex,
            r#"
[[targets]]
name = "app"
repo = "owner/repo"
probe = "local"
bin = "app"
regex = "[unclosed"
"#,
        )
        .unwrap();
        assert!(load_raw_config(&bad_regex).is_err());

        let missing_vmid = dir.path().join("missing_vmid.toml");
        std::fs::write(
            &missing_vmid,
            r#"
[[targets]]
name = "app"
repo = "owner/repo"
probe = "pct"
node = "pve01"
cmd = ["cat", "/etc/version"]
"#,
        )
        .unwrap();
        assert!(load_raw_config(&missing_vmid).is_err());
    }
}
