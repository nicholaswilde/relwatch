use std::path::{Path, PathBuf};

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

/// Probe an installed version by executing a custom local command/script and reading stdout.
#[derive(Clone, Debug)]
pub struct ScriptProbe {
    pub cmd: Vec<String>,
    pub regex: Option<String>,
}

impl Probe for ScriptProbe {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>> {
        Box::pin(async move {
            let Some((program, args)) = self.cmd.split_first() else {
                return Err("script probe requires non-empty 'cmd'".to_string());
            };
            if program.trim().is_empty() {
                return Err("script probe requires non-empty program in 'cmd'".to_string());
            }

            let exec_program = if ctx.has_path_override()
                && !program.contains(std::path::MAIN_SEPARATOR)
                && !program.contains('/')
            {
                ctx.resolve_binary(program)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| program.clone())
            } else {
                program.clone()
            };

            let mut command = Command::new(&exec_program);
            command.args(args).kill_on_drop(true);

            let output = timeout(ctx.timeout, command.output())
                .await
                .map_err(|_| {
                    format!(
                        "script `{program}` timed out after {}s",
                        ctx.timeout.as_secs()
                    )
                })?
                .map_err(|err| format!("failed to run script `{program}`: {err}"))?;

            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

            if !output.status.success() {
                let detail = if !stderr.is_empty() {
                    stderr
                } else if !stdout.is_empty() {
                    stdout
                } else {
                    format!("script `{program}` failed with status {}", output.status)
                };
                return Err(detail);
            }

            if stdout.is_empty() {
                return Err(format!("script `{program}` produced empty stdout"));
            }

            let version = extract_version(&stdout, self.regex.as_deref()).ok_or_else(|| {
                format!("could not extract version from script `{program}` stdout")
            })?;

            Ok(InstalledVersion {
                version,
                raw: stdout,
                source: format!("script:{program}"),
                bin_path: None,
            })
        })
    }
}

impl Probe for LocalProbe {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>> {
        Box::pin(async move {
            let resolved_path = ctx.resolve_binary(&self.bin);
            let bin_path = resolved_path.as_ref().map(|p| p.display().to_string());
            let exec_program = if ctx.has_path_override() {
                resolved_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.bin.clone())
            } else {
                self.bin.clone()
            };

            let custom_args = self.args.as_ref().map(|v| vec![v.clone()]);
            let arg_candidates = custom_args
                .unwrap_or_else(|| vec![vec!["--version".to_string()], vec!["-V".to_string()]]);

            let mut last_err = String::new();
            for args in arg_candidates {
                match run_command_capture(&exec_program, &args, ctx.timeout, false).await {
                    Ok(raw) => {
                        if let Some(version) = extract_version(&raw, self.regex.as_deref()) {
                            return Ok(InstalledVersion {
                                version,
                                raw,
                                source: format!("local:{}", self.bin),
                                bin_path,
                            });
                        }
                        last_err = format!("could not extract version from `{}` output", self.bin);
                    }
                    Err(err) => {
                        last_err = err;
                    }
                }
            }

            if let Some(mut found) = lookup_uv_tool(ctx.uv_tools().await, &self.name, &self.bin) {
                if found.bin_path.is_none() {
                    found.bin_path = bin_path;
                }
                return Ok(found);
            }
            if let Some(mut found) = probe_brew(&self.name, &self.bin, ctx.timeout).await {
                if found.bin_path.is_none() {
                    found.bin_path = bin_path;
                }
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
                bin_path: None,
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
            bin_path: None,
        })
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Resolve `bin` across an ordered list of PATH directories (preserving PATH shadowing order).
pub fn resolve_binary_in_paths(bin: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let trimmed = bin.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        let p = PathBuf::from(trimmed);
        return is_executable_file(&p).then_some(p);
    }

