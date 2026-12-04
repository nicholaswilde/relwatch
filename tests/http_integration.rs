use std::io::Cursor;
use std::time::Duration;

use relwatch::cli::OutputFormat;
use relwatch::commands::check::{execute_check, CheckOptions};
use relwatch::commands::compose::{execute_compose, ComposeOptions};
use relwatch::commands::notify::{execute_notify, execute_notify_with_io, NotifyOptions};
use relwatch::commands::upgrade::{execute_upgrade_with_io, UpgradeOptions};
use relwatch::config::{ProbeKind, ProbeSpec, PveExecMode, TargetConfig, UpstreamKind};
use relwatch::error::RelwatchError;
use relwatch::probe::http::HttpProbe;
use relwatch::probe::local::parse_uv_tool_entries;
use relwatch::probe::{Probe, ProbeContext};
use relwatch::upstream::github::GitHubClient;
use relwatch::upstream::oci::OciClient;
use relwatch::upstream::Upstream;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn no_proxy_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

fn http_target(name: &str, repo: &str, url: String, mode: UpstreamKind) -> TargetConfig {
    TargetConfig {
        name: name.to_string(),
        aliases: vec![],
        group: Some("apps".to_string()),
        repo: Some(repo.to_string()),
        image: None,
        upstream: mode,
        tag_prefix: None,
        probe_spec: ProbeSpec {
            probe: ProbeKind::Http,
            bin: None,
            args: None,
            host: None,
            user: None,
            node: None,
            vmid: None,
            hostname: None,
            cmd: None,
            url: Some(url),
            regex: Some(r"v?([0-9]+\.[0-9]+\.[0-9]+)".to_string()),
            json_pointer: None,
        },
        timeout_secs: None,
        upgrade_cmd: Some(format!("upgrade {name}")),
        fallback_probe: None,
    }
}

#[tokio::test]
async fn github_release_tag_commit_and_rate_limit() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/app/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.4.0",
            "html_url": "https://github.com/acme/app/releases/tag/v2.4.0"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/tagged/tags"))
        .and(query_param("per_page", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "name": "v1.9.1" }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/commits"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "sha": "unused",
            "default_branch": "main"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/commits/commits/main"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "sha": "abcdef1234567890abcdef1234567890abcdef12",
            "commit": { "committer": { "date": "2026-01-01T00:00:00Z" } }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/limited/releases/latest"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "1700000000"),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/throttled/releases/latest"))
        .respond_with(ResponseTemplate::new(429).insert_header("x-ratelimit-reset", "1700000100"))
        .mount(&server)
        .await;

    let gh = GitHubClient::with_base(
        server.uri(),
        no_proxy_client(),
        Some("test-token".into()),
        Duration::from_secs(5),
    );

    let rel = gh
        .fetch_latest("acme/app", UpstreamKind::Release)
        .await
        .unwrap();
    assert_eq!(rel.version, "v2.4.0");

    let tag = gh
        .fetch_latest("acme/tagged", UpstreamKind::Tag)
        .await
        .unwrap();
    assert_eq!(tag.version, "v1.9.1");

    let commit = gh
        .fetch_latest("acme/commits", UpstreamKind::Commit)
        .await
        .unwrap();
    assert_eq!(commit.version, "abcdef1234567890abcdef1234567890abcdef12");

    let rl_err = gh
        .fetch_latest("acme/limited", UpstreamKind::Release)
        .await
        .unwrap_err();
    assert!(rl_err.contains("rate limit exceeded"));

    let t_err = gh
        .fetch_latest("acme/throttled", UpstreamKind::Release)
        .await
        .unwrap_err();
    assert!(t_err.contains("rate limit exceeded"));
}

#[tokio::test]
async fn github_release_404_falls_back_to_highest_semver_tag() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/tagonly/releases/latest"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/tagonly/tags"))
        .and(query_param("per_page", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "name": "pr-999" },
            { "name": "v2.0.0-rc.1" },
            { "name": "v1.10.0" },
            { "name": "v1.2.0" },
            { "name": "cli-v3.2.0" },
            { "name": "cli-v3.1.0" }
        ])))
        .mount(&server)
        .await;

    let gh = GitHubClient::with_base(
        server.uri(),
        no_proxy_client(),
        Some("test-token".into()),
        Duration::from_secs(5),
    );

    let fallback = gh
        .fetch_latest("acme/tagonly", UpstreamKind::Release)
        .await
        .unwrap();
    assert_eq!(fallback.version, "cli-v3.2.0");

    let v_prefixed = gh
        .latest_release_filtered("acme/tagonly", Some("v"), false)
        .await
        .unwrap();
    assert_eq!(v_prefixed.version, "v1.10.0");

    let with_pre = gh
        .latest_tag_filtered("acme/tagonly", Some("v"), true)
        .await
        .unwrap();
    assert_eq!(with_pre.version, "v2.0.0-rc.1");
}

#[tokio::test]
async fn github_notifications_matching_fallback_and_mark_read() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/notifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "101",
                "reason": "release",
                "subject": {
                    "title": "Release 1.5.0",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "GetHomepage/Homepage" }
            },
            {
                "id": "102",
                "reason": "release",
                "subject": {
                    "title": "Security update available",
                    "type": "Release",
                    "url": format!("{}/repos/acme/fallback/releases/9", server.uri()),
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/fallback" }
            },
            {
                "id": "103",
                "reason": "mention",
                "subject": {
                    "title": "Issue discussion",
                    "type": "Issue",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "GetHomepage/Homepage" }
            }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/fallback/releases/9"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/101"))
        .respond_with(ResponseTemplate::new(205))
        .expect(0)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/homepage-version"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Homepage v1.4.0"))
        .mount(&server)
        .await;

    let client = no_proxy_client();
    let gh = GitHubClient::with_base(
        server.uri(),
        client.clone(),
        Some("tok".into()),
        Duration::from_secs(5),
    );
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client);

    let targets = vec![http_target(
        "homepage",
        "gethomepage/homepage",
        format!("{}/homepage-version", server.uri()),
        UpstreamKind::Release,
    )];

    let mut out = Vec::new();
    let res = execute_notify(
        &targets,
        NotifyOptions {
            all: false,
            group: None,
            mark_read: true,
            mark_read_all: false,
            discover_local: false,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: true,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out,
    )
    .await;

    assert!(matches!(res, Err(RelwatchError::OutdatedFound)));
    let json_text = String::from_utf8(out).unwrap();
    let rows: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["installed"], "1.4.0");
    assert_eq!(rows[0]["notified"], "1.5.0");
    assert_eq!(rows[0]["status"], "outdated");
    assert_eq!(rows[0]["upgrade_cmd"], "upgrade homepage");
}

#[tokio::test]
async fn oci_anonymous_and_bearer_challenge_lookup() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v2/acme/public/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "name": "acme/public",
            "tags": ["latest", "v1.0.0", "v1.12.0", "v1.2.0", "v1.12.0.sig"]
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/library/nginx/tags/list"))
        .and(header("Authorization", "Bearer oci-secret-jwt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "name": "library/nginx",
            "tags": ["1.27.3", "1.27.4", "latest"]
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/library/nginx/tags/list"))
        .respond_with(
            ResponseTemplate::new(401).insert_header(
                "WWW-Authenticate",
                format!(
                    "Bearer realm=\"{}/token\",service=\"registry.docker.io\",scope=\"repository:library/nginx:pull\"",
                    server.uri()
                ),
            ),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/token"))
        .and(query_param("service", "registry.docker.io"))
        .and(query_param("scope", "repository:library/nginx:pull"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "oci-secret-jwt"
        })))
        .mount(&server)
        .await;

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("ghcr.io", server.uri())
        .with_registry_override("registry-1.docker.io", server.uri());

    let ghcr_latest = oci.latest_tag("ghcr.io", "acme/public").await.unwrap();
    assert_eq!(ghcr_latest.version, "v1.12.0");

    let hub_latest = oci
        .latest_tag("registry-1.docker.io", "library/nginx")
        .await
        .unwrap();
    assert_eq!(hub_latest.version, "1.27.4");
}

#[tokio::test]
async fn http_probe_json_pointer_and_check_dedup_plus_fault_isolation() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/app1/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "meta": { "version": "1.0.0" }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/app2/version"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/shared/repo/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());

    let json_probe = HttpProbe {
        url: format!("{}/app1/version", server.uri()),
        regex: None,
        json_pointer: Some("/meta/version".to_string()),
    };
    let found = json_probe.probe(&ctx).await.unwrap();
    assert_eq!(found.version, "1.0.0");

    let mut t1 = http_target(
        "app-ok",
        "shared/repo",
        format!("{}/app1/version", server.uri()),
        UpstreamKind::Release,
    );
    t1.probe_spec.json_pointer = Some("/meta/version".to_string());
    t1.probe_spec.regex = None;

    let t2 = http_target(
        "app-err",
        "shared/repo",
        format!("{}/app2/version", server.uri()),
        UpstreamKind::Release,
    );

    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5));

    let mut out = Vec::new();
    let res = execute_check(
        &[t1, t2],
        CheckOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 4,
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
    .await;

    assert!(matches!(res, Err(RelwatchError::OutdatedFound)));
    let rows: serde_json::Value = serde_json::from_str(&String::from_utf8(out).unwrap()).unwrap();
    assert_eq!(rows[0]["name"], "app-ok");
    assert_eq!(rows[0]["status"], "outdated");
    assert_eq!(rows[1]["name"], "app-err");
    assert_eq!(rows[1]["status"], "error");
}

