use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use relwatch::cli::{Cli, OutputFormat, Shell};
use relwatch::commands::check::{execute_check, CheckOptions};
use relwatch::commands::compose::{execute_compose, ComposeOptions};
use relwatch::commands::doctor::execute_doctor;
use relwatch::commands::list::execute_list;
use relwatch::commands::notify::{execute_notify, NotifyOptions};
use relwatch::commands::update::{
    archive_extension_for_target, is_newer_version, normalize_version_tag, resolve_target,
    run_self_update, select_release_asset, SelfUpdateOptions,
};
use relwatch::config::{
    default_global_config_path, default_local_config_path, load_raw_config,
    resolve_config_from_paths, validate_raw_config, DefaultsConfig, ProbeKind, ProbeSpec,
    PveExecMode, RawConfig, TargetConfig, UpstreamKind,
};
use relwatch::error::RelwatchError;
use relwatch::output::{
    render_check_rows, render_compose_rows, render_doctor_rows, render_list_rows,
    render_notify_rows, CheckRow, ComposeRow, DoctorRow, ListRow, NotifyRow, RowStatus,
};
use relwatch::probe::compose::{parse_image_ref, scan_compose_files};
use relwatch::probe::http::HttpProbe;
use relwatch::probe::local::{parse_brew_versions, parse_uv_tool_list, LocalProbe};
use relwatch::probe::ssh::{
    build_pct_command, build_ssh_args, exec_remote, join_remote_cmd, PctProbe, SshProbe,
};
use relwatch::probe::{probe_target, run_probe_spec, Probe, ProbeContext};
use relwatch::run_cli;
use relwatch::upstream::github::{resolve_github_token_with, GitHubClient, TokenSource};
use relwatch::upstream::oci::{parse_bearer_challenge, select_highest_version_tag, OciClient};
use relwatch::upstream::Upstream;
use relwatch::version::{
    compare_versions, extract_notification_version, extract_version, normalize_version,
    VersionStatus,
};
use self_update::update::ReleaseAsset;
use tempfile::tempdir;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn no_proxy_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

fn sample_probe_spec(probe: ProbeKind) -> ProbeSpec {
    ProbeSpec {
        probe,
        bin: None,
        args: None,
        host: None,
        user: None,
        node: None,
        vmid: None,
        hostname: None,
        cmd: None,
        url: None,
        regex: None,
        json_pointer: None,
    }
}

fn sample_target(name: &str, probe: ProbeKind, upstream: UpstreamKind) -> TargetConfig {
    TargetConfig {
        name: name.to_string(),
        aliases: vec![],
        group: Some("tools".to_string()),
        repo: Some("owner/repo".to_string()),
        image: None,
        upstream,
        tag_prefix: None,
        probe_spec: sample_probe_spec(probe),
        timeout_secs: None,
        upgrade_cmd: Some(format!("upgrade {name}")),
        fallback_probe: None,
    }
}

// ---------------------------------------------------------------------------
// Config tests
// ---------------------------------------------------------------------------

#[test]
fn config_display_paths_and_layered_precedence() {
    assert_eq!(PveExecMode::SshPct.to_string(), "ssh-pct");
    assert_eq!(PveExecMode::Pvectl.to_string(), "pvectl");
    assert_eq!(ProbeKind::Local.to_string(), "local");
    assert_eq!(ProbeKind::Script.to_string(), "script");
    assert_eq!(ProbeKind::Ssh.to_string(), "ssh");
    assert_eq!(ProbeKind::Pct.to_string(), "pct");
    assert_eq!(ProbeKind::Http.to_string(), "http");
    assert_eq!(ProbeKind::Compose.to_string(), "compose");
    assert_eq!(UpstreamKind::Release.to_string(), "release");
    assert_eq!(UpstreamKind::Tag.to_string(), "tag");
    assert_eq!(UpstreamKind::Commit.to_string(), "commit");
    assert_eq!(UpstreamKind::Oci.to_string(), "oci");
    assert_eq!(default_local_config_path(), PathBuf::from(".relwatch.toml"));
    assert!(default_global_config_path().is_some());

    let dir = tempdir().unwrap();
    let global = dir.path().join("global.toml");
    let local = dir.path().join("local.toml");
    let explicit = dir.path().join("explicit.toml");
    let missing = dir.path().join("missing.toml");

    std::fs::write(
        &global,
        r#"
[defaults]
output = "plain"
concurrency = 4
timeout_secs = 20
pve_exec = "pvectl"

[[targets]]
name = "ripgrep"
repo = "BurntSushi/ripgrep"
probe = "local"
bin = "rg"
"#,
    )
    .unwrap();

    std::fs::write(
        &local,
        r#"
[defaults]
output = "markdown"
concurrency = 12
timeout_secs = 25
pve_exec = "ssh-pct"

[[targets]]
name = "ripgrep"
group = "cli"
repo = "BurntSushi/ripgrep"
probe = "local"
bin = "rg"

[[targets]]
name = "fd"
repo = "sharkdp/fd"
probe = "local"
bin = "fd"
"#,
    )
    .unwrap();

    std::fs::write(
        &explicit,
        r#"
[defaults]
output = "json"
concurrency = 2
timeout_secs = 9

[[targets]]
name = "only-explicit"
upstream = "oci"
image = "nginx:1.27.3"
probe = "compose"
"#,
    )
    .unwrap();

    let cli_missing = Cli::try_parse_from(["relwatch", "list"]).unwrap();
    let err = resolve_config_from_paths(&cli_missing, Some(&missing), None, None).unwrap_err();
    assert!(err.to_string().contains("config file not found"));

    let resolved_explicit =
        resolve_config_from_paths(&cli_missing, Some(&explicit), Some(&local), Some(&global))
            .unwrap();
    assert_eq!(resolved_explicit.output, OutputFormat::Json);
    assert_eq!(resolved_explicit.concurrency, 2);
    assert_eq!(resolved_explicit.timeout_secs, 9);
    assert_eq!(resolved_explicit.targets.len(), 1);
    assert_eq!(resolved_explicit.loaded_paths, vec![explicit.clone()]);

    let resolved_global_only =
        resolve_config_from_paths(&cli_missing, None, None, Some(&global)).unwrap();
    assert_eq!(resolved_global_only.output, OutputFormat::Plain);
    assert_eq!(resolved_global_only.pve_exec, PveExecMode::Pvectl);

    let resolved_merged =
        resolve_config_from_paths(&cli_missing, None, Some(&local), Some(&global)).unwrap();
    assert_eq!(resolved_merged.output, OutputFormat::Markdown);
    assert_eq!(resolved_merged.concurrency, 12);
    assert_eq!(resolved_merged.timeout_secs, 25);
    assert_eq!(resolved_merged.pve_exec, PveExecMode::SshPct);
    assert_eq!(resolved_merged.targets.len(), 2);

    let cli_zero_conc = Cli::try_parse_from(["relwatch", "--concurrency", "0", "list"]).unwrap();
    assert!(resolve_config_from_paths(&cli_zero_conc, None, None, None).is_err());

    let cli_zero_to = Cli::try_parse_from(["relwatch", "--timeout", "0", "list"]).unwrap();
    assert!(resolve_config_from_paths(&cli_zero_to, None, None, None).is_err());
}

