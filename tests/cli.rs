//! The command line itself: help, the man page, and exit statuses. These run
//! the built binary.

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rubitrack-export"))
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `rubitrack-export` on its own prints the summary, not only an error, and
/// the help ends with the ways to get it.
#[test]
fn test_help_with_no_arguments() {
    let alone = run(&[]);
    assert_eq!(alone.status.code(), Some(2));
    let alone = stderr(&alone);
    assert!(alone.contains("Usage: rubitrack-export [OPTIONS] <LIBRARY> <OUTPUT>"), "{alone}");
    assert!(alone.contains("rubitrack-export --man <dir>"), "{alone}");

    for flag in ["-h", "--help"] {
        let help = run(&[flag]);
        assert!(help.status.success());
        let help = stdout(&help);
        let first = help.lines().next().unwrap_or_default();
        assert!(
            first.starts_with(concat!("rubitrack-export ", env!("CARGO_PKG_VERSION"))),
            "{flag}: {help}"
        );
        assert!(help.contains("rubitrack-export -h"), "{flag}: {help}");
        assert!(help.contains("--prune"), "{flag}: {help}");
    }
}

#[test]
fn test_one_path_is_not_enough() {
    let output = run(&["Name.rubitrack6"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("<OUTPUT>"), "{}", stderr(&output));
}

#[test]
fn test_man_writes_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("man");

    let output = run(&["--man", out.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));

    let page = std::fs::read_to_string(out.join("rubitrack-export.1")).unwrap();
    assert!(page.starts_with(".ie"), "not roff: {}", &page[..40.min(page.len())]);
    // The page carries the option text which --help shows.
    assert!(page.contains(r"\-\-prune"), "{page}");
    assert!(page.contains("Nothing is deleted if any activity failed"), "{page}");
}

/// `--man` is given alone: with paths as well it would be unclear whether
/// anything was exported.
#[test]
fn test_man_with_paths_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("man");

    let output = run(&["--man", out.to_str().unwrap(), "Name.rubitrack6", "out"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(!out.exists());
}

#[test]
fn test_a_missing_library_is_status_1() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("Missing.rubitrack6");
    let out = dir.path().join("out");

    let output = run(&[missing.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with("error: "), "{}", stderr(&output));
}
