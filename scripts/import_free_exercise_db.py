#!/usr/bin/env python3
"""Import exercise context (text only) from yuhonas/free-exercise-db into GymNote.

The free-exercise-db JSON data is released under the Unlicense (public domain).
Its exercise images are NOT clearly public domain per the repo README, so this
script intentionally imports text context only (description, cues/instructions,
secondary muscles, equipment, aliases), never images.

Usage:
  python3 scripts/import_free_exercise_db.py [--json /path/to/exercises.json] [--db gym-note.db]

If --json is omitted it downloads dist/exercises.json from GitHub.
"""
import argparse
import difflib
import json
import re
import sqlite3
import urllib.request

DEFAULT_URL = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/main/dist/exercises.json"

# Curated matches where our (TrainHeroic-influenced) names differ from free-exercise-db names.
# Only high-confidence pairs; variants (incline/pause/band/assisted/single-arm etc.) are left alone.
CURATED = {
    "back squat": "Barbell Squat",
    "front squat": "Front Barbell Squat",
    "bench press": "Barbell Bench Press - Medium Grip",
    "incline bench press": "Barbell Incline Bench Press - Medium Grip",
    "close-grip bench press": "Close-Grip Barbell Bench Press",
    "dumbbell fly": "Dumbbell Flyes",
    "deadlift": "Barbell Deadlift",
    "sumo deadlift": "Sumo Deadlift",
    "hex bar deadlift": "Trap Bar Deadlift",
    "overhead press": "Barbell Shoulder Press",
    "seated dumbbell shoulder press": "Seated Dumbbell Press",
    "arnold press": "Arnold Dumbbell Press",
    "lateral raise": "Side Lateral Raise",
    "pull-up": "Pullups",
    "weighted pull ups": "Weighted Pull Ups",
    "lat pulldown": "Wide-Grip Lat Pulldown",
    "seated cable row": "Seated Cable Rows",
    "barbell row": "Bent Over Barbell Row",
    "bent over row": "Bent Over Barbell Row",
    "1-arm db row": "One-Arm Dumbbell Row",
    "1-arm kb row": "One-Arm Kettlebell Row",
    "straight arm pulldown": "Straight-Arm Pulldown",
    "dumbbell curl": "Dumbbell Bicep Curl",
    "hammer curl": "Hammer Curls",
    "seated incline db curls": "Incline Dumbbell Curl",
    "triceps pushdown": "Triceps Pushdown",
    "skull crusher": "EZ-Bar Skullcrusher",
    "overhead triceps extension": "Standing Dumbbell Triceps Extension",
    "chest dip": "Dips - Chest Version",
    "ab wheel rollout": "Ab Roller",
    "oblique crunch": "Oblique Crunches",
    "bicycle sit-ups": "Air Bike",
    "standing calf raise": "Standing Calf Raises",
    "calf raise off leg press": "Calf Press On The Leg Press Machine",
    "leg extension": "Leg Extensions",
    "leg curl": "Lying Leg Curls",
    "seated hamstring curl (machine)": "Seated Leg Curl",
    "glute bridge": "Butt Lift (Bridge)",
    "farmers carry": "Farmer's Walk",
    "rowing machine": "Rowing, Stationary",
    "stationary bike": "Bicycling, Stationary",
    "treadmill run": "Running, Treadmill",
    "jump rope": "Rope Jumping",
    "assault bike": "Bicycling, Stationary",
    "walking lunge": "Bodyweight Walking Lunge",
    "lunge walk": "Bodyweight Walking Lunge",
    "db walking lunge": "Dumbbell Lunges",
    "db step up": "Dumbbell Step Ups",
    "bb step up": "Barbell Step Ups",
    "barbell upright row": "Upright Barbell Row",
    "standing db upright row": "Standing Dumbbell Upright Row",
    "db front raise": "Front Dumbbell Raise",
    "db shrug": "Dumbbell Shrug",
    "barbell shrug": "Barbell Shrug",
    "close grip push-up": "Push-Ups - Close Triceps Position",
    "feet elevated push-up": "Push-Ups With Feet Elevated",
    "dumbbell bench press": "Dumbbell Bench Press",
    "incline dumbbell press": "Incline Dumbbell Press",
    "romanian deadlift": "Romanian Deadlift",
    "goblet squat": "Goblet Squat",
    "bulgarian split squat": "Split Squat with Dumbbells",
    "assisted ring chin-ups": "Chin-Up",
    "chin up with band": "Chin-Up",
    "strict chin up": "Chin-Up",
    "ring chin-ups": "Chin-Up",
    "weighted chin ups": "Chin-Up",
    "weighted pull ups": "Pullups",
    "wide grip pull ups": "Pullups",
    "paused front squat": "Front Barbell Squat",
    "tempo back squat": "Barbell Squat",
    "safety bar squat": "Barbell Squat",
    "lu raise": "Lying Rear Delt Raise",
}


