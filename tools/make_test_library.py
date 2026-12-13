#!/usr/bin/env python3
"""Write a synthetic rubiTrack 6 library, for trying the exporter end to end.

Usage: make_test_library.py LIBRARY [ACTIVITIES] [POINTS_PER_ACTIVITY]

The tracks are random walks around made-up places. The files are written by
Python's plistlib, which is a different writer from the one in the Rust
tests, so this also checks the reader against a second implementation.
Standard library only.
"""

import plistlib
import random
import sys
import uuid
import zlib
from pathlib import Path
from plistlib import UID

TYPES = [
    ("Biking", "Biking"),
    ("MountainBiking", "Mountain Biking"),
    ("Walking", "Walking/Hiking"),
    (str(uuid.UUID(int=1)).upper(), "Dog Walking"),
    (str(uuid.UUID(int=2)).upper(), "Racing"),
]
EQUIPMENT = [(str(uuid.UUID(int=100 + i)).upper(), name) for i, name in enumerate(["Trail bike", "Road bike", "Boots"])]
LOCATIONS = ["North loop", "Zürich & back", "2024", "River <east>", None]


class Archive:
    def __init__(self):
        self.objects = ["$null"]
        self.classes = {}

    def add(self, obj):
        self.objects.append(obj)
        return UID(len(self.objects) - 1)

    def obj(self, cls, **fields):
        if cls not in self.classes:
            self.classes[cls] = self.add({"$classname": cls, "$classes": [cls, "NSObject"]})
        return self.add({"$class": self.classes[cls], **fields})

    def text(self, s):
        return UID(0) if s is None else self.add(s)

    def array(self, items):
        return self.obj("NSMutableArray", **{"NS.objects": list(items)})

    def date(self, seconds):
        return self.obj("NSDate", **{"NS.time": float(seconds)})

    def dump(self, key, root):
        return plistlib.dumps(
            {"$version": 100000, "$archiver": "NSKeyedArchiver", "$top": {key: root}, "$objects": self.objects},
            fmt=plistlib.FMT_BINARY,
        )


def shard(library, kind, uid):
    d = library / kind / uid[0] / uid[1] / uid[2]
    d.mkdir(parents=True, exist_ok=True)
    return d / uid


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    library = Path(argv[1])
    count = int(argv[2]) if len(argv) > 2 else 20
    points = int(argv[3]) if len(argv) > 3 else 500
    rng = random.Random(1)
    library.mkdir(parents=True, exist_ok=True)

    a = Archive()
    items = a.array(a.obj("RubiActivityType", uniqueId=a.text(i), name=a.text(n), hidden=False) for i, n in TYPES)
    core = a.obj("RubiData", activityTypes=a.obj("RubiActivityTypes", items=items, defaultTypeId=a.text("Biking")))
    (library / "core").write_bytes(a.dump("core", core))

    a = Archive()
    items = a.array(a.obj("Equipment", uniqueId=a.text(i), name=a.text(n), retired=False) for i, n in EQUIPMENT)
    (library / "equipment").write_bytes(a.dump("equipment", a.obj("RubiEquipment", items=items)))

    ids = []
    for n in range(count):
        uid = str(uuid.UUID(int=rng.getrandbits(128), version=4)).upper()
        ids.append(uid)
        start = 600_000_000 + n * 86_400
        # Every fifth activity is indoor, every seventh has no track at all.
        indoor, no_track = n % 5 == 4, n % 7 == 6
        a = Archive()
        activity = a.obj(
            "Activity",
            uniqueId=a.text(uid),
            activityTypeId=a.text(TYPES[n % len(TYPES)][0]),
            date=a.date(start),
            modifiedDate=a.date(start + 3600),
            timeZoneName=a.text("Etc/UTC"),
            location=a.text(LOCATIONS[n % len(LOCATIONS)]),
            plainNotes=a.text("Synthetic activity %d" % n if n % 2 else None),
            route=a.text("Loop %d" % (n % 3) if n % 3 else None),
            tags=a.array(a.text(t) for t in ["wet", "night"][: n % 3]),
            equipmentIds=a.array(a.text(EQUIPMENT[k][0]) for k in range(n % 3)),
            numberOfTrackPoints=0 if no_track else points,
            ndistance=1000.0 * n,
            heatmapData=bytes(64),
            usesTrackWrappers=True,
        )
        shard(library, "activities", uid).write_bytes(a.dump("activity", activity))
        if no_track:
            continue

        a = Archive()
        lat, lon = rng.uniform(-60, 60), rng.uniform(-170, 170)
        track = []
        for i in range(points):
            lat += rng.uniform(-1e-4, 1e-4)
            lon += rng.uniform(-1e-4, 1e-4)
            position = {} if indoor else {"latitude": lat, "longitude": lon}
            track.append(
                a.obj(
                    "TrackPoint",
                    timeStamp=a.date(start + i),
                    coordinate=a.obj("GeoCoordinate", altitude=200 + i * 0.1, altitudeRaw=201 + i * 0.1, **position),
                    pointFlags=0,
                    nheartrate=120 + i % 40,
                    distance=i * 7.5,
                    speed=7.5,
                    ncadence=80,
                    npower=200 + i % 50,
                )
            )
        inner = a.dump("track", a.array(track))
        a = Archive()
        shard(library, "tracks", uid).write_bytes(a.dump("compressedTrackCache", a.add(zlib.compress(inner))))

    (library / "activityIds.list").write_text("\n".join(ids) + "\n")
    print(f"{count} activities, {points} points each, in {library}")


if __name__ == "__main__":
    main(sys.argv)
