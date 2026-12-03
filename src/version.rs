use std::cmp::Ordering;
use std::sync::OnceLock;

use regex::Regex;
use semver::Version;

use crate::config::UpstreamKind;

/// Comparison outcome between an installed version and an upstream version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionStatus {
    UpToDate,
    Outdated,
    Ahead,
    Unknown,
}

fn default_version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"v?(\d+\.\d+(?:\.\d+)*(?:-[0-9A-Za-z.-]+)?)").unwrap())
}

fn commit_sha_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b([0-9a-fA-F]{7,40})\b").unwrap())
}

const NON_RELEASE_PREFIXES: &[&str] = &["pr", "issue", "sha", "dev", "build"];

/// Return `true` when `tag` starts with a non-release prefix (`pr-`, `issue-`, `sha-`, `dev-`, `build-`).
pub fn has_non_release_prefix(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    NON_RELEASE_PREFIXES.iter().any(|prefix| {
        lower.strip_prefix(prefix).is_some_and(|rest| {
            rest.starts_with('-') || rest.starts_with('_') || rest.starts_with('/')
        })
    })
}

const PRERELEASE_MARKERS: &[&str] = &[
    "alpha", "beta", "rc", "dev", "nightly", "test", "pre", "preview", "canary", "snapshot",
    "unstable", "wip", "next",
];

/// Return `true` when `tag` contains a pre-release marker token (e.g. `-alpha`, `-beta`, `-rc`).
pub fn is_prerelease_tag(tag: &str) -> bool {
    tag.trim()
        .to_ascii_lowercase()
        .split(['-', '.', '_', '/'])
        .filter(|tok| !tok.is_empty())
        .any(|tok| {
            let base = tok.trim_end_matches(|c: char| c.is_ascii_digit());
            PRERELEASE_MARKERS.contains(&base)
        })
}

fn prefixed_version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([A-Za-z][A-Za-z0-9._-]*?)[-_/][vV]?(\d+\.\d+.*)$").unwrap())
}

/// Split a prefix-flavored version tag (e.g. `pg14-v0.2.0` -> `("pg14", "0.2.0")`).
pub fn split_prefixed_version(raw: &str) -> Option<(&str, &str)> {
    let s = raw.trim();
    if has_non_release_prefix(s) {
        return None;
    }
    if (s.starts_with('v') || s.starts_with('V')) && parse_dotted_version(&s[1..]).is_some() {
        return None;
    }
    let caps = prefixed_version_regex().captures(s)?;
    Some((caps.get(1)?.as_str(), caps.get(2)?.as_str()))
}

/// Normalize a version string by stripping optional tag prefixes and leading `v`/`V`.
pub fn normalize_version(raw: &str, tag_prefix: Option<&str>) -> String {
    let mut s = raw.trim();
    if let Some(prefix) = tag_prefix {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
        }
    } else if let Some((_, ver)) = split_prefixed_version(s) {
        return ver.to_string();
    }

    s.strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s)
        .to_string()
}

/// Extract a version or commit SHA from command or HTTP output using a custom regex or defaults.
pub fn extract_version(text: &str, custom_regex: Option<&str>) -> Option<String> {
    if let Some(pattern) = custom_regex {
        let re = Regex::new(pattern).ok()?;
        let caps = re.captures(text)?;
        let matched = caps
            .get(1)
            .or_else(|| caps.get(0))?
            .as_str()
            .trim()
            .to_string();
        return (!matched.is_empty()).then_some(matched);
    }

    if let Some(caps) = default_version_regex().captures(text) {
        if let Some(m) = caps.get(1) {
            return Some(m.as_str().to_string());
        }
    }

    commit_sha_regex()
        .captures(text)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().to_ascii_lowercase())
}

