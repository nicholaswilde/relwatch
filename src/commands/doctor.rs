use std::io::Write;
use std::path::PathBuf;

use crate::cli::{Cli, OutputFormat};
use crate::config::{
    default_global_config_path, default_local_config_path, load_raw_config, resolve_config,
};
use crate::error::Result;
use crate::output::{render_doctor_rows, DoctorRow, RowStatus};
use crate::upstream::github::resolve_github_token;

/// Execute `relwatch doctor` to inspect token resolution, config schema, and external tools.
pub fn execute_doctor(cli: &Cli, output: OutputFormat, out: &mut dyn Write) -> Result<()> {
    let mut rows = Vec::new();

    match resolve_github_token(cli.token.as_deref()) {
        Some((_tok, source)) => rows.push(DoctorRow {
            check: "github_token".to_string(),
            status: RowStatus::Ok,
            details: format!("resolved via {}", source.label()),
        }),
        None => rows.push(DoctorRow {
            check: "github_token".to_string(),
            status: RowStatus::Warn,
            details: "no token configured (set RELWATCH_GITHUB_TOKEN, GITHUB_TOKEN, GH_TOKEN, or run `gh auth login`)".to_string(),
        }),
    }

    if let Some(ref explicit) = cli.config {
        rows.push(check_config_file("explicit_config", explicit));
    } else {
        if let Some(global) = default_global_config_path() {
            if global.exists() {
                rows.push(check_config_file("global_config", &global));
            } else {
                rows.push(DoctorRow {
                    check: "global_config".to_string(),
                    status: RowStatus::Ok,
                    details: format!("not present ({})", global.display()),
                });
            }
        }
        let local = default_local_config_path();
        if local.exists() {
            rows.push(check_config_file("local_config", &local));
        } else {
            rows.push(DoctorRow {
                check: "local_config".to_string(),
                status: RowStatus::Ok,
                details: format!("not present ({})", local.display()),
            });
        }
    }

    if let Ok(resolved) = resolve_config(cli) {
        rows.push(DoctorRow {
            check: "resolved_targets".to_string(),
            status: RowStatus::Ok,
            details: format!(
                "{} target(s) configured (concurrency={}, timeout={}s, pve_exec={})",
                resolved.targets.len(),
                resolved.concurrency,
                resolved.timeout_secs,
                resolved.pve_exec
            ),
        });
    }

    for (bin, required) in [
        ("ssh", false),
        ("gh", false),
        ("pvectl", false),
        ("uv", false),
        ("brew", false),
    ] {
        let found = find_in_path(bin);
        rows.push(DoctorRow {
            check: format!("tool:{bin}"),
            status: match (found.is_some(), required) {
                (true, _) => RowStatus::Ok,
                (false, true) => RowStatus::Error,
                (false, false) => RowStatus::Warn,
            },
            details: found
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "not found on PATH".to_string()),
        });
    }

    render_doctor_rows(&rows, output, out)
}

fn check_config_file(label: &str, path: &std::path::Path) -> DoctorRow {
    match load_raw_config(path) {
        Ok(raw) => DoctorRow {
            check: label.to_string(),
            status: RowStatus::Ok,
            details: format!("{} ({} target(s))", path.display(), raw.targets.len()),
        },
        Err(err) => DoctorRow {
            check: label.to_string(),
            status: RowStatus::Error,
            details: err.to_string(),
        },
    }
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{bin}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}
