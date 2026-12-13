//! The export: library in, a directory of GPX files and one CSV out.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};

use crate::gpx;
use crate::library::{Activity, Library};

/// Name of the metadata file, for `induction import --join`.
pub const CSV_NAME: &str = "activities.csv";

/// Separates the names in a cell holding several (equipment, tags).
const LIST_SEPARATOR: &str = ", ";

#[derive(Clone)]
pub struct Options {
    pub library: PathBuf,
    pub output: PathBuf,
    /// Write every GPX file again, whether or not it's up to date.
    pub force: bool,
    /// Delete the GPX files of activities which are no longer exported.
    pub prune: bool,
}

/// What a run did.
#[derive(Debug, Default)]
pub struct Report {
    /// Activities in the library.
    pub total: usize,
    /// GPX files written for the first time (or again, with `force`).
    pub written: usize,
    /// UUIDs whose GPX existed and was older than the activity's last edit.
    pub updated: Vec<String>,
    /// GPX files left alone because they're up to date.
    pub unchanged: usize,
    /// Activities with no track file.
    pub no_track: usize,
    /// Activities whose track has no point with a position.
    pub no_coordinates: usize,
    /// UUID and error of each activity which couldn't be exported.
    pub failed: Vec<(String, String)>,
    /// GPX files in the output directory which are no longer exported, and
    /// are still there after this run. The file of an activity which failed
    /// isn't one of these: nothing is known about it this time.
    pub orphans: Vec<String>,
    /// GPX files which were no longer exported, and which `prune` deleted.
    pub pruned: Vec<String>,
    /// Exported activities by activity type name.
    pub types: BTreeMap<String, usize>,
}

impl Report {
    /// Activities which have a GPX file and a CSV row after this run.
    pub fn exported(&self) -> usize {
        self.written + self.updated.len() + self.unchanged
    }
}

enum Outcome {
    Written,
    Updated,
    Unchanged,
    NoTrack,
    NoCoordinates,
}

pub fn run(options: &Options) -> Result<Report> {
    let library = Library::open(&options.library)?;
    let out = &options.output;
    fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;

    let csv_tmp = out.join(format!("{CSV_NAME}.tmp"));
    let mut csv = csv::Writer::from_path(&csv_tmp)
        .with_context(|| format!("creating {}", csv_tmp.display()))?;
    csv.write_record([
        "filename",
        "rubitrack_id",
        "activity_type",
        "equipment",
        "location",
        "route",
        "tags",
    ])?;

    let mut report = Report::default();
    let mut exported = HashSet::new();
    for id in library.activity_ids()? {
        report.total += 1;
        // The UUID becomes a file name, so it mustn't be able to name
        // anything outside the output directory.
        if id.len() < 3 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            report.failed.push((id, "not a valid activity identifier".into()));
            continue;
        }
        let (activity, outcome) = match export(&library, &id, out, options.force) {
            Ok(done) => done,
            Err(error) => {
                report.failed.push((id, format!("{error:#}")));
                continue;
            }
        };
        match outcome {
            Outcome::NoTrack => report.no_track += 1,
            Outcome::NoCoordinates => report.no_coordinates += 1,
            Outcome::Written => report.written += 1,
            Outcome::Unchanged => report.unchanged += 1,
            Outcome::Updated => report.updated.push(id.clone()),
        }
        if matches!(outcome, Outcome::NoTrack | Outcome::NoCoordinates) {
            continue;
        }

        let type_name = activity.activity_type.clone().unwrap_or_default();
        *report.types.entry(type_name.clone()).or_default() += 1;
        csv.write_record([
            cell(&file_name(&id)),
            cell(&id),
            cell(&type_name),
            cell(&activity.equipment.join(LIST_SEPARATOR)),
            cell(activity.location.as_deref().unwrap_or_default()),
            cell(activity.route.as_deref().unwrap_or_default()),
            cell(&activity.tags.join(LIST_SEPARATOR)),
        ])?;
        exported.insert(file_name(&id));
    }

    csv.flush()?;
    drop(csv);
    fs::rename(&csv_tmp, out.join(CSV_NAME))?;

    // An activity which failed has no CSV row, but that doesn't mean it was
    // deleted, so its GPX file (if it has one) is left out of this.
    let failed: HashSet<String> = report.failed.iter().map(|(id, _)| file_name(id)).collect();
    for entry in fs::read_dir(out)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".gpx")
            && entry.file_type()?.is_file()
            && !exported.contains(&name)
            && !failed.contains(&name)
        {
            report.orphans.push(name);
        }
    }
    report.orphans.sort();

    // Nothing is deleted in a run where anything failed: an activity ID
    // which couldn't be read at all can't be matched to its file. And only
    // files this tool could have written are deleted.
    if options.prune && report.failed.is_empty() {
        let (prune, keep) = std::mem::take(&mut report.orphans)
            .into_iter()
            .partition(|name| name.strip_suffix(".gpx").is_some_and(is_uuid));
        report.orphans = keep;
        for name in prune {
            let path = out.join(&name);
            fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
            report.pruned.push(name);
        }
    }
    Ok(report)
}

