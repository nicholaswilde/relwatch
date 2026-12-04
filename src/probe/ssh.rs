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
    pub vmid: Option<u32>,
    pub hostname: Option<String>,
    pub cmd: Vec<String>,
    pub regex: Option<String>,
}

/// Parsed container row from `pct list` output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PctListEntry {
    pub vmid: u32,
    pub status: String,
    pub name: String,
}

/// Parse `pct list` stdout into structured container entries.
pub fn parse_pct_list(out: &str) -> Vec<PctListEntry> {
    let mut entries = Vec::new();
    for line in out.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        let Ok(vmid) = cols[0].parse::<u32>() else {
            continue;
        };
        let status = cols[1].to_string();
        let Some(name) = cols.last().filter(|s| !s.is_empty()) else {
            continue;
        };
        entries.push(PctListEntry {
            vmid,
            status,
            name: (*name).to_string(),
        });
    }
    entries
}

/// Look up a container VMID by case-insensitive name/hostname, preferring `running` containers.
pub fn lookup_pct_vmid(entries: &[PctListEntry], lookup_name: &str) -> Option<u32> {
    let trimmed = lookup_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut first_match = None;
    for entry in entries {
        if entry.name.eq_ignore_ascii_case(trimmed) {
            if entry.status.eq_ignore_ascii_case("running") {
                return Some(entry.vmid);
            }
            if first_match.is_none() {
                first_match = Some(entry.vmid);
            }
        }
    }
    first_match
}

/// Build `ssh <node> pct list` command arguments.
pub fn build_pct_list_command(node: &str, limit: Duration) -> (String, Vec<String>) {
    let secs = limit.as_secs().max(1);
    (
        "ssh".to_string(),
        vec![
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-o".to_string(),
            format!("ConnectTimeout={secs}"),
            node.to_string(),
            "pct list".to_string(),
        ],
    )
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
            let vmid = match self.vmid {
                Some(id) => id,
                None => {
                    let lookup_name = self
                        .hostname
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            format!(
                                "pct probe on node '{}' requires 'vmid' or container 'hostname'",
                                self.node
                            )
                        })?;
                    ctx.resolve_pct_vmid(&self.node, lookup_name).await?
                }
            };
            let (program, args) =
                build_pct_command(ctx.pve_exec, &self.node, vmid, &self.cmd, ctx.timeout);
            let exec_program = if ctx.has_path_override() {
                ctx.resolve_binary(&program)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or(program)
            } else {
                program
            };
            exec_remote(
                &exec_program,
                &args,
                self.regex.as_deref(),
                format!("pct:{}/{vmid}", self.node),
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

        let (list_prog, list_args) = build_pct_list_command("pve04", Duration::from_secs(10));
        assert_eq!(list_prog, "ssh");
        assert_eq!(
            list_args,
            vec![
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=10",
                "pve04",
                "pct list"
            ]
        );
    }

    #[test]
    fn parse_pct_list_and_lookup_vmid() {
        let out = "\
VMID       Status     Lock         Name
101        running                 traefik
102        stopped                 gitea
103        running    backup       gitea
104        running                 Vaultwarden
";
        let entries = parse_pct_list(out);
        assert_eq!(
            entries,
            vec![
                PctListEntry {
                    vmid: 101,
                    status: "running".into(),
                    name: "traefik".into(),
                },
                PctListEntry {
                    vmid: 102,
                    status: "stopped".into(),
                    name: "gitea".into(),
                },
                PctListEntry {
                    vmid: 103,
                    status: "running".into(),
                    name: "gitea".into(),
                },
                PctListEntry {
                    vmid: 104,
                    status: "running".into(),
                    name: "Vaultwarden".into(),
                },
            ]
        );

        assert_eq!(lookup_pct_vmid(&entries, "traefik"), Some(101));
        // Running container is preferred over stopped duplicate
        assert_eq!(lookup_pct_vmid(&entries, "gitea"), Some(103));
        // Case-insensitive match
        assert_eq!(lookup_pct_vmid(&entries, "vaultwarden"), Some(104));
        assert_eq!(lookup_pct_vmid(&entries, "missing"), None);
        assert_eq!(lookup_pct_vmid(&entries, "  "), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pct_probe_discovers_vmid_and_caches_pct_list_once_per_node() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let count_file = dir.path().join("pct_list_calls.txt");
        let ssh_script = dir.path().join("ssh");
        std::fs::write(
            &ssh_script,
            format!(
                "#!/bin/sh\nremote_cmd=\"$6\"\ncase \"$remote_cmd\" in\n  \"pct list\")\n    echo 1 >> \"{}\"\n    printf 'VMID Status Lock Name\\n105 running traefik\\n208 running vaultwarden\\n'\n    ;;\n  \"pct exec 105 -- \"*)\n    echo 'traefik 3.2.1'\n    ;;\n  \"pct exec 208 -- \"*)\n    echo 'vaultwarden 1.32.0'\n    ;;\n  *)\n    echo \"unexpected cmd: $remote_cmd\" >&2\n    exit 1\n    ;;\nesac\n",
                count_file.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&ssh_script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let ctx = ProbeContext::new(
            Duration::from_secs(5),
            PveExecMode::SshPct,
            reqwest::Client::new(),
        )
        .with_path_dirs(vec![dir.path().to_path_buf()]);

        let p1 = PctProbe {
            node: "pve04".into(),
            vmid: None,
            hostname: Some("traefik".into()),
            cmd: vec!["traefik".into(), "version".into()],
            regex: None,
        };
        let p2 = PctProbe {
            node: "pve04".into(),
            vmid: None,
            hostname: Some("vaultwarden".into()),
            cmd: vec!["vaultwarden".into(), "--version".into()],
            regex: None,
        };
        let (r1, r2) = tokio::join!(p1.probe(&ctx), p2.probe(&ctx));
        let r1 = r1.unwrap();
        let r2 = r2.unwrap();
        assert_eq!(r1.version, "3.2.1");
        assert_eq!(r1.source, "pct:pve04/105");
        assert_eq!(r2.version, "1.32.0");
        assert_eq!(r2.source, "pct:pve04/208");

        let calls = std::fs::read_to_string(&count_file).unwrap();
        assert_eq!(calls.lines().count(), 1);

        let missing = PctProbe {
            node: "pve04".into(),
            vmid: None,
            hostname: Some("nonexistent".into()),
            cmd: vec!["true".into()],
            regex: None,
        };
        assert!(missing
            .probe(&ctx)
            .await
            .unwrap_err()
            .contains("no LXC container matching 'nonexistent'"));
    }
}
