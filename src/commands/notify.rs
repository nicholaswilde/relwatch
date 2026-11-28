use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use futures::future::join_all;
use tokio::sync::Semaphore;

use crate::cli::OutputFormat;
use crate::config::TargetConfig;
use crate::error::{RelwatchError, Result};
use crate::output::{render_notify_rows, NotifyRow, RowStatus};
use crate::probe::{probe_target, ProbeContext};
use crate::upstream::github::GitHubClient;
use crate::version::compare_versions;

pub struct NotifyOptions<'a> {
    pub all: bool,
    pub group: Option<&'a str>,
    pub mark_read: bool,
    pub concurrency: usize,
    pub output: OutputFormat,
    pub outdated_only: bool,
    pub fail_on_outdated: bool,
}

/// Execute `relwatch notify` to match GitHub release notifications against installed targets.
pub async fn execute_notify(
    all_targets: &[TargetConfig],
    opts: NotifyOptions<'_>,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    out: &mut dyn Write,
) -> Result<()> {
    let notifications = github
        .fetch_release_notifications(opts.all)
        .await
        .map_err(RelwatchError::Upstream)?;

    let mut targets_by_repo: HashMap<String, Vec<&TargetConfig>> = HashMap::new();
    for target in all_targets {
        if let Some(g) = opts.group {
            if target.group.as_deref() != Some(g) {
                continue;
            }
        }
        if let Some(ref repo) = target.repo {
            targets_by_repo
                .entry(repo.to_ascii_lowercase())
                .or_default()
                .push(target);
        }
    }

    let mut matched = Vec::new();
    for notif in &notifications {
        if let Some(targets) = targets_by_repo.get(&notif.repo_full_name.to_ascii_lowercase()) {
            for target in targets {
                matched.push((*target, notif));
            }
        }
    }

    let semaphore = Arc::new(Semaphore::new(opts.concurrency.max(1)));
    let tasks = matched.into_iter().map(|(target, notif)| {
        let sem = Arc::clone(&semaphore);
        async move {
            let _permit = sem.acquire().await;
            let probe_res = probe_target(target, probe_ctx).await;
            if opts.mark_read {
                let _ = github.mark_notification_read(&notif.thread_id).await;
            }
            match probe_res {
                Ok(installed) => {
                    let cmp = compare_versions(
                        &installed.version,
                        &notif.version,
                        target.upstream,
                        target.tag_prefix.as_deref(),
                    );
                    NotifyRow {
                        name: target.name.clone(),
                        repo: notif.repo_full_name.clone(),
                        installed: installed.version,
                        notified: notif.version.clone(),
                        status: RowStatus::from(cmp),
                        upgrade_cmd: target.upgrade_cmd.clone().unwrap_or_default(),
                    }
                }
                Err(err) => NotifyRow {
                    name: target.name.clone(),
                    repo: notif.repo_full_name.clone(),
                    installed: format!("error: {err}"),
                    notified: notif.version.clone(),
                    status: RowStatus::Error,
                    upgrade_cmd: target.upgrade_cmd.clone().unwrap_or_default(),
                },
            }
        }
    });

    let all_rows = join_all(tasks).await;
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

    if opts.fail_on_outdated && has_outdated {
        return Err(RelwatchError::OutdatedFound);
    }

    Ok(())
}
