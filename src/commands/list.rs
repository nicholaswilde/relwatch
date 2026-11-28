use std::io::Write;

use crate::cli::OutputFormat;
use crate::config::TargetConfig;
use crate::error::Result;
use crate::output::{render_list_rows, ListRow};

/// Execute `relwatch list` without performing any probes or network requests.
pub fn execute_list(
    targets: &[TargetConfig],
    group: Option<&str>,
    output: OutputFormat,
    out: &mut dyn Write,
) -> Result<()> {
    let rows: Vec<ListRow> = targets
        .iter()
        .filter(|t| group.is_none_or(|g| t.group.as_deref() == Some(g)))
        .map(|t| ListRow {
            name: t.name.clone(),
            group: t.group.clone().unwrap_or_default(),
            probe: t.probe_spec.probe.to_string(),
            upstream: t.upstream.to_string(),
            source: t
                .repo
                .clone()
                .or_else(|| t.image.clone())
                .unwrap_or_default(),
        })
        .collect();

    render_list_rows(&rows, output, out)
}
