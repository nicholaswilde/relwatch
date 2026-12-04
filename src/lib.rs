pub mod cli;
pub mod commands;
pub mod config;
pub mod error;
pub mod output;
pub mod probe;
pub mod upstream;
pub mod version;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;

use cli::{Cli, Commands};
use commands::check::{execute_check, CheckOptions};
use commands::completions::{execute_completions, execute_man};
use commands::compose::{execute_compose, ComposeOptions};
use commands::doctor::execute_doctor;
use commands::init::execute_init;
use commands::list::execute_list;
use commands::notify::{execute_notify, NotifyOptions};
use commands::update::{run_self_update, SelfUpdateOptions};
use commands::upgrade::{execute_upgrade, UpgradeOptions};
use config::{default_cache_dir, resolve_config};
use error::{RelwatchError, Result};
use probe::ProbeContext;
use upstream::github::{resolve_github_token, GitHubClient};
use upstream::oci::OciClient;
use upstream::DiskCache;

/// CLI binary entrypoint mapping domain errors to documented exit codes (`0`, `1`, `2`, `3`).
pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let mut stdout = io::stdout().lock();
    match run_cli(cli, &mut stdout) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if !matches!(
                err,
                RelwatchError::OutdatedFound | RelwatchError::TargetErrorsFound
            ) {
                let _ = writeln!(io::stderr(), "error: {err}");
            }
            ExitCode::from(err.exit_code())
        }
    }
}

/// Dispatch parsed CLI arguments and write formatted output to `out`.
pub fn run_cli(cli: Cli, out: &mut dyn Write) -> Result<()> {
    match &cli.command {
        Commands::Init { force } => {
            let cwd = std::env::current_dir()?;
            return execute_init(&cwd, *force, out);
        }
        Commands::Completions { shell } => return execute_completions(*shell, out),
        Commands::Man => return execute_man(out),
        Commands::Doctor => {
            let fmt = cli.output.unwrap_or_default();
            return execute_doctor(&cli, fmt, out);
        }
        Commands::Update {
            check,
            yes,
            version,
        } => {
            run_self_update(
                SelfUpdateOptions {
                    check: *check,
                    yes: *yes,
                    version: version.clone(),
                },
                out,
            )?;
            return Ok(());
        }
        _ => {}
    }

    let cfg = resolve_config(&cli)?;
    let timeout = Duration::from_secs(cfg.timeout_secs);

    if let Commands::List { ref group } = cli.command {
        return execute_list(&cfg.targets, group.as_deref(), cfg.output, out);
    }

    let http_client = reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|err| RelwatchError::Other(err.into()))?;

    let token = resolve_github_token(cli.token.as_deref()).map(|(tok, _)| tok);
    let disk_cache = if cfg.cache_ttl_secs > 0 {
        default_cache_dir().map(|dir| DiskCache::new(dir, Duration::from_secs(cfg.cache_ttl_secs)))
    } else {
        None
    };
    let mut github = GitHubClient::new(http_client.clone(), token.clone(), timeout);
    let mut oci = OciClient::new(http_client.clone(), timeout)
        .with_github_token(token)
        .with_docker_hub_env()
        .with_default_docker_config();
    if let Some(cache) = disk_cache {
        github = github.with_disk_cache(cache.clone());
        oci = oci.with_disk_cache(cache);
    }
    let probe_ctx = ProbeContext::new(timeout, cfg.pve_exec, http_client);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| RelwatchError::Other(err.into()))?;

    rt.block_on(async {
        match &cli.command {
            Commands::Check {
                targets,
                group,
                node,
            } => {
                execute_check(
                    &cfg.targets,
                    CheckOptions {
                        targets,
                        group: group.as_deref(),
                        node: node.as_deref(),
                        concurrency: cfg.concurrency,
                        output: cfg.output,
                        outdated_only: cli.outdated_only,
                        fail_on_outdated: cli.fail_on_outdated,
                        fail_on_error: cli.fail_on_error,
                        include_prereleases: cli.include_prereleases,
                    },
                    &probe_ctx,
                    &github,
                    &oci,
                    out,
                )
                .await
            }
            Commands::Upgrade {
                targets,
                group,
                node,
                dry_run,
                yes,
                verify,
            } => {
                execute_upgrade(
                    &cfg.targets,
                    UpgradeOptions {
                        targets,
                        group: group.as_deref(),
                        node: node.as_deref(),
                        concurrency: cfg.concurrency,
                        dry_run: *dry_run,
                        yes: *yes,
                        verify: *verify,
                        fail_on_outdated: cli.fail_on_outdated,
                        fail_on_error: cli.fail_on_error,
                        include_prereleases: cli.include_prereleases,
                    },
                    &probe_ctx,
                    &github,
                    &oci,
                    out,
                )
                .await
            }
            Commands::Notify {
                all,
                group,
                mark_read,
                mark_read_all,
                discover_local,
                upgrade,
                dry_run,
                yes,
                scan_compose,
            } => {
                let mut compose_scan_paths: Vec<PathBuf> =
                    cfg.compose.scan_paths.iter().map(PathBuf::from).collect();
                for path in scan_compose {
                    if !compose_scan_paths.contains(path) {
                        compose_scan_paths.push(path.clone());
                    }
                }
                execute_notify(
                    &cfg.targets,
                    NotifyOptions {
                        all: *all,
                        group: group.as_deref(),
                        mark_read: *mark_read,
                        mark_read_all: *mark_read_all,
                        discover_local: *discover_local,
                        upgrade: *upgrade,
                        dry_run: *dry_run,
                        yes: *yes,
                        compose_scan_paths: &compose_scan_paths,
                        compose_ignore_images: &cfg.compose.ignore_images,
                        compose_ignore_paths: &cfg.compose.ignore_paths,
                        concurrency: cfg.concurrency,
                        output: cfg.output,
                        outdated_only: cli.outdated_only,
                        fail_on_outdated: cli.fail_on_outdated,
                        fail_on_error: cli.fail_on_error,
                        include_prereleases: cli.include_prereleases,
                    },
                    &probe_ctx,
                    &github,
                    out,
                )
                .await
            }
            Commands::Compose {
                paths,
                ignore_floating,
            } => {
                let default_paths: Vec<PathBuf> = if paths.is_empty() {
                    cfg.compose.scan_paths.iter().map(PathBuf::from).collect()
                } else {
                    Vec::new()
                };
                let effective_paths: &[PathBuf] = if paths.is_empty() && !default_paths.is_empty() {
                    &default_paths
                } else {
                    paths
                };
                execute_compose(
                    ComposeOptions {
                        paths: effective_paths,
                        ignore_floating: *ignore_floating,
                        concurrency: cfg.concurrency,
                        output: cfg.output,
                        outdated_only: cli.outdated_only,
                        fail_on_outdated: cli.fail_on_outdated,
                        fail_on_error: cli.fail_on_error,
                        include_prereleases: cli.include_prereleases,
                        ignore_images: &cfg.compose.ignore_images,
                        ignore_paths: &cfg.compose.ignore_paths,
                    },
                    &oci,
                    out,
                )
                .await
            }
            Commands::List { .. }
            | Commands::Init { .. }
            | Commands::Doctor
            | Commands::Completions { .. }
            | Commands::Man
            | Commands::Update { .. } => unreachable!(),
        }
    })
}
