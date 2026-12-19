# rubitrack-export(1)

This is the reference for the `rubitrack-export` command, as of rubitrack-export 0.2.1. `rubitrack-export --help` prints the built-in option reference from the program itself, and is always current for the binary you have; this page also documents the output, environment, files, and exit statuses. `rubitrack-export -h` prints a summary of the options, and `rubitrack-export` on its own prints that summary to stderr.

rubitrack-export also writes a real man page, made from the same text as `--help`:

```
rubitrack-export --man ~/.local/share/man/man1
man rubitrack-export
```

If `man rubitrack-export` doesn't find the page, `~/.local/share/man` isn't on its search path (`manpath` prints the path). To read the page without installing it, write it anywhere and give `man` the path, eg: `man ./man/rubitrack-export.1`.

## Name

rubitrack-export -- export a rubiTrack library as GPX and TCX files with JSON and CSV metadata

## Synopsis

```
rubitrack-export [OPTIONS] <LIBRARY> <OUTPUT>
rubitrack-export --man <DIR>
```

## Description

rubitrack-export reads a [rubiTrack](https://rubitrack.com/) 4, 5, or 6 library, and writes one track file per activity (GPX, or TCX for a track without positions), each activity's metadata as JSON, and a CSV of all of them. It only reads the library, and never writes to it.

It covers libraries of rubiTrack for Mac. The iPhone version isn't tested.

A second run with the same `OUTPUT` writes only what's new or was edited in rubiTrack since.

The [README](../README.md) covers each area in full: what's in the files, running it again, deleted activities, and importing into induction. The library itself is described in [rubiTrack 6 library format](rubitrack-library-format.md).

## Arguments

- `<LIBRARY>`: the rubiTrack library, eg: `Name.rubitrack6`. It's a directory (macOS shows it as a single file). A `.rubitrack3` library stops the run with an error.
- `<OUTPUT>`: the directory to write into. It's made if it's missing.

Both are needed, unless `--man` is given.

## Options

- `--force`: write every track file again, even those which are up to date. Without it, a track file at least as new as the activity's last edit in rubiTrack is left alone. See [When to use --force](../README.md#when-to-use---force).
- `--prune`: delete the files of activities which are no longer in the library. Without it, they're listed and left alone. If any activity failed in the run, nothing is deleted. Only files named `<UUID>.gpx`, `<UUID>.tcx`, or `<UUID>.json` are looked at. See [Activities deleted from rubiTrack](../README.md#activities-deleted-from-rubitrack).
- `--induction`: also write `OUTPUT/induction.csv`, for `induction import --join`, and print the import command. With `--prune` as well, the printed command has `--prune` too. See [Importing into induction](../README.md#importing-into-induction).
- `--man <DIR>`: write the man page to `DIR/rubitrack-export.1`, and do nothing else. `DIR` is made if it's missing. It can't be given with any other option or argument.
- `-h`, `--help`: print help. `-h` gives a summary, `--help` the whole text.
- `-V`, `--version`: print the version and (when built from git) the commit it was built from.

## Output

A run prints its report to stdout when it's done:

- The count of activities in the library, of those exported (broken down by GPX file, TCX file, and metadata only), and of those that failed.
- The count of track files written, written again, and already up to date.
- The activity types found among exported activities, with a count for each.
- The files written again, removed by `--prune`, or left in `OUTPUT` with no activity in the library.
- With `--induction`, the import command.

Each activity which couldn't be exported is printed to stderr as `error: <UUID>: <reason>`, and the rest are still exported. A fatal error (such as a missing library) is printed to stderr as `error: <reason>`.

## Environment

rubitrack-export reads no environment variables.

## Files

- `OUTPUT/<UUID>.json`: an activity's metadata. Every exported activity has one.
- `OUTPUT/<UUID>.gpx`: its track, if any point has a valid position.
- `OUTPUT/<UUID>.tcx`: its track, if none of its points has a valid position.
- `OUTPUT/activities.csv`: one row per exported activity.
- `OUTPUT/induction.csv`: one row per GPX file, written with `--induction`.
- `OUTPUT/*.tmp`: a file which is being written. It's renamed when it's complete. A run which is interrupted can leave one behind, which the next run writes over. `--prune` doesn't remove it, and it's safe to delete.

rubitrack-export has no configuration file and keeps no state. `OUTPUT` is the record of what has been exported.

## Exit status

- 0: the command did what was asked.
- 1: something failed. This includes a run in which any activity couldn't be exported; the activities that could be are still exported.
- 2: the command line couldn't be understood. `rubitrack-export` on its own prints the summary of its options and exits with this.

## See also

[rubiTrack](https://rubitrack.com/), whose libraries this reads, and [induction](https://github.com/c0nsumer/induction), which imports the GPX files and `induction.csv`, and its [Adding activities](https://github.com/c0nsumer/induction/blob/main/docs/importing.md) guide.