/// Extract a release version from a GitHub notification `subject.title`.
pub fn extract_notification_version(title: &str) -> Option<String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(caps) = default_version_regex().captures(trimmed) {
        if let Some(m) = caps.get(1) {
            return Some(m.as_str().to_string());
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DottedVersion {
    parts: Vec<u64>,
    prerelease: Option<String>,
}

fn parse_dotted_version_min_segments(input: &str, min_segments: usize) -> Option<DottedVersion> {
    let without_build = input.split('+').next()?.trim();
    if without_build.is_empty() {
        return None;
    }

    let (core, prerelease) = match without_build.split_once('-') {
        Some((c, pre)) if !pre.is_empty() => (c, Some(pre.to_string())),
        Some((c, _)) => (c, None),
        None => (without_build, None),
    };

    let segments: Vec<&str> = core.split('.').collect();
    if segments.len() < min_segments || segments.iter().any(|seg| seg.is_empty()) {
        return None;
    }
    let parts = segments
        .into_iter()
        .map(|seg| seg.parse::<u64>().ok())
        .collect::<Option<Vec<u64>>>()?;

    Some(DottedVersion { parts, prerelease })
}

fn parse_dotted_version(input: &str) -> Option<DottedVersion> {
    parse_dotted_version_min_segments(input, 2)
}

fn parse_partial_dotted_version(input: &str) -> Option<DottedVersion> {
    parse_dotted_version_min_segments(input, 1)
}

/// Order two OCI version strings allowing single-segment major tags (e.g. `17`, `7-alpine`).
pub fn compare_oci_partial_order(a: &str, b: &str) -> Option<Ordering> {
    let na = normalize_version(a, None);
    let nb = normalize_version(b, None);
    let da = parse_partial_dotted_version(&na)?;
    let db = parse_partial_dotted_version(&nb)?;
    Some(compare_dotted(&da, &db))
}

fn compare_dotted(a: &DottedVersion, b: &DottedVersion) -> Ordering {
    let max_len = a.parts.len().max(b.parts.len());
    for idx in 0..max_len {
        let lhs = a.parts.get(idx).copied().unwrap_or(0);
        let rhs = b.parts.get(idx).copied().unwrap_or(0);
        match lhs.cmp(&rhs) {
            Ordering::Equal => {}
            non_eq => return non_eq,
        }
    }

    match (&a.prerelease, &b.prerelease) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(pa), Some(pb)) => pa.cmp(pb),
    }
}

/// Order two version strings using SemVer first, then dotted-numeric tuple fallback.
pub fn compare_version_order(a: &str, b: &str, tag_prefix: Option<&str>) -> Option<Ordering> {
    let na = normalize_version(a, tag_prefix);
    let nb = normalize_version(b, tag_prefix);

    if let (Ok(va), Ok(vb)) = (Version::parse(&na), Version::parse(&nb)) {
        return Some(va.cmp(&vb));
    }

    if let (Some(da), Some(db)) = (parse_dotted_version(&na), parse_dotted_version(&nb)) {
        return Some(compare_dotted(&da, &db));
    }

    None
}

fn ordering_to_status(ord: Ordering) -> VersionStatus {
    match ord {
        Ordering::Equal => VersionStatus::UpToDate,
        Ordering::Less => VersionStatus::Outdated,
        Ordering::Greater => VersionStatus::Ahead,
    }
}

fn compare_oci_versions(
    installed: &str,
    upstream: &str,
    tag_prefix: Option<&str>,
) -> VersionStatus {
    let na = normalize_version(installed, tag_prefix);
    let nb = normalize_version(upstream, tag_prefix);
    let (Some(da), Some(db)) = (
        parse_partial_dotted_version(&na),
        parse_partial_dotted_version(&nb),
    ) else {
        return if na == nb {
            VersionStatus::UpToDate
        } else {
            VersionStatus::Unknown
        };
    };

    if da.parts.len() < db.parts.len() {
        return match da.parts.as_slice().cmp(&db.parts[..da.parts.len()]) {
            Ordering::Less => VersionStatus::Outdated,
            Ordering::Greater => VersionStatus::Ahead,
            Ordering::Equal => match (is_prerelease_tag(installed), is_prerelease_tag(upstream)) {
                (true, false) => VersionStatus::Outdated,
                (false, true) => VersionStatus::Ahead,
                _ => VersionStatus::UpToDate,
            },
        };
    }

    ordering_to_status(
        compare_version_order(installed, upstream, tag_prefix)
            .unwrap_or_else(|| compare_dotted(&da, &db)),
    )
}

