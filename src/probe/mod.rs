pub mod compose;
pub mod http;
pub mod local;
pub mod ssh;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::config::{ProbeKind, ProbeSpec, PveExecMode, TargetConfig};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Result of probing a target for its installed version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledVersion {
    pub version: String,
    pub raw: String,
    pub source: String,
}

/// Shared execution context passed to probes.
#[derive(Clone, Debug)]
pub struct ProbeContext {
    pub timeout: Duration,
    pub pve_exec: PveExecMode,
    pub http_client: reqwest::Client,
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
