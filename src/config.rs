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
pub const DEFAULT_CACHE_TTL_SECS: u64 = 300;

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
    Script,
    Ssh,
    Pct,
    Http,
    Compose,
}

impl fmt::Display for ProbeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => write!(f, "local"),
            Self::Script => write!(f, "script"),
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
    pub cache_ttl_secs: Option<u64>,
}

/// Group-level defaults block `[groups.<name>]` in `.relwatch.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupConfig {
    pub probe: Option<ProbeKind>,
    pub timeout_secs: Option<u64>,
    pub upgrade_cmd: Option<String>,
    pub host: Option<String>,
    pub user: Option<String>,
    pub node: Option<String>,
    pub upstream: Option<UpstreamKind>,
}

/// Docker Compose scanning configuration `[compose]` in `.relwatch.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeConfig {
    #[serde(default)]
    pub scan_paths: Vec<String>,
    #[serde(default)]
    pub ignore_images: Vec<String>,
    #[serde(default)]
    pub ignore_paths: Vec<String>,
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
    #[serde(default)]
    pub hostname: Option<String>,
    pub cmd: Option<Vec<String>>,
    pub url: Option<String>,
    pub regex: Option<String>,
    pub json_pointer: Option<String>,
}

/// Target entry in `[[targets]]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetConfig {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub group: Option<String>,
    pub repo: Option<String>,
    pub image: Option<String>,
    #[serde(default)]
    pub upstream: UpstreamKind,
    pub tag_prefix: Option<String>,
    #[serde(flatten)]
    pub probe_spec: ProbeSpec,
    pub timeout_secs: Option<u64>,
    pub upgrade_cmd: Option<String>,
    pub fallback_probe: Option<ProbeSpec>,
}

impl TargetConfig {
    /// Return `true` when `selector` matches this target's primary name or any configured alias.
    pub fn matches_selector(&self, selector: &str) -> bool {
        self.name == selector || self.aliases.iter().any(|a| a == selector)
    }
}

/// Raw deserialized TOML configuration file (materialized with group defaults).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawConfig {
    #[serde(default)]
    pub defaults: DefaultsConfig,
    #[serde(default)]
    pub groups: HashMap<String, GroupConfig>,
    #[serde(default)]
    pub compose: ComposeConfig,
    #[serde(default)]
    pub targets: Vec<TargetConfig>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct FileProbeSpec {
    probe: Option<ProbeKind>,
    bin: Option<String>,
    args: Option<Vec<String>>,
    host: Option<String>,
    user: Option<String>,
    node: Option<String>,
    vmid: Option<u32>,
    hostname: Option<String>,
    cmd: Option<Vec<String>>,
    url: Option<String>,
    regex: Option<String>,
    json_pointer: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct FileTargetConfig {
    name: String,
    #[serde(default)]
    aliases: Vec<String>,
    group: Option<String>,
    repo: Option<String>,
    image: Option<String>,
    upstream: Option<UpstreamKind>,
    tag_prefix: Option<String>,
    #[serde(flatten)]
    probe_spec: FileProbeSpec,
    timeout_secs: Option<u64>,
    upgrade_cmd: Option<String>,
    fallback_probe: Option<ProbeSpec>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct FileRawConfig {
    #[serde(default)]
    defaults: DefaultsConfig,
    #[serde(default)]
    groups: HashMap<String, GroupConfig>,
    #[serde(default)]
    compose: ComposeConfig,
    #[serde(default)]
    targets: Vec<FileTargetConfig>,
}

/// Interpolate `{name}`, `{node}`, `{vmid}`, and `{repo}` placeholders in an `upgrade_cmd` template.
pub fn render_upgrade_cmd_template(template: &str, target: &TargetConfig) -> String {
    let node = target.probe_spec.node.as_deref().unwrap_or("");
    let vmid = target
        .probe_spec
        .vmid
        .map(|v| v.to_string())
        .unwrap_or_default();
    let repo = target
        .repo
        .as_deref()
        .or(target.image.as_deref())
        .unwrap_or("");

    template
        .replace("{name}", &target.name)
        .replace("{node}", node)
        .replace("{vmid}", &vmid)
        .replace("{repo}", repo)
}

fn is_safe_version_token(val: &str) -> bool {
    !val.is_empty()
        && !val.starts_with('-')
        && val.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+' | b'/' | b':' | b'@')
        })
}

