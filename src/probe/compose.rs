use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde_yaml_ng::Value;

use crate::error::{RelwatchError, Result};
use crate::version::is_prerelease_tag;

const FLOATING_TAGS: &[&str] = &[
    "latest", "edge", "nightly", "dev", "main", "master", "beta", "stable", "canary",
];
const FLOATING_PREFIXES: &[&str] = &[
    "latest-", "latest_", "stable-", "stable_", "edge-", "edge_", "nightly-", "nightly_",
    "canary-", "canary_",
];

/// Parsed image entry discovered in a Docker Compose file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeImage {
    pub file: PathBuf,
    pub service: String,
    pub raw_image: String,
    pub registry: String,
    pub repository: String,
    pub tag: Option<String>,
    pub digest: Option<String>,
    pub is_floating: bool,
}

/// Parsed components of an OCI image reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedImageRef {
    pub registry: String,
    pub repository: String,
    pub tag: Option<String>,
    pub digest: Option<String>,
    pub is_floating: bool,
}

/// Parse an OCI image reference such as `ghcr.io/owner/app:1.2.3` or `nginx:latest`.
pub fn parse_image_ref(raw: &str) -> Option<ParsedImageRef> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (without_digest, digest) = match trimmed.split_once('@') {
        Some((left, d)) => (left, Some(d.to_string())),
        None => (trimmed, None),
    };

    let last_slash = without_digest.rfind('/');
    let (name_part, tag) = match without_digest.rfind(':') {
        Some(colon_idx) if last_slash.is_none_or(|slash_idx| colon_idx > slash_idx) => {
            let candidate_tag = &without_digest[colon_idx + 1..];
            (
                &without_digest[..colon_idx],
                (!candidate_tag.is_empty()).then(|| candidate_tag.to_string()),
            )
        }
        _ => (without_digest, None),
    };

    let (registry, repository) = match name_part.split_once('/') {
        Some((first, rest))
            if first.contains('.')
                || first.contains(':')
                || first.eq_ignore_ascii_case("localhost") =>
        {
            let reg = if first.eq_ignore_ascii_case("docker.io") {
                "registry-1.docker.io".to_string()
            } else {
                first.to_string()
            };
            let repo = if reg == "registry-1.docker.io" && !rest.contains('/') {
                format!("library/{rest}")
            } else {
                rest.to_string()
            };
            (reg, repo)
        }
        Some(_) => ("registry-1.docker.io".to_string(), name_part.to_string()),
        None => (
            "registry-1.docker.io".to_string(),
            format!("library/{name_part}"),
        ),
    };

    let is_floating = if digest.is_some() {
        false
    } else {
        tag.as_deref().is_none_or(is_floating_tag)
    };

    Some(ParsedImageRef {
        registry,
        repository,
        tag,
        digest,
        is_floating,
    })
}

fn has_dotted_version_core(input: &str) -> bool {
    let trimmed = input
        .strip_prefix('v')
        .or_else(|| input.strip_prefix('V'))
        .unwrap_or(input);
    let mut parts = trimmed.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    let Some(second) = parts.next() else {
        return false;
    };
    !first.is_empty()
        && first.chars().all(|c| c.is_ascii_digit())
        && !second.is_empty()
        && second.chars().all(|c| c.is_ascii_digit())
}

/// Return `true` when `tag` represents a mutable/floating image tag (exact or compound like `latest-pg16`, `pg16-latest`, `stable-alpine`).
pub fn is_floating_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if FLOATING_TAGS.iter().any(|floating| lower == *floating) {
        return true;
    }
    if FLOATING_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    if lower.ends_with("-latest") || lower.ends_with("_latest") {
        return true;
    }
    for suffix in ["-stable", "_stable", "-edge", "_edge"] {
        if let Some(prefix) = lower.strip_suffix(suffix) {
            if !prefix.is_empty() && !has_dotted_version_core(prefix) {
                return true;
            }
        }
    }
    false
}

