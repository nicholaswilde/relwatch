use std::path::PathBuf;

pub use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
pub use clap_complete::Shell;
use serde::{Deserialize, Serialize};

/// Supported output rendering formats.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Table,
    Json,
    Markdown,
    Plain,
}

/// Parse a duration string (`"300"`, `"30s"`, `"5m"`, `"2h"`, `"1d"`) into seconds.
pub fn parse_duration_secs(raw: &str) -> std::result::Result<u64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("duration cannot be empty".to_string());
    }
    let last = trimmed.chars().last().unwrap_or_default();
    let (digits, mult) = match last {
        's' | 'S' => (&trimmed[..trimmed.len() - 1], 1u64),
        'm' | 'M' => (&trimmed[..trimmed.len() - 1], 60u64),
        'h' | 'H' => (&trimmed[..trimmed.len() - 1], 3600u64),
        'd' | 'D' => (&trimmed[..trimmed.len() - 1], 86_400u64),
        c if c.is_ascii_digit() => (trimmed, 1u64),
        _ => return Err(format!("invalid duration '{trimmed}'")),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid duration '{trimmed}'"));
    }
    let value: u64 = digits
        .parse()
        .map_err(|_| format!("invalid duration '{trimmed}'"))?;
    value
        .checked_mul(mult)
        .ok_or_else(|| format!("duration '{trimmed}' overflows u64"))
}

const EXIT_CODES_AFTER_HELP: &str = "\
Exit Codes:
  0  Clean (all checks succeeded)
  1  Configuration or fatal runtime error
  2  Outdated targets or floating compose tags found (--fail-on-outdated)
  3  Target probe or upstream lookup errors found (--fail-on-error)";

/// Top-level CLI options and subcommand dispatch for `relwatch`.
#[derive(Parser, Debug, Clone)]
#[command(name = "relwatch")]
#[command(
    author,
    version = env!("PROJECT_VERSION"),
    about = "Declarative, concurrent CLI for tracking installed vs upstream release versions",
    long_about = None,
    after_help = EXIT_CODES_AFTER_HELP,
    after_long_help = EXIT_CODES_AFTER_HELP
)]
pub struct Cli {
    /// Path to explicit configuration file (overrides project-local and user global configs)
    #[arg(short = 'C', long, global = true, env = "RELWATCH_CONFIG")]
    pub config: Option<PathBuf>,

    /// Output format
    #[arg(short, long, value_enum, global = true, env = "RELWATCH_OUTPUT")]
    pub output: Option<OutputFormat>,

    /// GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)
    #[arg(long, global = true, env = "RELWATCH_GITHUB_TOKEN")]
    pub token: Option<String>,

    /// Maximum number of concurrent probes and upstream lookups
    #[arg(long, global = true, env = "RELWATCH_CONCURRENCY")]
    pub concurrency: Option<usize>,

    /// Per-target probe and HTTP timeout in seconds
    #[arg(long, global = true, env = "RELWATCH_TIMEOUT")]
    pub timeout: Option<u64>,

    /// Show only targets that are outdated, floating, or errored
    #[arg(long, global = true, default_value_t = false)]
    pub outdated_only: bool,

    /// Exit with code 2 when outdated targets or floating compose tags are found
    #[arg(long, global = true, default_value_t = false)]
    pub fail_on_outdated: bool,

    /// Exit with code 3 when any target probe or upstream lookup errors
    #[arg(long, global = true, default_value_t = false)]
    pub fail_on_error: bool,

    /// Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)
    #[arg(long, global = true, default_value_t = false)]
    pub include_prereleases: bool,

    /// Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)
    #[arg(
        long,
        global = true,
        env = "RELWATCH_CACHE_TTL",
        value_name = "DURATION",
        value_parser = parse_duration_secs
    )]
    pub cache_ttl: Option<u64>,

    /// Bypass and disable the local upstream metadata disk cache
    #[arg(
        long,
        global = true,
        default_value_t = false,
        env = "RELWATCH_NO_CACHE"
    )]
    pub no_cache: bool,

    #[command(subcommand)]
    pub command: Commands,
}

/// Available `relwatch` subcommands.
#[derive(Subcommand, Debug, Clone)]
pub enum Commands {
    /// Check installed vs upstream versions for configured targets
    Check {
        /// Specific target names to check (checks all targets if omitted)
        targets: Vec<String>,

        /// Filter targets by group name
        #[arg(short, long)]
        group: Option<String>,

        /// Filter targets by Proxmox node name
        #[arg(long)]
        node: Option<String>,
    },

