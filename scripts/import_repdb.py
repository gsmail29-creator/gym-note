#!/usr/bin/env python3
"""Import exercise context + local illustration images from RepDB free tier.

RepDB free tier license: free for commercial in-app use with visible attribution
"Exercise data by RepDB (repdb.co)"; no redistribution as a dataset/API; see
https://github.com/RepDB/exercise-dataset/blob/main/LICENSE-DATA.md

Usage:
  python3 scripts/import_repdb.py [--zip /tmp/repdb-free.zip] [--json free.json] \
      [--db gym-note.db] [--images-dir uploads/exercises] [--keep-free-exercise-db-media]

If --zip is omitted it downloads the official free-tier archive (32 MB).
Images are extracted into <images-dir>/flat and served from /exercise-images/flat/...
"""
import argparse
import json
import os
import re
import sqlite3
import urllib.request
import zipfile

ZIP_URL = "https://cdn.repdb.co/repdb-assets/site/repdb-free.zip"
ATTRIBUTION = "Exercise data by RepDB (repdb.co)"
LICENSE_TEXT = "RepDB Free Tier - commercial in-app use with attribution required"

# High-confidence mappings where our TrainHeroic-style names differ from RepDB names.
CURATED = {
    "back squat": "Barbell Back Squat",
    "incline bench press": "Incline Barbell Bench Press",
    "barbell row": "Bent-Over Barbell Row",
    "bent over row": "Bent-Over Barbell Row",
    "dumbbell row": "Bent-Over Dumbbell Row",
    "1-arm db row": "Bent-Over Dumbbell Row",
    "1-arm kb row": "One Arm Kettlebell Row",
    "straight arm pulldown": "Straight-Arm Pulldown",
    "dumbbell curl": "Dumbbell Bicep Curl",
    "hammer curl": "Dumbbell Hammer Curl",
    "seated incline db curls": "Incline Dumbbell Curl",
    "triceps pushdown": "Cable Tricep Pushdown",
    "overhead triceps extension": "Overhead Tricep Extension",
    "chest dip": "Chest Dips",
    "bicycle sit-ups": "Bicycle Crunch",
    "standing calf raise": "Machine Calf Raise",
    "calf raise off leg press": "Leg Press Calf Raise",
    "leg curl": "Lying Leg Curl",
    "seated hamstring curl (machine)": "Seated Leg Curl",
    "assault bike": "Air Bike",
    "treadmill run": "Treadmill Running",
    "walking lunge": "Walking Lunge",
    "lunge walk": "Walking Lunge",
    "db walking lunge": "Dumbbell Lunge",
    "barbell upright row": "Barbell Upright Row",
    "standing db upright row": "Dumbbell Upright Row",
    "db front raise": "Dumbbell Front Raise",
    "db shrug": "Dumbbell Shrug",
    "barbell shrug": "Barbell Shrug",
    "close grip push-up": "Close Grip Push Ups",
    "feet elevated push-up": "Decline Push-Up",
    "weighted pull ups": "Weighted Pull-Up",
    "chin-up": "Chin-Ups",
    "lateral raise": "Dumbbell Lateral Raise",
    "rear delt fly": "Rear Delt Fly",
    "face pull": "Cable Face Pull",
    "farmer's carry": "Dumbbell Farmer's Walk",
    "farmers carry": "Dumbbell Farmer's Walk",
    "reverse lunges": "Reverse Lunge",
    "paused back squat": "Pause Squat",
    "glute bridge": "Glute Bridge",
    "bulgarian split squat": "Bulgarian Split Squat",
    "bb bulgarian split squat": "Barbell Bulgarian Split Squat",
    "db bulgarian split squat": "Dumbbell Split Squat",
    "front squat": "Front Squat",
    "goblet squat": "Goblet Squat",
    "box squat": "Box Squat",
    "hip thrust": "Barbell Hip Thrust",
    "romanian deadlift": "Romanian Deadlift",
    "db rdl": "Dumbbell Romanian Deadlift",
    "sumo deadlift": "Sumo Deadlift",
    "hex bar deadlift": "Hex Bar Deadlift",
    "deadlift": "Barbell Deadlift",
    "overhead press": "Barbell Overhead Press",
    "seated dumbbell shoulder press": "Seated Dumbbell Shoulder Press",
    "arnold press": "Arnold Press",
    "pull-up": "Pull-Up",
    "lat pulldown": "Lat Pulldown",
    "seated cable row": "Seated Cable Row",
    "cable fly": "Cable Fly",
    "dumbbell fly": "Dumbbell Fly",
    "dumbbell bench press": "Dumbbell Bench Press",
    "bench press": "Barbell Bench Press",
    "close-grip bench press": "Close-Grip Bench Press",
    "skull crusher": "Skull Crusher",
    "preacher curl": "Preacher Curl",
    "ez bar curl": "EZ-Bar Curl",
    "db tricep extension": "Dumbbell Tricep Extension",
    "db shoulder press": "Dumbbell Shoulder Press",
    "db squat": "Dumbbell Squat",
    "db pullover": "Dumbbell Pullover",
    "chest-supported db row": "Chest-Supported Dumbbell Row",
    "kettlebell swing": "Kettlebell Swing",
    "push press": "Push Press",
    "inverted row": "Inverted Row",
    "leg press": "Leg Press",
    "leg extension": "Leg Extension",
    "plank": "Plank",
    "hanging leg raise": "Hanging Leg Raise",
    "cable crunch": "Cable Crunch",
    "dead bug": "Dead Bug",
    "ab wheel rollout": "Ab Wheel Rollout",
    "jump rope": "Jump Rope",
    "rowing machine": "Rowing Machine",
    "stationary bike": "Stationary Bike",
    "step-ups": "Step Ups",
    "bb step up": "Step Ups",
    "db step up": "Step Ups",
    "db floor press": "Dumbbell Floor Press",
    "floor press": "Floor Press",
    "db push press": "Dumbbell Push Press",
    "db front raise": "Dumbbell Front Raise",
    "db side bend": "Dumbbell Side Bend",
    "seated db press": "Seated Dumbbell Shoulder Press",
    "db bicep curls": "Dumbbell Bicep Curl",
    "db curl": "Dumbbell Bicep Curl",
}