fn is_hex_sha(s: &str) -> bool {
    (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_revision_counter(s: &str) -> bool {
    for prefix in ["ls", "rev", "r", "b"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn clean_flavor(raw: &str) -> Option<String> {
    let candidate = raw.trim().trim_matches(|c| c == '-' || c == '_');
    if candidate.is_empty()
        || is_prerelease_tag(candidate)
        || is_hex_sha(candidate)
        || candidate.bytes().all(|b| b.is_ascii_digit())
        || is_revision_counter(candidate)
    {
        return None;
    }
    Some(candidate.to_string())
}

fn is_numeric_version_core(input: &str) -> bool {
    let trimmed = input
        .strip_prefix('v')
        .or_else(|| input.strip_prefix('V'))
        .unwrap_or(input);
    !trimmed.is_empty()
        && trimmed
            .split('.')
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
}

/// Extract a stable track/flavor prefix or suffix from an OCI tag (e.g. `2.17.2-pg16` -> `Some("pg16")`, `7-alpine` -> `Some("alpine")`, `pg14-v0.2.0` -> `Some("pg14")`).
pub fn extract_tag_flavor(tag: &str) -> Option<String> {
    let lower = tag.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }

    for prefix in FLOATING_PREFIXES {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return clean_flavor(rest);
        }
    }
    for suffix in ["-latest", "_latest", "-stable", "_stable", "-edge", "_edge"] {
        if let Some(prefix) = lower.strip_suffix(suffix) {
            if !has_dotted_version_core(prefix) {
                return clean_flavor(prefix);
            }
        }
    }

    if let Some((prefix, ver)) = crate::version::split_prefixed_version(&lower) {
        let clean_prefix = clean_flavor(prefix);
        let clean_suf = ver
            .split_once('-')
            .filter(|(core, _)| is_numeric_version_core(core))
            .and_then(|(_, suf)| clean_flavor(suf));
        return match (clean_prefix, clean_suf) {
            (Some(p), Some(s)) => Some(format!("{p}-{s}")),
            (Some(p), None) => Some(p),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        };
    }

    let without_v = lower.strip_prefix('v').unwrap_or(&lower);
    let (core, suffix) = without_v.split_once('-')?;
    if !is_numeric_version_core(core) {
        return None;
    }
    clean_flavor(suffix)
}

/// Case-sensitive wildcard match supporting `*` and `?`.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Return `true` when `img` matches any configured `[compose]` `ignore_images` or `ignore_paths` rule.
pub fn should_ignore_compose_image(
    img: &ComposeImage,
    ignore_images: &[String],
    ignore_paths: &[String],
) -> bool {
    let raw_lower = img.raw_image.trim().to_ascii_lowercase();
    let without_digest = raw_lower
        .split_once('@')
        .map_or(raw_lower.as_str(), |(l, _)| l);
    let last_slash = without_digest.rfind('/');
    let raw_name_only = match without_digest.rfind(':') {
        Some(c) if last_slash.is_none_or(|s| c > s) => &without_digest[..c],
        _ => without_digest,
    };
    let full_repo = format!("{}/{}", img.registry, img.repository).to_ascii_lowercase();
    let short_repo = img.repository.to_ascii_lowercase();

    for pat in ignore_images {
        let p = pat.trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        let candidates = [
            raw_lower.as_str(),
            raw_name_only,
            full_repo.as_str(),
            short_repo.as_str(),
        ];
        if p.contains('*') || p.contains('?') {
            if candidates.iter().any(|c| glob_match(&p, c)) {
                return true;
            }
        } else if candidates.contains(&p.as_str()) {
            return true;
        }
    }

    let file_norm = img
        .file
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_ascii_lowercase();
    let file_name = img
        .file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    for pat in ignore_paths {
        let p = pat
            .trim()
            .replace('\\', "/")
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        if p.contains('*') || p.contains('?') {
            let mut matched = glob_match(&p, &file_norm) || glob_match(&p, &file_name);
            if !matched {
                for (idx, _) in file_norm.match_indices('/') {
                    if glob_match(&p, &file_norm[idx + 1..]) {
                        matched = true;
                        break;
                    }
                }
            }
            if matched {
                return true;
            }
        } else if file_norm == p
            || file_norm.starts_with(&format!("{p}/"))
            || file_norm.ends_with(&format!("/{p}"))
            || file_norm.contains(&format!("/{p}/"))
            || file_name == p
        {
            return true;
        }
    }

    false
}

fn is_compose_filename(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("compose.yaml" | "compose.yml" | "docker-compose.yaml" | "docker-compose.yml")
    )
}

/// Parse a `.env` file into key/value pairs (supporting `export`, quotes, and comments).
pub fn parse_dotenv(contents: &str) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    for raw_line in contents.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line = trimmed
            .strip_prefix("export")
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .map(str::trim_start)
            .unwrap_or(trimmed);
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        let key = key_raw.trim();
        if key.is_empty() {
            continue;
        }
        let val_trimmed = val_raw.trim_start();
        let value = if let Some(rest) = val_trimmed.strip_prefix('\'') {
            match rest.find('\'') {
                Some(end) => rest[..end].to_string(),
                None => val_trimmed.trim_end().to_string(),
            }
        } else if let Some(rest) = val_trimmed.strip_prefix('"') {
            let mut out = String::new();
            let mut chars = rest.chars();
            let mut closed = false;
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    match chars.next() {
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some(other) => {
                            out.push('\\');
                            out.push(other);
                        }
                        None => out.push('\\'),
                    }
                } else if ch == '"' {
                    closed = true;
                    break;
                } else {
                    out.push(ch);
                }
            }
            if closed {
                out
            } else {
                val_trimmed.trim_end().to_string()
            }
        } else {
            let without_comment = match val_trimmed.find(" #").or_else(|| val_trimmed.find("\t#")) {
                Some(idx) => &val_trimmed[..idx],
                None => val_trimmed,
            };
            without_comment.trim_end().to_string()
        };
        vars.insert(key.to_string(), value);
    }
    vars
}

