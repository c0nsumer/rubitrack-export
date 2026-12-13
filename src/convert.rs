//! The export: library in, a directory of track files and metadata out.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};

use crate::library::{Activity, Library};
use crate::{gpx, meta, tcx};

/// Name of the CSV which has every exported activity.
pub const CSV_NAME: &str = "activities.csv";

/// Name of the CSV for `induction import --join`.
pub const INDUCTION_CSV_NAME: &str = "induction.csv";

#[derive(Clone)]
pub struct Options {
    pub library: PathBuf,
    pub output: PathBuf,
    /// Write every track file again, whether or not it's up to date.
    pub force: bool,
    /// Delete the files of activities which are no longer in the library.
    pub prune: bool,
    /// Also write the CSV for `induction import --join`.
    pub induction: bool,
}

/// What a run did.
#[derive(Debug, Default)]
pub struct Report {
    /// Activities in the library.
    pub total: usize,
    /// Track files written for the first time (or again, with `force`).
    pub written: usize,
    /// Track files which existed and were older than the activity's last
    /// edit, so were written again.
    pub updated: Vec<String>,
    /// Track files left alone because they're up to date.
    pub unchanged: usize,
    /// Exported activities which have a GPX file.
    pub gpx: usize,
    /// Exported activities which have a TCX file (a track without positions).
    pub tcx: usize,
    /// Exported activities which have metadata only (no track to write).
    pub metadata_only: usize,
    /// UUID and error of each activity which couldn't be exported.
    pub failed: Vec<(String, String)>,
    /// Files in the output directory named like this tool's, which belong
    /// to no activity exported by this run, and are still there after it.
    /// The files of an activity which failed aren't among these: nothing is
    /// known about it this time.
    pub orphans: Vec<String>,
    /// Such files which `prune` deleted.
    pub pruned: Vec<String>,
    /// Exported activities by activity type name.
    pub types: BTreeMap<String, usize>,
}

impl Report {
    /// Activities which have a metadata file and a CSV row after this run.
    pub fn exported(&self) -> usize {
        self.gpx + self.tcx + self.metadata_only
    }
}

/// The kind of file an activity's track is written as.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Gpx,
    Tcx,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Gpx, Kind::Tcx];

    fn extension(self) -> &'static str {
        match self {
            Kind::Gpx => "gpx",
            Kind::Tcx => "tcx",
        }
    }
}

/// What happened to an activity's track file.
enum Outcome {
    Written,
    Updated,
    Unchanged,
}

fn csv_writer(path: &Path) -> Result<csv::Writer<File>> {
    csv::Writer::from_path(path).with_context(|| format!("creating {}", path.display()))
}