/// Interpolate runtime `{version}`, `{tag}`, and `{installed}` placeholders in `upgrade_cmd`.
pub fn render_upgrade_cmd_runtime(
    template: &str,
    installed: &str,
    raw_tag: &str,
    tag_prefix: Option<&str>,
) -> std::result::Result<String, String> {
    let tag = raw_tag.trim();
    let version = crate::version::normalize_version(raw_tag, tag_prefix);
    let installed_trimmed = installed.trim();

    for (placeholder, value) in [
        ("{version}", version.as_str()),
        ("{tag}", tag),
        ("{installed}", installed_trimmed),
    ] {
        if template.contains(placeholder) && !is_safe_version_token(value) {
            return Err(format!(
                "unsafe characters in {placeholder} value '{value}'"
            ));
        }
    }

    Ok(template
        .replace("{version}", &version)
        .replace("{tag}", tag)
        .replace("{installed}", installed_trimmed))
}

/// Resolved runtime configuration with layered precedence applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedConfig {
    pub output: OutputFormat,
    pub concurrency: usize,
    pub timeout_secs: u64,
    pub pve_exec: PveExecMode,
    pub cache_ttl_secs: u64,
    pub compose: ComposeConfig,
    pub targets: Vec<TargetConfig>,
    pub loaded_paths: Vec<PathBuf>,
}

/// Return the default XDG user cache directory (`~/.cache/relwatch`).
pub fn default_cache_dir() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("relwatch"));
        }
    }
    ProjectDirs::from("", "", "relwatch").map(|dirs| dirs.cache_dir().to_path_buf())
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

fn load_file_raw_config(path: &Path) -> Result<FileRawConfig> {
    let contents = std::fs::read_to_string(path).map_err(|err| {
        RelwatchError::Config(format!("failed to read config '{}': {err}", path.display()))
    })?;
    toml::from_str(&contents).map_err(|err| {
        RelwatchError::Config(format!(
            "failed to parse config '{}': {err}",
            path.display()
        ))
    })
}

/// Load, materialize group defaults, and validate a single TOML configuration file.
pub fn load_raw_config(path: &Path) -> Result<RawConfig> {
    let file_raw = load_file_raw_config(path)?;
    let targets = materialize_targets(file_raw.targets, &file_raw.groups, path)?;
    let raw = RawConfig {
        defaults: file_raw.defaults,
        groups: file_raw.groups,
        compose: file_raw.compose,
        targets,
    };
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
    let mut groups: HashMap<String, GroupConfig> = HashMap::new();
    let mut compose = ComposeConfig::default();
    let mut file_targets: Vec<FileTargetConfig> = Vec::new();
    let mut validation_path = PathBuf::from(PROJECT_CONFIG_FILENAME);

    if let Some(explicit) = explicit_path {
        if !explicit.exists() {
            return Err(RelwatchError::Config(format!(
                "config file not found: '{}'",
                explicit.display()
            )));
        }
        let raw = load_raw_config(explicit)?;
        defaults = raw.defaults;
        let targets = raw.targets;
        loaded_paths.push(explicit.to_path_buf());
        return finalize_resolved(cli, defaults, raw.compose, targets, loaded_paths);
    }

    if let Some(global) = global_path.filter(|p| p.exists()) {
        let raw = load_file_raw_config(global)?;
        // Validate standalone file structure early except group-inherited fields resolved after merge.
        merge_defaults(&mut defaults, raw.defaults);
        merge_groups(&mut groups, raw.groups);
        merge_compose(&mut compose, raw.compose);
        merge_file_targets(&mut file_targets, raw.targets);
        validation_path = global.to_path_buf();
        loaded_paths.push(global.to_path_buf());
    }
    if let Some(local) = local_path.filter(|p| p.exists()) {
        let raw = load_file_raw_config(local)?;
        merge_defaults(&mut defaults, raw.defaults);
        merge_groups(&mut groups, raw.groups);
        merge_compose(&mut compose, raw.compose);
        merge_file_targets(&mut file_targets, raw.targets);
        validation_path = local.to_path_buf();
        loaded_paths.push(local.to_path_buf());
    }

    let targets = materialize_targets(file_targets, &groups, &validation_path)?;
    let merged_raw = RawConfig {
        defaults: defaults.clone(),
        groups,
        compose,
        targets,
    };
    if !loaded_paths.is_empty() {
        validate_raw_config(&merged_raw, &validation_path)?;
    }

    finalize_resolved(
        cli,
        merged_raw.defaults,
        merged_raw.compose,
        merged_raw.targets,
        loaded_paths,
    )
}

