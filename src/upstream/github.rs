use std::cmp::Ordering;
use std::process::Command;
use std::time::Duration;

use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, ETAG, IF_NONE_MATCH, USER_AGENT,
};
use reqwest::StatusCode;
use serde::Deserialize;
use tokio::time::timeout;

use crate::config::UpstreamKind;
use crate::upstream::{
    parse_next_link, BoxFuture, DiskCache, DiskCacheEntry, Upstream, UpstreamRelease,
};
use crate::version::{
    compare_version_order, extract_notification_version, has_non_release_prefix, is_prerelease_tag,
};

const DEFAULT_API_BASE: &str = "https://api.github.com";
const DEFAULT_MAX_GITHUB_PAGES: usize = 20;

/// Resolved GitHub token source (without exposing raw token values).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenSource {
    CliOrRelwatchEnv,
    GithubTokenEnv,
    GhTokenEnv,
    GhCli,
}

impl TokenSource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::CliOrRelwatchEnv => "RELWATCH_GITHUB_TOKEN / --token",
            Self::GithubTokenEnv => "GITHUB_TOKEN",
            Self::GhTokenEnv => "GH_TOKEN",
            Self::GhCli => "gh auth token",
        }
    }
}

/// Resolve GitHub token using precedence: `--token` / `RELWATCH_GITHUB_TOKEN` > `GITHUB_TOKEN` > `GH_TOKEN` > `gh auth token`.
pub fn resolve_github_token(cli_token: Option<&str>) -> Option<(String, TokenSource)> {
    let env_github = std::env::var("GITHUB_TOKEN").ok();
    let env_gh = std::env::var("GH_TOKEN").ok();
    resolve_github_token_with(cli_token, env_github.as_deref(), env_gh.as_deref(), || {
        Command::new("gh")
            .args(["auth", "token"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| String::from_utf8(out.stdout).ok())
    })
}

pub fn resolve_github_token_with<F>(
    cli_token: Option<&str>,
    github_token_env: Option<&str>,
    gh_token_env: Option<&str>,
    gh_cli_lookup: F,
) -> Option<(String, TokenSource)>
where
    F: FnOnce() -> Option<String>,
{
    if let Some(tok) = cli_token.map(str::trim).filter(|s| !s.is_empty()) {
        return Some((tok.to_string(), TokenSource::CliOrRelwatchEnv));
    }
    if let Some(tok) = github_token_env.map(str::trim).filter(|s| !s.is_empty()) {
        return Some((tok.to_string(), TokenSource::GithubTokenEnv));
    }
    if let Some(tok) = gh_token_env.map(str::trim).filter(|s| !s.is_empty()) {
        return Some((tok.to_string(), TokenSource::GhTokenEnv));
    }
    if let Some(tok) = gh_cli_lookup() {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), TokenSource::GhCli));
        }
    }
    None
}

/// GitHub REST API client.
#[derive(Clone, Debug)]
pub struct GitHubClient {
    api_base: String,
    client: reqwest::Client,
    token: Option<String>,
    timeout: Duration,
    max_pages: usize,
    disk_cache: Option<DiskCache>,
}

#[derive(Debug, Deserialize)]
struct ReleaseResp {
    tag_name: String,
    html_url: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
}

#[derive(Debug, Deserialize)]
struct TagResp {
    name: String,
}

#[derive(Debug, Deserialize)]
struct RepoResp {
    default_branch: String,
}

#[derive(Debug, Deserialize)]
struct CommitResp {
    sha: String,
    html_url: Option<String>,
    commit: CommitInner,
}

#[derive(Debug, Deserialize)]
struct CommitInner {
    committer: Option<CommitterInfo>,
}

#[derive(Debug, Deserialize)]
struct CommitterInfo {
    date: Option<String>,
}

/// Raw GitHub notification item returned by `/notifications`.
#[derive(Clone, Debug, Deserialize)]
pub struct NotificationThread {
    pub id: String,
    pub reason: String,
    pub subject: NotificationSubject,
    pub repository: NotificationRepository,
    pub updated_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NotificationSubject {
    pub title: String,
    #[serde(rename = "type")]
    pub subject_type: Option<String>,
    pub url: Option<String>,
    pub latest_comment_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NotificationRepository {
    pub full_name: String,
}

/// Filtered release notification ready to match against configured targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNotification {
    pub thread_id: String,
    pub repo_full_name: String,
    pub title: String,
    pub version: String,
}

/// Resolved release metadata for a GitHub notification thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedNotification {
    pub version: String,
    pub prerelease: bool,
    pub draft: bool,
}

