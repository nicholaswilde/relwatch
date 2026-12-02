use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, USER_AGENT, WWW_AUTHENTICATE};
use reqwest::StatusCode;
use serde::Deserialize;
use tokio::time::timeout;

use crate::upstream::{parse_next_link, UpstreamRelease};
use crate::version::{compare_version_order, has_non_release_prefix, is_prerelease_tag};

const IGNORED_TAGS: &[&str] = &[
    "latest", "edge", "nightly", "dev", "main", "master", "beta", "stable", "canary",
];
const OCI_PAGE_SIZE: usize = 1000;
const DEFAULT_MAX_OCI_PAGES: usize = 50;

/// OCI Distribution v2 registry client (Docker Hub, GHCR, LSCR, Quay).
#[derive(Clone, Debug)]
pub struct OciClient {
    client: reqwest::Client,
    timeout: Duration,
    registry_overrides: HashMap<String, String>,
    max_pages: usize,
}

#[derive(Debug, Deserialize)]
struct TagsListResponse {
    tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct BearerTokenResponse {
    token: Option<String>,
    access_token: Option<String>,
}

impl OciClient {
    pub fn new(client: reqwest::Client, timeout: Duration) -> Self {
        Self {
            client,
            timeout,
            registry_overrides: HashMap::new(),
            max_pages: DEFAULT_MAX_OCI_PAGES,
        }
    }

    pub fn with_max_pages(mut self, max_pages: usize) -> Self {
        self.max_pages = max_pages.max(1);
        self
    }

    pub fn with_registry_override(
        mut self,
        registry: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        self.registry_overrides.insert(
            registry.into(),
            base_url.into().trim_end_matches('/').to_string(),
        );
        self
    }

    fn base_url(&self, registry: &str) -> String {
        if let Some(override_url) = self.registry_overrides.get(registry) {
            return override_url.clone();
        }
        format!("https://{registry}")
    }

    /// Look up the highest stable version tag for an OCI repository.
    pub async fn latest_tag(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<UpstreamRelease, String> {
        self.latest_tag_with_prereleases(registry, repository, false)
            .await
    }

    /// Look up the highest version tag for an OCI repository, optionally including pre-releases.
    pub async fn latest_tag_with_prereleases(
        &self,
        registry: &str,
        repository: &str,
        include_prereleases: bool,
    ) -> Result<UpstreamRelease, String> {
        let tags = self.fetch_tags(registry, repository).await?;
        let best = select_highest_version_tag_filtered(&tags, include_prereleases)
            .ok_or_else(|| format!("no version tags found for {registry}/{repository}"))?;

        Ok(UpstreamRelease {
            version: best,
            url: None,
            published_at: None,
        })
    }

    /// Fetch paginated `/v2/{repository}/tags/list` pages following `Link: rel="next"`.
    pub async fn fetch_tags(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<Vec<String>, String> {
        let mut url = format!(
            "{}/v2/{repository}/tags/list?n={OCI_PAGE_SIZE}",
            self.base_url(registry)
        );
        let mut all_tags = Vec::new();
        let mut bearer_token: Option<String> = None;

        for _ in 0..self.max_pages {
            let resp = self
                .get_tags_page(&url, registry, repository, &mut bearer_token)
                .await?;
            let next_link = parse_next_link(resp.headers(), &url);
            let payload: TagsListResponse = resp.json().await.map_err(|err| {
                format!("invalid OCI tags JSON for {registry}/{repository}: {err}")
            })?;
            let tags = payload.tags.unwrap_or_default();
            let empty_page = tags.is_empty();
            all_tags.extend(tags);

            let Some(next) = next_link else {
                break;
            };
            if empty_page || next == url {
                break;
            }
            url = next;
        }

        Ok(all_tags)
    }

    async fn get_tags_page(
        &self,
        url: &str,
        registry: &str,
        repository: &str,
        bearer_token: &mut Option<String>,
    ) -> Result<reqwest::Response, String> {
        let mut req = self.client.get(url).header(USER_AGENT, "relwatch/0.1");
        if let Some(ref token) = bearer_token {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }

        let resp = timeout(self.timeout, req.send())
            .await
            .map_err(|_| format!("OCI lookup timed out for {registry}/{repository}"))?
            .map_err(|err| format!("OCI request failed for {registry}/{repository}: {err}"))?;

        let final_resp = if resp.status() == StatusCode::UNAUTHORIZED {
            let auth_header = resp
                .headers()
                .get(WWW_AUTHENTICATE)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    format!("OCI 401 without WWW-Authenticate for {registry}/{repository}")
                })?
                .to_string();
            let token = self.fetch_bearer_token(&auth_header).await?;
            *bearer_token = Some(token.clone());
            timeout(
                self.timeout,
                self.client
                    .get(url)
                    .header(USER_AGENT, "relwatch/0.1")
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .send(),
            )
            .await
            .map_err(|_| format!("OCI authenticated lookup timed out for {registry}/{repository}"))?
            .map_err(|err| format!("OCI authenticated request failed: {err}"))?
        } else {
            resp
        };

        if !final_resp.status().is_success() {
            return Err(format!(
                "OCI HTTP {} for {registry}/{repository}",
                final_resp.status().as_u16()
            ));
        }

        Ok(final_resp)
    }

