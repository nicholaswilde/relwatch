use tokio::process::Command;
use tokio::time::timeout;

use crate::probe::{BoxFuture, InstalledVersion, Probe, ProbeContext};
use crate::version::extract_version;

/// Probe local CLI binaries, with `uv tool` and Homebrew fallbacks.
#[derive(Clone, Debug)]
pub struct LocalProbe {
    pub name: String,
    pub bin: String,
    pub args: Option<Vec<String>>,
    pub regex: Option<String>,
}

impl Probe for LocalProbe {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>> {
        Box::pin(async move {
            let custom_args = self.args.as_ref().map(|v| vec![v.clone()]);
            let arg_candidates = custom_args
                .unwrap_or_else(|| vec![vec!["--version".to_string()], vec!["-V".to_string()]]);

            let mut last_err = String::new();
            for args in arg_candidates {
                match run_command_capture(&self.bin, &args, ctx.timeout, false).await {
                    Ok(raw) => {
                        if let Some(version) = extract_version(&raw, self.regex.as_deref()) {
                            return Ok(InstalledVersion {
                                version,
                                raw,
                                source: format!("local:{}", self.bin),
                            });
                        }
                        last_err = format!("could not extract version from `{}` output", self.bin);
                    }
                    Err(err) => {
                        last_err = err;
                    }
                }
            }

            if let Some(found) = probe_uv_tool(&self.name, &self.bin, ctx.timeout).await {
                return Ok(found);
            }
            if let Some(found) = probe_brew(&self.name, &self.bin, ctx.timeout).await {
                return Ok(found);
            }

            Err(if last_err.is_empty() {
                format!("failed to probe local binary '{}'", self.bin)
            } else {
                last_err
            })
        })
    }
}

async fn run_command_capture(
    program: &str,
    args: &[String],
    limit: std::time::Duration,
    require_success: bool,
) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).kill_on_drop(true);

    let output = timeout(limit, cmd.output())
        .await
        .map_err(|_| format!("command `{program}` timed out after {}s", limit.as_secs()))?
        .map_err(|err| format!("failed to run `{program}`: {err}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = match (stdout.is_empty(), stderr.is_empty()) {
        (false, true) => stdout,
        (true, false) => stderr,
        (false, false) => format!("{stdout}\n{stderr}"),
        (true, true) => String::new(),
    };

    if !output.status.success() && (require_success || combined.is_empty()) {
        return Err(format!("`{program}` exited with status {}", output.status));
    }

    Ok(combined)
}

/// Parse `uv tool list` stdout into an `InstalledVersion` matching `name` or `bin`.
pub fn parse_uv_tool_list(out: &str, name: &str, bin: &str) -> Option<InstalledVersion> {
    for line in out.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(pkg) = parts.next() else { continue };
        let Some(ver) = parts.next() else { continue };
        if (pkg.eq_ignore_ascii_case(name) || pkg.eq_ignore_ascii_case(bin)) && ver.starts_with('v')
        {
            return Some(InstalledVersion {
                version: ver.trim_start_matches('v').to_string(),
                raw: trimmed.to_string(),
                source: "uv-tool".to_string(),
            });
        }
    }
    None
}

/// Parse `brew list --versions <formula>` stdout into an `InstalledVersion`.
pub fn parse_brew_versions(out: &str) -> Option<InstalledVersion> {
    let trimmed = out.trim();
    trimmed
        .split_whitespace()
        .nth(1)
        .filter(|ver| ver.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(|ver| InstalledVersion {
            version: ver.to_string(),
            raw: trimmed.to_string(),
            source: "brew".to_string(),
        })
}

async fn probe_uv_tool(
    name: &str,
    bin: &str,
    limit: std::time::Duration,
) -> Option<InstalledVersion> {
    let out = run_command_capture("uv", &["tool".into(), "list".into()], limit, true)
        .await
        .ok()?;
    parse_uv_tool_list(&out, name, bin)
}

async fn probe_brew(name: &str, bin: &str, limit: std::time::Duration) -> Option<InstalledVersion> {
    for candidate in [name, bin] {
        if let Ok(out) = run_command_capture(
            "brew",
            &["list".into(), "--versions".into(), candidate.to_string()],
            limit,
            true,
        )
        .await
        {
            if let Some(found) = parse_brew_versions(&out) {
                return Some(found);
            }
        }
    }
    None
}