    for dir in dirs {
        let candidate = dir.join(trimmed);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
        #[cfg(windows)]
        if candidate.extension().is_none() {
            let pathext =
                std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
            for ext in pathext.split(';').filter(|e| !e.is_empty()) {
                let with_ext = dir.join(format!("{trimmed}{ext}"));
                if is_executable_file(&with_ext) {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn extract_cellar_formula(slash_path: &str) -> Option<&str> {
    let mut parts = slash_path.split('/').filter(|s| !s.is_empty());
    while let Some(seg) = parts.next() {
        if seg.eq_ignore_ascii_case("cellar") {
            return parts.next().filter(|f| !f.is_empty());
        }
    }
    None
}

fn extract_segment_after_pair<'a>(
    slash_path: &'a str,
    first: &str,
    second: &str,
) -> Option<&'a str> {
    let mut parts = slash_path.split('/').filter(|s| !s.is_empty());
    let mut prev = parts.next()?;
    for seg in parts.by_ref() {
        if prev.eq_ignore_ascii_case(first) && seg.eq_ignore_ascii_case(second) {
            return parts.next().filter(|s| !s.is_empty());
        }
        prev = seg;
    }
    None
}

fn classify_path_upgrade_cmd(
    path_str: &str,
    name: &str,
    bin: &str,
    uv_tools: &[UvToolEntry],
) -> Option<String> {
    let slash_path = path_str.replace('\\', "/");
    let norm = slash_path.to_ascii_lowercase();
    if let Some(formula) = extract_cellar_formula(&slash_path) {
        return Some(format!("brew upgrade {formula}"));
    }
    if norm.contains("linuxbrew") || norm.contains("homebrew") || norm.contains("/cellar/") {
        return Some(format!("brew upgrade {name}"));
    }
    if let Some(pkg) = extract_segment_after_pair(&slash_path, "pipx", "venvs") {
        return Some(format!("pipx upgrade {pkg}"));
    }
    if let Some(tool) = extract_segment_after_pair(&slash_path, "mise", "installs") {
        return Some(format!("mise upgrade {tool}"));
    }
    if norm.contains("/mise/shims/") {
        return Some(format!("mise upgrade {name}"));
    }
    if norm.contains("/uv/tools/") {
        let pkg = extract_segment_after_pair(&slash_path, "uv", "tools")
            .map(str::to_string)
            .or_else(|| matching_uv_package(uv_tools, name, bin))
            .unwrap_or_else(|| name.to_string());
        return Some(format!("uv tool upgrade {pkg}"));
    }
    if (name.eq_ignore_ascii_case("uv") || bin.eq_ignore_ascii_case("uv"))
        && (norm.contains("/.local/bin/") || norm.contains("/.cargo/bin/"))
    {
        return Some("uv self update".to_string());
    }
    if norm.contains("/.cargo/bin/") {
        let has_sibling_binstall = Path::new(path_str).parent().is_some_and(|dir| {
            is_executable_file(&dir.join("cargo-binstall"))
                || is_executable_file(&dir.join("cargo-binstall.exe"))
        });
        if name.eq_ignore_ascii_case("cargo-binstall")
            || bin.eq_ignore_ascii_case("cargo-binstall")
            || has_sibling_binstall
        {
            return Some(format!("cargo binstall -y {name}"));
        }
        return Some(format!("cargo install {name}"));
    }
    None
}

/// Return `true` when `path_str` points to a standard OS package-managed binary directory.
pub fn is_system_bin_path(path_str: &str) -> bool {
    let slash = path_str.replace('\\', "/");
    ["/usr/bin/", "/bin/", "/usr/sbin/", "/sbin/"]
        .iter()
        .any(|prefix| slash.starts_with(prefix))
}

/// Parse owning package name from `dpkg -S <path>` stdout.
pub fn parse_dpkg_owner(stdout: &str) -> Option<String> {
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    let (owners, path_part) = line.split_once(": ")?;
    if !path_part.trim_start().starts_with('/') {
        return None;
    }
    let first_owner = owners.split(',').next()?.trim();
    let pkg = first_owner.split(':').next()?.trim();
    if pkg.is_empty() || pkg.chars().any(char::is_whitespace) {
        return None;
    }
    Some(pkg.to_string())
}

/// Parse owning package name from `rpm -qf --qf '%{NAME}\n' <path>` stdout.
pub fn parse_rpm_owner(stdout: &str) -> Option<String> {
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    if line.chars().any(char::is_whitespace) {
        return None;
    }
    Some(line.to_string())
}

/// Infer an OS package upgrade hint (`apt` / `dnf` / `yum`) for `/usr/bin` binaries via `dpkg -S` or `rpm -qf`.
pub async fn infer_system_package_upgrade_cmd(
    bin_path: &str,
    ctx: &ProbeContext,
) -> Option<String> {
    let mut candidates = Vec::new();
    if is_system_bin_path(bin_path) {
        candidates.push(bin_path.to_string());
    }
    if let Ok(canon) = std::fs::canonicalize(bin_path) {
        let canon_str = canon.to_string_lossy().to_string();
        if is_system_bin_path(&canon_str) && !candidates.contains(&canon_str) {
            candidates.push(canon_str);
        }
    }
    if candidates.is_empty() {
        return None;
    }

    if let Some(dpkg_path) = ctx.resolve_binary("dpkg") {
        let program = if ctx.has_path_override() {
            dpkg_path.to_string_lossy().to_string()
        } else {
            "dpkg".to_string()
        };
        for path in &candidates {
            if let Ok(out) =
                run_command_capture(&program, &["-S".into(), path.clone()], ctx.timeout, true).await
            {
                if let Some(pkg) = parse_dpkg_owner(&out) {
                    return Some(format!("sudo apt install --only-upgrade {pkg}"));
                }
            }
        }
        return None;
    }

    if let Some(rpm_path) = ctx.resolve_binary("rpm") {
        let program = if ctx.has_path_override() {
            rpm_path.to_string_lossy().to_string()
        } else {
            "rpm".to_string()
        };
        for path in &candidates {
            if let Ok(out) = run_command_capture(
                &program,
                &[
                    "-qf".into(),
                    "--qf".into(),
                    "%{NAME}\n".into(),
                    path.clone(),
                ],
                ctx.timeout,
                true,
            )
            .await
            {
                if let Some(pkg) = parse_rpm_owner(&out) {
                    let mgr = if ctx.resolve_binary("dnf").is_some() {
                        "dnf"
                    } else if ctx.resolve_binary("yum").is_some() {
                        "yum"
                    } else {
                        "dnf"
                    };
                    return Some(format!("sudo {mgr} upgrade {pkg}"));
                }
            }
        }
    }

    None
}

fn matching_uv_package(entries: &[UvToolEntry], name: &str, bin: &str) -> Option<String> {
    entries
        .iter()
        .find(|entry| {
            entry.package.eq_ignore_ascii_case(name)
                || entry.package.eq_ignore_ascii_case(bin)
                || entry
                    .executables
                    .iter()
                    .any(|exe| exe.eq_ignore_ascii_case(name) || exe.eq_ignore_ascii_case(bin))
        })
        .map(|entry| entry.package.clone())
}

/// Infer an upgrade command from a resolved binary path, probe source, or `uv tool list` entries.
pub fn infer_upgrade_cmd(
    name: &str,
    bin: &str,
    bin_path: Option<&str>,
    installed_source: Option<&str>,
    uv_tools: &[UvToolEntry],
) -> Option<String> {
    if let Some(path) = bin_path {
        if let Ok(canon) = std::fs::canonicalize(path) {
            let canon_str = canon.to_string_lossy();
            if let Some(cmd) = classify_path_upgrade_cmd(&canon_str, name, bin, uv_tools) {
                return Some(cmd);
            }
        }
        if let Some(cmd) = classify_path_upgrade_cmd(path, name, bin, uv_tools) {
            return Some(cmd);
        }
    }

    if installed_source == Some("uv-tool") {
        let pkg = matching_uv_package(uv_tools, name, bin).unwrap_or_else(|| name.to_string());
        return Some(format!("uv tool upgrade {pkg}"));
    }
    if installed_source == Some("brew") {
        return Some(format!("brew upgrade {name}"));
    }
    if let Some(pkg) = matching_uv_package(uv_tools, name, bin) {
        return Some(format!("uv tool upgrade {pkg}"));
    }

    None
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

    #[test]
    fn resolve_binary_and_infer_upgrade_cmd_paths() {
        let dir = tempfile::tempdir().unwrap();
        let brew_dir = dir.path().join("linuxbrew/bin");
        let local_bin = dir.path().join(".local/bin");
        std::fs::create_dir_all(&brew_dir).unwrap();
        std::fs::create_dir_all(&local_bin).unwrap();

        let brew_tool = brew_dir.join("fd");
        let local_tool = local_bin.join("fd");
        std::fs::write(&brew_tool, "#!/bin/sh\necho fd 10.2.0\n").unwrap();
        std::fs::write(&local_tool, "#!/bin/sh\necho fd 9.0.0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&brew_tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(&local_tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        // First directory in PATH wins (shows shadowing clearly).
        let resolved =
            resolve_binary_in_paths("fd", &[local_bin.clone(), brew_dir.clone()]).unwrap();
        assert_eq!(resolved, local_tool);

        let resolved_brew = resolve_binary_in_paths("fd", &[brew_dir, local_bin]).unwrap();
        assert_eq!(resolved_brew, brew_tool);

        assert_eq!(
            infer_upgrade_cmd(
                "fd",
                "fd",
                Some("/home/linuxbrew/.linuxbrew/bin/fd"),
                Some("local:fd"),
                &[]
            )
            .as_deref(),
            Some("brew upgrade fd")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "ripgrep",
                "rg",
                Some("/opt/homebrew/bin/rg"),
                Some("local:rg"),
                &[]
            )
            .as_deref(),
            Some("brew upgrade ripgrep")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "relwatch",
                "relwatch",
                Some("/home/nick/.cargo/bin/relwatch"),
                Some("local:relwatch"),
                &[]
            )
            .as_deref(),
            Some("cargo install relwatch")
        );

        let uv_entries = parse_uv_tool_entries("ansible-core v2.18.1\n- ansible-playbook\n");
        assert_eq!(
            infer_upgrade_cmd(
                "ansible-playbook",
                "ansible-playbook",
                Some("/home/nick/.local/share/uv/tools/ansible-core/bin/ansible-playbook"),
                Some("local:ansible-playbook"),
                &uv_entries
            )
            .as_deref(),
            Some("uv tool upgrade ansible-core")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "ansible-playbook",
                "ansible-playbook",
                None,
                Some("uv-tool"),
                &uv_entries
            )
            .as_deref(),
            Some("uv tool upgrade ansible-core")
        );
    }

    #[test]
    fn infer_upgrade_cmd_extracts_cellar_formula() {
        assert_eq!(
            infer_upgrade_cmd(
                "task",
                "task",
                Some("/home/linuxbrew/.linuxbrew/Cellar/go-task/3.55.0/bin/task"),
                Some("local:task"),
                &[]
            )
            .as_deref(),
            Some("brew upgrade go-task")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "shuck",
                "shuck",
                Some("/home/linuxbrew/.linuxbrew/Cellar/shuck-cli/0.2.12/bin/shuck"),
                Some("local:shuck"),
                &[]
            )
            .as_deref(),
            Some("brew upgrade shuck-cli")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "mytool",
                "mytool",
                Some("/opt/homebrew/Cellar/MyTool/1.0.0/bin/mytool"),
                Some("local:mytool"),
                &[]
            )
            .as_deref(),
            Some("brew upgrade MyTool")
        );

