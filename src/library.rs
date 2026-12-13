//! Reading a rubiTrack library (version 4, 5, or 6). The format is described in
//! `docs/rubitrack-library-format.md`. Nothing here writes to the library.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use flate2::read::ZlibDecoder;

use crate::archive::Archive;

pub struct Library {
    root: PathBuf,
    /// Display name of each activity type, by `activityTypeId`.
    type_names: HashMap<String, String>,
    /// Name of each equipment item, by its UUID.
    equipment_names: HashMap<String, String>,
}

/// The parts of an activity record which the export uses.
#[derive(Debug, Default)]
pub struct Activity {
    /// Unix time of the last edit in rubiTrack.
    pub modified: Option<f64>,
    /// Display name of the activity type. A type missing from `core` keeps
    /// its identifier, which for a built-in type is readable (`Biking`).
    pub activity_type: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub route: Option<String>,
    pub tags: Vec<String>,
    /// Equipment names. An item missing from `equipment` is left out.
    pub equipment: Vec<String>,
}

/// A track point which has a position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
    pub elevation: Option<f64>,
    /// Unix time.
    pub time: Option<f64>,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self> {
        // rubiTrack 3 keeps every activity record in one file.
        ensure!(
            !root.join("activities").is_file(),
            "{} looks like a rubiTrack 3 library, which isn't supported. \
             Versions 4, 5, and 6 are.",
            root.display()
        );
        ensure!(
            root.join("activityIds.list").is_file(),
            "{} isn't a rubiTrack library: it has no activityIds.list",
            root.display()
        );
        let mut library = Self {
            root: root.to_owned(),
            type_names: HashMap::new(),
            equipment_names: HashMap::new(),
        };
        library.type_names = library
            .names("core", Some("activityTypes"))
            .context("reading activity types from `core`")?;
        library.equipment_names =
            library.names("equipment", None).context("reading `equipment`")?;
        Ok(library)
    }

    /// `uniqueId` to `name` for the `items` of a top-level file, which are
    /// in the field `holder` of its root, or in the root itself.
    fn names(&self, file: &str, holder: Option<&str>) -> Result<HashMap<String, String>> {
        let archive = Archive::parse(&fs::read(self.root.join(file))?)?;
        let root = archive.require(file)?;
        let holder = match holder {
            Some(field) => root.get(field),
            None => Some(root),
        };
        let Some(items) = holder.and_then(|h| h.get("items")) else {
            return Ok(HashMap::new());
        };
        Ok(items
            .items()
            .iter()
            .filter_map(|item| Some((item.string("uniqueId")?, item.string("name")?)))
            .collect())
    }

    /// Every activity UUID, in the library's order.
    pub fn activity_ids(&self) -> Result<Vec<String>> {
        let list = fs::read_to_string(self.root.join("activityIds.list"))
            .context("reading activityIds.list")?;
        Ok(list.split_whitespace().map(str::to_owned).collect())
    }

    fn shard(&self, kind: &str, id: &str) -> PathBuf {
        let mut path = self.root.join(kind);
        for c in id.chars().take(3) {
            path.push(c.to_ascii_uppercase().to_string());
        }
        path.join(id)
    }

    pub fn activity(&self, id: &str) -> Result<Activity> {
        let path = self.shard("activities", id);
        let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let archive = Archive::parse(&bytes)?;
        let record = archive.require("activity")?;
        Ok(Activity {
            modified: record.get("modifiedDate").and_then(|d| d.as_unix_time()),
            activity_type: record
                .string("activityTypeId")
                .map(|id| self.type_names.get(&id).cloned().unwrap_or(id)),
            location: record.string("location"),
            notes: record.string("plainNotes"),
            route: record.string("route"),
            tags: record.strings("tags"),
            equipment: record
                .strings("equipmentIds")
                .iter()
                .filter_map(|id| self.equipment_names.get(id).cloned())
                .collect(),
        })
    }

    /// Whether the activity has a track file. One without recorded points
    /// has none.
    pub fn has_track(&self, id: &str) -> bool {
        self.shard("tracks", id).is_file()
    }

    /// The points of an activity which have a position, in time order. An
    /// indoor activity has points but no positions, and gives an empty list.
    pub fn track(&self, id: &str) -> Result<Vec<Point>> {
        let path = self.shard("tracks", id);
        let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let outer = Archive::parse(&bytes)?;
        let compressed = outer.require("compressedTrackCache")?;
        let compressed = compressed.as_data().context("compressedTrackCache isn't data")?;
        let mut inner = Vec::new();
        ZlibDecoder::new(compressed)
            .read_to_end(&mut inner)
            .context("decompressing the track")?;
        drop(bytes);

        let archive = Archive::parse(&inner)?;
        let points = archive.require("track")?.items();
        Ok(points
            .iter()
            .filter_map(|point| {
                let coordinate = point.get("coordinate")?;
                let lat = coordinate.get("latitude")?.as_f64()?;
                let lon = coordinate.get("longitude")?.as_f64()?;
                // Induction rejects a file with a position that's out of range.
                if !(lat.abs() <= 90.0 && lon.abs() <= 180.0) {
                    return None;
                }
                // `altitude` is rubiTrack's corrected value, `altitudeRaw`
                // what the device recorded.
                let elevation = ["altitude", "altitudeRaw"]
                    .iter()
                    .find_map(|key| coordinate.get(key)?.as_f64())
                    .filter(|v| v.is_finite());
                let time = point.get("timeStamp").and_then(|t| t.as_unix_time());
                Some(Point { lat, lon, elevation, time })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::NS_EPOCH;
    use crate::testutil::{Act, Pt, line, write_library};

    const ID: &str = "0A1B2C3D-0000-4000-8000-000000000001";

    #[test]
    fn reads_an_activity_and_its_track() {
        let dir = tempfile::tempdir().unwrap();
        let mut act = Act::new(ID, "Biking");
        act.location = Some("Somewhere");
        act.route = Some("Loop");
        act.tags = vec!["wet", "night"];
        act.equipment = vec!["E1", "E-missing", "E2"];
        let mut points = line(1000.0, 3);
        points.insert(1, Pt { seconds: 1000.5, position: None, altitude: 0.0 });
        points.push(Pt { seconds: 1004.0, position: Some((95.0, 0.0)), altitude: 0.0 });
        act.track = Some(points);
        write_library(
            dir.path(),
            &[("Biking", "Mountain Biking")],
            &[("E1", "Trail bike"), ("E2", "Helmet")],
            &[act],
        );

        let library = Library::open(dir.path()).unwrap();
        assert_eq!(library.activity_ids().unwrap(), [ID]);
        let activity = library.activity(ID).unwrap();
        assert_eq!(activity.activity_type.as_deref(), Some("Mountain Biking"));
        assert_eq!(activity.location.as_deref(), Some("Somewhere"));
        assert_eq!(activity.route.as_deref(), Some("Loop"));
        assert_eq!(activity.notes, None);
        assert_eq!(activity.tags, ["wet", "night"]);
        assert_eq!(activity.equipment, ["Trail bike", "Helmet"]);
        assert_eq!(activity.modified, Some(NS_EPOCH + 700_000_500.0));

        // The point without a position and the one out of range are dropped.
        let track = library.track(ID).unwrap();
        assert_eq!(track.len(), 3);
        assert_eq!(
            track[0],
            Point { lat: 10.0, lon: 20.0, elevation: Some(100.0), time: Some(NS_EPOCH + 1000.0) }
        );
    }

    #[test]
    fn an_unknown_type_keeps_its_identifier() {
        let dir = tempfile::tempdir().unwrap();
        write_library(dir.path(), &[], &[], &[Act::new(ID, "Biking")]);
        let library = Library::open(dir.path()).unwrap();
        assert_eq!(library.activity(ID).unwrap().activity_type.as_deref(), Some("Biking"));
    }

    #[test]
    fn refuses_a_directory_which_isnt_a_library() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Library::open(dir.path()).is_err());
    }
}
