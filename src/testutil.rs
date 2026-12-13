//! Test support: writes keyed archives and whole synthetic rubiTrack
//! libraries. Tests never use real activity data.

use std::fs;
use std::io::Write;
use std::path::Path;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use plist::{Dictionary, Uid, Value};

/// Serialize as a binary property list.
pub fn to_bplist(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    value.to_writer_binary(&mut out).unwrap();
    out
}

pub fn int(v: i64) -> Value {
    Value::Integer(v.into())
}

/// A reference to `$null`.
pub fn null() -> Value {
    Value::Uid(Uid::new(0))
}

pub fn dict(pairs: Vec<(&str, Value)>) -> Value {
    let mut out = Dictionary::new();
    for (key, value) in pairs {
        out.insert(key.to_owned(), value);
    }
    Value::Dictionary(out)
}

/// Builds an NSKeyedArchiver archive. Each method returns the UID of
/// what it added.
pub struct Arch {
    objects: Vec<Value>,
}

impl Arch {
    pub fn new() -> Self {
        Self { objects: vec![Value::String("$null".into())] }
    }

    fn add(&mut self, value: Value) -> Value {
        self.objects.push(value);
        Value::Uid(Uid::new(self.objects.len() as u64 - 1))
    }

    pub fn string(&mut self, s: &str) -> Value {
        self.add(Value::String(s.into()))
    }

    pub fn object(&mut self, class: &str, fields: Vec<(&str, Value)>) -> Value {
        let names = vec![Value::String(class.into()), Value::String("NSObject".into())];
        let class = self.add(dict(vec![
            ("$classname", Value::String(class.into())),
            ("$classes", Value::Array(names)),
        ]));
        let mut pairs = vec![("$class", class)];
        pairs.extend(fields);
        self.add(dict(pairs))
    }

    pub fn array(&mut self, items: Vec<Value>) -> Value {
        self.object("NSMutableArray", vec![("NS.objects", Value::Array(items))])
    }

    /// An NSDate, `seconds` after 2001-01-01.
    pub fn date(&mut self, seconds: f64) -> Value {
        self.object("NSDate", vec![("NS.time", Value::Real(seconds))])
    }

    pub fn finish(self, key: &str, root: Value) -> Vec<u8> {
        to_bplist(&dict(vec![
            ("$version", int(100000)),
            ("$archiver", Value::String("NSKeyedArchiver".into())),
            ("$top", dict(vec![(key, root)])),
            ("$objects", Value::Array(self.objects)),
        ]))
    }
}

/// A track point for a synthetic activity. `None` coordinates make an indoor
/// point.
#[derive(Clone, Copy)]
pub struct Pt {
    pub seconds: f64,
    pub position: Option<(f64, f64)>,
    pub altitude: f64,
}

/// A straight outdoor track of `n` points, one per second, starting
/// `start` seconds after 2001-01-01.
pub fn line(start: f64, n: usize) -> Vec<Pt> {
    (0..n)
        .map(|i| Pt {
            seconds: start + i as f64,
            position: Some((10.0 + i as f64 * 1e-4, 20.0 + i as f64 * 2e-4)),
            altitude: 100.0 + i as f64,
        })
        .collect()
}

/// A synthetic activity.
pub struct Act {
    pub id: &'static str,
    pub type_id: &'static str,
    pub location: Option<&'static str>,
    pub notes: Option<&'static str>,
    pub route: Option<&'static str>,
    pub tags: Vec<&'static str>,
    pub equipment: Vec<&'static str>,
    /// Seconds after 2001-01-01.
    pub date: f64,
    pub modified: f64,
    /// `None` writes no track file.
    pub track: Option<Vec<Pt>>,
}

impl Act {
    pub fn new(id: &'static str, type_id: &'static str) -> Self {
        Self {
            id,
            type_id,
            location: None,
            notes: None,
            route: None,
            tags: vec![],
            equipment: vec![],
            date: 700_000_000.0,
            modified: 700_000_500.0,
            track: Some(line(700_000_000.0, 5)),
        }
    }
}

fn shard(library: &Path, kind: &str, id: &str) -> std::path::PathBuf {
    let c: Vec<String> = id.to_uppercase().chars().take(3).map(String::from).collect();
    let dir = library.join(kind).join(&c[0]).join(&c[1]).join(&c[2]);
    fs::create_dir_all(&dir).unwrap();
    dir.join(id)
}

