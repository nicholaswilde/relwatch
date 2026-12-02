use std::io::{self, BufRead, IsTerminal, Write};

use tokio::process::Command;

use crate::commands::check::evaluate_targets;
use crate::config::{TargetConfig, UpstreamKind};
use crate::error::{RelwatchError, Result};
use crate::output::{shorten_commit_sha, CheckRow, RowStatus};
use crate::probe::ProbeContext;
use crate::upstream::github::GitHubClient;
use crate::upstream::oci::OciClient;

/// Options controlling `relwatch upgrade`.
pub struct UpgradeOptions<'a> {
    pub targets: &'a [String],
    pub group: Option<&'a str>,
    pub node: Option<&'a str>,
    pub concurrency: usize,
    pub dry_run: bool,
    pub yes: bool,
    pub fail_on_outdated: bool,
    pub fail_on_error: bool,
    pub include_prereleases: bool,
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
    let mut skipped_no_cmd: Vec<(&TargetConfig, CheckRow)> = Vec::new();
    let mut actionable: Vec<(&TargetConfig, CheckRow, String)> = Vec::new();

    for (target, row) in evaluated {
        match row.status {
            RowStatus::Error => {
                has_errors = true;
                writeln!(out, "Error checking {}: {}", row.name, row.notes)?;
            }
            RowStatus::Outdated => {
                let cmd = target
                    .upgrade_cmd
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                match cmd {
                    Some(cmd) => actionable.push((target, row, cmd)),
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
        if skipped_no_cmd.is_empty() {
            if has_errors {
                writeln!(out, "No outdated targets found.")?;
            } else {
                writeln!(out, "All checked targets are up to date.")?;
            }
        }
        return finalize_exit_status(has_errors, !skipped_no_cmd.is_empty(), 0, &opts);
    }

    if opts.dry_run {
        for (_, row, cmd) in &actionable {
            let (inst, up) = display_versions(row);
            writeln!(out, "[dry-run] {} ({inst} -> {up}): {cmd}", row.name)?;
        }
        return finalize_exit_status(has_errors, true, 0, &opts);
    }

    if !opts.yes && !is_interactive {
        return Err(RelwatchError::Other(anyhow::anyhow!(
            "Cannot confirm upgrade in non-interactive mode; pass --yes (-y) or --dry-run."
        )));
    }

    let mut upgraded = 0usize;
    let mut skipped_prompt = 0usize;
    let mut failed = 0usize;

    for (_, row, cmd) in actionable {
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
                writeln!(out, "Upgraded {}.", row.name)?;
                upgraded += 1;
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

async fn run_upgrade_shell_command(cmd: &str) -> std::result::Result<(), String> {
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