EQUIPMENT_MAP = {
    "resistance_band": "band",
    "loop_band": "band",
    "ez_bar": "barbell",
    "smith_machine": "machine",
    "pull_up_bar": "bodyweight",
    "flat_bench": "dumbbell",
    "suspension_trainer": "trx",
    "rings": "ring",
    "bosu_ball": "bosu ball",
    "stability_ball": "exercise ball",
    "plates": "plate",
    "leg_press": "machine",
    "dip_station": "bodyweight",
    "dip_machine": "machine",
    "chest_press_machine": "machine",
    "leg_curl": "machine",
    "leg_extension": "machine",
    "hack_squat": "machine",
    "treadmill": "machine",
    "air_bike": "machine",
    "lat_pulldown_machine": "machine",
    "high_row_machine": "machine",
    "shoulder_press_machine": "machine",
    "glute_ham_developer": "machine",
    "ab_wheel": "ab wheel",
    "plyo_box": "box",
    "battle_rope": "rope",
}


def norm(name: str) -> str:
    s = name.lower().replace("’", "'").replace("–", "-").replace("—", "-")
    s = s.replace("w/o", "without ").replace("w/", "with ").replace("&", " and ")
    s = s.replace("_", " ").replace("-", " ").replace("/", " ").replace("'", "")
    words = []
    for w in s.split():
        words.append(
            {
                "db": "dumbbell",
                "bb": "barbell",
                "kb": "kettlebell",
                "sa": "single arm",
                "sl": "single leg",
                "oh": "overhead",
                "rdl": "romanian deadlift",
                "ohp": "overhead press",
            }.get(w, w)
        )
    return re.sub(r"\s+", " ", " ".join(words)).strip()


def compact(name: str) -> str:
    return re.sub(r"[^a-z0-9]", "", name.lower())


def cap(s: str) -> str:
    return s[:1].upper() + s[1:] if s else s