/// Write one activity's record and track into `library`, replacing what's
/// there. It doesn't touch `activityIds.list`.
pub fn write_activity(library: &Path, act: &Act) {
    let mut a = Arch::new();
    let mut fields = vec![
        ("numberOfTrackPoints", int(act.track.as_ref().map_or(0, |t| t.len() as i64))),
        ("usesTrackWrappers", Value::Boolean(true)),
        ("ndistance", Value::Real(1234.5)),
        ("nrawDistance", Value::Real(1300.0)),
        ("nduration", Value::Real(100.0)),
        ("nrawDuration", Value::Real(120.0)),
        ("ndescent", Value::Real(-5.25)),
        ("naverageHeartrate", int(140)),
        ("naveragePower", int(0)),
    ];
    fields.push(("timeZoneName", a.string("Europe/Zurich")));
    let weather = a.object("RubiWeatherData", vec![("temperature", Value::Real(21.5)), ("windSpeed", null())]);
    fields.push(("weatherData", weather));
    let lap = a.object("LapMetrics", vec![("lapNumber", int(1)), ("trackStartIndex", int(0)), ("ndistance", Value::Real(600.0))]);
    let laps = a.array(vec![lap]);
    fields.push(("laps", laps));
    fields.push(("uniqueId", a.string(act.id)));
    fields.push(("activityTypeId", a.string(act.type_id)));
    fields.push(("date", a.date(act.date)));
    fields.push(("modifiedDate", a.date(act.modified)));
    for (key, value) in [("location", act.location), ("plainNotes", act.notes), ("route", act.route)] {
        fields.push((key, value.map_or(null(), |s| a.string(s))));
    }
    for (key, list) in [("tags", &act.tags), ("equipmentIds", &act.equipment)] {
        let items = list.iter().map(|s| a.string(s)).collect();
        fields.push((key, a.array(items)));
    }
    let root = a.object("Activity", fields);
    fs::write(shard(library, "activities", act.id), a.finish("activity", root)).unwrap();

    let track_path = shard(library, "tracks", act.id);
    let Some(points) = &act.track else {
        let _ = fs::remove_file(track_path);
        return;
    };
    let mut a = Arch::new();
    let points = points
        .iter()
        .map(|pt| {
            let mut coordinate = vec![("altitude", Value::Real(pt.altitude)), ("altitudeRaw", Value::Real(pt.altitude + 1.0))];
            if let Some((lat, lon)) = pt.position {
                coordinate.push(("latitude", Value::Real(lat)));
                coordinate.push(("longitude", Value::Real(lon)));
            }
            let coordinate = a.object("GeoCoordinate", coordinate);
            let time = a.date(pt.seconds);
            a.object(
                "TrackPoint",
                vec![("timeStamp", time), ("coordinate", coordinate), ("pointFlags", int(0)), ("nheartrate", int(140)), ("npower", int(200)), ("temperature", Value::Real(21.5))],
            )
        })
        .collect();
    let root = a.array(points);
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::fast());
    zlib.write_all(&a.finish("track", root)).unwrap();
    let mut a = Arch::new();
    let root = a.add(Value::Data(zlib.finish().unwrap()));
    fs::write(track_path, a.finish("compressedTrackCache", root)).unwrap();
}

/// Write a whole library: `types` and `equipment` are `(uniqueId, name)`.
pub fn write_library(library: &Path, types: &[(&str, &str)], equipment: &[(&str, &str)], acts: &[Act]) {
    fs::create_dir_all(library).unwrap();

    let mut a = Arch::new();
    let items = types
        .iter()
        .map(|(id, name)| {
            let fields = vec![("uniqueId", a.string(id)), ("name", a.string(name)), ("hidden", Value::Boolean(false))];
            a.object("RubiActivityType", fields)
        })
        .collect();
    let items = a.array(items);
    let activity_types = a.object("RubiActivityTypes", vec![("items", items)]);
    let root = a.object("RubiData", vec![("activityTypes", activity_types)]);
    fs::write(library.join("core"), a.finish("core", root)).unwrap();

    let mut a = Arch::new();
    let items = equipment
        .iter()
        .map(|(id, name)| {
            let fields = vec![("uniqueId", a.string(id)), ("name", a.string(name))];
            a.object("Equipment", fields)
        })
        .collect();
    let items = a.array(items);
    let root = a.object("RubiEquipment", vec![("items", items)]);
    fs::write(library.join("equipment"), a.finish("equipment", root)).unwrap();

    for act in acts {
        write_activity(library, act);
    }
    write_ids(library, &acts.iter().map(|a| a.id).collect::<Vec<_>>());
}

pub fn write_ids(library: &Path, ids: &[&str]) {
    fs::write(library.join("activityIds.list"), ids.join("\n") + "\n").unwrap();
}
