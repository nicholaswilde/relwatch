use thiserror::Error;

/// Domain error type for `relwatch` operations.
#[derive(Debug, Error)]
pub enum RelwatchError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("probe error: {0}")]
    Probe(String),

    #[error("upstream error: {0}")]
    Upstream(String),

    #[error("invalid regex: {0}")]
    InvalidRegex(#[from] regex::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("outdated targets or floating compose tags found")]
    OutdatedFound,

    #[error("target probe or upstream lookup errors found")]
    TargetErrorsFound,

    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl RelwatchError {
    /// Map errors to CLI exit codes (`3` for `--fail-on-error`, `2` for `--fail-on-outdated`, `1` for runtime/config errors).
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::OutdatedFound => 2,
            Self::TargetErrorsFound => 3,
            _ => 1,
        }
    }
}

pub type Result<T> = std::result::Result<T, RelwatchError>;