#[test]
fn config_validation_rejects_all_invalid_cases() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("test.toml");
    assert!(load_raw_config(&p).is_err());

    std::fs::write(&p, "not = [valid toml").unwrap();
    assert!(load_raw_config(&p).is_err());

    let check_invalid = |raw: RawConfig| validate_raw_config(&raw, Path::new("test.toml"));

    // defaults zero concurrency & timeout
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig {
            concurrency: Some(0),
            ..Default::default()
        },
        targets: vec![],
        ..Default::default()
    })
    .is_err());
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig {
            timeout_secs: Some(0),
            ..Default::default()
        },
        targets: vec![],
        ..Default::default()
    })
    .is_err());

    // empty target name
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![sample_target("   ", ProbeKind::Compose, UpstreamKind::Oci)],
        ..Default::default()
    })
    .is_err());

    // duplicate target name
    let mut t1 = sample_target("dup", ProbeKind::Local, UpstreamKind::Release);
    t1.probe_spec.bin = Some("rg".into());
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![t1.clone(), t1],
        ..Default::default()
    })
    .is_err());

    // invalid repo slug
    let mut bad_repo = sample_target("app", ProbeKind::Local, UpstreamKind::Release);
    bad_repo.repo = Some("noslash".into());
    bad_repo.probe_spec.bin = Some("app".into());
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![bad_repo],
        ..Default::default()
    })
    .is_err());

    // oci missing image and repo
    let mut bad_oci = sample_target("oci", ProbeKind::Compose, UpstreamKind::Oci);
    bad_oci.repo = None;
    bad_oci.image = None;
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![bad_oci],
        ..Default::default()
    })
    .is_err());

    // local missing bin
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![sample_target(
            "loc",
            ProbeKind::Local,
            UpstreamKind::Release
        )],
        ..Default::default()
    })
    .is_err());

    // ssh missing host / empty cmd
    let ssh_no_host = sample_target("ssh1", ProbeKind::Ssh, UpstreamKind::Release);
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![ssh_no_host],
        ..Default::default()
    })
    .is_err());

    let mut ssh_no_cmd = sample_target("ssh2", ProbeKind::Ssh, UpstreamKind::Release);
    ssh_no_cmd.probe_spec.host = Some("h1".into());
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![ssh_no_cmd],
        ..Default::default()
    })
    .is_err());

    // pct missing node / cmd or blank hostname (omitted vmid is allowed for dynamic discovery)
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![sample_target("pct1", ProbeKind::Pct, UpstreamKind::Release)],
        ..Default::default()
    })
    .is_err());

    let mut pct_blank_hostname = sample_target("pct2", ProbeKind::Pct, UpstreamKind::Release);
    pct_blank_hostname.probe_spec.node = Some("pve01".into());
    pct_blank_hostname.probe_spec.hostname = Some("   ".into());
    pct_blank_hostname.probe_spec.cmd = Some(vec!["true".into()]);
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![pct_blank_hostname],
        ..Default::default()
    })
    .is_err());

    let mut pct_no_cmd = sample_target("pct3", ProbeKind::Pct, UpstreamKind::Release);
    pct_no_cmd.probe_spec.node = Some("pve01".into());
    pct_no_cmd.probe_spec.vmid = Some(100);
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![pct_no_cmd],
        ..Default::default()
    })
    .is_err());

    // http invalid url
    let mut bad_http = sample_target("http1", ProbeKind::Http, UpstreamKind::Release);
    bad_http.probe_spec.url = Some("not-a-url".into());
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![bad_http],
        ..Default::default()
    })
    .is_err());

    // invalid fallback_probe
    let mut bad_fb = sample_target("fb", ProbeKind::Local, UpstreamKind::Release);
    bad_fb.probe_spec.bin = Some("rg".into());
    bad_fb.fallback_probe = Some(sample_probe_spec(ProbeKind::Http));
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![bad_fb],
        ..Default::default()
    })
    .is_err());

    // script empty cmd
    let bad_script = sample_target("script1", ProbeKind::Script, UpstreamKind::Release);
    assert!(check_invalid(RawConfig {
        defaults: DefaultsConfig::default(),
        targets: vec![bad_script],
        ..Default::default()
    })
    .is_err());
}

