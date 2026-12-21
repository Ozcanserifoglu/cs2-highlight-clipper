"""Cross-check cs2clip's parser against demoparser2 (pip install demoparser2 pandas pyarrow).

Usage: python scripts/validate_against_demoparser2.py DEMO [TIMELINE_JSON]
If TIMELINE_JSON is missing it runs `cs2clip dump` (needs a release build).
Prints the largest differences in position, view angles and spotted flags.
"""
import json
import math
import subprocess
import sys

from demoparser2 import DemoParser

demo = sys.argv[1]
tl_path = sys.argv[2] if len(sys.argv) > 2 else "/tmp/cs2clip-timeline.json"
if len(sys.argv) <= 2:
    subprocess.run(["target/release/cs2clip", "dump", demo, "--out", tl_path], check=True)
tl = json.load(open(tl_path))

slot_by_steamid = {p["steamid"]: p["slot"] for p in tl["players"]}
ours = {}
for slot, track in enumerate(tl["tracks"]):
    for s in track:
        ours[(slot, s["tick"])] = s

all_ticks = sorted({t for (_, t) in ours})
ticks = all_ticks[:: max(1, len(all_ticks) // 400)]
df = DemoParser(demo).parse_ticks(["X", "Y", "Z", "pitch", "yaw", "is_alive", "user_id", "spotted", "approximate_spotted_by"], ticks=ticks)

def adiff(a, b):
    d = (a - b + 180) % 360 - 180
    return abs(d)

n = pos_max = ang_max = 0
spot_mismatch = 0
slot_mismatch = 0
for row in df.itertuples():
    if not row.is_alive:
        continue
    slot = slot_by_steamid.get(int(row.steamid))
    if slot is None:
        continue
    if slot != row.user_id:
        slot_mismatch += 1
    s = ours.get((slot, row.tick))
    if s is None:
        continue
    n += 1
    p = s["pos"]
    pos_max = max(pos_max, math.dist(p, (row.X, row.Y, row.Z)))
    ang_max = max(ang_max, adiff(s["pitch"], row.pitch), adiff(s["yaw"], row.yaw))
    theirs = {slot_by_steamid.get(int(x)) for x in (row.approximate_spotted_by or [])}
    mine = {i for i in range(64) if s["spotted_by"] >> i & 1}
    if theirs != mine:
        spot_mismatch += 1
        if spot_mismatch <= 5:
            print("spotted differs", row.tick, row.name, "ours", sorted(mine), "demoparser2", sorted(x for x in theirs if x is not None))

print(f"compared {n} samples")
print(f"max position difference {pos_max:.3f} units")
print(f"max angle difference {ang_max:.3f} degrees")
print(f"spotted_by mismatches {spot_mismatch}")
print(f"slot != user_id {slot_mismatch}")
