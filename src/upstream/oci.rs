use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, USER_AGENT, WWW_AUTHENTICATE};
use reqwest::StatusCode;
use serde::Deserialize;
use tokio::time::timeout;

use crate::probe::compose::{extract_tag_flavor, is_floating_tag};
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
    github_token: Option<String>,
    registry_auths: HashMap<String, String>,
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

#[derive(Debug, Deserialize)]
struct DockerConfigFile {
    auths: Option<HashMap<String, DockerConfigAuth>>,
}

#[derive(Debug, Deserialize)]
struct DockerConfigAuth {
    auth: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QuayTagsResponse {
    tags: Option<Vec<QuayTagEntry>>,
    has_additional: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct QuayTagEntry {
    name: String,
}

impl OciClient {
    pub fn new(client: reqwest::Client, timeout: Duration) -> Self {
        Self {
            client,
            timeout,
            registry_overrides: HashMap::new(),
            github_token: None,
            registry_auths: HashMap::new(),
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

    /// Supply a GitHub token used for authenticated GHCR (`ghcr.io`) Bearer token exchange.
    pub fn with_github_token(mut self, token: Option<String>) -> Self {
        self.github_token = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        self
    }

    /// Supply a base64 `user:password` credential for a specific registry host.
    pub fn with_registry_auth(
        mut self,
        registry: impl Into<String>,
        basic_auth_b64: impl Into<String>,
    ) -> Self {
        let auth = basic_auth_b64.into().trim().to_string();
        if !auth.is_empty() {
            self.registry_auths
                .insert(normalize_registry_key(&registry.into()), auth);
        }
        self
    }

    /// Load registry credentials from an explicit Docker `config.json` path (ignores missing/invalid files).
    pub fn with_docker_config_path(mut self, path: &Path) -> Self {
        if let Ok(contents) = std::fs::read_to_string(path) {
            for (reg, auth) in parse_docker_config_auths(&contents) {
                self.registry_auths.entry(reg).or_insert(auth);
            }
        }
        self
    }

    /// Load registry credentials from `$DOCKER_CONFIG/config.json` or `$HOME/.docker/config.json` if present.
    pub fn with_default_docker_config(self) -> Self {
        let path = std::env::var_os("DOCKER_CONFIG")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("config.json"))
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|home| PathBuf::from(home).join(".docker").join("config.json"))
            });
        match path {
            Some(p) => self.with_docker_config_path(&p),
            None => self,
        }
    }

    fn base_url(&self, registry: &str) -> String {
        if let Some(override_url) = self.registry_overrides.get(registry) {
            return override_url.clone();
        }
        format!("https://{registry}")
    }

    fn basic_auth_for_registry(&self, registry: &str) -> Option<String> {
        let norm = normalize_registry_key(registry);
        if let Some(auth) = self.registry_auths.get(&norm) {
            return Some(auth.clone());
        }
        if norm == "ghcr.io" {
            if let Some(ref tok) = self.github_token {
                return Some(base64_encode(format!("token:{tok}").as_bytes()));
            }
        }
        None
    }

