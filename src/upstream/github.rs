use std::process::Command;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT};
use reqwest::StatusCode;
use serde::Deserialize;
use tokio::time::timeout;

use crate::config::UpstreamKind;
use crate::upstream::{parse_next_link, BoxFuture, Upstream, UpstreamRelease};
use crate::version::extract_notification_version;

const DEFAULT_API_BASE: &str = "https://api.github.com";
const DEFAULT_MAX_GITHUB_PAGES: usize = 20;

/// Resolved GitHub token source (without exposing raw token values).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenSource {
    CliOrRelwatchEnv,
    GithubTokenEnv,
    GhCli,
}

impl TokenSource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::CliOrRelwatchEnv => "RELWATCH_GITHUB_TOKEN / --token",
            Self::GithubTokenEnv => "GITHUB_TOKEN",
            Self::GhCli => "gh auth token",
        }
    }
}

/// Resolve GitHub token using precedence: `--token` / `RELWATCH_GITHUB_TOKEN` > `GITHUB_TOKEN` > `gh auth token`.
pub fn resolve_github_token(cli_token: Option<&str>) -> Option<(String, TokenSource)> {
    let env_gh = std::env::var("GITHUB_TOKEN").ok();
    resolve_github_token_with(cli_token, env_gh.as_deref(), || {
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
}

#[derive(Debug, Deserialize)]
struct ReleaseResp {
    tag_name: String,
    html_url: Option<String>,
    published_at: Option<String>,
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
        }
    }

    pub fn with_max_pages(mut self, max_pages: usize) -> Self {
        self.max_pages = max_pages.max(1);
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

    async fn get_json_with_headers<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<(T, HeaderMap), String> {
        let headers = self.build_headers()?;
        let resp = timeout(self.timeout, self.client.get(url).headers(headers).send())
            .await
            .map_err(|_| format!("GitHub request timed out for {url}"))?
            .map_err(|err| format!("GitHub request failed for {url}: {err}"))?;

        check_rate_limit(&resp)?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(format!(
                "GitHub API HTTP {}: {}",
                status.as_u16(),
                body.trim()
            ));
        }

        let resp_headers = resp.headers().clone();
        let data = resp
            .json::<T>()
            .await
            .map_err(|err| format!("failed parsing GitHub JSON from {url}: {err}"))?;
        Ok((data, resp_headers))
    }

    async fn get_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T, String> {
        self.get_json_with_headers(url).await.map(|(data, _)| data)
    }

    pub async fn latest_release(&self, repo: &str) -> Result<UpstreamRelease, String> {
        let url = format!("{}/repos/{repo}/releases/latest", self.api_base);
        let rel: ReleaseResp = self.get_json(&url).await?;
        Ok(UpstreamRelease {
            version: rel.tag_name,
            url: rel.html_url,
            published_at: rel.published_at,
        })
    }

    pub async fn latest_tag(&self, repo: &str) -> Result<UpstreamRelease, String> {
        let url = format!("{}/repos/{repo}/tags?per_page=1", self.api_base);
        let tags: Vec<TagResp> = self.get_json(&url).await?;
        let first = tags
            .into_iter()
            .next()
            .ok_or_else(|| format!("no tags found for {repo}"))?;
        Ok(UpstreamRelease {
            version: first.name,
            url: None,
            published_at: None,
        })
    }

    pub async fn default_branch_commit(&self, repo: &str) -> Result<UpstreamRelease, String> {
        let repo_url = format!("{}/repos/{repo}", self.api_base);
        let info: RepoResp = self.get_json(&repo_url).await?;
        let commit_url = format!(
            "{}/repos/{repo}/commits/{}",
            self.api_base, info.default_branch
        );
        let commit: CommitResp = self.get_json(&commit_url).await?;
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

    /// Resolve a release notification's version from its title or fallback release endpoints.
    pub async fn resolve_notification_version(
        &self,
        thread: &NotificationThread,
    ) -> Result<String, String> {
        match extract_notification_version(&thread.subject.title) {
            Some(v) => Ok(v),
            None => self.resolve_notification_fallback(thread).await,
        }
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

    async fn resolve_notification_fallback(
        &self,
        thread: &NotificationThread,
    ) -> Result<String, String> {
        if let Some(ref comment_url) = thread.subject.latest_comment_url {
            if let Ok(rel) = self.get_json::<ReleaseResp>(comment_url).await {
                return Ok(rel.tag_name);
            }
        }
        if let Some(ref subj_url) = thread.subject.url {
            if let Ok(rel) = self.get_json::<ReleaseResp>(subj_url).await {
                return Ok(rel.tag_name);
            }
        }
        self.latest_release(&thread.repository.full_name)
            .await
            .map(|r| r.version)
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
            resolve_github_token_with(Some("cli-tok"), Some("env-tok"), || Some("gh-tok".into())),
            Some(("cli-tok".into(), TokenSource::CliOrRelwatchEnv))
        );
        assert_eq!(
            resolve_github_token_with(None, Some("env-tok"), || Some("gh-tok".into())),
            Some(("env-tok".into(), TokenSource::GithubTokenEnv))
        );
        assert_eq!(
            resolve_github_token_with(Some("   "), Some(""), || Some("gh-tok\n".into())),
            Some(("gh-tok".into(), TokenSource::GhCli))
        );
        assert_eq!(resolve_github_token_with(None, None, || None), None);
    }
}
