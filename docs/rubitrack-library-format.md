# rubiTrack 6 library format

This document describes the on-disk format of a [rubiTrack](https://rubitrack.com/) 6 library and how to read it without rubiTrack. It covers libraries of rubiTrack for Mac. The iPhone version isn't tested. The differences in older versions are listed under "Older versions".

The format is not documented by the vendor. Field meanings marked "unconfirmed" are inferred from observed values.

## Library structure

A library is a macOS bundle with the extension `.rubitrack6`. A bundle is a directory that Finder displays as a single file.

| Path | Contents |
|---|---|
| `activityIds.list` | Text file, one activity UUID per line |
| `activities/X/Y/Z/<UUID>` | One record per activity |
| `tracks/X/Y/Z/<UUID>` | Track points for the activity with the same UUID |
| `core` | Activity type definitions, deleted-activity lists, sync state |
| `athlete` | Profile and dated body and threshold history |
| `equipment` | Equipment items, including images |
| `preferences` | UI settings and zone definitions |
| `zdindex` | Cached zone distribution per activity |
| `events`, `segments` | Events and segments |

`X`, `Y`, and `Z` are the first three characters of the UUID in uppercase. For example, activity `0A1B2C3D-...` is stored at `activities/0/A/1/0A1B2C3D-...`. Files have no extension.

An activity without recorded track points has no file in `tracks/`.

If the library is copied with macOS `tar`, the archive contains a `._` AppleDouble file beside each real file. These hold Finder metadata only. Exclude them on extraction:

```
tar -xzf library.tar.gz --exclude='._*'
```

## Reader script

`tools/rubitrack_decode.py` reads a library using only the Python standard library. It does not write to the library. It's the reader this document was worked out with. The exporter itself (`src/`) is a separate implementation in Rust.

```
tools/rubitrack_decode.py LIBRARY summary
tools/rubitrack_decode.py LIBRARY list
tools/rubitrack_decode.py LIBRARY activity UUID
tools/rubitrack_decode.py LIBRARY track UUID
tools/rubitrack_decode.py LIBRARY file NAME
```

`LIBRARY` is the path to the `.rubitrack6` directory. `NAME` is a top-level file such as `core`, `athlete`, `equipment`, `preferences`, or `zdindex`. The script can also be imported as a module (`load_file`, `load_activity`, `load_track`).

## Encoding

Every file except `activityIds.list` is an Apple binary property list in NSKeyedArchiver format. The plist contains a flat `$objects` array whose entries reference each other by `UID`, and a `$top` dictionary that names the root object. Python's `plistlib` parses the container. Resolving the `UID` references rebuilds the object graph.

Track files have one additional layer:

1. The outer archive has a single root key, `compressedTrackCache`, containing zlib-compressed bytes.
2. The decompressed bytes are a second NSKeyedArchiver plist with the root key `track`.

Decoding rules:

- **NSDate**: a float giving seconds since 2001-01-01 00:00:00 UTC. Add 978307200 to get a Unix timestamp.
- **Time zones**: all timestamps are UTC. Each activity has a `timeZoneName` field containing an IANA time zone name for conversion to local time.
- **NSDecimalNumber**: stored as class `NSDecimalNumberPlaceholder`. The value is `NS.mantissa` (a little-endian integer) multiplied by 10 to the power `NS.exponent`, negated if `NS.negative` is true. It appears in weather and athlete fields.
- **Units**: mostly SI. Distances are in metres, durations in seconds, speeds in m/s, temperatures in °C, weights in kg, power in watts, and energy in joules. Calories are in kcal, rates are in per-minute units (bpm, rpm, breaths/min), humidity is in percent, and wind angle is in degrees.
- **Custom classes**: `Activity`, `LapMetrics`, `TrackPoint`, `GeoCoordinate`, `Equipment`, and others. The reader script returns each as a dictionary with a `$class` key.
- **Optional fields**: most fields can be null. Some fields exist only on records written by newer rubiTrack versions.

## Activity record

Root key: `activity`. Class: `Activity`.

### Identity and description

| Field | Type | Description |
|---|---|---|
| `uniqueId` | String | UUID. Matches the filename. |
| `date` | NSDate | Start time |
| `timeZoneName` | String | IANA time zone name |
| `modifiedDate` | NSDate | Time of last edit in rubiTrack |
| `activityTypeId` | String | Key into the activity types in `core` |
| `location` | String | Free-text location name. There is no separate title field. |
| `plainNotes` | String | Notes as plain text |
| `equipmentIds` | List of strings | Equipment UUIDs. An activity can reference more than one item. |
| `tags` | List of strings | Tags |
| `route` | String | Route name |
| `regionInfoCity`, `regionInfoDivision`, `regionInfoCountryCode` | String | Reverse-geocoded start location |
| `editable` | Boolean | Set on most activities which were entered by hand. It is not a reliable marker: it has been observed set on an imported activity with a full track, and not set on an old activity with no track. |
| `mood`, `nrating`, `intensity`, `constitution`, `markers` | | Not observed with values |

### Summary metrics

| Field | Unit | Description |
|---|---|---|
| `ndistance`, `nrawDistance` | Metres | `nrawDistance` is the whole distance. rubiTrack displays it when "Original Device Data" is not checked. Unconfirmed: `ndistance` appears to be the distance with pauses removed. It is never more than `nrawDistance`, and `naverageSpeed` equals `ndistance` divided by `nduration`. |
| `nduration`, `nrawDuration` | Seconds | rubiTrack displays `nduration` as "Act. Duration" and `nrawDuration` as "Tot. Duration". |
| `naverageSpeed`, `nmaxSpeed`, `nminSpeed` | m/s | |
| `nascent`, `ndescent` | Metres | Descent is stored as a negative number. |
| `naverageHeartrate`, `nmaxHeartrate`, `nminHeartrate` | bpm | |
| `naverageCadence`, `nmaxCadence`, `nminCadence` | rpm | |
| `naveragePower`, `nmaxPower`, `nminPower` | Watts | |
| `totalEnergy` | Joules | |
| `ncalories` | kcal | |
| `trimp` | | Training impulse as computed by rubiTrack |
| `trainingStressLevel`, `trainingIntensity` | | rubiTrack displays these as "TSL" (Training Stress Level) and "TI" (Training Intensity). |
| `effectivePower` | Watts | Observed as null on activities and set on laps |
| `heartrateVariability` | | rubiTrack displays this as "HRV", with no unit. |
| `compressedRRData` | Milliseconds | RR intervals: gzip-compressed little-endian uint16 values |
| `respirationRate` | Breaths per minute | |
| `leftRightBalance` | | Pedalling balance summary |
| `leftPowerPhase`, `rightPowerPhase` | Degrees | `PowerPhase` object with `start`, `end`, `peakStart`, and `peakEnd` |
| `leftPlatformCenterOffset`, `rightPlatformCenterOffset` | | Pedalling dynamics summary |
| `formPower`, `legSpringStiffness`, `stanceTime`, `strideLength`, `verticalOscillation`, `verticalRatio` | | Running dynamics. Not observed with values. |

### Structure and nested objects

| Field | Description |
|---|---|
| `numberOfTrackPoints` | Zero or null means the activity has no track file. |
| `laps` | List of `LapMetrics`. Each has the same metric fields as the activity, plus `lapNumber`, `trackStartIndex`, and `trackEndIndex`. |
| `originalLapData` | List of dictionaries holding lap values as imported. Keys: `distance`, `totalTime`, `elapsedTime`, `avgHeartrate`, `maxHeartrate`, `avgSpeed`, `maxSpeed`, `avgCadence`, `maxCadence`, `avgPower`, `maxPower`, `calories`, `totalAscent`, `totalDescent`. |
| `startLocation`, `endLocation` | `GeoCoordinate` with `latitude`, `longitude`, `altitude`, and `altitudeRaw` |
| `extents` | `GeoMapExtents` with `northEast` and `southWest` coordinates |
| `weatherData` | `RubiWeatherData`. See below. |
| `bestSegments` | List of `RubiActivitySegment`. See below. |
| `importHash` | 64 hexadecimal characters. Unconfirmed: appears to be used to detect re-imports. |
| `importFileHashes` | List of 64-byte values. Unconfirmed: appear to be hashes of the imported files. |
| `heatmapData` | Binary. Not decoded. |
| `trackFlags` | Integer. Not decoded. Appears to be a bitmask of the channels present in the track. |
| `flags`, `importFlags`, `trackPeakIndexes` | Not decoded |
| `usesTrackWrappers` | Boolean. Observed as true on every record. |

`RubiWeatherData` fields:

| Field | Description |
|---|---|
| `temperature` | °C |
| `humidity` | Percent |
| `condition` | Free text with inconsistent capitalisation |
| `windSpeed`, `windGust` | m/s. rubiTrack displays `windSpeed` as "WSpd". It does not display `windGust`, so that unit is assumed. |
| `windAngle` | Degrees |
| `windDirection` | Compass abbreviation, for example `SW` |
| `uvIndex` | UV index |
| `date` | NSDate |

`RubiActivitySegment` describes a best effort over a fixed window. Fields: `type`, `units`, `value`, `trackStartIndex`, `trackEndIndex`, and `name`.

| `type` | Window | Observed `units` values |
|---|---|---|
| 0 | Metric distance, in metres | 200, 400, 800, 1000, 5000 |
| 1 | Imperial distance, in metres | 200, 402.336, 800, 1609.344, 4828.032 |
| 2 | Duration, in seconds | 120, 300, 900, 1800 |

Unconfirmed: `value` appears to be the best average speed over the window in m/s.

## Track points

Root key after decompression: `track`. The value is a list of `TrackPoint` objects in time order. The `trackStartIndex` and `trackEndIndex` fields in other records are indexes into this list.

| Field | Description |
|---|---|
| `timeStamp` | NSDate |
| `coordinate` | `GeoCoordinate`. `altitudeRaw` is the recorded altitude and `altitude` is the value corrected by rubiTrack. `latitude` and `longitude` are absent for indoor activities. |
| `nheartrate` | bpm |
| `distance` | Cumulative distance in metres |
| `speed` | m/s |
| `ncadence` | rpm |
| `temperature` | °C |
| `npower` | Watts |
| `respirationRate` | Breaths per minute |
| `timeStampOffset` | Present on a small number of points. Meaning unknown. |
| `pointFlags` | Bitmask with values 0 to 7. The value is 0 on most points. Not decoded. |

Every point has `timeStamp`, `coordinate`, and `pointFlags`. The other fields are present only if the channel was recorded.

A decompressed track uses about 340 bytes per point.

Left/right balance and power phase are stored only as activity and lap summaries. They are not stored per point.

## Activity types

Root key of `core`: `core`. Class: `RubiData`.

`activityTypes.items` is a list of `RubiActivityType` objects. An activity's `activityTypeId` matches the `uniqueId` of one of them.

| Field | Description |
|---|---|
| `uniqueId` | Identifier. Built-in types use a readable identifier such as `Biking`. User-defined types use a UUID. |
| `name` | Display name. A built-in type can be renamed, so the name can differ from the identifier. |
| `category` | Category key such as `AC:Biking` or `AC:Outdoors`. Zone definitions are keyed by category. |
| `hidden` | Boolean |
| `color`, `imageName`, `image_png` | Display attributes |

`activityTypes` also contains `defaultTypeId` and `idsOfTypesUsingPace`.

`core` also contains `deletedActivityIdsLocal` (UUIDs) and `deletedActivityImportHashes` (hashes). Unconfirmed: these appear to prevent deleted activities from being imported again.

## Equipment

Root key of `equipment`: `equipment`. Class: `RubiEquipment`.

`items` is a list of `Equipment` objects. Each UUID in an activity's `equipmentIds` matches the `uniqueId` of one of them.

| Field | Description |
|---|---|
| `uniqueId` | UUID referenced by activities |
| `name`, `brand` | Display name and manufacturer |
| `activityTypeId` | Activity type the item belongs to |
| `kind` | Free text |
| `retired` | Boolean |
| `date`, `purchasedOn`, `modifiedDate` | NSDate |
| `distance`, `duration`, `ascent`, `descent`, `usageCount` | Running totals in metres and seconds. These are cached values derived from the activities. |
| `initialDistance`, `initialDuration`, `initialAscent`, `initialDescent`, `initialUsageCount` | Starting offsets. Units unconfirmed. |
| `plainNotes`, `store`, `price`, `weight` | Optional details. `weight` is in kg. |
| `picture_png`, `scaledPicture_png`, `scaledGrayscalePicture_png` | Image bytes. `picture_png` can contain JPEG data despite its name. |
| `partIds`, `isUmbrellaItem` | Parent and part relationships between items. Not observed in use. |
| `maintenanceChecks`, `tags`, `rating`, `autoAssign` | Not observed with meaningful values |

## Athlete

Root key of `athlete`: `athlete`. Class: `RubiAthlete`.

Fields: `name`, `birthDay`, `gender`, `size` (height in metres), and `weightHistory`.

`weightHistory` is a list of `RubiAthleteWeightHistoryItem` objects. Each has a `date` and only the values recorded on that date:

| Field | Description |
|---|---|
| `nweight` | kg |
| `restingHeartrate`, `maximumHeartrate`, `recoveryHeartrate` | bpm |
| `restingHeartrateVariability` | HRV, with raw data in `restingHeartrateVariabilityRawData` |
| `basalMetabolicRate`, `activeMetabolicRate` | Unit unconfirmed, probably kcal per day |
| `lactateThresholdPower` | Watts |
| `VO2max` | VO2 max |

## Zones

Zone boundaries are not stored in activity records.

### Zone definitions

Zone definitions are stored in `preferences` at `variableConfiguration.store`. This is a dictionary keyed by activity category. The key `""` holds the default zones. A key such as `AC:Biking` holds the zones for that category. Each value has a `zonesConfiguration` object containing a `datedZones` list.

Each `RubiDocumentDatedZones` object has a `cutoffDate`, a `name`, and a `zones` list with one `RubiDocumentZones` object per metric. The data model allows several dated zone sets per category. A library whose zones have never been dated has one set per category with a null `cutoffDate`.

Each `RubiDocumentZones` object has:

- `type`: the metric (see the table below).
- `items`: a list of ten `RubiDocumentZone` objects with `name`, `maxValue`, and `color`.
- `topZoneIndex`: the index of the last zone in use.
- `zonesOptions`: an integer. Meaning unknown.

| `type` | Metric | Unit of `maxValue` |
|---|---|---|
| 0 | Speed | m/s |
| 1 | Pace (unconfirmed) | Seconds per km |
| 4 | Altitude | Metres |
| 6 | Heart rate | bpm |
| 7 | Cadence | rpm |
| 8 | Power | Watts |
| 10 | Unknown, possibly gradient | Fraction, in steps of 0.02 |

### Cached zone distribution

`zdindex` stores the computed zone distribution for each activity. Root key: `zdindex`. It contains one dictionary, `index`.

- Keys of `index` have the form `b:<basis>/t:<type>`. `<type>` is the zone type from the table above. `<basis>` is 0 or 1.
- Each value maps an activity UUID to a `RubiDocumentZonesCounter` object.
- The `counters` field of that object maps a zone index to a `RubiDocumentZoneCounter` with a `units` value.

With basis 0, `units` values are fractional and are consistent with seconds spent in each zone. With basis 1, `units` values are whole numbers. What basis 1 counts is not known.

It is not known whether rubiTrack recalculates `zdindex` when zone definitions change.

## Older versions

Checked on 2026-Dec-12 against one library of each version. All four were the same library, upgraded over time.

- **rubiTrack 5** (`.rubitrack5`): the same layout as rubiTrack 6. The exporter reads it unchanged.
- **rubiTrack 4** (`.rubitrack4`): the same layout as rubiTrack 6. The library also contains a file named `activityIds`, which is a binary property list. Its relationship to `activityIds.list` is not known. The exporter reads `activityIds.list` and ignores it.
- **rubiTrack 3** (`.rubitrack3`): a different layout, which the exporter does not read.
  - `activities` is a single file, not a directory. It is one NSKeyedArchiver archive whose root key `activities` holds a list of every `Activity` object.
  - There is no `activityIds.list`.
  - `tracks/X/Y/Z/<UUID>` is laid out and encoded as in rubiTrack 6.
  - The activity's notes are in `notes`, an `NSAttributedString`. There is no `plainNotes`.
  - A `GeoCoordinate` has `latitude`, `longitude`, and a boolean `GD`. It has no `altitude` or `altitudeRaw`. Where the altitude is stored, and what `GD` means, are not known.

## Data not stored in a library

- Original FIT, GPX, or TCX files. Only hashes of them are stored.
- Zone boundaries per activity.
- Per-point pedalling dynamics.

## Open questions

- The hash algorithm and input for `importHash` and `importFileHashes`. If either is a plain hash of the imported file, it can link an activity to its original recording.
- The bit meanings of `trackFlags`, `flags`, `importFlags`, and `pointFlags`.
- The layout of `heatmapData`.
- What `zdindex` basis 1 counts.
- The unit of weather `windGust` (`windSpeed` is confirmed as m/s) and of equipment `initialDistance` (and the other `initial*` offsets).
- The structure of `events` and `segments` when they contain items.