    async fn fetch_bearer_token(&self, www_authenticate: &str) -> Result<String, String> {
        let params = parse_bearer_challenge(www_authenticate)
            .ok_or_else(|| format!("unsupported WWW-Authenticate challenge: {www_authenticate}"))?;

        let realm = params
            .get("realm")
            .ok_or_else(|| "WWW-Authenticate missing realm".to_string())?;
        let mut token_url = url::Url::parse(realm)
            .map_err(|err| format!("invalid bearer realm URL '{realm}': {err}"))?;
        {
            let mut query = token_url.query_pairs_mut();
            if let Some(service) = params.get("service") {
                query.append_pair("service", service);
            }
            if let Some(scope) = params.get("scope") {
                query.append_pair("scope", scope);
            }
        }

        let resp = timeout(self.timeout, self.client.get(token_url).send())
            .await
            .map_err(|_| "OCI token endpoint timed out".to_string())?
            .map_err(|err| format!("OCI token request failed: {err}"))?;
        if !resp.status().is_success() {
            return Err(format!("OCI token HTTP {}", resp.status().as_u16()));
        }

        let token_body: BearerTokenResponse = resp
            .json()
            .await
            .map_err(|err| format!("invalid OCI token JSON: {err}"))?;
        token_body
            .token
            .or(token_body.access_token)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| "OCI token response missing token".to_string())
    }
}

/// Parse `Bearer realm="...",service="...",scope="..."`.
pub fn parse_bearer_challenge(header: &str) -> Option<HashMap<String, String>> {
    let rest = header.trim().strip_prefix("Bearer ")?;
    let mut map = HashMap::new();
    for part in rest.split(',') {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        let cleaned = v.trim().trim_matches('"');
        map.insert(k.trim().to_string(), cleaned.to_string());
    }
    Some(map)
}

/// Choose the highest stable SemVer / dotted-numeric tag from an OCI tag list.
pub fn select_highest_version_tag(tags: &[String]) -> Option<String> {
    select_highest_version_tag_filtered(tags, false)
}

/// Choose the highest SemVer / dotted-numeric tag from an OCI tag list, optionally allowing pre-releases.
pub fn select_highest_version_tag_filtered(
    tags: &[String],
    include_prereleases: bool,
) -> Option<String> {
    let mut candidates: Vec<&String> = tags
        .iter()
        .filter(|tag| {
            let lower = tag.to_ascii_lowercase();
            !IGNORED_TAGS.iter().any(|ignored| lower == *ignored)
                && !lower.ends_with(".sig")
                && !lower.ends_with(".att")
                && !lower.ends_with(".sbom")
                && !lower.starts_with("sha256-")
                && !has_non_release_prefix(tag)
                && (include_prereleases || !is_prerelease_tag(tag))
                && tag.chars().any(|c| c.is_ascii_digit())
                && compare_version_order(tag, tag, None).is_some()
        })
        .collect();

    candidates.sort_by(|a, b| compare_version_order(a, b, None).unwrap_or(Ordering::Equal));
    candidates.last().map(|s| (*s).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_highest_tag_ignores_signatures_and_floating() {
        let tags = vec![
            "latest".to_string(),
            "v1.2.0".to_string(),
            "v1.10.0".to_string(),
            "v1.10.0.sig".to_string(),
            "sha256-abcdef".to_string(),
            "v1.3.0-rc.1".to_string(),
        ];
        assert_eq!(
            select_highest_version_tag(&tags).as_deref(),
            Some("v1.10.0")
        );
    }

    #[test]
    fn select_highest_tag_ignores_non_release_prefixes() {
        let tags = vec![
            "v0.19.0".to_string(),
            "v2.45.0".to_string(),
            "pr-638".to_string(),
            "issue-681".to_string(),
            "sha-9996662".to_string(),
            "dev-9.9.9".to_string(),
            "build-9.9.9".to_string(),
        ];
        assert_eq!(
            select_highest_version_tag(&tags).as_deref(),
            Some("v2.45.0")
        );
    }

    #[test]
    fn select_highest_tag_excludes_prereleases_by_default() {
        let tags = vec![
            "v2.28.0".to_string(),
            "v2.29.0-beta-7".to_string(),
            "v2.29.0-rc.1".to_string(),
            "0.7.6-nbxyz10".to_string(),
        ];
        assert_eq!(
            select_highest_version_tag(&tags).as_deref(),
            Some("v2.28.0")
        );
        assert_eq!(
            select_highest_version_tag_filtered(&tags, true).as_deref(),
            Some("v2.29.0-rc.1")
        );
    }

    #[test]
    fn parse_bearer_challenge_fields() {
        let map = parse_bearer_challenge(
            r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="repository:library/nginx:pull""#,
        )
        .unwrap();
        assert_eq!(map.get("realm").unwrap(), "https://auth.docker.io/token");
        assert_eq!(map.get("service").unwrap(), "registry.docker.io");
        assert_eq!(map.get("scope").unwrap(), "repository:library/nginx:pull");
    }
}