fn finalize_resolved(
    cli: &Cli,
    defaults: DefaultsConfig,
    compose: ComposeConfig,
    targets: Vec<TargetConfig>,
    loaded_paths: Vec<PathBuf>,
) -> Result<ResolvedConfig> {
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
    let cache_ttl_secs = if cli.no_cache {
        0
    } else {
        cli.cache_ttl
            .or(defaults.cache_ttl_secs)
            .unwrap_or(DEFAULT_CACHE_TTL_SECS)
    };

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
        cache_ttl_secs,
        compose,
        targets,
        loaded_paths,
    })
}

fn merge_compose(base: &mut ComposeConfig, overlay: ComposeConfig) {
    for scan_path in overlay.scan_paths {
        if !base.scan_paths.contains(&scan_path) {
            base.scan_paths.push(scan_path);
        }
    }
    for img in overlay.ignore_images {
        if !base.ignore_images.contains(&img) {
            base.ignore_images.push(img);
        }
    }
    for path in overlay.ignore_paths {
        if !base.ignore_paths.contains(&path) {
            base.ignore_paths.push(path);
        }
    }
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
    if overlay.cache_ttl_secs.is_some() {
        base.cache_ttl_secs = overlay.cache_ttl_secs;
    }
}

fn merge_groups(base: &mut HashMap<String, GroupConfig>, overlay: HashMap<String, GroupConfig>) {
    for (name, grp) in overlay {
        let entry = base.entry(name).or_default();
        if grp.probe.is_some() {
            entry.probe = grp.probe;
        }
        if grp.timeout_secs.is_some() {
            entry.timeout_secs = grp.timeout_secs;
        }
        if grp.upgrade_cmd.is_some() {
            entry.upgrade_cmd = grp.upgrade_cmd;
        }
        if grp.host.is_some() {
            entry.host = grp.host;
        }
        if grp.user.is_some() {
            entry.user = grp.user;
        }
        if grp.node.is_some() {
            entry.node = grp.node;
        }
        if grp.upstream.is_some() {
            entry.upstream = grp.upstream;
        }
    }
}