// ---------------------------------------------------------------------------
// Version & Output tests
// ---------------------------------------------------------------------------

#[test]
fn version_normalization_extraction_and_comparison_edge_cases() {
    assert_eq!(normalize_version("  tool_1.4.0  ", None), "1.4.0");
    assert_eq!(normalize_version("pkg/v2.1.0", None), "2.1.0");
    assert_eq!(normalize_version("V3.0.0", None), "3.0.0");
    assert_eq!(normalize_version("custom-5.0", Some("custom-")), "5.0");

    assert_eq!(extract_version("version: 4.5.6", Some("invalid[")), None);
    assert_eq!(extract_version("nothing here", None), None);
    assert_eq!(
        extract_version("build 1.2.3-alpha.1", Some(r"[0-9]+\.[0-9]+\.[0-9]+")).as_deref(),
        Some("1.2.3")
    );
    assert_eq!(extract_version("   ", Some(r"\s*")), None);

    assert_eq!(extract_notification_version("   "), None);
    assert_eq!(extract_notification_version("Release notes"), None);
    assert_eq!(
        extract_notification_version("v2026.1.2.3").as_deref(),
        Some("2026.1.2.3")
    );

    // Dotted numeric + prerelease + build metadata
    assert_eq!(
        compare_versions("1.2", "1.2.0", UpstreamKind::Tag, None),
        VersionStatus::UpToDate
    );
    assert_eq!(
        compare_versions("2.0.0.1", "2.0.0.2", UpstreamKind::Release, None),
        VersionStatus::Outdated
    );
    assert_eq!(
        compare_versions("2.0-rc.1", "2.0", UpstreamKind::Release, None),
        VersionStatus::Outdated
    );
    assert_eq!(
        compare_versions("2.0", "2.0-rc.1", UpstreamKind::Release, None),
        VersionStatus::Ahead
    );
    assert_eq!(
        compare_versions("2.0-rc.1", "2.0-rc.2", UpstreamKind::Release, None),
        VersionStatus::Outdated
    );
    assert_eq!(
        compare_versions(
            "2.0.0.1+build5",
            "2.0.0.1+build9",
            UpstreamKind::Release,
            None
        ),
        VersionStatus::UpToDate
    );

    // Commit SHA edge cases
    assert_eq!(
        compare_versions("abc123", "abc1234567", UpstreamKind::Commit, None),
        VersionStatus::Outdated
    );
    assert_eq!(
        compare_versions("abc1234567", "abc1234", UpstreamKind::Commit, None),
        VersionStatus::UpToDate
    );

    // Non-numeric fallback
    assert_eq!(
        compare_versions("nightly-a", "nightly-a", UpstreamKind::Tag, None),
        VersionStatus::UpToDate
    );
    assert_eq!(
        compare_versions("nightly-a", "nightly-b", UpstreamKind::Tag, None),
        VersionStatus::Unknown
    );
}