#[tokio::test]
async fn oci_link_pagination_page_cap_and_prerelease_filtering() {
    let server = MockServer::start().await;

    // 1. Multi-page Link pagination with ?n=1000 and bearer token reuse across pages.
    Mock::given(method("GET"))
        .and(path("/v2/activepieces/activepieces/tags/list"))
        .and(query_param("n", "1000"))
        .and(query_param("last", "0.30.0"))
        .and(header("Authorization", "Bearer ghcr-tok"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "name": "activepieces/activepieces",
            "tags": ["0.31.0", "0.71.2", "pr-638"]
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/activepieces/activepieces/tags/list"))
        .and(query_param("n", "1000"))
        .and(header("Authorization", "Bearer ghcr-tok"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "Link",
                    "</v2/activepieces/activepieces/tags/list?last=0.30.0&n=1000>; rel=\"next\"",
                )
                .set_body_json(serde_json::json!({
                    "name": "activepieces/activepieces",
                    "tags": ["0.1.0", "0.30.0"]
                })),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/activepieces/activepieces/tags/list"))
        .and(query_param("n", "1000"))
        .respond_with(
            ResponseTemplate::new(401).insert_header(
                "WWW-Authenticate",
                format!(
                    "Bearer realm=\"{}/token\",service=\"ghcr.io\",scope=\"repository:activepieces/activepieces:pull\"",
                    server.uri()
                ),
            ),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/token"))
        .and(query_param("service", "ghcr.io"))
        .and(query_param(
            "scope",
            "repository:activepieces/activepieces:pull",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "ghcr-tok"
        })))
        .expect(1)
        .mount(&server)
        .await;

    // 2. Max-page cap guard (3-page chain capped at 2 pages).
    Mock::given(method("GET"))
        .and(path("/v2/acme/capped/tags/list"))
        .and(query_param("page", "3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["9.9.9"]
        })))
        .expect(0)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/acme/capped/tags/list"))
        .and(query_param("page", "2"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Link", "</v2/acme/capped/tags/list?page=3>; rel=\"next\"")
                .set_body_json(serde_json::json!({
                    "tags": ["1.2.0"]
                })),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/acme/capped/tags/list"))
        .and(query_param("n", "1000"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Link", "</v2/acme/capped/tags/list?page=2>; rel=\"next\"")
                .set_body_json(serde_json::json!({
                    "tags": ["1.0.0"]
                })),
        )
        .mount(&server)
        .await;

    // 3. Pre-release filtering vs opt-in & compose auto-prerelease.
    Mock::given(method("GET"))
        .and(path("/v2/browserless/chromium/tags/list"))
        .and(query_param("n", "1000"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": [
                "v2.28.0",
                "v2.29.0-beta-7",
                "v2.29.0-rc.1",
                "0.7.6-nbxyz10",
                "latest"
            ]
        })))
        .mount(&server)
        .await;

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("ghcr.io", server.uri())
        .with_max_pages(2);

    let ap = oci
        .latest_tag("ghcr.io", "activepieces/activepieces")
        .await
        .unwrap();
    assert_eq!(ap.version, "0.71.2");

    let capped = oci.latest_tag("ghcr.io", "acme/capped").await.unwrap();
    assert_eq!(capped.version, "1.2.0");

    let stable = oci
        .latest_tag("ghcr.io", "browserless/chromium")
        .await
        .unwrap();
    assert_eq!(stable.version, "v2.28.0");

    let pre = oci
        .latest_tag_with_prereleases("ghcr.io", "browserless/chromium", true)
        .await
        .unwrap();
    assert_eq!(pre.version, "v2.29.0-rc.1");

    // Compose auto-opts into prereleases when current tag is a prerelease.
    let dir = tempfile::tempdir().unwrap();
    let compose_file = dir.path().join("compose.yaml");
    std::fs::write(
        &compose_file,
        "services:\n  chrome:\n    image: ghcr.io/browserless/chromium:v2.29.0-beta-5\n",
    )
    .unwrap();

    let mut out = Vec::new();
    execute_compose(
        ComposeOptions {
            paths: &[compose_file],
            ignore_floating: false,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
            ignore_images: &[],
            ignore_paths: &[],
        },
        &oci,
        &mut out,
    )
    .await
    .unwrap();

    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(rows[0]["upstream"], "v2.29.0-rc.1");
    assert_eq!(rows[0]["status"], "outdated");
}

