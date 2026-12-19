//! Writing one activity as a GPX 1.1 file with a single track and segment.

use std::io::{self, Write};

use crate::library::{Activity, Point};

/// Write the activity's points which have a position. There must be one.
///
/// rubiTrack's own GPX export writes one `<trkseg>` per activity and
/// positions to 8 decimal places. This does the same, so that induction's
/// content hash of the track equals that of the same activity exported by
/// rubiTrack. (That hash is of the positions, not of the file: `creator`
/// and the extensions differ, and don't matter to it.)
///
/// Heart rate, cadence, and temperature go in Garmin's TrackPointExtension,
/// and power in a bare `<power>`, which is what other tools read.
pub fn write(out: &mut impl Write, activity: &Activity, points: &[Point]) -> io::Result<()> {
    writeln!(out, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    // `creator` names the version which wrote the file. (`version` is the
    // GPX version.)
    writeln!(
        out,
        r#"<gpx xmlns="http://www.topografix.com/GPX/1/1" xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1" version="1.1" creator="rubitrack-export {}">"#,
        env!("CARGO_PKG_VERSION")
    )?;
    writeln!(out, "<trk>")?;
    // The order of these is fixed by the GPX schema.
    for (tag, text) in [
        ("name", &activity.location),
        ("desc", &activity.notes),
        ("type", &activity.activity_type),
    ] {
        if let Some(text) = text {
            writeln!(out, "<{tag}>{}</{tag}>", escape(text))?;
        }
    }
    writeln!(out, "<trkseg>")?;
    for point in points {
        let Some((lat, lon)) = point.position else { continue };
        write!(out, r#"<trkpt lat="{lat:.8}" lon="{lon:.8}">"#)?;
        if let Some(elevation) = point.elevation {
            write!(out, "<ele>{elevation:.1}</ele>")?;
        }
        if let Some(time) = point.time.and_then(rfc3339) {
            write!(out, "<time>{time}</time>")?;
        }
        let garmin = point.temperature.or(point.heart_rate).or(point.cadence).is_some();
        if garmin || point.power.is_some() {
            write!(out, "<extensions>")?;
            if let Some(power) = point.power {
                write!(out, "<power>{power:.0}</power>")?;
            }
            if garmin {
                // The order of these is fixed by Garmin's schema.
                write!(out, "<gpxtpx:TrackPointExtension>")?;
                if let Some(temperature) = point.temperature {
                    write!(out, "<gpxtpx:atemp>{temperature:.1}</gpxtpx:atemp>")?;
                }
                if let Some(heart_rate) = point.heart_rate {
                    write!(out, "<gpxtpx:hr>{heart_rate:.0}</gpxtpx:hr>")?;
                }
                if let Some(cadence) = point.cadence {
                    write!(out, "<gpxtpx:cad>{cadence:.0}</gpxtpx:cad>")?;
                }
                write!(out, "</gpxtpx:TrackPointExtension>")?;
            }
            write!(out, "</extensions>")?;
        }
        writeln!(out, "</trkpt>")?;
    }
    writeln!(out, "</trkseg>")?;
    writeln!(out, "</trk>")?;
    writeln!(out, "</gpx>")
}

/// Escape text for XML, dropping the control characters XML 1.0 can't hold.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A Unix time as RFC 3339 in UTC. Milliseconds are written only when there
/// are some. `None` outside the years 1 to 9999.
pub fn rfc3339(unix: f64) -> Option<String> {
    if !unix.is_finite() {
        return None;
    }
    let millis = (unix * 1000.0).round();
    if !(-62_135_596_800_000.0..253_402_300_800_000.0).contains(&millis) {
        return None;
    }
    let millis = millis as i64;
    let (seconds, ms) = (millis.div_euclid(1000), millis.rem_euclid(1000));
    let (days, second_of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));

    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    let (h, m, s) = (second_of_day / 3600, second_of_day / 60 % 60, second_of_day % 60);
    let fraction = if ms == 0 { String::new() } else { format!(".{ms:03}") };
    Some(format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}{fraction}Z"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_times() {
        assert_eq!(rfc3339(0.0).unwrap(), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(978_307_200.0).unwrap(), "2001-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_696_099_047.0).unwrap(), "2023-09-30T18:37:27Z");
        assert_eq!(rfc3339(1_709_251_199.25).unwrap(), "2024-02-29T23:59:59.250Z");
        assert_eq!(rfc3339(1_709_251_199.999_6).unwrap(), "2024-03-01T00:00:00Z");
        assert_eq!(rfc3339(-1.0).unwrap(), "1969-12-31T23:59:59Z");
        assert_eq!(rfc3339(f64::NAN), None);
        assert_eq!(rfc3339(1e300), None);
    }

    #[test]
    fn writes_a_track() {
        let activity = Activity {
            activity_type: Some("Walking/Hiking".into()),
            location: Some("A <b> & c\u{1}".into()),
            notes: Some("two\nlines".into()),
            ..Default::default()
        };
        let points = [
            Point { position: Some((10.123456789, -20.5)), elevation: Some(99.96), time: Some(0.0), ..Default::default() },
            Point { time: Some(1.0), heart_rate: Some(150.0), ..Default::default() },
            Point {
                position: Some((10.0, -20.0)),
                heart_rate: Some(150.4),
                cadence: Some(0.0),
                power: Some(249.6),
                temperature: Some(-3.0),
                ..Default::default()
            },
            Point { position: Some((10.0, -20.0)), power: Some(0.0), ..Default::default() },
        ];
        let mut out = Vec::new();
        write(&mut out, &activity, &points).unwrap();
        let expected = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx xmlns="http://www.topografix.com/GPX/1/1" xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1" version="1.1" creator="rubitrack-export VERSION">
<trk>
<name>A &lt;b&gt; &amp; c</name>
<desc>two
lines</desc>
<type>Walking/Hiking</type>
<trkseg>
<trkpt lat="10.12345679" lon="-20.50000000"><ele>100.0</ele><time>1970-01-01T00:00:00Z</time></trkpt>
<trkpt lat="10.00000000" lon="-20.00000000"><extensions><power>250</power><gpxtpx:TrackPointExtension><gpxtpx:atemp>-3.0</gpxtpx:atemp><gpxtpx:hr>150</gpxtpx:hr><gpxtpx:cad>0</gpxtpx:cad></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="10.00000000" lon="-20.00000000"><extensions><power>0</power></extensions></trkpt>
</trkseg>
</trk>
</gpx>
"#;
        let expected = expected.replace("VERSION", env!("CARGO_PKG_VERSION"));
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }
}
