use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde_yaml_ng::Value;

use crate::error::{RelwatchError, Result};

const FLOATING_TAGS: &[&str] = &[
    "latest", "edge", "nightly", "dev", "main", "master", "beta", "stable", "canary",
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
        Some(colon_idx) if last_slash.is_none_or(|slash_idx| colon_idx > slash_idx) => (
            &without_digest[..colon_idx],
            Some(without_digest[colon_idx + 1..].to_string()),
        ),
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
        match tag.as_deref() {
            None => true,
            Some(t) => FLOATING_TAGS
                .iter()
                .any(|floating| t.eq_ignore_ascii_case(floating)),
        }
    };

    Some(ParsedImageRef {
        registry,
        repository,
        tag,
        digest,
        is_floating,
    })
}

fn is_compose_filename(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("compose.yaml" | "compose.yml" | "docker-compose.yaml" | "docker-compose.yml")
    )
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

        for (svc_key, svc_val) in services {
            let Some(service) = svc_key.as_str() else {
                continue;
            };
            let Some(raw_image) = svc_val.get("image").and_then(Value::as_str) else {
                continue;
            };
            let Some(parsed) = parse_image_ref(raw_image) else {
                continue;
            };
            images.push(ComposeImage {
                file: file.clone(),
                service: service.to_string(),
                raw_image: raw_image.to_string(),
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
}
