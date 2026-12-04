use std::io::{self, BufRead, IsTerminal, Write};
use std::time::Duration;

use tokio::process::Command;

use crate::commands::check::evaluate_targets;
use crate::config::{render_upgrade_cmd_runtime, ProbeKind, TargetConfig, UpstreamKind};
use crate::error::{RelwatchError, Result};
use crate::output::{shorten_commit_sha, CheckRow, RowStatus};
use crate::probe::local::{infer_system_package_upgrade_cmd, infer_upgrade_cmd};
use crate::probe::{probe_target, ProbeContext};
use crate::upstream::github::GitHubClient;
use crate::upstream::oci::OciClient;
use crate::version::{compare_versions, VersionStatus};

/// Options controlling `relwatch upgrade`.
pub struct UpgradeOptions<'a> {
    pub targets: &'a [String],
    pub group: Option<&'a str>,
    pub node: Option<&'a str>,
    pub concurrency: usize,
    pub dry_run: bool,
    pub yes: bool,
    pub verify: bool,
    pub fail_on_outdated: bool,
    pub fail_on_error: bool,
    pub include_prereleases: bool,
}

/// Resolve an explicit `upgrade_cmd` or infer one for `probe = "local"` targets.
pub(crate) async fn resolve_target_upgrade_cmd(
    target: &TargetConfig,
    bin_path: Option<&str>,
    installed_source: Option<&str>,
    probe_ctx: &ProbeContext,
) -> Option<String> {
    if let Some(explicit) = target
        .upgrade_cmd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(explicit.to_string());
    }
    if target.probe_spec.probe != ProbeKind::Local {
        return None;
    }
    let bin = target
        .probe_spec
        .bin
        .as_deref()
        .unwrap_or(target.name.as_str());
    let resolved_bin_path = bin_path.map(ToString::to_string).or_else(|| {
        probe_ctx
            .resolve_binary(bin)
            .map(|p| p.display().to_string())
    });
    let resolve_cargo_binstall = |cmd: String| -> String {
        if let Some(pkg) = cmd.strip_prefix("cargo install ") {
            if probe_ctx.resolve_binary("cargo-binstall").is_some() {
                return format!("cargo binstall -y {pkg}");
            }
        }
        cmd
    };
    if installed_source != Some("uv-tool") {
        if let Some(cmd) = infer_upgrade_cmd(
            &target.name,
            bin,
            resolved_bin_path.as_deref(),
            installed_source,
            &[],
        ) {
            return Some(resolve_cargo_binstall(cmd));
        }
    }
    let uv_tools = probe_ctx.uv_tools().await;
    if let Some(cmd) = infer_upgrade_cmd(
        &target.name,
        bin,
        resolved_bin_path.as_deref(),
        installed_source,
        uv_tools,
    ) {
        return Some(resolve_cargo_binstall(cmd));
    }
    if let Some(ref p) = resolved_bin_path {
        return infer_system_package_upgrade_cmd(p, probe_ctx).await;
    }
    None
}

/// Execute `relwatch upgrade` using process stdin for interactive confirmation prompts.
pub async fn execute_upgrade(
    all_targets: &[TargetConfig],
    opts: UpgradeOptions<'_>,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    oci: &OciClient,
    out: &mut dyn Write,
) -> Result<()> {
    let is_interactive = io::stdin().is_terminal();
    let mut stdin = io::stdin().lock();
    execute_upgrade_with_io(
        all_targets,
        opts,
        probe_ctx,
        github,
        oci,
        &mut stdin,
        is_interactive,
        out,
    )
    .await
}