impl GitHubClient {
    pub fn new(client: reqwest::Client, token: Option<String>, timeout: Duration) -> Self {
        Self::with_base(DEFAULT_API_BASE, client, token, timeout)
    }

    pub fn with_base(
        api_base: impl Into<String>,
        client: reqwest::Client,
        token: Option<String>,
        timeout: Duration,
    ) -> Self {
        let base = api_base.into().trim_end_matches('/').to_string();
        Self {
            api_base: base,
            client,
            token,
            timeout,
            max_pages: DEFAULT_MAX_GITHUB_PAGES,
            disk_cache: None,
        }
    }

    pub fn with_max_pages(mut self, max_pages: usize) -> Self {
        self.max_pages = max_pages.max(1);
        self
    }

    /// Attach a local short-TTL disk cache (with `ETag`/`If-None-Match` support).
    pub fn with_disk_cache(mut self, cache: DiskCache) -> Self {
        self.disk_cache = Some(cache);
        self
    }

    fn build_headers(&self) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("relwatch/0.1 (https://github.com/nicholaswilde/relwatch)"),
        );
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        if let Some(ref token) = self.token {
            let val = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|err| format!("invalid GitHub token header: {err}"))?;
            headers.insert(AUTHORIZATION, val);
        }
        Ok(headers)
    }

    async fn fetch_json_with_status<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<(T, HeaderMap), (Option<StatusCode>, String)> {
        let headers = self.build_headers().map_err(|e| (None, e))?;
        let resp = timeout(self.timeout, self.client.get(url).headers(headers).send())
            .await
            .map_err(|_| (None, format!("GitHub request timed out for {url}")))?
            .map_err(|err| (None, format!("GitHub request failed for {url}: {err}")))?;

        check_rate_limit(&resp).map_err(|e| (Some(resp.status()), e))?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err((
                Some(status),
                format!("GitHub API HTTP {}: {}", status.as_u16(), body.trim()),
            ));
        }

        let resp_headers = resp.headers().clone();
        let data = resp.json::<T>().await.map_err(|err| {
            (
                Some(status),
                format!("failed parsing GitHub JSON from {url}: {err}"),
            )
        })?;
        Ok((data, resp_headers))
    }

    async fn fetch_json_cached<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        cache_not_found: bool,
    ) -> Result<(T, HeaderMap), (Option<StatusCode>, String)> {
        let Some(cache) = self.disk_cache.as_ref().filter(|c| c.is_enabled()) else {
            return self.fetch_json_with_status(url).await;
        };

        let cache_key = format!(
            "{}|{url}",
            if self.token.is_some() { "auth" } else { "anon" }
        );
        let mut stale_entry: Option<DiskCacheEntry> = None;
        if let Some(entry) = cache.load("github", &cache_key) {
            if entry.is_fresh(cache.ttl()) {
                if entry.status == StatusCode::NOT_FOUND.as_u16() && cache_not_found {
                    return Err((
                        Some(StatusCode::NOT_FOUND),
                        "GitHub API HTTP 404 (cached)".to_string(),
                    ));
                }
                if entry.status == StatusCode::OK.as_u16() {
                    if let Ok(parsed) = serde_json::from_str::<T>(&entry.body) {
                        return Ok((parsed, HeaderMap::new()));
                    }
                }
            } else if entry.status == StatusCode::OK.as_u16() && entry.etag.is_some() {
                stale_entry = Some(entry);
            }
        }

        let mut headers = self.build_headers().map_err(|e| (None, e))?;
        if let Some(ref entry) = stale_entry {
            if let Some(ref etag) = entry.etag {
                if let Ok(val) = HeaderValue::from_str(etag) {
                    headers.insert(IF_NONE_MATCH, val);
                }
            }
        }

        let resp = timeout(self.timeout, self.client.get(url).headers(headers).send())
            .await
            .map_err(|_| (None, format!("GitHub request timed out for {url}")))?
            .map_err(|err| (None, format!("GitHub request failed for {url}: {err}")))?;

        let status = resp.status();
        if status == StatusCode::NOT_MODIFIED {
            if let Some(entry) = stale_entry {
                let resp_headers = resp.headers().clone();
                let new_etag = resp_headers
                    .get(ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                if let Ok(parsed) = serde_json::from_str::<T>(&entry.body) {
                    cache.touch("github", &cache_key, entry, new_etag);
                    return Ok((parsed, resp_headers));
                }
            }
        }

        check_rate_limit(&resp).map_err(|e| (Some(status), e))?;

        if !status.is_success() {
            if status == StatusCode::NOT_FOUND && cache_not_found {
                cache.store(
                    "github",
                    &cache_key,
                    StatusCode::NOT_FOUND.as_u16(),
                    None,
                    String::new(),
                );
            }
            let body = resp.text().await.unwrap_or_default();
            return Err((
                Some(status),
                format!("GitHub API HTTP {}: {}", status.as_u16(), body.trim()),
            ));
        }

        let resp_headers = resp.headers().clone();
        let resp_etag = resp_headers
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp.text().await.map_err(|err| {
            (
                Some(status),
                format!("failed reading GitHub response from {url}: {err}"),
            )
        })?;
        let data = serde_json::from_str::<T>(&body).map_err(|err| {
            (
                Some(status),
                format!("failed parsing GitHub JSON from {url}: {err}"),
            )
        })?;
        cache.store("github", &cache_key, status.as_u16(), resp_etag, body);
        Ok((data, resp_headers))
    }

    async fn get_json_with_headers<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<(T, HeaderMap), String> {
        self.fetch_json_with_status(url)
            .await
            .map_err(|(_, msg)| msg)
    }

    async fn get_json_cached<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<T, String> {
        self.fetch_json_cached(url, false)
            .await
            .map(|(data, _)| data)
            .map_err(|(_, msg)| msg)
    }

    pub async fn latest_release(&self, repo: &str) -> Result<UpstreamRelease, String> {
        self.latest_release_filtered(repo, None, false).await
    }

    /// Fetch latest GitHub Release, automatically falling back to `latest_tag_filtered` on HTTP 404.
    pub async fn latest_release_filtered(
        &self,
        repo: &str,
        tag_prefix: Option<&str>,
        include_prereleases: bool,
    ) -> Result<UpstreamRelease, String> {
        let url = format!("{}/repos/{repo}/releases/latest", self.api_base);
        match self.fetch_json_cached::<ReleaseResp>(&url, true).await {
            Ok((rel, _)) => Ok(UpstreamRelease {
                version: rel.tag_name,
                url: rel.html_url,
                published_at: rel.published_at,
            }),
            Err((Some(StatusCode::NOT_FOUND), _)) => {
                self.latest_tag_filtered(repo, tag_prefix, include_prereleases)
                    .await
            }
            Err((_, msg)) => Err(msg),
        }
    }

    pub async fn latest_tag(&self, repo: &str) -> Result<UpstreamRelease, String> {
        self.latest_tag_filtered(repo, None, false).await
    }

    /// Fetch up to 100 tags for `repo` and select the highest valid SemVer / dotted-numeric tag.
    pub async fn latest_tag_filtered(
        &self,
        repo: &str,
        tag_prefix: Option<&str>,
        include_prereleases: bool,
    ) -> Result<UpstreamRelease, String> {
        let url = format!("{}/repos/{repo}/tags?per_page=100", self.api_base);
        let tags: Vec<TagResp> = self.get_json_cached(&url).await?;
        if tags.is_empty() {
            return Err(format!("no tags found for {repo}"));
        }
        let names: Vec<String> = tags.into_iter().map(|t| t.name).collect();
        let best = select_highest_github_tag(&names, tag_prefix, include_prereleases)
            .ok_or_else(|| format!("no valid version tags found for {repo}"))?;
        Ok(UpstreamRelease {
            version: best,
            url: None,
            published_at: None,
        })
    }

    pub async fn default_branch_commit(&self, repo: &str) -> Result<UpstreamRelease, String> {
        let repo_url = format!("{}/repos/{repo}", self.api_base);
        let info: RepoResp = self.get_json_cached(&repo_url).await?;
        let commit_url = format!(
            "{}/repos/{repo}/commits/{}",
            self.api_base, info.default_branch
        );
        let commit: CommitResp = self.get_json_cached(&commit_url).await?;
        Ok(UpstreamRelease {
            version: commit.sha,
            url: commit.html_url,
            published_at: commit.commit.committer.and_then(|c| c.date),
        })
    }

    /// Fetch paginated GitHub notifications filtered to `Release` without fallback lookups.
    pub async fn fetch_release_threads(
        &self,
        all: bool,
    ) -> Result<Vec<NotificationThread>, String> {
        let mut url = if all {
            format!("{}/notifications?all=true&per_page=100", self.api_base)
        } else {
            format!("{}/notifications?per_page=100", self.api_base)
        };
        let mut release_threads = Vec::new();

        for _ in 0..self.max_pages {
            let (threads, headers): (Vec<NotificationThread>, HeaderMap) =
                self.get_json_with_headers(&url).await?;
            let empty_page = threads.is_empty();
            for thread in threads {
                let is_release = thread.reason.eq_ignore_ascii_case("release")
                    || thread
                        .subject
                        .subject_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case("release"));
                if is_release {
                    release_threads.push(thread);
                }
            }

            let Some(next) = parse_next_link(&headers, &url) else {
                break;
            };
            if empty_page || next == url {
                break;
            }
            url = next;
        }

        Ok(release_threads)
    }

    async fn fetch_release_tag_info(&self, url: &str) -> Option<ResolvedNotification> {
        let rel = self.get_json_cached::<ReleaseResp>(url).await.ok()?;
        (!rel.tag_name.trim().is_empty()).then_some(ResolvedNotification {
            version: rel.tag_name,
            prerelease: rel.prerelease,
            draft: rel.draft,
        })
    }

    /// Resolve a release notification's authoritative tag and flags from `subject.url` / `latest_comment_url`, falling back to title parsing or latest release.
    pub async fn resolve_notification_release(
        &self,
        thread: &NotificationThread,
    ) -> Result<ResolvedNotification, String> {
        let subj_url = thread
            .subject
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(url) = subj_url {
            if let Some(rel) = self.fetch_release_tag_info(url).await {
                return Ok(rel);
            }
        }

        if let Some(comment_url) = thread
            .subject
            .latest_comment_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Some(*s) != subj_url)
        {
            if let Some(rel) = self.fetch_release_tag_info(comment_url).await {
                return Ok(rel);
            }
        }

        if let Some(v) = extract_notification_version(&thread.subject.title) {
            return Ok(ResolvedNotification {
                prerelease: is_prerelease_tag(&v),
                version: v,
                draft: false,
            });
        }

        let trimmed_title = thread.subject.title.trim();
        if !trimmed_title.is_empty()
            && !trimmed_title.chars().any(char::is_whitespace)
            && is_prerelease_tag(trimmed_title)
        {
            return Ok(ResolvedNotification {
                version: trimmed_title.to_string(),
                prerelease: true,
                draft: false,
            });
        }

        self.latest_release(&thread.repository.full_name)
            .await
            .map(|r| ResolvedNotification {
                version: r.version,
                prerelease: false,
                draft: false,
            })
    }

    /// Resolve a release notification's version from its release endpoint or title fallback.
    pub async fn resolve_notification_version(
        &self,
        thread: &NotificationThread,
    ) -> Result<String, String> {
        self.resolve_notification_release(thread)
            .await
            .map(|r| r.version)
    }

    /// Fetch GitHub notifications filtered to `Release`, resolving fallback release versions.
    pub async fn fetch_release_notifications(
        &self,
        all: bool,
    ) -> Result<Vec<ReleaseNotification>, String> {
        let threads = self.fetch_release_threads(all).await?;
        let mut results = Vec::new();

        for thread in threads {
            let version = self.resolve_notification_version(&thread).await?;
            results.push(ReleaseNotification {
                thread_id: thread.id,
                repo_full_name: thread.repository.full_name,
                title: thread.subject.title,
                version,
            });
        }

        Ok(results)
    }

    /// Mark a notification thread as read (`PATCH /notifications/threads/{id}`).
    pub async fn mark_notification_read(&self, thread_id: &str) -> Result<(), String> {
        let url = format!("{}/notifications/threads/{thread_id}", self.api_base);
        let headers = self.build_headers()?;
        let resp = timeout(
            self.timeout,
            self.client.patch(&url).headers(headers).send(),
        )
        .await
        .map_err(|_| format!("GitHub mark-read timed out for thread {thread_id}"))?
        .map_err(|err| format!("GitHub mark-read failed for thread {thread_id}: {err}"))?;

        check_rate_limit(&resp)?;
        if !resp.status().is_success() {
            return Err(format!(
                "failed to mark notification {thread_id} read: HTTP {}",
                resp.status().as_u16()
            ));
        }
        Ok(())
    }
}

