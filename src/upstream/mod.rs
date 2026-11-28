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