    /// Check targets and run configured upgrade_cmd for outdated targets
    Upgrade {
        /// Specific target names or aliases to upgrade (checks all targets if omitted)
        targets: Vec<String>,

        /// Filter targets by group name
        #[arg(short, long)]
        group: Option<String>,

        /// Filter targets by Proxmox node name
        #[arg(long)]
        node: Option<String>,

        /// Print upgrade commands that would run without executing them
        #[arg(long, default_value_t = false)]
        dry_run: bool,

        /// Skip interactive confirmation prompts before executing upgrade commands
        #[arg(short = 'y', long, default_value_t = false)]
        yes: bool,

        /// Re-probe upgraded targets and verify installed version matches upstream
        #[arg(long, default_value_t = false)]
        verify: bool,
    },

    /// Fetch GitHub release notifications and compare against installed targets
    Notify {
        /// Include already-read notifications instead of only unread notifications
        #[arg(short, long, default_value_t = false)]
        all: bool,

        /// Filter matched targets by group name
        #[arg(short, long)]
        group: Option<String>,

        /// Mark matched GitHub notifications as read only when target is up-to-date or ahead
        #[arg(long, default_value_t = false)]
        mark_read: bool,

        /// Mark all matched GitHub notifications as read unconditionally (including outdated or errored)
        #[arg(long, default_value_t = false)]
        mark_read_all: bool,

        /// Discover and compare locally installed tools on $PATH or `uv tool list` matching release notifications
        #[arg(long, default_value_t = false)]
        discover_local: bool,

        /// Execute upgrade commands for outdated matched targets
        #[arg(long, default_value_t = false)]
        upgrade: bool,

        /// Print upgrade commands that would run without executing them (requires --upgrade)
        #[arg(long, default_value_t = false)]
        dry_run: bool,

        /// Skip interactive confirmation prompts before executing upgrade commands
        #[arg(short = 'y', long, default_value_t = false)]
        yes: bool,

        /// Additional Docker Compose paths to scan for matching GHCR release notifications
        #[arg(long = "scan-compose")]
        scan_compose: Vec<PathBuf>,
    },

    /// Scan Docker Compose files for floating tags and check upstream OCI tags
    Compose {
        /// Paths to scan recursively (defaults to current directory `.`)
        paths: Vec<PathBuf>,

        /// Do not flag floating tags as outdated/failing
        #[arg(long, default_value_t = false)]
        ignore_floating: bool,
    },

    /// List configured targets without executing probes or network calls
    List {
        /// Filter targets by group name
        #[arg(short, long)]
        group: Option<String>,
    },

    /// Write a starter .relwatch.toml in the current directory
    Init {
        /// Overwrite an existing .relwatch.toml file
        #[arg(short, long, default_value_t = false)]
        force: bool,
    },

    /// Check token resolution, config schema, and external probe dependencies
    Doctor,

    /// Generate shell completions to stdout
    Completions {
        /// Target shell
        #[arg(value_enum)]
        shell: Shell,
    },

    /// Generate UNIX roff man page to stdout
    Man,

