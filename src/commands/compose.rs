use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use futures::future::join_all;
use tokio::sync::{Mutex, OnceCell, Semaphore};

use crate::cli::OutputFormat;
use crate::config::UpstreamKind;
use crate::error::{RelwatchError, Result};
use crate::output::{render_compose_rows, ComposeRow, RowStatus};
use crate::probe::compose::{
    extract_tag_flavor, scan_compose_files, should_ignore_compose_image, ComposeImage,
};
use crate::upstream::oci::{select_highest_version_tag_for_flavor, OciClient};
use crate::version::{compare_versions, is_prerelease_tag};

pub struct ComposeOptions<'a> {
    pub paths: &'a [PathBuf],
    pub ignore_floating: bool,
    pub concurrency: usize,
    pub output: OutputFormat,
    pub outdated_only: bool,
    pub fail_on_outdated: bool,
    pub fail_on_error: bool,
    pub include_prereleases: bool,
    pub ignore_images: &'a [String],
    pub ignore_paths: &'a [String],
}

type TagListCell = Arc<OnceCell<std::result::Result<Vec<String>, String>>>;

#[derive(Default)]
struct OciTagListCache {
    entries: Mutex<HashMap<(String, String), TagListCell>>,
}

impl OciTagListCache {
    async fn get_or_fetch(
        &self,
        oci: &OciClient,
        registry: &str,
        repository: &str,
    ) -> std::result::Result<Vec<String>, String> {
        let cell = {
            let mut guard = self.entries.lock().await;
            guard
                .entry((registry.to_string(), repository.to_string()))
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };
        cell.get_or_init(|| oci.fetch_tags(registry, repository))
            .await
            .clone()
    }
}

/// Execute `relwatch compose` to detect floating tags and compare against OCI upstream tags.
pub async fn execute_compose(
    opts: ComposeOptions<'_>,
    oci: &OciClient,
    out: &mut dyn Write,
) -> Result<()> {
    let scan_paths = if opts.paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        opts.paths.to_vec()
    };

    let images: Vec<ComposeImage> = scan_compose_files(&scan_paths)?
        .into_iter()
        .filter(|img| !should_ignore_compose_image(img, opts.ignore_images, opts.ignore_paths))
        .collect();
    let semaphore = Arc::new(Semaphore::new(opts.concurrency.max(1)));
    let cache = Arc::new(OciTagListCache::default());

    let tasks = images.into_iter().map(|img| {
        let sem = Arc::clone(&semaphore);
        let cache = Arc::clone(&cache);
        async move {
            let _permit = sem.acquire().await;
            let allow_prereleases =
                opts.include_prereleases || img.tag.as_deref().is_some_and(is_prerelease_tag);
            let flavor = img.tag.as_deref().and_then(extract_tag_flavor);
            let upstream_res = cache
                .get_or_fetch(oci, &img.registry, &img.repository)
                .await
                .and_then(|tags| {
                    select_highest_version_tag_for_flavor(
                        &tags,
                        allow_prereleases,
                        flavor.as_deref(),
                    )
                    .ok_or_else(|| {
                        format!(
                            "no version tags found for {}/{}",
                            img.registry, img.repository
                        )
                    })
                });

            let current_display = match (&img.tag, &img.digest) {
                (Some(t), Some(d)) => format!("{t}@{}", short_digest(d)),
                (Some(t), None) => t.clone(),
                (None, Some(d)) => short_digest(d),
                (None, None) => "<untagged>".to_string(),
            };

            let (upstream_display, status) = if img.is_floating && !opts.ignore_floating {
                let up = upstream_res.unwrap_or_else(|e| format!("error: {e}"));
                (up, RowStatus::Floating)
            } else {
                match upstream_res {
                    Ok(up) => {
                        let st = match img.tag.as_deref() {
                            Some(t) if !img.is_floating => {
                                RowStatus::from(compare_versions(t, &up, UpstreamKind::Oci, None))
                            }
                            _ if img.digest.is_some() => RowStatus::UpToDate,
                            _ => RowStatus::Unknown,
                        };
                        (up, st)
                    }
                    Err(err) => (format!("error: {err}"), RowStatus::Error),
                }
            };

            ComposeRow {
                file: img.file.display().to_string(),
                service: img.service,
                image: format!("{}/{}", img.registry, img.repository),
                current: current_display,
                upstream: upstream_display,
                status,
            }
        }
    });

    let all_rows = join_all(tasks).await;
    let has_errors = all_rows.iter().any(|r| r.status == RowStatus::Error);
    let has_outdated_or_floating = all_rows
        .iter()
        .any(|r| matches!(r.status, RowStatus::Outdated | RowStatus::Floating));

    let visible_rows: Vec<ComposeRow> = if opts.outdated_only {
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

    render_compose_rows(&visible_rows, opts.output, out)?;

    if opts.fail_on_error && has_errors {
        return Err(RelwatchError::TargetErrorsFound);
    }
    if opts.fail_on_outdated && has_outdated_or_floating {
        return Err(RelwatchError::OutdatedFound);
    }

    Ok(())
}

fn short_digest(digest: &str) -> String {
    if digest.len() > 19 {
        format!("{}...", &digest[..19])
    } else {
        digest.to_string()
    }
}
