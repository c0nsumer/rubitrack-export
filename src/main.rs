use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::Parser;
use rubitrack_to_induction::convert::{self, CSV_NAME, Options};

/// Export a rubiTrack library (version 4, 5, or 6) as GPX files and a metadata CSV for induction.
///
/// Every activity with a GPS track becomes OUTPUT/<UUID>.gpx, and
/// OUTPUT/activities.csv carries the activity type, equipment, location,
/// route, and tags. A second run writes only what's new or was edited in
/// rubiTrack since. The library is only ever read.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// The rubiTrack library, eg: Name.rubitrack6
    library: PathBuf,

    /// Directory to write into. Induction identifies an imported file by its
    /// absolute path, so keep this in one place.
    output: PathBuf,

    /// Write every GPX file again, even those which are up to date
    #[arg(long)]
    force: bool,

    /// Delete the GPX files of activities which are no longer exported (eg:
    /// deleted from the library). Nothing is deleted if any activity failed.
    #[arg(long)]
    prune: bool,
}

fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let report = convert::run(&Options {
        library: args.library,
        output: args.output.clone(),
        force: args.force,
        prune: args.prune,
    })?;

    // Built up and written in one go, ignoring a failure: stdout may be a
    // pipe which was closed early (`| head`), and that's no reason to panic.
    let mut out = String::new();
    let _ = writeln!(out, "{} activities in the library", report.total);
    let _ = writeln!(out, "  {} written", report.written);
    let _ = writeln!(out, "  {} written again (edited in rubiTrack since the last run)", report.updated.len());
    let _ = writeln!(out, "  {} already up to date", report.unchanged);
    let _ = writeln!(out, "  {} skipped: no track", report.no_track);
    let _ = writeln!(out, "  {} skipped: track has no coordinates", report.no_coordinates);
    let _ = writeln!(out, "  {} failed", report.failed.len());

    if !report.types.is_empty() {
        let _ = writeln!(out, "\nActivity types of the {} exported activities:", report.exported());
        for (name, count) in &report.types {
            let _ = writeln!(out, "  {count:6}  {name}");
        }
    }
    if !report.updated.is_empty() {
        let _ = writeln!(out, 
            "\nWritten again. Induction skips a file it has already imported, so it keeps its \
             old copy of these and their old properties:"
        );
        for id in &report.updated {
            let _ = writeln!(out, "  {id}.gpx");
        }
    }
    if !report.pruned.is_empty() {
        let _ = writeln!(
            out,
            "\nRemoved from the output directory, as they're no longer exported (deleted from \
             the library, or the track lost its coordinates):"
        );
        for name in &report.pruned {
            let _ = writeln!(out, "  {name}");
        }
    }
    if !report.orphans.is_empty() {
        let why = if !args.prune {
            "Nothing was removed (--prune removes them):"
        } else if report.failed.is_empty() {
            "These weren't written by this tool, so they were left alone:"
        } else {
            "Nothing was removed, as some activities failed:"
        };
        let _ = writeln!(
            out,
            "\nIn the output directory but no longer exported (deleted from the library, or \
             the track lost its coordinates). {why}"
        );
        for name in &report.orphans {
            let _ = writeln!(out, "  {name}");
        }
    }
    for (id, error) in &report.failed {
        eprintln!("error: {id}: {error}");
    }

    let dir = args.output.canonicalize().unwrap_or(args.output);
    let _ = writeln!(out, "\nTo import:");
    let _ = writeln!(out, 
        "  induction import {} --join {}",
        shell_quote(&dir.display().to_string()),
        shell_quote(&dir.join(CSV_NAME).display().to_string())
    );

    let _ = std::io::stdout().write_all(out.as_bytes());

    Ok(if report.failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Quote a path for a POSIX shell if it needs it.
fn shell_quote(s: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+,:@%".contains(c);
    if !s.is_empty() && s.chars().all(plain) {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}