/// Choose the highest valid SemVer / dotted-numeric GitHub tag, respecting `tag_prefix` and pre-release policy.
pub fn select_highest_github_tag(
    tags: &[String],
    tag_prefix: Option<&str>,
    include_prereleases: bool,
) -> Option<String> {
    let prefix_filter = tag_prefix.filter(|p| !p.is_empty());
    let mut candidates: Vec<&String> = tags
        .iter()
        .filter(|tag| {
            if let Some(prefix) = prefix_filter {
                if !tag.starts_with(prefix) {
                    return false;
                }
            }
            let stripped = prefix_filter
                .and_then(|p| tag.strip_prefix(p))
                .unwrap_or(tag.as_str());
            !has_non_release_prefix(stripped)
                && (include_prereleases || !is_prerelease_tag(stripped))
                && compare_version_order(tag, tag, tag_prefix).is_some()
        })
        .collect();

    candidates.sort_by(|a, b| compare_version_order(a, b, tag_prefix).unwrap_or(Ordering::Equal));
    candidates.last().map(|s| (*s).clone())
}

fn check_rate_limit(resp: &reqwest::Response) -> Result<(), String> {
    let status = resp.status();
    if status == StatusCode::FORBIDDEN || status == StatusCode::TOO_MANY_REQUESTS {
        let remaining = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok());
        if remaining == Some("0") || status == StatusCode::TOO_MANY_REQUESTS {
            let reset = resp
                .headers()
                .get("x-ratelimit-reset")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("unknown");
            return Err(format!(
                "GitHub API rate limit exceeded (reset at epoch {reset}); pass --token or set RELWATCH_GITHUB_TOKEN"
            ));
        }
    }
    Ok(())
}