        #[cfg(unix)]
        {
            let dir = tempfile::tempdir().unwrap();
            let cellar_bin_dir = dir
                .path()
                .join("linuxbrew")
                .join("Cellar")
                .join("go-task")
                .join("3.55.0")
                .join("bin");
            let brew_bin_dir = dir.path().join("linuxbrew").join("bin");
            std::fs::create_dir_all(&cellar_bin_dir).unwrap();
            std::fs::create_dir_all(&brew_bin_dir).unwrap();
            let real_task = cellar_bin_dir.join("task");
            std::fs::write(&real_task, "#!/bin/sh\necho 3.55.0\n").unwrap();
            let sym_task = brew_bin_dir.join("task");
            std::os::unix::fs::symlink(&real_task, &sym_task).unwrap();
            assert_eq!(
                infer_upgrade_cmd(
                    "task",
                    "task",
                    Some(&sym_task.to_string_lossy()),
                    Some("local:task"),
                    &[]
                )
                .as_deref(),
                Some("brew upgrade go-task")
            );
        }
    }

    #[tokio::test]
    async fn script_probe_rejects_empty_cmd() {
        let ctx = ProbeContext::new(
            Duration::from_secs(2),
            PveExecMode::SshPct,
            reqwest::Client::new(),
        );
        let empty = ScriptProbe {
            cmd: Vec::new(),
            regex: None,
        };
        assert!(empty
            .probe(&ctx)
            .await
            .unwrap_err()
            .contains("non-empty 'cmd'"));

        let blank = ScriptProbe {
            cmd: vec!["   ".to_string()],
            regex: None,
        };
        assert!(blank
            .probe(&ctx)
            .await
            .unwrap_err()
            .contains("non-empty program"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn script_probe_extracts_stdout_handles_errors_timeout_and_fallback() {
        use crate::config::{ProbeKind, ProbeSpec, TargetConfig, UpstreamKind};
        use crate::probe::probe_target;

        let ctx = ProbeContext::new(
            Duration::from_secs(2),
            PveExecMode::SshPct,
            reqwest::Client::new(),
        );

        let plain = ScriptProbe {
            cmd: vec!["sh".into(), "-c".into(), "echo 'v1.4.2'".into()],
            regex: None,
        };
        let res = plain.probe(&ctx).await.unwrap();
        assert_eq!(res.version, "1.4.2");
        assert_eq!(res.source, "script:sh");

        let custom = ScriptProbe {
            cmd: vec![
                "sh".into(),
                "-c".into(),
                "echo 'stderr warning v9.9.9' >&2; echo 'build=2.8.1-rc1'".into(),
            ],
            regex: Some(r"build=([0-9]+\.[0-9]+\.[0-9]+)".into()),
        };
        let res = custom.probe(&ctx).await.unwrap();
        assert_eq!(res.version, "2.8.1");

        let empty_out = ScriptProbe {
            cmd: vec!["sh".into(), "-c".into(), "true".into()],
            regex: None,
        };
        assert!(empty_out
            .probe(&ctx)
            .await
            .unwrap_err()
            .contains("empty stdout"));

        let nonzero = ScriptProbe {
            cmd: vec![
                "sh".into(),
                "-c".into(),
                "echo 'scrape failed' >&2; exit 2".into(),
            ],
            regex: None,
        };
        assert!(nonzero
            .probe(&ctx)
            .await
            .unwrap_err()
            .contains("scrape failed"));

        let short_ctx = ProbeContext::new(
            Duration::from_millis(50),
            PveExecMode::SshPct,
            reqwest::Client::new(),
        );
        let slow = ScriptProbe {
            cmd: vec!["sh".into(), "-c".into(), "sleep 2".into()],
            regex: None,
        };
        assert!(slow
            .probe(&short_ctx)
            .await
            .unwrap_err()
            .contains("timed out"));

        let target = TargetConfig {
            name: "fallback-script".into(),
            aliases: Vec::new(),
            group: None,
            repo: Some("acme/app".into()),
            image: None,
            upstream: UpstreamKind::Release,
            tag_prefix: None,
            probe_spec: ProbeSpec {
                probe: ProbeKind::Local,
                bin: Some("definitely-missing-relwatch-bin".into()),
                args: None,
                host: None,
                user: None,
                node: None,
                vmid: None,
                hostname: None,
                cmd: None,
                url: None,
                regex: None,
                json_pointer: None,
            },
            timeout_secs: None,
            upgrade_cmd: None,
            fallback_probe: Some(ProbeSpec {
                probe: ProbeKind::Script,
                bin: None,
                args: None,
                host: None,
                user: None,
                node: None,
                vmid: None,
                hostname: None,
                cmd: Some(vec!["sh".into(), "-c".into(), "echo 'app 3.2.1'".into()]),
                url: None,
                regex: None,
                json_pointer: None,
            }),
        };
        let fb_res = probe_target(&target, &ctx).await.unwrap();
        assert_eq!(fb_res.version, "3.2.1");
        assert_eq!(fb_res.source, "script:sh");
    }

    #[test]
    fn infer_upgrade_cmd_covers_uv_pipx_mise_binstall_and_fallbacks() {
        assert_eq!(
            infer_upgrade_cmd(
                "uv",
                "uv",
                Some("/home/nick/.local/bin/uv"),
                Some("local:uv"),
                &[]
            )
            .as_deref(),
            Some("uv self update")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "uv",
                "uv",
                Some("/home/nick/.cargo/bin/uv"),
                Some("local:uv"),
                &[]
            )
            .as_deref(),
            Some("uv self update")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "uv",
                "uv",
                Some("/opt/homebrew/Cellar/uv/0.5.0/bin/uv"),
                Some("local:uv"),
                &[]
            )
            .as_deref(),
            Some("brew upgrade uv")
        );

        assert_eq!(
            infer_upgrade_cmd(
                "httpie",
                "http",
                Some("/home/nick/.local/share/pipx/venvs/httpie/bin/http"),
                Some("local:http"),
                &[]
            )
            .as_deref(),
            Some("pipx upgrade httpie")
        );

        assert_eq!(
            infer_upgrade_cmd(
                "ripgrep",
                "rg",
                Some("/home/nick/.local/share/mise/installs/ripgrep/14.1.0/bin/rg"),
                Some("local:rg"),
                &[]
            )
            .as_deref(),
            Some("mise upgrade ripgrep")
        );
        assert_eq!(
            infer_upgrade_cmd(
                "node",
                "node",
                Some("/home/nick/.local/share/mise/shims/node"),
                Some("local:node"),
                &[]
            )
            .as_deref(),
            Some("mise upgrade node")
        );

        assert_eq!(
            infer_upgrade_cmd(
                "cargo-binstall",
                "cargo-binstall",
                Some("/home/nick/.cargo/bin/cargo-binstall"),
                Some("local:cargo-binstall"),
                &[]
            )
            .as_deref(),
            Some("cargo binstall -y cargo-binstall")
        );

        let dir = tempfile::tempdir().unwrap();
        let cargo_bin = dir.path().join(".cargo/bin");
        std::fs::create_dir_all(&cargo_bin).unwrap();
        let mytool = cargo_bin.join("mytool");
        std::fs::write(&mytool, "#!/bin/sh\necho 1.0.0\n").unwrap();
        assert_eq!(
            infer_upgrade_cmd(
                "mytool",
                "mytool",
                Some(&mytool.to_string_lossy()),
                Some("local:mytool"),
                &[]
            )
            .as_deref(),
            Some("cargo install mytool")
        );

        let binstall = cargo_bin.join("cargo-binstall");
        std::fs::write(&binstall, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binstall, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(
            infer_upgrade_cmd(
                "mytool",
                "mytool",
                Some(&mytool.to_string_lossy()),
                Some("local:mytool"),
                &[]
            )
            .as_deref(),
            Some("cargo binstall -y mytool")
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let pipx_bin = dir.path().join("pipx/venvs/black/bin");
            let local_bin = dir.path().join(".local/bin");
            std::fs::create_dir_all(&pipx_bin).unwrap();
            std::fs::create_dir_all(&local_bin).unwrap();
            let real_black = pipx_bin.join("black");
            std::fs::write(&real_black, "#!/bin/sh\necho 24.1.0\n").unwrap();
            std::fs::set_permissions(&real_black, std::fs::Permissions::from_mode(0o755)).unwrap();
            let sym_black = local_bin.join("black");
            std::os::unix::fs::symlink(&real_black, &sym_black).unwrap();
            assert_eq!(
                infer_upgrade_cmd(
                    "black",
                    "black",
                    Some(&sym_black.to_string_lossy()),
                    Some("local:black"),
                    &[]
                )
                .as_deref(),
                Some("pipx upgrade black")
            );
        }

        // Unmanaged custom binaries fall back to None
        assert_eq!(
            infer_upgrade_cmd(
                "custom",
                "custom",
                Some("/home/nick/.local/bin/custom"),
                Some("local:custom"),
                &[]
            ),
            None
        );
        assert_eq!(
            infer_upgrade_cmd(
                "custom",
                "custom",
                Some("/usr/local/bin/custom"),
                Some("local:custom"),
                &[]
            ),
            None
        );
    }

    #[test]
    fn system_package_parsers_handle_dpkg_and_rpm_outputs() {
        assert!(is_system_bin_path("/usr/bin/curl"));
        assert!(is_system_bin_path("/bin/sh"));
        assert!(!is_system_bin_path("/usr/local/bin/custom"));
        assert!(!is_system_bin_path("/home/nick/.local/bin/uv"));

        assert_eq!(
            parse_dpkg_owner("curl: /usr/bin/curl\n").as_deref(),
            Some("curl")
        );
        assert_eq!(
            parse_dpkg_owner("libc-bin:amd64: /usr/bin/ldd\n").as_deref(),
            Some("libc-bin")
        );
        assert_eq!(parse_dpkg_owner(""), None);
        assert_eq!(
            parse_dpkg_owner("dpkg-query: no path found matching pattern /usr/bin/missing"),
            None
        );

        assert_eq!(parse_rpm_owner("git\n").as_deref(), Some("git"));
        assert_eq!(
            parse_rpm_owner("file /usr/bin/foo is not owned by any package\n"),
            None
        );
        assert_eq!(parse_rpm_owner("   "), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn infer_system_package_upgrade_cmd_supports_dpkg_rpm_and_unowned_fallback() {
        use std::os::unix::fs::PermissionsExt;

        let dpkg_dir = tempfile::tempdir().unwrap();
        let dpkg_script = dpkg_dir.path().join("dpkg");
        std::fs::write(
            &dpkg_script,
            "#!/bin/sh\nif [ \"$2\" = \"/usr/bin/owned-deb\" ]; then\n  echo \"owned-deb-pkg: /usr/bin/owned-deb\"\n  exit 0\nfi\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&dpkg_script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let dpkg_ctx = ProbeContext::new(
            std::time::Duration::from_secs(2),
            crate::config::PveExecMode::SshPct,
            reqwest::Client::new(),
        )
        .with_path_dirs(vec![dpkg_dir.path().to_path_buf()]);

        assert_eq!(
            infer_system_package_upgrade_cmd("/usr/bin/owned-deb", &dpkg_ctx)
                .await
                .as_deref(),
            Some("sudo apt install --only-upgrade owned-deb-pkg")
        );
        assert_eq!(
            infer_system_package_upgrade_cmd("/usr/bin/unowned-deb", &dpkg_ctx).await,
            None
        );
        assert_eq!(
            infer_system_package_upgrade_cmd("/usr/local/bin/custom", &dpkg_ctx).await,
            None
        );

        let rpm_dir = tempfile::tempdir().unwrap();
        let rpm_script = rpm_dir.path().join("rpm");
        std::fs::write(
            &rpm_script,
            "#!/bin/sh\nif [ \"$4\" = \"/usr/bin/owned-rpm\" ]; then\n  echo \"owned-rpm-pkg\"\n  exit 0\nfi\necho \"file $4 is not owned by any package\"\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&rpm_script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let dnf_script = rpm_dir.path().join("dnf");
        std::fs::write(&dnf_script, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&dnf_script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let rpm_ctx = ProbeContext::new(
            std::time::Duration::from_secs(2),
            crate::config::PveExecMode::SshPct,
            reqwest::Client::new(),
        )
        .with_path_dirs(vec![rpm_dir.path().to_path_buf()]);

        assert_eq!(
            infer_system_package_upgrade_cmd("/usr/bin/owned-rpm", &rpm_ctx)
                .await
                .as_deref(),
            Some("sudo dnf upgrade owned-rpm-pkg")
        );
        assert_eq!(
            infer_system_package_upgrade_cmd("/usr/bin/unowned-rpm", &rpm_ctx).await,
            None
        );
    }
}
