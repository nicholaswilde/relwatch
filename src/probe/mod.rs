pub mod compose;
pub mod http;
pub mod local;
pub mod ssh;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::OnceCell;

use crate::config::{ProbeKind, ProbeSpec, PveExecMode, TargetConfig};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Result of probing a target for its installed version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledVersion {
    pub version: String,
    pub raw: String,
    pub source: String,
    pub bin_path: Option<String>,
}

/// Shared execution context passed to probes.
#[derive(Clone, Debug)]
pub struct ProbeContext {
    pub timeout: Duration,
    pub pve_exec: PveExecMode,
    pub http_client: reqwest::Client,
    uv_tool_cache: Arc<OnceCell<Vec<local::UvToolEntry>>>,
    path_override: Option<Vec<PathBuf>>,
}

impl ProbeContext {
    /// Construct a new `ProbeContext` with an empty per-run `uv tool list` cache.
    pub fn new(timeout: Duration, pve_exec: PveExecMode, http_client: reqwest::Client) -> Self {
        Self {
            timeout,
            pve_exec,
            http_client,
            uv_tool_cache: Arc::new(OnceCell::new()),
            path_override: None,
        }
    }

    /// Return a clone with an overridden timeout while sharing cached per-run state.
    pub fn with_timeout(&self, timeout: Duration) -> Self {
        Self {
            timeout,
            pve_exec: self.pve_exec,
            http_client: self.http_client.clone(),
            uv_tool_cache: Arc::clone(&self.uv_tool_cache),
            path_override: self.path_override.clone(),
        }
    }

    /// Return a clone with a fresh per-run `uv tool list` cache (for post-upgrade verification).
    pub fn with_fresh_cache(&self) -> Self {
        Self {
            timeout: self.timeout,
            pve_exec: self.pve_exec,
            http_client: self.http_client.clone(),
            uv_tool_cache: Arc::new(OnceCell::new()),
            path_override: self.path_override.clone(),
        }
    }

    /// Pre-populate the cached `uv tool list` entries (for deterministic testing).
    pub fn with_uv_tools(self, entries: Vec<local::UvToolEntry>) -> Self {
        let cell = OnceCell::new();
        let _ = cell.set(entries);
        Self {
            uv_tool_cache: Arc::new(cell),
            ..self
        }
    }

    /// Override `$PATH` lookup directories (for deterministic testing without mutating global env).
    pub fn with_path_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.path_override = Some(dirs);
        self
    }

    /// Return `true` when `$PATH` lookup directories were explicitly overridden.
    pub fn has_path_override(&self) -> bool {
        self.path_override.is_some()
    }

    /// Resolve a binary name against `path_override` (if set) or `$PATH`.
    pub fn resolve_binary(&self, bin: &str) -> Option<PathBuf> {
        match self.path_override {
            Some(ref dirs) => local::resolve_binary_in_paths(bin, dirs),
            None => {
                let path_var = std::env::var_os("PATH")?;
                let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
                local::resolve_binary_in_paths(bin, &dirs)
            }
        }
    }

    /// Return parsed `uv tool list` entries, executing `uv tool list` at most once per run.
    pub async fn uv_tools(&self) -> &[local::UvToolEntry] {
        self.uv_tools_with(|| async {
            let args = vec!["tool".to_string(), "list".to_string()];
            match local::run_command_capture("uv", &args, self.timeout, true).await {
                Ok(out) => local::parse_uv_tool_entries(&out),
                Err(_) => Vec::new(),
            }
        })
        .await
    }

    /// Populate and return cached `uv tool list` entries using a caller-supplied loader.
    pub async fn uv_tools_with<F, Fut>(&self, loader: F) -> &[local::UvToolEntry]
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Vec<local::UvToolEntry>>,
    {
        self.uv_tool_cache.get_or_init(loader).await.as_slice()
    }
}

/// Trait implemented by installed-version probes.
pub trait Probe: Send + Sync {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>>;
}

/// Execute a single `ProbeSpec` with timeout and context.
pub async fn run_probe_spec(
    spec: &ProbeSpec,
    target_name: &str,
    ctx: &ProbeContext,
) -> Result<InstalledVersion, String> {
    match spec.probe {
        ProbeKind::Local => {
            let p = local::LocalProbe {
                name: target_name.to_string(),
                bin: spec.bin.clone().unwrap_or_default(),
                args: spec.args.clone(),
                regex: spec.regex.clone(),
            };
            p.probe(ctx).await
        }
        ProbeKind::Script => {
            let p = local::ScriptProbe {
                cmd: spec.cmd.clone().unwrap_or_default(),
                regex: spec.regex.clone(),
            };
            p.probe(ctx).await
        }
        ProbeKind::Ssh => {
            let p = ssh::SshProbe {
                host: spec.host.clone().unwrap_or_default(),
                user: spec.user.clone(),
                cmd: spec.cmd.clone().unwrap_or_default(),
                regex: spec.regex.clone(),
            };
            p.probe(ctx).await
        }
        ProbeKind::Pct => {
            let p = ssh::PctProbe {
                node: spec.node.clone().unwrap_or_default(),
                vmid: spec.vmid.unwrap_or_default(),
                cmd: spec.cmd.clone().unwrap_or_default(),
                regex: spec.regex.clone(),
            };
            p.probe(ctx).await
        }
        ProbeKind::Http => {
            let p = http::HttpProbe {
                url: spec.url.clone().unwrap_or_default(),
                regex: spec.regex.clone(),
                json_pointer: spec.json_pointer.clone(),
            };
            p.probe(ctx).await
        }
        ProbeKind::Compose => {
            Err("compose targets should be checked via `relwatch compose`".into())
        }
    }
}

/// Probe a configured target, falling back to `fallback_probe` if the primary probe fails.
pub async fn probe_target(
    target: &TargetConfig,
    ctx: &ProbeContext,
) -> Result<InstalledVersion, String> {
    match run_probe_spec(&target.probe_spec, &target.name, ctx).await {
        Ok(found) => Ok(found),
        Err(primary_err) => {
            if let Some(ref fallback) = target.fallback_probe {
                run_probe_spec(fallback, &target.name, ctx)
                    .await
                    .map_err(|fb_err| format!("{primary_err}; fallback failed: {fb_err}"))
            } else {
                Err(primary_err)
            }
        }
    }
}
