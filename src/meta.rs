//! The metadata of an activity: as a JSON document of its own, as a row of
//! the CSV of every activity, and as a row of the CSV for induction.

use serde_json::{Map, Value, json};

use crate::gpx::rfc3339;
use crate::library::{Activity, Metrics, Weather};

/// Separates the names in a CSV cell holding several (equipment, tags).
const LIST_SEPARATOR: &str = ", ";

/// A number for JSON, without the noise of a value like 36966.587999999916.
fn number(value: f64) -> Value {
    json!((value * 1000.0).round() / 1000.0)
}

/// The metrics, by the name each has in the JSON and (for an activity) the
/// CSV. The unit is part of the name.
fn metric_fields(m: &Metrics) -> [(&'static str, Option<f64>); 21] {
    [
        ("total_distance_m", m.raw_distance),
        ("active_distance_m", m.distance),
        ("total_time_s", m.raw_duration),
        ("active_time_s", m.duration),
        ("ascent_m", m.ascent),
        ("descent_m", m.descent),
        ("average_speed_mps", m.average_speed),
        ("max_speed_mps", m.max_speed),
        ("average_heart_rate_bpm", m.average_heart_rate),
        ("max_heart_rate_bpm", m.max_heart_rate),
        ("average_cadence_rpm", m.average_cadence),
        ("max_cadence_rpm", m.max_cadence),
        ("average_power_w", m.average_power),
        ("max_power_w", m.max_power),
        ("energy_j", m.energy),
        ("calories_kcal", m.calories),
        ("trimp", m.trimp),
        ("respiration_rate_brpm", m.respiration_rate),
        ("training_stress_level", m.training_stress_level),
        ("training_intensity", m.training_intensity),
        ("hrv", m.hrv),
    ]
}

fn weather_fields(w: &Weather) -> [(&'static str, Option<f64>); 6] {
    [
        ("temperature_c", w.temperature),
        ("humidity_percent", w.humidity),
        ("wind_speed_mps", w.wind_speed),
        ("wind_gust_mps", w.wind_gust),
        ("wind_angle_deg", w.wind_angle),
        ("uv_index", w.uv_index),
    ]
}

fn put(map: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), value.into());
    }
}

fn put_numbers(map: &mut Map<String, Value>, fields: &[(&str, Option<f64>)]) {
    for (key, value) in fields {
        put(map, key, value.map(number));
    }
}

/// The activity as a JSON object. A value the library doesn't have is left
/// out, rather than written as null. `track_file` is the name of the GPX or
/// TCX file written for it, if there is one.
pub fn json(activity: &Activity, track_file: Option<&str>) -> Value {
    let mut map = Map::new();
    put(&mut map, "id", Some(activity.id.as_str()));
    put(&mut map, "track_file", track_file);
    put(&mut map, "start_time", activity.start.and_then(rfc3339));
    put(&mut map, "time_zone", activity.time_zone.as_deref());
    put(&mut map, "modified_time", activity.modified.and_then(rfc3339));
    put(&mut map, "activity_type", activity.activity_type.as_deref());
    put(&mut map, "location", activity.location.as_deref());
    put(&mut map, "route", activity.route.as_deref());
    put(&mut map, "notes", activity.notes.as_deref());
    map.insert("equipment".into(), json!(activity.equipment));
    map.insert("tags".into(), json!(activity.tags));
    put(&mut map, "city", activity.city.as_deref());
    put(&mut map, "region", activity.region.as_deref());
    put(&mut map, "country_code", activity.country_code.as_deref());
    put_numbers(&mut map, &metric_fields(&activity.metrics));

    if let Some(weather) = &activity.weather {
        let mut w = Map::new();
        put(&mut w, "condition", weather.condition.as_deref());
        put_numbers(&mut w, &weather_fields(weather));
        map.insert("weather".into(), Value::Object(w));
    }
    if !activity.laps.is_empty() {
        let laps = activity
            .laps
            .iter()
            .map(|lap| {
                let mut l = Map::new();
                put(&mut l, "number", lap.number.map(number));
                put(&mut l, "track_start_index", lap.track_start_index.map(number));
                put(&mut l, "track_end_index", lap.track_end_index.map(number));
                put_numbers(&mut l, &metric_fields(&lap.metrics));
                Value::Object(l)
            })
            .collect();
        map.insert("laps".into(), Value::Array(laps));
    }
    Value::Object(map)
}

/// The header of the CSV which has every exported activity.
pub fn csv_header() -> Vec<&'static str> {
    let mut header = vec![
        "id",
        "track_file",
        "metadata_file",
        "start_time",
        "time_zone",
        "activity_type",
        "location",
        "route",
        "equipment",
        "tags",
        "city",
        "region",
        "country_code",
    ];
    header.extend(metric_fields(&Metrics::default()).map(|(name, _)| name));
    header.push("weather_condition");
    header.extend(weather_fields(&Weather::default()).map(|(name, _)| format!("weather_{name}")).map(leak));
    header.push("notes");
    header
}

