#!/usr/bin/env python3
"""Read a rubiTrack 6 library (a .rubitrack6 folder) without rubiTrack.

The format is documented in docs/rubitrack-library-format.md.

Usage:
  rubitrack_decode.py LIBRARY summary            counts by year and activity type
  rubitrack_decode.py LIBRARY list               one line per activity
  rubitrack_decode.py LIBRARY activity ID        one activity record as JSON
  rubitrack_decode.py LIBRARY track ID           that activity's track points as JSON
  rubitrack_decode.py LIBRARY file NAME          a top-level file (core, athlete,
                                                 equipment, preferences, zdindex) as JSON

Also usable as a module: load_file(), load_activity(), load_track().
Standard library only. Read-only: it never writes to the library.
"""

import collections
import datetime as dt
import json
import plistlib
import sys
import zlib
from pathlib import Path
from plistlib import UID

# NSDate values are seconds since this moment.
NS_EPOCH = dt.datetime(2001, 1, 1, tzinfo=dt.timezone.utc)

_LISTS = {"NSArray", "NSMutableArray", "NSSet", "NSMutableSet", "NSOrderedSet"}
_DICTS = {"NSDictionary", "NSMutableDictionary"}


def unarchive(data):
    """Decode NSKeyedArchiver bytes into plain Python objects.

    Custom classes become dicts with a "$class" key. NSDate becomes an aware
    UTC datetime. NSDecimalNumber becomes a float.
    """
    plist = plistlib.loads(data)
    objects = plist["$objects"]
    cache = {}

    def resolve(v):
        if isinstance(v, list):
            return [resolve(x) for x in v]
        if isinstance(v, dict):
            return {k: resolve(x) for k, x in v.items()}
        if not isinstance(v, UID):
            return v
        i = v.data
        if i in cache:
            return cache[i]
        o = objects[i]
        if o == "$null":
            return None
        if not isinstance(o, dict) or "$class" not in o:
            cache[i] = o
            return o
        cls = objects[o["$class"].data]["$classname"]
        if cls in _LISTS:
            out = cache[i] = []
            out.extend(resolve(x) for x in o.get("NS.objects", []))
            return out
        if cls in _DICTS:
            out = cache[i] = {}
            for k, x in zip(o.get("NS.keys", []), o.get("NS.objects", [])):
                out[resolve(k)] = resolve(x)
            return out
        if cls in ("NSString", "NSMutableString"):
            return o.get("NS.string")
        if cls in ("NSData", "NSMutableData"):
            return o.get("NS.data")
        if cls == "NSDate":
            return NS_EPOCH + dt.timedelta(seconds=o["NS.time"])
        if cls == "NSDecimalNumberPlaceholder":
            mantissa = int.from_bytes(o["NS.mantissa"], "little")
            value = mantissa * 10.0 ** o["NS.exponent"]
            return -value if o.get("NS.negative") else value
        out = cache[i] = {"$class": cls}
        for k, x in o.items():
            if k != "$class":
                out[k] = resolve(x)
        return out

    return {k: resolve(v) for k, v in plist["$top"].items()}


def _shard(library, kind, uid):
    uid = uid.upper()
    return Path(library) / kind / uid[0] / uid[1] / uid[2] / uid


def load_file(library, name):
    """Load a top-level file: core, athlete, equipment, preferences, zdindex, events, segments."""
    top = unarchive((Path(library) / name).read_bytes())
    return next(iter(top.values()))


def load_activity(library, uid):
    return unarchive(_shard(library, "activities", uid).read_bytes())["activity"]


def load_track(library, uid):
    """Return the list of TrackPoint dicts, or [] if the activity has no track file."""
    path = _shard(library, "tracks", uid)
    if not path.exists():
        return []
    outer = unarchive(path.read_bytes())
    return unarchive(zlib.decompress(outer["compressedTrackCache"]))["track"]


def activity_ids(library):
    return (Path(library) / "activityIds.list").read_text().split()


def activity_type_names(library):
    """Map activityTypeId to its display name."""
    return {t["uniqueId"]: t["name"] for t in load_file(library, "core")["activityTypes"]["items"]}


def _jsonable(o):
    if isinstance(o, dt.datetime):
        return o.isoformat()
    if isinstance(o, bytes):
        return f"<{len(o)} bytes>"
    raise TypeError(type(o).__name__)


def _dump(o):
    json.dump(o, sys.stdout, indent=2, default=_jsonable, ensure_ascii=False)
    print()


def main(argv):
    if len(argv) < 3 or argv[2] not in ("summary", "list", "activity", "track", "file"):
        sys.exit(__doc__)
    library, cmd = argv[1], argv[2]
    if cmd in ("activity", "track", "file") and len(argv) < 4:
        sys.exit(__doc__)

    if cmd == "activity":
        _dump(load_activity(library, argv[3]))
    elif cmd == "track":
        _dump(load_track(library, argv[3]))
    elif cmd == "file":
        _dump(load_file(library, argv[3]))
    else:
        names = activity_type_names(library)
        by_year = collections.Counter()
        by_type = collections.Counter()
        for uid in activity_ids(library):
            a = load_activity(library, uid)
            kind = names.get(a["activityTypeId"], a["activityTypeId"])
            if cmd == "list":
                miles = (a.get("ndistance") or 0) / 1609.344
                print(f"{a['date']:%Y-%m-%d %H:%M}Z  {uid}  {miles:7.1f} mi  {kind:16s} {a.get('location') or ''}")
            by_year[a["date"].year] += 1
            by_type[kind] += 1
        if cmd == "summary":
            print(f"{sum(by_year.values())} activities")
            for year, n in sorted(by_year.items()):
                print(f"  {year}: {n}")
            for kind, n in by_type.most_common():
                print(f"  {kind}: {n}")


if __name__ == "__main__":
    main(sys.argv)