fn merge_file_targets(base: &mut Vec<FileTargetConfig>, overlay: Vec<FileTargetConfig>) {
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

fn materialize_targets(
    file_targets: Vec<FileTargetConfig>,
    groups: &HashMap<String, GroupConfig>,
    path: &Path,
) -> Result<Vec<TargetConfig>> {
    let mut out = Vec::with_capacity(file_targets.len());
    for ft in file_targets {
        let group_cfg = ft.group.as_deref().and_then(|g| groups.get(g));
        let probe = ft
            .probe_spec
            .probe
            .or_else(|| group_cfg.and_then(|g| g.probe))
            .ok_or_else(|| {
                RelwatchError::Config(format!(
                    "'{}': target '{}' requires 'probe' (or group default)",
                    path.display(),
                    ft.name
                ))
            })?;
        let upstream = ft
            .upstream
            .or_else(|| group_cfg.and_then(|g| g.upstream))
            .unwrap_or_default();
        let timeout_secs = ft
            .timeout_secs
            .or_else(|| group_cfg.and_then(|g| g.timeout_secs));
        let raw_upgrade_cmd = ft
            .upgrade_cmd
            .or_else(|| group_cfg.and_then(|g| g.upgrade_cmd.clone()));

        let mut target = TargetConfig {
            name: ft.name,
            aliases: ft.aliases,
            group: ft.group,
            repo: ft.repo,
            image: ft.image,
            upstream,
            tag_prefix: ft.tag_prefix,
            probe_spec: ProbeSpec {
                probe,
                bin: ft.probe_spec.bin,
                args: ft.probe_spec.args,
                host: ft
                    .probe_spec
                    .host
                    .or_else(|| group_cfg.and_then(|g| g.host.clone())),
                user: ft
                    .probe_spec
                    .user
                    .or_else(|| group_cfg.and_then(|g| g.user.clone())),
                node: ft
                    .probe_spec
                    .node
                    .or_else(|| group_cfg.and_then(|g| g.node.clone())),
                vmid: ft.probe_spec.vmid,
                hostname: ft.probe_spec.hostname,
                cmd: ft.probe_spec.cmd,
                url: ft.probe_spec.url,
                regex: ft.probe_spec.regex,
                json_pointer: ft.probe_spec.json_pointer,
            },
            timeout_secs,
            upgrade_cmd: None,
            fallback_probe: ft.fallback_probe,
        };
        target.upgrade_cmd =
            raw_upgrade_cmd.map(|tmpl| render_upgrade_cmd_template(&tmpl, &target));
        out.push(target);
    }
    Ok(out)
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
    for (group_name, group) in &raw.groups {
        if group.timeout_secs == Some(0) {
            return Err(RelwatchError::Config(format!(
                "'{}': groups.{group_name}.timeout_secs must be greater than 0",
                path.display()
            )));
        }
    }
    for sp in &raw.compose.scan_paths {
        if sp.trim().is_empty() {
            return Err(RelwatchError::Config(format!(
                "'{}': compose.scan_paths entries cannot be empty",
                path.display()
            )));
        }
    }
    for img in &raw.compose.ignore_images {
        if img.trim().is_empty() {
            return Err(RelwatchError::Config(format!(
                "'{}': compose.ignore_images entries cannot be empty",
                path.display()
            )));
        }
    }
    for p in &raw.compose.ignore_paths {
        if p.trim().is_empty() {
            return Err(RelwatchError::Config(format!(
                "'{}': compose.ignore_paths entries cannot be empty",
                path.display()
            )));
        }
    }

    let mut seen_identifiers = HashSet::new();
    for target in &raw.targets {
        if target.name.trim().is_empty() {
            return Err(RelwatchError::Config(format!(
                "'{}': target name cannot be empty",
                path.display()
            )));
        }
        if target.timeout_secs == Some(0) {
            return Err(RelwatchError::Config(format!(
                "'{}': target '{}' timeout_secs must be greater than 0",
                path.display(),
                target.name
            )));
        }
        if !seen_identifiers.insert(target.name.as_str()) {
            return Err(RelwatchError::Config(format!(
                "'{}': duplicate target name or alias '{}'",
                path.display(),
                target.name
            )));
        }
        for alias in &target.aliases {
            if alias.trim().is_empty() {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{}' alias cannot be empty",
                    path.display(),
                    target.name
                )));
            }
            if !seen_identifiers.insert(alias.as_str()) {
                return Err(RelwatchError::Config(format!(
                    "'{}': duplicate target name or alias '{}'",
                    path.display(),
                    alias
                )));
            }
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
        ProbeKind::Script => {
            if spec
                .cmd
                .as_ref()
                .is_none_or(|c| c.is_empty() || c[0].trim().is_empty())
            {
                return Err(RelwatchError::Config(format!(
                    "'{}': target '{target_name}' {label} 'script' requires non-empty 'cmd'",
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
            if let Some(ref hostname) = spec.hostname {
                if hostname.trim().is_empty() {
                    return Err(RelwatchError::Config(format!(
                        "'{}': target '{target_name}' {label} 'pct' has empty 'hostname'",
                        path.display()
                    )));
                }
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

        let omitted_vmid = dir.path().join("omitted_vmid.toml");
        std::fs::write(
            &omitted_vmid,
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
        assert!(load_raw_config(&omitted_vmid).is_ok());

        let missing_node = dir.path().join("missing_node.toml");
        std::fs::write(
            &missing_node,
            r#"
[[targets]]
name = "app"
repo = "owner/repo"
probe = "pct"
vmid = 101
cmd = ["cat", "/etc/version"]
"#,
        )
        .unwrap();
        assert!(load_raw_config(&missing_node).is_err());
    }

    #[test]
    fn group_defaults_templates_and_aliases() {
        let dir = tempdir().unwrap();
        let global_path = dir.path().join("global.toml");
        let local_path = dir.path().join("local.toml");

        std::fs::write(
            &global_path,
            r#"
[groups.apps]
probe = "pct"
node = "pve01"
timeout_secs = 25
upgrade_cmd = "uv run scripts/lxc_update.py {name} --node {node} --vmid {vmid} --repo {repo}"
"#,
        )
        .unwrap();

        std::fs::write(
            &local_path,
            r#"
[[targets]]
name = "pocket-id"
aliases = ["pocketid", "pid"]
group = "apps"
repo = "pocket-id/pocket-id"
vmid = 120
cmd = ["cat", "/opt/version"]
"#,
        )
        .unwrap();

        let cli = Cli::try_parse_from(["relwatch", "check"]).unwrap();
        let resolved =
            resolve_config_from_paths(&cli, None, Some(&local_path), Some(&global_path)).unwrap();
        assert_eq!(resolved.targets.len(), 1);
        let t = &resolved.targets[0];
        assert_eq!(t.probe_spec.probe, ProbeKind::Pct);
        assert_eq!(t.probe_spec.node.as_deref(), Some("pve01"));
        assert_eq!(t.probe_spec.vmid, Some(120));
        assert_eq!(t.timeout_secs, Some(25));
        assert_eq!(
            t.upgrade_cmd.as_deref(),
            Some("uv run scripts/lxc_update.py pocket-id --node pve01 --vmid 120 --repo pocket-id/pocket-id")
        );
        assert!(t.matches_selector("pocket-id"));
        assert!(t.matches_selector("pocketid"));
        assert!(!t.matches_selector("other"));
    }

    #[test]
    fn reject_invalid_aliases_and_group_timeout() {
        let dir = tempdir().unwrap();
        let dup_alias = dir.path().join("dup_alias.toml");
        std::fs::write(
            &dup_alias,
            r#"
[[targets]]
name = "pocket-id"
aliases = ["pocketid"]
repo = "pocket-id/pocket-id"
probe = "local"
bin = "pocket-id"

[[targets]]
name = "pocketid"
repo = "other/repo"
probe = "local"
bin = "other"
"#,
        )
        .unwrap();
        assert!(load_raw_config(&dup_alias).is_err());

        let empty_alias = dir.path().join("empty_alias.toml");
        std::fs::write(
            &empty_alias,
            r#"
[[targets]]
name = "app"
aliases = ["  "]
repo = "owner/repo"
probe = "local"
bin = "app"
"#,
        )
        .unwrap();
        assert!(load_raw_config(&empty_alias).is_err());

        let zero_group_timeout = dir.path().join("zero_grp_timeout.toml");
        std::fs::write(
            &zero_group_timeout,
            r#"
[groups.apps]
timeout_secs = 0
"#,
        )
        .unwrap();
        assert!(load_raw_config(&zero_group_timeout).is_err());
    }

    #[test]
    fn compose_ignore_rules_merge_and_validate() {
        let dir = tempdir().unwrap();
        let global_path = dir.path().join("global.toml");
        let local_path = dir.path().join("local.toml");

        std::fs::write(
            &global_path,
            r#"
[compose]
ignore_images = ["fluent-bit-16k:*"]
ignore_paths = ["stacks/legacy"]
"#,
        )
        .unwrap();

        std::fs::write(
            &local_path,
            r#"
[compose]
ignore_images = ["fluent-bit-16k:*", "local-dev/*"]
ignore_paths = ["tmp/compose.yaml"]
"#,
        )
        .unwrap();

        let cli = Cli::try_parse_from(["relwatch", "compose"]).unwrap();
        let resolved =
            resolve_config_from_paths(&cli, None, Some(&local_path), Some(&global_path)).unwrap();
        assert_eq!(
            resolved.compose.ignore_images,
            vec!["fluent-bit-16k:*", "local-dev/*"]
        );
        assert_eq!(
            resolved.compose.ignore_paths,
            vec!["stacks/legacy", "tmp/compose.yaml"]
        );

        let bad_ignore = dir.path().join("bad_ignore.toml");
        std::fs::write(
            &bad_ignore,
            r#"
[compose]
ignore_images = ["   "]
"#,
        )
        .unwrap();
        assert!(load_raw_config(&bad_ignore).is_err());
    }

    #[test]
    fn script_probe_validation_and_inheritance() {
        let dir = tempdir().unwrap();
        let ok_path = dir.path().join("script_ok.toml");
        std::fs::write(
            &ok_path,
            r#"
[groups.scrapers]
probe = "script"

[[targets]]
name = "homepage"
group = "scrapers"
repo = "gethomepage/homepage"
cmd = ["sh", "-c", "echo v0.9.12"]
regex = 'v?([0-9]+\.[0-9]+\.[0-9]+)'

[[targets]]
name = "fallback-app"
repo = "acme/app"
probe = "http"
url = "http://127.0.0.1:9000/version"

[targets.fallback_probe]
probe = "script"
cmd = ["sh", "-c", "echo 1.2.3"]
"#,
        )
        .unwrap();

        let raw = load_raw_config(&ok_path).unwrap();
        assert_eq!(raw.targets[0].probe_spec.probe, ProbeKind::Script);
        assert_eq!(
            raw.targets[0].probe_spec.cmd.as_deref(),
            Some(
                &[
                    "sh".to_string(),
                    "-c".to_string(),
                    "echo v0.9.12".to_string()
                ][..]
            )
        );
        assert_eq!(
            raw.targets[1].fallback_probe.as_ref().map(|fb| fb.probe),
            Some(ProbeKind::Script)
        );

        for (name, toml_body) in [
            (
                "missing_cmd.toml",
                r#"
[[targets]]
name = "bad1"
repo = "acme/app"
probe = "script"
"#,
            ),
            (
                "empty_cmd.toml",
                r#"
[[targets]]
name = "bad2"
repo = "acme/app"
probe = "script"
cmd = []
"#,
            ),
            (
                "blank_program.toml",
                r#"
[[targets]]
name = "bad3"
repo = "acme/app"
probe = "script"
cmd = ["   ", "-c", "echo 1.0.0"]
"#,
            ),
            (
                "bad_fallback.toml",
                r#"
[[targets]]
name = "bad4"
repo = "acme/app"
probe = "local"
bin = "sh"

[targets.fallback_probe]
probe = "script"
cmd = []
"#,
            ),
        ] {
            let p = dir.path().join(name);
            std::fs::write(&p, toml_body).unwrap();
            let err = load_raw_config(&p).unwrap_err();
            assert!(
                err.to_string().contains("requires non-empty 'cmd'"),
                "{name}: {err}"
            );
        }
    }

    #[test]
    fn runtime_upgrade_cmd_placeholders_and_safety_validation() {
        let rendered = render_upgrade_cmd_runtime(
            "uv run scripts/lxc_update.py app --from {installed} --to {version} --tag {tag}",
            "1.2.3",
            "v1.4.0-rc1",
            None,
        )
        .unwrap();
        assert_eq!(
            rendered,
            "uv run scripts/lxc_update.py app --from 1.2.3 --to 1.4.0-rc1 --tag v1.4.0-rc1"
        );

        let with_prefix = render_upgrade_cmd_runtime(
            "tool update --ver {version} --raw {tag}",
            "0.9.0",
            "app-v1.0.0",
            Some("app-"),
        )
        .unwrap();
        assert_eq!(with_prefix, "tool update --ver 1.0.0 --raw app-v1.0.0");

        let passthrough =
            render_upgrade_cmd_runtime("brew upgrade ripgrep", "1.0.0", "bad;rm -rf /", None)
                .unwrap();
        assert_eq!(passthrough, "brew upgrade ripgrep");

        for unsafe_tag in [
            "v1.0.0;rm -rf /",
            "v1.0.0$(whoami)",
            "v1.0.0`id`",
            "v1.0.0\" && echo pwn",
            "v1.0.0 | cat",
            "v1.0.0\necho hi",
            "v1.0.0 %PATH%",
            "-oProxyCommand=evil",
            "   ",
        ] {
            assert!(
                render_upgrade_cmd_runtime("update {tag}", "1.0.0", unsafe_tag, None).is_err(),
                "expected rejection for '{unsafe_tag}'"
            );
            assert!(
                render_upgrade_cmd_runtime("update {version}", "1.0.0", unsafe_tag, None).is_err(),
                "expected rejection for '{unsafe_tag}'"
            );
        }
        assert!(
            render_upgrade_cmd_runtime("update {installed}", "1.0.0;id", "1.1.0", None).is_err()
        );
    }

    #[test]
    fn compose_scan_paths_merge_and_validate() {
        let dir = tempdir().unwrap();
        let global_path = dir.path().join("global.toml");
        let local_path = dir.path().join("local.toml");

        std::fs::write(
            &global_path,
            r#"
[compose]
scan_paths = ["stacks/"]
"#,
        )
        .unwrap();
        std::fs::write(
            &local_path,
            r#"
[compose]
scan_paths = ["stacks/", "docker/"]
"#,
        )
        .unwrap();

        let cli = Cli::try_parse_from(["relwatch", "notify"]).unwrap();
        let resolved =
            resolve_config_from_paths(&cli, None, Some(&local_path), Some(&global_path)).unwrap();
        assert_eq!(resolved.compose.scan_paths, vec!["stacks/", "docker/"]);

        let bad_scan = dir.path().join("bad_scan.toml");
        std::fs::write(
            &bad_scan,
            r#"
[compose]
scan_paths = ["  "]
"#,
        )
        .unwrap();
        assert!(load_raw_config(&bad_scan).is_err());
    }

    #[test]
    fn pct_omitted_vmid_and_cache_ttl_config_resolution() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("relwatch.toml");
        std::fs::write(
            &cfg_path,
            r#"
[defaults]
cache_ttl_secs = 120

[[targets]]
name = "traefik"
repo = "traefik/traefik"
probe = "pct"
node = "pve04"
cmd = ["traefik", "version"]

[[targets]]
name = "vault"
repo = "dani-garcia/vaultwarden"
probe = "pct"
node = "pve04"
hostname = "vaultwarden"
cmd = ["vaultwarden", "--version"]
"#,
        )
        .unwrap();

        let cli = Cli::try_parse_from(["relwatch", "check"]).unwrap();
        let resolved = resolve_config_from_paths(&cli, Some(&cfg_path), None, None).unwrap();
        assert_eq!(resolved.cache_ttl_secs, 120);
        assert_eq!(resolved.targets.len(), 2);
        assert_eq!(resolved.targets[0].probe_spec.vmid, None);
        assert_eq!(resolved.targets[0].probe_spec.hostname, None);
        assert_eq!(
            resolved.targets[1].probe_spec.hostname.as_deref(),
            Some("vaultwarden")
        );

        let cli_ttl = Cli::try_parse_from(["relwatch", "--cache-ttl", "10m", "check"]).unwrap();
        let resolved_ttl =
            resolve_config_from_paths(&cli_ttl, Some(&cfg_path), None, None).unwrap();
        assert_eq!(resolved_ttl.cache_ttl_secs, 600);

        let cli_no_cache =
            Cli::try_parse_from(["relwatch", "--cache-ttl", "10m", "--no-cache", "check"]).unwrap();
        let resolved_no_cache =
            resolve_config_from_paths(&cli_no_cache, Some(&cfg_path), None, None).unwrap();
        assert_eq!(resolved_no_cache.cache_ttl_secs, 0);

        assert!(default_cache_dir().is_some());
    }
}