/// The header is built once a run, so its few computed names are leaked
/// rather than threaded through as owned strings.
fn leak(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn plain(value: Option<f64>) -> String {
    value.map(|v| number(v).to_string()).unwrap_or_default()
}

/// The activity's row of the CSV which has every exported activity.
pub fn csv_row(activity: &Activity, track_file: Option<&str>, metadata_file: &str) -> Vec<String> {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let mut row = vec![
        activity.id.clone(),
        track_file.unwrap_or_default().to_owned(),
        metadata_file.to_owned(),
        activity.start.and_then(rfc3339).unwrap_or_default(),
        text(&activity.time_zone),
        text(&activity.activity_type),
        text(&activity.location),
        text(&activity.route),
        activity.equipment.join(LIST_SEPARATOR),
        activity.tags.join(LIST_SEPARATOR),
        text(&activity.city),
        text(&activity.region),
        text(&activity.country_code),
    ];
    row.extend(metric_fields(&activity.metrics).map(|(_, value)| plain(value)));
    let weather = activity.weather.clone().unwrap_or_default();
    row.push(text(&weather.condition));
    row.extend(weather_fields(&weather).map(|(_, value)| plain(value)));
    row.push(text(&activity.notes));
    row
}

pub const INDUCTION_HEADER: [&str; 7] =
    ["filename", "rubitrack_id", "activity_type", "equipment", "location", "route", "tags"];

/// The activity's row of the CSV for `induction import --join`.
pub fn induction_row(activity: &Activity, track_file: &str) -> [String; 7] {
    let text = |value: &Option<String>| induction_cell(value.as_deref().unwrap_or_default());
    [
        induction_cell(track_file),
        induction_cell(&activity.id),
        text(&activity.activity_type),
        induction_cell(&activity.equipment.join(LIST_SEPARATOR)),
        text(&activity.location),
        text(&activity.route),
        induction_cell(&activity.tags.join(LIST_SEPARATOR)),
    ]
}

/// A CSV cell which induction will read back as this exact string.
///
/// Induction stores a cell which parses as JSON as that JSON value: a location
/// named `2024` would become a number, and one named `null` would vanish.
/// Such a value is written as a JSON string instead, which parses back to
/// the text. Anything else is written as it is.
fn induction_cell(text: &str) -> String {
    if serde_json::from_str::<Value>(text).is_ok() {
        Value::String(text.to_owned()).to_string()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Lap;

    fn activity() -> Activity {
        Activity {
            id: "ID".into(),
            start: Some(0.0),
            time_zone: Some("Europe/Zurich".into()),
            activity_type: Some("Biking".into()),
            route: Some("2024".into()),
            tags: vec!["wet".into(), "night".into()],
            metrics: Metrics {
                distance: Some(36966.587999999916),
                duration: Some(5330.0),
                raw_duration: Some(6963.0),
                ..Default::default()
            },
            laps: vec![Lap {
                number: Some(1.0),
                track_start_index: Some(0.0),
                track_end_index: None,
                metrics: Metrics { distance: Some(10.0), ..Default::default() },
            }],
            weather: Some(Weather { wind_speed: Some(2.5), condition: Some("clear".into()), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn writes_json_without_what_isnt_known() {
        assert_eq!(
            json(&activity(), Some("ID.gpx")),
            json!({
                "id": "ID",
                "track_file": "ID.gpx",
                "start_time": "1970-01-01T00:00:00Z",
                "time_zone": "Europe/Zurich",
                "activity_type": "Biking",
                "route": "2024",
                "equipment": [],
                "tags": ["wet", "night"],
                "active_distance_m": 36966.588,
                "active_time_s": 5330.0,
                "total_time_s": 6963.0,
                "weather": { "condition": "clear", "wind_speed_mps": 2.5 },
                "laps": [{ "number": 1.0, "track_start_index": 0.0, "active_distance_m": 10.0 }],
            })
        );
        assert_eq!(json(&Activity::default(), None), json!({ "id": "", "equipment": [], "tags": [] }));
    }

    #[test]
    fn a_csv_row_lines_up_with_the_header() {
        let header = csv_header();
        let row = csv_row(&activity(), None, "ID.json");
        assert_eq!(header.len(), row.len());
        let cell = |name: &str| row[header.iter().position(|h| *h == name).unwrap()].as_str();
        assert_eq!(cell("id"), "ID");
        assert_eq!(cell("track_file"), "");
        assert_eq!(cell("metadata_file"), "ID.json");
        assert_eq!(cell("tags"), "wet, night");
        assert_eq!(cell("active_distance_m"), "36966.588");
        assert_eq!(cell("total_distance_m"), "");
        assert_eq!(cell("active_time_s"), "5330.0");
        assert_eq!(cell("max_power_w"), "");
        assert_eq!(cell("weather_condition"), "clear");
        assert_eq!(cell("weather_wind_speed_mps"), "2.5");
        assert_eq!(header.last(), Some(&"notes"));
    }

    #[test]
    fn induction_cells_survive_its_json_parsing() {
        for plain in ["Trail bike", "wet, night", "12 Mile Rd", "Dog Walking", "", "-"] {
            assert_eq!(induction_cell(plain), plain);
        }
        assert_eq!(induction_cell("2024"), "\"2024\"");
        assert_eq!(induction_cell("true"), "\"true\"");
        assert_eq!(induction_cell("null"), "\"null\"");
        assert_eq!(induction_cell(" 12.5 "), "\" 12.5 \"");
        assert_eq!(induction_cell("\"quoted\""), r#""\"quoted\"""#);
        assert_eq!(induction_cell("[1]"), "\"[1]\"");

        let row = induction_row(&activity(), "ID.gpx");
        assert_eq!(row, ["ID.gpx", "ID", "Biking", "", "", "\"2024\"", "wet, night"]);
    }
}