fn load_sibling_dotenv(compose_file: &Path) -> HashMap<String, String> {
    let Some(env_path) = compose_file.parent().map(|p| p.join(".env")) else {
        return HashMap::new();
    };
    match std::fs::read_to_string(env_path) {
        Ok(contents) => parse_dotenv(&contents),
        Err(_) => HashMap::new(),
    }
}

/// Interpolate Docker Compose `$$`, `${VAR}`, `${VAR:-default}`, `${VAR-default}`, and `$VAR` expressions.
pub fn interpolate_compose_vars<F>(input: &str, lookup: &F) -> String
where
    F: Fn(&str) -> Option<String>,
{
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'$' {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }

        if i + 1 >= bytes.len() {
            out.push('$');
            break;
        }

        match bytes[i + 1] {
            b'$' => {
                out.push('$');
                i += 2;
            }
            b'{' => {
                let mut depth = 1usize;
                let mut j = i + 2;
                while j < bytes.len() && depth > 0 {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                if depth != 0 {
                    out.push_str(&input[i..]);
                    break;
                }
                let inner = &input[i + 2..j - 1];
                if let Some((var, default_expr, treat_empty_as_unset)) =
                    split_braced_var_expr(inner)
                {
                    let resolved = lookup(var).filter(|v| !treat_empty_as_unset || !v.is_empty());
                    match resolved {
                        Some(v) => out.push_str(&v),
                        None => out.push_str(&interpolate_compose_vars(default_expr, lookup)),
                    }
                } else {
                    let var = inner.trim();
                    if let Some(v) = lookup(var) {
                        out.push_str(&v);
                    }
                }
                i = j;
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i + 1;
                let mut end = start + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                let var = &input[start..end];
                if let Some(v) = lookup(var) {
                    out.push_str(&v);
                }
                i = end;
            }
            _ => {
                out.push('$');
                i += 1;
            }
        }
    }

    out
}

fn split_braced_var_expr(inner: &str) -> Option<(&str, &str, bool)> {
    for (idx, b) in inner.bytes().enumerate() {
        if b == b':' && inner[idx..].starts_with(":-") {
            return Some((inner[..idx].trim(), &inner[idx + 2..], true));
        }
        if b == b'-' {
            return Some((inner[..idx].trim(), &inner[idx + 1..], false));
        }
    }
    None
}

