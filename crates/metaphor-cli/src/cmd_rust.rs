//! `metaphor rust`: the checks of a metaphor Rust service that no compiler or clippy lint holds.
//! Each check's logic lives in its own module; this file reads the inputs and prints the report.

use crate::inline_tests;
use clap::Subcommand;
use std::path::PathBuf;

/// The reference section on `metaphor rust`, used when `--see` is not given.
pub const DEFAULT_SEE: &str =
    "https://github.com/faridlab/metaphor-cli/blob/main/docs/cli-reference.md#metaphor-rust-inline-tests";

#[derive(Debug, Subcommand)]
pub enum RustCommand {
    /// Fail when a hand-written source file holds an inline test module (`#[cfg(test)] mod x { .. }`)
    InlineTests {
        /// The hand-written .rs files to check (the gate builds the list; generated files are left out)
        files: Vec<PathBuf>,
        /// The page each `see:` line points at
        #[arg(long, env = "METAPHOR_RUST_SEE")]
        see: Option<String>,
    },
}

const INLINE_FIX: &str =
    "move the body of each `mod <name> { .. }` into <stem>_tests.rs beside the \
     file and declare it with `#[cfg(test)] #[path = \"<stem>_tests.rs\"] mod tests;`";
const UNREADABLE_FIX: &str = "pass the paths of existing hand-written .rs files (the gate builds \
     the list); a file deleted on this branch is dropped from it";

fn fix_lines(fix: &str, see: &str) {
    eprintln!("  fix: {fix}");
    eprintln!("  see: {see}");
}

/// The reason an OS error gives, without Rust's `(os error N)` suffix.
fn reason(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_string(),
        _ => text,
    }
}

fn inline_tests_check(files: &[PathBuf], see: &str) -> i32 {
    let mut found = Vec::new();
    for path in files {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!(
                    "FAIL inline test guard: cannot read {}: {}",
                    path.display(),
                    reason(&error)
                );
                fix_lines(UNREADABLE_FIX, see);
                return 2;
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        for (line, name) in inline_tests::inline_test_modules(&text) {
            found.push(format!("{}:{line}: mod {name} {{ ... }}", path.display()));
        }
    }
    if found.is_empty() {
        println!(
            "ok   inline test modules: none in {} hand-written files",
            files.len()
        );
        return 0;
    }
    eprintln!(
        "FAIL inline test modules: move each body into a sibling file and declare it as\n       \
         #[cfg(test)]\n       #[path = \"<stem>_tests.rs\"]\n       mod tests;"
    );
    for line in &found {
        eprintln!("  {line}");
    }
    fix_lines(INLINE_FIX, see);
    1
}

/// Run one `metaphor rust` check; the exit status is 0 clean, 1 findings, 2 not run.
#[must_use]
pub fn run(command: &RustCommand) -> i32 {
    match command {
        RustCommand::InlineTests { files, see } => {
            inline_tests_check(files, see.as_deref().unwrap_or(DEFAULT_SEE))
        }
    }
}