    /// Self-update relwatch from GitHub Releases
    #[command(visible_alias = "self-update")]
    Update {
        /// Check if an update is available without installing it
        #[arg(long, default_value_t = false)]
        check: bool,

        /// Skip confirmation prompt
        #[arg(short = 'y', long, default_value_t = false)]
        yes: bool,

        /// Install a specific release version (e.g. 0.2.0)
        #[arg(long)]
        version: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_check_with_global_flags_and_filters() {
        let cli = Cli::try_parse_from([
            "relwatch",
            "--output",
            "json",
            "--concurrency",
            "4",
            "--timeout",
            "30",
            "--outdated-only",
            "--fail-on-outdated",
            "--fail-on-error",
            "--include-prereleases",
            "check",
            "ripgrep",
            "zensical",
            "--group",
            "tools",
            "--node",
            "pve04",
        ])
        .unwrap();

        assert_eq!(cli.output, Some(OutputFormat::Json));
        assert_eq!(cli.concurrency, Some(4));
        assert_eq!(cli.timeout, Some(30));
        assert!(cli.outdated_only);
        assert!(cli.fail_on_outdated);
        assert!(cli.fail_on_error);
        assert!(cli.include_prereleases);
        match cli.command {
            Commands::Check {
                targets,
                group,
                node,
            } => {
                assert_eq!(targets, vec!["ripgrep", "zensical"]);
                assert_eq!(group.as_deref(), Some("tools"));
                assert_eq!(node.as_deref(), Some("pve04"));
            }
            other => panic!("expected Check, got {other:?}"),
        }
    }

    #[test]
    fn parse_notify_compose_list_init_doctor() {
        let notify = Cli::try_parse_from([
            "relwatch",
            "notify",
            "--all",
            "--group",
            "apps",
            "--mark-read",
        ])
        .unwrap();
        assert!(matches!(
            notify.command,
            Commands::Notify {
                all: true,
                group: Some(ref g),
                mark_read: true,
                mark_read_all: false,
                discover_local: false,
                upgrade: false,
                dry_run: false,
                yes: false,
                ref scan_compose,
            } if g == "apps" && scan_compose.is_empty()
        ));

        let notify_all = Cli::try_parse_from([
            "relwatch",
            "notify",
            "--mark-read-all",
            "--discover-local",
            "--upgrade",
            "--dry-run",
            "-y",
            "--scan-compose",
            "docker/",
        ])
        .unwrap();
        assert!(matches!(
            notify_all.command,
            Commands::Notify {
                all: false,
                group: None,
                mark_read: false,
                mark_read_all: true,
                discover_local: true,
                upgrade: true,
                dry_run: true,
                yes: true,
                ref scan_compose,
            } if scan_compose == &[PathBuf::from("docker/")]
        ));

        let compose =
            Cli::try_parse_from(["relwatch", "compose", "/srv/stacks", "--ignore-floating"])
                .unwrap();
        assert!(matches!(
            compose.command,
            Commands::Compose {
                ref paths,
                ignore_floating: true
            } if paths == &[PathBuf::from("/srv/stacks")]
        ));

        let list = Cli::try_parse_from(["relwatch", "list", "--group", "tools"]).unwrap();
        assert!(matches!(
            list.command,
            Commands::List { group: Some(ref g) } if g == "tools"
        ));

        let init = Cli::try_parse_from(["relwatch", "init", "--force"]).unwrap();
        assert!(matches!(init.command, Commands::Init { force: true }));

        let doctor = Cli::try_parse_from(["relwatch", "doctor"]).unwrap();
        assert!(matches!(doctor.command, Commands::Doctor));
    }

    #[test]
    fn parse_completions_man_and_update_alias() {
        let comp = Cli::try_parse_from(["relwatch", "completions", "zsh"]).unwrap();
        assert!(matches!(
            comp.command,
            Commands::Completions { shell: Shell::Zsh }
        ));

        let man = Cli::try_parse_from(["relwatch", "man"]).unwrap();
        assert!(matches!(man.command, Commands::Man));

        let upd = Cli::try_parse_from([
            "relwatch",
            "self-update",
            "--check",
            "-y",
            "--version",
            "0.2.0",
        ])
        .unwrap();
        assert!(matches!(
            upd.command,
            Commands::Update {
                check: true,
                yes: true,
                version: Some(ref v)
            } if v == "0.2.0"
        ));
    }

    #[test]
    fn reject_invalid_output_format() {
        let res = Cli::try_parse_from(["relwatch", "--output", "xml", "list"]);
        assert!(res.is_err());
    }

    #[test]
    fn parse_upgrade_with_filters_dry_run_and_yes() {
        let cli = Cli::try_parse_from([
            "relwatch",
            "upgrade",
            "foo",
            "--group",
            "apps",
            "--node",
            "pve04",
            "--dry-run",
            "-y",
            "--verify",
        ])
        .unwrap();

        assert!(matches!(
            cli.command,
            Commands::Upgrade {
                ref targets,
                group: Some(ref g),
                node: Some(ref n),
                dry_run: true,
                yes: true,
                verify: true,
            } if targets == &["foo".to_string()] && g == "apps" && n == "pve04"
        ));
    }

    #[test]
    fn parse_duration_secs_and_cache_flags() {
        assert_eq!(parse_duration_secs("0").unwrap(), 0);
        assert_eq!(parse_duration_secs("30").unwrap(), 30);
        assert_eq!(parse_duration_secs("45s").unwrap(), 45);
        assert_eq!(parse_duration_secs("5m").unwrap(), 300);
        assert_eq!(parse_duration_secs("2H").unwrap(), 7200);
        assert_eq!(parse_duration_secs("1d").unwrap(), 86_400);

        for bad in ["", "  ", "-5", "abc", "10x", "m"] {
            assert!(
                parse_duration_secs(bad).is_err(),
                "expected err for '{bad}'"
            );
        }

        let cli = Cli::try_parse_from(["relwatch", "--cache-ttl", "5m", "check"]).unwrap();
        assert_eq!(cli.cache_ttl, Some(300));
        assert!(!cli.no_cache);

        let no_cache_cli = Cli::try_parse_from(["relwatch", "--no-cache", "check"]).unwrap();
        assert!(no_cache_cli.no_cache);
    }
}