/// Compare an installed version against an upstream version for the given upstream mode.
pub fn compare_versions(
    installed: &str,
    upstream: &str,
    mode: UpstreamKind,
    tag_prefix: Option<&str>,
) -> VersionStatus {
    if mode == UpstreamKind::Commit {
        let inst = installed.trim().to_ascii_lowercase();
        let up = upstream.trim().to_ascii_lowercase();
        if inst.len() >= 7 && up.len() >= 7 && (up.starts_with(&inst) || inst.starts_with(&up)) {
            return VersionStatus::UpToDate;
        }
        return VersionStatus::Outdated;
    }

    if mode == UpstreamKind::Oci {
        return compare_oci_versions(installed, upstream, tag_prefix);
    }

    if let Some(ord) = compare_version_order(installed, upstream, tag_prefix) {
        return ordering_to_status(ord);
    }

    let na = normalize_version(installed, tag_prefix);
    let nb = normalize_version(upstream, tag_prefix);
    if na == nb {
        VersionStatus::UpToDate
    } else {
        VersionStatus::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_strips_v_and_tag_prefixes() {
        assert_eq!(normalize_version("v1.2.3", None), "1.2.3");
        assert_eq!(normalize_version("V2.0.0", None), "2.0.0");
        assert_eq!(normalize_version("app-v1.2.3", None), "1.2.3");
        assert_eq!(normalize_version("cli-v1.2.3", None), "1.2.3");
        assert_eq!(normalize_version("release-1.2.3", None), "1.2.3");
        assert_eq!(
            normalize_version("my-app-v1.2.3-beta-7", None),
            "1.2.3-beta-7"
        );
        assert_eq!(normalize_version("tool_1.4.0", None), "1.4.0");
        assert_eq!(normalize_version("pkg/v2.1.0", None), "2.1.0");
        assert_eq!(normalize_version("rel-2.4.0", Some("rel-")), "2.4.0");
        assert_eq!(normalize_version("dev-1.2.3", Some("dev-")), "1.2.3");
        assert_eq!(normalize_version("pg14-v0.2.0", None), "0.2.0");
        assert_eq!(
            normalize_version("pg14-v0.2.0-alpine", None),
            "0.2.0-alpine"
        );
        assert_eq!(
            split_prefixed_version("pg14-v0.2.0"),
            Some(("pg14", "0.2.0"))
        );
        assert_eq!(split_prefixed_version("v1.2.3-0.1"), None);
    }

    #[test]
    fn compare_oci_partial_and_prefix_tracks() {
        let cases = [
            ("17", "17.4", VersionStatus::UpToDate),
            ("17", "19.0", VersionStatus::Outdated),
            ("7-alpine", "8.12.0-alpine", VersionStatus::Outdated),
            ("7-alpine", "7.4.2-alpine", VersionStatus::UpToDate),
            ("7.4-alpine", "7.4.2-alpine", VersionStatus::UpToDate),
            ("7.4-alpine", "7.5.0-alpine", VersionStatus::Outdated),
            ("17", "18", VersionStatus::Outdated),
            ("pg14-v0.2.0", "pg14-v0.3.0", VersionStatus::Outdated),
            ("pg14-v0.2.0", "pg14-v0.2.0", VersionStatus::UpToDate),
        ];
        for (installed, upstream, expected) in cases {
            assert_eq!(
                compare_versions(installed, upstream, UpstreamKind::Oci, None),
                expected,
                "{installed} vs {upstream}"
            );
        }
    }

    #[test]
    fn normalize_preserves_embedded_digits_and_rejects_non_release_prefixes() {
        assert_eq!(normalize_version("v2.29.0-beta-7", None), "2.29.0-beta-7");
        assert_eq!(
            normalize_version("2024.10.22-7ca5933", None),
            "2024.10.22-7ca5933"
        );
        assert_eq!(normalize_version("1.2.3-0.1", None), "1.2.3-0.1");

        for raw in [
            "pr-638",
            "issue-681",
            "sha-9996662",
            "dev-1.2.3",
            "build-2.0.0",
            "PR-1.2.3",
        ] {
            assert!(has_non_release_prefix(raw), "expected non-release: {raw}");
            assert_eq!(normalize_version(raw, None), raw);
            assert_eq!(compare_version_order(raw, raw, None), None);
        }
    }

    #[test]
    fn dotted_version_requires_at_least_two_segments_and_handles_calver() {
        assert_eq!(parse_dotted_version("638"), None);
        assert_eq!(parse_dotted_version("681"), None);
        assert!(parse_dotted_version("1.2").is_some());
        assert_eq!(compare_version_order("638", "0.19.0", None), None);
        assert_eq!(
            compare_versions(
                "2024.10.22-7ca5933",
                "2024.11.01-abcdef0",
                UpstreamKind::Oci,
                None
            ),
            VersionStatus::Outdated
        );
        assert_eq!(
            compare_versions(
                "2024.10.22-7ca5933",
                "2024.10.22-7ca5933",
                UpstreamKind::Oci,
                None
            ),
            VersionStatus::UpToDate
        );
    }

    #[test]
    fn compare_semver_and_dotted_numeric() {
        assert_eq!(
            compare_versions("1.2.3", "v1.2.3", UpstreamKind::Release, None),
            VersionStatus::UpToDate
        );
        assert_eq!(
            compare_versions("1.2.2", "v1.2.3", UpstreamKind::Release, None),
            VersionStatus::Outdated
        );
        assert_eq!(
            compare_versions("1.3.0", "v1.2.3", UpstreamKind::Release, None),
            VersionStatus::Ahead
        );
        assert_eq!(
            compare_versions("1.2", "1.2.1", UpstreamKind::Tag, None),
            VersionStatus::Outdated
        );
        assert_eq!(
            compare_versions("2026.1.2.3", "2026.1.2.3", UpstreamKind::Release, None),
            VersionStatus::UpToDate
        );
        assert_eq!(
            compare_versions("2026.1.2.3", "2026.1.2.4", UpstreamKind::Release, None),
            VersionStatus::Outdated
        );
        assert_eq!(
            compare_versions("1.0.0-rc.1", "1.0.0", UpstreamKind::Release, None),
            VersionStatus::Outdated
        );
    }

    #[test]
    fn compare_commit_shas_prefix_and_case_insensitive() {
        assert_eq!(
            compare_versions("AbC1234", "abc1234567890def", UpstreamKind::Commit, None),
            VersionStatus::UpToDate
        );
        assert_eq!(
            compare_versions("deadbee", "abc1234567890def", UpstreamKind::Commit, None),
            VersionStatus::Outdated
        );
    }

    #[test]
    fn extract_version_regex_and_default() {
        let jar_manifest = "Manifest-Version: 1.0\r\nImplementation-Version: 0.44.2\r\n";
        assert_eq!(
            extract_version(jar_manifest, Some(r"Implementation-Version:\s*([^\r\n]+)")).as_deref(),
            Some("0.44.2")
        );
        assert_eq!(
            extract_version("ripgrep 14.1.1 (rev 4649aa9)", None).as_deref(),
            Some("14.1.1")
        );
        assert_eq!(
            extract_version("HEAD is at a1b2c3d", None).as_deref(),
            Some("a1b2c3d")
        );
    }

    #[test]
    fn extract_notification_titles() {
        assert_eq!(
            extract_notification_version("v1.2.3").as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            extract_notification_version("Release 2.4.0").as_deref(),
            Some("2.4.0")
        );
        assert_eq!(
            extract_notification_version("app-v3.1.0-beta.1: bugfixes").as_deref(),
            Some("3.1.0-beta.1")
        );
        assert_eq!(
            extract_notification_version("2026.1.2.3").as_deref(),
            Some("2026.1.2.3")
        );
        assert_eq!(extract_notification_version("New release available"), None);
    }

    #[test]
    fn prerelease_tag_detection() {
        for pre in [
            "v2.29.0-beta-7",
            "v1.3.0-rc.1",
            "1.0.0-rc1",
            "1.0.0-alpha.2",
            "1.0.0-alpha2",
            "1.0.0-dev.1",
            "1.0.0-nightly-20250101",
            "1.0.0-test",
            "1.0.0-pre.1",
            "1.0.0-preview2",
            "1.0.0-canary",
            "nightly-2024.10.22",
        ] {
            assert!(is_prerelease_tag(pre), "expected prerelease: {pre}");
        }

        for stable in [
            "v1.10.0",
            "0.7.6-nbxyz10",
            "1.27.4-alpine",
            "2024.10.22-7ca5933",
            "1.2.3-arch",
            "1.2.3-ls245",
            "1.2.3-pg16",
            "1.2.3-0.1",
            "cli-v1.2.3",
        ] {
            assert!(
                !is_prerelease_tag(stable),
                "unexpected prerelease: {stable}"
            );
        }
    }
}