#[test]
fn output_renderers_all_formats_and_statuses() {
    assert_eq!(
        RowStatus::from(VersionStatus::UpToDate),
        RowStatus::UpToDate
    );
    assert_eq!(
        RowStatus::from(VersionStatus::Outdated),
        RowStatus::Outdated
    );
    assert_eq!(RowStatus::from(VersionStatus::Ahead), RowStatus::Ahead);
    assert_eq!(RowStatus::from(VersionStatus::Unknown), RowStatus::Unknown);

    let check_rows = vec![
        CheckRow {
            name: "a".into(),
            group: "g".into(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Release,
            installed: "1.0".into(),
            upstream: "1.0".into(),
            status: RowStatus::UpToDate,
            notes: "".into(),
        },
        CheckRow {
            name: "b".into(),
            group: "g".into(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Release,
            installed: "1.0".into(),
            upstream: "2.0".into(),
            status: RowStatus::Outdated,
            notes: "brew|upgrade\nb".into(),
        },
        CheckRow {
            name: "c".into(),
            group: "g".into(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Release,
            installed: "latest".into(),
            upstream: "2.0".into(),
            status: RowStatus::Floating,
            notes: "".into(),
        },
        CheckRow {
            name: "d".into(),
            group: "g".into(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Release,
            installed: "3.0".into(),
            upstream: "2.0".into(),
            status: RowStatus::Ahead,
            notes: "".into(),
        },
        CheckRow {
            name: "e".into(),
            group: "g".into(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Release,
            installed: "x".into(),
            upstream: "y".into(),
            status: RowStatus::Unknown,
            notes: "".into(),
        },
        CheckRow {
            name: "f".into(),
            group: "g".into(),
            node: None,
            vmid: None,
            upstream_kind: UpstreamKind::Release,
            installed: "-".into(),
            upstream: "-".into(),
            status: RowStatus::Error,
            notes: "boom".into(),
        },
    ];
    let notify_rows = vec![NotifyRow {
        name: "a".into(),
        repo: "o/r".into(),
        node: None,
        vmid: None,
        bin_path: None,
        installed: "1.0".into(),
        notified: "2.0".into(),
        status: RowStatus::Outdated,
        upgrade_cmd: "up".into(),
    }];
    let compose_rows = vec![ComposeRow {
        file: "compose.yaml".into(),
        service: "web".into(),
        image: "nginx".into(),
        current: "1.27.3".into(),
        upstream: "1.27.4".into(),
        status: RowStatus::Outdated,
    }];
    let list_rows = vec![ListRow {
        name: "a".into(),
        group: "g".into(),
        probe: "local".into(),
        upstream: "release".into(),
        source: "o/r".into(),
    }];
    let doctor_rows = vec![
        DoctorRow {
            check: "token".into(),
            status: RowStatus::Ok,
            details: "ok".into(),
        },
        DoctorRow {
            check: "tool".into(),
            status: RowStatus::Warn,
            details: "missing".into(),
        },
    ];

    for fmt in [
        OutputFormat::Table,
        OutputFormat::Json,
        OutputFormat::Markdown,
        OutputFormat::Plain,
    ] {
        let mut buf = Vec::new();
        render_check_rows(&check_rows, fmt, &mut buf).unwrap();
        render_notify_rows(&notify_rows, fmt, &mut buf).unwrap();
        render_compose_rows(&compose_rows, fmt, &mut buf).unwrap();
        render_list_rows(&list_rows, fmt, &mut buf).unwrap();
        render_doctor_rows(&doctor_rows, fmt, &mut buf).unwrap();
        assert!(!buf.is_empty());
    }

    let mut md = Vec::new();
    render_check_rows(&check_rows, OutputFormat::Markdown, &mut md).unwrap();
    let md_str = String::from_utf8(md).unwrap();
    assert!(md_str.contains("brew\\|upgrade b"));
}

// ---------------------------------------------------------------------------
// Probes: local, ssh, http, compose, mod
// ---------------------------------------------------------------------------

#[tokio::test]
async fn local_ssh_and_probe_fallback_coverage() {
    assert_eq!(join_remote_cmd(&["a".into(), "b c".into()]), "a 'b c'");
    let ssh_no_user = build_ssh_args("h", None, &["id".into()], Duration::from_secs(5));
    assert_eq!(ssh_no_user[4], "h");

    assert_eq!(
        parse_uv_tool_list("ruff v0.8.0\nzensical v0.1.4\n", "zensical", "zensical")
            .unwrap()
            .version,
        "0.1.4"
    );
    assert!(parse_uv_tool_list("other v1.0.0\n", "zensical", "zensical").is_none());
    assert_eq!(
        parse_brew_versions("ripgrep 14.1.1\n").unwrap().version,
        "14.1.1"
    );
    assert!(parse_brew_versions("ripgrep\n").is_none());

    let ctx = ProbeContext::new(
        Duration::from_secs(3),
        PveExecMode::SshPct,
        no_proxy_client(),
    );

    #[cfg(unix)]
    {
        let p_ok = LocalProbe {
            name: "echo-ver".into(),
            bin: "sh".into(),
            args: Some(vec!["-c".into(), "echo mytool 2.3.4".into()]),
            regex: None,
        };
        assert_eq!(p_ok.probe(&ctx).await.unwrap().version, "2.3.4");

        let p_stderr = LocalProbe {
            name: "stderr-ver".into(),
            bin: "sh".into(),
            args: Some(vec!["-c".into(), "echo tool v1.0.9 >&2".into()]),
            regex: None,
        };
        assert_eq!(p_stderr.probe(&ctx).await.unwrap().version, "1.0.9");

        let p_nomatch = LocalProbe {
            name: "nomatch".into(),
            bin: "sh".into(),
            args: Some(vec!["-c".into(), "echo no-digits".into()]),
            regex: None,
        };
        assert!(p_nomatch.probe(&ctx).await.is_err());

        let short_ctx = ProbeContext::new(
            Duration::from_millis(50),
            PveExecMode::SshPct,
            no_proxy_client(),
        );
        let p_timeout = LocalProbe {
            name: "slow".into(),
            bin: "sh".into(),
            args: Some(vec!["-c".into(), "sleep 2".into()]),
            regex: None,
        };
        assert!(p_timeout
            .probe(&short_ctx)
            .await
            .unwrap_err()
            .contains("timed out"));

        // exec_remote tests
        let ok_remote = exec_remote(
            "sh",
            &["-c".into(), "echo v7.8.9".into()],
            None,
            "ssh:test".into(),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(ok_remote.version, "7.8.9");

        let err_remote = exec_remote(
            "sh",
            &["-c".into(), "echo bad >&2; exit 2".into()],
            None,
            "ssh:test".into(),
            Duration::from_secs(2),
        )
        .await
        .unwrap_err();
        assert!(err_remote.contains("bad"));

        let silent_err = exec_remote(
            "sh",
            &["-c".into(), "exit 3".into()],
            None,
            "ssh:test".into(),
            Duration::from_secs(2),
        )
        .await
        .unwrap_err();
        assert!(silent_err.contains("failed with status"));

        let timeout_remote = exec_remote(
            "sh",
            &["-c".into(), "sleep 2".into()],
            None,
            "ssh:test".into(),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
        assert!(timeout_remote.contains("timed out"));
    }

    let missing = LocalProbe {
        name: "missing".into(),
        bin: "/nonexistent/relwatch-missing-bin".into(),
        args: None,
        regex: None,
    };
    assert!(missing.probe(&ctx).await.is_err());

    // run_probe_spec dispatch + fallback_probe
    let compose_t = sample_target("comp", ProbeKind::Compose, UpstreamKind::Oci);
    assert!(run_probe_spec(&compose_t.probe_spec, &compose_t.name, &ctx)
        .await
        .is_err());

    let mut target_fb = sample_target("fb-test", ProbeKind::Local, UpstreamKind::Release);
    target_fb.probe_spec.bin = Some("/nonexistent/primary".into());
    #[cfg(unix)]
    {
        let mut fb = sample_probe_spec(ProbeKind::Local);
        fb.bin = Some("sh".into());
        fb.args = Some(vec!["-c".into(), "echo fallback 9.8.7".into()]);
        target_fb.fallback_probe = Some(fb);
        assert_eq!(
            probe_target(&target_fb, &ctx).await.unwrap().version,
            "9.8.7"
        );
    }

    let mut bad_fb = sample_probe_spec(ProbeKind::Local);
    bad_fb.bin = Some("/nonexistent/fallback".into());
    target_fb.fallback_probe = Some(bad_fb);
    assert!(probe_target(&target_fb, &ctx)
        .await
        .unwrap_err()
        .contains("fallback failed"));

    // Unreachable SSH / PCT probes fail fast with missing/short timeout
    let ssh_p = SshProbe {
        host: "127.0.0.1".into(),
        user: Some("nobody".into()),
        cmd: vec!["true".into()],
        regex: None,
    };
    let pct_p = PctProbe {
        node: "127.0.0.1".into(),
        vmid: Some(999),
        hostname: None,
        cmd: vec!["true".into()],
        regex: None,
    };
    let tiny_ctx = ProbeContext::new(
        Duration::from_millis(50),
        PveExecMode::Pvectl,
        no_proxy_client(),
    );
    assert!(ssh_p.probe(&tiny_ctx).await.is_err());
    assert!(pct_p.probe(&tiny_ctx).await.is_err());
    let _ = build_pct_command(
        PveExecMode::SshPct,
        "n",
        1,
        &["ls".into()],
        Duration::from_secs(1),
    );
}

#[tokio::test]
async fn http_probe_error_and_edge_cases() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/html"))
        .respond_with(ResponseTemplate::new(200).set_body_string("App v4.2.1"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/no-ver"))
        .respond_with(ResponseTemplate::new(200).set_body_string("hello world"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/bad-json"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/json-num"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ver": 42,
            "obj": { "a": 1 }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("v1.0.0")
                .set_delay(Duration::from_millis(300)),
        )
        .mount(&server)
        .await;

    let ctx = ProbeContext::new(
        Duration::from_millis(100),
        PveExecMode::SshPct,
        no_proxy_client(),
    );

    let html = HttpProbe {
        url: format!("{}/html", server.uri()),
        regex: None,
        json_pointer: None,
    };
    assert_eq!(html.probe(&ctx).await.unwrap().version, "4.2.1");

    let no_ver = HttpProbe {
        url: format!("{}/no-ver", server.uri()),
        regex: None,
        json_pointer: None,
    };
    assert!(no_ver.probe(&ctx).await.is_err());

    let bad_json = HttpProbe {
        url: format!("{}/bad-json", server.uri()),
        regex: None,
        json_pointer: Some("/ver".into()),
    };
    assert!(bad_json.probe(&ctx).await.is_err());

    let ptr_num = HttpProbe {
        url: format!("{}/json-num", server.uri()),
        regex: None,
        json_pointer: Some("/ver".into()),
    };
    assert_eq!(ptr_num.probe(&ctx).await.unwrap().version, "42");

    let ptr_missing = HttpProbe {
        url: format!("{}/json-num", server.uri()),
        regex: None,
        json_pointer: Some("/missing".into()),
    };
    assert!(ptr_missing.probe(&ctx).await.is_err());

    let ptr_obj = HttpProbe {
        url: format!("{}/json-num", server.uri()),
        regex: None,
        json_pointer: Some("/obj".into()),
    };
    assert!(ptr_obj.probe(&ctx).await.is_err());

    let slow = HttpProbe {
        url: format!("{}/slow", server.uri()),
        regex: None,
        json_pointer: None,
    };
    assert!(slow.probe(&ctx).await.unwrap_err().contains("timed out"));
}

#[test]
fn compose_parse_and_scan_edge_cases() {
    assert!(parse_image_ref("   ").is_none());
    let docker_io = parse_image_ref("docker.io/redis:7.4").unwrap();
    assert_eq!(docker_io.registry, "registry-1.docker.io");
    assert_eq!(docker_io.repository, "library/redis");

    let local_reg = parse_image_ref("localhost:5000/svc:1.0.0").unwrap();
    assert_eq!(local_reg.registry, "localhost:5000");
    assert_eq!(local_reg.repository, "svc");

    let user_hub = parse_image_ref("myuser/myimg:canary").unwrap();
    assert_eq!(user_hub.registry, "registry-1.docker.io");
    assert_eq!(user_hub.repository, "myuser/myimg");
    assert!(user_hub.is_floating);

    let dir = tempdir().unwrap();
    assert!(scan_compose_files(&[dir.path().join("missing")]).is_err());

    let direct_file = dir.path().join("compose.yml");
    std::fs::write(&direct_file, "version: '3'\n").unwrap();
    assert!(scan_compose_files(std::slice::from_ref(&direct_file))
        .unwrap()
        .is_empty());

    std::fs::write(
        &direct_file,
        "services:\n  nobuild:\n    build: .\n  ok:\n    image: alpine:3.20\n",
    )
    .unwrap();
    let scanned = scan_compose_files(std::slice::from_ref(&direct_file)).unwrap();
    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0].service, "ok");

    std::fs::write(&direct_file, "services: [invalid").unwrap();
    assert!(scan_compose_files(&[direct_file]).is_err());
}

// ---------------------------------------------------------------------------
// Upstream: GitHub + OCI edge cases
// ---------------------------------------------------------------------------

#[tokio::test]
async fn upstream_github_and_oci_error_paths() {
    assert_eq!(
        TokenSource::CliOrRelwatchEnv.label(),
        "RELWATCH_GITHUB_TOKEN / --token"
    );
    assert_eq!(TokenSource::GithubTokenEnv.label(), "GITHUB_TOKEN");
    assert_eq!(TokenSource::GhTokenEnv.label(), "GH_TOKEN");
    assert_eq!(TokenSource::GhCli.label(), "gh auth token");
    assert!(resolve_github_token_with(None, None, None, || Some("  ".into())).is_none());

    assert!(parse_bearer_challenge("Basic realm=x").is_none());
    assert!(select_highest_version_tag(&["latest".into(), "a.sig".into()]).is_none());

    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/empty/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/notfound/releases/latest"))
        .respond_with(ResponseTemplate::new(404).set_body_string("Not Found"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/badjson/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/notifications"))
        .and(query_param("all", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "n1",
                "reason": "release",
                "subject": {
                    "title": "New release",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": format!("{}/repos/acme/c1/releases/1", server.uri())
                },
                "repository": { "full_name": "acme/c1" }
            },
            {
                "id": "n2",
                "reason": "release",
                "subject": {
                    "title": "Announcement",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/c2" }
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/c1/releases/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v5.0.0"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/c2/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v6.0.0"
        })))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/bad"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let gh = GitHubClient::with_base(
        server.uri(),
        no_proxy_client(),
        Some("tok".into()),
        Duration::from_secs(5),
    );

    assert!(gh
        .fetch_latest("acme/empty", UpstreamKind::Tag)
        .await
        .is_err());
    assert!(gh
        .fetch_latest("acme/notfound", UpstreamKind::Release)
        .await
        .is_err());
    assert!(gh
        .fetch_latest("acme/badjson", UpstreamKind::Release)
        .await
        .is_err());
    assert!(gh.fetch_latest("acme/x", UpstreamKind::Oci).await.is_err());

    let notifs = gh.fetch_release_notifications(true).await.unwrap();
    assert_eq!(notifs.len(), 2);
    assert_eq!(notifs[0].version, "v5.0.0");
    assert_eq!(notifs[1].version, "v6.0.0");
    assert!(gh.mark_notification_read("bad").await.is_err());

    // OCI error paths
    Mock::given(method("GET"))
        .and(path("/v2/nohdr/tags/list"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/badchal/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header("WWW-Authenticate", "Digest foo"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/notok/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!("Bearer realm=\"{}/tok500\"", server.uri()),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tok500"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/accesstoken/tags/list"))
        .and(header("Authorization", "Bearer alt-jwt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["1.0.0", "1.1.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/accesstoken/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!("Bearer realm=\"{}/tokalt\"", server.uri()),
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tokalt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "alt-jwt"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/notags/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": []
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/reg404/tags/list"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("reg.local", server.uri());

    assert!(oci.latest_tag("reg.local", "nohdr").await.is_err());
    assert!(oci.latest_tag("reg.local", "badchal").await.is_err());
    assert!(oci.latest_tag("reg.local", "notok").await.is_err());
    assert_eq!(
        oci.latest_tag("reg.local", "accesstoken")
            .await
            .unwrap()
            .version,
        "1.1.0"
    );
    assert!(oci.latest_tag("reg.local", "notags").await.is_err());
    assert!(oci.latest_tag("reg.local", "reg404").await.is_err());
}

// ---------------------------------------------------------------------------
// Commands: check, compose, notify, list, doctor, update, run_cli
// ---------------------------------------------------------------------------

#[tokio::test]
async fn commands_check_compose_notify_filters_and_errors() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/ver-2"))
        .respond_with(ResponseTemplate::new(200).set_body_string("v2.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ver-1"))
        .respond_with(ResponseTemplate::new(200).set_body_string("v1.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/up/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/broken/releases/latest"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/img/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["v2.0.0", "v2.1.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/cur/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["1.0.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/err/tags/list"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/notifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "t1",
                "reason": "release",
                "subject": { "title": "v2.0.0", "type": "Release", "url": null, "latest_comment_url": null },
                "repository": { "full_name": "acme/up" }
            }
        ])))
        .mount(&server)
        .await;

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5))
        .with_registry_override("ghcr.io", server.uri());

    let mut t_uptodate = sample_target("up-app", ProbeKind::Http, UpstreamKind::Release);
    t_uptodate.group = Some("grp-a".into());
    t_uptodate.repo = Some("acme/up".into());
    t_uptodate.probe_spec.url = Some(format!("{}/ver-2", server.uri()));
    t_uptodate.probe_spec.node = Some("pve01".into());

    let mut t_oci = sample_target("oci-app", ProbeKind::Http, UpstreamKind::Oci);
    t_oci.group = Some("grp-b".into());
    t_oci.repo = None;
    t_oci.image = Some("ghcr.io/acme/img:v2.0.0".into());
    t_oci.probe_spec.url = Some(format!("{}/ver-2", server.uri()));

    let mut t_up_err = sample_target("up-err", ProbeKind::Http, UpstreamKind::Release);
    t_up_err.group = Some("grp-b".into());
    t_up_err.repo = Some("acme/broken".into());
    t_up_err.probe_spec.url = Some(format!("{}/ver-1", server.uri()));

    let mut t_both_err = sample_target("both-err", ProbeKind::Http, UpstreamKind::Release);
    t_both_err.group = Some("grp-b".into());
    t_both_err.repo = Some("acme/broken".into());
    t_both_err.probe_spec.url = Some(format!("{}/404", server.uri()));

    // Filtered to up-app -> Ok even with --fail-on-outdated
    let mut out = Vec::new();
    execute_check(
        &[
            t_uptodate.clone(),
            t_oci.clone(),
            t_up_err.clone(),
            t_both_err.clone(),
        ],
        CheckOptions {
            targets: &["up-app".into()],
            group: Some("grp-a"),
            node: Some("pve01"),
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: true,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut out,
    )
    .await
    .unwrap();
    let json_up: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json_up[0]["status"], "up-to-date");
    assert_eq!(json_up[0]["notes"], "");

    // Check outdated-only + OCI + upstream-err + both-err
    out.clear();
    let res = execute_check(
        &[t_uptodate.clone(), t_oci, t_up_err, t_both_err],
        CheckOptions {
            targets: &[],
            group: Some("grp-b"),
            node: None,
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: true,
            fail_on_outdated: true,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut out,
    )
    .await;
    assert!(matches!(res, Err(RelwatchError::OutdatedFound)));
    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 3);

    // Notify: up-to-date + --outdated-only + --group filter
    out.clear();
    execute_notify(
        &[t_uptodate.clone()],
        NotifyOptions {
            all: false,
            group: Some("grp-a"),
            mark_read: false,
            mark_read_all: false,
            discover_local: false,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: true,
            fail_on_outdated: true,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out,
    )
    .await
    .unwrap();
    assert_eq!(String::from_utf8(out.clone()).unwrap().trim(), "[]");

    // Notify: probe error row
    let mut t_probe_err = t_uptodate.clone();
    t_probe_err.probe_spec.url = Some(format!("{}/missing-probe", server.uri()));
    out.clear();
    execute_notify(
        &[t_probe_err],
        NotifyOptions {
            all: false,
            group: None,
            mark_read: false,
            mark_read_all: false,
            discover_local: false,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out,
    )
    .await
    .unwrap();
    let n_rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(n_rows[0]["status"], "error");

    // Compose: pinned up-to-date, outdated, digest-pinned, error, --outdated-only
    let dir = tempdir().unwrap();
    let compose_file = dir.path().join("compose.yaml");
    std::fs::write(
        &compose_file,
        r#"
services:
  cur:
    image: ghcr.io/acme/cur:1.0.0
  old:
    image: ghcr.io/acme/img:v2.0.0
  dig_long:
    image: ghcr.io/acme/cur@sha256:0123456789abcdef0123456789abcdef
  dig_short:
    image: ghcr.io/acme/cur@sha256:short
  err:
    image: ghcr.io/acme/err:1.0.0
"#,
    )
    .unwrap();

    out.clear();
    let comp_res = execute_compose(
        ComposeOptions {
            paths: &[compose_file],
            ignore_floating: true,
            concurrency: 3,
            output: OutputFormat::Json,
            outdated_only: true,
            fail_on_outdated: true,
            fail_on_error: false,
            include_prereleases: false,
            ignore_images: &[],
            ignore_paths: &[],
        },
        &oci,
        &mut out,
    )
    .await;
    assert!(matches!(comp_res, Err(RelwatchError::OutdatedFound)));
    let c_rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(c_rows.as_array().unwrap().len(), 2);

    // List
    out.clear();
    execute_list(&[t_uptodate], None, OutputFormat::Plain, &mut out).unwrap();
    assert!(String::from_utf8(out).unwrap().contains("up-app"));
}

#[test]
fn doctor_update_and_run_cli_coverage() {
    let dir = tempdir().unwrap();
    let valid_cfg = dir.path().join("valid.toml");
    let invalid_cfg = dir.path().join("invalid.toml");
    std::fs::write(&valid_cfg, "[defaults]\noutput = 'json'\n").unwrap();
    std::fs::write(&invalid_cfg, "bad = [toml").unwrap();

    let cli_ok = Cli::try_parse_from([
        "relwatch",
        "--token",
        "super-secret-value-never-print",
        "--config",
        valid_cfg.to_str().unwrap(),
        "doctor",
    ])
    .unwrap();
    let mut out = Vec::new();
    execute_doctor(&cli_ok, OutputFormat::Json, &mut out).unwrap();
    let doc_text = String::from_utf8(out).unwrap();
    assert!(doc_text.contains("RELWATCH_GITHUB_TOKEN / --token"));
    assert!(!doc_text.contains("super-secret-value-never-print"));

    let cli_bad = Cli::try_parse_from([
        "relwatch",
        "--config",
        invalid_cfg.to_str().unwrap(),
        "doctor",
    ])
    .unwrap();
    let mut out_bad = Vec::new();
    execute_doctor(&cli_bad, OutputFormat::Plain, &mut out_bad).unwrap();
    assert!(String::from_utf8(out_bad).unwrap().contains("error"));

    // Update helpers
    assert_eq!(
        resolve_target("x86_64-unknown-linux-musl"),
        "x86_64-unknown-linux-musl"
    );
    assert_eq!(
        resolve_target("aarch64-unknown-linux-musl"),
        "aarch64-unknown-linux-musl"
    );
    assert_eq!(
        resolve_target("armv7-unknown-linux-musleabihf"),
        "armv7-unknown-linux-musleabihf"
    );
    assert_eq!(
        resolve_target("arm-unknown-linux-musleabi"),
        "arm-unknown-linux-musleabi"
    );
    assert_eq!(
        resolve_target("x86_64-pc-windows-msvc"),
        "x86_64-pc-windows-msvc"
    );
    assert_eq!(
        resolve_target("i686-pc-windows-msvc"),
        "i686-pc-windows-msvc"
    );
    assert_eq!(
        resolve_target("riscv64gc-unknown-linux-gnu"),
        "riscv64gc-unknown-linux-gnu"
    );
    assert_eq!(
        archive_extension_for_target("x86_64-unknown-linux-musl"),
        ".tar.gz"
    );
    assert_eq!(
        archive_extension_for_target("x86_64-pc-windows-msvc"),
        ".zip"
    );
    assert_eq!(normalize_version_tag("0.1.0"), "v0.1.0");
    assert_eq!(normalize_version_tag("V0.2.0"), "v0.2.0");
    assert!(is_newer_version("0.1.0", "0.2.0").unwrap());
    assert!(!is_newer_version("0.2.0", "0.2.0").unwrap());
    let no_match = select_release_asset(
        &[ReleaseAsset::new(
            "a.tar.gz",
            "https://example.com/a.tar.gz",
        )],
        "aarch64-apple-darwin",
    );
    assert!(no_match.is_none());

    if !std::io::stdin().is_terminal() {
        let mut upd_out = Vec::new();
        let err = run_self_update(
            SelfUpdateOptions {
                check: false,
                yes: false,
                version: None,
            },
            &mut upd_out,
        )
        .unwrap_err();
        assert!(err.to_string().contains("non-interactive"));
    }

    // run_cli dispatches
    for shell in [
        Shell::Bash,
        Shell::Zsh,
        Shell::Fish,
        Shell::PowerShell,
        Shell::Elvish,
    ] {
        let s = match shell {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::PowerShell => "powershell",
            Shell::Elvish => "elvish",
            _ => unreachable!(),
        };
        let c = Cli::try_parse_from(["relwatch", "completions", s]).unwrap();
        let mut buf = Vec::new();
        run_cli(c, &mut buf).unwrap();
        assert!(!buf.is_empty());
    }

    let mut man_buf = Vec::new();
    run_cli(
        Cli::try_parse_from(["relwatch", "man"]).unwrap(),
        &mut man_buf,
    )
    .unwrap();
    assert!(!man_buf.is_empty());

    let mut list_buf = Vec::new();
    run_cli(
        Cli::try_parse_from(["relwatch", "--config", valid_cfg.to_str().unwrap(), "list"]).unwrap(),
        &mut list_buf,
    )
    .unwrap();

    let mut check_buf = Vec::new();
    run_cli(
        Cli::try_parse_from(["relwatch", "--config", valid_cfg.to_str().unwrap(), "check"])
            .unwrap(),
        &mut check_buf,
    )
    .unwrap();

    let mut compose_buf = Vec::new();
    let comp_err = run_cli(
        Cli::try_parse_from([
            "relwatch",
            "--config",
            valid_cfg.to_str().unwrap(),
            "compose",
            dir.path().join("nope").to_str().unwrap(),
        ])
        .unwrap(),
        &mut compose_buf,
    )
    .unwrap_err();
    assert!(comp_err.to_string().contains("does not exist"));

    // Explicit Map::from unused check - none
    let _ = HashMap::<String, String>::new();
}
