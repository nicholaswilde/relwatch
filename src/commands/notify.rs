use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use tokio::sync::Semaphore;

use crate::cli::OutputFormat;
use crate::commands::upgrade::{resolve_target_upgrade_cmd, run_upgrade_shell_command};
use crate::config::{render_upgrade_cmd_runtime, ProbeKind, ProbeSpec, TargetConfig, UpstreamKind};
use crate::error::{RelwatchError, Result};
use crate::output::{render_notify_rows, NotifyRow, RowStatus};
use crate::probe::compose::{
    extract_tag_flavor, ghcr_repo_slug, scan_compose_files, should_ignore_compose_image,
    ComposeImage,
};
use crate::probe::local::lookup_uv_tool;
use crate::probe::{probe_target, ProbeContext};
use crate::upstream::github::{GitHubClient, NotificationThread};
use crate::version::{compare_version_order, compare_versions, is_prerelease_tag};

pub struct NotifyOptions<'a> {
    pub all: bool,
    pub group: Option<&'a str>,
    pub mark_read: bool,
    pub mark_read_all: bool,
    pub discover_local: bool,
    pub upgrade: bool,
    pub dry_run: bool,
    pub yes: bool,
    pub compose_scan_paths: &'a [PathBuf],
    pub compose_ignore_images: &'a [String],
    pub compose_ignore_paths: &'a [String],
    pub concurrency: usize,
    pub output: OutputFormat,
    pub outdated_only: bool,
    pub fail_on_outdated: bool,
    pub fail_on_error: bool,
    pub include_prereleases: bool,
}

enum NotifyEntryTarget {
    Configured(Box<TargetConfig>),
    Compose { name: String, image: ComposeImage },
}

impl NotifyEntryTarget {
    fn tag_prefix(&self) -> Option<&str> {
        match self {
            Self::Configured(t) => t.tag_prefix.as_deref(),
            Self::Compose { .. } => None,
        }
    }
}

struct CompletedNotifyEntry {
    row: NotifyRow,
    all_thread_ids: Vec<String>,
    resolved_thread_ids: Vec<String>,
    upgrade_cmd_err: Option<String>,
    upgraded_ok: bool,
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

fn short_digest(digest: &str) -> String {
    if digest.len() > 19 {
        format!("{}...", &digest[..19])
    } else {
        digest.to_string()
    }
}

fn strip_non_prerelease_compose_flavor<'a>(tag: &'a str, notified: &str) -> &'a str {
    if extract_tag_flavor(notified).is_some() {
        return tag;
    }
    let Some(flavor) = extract_tag_flavor(tag) else {
        return tag;
    };
    if tag.len() <= flavor.len() + 1 {
        return tag;
    }
    let prefix_end = tag.len() - flavor.len();
    if !tag.is_char_boundary(prefix_end) {
        return tag;
    }
    let sep = tag.as_bytes()[prefix_end - 1];
    if (sep == b'-' || sep == b'_') && tag[prefix_end..].eq_ignore_ascii_case(&flavor) {
        &tag[..prefix_end - 1]
    } else {
        tag
    }
}

fn compose_entry_display_name(
    img: &ComposeImage,
    service_counts: &HashMap<String, usize>,
) -> String {
    if service_counts.get(&img.service).copied().unwrap_or(0) > 1 {
        if let Some(parent) = img
            .file
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            return format!("{parent}/{}", img.service);
        }
    }
    img.service.clone()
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
    let is_interactive = io::stdin().is_terminal();
    let mut stdin = io::stdin().lock();
    execute_notify_with_io(
        all_targets,
        opts,
        probe_ctx,
        github,
        &mut stdin,
        is_interactive,
        out,
    )
    .await
}