pub fn run(options: &Options) -> Result<Report> {
    let library = Library::open(&options.library)?;
    let out = &options.output;
    fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;

    let tmp = |name: &str| out.join(format!("{name}.tmp"));
    let mut csv = csv_writer(&tmp(CSV_NAME))?;
    csv.write_record(meta::csv_header())?;
    let mut induction_csv = match options.induction {
        true => Some(csv_writer(&tmp(INDUCTION_CSV_NAME))?),
        false => None,
    };
    if let Some(csv) = &mut induction_csv {
        csv.write_record(meta::INDUCTION_HEADER)?;
    }

    let mut report = Report::default();
    // The files which belong to an activity this run exported.
    let mut expected = HashSet::new();
    for id in library.activity_ids()? {
        report.total += 1;
        // The UUID becomes a file name, so it mustn't be able to name
        // anything outside the output directory.
        if id.len() < 3 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            report.failed.push((id, "not a valid activity identifier".into()));
            continue;
        }
        let (activity, track) = match export(&library, &id, out, options.force) {
            Ok(done) => done,
            Err(error) => {
                report.failed.push((id, format!("{error:#}")));
                continue;
            }
        };
        let track_file = track.as_ref().map(|(kind, _)| file_name(&id, kind.extension()));
        match &track {
            None => report.metadata_only += 1,
            Some((Kind::Gpx, _)) => report.gpx += 1,
            Some((Kind::Tcx, _)) => report.tcx += 1,
        }
        match (&track, &track_file) {
            (Some((_, Outcome::Written)), _) => report.written += 1,
            (Some((_, Outcome::Unchanged)), _) => report.unchanged += 1,
            (Some((_, Outcome::Updated)), Some(name)) => report.updated.push(name.clone()),
            _ => {}
        }
        *report.types.entry(activity.activity_type.clone().unwrap_or_default()).or_default() += 1;

        let metadata_file = file_name(&id, "json");
        csv.write_record(meta::csv_row(&activity, track_file.as_deref(), &metadata_file))?;
        // Induction draws tracks, so it's only told about the files which
        // have positions.
        if let (Some(csv), Some((Kind::Gpx, _)), Some(name)) = (&mut induction_csv, &track, &track_file) {
            csv.write_record(meta::induction_row(&activity, name))?;
        }
        expected.insert(metadata_file);
        expected.extend(track_file);
    }

    csv.flush()?;
    drop(csv);
    fs::rename(tmp(CSV_NAME), out.join(CSV_NAME))?;
    if let Some(mut csv) = induction_csv {
        csv.flush()?;
        drop(csv);
        fs::rename(tmp(INDUCTION_CSV_NAME), out.join(INDUCTION_CSV_NAME))?;
    }

    // Only a file this tool could have written is looked at: `<UUID>` with
    // one of its extensions. And an activity which failed isn't known to be
    // gone from the library, so its files are left out of this.
    let failed: HashSet<&str> = report.failed.iter().map(|(id, _)| id.as_str()).collect();
    for entry in fs::read_dir(out)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((stem, extension)) = name.rsplit_once('.') else { continue };
        if is_uuid(stem)
            && ["gpx", "tcx", "json"].contains(&extension)
            && entry.file_type()?.is_file()
            && !expected.contains(&name)
            && !failed.contains(stem)
        {
            report.orphans.push(name);
        }
    }
    report.orphans.sort();

    // Nothing is deleted in a run where anything failed: an activity ID
    // which couldn't be read at all can't be matched to its files.
    if options.prune && report.failed.is_empty() {
        for name in std::mem::take(&mut report.orphans) {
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

fn file_name(id: &str, extension: &str) -> String {
    format!("{id}.{extension}")
}

/// When the file was last written, as a Unix time. `None` if it isn't there.
fn modified(path: &Path) -> Option<f64> {
    let time = fs::metadata(path).and_then(|m| m.modified()).ok()?;
    time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs_f64())
}

/// Write a file under another name and then rename it, so that a run which
/// is interrupted can't leave half a file which looks up to date.
fn write_file(path: &Path, write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>) -> Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let mut file = BufWriter::new(File::create(&tmp)?);
    write(&mut file)?;
    file.flush()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Export one activity: its track file, if it has a track and the file
/// isn't up to date, and its metadata file, if that would change.
fn export(library: &Library, id: &str, out: &Path, force: bool) -> Result<(Activity, Option<(Kind, Outcome)>)> {
    let activity = library.activity(id)?;
    let track = match library.has_track(id) {
        true => export_track(library, &activity, out, force)?,
        false => None,
    };

    // The metadata is small and already read, so it's compared rather than
    // dated: the file is only written if what's in it would change.
    let track_file = track.as_ref().map(|(kind, _)| file_name(id, kind.extension()));
    let mut json = serde_json::to_string_pretty(&meta::json(&activity, track_file.as_deref()))?;
    json.push('\n');
    let path = out.join(file_name(id, "json"));
    if fs::read(&path).ok().as_deref() != Some(json.as_bytes()) {
        write_file(&path, |file| file.write_all(json.as_bytes()))?;
    }
    Ok((activity, track))
}

/// `None` if the track has nothing which can be written: no point with a
/// position, and none with a time either.
fn export_track(library: &Library, activity: &Activity, out: &Path, force: bool) -> Result<Option<(Kind, Outcome)>> {
    let path = |kind: Kind| out.join(file_name(&activity.id, kind.extension()));
    let existing = Kind::ALL.into_iter().find_map(|kind| Some((kind, modified(&path(kind))?)));
    // The comparison is of dates only: the file against the activity's last
    // edit in rubiTrack. The track isn't read to make it.
    if let Some((kind, exported_at)) = existing
        && !force
        && activity.modified.is_none_or(|edited| edited <= exported_at)
    {
        return Ok(Some((kind, Outcome::Unchanged)));
    }

    let points = library.track(&activity.id)?;
    let kind = if points.iter().any(|p| p.position.is_some()) {
        write_file(&path(Kind::Gpx), |file| gpx::write(file, activity, &points))?;
        Kind::Gpx
    } else if let Some(start) = tcx::start(activity, &points) {
        write_file(&path(Kind::Tcx), |file| tcx::write(file, activity, &points, &start))?;
        Kind::Tcx
    } else {
        return Ok(None);
    };
    // An edit can take the positions out of a track, or put them in. The
    // file of the other kind is then stale.
    for other in Kind::ALL {
        if other != kind {
            let _ = fs::remove_file(path(other));
        }
    }
    let outcome = if existing.is_some() && !force { Outcome::Updated } else { Outcome::Written };
    Ok(Some((kind, outcome)))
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
        let options =
            Options { library, output: dir.path().join("out"), force: false, prune: false, induction: true };
        (dir, options)
    }

    fn csv_rows(options: &Options, name: &str) -> Vec<Vec<String>> {
        csv::ReaderBuilder::new()
            .has_headers(false)
            .from_path(options.output.join(name))
            .unwrap()
            .records()
            .map(|r| r.unwrap().iter().map(str::to_owned).collect())
            .collect()
    }

    fn files(options: &Options) -> Vec<String> {
        let mut files: Vec<_> = fs::read_dir(&options.output)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        files
    }

    fn gpx_name(id: &str) -> String {
        file_name(id, "gpx")
    }

    /// Set the time a file appears to have been written at.
    fn set_exported_at(options: &Options, name: &str, ns_seconds: f64) {
        let time = UNIX_EPOCH + Duration::from_secs_f64(NS_EPOCH + ns_seconds);
        let file = File::options().write(true).open(options.output.join(name)).unwrap();
        file.set_modified(time).unwrap();
    }

    #[test]
    fn exports_every_activity() {
        let (_dir, options) = setup();
        let report = run(&options).unwrap();

        assert_eq!(report.total, 4);
        assert_eq!((report.gpx, report.tcx, report.metadata_only), (2, 1, 1));
        assert_eq!((report.written, report.unchanged), (3, 0));
        assert_eq!(report.exported(), 4);
        assert!(report.failed.is_empty() && report.orphans.is_empty() && report.updated.is_empty());
        assert_eq!(report.types, BTreeMap::from([("Biking".into(), 3), ("Dog Walking".into(), 1)]));

        let mut expected = vec![
            gpx_name(RIDE),
            file_name(RIDE, "json"),
            gpx_name(WALK),
            file_name(WALK, "json"),
            file_name(INDOOR, "tcx"),
            file_name(INDOOR, "json"),
            file_name(MANUAL, "json"),
            CSV_NAME.to_owned(),
            INDUCTION_CSV_NAME.to_owned(),
        ];
        expected.sort();
        assert_eq!(files(&options), expected);

        let gpx = fs::read_to_string(options.output.join(gpx_name(RIDE))).unwrap();
        assert!(gpx.contains("<name>Harbor, north \"loop\"</name>"));
        assert!(gpx.contains("<desc>Felt fine.</desc>"));
        assert!(gpx.contains("<type>Biking</type>"));
        assert_eq!(gpx.matches("<trkpt ").count(), 5);
        assert_eq!(gpx.matches("<trkseg>").count(), 1);
        assert!(gpx.contains(concat!(
            r#"<trkpt lat="10.00010000" lon="20.00020000"><ele>101.0</ele><time>2023-03-08T20:26:41Z</time>"#,
            "<extensions><power>200</power><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp>",
            "<gpxtpx:hr>140</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions></trkpt>"
        )));

        let tcx = fs::read_to_string(options.output.join(file_name(INDOOR, "tcx"))).unwrap();
        assert_eq!(tcx.matches("<Trackpoint>").count(), 4);
        assert!(tcx.contains(r#"<Activity Sport="Biking">"#) && !tcx.contains("<Position>"));

        let json = fs::read_to_string(options.output.join(file_name(RIDE, "json"))).unwrap();
        let json: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(json["id"], RIDE);
        assert_eq!(json["track_file"], gpx_name(RIDE));
        assert_eq!(json["equipment"], serde_json::json!(["Trail bike", "Helmet"]));
        assert_eq!(json["total_time_s"], 120.0);
        assert_eq!(json["total_distance_m"], 1300.0);
        let json = fs::read_to_string(options.output.join(file_name(MANUAL, "json"))).unwrap();
        assert!(!json.contains("track_file"));

        let rows = csv_rows(&options, CSV_NAME);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0][..3], ["id", "track_file", "metadata_file"]);
        assert_eq!(rows[1][..3], [RIDE.to_owned(), gpx_name(RIDE), file_name(RIDE, "json")]);
        assert_eq!(rows[3][..3], [INDOOR.to_owned(), file_name(INDOOR, "tcx"), file_name(INDOOR, "json")]);
        assert_eq!(rows[4][..3], [MANUAL.to_owned(), String::new(), file_name(MANUAL, "json")]);

        // Only the activities with positions are in the CSV for induction.
        assert_eq!(
            csv_rows(&options, INDUCTION_CSV_NAME),
            [
                vec!["filename", "rubitrack_id", "activity_type", "equipment", "location", "route", "tags"],
                vec![
                    &gpx_name(RIDE),
                    RIDE,
                    "Biking",
                    "Trail bike, Helmet",
                    "Harbor, north \"loop\"",
                    // Would otherwise reach induction as the number 2024.
                    "\"2024\"",
                    "wet, night"
                ],
                vec![&gpx_name(WALK), WALK, "Dog Walking", "", "", "", ""],
            ]
        );
    }

    #[test]
    fn the_induction_csv_is_only_written_when_asked_for() {
        let (_dir, options) = setup();
        run(&Options { induction: false, ..options.clone() }).unwrap();
        assert!(options.output.join(CSV_NAME).is_file());
        assert!(!options.output.join(INDUCTION_CSV_NAME).exists());
    }

    #[test]
    fn a_second_run_writes_nothing() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        let modified = |options: &Options| -> Vec<_> {
            files(options)
                .iter()
                .filter(|name| !name.ends_with(".csv"))
                .map(|name| fs::metadata(options.output.join(name)).unwrap().modified().unwrap())
                .collect()
        };
        let before = modified(&options);

        let report = run(&options).unwrap();
        assert_eq!((report.written, report.unchanged), (0, 3));
        assert_eq!((report.gpx, report.tcx, report.metadata_only), (2, 1, 1));
        assert!(report.updated.is_empty() && report.orphans.is_empty());
        assert_eq!(modified(&options), before);
        assert_eq!(csv_rows(&options, CSV_NAME).len(), 5);
    }

    #[test]
    fn a_new_activity_is_the_only_one_written() {
        let (_dir, options) = setup();
        run(&options).unwrap();

        const NEW: &str = "4A1B2C3D-0000-4000-8000-000000000005";
        write_activity(&options.library, &Act::new(NEW, "Biking"));
        write_ids(&options.library, &[RIDE, WALK, INDOOR, MANUAL, NEW]);

        let report = run(&options).unwrap();
        assert_eq!((report.total, report.written, report.unchanged), (5, 1, 3));
        assert!(options.output.join(gpx_name(NEW)).is_file());
        assert_eq!(csv_rows(&options, INDUCTION_CSV_NAME).len(), 4);
    }

    #[test]
    fn an_edited_activity_is_written_again() {
        let (_dir, options) = setup();
        run(&options).unwrap();

        // Exported before the edit, which `Act::new` puts at 700,000,500.
        set_exported_at(&options, &gpx_name(RIDE), 700_000_400.0);
        let mut ride = acts().remove(0);
        ride.location = Some("Renamed");
        write_activity(&options.library, &ride);

        let report = run(&options).unwrap();
        assert_eq!(report.updated, [gpx_name(RIDE)]);
        assert_eq!((report.written, report.unchanged), (0, 2));
        let gpx = fs::read_to_string(options.output.join(gpx_name(RIDE))).unwrap();
        assert!(gpx.contains("<name>Renamed</name>"));
        assert_eq!(csv_rows(&options, INDUCTION_CSV_NAME)[1][4], "Renamed");
        let json = fs::read_to_string(options.output.join(file_name(RIDE, "json"))).unwrap();
        assert!(json.contains(r#""location": "Renamed""#));

        // And the run after that sees nothing to do.
        assert_eq!(run(&options).unwrap().unchanged, 3);
    }

    #[test]
    fn metadata_follows_a_change_which_leaves_the_track_alone() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        // An equipment item is renamed, which touches no activity record.
        write_library(
            &options.library,
            &[("Biking", "Biking"), (CUSTOM_TYPE, "Dog Walking")],
            &[("E1", "Gravel bike"), ("E2", "Helmet")],
            &acts(),
        );

        let report = run(&options).unwrap();
        assert_eq!((report.written, report.unchanged), (0, 3));
        let json = fs::read_to_string(options.output.join(file_name(RIDE, "json"))).unwrap();
        assert!(json.contains("Gravel bike"));
        assert_eq!(csv_rows(&options, INDUCTION_CSV_NAME)[1][3], "Gravel bike, Helmet");
    }

    #[test]
    fn a_track_which_lost_its_positions_changes_kind() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        set_exported_at(&options, &gpx_name(WALK), 700_000_400.0);
        let mut walk = Act::new(WALK, CUSTOM_TYPE);
        walk.track = Some(vec![Pt { seconds: 5.0, position: None, altitude: 0.0 }; 2]);
        write_activity(&options.library, &walk);

        let report = run(&options).unwrap();
        assert_eq!((report.gpx, report.tcx), (1, 2));
        assert!(report.orphans.is_empty());
        assert!(!options.output.join(gpx_name(WALK)).exists());
        assert!(options.output.join(file_name(WALK, "tcx")).is_file());
        assert_eq!(csv_rows(&options, INDUCTION_CSV_NAME).len(), 2);
    }

    #[test]
    fn force_writes_everything_again() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        fs::write(options.output.join(gpx_name(WALK)), "stale").unwrap();

        let report = run(&Options { force: true, ..options.clone() }).unwrap();
        assert_eq!((report.written, report.unchanged), (3, 0));
        assert!(fs::read_to_string(options.output.join(gpx_name(WALK))).unwrap().contains("<gpx"));
    }

    #[test]
    fn a_deleted_activity_is_reported_and_kept() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        write_ids(&options.library, &[RIDE, INDOOR, MANUAL]);

        let report = run(&options).unwrap();
        assert_eq!(report.orphans, [gpx_name(WALK), file_name(WALK, "json")]);
        assert!(report.pruned.is_empty());
        assert!(options.output.join(gpx_name(WALK)).is_file());
        assert_eq!(csv_rows(&options, CSV_NAME).len(), 4);
        assert_eq!(csv_rows(&options, INDUCTION_CSV_NAME).len(), 2);
    }

    #[test]
    fn prune_deletes_the_files_of_a_deleted_activity() {
        let (_dir, options) = setup();
        run(&options).unwrap();
        write_ids(&options.library, &[RIDE, MANUAL]);
        // Not this tool's, so not this tool's to delete, or to mention.
        fs::write(options.output.join("notes.gpx"), "mine").unwrap();
        fs::create_dir(options.output.join(gpx_name(MANUAL))).unwrap();

        let report = run(&Options { prune: true, ..options.clone() }).unwrap();
        let mut gone = vec![
            gpx_name(WALK),
            file_name(WALK, "json"),
            file_name(INDOOR, "tcx"),
            file_name(INDOOR, "json"),
        ];
        gone.sort();
        assert_eq!(report.pruned, gone);
        assert!(report.orphans.is_empty());
        for name in &gone {
            assert!(!options.output.join(name).exists());
        }
        assert!(options.output.join(gpx_name(RIDE)).is_file());
        assert!(options.output.join("notes.gpx").is_file());
        assert!(options.output.join(gpx_name(MANUAL)).is_dir());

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
        assert_eq!(report.orphans, [gpx_name(WALK), file_name(WALK, "json")]);
        assert!(options.output.join(gpx_name(WALK)).is_file());
        assert!(options.output.join(gpx_name(RIDE)).is_file());
    }

    #[test]
    fn recognizes_a_uuid() {
        assert!(is_uuid(RIDE));
        assert!(is_uuid("0a1b2c3d-0000-4000-8000-00000000000f"));
        for not in [
            "",
            "notes",
            "5A1B2C3D-gone",
            "0A1B2C3D-0000-4000-8000-00000000000G",
            "0A1B2C3D00000-4000-8000-000000000001",
        ] {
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
        assert!(!options.output.join(gpx_name(WALK)).exists());
    }
}