def load_data(args):
    zip_path = args.zip
    if not zip_path and not args.json:
        zip_path = "/tmp/repdb-free.zip"
        if not os.path.exists(zip_path):
            print("Downloading RepDB free archive…")
            urllib.request.urlretrieve(ZIP_URL, zip_path)
    if args.json:
        with open(args.json, encoding="utf-8") as f:
            data = json.load(f)
        zf = zipfile.ZipFile(zip_path) if zip_path and os.path.exists(zip_path) else None
        return data["exercises"], zf
    zf = zipfile.ZipFile(zip_path)
    with zf.open("free.json") as f:
        data = json.load(f)
    return data["exercises"], zf


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--zip", default=None)
    ap.add_argument("--json", default=None)
    ap.add_argument("--db", default="gym-note.db")
    ap.add_argument("--images-dir", default="uploads/exercises")
    ap.add_argument("--keep-free-exercise-db-media", action="store_true")
    args = ap.parse_args()

    exercises, zf = load_data(args)
    by_lower = {e["name_en"].strip().lower(): e for e in exercises}
    by_name = {e["name_en"]: e for e in exercises}

    conn = sqlite3.connect(args.db)
    conn.execute("PRAGMA foreign_keys = ON")
    conn.row_factory = sqlite3.Row

    rows = conn.execute(
        "SELECT id, name, description, cues, equipment, secondary_muscles, keywords FROM exercises"
    ).fetchall()
    ex_by_id = {e["id"]: e for e in rows}
    aliases = conn.execute("SELECT exercise_id, alias FROM exercise_aliases").fetchall()
    name_lookup = {norm(e["name"]): e["id"] for e in rows}
    compact_lookup = {compact(e["name"]): e["id"] for e in rows}
    alias_lookup = {}
    for a in aliases:
        if a["exercise_id"] in ex_by_id:
            alias_lookup[norm(a["alias"])] = a["exercise_id"]
            compact_lookup.setdefault(compact(a["alias"]), a["exercise_id"])

    ex_aliases = {}
    for a in aliases:
        if a["exercise_id"] in ex_by_id:
            ex_aliases.setdefault(a["exercise_id"], set()).add(norm(a["alias"]))
    feed_by_norm = {}
    for fe in exercises:
        feed_by_norm.setdefault(norm(fe["name_en"]), fe)

    def resolve(ex):
        target = CURATED.get(ex["name"].strip().lower())
        if target:
            entry = by_lower.get(target.lower()) or by_name.get(target)
            if entry:
                return entry, True
            print(f"warning: curated RepDB target missing: {ex['name']} -> {target}")
        key = norm(ex["name"])
        # Exact/normalized/compact canonical name vs feed name.
        fe = feed_by_norm.get(key)
        if fe:
            return fe, False
        for f in exercises:
            if compact(f["name_en"]) == compact(ex["name"]):
                return f, False
        # Any known alias of this exercise that matches a RepDB name.
        for alias_norm in ex_aliases.get(ex["id"], ()):  # aliases (normalized)
            f = feed_by_norm.get(alias_norm)
            if f:
                return f, False
        return None, False

    if not args.keep_free_exercise_db_media:
        cur = conn.execute("DELETE FROM exercise_media WHERE source = 'free-exercise-db'")
        print(f"Removed {cur.rowcount} old free-exercise-db demo media rows")
    conn.execute("DELETE FROM exercise_media WHERE source = 'RepDB'")

    os.makedirs(os.path.join(args.images_dir, "flat"), exist_ok=True)
    image_base = "/exercise-images/flat/"
    matched = 0
    updated = 0
    aliases_added = 0
    media_added = 0
    extracted = 0

    for ex in rows:
        entry, curated = resolve(ex)
        if entry is None:
            continue
        matched += 1
        fe_name = entry["name_en"]

        primary = ", ".join(m.replace("_", " ") for m in (entry.get("primary_muscles") or []))
        secondary = ", ".join(m.replace("_", " ") for m in (entry.get("secondary_muscles") or []))
        category = entry.get("category") or "exercise"
        difficulty = entry.get("difficulty") or ""
        mechanic = entry.get("mechanic") or ""
        desc = cap(difficulty)
        if category:
            desc += f" {category}"
        if mechanic:
            desc += f" {mechanic}"
        desc = desc.strip()
        desc += f" movement targeting {primary}." if primary else "."
        instructions = "\n".join(entry.get("instructions_en") or [])
        equip_raw = (entry.get("equipment") or "").strip().lower()
        equip = EQUIPMENT_MAP.get(equip_raw, equip_raw.replace("_", " "))
        if not equip and entry.get("is_bodyweight"):
            equip = "bodyweight"
        keywords_parts = []
        for k in (entry.get("tags") or []) + (entry.get("goals") or []):
            if k and k not in keywords_parts:
                keywords_parts.append(k)
        kw = ", ".join(keywords_parts)

        changed = False
        if not (ex["description"] or "").strip() and desc:
            conn.execute("UPDATE exercises SET description = ? WHERE id = ?", (desc, ex["id"]))
            changed = True
        if not (ex["cues"] or "").strip() and instructions:
            conn.execute("UPDATE exercises SET cues = ? WHERE id = ?", (instructions, ex["id"]))
            changed = True
        if not (ex["secondary_muscles"] or "").strip() and secondary:
            conn.execute("UPDATE exercises SET secondary_muscles = ? WHERE id = ?", (secondary, ex["id"]))
            changed = True
        if not (ex["equipment"] or "").strip() and equip:
            conn.execute("UPDATE exercises SET equipment = ? WHERE id = ?", (equip, ex["id"]))
            changed = True
        if not (ex["keywords"] or "").strip() and kw:
            conn.execute("UPDATE exercises SET keywords = ? WHERE id = ?", (kw, ex["id"]))
            changed = True
        if changed:
            updated += 1

        if fe_name and norm(fe_name) != norm(ex["name"]):
            na = norm(fe_name)
            cur = conn.execute(
                """INSERT INTO exercise_aliases (alias, alias_norm, exercise_id, source)
                   VALUES (?, ?, ?, 'RepDB')
                   ON CONFLICT(alias_norm) DO NOTHING""",
                (fe_name, na, ex["id"]),
            )
            aliases_added += cur.rowcount

        flat = (entry.get("images") or {}).get("flat") or []
        image_paths = []
        if isinstance(flat, dict):
            image_paths = [v for v in flat.values() if isinstance(v, str)]
        elif isinstance(flat, list):
            for key in flat:
                if key in ("main", "start", "peak"):
                    image_paths.append(f"images/flat/{entry['id']}-{key}.webp")
                else:
                    image_paths.append(str(key))
        elif isinstance(flat, str):
            image_paths = [flat]
        for idx, rel in enumerate(image_paths):
            arc = rel if rel.startswith("images/") else f"images/flat/{rel}"
            if zf is not None and arc in zf.namelist():
                filename = os.path.basename(arc)
                dest = os.path.join(args.images_dir, "flat", filename)
                if not os.path.exists(dest):
                    with open(dest, "wb") as out:
                        out.write(zf.read(arc))
                    extracted += 1
                url = image_base + filename
            else:
                # Fall back to external raw GitHub URL if zip lacks a file.
                url = f"https://raw.githubusercontent.com/RepDB/exercise-dataset/main/{arc}"
            cur = conn.execute(
                """INSERT INTO exercise_media
                       (exercise_id, kind, url, source, license, attribution, demo_only, sort_order)
                   VALUES (?, 'image', ?, 'RepDB', ?, ?, 0, ?)
                   ON CONFLICT(exercise_id, url) DO UPDATE SET
                       sort_order = excluded.sort_order,
                       source = excluded.source,
                       license = excluded.license,
                       attribution = excluded.attribution,
                       demo_only = 0""",
                (ex["id"], url, LICENSE_TEXT, ATTRIBUTION, idx),
            )
            media_added += 1

    conn.commit()
    print(f"Matched {matched} RepDB exercises; updated context on {updated}; added {aliases_added} aliases")
    print(f"Added {media_added} local image links; extracted {extracted} new webp files into {args.images_dir}/flat")
    print("Required attribution: Exercise data by RepDB (repdb.co)")


if __name__ == "__main__":
    main()