/// Execute `relwatch notify` with injected reader/TTY state for deterministic testing.
#[allow(clippy::too_many_arguments)]
pub async fn execute_notify_with_io(
    all_targets: &[TargetConfig],
    opts: NotifyOptions<'_>,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    input: &mut dyn BufRead,
    is_interactive: bool,
    out: &mut dyn Write,
) -> Result<()> {
    let mut all_configured_repos: HashSet<String> = HashSet::new();
    let mut effective_targets: Vec<NotifyEntryTarget> = Vec::with_capacity(all_targets.len());
    let mut targets_by_repo: HashMap<String, Vec<usize>> = HashMap::new();
    for target in all_targets {
        let idx = effective_targets.len();
        effective_targets.push(NotifyEntryTarget::Configured(Box::new(target.clone())));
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

    if !opts.compose_scan_paths.is_empty() && opts.group.is_none_or(|g| g == "compose") {
        let compose_entries: Vec<(String, ComposeImage)> =
            scan_compose_files(opts.compose_scan_paths)?
                .into_iter()
                .filter(|img| {
                    !should_ignore_compose_image(
                        img,
                        opts.compose_ignore_images,
                        opts.compose_ignore_paths,
                    )
                })
                .filter_map(|img| {
                    let slug = ghcr_repo_slug(&img)?;
                    if all_configured_repos.contains(&slug.to_ascii_lowercase()) {
                        return None;
                    }
                    Some((slug, img))
                })
                .collect();

        let mut service_counts: HashMap<String, usize> = HashMap::new();
        for (_, img) in &compose_entries {
            *service_counts.entry(img.service.clone()).or_insert(0) += 1;
        }

        for (slug, img) in compose_entries {
            let repo_key = slug.to_ascii_lowercase();
            let name = compose_entry_display_name(&img, &service_counts);
            let idx = effective_targets.len();
            effective_targets.push(NotifyEntryTarget::Compose { name, image: img });
            targets_by_repo.entry(repo_key).or_default().push(idx);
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
                effective_targets.push(NotifyEntryTarget::Configured(Box::new(TargetConfig {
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
                        hostname: None,
                        cmd: None,
                        url: None,
                        regex: None,
                        json_pointer: None,
                    },
                    timeout_secs: None,
                    upgrade_cmd: None,
                    fallback_probe: None,
                })));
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
            let tag_prefix = effective_targets[target_idx].tag_prefix();
            let version_res = match release_res {
                Ok(ref rel) => {
                    let stripped = tag_prefix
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
        let target_entry = &effective_targets[entry.target_idx];
        async move {
            let (row, upgrade_cmd_err) = match target_entry {
                NotifyEntryTarget::Configured(target) => {
                    let node = target.probe_spec.node.clone();
                    let vmid = target.probe_spec.vmid;
                    match entry.best_version {
                        Ok(version) => {
                            let _permit = sem.acquire().await;
                            let target_ctx = target
                                .timeout_secs
                                .map(|secs| probe_ctx.with_timeout(Duration::from_secs(secs)));
                            match probe_target(target, target_ctx.as_ref().unwrap_or(probe_ctx))
                                .await
                            {
                                Ok(installed) => {
                                    let cmp = compare_versions(
                                        &installed.version,
                                        &version,
                                        target.upstream,
                                        target.tag_prefix.as_deref(),
                                    );
                                    let bin_path = installed.bin_path.clone();
                                    let raw_cmd = resolve_target_upgrade_cmd(
                                        target,
                                        bin_path.as_deref(),
                                        Some(installed.source.as_str()),
                                        probe_ctx,
                                    )
                                    .await;
                                    let (upgrade_cmd, cmd_err) = match raw_cmd {
                                        Some(raw) => match render_upgrade_cmd_runtime(
                                            &raw,
                                            &installed.version,
                                            &version,
                                            target.tag_prefix.as_deref(),
                                        ) {
                                            Ok(cmd) => (cmd, None),
                                            Err(err) => (String::new(), Some(err)),
                                        },
                                        None => (String::new(), None),
                                    };
                                    (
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
                                        },
                                        cmd_err,
                                    )
                                }
                                Err(err) => {
                                    let bin_path = local_bin_path(target, probe_ctx);
                                    let upgrade_cmd = resolve_target_upgrade_cmd(
                                        target,
                                        bin_path.as_deref(),
                                        None,
                                        probe_ctx,
                                    )
                                    .await
                                    .unwrap_or_default();
                                    (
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
                                        },
                                        None,
                                    )
                                }
                            }
                        }
                        Err(err) => {
                            let bin_path = local_bin_path(target, probe_ctx);
                            let upgrade_cmd = resolve_target_upgrade_cmd(
                                target,
                                bin_path.as_deref(),
                                None,
                                probe_ctx,
                            )
                            .await
                            .unwrap_or_default();
                            (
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
                                },
                                None,
                            )
                        }
                    }
                }
                NotifyEntryTarget::Compose { name, image } => match entry.best_version {
                    Ok(version) => {
                        let (installed, status) = if image.is_floating {
                            (
                                image
                                    .tag
                                    .clone()
                                    .unwrap_or_else(|| "<untagged>".to_string()),
                                RowStatus::Floating,
                            )
                        } else if let Some(ref tag) = image.tag {
                            let comparable = strip_non_prerelease_compose_flavor(tag, &version);
                            let cmp =
                                compare_versions(comparable, &version, UpstreamKind::Oci, None);
                            (tag.clone(), RowStatus::from(cmp))
                        } else if let Some(ref digest) = image.digest {
                            (short_digest(digest), RowStatus::Unknown)
                        } else {
                            ("<untagged>".to_string(), RowStatus::Floating)
                        };
                        (
                            NotifyRow {
                                name: name.clone(),
                                repo: entry.repo_full_name,
                                node: None,
                                vmid: None,
                                bin_path: None,
                                installed,
                                notified: version,
                                status,
                                upgrade_cmd: String::new(),
                            },
                            None,
                        )
                    }
                    Err(err) => (
                        NotifyRow {
                            name: name.clone(),
                            repo: entry.repo_full_name,
                            node: None,
                            vmid: None,
                            bin_path: None,
                            installed: "-".to_string(),
                            notified: format!("error: {err}"),
                            status: RowStatus::Error,
                            upgrade_cmd: String::new(),
                        },
                        None,
                    ),
                },
            };

            CompletedNotifyEntry {
                row,
                all_thread_ids: entry.all_thread_ids,
                resolved_thread_ids: entry.resolved_thread_ids,
                upgrade_cmd_err,
                upgraded_ok: false,
            }
        }
    });

    let mut completed = join_all(probe_tasks).await;

    if opts.upgrade {
        return run_notify_upgrade_mode(
            &mut completed,
            &opts,
            github,
            &semaphore,
            input,
            is_interactive,
            out,
        )
        .await;
    }

    mark_notifications_read(&completed, &opts, github, &semaphore).await;

    let all_rows: Vec<NotifyRow> = completed.into_iter().map(|entry| entry.row).collect();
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

