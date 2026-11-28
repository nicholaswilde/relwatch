//! Thin binary entrypoint delegating execution to the `relwatch` library crate.

use std::process::ExitCode;

fn main() -> ExitCode {
    relwatch::run()
}