#[tokio::test]
async fn notify_prefilters_deduplicates_paginates_and_marks_read_safely() {
    let server = MockServer::start().await;

    // Page 1 -> Link rel="next" to page 2
    Mock::given(method("GET"))
        .and(path("/notifications"))
        .and(query_param("per_page", "100"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "t-up",
                "reason": "release",
                "updated_at": "2026-01-03T00:00:00Z",
                "subject": {
                    "title": "v1.0.0",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/uptodate" }
            },
            {
                "id": "t-ahead",
                "reason": "release",
                "updated_at": "2026-01-03T00:00:00Z",
                "subject": {
                    "title": "v1.0.0",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/ahead" }
            },
            {
                "id": "t-matched-err",
                "reason": "release",
                "updated_at": "2026-01-03T00:00:00Z",
                "subject": {
                    "title": "Security bulletin",
                    "type": "Release",
                    "url": format!("{}/repos/acme/broken-rel/releases/1", server.uri()),
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/broken-rel" }
            }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/notifications"))
        .and(query_param("per_page", "100"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "Link",
                    format!(
                        "<{}/notifications?per_page=100&page=2>; rel=\"next\"",
                        server.uri()
                    ),
                )
                .set_body_json(serde_json::json!([
                    {
                        "id": "t-unmatched-fail",
                        "reason": "release",
                        "updated_at": "2026-01-01T00:00:00Z",
                        "subject": {
                            "title": "Announcement",
                            "type": "Release",
                            "url": format!("{}/repos/other/unmatched/releases/1", server.uri()),
                            "latest_comment_url": null
                        },
                        "repository": { "full_name": "other/unmatched" }
                    },
                    {
                        "id": "t-dedup-old",
                        "reason": "release",
                        "updated_at": "2026-01-01T00:00:00Z",
                        "subject": {
                            "title": "v1.4.0",
                            "type": "Release",
                            "url": null,
                            "latest_comment_url": null
                        },
                        "repository": { "full_name": "acme/dedup" }
                    },
                    {
                        "id": "t-dedup-new",
                        "reason": "release",
                        "updated_at": "2026-01-02T00:00:00Z",
                        "subject": {
                            "title": "v1.5.0",
                            "type": "Release",
                            "url": null,
                            "latest_comment_url": null
                        },
                        "repository": { "full_name": "acme/dedup" }
                    }
                ])),
        )
        .up_to_n_times(2)
        .mount(&server)
        .await;

    // Unmatched repo fallback MUST NEVER be called
    Mock::given(method("GET"))
        .and(path("/repos/other/unmatched/releases/1"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    // Matched repo fallback errors (500) must produce RowStatus::Error without aborting
    Mock::given(method("GET"))
        .and(path("/repos/acme/broken-rel/releases/1"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/broken-rel/releases/latest"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    // Probes: dedup target probed ONCE per run (2 runs total = 2)
    Mock::given(method("GET"))
        .and(path("/probe/dedup"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.4.0"))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe/uptodate"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe/ahead"))
        .respond_with(ResponseTemplate::new(200).set_body_string("2.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe/broken"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .expect(0)
        .mount(&server)
        .await;

    // Safe --mark-read: marks up-to-date and ahead (1 each), skips outdated and error in run 1.
    // Run 2 (--mark-read-all): marks ALL threads including outdated and error -> total 2 for up/ahead, 1 for outdated/err.
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/t-up"))
        .respond_with(ResponseTemplate::new(205))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/t-ahead"))
        .respond_with(ResponseTemplate::new(205))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/t-dedup-old"))
        .respond_with(ResponseTemplate::new(205))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/t-dedup-new"))
        .respond_with(ResponseTemplate::new(205))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/t-matched-err"))
        .respond_with(ResponseTemplate::new(205))
        .expect(1)
        .mount(&server)
        .await;

    let client = no_proxy_client();
    let gh = GitHubClient::with_base(
        server.uri(),
        client.clone(),
        Some("tok".into()),
        Duration::from_secs(5),
    );
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client);

    let targets = vec![
        http_target(
            "dedup-app",
            "acme/dedup",
            format!("{}/probe/dedup", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "up-app",
            "acme/uptodate",
            format!("{}/probe/uptodate", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "ahead-app",
            "acme/ahead",
            format!("{}/probe/ahead", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "broken-app",
            "acme/broken-rel",
            format!("{}/probe/broken", server.uri()),
            UpstreamKind::Release,
        ),
    ];

    // Run 1: safe --mark-read
    let mut out1 = Vec::new();
    execute_notify(
        &targets,
        NotifyOptions {
            all: false,
            group: None,
            mark_read: true,
            mark_read_all: false,
            discover_local: false,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out1,
    )
    .await
    .unwrap();

    let rows: serde_json::Value = serde_json::from_slice(&out1).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 4);
    assert_eq!(arr[0]["name"], "dedup-app");
    assert_eq!(arr[0]["notified"], "1.5.0");
    assert_eq!(arr[0]["status"], "outdated");
    assert_eq!(arr[1]["name"], "up-app");
    assert_eq!(arr[1]["status"], "up-to-date");
    assert_eq!(arr[2]["name"], "ahead-app");
    assert_eq!(arr[2]["status"], "ahead");
    assert_eq!(arr[3]["name"], "broken-app");
    assert_eq!(arr[3]["status"], "error");

    // Run 2: --mark-read-all marks outdated + error threads too
    let mut out2 = Vec::new();
    execute_notify(
        &targets,
        NotifyOptions {
            all: false,
            group: None,
            mark_read: false,
            mark_read_all: true,
            discover_local: false,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out2,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn fail_on_error_returns_exit_code_three_across_commands() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/ok-ver"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/err-ver"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/app/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/notifications"))
        .and(query_param("per_page", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "n1",
                "reason": "release",
                "subject": { "title": "v2.0.0", "type": "Release", "url": null, "latest_comment_url": null },
                "repository": { "full_name": "acme/app" }
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/err/tags/list"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5))
        .with_registry_override("ghcr.io", server.uri());

    let t_outdated = http_target(
        "app-outdated",
        "acme/app",
        format!("{}/ok-ver", server.uri()),
        UpstreamKind::Release,
    );
    let t_err = http_target(
        "app-err",
        "acme/app",
        format!("{}/err-ver", server.uri()),
        UpstreamKind::Release,
    );

    // Check: error takes precedence (exit 3) over outdated (exit 2) when both flags are enabled
    let mut out = Vec::new();
    let check_err = execute_check(
        &[t_outdated.clone(), t_err.clone()],
        CheckOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: true,
            fail_on_error: true,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut out,
    )
    .await
    .unwrap_err();
    assert!(matches!(check_err, RelwatchError::TargetErrorsFound));
    assert_eq!(check_err.exit_code(), 3);

    // Check: clean target succeeds even with fail_on_error: true
    out.clear();
    execute_check(
        std::slice::from_ref(&t_outdated),
        CheckOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: true,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut out,
    )
    .await
    .unwrap();

    // Notify: fail_on_error returns exit code 3
    out.clear();
    let notify_err = execute_notify(
        &[t_outdated, t_err],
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
            fail_on_outdated: true,
            fail_on_error: true,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out,
    )
    .await
    .unwrap_err();
    assert!(matches!(notify_err, RelwatchError::TargetErrorsFound));
    assert_eq!(notify_err.exit_code(), 3);

    // Compose: fail_on_error returns exit code 3
    let dir = tempfile::tempdir().unwrap();
    let compose_file = dir.path().join("compose.yaml");
    std::fs::write(
        &compose_file,
        "services:\n  broken:\n    image: ghcr.io/acme/err:1.0.0\n",
    )
    .unwrap();
    out.clear();
    let compose_err = execute_compose(
        ComposeOptions {
            paths: &[compose_file],
            ignore_floating: false,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: true,
            include_prereleases: false,
            ignore_images: &[],
            ignore_paths: &[],
        },
        &oci,
        &mut out,
    )
    .await
    .unwrap_err();
    assert!(matches!(compose_err, RelwatchError::TargetErrorsFound));
    assert_eq!(compose_err.exit_code(), 3);
}

#[tokio::test]
async fn check_matches_target_alias_and_renders_node_vmid_location() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/repos/pocket-id/pocket-id/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v0.42.0"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe/pocket"))
        .respond_with(ResponseTemplate::new(200).set_body_string("0.41.0"))
        .mount(&server)
        .await;

    let mut t = http_target(
        "pocket-id",
        "pocket-id/pocket-id",
        format!("{}/probe/pocket", server.uri()),
        UpstreamKind::Release,
    );
    t.aliases = vec!["pocketid".into()];
    t.probe_spec.node = Some("pve04".into());
    t.probe_spec.vmid = Some(133);

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5));

    let selector = vec!["pocketid".to_string()];
    let mut json_out = Vec::new();
    execute_check(
        std::slice::from_ref(&t),
        CheckOptions {
            targets: &selector,
            group: None,
            node: None,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut json_out,
    )
    .await
    .unwrap();

    let rows: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["name"], "pocket-id");
    assert_eq!(rows[0]["node"], "pve04");
    assert_eq!(rows[0]["vmid"], 133);

    let mut table_out = Vec::new();
    execute_check(
        std::slice::from_ref(&t),
        CheckOptions {
            targets: &selector,
            group: None,
            node: None,
            concurrency: 2,
            output: OutputFormat::Table,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut table_out,
    )
    .await
    .unwrap();
    let table_str = String::from_utf8(table_out).unwrap();
    assert!(table_str.contains("LOCATION"));
    assert!(table_str.contains("pve04/133"));
}

#[tokio::test]
async fn compose_auth_quay_fallback_compound_floating_flavors_and_ignores() {
    let server = MockServer::start().await;

    // 1. GHCR Bearer token endpoint receives Basic token:<ghp_test> = dG9rZW46Z2hwX3Rlc3Q=
    Mock::given(method("GET"))
        .and(path("/ghcr-token"))
        .and(header("Authorization", "Basic dG9rZW46Z2hwX3Rlc3Q="))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "ghcr-auth-jwt"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/logward-dev/app/tags/list"))
        .and(header("Authorization", "Bearer ghcr-auth-jwt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["v1.0.0", "v1.2.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/logward-dev/app/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!(
                "Bearer realm=\"{}/ghcr-token\",service=\"ghcr.io\",scope=\"repository:logward-dev/app:pull\"",
                server.uri()
            ),
        ))
        .mount(&server)
        .await;

    // 2. GHCR public fallback when token endpoint rejects credentials (401 -> retry anonymously)
    Mock::given(method("GET"))
        .and(path("/ghcr-public-token"))
        .and(header("Authorization", "Basic dG9rZW46Z2hwX3Rlc3Q="))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ghcr-public-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "anon-jwt"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/pub/tags/list"))
        .and(header("Authorization", "Bearer anon-jwt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["v2.0.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/pub/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!("Bearer realm=\"{}/ghcr-public-token\"", server.uri()),
        ))
        .mount(&server)
        .await;

    // 3. Private registry loaded from Docker config.json
    Mock::given(method("GET"))
        .and(path("/priv-token"))
        .and(header("Authorization", "Basic dXNlcjpwYXNz"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "priv-jwt"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/team/svc/tags/list"))
        .and(header("Authorization", "Bearer priv-jwt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["1.0.0", "1.4.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/team/svc/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!("Bearer realm=\"{}/priv-token\"", server.uri()),
        ))
        .mount(&server)
        .await;

    // 4. Quay v2 401 -> Quay v1 paginated API fallback
    Mock::given(method("GET"))
        .and(path("/v2/minio/mc/tags/list"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repository/minio/mc/tag/"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": [{ "name": "2024.10.1" }],
            "has_additional": true
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repository/minio/mc/tag/"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": [{ "name": "2025.01.5" }, { "name": "latest" }],
            "has_additional": false
        })))
        .mount(&server)
        .await;

    // 5. Flavor track matching & single registry fetch across two services sharing timescale/timescaledb
    Mock::given(method("GET"))
        .and(path("/v2/timescale/timescaledb/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": [
                "latest-pg16",
                "2.17.2-pg16",
                "2.18.0-pg16",
                "2.19.0-pg18-oss"
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let docker_cfg = dir.path().join("config.json");
    std::fs::write(
        &docker_cfg,
        r#"{"auths":{"registry.local":{"auth":"dXNlcjpwYXNz"}}}"#,
    )
    .unwrap();

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_github_token(Some("ghp_test".into()))
        .with_docker_config_path(&docker_cfg)
        .with_registry_override("ghcr.io", server.uri())
        .with_registry_override("registry.local", server.uri())
        .with_registry_override("quay.io", server.uri())
        .with_registry_override("registry-1.docker.io", server.uri());

    assert_eq!(
        oci.latest_tag("ghcr.io", "logward-dev/app")
            .await
            .unwrap()
            .version,
        "v1.2.0"
    );
    assert_eq!(
        oci.latest_tag("ghcr.io", "acme/pub").await.unwrap().version,
        "v2.0.0"
    );
    assert_eq!(
        oci.latest_tag("registry.local", "team/svc")
            .await
            .unwrap()
            .version,
        "1.4.0"
    );
    assert_eq!(
        oci.latest_tag("quay.io", "minio/mc").await.unwrap().version,
        "2025.01.5"
    );

    let main_compose = dir.path().join("compose.yaml");
    std::fs::write(
        &main_compose,
        r#"
services:
  db_pinned:
    image: timescale/timescaledb:2.17.2-pg16
  db_floating:
    image: timescale/timescaledb:latest-pg16
  local_ignored:
    image: fluent-bit-16k:latest
"#,
    )
    .unwrap();
    let ignored_dir = dir.path().join("ignored_stack");
    std::fs::create_dir(&ignored_dir).unwrap();
    std::fs::write(
        ignored_dir.join("compose.yaml"),
        "services:\n  skip:\n    image: quay.io/minio/mc:2024.10.1\n",
    )
    .unwrap();

    let mut out = Vec::new();
    execute_compose(
        ComposeOptions {
            paths: &[dir.path().to_path_buf()],
            ignore_floating: false,
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
            ignore_images: &["fluent-bit-16k:*".into()],
            ignore_paths: &["ignored_stack".into()],
        },
        &oci,
        &mut out,
    )
    .await
    .unwrap();

    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 2);

    let pinned = arr.iter().find(|r| r["service"] == "db_pinned").unwrap();
    assert_eq!(pinned["upstream"], "2.18.0-pg16");
    assert_eq!(pinned["status"], "outdated");

    let floating = arr.iter().find(|r| r["service"] == "db_floating").unwrap();
    assert_eq!(floating["upstream"], "2.18.0-pg16");
    assert_eq!(floating["status"], "floating");
}

#[cfg(unix)]
#[tokio::test]
async fn notify_discover_local_matches_path_uv_tools_and_infers_upgrade_cmd() {
    use relwatch::probe::local::parse_uv_tool_entries;
    use std::os::unix::fs::PermissionsExt;

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/notifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "n-brew",
                "reason": "release",
                "subject": { "title": "v2.0.0", "type": "Release" },
                "repository": { "full_name": "acme/mybrewtool" }
            },
            {
                "id": "n-cargo",
                "reason": "release",
                "subject": { "title": "v1.5.0", "type": "Release" },
                "repository": { "full_name": "acme/mycargotool" }
            },
            {
                "id": "n-uv",
                "reason": "release",
                "subject": { "title": "v0.9.5", "type": "Release" },
                "repository": { "full_name": "astral-sh/ruff" }
            },
            {
                "id": "n-apps",
                "reason": "release",
                "subject": { "title": "v3.1.0", "type": "Release" },
                "repository": { "full_name": "acme/webapp" }
            },
            {
                "id": "n-missing",
                "reason": "release",
                "subject": { "title": "v9.9.9", "type": "Release" },
                "repository": { "full_name": "acme/not-installed-anywhere" }
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe/webapp"))
        .respond_with(ResponseTemplate::new(200).set_body_string("3.0.0"))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let brew_bin = dir.path().join("linuxbrew/bin");
    let cargo_bin = dir.path().join(".cargo/bin");
    std::fs::create_dir_all(&brew_bin).unwrap();
    std::fs::create_dir_all(&cargo_bin).unwrap();

    let brew_exe = brew_bin.join("mybrewtool");
    std::fs::write(&brew_exe, "#!/bin/sh\necho mybrewtool 1.0.0\n").unwrap();
    std::fs::set_permissions(&brew_exe, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cargo_exe = cargo_bin.join("mycargotool");
    std::fs::write(&cargo_exe, "#!/bin/sh\necho mycargotool 1.5.0\n").unwrap();
    std::fs::set_permissions(&cargo_exe, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Even if `webapp` exists in PATH, it's already configured under group = "apps" with explicit upgrade_cmd.
    let shadow_webapp = brew_bin.join("webapp");
    std::fs::write(&shadow_webapp, "#!/bin/sh\necho webapp 0.0.1\n").unwrap();
    std::fs::set_permissions(&shadow_webapp, std::fs::Permissions::from_mode(0o755)).unwrap();

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone())
        .with_path_dirs(vec![brew_bin, cargo_bin])
        .with_uv_tools(parse_uv_tool_entries("ruff v0.9.0\n- ruff\n"));
    let gh = GitHubClient::with_base(
        server.uri(),
        client,
        Some("tok".into()),
        Duration::from_secs(5),
    );

    let configured_app = http_target(
        "webapp",
        "acme/webapp",
        format!("{}/probe/webapp", server.uri()),
        UpstreamKind::Release,
    );

    let mut json_out = Vec::new();
    execute_notify(
        std::slice::from_ref(&configured_app),
        NotifyOptions {
            all: false,
            group: None,
            mark_read: false,
            mark_read_all: false,
            discover_local: true,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut json_out,
    )
    .await
    .unwrap();

    let rows: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 4);

    let brew_row = arr.iter().find(|r| r["name"] == "mybrewtool").unwrap();
    assert_eq!(brew_row["installed"], "1.0.0");
    assert_eq!(brew_row["status"], "outdated");
    assert_eq!(brew_row["upgrade_cmd"], "brew upgrade mybrewtool");
    assert_eq!(brew_row["bin_path"], brew_exe.display().to_string());

    let cargo_row = arr.iter().find(|r| r["name"] == "mycargotool").unwrap();
    assert_eq!(cargo_row["installed"], "1.5.0");
    assert_eq!(cargo_row["status"], "up-to-date");
    assert_eq!(cargo_row["upgrade_cmd"], "cargo install mycargotool");
    assert_eq!(cargo_row["bin_path"], cargo_exe.display().to_string());

    let uv_row = arr.iter().find(|r| r["name"] == "ruff").unwrap();
    assert_eq!(uv_row["installed"], "0.9.0");
    assert_eq!(uv_row["status"], "outdated");
    assert_eq!(uv_row["upgrade_cmd"], "uv tool upgrade ruff");

    let app_row = arr.iter().find(|r| r["name"] == "webapp").unwrap();
    assert_eq!(app_row["installed"], "3.0.0");
    assert_eq!(app_row["upgrade_cmd"], "upgrade webapp");

    let mut table_out = Vec::new();
    execute_notify(
        std::slice::from_ref(&configured_app),
        NotifyOptions {
            all: false,
            group: None,
            mark_read: false,
            mark_read_all: false,
            discover_local: true,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 4,
            output: OutputFormat::Table,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut table_out,
    )
    .await
    .unwrap();
    let table_str = String::from_utf8(table_out).unwrap();
    assert!(table_str.contains("BIN_PATH"));
    assert!(table_str.contains(&brew_exe.display().to_string()));
}

#[tokio::test]
async fn check_commit_upstream_shortens_sha_in_text_formats_and_keeps_full_in_json() {
    let server = MockServer::start().await;
    let full_upstream_sha = "1234567890abcdef1234567890abcdef12345678";
    let full_installed_sha = "1234567890abcdef";
    let other_installed_sha = "deadbeef12345678";

    Mock::given(method("GET"))
        .and(path("/repos/acme/commitapp"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "default_branch": "main"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/commitapp/commits/main"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "sha": full_upstream_sha,
            "commit": { "committer": { "date": "2026-01-01T00:00:00Z" } }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/installed-match"))
        .respond_with(ResponseTemplate::new(200).set_body_string(full_installed_sha))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/installed-old"))
        .respond_with(ResponseTemplate::new(200).set_body_string(other_installed_sha))
        .mount(&server)
        .await;

    let mut t_match = http_target(
        "commit-match",
        "acme/commitapp",
        format!("{}/installed-match", server.uri()),
        UpstreamKind::Commit,
    );
    t_match.probe_spec.regex = Some(r"([0-9a-f]+)".to_string());

    let mut t_old = http_target(
        "commit-old",
        "acme/commitapp",
        format!("{}/installed-old", server.uri()),
        UpstreamKind::Commit,
    );
    t_old.probe_spec.regex = Some(r"([0-9a-f]+)".to_string());

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5));

    let targets = [t_match, t_old];
    for fmt in [
        OutputFormat::Table,
        OutputFormat::Markdown,
        OutputFormat::Plain,
    ] {
        let mut out = Vec::new();
        execute_check(
            &targets,
            CheckOptions {
                targets: &[],
                group: None,
                node: None,
                concurrency: 4,
                output: fmt,
                outdated_only: false,
                fail_on_outdated: false,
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
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1234567"), "format {fmt:?}: {text}");
        assert!(text.contains("deadbee"), "format {fmt:?}: {text}");
        assert!(!text.contains(full_upstream_sha), "format {fmt:?}: {text}");
        assert!(!text.contains(full_installed_sha), "format {fmt:?}: {text}");
        assert!(
            !text.contains(other_installed_sha),
            "format {fmt:?}: {text}"
        );
    }

    let mut json_out = Vec::new();
    execute_check(
        &targets,
        CheckOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut json_out,
    )
    .await
    .unwrap();
    let rows: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
    assert_eq!(rows[0]["name"], "commit-match");
    assert_eq!(rows[0]["installed"], full_installed_sha);
    assert_eq!(rows[0]["upstream"], full_upstream_sha);
    assert_eq!(rows[0]["status"], "up-to-date");
    assert_eq!(rows[1]["name"], "commit-old");
    assert_eq!(rows[1]["installed"], other_installed_sha);
    assert_eq!(rows[1]["upstream"], full_upstream_sha);
    assert_eq!(rows[1]["status"], "outdated");
}

#[tokio::test]
async fn upgrade_filters_dry_run_prompts_and_handles_missing_and_failing_cmds() {
    use std::io::Cursor;

    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/up-with-cmd/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/up-no-cmd/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/current/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v1.0.0"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/installed-1"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("upgraded.flag");

    let mut t_outdated_cmd = http_target(
        "app-cmd",
        "acme/up-with-cmd",
        format!("{}/installed-1", server.uri()),
        UpstreamKind::Release,
    );
    t_outdated_cmd.aliases = vec!["cmd-alias".to_string()];
    t_outdated_cmd.probe_spec.node = Some("pve04".to_string());
    #[cfg(unix)]
    {
        t_outdated_cmd.upgrade_cmd = Some(format!("touch '{}'", marker.display()));
    }
    #[cfg(windows)]
    {
        t_outdated_cmd.upgrade_cmd = Some(format!("type nul > \"{}\"", marker.display()));
    }

    let mut t_outdated_nocmd = http_target(
        "app-nocmd",
        "acme/up-no-cmd",
        format!("{}/installed-1", server.uri()),
        UpstreamKind::Release,
    );
    t_outdated_nocmd.group = Some("apps".to_string());
    t_outdated_nocmd.probe_spec.node = Some("pve04".to_string());
    t_outdated_nocmd.upgrade_cmd = None;

    let mut t_uptodate = http_target(
        "app-current",
        "acme/current",
        format!("{}/installed-1", server.uri()),
        UpstreamKind::Release,
    );
    t_uptodate.group = Some("other".to_string());
    t_uptodate.probe_spec.node = Some("pve05".to_string());
    t_uptodate.upgrade_cmd = Some("echo should-not-run".to_string());

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5));
    let targets = [t_outdated_cmd.clone(), t_outdated_nocmd, t_uptodate.clone()];

    // 1. All up-to-date when filtered to app-current
    let mut up_out = Vec::new();
    let mut empty_in = Cursor::new(Vec::<u8>::new());
    execute_upgrade_with_io(
        &targets,
        UpgradeOptions {
            targets: &["app-current".to_string()],
            group: None,
            node: None,
            concurrency: 4,
            dry_run: false,
            yes: true,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut up_out,
    )
    .await
    .unwrap();
    assert!(String::from_utf8(up_out)
        .unwrap()
        .contains("All checked targets are up to date."));

    // 2. --dry-run prints commands without executing and skips targets missing upgrade_cmd
    let mut dry_out = Vec::new();
    let mut empty_in = Cursor::new(Vec::<u8>::new());
    execute_upgrade_with_io(
        &targets,
        UpgradeOptions {
            targets: &[],
            group: Some("apps"),
            node: Some("pve04"),
            concurrency: 4,
            dry_run: true,
            yes: false,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut dry_out,
    )
    .await
    .unwrap();
    let dry_str = String::from_utf8(dry_out).unwrap();
    assert!(dry_str.contains("Skipping app-nocmd (1.0.0 -> v2.0.0): no upgrade_cmd configured"));
    assert!(dry_str.contains("[dry-run] app-cmd (1.0.0 -> v2.0.0):"));
    assert!(!marker.exists());

    // 3. Non-interactive without --yes errors before running any command
    let mut nonint_out = Vec::new();
    let mut empty_in = Cursor::new(Vec::<u8>::new());
    let err = execute_upgrade_with_io(
        &targets,
        UpgradeOptions {
            targets: &["cmd-alias".to_string()],
            group: None,
            node: None,
            concurrency: 4,
            dry_run: false,
            yes: false,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut nonint_out,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("non-interactive"));
    assert!(!marker.exists());

    // 4. Interactive decline ("n") skips execution
    let mut decline_out = Vec::new();
    let mut decline_in = Cursor::new(b"n\n".to_vec());
    execute_upgrade_with_io(
        &targets,
        UpgradeOptions {
            targets: &["cmd-alias".to_string()],
            group: None,
            node: None,
            concurrency: 4,
            dry_run: false,
            yes: false,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut decline_in,
        true,
        &mut decline_out,
    )
    .await
    .unwrap();
    let decline_str = String::from_utf8(decline_out).unwrap();
    assert!(decline_str.contains("Skipped app-cmd."));
    assert!(decline_str.contains("Upgraded 0, skipped 1, failed 0."));
    assert!(!marker.exists());

    // 5. Interactive confirm ("y") executes via alias selector
    let mut confirm_out = Vec::new();
    let mut confirm_in = Cursor::new(b"y\n".to_vec());
    execute_upgrade_with_io(
        &targets,
        UpgradeOptions {
            targets: &["cmd-alias".to_string()],
            group: None,
            node: None,
            concurrency: 4,
            dry_run: false,
            yes: false,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut confirm_in,
        true,
        &mut confirm_out,
    )
    .await
    .unwrap();
    let confirm_str = String::from_utf8(confirm_out).unwrap();
    assert!(confirm_str.contains("Upgraded app-cmd."));
    assert!(confirm_str.contains("Upgraded 1, skipped 0, failed 0."));
    assert!(marker.exists());

    // 6. --yes executes actionable target and skips missing upgrade_cmd
    std::fs::remove_file(&marker).unwrap();
    let mut yes_out = Vec::new();
    let mut empty_in = Cursor::new(Vec::<u8>::new());
    execute_upgrade_with_io(
        &targets,
        UpgradeOptions {
            targets: &[],
            group: Some("apps"),
            node: Some("pve04"),
            concurrency: 4,
            dry_run: false,
            yes: true,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut yes_out,
    )
    .await
    .unwrap();
    let yes_str = String::from_utf8(yes_out).unwrap();
    assert!(yes_str.contains("Skipping app-nocmd"));
    assert!(yes_str.contains("Upgraded 1, skipped 1, failed 0."));
    assert!(marker.exists());

    // 7. Failing upgrade_cmd returns an error (exit code 1)
    let mut t_fail = t_outdated_cmd;
    t_fail.upgrade_cmd = Some("exit 1".to_string());
    let mut fail_out = Vec::new();
    let mut empty_in = Cursor::new(Vec::<u8>::new());
    let fail_err = execute_upgrade_with_io(
        &[t_fail],
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 4,
            dry_run: false,
            yes: true,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut fail_out,
    )
    .await
    .unwrap_err();
    assert_eq!(fail_err.exit_code(), 1);
    let fail_str = String::from_utf8(fail_out).unwrap();
    assert!(fail_str.contains("Failed to upgrade app-cmd"));
    assert!(fail_str.contains("Upgraded 0, skipped 0, failed 1."));
}

#[tokio::test]
async fn oci_retries_429_and_5xx_caches_bearer_tokens_limits_concurrency_and_preserves_quay_v1_errors(
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use wiremock::{Request, Respond};

    struct SequenceResponder {
        calls: AtomicUsize,
        fail_until: usize,
        fail_status: u16,
        retry_after: Option<&'static str>,
        ok_body: serde_json::Value,
    }

    impl Respond for SequenceResponder {
        fn respond(&self, _req: &Request) -> ResponseTemplate {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n < self.fail_until {
                let mut tmpl = ResponseTemplate::new(self.fail_status);
                if let Some(ra) = self.retry_after {
                    tmpl = tmpl.insert_header("Retry-After", ra);
                }
                tmpl
            } else {
                ResponseTemplate::new(200).set_body_json(self.ok_body.clone())
            }
        }
    }

    struct ConcurrencyGateResponder {
        in_flight: AtomicUsize,
        max_seen: AtomicUsize,
        ok_body: serde_json::Value,
    }

    impl Respond for ConcurrencyGateResponder {
        fn respond(&self, _req: &Request) -> ResponseTemplate {
            let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_seen.fetch_max(cur, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(40));
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(self.ok_body.clone())
        }
    }

    let server = MockServer::start().await;

    // 1. Docker Hub 429 with Retry-After on token endpoint + 503 on tags endpoint + Docker Hub basic auth
    Mock::given(method("GET"))
        .and(path("/hub-token"))
        .and(header("Authorization", "Basic aHVidXNlcjpodWJ0b2s="))
        .respond_with(SequenceResponder {
            calls: AtomicUsize::new(0),
            fail_until: 1,
            fail_status: 429,
            retry_after: Some("0"),
            ok_body: serde_json::json!({ "token": "hub-jwt", "expires_in": 300 }),
        })
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/library/redis/tags/list"))
        .and(header("Authorization", "Bearer hub-jwt"))
        .respond_with(SequenceResponder {
            calls: AtomicUsize::new(0),
            fail_until: 1,
            fail_status: 503,
            retry_after: None,
            ok_body: serde_json::json!({ "tags": ["7.4.1", "7.4.2"] }),
        })
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/library/redis/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!(
                "Bearer realm=\"{}/hub-token\",service=\"registry.docker.io\",scope=\"repository:library/redis:pull\"",
                server.uri()
            ),
        ))
        .expect(1)
        .mount(&server)
        .await;

    // 2. Bearer token cached across repeated calls for the same (registry, scope)
    Mock::given(method("GET"))
        .and(path("/ghcr-cached-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "cached-ghcr-jwt",
            "expires_in": 300
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/cached/tags/list"))
        .and(header("Authorization", "Bearer cached-ghcr-jwt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["v1.0.0", "v1.1.0"]
        })))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/cached/tags/list"))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!(
                "Bearer realm=\"{}/ghcr-cached-token\",service=\"ghcr.io\",scope=\"repository:acme/cached:pull\"",
                server.uri()
            ),
        ))
        .expect(1)
        .mount(&server)
        .await;

    // 3. Quay v1 preserves actual v1 error instead of returning v2_err, and falls back anonymously if auth rejected
    Mock::given(method("GET"))
        .and(path("/v2/broken/repo/tags/list"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repository/broken/repo/tag/"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/pub/repo/tags/list"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repository/pub/repo/tag/"))
        .and(header("Authorization", "Basic cXVheXVzZXI6cXVheXBhc3M="))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repository/pub/repo/tag/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": [{ "name": "v2.0.0" }],
            "has_additional": false
        })))
        .mount(&server)
        .await;

    // 4. Per-registry concurrency cap (max 2 concurrent requests to same registry)
    let gate = Arc::new(ConcurrencyGateResponder {
        in_flight: AtomicUsize::new(0),
        max_seen: AtomicUsize::new(0),
        ok_body: serde_json::json!({ "tags": ["1.0.0"] }),
    });
    struct ArcRespond(Arc<ConcurrencyGateResponder>);
    impl Respond for ArcRespond {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            self.0.respond(req)
        }
    }
    for i in 0..5 {
        Mock::given(method("GET"))
            .and(path(format!("/v2/conc/svc{i}/tags/list")))
            .respond_with(ArcRespond(Arc::clone(&gate)))
            .mount(&server)
            .await;
    }

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_docker_hub_credentials(Some("hubuser"), Some("hubtok"))
        .with_registry_auth("quay.io", "cXVheXVzZXI6cXVheXBhc3M=")
        .with_per_registry_concurrency(2)
        .with_retry_policy(2, Duration::from_millis(10))
        .with_registry_override("registry-1.docker.io", server.uri())
        .with_registry_override("ghcr.io", server.uri())
        .with_registry_override("quay.io", server.uri())
        .with_registry_override("conc.example", server.uri());

    assert_eq!(
        oci.latest_tag("registry-1.docker.io", "library/redis")
            .await
            .unwrap()
            .version,
        "7.4.2"
    );

    // Second call to ghcr.io/acme/cached skips 401 + token endpoint via cached bearer token
    assert_eq!(
        oci.latest_tag("ghcr.io", "acme/cached")
            .await
            .unwrap()
            .version,
        "v1.1.0"
    );
    assert_eq!(
        oci.latest_tag("ghcr.io", "acme/cached")
            .await
            .unwrap()
            .version,
        "v1.1.0"
    );

    let quay_err = oci.fetch_tags("quay.io", "broken/repo").await.unwrap_err();
    assert!(
        quay_err.contains("Quay v1 fallback failed: Quay API HTTP 404"),
        "expected preserved Quay v1 error, got: {quay_err}"
    );
    assert_eq!(
        oci.latest_tag("quay.io", "pub/repo").await.unwrap().version,
        "v2.0.0"
    );

    let conc_futs = (0..5).map(|i| {
        let oci = &oci;
        async move {
            let repo = format!("conc/svc{i}");
            oci.fetch_tags("conc.example", &repo).await
        }
    });
    let conc_res = futures::future::join_all(conc_futs).await;
    assert!(conc_res.into_iter().all(|r| r.is_ok()));
    assert!(
        gate.max_seen.load(Ordering::SeqCst) <= 2,
        "expected <=2 concurrent requests, saw {}",
        gate.max_seen.load(Ordering::SeqCst)
    );
}

#[tokio::test]
async fn notify_prefers_release_api_tag_name_and_filters_prereleases() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/notifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "n-gitea",
                "reason": "release",
                "updated_at": "2026-01-01T00:00:00Z",
                "subject": {
                    "title": "Gitea 28.4.0 security notes",
                    "type": "Release",
                    "url": format!("{}/repos/go-gitea/gitea/releases/1", server.uri()),
                    "latest_comment_url": null
                },
                "repository": { "full_name": "go-gitea/gitea" }
            },
            {
                "id": "n-fallback-title",
                "reason": "release",
                "updated_at": "2026-01-02T00:00:00Z",
                "subject": {
                    "title": "Release v2.1.0",
                    "type": "Release",
                    "url": format!("{}/repos/acme/title-fb/releases/1", server.uri()),
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/title-fb" }
            },
            {
                "id": "n-prerelease-flag",
                "reason": "release",
                "updated_at": "2026-01-03T00:00:00Z",
                "subject": {
                    "title": "Release 1.3.1",
                    "type": "Release",
                    "url": format!("{}/repos/rtk-ai/rtk/releases/1", server.uri()),
                    "latest_comment_url": null
                },
                "repository": { "full_name": "rtk-ai/rtk" }
            },
            {
                "id": "n-nightly-title",
                "reason": "release",
                "updated_at": "2026-01-04T00:00:00Z",
                "subject": {
                    "title": "nightly",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "lycheeverse/lychee" }
            },
            {
                "id": "n-draft",
                "reason": "release",
                "updated_at": "2026-01-05T00:00:00Z",
                "subject": {
                    "title": "Draft 9.9.9",
                    "type": "Release",
                    "url": format!("{}/repos/acme/draft-app/releases/1", server.uri()),
                    "latest_comment_url": null
                },
                "repository": { "full_name": "acme/draft-app" }
            },
            {
                "id": "n-beta-title",
                "reason": "release",
                "updated_at": "2026-01-06T00:00:00Z",
                "subject": {
                    "title": "0.15.0-beta1",
                    "type": "Release",
                    "url": null,
                    "latest_comment_url": null
                },
                "repository": { "full_name": "tstack/lnav" }
            }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/go-gitea/gitea/releases/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v1.22.3",
            "prerelease": false,
            "draft": false
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/title-fb/releases/1"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/rtk-ai/rtk/releases/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "1.3.1-rc.709",
            "prerelease": true,
            "draft": false
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/draft-app/releases/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v9.9.9",
            "prerelease": false,
            "draft": true
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/ver-1220"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.22.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ver-200"))
        .respond_with(ResponseTemplate::new(200).set_body_string("2.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ver-130"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.3.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ver-0140"))
        .respond_with(ResponseTemplate::new(200).set_body_string("0.14.0"))
        .mount(&server)
        .await;

    let targets = vec![
        http_target(
            "gitea",
            "go-gitea/gitea",
            format!("{}/ver-1220", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "title-fb",
            "acme/title-fb",
            format!("{}/ver-200", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "rtk",
            "rtk-ai/rtk",
            format!("{}/ver-130", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "lychee",
            "lycheeverse/lychee",
            format!("{}/ver-130", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "draft-app",
            "acme/draft-app",
            format!("{}/ver-130", server.uri()),
            UpstreamKind::Release,
        ),
        http_target(
            "lnav",
            "tstack/lnav",
            format!("{}/ver-0140", server.uri()),
            UpstreamKind::Release,
        ),
    ];

    let client = no_proxy_client();
    let gh = GitHubClient::with_base(
        server.uri(),
        client.clone(),
        Some("tok".into()),
        Duration::from_secs(5),
    );
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client);

    // Default: excludes prereleases, nightly, and drafts; prefers subject.url tag_name over title
    let mut out_default = Vec::new();
    execute_notify(
        &targets,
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
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut out_default,
    )
    .await
    .unwrap();
    let default_rows: serde_json::Value =
        serde_json::from_str(&String::from_utf8(out_default).unwrap()).unwrap();
    let arr = default_rows.as_array().unwrap();
    assert_eq!(arr.len(), 2, "unexpected rows: {default_rows}");
    assert_eq!(arr[0]["name"], "gitea");
    assert_eq!(arr[0]["notified"], "v1.22.3");
    assert_eq!(arr[1]["name"], "title-fb");
    assert_eq!(arr[1]["notified"], "2.1.0");

    // --include-prereleases: includes prereleases & nightly, still excludes draft
    let mut out_pre = Vec::new();
    execute_notify(
        &targets,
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
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: true,
        },
        &ctx,
        &gh,
        &mut out_pre,
    )
    .await
    .unwrap();
    let pre_rows: serde_json::Value =
        serde_json::from_str(&String::from_utf8(out_pre).unwrap()).unwrap();
    let pre_arr = pre_rows.as_array().unwrap();
    let names: Vec<&str> = pre_arr
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"gitea"));
    assert!(names.contains(&"title-fb"));
    assert!(names.contains(&"rtk"));
    assert!(names.contains(&"lychee"));
    assert!(names.contains(&"lnav"));
    assert!(!names.contains(&"draft-app"));
}

#[tokio::test]
async fn compose_handles_partial_semver_tracks_and_prefix_flavored_oci_tags() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v2/library/postgres/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["16.4", "17.4", "19.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/library/redis/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["7.4.2-alpine", "8.12.0-alpine", "8.12.0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/tensorchord/pgvecto-rs/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["pg14-v0.2.0", "pg14-v0.3.0", "pg15-v0.4.0"]
        })))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let compose_file = dir.path().join("compose.yaml");
    std::fs::write(
        &compose_file,
        r#"
services:
  pg:
    image: postgres:17
  cache:
    image: redis:7-alpine
  cache_minor:
    image: redis:7.4-alpine
  vec:
    image: tensorchord/pgvecto-rs:pg14-v0.2.0@sha256:0123456789abcdef
"#,
    )
    .unwrap();

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("registry-1.docker.io", server.uri());

    let mut out = Vec::new();
    let res = execute_compose(
        ComposeOptions {
            paths: &[compose_file],
            ignore_floating: false,
            concurrency: 4,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: true,
            fail_on_error: true,
            include_prereleases: false,
            ignore_images: &[],
            ignore_paths: &[],
        },
        &oci,
        &mut out,
    )
    .await;
    assert!(matches!(res, Err(RelwatchError::OutdatedFound)));

    let rows: serde_json::Value = serde_json::from_str(&String::from_utf8(out).unwrap()).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 4);

    let find = |svc: &str| arr.iter().find(|r| r["service"] == svc).unwrap();
    assert_eq!(find("pg")["upstream"], "19.0");
    assert_eq!(find("pg")["status"], "outdated");

    assert_eq!(find("cache")["upstream"], "8.12.0-alpine");
    assert_eq!(find("cache")["status"], "outdated");

    assert_eq!(find("cache_minor")["upstream"], "8.12.0-alpine");
    assert_eq!(find("cache_minor")["status"], "outdated");

    assert_eq!(find("vec")["upstream"], "pg14-v0.3.0");
    assert_eq!(find("vec")["status"], "outdated");
}

#[tokio::test]
async fn upgrade_and_check_render_runtime_version_placeholders_and_reject_unsafe_tags() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/installed"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/tool/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.3.4",
            "html_url": "https://example.invalid/rel",
            "published_at": "2026-12-01T00:00:00Z"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/evil/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0-rc1;touch",
            "html_url": "https://example.invalid/evil",
            "published_at": "2026-12-01T00:00:00Z"
        })))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("upgraded.txt");
    let mut safe_target = http_target(
        "tool",
        "acme/tool",
        format!("{}/installed", server.uri()),
        UpstreamKind::Release,
    );
    #[cfg(unix)]
    {
        safe_target.upgrade_cmd = Some(format!(
            "printf '%s|%s|%s' {{installed}} {{version}} {{tag}} > \"{}\"",
            marker.display()
        ));
    }
    #[cfg(windows)]
    {
        safe_target.upgrade_cmd = Some(format!(
            "echo {{installed}}-{{version}}-{{tag}}> \"{}\"",
            marker.display()
        ));
    }

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5));

    // check renders runtime placeholders in JSON notes
    let mut check_out = Vec::new();
    execute_check(
        std::slice::from_ref(&safe_target),
        CheckOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut check_out,
    )
    .await
    .unwrap();
    let check_json: serde_json::Value = serde_json::from_slice(&check_out).unwrap();
    let notes = check_json[0]["notes"].as_str().unwrap();
    assert!(notes.contains("1.0.0") && notes.contains("2.3.4") && notes.contains("v2.3.4"));
    assert!(!notes.contains("{version}"));

    // upgrade --dry-run and upgrade -y substitute runtime placeholders
    let mut dry_out = Vec::new();
    let mut empty_in = Cursor::new(Vec::<u8>::new());
    execute_upgrade_with_io(
        std::slice::from_ref(&safe_target),
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: true,
            yes: false,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut dry_out,
    )
    .await
    .unwrap();
    let dry_text = String::from_utf8(dry_out).unwrap();
    assert!(dry_text.contains("[dry-run] tool (1.0.0 -> v2.3.4):"));
    assert!(dry_text.contains("2.3.4") && !dry_text.contains("{version}"));
    assert!(!marker.exists());

    let mut run_out = Vec::new();
    execute_upgrade_with_io(
        std::slice::from_ref(&safe_target),
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: false,
            yes: true,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut run_out,
    )
    .await
    .unwrap();
    let written = std::fs::read_to_string(&marker).unwrap();
    assert!(written.contains("1.0.0") && written.contains("2.3.4") && written.contains("v2.3.4"));

    // Unsafe upstream tag is blocked before shell execution
    let mut evil_target = http_target(
        "evil",
        "acme/evil",
        format!("{}/installed", server.uri()),
        UpstreamKind::Release,
    );
    evil_target.upgrade_cmd = Some("echo {tag}".to_string());
    let mut evil_out = Vec::new();
    let err = execute_upgrade_with_io(
        &[evil_target],
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: false,
            yes: true,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut evil_out,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("failed"));
    assert!(String::from_utf8(evil_out)
        .unwrap()
        .contains("Failed to prepare upgrade command for evil"));
}

#[tokio::test]
async fn upgrade_verify_reprobes_and_reports_success_mismatch_and_probe_error() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/ok/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0",
            "html_url": "https://example.invalid/ok",
            "published_at": "2026-12-01T00:00:00Z"
        })))
        .mount(&server)
        .await;
    // Initial probe -> 1.0.0, re-probe -> 2.0.0
    Mock::given(method("GET"))
        .and(path("/probe-ok"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe-ok"))
        .respond_with(ResponseTemplate::new(200).set_body_string("2.0.0"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/stale/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0",
            "html_url": "https://example.invalid/stale",
            "published_at": "2026-12-01T00:00:00Z"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe-stale"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/acme/err/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v2.0.0",
            "html_url": "https://example.invalid/err",
            "published_at": "2026-12-01T00:00:00Z"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe-err"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe-err"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let mut t_ok = http_target(
        "ok",
        "acme/ok",
        format!("{}/probe-ok", server.uri()),
        UpstreamKind::Release,
    );
    t_ok.upgrade_cmd = Some("echo ok".to_string());

    let mut t_stale = http_target(
        "stale",
        "acme/stale",
        format!("{}/probe-stale", server.uri()),
        UpstreamKind::Release,
    );
    t_stale.upgrade_cmd = Some("echo noop".to_string());

    let mut t_err = http_target(
        "err",
        "acme/err",
        format!("{}/probe-err", server.uri()),
        UpstreamKind::Release,
    );
    t_err.upgrade_cmd = Some("echo broken".to_string());

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(server.uri(), client.clone(), None, Duration::from_secs(5));
    let oci = OciClient::new(client, Duration::from_secs(5));

    let mut empty_in = Cursor::new(Vec::<u8>::new());
    let mut ok_out = Vec::new();
    execute_upgrade_with_io(
        &[t_ok],
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: false,
            yes: true,
            verify: true,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut ok_out,
    )
    .await
    .unwrap();
    let ok_text = String::from_utf8(ok_out).unwrap();
    assert!(ok_text.contains("Verified ok (1.0.0 -> 2.0.0)."));
    assert!(ok_text.contains("Upgraded 1, skipped 0, failed 0."));

    let mut stale_out = Vec::new();
    let stale_res = execute_upgrade_with_io(
        &[t_stale],
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: false,
            yes: true,
            verify: true,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut stale_out,
    )
    .await;
    assert!(stale_res.is_err());
    let stale_text = String::from_utf8(stale_out).unwrap();
    assert!(stale_text.contains("Verification failed for stale: installed 1.0.0, expected v2.0.0."));

    let mut err_out = Vec::new();
    let err_res = execute_upgrade_with_io(
        &[t_err],
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: false,
            yes: true,
            verify: true,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut err_out,
    )
    .await;
    assert!(err_res.is_err());
    assert!(String::from_utf8(err_out)
        .unwrap()
        .contains("Verification failed for err: re-probe error:"));
}

#[tokio::test]
async fn upgrade_infers_local_cmd_and_notify_upgrade_marks_read_only_on_success() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/notifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "n-pass",
                "reason": "release",
                "subject": { "title": "v2.0.0", "type": "Release" },
                "repository": { "full_name": "acme/pass-app" }
            },
            {
                "id": "n-fail",
                "reason": "release",
                "subject": { "title": "v2.0.0", "type": "Release" },
                "repository": { "full_name": "acme/fail-app" }
            },
            {
                "id": "n-uv",
                "reason": "release",
                "subject": { "title": "v0.10.0", "type": "Release" },
                "repository": { "full_name": "astral-sh/ruff" }
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/astral-sh/ruff/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v0.10.0",
            "html_url": "https://example.invalid/ruff",
            "published_at": "2026-12-01T00:00:00Z"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe-1"))
        .respond_with(ResponseTemplate::new(200).set_body_string("1.0.0"))
        .mount(&server)
        .await;

    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/n-pass"))
        .respond_with(ResponseTemplate::new(205))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/n-fail"))
        .respond_with(ResponseTemplate::new(205))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/notifications/threads/n-uv"))
        .respond_with(ResponseTemplate::new(205))
        .expect(0)
        .mount(&server)
        .await;

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone())
        .with_path_dirs(vec![])
        .with_uv_tools(parse_uv_tool_entries("ruff v0.9.0\n- ruff\n"));
    let gh = GitHubClient::with_base(
        server.uri(),
        client.clone(),
        Some("tok".into()),
        Duration::from_secs(5),
    );
    let oci = OciClient::new(client, Duration::from_secs(5));

    // 1. relwatch upgrade --dry-run infers `uv tool upgrade ruff` for probe = "local" without upgrade_cmd
    let local_ruff = TargetConfig {
        name: "ruff".to_string(),
        aliases: vec![],
        group: Some("tools".to_string()),
        repo: Some("astral-sh/ruff".to_string()),
        image: None,
        upstream: UpstreamKind::Release,
        tag_prefix: None,
        probe_spec: ProbeSpec {
            probe: ProbeKind::Local,
            bin: Some("ruff".to_string()),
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
        },
        timeout_secs: None,
        upgrade_cmd: None,
        fallback_probe: None,
    };

    let mut empty_in = Cursor::new(Vec::<u8>::new());
    let mut upg_dry_out = Vec::new();
    execute_upgrade_with_io(
        std::slice::from_ref(&local_ruff),
        UpgradeOptions {
            targets: &[],
            group: None,
            node: None,
            concurrency: 2,
            dry_run: true,
            yes: false,
            verify: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &oci,
        &mut empty_in,
        false,
        &mut upg_dry_out,
    )
    .await
    .unwrap();
    let upg_dry_text = String::from_utf8(upg_dry_out).unwrap();
    assert!(upg_dry_text.contains("[dry-run] ruff (0.9.0 -> v0.10.0): uv tool upgrade ruff"));

    // 2. notify --discover-local --upgrade --dry-run --mark-read previews without marking read
    let mut notify_dry_out = Vec::new();
    execute_notify_with_io(
        &[],
        NotifyOptions {
            all: false,
            group: None,
            mark_read: true,
            mark_read_all: false,
            discover_local: true,
            upgrade: true,
            dry_run: true,
            yes: false,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 2,
            output: OutputFormat::Table,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut empty_in,
        false,
        &mut notify_dry_out,
    )
    .await
    .unwrap();
    let notify_dry_text = String::from_utf8(notify_dry_out).unwrap();
    assert!(notify_dry_text.contains("[dry-run] ruff (0.9.0 -> 0.10.0): uv tool upgrade ruff"));

    // 3. notify --upgrade -y --mark-read marks read ONLY on upgrade success
    let dir = tempfile::tempdir().unwrap();
    let flag = dir.path().join("pass.flag");
    let mut pass_target = http_target(
        "pass-app",
        "acme/pass-app",
        format!("{}/probe-1", server.uri()),
        UpstreamKind::Release,
    );
    #[cfg(unix)]
    {
        pass_target.upgrade_cmd = Some(format!("touch \"{}\"", flag.display()));
    }
    #[cfg(windows)]
    {
        pass_target.upgrade_cmd = Some(format!("type nul > \"{}\"", flag.display()));
    }

    let mut fail_target = http_target(
        "fail-app",
        "acme/fail-app",
        format!("{}/probe-1", server.uri()),
        UpstreamKind::Release,
    );
    fail_target.upgrade_cmd = Some("exit 1".to_string());

    let mut notify_run_out = Vec::new();
    let run_res = execute_notify_with_io(
        &[pass_target, fail_target],
        NotifyOptions {
            all: false,
            group: None,
            mark_read: true,
            mark_read_all: false,
            discover_local: false,
            upgrade: true,
            dry_run: false,
            yes: true,
            compose_scan_paths: &[],
            compose_ignore_images: &[],
            compose_ignore_paths: &[],
            concurrency: 2,
            output: OutputFormat::Table,
            outdated_only: false,
            fail_on_outdated: false,
            fail_on_error: false,
            include_prereleases: false,
        },
        &ctx,
        &gh,
        &mut empty_in,
        false,
        &mut notify_run_out,
    )
    .await;
    assert!(run_res.is_err());
    assert!(flag.exists());
    let notify_run_text = String::from_utf8(notify_run_out).unwrap();
    assert!(notify_run_text.contains("Upgraded pass-app."));
    assert!(notify_run_text.contains("Failed to upgrade fail-app:"));
    assert!(notify_run_text.contains("Upgraded 1, skipped 0, failed 1."));
}

#[tokio::test]
async fn compose_dotenv_interpolation_and_skip_local_build_in_execute_compose() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/api/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tags": ["1.2.3", "1.3.0"]
        })))
        .mount(&server)
        .await;
    // Ensure no lookup is issued for local build service
    Mock::given(method("GET"))
        .and(path("/v2/library/my-local-svc/tags/list"))
        .respond_with(ResponseTemplate::new(401))
        .expect(0)
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".env"), "API_TAG=1.2.3\n").unwrap();
    std::fs::write(
        dir.path().join("compose.yaml"),
        r#"
services:
  api:
    image: acme/api:${API_TAG:-1.0.0}
  local_only:
    build: .
    image: my-local-svc:latest
"#,
    )
    .unwrap();

    let oci = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("registry-1.docker.io", server.uri());

    let mut out = Vec::new();
    let res = execute_compose(
        ComposeOptions {
            paths: &[dir.path().to_path_buf()],
            ignore_floating: false,
            concurrency: 2,
            output: OutputFormat::Json,
            outdated_only: false,
            fail_on_outdated: true,
            fail_on_error: true,
            include_prereleases: false,
            ignore_images: &[],
            ignore_paths: &[],
        },
        &oci,
        &mut out,
    )
    .await;
    assert!(matches!(res, Err(RelwatchError::OutdatedFound)));
    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["service"], "api");
    assert_eq!(arr[0]["current"], "1.2.3");
    assert_eq!(arr[0]["upstream"], "1.3.0");
    assert_eq!(arr[0]["status"], "outdated");
}