async fn mark_notifications_read(
    completed: &[CompletedNotifyEntry],
    opts: &NotifyOptions<'_>,
    github: &GitHubClient,
    semaphore: &Arc<Semaphore>,
) {
    if opts.mark_read_all {
        let mut to_mark = Vec::new();
        let mut seen = HashSet::new();
        for entry in completed {
            for id in &entry.all_thread_ids {
                if seen.insert(id.clone()) {
                    to_mark.push(id.clone());
                }
            }
        }
        let mark_tasks = to_mark.into_iter().map(|tid| {
            let sem = Arc::clone(semaphore);
            async move {
                let _permit = sem.acquire().await;
                let _ = github.mark_notification_read(&tid).await;
            }
        });
        join_all(mark_tasks).await;
    } else if opts.mark_read {
        let mut thread_eligible: HashMap<String, bool> = HashMap::new();
        for entry in completed {
            let row_ok = matches!(entry.row.status, RowStatus::UpToDate | RowStatus::Ahead)
                || entry.upgraded_ok;
            for id in &entry.all_thread_ids {
                let ok_for_entry = row_ok && entry.resolved_thread_ids.iter().any(|r| r == id);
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
                let sem = Arc::clone(semaphore);
                async move {
                    let _permit = sem.acquire().await;
                    let _ = github.mark_notification_read(&tid).await;
                }
            });
        join_all(mark_tasks).await;
    }
}

