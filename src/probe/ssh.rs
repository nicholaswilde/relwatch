use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;

use crate::config::PveExecMode;
use crate::probe::{BoxFuture, InstalledVersion, Probe, ProbeContext};
use crate::version::extract_version;

/// Probe a remote host via OpenSSH.
#[derive(Clone, Debug)]
pub struct SshProbe {
    pub host: String,
    pub user: Option<String>,
    pub cmd: Vec<String>,
    pub regex: Option<String>,
}

/// Probe a Proxmox LXC container via `ssh <node> pct exec <vmid>` or `pvectl exec`.
#[derive(Clone, Debug)]
pub struct PctProbe {
    pub node: String,
    pub vmid: u32,
    pub cmd: Vec<String>,
    pub regex: Option<String>,
}

/// POSIX single-quote escape for safe remote shell execution.
pub fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '='))
    {
        return arg.to_string();
    }
    let escaped = arg.replace('\'', "'\\''");
    format!("'{escaped}'")
}

/// Join arguments into a shell-safe remote command string.
pub fn join_remote_cmd(cmd: &[String]) -> String {
    cmd.iter()
        .map(|part| shell_quote(part))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Build `ssh` command arguments for an SSH target.
pub fn build_ssh_args(
    host: &str,
    user: Option<&str>,
    cmd: &[String],
    limit: Duration,
) -> Vec<String> {
    let dest = match user {
        Some(u) if !u.trim().is_empty() => format!("{u}@{host}"),
        _ => host.to_string(),
    };
    let secs = limit.as_secs().max(1);
    vec![
        "-o".to_string(),
        "BatchMode=yes".to_string(),
        "-o".to_string(),
        format!("ConnectTimeout={secs}"),
        dest,
        join_remote_cmd(cmd),
    ]
}

/// Build program name and arguments for a Proxmox LXC `pct` probe.
pub fn build_pct_command(
    mode: PveExecMode,
    node: &str,
    vmid: u32,
    cmd: &[String],
    limit: Duration,
) -> (String, Vec<String>) {
    match mode {
        PveExecMode::SshPct => {
            let secs = limit.as_secs().max(1);
            let remote = format!("pct exec {vmid} -- {}", join_remote_cmd(cmd));
            (
                "ssh".to_string(),
                vec![
                    "-o".to_string(),
                    "BatchMode=yes".to_string(),
                    "-o".to_string(),
                    format!("ConnectTimeout={secs}"),
                    node.to_string(),
                    remote,
                ],
            )
        }
        PveExecMode::Pvectl => {
            let mut args = vec![
                "exec".to_string(),
                vmid.to_string(),
                "--node".to_string(),
                node.to_string(),
                "--".to_string(),
            ];
            args.extend(cmd.iter().cloned());
            ("pvectl".to_string(), args)
        }
    }
}

/// Execute a command and extract a version from stdout (or stderr fallback).
pub async fn exec_remote(
    program: &str,
    args: &[String],
    regex: Option<&str>,
    source: String,
    limit: Duration,
) -> Result<InstalledVersion, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).kill_on_drop(true);

    let output = timeout(limit, cmd.output())
        .await
        .map_err(|_| format!("`{program}` timed out after {}s", limit.as_secs()))?
        .map_err(|err| format!("failed to run `{program}`: {err}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        return Err(if msg.is_empty() {
            format!("`{program}` failed with status {}", output.status)
        } else {
            msg
        });
    }

    let raw = if stdout.is_empty() { stderr } else { stdout };
    let version = extract_version(&raw, regex)
        .ok_or_else(|| format!("no version matched in output from {source}"))?;

    Ok(InstalledVersion {
        version,
        raw,
        source,
        bin_path: None,
    })
}

impl Probe for SshProbe {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>> {
        Box::pin(async move {
            let args = build_ssh_args(&self.host, self.user.as_deref(), &self.cmd, ctx.timeout);
            exec_remote(
                "ssh",
                &args,
                self.regex.as_deref(),
                format!("ssh:{}", self.host),
                ctx.timeout,
            )
            .await
        })
    }
}

impl Probe for PctProbe {
    fn probe<'a>(
        &'a self,
        ctx: &'a ProbeContext,
    ) -> BoxFuture<'a, Result<InstalledVersion, String>> {
        Box::pin(async move {
            let (program, args) =
                build_pct_command(ctx.pve_exec, &self.node, self.vmid, &self.cmd, ctx.timeout);
            exec_remote(
                &program,
                &args,
                self.regex.as_deref(),
                format!("pct:{}/{}", self.node, self.vmid),
                ctx.timeout,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_escapes_spaces_and_single_quotes() {
        assert_eq!(shell_quote("/opt/app.jar"), "/opt/app.jar");
        assert_eq!(shell_quote("hello world"), "'hello world'");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn build_ssh_and_pct_commands() {
        let cmd = vec![
            "git".to_string(),
            "-C".to_string(),
            "/opt/app dir".to_string(),
            "rev-parse".to_string(),
        ];
        let ssh_args = build_ssh_args("10.0.0.5", Some("root"), &cmd, Duration::from_secs(10));
        assert_eq!(
            ssh_args,
            vec![
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=10",
                "root@10.0.0.5",
                "git -C '/opt/app dir' rev-parse"
            ]
        );

        let (prog, pct_args) = build_pct_command(
            PveExecMode::SshPct,
            "pve04",
            133,
            &cmd,
            Duration::from_secs(15),
        );
        assert_eq!(prog, "ssh");
        assert_eq!(pct_args[4], "pve04");
        assert_eq!(
            pct_args[5],
            "pct exec 133 -- git -C '/opt/app dir' rev-parse"
        );

        let (pv_prog, pv_args) = build_pct_command(
            PveExecMode::Pvectl,
            "pve04",
            133,
            &cmd,
            Duration::from_secs(15),
        );
        assert_eq!(pv_prog, "pvectl");
        assert_eq!(
            pv_args,
            vec![
                "exec",
                "133",
                "--node",
                "pve04",
                "--",
                "git",
                "-C",
                "/opt/app dir",
                "rev-parse"
            ]
        );
    }
}
