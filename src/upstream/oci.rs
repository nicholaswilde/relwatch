use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{
    AUTHORIZATION, ETAG, IF_NONE_MATCH, RETRY_AFTER, USER_AGENT, WWW_AUTHENTICATE,
};
use reqwest::StatusCode;
use serde::Deserialize;
use tokio::sync::{Mutex, RwLock, Semaphore};
use tokio::time::timeout;

use crate::probe::compose::{extract_tag_flavor, is_floating_tag};
use crate::upstream::{parse_next_link, DiskCache, DiskCacheEntry, UpstreamRelease};
use crate::version::{
    compare_oci_partial_order, compare_version_order, has_non_release_prefix, is_prerelease_tag,
};

const IGNORED_TAGS: &[&str] = &[
    "latest", "edge", "nightly", "dev", "main", "master", "beta", "stable", "canary",
];
const OCI_PAGE_SIZE: usize = 1000;
const DEFAULT_MAX_OCI_PAGES: usize = 50;
const DEFAULT_PER_REGISTRY_CONCURRENCY: usize = 2;
const DEFAULT_MAX_RETRIES: usize = 3;
const DEFAULT_RETRY_BASE_DELAY: Duration = Duration::from_millis(500);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);
const DEFAULT_TOKEN_TTL_SECS: u64 = 300;

#[derive(Clone, Debug)]
struct CachedBearerToken {
    token: String,
    expires_at: Instant,
}

/// OCI Distribution v2 registry client (Docker Hub, GHCR, LSCR, Quay).
#[derive(Clone, Debug)]
pub struct OciClient {
    client: reqwest::Client,
    timeout: Duration,
    registry_overrides: HashMap<String, String>,
    github_token: Option<String>,
    registry_auths: HashMap<String, String>,
    max_pages: usize,
    token_cache: Arc<RwLock<HashMap<(String, String), CachedBearerToken>>>,
    registry_semaphores: Arc<Mutex<HashMap<String, Arc<Semaphore>>>>,
    per_registry_concurrency: usize,
    max_retries: usize,
    retry_base_delay: Duration,
    disk_cache: Option<DiskCache>,
}