async fn run_notify_upgrade_mode(
    completed: &mut [CompletedNotifyEntry],
    opts: &NotifyOptions<'_>,
    github: &GitHubClient,
    semaphore: &Arc<Semaphore>,
    input: &mut dyn BufRead,
    is_interactive: bool,
    out: &mut dyn Write,
) -> Result<()> {
    let mut has_errors = false;
    let mut failed = 0usize;
    let mut skipped_no_cmd: Vec<usize> = Vec::new();
    let mut actionable: Vec<usize> = Vec::new();

    for (idx, entry) in completed.iter().enumerate() {
        match entry.row.status {
            RowStatus::Error => {
                has_errors = true;
                let err_msg = if entry.row.installed.starts_with("error: ") {
                    &entry.row.installed
                } else {
                    &entry.row.notified
                };
                writeln!(out, "Error checking {}: {}", entry.row.name, err_msg)?;
            }
            RowStatus::Outdated => {
                if let Some(ref reason) = entry.upgrade_cmd_err {
                    writeln!(
                        out,
                        "Failed to prepare upgrade command for {}: {reason}",
                        entry.row.name
                    )?;
                    failed += 1;
                } else if !entry.row.upgrade_cmd.trim().is_empty() {
                    actionable.push(idx);
                } else {
                    skipped_no_cmd.push(idx);
                }
            }
            _ => {}
        }
    }

    for &idx in &skipped_no_cmd {
        let row = &completed[idx].row;
        writeln!(
            out,
            "Skipping {} ({} -> {}): no upgrade_cmd configured",
            row.name, row.installed, row.notified
        )?;
    }

    if opts.dry_run {
        if actionable.is_empty() && skipped_no_cmd.is_empty() && failed == 0 {
            if completed.is_empty() {
                writeln!(out, "No matching release notifications found.")?;
            } else if has_errors {
                writeln!(out, "No outdated targets found.")?;
            } else {
                writeln!(out, "All matched targets are up to date.")?;
            }
        }
        for &idx in &actionable {
            let row = &completed[idx].row;
            writeln!(
                out,
                "[dry-run] {} ({} -> {}): {}",
                row.name, row.installed, row.notified, row.upgrade_cmd
            )?;
        }
        let has_any_outdated = completed
            .iter()
            .any(|e| matches!(e.row.status, RowStatus::Outdated | RowStatus::Floating));
        return finalize_notify_upgrade_exit(has_errors, has_any_outdated, failed, opts);
    }

    if !actionable.is_empty() && !opts.yes && !is_interactive {
        return Err(RelwatchError::Other(anyhow::anyhow!(
            "Cannot confirm upgrade in non-interactive mode; pass --yes (-y) or --dry-run."
        )));
    }

    let mut upgraded = 0usize;
    let mut skipped_prompt = 0usize;

    if actionable.is_empty() && skipped_no_cmd.is_empty() && failed == 0 {
        if completed.is_empty() {
            writeln!(out, "No matching release notifications found.")?;
        } else if has_errors {
            writeln!(out, "No outdated targets found.")?;
        } else {
            writeln!(out, "All matched targets are up to date.")?;
        }
    } else {
        for &idx in &actionable {
            let (name, installed, notified, cmd) = {
                let row = &completed[idx].row;
                (
                    row.name.clone(),
                    row.installed.clone(),
                    row.notified.clone(),
                    row.upgrade_cmd.clone(),
                )
            };
            writeln!(out, "Upgrade {name} ({installed} -> {notified})")?;
            writeln!(out, "  cmd: {cmd}")?;

            if !opts.yes {
                write!(out, "Run upgrade command? [y/N]: ")?;
                out.flush()?;
                let mut answer = String::new();
                input.read_line(&mut answer)?;
                let normalized = answer.trim().to_ascii_lowercase();
                if normalized != "y" && normalized != "yes" {
                    writeln!(out, "Skipped {name}.")?;
                    skipped_prompt += 1;
                    continue;
                }
            }

            match run_upgrade_shell_command(&cmd).await {
                Ok(()) => {
                    writeln!(out, "Upgraded {name}.")?;
                    completed[idx].upgraded_ok = true;
                    upgraded += 1;
                }
                Err(reason) => {
                    writeln!(out, "Failed to upgrade {name}: {reason}")?;
                    failed += 1;
                }
            }
        }

        if !actionable.is_empty() {
            let skipped_total = skipped_no_cmd.len() + skipped_prompt;
            writeln!(
                out,
                "Upgraded {upgraded}, skipped {skipped_total}, failed {failed}."
            )?;
        }
    }

    mark_notifications_read(completed, opts, github, semaphore).await;

    let has_remaining_outdated = completed.iter().any(|e| {
        matches!(e.row.status, RowStatus::Floating)
            || (e.row.status == RowStatus::Outdated && !e.upgraded_ok)
    });
    finalize_notify_upgrade_exit(has_errors, has_remaining_outdated, failed, opts)
}

fn finalize_notify_upgrade_exit(
    has_errors: bool,
    has_remaining_outdated: bool,
    failed: usize,
    opts: &NotifyOptions<'_>,
) -> Result<()> {
    if failed > 0 {
        return Err(RelwatchError::Other(anyhow::anyhow!(
            "{failed} upgrade command(s) failed"
        )));
    }
    if opts.fail_on_error && has_errors {
        return Err(RelwatchError::TargetErrorsFound);
    }
    if opts.fail_on_outdated && has_remaining_outdated {
        return Err(RelwatchError::OutdatedFound);
    }
    Ok(())
}
