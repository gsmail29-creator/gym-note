#!/usr/bin/env python3
"""Seed rich demo workout templates + multi-week programs into gym-note.db.

Idempotent: templates/programs are upserted by name within the Test Trainer's
Coaching workspace (workspace_id=2, trainer_id=1). Also assigns the 4-week
Strength Foundation program to Test Client (id=2) starting 2026-12-28.
"""
import sqlite3
from datetime import date, timedelta

DB = "gym-note.db"


def b(ex, sets, reps, rest, weight, notes, kind="strength", ss=None):
    return {
        "exercise_name": ex,
        "block_type": kind,
        "default_sets": sets,
        "target_reps": reps,
        "rest_sec": rest,
        "target_weight": weight,
        "notes": notes,
        "superset_group": ss,
    }


TEMPLATES = [
    {
        "name": "Strength Foundations",
        "goal": "full_body",
        "level": "intermediate",
        "duration_min": 60,
        "tags": "strength, full body, barbell, 3x/week",
        "description": "Full-body barbell strength foundation — squat, bench, row. Add load when all sets hit the top of the rep range.",
        "blocks": [
            b("Back Squat", 4, "4-6", 180, "RPE 8", "Brace hard, hit depth; add 5 lb when every set hits 6."),
            b("Bench Press", 4, "4-6", 150, "RPE 8", "Retract shoulder blades; pause on chest."),
            b("Bent Over Row", 3, "6-8", 120, "RPE 8", "Strict torso; pull bar to lower ribs."),
            b("Plank", 3, "30-45s", 60, "Bodyweight", "Ribs down, squeeze glutes, straight line."),
        ],
    },
    {
        "name": "Upper / Lower Power",
        "goal": "specific_day",
        "level": "intermediate",
        "duration_min": 65,
        "tags": "strength, power, upper lower",
        "description": "Heavy hinge, overhead press and vertical pull strength with core finisher.",
        "blocks": [
            b("Deadlift", 3, "3-5", 210, "RPE 8", "Reset each rep; brace before pulling."),
            b("Overhead Press", 4, "4-6", 150, "RPE 8", "Keep ribs down and press overhead."),
            b("Lat Pulldown", 3, "6-8", 120, "RPE 8", "Full stretch at top; drive elbows to ribs."),
            b("Hanging Leg Raise", 3, "8-12", 60, "Bodyweight", "Control the swing; lower slowly."),
        ],
    },
    {
        "name": "Lower Body Strength",
        "goal": "specific_day",
        "level": "intermediate",
        "duration_min": 60,
        "tags": "legs, strength, glutes",
        "description": "Squat and hinge volume with single-leg and calf work.",
        "blocks": [
            b("Front Squat", 4, "5-6", 150, "RPE 8", "Elbows high, upright torso."),
            b("Romanian Deadlift", 4, "6-8", 150, "RPE 8", "Push hips back; feel hamstrings stretch."),
            b("Bulgarian Split Squat", 3, "8-10 / leg", 90, "RPE 8", "Slight forward torso lean.", ss=1),
            b("Leg Curl", 3, "10-12", 75, "RPE 9", "Control the eccentric.", ss=1),
            b("Standing Calf Raise", 4, "10-12", 60, "RPE 9", "Full stretch at the bottom."),
            b("Plank", 3, "45s", 45, "Bodyweight", "Stay braced."),
        ],
    },
    {
        "name": "Push Hypertrophy",
        "goal": "specific_day",
        "level": "beginner",
        "duration_min": 55,
        "tags": "chest, shoulders, triceps, hypertrophy",
        "description": "Chest, shoulder and triceps hypertrophy with superset efficiency.",
        "blocks": [
            b("Incline Dumbbell Press", 4, "8-10", 90, "RPE 8", "45-degree bench; press slightly inward.", ss=1),
            b("Cable Fly", 3, "12-15", 60, "RPE 9", "Squeeze at midline; slow stretch.", ss=1),
            b("Seated Dumbbell Shoulder Press", 4, "8-10", 90, "RPE 8", "Elbows slightly forward."),
            b("Lateral Raise", 3, "12-15", 60, "RPE 9", "Lead with elbows; control down.", ss=2),
            b("Overhead Triceps Extension", 3, "10-12", 60, "RPE 9", "Keep elbows tucked.", ss=2),
            b("Triceps Pushdown", 3, "12-15", 60, "RPE 9", "Full extension, squeeze at the bottom."),
        ],
    },
    {
        "name": "Pull Hypertrophy",
        "goal": "specific_day",
        "level": "intermediate",
        "duration_min": 55,
        "tags": "back, biceps, hypertrophy",
        "description": "Vertical and horizontal pulling with biceps pairings and rear delt health.",
        "blocks": [
            b("Lat Pulldown", 4, "8-10", 90, "RPE 8", "Chest tall; drive elbows down."),
            b("Seated Cable Row", 4, "8-10", 90, "RPE 8", "Pull to lower ribs; pause and squeeze."),
            b("Face Pull", 3, "15-20", 60, "RPE 9", "External rotation at the end.", ss=1),
            b("Dumbbell Curl", 3, "8-12", 60, "RPE 9", "No swing; squeeze at top.", ss=2),
            b("Hammer Curl", 3, "10-12", 60, "RPE 9", "Neutral grip; control lowering.", ss=2),
        ],
    },
    {
        "name": "Leg Hypertrophy",
        "goal": "specific_day",
        "level": "intermediate",
        "duration_min": 60,
        "tags": "legs, hypertrophy, quads, glutes",
        "description": "Higher-rep leg session for quad, glute and hamstring growth.",
        "blocks": [
            b("Back Squat", 4, "8-10", 120, "RPE 8", "Controlled descent; bounce out of the hole."),
            b("Romanian Deadlift", 3, "10-12", 90, "RPE 8", "Hinge back; neutral spine."),
            b("Walking Lunge", 3, "10 / leg", 75, "RPE 8", "Long stride; tall chest."),
            b("Leg Extension", 3, "12-15", 60, "RPE 9", "Pause at full extension.", ss=1),
            b("Leg Curl", 3, "12-15", 60, "RPE 9", "Slow eccentric.", ss=1),
            b("Standing Calf Raise", 4, "12-15", 45, "RPE 9", "Deep stretch at bottom."),
        ],
    },
    {
        "name": "Conditioning & Core",
        "goal": "cardio",
        "level": "beginner",
        "duration_min": 35,
        "tags": "conditioning, core, intervals",
        "description": "Short metabolic conditioning with anti-extension and rotational core work.",
        "blocks": [
            b("Kettlebell Swing", 5, "15", 45, "16-24 kg", "Snap hips; hinge, don't squat.", kind="conditioning", ss=1),
            b("Assault Bike", 6, "20s hard", 40, "—", "Sprint intervals; easy spin between.", kind="conditioning", ss=1),
            b("Hanging Leg Raise", 4, "10-12", 60, "Bodyweight", "Slow lower.", ss=2),
            b("Dead Bug", 4, "8 / side", 45, "Bodyweight", "Ribs down; exhale as you extend.", ss=2),
            b("Plank", 3, "45s", 45, "Bodyweight", "Straight line; squeeze glutes."),
        ],
    },
    {
        "name": "Mobility & Recovery",
        "goal": "custom",
        "level": "beginner",
        "duration_min": 25,
        "tags": "mobility, recovery, bodyweight",
        "description": "Low-intensity bodyweight flow for recovery days and movement quality.",
        "blocks": [
            b("Walking Lunge", 3, "10 / leg", 45, "Bodyweight", "Long stride; tall chest."),
            b("Push-Up", 3, "8-12", 60, "Bodyweight", "Elevate hands if needed; full range.", ss=1),
            b("Single Leg Glute Bridge", 3, "10 / leg", 45, "Bodyweight", "Pause at top; ribs down.", ss=1),
            b("Glute-Ham Raise", 3, "6-8", 90, "Bodyweight", "Control the lowering."),
            b("Ab Wheel Rollout", 3, "8-12", 60, "Bodyweight", "Brace core; no lower-back sag."),
        ],
    },
]