#[tokio::test]
async fn notify_auto_maps_compose_ghcr_images_without_duplicating_targets() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/notifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "n-hp",
                "reason": "release",
                "subject": { "title": "v1.2.0", "type": "Release" },
                "repository": { "full_name": "gethomepage/homepage" }
            },
            {
                "id": "n-alp",
                "reason": "release",
                "subject": { "title": "v1.2.0", "type": "Release" },
                "repository": { "full_name": "acme/web" }
            },
            {
                "id": "n-dup",
                "reason": "release",
                "subject": { "title": "v2.0.0", "type": "Release" },
                "repository": { "full_name": "acme/dup" }
            },
            {
                "id": "n-cfg",
                "reason": "release",
                "subject": { "title": "v3.0.0", "type": "Release" },
                "repository": { "full_name": "acme/explicit" }
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/probe-explicit"))
        .respond_with(ResponseTemplate::new(200).set_body_string("2.5.0"))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let stack_a = dir.path().join("stack-a");
    let stack_b = dir.path().join("stack-b");
    std::fs::create_dir_all(&stack_a).unwrap();
    std::fs::create_dir_all(&stack_b).unwrap();
    std::fs::write(
        stack_a.join("compose.yaml"),
        r#"
services:
  homepage:
    image: ghcr.io/gethomepage/homepage:v1.1.0
  web:
    image: ghcr.io/acme/web:1.2.0-alpine
  app:
    image: ghcr.io/acme/dup:1.0.0
  explicit_svc:
    image: ghcr.io/acme/explicit:2.0.0
  ignored_svc:
    image: ghcr.io/acme/ignored:1.0.0
"#,
    )
    .unwrap();
    std::fs::write(
        stack_b.join("compose.yaml"),
        r#"
services:
  app:
    image: ghcr.io/acme/dup:latest
"#,
    )
    .unwrap();

    let explicit_target = http_target(
        "explicit-target",
        "acme/explicit",
        format!("{}/probe-explicit", server.uri()),
        UpstreamKind::Release,
    );

    let client = no_proxy_client();
    let ctx = ProbeContext::new(Duration::from_secs(5), PveExecMode::SshPct, client.clone());
    let gh = GitHubClient::with_base(
        server.uri(),
        client,
        Some("tok".into()),
        Duration::from_secs(5),
    );

    let mut out = Vec::new();
    execute_notify(
        &[explicit_target],
        NotifyOptions {
            all: false,
            group: None,
            mark_read: false,
            mark_read_all: false,
            discover_local: false,
            upgrade: false,
            dry_run: false,
            yes: false,
            compose_scan_paths: &[dir.path().to_path_buf()],
            compose_ignore_images: &["ghcr.io/acme/ignored:*".to_string()],
            compose_ignore_paths: &[],
            concurrency: 4,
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

    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 5, "unexpected rows: {rows}");

    let find = |name: &str| arr.iter().find(|r| r["name"] == name).unwrap();
    assert_eq!(find("homepage")["installed"], "v1.1.0");
    assert_eq!(find("homepage")["notified"], "1.2.0");
    assert_eq!(find("homepage")["status"], "outdated");

    assert_eq!(find("web")["installed"], "1.2.0-alpine");
    assert_eq!(find("web")["notified"], "1.2.0");
    assert_eq!(find("web")["status"], "up-to-date");

    assert_eq!(find("stack-a/app")["status"], "outdated");
    assert_eq!(find("stack-b/app")["status"], "floating");

    // Configured [[targets]] entry takes precedence without duplicate compose row
    assert_eq!(find("explicit-target")["installed"], "2.5.0");
    assert!(arr.iter().all(|r| r["name"] != "explicit_svc"));
    assert!(arr.iter().all(|r| r["name"] != "ignored_svc"));
}

#[tokio::test]
async fn github_disk_cache_serves_within_ttl_and_revalidates_with_etag() {
    use relwatch::upstream::DiskCache;
    use std::time::Duration;

    let server = MockServer::start().await;
    let cache_dir = tempfile::tempdir().unwrap();

    Mock::given(method("GET"))
        .and(path("/repos/acme/cached/releases/latest"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("ETag", "\"gh-v1\"")
                .set_body_json(serde_json::json!({
                    "tag_name": "v1.0.0",
                    "html_url": "https://github.com/acme/cached/releases/tag/v1.0.0",
                    "published_at": "2026-01-01T00:00:00Z"
                })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let cache = DiskCache::new(cache_dir.path().to_path_buf(), Duration::from_secs(300));
    let c1 = GitHubClient::with_base(
        server.uri(),
        no_proxy_client(),
        None,
        Duration::from_secs(5),
    )
    .with_disk_cache(cache.clone());
    let first = c1.latest_release("acme/cached").await.unwrap();
    assert_eq!(first.version, "v1.0.0");

    // Second run within TTL hits disk cache with zero network requests (mock expect(1) holds)
    let c2 = GitHubClient::with_base(
        server.uri(),
        no_proxy_client(),
        None,
        Duration::from_secs(5),
    )
    .with_disk_cache(cache);
    let second = c2.latest_release("acme/cached").await.unwrap();
    assert_eq!(second.version, "v1.0.0");

    // Verify 304 Not Modified revalidation and 200 update after expiration
    let server2 = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/etag/releases/latest"))
        .and(wiremock::matchers::header("If-None-Match", "\"gh-v1\""))
        .respond_with(ResponseTemplate::new(304).insert_header("ETag", "\"gh-v1\""))
        .expect(1)
        .mount(&server2)
        .await;

    let url = format!("{}/repos/acme/etag/releases/latest", server2.uri());
    let stale_key = format!("anon|{url}");
    let short_cache = DiskCache::new(cache_dir.path().to_path_buf(), Duration::from_secs(60));
    let entry_path = short_cache.entry_path("github", &stale_key);
    std::fs::write(
        &entry_path,
        serde_json::json!({
            "stored_at_secs": 1,
            "status": 200,
            "etag": "\"gh-v1\"",
            "body": r#"{"tag_name":"v2.0.0","html_url":null,"published_at":null}"#
        })
        .to_string(),
    )
    .unwrap();

    let c3 = GitHubClient::with_base(
        server2.uri(),
        no_proxy_client(),
        None,
        Duration::from_secs(5),
    )
    .with_disk_cache(short_cache.clone());
    let revalidated = c3.latest_release("acme/etag").await.unwrap();
    assert_eq!(revalidated.version, "v2.0.0");

    // Subsequent call within refreshed TTL uses touched cache entry without hitting server2
    let c4 = GitHubClient::with_base(
        server2.uri(),
        no_proxy_client(),
        None,
        Duration::from_secs(5),
    )
    .with_disk_cache(short_cache);
    let touched = c4.latest_release("acme/etag").await.unwrap();
    assert_eq!(touched.version, "v2.0.0");

    // Disabled cache (--no-cache equivalent) hits network every time
    let server3 = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/nocache/releases/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v3.0.0",
            "html_url": null,
            "published_at": null
        })))
        .expect(2)
        .mount(&server3)
        .await;
    let c_no_cache = GitHubClient::with_base(
        server3.uri(),
        no_proxy_client(),
        None,
        Duration::from_secs(5),
    );
    assert_eq!(
        c_no_cache
            .latest_release("acme/nocache")
            .await
            .unwrap()
            .version,
        "v3.0.0"
    );
    assert_eq!(
        c_no_cache
            .latest_release("acme/nocache")
            .await
            .unwrap()
            .version,
        "v3.0.0"
    );
}