/// Execute `relwatch upgrade` with injected reader/TTY state for deterministic testing.
#[allow(clippy::too_many_arguments)]
pub async fn execute_upgrade_with_io(
    all_targets: &[TargetConfig],
    opts: UpgradeOptions<'_>,
    probe_ctx: &ProbeContext,
    github: &GitHubClient,
    oci: &OciClient,
    input: &mut dyn BufRead,
    is_interactive: bool,
    out: &mut dyn Write,
) -> Result<()> {
    let evaluated = evaluate_targets(
        all_targets,
        opts.targets,
        opts.group,
        opts.node,
        opts.concurrency,
        opts.include_prereleases,
        probe_ctx,
        github,
        oci,
    )
    .await;

    if evaluated.is_empty() {
        writeln!(out, "No matching targets configured.")?;
        return Ok(());
    }

    let mut has_errors = false;
    let mut failed = 0usize;
    let mut skipped_no_cmd: Vec<(&TargetConfig, CheckRow)> = Vec::new();
    let mut actionable: Vec<(&TargetConfig, CheckRow, String)> = Vec::new();

    for et in evaluated {
        let target = et.target;
        let row = et.row;
        match row.status {
            RowStatus::Error => {
                has_errors = true;
                writeln!(out, "Error checking {}: {}", row.name, row.notes)?;
            }
            RowStatus::Outdated => {
                let bin_path = et
                    .installed_meta
                    .as_ref()
                    .and_then(|m| m.bin_path.as_deref());
                let source = et.installed_meta.as_ref().map(|m| m.source.as_str());
                match resolve_target_upgrade_cmd(target, bin_path, source, probe_ctx).await {
                    Some(raw_cmd) => match render_upgrade_cmd_runtime(
                        &raw_cmd,
                        &row.installed,
                        &row.upstream,
                        target.tag_prefix.as_deref(),
                    ) {
                        Ok(cmd) => actionable.push((target, row, cmd)),
                        Err(reason) => {
                            writeln!(
                                out,
                                "Failed to prepare upgrade command for {}: {reason}",
                                row.name
                            )?;
                            failed += 1;
                        }
                    },
                    None => skipped_no_cmd.push((target, row)),
                }
            }
            _ => {}
        }
    }

    for (_, row) in &skipped_no_cmd {
        let (inst, up) = display_versions(row);
        writeln!(
            out,
            "Skipping {} ({inst} -> {up}): no upgrade_cmd configured",
            row.name
        )?;
    }

    if actionable.is_empty() {
        if skipped_no_cmd.is_empty() && failed == 0 {
            if has_errors {
                writeln!(out, "No outdated targets found.")?;
            } else {
                writeln!(out, "All checked targets are up to date.")?;
            }
        }
        return finalize_exit_status(has_errors, !skipped_no_cmd.is_empty(), failed, &opts);
    }

    if opts.dry_run {
        for (_, row, cmd) in &actionable {
            let (inst, up) = display_versions(row);
            writeln!(out, "[dry-run] {} ({inst} -> {up}): {cmd}", row.name)?;
        }
        return finalize_exit_status(has_errors, true, failed, &opts);
    }

    if !opts.yes && !is_interactive {
        return Err(RelwatchError::Other(anyhow::anyhow!(
            "Cannot confirm upgrade in non-interactive mode; pass --yes (-y) or --dry-run."
        )));
    }

    let mut upgraded = 0usize;
    let mut skipped_prompt = 0usize;

    for (target, row, cmd) in actionable {
        let (inst, up) = display_versions(&row);
        writeln!(out, "Upgrade {} ({inst} -> {up})", row.name)?;
        writeln!(out, "  cmd: {cmd}")?;

        if !opts.yes {
            write!(out, "Run upgrade command? [y/N]: ")?;
            out.flush()?;
            let mut answer = String::new();
            input.read_line(&mut answer)?;
            let normalized = answer.trim().to_ascii_lowercase();
            if normalized != "y" && normalized != "yes" {
                writeln!(out, "Skipped {}.", row.name)?;
                skipped_prompt += 1;
                continue;
            }
        }

        match run_upgrade_shell_command(&cmd).await {
            Ok(()) => {
                if !opts.verify {
                    writeln!(out, "Upgraded {}.", row.name)?;
                    upgraded += 1;
                } else {
                    let verify_ctx = probe_ctx.with_fresh_cache();
                    let target_ctx = target
                        .timeout_secs
                        .map(|s| verify_ctx.with_timeout(Duration::from_secs(s)));
                    match probe_target(target, target_ctx.as_ref().unwrap_or(&verify_ctx)).await {
                        Ok(after) => {
                            let after_disp = if row.upstream_kind == UpstreamKind::Commit {
                                shorten_commit_sha(&after.version)
                            } else {
                                after.version.as_str()
                            };
                            match compare_versions(
                                &after.version,
                                &row.upstream,
                                target.upstream,
                                target.tag_prefix.as_deref(),
                            ) {
                                VersionStatus::UpToDate | VersionStatus::Ahead => {
                                    writeln!(
                                        out,
                                        "Verified {} ({inst} -> {after_disp}).",
                                        row.name
                                    )?;
                                    upgraded += 1;
                                }
                                VersionStatus::Outdated | VersionStatus::Unknown => {
                                    writeln!(
                                        out,
                                        "Verification failed for {}: installed {after_disp}, expected {up}.",
                                        row.name
                                    )?;
                                    failed += 1;
                                }
                            }
                        }
                        Err(err) => {
                            writeln!(
                                out,
                                "Verification failed for {}: re-probe error: {err}",
                                row.name
                            )?;
                            failed += 1;
                        }
                    }
                }
            }
            Err(reason) => {
                writeln!(out, "Failed to upgrade {}: {reason}", row.name)?;
                failed += 1;
            }
        }
    }

    let skipped_total = skipped_no_cmd.len() + skipped_prompt;
    writeln!(
        out,
        "Upgraded {upgraded}, skipped {skipped_total}, failed {failed}."
    )?;

    finalize_exit_status(has_errors, skipped_total > 0, failed, &opts)
}