PROGRAMS = [
    {
        "name": "4-Week Strength Foundation",
        "goal": "full_body",
        "level": "intermediate",
        "tags": "strength, 4 weeks, 3x/week",
        "description": "Progressive 4-week barbell strength block: 3 sessions/week, accumulation to intensification to deload.",
        "weeks": [
            {
                "title": "Foundation",
                "phase": "Accumulation",
                "notes": "Learn the lifts; moderate loads, crisp technique.",
                "days": [
                    (0, "Strength Foundations", "Week 1 — focus on positions."),
                    (2, "Upper / Lower Power", "Week 1 — hinge and press."),
                    (4, "Lower Body Strength", "Week 1 — single leg and core."),
                ],
            },
            {
                "title": "Building",
                "phase": "Accumulation",
                "notes": "Add 5 lb or 1 rep where all sets felt solid.",
                "days": [
                    (0, "Strength Foundations", "Week 2 — add load if RPE allows."),
                    (2, "Upper / Lower Power", "Week 2 — brace hard."),
                    (4, "Lower Body Strength", "Week 2 — controlled eccentric."),
                ],
            },
            {
                "title": "Intensification",
                "phase": "Intensification",
                "notes": "Heavier top sets; keep accessory volume steady.",
                "days": [
                    (0, "Strength Foundations", "Week 3 — heavy top sets."),
                    (2, "Upper / Lower Power", "Week 3 — quality reps only."),
                    (4, "Lower Body Strength", "Week 3 — strong hinge."),
                ],
            },
            {
                "title": "Deload & Test",
                "phase": "Deload",
                "notes": "Reduce volume ~40%; move fast and leave reps in reserve.",
                "days": [
                    (0, "Strength Foundations", "Week 4 — deload; test a top single if fresh."),
                    (2, "Upper / Lower Power", "Week 4 — deload."),
                    (4, "Mobility & Recovery", "Week 4 — recovery and mobility."),
                ],
            },
        ],
    },
    {
        "name": "4-Week Push Pull Legs Hypertrophy",
        "goal": "full_body",
        "level": "intermediate",
        "tags": "hypertrophy, PPL, 4 weeks, 4x/week",
        "description": "Upper/physical hypertrophy block: push, pull, legs and conditioning, 4 days/week.",
        "weeks": [
            {
                "title": "Volume Base",
                "phase": "Accumulation",
                "notes": "Controlled eccentrics and full range of motion.",
                "days": [
                    (0, "Push Hypertrophy", "Push A — chest focus."),
                    (1, "Pull Hypertrophy", "Pull A — lats and biceps."),
                    (3, "Leg Hypertrophy", "Legs A — quads and glutes."),
                    (5, "Conditioning & Core", "Conditioning — intervals and core."),
                ],
            },
            {
                "title": "Volume Build",
                "phase": "Accumulation",
                "notes": "Add a rep per set where possible; keep rest tight.",
                "days": [
                    (0, "Push Hypertrophy", "Push B — add weight if all reps clean."),
                    (1, "Pull Hypertrophy", "Pull B — squeeze at contraction."),
                    (3, "Leg Hypertrophy", "Legs B — strong hinge."),
                    (5, "Conditioning & Core", "Conditioning — steady pace."),
                ],
            },
            {
                "title": "Intensify",
                "phase": "Intensification",
                "notes": "Top sets near RPE 9; supersets keep density high.",
                "days": [
                    (0, "Push Hypertrophy", "Push C — push top sets."),
                    (1, "Pull Hypertrophy", "Pull C — full stretch."),
                    (3, "Leg Hypertrophy", "Legs C — deep positions."),
                    (5, "Conditioning & Core", "Conditioning — short hard intervals."),
                ],
            },
            {
                "title": "Peak & Deload",
                "phase": "Deload",
                "notes": "Cut sets by about a third; keep intensity crisp, feel recovered.",
                "days": [
                    (0, "Push Hypertrophy", "Push D — reduced volume."),
                    (1, "Pull Hypertrophy", "Pull D — reduced volume."),
                    (3, "Leg Hypertrophy", "Legs D — reduced volume."),
                    (5, "Mobility & Recovery", "Recovery day."),
                ],
            },
        ],
    },
    {
        "name": "2-Week Beginner Kickstart",
        "goal": "full_body",
        "level": "beginner",
        "tags": "beginner, 2 weeks, 3x/week, fat loss",
        "description": "Simple two-week onboarding block: full-body strength, conditioning and mobility.",
        "weeks": [
            {
                "title": "Week 1 — Learn",
                "phase": "Foundation",
                "notes": "Practice movement patterns with light-to-moderate loads.",
                "days": [
                    (0, "Strength Foundations", "Learn the squat, bench and row."),
                    (2, "Conditioning & Core", "Easy intervals; focus on breathing."),
                    (4, "Mobility & Recovery", "Move well; no soreness required."),
                ],
            },
            {
                "title": "Week 2 — Repeat",
                "phase": "Foundation",
                "notes": "Slightly increase load or reps from week 1.",
                "days": [
                    (0, "Strength Foundations", "Add a little weight or one rep."),
                    (2, "Conditioning & Core", "Slightly faster intervals."),
                    (4, "Mobility & Recovery", "Recovery and mobility."),
                ],
            },
        ],
    },
]


