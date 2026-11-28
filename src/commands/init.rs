use std::io::Write;
use std::path::Path;

use crate::config::PROJECT_CONFIG_FILENAME;
use crate::error::{RelwatchError, Result};

pub const STARTER_CONFIG: &str = r#"[defaults]
output = "table"
concurrency = 8
timeout_secs = 15
pve_exec = "ssh-pct"

[[targets]]
name = "ripgrep"
group = "tools"
repo = "BurntSushi/ripgrep"
probe = "local"
bin = "rg"
upgrade_cmd = "brew upgrade ripgrep"

# [[targets]]
# name = "zensical"
# group = "tools"
# repo = "zensical/zensical"
# probe = "local"
# bin = "zensical"
# upgrade_cmd = "uv tool upgrade zensical"

# [[targets]]
# name = "stirling-pdf"
# group = "apps"
# repo = "Stirling-Tools/Stirling-PDF"
# probe = "pct"
# node = "pve04"
# vmid = 133
# cmd = ["unzip", "-q", "-c", "/opt/Stirling-PDF/Stirling-PDF.jar", "META-INF/MANIFEST.MF"]
# regex = 'Implementation-Version:\s*([^\r\n]+)'
"#;

/// Write a starter `.relwatch.toml` in `dir`.
pub fn execute_init(dir: &Path, force: bool, out: &mut dyn Write) -> Result<()> {
    let path = dir.join(PROJECT_CONFIG_FILENAME);
    if path.exists() && !force {
        return Err(RelwatchError::Config(format!(
            "'{}' already exists; pass --force to overwrite",
            path.display()
        )));
    }
    std::fs::write(&path, STARTER_CONFIG)?;
    writeln!(out, "Created {}", path.display())?;
    Ok(())
}
