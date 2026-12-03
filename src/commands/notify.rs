use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use tokio::sync::Semaphore;

use crate::cli::OutputFormat;
use crate::config::{ProbeKind, ProbeSpec, TargetConfig, UpstreamKind};
use crate::error::{RelwatchError, Result};
use crate::output::{render_notify_rows, NotifyRow, RowStatus};
use crate::probe::local::{infer_upgrade_cmd, lookup_uv_tool};
use crate::probe::{probe_target, ProbeContext};
use crate::upstream::github::{GitHubClient, NotificationThread};
use crate::version::{compare_version_order, compare_versions, is_prerelease_tag};

pub struct NotifyOptions<'a> {
    pub all: bool,
    pub group: Option<&'a str>,
    pub mark_read: bool,
    pub mark_read_all: bool,
    pub discover_local: bool,
    pub concurrency: usize,
    pub output: OutputFormat,
    pub outdated_only: bool,
    pub fail_on_outdated: bool,
    pub fail_on_error: bool,
    pub include_prereleases: bool,
}

struct DedupTarget {
    target_idx: usize,
    repo_full_name: String,
    best_version: std::result::Result<String, String>,
    best_updated_at: Option<String>,
    all_thread_ids: Vec<String>,
    resolved_thread_ids: Vec<String>,
}

fn push_unique_id(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|existing| existing == id) {
        list.push(id.to_string());
    }
}

fn should_replace_candidate(
    current: &std::result::Result<String, String>,
    current_updated_at: &Option<String>,
    cand: &std::result::Result<String, String>,
    cand_updated_at: &Option<String>,
    tag_prefix: Option<&str>,
) -> bool {
    match (current, cand) {
        (Err(_), Ok(_)) => true,
        (Ok(_), Err(_)) => false,
        (Ok(cur), Ok(new)) => match compare_version_order(new, cur, tag_prefix) {
            Some(Ordering::Greater) => true,
            Some(Ordering::Less) => false,
            Some(Ordering::Equal) | None => cand_updated_at > current_updated_at,
        },
        (Err(_), Err(_)) => cand_updated_at > current_updated_at,
    }
}

async fn resolve_notify_upgrade_cmd(
    target: &TargetConfig,
    bin_path: Option<&str>,
    installed_source: Option<&str>,
    probe_ctx: &ProbeContext,
) -> String {
    if let Some(ref explicit) = target.upgrade_cmd {
        if !explicit.trim().is_empty() {
            return explicit.clone();
        }
    }
    if target.probe_spec.probe != ProbeKind::Local {
        return String::new();
    }
    let bin = target
        .probe_spec
        .bin
        .as_deref()
        .unwrap_or(target.name.as_str());
    if installed_source != Some("uv-tool") {
        if let Some(cmd) = infer_upgrade_cmd(&target.name, bin, bin_path, installed_source, &[]) {
            return cmd;
        }
    }
    let uv_tools = probe_ctx.uv_tools().await;
    infer_upgrade_cmd(&target.name, bin, bin_path, installed_source, uv_tools).unwrap_or_default()
}

fn local_bin_path(target: &TargetConfig, probe_ctx: &ProbeContext) -> Option<String> {
    if target.probe_spec.probe != ProbeKind::Local {
        return None;
    }
    target
        .probe_spec
        .bin
        .as_deref()
        .and_then(|bin| probe_ctx.resolve_binary(bin))
        .map(|p| p.display().to_string())
}

