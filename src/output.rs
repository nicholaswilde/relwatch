use std::fmt;
use std::io::Write;

use comfy_table::presets::UTF8_FULL_CONDENSED;
use comfy_table::{Cell, Color, ContentArrangement, Table};
use owo_colors::{OwoColorize, Stream};
use serde::Serialize;

use crate::cli::OutputFormat;
use crate::config::UpstreamKind;
use crate::error::Result;
use crate::version::VersionStatus;

/// Unified status label for rendered output rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RowStatus {
    UpToDate,
    Outdated,
    Floating,
    Ahead,
    Unknown,
    Error,
    Ok,
    Warn,
}

impl From<VersionStatus> for RowStatus {
    fn from(value: VersionStatus) -> Self {
        match value {
            VersionStatus::UpToDate => Self::UpToDate,
            VersionStatus::Outdated => Self::Outdated,
            VersionStatus::Ahead => Self::Ahead,
            VersionStatus::Unknown => Self::Unknown,
        }
    }
}

impl fmt::Display for RowStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::UpToDate => "up-to-date",
            Self::Outdated => "outdated",
            Self::Floating => "floating",
            Self::Ahead => "ahead",
            Self::Unknown => "unknown",
            Self::Error => "error",
            Self::Ok => "ok",
            Self::Warn => "warn",
        };
        write!(f, "{label}")
    }
}

impl RowStatus {
    fn table_color(self) -> Color {
        match self {
            Self::UpToDate | Self::Ok => Color::Green,
            Self::Outdated | Self::Floating | Self::Warn => Color::Yellow,
            Self::Ahead => Color::Cyan,
            Self::Unknown => Color::DarkGrey,
            Self::Error => Color::Red,
        }
    }

    fn styled_plain(self) -> String {
        let label = self.to_string();
        match self {
            Self::UpToDate | Self::Ok => {
                format!("{}", label.if_supports_color(Stream::Stdout, |s| s.green()))
            }
            Self::Outdated | Self::Floating | Self::Warn => {
                format!(
                    "{}",
                    label.if_supports_color(Stream::Stdout, |s| s.yellow())
                )
            }
            Self::Ahead => format!("{}", label.if_supports_color(Stream::Stdout, |s| s.cyan())),
            Self::Unknown => {
                format!(
                    "{}",
                    label.if_supports_color(Stream::Stdout, |s| s.dimmed())
                )
            }
            Self::Error => format!("{}", label.if_supports_color(Stream::Stdout, |s| s.red())),
        }
    }
}

/// Output row for `relwatch check`.
#[derive(Clone, Debug, Serialize)]
pub struct CheckRow {
    pub name: String,
    pub group: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vmid: Option<u32>,
    #[serde(skip)]
    pub upstream_kind: UpstreamKind,
    pub installed: String,
    pub upstream: String,
    pub status: RowStatus,
    pub notes: String,
}

/// Output row for `relwatch notify`.
#[derive(Clone, Debug, Serialize)]
pub struct NotifyRow {
    pub name: String,
    pub repo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vmid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin_path: Option<String>,
    pub installed: String,
    pub notified: String,
    pub status: RowStatus,
    pub upgrade_cmd: String,
}

/// Output row for `relwatch compose`.
#[derive(Clone, Debug, Serialize)]
pub struct ComposeRow {
    pub file: String,
    pub service: String,
    pub image: String,
    pub current: String,
    pub upstream: String,
    pub status: RowStatus,
}

/// Output row for `relwatch list`.
#[derive(Clone, Debug, Serialize)]
pub struct ListRow {
    pub name: String,
    pub group: String,
    pub probe: String,
    pub upstream: String,
    pub source: String,
}

/// Output row for `relwatch doctor`.
#[derive(Clone, Debug, Serialize)]
pub struct DoctorRow {
    pub check: String,
    pub status: RowStatus,
    pub details: String,
}

fn format_location(node: Option<&str>, vmid: Option<u32>) -> String {
    match (node, vmid) {
        (Some(n), Some(id)) => format!("{n}/{id}"),
        (Some(n), None) => n.to_string(),
        (None, Some(id)) => id.to_string(),
        (None, None) => String::new(),
    }
}

/// Shorten hexadecimal commit SHAs longer than 7 characters to their 7-character prefix.
pub fn shorten_commit_sha(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.len() > 7 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        &trimmed[..7]
    } else {
        value
    }
}

