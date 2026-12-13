//! Reading a rubiTrack library (version 4, 5, or 6). The format is described in
//! `docs/rubitrack-library-format.md`. Nothing here writes to the library.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use flate2::read::ZlibDecoder;

use crate::archive::{Archive, Obj};

pub struct Library {
    root: PathBuf,
    /// Display name of each activity type, by `activityTypeId`.
    type_names: HashMap<String, String>,
    /// Name of each equipment item, by its UUID.
    equipment_names: HashMap<String, String>,
}

/// The summary numbers of an activity, or of one lap of it. SI units, as
/// the library has them.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Metrics {
    /// `ndistance`, in metres: the distance covered while active (with the
    /// pauses taken out). The average speed is this over `duration`.
    pub distance: Option<f64>,
    /// `nrawDistance`, in metres: the whole distance, which is the one
    /// rubiTrack displays.
    pub raw_distance: Option<f64>,
    /// `nduration`, in seconds: rubiTrack's "Act. Duration".
    pub duration: Option<f64>,
    /// `nrawDuration`, in seconds: rubiTrack's "Tot. Duration".
    pub raw_duration: Option<f64>,
    /// Metres.
    pub ascent: Option<f64>,
    /// Metres, as a positive number. (The library stores it negative.)
    pub descent: Option<f64>,
    /// Metres per second.
    pub average_speed: Option<f64>,
    pub max_speed: Option<f64>,
    /// Beats per minute.
    pub average_heart_rate: Option<f64>,
    pub max_heart_rate: Option<f64>,
    /// Revolutions per minute.
    pub average_cadence: Option<f64>,
    pub max_cadence: Option<f64>,
    /// Watts.
    pub average_power: Option<f64>,
    pub max_power: Option<f64>,
    /// Joules.
    pub energy: Option<f64>,
    /// Kilocalories.
    pub calories: Option<f64>,
    pub trimp: Option<f64>,
    /// Breaths per minute.
    pub respiration_rate: Option<f64>,
    /// rubiTrack's "TSL".
    pub training_stress_level: Option<f64>,
    /// rubiTrack's "TI".
    pub training_intensity: Option<f64>,
    /// rubiTrack's "HRV". It shows no unit for it.
    pub hrv: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lap {
    pub number: Option<f64>,
    /// Indexes into the track's points, as the library has them.
    pub track_start_index: Option<f64>,
    pub track_end_index: Option<f64>,
    pub metrics: Metrics,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Weather {
    /// °C.
    pub temperature: Option<f64>,
    /// Percent.
    pub humidity: Option<f64>,
    pub condition: Option<String>,
    /// Metres per second.
    pub wind_speed: Option<f64>,
    pub wind_gust: Option<f64>,
    /// Degrees.
    pub wind_angle: Option<f64>,
    pub uv_index: Option<f64>,
}

/// The parts of an activity record which the export uses.
#[derive(Debug, Default)]
pub struct Activity {
    pub id: String,
    /// Unix time of the start.
    pub start: Option<f64>,
    /// IANA name of the time zone the activity was recorded in.
    pub time_zone: Option<String>,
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
    /// Where the activity started, as rubiTrack looked it up.
    pub city: Option<String>,
    pub region: Option<String>,
    pub country_code: Option<String>,
    pub metrics: Metrics,
    pub laps: Vec<Lap>,
    /// `None` if the record has no weather values at all.
    pub weather: Option<Weather>,
}

/// A track point. Each channel is there only if it was recorded.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Point {
    /// Unix time.
    pub time: Option<f64>,
    /// Latitude and longitude. An indoor activity's points have none.
    pub position: Option<(f64, f64)>,
    /// Metres. rubiTrack's corrected altitude, or failing that the recorded one.
    pub elevation: Option<f64>,
    /// Beats per minute.
    pub heart_rate: Option<f64>,
    /// Revolutions per minute.
    pub cadence: Option<f64>,
    /// Watts.
    pub power: Option<f64>,
    /// °C.
    pub temperature: Option<f64>,
    /// Metres from the start.
    pub distance: Option<f64>,
    /// Metres per second.
    pub speed: Option<f64>,
}

/// The value of a channel in which zero means "not recorded".
fn positive(value: Option<f64>) -> Option<f64> {
    value.filter(|v| *v > 0.0)
}