# Explicit fallbacks for niche variants whose best fuzzy match would be misleading.
FALLBACK_OVERRIDES = {
    "1 + 1/2 belt squat": "Barbell Squat",
    "1 + 1/2 push up": "Push-Up Wide",
    "4 way neck isometric hold (manual)": "Isometric Neck Exercise - Sides",
    "assisted glute-ham raise": "Glute Ham Raise",
    "back extension off floor": "Hyperextensions With No Hyperextension Bench",
    "back extension w/ w-press": "Hyperextensions (Back Extensions)",
    "banded dual facepull to oh press": "Face Pull",
    "barbell warm up complex": "Barbell Squat",
    "barbell warm-up": "Barbell Squat",
    "barbell wrist roller with hanging kettlebell (forward & backwards)": "Wrist Roller",
    "bent over rear delt fly": "Seated Bent-Over Rear Delt Raise",
    "bird dog row (off bench)": "One-Arm Dumbbell Row",
    "cable tricep pushdowns": "Triceps Pushdown",
    "chest supported alternating db row (isometric)": "Bent Over Two-Dumbbell Row",
    "chest supported incline shrug": "Dumbbell Shrug",
    "chest supported rear delt flys": "Cable Rear Delt Fly",
    "chest-supported db row": "Bent Over Two-Dumbbell Row",
    "continuous cmj": "Freehand Jump Squat",
    "contralateral dead bug": "Dead Bug",
    "copenhagen half plank (bottom leg weighted)": "Side Bridge",
    "copenhagen plank w/ db powell raise": "Side Bridge",
    "db lateral raise iso hold": "Side Lateral Raise",
    "db lateral raise to front raise": "Side Laterals to Front Raise",
    "db overhead tricep extension (single db)": "Standing One-Arm Dumbbell Triceps Extension",
    "db reverse lunge (front foot elevated)": "Dumbbell Rear Lunge",
    "db seal row": "Dumbbell Incline Row",
    "db tricep extension": "Lying Dumbbell Tricep Extension",
    "dual leg lowers w/ oh tension": "Flat Bench Lying Leg Raise",
    "ghd back extension hold": "Hyperextensions (Back Extensions)",
    "ghd hip extension w/db row": "Hyperextensions (Back Extensions)",
    "glute band step outs": "Monster Walk",
    "grip strength": "Wrist Roller",
    "half-kneeling landmine press": "Dumbbell Shoulder Press",
    "hamstring curls off rower": "Seated Band Hamstring Curl",
    "hand elevated low plank w/ reach": "Plank",
    "hand release push-up w/ y-press": "Push-Up Wide",
    "inverted skull crushers (hands elevated)": "Lying Triceps Press",
    "isometric hex bar deadlift (overcoming isometrics)": "Barbell Deadlift",
    "lat pulldown from incline bench (chest supported)": "One Arm Lat Pulldown",
    "leg lowering": "Flat Bench Lying Leg Raise",
    "leg lowers (easy / hard progressions)": "Flat Bench Lying Leg Raise",
    "lying t-spine rotation": "Cable Internal Rotation",
    "mb bicep squeeze": "Seated Biceps",
    "mc gill curl up": "Crunches",
    "palloff hold": "Pallof Press",
    "palloff wall hold": "Pallof Press",
    "partner nordic hamstring curl": "Natural Glute Ham Raise",
    "plate hold": "Plate Pinch",
    "plate oh sit-up": "Weighted Crunches",
    "plate transfer deadbug": "Dead Bug",
    "push up (hands elevated)": "Incline Push-Up",
    "push up to groiner w/rotation": "Push-Up Wide",
    "ql (quadratus lumborum) stretch": "Side-Lying Floor Stretch",
    "sa 1/2 kneeling lat pulldown w/oblique crunch": "One Arm Lat Pulldown",
    "sa db dead bug press": "Dead Bug",
    "seated neck flexion and extension": "Isometric Neck Exercise - Front And Back",
    "sl step down w/ plate press": "Dumbbell Step Ups",
    "staggered plate oh sit-up": "Weighted Crunches",
    "tricep rope pulldowns": "Triceps Pushdown - Rope Attachment",
    "trx row feet elevated": "Inverted Row",
    "v-sit ups": "Jackknife Sit-Up",
    "v-ups": "Jackknife Sit-Up",
    "y -raise off bench": "Lying Rear Delt Raise",
    "ytw iso hold ladder": "Cable Rear Delt Fly",
    "walk": "Walking, Treadmill",
    "bicep curl to shoulder press": "Dumbbell Bicep Curl",
    "seated machine shoulder press": "Machine Shoulder (Military) Press",
    "seated chest press": "Machine Bench Press",
    "swiss bar incline bench press": "Barbell Incline Bench Press - Medium Grip",
    "weighted chin ups": "Chin-Up",
    "wide grip pull ups": "Pullups",
}
MUSCLE_COMPAT = {
    "chest": {"chest"},
    "back": {"lats", "middle back", "lower back", "traps"},
    "legs": {"quadriceps", "hamstrings", "glutes", "calves"},
    "shoulders": {"shoulders", "traps"},
    "biceps": {"biceps", "forearms"},
    "triceps": {"triceps"},
    "core": {"abdominals"},
    "conditioning": set(),
}
DEFAULT_BY_MUSCLE = {
    "chest": "Dumbbell Bench Press",
    "back": "Bent Over Two-Dumbbell Row",
    "legs": "Barbell Squat",
    "shoulders": "Dumbbell Shoulder Press",
    "biceps": "Dumbbell Bicep Curl",
    "triceps": "Triceps Pushdown",
    "core": "Plank",
    "conditioning": "Rope Jumping",
}