#[tokio::test]
async fn oci_disk_cache_serves_within_ttl_and_revalidates_with_etag() {
    use relwatch::upstream::DiskCache;
    use std::time::Duration;

    let server = MockServer::start().await;
    let cache_dir = tempfile::tempdir().unwrap();

    Mock::given(method("GET"))
        .and(path("/v2/acme/app/tags/list"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("ETag", "\"oci-v1\"")
                .set_body_json(serde_json::json!({
                    "name": "acme/app",
                    "tags": ["1.0.0", "1.1.0"]
                })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let cache = DiskCache::new(cache_dir.path().to_path_buf(), Duration::from_secs(300));
    let o1 = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("ghcr.io", server.uri())
        .with_disk_cache(cache.clone());
    assert_eq!(
        o1.latest_tag("ghcr.io", "acme/app").await.unwrap().version,
        "1.1.0"
    );

    // Second OciClient shares disk cache and makes 0 HTTP requests
    let o2 = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("ghcr.io", server.uri())
        .with_disk_cache(cache);
    assert_eq!(
        o2.latest_tag("ghcr.io", "acme/app").await.unwrap().version,
        "1.1.0"
    );

    // Expired entry revalidates via If-None-Match -> 304 Not Modified (even across 401 Bearer challenge)
    let auth_server = MockServer::start().await;
    let token_url = format!("{}/token", auth_server.uri());
    Mock::given(method("GET"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "token": "tok-304",
            "expires_in": 300
        })))
        .expect(1)
        .mount(&auth_server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/priv/tags/list"))
        .and(wiremock::matchers::header("If-None-Match", "\"oci-priv\""))
        .and(wiremock::matchers::header(
            "Authorization",
            "Bearer tok-304",
        ))
        .respond_with(ResponseTemplate::new(304).insert_header("ETag", "\"oci-priv\""))
        .expect(1)
        .mount(&auth_server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/acme/priv/tags/list"))
        .and(wiremock::matchers::header("If-None-Match", "\"oci-priv\""))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "WWW-Authenticate",
            format!(
                "Bearer realm=\"{token_url}\",service=\"ghcr.io\",scope=\"repository:acme/priv:pull\""
            ),
        ))
        .expect(1)
        .mount(&auth_server)
        .await;

    let oci_cache = DiskCache::new(cache_dir.path().to_path_buf(), Duration::from_secs(60));
    let oci_key = format!("{}|acme/priv", auth_server.uri());
    std::fs::write(
        oci_cache.entry_path("oci", &oci_key),
        serde_json::json!({
            "stored_at_secs": 1,
            "status": 200,
            "etag": "\"oci-priv\"",
            "body": r#"["2.0.0","2.1.0"]"#
        })
        .to_string(),
    )
    .unwrap();

    let o3 = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("ghcr.io", auth_server.uri())
        .with_disk_cache(oci_cache.clone());
    assert_eq!(
        o3.latest_tag("ghcr.io", "acme/priv").await.unwrap().version,
        "2.1.0"
    );

    // Refreshed entry now hits disk cache with zero HTTP calls
    let o4 = OciClient::new(no_proxy_client(), Duration::from_secs(5))
        .with_registry_override("ghcr.io", auth_server.uri())
        .with_disk_cache(oci_cache);
    assert_eq!(
        o4.latest_tag("ghcr.io", "acme/priv").await.unwrap().version,
        "2.1.0"
    );
}