/// Whether this has the form of a UUID: 8-4-4-4-12 hexadecimal digits.
fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn file_name(id: &str) -> String {
    format!("{id}.gpx")
}

fn export(library: &Library, id: &str, out: &Path, force: bool) -> Result<(Activity, Outcome)> {
    let activity = library.activity(id)?;
    if !library.has_track(id) {
        return Ok((activity, Outcome::NoTrack));
    }

    let path = out.join(file_name(id));
    let exported_at = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64());
    if let Some(exported_at) = exported_at
        && !force
        && activity.modified.is_none_or(|edited| edited <= exported_at)
    {
        return Ok((activity, Outcome::Unchanged));
    }

    let points = library.track(id)?;
    if points.is_empty() {
        return Ok((activity, Outcome::NoCoordinates));
    }

    // Written under another name and then renamed, so that a run which is
    // interrupted can't leave half a file which looks up to date.
    let tmp = out.join(format!("{id}.gpx.tmp"));
    let mut file = BufWriter::new(File::create(&tmp)?);
    gpx::write(&mut file, &activity, &points)?;
    file.flush()?;
    drop(file);
    fs::rename(&tmp, &path)?;

    let outcome = if exported_at.is_some() && !force { Outcome::Updated } else { Outcome::Written };
    Ok((activity, outcome))
}