pub fn render_check_rows(
    rows: &[CheckRow],
    format: OutputFormat,
    out: &mut dyn Write,
) -> Result<()> {
    let show_location = rows.iter().any(|r| r.node.is_some() || r.vmid.is_some());
    let table_rows: Vec<(Vec<String>, Option<RowStatus>)> = rows
        .iter()
        .map(|r| {
            let mut cols = vec![r.name.clone(), r.group.clone()];
            if show_location {
                cols.push(format_location(r.node.as_deref(), r.vmid));
            }
            let (installed, upstream) = if r.upstream_kind == UpstreamKind::Commit {
                (
                    shorten_commit_sha(&r.installed).to_string(),
                    shorten_commit_sha(&r.upstream).to_string(),
                )
            } else {
                (r.installed.clone(), r.upstream.clone())
            };
            cols.extend([installed, upstream, r.status.to_string(), r.notes.clone()]);
            (cols, Some(r.status))
        })
        .collect();
    if show_location {
        render_rows(
            &[
                "NAME",
                "GROUP",
                "LOCATION",
                "INSTALLED",
                "UPSTREAM",
                "STATUS",
                "NOTES",
            ],
            rows,
            &table_rows,
            5,
            format,
            out,
        )
    } else {
        render_rows(
            &["NAME", "GROUP", "INSTALLED", "UPSTREAM", "STATUS", "NOTES"],
            rows,
            &table_rows,
            4,
            format,
            out,
        )
    }
}

pub fn render_notify_rows(
    rows: &[NotifyRow],
    format: OutputFormat,
    out: &mut dyn Write,
) -> Result<()> {
    let show_location = rows.iter().any(|r| r.node.is_some() || r.vmid.is_some());
    let show_bin_path = rows.iter().any(|r| r.bin_path.is_some());
    let table_rows: Vec<(Vec<String>, Option<RowStatus>)> = rows
        .iter()
        .map(|r| {
            let mut cols = vec![r.name.clone(), r.repo.clone()];
            if show_location {
                cols.push(format_location(r.node.as_deref(), r.vmid));
            }
            cols.push(r.installed.clone());
            cols.push(r.notified.clone());
            cols.push(r.status.to_string());
            cols.push(r.upgrade_cmd.clone());
            if show_bin_path {
                cols.push(r.bin_path.clone().unwrap_or_default());
            }
            (cols, Some(r.status))
        })
        .collect();

    let mut headers = vec!["NAME", "REPO"];
    if show_location {
        headers.push("LOCATION");
    }
    let status_col = headers.len() + 2;
    headers.extend(["INSTALLED", "NOTIFIED", "STATUS", "UPGRADE_CMD"]);
    if show_bin_path {
        headers.push("BIN_PATH");
    }

    render_rows(&headers, rows, &table_rows, status_col, format, out)
}

pub fn render_compose_rows(
    rows: &[ComposeRow],
    format: OutputFormat,
    out: &mut dyn Write,
) -> Result<()> {
    let table_rows: Vec<(Vec<String>, Option<RowStatus>)> = rows
        .iter()
        .map(|r| {
            (
                vec![
                    r.file.clone(),
                    r.service.clone(),
                    r.image.clone(),
                    r.current.clone(),
                    r.upstream.clone(),
                    r.status.to_string(),
                ],
                Some(r.status),
            )
        })
        .collect();
    render_rows(
        &["FILE", "SERVICE", "IMAGE", "CURRENT", "UPSTREAM", "STATUS"],
        rows,
        &table_rows,
        5,
        format,
        out,
    )
}

pub fn render_list_rows(rows: &[ListRow], format: OutputFormat, out: &mut dyn Write) -> Result<()> {
    let table_rows: Vec<(Vec<String>, Option<RowStatus>)> = rows
        .iter()
        .map(|r| {
            (
                vec![
                    r.name.clone(),
                    r.group.clone(),
                    r.probe.clone(),
                    r.upstream.clone(),
                    r.source.clone(),
                ],
                None,
            )
        })
        .collect();
    render_rows(
        &["NAME", "GROUP", "PROBE", "UPSTREAM", "SOURCE"],
        rows,
        &table_rows,
        0,
        format,
        out,
    )
}

