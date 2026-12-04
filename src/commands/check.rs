use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use tokio::sync::Semaphore;

use crate::cli::OutputFormat;
use crate::config::{render_upgrade_cmd_runtime, TargetConfig, UpstreamKind};
use crate::error::{RelwatchError, Result};
use crate::output::{render_check_rows, CheckRow, RowStatus};
use crate::probe::compose::{extract_tag_flavor, parse_image_ref};
use crate::probe::{probe_target, InstalledVersion, ProbeContext};
use crate::upstream::github::GitHubClient;
use crate::upstream::oci::OciClient;
use crate::upstream::{Upstream, UpstreamCache, UpstreamKey};
use crate::version::{compare_versions, is_prerelease_tag};

pub struct CheckOptions<'a> {
    pub targets: &'a [String],
    pub group: Option<&'a str>,
    pub node: Option<&'a str>,
    pub concurrency: usize,
    pub output: OutputFormat,
    pub outdated_only: bool,
    pub fail_on_outdated: bool,
    pub fail_on_error: bool,
    pub include_prereleases: bool,
}

/// Result of evaluating a single configured target.
pub(crate) struct EvaluatedTarget<'a> {
    pub target: &'a TargetConfig,
    pub row: CheckRow,
    pub installed_meta: Option<InstalledVersion>,
}

/// Evaluate configured targets concurrently and return `EvaluatedTarget` results.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn evaluate_targets<'a>(
    all_targets: &'a [TargetConfig],
    targets: &[String],
    group: Option<&str>,
    node: Option<&str>,
    concurrency: usize,
    include_prereleases: bool,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    oci: &OciClient,
) -> Vec<EvaluatedTarget<'a>> {
    let selected: Vec<&TargetConfig> = all_targets
        .iter()
        .filter(|t| {
            if !targets.is_empty() && !targets.iter().any(|sel| t.matches_selector(sel)) {
                return false;
            }
            if let Some(g) = group {
                if t.group.as_deref() != Some(g) {
                    return false;
                }
            }
            if let Some(n) = node {
                if t.probe_spec.node.as_deref() != Some(n) {
                    return false;
                }
            }
            true
        })
        .collect();

    let semaphore = Arc::new(Semaphore::new(concurrency.max(1)));
    let cache = Arc::new(UpstreamCache::new());

    let tasks = selected.into_iter().map(|target| {
        let sem = Arc::clone(&semaphore);
        let cache = Arc::clone(&cache);
        async move {
            let _permit = sem
                .acquire()
                .await
                .map_err(|e| format!("semaphore closed: {e}"));
            if let Err(err) = _permit {
                return EvaluatedTarget {
                    target,
                    row: CheckRow {
                        name: target.name.clone(),
                        group: target.group.clone().unwrap_or_default(),
                        node: target.probe_spec.node.clone(),
                        vmid: target.probe_spec.vmid,
                        upstream_kind: target.upstream,
                        installed: "-".to_string(),
                        upstream: "-".to_string(),
                        status: RowStatus::Error,
                        notes: err,
                    },
                    installed_meta: None,
                };
            }

            let target_ctx = target
                .timeout_secs
                .map(|secs| probe_ctx.with_timeout(Duration::from_secs(secs)));
            let probe_fut = probe_target(target, target_ctx.as_ref().unwrap_or(probe_ctx));
            let upstream_fut =
                lookup_target_upstream(target, include_prereleases, &cache, github, oci);
            let (probe_res, upstream_res) = tokio::join!(probe_fut, upstream_fut);

            let (installed_res, installed_meta) = match probe_res {
                Ok(v) => {
                    let ver = v.version.clone();
                    (Ok(ver), Some(v))
                }
                Err(e) => (Err(e), None),
            };

            let mut row = build_check_row(target, installed_res, upstream_res.map(|u| u.version));
            if row.vmid.is_none() {
                if let Some(ref meta) = installed_meta {
                    row.vmid = parse_pct_source_vmid(&meta.source);
                }
            }
            EvaluatedTarget {
                target,
                row,
                installed_meta,
            }
        }
    });

    join_all(tasks).await
}

/// Execute `relwatch check` against configured targets using injected clients/context.
pub async fn execute_check(
    all_targets: &[TargetConfig],
    opts: CheckOptions<'_>,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    oci: &OciClient,
    out: &mut dyn Write,
) -> Result<()> {
    let all_rows: Vec<CheckRow> = evaluate_targets(
        all_targets,
        opts.targets,
        opts.group,
        opts.node,
        opts.concurrency,
        opts.include_prereleases,
        probe_ctx,
        github,
        oci,
    )
    .await
    .into_iter()
    .map(|et| et.row)
    .collect();
    let has_errors = all_rows.iter().any(|r| r.status == RowStatus::Error);
    let has_outdated = all_rows
        .iter()
        .any(|r| matches!(r.status, RowStatus::Outdated | RowStatus::Floating));

    let visible_rows: Vec<CheckRow> = if opts.outdated_only {
        all_rows
            .into_iter()
            .filter(|r| {
                matches!(
                    r.status,
                    RowStatus::Outdated | RowStatus::Floating | RowStatus::Error
                )
            })
            .collect()
    } else {
        all_rows
    };

    render_check_rows(&visible_rows, opts.output, out)?;

    if opts.fail_on_error && has_errors {
        return Err(RelwatchError::TargetErrorsFound);
    }
    if opts.fail_on_outdated && has_outdated {
        return Err(RelwatchError::OutdatedFound);
    }

    Ok(())
}