impl Upstream for GitHubClient {
    fn fetch_latest<'a>(
        &'a self,
        identifier: &'a str,
        mode: UpstreamKind,
    ) -> BoxFuture<'a, Result<UpstreamRelease, String>> {
        Box::pin(async move {
            match mode {
                UpstreamKind::Release => self.latest_release(identifier).await,
                UpstreamKind::Tag => self.latest_tag(identifier).await,
                UpstreamKind::Commit => self.default_branch_commit(identifier).await,
                UpstreamKind::Oci => Err("OCI upstream should be handled by OciClient".to_string()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_precedence_cli_then_env_then_gh() {
        assert_eq!(
            resolve_github_token_with(Some("cli-tok"), Some("env-tok"), Some("gh-env-tok"), || {
                Some("gh-tok".into())
            }),
            Some(("cli-tok".into(), TokenSource::CliOrRelwatchEnv))
        );
        assert_eq!(
            resolve_github_token_with(None, Some("env-tok"), Some("gh-env-tok"), || {
                Some("gh-tok".into())
            }),
            Some(("env-tok".into(), TokenSource::GithubTokenEnv))
        );
        assert_eq!(
            resolve_github_token_with(None, Some("  "), Some("gh-env-tok"), || {
                Some("gh-tok".into())
            }),
            Some(("gh-env-tok".into(), TokenSource::GhTokenEnv))
        );
        assert_eq!(
            resolve_github_token_with(Some("   "), Some(""), None, || Some("gh-tok\n".into())),
            Some(("gh-tok".into(), TokenSource::GhCli))
        );
        assert_eq!(resolve_github_token_with(None, None, None, || None), None);
    }

    #[test]
    fn select_highest_github_tag_handles_semver_prefix_and_prereleases() {
        let tags = vec![
            "pr-999".to_string(),
            "v1.2.0".to_string(),
            "v1.10.0".to_string(),
            "v2.0.0-rc.1".to_string(),
            "cli-v3.1.0".to_string(),
            "cli-v2.9.0".to_string(),
            "latest".to_string(),
        ];
        assert_eq!(
            select_highest_github_tag(&tags, None, false).as_deref(),
            Some("cli-v3.1.0")
        );
        assert_eq!(
            select_highest_github_tag(&tags, Some("v"), false).as_deref(),
            Some("v1.10.0")
        );
        assert_eq!(
            select_highest_github_tag(&tags, Some("v"), true).as_deref(),
            Some("v2.0.0-rc.1")
        );
        assert_eq!(
            select_highest_github_tag(&tags, Some("cli-v"), false).as_deref(),
            Some("cli-v3.1.0")
        );
    }
}