    /// Look up the highest stable version tag for an OCI repository.
    pub async fn latest_tag(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<UpstreamRelease, String> {
        self.latest_tag_for_flavor(registry, repository, false, None)
            .await
    }

    /// Look up the highest version tag for an OCI repository, optionally including pre-releases.
    pub async fn latest_tag_with_prereleases(
        &self,
        registry: &str,
        repository: &str,
        include_prereleases: bool,
    ) -> Result<UpstreamRelease, String> {
        self.latest_tag_for_flavor(registry, repository, include_prereleases, None)
            .await
    }

    /// Look up the highest version tag matching an optional flavor track and pre-release policy.
    pub async fn latest_tag_for_flavor(
        &self,
        registry: &str,
        repository: &str,
        include_prereleases: bool,
        flavor: Option<&str>,
    ) -> Result<UpstreamRelease, String> {
        let tags = self.fetch_tags(registry, repository).await?;
        let best = select_highest_version_tag_for_flavor(&tags, include_prereleases, flavor)
            .ok_or_else(|| format!("no version tags found for {registry}/{repository}"))?;

        Ok(UpstreamRelease {
            version: best,
            url: None,
            published_at: None,
        })
    }

    /// Fetch paginated `/v2/{repository}/tags/list` pages following `Link: rel="next"`, with Quay v1 fallback.
    pub async fn fetch_tags(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<Vec<String>, String> {
        match self.fetch_v2_tags(registry, repository).await {
            Ok(tags) => Ok(tags),
            Err(v2_err) if registry.eq_ignore_ascii_case("quay.io") => self
                .fetch_quay_v1_tags(registry, repository)
                .await
                .map_err(|_| v2_err),
            Err(err) => Err(err),
        }
    }

    async fn fetch_v2_tags(&self, registry: &str, repository: &str) -> Result<Vec<String>, String> {
        let mut url = format!(
            "{}/v2/{repository}/tags/list?n={OCI_PAGE_SIZE}",
            self.base_url(registry)
        );
        let mut all_tags = Vec::new();
        let mut auth_header_val: Option<String> = None;

        for _ in 0..self.max_pages {
            let resp = self
                .get_tags_page(&url, registry, repository, &mut auth_header_val)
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

    async fn fetch_quay_v1_tags(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<Vec<String>, String> {
        let base = self.base_url(registry);
        let basic_auth = self.basic_auth_for_registry(registry);
        let mut all_tags = Vec::new();

        for page in 1..=self.max_pages {
            let url = format!(
                "{base}/api/v1/repository/{repository}/tag/?onlyActiveTags=true&limit=100&page={page}"
            );
            let mut req = self.client.get(&url).header(USER_AGENT, "relwatch/0.1");
            if let Some(ref b64) = basic_auth {
                req = req.header(AUTHORIZATION, format!("Basic {b64}"));
            }
            let resp = timeout(self.timeout, req.send())
                .await
                .map_err(|_| format!("Quay tag lookup timed out for {registry}/{repository}"))?
                .map_err(|err| {
                    format!("Quay tag request failed for {registry}/{repository}: {err}")
                })?;
            if !resp.status().is_success() {
                return Err(format!(
                    "Quay API HTTP {} for {registry}/{repository}",
                    resp.status().as_u16()
                ));
            }
            let payload: QuayTagsResponse = resp.json().await.map_err(|err| {
                format!("invalid Quay tags JSON for {registry}/{repository}: {err}")
            })?;
            let tags = payload.tags.unwrap_or_default();
            let empty = tags.is_empty();
            all_tags.extend(tags.into_iter().map(|t| t.name));
            if empty || payload.has_additional != Some(true) {
                break;
            }
        }

        Ok(all_tags)
    }

    async fn get_tags_page(
        &self,
        url: &str,
        registry: &str,
        repository: &str,
        auth_header_val: &mut Option<String>,
    ) -> Result<reqwest::Response, String> {
        let mut req = self.client.get(url).header(USER_AGENT, "relwatch/0.1");
        if let Some(ref val) = auth_header_val {
            req = req.header(AUTHORIZATION, val.as_str());
        }

        let resp = timeout(self.timeout, req.send())
            .await
            .map_err(|_| format!("OCI lookup timed out for {registry}/{repository}"))?
            .map_err(|err| format!("OCI request failed for {registry}/{repository}: {err}"))?;

        let final_resp = if resp.status() == StatusCode::UNAUTHORIZED {
            let www_auth = resp
                .headers()
                .get(WWW_AUTHENTICATE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let next_auth = match www_auth {
                Some(ref hdr) if parse_bearer_challenge(hdr).is_some() => {
                    let token = self.fetch_bearer_token(hdr, registry).await?;
                    format!("Bearer {token}")
                }
                Some(ref hdr) => {
                    if let Some(b64) = self.basic_auth_for_registry(registry) {
                        format!("Basic {b64}")
                    } else {
                        return Err(format!("unsupported WWW-Authenticate challenge: {hdr}"));
                    }
                }
                None => {
                    if let Some(b64) = self.basic_auth_for_registry(registry) {
                        format!("Basic {b64}")
                    } else {
                        return Err(format!(
                            "OCI 401 without WWW-Authenticate for {registry}/{repository}"
                        ));
                    }
                }
            };
            *auth_header_val = Some(next_auth.clone());
            timeout(
                self.timeout,
                self.client
                    .get(url)
                    .header(USER_AGENT, "relwatch/0.1")
                    .header(AUTHORIZATION, next_auth)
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

    async fn fetch_bearer_token(
        &self,
        www_authenticate: &str,
        registry: &str,
    ) -> Result<String, String> {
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

        let basic_auth = self.basic_auth_for_registry(registry);
        let mut req = self.client.get(token_url.clone());
        if let Some(ref b64) = basic_auth {
            req = req.header(AUTHORIZATION, format!("Basic {b64}"));
        }

        let mut resp = timeout(self.timeout, req.send())
            .await
            .map_err(|_| "OCI token endpoint timed out".to_string())?
            .map_err(|err| format!("OCI token request failed: {err}"))?;

        if basic_auth.is_some()
            && matches!(
                resp.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            )
        {
            // Fall back to anonymous pull token when local credentials are rejected/unscoped.
            resp = timeout(self.timeout, self.client.get(token_url).send())
                .await
                .map_err(|_| "OCI token endpoint timed out".to_string())?
                .map_err(|err| format!("OCI token request failed: {err}"))?;
        }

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

/// Normalize a Docker `config.json` registry key to a canonical lowercase host.
pub fn normalize_registry_key(key: &str) -> String {
    let trimmed = key
        .trim()
        .strip_prefix("https://")
        .or_else(|| key.trim().strip_prefix("http://"))
        .unwrap_or(key.trim());
    let host = trimmed
        .split('/')
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    match host.as_str() {
        "index.docker.io" | "docker.io" => "registry-1.docker.io".to_string(),
        _ => host,
    }
}

/// Parse Docker `config.json` `auths` entries into a map of normalized registry -> base64 credentials.
pub fn parse_docker_config_auths(json: &str) -> HashMap<String, String> {
    let Ok(parsed) = serde_json::from_str::<DockerConfigFile>(json) else {
        return HashMap::new();
    };
    let Some(auths) = parsed.auths else {
        return HashMap::new();
    };
    auths
        .into_iter()
        .filter_map(|(k, v)| {
            let auth = v.auth?.trim().to_string();
            if auth.is_empty() {
                None
            } else {
                Some((normalize_registry_key(&k), auth))
            }
        })
        .collect()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) & 0x3F] as char);
        out.push(TABLE[(n >> 12) & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

/// Parse `Bearer realm="...",service="...",scope="..."`.
pub fn parse_bearer_challenge(header: &str) -> Option<HashMap<String, String>> {
    let trimmed = header.trim();
    let prefix = trimmed.get(..7)?;
    if !prefix.eq_ignore_ascii_case("bearer ") {
        return None;
    }
    let rest = &trimmed[7..];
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
    select_highest_version_tag_for_flavor(tags, false, None)
}

/// Choose the highest SemVer / dotted-numeric tag from an OCI tag list, optionally allowing pre-releases.
pub fn select_highest_version_tag_filtered(
    tags: &[String],
    include_prereleases: bool,
) -> Option<String> {
    select_highest_version_tag_for_flavor(tags, include_prereleases, None)
}

/// Choose the highest SemVer / dotted-numeric tag matching `flavor` (if any matching flavor tag exists), otherwise falling back across all valid tags.
pub fn select_highest_version_tag_for_flavor(
    tags: &[String],
    include_prereleases: bool,
    flavor: Option<&str>,
) -> Option<String> {
    let mut candidates: Vec<&String> = tags
        .iter()
        .filter(|tag| {
            let lower = tag.to_ascii_lowercase();
            !IGNORED_TAGS.iter().any(|ignored| lower == *ignored)
                && !is_floating_tag(tag)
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

    if let Some(target_flavor) = flavor
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| !f.is_empty())
    {
        let flavor_matches: Vec<&String> = candidates
            .iter()
            .copied()
            .filter(|tag| extract_tag_flavor(tag).as_deref() == Some(target_flavor.as_str()))
            .collect();
        if !flavor_matches.is_empty() {
            candidates = flavor_matches;
        }
    }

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

    #[test]
    fn select_highest_tag_respects_flavor_track() {
        let tags = vec![
            "2.17.2-pg16".to_string(),
            "2.18.0-pg16".to_string(),
            "2.19.0-pg18-oss".to_string(),
            "latest-pg16".to_string(),
            "1.27.3-alpine".to_string(),
            "1.28.0".to_string(),
        ];
        assert_eq!(
            select_highest_version_tag_for_flavor(&tags, false, Some("pg16")).as_deref(),
            Some("2.18.0-pg16")
        );
        assert_eq!(
            select_highest_version_tag_for_flavor(&tags, false, Some("alpine")).as_deref(),
            Some("1.27.3-alpine")
        );
        assert_eq!(
            select_highest_version_tag_for_flavor(&tags, false, Some("nonexistent")).as_deref(),
            Some("2.19.0-pg18-oss")
        );
    }

    #[test]
    fn docker_config_parsing_and_base64_encode() {
        assert_eq!(base64_encode(b"token:ghp_abc"), "dG9rZW46Z2hwX2FiYw==");
        let cfg = r#"{
            "auths": {
                "https://index.docker.io/v1/": { "auth": "dXNlcjpwYXNz" },
                "ghcr.io": { "auth": "dG9rZW46Z2hwX3Rlc3Q=" },
                "empty.example": { "auth": "" }
            }
        }"#;
        let auths = parse_docker_config_auths(cfg);
        assert_eq!(
            auths.get("registry-1.docker.io").map(String::as_str),
            Some("dXNlcjpwYXNz")
        );
        assert_eq!(
            auths.get("ghcr.io").map(String::as_str),
            Some("dG9rZW46Z2hwX3Rlc3Q=")
        );
        assert!(!auths.contains_key("empty.example"));
    }
}