def ensure_template(conn, workspace_id, trainer_id, tpl):
    ex_ids = {}
    for blk in tpl["blocks"]:
        row = conn.execute(
            "SELECT id, muscle_group FROM exercises WHERE name = ? COLLATE NOCASE", (blk["exercise_name"],)
        ).fetchone()
        if not row:
            raise SystemExit(f"Missing exercise: {blk['exercise_name']}")
        ex_ids[blk["exercise_name"]] = row
    row = conn.execute(
        "SELECT id FROM workout_templates WHERE name = ? AND workspace_id = ? AND is_builtin = 0",
        (tpl["name"], workspace_id),
    ).fetchone()
    if row:
        tid = row[0]
        conn.execute(
            """UPDATE workout_templates SET goal=?, description=?, level=?, duration_min=?, tags=?, archived_at=NULL WHERE id=?""",
            (tpl["goal"], tpl["description"], tpl["level"], tpl["duration_min"], tpl["tags"], tid),
        )
        conn.execute("DELETE FROM template_blocks WHERE template_id = ?", (tid,))
    else:
        cur = conn.execute(
            """INSERT INTO workout_templates (user_id, workspace_id, name, goal, is_builtin, description, level, duration_min, tags)
               VALUES (?, ?, ?, ?, 0, ?, ?, ?, ?)""",
            (trainer_id, workspace_id, tpl["name"], tpl["goal"], tpl["description"], tpl["level"], tpl["duration_min"], tpl["tags"]),
        )
        tid = cur.lastrowid
    for idx, blk in enumerate(tpl["blocks"]):
        eid, mg = ex_ids[blk["exercise_name"]]
        conn.execute(
            """INSERT INTO template_blocks
                (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order,
                 target_reps, rest_sec, target_weight, notes, superset_group)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (
                tid, eid, blk["exercise_name"], mg, blk["block_type"], blk["default_sets"], idx + 1,
                blk["target_reps"], blk["rest_sec"], blk["target_weight"], blk["notes"], blk["superset_group"],
            ),
        )
    return tid


def ensure_program(conn, workspace_id, trainer_id, prog, template_ids):
    row = conn.execute(
        "SELECT id FROM programs WHERE name = ? AND workspace_id = ? AND trainer_id = ?",
        (prog["name"], workspace_id, trainer_id),
    ).fetchone()
    if row:
        pid = row[0]
        conn.execute(
            "UPDATE programs SET goal=?, level=?, tags=?, description=?, duration_weeks=?, archived_at=NULL WHERE id=?",
            (prog["goal"], prog["level"], prog["tags"], prog["description"], len(prog["weeks"]), pid),
        )
        conn.execute("DELETE FROM program_weeks WHERE program_id = ?", (pid,))
    else:
        cur = conn.execute(
            """INSERT INTO programs (workspace_id, trainer_id, name, description, goal, level, duration_weeks, tags)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
            (
                workspace_id, trainer_id, prog["name"], prog["description"], prog["goal"],
                prog["level"], len(prog["weeks"]), prog["tags"],
            ),
        )
        pid = cur.lastrowid
    day_rows = []
    for w_idx, w in enumerate(prog["weeks"]):
        cur = conn.execute(
            "INSERT INTO program_weeks (program_id, week_number, title, phase, notes) VALUES (?, ?, ?, ?, ?)",
            (pid, w_idx + 1, w["title"], w["phase"], w["notes"]),
        )
        wid = cur.lastrowid
        for d_idx, (dow, tname, dnotes) in enumerate(w["days"]):
            if tname not in template_ids:
                raise SystemExit(f"Missing template for program day: {tname}")
            cur = conn.execute(
                "INSERT INTO program_days (week_id, day_of_week, template_id, notes, sort_order) VALUES (?, ?, ?, ?, ?)",
                (wid, dow, template_ids[tname], dnotes, d_idx + 1),
            )
            day_rows.append((cur.lastrowid, w_idx + 1, dow, template_ids[tname], dnotes))
    return pid, day_rows