fn display_versions(row: &CheckRow) -> (&str, &str) {
    if row.upstream_kind == UpstreamKind::Commit {
        (
            shorten_commit_sha(&row.installed),
            shorten_commit_sha(&row.upstream),
        )
    } else {
        (&row.installed, &row.upstream)
    }
}

fn finalize_exit_status(
    has_errors: bool,
    has_remaining_outdated: bool,
    failed: usize,
    opts: &UpgradeOptions<'_>,
) -> Result<()> {
    if failed > 0 {
        return Err(RelwatchError::Other(anyhow::anyhow!(
            "{failed} upgrade command(s) failed"
        )));
    }
    if opts.fail_on_error && has_errors {
        return Err(RelwatchError::TargetErrorsFound);
    }
    if opts.fail_on_outdated && has_remaining_outdated {
        return Err(RelwatchError::OutdatedFound);
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn format_windows_cmd_arg(cmd: &str) -> String {
    format!("\"{cmd}\"")
}

pub(crate) async fn run_upgrade_shell_command(cmd: &str) -> std::result::Result<(), String> {
    #[cfg(unix)]
    let mut command = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("cmd");
        c.args(["/S", "/C"]).raw_arg(format_windows_cmd_arg(cmd));
        c
    };
    command.kill_on_drop(true);

    let status = command
        .status()
        .await
        .map_err(|err| format!("failed to execute command: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("exited with status {status}"))
    }
}

#[cfg(test)]
mod tests {
    use super::format_windows_cmd_arg;

    #[test]
    fn windows_cmd_arg_preserves_embedded_quotes_without_backslash_escaping() {
        assert_eq!(
            format_windows_cmd_arg(
                r#"type nul > "C:\Users\runneradmin\AppData\Local\Temp\upgraded.flag""#
            ),
            r#""type nul > "C:\Users\runneradmin\AppData\Local\Temp\upgraded.flag"""#
        );
        assert_eq!(
            format_windows_cmd_arg(r#""C:\Program Files\App\tool.exe" --upgrade"#),
            r#"""C:\Program Files\App\tool.exe" --upgrade""#
        );
        assert_eq!(format_windows_cmd_arg("exit 1"), r#""exit 1""#);
    }
}