fn has_explicit_registry(raw_image: &str) -> bool {
    let trimmed = raw_image.trim();
    let without_digest = trimmed.split_once('@').map_or(trimmed, |(left, _)| left);
    let last_slash = without_digest.rfind('/');
    let name_part = match without_digest.rfind(':') {
        Some(colon_idx) if last_slash.is_none_or(|slash_idx| colon_idx > slash_idx) => {
            &without_digest[..colon_idx]
        }
        _ => without_digest,
    };
    matches!(
        name_part.split_once('/'),
        Some((first, _))
            if first.contains('.') || first.contains(':') || first.eq_ignore_ascii_case("localhost")
    )
}

/// Derive a GitHub `owner/repo` slug when `img` points to `ghcr.io`, otherwise `None`.
pub fn ghcr_repo_slug(img: &ComposeImage) -> Option<String> {
    if !img.registry.eq_ignore_ascii_case("ghcr.io") {
        return None;
    }
    let mut segments = img.repository.split('/').filter(|s| !s.is_empty());
    let owner = segments.next()?;
    let repo = segments.next()?;
    Some(format!("{owner}/{repo}"))
}

/// Recursively scan paths for Docker Compose files (respecting `.gitignore`) and extract images.
pub fn scan_compose_files(paths: &[PathBuf]) -> Result<Vec<ComposeImage>> {
    let mut compose_files = Vec::new();
    for root in paths {
        if root.is_file() {
            compose_files.push(root.clone());
            continue;
        }
        if !root.exists() {
            return Err(RelwatchError::Config(format!(
                "compose path does not exist: '{}'",
                root.display()
            )));
        }
        for entry in WalkBuilder::new(root).build() {
            let entry = entry.map_err(|err| RelwatchError::Other(err.into()))?;
            let path = entry.path();
            if path.is_file() && is_compose_filename(path) {
                compose_files.push(path.to_path_buf());
            }
        }
    }

    compose_files.sort();
    compose_files.dedup();

    let mut images = Vec::new();
    for file in compose_files {
        let contents = std::fs::read_to_string(&file)?;
        let doc: Value = serde_yaml_ng::from_str(&contents).map_err(|err| {
            RelwatchError::Config(format!("invalid YAML in '{}': {err}", file.display()))
        })?;
        let Some(services) = doc.get("services").and_then(Value::as_mapping) else {
            continue;
        };
        let dotenv = load_sibling_dotenv(&file);

        for (svc_key, svc_val) in services {
            let Some(service) = svc_key.as_str() else {
                continue;
            };
            let Some(raw_image) = svc_val.get("image").and_then(Value::as_str) else {
                continue;
            };
            let resolved_image = interpolate_compose_vars(raw_image, &|var| {
                std::env::var(var).ok().or_else(|| dotenv.get(var).cloned())
            });
            let has_build = svc_val.get("build").is_some_and(|v| !v.is_null());
            if has_build && !has_explicit_registry(&resolved_image) {
                continue;
            }
            let Some(parsed) = parse_image_ref(&resolved_image) else {
                continue;
            };
            images.push(ComposeImage {
                file: file.clone(),
                service: service.to_string(),
                raw_image: resolved_image,
                registry: parsed.registry,
                repository: parsed.repository,
                tag: parsed.tag,
                digest: parsed.digest,
                is_floating: parsed.is_floating,
            });
        }
    }

    Ok(images)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parse_image_refs_and_floating_tags() {
        let nginx = parse_image_ref("nginx").unwrap();
        assert_eq!(nginx.registry, "registry-1.docker.io");
        assert_eq!(nginx.repository, "library/nginx");
        assert_eq!(nginx.tag, None);
        assert!(nginx.is_floating);

        let ghcr = parse_image_ref("ghcr.io/gethomepage/homepage:v1.1.0").unwrap();
        assert_eq!(ghcr.registry, "ghcr.io");
        assert_eq!(ghcr.repository, "gethomepage/homepage");
        assert_eq!(ghcr.tag.as_deref(), Some("v1.1.0"));
        assert!(!ghcr.is_floating);

        let latest = parse_image_ref("lscr.io/linuxserver/plex:latest").unwrap();
        assert_eq!(latest.registry, "lscr.io");
        assert_eq!(latest.repository, "linuxserver/plex");
        assert!(latest.is_floating);

        let digest_pinned =
            parse_image_ref("ghcr.io/owner/app:latest@sha256:abcdef0123456789").unwrap();
        assert!(!digest_pinned.is_floating);
        assert_eq!(
            digest_pinned.digest.as_deref(),
            Some("sha256:abcdef0123456789")
        );
    }

    #[test]
    fn scan_compose_respects_gitignore() {
        let dir = tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join(".gitignore"), "ignored/\n").unwrap();
        std::fs::create_dir(dir.path().join("ignored")).unwrap();
        std::fs::write(
            dir.path().join("ignored/compose.yaml"),
            "services:\n  secret:\n    image: alpine:latest\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("compose.yaml"),
            "services:\n  web:\n    image: nginx:1.27.3\n  api:\n    image: ghcr.io/acme/api:latest\n",
        )
        .unwrap();

        let found = scan_compose_files(&[dir.path().to_path_buf()]).unwrap();
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|img| img.service != "secret"));
        assert!(found
            .iter()
            .any(|img| img.service == "web" && !img.is_floating));
        assert!(found
            .iter()
            .any(|img| img.service == "api" && img.is_floating));
    }

    #[test]
    fn compound_floating_tags_and_flavors_behave_as_expected() {
        assert!(is_floating_tag("latest"));
        assert!(is_floating_tag("latest-pg16"));
        assert!(is_floating_tag("pg16-latest"));
        assert!(is_floating_tag("stable-alpine"));
        assert!(is_floating_tag("edge-bookworm"));
        assert!(!is_floating_tag("1.2.3-stable"));
        assert!(!is_floating_tag("v2.29.0-beta-7"));
        assert!(!is_floating_tag("2.17.2-pg16"));

        let ts = parse_image_ref("timescale/timescaledb:latest-pg16").unwrap();
        assert!(ts.is_floating);
        let pinned = parse_image_ref("timescale/timescaledb:2.17.2-pg16").unwrap();
        assert!(!pinned.is_floating);

        assert_eq!(extract_tag_flavor("2.17.2-pg16").as_deref(), Some("pg16"));
        assert_eq!(
            extract_tag_flavor("2.18.0-pg18-oss").as_deref(),
            Some("pg18-oss")
        );
        assert_eq!(
            extract_tag_flavor("1.27.3-alpine").as_deref(),
            Some("alpine")
        );
        assert_eq!(extract_tag_flavor("v1.0.0-s6").as_deref(), Some("s6"));
        assert_eq!(extract_tag_flavor("latest-pg16").as_deref(), Some("pg16"));
        assert_eq!(extract_tag_flavor("7-alpine").as_deref(), Some("alpine"));
        assert_eq!(extract_tag_flavor("7.4-alpine").as_deref(), Some("alpine"));
        assert_eq!(extract_tag_flavor("17"), None);
        assert_eq!(extract_tag_flavor("pg14-v0.2.0").as_deref(), Some("pg14"));
        assert_eq!(
            extract_tag_flavor("pg14-v0.2.0-alpine").as_deref(),
            Some("pg14-alpine")
        );
        assert_eq!(extract_tag_flavor("2024.10.22-7ca5933"), None);
        assert_eq!(extract_tag_flavor("v2.29.0-rc.1"), None);
        assert_eq!(extract_tag_flavor("v2.29.0-beta-7"), None);
        assert_eq!(extract_tag_flavor("1.2.3-ls123"), None);
    }

    #[test]
    fn ignore_rules_match_images_and_paths() {
        let img = ComposeImage {
            file: PathBuf::from("./stacks/logging/compose.yaml"),
            service: "fluent-bit".into(),
            raw_image: "fluent-bit-16k:latest".into(),
            registry: "registry-1.docker.io".into(),
            repository: "library/fluent-bit-16k".into(),
            tag: Some("latest".into()),
            digest: None,
            is_floating: true,
        };
        assert!(should_ignore_compose_image(
            &img,
            &["fluent-bit-16k:*".into()],
            &[]
        ));
        assert!(should_ignore_compose_image(
            &img,
            &["fluent-bit-16k".into()],
            &[]
        ));
        assert!(should_ignore_compose_image(
            &img,
            &[],
            &["stacks/logging".into()]
        ));
        assert!(should_ignore_compose_image(
            &img,
            &[],
            &["logging/*".into()]
        ));
        assert!(!should_ignore_compose_image(
            &img,
            &["nginx:*".into()],
            &["other/".into()]
        ));
    }

    #[test]
    fn dotenv_parsing_and_compose_var_interpolation() {
        let env = parse_dotenv(
            r#"
# comment
export APP_TAG=v1.2.3 # inline comment
QUOTED="1.4.0\"rc"
SINGLE='literal # not comment'
EMPTY=
"#,
        );
        assert_eq!(env.get("APP_TAG").map(String::as_str), Some("v1.2.3"));
        assert_eq!(env.get("QUOTED").map(String::as_str), Some("1.4.0\"rc"));
        assert_eq!(
            env.get("SINGLE").map(String::as_str),
            Some("literal # not comment")
        );
        assert_eq!(env.get("EMPTY").map(String::as_str), Some(""));

        let lookup = |k: &str| env.get(k).cloned();
        assert_eq!(
            interpolate_compose_vars("ghcr.io/acme/app:${APP_TAG:-latest}", &lookup),
            "ghcr.io/acme/app:v1.2.3"
        );
        assert_eq!(
            interpolate_compose_vars("ghcr.io/acme/app:${MISSING:-1.0.0}", &lookup),
            "ghcr.io/acme/app:1.0.0"
        );
        assert_eq!(
            interpolate_compose_vars("nginx:${EMPTY:-1.27.3}", &lookup),
            "nginx:1.27.3"
        );
        assert_eq!(
            interpolate_compose_vars("nginx:${EMPTY-1.27.3}", &lookup),
            "nginx:"
        );
        assert_eq!(
            interpolate_compose_vars("nginx:${MISSING-$APP_TAG}", &lookup),
            "nginx:v1.2.3"
        );
        assert_eq!(
            interpolate_compose_vars("literal:$$1/${UNCLOSED", &lookup),
            "literal:$1/${UNCLOSED"
        );
        assert!(parse_image_ref("nginx:").unwrap().tag.is_none());
    }

    #[test]
    fn scan_compose_interpolates_dotenv_skips_local_build_and_derives_ghcr_slug() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join(".env"), "HOMEPAGE_TAG=v0.9.10\n").unwrap();
        std::fs::write(
            dir.path().join("compose.yaml"),
            r#"
services:
  homepage:
    image: ghcr.io/gethomepage/homepage:${HOMEPAGE_TAG:-latest}
  redis:
    image: redis:${REDIS_TAG:-7.4.2-alpine}
  custom_local:
    build: .
    image: my-local-app:latest
  custom_repo_only:
    build: ./worker
    image: myorg/local-worker:dev
  remote_with_build:
    build: .
    image: ghcr.io/acme/custom-pushed:v1.0.0
"#,
        )
        .unwrap();

        let found = scan_compose_files(&[dir.path().to_path_buf()]).unwrap();
        let services: Vec<&str> = found.iter().map(|i| i.service.as_str()).collect();
        assert_eq!(services, vec!["homepage", "redis", "remote_with_build"]);

        let hp = found.iter().find(|i| i.service == "homepage").unwrap();
        assert_eq!(hp.tag.as_deref(), Some("v0.9.10"));
        assert!(!hp.is_floating);
        assert_eq!(ghcr_repo_slug(hp).as_deref(), Some("gethomepage/homepage"));

        let redis = found.iter().find(|i| i.service == "redis").unwrap();
        assert_eq!(redis.tag.as_deref(), Some("7.4.2-alpine"));
        assert_eq!(ghcr_repo_slug(redis), None);
    }
}
