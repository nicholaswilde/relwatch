pub mod github;
pub mod oci;

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, OnceCell};

use crate::config::UpstreamKind;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Upstream release metadata returned by providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpstreamRelease {
    pub version: String,
    pub url: Option<String>,
    pub published_at: Option<String>,
}

/// Deduplication key `(provider, repo_or_image, mode)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UpstreamKey {
    pub provider: String,
    pub identifier: String,
    pub mode: UpstreamKind,
}

/// Trait implemented by upstream version providers.
pub trait Upstream: Send + Sync {
    fn fetch_latest<'a>(
        &'a self,
        identifier: &'a str,
        mode: UpstreamKind,
    ) -> BoxFuture<'a, Result<UpstreamRelease, String>>;
}

type CacheEntry = Arc<OnceCell<Result<UpstreamRelease, String>>>;

/// Per-run deduplicated cache ensuring each `(provider, identifier, mode)` issues at most one request.
#[derive(Default)]
pub struct UpstreamCache {
    entries: Mutex<HashMap<UpstreamKey, CacheEntry>>,
}

impl UpstreamCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_or_fetch<F, Fut>(
        &self,
        key: UpstreamKey,
        fetcher: F,
    ) -> Result<UpstreamRelease, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<UpstreamRelease, String>>,
    {
        let cell = {
            let mut guard = self.entries.lock().await;
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };

        cell.get_or_init(fetcher).await.clone()
    }
}

static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn fnv1a_128(input: &[u8]) -> u128 {
    const OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    let mut hash = OFFSET_BASIS;
    for &byte in input {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// On-disk cached upstream HTTP payload and metadata.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskCacheEntry {
    pub stored_at_secs: u64,
    pub status: u16,
    pub etag: Option<String>,
    pub body: String,
}

impl DiskCacheEntry {
    /// Return `true` when this entry was stored strictly within `ttl`.
    pub fn is_fresh(&self, ttl: Duration) -> bool {
        !ttl.is_zero() && now_unix_secs().saturating_sub(self.stored_at_secs) < ttl.as_secs()
    }
}

/// Short-TTL local disk cache for upstream HTTP responses with `ETag` support.
#[derive(Clone, Debug)]
pub struct DiskCache {
    dir: PathBuf,
    ttl: Duration,
}

impl DiskCache {
    pub fn new(dir: PathBuf, ttl: Duration) -> Self {
        Self { dir, ttl }
    }

    pub fn is_enabled(&self) -> bool {
        !self.ttl.is_zero()
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entry_path(&self, namespace: &str, key: &str) -> PathBuf {
        let digest = fnv1a_128(key.as_bytes());
        self.dir.join(format!("{namespace}-{digest:032x}.json"))
    }

    pub fn load(&self, namespace: &str, key: &str) -> Option<DiskCacheEntry> {
        if !self.is_enabled() {
            return None;
        }
        let path = self.entry_path(namespace, key);
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<DiskCacheEntry>(&raw).ok()
    }

    pub fn store(
        &self,
        namespace: &str,
        key: &str,
        status: u16,
        etag: Option<String>,
        body: String,
    ) {
        if !self.is_enabled() {
            return;
        }
        let entry = DiskCacheEntry {
            stored_at_secs: now_unix_secs(),
            status,
            etag,
            body,
        };
        let Ok(serialized) = serde_json::to_string(&entry) else {
            return;
        };
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let dest = self.entry_path(namespace, key);
        let seq = CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .dir
            .join(format!(".{namespace}-{}-{seq}.tmp", std::process::id()));
        if std::fs::write(&tmp, &serialized).is_err() {
            return;
        }
        if std::fs::rename(&tmp, &dest).is_err() {
            let _ = std::fs::remove_file(&dest);
            if std::fs::rename(&tmp, &dest).is_err() {
                let _ = std::fs::remove_file(&tmp);
                let _ = std::fs::write(&dest, &serialized);
            }
        }
    }

    pub fn touch(
        &self,
        namespace: &str,
        key: &str,
        entry: DiskCacheEntry,
        new_etag: Option<String>,
    ) {
        let etag = new_etag.or(entry.etag);
        self.store(namespace, key, entry.status, etag, entry.body);
    }
}

/// Extract and resolve the `rel="next"` URL from RFC 8288 `Link` response headers.
pub fn parse_next_link(headers: &reqwest::header::HeaderMap, current_url: &str) -> Option<String> {
    let base = url::Url::parse(current_url).ok()?;
    for value in headers.get_all(reqwest::header::LINK) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for item in raw.split(',') {
            let mut parts = item.trim().split(';');
            let Some(href_part) = parts.next().map(str::trim) else {
                continue;
            };
            let Some(href) = href_part
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .map(str::trim)
            else {
                continue;
            };

            let is_next = parts.any(|param| {
                let Some((k, v)) = param.trim().split_once('=') else {
                    return false;
                };
                if !k.trim().eq_ignore_ascii_case("rel") {
                    return false;
                }
                let unquoted = v.trim().trim_matches('"');
                unquoted
                    .split_whitespace()
                    .any(|rel| rel.eq_ignore_ascii_case("next"))
            });

            if is_next {
                if let Ok(resolved) = base.join(href) {
                    return Some(resolved.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue, LINK};

    #[test]
    fn parse_next_link_handles_relative_absolute_and_multi_links() {
        let mut headers = HeaderMap::new();
        headers.insert(
            LINK,
            HeaderValue::from_static(
                r#"</v2/activepieces/activepieces/tags/list?last=0.30.0&n=1000>; rel="next""#,
            ),
        );
        assert_eq!(
            parse_next_link(
                &headers,
                "https://ghcr.io/v2/activepieces/activepieces/tags/list?n=1000"
            )
            .as_deref(),
            Some("https://ghcr.io/v2/activepieces/activepieces/tags/list?last=0.30.0&n=1000")
        );

        let mut multi = HeaderMap::new();
        multi.insert(
            LINK,
            HeaderValue::from_static(
                r#"<https://api.github.com/notifications?page=1>; rel="prev", <https://api.github.com/notifications?page=3>; rel=next, <https://api.github.com/notifications?page=5>; rel="last""#,
            ),
        );
        assert_eq!(
            parse_next_link(&multi, "https://api.github.com/notifications?page=2").as_deref(),
            Some("https://api.github.com/notifications?page=3")
        );

        let mut no_next = HeaderMap::new();
        no_next.insert(
            LINK,
            HeaderValue::from_static(
                r#"<https://api.github.com/notifications?page=1>; rel="prev""#,
            ),
        );
        assert_eq!(
            parse_next_link(&no_next, "https://api.github.com/notifications?page=2"),
            None
        );
    }
}
