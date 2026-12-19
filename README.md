# rubitrack-export

rubitrack-export exports a [rubiTrack](https://rubitrack.com/) library as one track file per activity (GPX or TCX), with each activity's metadata as JSON and a CSV of all of them.

- It reads the library directly, so rubiTrack doesn't need to be running (or even installed).
- Every activity is exported, named by its rubiTrack UUID: those with a GPS track, those recorded indoors, and those entered by hand.
- Track files carry heart rate, cadence, and power along with the positions. (A GPX file has temperature too, and a TCX file has distance and speed in place of positions.)
- The metadata has the activity type, equipment, tags, route, summary numbers, laps, and weather.
- A second run writes only what's new or was edited in rubiTrack.
- With `--prune`, the files of an activity deleted from rubiTrack are removed.
- With `--induction`, it also writes the CSV which [induction](https://github.com/c0nsumer/induction) (a personal activity heatmap server) takes with `induction import --join`.
- It only reads the library, and never writes to it.

As of 2026-Dec-13 it reads rubiTrack 4, 5, and 6 libraries. rubiTrack 3 isn't supported. These are libraries of rubiTrack for Mac. The iPhone version isn't tested.

## Installing

You'll need a Rust toolchain (1.88 or newer). From a checkout of this repository:

```
cargo install --path .
```

That builds the tool and puts `rubitrack-export` in `~/.cargo/bin`, which rustup adds to your `PATH`.

If you'd rather not install it, build it in place:

```
cargo build --release
```

The binary is then `target/release/rubitrack-export`.

Either way it doesn't need rubiTrack, so it runs on whatever machine the library (or a copy of it) is on.

## Running

```
rubitrack-export [OPTIONS] <LIBRARY> <OUTPUT>
```

- LIBRARY: the rubiTrack library, eg: `Name.rubitrack6` (It's a bundle, so Finder shows it as a single file, but it's a directory.)
- OUTPUT: the directory to write into (It's created if it doesn't exist.)
- `--force`: write every track file again (Without it, files which are up to date are left alone. See "Running it again".)
- `--prune`: delete the files of activities which are no longer in the library (Without it, they're listed and left alone. See "Activities deleted from rubiTrack".)
- `--induction`: also write `induction.csv` and print the import command (See "Importing into induction".)
- `--man <DIR>`: write the man page to `DIR/rubitrack-export.1`, and do nothing else (`DIR` is created if it doesn't exist. It can't be given with any other option or argument. See "Documentation".)
- `-h`, `--help`: print help (`-h` gives a summary, and `--help` the whole text.)
- `-V`, `--version`: print the tool's version and (when built from git) the commit it was built from

Quit rubiTrack before running this, or point it at a copy of the library. It does work with rubiTrack open and idle (an export made that way was identical to one made with it closed). But if rubiTrack saves an edit or imports an activity during a run, the export could read a partially-written file.

When it finishes it prints a count of what it did and the activity types it found.

If an activity can't be exported, the rest still are. Each failure is printed to stderr as `error: <UUID>: <reason>`, and the exit status is 1.

## Documentation

- [Manual](docs/manual.md): every argument and option, the files written, and the exit statuses.
- [rubiTrack 6 library format](docs/rubitrack-library-format.md): how a library is laid out on disk, and which parts are still guesses.

`rubitrack-export --help` prints the full text of the options, and `rubitrack-export -h` a summary. The same text is available as a man page:

```
rubitrack-export --man ~/.local/share/man/man1
man rubitrack-export
```

If `man rubitrack-export` doesn't find the page, `~/.local/share/man` isn't on its search path (`manpath` prints the path). Give `man` the file instead, eg: `man ~/.local/share/man/man1/rubitrack-export.1`.

## What gets written

Each activity gets up to two files, both named by its UUID, and a row in `activities.csv`:

- `<UUID>.json`: the metadata (Every exported activity has one.)
- `<UUID>.gpx`: the track, if any of its points has a valid position
- `<UUID>.tcx`: the track, if none of its points has a valid position (eg: an indoor ride)

An activity with no track at all (eg: entered by hand) has the JSON file only. So does one whose track has no valid position and no time to give a TCX file.

Measurements use SI units where rubiTrack does: metres, seconds, metres per second, watts, joules, and °C; calories are in kcal, rates in per-minute units (bpm, rpm, brpm), humidity in percent, and wind angle in degrees. Times are UTC.

## GPX files

A GPX file has one track with one segment:

- `creator` (on `<gpx>`): the tool's name and version, eg: `rubitrack-export 0.2.1`
- `<name>`: the activity's location (rubiTrack has no separate title field.)
- `<desc>`: the activity's notes
- `<type>`: the display name of the activity type
- Each point: latitude, longitude, elevation, and time (The elevation is rubiTrack's corrected altitude, falling back to the recorded altitude if there isn't one.)
- Each point's `<extensions>`: heart rate, cadence, and temperature in Garmin's TrackPointExtension (`gpxtpx:hr`, `gpxtpx:cad`, `gpxtpx:atemp`), and power in `<power>`

A channel is only written for the points which have it. Points without a position are left out of a GPX file.

## TCX files

A TCX file holds an activity whose track has no positions, which GPX can't. It has one `<Lap>` with every point which has a time:

- `Sport`: `Biking`, `Running`, or `Other`, picked from the name of the activity type (TCX only has those three. The real name is in the JSON.)
- The lap: total time, total distance, max speed, calories, average and max heart rate, and average cadence
- Each point: time, distance, heart rate, cadence, and (in Garmin's ActivityExtension) speed and power
- `<Notes>`: the activity's notes

rubiTrack's own laps aren't written into the TCX file. They're in the JSON.

## Metadata

`<UUID>.json` is one object. A value the library doesn't have is left out, not written as null (except `equipment` and `tags`, which are always present as lists, empty if none). For sensor and physiological metrics (heart rate, cadence, power, energy, calories, TRIMP, respiration rate, TSL, TI, and HRV), zero is treated as unrecorded and omitted. Numeric values are rounded to 3 decimal places.

- `id`: the activity's UUID
- `track_file`: the name of the GPX or TCX file (Left out if there's no track file.)
- `start_time`, `modified_time`: RFC 3339, in UTC
- `time_zone`: the IANA name of the time zone the activity was recorded in, eg: `America/Detroit`
- `activity_type`, `location`, `route`, `notes`: as text
- `equipment`, `tags`: lists of names (An activity can have several of each.)
- `city`, `region`, `country_code`: where the activity started, as rubiTrack looked it up
- `total_distance_m`, `total_time_s`: the whole activity, pauses included (These are rubiTrack's distance and its "Tot. Duration".)
- `active_distance_m`, `active_time_s`: the same with the pauses taken out (The time is rubiTrack's "Act. Duration".)
- `ascent_m`, `descent_m`: both positive (rubiTrack displays the descent as a negative number.)
- `average_speed_mps`, `max_speed_mps` (The average is the active distance over the active time.)
- `average_heart_rate_bpm`, `max_heart_rate_bpm`, `average_cadence_rpm`, `max_cadence_rpm`
- `average_power_w`, `max_power_w`, `energy_j`, `calories_kcal`
- `trimp`, `respiration_rate_brpm`
- `training_stress_level`, `training_intensity`: rubiTrack's "TSL" and "TI"
- `hrv`: rubiTrack's "HRV" (It shows no unit for it, so neither does this.)
- `weather`: `condition`, `temperature_c`, `humidity_percent`, `wind_speed_mps`, `wind_gust_mps`, `wind_angle_deg`, and `uv_index`
- `laps`: a list, each with `number`, `track_start_index`, `track_end_index`, and the same summary numbers as the activity

`activities.csv` has one row per exported activity, with the same values in columns: `id`, `track_file`, `metadata_file`, `start_time`, `time_zone`, the text fields (`activity_type`, `location`, `route`, `equipment`, `tags`, `city`, `region`, `country_code`), the summary numbers, the weather (as `weather_condition`, `weather_temperature_c`, and so on), and `notes` last. Equipment and tags are joined with ", ". `modified_time` and `laps` aren't in the CSV.

The vendor doesn't document any of this. See "What was checked against rubiTrack" for which of these names were compared with what rubiTrack displays.

## Running it again

The output directory is the record of what has been exported. There's no state file or database. For each activity the tool looks for its track file there:

- If there's no track file, the track is read and the file is written. The run counts it as "written".
- If the track file is at least as new as the activity's last edit in rubiTrack, it's left alone, and the track isn't read. The run counts it as "already up to date".
- If the track file is older than the activity's last edit, it's written again. The run counts it as "written again".

The comparison is the track file's modification time against the activity's `modifiedDate`. It looks at dates only, not at what's in the file.

So a second run writes only the new and edited activities, and takes a fraction of the time of the first. Every activity record is still read on every run. A JSON file is written only if what's in it would change, and the CSV is rewritten in full each time.

That means the metadata follows changes which don't touch an activity's record. If an equipment item is renamed in rubiTrack, the next run updates the JSON file and CSV row of every activity which used it, and writes no track file.

## When to use --force

With `--force` the date check is skipped: every track is read and every track file is written again (counted under "written" rather than "written again"), which takes as long as the first run. You'll want it in these cases:

- After upgrading to a version of this tool which writes track files differently (The old files look up to date, as only dates are compared.)
- After renaming an activity type in rubiTrack, if you want the new name in the track files (The JSON files and both CSVs get the new name without it. But the rename doesn't seem to count as an edit of the activities, so the GPX `<type>` and TCX `Sport` keep the old one. Induction doesn't need this: the `activity_type` in `induction.csv` wins over the GPX `<type>`.)
- After a track file was damaged or edited by hand (The edit makes the file newer than the activity, so it would never be replaced.)
- If the modification times in the output directory can't be trusted, eg: after restoring it from a backup

To write a single activity again, delete its track file and run the tool without `--force`.

## Activities deleted from rubiTrack

When an activity is deleted from rubiTrack, its files are still in the output directory, and it no longer has a row in the CSV. The same goes for a track file whose activity lost its track in an edit. Each run lists these files. (If an edit instead switches a track between GPX and TCX, the old file of the other format is removed automatically, even without `--prune`.)

With `--prune` the run also deletes them. There are two limits on that, as deleting the wrong file would be a pain:

- If any activity failed in the run, nothing is deleted. (A record which can't be read isn't a deleted activity, and the run can't always tell which files were its.)
- Only a file named `<UUID>.gpx`, `<UUID>.tcx`, or `<UUID>.json` is looked at. Anything else in the output directory isn't this tool's, so it's neither listed nor deleted.

## Importing into induction

With `--induction` the run also writes `induction.csv`, and ends by printing the command to import with (including `--prune` if `--prune` was given here):

```
induction import /path/to/output --join /path/to/output/induction.csv
```

`induction.csv` has one row per GPX file. Induction draws tracks, so activities without positions aren't in it.

- `filename`: the GPX file (Relative to the CSV, which is what induction expects.)
- `rubitrack_id`: the activity's UUID
- `activity_type`: the display name of the activity type
- `equipment`: the names of the equipment items, joined with ", "
- `location`: the activity's location
- `route`: the route name
- `tags`: the tags, joined with ", "

A cell which induction would read as something other than text is written as a JSON string. (eg: a route named `2024` is the cell `"""2024"""`, as induction would otherwise store it as a number.)

Each column other than `filename` becomes a property in induction. So after import a filter like `equipment like "%Trail bike%"` or `route = "Loop"` works.

Induction normalizes activity types on import. It maps the names it knows (eg: `Biking` becomes `cycling`, `Walking/Hiking` becomes `walking`) and keeps the original in `source_activity_type`. A name it doesn't know, like a custom `Dog Walking` type, passes through as it is.

Induction takes a `<type>` which starts with `Virtual` or `Indoor` as a virtual activity, and imports it with the property `virtual: true`. So a rubiTrack type named `Virtual Ride` is stored as `cycling`, with `virtual: true`. The filter `virtual != true` leaves those out of a heatmap. To keep them out of the database, give induction `import --skip-virtual` on every import: it skips them for that run only, and doesn't remove ones which are already imported.

Keep the output directory in one place. Induction identifies an imported file by its absolute path. If the directory moves, induction reads every file again and counts each as a duplicate of the copy it already has, so nothing is stored twice, but its activities stay under the old paths. After a move, `induction import --reset` followed by a full import is the clean way to bring it back in line.

## Keeping induction in line

As of 2026-Dec-19 this works with induction 1.0.0. A database made by an induction from before 1.0.0 isn't opened by it, so start a new database and run the import again.

Run this tool, then the import it prints, as often as you like:

```
rubitrack-export Name.rubitrack6 /path/to/output --induction --prune
induction import /path/to/output --join /path/to/output/induction.csv --prune
```

Induction then follows what changed in rubiTrack:

- A new activity: its GPX file is new, so induction imports it.
- An edited activity: its GPX file is written again, and induction reads a file again if its content has changed. The copy it had is replaced.
- A change to the properties only (eg: an equipment item was renamed): the GPX file is untouched, but its row in `induction.csv` is different. Induction compares the rows when it's given `--join`, and gives the activity the new row's properties.
- A deleted activity: `--prune` here deletes its files, and `--prune` on the import removes the activities whose files are gone.

Induction's `--prune` only removes activities which were imported from files under the directory it's given. It refuses, and removes nothing, if that directory is missing or has no activity files in it (eg: a disk which isn't mounted).

`--force` here doesn't make induction do any work. The files it writes again have the same content, and induction only reads a file again if the content is different. The exception is after an upgrade of this tool: every file then names the new version in `creator`, so induction reads them all again, and ends up with the same activities.

Leave `--join` on every import. Without it induction keeps the properties each activity already has, so a renamed equipment item wouldn't reach it.

## Supported versions

Tested as of 2026-Dec-13, against one library of each version:

- rubiTrack 6 (`.rubitrack6`): ~5000 activities, exported without errors.
- rubiTrack 5 (`.rubitrack5`): the same layout as 6. ~2500 activities, exported without errors.
- rubiTrack 4 (`.rubitrack4`): the same layout as 6. ~1500 activities, exported without errors.
- rubiTrack 3 (`.rubitrack3`): not supported. It keeps every activity record in one file, and the tool stops with an error saying so.
- rubiTrack for iPhone: not tested. All of the libraries above are from rubiTrack for Mac.

The library format isn't documented by the vendor. What's known about it is in [docs/rubitrack-library-format.md](docs/rubitrack-library-format.md), including which parts are still guesses.

## What was checked against rubiTrack

The names in the metadata are my reading of the library. As of 2026-Dec-13 these were compared with what rubiTrack 6 displays for the same activity, and match:

- `active_time_s` and `total_time_s` ("Act. Duration" and "Tot. Duration")
- `total_distance_m` (the distance rubiTrack displays with "Original Device Data" unchecked)
- `average_speed_mps`, `ascent_m`, `descent_m`, `calories_kcal`, `energy_j`, and `trimp`
- `training_stress_level` and `training_intensity` ("TSL" and "TI")
- `wind_speed_mps` (rubiTrack shows it as "WSpd" in mph, and the library's value is that in m/s.)

These weren't checked, as rubiTrack doesn't display them anywhere I could find:

- `active_distance_m`: I believe it's the distance with the pauses taken out. In my library it's never more than `total_distance_m`, and the average speed is always this over `active_time_s`.
- `wind_gust_mps`: I'm assuming the same unit as the wind speed.
- `respiration_rate_brpm`: the library's number as it is.

The rest aren't in either list: `max_speed_mps`, the heart rate, cadence, and power numbers, `hrv`, and the weather's temperature, humidity, wind angle, and UV index. Each is the library's field of the same name (eg: `nmaxHeartrate` for `max_heart_rate_bpm`), as it is.

A few things the library has aren't exported, as I don't know what they mean well enough to name them: pedal balance, the best efforts, and a flag which mostly (but not always) marks an activity entered by hand.

## Development

```
cargo test
```

The tests build small synthetic libraries in a temporary directory. No real activity data is in this repository, and none should be added: a library is somebody's personal location history.

There are two Python scripts in `tools/`, both standard-library only:

- `make_test_library.py`: writes a larger synthetic library with Python's `plistlib` (Handy for trying a whole run by hand.)
- `rubitrack_decode.py`: the original Python reader for the format (Kept for poking at a library when something looks off.)

## Why

I keep my ride history in rubiTrack, and I wanted all of it out in files that other things can read, with the activity type and equipment along with the tracks.

rubiTrack's own GPX export gets the tracks across, but it's a pain: one export per activity type, done by hand, which for my library made five files of up to ~6.7GB each. And it leaves out the equipment, the tags, and the activity's UUID. So this reads the library instead.

It started as an exporter for induction only, which is why that has its own flag.

## AI disclosure

This is AI-assisted development -- the code, the tests, and most of the documentation were written with Claude Code, and the library format was worked out the same way.

## License

MIT. See [LICENSE](LICENSE).
