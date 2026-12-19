use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{CommandFactory, Parser};
use rubitrack_export::convert::{self, INDUCTION_CSV_NAME, Options};

/// `--help` starts with the name and version, and ends with the ways to get
/// help, as induction's does.
const HELP: &str = "\
{name} {version}
{about-with-newline}
{usage-heading} {usage}

{all-args}{after-help}";

/// The three ways to ask for help, said once, at the end of the help.
const WAYS_TO_GET_HELP: &str = "\
`rubitrack-export -h` gives a summary of the options.
`rubitrack-export --help` gives the full text.
`rubitrack-export --man <dir>` writes the full text as a man page.";

/// What `--help` says after the one-line description from Cargo.toml.
const LONG_ABOUT: &str = concat!(
    env!("CARGO_PKG_DESCRIPTION"),
    "\n\n",
    "It reads a rubiTrack 4, 5, or 6 library. Every activity gets OUTPUT/<UUID>.json with its \
     metadata. One with a GPS track also gets OUTPUT/<UUID>.gpx, and one with a track but no \
     positions (eg: an indoor ride) gets OUTPUT/<UUID>.tcx. OUTPUT/activities.csv has a row per \
     activity. A second run writes only what's new or was edited in rubiTrack since. The library \
     is only ever read."
);

#[derive(Parser)]
#[command(
    version = env!("VERSION_STRING"),
    about,
    long_about = LONG_ABOUT,
    help_template = HELP,
    after_help = WAYS_TO_GET_HELP,
    arg_required_else_help = true
)]
struct Args {
    /// The rubiTrack library, eg: Name.rubitrack6
    // Both are required, but `--man` is exclusive, and clap lets an
    // exclusive option stand without them. So each is an Option here.
    #[arg(required = true)]
    library: Option<PathBuf>,

    /// Directory to write into.
    ///
    /// It's made if it's missing.
    #[arg(required = true)]
    output: Option<PathBuf>,

    /// Write every track file again, even those which are up to date
    #[arg(long)]
    force: bool,

    /// Delete the files of activities which are no longer in the library.
    ///
    /// Nothing is deleted if any activity failed.
    #[arg(long)]
    prune: bool,

    /// Also write OUTPUT/induction.csv, for `induction import --join`, and
    /// print the import command.
    ///
    /// Induction identifies an imported file by its absolute path, so keep
    /// OUTPUT in one place.
    #[arg(long)]
    induction: bool,

    /// Write the manual page (man page) to a directory, and do nothing else.
    ///
    /// The page is DIR/rubitrack-export.1, with the same text as `--help`.
    /// DIR is made if it's missing.
    ///
    /// This can't be given with any other option or argument.
    #[arg(long, value_name = "DIR", exclusive = true)]
    man: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            // As clap starts its own errors
            eprintln!("error: {err:?}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    let args = Args::parse();
    if let Some(dir) = &args.man {
        write_man_page(dir)?;
        return Ok(ExitCode::SUCCESS);
    }
    // clap requires both unless `--man` is given
    let (Some(library), Some(output)) = (args.library, args.output) else {
        unreachable!("clap requires LIBRARY and OUTPUT");
    };
    let report = convert::run(&Options {
        library,
        output: output.clone(),
        force: args.force,
        prune: args.prune,
        induction: args.induction,
    })?;

    // Built up and written in one go, ignoring a failure: stdout may be a
    // pipe which was closed early (`| head`), and that's no reason to panic.
    let mut out = String::new();
    let _ = writeln!(out, "{} activities in the library", report.total);
    let _ = writeln!(out, "  {} exported", report.exported());
    let _ = writeln!(out, "    {} with a GPX file", report.gpx);
    let _ = writeln!(out, "    {} with a TCX file (a track without positions)", report.tcx);
    let _ = writeln!(out, "    {} with metadata only (no track)", report.metadata_only);
    let _ = writeln!(out, "  {} failed", report.failed.len());
    let _ = writeln!(out, "\nTrack files:");
    let _ = writeln!(out, "  {} written", report.written);
    let _ = writeln!(out, "  {} written again (edited in rubiTrack since the last run)", report.updated.len());
    let _ = writeln!(out, "  {} already up to date", report.unchanged);

    if !report.types.is_empty() {
        let _ = writeln!(out, "\nActivity types of the {} exported activities:", report.exported());
        for (name, count) in &report.types {
            let _ = writeln!(out, "  {count:6}  {name}");
        }
    }
    if !report.updated.is_empty() {
        let _ = writeln!(out, "\nWritten again:");
        for name in &report.updated {
            let _ = writeln!(out, "  {name}");
        }
    }
    const GONE: &str = "they belong to no activity in the library (it was deleted, or its track \
                        can no longer be written)";
    if !report.pruned.is_empty() {
        let _ = writeln!(out, "\nRemoved from the output directory, as {GONE}:");
        for name in &report.pruned {
            let _ = writeln!(out, "  {name}");
        }
    }
    if !report.orphans.is_empty() {
        let why = if args.prune {
            "Nothing was removed, as some activities failed"
        } else {
            "Nothing was removed (--prune removes them)"
        };
        let _ = writeln!(out, "\nStill in the output directory, though {GONE}. {why}:");
        for name in &report.orphans {
            let _ = writeln!(out, "  {name}");
        }
    }
    for (id, error) in &report.failed {
        eprintln!("error: {id}: {error}");
    }

    if args.induction {
        let dir = output.canonicalize().unwrap_or(output);
        let _ = writeln!(out, "\nTo import into induction:");
        // Pruned here, so pruned there: induction's `--prune` removes the
        // activities whose files this run deleted.
        let _ = writeln!(
            out,
            "  induction import {} --join {}{}",
            shell_quote(&dir.display().to_string()),
            shell_quote(&dir.join(INDUCTION_CSV_NAME).display().to_string()),
            if args.prune { " --prune" } else { "" }
        );
    }

    let _ = std::io::stdout().write_all(out.as_bytes());

    Ok(if report.failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn write_man_page(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("couldn't make the directory {}", dir.display()))?;
    clap_mangen::generate_to(Args::command(), dir)
        .with_context(|| format!("couldn't write the manual page to {}", dir.display()))?;

    println!("Wrote the manual page to {}", dir.display());
    Ok(())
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