pub fn render_doctor_rows(
    rows: &[DoctorRow],
    format: OutputFormat,
    out: &mut dyn Write,
) -> Result<()> {
    let table_rows: Vec<(Vec<String>, Option<RowStatus>)> = rows
        .iter()
        .map(|r| {
            (
                vec![r.check.clone(), r.status.to_string(), r.details.clone()],
                Some(r.status),
            )
        })
        .collect();
    render_rows(
        &["CHECK", "STATUS", "DETAILS"],
        rows,
        &table_rows,
        1,
        format,
        out,
    )
}

fn render_rows<T: Serialize>(
    headers: &[&str],
    serializable: &[T],
    rows: &[(Vec<String>, Option<RowStatus>)],
    status_col: usize,
    format: OutputFormat,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        OutputFormat::Json => {
            let json = serde_json::to_string_pretty(serializable)
                .map_err(|e| crate::error::RelwatchError::Other(e.into()))?;
            writeln!(out, "{json}")?;
        }
        OutputFormat::Table => {
            let mut table = Table::new();
            table
                .load_preset(UTF8_FULL_CONDENSED)
                .set_content_arrangement(ContentArrangement::Dynamic)
                .set_header(headers);

            for (cols, status) in rows {
                let cells: Vec<Cell> = cols
                    .iter()
                    .enumerate()
                    .map(|(idx, val)| {
                        let cell = Cell::new(val);
                        if idx == status_col {
                            if let Some(st) = status {
                                return cell.fg(st.table_color());
                            }
                        }
                        cell
                    })
                    .collect();
                table.add_row(cells);
            }
            writeln!(out, "{table}")?;
        }
        OutputFormat::Markdown => {
            writeln!(out, "| {} |", headers.join(" | "))?;
            let sep: Vec<&str> = headers.iter().map(|_| "---").collect();
            writeln!(out, "| {} |", sep.join(" | "))?;
            for (cols, _) in rows {
                let escaped: Vec<String> = cols
                    .iter()
                    .map(|c| c.replace('|', "\\|").replace('\n', " "))
                    .collect();
                writeln!(out, "| {} |", escaped.join(" | "))?;
            }
        }
        OutputFormat::Plain => {
            for (cols, status) in rows {
                let rendered: Vec<String> = cols
                    .iter()
                    .enumerate()
                    .map(|(idx, val)| {
                        if idx == status_col {
                            if let Some(st) = status {
                                return st.styled_plain();
                            }
                        }
                        val.clone()
                    })
                    .collect();
                writeln!(out, "{}", rendered.join("\t"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorten_commit_sha_truncates_only_long_hex_shas() {
        assert_eq!(
            shorten_commit_sha("abcdef1234567890abcdef1234567890abcdef12"),
            "abcdef1"
        );
        assert_eq!(shorten_commit_sha("1234567890"), "1234567");
        assert_eq!(shorten_commit_sha("abc1234"), "abc1234");
        assert_eq!(shorten_commit_sha("-"), "-");
        assert_eq!(shorten_commit_sha("1.2.3"), "1.2.3");
        assert_eq!(shorten_commit_sha("  deadbeef12  "), "deadbee");
    }

    #[test]
    fn render_check_rows_shortens_commit_shas_except_json() {
        let full_installed = "abcdef1234567890abcdef1234567890abcdef12";
        let full_upstream = "1234567890abcdef1234567890abcdef12345678";
        let rows = vec![CheckRow {
            name: "localsend".to_string(),
            group: "apps".to_string(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Commit,
            installed: full_installed.to_string(),
            upstream: full_upstream.to_string(),
            status: RowStatus::Outdated,
            notes: "git pull".to_string(),
        }];

        for fmt in [
            OutputFormat::Table,
            OutputFormat::Markdown,
            OutputFormat::Plain,
        ] {
            let mut out = Vec::new();
            render_check_rows(&rows, fmt, &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert!(text.contains("abcdef1"), "format {fmt:?}: {text}");
            assert!(text.contains("1234567"), "format {fmt:?}: {text}");
            assert!(!text.contains(full_installed), "format {fmt:?}: {text}");
            assert!(!text.contains(full_upstream), "format {fmt:?}: {text}");
        }

        let mut json_out = Vec::new();
        render_check_rows(&rows, OutputFormat::Json, &mut json_out).unwrap();
        let json_text = String::from_utf8(json_out).unwrap();
        assert!(!json_text.contains("upstream_kind"));
        let parsed: serde_json::Value = serde_json::from_str(&json_text).unwrap();
        assert_eq!(parsed[0]["installed"], full_installed);
        assert_eq!(parsed[0]["upstream"], full_upstream);
    }
}