def main():
    conn = sqlite3.connect(DB)
    conn.execute("PRAGMA foreign_keys = ON")
    ws = conn.execute("SELECT id FROM workspaces WHERE name = ?", ("Test Trainer's Coaching",)).fetchone()
    if not ws:
        raise SystemExit("Test Trainer's Coaching workspace not found")
    workspace_id = ws[0]
    trainer = conn.execute("SELECT id FROM users WHERE email = 'trainer@test.local'").fetchone()[0]
    client = conn.execute("SELECT id FROM users WHERE email = 'client@test.local'").fetchone()[0]

    template_ids = {}
    for tpl in TEMPLATES:
        template_ids[tpl["name"]] = ensure_template(conn, workspace_id, trainer, tpl)

    program_rows = []
    for prog in PROGRAMS:
        pid, days = ensure_program(conn, workspace_id, trainer, prog, template_ids)
        program_rows.append((pid, prog["name"], days))

    # Seed assignments for the 4-week Strength Foundation program to Test Client
    # starting Monday 2026-12-28 (if not already assigned for those dates).
    target = next((r for r in program_rows if r[1] == "4-Week Strength Foundation"), None)
    assigned = 0
    if target:
        pid, pname, days = target
        start = date(2026, 12, 28)
        monday = start - timedelta(days=start.weekday())
        for day_id, week_num, dow, tid, dnotes in days:
            sched = monday + timedelta(days=(week_num - 1) * 7 + dow)
            sched_str = sched.isoformat()
            exists = conn.execute(
                """SELECT id FROM workout_assignments
                   WHERE trainer_id=? AND client_id=? AND template_id=? AND scheduled_date=? AND archived_at IS NULL""",
                (trainer, client, tid, sched_str),
            ).fetchone()
            if exists:
                continue
            notes = f"{pname} · Week {week_num}" + (f" · {dnotes}" if dnotes else "")
            conn.execute(
                """INSERT INTO workout_assignments
                    (trainer_id, client_id, template_id, scheduled_date, notes, workspace_id, program_id, program_day_id)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
                (trainer, client, tid, sched_str, notes, workspace_id, pid, day_id),
            )
            assigned += 1

    conn.commit()
    print(f"Seeded {len(TEMPLATES)} templates, {len(PROGRAMS)} programs, {assigned} new program assignments")
    print("Templates:", ", ".join(t["name"] for t in TEMPLATES))
    print("Programs:", ", ".join(p["name"] for p in PROGRAMS))


if __name__ == "__main__":
    main()