/// A CSV cell which induction will read back as this exact string.
///
/// Induction stores a cell which parses as JSON as that JSON value: a location
/// named `2024` would become a number, and one named `null` would vanish.
/// Such a value is written as a JSON string instead, which parses back to
/// the text. Anything else is written as it is.
fn cell(text: &str) -> String {
    if serde_json::from_str::<serde_json::Value>(text).is_ok() {
        serde_json::Value::String(text.to_owned()).to_string()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::archive::NS_EPOCH;
    use crate::testutil::{Act, Pt, write_activity, write_ids, write_library};

    const RIDE: &str = "0A1B2C3D-0000-4000-8000-000000000001";
    const WALK: &str = "1A1B2C3D-0000-4000-8000-000000000002";
    const INDOOR: &str = "2A1B2C3D-0000-4000-8000-000000000003";
    const MANUAL: &str = "3A1B2C3D-0000-4000-8000-000000000004";
    const CUSTOM_TYPE: &str = "9F9F9F9F-0000-4000-8000-00000000000A";

    fn acts() -> Vec<Act> {
        let mut ride = Act::new(RIDE, "Biking");
        ride.location = Some("Harbor, north \"loop\"");
        ride.route = Some("2024");
        ride.tags = vec!["wet", "night"];
        ride.equipment = vec!["E1", "E2"];
        ride.notes = Some("Felt fine.");

        let walk = Act::new(WALK, CUSTOM_TYPE);

        let mut indoor = Act::new(INDOOR, "Biking");
        indoor.track = Some(vec![Pt { seconds: 0.0, position: None, altitude: 0.0 }; 4]);

        let mut manual = Act::new(MANUAL, "Biking");
        manual.track = None;

        vec![ride, walk, indoor, manual]
    }

    fn setup() -> (tempfile::TempDir, Options) {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("Test.rubitrack6");
        write_library(
            &library,
            &[("Biking", "Biking"), (CUSTOM_TYPE, "Dog Walking")],
            &[("E1", "Trail bike"), ("E2", "Helmet")],
            &acts(),
        );
        let options = Options { library, output: dir.path().join("out"), force: false, prune: false };
        (dir, options)
    }

    fn csv_rows(options: &Options) -> Vec<Vec<String>> {
        csv::ReaderBuilder::new()
            .has_headers(false)
            .from_path(options.output.join(CSV_NAME))
            .unwrap()
            .records()
            .map(|r| r.unwrap().iter().map(str::to_owned).collect())
            .collect()
    }

    /// Set the time a GPX file appears to have been exported at.
    fn set_exported_at(options: &Options, id: &str, ns_seconds: f64) {
        let time = UNIX_EPOCH + Duration::from_secs_f64(NS_EPOCH + ns_seconds);
        let file = File::options().write(true).open(options.output.join(file_name(id))).unwrap();
        file.set_modified(time).unwrap();
    }

    #[test]
    fn exports_activities_which_have_coordinates() {
        let (_dir, options) = setup();
        let report = run(&options).unwrap();

        assert_eq!(report.total, 4);
        assert_eq!(report.written, 2);
        assert_eq!(report.no_coordinates, 1);
        assert_eq!(report.no_track, 1);
        assert_eq!(report.exported(), 2);
        assert!(report.failed.is_empty() && report.orphans.is_empty() && report.updated.is_empty());
        assert_eq!(report.types, BTreeMap::from([("Biking".into(), 1), ("Dog Walking".into(), 1)]));

        let mut files: Vec<_> = fs::read_dir(&options.output)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        assert_eq!(files, [file_name(RIDE), file_name(WALK), CSV_NAME.to_owned()]);

        let gpx = fs::read_to_string(options.output.join(file_name(RIDE))).unwrap();
        assert!(gpx.contains("<name>Harbor, north \"loop\"</name>"));
        assert!(gpx.contains("<desc>Felt fine.</desc>"));
        assert!(gpx.contains("<type>Biking</type>"));
        assert_eq!(gpx.matches("<trkpt ").count(), 5);
        assert_eq!(gpx.matches("<trkseg>").count(), 1);
        assert!(gpx.contains(
            r#"<trkpt lat="10.00010000" lon="20.00020000"><ele>101.0</ele><time>2023-03-08T20:26:41Z</time></trkpt>"#
        ));

        assert_eq!(
            csv_rows(&options),
            [
                vec!["filename", "rubitrack_id", "activity_type", "equipment", "location", "route", "tags"],
                vec![
                    &file_name(RIDE),
                    RIDE,
                    "Biking",
                    "Trail bike, Helmet",
                    "Harbor, north \"loop\"",
                    // Would otherwise reach induction as the number 2024.
                    "\"2024\"",
                    "wet, night"
                ],
                vec![&file_name(WALK), WALK, "Dog Walking", "", "", "", ""],
            ]
        );
    }

    #[test]
    fn a_second_run_writes_nothing() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        let path = options.output.join(file_name(RIDE));
        let before = fs::metadata(&path).unwrap().modified().unwrap();

        let report = run(&options).unwrap();
        assert_eq!((report.written, report.unchanged), (0, 2));
        assert!(report.updated.is_empty());
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
        assert_eq!(csv_rows(&options).len(), 3);
    }

    #[test]
    fn a_new_activity_is_the_only_one_written() {
        let (_dir, options) = setup();
        run(&options).unwrap();

        const NEW: &str = "4A1B2C3D-0000-4000-8000-000000000005";
        write_activity(&options.library, &Act::new(NEW, "Biking"));
        write_ids(&options.library, &[RIDE, WALK, INDOOR, MANUAL, NEW]);

        let report = run(&options).unwrap();
        assert_eq!((report.total, report.written, report.unchanged), (5, 1, 2));
        assert!(options.output.join(file_name(NEW)).is_file());
        assert_eq!(csv_rows(&options).len(), 4);
    }

    #[test]
    fn an_edited_activity_is_written_again() {
        let (_dir, options) = setup();
        run(&options).unwrap();

        // Exported before the edit, which `Act::new` puts at 700,000,500.
        set_exported_at(&options, RIDE, 700_000_400.0);
        let mut ride = acts().remove(0);
        ride.location = Some("Renamed");
        write_activity(&options.library, &ride);

        let report = run(&options).unwrap();
        assert_eq!(report.updated, [RIDE]);
        assert_eq!((report.written, report.unchanged), (0, 1));
        let gpx = fs::read_to_string(options.output.join(file_name(RIDE))).unwrap();
        assert!(gpx.contains("<name>Renamed</name>"));
        assert_eq!(csv_rows(&options)[1][4], "Renamed");

        // And the run after that sees nothing to do.
        assert_eq!(run(&options).unwrap().unchanged, 2);
    }

    #[test]
    fn force_writes_everything_again() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        fs::write(options.output.join(file_name(WALK)), "stale").unwrap();

        let report = run(&Options { force: true, ..options }).unwrap();
        assert_eq!((report.written, report.unchanged), (2, 0));
    }

    #[test]
    fn a_deleted_activity_is_reported_and_kept() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        write_ids(&options.library, &[RIDE, INDOOR, MANUAL]);

        let report = run(&options).unwrap();
        assert_eq!(report.orphans, [file_name(WALK)]);
        assert!(options.output.join(file_name(WALK)).is_file());
        assert_eq!(csv_rows(&options).len(), 2);
    }

    #[test]
    fn prune_deletes_the_file_of_a_deleted_activity() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        write_ids(&options.library, &[RIDE, INDOOR, MANUAL]);
        // Not this tool's, so not this tool's to delete.
        fs::write(options.output.join("notes.gpx"), "mine").unwrap();
        fs::create_dir(options.output.join(format!("{MANUAL}.gpx"))).unwrap();

        let report = run(&Options { prune: true, ..options.clone() }).unwrap();
        assert_eq!(report.pruned, [file_name(WALK)]);
        assert_eq!(report.orphans, ["notes.gpx"]);
        assert!(!options.output.join(file_name(WALK)).exists());
        assert!(options.output.join(file_name(RIDE)).is_file());
        assert!(options.output.join("notes.gpx").is_file());
        assert_eq!(csv_rows(&options).len(), 2);

        // And there's nothing left for the next run to remove.
        let report = run(&Options { prune: true, ..options }).unwrap();
        assert!(report.pruned.is_empty());
        assert_eq!(report.unchanged, 1);
    }

    #[test]
    fn prune_deletes_nothing_when_an_activity_failed() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        // The walk is deleted, and the ride's record can no longer be read.
        write_ids(&options.library, &[RIDE, INDOOR, MANUAL]);
        let record = options.library.join("activities/0/A/1").join(RIDE);
        assert!(record.is_file());
        fs::write(record, b"bplist00 but not really").unwrap();

        let report = run(&Options { prune: true, ..options.clone() }).unwrap();
        assert!(report.pruned.is_empty());
        // The ride failed, so it isn't known to be gone. The walk is.
        assert_eq!(report.orphans, [file_name(WALK)]);
        assert!(options.output.join(file_name(WALK)).is_file());
        assert!(options.output.join(file_name(RIDE)).is_file());
    }

    #[test]
    fn recognizes_a_uuid() {
        assert!(is_uuid(RIDE));
        assert!(is_uuid("0a1b2c3d-0000-4000-8000-00000000000f"));
        for not in ["", "notes", "5A1B2C3D-gone", "0A1B2C3D-0000-4000-8000-00000000000G", "0A1B2C3D00000-4000-8000-000000000001"] {
            assert!(!is_uuid(not), "{not}");
        }
    }

    #[test]
    fn a_damaged_activity_doesnt_stop_the_rest() {
        let (_dir, options) = setup();
        let record = options.library.join("activities/1/A/1").join(WALK);
        fs::write(record, b"bplist00 but not really").unwrap();
        write_ids(&options.library, &[RIDE, WALK, "../../escape", "5A1B2C3D-gone"]);

        let report = run(&options).unwrap();
        assert_eq!(report.written, 1);
        let failed: Vec<_> = report.failed.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(failed, [WALK, "../../escape", "5A1B2C3D-gone"]);
        assert!(!options.output.join(file_name(WALK)).exists());
    }

    #[test]
    fn cells_survive_inductions_json_parsing() {
        for plain in ["Trail bike", "wet, night", "12 Mile Rd", "Dog Walking", "", "-"] {
            assert_eq!(cell(plain), plain);
        }
        assert_eq!(cell("2024"), "\"2024\"");
        assert_eq!(cell("true"), "\"true\"");
        assert_eq!(cell("null"), "\"null\"");
        assert_eq!(cell(" 12.5 "), "\" 12.5 \"");
        assert_eq!(cell("\"quoted\""), r#""\"quoted\"""#);
        assert_eq!(cell("[1]"), "\"[1]\"");
    }
}