enum OciV2TagsFetch {
    NotModified {
        etag: Option<String>,
    },
    Tags {
        tags: Vec<String>,
        etag: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
struct TagsListResponse {
    tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct BearerTokenResponse {
    token: Option<String>,
    access_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct DockerConfigFile {
    auths: Option<HashMap<String, DockerConfigAuth>>,
}

#[derive(Debug, Deserialize)]
struct DockerConfigAuth {
    auth: Option<String>,
    username: Option<String>,
    password: Option<String>,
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
            token_cache: Arc::new(RwLock::new(HashMap::new())),
            registry_semaphores: Arc::new(Mutex::new(HashMap::new())),
            per_registry_concurrency: DEFAULT_PER_REGISTRY_CONCURRENCY,
            max_retries: DEFAULT_MAX_RETRIES,
            retry_base_delay: DEFAULT_RETRY_BASE_DELAY,
            disk_cache: None,
        }
    }

    /// Attach a local short-TTL disk cache (with `ETag`/`If-None-Match` support).
    pub fn with_disk_cache(mut self, cache: DiskCache) -> Self {
        self.disk_cache = Some(cache);
        self
    }

    pub fn with_max_pages(mut self, max_pages: usize) -> Self {
        self.max_pages = max_pages.max(1);
        self
    }

    /// Limit concurrent OCI operations per normalized registry host.
    pub fn with_per_registry_concurrency(mut self, limit: usize) -> Self {
        self.per_registry_concurrency = limit.max(1);
        self
    }

    /// Configure HTTP 429/5xx retry attempts and exponential backoff base delay.
    pub fn with_retry_policy(mut self, max_retries: usize, base_delay: Duration) -> Self {
        self.max_retries = max_retries;
        self.retry_base_delay = base_delay;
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

    /// Supply explicit Docker Hub credentials (`username` + `token`/password) for `registry-1.docker.io`.
    pub fn with_docker_hub_credentials(self, username: Option<&str>, token: Option<&str>) -> Self {
        let user = username.map(str::trim).filter(|s| !s.is_empty());
        let tok = token.map(str::trim).filter(|s| !s.is_empty());
        if let (Some(u), Some(t)) = (user, tok) {
            let encoded = base64_encode(format!("{u}:{t}").as_bytes());
            return self.with_registry_auth("registry-1.docker.io", encoded);
        }
        self
    }

    /// Load Docker Hub credentials from `DOCKER_HUB_USERNAME` and `DOCKER_HUB_TOKEN` if both are set.
    pub fn with_docker_hub_env(self) -> Self {
        let user = std::env::var("DOCKER_HUB_USERNAME").ok();
        let tok = std::env::var("DOCKER_HUB_TOKEN").ok();
        self.with_docker_hub_credentials(user.as_deref(), tok.as_deref())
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

    /// Load registry credentials from `$DOCKER_CONFIG/config.json`, `$HOME/.docker/config.json`, or `$USERPROFILE/.docker/config.json` if present.
    pub fn with_default_docker_config(self) -> Self {
        let path = std::env::var_os("DOCKER_CONFIG")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("config.json"))
            .or_else(|| {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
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

    async fn registry_semaphore(&self, registry: &str) -> Arc<Semaphore> {
        let key = normalize_registry_key(registry);
        let mut guard = self.registry_semaphores.lock().await;
        Arc::clone(
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(Semaphore::new(self.per_registry_concurrency))),
        )
    }

    async fn cached_bearer_token(&self, registry: &str, scope: &str) -> Option<String> {
        let key = (normalize_registry_key(registry), scope.to_string());
        let guard = self.token_cache.read().await;
        guard
            .get(&key)
            .filter(|entry| Instant::now() < entry.expires_at)
            .map(|entry| entry.token.clone())
    }

    async fn store_bearer_token(
        &self,
        registry: &str,
        scope: &str,
        token: String,
        expires_in: Option<u64>,
    ) {
        let ttl_secs = expires_in
            .unwrap_or(DEFAULT_TOKEN_TTL_SECS)
            .saturating_sub(5)
            .max(1);
        let key = (normalize_registry_key(registry), scope.to_string());
        let mut guard = self.token_cache.write().await;
        guard.insert(
            key,
            CachedBearerToken {
                token,
                expires_at: Instant::now() + Duration::from_secs(ttl_secs),
            },
        );
    }

    async fn invalidate_bearer_token(&self, registry: &str, scope: &str) {
        let key = (normalize_registry_key(registry), scope.to_string());
        let mut guard = self.token_cache.write().await;
        guard.remove(&key);
    }

    async fn send_with_retry<F>(
        &self,
        mut build_req: F,
        timeout_msg: &str,
        err_prefix: &str,
    ) -> Result<reqwest::Response, String>
    where
        F: FnMut() -> reqwest::RequestBuilder,
    {
        for attempt in 0..=self.max_retries {
            let resp = timeout(self.timeout, build_req().send())
                .await
                .map_err(|_| timeout_msg.to_string())?
                .map_err(|err| format!("{err_prefix}: {err}"))?;

            let status = resp.status();
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if retryable && attempt < self.max_retries {
                let retry_after = resp
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_retry_after);
                let delay = retry_after.unwrap_or_else(|| {
                    self.retry_base_delay
                        .saturating_mul(1u32 << attempt.min(6))
                        .min(MAX_RETRY_DELAY)
                });
                tokio::time::sleep(delay).await;
                continue;
            }

            return Ok(resp);
        }
        unreachable!("retry loop always returns before exhausting iterations")
    }

    /// Fetch paginated `/v2/{repository}/tags/list` pages following `Link: rel="next"`, with Quay v1 fallback.
    pub async fn fetch_tags(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<Vec<String>, String> {
        let active_cache = self.disk_cache.as_ref().filter(|c| c.is_enabled());
        let cache_key = format!("{}|{repository}", self.base_url(registry));
        let mut stale_entry: Option<(DiskCacheEntry, Vec<String>)> = None;
        if let Some(cache) = active_cache {
            if let Some(entry) = cache.load("oci", &cache_key) {
                if entry.status == StatusCode::OK.as_u16() {
                    if let Ok(tags) = serde_json::from_str::<Vec<String>>(&entry.body) {
                        if entry.is_fresh(cache.ttl()) {
                            return Ok(tags);
                        }
                        if entry.etag.is_some() {
                            stale_entry = Some((entry, tags));
                        }
                    }
                }
            }
        }

        let _permit = self
            .registry_semaphore(registry)
            .await
            .acquire_owned()
            .await;
        let if_none_match = stale_entry.as_ref().and_then(|(e, _)| e.etag.as_deref());
        match self
            .fetch_v2_tags(registry, repository, if_none_match)
            .await
        {
            Ok(OciV2TagsFetch::NotModified { etag }) => {
                if let Some((entry, tags)) = stale_entry {
                    if let Some(cache) = active_cache {
                        cache.touch("oci", &cache_key, entry, etag);
                    }
                    Ok(tags)
                } else {
                    Err(format!(
                        "unexpected OCI 304 Not Modified without cached body for {registry}/{repository}"
                    ))
                }
            }
            Ok(OciV2TagsFetch::Tags { tags, etag }) => {
                if let Some(cache) = active_cache {
                    if let Ok(json) = serde_json::to_string(&tags) {
                        cache.store("oci", &cache_key, StatusCode::OK.as_u16(), etag, json);
                    }
                }
                Ok(tags)
            }
            Err(v2_err) if registry.eq_ignore_ascii_case("quay.io") => {
                let tags = self
                    .fetch_quay_v1_tags(registry, repository)
                    .await
                    .map_err(|v1_err| format!("{v2_err}; Quay v1 fallback failed: {v1_err}"))?;
                if let Some(cache) = active_cache {
                    if let Ok(json) = serde_json::to_string(&tags) {
                        cache.store("oci", &cache_key, StatusCode::OK.as_u16(), None, json);
                    }
                }
                Ok(tags)
            }
            Err(err) => Err(err),
        }
    }

    async fn fetch_v2_tags(
        &self,
        registry: &str,
        repository: &str,
        if_none_match: Option<&str>,
    ) -> Result<OciV2TagsFetch, String> {
        let mut url = format!(
            "{}/v2/{repository}/tags/list?n={OCI_PAGE_SIZE}",
            self.base_url(registry)
        );
        let mut all_tags = Vec::new();
        let default_scope = format!("repository:{repository}:pull");
        let mut auth_header_val: Option<String> = self
            .cached_bearer_token(registry, &default_scope)
            .await
            .map(|tok| format!("Bearer {tok}"));
        let mut first_page_etag: Option<String> = None;
        let mut page_count = 0usize;

        for page_idx in 0..self.max_pages {
            let page_etag = if page_idx == 0 { if_none_match } else { None };
            let resp = self
                .get_tags_page(&url, registry, repository, &mut auth_header_val, page_etag)
                .await?;
            if page_idx == 0 && resp.status() == StatusCode::NOT_MODIFIED {
                let etag = resp
                    .headers()
                    .get(ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                return Ok(OciV2TagsFetch::NotModified { etag });
            }
            page_count += 1;
            if page_idx == 0 {
                first_page_etag = resp
                    .headers()
                    .get(ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
            }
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

        let cache_etag = if page_count == 1 {
            first_page_etag
        } else {
            None
        };
        Ok(OciV2TagsFetch::Tags {
            tags: all_tags,
            etag: cache_etag,
        })
    }

    async fn fetch_quay_v1_tags(
        &self,
        registry: &str,
        repository: &str,
    ) -> Result<Vec<String>, String> {
        let base = self.base_url(registry);
        let mut basic_auth = self.basic_auth_for_registry(registry);
        let mut all_tags = Vec::new();
        let timeout_msg = format!("Quay tag lookup timed out for {registry}/{repository}");
        let err_prefix = format!("Quay tag request failed for {registry}/{repository}");

        for page in 1..=self.max_pages {
            let url = format!(
                "{base}/api/v1/repository/{repository}/tag/?onlyActiveTags=true&limit=100&page={page}"
            );
            let mut resp = self
                .send_with_retry(
                    || {
                        let mut req = self.client.get(&url).header(USER_AGENT, "relwatch/0.1");
                        if let Some(ref b64) = basic_auth {
                            req = req.header(AUTHORIZATION, format!("Basic {b64}"));
                        }
                        req
                    },
                    &timeout_msg,
                    &err_prefix,
                )
                .await?;

            if basic_auth.is_some()
                && matches!(
                    resp.status(),
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
                )
            {
                // Fall back to anonymous Quay v1 lookup when stored credentials are rejected/unscoped.
                basic_auth = None;
                resp = self
                    .send_with_retry(
                        || self.client.get(&url).header(USER_AGENT, "relwatch/0.1"),
                        &timeout_msg,
                        &err_prefix,
                    )
                    .await?;
            }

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
        if_none_match: Option<&str>,
    ) -> Result<reqwest::Response, String> {
        let timeout_msg = format!("OCI lookup timed out for {registry}/{repository}");
        let err_prefix = format!("OCI request failed for {registry}/{repository}");
        let resp = self
            .send_with_retry(
                || {
                    let mut req = self.client.get(url).header(USER_AGENT, "relwatch/0.1");
                    if let Some(ref val) = auth_header_val {
                        req = req.header(AUTHORIZATION, val.as_str());
                    }
                    if let Some(etag) = if_none_match {
                        req = req.header(IF_NONE_MATCH, etag);
                    }
                    req
                },
                &timeout_msg,
                &err_prefix,
            )
            .await?;

        let final_resp = if resp.status() == StatusCode::UNAUTHORIZED {
            let www_auth = resp
                .headers()
                .get(WWW_AUTHENTICATE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let sent_bearer = auth_header_val
                .as_deref()
                .is_some_and(|v| v.starts_with("Bearer "));
            let next_auth = match www_auth {
                Some(ref hdr) if parse_bearer_challenge(hdr).is_some() => {
                    let token = self
                        .fetch_bearer_token(hdr, registry, repository, sent_bearer)
                        .await?;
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
            self.send_with_retry(
                || {
                    let mut req = self
                        .client
                        .get(url)
                        .header(USER_AGENT, "relwatch/0.1")
                        .header(AUTHORIZATION, next_auth.as_str());
                    if let Some(etag) = if_none_match {
                        req = req.header(IF_NONE_MATCH, etag);
                    }
                    req
                },
                &format!("OCI authenticated lookup timed out for {registry}/{repository}"),
                "OCI authenticated request failed",
            )
            .await?
        } else {
            resp
        };

        if !final_resp.status().is_success() && final_resp.status() != StatusCode::NOT_MODIFIED {
            return Err(format!(
                "OCI HTTP {} for {registry}/{repository}",
                final_resp.status().as_u16()
            ));
        }

        Ok(final_resp)
    }

    async fn request_bearer_token_http(
        &self,
        token_url: &url::Url,
        basic_auth: Option<&str>,
    ) -> Result<(String, Option<u64>), String> {
        let mut resp = self
            .send_with_retry(
                || {
                    let mut req = self.client.get(token_url.clone());
                    if let Some(b64) = basic_auth {
                        req = req.header(AUTHORIZATION, format!("Basic {b64}"));
                    }
                    req
                },
                "OCI token endpoint timed out",
                "OCI token request failed",
            )
            .await?;

        if basic_auth.is_some()
            && matches!(
                resp.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            )
        {
            // Fall back to anonymous pull token when local credentials are rejected/unscoped.
            resp = self
                .send_with_retry(
                    || self.client.get(token_url.clone()),
                    "OCI token endpoint timed out",
                    "OCI token request failed",
                )
                .await?;
        }

        if !resp.status().is_success() {
            return Err(format!("OCI token HTTP {}", resp.status().as_u16()));
        }

        let token_body: BearerTokenResponse = resp
            .json()
            .await
            .map_err(|err| format!("invalid OCI token JSON: {err}"))?;
        let expires_in = token_body.expires_in;
        let token = token_body
            .token
            .or(token_body.access_token)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| "OCI token response missing token".to_string())?;
        Ok((token, expires_in))
    }

    async fn fetch_bearer_token(
        &self,
        www_authenticate: &str,
        registry: &str,
        repository: &str,
        bypass_cache: bool,
    ) -> Result<String, String> {
        let params = parse_bearer_challenge(www_authenticate)
            .ok_or_else(|| format!("unsupported WWW-Authenticate challenge: {www_authenticate}"))?;

        let scope_key = params
            .get("scope")
            .cloned()
            .unwrap_or_else(|| format!("repository:{repository}:pull"));

        if bypass_cache {
            self.invalidate_bearer_token(registry, &scope_key).await;
        } else if let Some(cached) = self.cached_bearer_token(registry, &scope_key).await {
            return Ok(cached);
        }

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
        let (token, expires_in) = self
            .request_bearer_token_http(&token_url, basic_auth.as_deref())
            .await?;
        self.store_bearer_token(registry, &scope_key, token.clone(), expires_in)
            .await;
        Ok(token)
    }
}

/// Parse numeric `Retry-After` seconds header, capped at `MAX_RETRY_DELAY`.
pub fn parse_retry_after(value: &str) -> Option<Duration> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .map(|secs| Duration::from_secs(secs).min(MAX_RETRY_DELAY))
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
            let auth = v
                .auth
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .or_else(|| {
                    let user = v
                        .username
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?;
                    let pass = v
                        .password
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?;
                    Some(base64_encode(format!("{user}:{pass}").as_bytes()))
                })?;
            Some((normalize_registry_key(&k), auth))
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

fn is_base_oci_version_candidate(tag: &str, include_prereleases: bool) -> bool {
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
}

/// Choose the highest SemVer / dotted-numeric tag matching `flavor` (if any matching flavor tag exists), otherwise falling back across all valid tags (or major-only tags when no dotted tags exist).
pub fn select_highest_version_tag_for_flavor(
    tags: &[String],
    include_prereleases: bool,
    flavor: Option<&str>,
) -> Option<String> {
    let dotted_candidates: Vec<&String> = tags
        .iter()
        .filter(|tag| {
            is_base_oci_version_candidate(tag, include_prereleases)
                && compare_version_order(tag, tag, None).is_some()
        })
        .collect();

    if let Some(target_flavor) = flavor
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| !f.is_empty())
    {
        let mut flavor_matches: Vec<&String> = dotted_candidates
            .iter()
            .copied()
            .filter(|tag| extract_tag_flavor(tag).as_deref() == Some(target_flavor.as_str()))
            .collect();
        if !flavor_matches.is_empty() {
            flavor_matches
                .sort_by(|a, b| compare_version_order(a, b, None).unwrap_or(Ordering::Equal));
            return flavor_matches.last().map(|s| (*s).clone());
        }

        let mut partial_flavor_matches: Vec<&String> = tags
            .iter()
            .filter(|tag| {
                is_base_oci_version_candidate(tag, include_prereleases)
                    && extract_tag_flavor(tag).as_deref() == Some(target_flavor.as_str())
                    && compare_oci_partial_order(tag, tag).is_some()
            })
            .collect();
        if !partial_flavor_matches.is_empty() {
            partial_flavor_matches
                .sort_by(|a, b| compare_oci_partial_order(a, b).unwrap_or(Ordering::Equal));
            return partial_flavor_matches.last().map(|s| (*s).clone());
        }
    }

    if !dotted_candidates.is_empty() {
        let mut sorted = dotted_candidates;
        sorted.sort_by(|a, b| compare_version_order(a, b, None).unwrap_or(Ordering::Equal));
        return sorted.last().map(|s| (*s).clone());
    }

    let mut partial_candidates: Vec<&String> = tags
        .iter()
        .filter(|tag| {
            is_base_oci_version_candidate(tag, include_prereleases)
                && compare_oci_partial_order(tag, tag).is_some()
        })
        .collect();
    partial_candidates.sort_by(|a, b| compare_oci_partial_order(a, b).unwrap_or(Ordering::Equal));
    partial_candidates.last().map(|s| (*s).clone())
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

        let prefix_tags = vec![
            "pg14-v0.2.0".to_string(),
            "pg14-v0.3.0".to_string(),
            "pg15-v0.4.0".to_string(),
        ];
        assert_eq!(
            select_highest_version_tag_for_flavor(&prefix_tags, false, Some("pg14")).as_deref(),
            Some("pg14-v0.3.0")
        );

        let major_only = vec!["16".to_string(), "17".to_string(), "17-alpine".to_string()];
        assert_eq!(
            select_highest_version_tag_for_flavor(&major_only, false, None).as_deref(),
            Some("17")
        );
        assert_eq!(
            select_highest_version_tag_for_flavor(&major_only, false, Some("alpine")).as_deref(),
            Some("17-alpine")
        );
    }

    #[test]
    fn docker_config_parsing_and_base64_encode() {
        assert_eq!(base64_encode(b"token:ghp_abc"), "dG9rZW46Z2hwX2FiYw==");
        let cfg = r#"{
            "auths": {
                "https://index.docker.io/v1/": { "auth": "dXNlcjpwYXNz" },
                "ghcr.io": { "auth": "dG9rZW46Z2hwX3Rlc3Q=" },
                "quay.io": { "username": "robot", "password": "secret" },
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
        assert_eq!(
            auths.get("quay.io").map(String::as_str),
            Some("cm9ib3Q6c2VjcmV0")
        );
        assert!(!auths.contains_key("empty.example"));
    }

    #[test]
    fn parse_retry_after_seconds_and_caps_at_max() {
        assert_eq!(parse_retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after(" 0 "), Some(Duration::from_secs(0)));
        assert_eq!(parse_retry_after("120"), Some(MAX_RETRY_DELAY));
        assert_eq!(parse_retry_after("invalid"), None);
    }
}