def _stem(w: str) -> str:
    if len(w) > 3 and w.endswith("es") and not w.endswith("ses"):
        return w[:-1]
    if len(w) > 3 and w.endswith("s") and not w.endswith("ss"):
        return w[:-1]
    return w


SEARCH_STOP = {
    "with", "and", "the", "to", "on", "off", "a", "of", "for", "from", "iso", "hold",
    "exercise", "manual", "bottom", "top", "half", "full", "supported", "alternating",
    "deficit", "elevated", "paused", "pause", "tempo", "negative", "eccentric", "complex",
    "warm", "up", "down", "single", "one", "two", "double", "arm", "leg", "bilateral",
    "weighted", "assisted", "reverse", "grip", "wide", "close", "incline", "decline",
    "seated", "standing", "lying", "bent", "over", "front", "rear", "side", "inside",
    "outside", "bar", "machine", "cable", "dumbbell", "barbell", "kettlebell", "band",
    "banded", "bodyweight", "box", "bench", "ball", "rope",
}


def _search_tokens(name: str) -> set:
    words = []
    low = name.lower().replace("’", "'").replace("–", "-").replace("—", "-")
    low = low.replace("w/", "with ").replace("&", " and ").replace("_", " ").replace("-", " ")
    low = low.replace("/", " ").replace("'", "").replace("+", " and ")
    for w in low.split():
        w = {
            "db": "dumbbell", "bb": "barbell", "kb": "kettlebell", "sa": "single arm",
            "sl": "single leg", "oh": "overhead", "rdl": "romanian deadlift",
            "ohp": "overhead press", "ghd": "glute ham", "cmj": "jump squat",
            "sits": "sit", "ups": "up", "flys": "fly", "flyes": "fly",
        }.get(w, w)
        for part in w.split():
            words.append(_stem(part))
    return {w for w in words if w not in SEARCH_STOP}


