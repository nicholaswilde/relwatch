pub mod github;
pub mod oci;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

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
