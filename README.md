# rubitrack-to-induction

rubitrack-to-induction exports a rubiTrack library as one GPX file per activity plus a CSV of metadata. That's the form [induction](https://github.com/c0nsumer/induction) (a personal activity heatmap server, forked from [erik/hotpot](https://github.com/erik/hotpot)) takes with `induction import --join`.

- It reads the library directly, so rubiTrack doesn't need to be running (or even installed).
- Each activity with a GPS track becomes its own GPX file, named by its rubiTrack UUID.
- The activity type, equipment, location, route, and tags become properties which induction can filter on.
- A second run writes only what's new or was edited in rubiTrack.
- With `--prune`, the GPX file of an activity deleted from rubiTrack is removed.
- It only reads the library, and never writes to it.

As of 2026-Dec-12 it reads rubiTrack 4, 5, and 6 libraries. rubiTrack 3 isn't supported.

## Installing

You'll need a Rust toolchain (1.88 or newer). From a checkout of this repository:

```
cargo install --path .
```

That builds the tool and puts `rubitrack-to-induction` in `~/.cargo/bin`, which rustup adds to your `PATH`.

If you'd rather not install it, build it in place:

```
cargo build --release
```

The binary is then `target/release/rubitrack-to-induction`.

Either way it doesn't need rubiTrack or induction, so it runs on whatever machine the library (or a copy of it) is on.

## Running

```
rubitrack-to-induction <LIBRARY> <OUTPUT>
```

