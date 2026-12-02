use tokio::time::timeout;

use crate::probe::{BoxFuture, InstalledVersion, Probe, ProbeContext};
use crate::version::extract_version;

/// Probe an HTTP/HTML/JSON endpoint for an installed version string.
#[derive(Clone, Debug)]
pub struct HttpProbe {
    pub url: String,
    pub regex: Option<String>,
    pub json_pointer: Option<String>,
}

impl Probe for HttpProbe {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>> {
        Box::pin(async move {
            let resp = timeout(ctx.timeout, ctx.http_client.get(&self.url).send())
                .await
                .map_err(|_| {
                    format!(
                        "HTTP probe timed out after {}s for {}",
                        ctx.timeout.as_secs(),
                        self.url
                    )
                })?
                .map_err(|err| format!("HTTP request failed for {}: {err}", self.url))?;

            let status = resp.status();
            if !status.is_success() {
                return Err(format!("HTTP {} from {}", status.as_u16(), self.url));
            }

            let body = timeout(ctx.timeout, resp.text())
                .await
                .map_err(|_| format!("HTTP body read timed out for {}", self.url))?
                .map_err(|err| format!("failed reading HTTP body from {}: {err}", self.url))?;

            if let Some(ref ptr) = self.json_pointer {
                let json: serde_json::Value = serde_json::from_str(&body)
                    .map_err(|err| format!("invalid JSON from {}: {err}", self.url))?;
                let val = json
                    .pointer(ptr)
                    .ok_or_else(|| format!("JSON pointer '{ptr}' not found in {}", self.url))?;
                let raw = match val {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Number(n) => n.to_string(),
                    other => {
                        return Err(format!(
                            "JSON pointer '{ptr}' at {} is not a scalar: {other}",
                            self.url
                        ))
                    }
                };
                let version = extract_version(&raw, self.regex.as_deref()).unwrap_or(raw.clone());
                return Ok(InstalledVersion {
                    version,
                    raw,
                    source: self.url.clone(),
                    bin_path: None,
                });
            }

            let version = extract_version(&body, self.regex.as_deref())
                .ok_or_else(|| format!("no version matched in HTTP response from {}", self.url))?;
            Ok(InstalledVersion {
                version,
                raw: body.chars().take(120).collect(),
                source: self.url.clone(),
                bin_path: None,
            })
        })
    }
}