def _search_norm(name: str) -> str:
    return " ".join(_stem(w) for w in _search_tokens(name) | set())

EQUIPMENT_MAP = {
    "body only": "bodyweight",
    "kettlebells": "kettlebell",
    "bands": "band",
    "e-z curl bar": "barbell",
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


def load_feed(path: str | None):
    if path:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    with urllib.request.urlopen(DEFAULT_URL, timeout=60) as r:
        return json.load(r)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--json")
    ap.add_argument("--db", default="gym-note.db")
    ap.add_argument("--reset-fuzzy-context", action="store_true")
    ap.add_argument("--fill-fuzzy-context", action="store_true")
    args = ap.parse_args()

    feed = load_feed(args.json)
    by_name = {e["name"]: e for e in feed}
    by_lower = {e["name"].lower(): e for e in feed}

    conn = sqlite3.connect(args.db)
    conn.execute("PRAGMA foreign_keys = ON")
    conn.row_factory = sqlite3.Row

    exercises = conn.execute("SELECT id, name, muscle_group, description, cues, equipment, secondary_muscles FROM exercises").fetchall()
    aliases = conn.execute("SELECT exercise_id, alias FROM exercise_aliases").fetchall()
    ex_by_id = {e["id"]: e for e in exercises}
    alias_lookup = {}
    for a in aliases:
        if a["exercise_id"] in ex_by_id:
            alias_lookup[norm(a["alias"])] = a["exercise_id"]
    name_lookup = {norm(e["name"]): e["id"] for e in exercises}
    compact_lookup = {compact(e["name"]): e["id"] for e in exercises}
    for a in aliases:
        if a["exercise_id"] in ex_by_id:
            compact_lookup.setdefault(compact(a["alias"]), a["exercise_id"])

    updated = 0
    aliases_added = 0
    media_added = 0
    fuzzy_mapped = 0
    matched_feed = set()
    db_row_mg = {r["id"]: r["muscle_group"] for r in exercises}
    image_base = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/main/exercises/"
    for ex in exercises:
        target = CURATED.get(ex["name"].strip().lower())
        entry = by_lower.get(target.lower()) if target else None
        confident = entry is not None
        if entry is None:
            key = norm(ex["name"])
            eid = name_lookup.get(key) or alias_lookup.get(key)
            if eid == ex["id"]:
                entry = None
            # Fall back to feed entry with identical normalized or compact name.
            if entry is None:
                for fe in feed:
                    if norm(fe["name"]) == key or compact(fe["name"]) == compact(ex["name"]):
                        entry = fe
                        confident = True
                        break
        if entry is None:
            low_name = ex["name"].strip().lower()
            target = FALLBACK_OVERRIDES.get(low_name)
            if target and target in by_name:
                entry = by_name[target]
            elif target and target.lower() in by_lower:
                entry = by_lower[target.lower()]
            if entry is None:
                # Fuzzy pick within compatible primary muscle groups.
                low = ex["name"].lower()
                mg = (db_row_mg.get(ex["id"]) or "").lower()
                if any(k in low for k in ("lateral raise", "rear delt")):
                    mg = "shoulders"
                if "pallof" in low or "copenhagen" in low:
                    mg = "core"
                if "neck" in low:
                    mg = "conditioning"
                t = _search_tokens(ex["name"])
                ns = " ".join(sorted(t))
                compat = MUSCLE_COMPAT.get(mg, set())
                ranked = []
                for fe in feed:
                    if not fe.get("images"):
                        continue
                    ft = _search_tokens(fe["name"])
                    if not ft:
                        continue
                    prim = {m.lower() for m in (fe.get("primaryMuscles") or [])}
                    ok = (not compat) or (not prim) or bool(prim & compat)
                    jacc = len(t & ft) / len(t | ft) if (t | ft) else 0
                    fs = " ".join(sorted(ft))
                    seq = difflib.SequenceMatcher(None, ns, fs).ratio()
                    cn = re.sub(r"[^a-z0-9]", "", ns)
                    cf = re.sub(r"[^a-z0-9]", "", fs)
                    sub = 0.15 if (len(cn) >= 5 and (cn in cf or cf in cn)) else 0
                    score = 0.65 * jacc + 0.25 * seq + sub + (0.12 if ok else -0.1)
                    if (ex["equipment"] or "").strip() and fe.get("equipment") and str(ex["equipment"]).lower() in str(fe["equipment"]).lower():
                        score += 0.04
                    ranked.append((score, fe["name"]))
                ranked.sort(reverse=True)
                if ranked and ranked[0][0] >= 0.30:
                    entry = by_name.get(ranked[0][1]) or by_lower.get(ranked[0][1].lower())
            if entry is None:
                target = DEFAULT_BY_MUSCLE.get((db_row_mg.get(ex["id"]) or "").lower())
                if target:
                    entry = by_name.get(target) or by_lower.get(target.lower())
            if entry is None:
                continue
            fuzzy_mapped += 1
        matched_feed.add(entry["name"])

        primary = ", ".join(entry.get("primaryMuscles") or [])
        secondary = ", ".join(entry.get("secondaryMuscles") or [])
        level = entry.get("level") or ""
        category = entry.get("category") or "exercise"
        mechanic = entry.get("mechanic") or ""
        desc_bits = [cap(level), category]
        if mechanic:
            desc_bits.append(mechanic)
        desc = " ".join(b for b in desc_bits if b).strip()
        if primary:
            desc += f" movement targeting {primary}."
        else:
            desc += "."
        instructions = "\n".join(entry.get("instructions") or [])
        equip = EQUIPMENT_MAP.get((entry.get("equipment") or "").lower(), (entry.get("equipment") or "").lower())

        if confident or args.fill_fuzzy_context:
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
            if confident and not (ex["equipment"] or "").strip() and equip:
                conn.execute("UPDATE exercises SET equipment = ? WHERE id = ?", (equip, ex["id"]))
                changed = True
            if changed:
                updated += 1

            if confident:
                # Remember the dataset name as an alias for search/import matching.
                alias = entry["name"]
                if alias and alias.strip().lower() != ex["name"].strip().lower():
                    norm_alias = norm(alias)
                    if norm_alias and norm_alias != norm(ex["name"]):
                        cur = conn.execute(
                            """INSERT INTO exercise_aliases (alias, alias_norm, exercise_id, source)
                               VALUES (?, ?, ?, 'free-exercise-db')
                               ON CONFLICT(alias_norm) DO NOTHING""",
                            (alias, norm_alias, ex["id"]),
                        )
                        aliases_added += cur.rowcount
        elif args.reset_fuzzy_context:
            conn.execute(
                """UPDATE exercises
                   SET description = '', cues = '', secondary_muscles = ''
                   WHERE id = ?
                     AND (description LIKE 'Beginner %' OR description LIKE 'Intermediate %'
                          OR description LIKE 'Expert %')""",
                (ex["id"],),
            )

        # Demo-only external image links (hotlinked from the dataset repo; licensing is
        # unverified per the repo README, so rows are flagged demo_only=1 and never copied).
        for idx, img_path in enumerate(entry.get("images") or []):
            if not img_path:
                continue
            url = image_base + img_path.lstrip("/")
            cur = conn.execute(
                """INSERT INTO exercise_media
                       (exercise_id, kind, url, source, license, attribution, demo_only, sort_order)
                   VALUES (?, 'image', ?, 'free-exercise-db',
                           'Unverified / demo use only (see free-exercise-db README)',
                           'Images from free-exercise-db (github.com/yuhonas/free-exercise-db) - replace before production',
                           1, ?)
                   ON CONFLICT(exercise_id, url) DO NOTHING""",
                (ex["id"], url, idx),
            )
            media_added += cur.rowcount

    conn.commit()
    print(f"Matched {len(matched_feed)} free-exercise-db entries to GymNote exercises (fuzzy/fallback: {fuzzy_mapped})")
    print(f"Updated context on {updated} exercises; added {aliases_added} aliases; added {media_added} demo-only image links")
    print("Images are hotlinked from GitHub and flagged demo_only=1 (licensing unverified).")


if __name__ == "__main__":
    main()