- LIBRARY: the rubiTrack library, eg: `Name.rubitrack6` (It's a bundle, so Finder shows it as a single file, but it's a directory.)
- OUTPUT: the directory to write into (It's created if it doesn't exist.)
- `--force`: write every GPX file again (Without it, files which are up to date are left alone. See "Running it again".)
- `--prune`: delete the GPX files of activities which are no longer exported (Without it, they're listed and left alone. See "Activities deleted from rubiTrack".)
- `--version`: print the tool's version and exit

Running this while rubiTrack has the library open is untested, so quit rubiTrack first or point it at a copy.

When it finishes it prints a count of what it did, the activity types it found, and the `induction import` command to run next:

```
induction import /path/to/output --join /path/to/output/activities.csv
```

Keep the output directory in one place. Induction identifies an imported file by its absolute path. If the directory moves, induction reads every file again and counts each as a duplicate of the copy it already has, so nothing is stored twice, but its activities stay under the old paths. After a move, `induction import --reset` followed by a full import is the clean way to bring it back in line.

## What gets written

Every activity which has a track with at least one position becomes `<UUID>.gpx`, with one track and one segment:

- `creator` (on `<gpx>`): the tool's name and version, eg: `rubitrack-to-induction 0.1.0`
- `<name>`: the activity's location (rubiTrack has no separate title field.)
- `<desc>`: the activity's notes
- `<type>`: the display name of the activity type
- Each point: latitude, longitude, elevation, and time (The elevation is rubiTrack's corrected altitude, and the time is UTC.)

Points without a position are left out. Heart rate, cadence, and power aren't written, as induction doesn't use them.

`activities.csv` has one row per GPX file:

- `filename`: the GPX file (Relative to the CSV, which is what induction expects.)
- `rubitrack_id`: the activity's UUID
- `activity_type`: the display name of the activity type
- `equipment`: the names of the equipment items, joined with ", " (An activity can have several.)
- `location`: the activity's location
- `route`: the route name
- `tags`: the tags, joined with ", "

Each column other than `filename` becomes a property in induction. So after import a filter like `equipment like "%Trail bike%"` or `route = "Loop"` works.

Two kinds of activity are skipped and counted: those with no track at all (eg: entered by hand), and those whose track has no positions (eg: indoor rides).

## Activity types

The type names are rubiTrack's display names, unchanged.

Induction normalizes activity types on import. It maps the names it knows (eg: `Biking` becomes `cycling`, `Walking/Hiking` becomes `walking`) and keeps the original in `source_activity_type`. A name it doesn't know, like a custom `Dog Walking` type, passes through as it is.

Induction skips a GPX file whose `<type>` starts with `Virtual`, unless you give it `import --keep-virtual`. So a rubiTrack type named `Virtual Ride` is exported, but induction doesn't import it by default.

## Running it again

The output directory is the record of what has been exported. There's no state file or database. For each activity the tool looks for `<UUID>.gpx` there:

- If there's no GPX file, the track is read and the file is written. The run counts it as "written".
- If the GPX file is at least as new as the activity's last edit in rubiTrack, it's left alone, and the track isn't read. The run counts it as "already up to date".
- If the GPX file is older than the activity's last edit, it's written again. The run counts it as "written again".

The comparison is the GPX file's modification time against the activity's `modifiedDate`. It looks at dates only, not at what's in the file.

So a second run writes only the new and edited activities, and takes a fraction of the time of the first. Every activity record is still read on every run, and the CSV is rewritten in full each time (both are small).

## When to use --force

With `--force` that check is skipped: every track is read and every GPX file is written again, which takes as long as the first run. You'll want it in these cases:

- After upgrading to a version of this tool which writes GPX files differently (The old files look up to date, as only dates are compared.)
- After a GPX file was damaged or edited by hand (The edit makes the file newer than the activity, so it would never be replaced.)
- If the modification times in the output directory can't be trusted, eg: after restoring it from a backup

To write a single activity again, delete its GPX file and run the tool without `--force`.

`--force` changes nothing in induction. Induction skips a file it has already imported, so files written again only reach it after `induction import --reset`.

## Activities deleted from rubiTrack

When an activity is deleted from rubiTrack, its GPX file is still in the output directory, and it no longer has a row in the CSV. The same goes for an activity whose track lost its coordinates in an edit. Each run lists these files.

With `--prune` the run also deletes them. There are two limits on that, as deleting the wrong file would be a pain:

- If any activity failed in the run, nothing is deleted. (A record which can't be read isn't a deleted activity, and the run can't always tell which file was its.)
- Only a file named `<UUID>.gpx` is deleted. Any other `.gpx` file in the output directory isn't one this tool wrote, so it's listed and left alone.

`--prune` removes files from the output directory only. It changes nothing in induction.

## What a second run can't fix

There are two cases the tool reports but can't fix on the induction side:

- An activity edited in rubiTrack after it was imported: the GPX file and its CSV row are written again, but induction skips a file it has already imported. It keeps its old copy and the old properties.
- An activity deleted from rubiTrack: it's still in induction, whether or not `--prune` removed its GPX file.

The run lists the files in both cases. The only way to bring induction fully back in line is `induction import --reset` followed by a full import.

## Supported versions

Tested as of 2026-Dec-12, against one library of each version:

- rubiTrack 6 (`.rubitrack6`): ~5000 activities, exported without errors. rubiTrack's own GPX export of the same library was then imported into induction alongside, and all 3947 tracks induction read from it matched an exported activity by content hash.
- rubiTrack 5 (`.rubitrack5`): the same layout as 6. ~2500 activities, exported without errors.
- rubiTrack 4 (`.rubitrack4`): the same layout as 6. ~1500 activities, exported without errors.
- rubiTrack 3 (`.rubitrack3`): not supported. It keeps every activity record in one file, and the tool stops with an error saying so.

The library format isn't documented by the vendor. What's known about it is in [docs/rubitrack-library-format.md](docs/rubitrack-library-format.md), including which parts are still guesses.

## Development

```
cargo test
```

The tests build small synthetic libraries in a temporary directory. No real activity data is in this repository, and none should be added: a library is somebody's personal location history.

There are two Python scripts in `tools/`, both standard-library only:

- `make_test_library.py`: writes a larger synthetic library with Python's `plistlib` (Handy for trying a whole run, and an import into a scratch induction database, by hand.)
- `rubitrack_decode.py`: the original Python reader for the format (Kept for poking at a library when something looks off.)

## Why

I keep my ride history in rubiTrack, and I wanted all of it in induction with the activity type and equipment as things I can filter on.

rubiTrack's own GPX export gets the tracks across, but it's a pain: one export per activity type, done by hand, which for my library made five files of up to ~6.7GB each. And it leaves out the equipment, the tags, and the activity's UUID. So this reads the library instead.

This is AI-assisted development -- the code, the tests, and most of this README were written with Claude Code, and the library format was worked out the same way.

## License

MIT. See [LICENSE](LICENSE).
