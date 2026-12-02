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

            if let Some(found) = lookup_uv_tool(ctx.uv_tools().await, &self.name, &self.bin) {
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

pub(crate) async fn run_command_capture(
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

/// Parsed package entry from `uv tool list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UvToolEntry {
    pub package: String,
    pub version: String,
    pub raw: String,
    pub executables: Vec<String>,
}

/// Parse `uv tool list` stdout into structured package + executable entries.
pub fn parse_uv_tool_entries(out: &str) -> Vec<UvToolEntry> {
    let mut entries: Vec<UvToolEntry> = Vec::new();
    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(exe) = trimmed.strip_prefix("- ") {
            let exe_name = exe.trim();
            if !exe_name.is_empty() {
                if let Some(last) = entries.last_mut() {
                    last.executables.push(exe_name.to_string());
                }
            }
            continue;
        }

        let mut parts = trimmed.split_whitespace();
        let Some(pkg) = parts.next() else { continue };
        let Some(ver) = parts.next() else { continue };
        if let Some(clean_ver) = ver.strip_prefix('v') {
            entries.push(UvToolEntry {
                package: pkg.to_string(),
                version: clean_ver.to_string(),
                raw: trimmed.to_string(),
                executables: Vec::new(),
            });
        }
    }
    entries
}

/// Look up a cached `UvToolEntry` matching `name` or `bin` by package name or executable name.
pub fn lookup_uv_tool(entries: &[UvToolEntry], name: &str, bin: &str) -> Option<InstalledVersion> {
    for entry in entries {
        let pkg_matches =
            entry.package.eq_ignore_ascii_case(name) || entry.package.eq_ignore_ascii_case(bin);
        let exe_matches = entry
            .executables
            .iter()
            .any(|exe| exe.eq_ignore_ascii_case(name) || exe.eq_ignore_ascii_case(bin));
        if pkg_matches || exe_matches {
            return Some(InstalledVersion {
                version: entry.version.clone(),
                raw: entry.raw.clone(),
                source: "uv-tool".to_string(),
            });
        }
    }
    None
}

/// Parse `uv tool list` stdout into an `InstalledVersion` matching `name` or `bin`.
pub fn parse_uv_tool_list(out: &str, name: &str, bin: &str) -> Option<InstalledVersion> {
    let entries = parse_uv_tool_entries(out);
    lookup_uv_tool(&entries, name, bin)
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use futures::future::join_all;

    use super::*;
    use crate::config::PveExecMode;

    #[test]
    fn parse_uv_tool_entries_captures_executables_and_matches() {
        let raw = "\
ansible-core v2.18.1
- ansible
- ansible-playbook
ruff v0.9.2
- ruff
";
        let entries = parse_uv_tool_entries(raw);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].package, "ansible-core");
        assert_eq!(entries[0].version, "2.18.1");
        assert_eq!(entries[0].executables, vec!["ansible", "ansible-playbook"]);

        let found_by_exe = lookup_uv_tool(&entries, "playbook", "ansible-playbook").unwrap();
        assert_eq!(found_by_exe.version, "2.18.1");
        assert_eq!(found_by_exe.source, "uv-tool");

        let found_by_pkg = parse_uv_tool_list(raw, "ruff", "ruff").unwrap();
        assert_eq!(found_by_pkg.version, "0.9.2");
    }

    #[tokio::test]
    async fn probe_context_caches_uv_tools_across_concurrent_calls() {
        let ctx = ProbeContext::new(
            Duration::from_secs(2),
            PveExecMode::SshPct,
            reqwest::Client::new(),
        );
        let calls = Arc::new(AtomicUsize::new(0));

        let tasks = (0..10).map(|idx| {
            let ctx_clone = if idx % 2 == 0 {
                ctx.clone()
            } else {
                ctx.with_timeout(Duration::from_secs(5))
            };
            let calls_clone = Arc::clone(&calls);
            async move {
                let entries = ctx_clone
                    .uv_tools_with(|| async move {
                        calls_clone.fetch_add(1, Ordering::SeqCst);
                        parse_uv_tool_entries("ruff v0.9.2\n- ruff\n")
                    })
                    .await;
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].package, "ruff");
            }
        });

        join_all(tasks).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn local_probe_uses_cached_uv_tools_when_binary_missing() {
        let ctx = ProbeContext::new(
            Duration::from_secs(2),
            PveExecMode::SshPct,
            reqwest::Client::new(),
        )
        .with_uv_tools(parse_uv_tool_entries(
            "ansible-core v2.18.1\n- ansible-playbook\n",
        ));

        let probe = LocalProbe {
            name: "ansible-playbook".into(),
            bin: "nonexistent-relwatch-ansible-playbook".into(),
            args: None,
            regex: None,
        };
        let found = probe.probe(&ctx).await.unwrap();
        assert_eq!(found.version, "2.18.1");
        assert_eq!(found.source, "uv-tool");
    }
}