/// Execute `relwatch notify` to match GitHub release notifications against installed targets.
pub async fn execute_notify(
    all_targets: &[TargetConfig],
    opts: NotifyOptions<'_>,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    out: &mut dyn Write,
) -> Result<()> {
    let mut all_configured_repos: HashSet<String> = HashSet::new();
    let mut effective_targets: Vec<TargetConfig> = all_targets.to_vec();
    let mut targets_by_repo: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, target) in effective_targets.iter().enumerate() {
        if let Some(ref repo) = target.repo {
            let repo_key = repo.to_ascii_lowercase();
            all_configured_repos.insert(repo_key.clone());
            if opts
                .group
                .is_none_or(|g| target.group.as_deref() == Some(g))
            {
                targets_by_repo.entry(repo_key).or_default().push(idx);
            }
        }
    }

    let threads = github
        .fetch_release_threads(opts.all)
        .await
        .map_err(RelwatchError::Upstream)?;

    if opts.discover_local && opts.group.is_none_or(|g| g == "local") {
        let mut discovered_repos: HashSet<String> = HashSet::new();
        for thread in &threads {
            let repo_key = thread.repository.full_name.to_ascii_lowercase();
            if all_configured_repos.contains(&repo_key)
                || !discovered_repos.insert(repo_key.clone())
            {
                continue;
            }
            let Some(repo_name) = thread
                .repository
                .full_name
                .split('/')
                .nth(1)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let lower_name = repo_name.to_ascii_lowercase();
            let matched_bin = if probe_ctx.resolve_binary(repo_name).is_some() {
                Some(repo_name.to_string())
            } else if lower_name != repo_name && probe_ctx.resolve_binary(&lower_name).is_some() {
                Some(lower_name)
            } else {
                let uv_tools = probe_ctx.uv_tools().await;
                lookup_uv_tool(uv_tools, repo_name, repo_name).map(|_| repo_name.to_string())
            };

            if let Some(bin_name) = matched_bin {
                let idx = effective_targets.len();
                effective_targets.push(TargetConfig {
                    name: bin_name.clone(),
                    aliases: Vec::new(),
                    group: Some("local".to_string()),
                    repo: Some(thread.repository.full_name.clone()),
                    image: None,
                    upstream: UpstreamKind::Release,
                    tag_prefix: None,
                    probe_spec: ProbeSpec {
                        probe: ProbeKind::Local,
                        bin: Some(bin_name),
                        args: None,
                        host: None,
                        user: None,
                        node: None,
                        vmid: None,
                        cmd: None,
                        url: None,
                        regex: None,
                        json_pointer: None,
                    },
                    timeout_secs: None,
                    upgrade_cmd: None,
                    fallback_probe: None,
                });
                targets_by_repo.entry(repo_key).or_default().push(idx);
            }
        }
    }

    let matched_threads: Vec<NotificationThread> = threads
        .into_iter()
        .filter(|t| targets_by_repo.contains_key(&t.repository.full_name.to_ascii_lowercase()))
        .collect();

    let semaphore = Arc::new(Semaphore::new(opts.concurrency.max(1)));
    let resolve_tasks = matched_threads.into_iter().map(|thread| {
        let sem = Arc::clone(&semaphore);
        async move {
            let _permit = sem.acquire().await;
            let release_res = github.resolve_notification_release(&thread).await;
            (thread, release_res)
        }
    });
    let resolved = join_all(resolve_tasks).await;

    let mut deduped: Vec<DedupTarget> = Vec::new();
    let mut index_by_target: HashMap<usize, usize> = HashMap::new();

    for (thread, release_res) in resolved {
        let repo_key = thread.repository.full_name.to_ascii_lowercase();
        let Some(target_indices) = targets_by_repo.get(&repo_key) else {
            continue;
        };

        for &target_idx in target_indices {
            let version_res = match release_res {
                Ok(ref rel) => {
                    let prefix = effective_targets[target_idx].tag_prefix.as_deref();
                    let stripped = prefix
                        .and_then(|p| rel.version.strip_prefix(p))
                        .unwrap_or(rel.version.as_str());
                    if rel.draft
                        || (!opts.include_prereleases
                            && (rel.prerelease || is_prerelease_tag(stripped)))
                    {
                        continue;
                    }
                    Ok(rel.version.clone())
                }
                Err(ref err) => Err(err.clone()),
            };

            if let Some(&pos) = index_by_target.get(&target_idx) {
                let entry = &mut deduped[pos];
                push_unique_id(&mut entry.all_thread_ids, &thread.id);
                if version_res.is_ok() {
                    push_unique_id(&mut entry.resolved_thread_ids, &thread.id);
                }
                let tag_prefix = effective_targets[target_idx].tag_prefix.as_deref();
                if should_replace_candidate(
                    &entry.best_version,
                    &entry.best_updated_at,
                    &version_res,
                    &thread.updated_at,
                    tag_prefix,
                ) {
                    entry.best_version = version_res.clone();
                    entry.best_updated_at = thread.updated_at.clone();
                }
            } else {
                let mut all_thread_ids = Vec::new();
                push_unique_id(&mut all_thread_ids, &thread.id);
                let mut resolved_thread_ids = Vec::new();
                if version_res.is_ok() {
                    push_unique_id(&mut resolved_thread_ids, &thread.id);
                }
                let pos = deduped.len();
                index_by_target.insert(target_idx, pos);
                deduped.push(DedupTarget {
                    target_idx,
                    repo_full_name: thread.repository.full_name.clone(),
                    best_version: version_res.clone(),
                    best_updated_at: thread.updated_at.clone(),
                    all_thread_ids,
                    resolved_thread_ids,
                });
            }
        }
    }

    let probe_tasks = deduped.into_iter().map(|entry| {
        let sem = Arc::clone(&semaphore);
        let target = &effective_targets[entry.target_idx];
        async move {
            let node = target.probe_spec.node.clone();
            let vmid = target.probe_spec.vmid;
            let row = match entry.best_version {
                Ok(version) => {
                    let _permit = sem.acquire().await;
                    let target_ctx = target
                        .timeout_secs
                        .map(|secs| probe_ctx.with_timeout(Duration::from_secs(secs)));
                    match probe_target(target, target_ctx.as_ref().unwrap_or(probe_ctx)).await {
                        Ok(installed) => {
                            let cmp = compare_versions(
                                &installed.version,
                                &version,
                                target.upstream,
                                target.tag_prefix.as_deref(),
                            );
                            let bin_path = installed.bin_path.clone();
                            let upgrade_cmd = resolve_notify_upgrade_cmd(
                                target,
                                bin_path.as_deref(),
                                Some(installed.source.as_str()),
                                probe_ctx,
                            )
                            .await;
                            NotifyRow {
                                name: target.name.clone(),
                                repo: entry.repo_full_name,
                                node,
                                vmid,
                                bin_path,
                                installed: installed.version,
                                notified: version,
                                status: RowStatus::from(cmp),
                                upgrade_cmd,
                            }
                        }
                        Err(err) => {
                            let bin_path = local_bin_path(target, probe_ctx);
                            let upgrade_cmd = resolve_notify_upgrade_cmd(
                                target,
                                bin_path.as_deref(),
                                None,
                                probe_ctx,
                            )
                            .await;
                            NotifyRow {
                                name: target.name.clone(),
                                repo: entry.repo_full_name,
                                node,
                                vmid,
                                bin_path,
                                installed: format!("error: {err}"),
                                notified: version,
                                status: RowStatus::Error,
                                upgrade_cmd,
                            }
                        }
                    }
                }
                Err(err) => {
                    let bin_path = local_bin_path(target, probe_ctx);
                    let upgrade_cmd =
                        resolve_notify_upgrade_cmd(target, bin_path.as_deref(), None, probe_ctx)
                            .await;
                    NotifyRow {
                        name: target.name.clone(),
                        repo: entry.repo_full_name,
                        node,
                        vmid,
                        bin_path,
                        installed: "-".to_string(),
                        notified: format!("error: {err}"),
                        status: RowStatus::Error,
                        upgrade_cmd,
                    }
                }
            };
            (row, entry.all_thread_ids, entry.resolved_thread_ids)
        }
    });

    let completed = join_all(probe_tasks).await;

    if opts.mark_read_all {
        let mut to_mark = Vec::new();
        let mut seen = HashSet::new();
        for (_, all_ids, _) in &completed {
            for id in all_ids {
                if seen.insert(id.clone()) {
                    to_mark.push(id.clone());
                }
            }
        }
        let mark_tasks = to_mark.into_iter().map(|tid| {
            let sem = Arc::clone(&semaphore);
            async move {
                let _permit = sem.acquire().await;
                let _ = github.mark_notification_read(&tid).await;
            }
        });
        join_all(mark_tasks).await;
    } else if opts.mark_read {
        let mut thread_eligible: HashMap<String, bool> = HashMap::new();
        for (row, all_ids, resolved_ids) in &completed {
            let row_ok = matches!(row.status, RowStatus::UpToDate | RowStatus::Ahead);
            for id in all_ids {
                let ok_for_entry = row_ok && resolved_ids.iter().any(|r| r == id);
                thread_eligible
                    .entry(id.clone())
                    .and_modify(|e| *e &= ok_for_entry)
                    .or_insert(ok_for_entry);
            }
        }
        let mark_tasks = thread_eligible
            .into_iter()
            .filter_map(|(tid, eligible)| eligible.then_some(tid))
            .map(|tid| {
                let sem = Arc::clone(&semaphore);
                async move {
                    let _permit = sem.acquire().await;
                    let _ = github.mark_notification_read(&tid).await;
                }
            });
        join_all(mark_tasks).await;
    }

    let all_rows: Vec<NotifyRow> = completed.into_iter().map(|(row, _, _)| row).collect();
    let has_errors = all_rows.iter().any(|r| r.status == RowStatus::Error);
    let has_outdated = all_rows
        .iter()
        .any(|r| matches!(r.status, RowStatus::Outdated | RowStatus::Floating));

    let visible_rows: Vec<NotifyRow> = if opts.outdated_only {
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

    render_notify_rows(&visible_rows, opts.output, out)?;

    if opts.fail_on_error && has_errors {
        return Err(RelwatchError::TargetErrorsFound);
    }
    if opts.fail_on_outdated && has_outdated {
        return Err(RelwatchError::OutdatedFound);
    }

    Ok(())
}