fn metrics(record: &Obj) -> Metrics {
    Metrics {
        distance: record.number("ndistance"),
        raw_distance: record.number("nrawDistance"),
        duration: record.number("nduration"),
        raw_duration: record.number("nrawDuration"),
        ascent: record.number("nascent"),
        descent: record.number("ndescent").map(f64::abs),
        average_speed: record.number("naverageSpeed"),
        max_speed: record.number("nmaxSpeed"),
        average_heart_rate: positive(record.number("naverageHeartrate")),
        max_heart_rate: positive(record.number("nmaxHeartrate")),
        average_cadence: positive(record.number("naverageCadence")),
        max_cadence: positive(record.number("nmaxCadence")),
        average_power: positive(record.number("naveragePower")),
        max_power: positive(record.number("nmaxPower")),
        energy: positive(record.number("totalEnergy")),
        calories: positive(record.number("ncalories")),
        trimp: positive(record.number("trimp")),
        respiration_rate: positive(record.number("respirationRate")),
        training_stress_level: positive(record.number("trainingStressLevel")),
        training_intensity: positive(record.number("trainingIntensity")),
        hrv: positive(record.number("heartrateVariability")),
    }
}

fn weather(record: &Obj) -> Option<Weather> {
    let weather = Weather {
        temperature: record.number("temperature"),
        humidity: record.number("humidity"),
        condition: record.string("condition"),
        wind_speed: record.number("windSpeed"),
        wind_gust: record.number("windGust"),
        wind_angle: record.number("windAngle"),
        uv_index: record.number("uvIndex"),
    };
    (weather != Weather::default()).then_some(weather)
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
            id: id.to_owned(),
            start: record.get("date").and_then(|d| d.as_unix_time()),
            time_zone: record.string("timeZoneName"),
            city: record.string("regionInfoCity"),
            region: record.string("regionInfoDivision"),
            country_code: record.string("regionInfoCountryCode"),
            metrics: metrics(&record),
            laps: record
                .get("laps")
                .map(|laps| laps.items())
                .unwrap_or_default()
                .iter()
                .map(|lap| Lap {
                    number: lap.number("lapNumber"),
                    track_start_index: lap.number("trackStartIndex"),
                    track_end_index: lap.number("trackEndIndex"),
                    metrics: metrics(lap),
                })
                .collect(),
            weather: record.get("weatherData").and_then(|w| weather(&w)),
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

    /// Every point of an activity's track, in time order.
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
            .map(|point| {
                let coordinate = point.get("coordinate");
                let position = coordinate.and_then(|c| {
                    let (lat, lon) = (c.number("latitude")?, c.number("longitude")?);
                    // A position which is out of range is no position.
                    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
                });
                // `altitude` is rubiTrack's corrected value, `altitudeRaw`
                // what the device recorded.
                let elevation = coordinate
                    .and_then(|c| ["altitude", "altitudeRaw"].iter().find_map(|key| c.number(key)));
                Point {
                    time: point.get("timeStamp").and_then(|t| t.as_unix_time()),
                    position,
                    elevation,
                    heart_rate: positive(point.number("nheartrate")),
                    cadence: point.number("ncadence"),
                    power: point.number("npower"),
                    temperature: point.number("temperature"),
                    distance: point.number("distance"),
                    speed: point.number("speed"),
                }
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

        assert_eq!(activity.id, ID);
        assert_eq!(activity.start, Some(NS_EPOCH + 700_000_000.0));
        assert_eq!(activity.time_zone.as_deref(), Some("Europe/Zurich"));
        let m = &activity.metrics;
        assert_eq!((m.distance, m.raw_distance), (Some(1234.5), Some(1300.0)));
        assert_eq!((m.duration, m.raw_duration), (Some(100.0), Some(120.0)));
        // Stored negative, and a power of zero means there was no meter.
        assert_eq!((m.descent, m.average_heart_rate, m.average_power), (Some(5.25), Some(140.0), None));
        assert_eq!(activity.weather, Some(Weather { temperature: Some(21.5), ..Default::default() }));
        assert_eq!(activity.laps.len(), 1);
        assert_eq!(activity.laps[0].number, Some(1.0));
        assert_eq!(activity.laps[0].metrics.distance, Some(600.0));

        // Every point is there. The one without a position, and the one
        // whose position is out of range, have none.
        let track = library.track(ID).unwrap();
        assert_eq!(track.len(), 5);
        assert_eq!(
            track[0],
            Point {
                time: Some(NS_EPOCH + 1000.0),
                position: Some((10.0, 20.0)),
                elevation: Some(100.0),
                heart_rate: Some(140.0),
                power: Some(200.0),
                temperature: Some(21.5),
                ..Default::default()
            }
        );
        assert_eq!(track.iter().filter(|p| p.position.is_some()).count(), 3);
        assert_eq!((track[1].position, track[4].position), (None, None));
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
