use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use assert_cmd::prelude::*;
use predicates::prelude::*;
use tempfile::tempdir;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// Preflight guard for cross-compiled QEMU environments without `binfmt_misc`.
fn can_exec_binary() -> bool {
    static CAN_EXEC: OnceLock<bool> = OnceLock::new();
    *CAN_EXEC.get_or_init(|| {
        let bin = env!("CARGO_BIN_EXE_relwatch");
        matches!(
            Command::new(bin).arg("--version").output(),
            Ok(out) if out.status.success()
        )
    })
}

fn relwatch_cmd() -> Option<Command> {
    if !can_exec_binary() {
        return None;
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_relwatch"));
    cmd.env_remove("RELWATCH_CONFIG")
        .env_remove("RELWATCH_OUTPUT")
        .env_remove("RELWATCH_GITHUB_TOKEN")
        .env_remove("RELWATCH_CONCURRENCY")
        .env_remove("RELWATCH_TIMEOUT")
        .env_remove("GITHUB_TOKEN")
        .env("XDG_CONFIG_HOME", "/nonexistent-relwatch-test-xdg")
        .env("NO_COLOR", "1");
    Some(cmd)
}

#[test]
fn cli_help_and_version() {
    let Some(mut help_cmd) = relwatch_cmd() else {
        return;
    };
    help_cmd
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("check"))
        .stdout(predicate::str::contains("upgrade"))
        .stdout(predicate::str::contains("compose"))
        .stdout(predicate::str::contains("notify"))
        .stdout(predicate::str::contains("--fail-on-error"))
        .stdout(predicate::str::contains("Exit Codes:"));

    let Some(mut upg_help_cmd) = relwatch_cmd() else {
        return;
    };
    upg_help_cmd
        .args(["upgrade", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--dry-run"))
        .stdout(predicate::str::contains("--yes"))
        .stdout(predicate::str::contains("--group"))
        .stdout(predicate::str::contains("--node"));

    let Some(mut ver_cmd) = relwatch_cmd() else {
        return;
    };
    ver_cmd
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("relwatch"));
}

#[test]
fn cli_init_creates_and_respects_force() {
    let Some(mut cmd) = relwatch_cmd() else {
        return;
    };
    let dir = tempdir().unwrap();

    cmd.current_dir(dir.path())
        .arg("init")
        .assert()
        .success()
        .stdout(predicate::str::contains(".relwatch.toml"));

    assert!(dir.path().join(".relwatch.toml").exists());

    let Some(mut cmd2) = relwatch_cmd() else {
        return;
    };
    cmd2.current_dir(dir.path()).arg("init").assert().code(1);

    let Some(mut cmd3) = relwatch_cmd() else {
        return;
    };
    cmd3.current_dir(dir.path())
        .args(["init", "--force"])
        .assert()
        .success();
}

#[test]
fn cli_list_formats_and_group_filter() {
    let cfg = fixtures_dir().join("relwatch.toml");

    for (fmt, expected) in [
        ("table", "ripgrep"),
        ("json", "\"name\": \"ripgrep\""),
        ("markdown", "| NAME | GROUP |"),
        ("plain", "ripgrep\ttools\tlocal"),
    ] {
        let Some(mut cmd) = relwatch_cmd() else {
            return;
        };
        cmd.args(["--config", cfg.to_str().unwrap(), "--output", fmt, "list"])
            .assert()
            .success()
            .stdout(predicate::str::contains(expected));
    }

    let Some(mut filtered) = relwatch_cmd() else {
        return;
    };
    filtered
        .args([
            "--config",
            cfg.to_str().unwrap(),
            "--output",
            "json",
            "list",
            "--group",
            "apps",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("homepage"))
        .stdout(predicate::str::contains("ripgrep").not());
}

#[test]
fn cli_compose_detects_floating_and_respects_gitignore() {
    let compose_dir = fixtures_dir().join("compose");

    let Some(mut cmd) = relwatch_cmd() else {
        return;
    };
    cmd.args([
        "--timeout",
        "1",
        "--output",
        "json",
        "--fail-on-outdated",
        "compose",
        compose_dir.to_str().unwrap(),
    ])
    .assert()
    .code(2)
    .stdout(predicate::str::contains("\"floating\""))
    .stdout(predicate::str::contains("hidden").not());

    let Some(mut ignored_cmd) = relwatch_cmd() else {
        return;
    };
    ignored_cmd
        .args([
            "--timeout",
            "1",
            "--output",
            "json",
            "compose",
            compose_dir.to_str().unwrap(),
            "--ignore-floating",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"floating\"").not());
}

#[test]
fn cli_doctor_completions_and_man() {
    let cfg = fixtures_dir().join("relwatch.toml");

    let Some(mut doc) = relwatch_cmd() else {
        return;
    };
    doc.args([
        "--config",
        cfg.to_str().unwrap(),
        "--output",
        "json",
        "doctor",
    ])
    .assert()
    .success()
    .stdout(predicate::str::contains("github_token"))
    .stdout(predicate::str::contains("resolved_targets"));

    let Some(mut comp) = relwatch_cmd() else {
        return;
    };
    comp.args(["completions", "bash"])
        .assert()
        .success()
        .stdout(predicate::str::contains("relwatch"));

    let Some(mut man) = relwatch_cmd() else {
        return;
    };
    man.arg("man")
        .assert()
        .success()
        .stdout(predicate::str::contains(".TH relwatch"));
}

#[test]
fn cli_missing_config_exits_one_and_empty_check_exits_zero() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.toml");

    let Some(mut err_cmd) = relwatch_cmd() else {
        return;
    };
    err_cmd
        .args(["--config", missing.to_str().unwrap(), "list"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("error:"));

    let empty = dir.path().join("empty.toml");
    std::fs::write(&empty, "[defaults]\noutput = 'json'\n").unwrap();

    let Some(mut ok_cmd) = relwatch_cmd() else {
        return;
    };
    ok_cmd
        .args(["--config", empty.to_str().unwrap(), "check"])
        .assert()
        .success()
        .stdout(predicate::str::contains("[]"));
}