async fn lookup_target_upstream(
    target: &TargetConfig,
    include_prereleases: bool,
    cache: &UpstreamCache,
    github: &GitHubClient,
    oci: &OciClient,
) -> std::result::Result<crate::upstream::UpstreamRelease, String> {
    match target.upstream {
        UpstreamKind::Oci => {
            let raw_img = target
                .image
                .as_deref()
                .or(target.repo.as_deref())
                .ok_or_else(|| "missing image/repo for OCI target".to_string())?;
            let parsed = parse_image_ref(raw_img)
                .ok_or_else(|| format!("invalid OCI image reference: '{raw_img}'"))?;
            let allow_prereleases =
                include_prereleases || parsed.tag.as_deref().is_some_and(is_prerelease_tag);
            let flavor = parsed.tag.as_deref().and_then(extract_tag_flavor);
            let key = UpstreamKey {
                provider: format!(
                    "{}:{}",
                    if allow_prereleases { "oci-pre" } else { "oci" },
                    flavor.as_deref().unwrap_or("")
                ),
                identifier: format!("{}/{}", parsed.registry, parsed.repository),
                mode: UpstreamKind::Oci,
            };
            cache
                .get_or_fetch(key, || {
                    oci.latest_tag_for_flavor(
                        &parsed.registry,
                        &parsed.repository,
                        allow_prereleases,
                        flavor.as_deref(),
                    )
                })
                .await
        }
        mode => {
            let repo = target
                .repo
                .as_deref()
                .ok_or_else(|| "missing repo for GitHub target".to_string())?;
            let prefix = target.tag_prefix.as_deref();
            let key = UpstreamKey {
                provider: format!("github:{include_prereleases}:{}", prefix.unwrap_or("")),
                identifier: repo.to_ascii_lowercase(),
                mode,
            };
            cache
                .get_or_fetch(key, || async move {
                    match mode {
                        UpstreamKind::Release => {
                            github
                                .latest_release_filtered(repo, prefix, include_prereleases)
                                .await
                        }
                        UpstreamKind::Tag => {
                            github
                                .latest_tag_filtered(repo, prefix, include_prereleases)
                                .await
                        }
                        UpstreamKind::Commit => github.fetch_latest(repo, mode).await,
                        UpstreamKind::Oci => unreachable!(),
                    }
                })
                .await
        }
    }
}

fn parse_pct_source_vmid(source: &str) -> Option<u32> {
    let rest = source.strip_prefix("pct:")?;
    let (_, vmid_str) = rest.rsplit_once('/')?;
    vmid_str.parse::<u32>().ok()
}

fn build_check_row(
    target: &TargetConfig,
    installed_res: std::result::Result<String, String>,
    upstream_res: std::result::Result<String, String>,
) -> CheckRow {
    let group = target.group.clone().unwrap_or_default();
    let node = target.probe_spec.node.clone();
    let vmid = target.probe_spec.vmid;
    let upstream_kind = target.upstream;
    match (installed_res, upstream_res) {
        (Ok(installed), Ok(upstream)) => {
            let cmp = compare_versions(
                &installed,
                &upstream,
                target.upstream,
                target.tag_prefix.as_deref(),
            );
            let status = RowStatus::from(cmp);
            let notes = if status == RowStatus::Outdated {
                target
                    .upgrade_cmd
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|tmpl| {
                        match render_upgrade_cmd_runtime(
                            tmpl,
                            &installed,
                            &upstream,
                            target.tag_prefix.as_deref(),
                        ) {
                            Ok(cmd) => cmd,
                            Err(err) => format!("unsafe upgrade_cmd: {err}"),
                        }
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            CheckRow {
                name: target.name.clone(),
                group,
                node,
                vmid,
                upstream_kind,
                installed,
                upstream,
                status,
                notes,
            }
        }
        (Err(probe_err), Ok(upstream)) => CheckRow {
            name: target.name.clone(),
            group,
            node,
            vmid,
            upstream_kind,
            installed: "-".to_string(),
            upstream,
            status: RowStatus::Error,
            notes: probe_err,
        },
        (Ok(installed), Err(up_err)) => CheckRow {
            name: target.name.clone(),
            group,
            node,
            vmid,
            upstream_kind,
            installed,
            upstream: "-".to_string(),
            status: RowStatus::Error,
            notes: up_err,
        },
        (Err(probe_err), Err(up_err)) => CheckRow {
            name: target.name.clone(),
            group,
            node,
            vmid,
            upstream_kind,
            installed: "-".to_string(),
            upstream: "-".to_string(),
            status: RowStatus::Error,
            notes: format!("{probe_err}; {up_err}"),
        },
    }
}
