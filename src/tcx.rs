//! Writing one activity as a TCX file. This is for an activity whose track
//! has no positions (eg: an indoor ride), which GPX can't hold.

use std::io::{self, Write};

use crate::gpx::{escape, rfc3339};
use crate::library::{Activity, Point};

/// The start to give the file: the activity's, or failing that its first
/// timed point's. `None` means the activity can't be written as TCX.
pub fn start(activity: &Activity, points: &[Point]) -> Option<String> {
    activity.start.into_iter().chain(points.iter().filter_map(|p| p.time)).find_map(rfc3339)
}

/// TCX knows three sports.
fn sport(activity_type: Option<&str>) -> &'static str {
    let name = activity_type.unwrap_or_default().to_lowercase();
    if ["bik", "cycl", "spinning", "ride"].iter().any(|word| name.contains(word)) {
        "Biking"
    } else if name.contains("run") {
        "Running"
    } else {
        "Other"
    }
}

/// Write the activity as one lap holding every point which has a time.
/// `start` is from [`start`].
pub fn write(out: &mut impl Write, activity: &Activity, points: &[Point], start: &str) -> io::Result<()> {
    let metrics = &activity.metrics;
    writeln!(out, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(out, "<!-- rubitrack-export {} -->", env!("CARGO_PKG_VERSION"))?;
    writeln!(
        out,
        r#"<TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2" xmlns:ax="http://www.garmin.com/xmlschemas/ActivityExtension/v2">"#
    )?;
    writeln!(out, "<Activities>")?;
    writeln!(out, r#"<Activity Sport="{}">"#, sport(activity.activity_type.as_deref()))?;
    writeln!(out, "<Id>{start}</Id>")?;
    writeln!(out, r#"<Lap StartTime="{start}">"#)?;
    // The order of these is fixed by the TCX schema, which also requires
    // the first three. The time and distance are the whole ones, pauses
    // included, as a TCX lap's are.
    let seconds = metrics.raw_duration.or(metrics.duration).unwrap_or(0.0);
    writeln!(out, "<TotalTimeSeconds>{seconds:.1}</TotalTimeSeconds>")?;
    let metres = metrics.raw_distance.or(metrics.distance).unwrap_or(0.0);
    writeln!(out, "<DistanceMeters>{metres:.1}</DistanceMeters>")?;
    if let Some(speed) = metrics.max_speed {
        writeln!(out, "<MaximumSpeed>{speed:.3}</MaximumSpeed>")?;
    }
    writeln!(out, "<Calories>{:.0}</Calories>", metrics.calories.unwrap_or(0.0))?;
    if let Some(rate) = metrics.average_heart_rate {
        writeln!(out, "<AverageHeartRateBpm><Value>{rate:.0}</Value></AverageHeartRateBpm>")?;
    }
    if let Some(rate) = metrics.max_heart_rate {
        writeln!(out, "<MaximumHeartRateBpm><Value>{rate:.0}</Value></MaximumHeartRateBpm>")?;
    }
    writeln!(out, "<Intensity>Active</Intensity>")?;
    if let Some(cadence) = metrics.average_cadence {
        writeln!(out, "<Cadence>{:.0}</Cadence>", cadence.min(254.0))?;
    }
    writeln!(out, "<TriggerMethod>Manual</TriggerMethod>")?;
    writeln!(out, "<Track>")?;
    for point in points {
        let Some(time) = point.time.and_then(rfc3339) else { continue };
        write!(out, "<Trackpoint><Time>{time}</Time>")?;
        if let Some((lat, lon)) = point.position {
            write!(
                out,
                "<Position><LatitudeDegrees>{lat:.8}</LatitudeDegrees>\
                 <LongitudeDegrees>{lon:.8}</LongitudeDegrees></Position>"
            )?;
        }
        if let Some(distance) = point.distance {
            write!(out, "<DistanceMeters>{distance:.1}</DistanceMeters>")?;
        }
        if let Some(rate) = point.heart_rate {
            write!(out, "<HeartRateBpm><Value>{rate:.0}</Value></HeartRateBpm>")?;
        }
        if let Some(cadence) = point.cadence {
            // The schema's limit for a cadence.
            write!(out, "<Cadence>{:.0}</Cadence>", cadence.clamp(0.0, 254.0))?;
        }
        if point.speed.or(point.power).is_some() {
            write!(out, "<Extensions><ax:TPX>")?;
            if let Some(speed) = point.speed {
                write!(out, "<ax:Speed>{speed:.3}</ax:Speed>")?;
            }
            if let Some(power) = point.power {
                write!(out, "<ax:Watts>{power:.0}</ax:Watts>")?;
            }
            write!(out, "</ax:TPX></Extensions>")?;
        }
        writeln!(out, "</Trackpoint>")?;
    }
    writeln!(out, "</Track>")?;
    writeln!(out, "</Lap>")?;
    if let Some(notes) = &activity.notes {
        writeln!(out, "<Notes>{}</Notes>", escape(notes))?;
    }
    writeln!(out, "</Activity>")?;
    writeln!(out, "</Activities>")?;
    writeln!(out, "</TrainingCenterDatabase>")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Metrics;

    #[test]
    fn writes_an_indoor_activity() {
        let activity = Activity {
            start: Some(0.0),
            activity_type: Some("Spinning".into()),
            notes: Some("a & b".into()),
            metrics: Metrics {
                duration: Some(50.0),
                raw_duration: Some(60.0),
                distance: Some(500.0),
                calories: Some(12.0),
                average_heart_rate: Some(140.0),
                ..Default::default()
            },
            ..Default::default()
        };
        let points = [
            Point {
                time: Some(1.0),
                heart_rate: Some(141.0),
                cadence: Some(300.0),
                power: Some(200.0),
                speed: Some(8.0),
                distance: Some(8.0),
                ..Default::default()
            },
            Point { heart_rate: Some(150.0), ..Default::default() },
            Point { time: Some(2.0), ..Default::default() },
        ];
        let start = start(&activity, &points).unwrap();
        let mut out = Vec::new();
        write(&mut out, &activity, &points, &start).unwrap();
        let expected = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- rubitrack-export VERSION -->
<TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2" xmlns:ax="http://www.garmin.com/xmlschemas/ActivityExtension/v2">
<Activities>
<Activity Sport="Biking">
<Id>1970-01-01T00:00:00Z</Id>
<Lap StartTime="1970-01-01T00:00:00Z">
<TotalTimeSeconds>60.0</TotalTimeSeconds>
<DistanceMeters>500.0</DistanceMeters>
<Calories>12</Calories>
<AverageHeartRateBpm><Value>140</Value></AverageHeartRateBpm>
<Intensity>Active</Intensity>
<TriggerMethod>Manual</TriggerMethod>
<Track>
<Trackpoint><Time>1970-01-01T00:00:01Z</Time><DistanceMeters>8.0</DistanceMeters><HeartRateBpm><Value>141</Value></HeartRateBpm><Cadence>254</Cadence><Extensions><ax:TPX><ax:Speed>8.000</ax:Speed><ax:Watts>200</ax:Watts></ax:TPX></Extensions></Trackpoint>
<Trackpoint><Time>1970-01-01T00:00:02Z</Time></Trackpoint>
</Track>
</Lap>
<Notes>a &amp; b</Notes>
</Activity>
</Activities>
</TrainingCenterDatabase>
"#;
        assert_eq!(String::from_utf8(out).unwrap(), expected.replace("VERSION", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn picks_a_sport_and_a_start() {
        assert_eq!(sport(Some("Mountain Biking")), "Biking");
        assert_eq!(sport(Some("Trail Running")), "Running");
        assert_eq!(sport(Some("Dog Walking")), "Other");
        assert_eq!(sport(None), "Other");

        let timed = Point { time: Some(5.0), ..Default::default() };
        assert_eq!(start(&Activity::default(), &[Point::default(), timed]).unwrap(), "1970-01-01T00:00:05Z");
        assert_eq!(start(&Activity::default(), &[Point::default()]), None);
    }
}
